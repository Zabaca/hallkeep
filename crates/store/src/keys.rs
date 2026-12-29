//! Agents and their keys.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};

use hallkeep_core::{
    Acting, Actor, AgentFilter, AgentId, AgentListed, AppId, ByName, Key, KeyId, KeyRow,
    KeyStorage, Listed, Maker, MembershipId, Mention, Named, NewKey, OrganizationId, Page,
    PersonId, Role, Sorted, Thing, Through, highest, within_key,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::called::name_in;
use crate::error::{Error, Result};
use crate::manage::{each, listed, missing, role_in, rows_of, sorted};
use crate::scope::{InOrganization, Mode, System, Tx};
use crate::turns::Caller;

/// $1 is the organization. What belongs to a key is looked up for each: by an old count Postgres would go
/// through all keys once for each agent.
macro_rules! select_keys {
    ($rest:literal) => {
        concat!(
            "SELECT k.id, k.created_at, k.expires_at, least(k.ended_at, a.ended_at) AS ended_at,
                k.last_used_at, a.id AS agent_id, a.name::text AS agent_name, r.key::text AS role,
                k.made_by_membership, k.made_by_agent,
                coalesce(m.name::text, b.name::text) AS made_by_name, k.read_only, k.only_named_apps,
                ARRAY(SELECT jsonb_build_object('id', p.id, 'name', p.name, 'title', p.title)
                    FROM key_apps o JOIN apps p ON p.id = o.app_id
                    WHERE o.organization_id = k.organization_id AND o.key_id = k.id
                    ORDER BY p.name) AS apps
            FROM keys k
            CROSS JOIN LATERAL (SELECT * FROM agents
                WHERE id = k.agent_id AND organization_id = k.organization_id OFFSET 0) a
            CROSS JOIN LATERAL (SELECT * FROM roles
                WHERE id = a.role_id AND organization_id = a.organization_id OFFSET 0) r
            LEFT JOIN LATERAL (SELECT * FROM memberships
                WHERE id = k.made_by_membership OFFSET 0) m ON m.organization_id = k.organization_id
            LEFT JOIN LATERAL (SELECT * FROM agents
                WHERE id = k.made_by_agent AND organization_id = k.organization_id OFFSET 0) b ON true
            WHERE k.organization_id = $1 ",
            $rest
        )
    };
}

pub(crate) fn made_by(row: &PgRow) -> Result<Maker> {
    let (person, agent) = (
        row.try_get("made_by_membership")?,
        row.try_get("made_by_agent")?,
    );
    let name = || name_in(row, "made_by_name");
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

/// Without what it does now, which takes a look at whoever it goes back to: see [`Tx::with_does`].
fn read(row: &PgRow) -> Result<Key> {
    let apps: Vec<Json<Mention<AppId>>> = row.try_get("apps")?;
    let named: bool = row.try_get("only_named_apps")?;
    Ok(Key {
        id: KeyId::from_uuid(row.try_get("id")?),
        agent: Named {
            id: AgentId::from_uuid(row.try_get("agent_id")?),
            name: row.try_get("agent_name")?,
        },
        role: role_in(row, "role")?,
        read_only: row.try_get("read_only")?,
        apps: named.then(|| apps.into_iter().map(|Json(app)| app).collect()),
        does: None,
        created_at: row.try_get("created_at")?,
        expires_at: row.try_get("expires_at")?,
        ended_at: row.try_get("ended_at")?,
        last_used_at: row.try_get("last_used_at")?,
        made_by: made_by(row)?,
    })
}

/// Which agents a filter lets through. $1 is the organization.
macro_rules! agents_like {
    () => {
        "($2 OR a.ended_at IS NULL) AND NOT EXISTS (
            SELECT FROM unnest($3::text[]) word WHERE strpos(a.name, name_key(word)) = 0)"
    };
}

/// Of an agent's keys the one that says what it can do now, unless none does anything.
fn does_most<'a>(keys: impl Iterator<Item = &'a Key>) -> Option<&'a Key> {
    keys.filter(|key| key.does.is_some())
        .max_by_key(|key| (key.does, key.apps.is_none(), key.id))
}

/// An agent of the list, and which of its keys there is something to say of.
struct AgentRow {
    agent: Named<AgentId>,
    role: Role,
    created_at: OffsetDateTime,
    ended_at: Option<OffsetDateTime>,
    last_used_at: Option<OffsetDateTime>,
    /// It is made with one, and none is ever removed.
    first: KeyId,
    last: KeyId,
    work: Vec<KeyId>,
}

