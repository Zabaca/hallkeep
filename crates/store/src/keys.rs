//! Agents and their keys.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use hallkeep_core::{
    Acting, Actor, AgentId, Key, KeyId, KeyRow, KeyStorage, Listed, Maker, MembershipId, Named,
    OrganizationId, Page, Role, Thing, Through,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::error::Result;
use crate::manage::{listed, missing, role_in, rows_of};
use crate::scope::{InOrganization, System, Tx};
use crate::turns::Caller;

/// $1 is the organization.
macro_rules! select_keys {
    ($rest:literal) => {
        concat!(
            "SELECT k.id, k.created_at, k.expires_at, least(k.ended_at, a.ended_at) AS ended_at,
                k.last_used_at, a.id AS agent_id, a.name::text AS agent_name, r.key::text AS role,
                k.made_by_membership, k.made_by_agent,
                coalesce(m.name::text, b.name::text) AS made_by_name
            FROM keys k
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            LEFT JOIN memberships m
                ON m.organization_id = k.organization_id AND m.id = k.made_by_membership
            LEFT JOIN agents b ON b.organization_id = k.organization_id AND b.id = k.made_by_agent
            WHERE k.organization_id = $1 ",
            $rest
        )
    };
}

fn made_by(row: &PgRow) -> Result<Maker> {
    let (person, agent) = (
        row.try_get("made_by_membership")?,
        row.try_get("made_by_agent")?,
    );
    let name = || row.try_get("made_by_name");
    Ok(match (person, agent) {
        (Some(id), _) => Maker::Person(Named {
            id: MembershipId::from_uuid(id),
            name: name()?,
        }),
        (None, Some(id)) => Maker::Agent(Named {
            id: AgentId::from_uuid(id),
            name: name()?,
        }),
        (None, None) => Maker::Operator,
    })
}

fn read(row: &PgRow) -> Result<Key> {
    Ok(Key {
        id: KeyId::from_uuid(row.try_get("id")?),
        agent: Named {
            id: AgentId::from_uuid(row.try_get("agent_id")?),
            name: row.try_get("agent_name")?,
        },
        role: role_in(row, "role")?,
        created_at: row.try_get("created_at")?,
        expires_at: row.try_get("expires_at")?,
        ended_at: row.try_get("ended_at")?,
        last_used_at: row.try_get("last_used_at")?,
        made_by: made_by(row)?,
    })
}

impl KeyStorage for Store {
    async fn key_row(&self, hash: [u8; 32]) -> Result<Option<KeyRow>> {
        if self.known.line(&hash).is_none() {
            // Anyone can make one up, so first it is asked whether there is one, for all at once.
            let there = self.together(|store| &store.pages.keys, hash, Self::there_are);
            if there.await?.is_none() {
                return Ok(None);
            }
        }
        let (id, caller) = self.known.line_of(&hash);
        self.look_up(hash, id, caller).await
    }
}

/// The line of the keys that this copy of the program has not seen work. No organization has this id.
pub(crate) const UNKNOWN_KEYS: Uuid = Uuid::nil();

impl Store {
    /// Which of these are keys, whether they still work or not.
    async fn there_are(self, hashes: Vec<[u8; 32]>) -> Result<HashMap<[u8; 32], ()>> {
        let (store, turn) = self.judge(UNKNOWN_KEYS, Some(Caller::Unknown)).await?;
        let hashes: &Vec<&[u8]> = &hashes.iter().map(|hash| &hash[..]).collect();
        let found = store.system(System::FindKey, |mut tx| async move {
            let found: Vec<[u8; 32]> =
                sqlx::query_scalar("SELECT hash::bytea FROM keys WHERE hash = ANY($1)")
                    .bind(hashes)
                    .fetch_all(tx.connection())
                    .await?;
            Ok((tx, found.into_iter().map(|hash| (hash, ())).collect()))
        });
        let found = found.await;
        turn.done();
        found
    }

    async fn look_up(
        &self,
        hash: [u8; 32],
        id: Uuid,
        caller: Option<Caller>,
    ) -> Result<Option<KeyRow>> {
        let (store, turn) = self.judge(id, caller).await?;
        let found = store.system(System::FindKey, |mut tx| async move {
            let organization: Option<Uuid> =
                sqlx::query_scalar("SELECT organization_id FROM keys WHERE hash = $1")
                    .bind(hash.as_slice())
                    .fetch_optional(tx.connection())
                    .await?;
            // Without a key there is no organization either, and none has the id zero.
            let organization = OrganizationId::from_uuid(organization.unwrap_or_default());
            let mut tx = tx.in_organization(organization).await?;
            let key = tx.key_row(hash).await?;
            Ok((tx, key))
        });
        let found = found.await;
        turn.done();
        match &found {
            Ok(Some(key)) if works(key, OffsetDateTime::now_utc()) => self.known.note(hash, key),
            // Whoever still sends it waits with those whose keys nobody knows.
            Ok(_) => self.known.forget(&hash),
            Err(_) => {}
        }
        found
    }
}

