//! What a database that was restored from a copy brings back to life, and its end (ticket 53, refusal R76).
//!
//! A copy has every sign-in, key, code and link as it was then, also what was used, ended or stolen since. Whoever runs
//! Hallkeep says so with one command before it serves anybody. All of it that can be made anew ends here, in one
//! transaction. What cannot, such as who has left since, is counted for them to look at: a copy does not know it.
//!
//! The tests have a list that says of every table what becomes of it, and are red when one is missing there.

use std::time::Duration;

use hallkeep_core::{Actor, EndedOrganization, Event, Mention, OrganizationId};
use sqlx::{AssertSqlSafe, Executor, FromRow};
use time::OffsetDateTime;
use tokio::time::sleep;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{Anywhere, AsPerson, InOrganization, System, Tx};
use crate::setup::SETUP_LOCK;

/// What came of saying that the database was restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restored {
    /// These are connected to the database and could serve, or hold what this needs. Nothing was changed.
    InUse(Vec<Connected>),
    /// Hallkeep was not set up when the copy was made, so nobody can have been let in.
    NotSetUp,
    /// It was said at that moment, and nothing has come to life or happened since. Nothing was changed.
    Before(OffsetDateTime),
    /// What would end. Nothing was changed.
    Would(Box<CameBack>),
    /// What ended.
    Now(Box<CameBack>),
}

/// A program that is connected to the database, with all its connections from one place.
#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct Connected {
    pub role: String,
    /// What the program calls itself, which can be nothing.
    pub program: String,
    /// None where Postgres does not tell this login, and so for `since`.
    pub came_from: Option<String>,
    /// The first of its connections.
    pub since: Option<OffsetDateTime>,
    pub connections: i64,
}

/// What a copy brought back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CameBack {
    /// The newest entry of a log, or when somebody was last there. None when there is neither.
    pub known_until: Option<OffsetDateTime>,
    pub sessions: u64,
    /// Sign-ins to apps, with their codes and refresh tokens.
    pub sign_ins: u64,
    /// Steps of a sign-in that was under way, and the codes and links that were sent for one.
    pub steps: u64,
    /// The codes that people keep for when they have lost their second step.
    pub recovery_codes: u64,
    pub keys: u64,
    pub invitations: u64,
    pub approvals: u64,
    /// Plans, and lists of who moves in, that were shown and could still be applied.
    pub plans: u64,
    /// Letters, and work in the accounts of apps, that waited.
    pub jobs: u64,
    /// Hallkeep's own, which every app trusts.
    pub signing_keys: u64,
    /// Those that have ended and are there still.
    pub ended: Vec<EndedOrganization>,
    /// Of those that have not ended, what only somebody who knows what happened since can judge.
    pub organizations: Vec<ToLookAt>,
}

/// What there is in one organization as the copy has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToLookAt {
    pub organization: Mention<OrganizationId>,
    pub members: u64,
    /// Whose date of leaving has come, so that they are ended as soon as Hallkeep serves.
    pub due_to_leave: u64,
    /// The agents whose keys ended now.
    pub agents: Vec<String>,
    /// The apps whose accounts Hallkeep looked after. It changes none until somebody has looked at what it would do.
    pub accounts_held: Vec<String>,
    /// The SHA-256 of the certificate that signs for apps with SAML, and since when it does.
    pub saml_certificate: Option<(String, OffsetDateTime)>,
    /// The logins by other servers that are on.
    pub outside_logins: Vec<String>,
    /// The apps with SAML, which know each person by a name or an address. What Hallkeep told them since is forgotten, so
    /// a name that went to somebody else, or was given for the first time, is free here or the first person's again.
    pub saml_apps: Vec<String>,
}

/// How long the command waits for whoever is connected to go, since a program that has just stopped can still be there.
const WAITS: Duration = Duration::from_millis(250);
const LOOKS: u32 = 12;