impl AgentRow {
    fn read(row: &PgRow) -> Result<Self> {
        let work: Vec<Uuid> = row.try_get("work")?;
        Ok(Self {
            agent: Named {
                id: AgentId::from_uuid(row.try_get("id")?),
                name: row.try_get("name_key")?,
            },
            role: role_in(row, "role")?,
            created_at: row.try_get("created_at")?,
            ended_at: row.try_get("ended_at")?,
            last_used_at: row.try_get("last_used_at")?,
            first: KeyId::from_uuid(row.try_get("first")?),
            last: KeyId::from_uuid(row.try_get("last")?),
            work: work.into_iter().map(KeyId::from_uuid).collect(),
        })
    }

    fn keys(&self) -> impl Iterator<Item = KeyId> {
        let ends = [self.first, self.last].into_iter();
        ends.chain(self.work.iter().copied())
    }

    fn with(self, keys: &HashMap<KeyId, Key>) -> Result<AgentListed> {
        let work = self.work.iter().filter_map(|id| keys.get(id));
        let work: Vec<_> = work.filter(|key| key.does.is_some()).collect();
        let key = does_most(work.iter().copied()).or_else(|| keys.get(&self.last));
        let first = keys.get(&self.first);
        Ok(AgentListed {
            made_by: first.ok_or(missing(Thing::Key))?.made_by.clone(),
            key: key.ok_or(missing(Thing::Key))?.clone(),
            keys_that_work: work.len(),
            agent: self.agent,
            role: self.role,
            created_at: self.created_at,
            ended_at: self.ended_at,
            last_used_at: self.last_used_at,
        })
    }
}

/// A key with all that says whether it works, and the person it goes back to while it lasts. $1 is the
/// organization.
macro_rules! select_key_rows {
    ($rest:literal) => {
        concat!(
            "SELECT k.hash::bytea, k.id, k.expires_at, k.ended_at, k.agent_id, k.read_only,
                a.ended_at AS agent_ended_at, r.key::text AS role,
                k.made_by_agent IS NOT NULL AS by_agent, s.key::text AS maker_role,
                m.id IS NOT NULL AS by_person,
                CASE WHEN k.ended_at IS NULL AND a.ended_at IS NULL AND m.ended_at IS NULL
                    AND (m.last_ended_at IS NULL OR k.created_at > m.last_ended_at)
                    THEN m.person_id END AS person_id,
                ARRAY(SELECT o.key::text FROM membership_roles h
                    JOIN roles o ON o.organization_id = h.organization_id AND o.id = h.role_id
                    WHERE h.organization_id = m.organization_id AND h.membership_id = m.id) AS held
            FROM keys k
            CROSS JOIN LATERAL (SELECT * FROM agents
                WHERE id = k.agent_id AND organization_id = k.organization_id OFFSET 0) a
            CROSS JOIN LATERAL (SELECT * FROM roles
                WHERE id = a.role_id AND organization_id = a.organization_id OFFSET 0) r
            LEFT JOIN LATERAL (SELECT * FROM agents
                -- That it ended is asked outside, or all that work are gone through for each key.
                WHERE id = k.made_by_agent AND organization_id = k.organization_id
                OFFSET 0) b ON b.ended_at IS NULL
            LEFT JOIN LATERAL (SELECT * FROM roles
                WHERE id = b.role_id AND organization_id = b.organization_id OFFSET 0) s ON true
            -- The id by itself, since behind a wall Postgres looks nothing up by what it still has to work out.
            -- And by the id alone: with old counts it goes through everybody in the organization otherwise.
            CROSS JOIN LATERAL (SELECT coalesce(k.made_by_membership, k.goes_back_to) AS id OFFSET 0) word
            LEFT JOIN LATERAL (SELECT * FROM memberships
                WHERE id = word.id OFFSET 0) m ON m.organization_id = k.organization_id
            WHERE k.organization_id = $1 ",
            $rest
        )
    };
}