/// Whether a key can still let anyone in. It decides only where the next one waits.
fn works(key: &KeyRow, now: OffsetDateTime) -> bool {
    let ended = key.ended_at.is_some() || key.agent_ended_at.is_some();
    !ended && now < key.expires_at
}

/// Whose the keys are that worked before, which never changes. It decides nothing but who
/// waits for whom: a key is looked up each time.
#[derive(Default)]
pub(crate) struct Known(Mutex<HashMap<[u8; 32], (Uuid, Caller)>>);

impl Known {
    /// When there are more, all are forgotten, and found again as they are used.
    const MOST: usize = 10_000;

    /// The line that a key waits in to be looked up: that of its organization. None while it is not
    /// known.
    fn line(&self, hash: &[u8; 32]) -> Option<(Uuid, Caller)> {
        self.keys().get(hash).copied()
    }

    /// The same, or a line of its own for a session, and for a key of which it is only known that there
    /// is one.
    pub fn line_of(&self, hash: &[u8; 32]) -> (Uuid, Option<Caller>) {
        self.line(hash).map_or_else(
            || {
                let own = hash.first_chunk().copied().unwrap_or_default();
                (Uuid::from_bytes(own), None)
            },
            |(organization, caller)| (organization, Some(caller)),
        )
    }

    fn note(&self, hash: [u8; 32], key: &KeyRow) {
        let mut keys = self.keys();
        if keys.len() >= Self::MOST {
            keys.clear();
        }
        let caller = Caller::key(key.id, key.role);
        keys.insert(hash, (key.organization.as_uuid(), caller));
    }

    fn forget(&self, hash: &[u8; 32]) {
        self.keys().remove(hash);
    }