/// What is asked before somebody is let in, or something is done that ends here. Nobody reads any of it meanwhile.
const DECIDE: &str = "sessions, app_sessions, auth_codes, refresh_tokens, front_sessions, keys, agent_sign_ins,
    invitations, approvals, email_codes, first_steps, passkey_steps, pending_requests, outside_begun, recovery_links,
    second_steps, setup_links, plans, moves, provisioning, provisioning_previews, provisioning_steps, jobs, signing_keys";

/// What a letter that waited has in the place of an error.
pub(crate) const LETTER_LOST: &str = "The database was restored from a backup before this letter went out. Send the invitation again.";

/// The work that waits and is still done. To end a sign-in or to tell an app of it once more does no harm, and what
/// somebody asked for has to come to those who can say yes. All other is not: a letter or an account in an app can have
/// been seen to since the copy was made, and the link in a letter has ended.
const STILL_DONE: &str =
    "'tell_signed_out', 'end_sign_ins_to_app', 'end_sign_ins_of_session', 'pass_on_asking'";

impl Store {
    /// What this copy gave its connections as their name, which no other has.
    pub(crate) fn own_name(&self) -> String {
        let options = self.pool.connect_options();
        options
            .get_application_name()
            .unwrap_or_default()
            .to_owned()
    }

    /// Ends all that a copy of the database brought back and that can be made anew, or only counts it when `is_sure`
    /// says no. No copy of the program may be connected meanwhile: what is under way in one could outlast this.
    pub async fn restored(&self, is_sure: bool, now: OffsetDateTime) -> Result<Restored> {
        let own = &self.own_name();
        // Its own transaction, and not tried again once it has begun to wait.
        self.system(System::Operator, |mut tx| async move {
            // Whoever starts Hallkeep now waits behind this, and then finds all of it ended.
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(SETUP_LOCK)
                .execute(tx.connection())
                .await?;
            let others = tx.who_is_in_the_way(own, DECIDE).await?;
            if !others.is_empty() {
                return Ok((tx.give_up(), Restored::InUse(others)));
            }
            // Nobody waits for it, and a company can have many sign-ins.
            tx.connection()
                .execute("SET LOCAL statement_timeout = 0")
                .await?;
            let (tx, found, before) = tx.end_what_came_back(now).await?;
            let Some(found) = found else {
                return Ok((tx.give_up(), Restored::NotSetUp));
            };
            let found = Box::new(found);
            if let Some(before) = before.filter(|before| found.is_over_since(*before)) {
                return Ok((tx.give_up(), Restored::Before(before)));
            }
            if is_sure {
                Ok((tx, Restored::Now(found)))
            } else {
                Ok((tx.give_up(), Restored::Would(found)))
            }
        })
        .await
    }
}

impl CameBack {
    /// Whether nothing was alive and nothing has happened after that.
    fn is_over_since(&self, before: OffsetDateTime) -> bool {
        let alive = [
            self.sessions,
            self.sign_ins,
            self.steps,
            self.recovery_codes,
            self.keys,
            self.invitations,
            self.approvals,
            self.plans,
            self.jobs,
            self.signing_keys,
        ];
        alive == [0; 10] && self.known_until.is_none_or(|known| known <= before)
    }
}

impl Tx<System> {
    /// Takes the database for this alone, and gives nobody then. Otherwise whoever is in the way.
    ///
    /// Refused is only what may change Hallkeep's tables, whatever it calls itself: a Hallkeep from before had no name,
    /// and one can serve with another login than this one. Who can only read, as a monitor or the role that makes
    /// backups, lets nobody in. Nor does a `psql`. Whoever of them holds one of the tables is in the way all the same.
    ///
    /// The tables come first and the look after them. So whoever has read something of before is still connected, or is
    /// done and ended with the rest; and whoever connects later waits at the first table, and then reads that all is over.
    ///
    /// `hallkeep key-ring lost` asks the same with other tables.
    pub(crate) async fn who_is_in_the_way(
        &mut self,
        own: &str,
        tables: &str,
    ) -> Result<Vec<Connected>> {
        let mut others = Vec::new();
        for look in 0..LOOKS {
            if look > 0 {
                sleep(WAITS).await;
            }
            let has_all = self.takes_the_tables(tables).await?;
            others = self.who_else_is_connected(own, has_all).await?;
            if has_all && others.is_empty() {
                return Ok(others);
            }
        }
        if others.is_empty() {
            // Whoever held a table went in the last moment. They can just try again.
            return Err(Error::Busy);
        }
        Ok(others)
    }