impl KeyStorage for Store {
    async fn key_row(&self, hash: [u8; 32]) -> Result<Option<KeyRow>> {
        if let Some((id, caller)) = self.known.line(&hash) {
            let (store, turn) = self.judge(id, Some(caller)).await?;
            // Many can wait with a key that ends meanwhile, and the first of them finds that out.
            if self.known.line(&hash).is_some() {
                let organization = OrganizationId::from_uuid(id);
                let found = store.at_one_moment(organization, |mut tx| async move {
                    let found = tx.key_rows(&[&hash[..]]).await?;
                    Ok((tx, found.into_iter().next().map(|(_, key)| key)))
                });
                let found = match found.await {
                    // It is remembered here from before that, and is no key any more, as for whoever asks
                    // for it anew.
                    Err(Error::Ended) => Ok(None),
                    found => found,
                };
                turn.done();
                if let Ok(key) = &found {
                    self.known.learn(hash, key.as_ref());
                }
                return found;
            }
        }
        // Anyone can make one up, or have a thousand that worked once. So all that this copy of the
        // program has not seen work are looked up together.
        let found = self.together(|store| &store.pages.keys, hash, Self::unknown_keys);
        let found = found.await?;
        self.known.learn(hash, found.as_ref());
        Ok(found)
    }
}

/// The line of the keys that this copy of the program has not seen work. No organization has this id.
pub(crate) const UNKNOWN_KEYS: Uuid = Uuid::nil();

impl Store {
    /// Those of these that are keys, whether they still work or not.
    async fn unknown_keys(self, hashes: Vec<[u8; 32]>) -> Result<HashMap<[u8; 32], KeyRow>> {
        let (store, turn) = self.judge(UNKNOWN_KEYS, Some(Caller::Unknown)).await?;
        let hashes: &Vec<&[u8]> = &hashes.iter().map(|hash| &hash[..]).collect();
        let found = store.run(Mode::OneMoment, System::FindKey, |mut tx| async move {
            let there: Vec<(Uuid, Vec<[u8; 32]>)> = sqlx::query_as(
                "SELECT organization_id, array_agg(hash::bytea) FROM keys WHERE hash = ANY($1)
                GROUP BY organization_id",
            )
            .bind(hashes)
            .fetch_all(tx.connection())
            .await?;
            let (mut tx, mut found) = (tx.anywhere(), HashMap::new());
            for (organization, hashes) in there {
                let organization = OrganizationId::from_uuid(organization);
                let mut inside = tx.in_organization(organization).await?;
                let hashes: Vec<_> = hashes.iter().map(|hash| &hash[..]).collect();
                found.extend(inside.key_rows(&hashes).await?);
                tx = inside.anywhere();
            }
            Ok((tx, found))
        });
        let found = found.await;
        turn.done();
        found
    }
}