    fn keys(&self) -> MutexGuard<'_, HashMap<[u8; 32], (Uuid, Caller)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Tx<InOrganization> {
    async fn key_row(&mut self, hash: [u8; 32]) -> Result<Option<KeyRow>> {
        let organization = self.organization();
        let row = sqlx::query(
            "SELECT k.id, k.expires_at, k.ended_at, k.agent_id, a.ended_at AS agent_ended_at, r.key::text
            FROM keys k
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE k.organization_id = $1 AND k.hash = $2",
        )
        .bind(organization)
        .bind(hash.as_slice())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some(KeyRow {
            id: KeyId::from_uuid(row.try_get("id")?),
            expires_at: row.try_get("expires_at")?,
            ended_at: row.try_get("ended_at")?,
            organization: OrganizationId::from_uuid(organization),
            agent: AgentId::from_uuid(row.try_get("agent_id")?),
            role: role(row.try_get("key")?)?,
            agent_ended_at: row.try_get("agent_ended_at")?,
            makers: self
                .makers_of(KeyId::from_uuid(row.try_get("id")?))
                .await?
                .0,
        }))
    }

    /// The role of the agent that a key belongs to, while both last. Whoever ends one of them waits
    /// until the transaction is done.
    pub(crate) async fn role_by_key(&mut self, id: KeyId) -> Result<Option<Role>> {
        let name: Option<String> = sqlx::query_scalar(
            "SELECT r.key::text FROM keys k
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE k.organization_id = $1 AND k.id = $2 AND k.ended_at IS NULL
                AND k.expires_at > clock_timestamp() AND a.ended_at IS NULL
            FOR SHARE OF k, a",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(name.map(|name| role(&name)).transpose()?)
    }

    pub(crate) async fn keys(&mut self, page: Page<KeyId>) -> Result<Listed<Key>> {
        let rows = sqlx::query(select_keys!(
            "AND ($2::uuid IS NULL OR k.id > $2) ORDER BY k.id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(KeyId::as_uuid))
        .bind(rows_of(page))
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read)
    }

    pub(crate) async fn key(&mut self, id: KeyId) -> Result<Key> {
        let row = sqlx::query(select_keys!("AND k.id = $2"))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        read(&row.ok_or(missing(Thing::Key))?)
    }

    /// The agent that has this name now.
    pub(crate) async fn agent_named(&mut self, name: &str) -> Result<Option<(AgentId, Role)>> {
        let row = sqlx::query(
            "SELECT a.id, r.key::text AS role FROM agents a
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE a.organization_id = $1 AND a.name = $2 AND a.ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(name)
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let id = AgentId::from_uuid(row.try_get("id")?);
        Ok(Some((id, role_in(&row, "role")?)))
    }

    pub(crate) async fn create_agent(&mut self, agent: &Named<AgentId>, role: Role) -> Result<()> {
        sqlx::query(
            "INSERT INTO agents (organization_id, id, name, role_id)
            SELECT organization_id, $2, $3, id FROM roles
            WHERE organization_id = $1 AND app_id IS NULL AND key = $4",
        )
        .bind(self.organization())
        .bind(agent.id.as_uuid())
        .bind(&agent.name)
        .bind(role.as_str())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    pub(crate) async fn create_key(
        &mut self,
        id: KeyId,
        agent: AgentId,
        by: &Acting,
        hash: &[u8; 32],
        expires_at: OffsetDateTime,
    ) -> Result<()> {
        let with = match by.through() {
            Through::Key(key) => Some(key.as_uuid()),
            Through::Session { .. } | Through::Machine => None,
        };
        let (membership, maker) = match by.actor() {
            Actor::Person(id) => (Some(id.as_uuid()), None),
            Actor::Agent(id) => (None, Some(id.as_uuid())),
            Actor::Operator | Actor::System => (None, None),
        };
        sqlx::query(
            "INSERT INTO keys (organization_id, id, agent_id, hash, expires_at,
                made_by_membership, made_by_agent, goes_back_to)
            VALUES ($1, $2, $3, $4, $5, $6, $7,
                (SELECT coalesce(made_by_membership, goes_back_to) FROM keys
                WHERE organization_id = $1 AND id = $8))",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(agent.as_uuid())
        .bind(hash.as_slice())
        .bind(expires_at)
        .bind(membership)
        .bind(maker)
        .bind(with)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// False when it had ended before.
    pub(crate) async fn mark_key_ended(&mut self, id: KeyId, now: OffsetDateTime) -> Result<bool> {
        let ended = sqlx::query(
            "UPDATE keys SET ended_at = $3
            WHERE organization_id = $1 AND id = $2 AND ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(ended.rows_affected() == 1)
    }

    /// How many keys work now, in the organization and of this agent.
    pub(crate) async fn working_keys(
        &mut self,
        agent: AgentId,
        now: OffsetDateTime,
    ) -> Result<(i64, i64)> {
        let counted = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE agent_id = $2) FROM keys
            WHERE organization_id = $1 AND ended_at IS NULL AND expires_at > $3",
        )
        .bind(self.organization())
        .bind(agent.as_uuid())
        .bind(now)
        .fetch_one(self.connection())
        .await?;
        Ok(counted)
    }

    /// While something else holds the key, such as a change that is made with it, this is left to the
    /// next request.
    pub(crate) async fn key_used(&mut self, hash: &[u8; 32], now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE keys SET last_used_at = $3
            WHERE organization_id = $1 AND id = (SELECT id FROM keys
                WHERE organization_id = $1 AND hash = $2
                    AND (last_used_at IS NULL OR last_used_at < $3)
                FOR NO KEY UPDATE SKIP LOCKED)",
        )
        .bind(self.organization())
        .bind(hash.as_slice())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Acting, Management, NewKey};

    use super::*;
    use crate::testing::Fixture;

    /// Whoever sends a key that has ended waits with those who made theirs up.
    #[tokio::test]
    async fn a_key_is_known_for_as_long_as_it_works() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let hash = [1; 32];
        let new = NewKey {
            agent: "agent".to_owned(),
            role: Some(Role::Admin),
            expires_at: now + time::Duration::DAY,
            may_end_sooner: false,
            hash,
        };
        let by = Acting::operator(fixture.a.organization);
        store.add_key(&by, &new, None, now).await.unwrap();
        let key = store.key_row(hash).await.unwrap().unwrap();
        assert!(store.known.line(&hash).is_some());
        store.end_key(&by, key.id, now).await.unwrap();
        for _ in 0..2 {
            let ended = store.key_row(hash).await.unwrap().unwrap();
            assert!(ended.ended_at.is_some());
            assert!(store.known.line(&hash).is_none());
        }

        assert!(works(&key, now));
        let over = Some(now);
        for (ended_at, agent_ended_at, expires_at) in [
            (over, None, key.expires_at),
            (None, over, key.expires_at),
            (over, over, key.expires_at),
            (None, None, now),
        ] {
            let key = KeyRow {
                ended_at,
                agent_ended_at,
                expires_at,
                ..key.clone()
            };
            assert!(!works(&key, now));
        }
    }

    #[test]
    fn only_so_many_keys_are_known() {
        let known = Known::default();
        let key = KeyRow {
            id: KeyId::new(),
            expires_at: OffsetDateTime::now_utc(),
            ended_at: None,
            organization: OrganizationId::new(),
            agent: AgentId::new(),
            role: Role::Admin,
            agent_ended_at: None,
            makers: Vec::new(),
        };
        let hash = |number: usize| {
            let mut hash = [0; 32];
            hash[..8].copy_from_slice(&number.to_be_bytes());
            hash
        };
        for number in 1..=Known::MOST {
            known.note(hash(number), &key);
        }
        assert_eq!(known.keys().len(), Known::MOST);
        let line = known.line(&hash(1)).map(|(id, _)| id);
        assert_eq!(line, Some(key.organization.as_uuid()));
        assert_eq!(known.line_of(&hash(1)).0, key.organization.as_uuid());
        assert_ne!(known.line_of(&[7; 32]).0, UNKNOWN_KEYS);
        known.note(hash(0), &key);
        assert_eq!(known.keys().len(), 1);
    }
}