    /// Without waiting, and all or none: in the way of a program that serves it would stop people for nothing.
    async fn takes_the_tables(&mut self, tables: &str) -> Result<bool> {
        let take = format!(
            "DO $$ BEGIN
                LOCK TABLE {tables} IN ACCESS EXCLUSIVE MODE NOWAIT;
                -- Written at the end. Who only reads the log is not in the way.
                LOCK TABLE audit_log, audit_log_about IN ROW EXCLUSIVE MODE NOWAIT;
                PERFORM set_config('hallkeep.alone', 'yes', true);
            EXCEPTION WHEN lock_not_available THEN
                PERFORM set_config('hallkeep.alone', 'no', true);
            END $$"
        );
        self.rows_changed(&take).await?;
        let alone = sqlx::query_scalar("SELECT current_setting('hallkeep.alone') = 'yes'");
        Ok(alone.fetch_one(self.connection()).await?)
    }

    /// Whoever may change what is in the tables. While somebody holds one of them, everybody: it is one of those.
    ///
    /// Its own connections are left out by `own`, their name. With another one in its place this cannot tell them
    /// from those of others, and is refused.
    pub(crate) async fn who_else_is_connected(
        &mut self,
        own: &str,
        has_all: bool,
    ) -> Result<Vec<Connected>> {
        let is_called: String = sqlx::query_scalar("SELECT current_setting('application_name')")
            .fetch_one(self.connection())
            .await?;
        if is_called != own {
            return Err(Error::Renamed);
        }
        let table: i64 = sqlx::query_scalar("SELECT 'sessions'::regclass::oid::int8")
            .fetch_one(self.connection())
            .await?;
        // The role that Hallkeep works as is not told from where its own login came, so this asks as the login. And a
        // transaction sees the same list each time, until it is told to look again.
        self.connection()
            .execute("SAVEPOINT looks; SET LOCAL ROLE NONE; SELECT pg_stat_clear_snapshot()")
            .await?;
        let others = sqlx::query_as(
            "SELECT usename::text AS role, coalesce(application_name, '') AS program,
                coalesce(host(client_addr), CASE WHEN backend_start IS NOT NULL THEN 'the same machine' END) AS came_from,
                min(backend_start) AS since, count(*) AS connections
            FROM pg_stat_activity
            WHERE datname = current_database() AND usename IS NOT NULL AND pid <> pg_backend_pid()
                AND coalesce(application_name, '') <> $3
                AND (NOT $1 OR coalesce(application_name, '') <> 'psql' AND EXISTS (
                    SELECT FROM pg_roles r WHERE pg_has_role(usesysid, r.oid, 'MEMBER')
                        AND has_table_privilege(r.oid, $2::int8::oid, 'UPDATE')))
            GROUP BY 1, 2, 3 ORDER BY since, 1, 2",
        )
        .bind(has_all)
        .bind(table)
        .bind(own)
        .fetch_all(self.connection())
        .await?;
        self.connection()
            .execute("ROLLBACK TO SAVEPOINT looks")
            .await?;
        Ok(others)
    }