/// What a key does now, if it does anything. It decides only where the next one waits.
fn does(key: &KeyRow, now: OffsetDateTime) -> Option<Role> {
    let ended = key.ended_at.is_some() || key.agent_ended_at.is_some();
    let role = key.role_now();
    role.filter(|_| !ended && now < key.expires_at)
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

    /// The same, or a line of its own for a session, and for a key that is not known.
    pub fn line_of(&self, hash: &[u8; 32]) -> (Uuid, Option<Caller>) {
        self.line(hash).map_or_else(
            || {
                let own = hash.first_chunk().copied().unwrap_or_default();
                (Uuid::from_bytes(own), None)
            },
            |(organization, caller)| (organization, Some(caller)),
        )
    }

    /// Whoever still sends one that works no more waits with those whose keys nobody knows.
    fn learn(&self, hash: [u8; 32], key: Option<&KeyRow>) {
        let does = key.and_then(|key| Some((key, does(key, OffsetDateTime::now_utc())?)));
        let mut keys = self.keys();
        let Some((key, role)) = does else {
            keys.remove(&hash);
            return;
        };
        if keys.len() >= Self::MOST {
            keys.clear();
        }
        keys.insert(
            hash,
            (key.organization.as_uuid(), Caller::key(key.id, role)),
        );
    }

    fn keys(&self) -> MutexGuard<'_, HashMap<[u8; 32], (Uuid, Caller)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Tx<InOrganization> {
    /// The keys with these hashes, each as it is now with whoever it goes back to.
    async fn key_rows(&mut self, hashes: &[&[u8]]) -> Result<Vec<([u8; 32], KeyRow)>> {
        let rows = sqlx::query(select_key_rows!("AND k.hash = ANY($2)"))
            .bind(self.organization())
            .bind(hashes)
            .fetch_all(self.connection())
            .await?;
        let mut found = Vec::with_capacity(rows.len());
        for (row, (key, _)) in rows.iter().zip(self.with_makers(&rows).await?) {
            found.push((row.try_get("hash")?, key));
        }
        Ok(found)
    }

    /// The same for one, with the person among its makers, on whose word a change with it is made.
    pub(crate) async fn makers_of(
        &mut self,
        key: KeyId,
    ) -> Result<(Vec<Option<Role>>, Option<PersonId>)> {
        let rows = sqlx::query(select_key_rows!("AND k.id = $2"))
            .bind(self.organization())
            .bind(key.as_uuid())
            .fetch_all(self.connection())
            .await?;
        let found = self.with_makers(&rows).await?.pop();
        Ok(found.map_or((vec![None], None), |(key, person)| (key.makers, person)))
    }

    /// Whether a person is disabled is not for the organization to see, so that is asked for all of them
    /// in one trip. A key that ended names nobody, so a thousand of those ask nothing.
    async fn with_makers(&mut self, rows: &[PgRow]) -> Result<Vec<(KeyRow, Option<PersonId>)>> {
        let organization = OrganizationId::from_uuid(self.organization());
        let mut keys = Vec::with_capacity(rows.len());
        for row in rows {
            let mut makers = Vec::new();
            if row.try_get("by_agent")? {
                let name: Option<&str> = row.try_get("maker_role")?;
                makers.push(name.map(role).transpose()?);
            }
            let key = KeyRow {
                id: KeyId::from_uuid(row.try_get("id")?),
                expires_at: row.try_get("expires_at")?,
                ended_at: row.try_get("ended_at")?,
                organization,
                agent: AgentId::from_uuid(row.try_get("agent_id")?),
                role: role_in(row, "role")?,
                read_only: row.try_get("read_only")?,
                agent_ended_at: row.try_get("agent_ended_at")?,
                makers,
            };
            let person: Option<Uuid> = row.try_get("person_id")?;
            keys.push((key, person.map(PersonId::from_uuid)));
        }
        let people = keys.iter().filter_map(|(_, person)| *person).collect();
        let enabled = self.enabled(&people).await?;
        for (row, (key, person)) in rows.iter().zip(&mut keys) {
            *person = person.filter(|person| enabled.contains(person));
            if row.try_get("by_person")? {
                let held: Vec<String> = row.try_get("held")?;
                let held = held.iter().map(|name| role(name));
                let held: BTreeSet<Role> = held.collect::<Result<_, _>>()?;
                key.makers.push(person.map(|_| highest(&held)));
            }
        }
        Ok(keys)
    }

    /// The role of the agent that a key belongs to, while both last. Whoever ends one of them waits
    /// until the transaction is done.
    pub(crate) async fn role_by_key(&mut self, id: KeyId) -> Result<Option<Role>> {
        let found: Option<(String, bool)> = sqlx::query_as(
            "SELECT r.key::text, k.read_only FROM keys k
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
        let role = |(name, read_only): (String, _)| Ok(within_key(role(&name)?, read_only));
        found.map(role).transpose()
    }

    /// The key as it is judged when it is sent, for a change that waited meanwhile.
    pub(crate) async fn key_row_of(&mut self, id: KeyId) -> Result<Option<KeyRow>> {
        let rows = sqlx::query(select_key_rows!("AND k.id = $2"))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_all(self.connection())
            .await?;
        Ok(self.with_makers(&rows).await?.pop().map(|(key, _)| key))
    }

    /// The keys with what each of them does now.
    async fn with_does(&mut self, mut keys: Vec<Key>) -> Result<Vec<Key>> {
        let now = OffsetDateTime::now_utc();
        let rows = sqlx::query(select_key_rows!("AND k.id = ANY($2)"))
            .bind(self.organization())
            .bind(each(&keys, |key| key.id.as_uuid()))
            .fetch_all(self.connection())
            .await?;
        let rows = self.with_makers(&rows).await?;
        let does: HashMap<_, _> = rows
            .iter()
            .map(|(key, _)| (key.id, does(key, now)))
            .collect();
        for key in &mut keys {
            key.does = does.get(&key.id).copied().flatten();
        }
        Ok(keys)
    }

    /// Those with these ids.
    pub(crate) async fn keys_by_id(&mut self, ids: &[KeyId]) -> Result<Vec<Key>> {
        let rows = sqlx::query(select_keys!("AND k.id = ANY($2) ORDER BY k.id"))
            .bind(self.organization())
            .bind(each(ids, |id| id.as_uuid()))
            .fetch_all(self.connection())
            .await?;
        self.with_does(rows.iter().map(read).collect::<Result<_>>()?)
            .await
    }

    pub(crate) async fn keys(&mut self, page: Page<KeyId>) -> Result<Listed<Key>> {
        let rows = sqlx::query(select_keys!(
            "AND ($2::uuid IS NULL OR k.id > $2) ORDER BY k.id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(KeyId::as_uuid))
        .bind(rows_of(&page))
        .fetch_all(self.connection())
        .await?;
        let listed = listed(rows, page.limit, read)?;
        Ok(Listed {
            items: self.with_does(listed.items).await?,
            ..listed
        })
    }

    pub(crate) async fn key(&mut self, id: KeyId) -> Result<Key> {
        let row = sqlx::query(select_keys!("AND k.id = $2"))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        let key = read(&row.ok_or(missing(Thing::Key))?)?;
        let key = self.with_does(vec![key]).await?.pop();
        key.ok_or(missing(Thing::Key))
    }

    /// The one of an agent's keys that says what it can do, as in the list. `keys` has all of its own that work.
    pub(crate) async fn key_of_agent(&mut self, agent: AgentId, keys: &[Key]) -> Result<Key> {
        if let Some(most) = does_most(keys.iter().filter(|key| key.agent.id == agent)) {
            return Ok(most.clone());
        }
        // It is made with one, and none is ever removed.
        let last = sqlx::query_scalar(
            "SELECT id FROM keys WHERE organization_id = $1 AND agent_id = $2 ORDER BY id DESC LIMIT 1",
        )
        .bind(self.organization())
        .bind(agent.as_uuid())
        .fetch_one(self.connection())
        .await?;
        self.key(KeyId::from_uuid(last)).await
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

    /// Agents by name, each with the key that says what it can do.
    pub(crate) async fn agents(
        &mut self,
        filter: &AgentFilter,
        page: &Page<ByName>,
        now: OffsetDateTime,
    ) -> Result<Sorted<AgentListed>> {
        let words = filter.search.as_ref().map(|words| words.0.as_slice());
        let total = sqlx::query_scalar(concat!(
            "SELECT count(*) FROM agents a WHERE a.organization_id = $1 AND ",
            agents_like!()
        ))
        .bind(self.organization())
        .bind(filter.ended)
        .bind(words)
        .fetch_one(self.connection())
        .await?;
        let after = page.after.as_ref();
        // Whatever Postgres takes the tables to be, it goes through the keys once and not for each agent.
        let rows = sqlx::query(concat!(
            "WITH page AS MATERIALIZED (
                SELECT a.id, a.name::text COLLATE \"C\" AS name_key, a.role_id, a.created_at, a.ended_at
                FROM agents a WHERE a.organization_id = $1 AND ",
            agents_like!(),
            " AND ($4::text IS NULL OR (a.name::text COLLATE \"C\", a.id) > ($4, $5))
                ORDER BY name_key, a.id LIMIT $6),
            own AS MATERIALIZED (
                SELECT k.agent_id, (array_agg(k.id ORDER BY k.id))[1] AS first,
                    (array_agg(k.id ORDER BY k.id DESC))[1] AS last,
                    array_agg(k.id) FILTER (WHERE k.ended_at IS NULL AND k.expires_at > $7) AS work,
                    max(k.last_used_at) AS last_used_at
                FROM keys k WHERE k.organization_id = $1 AND k.agent_id = ANY (ARRAY(SELECT id FROM page))
                GROUP BY k.agent_id)
            SELECT p.id, p.name_key, '' AS address_key, p.created_at, p.ended_at, r.key::text AS role,
                k.first, k.last, k.last_used_at,
                CASE WHEN p.ended_at IS NULL THEN coalesce(k.work, '{}') ELSE '{}' END AS work
            FROM page p JOIN own k ON k.agent_id = p.id
            CROSS JOIN LATERAL (SELECT * FROM roles
                WHERE id = p.role_id AND organization_id = $1 OFFSET 0) r
            ORDER BY p.name_key, p.id"
        ))
        .bind(self.organization())
        .bind(filter.ended)
        .bind(words)
        .bind(after.map(|after| &after.name))
        .bind(after.map(|after| after.id))
        .bind(rows_of(page))
        .bind(now)
        .fetch_all(self.connection())
        .await?;
        let found = sorted(rows, page.limit, total, AgentRow::read)?;
        let ids = found.items.iter().flat_map(AgentRow::keys);
        let ids: BTreeSet<KeyId> = ids.collect();
        let ids: Vec<_> = ids.into_iter().collect();
        let keys = self.keys_by_id(&ids).await?;
        let keys: HashMap<_, _> = keys.into_iter().map(|key| (key.id, key)).collect();
        let items = found.items.into_iter();
        Ok(Sorted {
            items: items.map(|row| row.with(&keys)).collect::<Result<_>>()?,
            next: found.next,
            total: found.total,
        })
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
        new: &NewKey,
        apps: Option<&[Mention<AppId>]>,
        expires_at: OffsetDateTime,
    ) -> Result<()> {
        let with = match by.through() {
            Through::Key(key) => Some(key.as_uuid()),
            Through::Session { .. } | Through::Machine => None,
        };
        let mut outside = Vec::new();
        let said_yes = self.watched.allowed_through();
        for through in [Some(by.through()), said_yes].into_iter().flatten() {
            if let Through::Session { person, session } = through {
                outside.extend(self.outside_logins_of(person, session).await?);
            }
        }
        let (membership, maker) = match by.actor() {
            Actor::Person(id) => (Some(id.as_uuid()), None),
            Actor::Agent(id) => (None, Some(id.as_uuid())),
            Actor::Operator | Actor::System => (None, None),
        };
        sqlx::query(
            "INSERT INTO keys (organization_id, id, agent_id, hash, expires_at,
                made_by_membership, made_by_agent, goes_back_to, outside_logins, read_only,
                only_named_apps)
            SELECT $1, $2, $3, $4, $5, $6, $7, coalesce(own.made_by_membership, own.goes_back_to),
                ARRAY(SELECT DISTINCT unnest(own.outside_logins || $9)), $10, $11
            FROM (SELECT) one LEFT JOIN keys own ON own.organization_id = $1 AND own.id = $8",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(agent.as_uuid())
        .bind(new.hash.as_slice())
        .bind(expires_at)
        .bind(membership)
        .bind(maker)
        .bind(with)
        .bind(outside)
        .bind(new.read_only)
        .bind(apps.is_some())
        .execute(self.connection())
        .await?;
        let Some(apps) = apps else { return Ok(()) };
        sqlx::query(
            "INSERT INTO key_apps (organization_id, key_id, app_id)
            SELECT DISTINCT $1::uuid, $2::uuid, app FROM unnest($3::uuid[]) AS app",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(each(apps, |app| app.id.as_uuid()))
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
    use aws_lc_rs::digest::{SHA256, digest};
    use hallkeep_core::{
        Acting, ApprovalFilter, Approvals, EntryFilter, KeyRefused, Maker, Management, NewKey,
        Plans, decide_key,
    };
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::{Fixture, begun};

    fn first<Id>() -> Page<Id> {
        Page {
            after: None,
            limit: 50,
        }
    }

    /// Whose word a key is on is one person. Each request with a key looks them up, and so do the log and the
    /// pages of keys and of what waits: nobody else in the organization is read for it.
    #[tokio::test]
    async fn whose_word_a_key_is_on_is_found_without_reading_everybody() {
        const OTHERS: usize = 2_000;
        let mut wrong = Vec::new();
        for (rows, pages, of_indexes) in [(0, 0, 2), (3, 500, 1), (1_000, 5_000, 5_000)] {
            let mut fixture = Fixture::create().await;
            let (org, admin) = (fixture.a.organization, fixture.a.admin.membership);
            let sql = format!(
                "SET session_replication_role = replica;
                INSERT INTO people (id, name)
                    SELECT md5('person ' || n)::uuid, 'Many' FROM generate_series(1, {OTHERS}) n;
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                    SELECT md5('member ' || n)::uuid, '{org}', md5('person ' || n)::uuid, 'Many',
                        'many-' || n || '@example.com' FROM generate_series(1, {OTHERS}) n;
                CREATE TABLE public.key AS SELECT * FROM keys WHERE organization_id = '{org}' LIMIT 1;
                CREATE TABLE public.waits AS SELECT * FROM approvals WHERE organization_id = '{org}' LIMIT 1;
                DELETE FROM approvals WHERE organization_id = '{org}';
                INSERT INTO keys SELECT (jsonb_populate_record(k, jsonb_build_object('id', md5('key ' || n)::uuid,
                        'hash', sha256(n::text::bytea), 'made_by_membership', '{admin}', 'made_by_agent', NULL,
                        'goes_back_to', NULL))).* FROM public.key k, generate_series(1, 5) n;
                INSERT INTO approvals SELECT (jsonb_populate_record(w, jsonb_build_object('id', gen_random_uuid(),
                        'key_id', md5('key ' || n)::uuid, 'request_hash', sha256(n::text::bytea)))).*
                    FROM public.waits w, generate_series(1, 5) n;
                INSERT INTO audit_log (id, organization_id, kind, actor, key_id)
                    SELECT gen_random_uuid(), '{org}', 'mail_settings_removed', 'agent', md5('key ' || n)::uuid
                    FROM generate_series(1, 5) n"
            );
            fixture.database.run(sql).await;
            fixture.count_as(rows, pages, of_indexes).await;
            let now = OffsetDateTime::now_utc();
            let hash = digest(&SHA256, b"1").as_ref().try_into().unwrap();
            for (name, most) in [
                ("a request", 100),
                ("its keys", 200),
                ("the log", 200),
                ("what waits", 200),
                // This one is about everybody, but no more than once.
                ("a file of all", 3 * OTHERS),
            ] {
                let before = fixture.all_read_of("memberships").await;
                let store = &fixture.store;
                let by = &Acting::operator(org);
                match name {
                    "a request" => {
                        let key = store.key_row(hash).await.unwrap().unwrap();
                        assert!(key.role_now().is_some());
                    }
                    "its keys" => {
                        let keys = store.keys(by, first()).await.unwrap().items;
                        let of_admin = |key: &&Key| matches!(&key.made_by, Maker::Person(who) if who.id == admin);
                        assert_eq!(keys.iter().filter(of_admin).count(), 5);
                    }
                    "the log" => {
                        let all = EntryFilter::default();
                        let entries = store.entries(by, &all, first()).await.unwrap().items;
                        let on_word = entries.iter().filter(|one| one.on_word_of.is_some());
                        assert_eq!(on_word.count(), 5);
                    }
                    "what waits" => {
                        let all = ApprovalFilter::default();
                        let waits = store.approvals(by, all, first(), now).await.unwrap().items;
                        assert_eq!(waits.len(), 5);
                        assert!(waits.iter().all(|one| one.on_word_of.is_some()));
                    }
                    _ => assert!(store.setup(by).await.unwrap().people.len() > OTHERS),
                }
                let read = fixture.all_read_of("memberships").await - before;
                if read >= most {
                    wrong.push(format!(
                        "{name}, {rows} rows on {pages} pages, {of_indexes} of indexes: {read}"
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Whoever sends a key that has ended waits with those who made theirs up.
    #[tokio::test]
    async fn a_key_is_known_for_as_long_as_it_works() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let hash = [1; 32];
        let new = NewKey {
            agent: "agent".to_owned(),
            role: Some(Role::Admin),
            read_only: false,
            apps: None,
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

        assert_eq!(does(&key, now), Some(Role::Admin));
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
            assert_eq!(does(&key, now), None);
        }
        for (maker, may) in [(Some(Role::Member), Some(Role::Member)), (None, None)] {
            let makers = vec![Some(Role::Owner), maker];
            assert_eq!(
                does(
                    &KeyRow {
                        makers,
                        ..key.clone()
                    },
                    now
                ),
                may
            );
        }
    }

    /// Whoever stole a thousand keys, or made and ended them, still has them after all were ended.
    #[tokio::test]
    async fn keys_that_work_no_more_are_looked_up_like_made_up_ones() {
        const KEYS: usize = 1000;
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let hash = |kind: u8, number: usize| {
            let mut hash = [kind; 32];
            hash[..8].copy_from_slice(&number.to_be_bytes());
            hash
        };
        let made = |kind: u8, side: &crate::testing::Side, more: &str, values: &str| {
            format!(
                "INSERT INTO keys (id, organization_id, agent_id, hash, expires_at{more})
                SELECT gen_random_uuid(), '{}', '{}',
                    int8send(number) || decode(repeat('0{kind}', 24), 'hex'), {values}
                FROM generate_series(0, {KEYS} - 1) AS number;",
                side.organization, side.agent
            )
        };
        let later = "now() + interval '1 day'";
        let member = |id| format!("{later}, '{id}'");
        let by = ", made_by_membership";
        fixture
            .database
            .run(
                made(1, a, ", ended_at", &format!("{later}, now()"))
                    + &made(2, a, "", "now()")
                    + &made(3, a, by, &member(a.ended.membership))
                    + &made(4, a, by, &member(a.member.membership))
                    + &made(5, b, "", later)
                    + &made(6, a, by, &member(a.shared.membership)),
            )
            .await;
        let gone = format!(
            // One was disabled, and one left and came back.
            "UPDATE people SET disabled_at = now() WHERE id = '{}';
            UPDATE memberships SET last_ended_at = now() WHERE id = '{}';
            UPDATE agents SET ended_at = now() WHERE id = '{}'",
            a.member.person.as_uuid(),
            a.shared.membership,
            b.agent
        );
        fixture.database.run(gone).await;

        for (kind, why) in [
            (0, KeyRefused::Unknown),
            (1, KeyRefused::Ended),
            (2, KeyRefused::Expired),
            (3, KeyRefused::MakerGone),
            (4, KeyRefused::MakerGone),
            (5, KeyRefused::Ended),
            (6, KeyRefused::MakerGone),
        ] {
            let before = begun(&fixture.store);
            let mut all = JoinSet::new();
            for number in 0..KEYS {
                let (store, hash) = (fixture.store.clone(), hash(kind, number));
                all.spawn(async move { decide_key(&store, hash, OffsetDateTime::now_utc()).await });
            }
            for told in all.join_all().await {
                assert_eq!(told, Ok(Err(why)), "{kind}");
            }
            let asked = begun(&fixture.store) - before;
            assert!((1..20).contains(&asked), "{kind}: {asked} for {KEYS}");
        }
        assert!(fixture.store.known.keys().is_empty());
    }

    /// They all wait in the line of their organization with it, and the first who is told is enough.
    #[tokio::test]
    async fn a_key_that_ends_while_many_wait_with_it_is_looked_up_once() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let new = NewKey {
            agent: "agent".to_owned(),
            role: Some(Role::Admin),
            read_only: false,
            apps: None,
            expires_at: now + time::Duration::DAY,
            may_end_sooner: false,
            hash: [1; 32],
        };
        let by = Acting::operator(fixture.a.organization);
        store.add_key(&by, &new, None, now).await.unwrap();
        let key = store.key_row(new.hash).await.unwrap().unwrap();
        // By another copy of the program, so this one does not know.
        let end = format!("UPDATE keys SET ended_at = now() WHERE id = '{}'", key.id);
        fixture.database.run(end).await;
        let before = begun(store);
        let mut all = JoinSet::new();
        // As much as one key may have waiting.
        for _ in 0..150 {
            let store = store.clone();
            all.spawn(async move { store.key_row([1; 32]).await });
        }
        for found in all.join_all().await {
            assert!(found.unwrap().unwrap().ended_at.is_some());
        }
        let asked = begun(store) - before;
        assert!((1..20).contains(&asked), "{asked}");
    }

    #[test]
    fn only_so_many_keys_are_known() {
        let known = Known::default();
        let key = KeyRow {
            id: KeyId::new(),
            expires_at: OffsetDateTime::now_utc() + time::Duration::DAY,
            ended_at: None,
            organization: OrganizationId::new(),
            agent: AgentId::new(),
            role: Role::Admin,
            read_only: false,
            agent_ended_at: None,
            makers: Vec::new(),
        };
        let hash = |number: usize| {
            let mut hash = [0; 32];
            hash[..8].copy_from_slice(&number.to_be_bytes());
            hash
        };
        for number in 1..=Known::MOST {
            known.learn(hash(number), Some(&key));
        }
        assert_eq!(known.keys().len(), Known::MOST);
        let line = known.line(&hash(1)).map(|(id, _)| id);
        assert_eq!(line, Some(key.organization.as_uuid()));
        assert_eq!(known.line_of(&hash(1)).0, key.organization.as_uuid());
        assert_ne!(known.line_of(&[7; 32]).0, UNKNOWN_KEYS);
        known.learn(hash(0), Some(&key));
        assert_eq!(known.keys().len(), 1);
    }
}
