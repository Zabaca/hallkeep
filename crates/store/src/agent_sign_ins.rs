//! Agents that a person let in at a page, and the tokens that stand for their keys (ticket 17).

use std::collections::HashMap;

use hallkeep_core::{
    AGENT_CODE_LASTS, AGENT_SIGN_IN_LASTS, AGENT_TOKEN_LASTS, ASKED_TWICE_WITHIN, Acting, Actor,
    AgentCode, AgentId, AgentSignIns, AgentToken, AgentTokenRefused, AgentTokens, Event, Failure,
    Key, KeyId, LetIn, MOST_AGENT_SIGN_INS, MOST_KEYS, MembershipId, Named, NewAgentSignIn, NewKey,
    NotAllowed, OrganizationId, Permission, Through, most_for_agent,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;

use crate::Store;
use crate::error::Result;
use crate::keys::UNKNOWN_KEYS;
use crate::manage::each;
use crate::scope::{InOrganization, Mode, System, Tx};
use crate::turns::Caller;

impl AgentSignIns for Store {
    async fn let_in_before(
        &self,
        by: &Acting,
        client_id: &str,
        now: OffsetDateTime,
    ) -> Result<Vec<LetIn>> {
        let Actor::Person(member) = by.actor() else {
            return Ok(Vec::new());
        };
        self.read(by, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT a.id, s.created_at, k.last_used_at FROM agent_sign_ins s
                JOIN keys k ON k.organization_id = s.organization_id AND k.id = s.key_id
                JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
                WHERE k.organization_id = $1 AND k.made_by_membership = $2 AND s.client_id = $3
                    AND k.ended_at IS NULL AND a.ended_at IS NULL AND k.expires_at > $4
                ORDER BY s.created_at DESC, k.id DESC",
            )
            .bind(tx.organization())
            .bind(member.as_uuid())
            .bind(client_id)
            .bind(now)
            .fetch_all(tx.connection())
            .await?;
            let before = rows.iter().map(|row| {
                Ok(LetIn {
                    agent: AgentId::from_uuid(row.try_get("id")?),
                    at: row.try_get("created_at")?,
                    last_used_at: row.try_get("last_used_at")?,
                })
            });
            let before = before.collect::<Result<_>>()?;
            Ok((tx, before))
        })
        .await
    }

    async fn let_agent_in(
        &self,
        by: &Acting,
        new: &NewAgentSignIn,
        now: OffsetDateTime,
    ) -> Result<Key> {
        // A key would make itself another, past the change that waits when it asks for one.
        let (Through::Session { .. }, Actor::Person(member)) = (by.through(), by.actor()) else {
            return Err(NotAllowed::Permission.into());
        };
        // Whoever only reads here may let in an agent that does no more.
        self.change(by, Permission::Read, |mut tx, own| async move {
            if !own.reaches(new.role) || most_for_agent(new.role) != new.role {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            tx.make_room_for_agent(by, member, new, now).await?;
            let id = KeyId::new();
            let agent = Named {
                id: AgentId::new(),
                name: name_of(&new.agent, id),
            };
            let (all, _) = tx.working_keys(agent.id, now).await?;
            if all >= i64::from(MOST_KEYS) {
                return Err(Failure::TooManyKeys.into());
            }
            tx.create_agent(&agent, new.role).await?;
            let added = Event::AgentAdded {
                agent: agent.clone(),
                role: new.role,
                client_id: Some(new.client_id.clone()),
            };
            tx.record(by.actor(), &added).await?;
            let expires_at = (now + AGENT_SIGN_IN_LASTS).truncate_to_microsecond();
            let key = NewKey {
                agent: agent.name.clone(),
                role: Some(new.role),
                read_only: new.read_only,
                apps: None,
                expires_at,
                may_end_sooner: false,
                hash: new.key,
            };
            tx.create_key(id, agent.id, by, &key, None, expires_at)
                .await?;
            let made = Event::KeyMade {
                agent,
                key: id,
                expires_at,
                role: Some(new.role),
                read_only: new.read_only,
                apps: None,
                client_id: Some(new.client_id.clone()),
            };
            tx.record(by.actor(), &made).await?;
            sqlx::query(
                "INSERT INTO agent_sign_ins (organization_id, key_id, client_id, redirect_address,
                    code_challenge, created_at, code, code_ends_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .bind(&new.client_id)
            .bind(&new.redirect_address)
            .bind(&new.code_challenge)
            .bind(now)
            .bind(new.code.as_slice())
            .bind(now + AGENT_CODE_LASTS)
            .execute(tx.connection())
            .await?;
            let key = tx.key(id).await?;
            Ok((tx, key))
        })
        .await
    }

    async fn agent_code(
        &self,
        sent: AgentCode<'_>,
        tokens: AgentTokens,
        now: OffsetDateTime,
    ) -> Result<Result<(), AgentTokenRefused>> {
        self.held_by_agent(sent.code, |mut tx, row| async move {
            let is = |column: &str, sent: &str| Ok::<_, sqlx::Error>(row.text(column)? == sent);
            if !is("client_id", sent.client_id)? {
                return Ok((tx, Err(AgentTokenRefused::OtherProgram)));
            }
            if row.is_over(now)? {
                return Ok((tx, Err(AgentTokenRefused::Over)));
            }
            if row.time("code_used_at")?.is_some() {
                tx.end_agent_of(&row, now).await?;
                return Ok((tx, Err(AgentTokenRefused::UsedTwice)));
            }
            if row.time("code_ends_at")?.is_none_or(|end| end <= now) {
                return Ok((tx, Err(AgentTokenRefused::Over)));
            }
            if !is("redirect_address", sent.redirect_address)? {
                return Ok((tx, Err(AgentTokenRefused::RedirectAddress)));
            }
            if !is("code_challenge", sent.code_challenge)? {
                return Ok((tx, Err(AgentTokenRefused::Verifier)));
            }
            sqlx::query(
                "UPDATE agent_sign_ins SET code_used_at = $3, access = $4, access_ends_at = $5,
                    refresh = $6 WHERE organization_id = $1 AND key_id = $2",
            )
            .bind(tx.organization())
            .bind(row.key()?.as_uuid())
            .bind(now)
            .bind(tokens.access.as_slice())
            .bind(now + AGENT_TOKEN_LASTS)
            .bind(tokens.refresh.as_slice())
            .execute(tx.connection())
            .await?;
            Ok((tx, Ok(())))
        })
        .await
    }

    async fn refresh_agent(
        &self,
        refresh: [u8; 32],
        client_id: &str,
        access: [u8; 32],
        salt: [u8; 32],
        next: impl Fn(&[u8; 32]) -> [u8; 32] + Send + Sync,
        now: OffsetDateTime,
    ) -> Result<Result<[u8; 32], AgentTokenRefused>> {
        let next = &next;
        self.held_by_agent(refresh, |mut tx, row| async move {
            if row.text("client_id")? != client_id {
                return Ok((tx, Err(AgentTokenRefused::OtherProgram)));
            }
            if row.is_over(now)? {
                return Ok((tx, Err(AgentTokenRefused::Over)));
            }
            let is_newest: bool = row.0.try_get("is_newest")?;
            if !is_newest {
                // The answer may have been lost, or two copies of the program asked at once.
                let salt: Option<[u8; 32]> = row.0.try_get("salt")?;
                let lately = row
                    .time("refreshed_at")?
                    .is_some_and(|at| now - at < ASKED_TWICE_WITHIN);
                let Some(salt) = salt.filter(|_| lately) else {
                    tx.end_agent_of(&row, now).await?;
                    return Ok((tx, Err(AgentTokenRefused::UsedTwice)));
                };
                tx.give_agent_token(&row, access, now).await?;
                return Ok((tx, Ok(salt)));
            }
            tx.give_agent_token(&row, access, now).await?;
            sqlx::query(
                "UPDATE agent_sign_ins SET refresh_before = refresh, refresh = $3,
                    refreshed_at = $4, salt = $5 WHERE organization_id = $1 AND key_id = $2",
            )
            .bind(tx.organization())
            .bind(row.key()?.as_uuid())
            .bind(next(&salt).as_slice())
            .bind(now)
            .bind(salt.as_slice())
            .execute(tx.connection())
            .await?;
            Ok((tx, Ok(salt)))
        })
        .await
    }

    async fn key_of_token(
        &self,
        access: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<AgentToken>> {
        // Anyone can make one up, so all that are asked for at this moment are looked up together.
        let found = self.together(
            |store| &store.pages.agent_tokens,
            access,
            Self::agent_tokens,
        );
        // Whether the key works is judged with each request that is made with it.
        Ok(found.await?.map(|(key, ends)| {
            if now < ends {
                AgentToken::Works(key)
            } else {
                AgentToken::RanOut
            }
        }))
    }
}

/// The name of an agent, with something added that makes it the only one.
fn name_of(program: &str, id: KeyId) -> String {
    let id = id.as_uuid().simple().to_string();
    let end = id.get(id.len().saturating_sub(6)..).unwrap_or_default();
    format!("{program}-{end}")
}

/// A sign-in of an agent, held until the transaction is done.
struct Held(PgRow);

impl Held {
    fn text(&self, column: &str) -> Result<&str, sqlx::Error> {
        self.0.try_get(column)
    }

    fn time(&self, column: &str) -> Result<Option<OffsetDateTime>, sqlx::Error> {
        self.0.try_get(column)
    }

    fn key(&self) -> Result<KeyId, sqlx::Error> {
        Ok(KeyId::from_uuid(self.0.try_get("key_id")?))
    }

    fn is_over(&self, now: OffsetDateTime) -> Result<bool, sqlx::Error> {
        let ended = self.time("ended_at")?.is_some();
        Ok(ended || self.time("expires_at")?.is_none_or(|end| end <= now))
    }
}

impl Store {
    /// Does something with the sign-in that a code or a refresh token belongs to. One that nobody has is
    /// looked up with all others, and holds up nobody.
    async fn held_by_agent<T, W, F>(
        &self,
        hash: [u8; 32],
        work: W,
    ) -> Result<Result<T, AgentTokenRefused>>
    where
        W: Fn(Tx<InOrganization>, Held) -> F,
        F: Future<Output = Result<(Tx<InOrganization>, Result<T, AgentTokenRefused>)>>,
    {
        let found = self.together(|store| &store.pages.agent_codes, hash, Self::agent_codes);
        let Some(organization) = found.await? else {
            return Ok(Err(AgentTokenRefused::Unknown));
        };
        let work = &work;
        self.in_organization(organization, |mut tx| async move {
            let row = sqlx::query(
                "SELECT s.key_id, s.client_id, s.redirect_address, s.code_challenge, s.code_ends_at,
                    s.code_used_at, s.refreshed_at, s.salt, s.refresh IS NOT DISTINCT FROM $2 AS is_newest,
                    k.expires_at, least(k.ended_at, a.ended_at) AS ended_at
                FROM agent_sign_ins s
                JOIN keys k ON k.organization_id = s.organization_id AND k.id = s.key_id
                JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
                WHERE s.organization_id = $1
                    AND (s.code = $2 OR s.refresh = $2 OR s.refresh_before = $2)
                FOR NO KEY UPDATE OF s",
            )
            .bind(tx.organization())
            .bind(hash.as_slice())
            .fetch_optional(tx.connection())
            .await?;
            match row {
                Some(row) => work(tx, Held(row)).await,
                // It was exchanged twice since it was found.
                None => Ok((tx, Err(AgentTokenRefused::Unknown))),
            }
        })
        .await
    }

    async fn agent_codes(self, hashes: Vec<[u8; 32]>) -> Result<HashMap<[u8; 32], OrganizationId>> {
        let found = self.found_by_agents(
            "SELECT hash::bytea, organization_id FROM agent_sign_ins,
                LATERAL (VALUES (code), (refresh), (refresh_before)) AS held (hash)
            WHERE code = ANY($1) OR refresh = ANY($1) OR refresh_before = ANY($1)",
            hashes,
            |row| Ok(OrganizationId::from_uuid(row.try_get("organization_id")?)),
        );
        found.await
    }

    async fn agent_tokens(
        self,
        hashes: Vec<[u8; 32]>,
    ) -> Result<HashMap<[u8; 32], ([u8; 32], OffsetDateTime)>> {
        let found = self.found_by_agents(
            "SELECT s.access::bytea AS hash, k.hash::bytea AS key, s.access_ends_at
            FROM agent_sign_ins s JOIN keys k ON k.id = s.key_id WHERE s.access = ANY($1)",
            hashes,
            |row| Ok((row.try_get("key")?, row.try_get("access_ends_at")?)),
        );
        found.await
    }

    async fn found_by_agents<T>(
        self,
        query: &'static str,
        hashes: Vec<[u8; 32]>,
        read: fn(&PgRow) -> Result<T, sqlx::Error>,
    ) -> Result<HashMap<[u8; 32], T>> {
        let (store, turn) = self.judge(UNKNOWN_KEYS, Some(Caller::Unknown)).await?;
        let hashes: &Vec<&[u8]> = &hashes.iter().map(|hash| &hash[..]).collect();
        let found = store.run(Mode::OneMoment, System::FindKey, |mut tx| async move {
            let rows = sqlx::query(query)
                .bind(hashes)
                .fetch_all(tx.connection())
                .await?;
            let mut found = HashMap::new();
            for row in &rows {
                if let Some(hash) = row.try_get::<Option<[u8; 32]>, _>("hash")? {
                    found.insert(hash, read(row)?);
                }
            }
            Ok((tx, found))
        });
        let found = found.await;
        turn.done();
        found
    }
}

impl Tx<InOrganization> {
    /// Makes room for one more of this person's: those of the same program that they chose end, and the
    /// oldest when there are too many.
    async fn make_room_for_agent(
        &mut self,
        by: &Acting,
        member: MembershipId,
        new: &NewAgentSignIn,
        now: OffsetDateTime,
    ) -> Result<()> {
        let over = sqlx::query(
            "SELECT a.id, a.name::text, chosen FROM (
                SELECT k.agent_id, s.client_id = $4 AND k.agent_id = ANY($6) AS chosen,
                    row_number() OVER (ORDER BY s.client_id = $4 AND k.agent_id = ANY($6),
                        s.created_at DESC, k.id DESC) AS place
                FROM agent_sign_ins s
                JOIN keys k ON k.organization_id = s.organization_id AND k.id = s.key_id
                JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
                WHERE k.organization_id = $1 AND k.made_by_membership = $2 AND k.ended_at IS NULL
                    AND a.ended_at IS NULL AND k.expires_at > $3) AS theirs
            JOIN agents a ON a.organization_id = $1 AND a.id = agent_id
            WHERE chosen OR place >= $5",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .bind(now)
        .bind(&new.client_id)
        .bind(i64::from(MOST_AGENT_SIGN_INS))
        .bind(each(&new.ends, |agent| agent.as_uuid()))
        .fetch_all(self.connection())
        .await?;
        for row in over {
            let agent = Named {
                id: AgentId::from_uuid(row.try_get("id")?),
                name: row.try_get("name")?,
            };
            let chosen: bool = row.try_get("chosen")?;
            let by = if chosen { by.actor() } else { Actor::System };
            self.end_agent_with(by, &agent, now).await?;
        }
        Ok(())
    }

    async fn end_agent_of(&mut self, held: &Held, now: OffsetDateTime) -> Result<()> {
        let agent = self.key(held.key()?).await?.agent;
        self.end_agent_with(Actor::System, &agent, now).await
    }

    async fn give_agent_token(
        &mut self,
        held: &Held,
        access: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE agent_sign_ins SET access = $3, access_ends_at = $4
            WHERE organization_id = $1 AND key_id = $2",
        )
        .bind(self.organization())
        .bind(held.key()?.as_uuid())
        .bind(access.as_slice())
        .bind(now + AGENT_TOKEN_LASTS)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

impl Tx<System> {
    /// Those that were for a program that lost its answer, and whose half minute is over.
    pub(crate) async fn forget_salts_of_agents(&mut self, since: OffsetDateTime) -> Result<u64> {
        let forgotten = sqlx::query(
            "UPDATE agent_sign_ins SET salt = NULL WHERE key_id = ANY (ARRAY(
                SELECT key_id FROM agent_sign_ins WHERE salt IS NOT NULL AND refreshed_at <= $1
                ORDER BY refreshed_at LIMIT 10000 FOR NO KEY UPDATE SKIP LOCKED))",
        )
        .bind(since)
        .execute(self.connection())
        .await?;
        Ok(forgotten.rows_affected())
    }
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests {
    use hallkeep_core::{KeyStorage, Management, Role, decide_key};
    use time::Duration;
    use uuid::Uuid;

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::{agent, inside};
    use crate::testing::Fixture;

    const PROGRAM: &str = "https://claude.example.com/client";
    const OTHER: &str = "https://other.example.com/client";
    const BACK: &str = "http://127.0.0.1/callback";

    fn new(role: Role, number: u8) -> NewAgentSignIn {
        NewAgentSignIn {
            agent: "claude".to_owned(),
            role,
            read_only: false,
            client_id: PROGRAM.to_owned(),
            redirect_address: BACK.to_owned(),
            code_challenge: "c".repeat(43),
            code: [number; 32],
            key: [number + 100; 32],
            ends: Vec::new(),
        }
    }

    fn code(number: u8, challenge: &str) -> AgentCode<'_> {
        AgentCode {
            code: [number; 32],
            client_id: PROGRAM,
            redirect_address: BACK,
            code_challenge: challenge,
        }
    }

    fn tokens(number: u8) -> AgentTokens {
        AgentTokens {
            access: [number; 32],
            refresh: [number + 1; 32],
        }
    }

    async fn state(fixture: &Fixture, column: &str) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(({column})::text, ' ' ORDER BY k.created_at, k.id), '')
            FROM keys k JOIN agent_sign_ins s ON s.key_id = k.id AND s.client_id = '{PROGRAM}'"
        );
        fixture.database.value(sql).await
    }

    /// This part's share of the changes that [`crate::changes`] makes.
    pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
        let (store, by) = (walk.store, walk.by);
        let new = new(Role::Auditor, 1);
        let done = store
            .let_agent_in(by, &new, OffsetDateTime::now_utc())
            .await;
        walk.did("let_agent_in", done).await;
    }

    #[tokio::test]
    async fn a_person_lets_an_agent_in_up_to_their_own_role_and_never_as_an_owner() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let give = |member: Uuid, role: Uuid| {
            format!(
                "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                VALUES ('{}', '{member}', '{role}')",
                a.organization
            )
        };
        let admin = inside(store, a, &a.admin).await;
        let member = inside(store, a, &a.member).await;
        let too_much = |error| matches!(error, Error::NotAllowed(NotAllowed::AboveOwnRole));
        let may_not = |error| matches!(error, Error::NotAllowed(NotAllowed::Permission));
        assert!(too_much(
            store
                .let_agent_in(&admin, &new(Role::Owner, 1), now)
                .await
                .unwrap_err()
        ));
        assert!(may_not(
            store
                .let_agent_in(&member, &new(Role::Member, 1), now)
                .await
                .unwrap_err()
        ));
        fixture
            .database
            .run(give(a.member.membership.as_uuid(), a.roles.owner.as_uuid()))
            .await;
        let owner = inside(store, a, &a.member).await;
        assert!(too_much(
            store
                .let_agent_in(&owner, &new(Role::Owner, 1), now)
                .await
                .unwrap_err()
        ));
        // Neither a key nor whoever is at the machine: there is nobody whom it could go back to.
        let (key, _) = agent(store, a, "ops", [9; 32]).await;
        for by in [key, Acting::operator(a.organization)] {
            assert!(may_not(
                store
                    .let_agent_in(&by, &new(Role::Auditor, 1), now)
                    .await
                    .unwrap_err()
            ));
        }
        let made = store
            .let_agent_in(&admin, &new(Role::Admin, 1), now)
            .await
            .unwrap();
        assert!(made.agent.name.starts_with("claude-"), "{made:?}");
        assert_eq!(
            (made.does, made.expires_at > now),
            (Some(Role::Admin), true)
        );
        // It goes back to them, so it does less as soon as they do.
        let by = decide_key(store, [101; 32], now).await.unwrap().unwrap();
        assert_eq!(by.actor(), Actor::Agent(made.agent.id));
        let lowered = "DELETE FROM membership_roles WHERE role_id IN (SELECT id FROM roles WHERE key = 'admin')";
        fixture.database.run(lowered).await;
        let by = decide_key(store, [101; 32], now).await.unwrap().unwrap();
        assert!(!by.may(Permission::Read));
    }

    #[tokio::test]
    async fn one_that_changes_something_takes_a_sign_in_from_the_last_minutes() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let old = "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '16 minutes'";
        fixture.database.run(old).await;
        let admin = inside(store, a, &a.admin).await;
        let refused = store.let_agent_in(&admin, &new(Role::Admin, 1), now).await;
        assert!(matches!(
            refused.unwrap_err(),
            Error::Management(Failure::Approval(
                hallkeep_core::ApprovalFailure::SignInAgain
            ))
        ));
        assert_eq!(state(&fixture, "k.id").await, "");
        let looks = NewAgentSignIn {
            read_only: true,
            ..new(Role::Admin, 1)
        };
        let made = store.let_agent_in(&admin, &looks, now).await.unwrap();
        assert_eq!(made.does, Some(Role::Auditor));
    }

    #[tokio::test]
    async fn a_code_gives_tokens_once_and_to_whom_it_was_for() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let admin = inside(store, a, &a.admin).await;
        store
            .let_agent_in(&admin, &new(Role::Admin, 1), now)
            .await
            .unwrap();
        let challenge = "c".repeat(43);
        let right = code(1, &challenge);
        let other = "d".repeat(43);
        for (sent, at, why) in [
            (code(2, &challenge), now, AgentTokenRefused::Unknown),
            (code(1, &other), now, AgentTokenRefused::Verifier),
            (
                AgentCode {
                    client_id: "https://other.example.com/",
                    ..right
                },
                now,
                AgentTokenRefused::OtherProgram,
            ),
            (
                AgentCode {
                    redirect_address: "http://127.0.0.1/other",
                    ..right
                },
                now,
                AgentTokenRefused::RedirectAddress,
            ),
            (right, now + AGENT_CODE_LASTS, AgentTokenRefused::Over),
        ] {
            assert_eq!(
                store.agent_code(sent, tokens(10), at).await.unwrap(),
                Err(why)
            );
        }
        assert_eq!(store.key_of_token([10; 32], now).await.unwrap(), None);
        assert_eq!(
            store.agent_code(right, tokens(10), now).await.unwrap(),
            Ok(())
        );
        assert_eq!(
            store.key_of_token([10; 32], now).await.unwrap(),
            Some(AgentToken::Works([101; 32]))
        );
        let later = now + AGENT_TOKEN_LASTS;
        assert_eq!(
            store.key_of_token([10; 32], later).await.unwrap(),
            Some(AgentToken::RanOut)
        );
        // What stands for the key is not the key, nor the other way round.
        assert!(decide_key(store, [10; 32], now).await.unwrap().is_err());
        assert_eq!(store.key_of_token([101; 32], now).await.unwrap(), None);

        // A second time somebody else has it, whoever that is.
        let again = store.agent_code(right, tokens(20), now).await.unwrap();
        assert_eq!(again, Err(AgentTokenRefused::UsedTwice));
        assert!(decide_key(store, [101; 32], now).await.unwrap().is_err());
        assert_eq!(state(&fixture, "k.ended_at IS NOT NULL").await, "true");
        let log = "SELECT string_agg(kind || ':' || actor, ' ' ORDER BY id) FROM audit_log
            WHERE kind LIKE 'key_%' OR kind LIKE 'agent_%'";
        let log = fixture.database.value(log).await;
        assert_eq!(log, "agent_added:person key_made:person agent_ended:system");
    }

    #[tokio::test]
    async fn a_refresh_token_is_used_once_and_a_lost_answer_can_be_asked_for_again() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let admin = inside(store, a, &a.admin).await;
        store
            .let_agent_in(&admin, &new(Role::Admin, 1), now)
            .await
            .unwrap();
        let challenge = "c".repeat(43);
        store
            .agent_code(code(1, &challenge), tokens(10), now)
            .await
            .unwrap()
            .unwrap();
        // The hash of the next is the salt, so that a test can tell which was given.
        let refresh = async |sent: u8, program: &str, access: u8, salt: u8, at| {
            let (sent, access, salt) = ([sent; 32], [access; 32], [salt; 32]);
            let given = store.refresh_agent(sent, program, access, salt, |salt| *salt, at);
            given.await.unwrap()
        };
        assert_eq!(
            refresh(11, "https://other.example.com/", 30, 31, now).await,
            Err(AgentTokenRefused::OtherProgram)
        );
        assert_eq!(refresh(11, PROGRAM, 30, 31, now).await, Ok([31; 32]));
        assert_eq!(store.key_of_token([10; 32], now).await.unwrap(), None);
        assert_eq!(
            store.key_of_token([30; 32], now).await.unwrap(),
            Some(AgentToken::Works([101; 32]))
        );
        // Asked again at once it gets the same, with an access token that works.
        let soon = now + ASKED_TWICE_WITHIN - Duration::SECOND;
        assert_eq!(refresh(11, PROGRAM, 40, 41, soon).await, Ok([31; 32]));
        assert_eq!(
            store.key_of_token([40; 32], soon).await.unwrap(),
            Some(AgentToken::Works([101; 32]))
        );
        assert_eq!(refresh(31, PROGRAM, 50, 51, soon).await, Ok([51; 32]));
        // Two before is nobody's any more, and one before ends all of it.
        assert_eq!(
            refresh(11, PROGRAM, 60, 61, soon).await,
            Err(AgentTokenRefused::Unknown)
        );
        let late = soon + ASKED_TWICE_WITHIN;
        assert_eq!(
            refresh(31, PROGRAM, 60, 61, late).await,
            Err(AgentTokenRefused::UsedTwice)
        );
        assert_eq!(
            refresh(51, PROGRAM, 60, 61, late).await,
            Err(AgentTokenRefused::Over)
        );
        assert!(decide_key(store, [101; 32], now).await.unwrap().is_err());
    }

    #[tokio::test]
    async fn an_agent_that_ended_gets_no_more_tokens() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let admin = inside(store, a, &a.admin).await;
        let challenge = "c".repeat(43);
        for number in [1, 2] {
            let one = NewAgentSignIn {
                client_id: if number == 1 { PROGRAM } else { OTHER }.to_owned(),
                ..new(Role::Admin, number)
            };
            store.let_agent_in(&admin, &one, now).await.unwrap();
        }
        let first = tokens(10);
        store
            .agent_code(code(1, &challenge), first, now)
            .await
            .unwrap()
            .unwrap();
        let by = decide_key(store, [101; 32], now).await.unwrap().unwrap();
        let Actor::Agent(id) = by.actor() else {
            panic!("{by:?}")
        };
        let end = format!("UPDATE agents SET ended_at = now() WHERE id = '{id}'");
        fixture.database.run(end).await;
        let second = store.key_row([102; 32]).await.unwrap().unwrap();
        store.end_key(&admin, second.id, now).await.unwrap();
        let refreshed = store.refresh_agent(
            first.refresh,
            PROGRAM,
            [30; 32],
            [31; 32],
            |salt| *salt,
            now,
        );
        assert_eq!(refreshed.await.unwrap(), Err(AgentTokenRefused::Over));
        let given = store
            .agent_code(
                AgentCode {
                    client_id: OTHER,
                    ..code(2, &challenge)
                },
                tokens(20),
                now,
            )
            .await
            .unwrap();
        assert_eq!(given, Err(AgentTokenRefused::Over));
    }

    #[tokio::test]
    async fn the_oldest_of_a_person_makes_room_for_the_newest() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let admin = inside(store, a, &a.admin).await;
        for number in 0..12 {
            let at = now + Duration::seconds(number.into());
            store
                .let_agent_in(&admin, &new(Role::Auditor, number), at)
                .await
                .unwrap();
        }
        let ended = "SELECT string_agg(get_byte(s.code, 0)::text, ' ' ORDER BY s.created_at)
            FROM agent_sign_ins s JOIN keys k ON k.id = s.key_id WHERE k.ended_at IS NOT NULL
                AND s.client_id LIKE 'https://claude%'";
        assert_eq!(fixture.database.value(ended).await, "0 1");
    }

    /// The same program on another computer goes on, unless whoever lets it in ends it. Nobody ends one of
    /// somebody else, or of another program, by naming it.
    #[tokio::test]
    async fn the_one_from_before_ends_when_it_is_chosen_and_only_then() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let admin = inside(store, a, &a.admin).await;
        let other = NewAgentSignIn {
            client_id: OTHER.to_owned(),
            ..new(Role::Auditor, 1)
        };
        let other = store.let_agent_in(&admin, &other, now).await.unwrap();
        let (stranger, _) = agent(store, a, "ops", [9; 32]).await;
        let Actor::Agent(stranger) = stranger.actor() else {
            panic!("{stranger:?}")
        };
        let first = store
            .let_agent_in(&admin, &new(Role::Auditor, 2), now)
            .await;
        let first = first.unwrap();
        let before = async || {
            let before = store.let_in_before(&admin, PROGRAM, now).await.unwrap();
            before.into_iter().map(|one| one.agent).collect::<Vec<_>>()
        };
        let later = now + Duration::SECOND;
        let second = store
            .let_agent_in(&admin, &new(Role::Auditor, 3), later)
            .await;
        let second = second.unwrap();
        assert_eq!(before().await, [second.agent.id, first.agent.id]);
        let third = NewAgentSignIn {
            ends: vec![first.agent.id, other.agent.id, stranger],
            ..new(Role::Auditor, 4)
        };
        let later = now + Duration::seconds(2);
        let third = store.let_agent_in(&admin, &third, later).await.unwrap();
        assert_eq!(before().await, [third.agent.id, second.agent.id]);
        let others = store.let_in_before(&admin, OTHER, now).await.unwrap();
        assert_eq!(others.len(), 1);
        assert!(decide_key(store, [9; 32], now).await.unwrap().is_ok());
        assert!(decide_key(store, [102; 32], now).await.unwrap().is_err());
        let log =
            "SELECT count(*) || actor FROM audit_log WHERE kind = 'agent_ended' GROUP BY actor";
        assert_eq!(fixture.database.value(log).await, "1person");
    }

    #[tokio::test]
    async fn a_salt_goes_after_half_a_minute() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let admin = inside(store, a, &a.admin).await;
        store
            .let_agent_in(&admin, &new(Role::Admin, 1), now)
            .await
            .unwrap();
        let challenge = "c".repeat(43);
        store
            .agent_code(code(1, &challenge), tokens(10), now)
            .await
            .unwrap()
            .unwrap();
        let given = store.refresh_agent([11; 32], PROGRAM, [30; 32], [31; 32], |salt| *salt, now);
        given.await.unwrap().unwrap();
        for (after, there) in [(29, "true"), (51, "false")] {
            hallkeep_core::Tokens::forget_salts(store, now + Duration::seconds(after))
                .await
                .unwrap();
            assert_eq!(state(&fixture, "s.salt IS NOT NULL").await, there);
        }
    }
}