    /// Also gives when this was done the last time. Nothing where there is no organization.
    async fn end_what_came_back(
        mut self,
        now: OffsetDateTime,
    ) -> Result<(Tx<Anywhere>, Option<CameBack>, Option<OffsetDateTime>)> {
        let ended: Vec<(Uuid, OffsetDateTime)> = sqlx::query_as(
            "SELECT organization_id, ended_at FROM organization_ends WHERE taken_back_at IS NULL
            ORDER BY ended_at, organization_id",
        )
        .fetch_all(self.connection())
        .await?;
        let open: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM organizations ORDER BY name")
            .fetch_all(self.connection())
            .await?;
        let people: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM people ORDER BY id")
            .fetch_all(self.connection())
            .await?;
        if open.is_empty() && ended.is_empty() {
            return Ok((self.anywhere(), None, None));
        }
        let mut found = CameBack::default();
        let mut before = None;
        let mut here = Vec::new();

        // First, or what is queued below for apps that are to be told would end as well.
        let mut tx = self.enter(System::Jobs).await?;
        found.jobs = tx
            .rows_changed(&format!(
                "UPDATE jobs SET done_at = now(),
                    last_error = CASE WHEN kind IN ('send_mail', 'send_own_mail') THEN '{LETTER_LOST}' END
                WHERE done_at IS NULL AND kind NOT IN ({STILL_DONE})"
            ))
            .await?;
        let mut tx = tx.anywhere();
        let all = ended.iter().map(|(id, at)| (*id, Some(*at)));
        let all: Vec<_> = all.chain(open.into_iter().map(|id| (id, None))).collect();
        for (id, ended_at) in all {
            let id = OrganizationId::from_uuid(id);
            // Its people are signed in elsewhere too, and it can be brought back.
            let mut there = tx.in_one_that_may_have_ended(id).await?;
            // Its log is for its own people, who are told nothing of how much there is elsewhere.
            let had = (
                found.sign_ins,
                found.keys,
                found.invitations,
                found.approvals,
            );
            let (said, held) = there.end_what_is_open(&mut found).await?;
            before = before.max(said);
            here.push((
                id,
                found.sign_ins - had.0,
                found.keys - had.1,
                found.invitations - had.2,
                found.approvals - had.3,
            ));
            let organization = there.settings(None).await?.organization;
            match ended_at {
                Some(ended_at) => found.ended.push(EndedOrganization {
                    organization,
                    ended_at,
                }),
                None => {
                    let looked = there.what_to_look_at(organization, held).await?;
                    found.organizations.push(looked);
                }
            }
            tx = there.anywhere();
        }
        for id in people {
            let mut theirs = tx.as_person(hallkeep_core::PersonId::from_uuid(id)).await?;
            theirs.end_what_is_open(&mut found, now).await?;
            tx = theirs.anywhere();
        }
        let tx = tx.end_what_was_under_way(&mut found).await?;
        let mut tx = tx.end_signing_keys(&mut found).await?;

        for (id, sign_ins, keys, invitations, approvals) in here {
            let event = Event::DatabaseRestored {
                known_until: found.known_until,
                sign_ins,
                keys,
                invitations,
                approvals,
            };
            let mut there = tx.in_one_that_may_have_ended(id).await?;
            there.record(Actor::Operator, &event).await?;
            tx = there.anywhere();
        }
        Ok((tx, Some(found), before))
    }
}

impl<S> Tx<S> {
    async fn rows_changed(&mut self, sql: &str) -> Result<u64> {
        let done = sqlx::query(AssertSqlSafe(sql.to_owned()))
            .execute(self.connection())
            .await?;
        Ok(done.rows_affected())
    }
}

impl Tx<Anywhere> {
    async fn end_what_was_under_way(self, found: &mut CameBack) -> Result<Tx<Anywhere>> {
        let mut tx = self.enter(System::SignIn).await?;
        for sql in [
            "UPDATE email_codes SET used_at = now() WHERE used_at IS NULL",
            "DELETE FROM first_steps",
            "DELETE FROM passkey_steps",
            "DELETE FROM outside_begun",
            "DELETE FROM pending_requests",
        ] {
            found.steps += tx.rows_changed(sql).await?;
        }
        let mut tx = tx.enter(System::Setup).await?;
        let links = "UPDATE setup_links SET used_at = now() WHERE used_at IS NULL";
        found.steps += tx.rows_changed(links).await?;
        Ok(tx.anywhere())
    }

    /// Hallkeep makes another as it starts. Whoever has one that was replaced since could sign for anybody, at every
    /// app, as soon as it is published again. The public half stays among those of before, as with every key that goes:
    /// by it Hallkeep knows its own old tokens when an app signs somebody out, and it is good for nothing else.
    async fn end_signing_keys(self, found: &mut CameBack) -> Result<Tx<Anywhere>> {
        let mut tx = self.enter(System::Signing).await?;
        let gone: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE signing_keys SET state = 'past', since = now(), private_key = NULL
            WHERE state <> 'past' RETURNING id",
        )
        .fetch_all(tx.connection())
        .await?;
        for key in &gone {
            tx.record(Actor::Operator, &Event::SigningKeyRemoved { key: *key })
                .await?;
        }
        found.signing_keys = u64::try_from(gone.len()).unwrap_or(u64::MAX);
        Ok(tx.anywhere())
    }
}

impl Tx<AsPerson> {
    async fn end_what_is_open(&mut self, found: &mut CameBack, now: OffsetDateTime) -> Result<()> {
        let person = self.person();
        let (seen, sessions): (Option<OffsetDateTime>, i64) = sqlx::query_as(
            "WITH over AS (
                UPDATE sessions SET revoked_at = now() WHERE person_id = $1 AND revoked_at IS NULL
                RETURNING id)
            SELECT (SELECT max(last_seen_at) FROM sessions WHERE person_id = $1), (SELECT count(*) FROM over)",
        )
        .bind(person)
        .fetch_one(self.connection())
        .await?;
        found.known_until = found.known_until.max(seen);
        found.sessions += sessions.unsigned_abs();
        let links = sqlx::query(
            "UPDATE recovery_links SET used_at = now() WHERE person_id = $1 AND used_at IS NULL",
        );
        let links = links.bind(person).execute(self.connection()).await?;
        found.steps += links.rows_affected();
        let codes = sqlx::query(
            "UPDATE second_steps SET used_at = now()
            WHERE person_id = $1 AND kind = 'recovery_code' AND used_at IS NULL",
        );
        let codes = codes.bind(person).execute(self.connection()).await?;
        found.recovery_codes += codes.rows_affected();
        // The digits that somebody typed a moment ago are good for another minute.
        sqlx::query(
            "UPDATE second_steps SET last_step = greatest(last_step, $2)
            WHERE person_id = $1 AND kind = 'totp' AND confirmed_at IS NOT NULL",
        )
        .bind(person)
        .bind(now.unix_timestamp() / 30)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

impl Tx<InOrganization> {
    /// Gives when this was done here the last time, and the apps whose accounts were looked after.
    async fn end_what_is_open(
        &mut self,
        found: &mut CameBack,
    ) -> Result<(Option<OffsetDateTime>, Vec<String>)> {
        let own = self.organization();
        // A key that ran out is left as it is, but not one of the last hour: this clock can be ahead of Hallkeep's.
        // The trigger of sign-ins ends their codes and refresh tokens, and has each app told.
        let mut counts = [0; 7];
        for (sql, count) in [
            "UPDATE app_sessions SET ended_at = now() WHERE organization_id = $1 AND ended_at IS NULL",
            "UPDATE keys SET ended_at = now()
                WHERE organization_id = $1 AND ended_at IS NULL
                    AND expires_at > now() - interval '1 hour'",
            "UPDATE invitations SET revoked_at = now()
                WHERE organization_id = $1 AND used_at IS NULL AND revoked_at IS NULL",
            "UPDATE approvals SET outdated_at = now(), request = NULL
                WHERE organization_id = $1 AND answered_at IS NULL AND outdated_at IS NULL",
            "DELETE FROM plans WHERE organization_id = $1 AND used_at IS NULL",
            "DELETE FROM moves WHERE organization_id = $1",
            // The steps that somebody has said yes to go with it.
            "DELETE FROM provisioning_previews WHERE organization_id = $1",
        ]
        .into_iter()
        .zip(&mut counts)
        {
            let done = sqlx::query(sql).bind(own).execute(self.connection()).await?;
            *count = done.rows_affected();
        }
        let [
            sign_ins,
            keys,
            invitations,
            approvals,
            plans,
            moves,
            previews,
        ] = counts;
        found.sign_ins += sign_ins;
        found.keys += keys;
        found.invitations += invitations;
        found.approvals += approvals;
        found.plans += plans + moves + previews;
        // The app's accounts can have changed since, and whoever left since would get theirs back.
        let held: Vec<String> = sqlx::query_scalar(
            "WITH held AS (
                UPDATE provisioning SET agreed_at = NULL
                WHERE organization_id = $1 AND agreed_at IS NOT NULL RETURNING app_id)
            SELECT a.title::text FROM held JOIN apps a ON a.organization_id = $1 AND a.id = held.app_id
            ORDER BY 1",
        )
        .bind(own)
        .fetch_all(self.connection())
        .await?;
        let (known, before): (Option<OffsetDateTime>, Option<OffsetDateTime>) = sqlx::query_as(
            "SELECT (SELECT at FROM audit_log WHERE organization_id = $1 AND kind <> 'database_restored'
                    ORDER BY at DESC LIMIT 1),
                (SELECT at FROM audit_log WHERE organization_id = $1 AND kind = 'database_restored'
                    ORDER BY at DESC LIMIT 1)",
        )
        .bind(own)
        .fetch_one(self.connection())
        .await?;
        found.known_until = found.known_until.max(known);
        Ok((before, held))
    }

    async fn what_to_look_at(
        &mut self,
        organization: Mention<OrganizationId>,
        accounts_held: Vec<String>,
    ) -> Result<ToLookAt> {
        let own = self.organization();
        let (members, due): (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM memberships WHERE organization_id = $1 AND ended_at IS NULL),
                (SELECT count(*) FROM leaving_dates WHERE organization_id = $1 AND done_at IS NULL
                    AND held_at IS NULL AND leaves_at <= now())",
        )
        .bind(own)
        .fetch_one(self.connection())
        .await?;
        let agents: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT a.name::text FROM keys k
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            WHERE k.organization_id = $1 AND k.ended_at = now() AND a.ended_at IS NULL ORDER BY 1",
        )
        .bind(own)
        .fetch_all(self.connection())
        .await?;
        let saml_certificate = sqlx::query_as(
            "SELECT encode(sha256(certificate), 'hex'), since FROM saml_keys
            WHERE organization_id = $1 AND signs",
        )
        .bind(own)
        .fetch_optional(self.connection())
        .await?;
        let outside_logins = sqlx::query_scalar(
            "SELECT title::text FROM outside_logins
            WHERE organization_id = $1 AND disabled_at IS NULL AND turned_on_at IS NOT NULL
            ORDER BY title, id",
        )
        .bind(own)
        .fetch_all(self.connection())
        .await?;
        let saml_apps = sqlx::query_scalar(
            "SELECT a.title::text FROM saml_connections s
            JOIN apps a ON a.organization_id = s.organization_id AND a.id = s.app_id
            WHERE s.organization_id = $1 ORDER BY 1",
        )
        .bind(own)
        .fetch_all(self.connection())
        .await?;
        Ok(ToLookAt {
            organization,
            members: members.unsigned_abs(),
            due_to_leave: due.unsigned_abs(),
            agents,
            accounts_held,
            saml_certificate,
            outside_logins,
            saml_apps,
        })
    }
}

#[cfg(test)]
mod tests;
