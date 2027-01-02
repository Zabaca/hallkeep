//! What was sealed with a ring key that is lost for good: found, counted and taken out (refusal R77). Whether a
//! value opens is the `keys` crate's business, so whoever calls this judges each of them.
//!
//! Looking and taking out go through the same rows by the same code, so what is said before is what is done.
//! A column for something sealed that is new belongs in here: a test holds the list against the database.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::SamlGiven;
use hallkeep_core::{Acting, Actor, Event, NewSamlKey, OrganizationId, PersonId, SamlKeyId};
use sqlx::{AssertSqlSafe, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::restored::Connected;
use crate::saml_keys::print_of;
use crate::scope::{AsPerson, InOrganization, Mode, Settings, System, Tx};
use crate::setup::SETUP_LOCK;
use crate::signing::SigningKeyChange;

/// What a sealed value is, with the word for it in the audit log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SealedWhat {
    SigningKey,
    /// The mark by which a wrong key ring is noticed. It belongs to nobody.
    RingCheck,
    SecondStep,
    /// One that somebody began to set up and never showed the digits of.
    SecondStepBegun,
    Letter,
    EmailCode,
    MailPassword,
    Approval,
    SamlKey,
    AppToken,
    OutsideSecret,
    OutsideBegun,
}

impl SealedWhat {
    const ALL: [Self; 12] = [
        Self::SigningKey,
        Self::RingCheck,
        Self::SecondStep,
        Self::SecondStepBegun,
        Self::Letter,
        Self::EmailCode,
        Self::MailPassword,
        Self::Approval,
        Self::SamlKey,
        Self::AppToken,
        Self::OutsideSecret,
        Self::OutsideBegun,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::SigningKey => "signing_key",
            Self::RingCheck => "ring_check",
            Self::SecondStep => "second_step",
            Self::SecondStepBegun => "second_step_begun",
            Self::Letter => "letter",
            Self::EmailCode => "email_code",
            Self::MailPassword => "mail_password",
            Self::Approval => "approval",
            Self::SamlKey => "saml_key",
            Self::AppToken => "app_token",
            Self::OutsideSecret => "outside_secret",
            Self::OutsideBegun => "outside_begun",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

/// One sealed value and where it belongs.
#[derive(Clone, Debug)]
pub struct SealedValue {
    pub what: SealedWhat,
    pub owner: Uuid,
    pub row: Uuid,
    pub sealed: Vec<u8>,
}

/// What came of trying one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Judged {
    Opens,
    /// The ring key that it was sealed with is not in the key ring.
    Lost {
        /// What that one is called.
        ring_key: String,
        /// For a second step and an app's token: one that nobody knows, sealed anew. It takes the place of the
        /// lost one, so that nothing lets anybody in with less than before, and each page says what it says of
        /// a wrong one.
        instead: Vec<u8>,
    },
    /// Its ring key is there and it does not open: it was changed, or a later version wrote it. It stays.
    Other,
}

/// What an admin enters again, by where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostThing {
    pub what: SealedWhat,
    /// The organization's short name and title.
    pub organization: (String, String),
    /// The title of the app or the outside login. A mail server is the organization's only one.
    pub title: Option<String>,
}

/// The keys of one organization for SAML, where something of them is lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostSaml {
    pub organization: OrganizationId,
    pub name: String,
    pub title: String,
    /// None of its keys can sign from now on, so it needs another.
    pub needs_new: bool,
    /// The titles of the apps that are answered with another key than before.
    pub apps: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LostSealed {
    pub opens: usize,
    /// Those that stay as they are though they do not open.
    pub others: BTreeMap<SealedWhat, u32>,
    /// The ring keys that something was sealed with and that are not in the key ring.
    pub missing: BTreeSet<String>,
    pub lost: BTreeMap<SealedWhat, u32>,
    pub things: Vec<LostThing>,
    pub saml: Vec<LostSaml>,
    /// Who else is connected to this database now. With any, nothing is taken out.
    pub connected: Vec<Connected>,
    /// Something is lost that the change does not name: it was sealed since the look. Nothing was done.
    pub is_outdated: bool,
}

/// What is done with what is lost.
#[derive(Debug)]
pub struct TakeOut {
    /// The ring keys that are given up. What was sealed with any other goes with none of them.
    pub ring_keys: BTreeSet<String>,
    /// The mark of the key ring that is used from now on, unless the database has it.
    pub check: Option<Vec<u8>>,
    /// A key for each organization that needs a new one. It takes a while to make one, and no transaction is open
    /// meanwhile. With whoever adds it.
    pub saml: HashMap<Uuid, (Acting, NewSamlKey)>,
    pub now: OffsetDateTime,
}

impl LostSealed {
    fn is_outdated(&self, change: Option<&TakeOut>) -> bool {
        self.is_outdated || change.is_some_and(|change| change.ring_keys != self.missing)
    }
}

/// Every table with something sealed in it. Nobody reads or writes them meanwhile, and a copy that starts looks at the
/// first of them over a connection that it keeps: so it has done that and is seen, or it waits.
const HOLD_SEALED: &str =
    "key_ring_checks, signing_keys, second_steps, jobs, email_codes, outside_begun,
    mail_settings, approvals, saml_keys, provisioning, outside_secrets";
/// How many people are asked for in one trip.
const AT_ONCE: usize = 500;
/// What stands at a letter that nobody can open any more.
const LETTER_LOST: &str = "The ring key that this was sealed with is lost.";

impl Store {
    /// Tries every sealed value there is. With `change`, whatever is lost goes, all of it or nothing. Nothing
    /// does while anybody else is connected: a Hallkeep that serves has a key ring, and what it seals now would be
    /// lost next.
    pub async fn lost_sealed<E>(
        &self,
        judge: impl Fn(&SealedValue) -> std::result::Result<Judged, E>,
        change: Option<&TakeOut>,
    ) -> Result<std::result::Result<LostSealed, E>> {
        let (judge, own) = (&judge, &self.own_name());
        let mode = change.map_or(Mode::OneMoment, |_| Mode::Changes);
        self.run(mode, System::Signing, |mut tx| async move {
            let connected = if change.is_some() {
                // Whoever starts waits for this, and then meets a database that knows its key ring no more.
                sqlx::query("SELECT pg_advisory_xact_lock($1)")
                    .bind(SETUP_LOCK)
                    .execute(tx.connection())
                    .await?;
                tx.who_is_in_the_way(own, HOLD_SEALED).await?
            } else {
                tx.who_else_is_connected(own, true).await?
            };
            let found = LostSealed {
                connected,
                ..LostSealed::default()
            };
            if change.is_some() && !found.connected.is_empty() {
                return Ok((tx.give_up(), Ok(found)));
            }
            let mut walk = Walk {
                judge,
                change,
                found,
            };
            match walk.go(tx).await? {
                // Held against the names here, where all of it can still be given up.
                Ok(tx) if walk.found.is_outdated(change) => {
                    walk.found.is_outdated = true;
                    Ok((tx.give_up(), Ok(walk.found)))
                }
                Ok(tx) => Ok((tx.anywhere(), Ok(walk.found))),
                Err((tx, error)) => Ok((tx.give_up(), Err(error))),
            }
        })
        .await
    }

    /// Takes out the signing keys that do not open. Those of `past` are known for good by their public half, and
    /// of the `unfit` nothing is kept, since their rows were changed. False when the keys are others by now.
    pub async fn take_out_signing_keys(&self, past: &[Uuid], unfit: &[Uuid]) -> Result<bool> {
        self.system(System::Signing, |mut tx| async move {
            tx.lock("signing_keys").await?;
            for (keys, sql) in [
                (past, "UPDATE signing_keys SET state = 'past', since = now(), private_key = NULL WHERE id = $1 AND state <> 'past'"),
                (unfit, "DELETE FROM signing_keys WHERE id = $1"),
            ] {
                for key in keys {
                    let gone = sqlx::query(sql).bind(key).execute(tx.connection()).await?;
                    if gone.rows_affected() == 0 {
                        return Ok((tx.give_up(), false));
                    }
                    tx.record(Actor::Operator, &Event::SigningKeyRemoved { key: *key }).await?;
                }
            }
            Ok((tx.anywhere(), true))
        })
        .await
    }
}

/// On the way through all scopes that something sealed is in.
struct Walk<'a, J> {
    judge: &'a J,
    change: Option<&'a TakeOut>,
    found: LostSealed,
}

/// A value that is lost, with what takes its place.
type Lost = (SealedValue, Vec<u8>);
/// What `judge` says itself comes back with the transaction, and ends the walk.
type Step<S, E> = Result<std::result::Result<Tx<S>, (Tx<S>, E)>>;

/// Goes on with the transaction, or back out with what `judge` said.
macro_rules! go_on {
    ($tx:ident, $judged:expr) => {
        match $judged {
            Ok(lost) => lost,
            Err(error) => return Ok(Err(($tx.enter(System::Signing).await?, error))),
        }
    };
}

impl<E, J: Fn(&SealedValue) -> std::result::Result<Judged, E>> Walk<'_, J> {
    /// Those of these rows that are lost. All are counted.
    fn judged(&mut self, rows: Vec<SealedValue>) -> std::result::Result<Vec<Lost>, E> {
        let mut lost = Vec::new();
        for value in rows {
            match (self.judge)(&value)? {
                Judged::Opens => self.found.opens += 1,
                Judged::Other => *self.found.others.entry(value.what).or_default() += 1,
                Judged::Lost { ring_key, instead } => {
                    self.found.missing.insert(ring_key);
                    *self.found.lost.entry(value.what).or_default() += 1;
                    lost.push((value, instead));
                }
            }
        }
        Ok(lost)
    }

    async fn go(&mut self, mut tx: Tx<System>) -> Step<System, E> {
        let rows = tx
            .sealed(
                "SELECT 'ring_check' AS what, id AS owner, id AS row, sealed FROM key_ring_checks
                UNION ALL SELECT 'signing_key', issuer_id, id, private_key FROM signing_keys WHERE state <> 'past'",
                None,
            )
            .await?;
        for (one, _) in go_on!(tx, self.judged(rows)) {
            let Some(change) = self.change else { break };
            if one.what == SealedWhat::RingCheck {
                tx.run_for("DELETE FROM key_ring_checks WHERE id = $1", one.row)
                    .await?;
                continue;
            }
            let remove = SigningKeyChange::Remove(one.row);
            let issuer = hallkeep_core::IssuerId::from_uuid(one.owner);
            if let Some(event) = tx.change_signing_key(&remove, issuer, change.now).await? {
                tx.record(Actor::Operator, &event).await?;
            }
        }

        let mut tx = tx.enter(System::Jobs).await?;
        let rows = tx
            .sealed(
                "SELECT 'letter' AS what, coalesce(organization_id, person_id, id) AS owner, id AS row, sealed
                FROM jobs WHERE sealed IS NOT NULL AND done_at IS NULL",
                None,
            )
            .await?;
        for (one, _) in go_on!(tx, self.judged(rows)) {
            if self.change.is_none() {
                break;
            }
            // What it held goes with that, by a trigger.
            sqlx::query("UPDATE jobs SET done_at = now(), last_error = $2 WHERE id = $1")
                .bind(one.row)
                .bind(LETTER_LOST)
                .execute(tx.connection())
                .await?;
        }

        let mut tx = tx.enter(System::SignIn).await?;
        let rows = tx
            .sealed(
                "SELECT 'email_code' AS what, id AS owner, id AS row, sealed
                FROM email_codes WHERE used_at IS NULL AND expires_at > now()
                UNION ALL SELECT 'outside_begun', login_id, id, sealed FROM outside_begun",
                None,
            )
            .await?;
        for (one, _) in go_on!(tx, self.judged(rows)) {
            if self.change.is_none() {
                break;
            }
            let sql = match one.what {
                // It is removed within the hour, as every code that is over.
                SealedWhat::EmailCode => "UPDATE email_codes SET used_at = now() WHERE id = $1",
                _ => "DELETE FROM outside_begun WHERE id = $1",
            };
            tx.run_for(sql, one.row).await?;
        }

        let mut tx = tx.enter(System::Operator).await?;
        let people: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM people ORDER BY id")
            .fetch_all(tx.connection())
            .await?;
        let organizations: Vec<Uuid> =
            // Also those that have ended, which the wall leaves out of the others, since they can be brought back.
            sqlx::query_scalar(
                "SELECT id FROM organizations
                UNION SELECT organization_id FROM organization_ends WHERE taken_back_at IS NULL ORDER BY 1",
            )
                .fetch_all(tx.connection())
                .await?;
        for some in people.chunks(AT_ONCE) {
            let rows = tx.second_steps_of(some).await?;
            for (one, instead) in go_on!(tx, self.judged(rows)) {
                if self.change.is_none() {
                    break;
                }
                let mut there = tx.as_person(PersonId::from_uuid(one.owner)).await?;
                there.lose_second_step(&one, &instead).await?;
                tx = there.enter(System::Operator).await?;
            }
        }
        for id in organizations {
            let id = OrganizationId::from_uuid(id);
            let there = tx.in_one_that_may_have_ended(id).await?;
            tx = match self.inside(there).await? {
                Ok(there) => there.enter(System::Operator).await?,
                Err((there, error)) => {
                    return Ok(Err((there.enter(System::Operator).await?, error)));
                }
            };
        }

        let mut tx = tx.enter(System::Signing).await?;
        if let Some(change) = self.change {
            if let Some(check) = &change.check {
                sqlx::query("INSERT INTO key_ring_checks (id, sealed) VALUES ($1, $2)")
                    .bind(Uuid::now_v7())
                    .bind(check)
                    .execute(tx.connection())
                    .await?;
                tx.record(Actor::Operator, &Event::RingKeyAdded).await?;
            }
            let event = lost_event(change, &self.found.lost);
            tx.record(Actor::Operator, &event).await?;
        }
        Ok(Ok(tx))
    }

    async fn inside(&mut self, mut tx: Tx<InOrganization>) -> Step<InOrganization, E> {
        let before = self.found.lost.clone();
        let rows = tx
            .sealed(
                "SELECT 'mail_password' AS what, organization_id AS owner, organization_id AS row, password AS sealed
                FROM mail_settings WHERE organization_id = $1 AND password IS NOT NULL
                UNION ALL SELECT 'approval', organization_id, id, request
                FROM approvals WHERE organization_id = $1 AND request IS NOT NULL
                UNION ALL SELECT 'app_token', organization_id, app_id, token
                FROM provisioning WHERE organization_id = $1
                UNION ALL SELECT 'outside_secret', organization_id, login_id, sealed
                FROM outside_secrets WHERE organization_id = $1",
                Some(tx.organization()),
            )
            .await?;
        let lost = match self.judged(rows) {
            Ok(lost) => lost,
            Err(error) => return Ok(Err((tx, error))),
        };
        for (one, instead) in &lost {
            if let Some(thing) = tx.named(one).await? {
                self.found.things.push(thing);
            }
            if self.change.is_some() {
                tx.lose(one, instead).await?;
            }
        }
        if let Err(error) = self.saml(&mut tx).await? {
            return Ok(Err((tx, error)));
        }
        let Some(change) = self.change else {
            return Ok(Ok(tx));
        };
        let here: BTreeMap<_, _> = self
            .found
            .lost
            .iter()
            .map(|(what, all)| (*what, all - before.get(what).copied().unwrap_or(0)))
            .filter(|(_, here)| *here > 0)
            .collect();
        if !here.is_empty() {
            tx.record(Actor::Operator, &lost_event(change, &here))
                .await?;
        }
        Ok(Ok(tx))
    }

    /// What opens signs from now on, for every app. Where nothing does that an app could go over to, it is a new one.
    async fn saml(&mut self, tx: &mut Tx<InOrganization>) -> Result<std::result::Result<(), E>> {
        let keys = tx.saml_keys().await?;
        let Some(keys) = keys else { return Ok(Ok(())) };
        let organization = OrganizationId::from_uuid(tx.organization());
        let mut state = HashMap::new();
        for key in std::iter::once(keys.active()).chain(keys.beside()) {
            let value = SealedValue {
                what: SealedWhat::SamlKey,
                owner: organization.as_uuid(),
                row: key.id.as_uuid(),
                sealed: key.private_key.0.clone(),
            };
            let (opens, lost) = (self.found.opens, self.judged(vec![value]));
            let is_lost = match lost {
                Ok(lost) => !lost.is_empty(),
                Err(error) => return Ok(Err(error)),
            };
            state.insert(key.id, (is_lost, self.found.opens > opens));
        }
        let is = |key: SamlKeyId| state.get(&key).copied().unwrap_or_default();
        let (active, beside) = (keys.active(), keys.beside());
        let gone: Vec<_> = state
            .iter()
            .filter(|(_, (is_lost, _))| *is_lost)
            .map(|(key, _)| *key)
            .collect();
        if gone.is_empty() {
            return Ok(Ok(()));
        }
        let now = self
            .change
            .map_or_else(OffsetDateTime::now_utc, |change| change.now);
        // The one that signs from now on.
        let stays = if is(active.id).0 {
            beside.filter(|beside| is(beside.id).1 && beside.ends_at > now)
        } else {
            Some(active)
        };
        let all = tx.saml_apps_with_keys(active.id).await?;
        let changed = all
            .into_iter()
            .filter(|(_, key)| stays.is_none_or(|stays| stays.id != *key));
        let (name, title): (String, String) =
            sqlx::query_as("SELECT name::text, title::text FROM organizations WHERE id = $1")
                .bind(tx.organization())
                .fetch_one(tx.connection())
                .await?;
        self.found.saml.push(LostSaml {
            organization,
            name,
            title,
            needs_new: stays.is_none(),
            apps: changed.map(|(title, _)| title).collect(),
        });
        let Some(change) = self.change else {
            return Ok(Ok(()));
        };
        let new = change.saml.get(&organization.as_uuid());
        if stays.is_none() && new.is_none() {
            self.found.is_outdated = true;
            return Ok(Ok(()));
        }
        // Nobody stays with another key than the one that signs.
        tx.nobody_stays().await?;
        if let Some(stays) = stays.filter(|stays| stays.id != active.id) {
            sqlx::query(
                "UPDATE saml_keys SET signs = NOT signs, has_signed = true, since = $2 WHERE organization_id = $1",
            )
            .bind(tx.organization())
            .bind(now)
            .execute(tx.connection())
            .await?;
            let event = Event::SamlKeyActivated {
                key: stays.id,
                fingerprint: print_of(stays),
                expires_at: stays.ends_at,
                back: stays.state == hallkeep_core::SamlKeyState::Former,
                since: stays.since,
                apps_stay: false,
                given: Some(SamlGiven::default()),
            };
            tx.record(Actor::Operator, &event).await?;
        }
        // One beside it that is of no use, since it ran out or was changed, stays as it is: it is not lost.
        for key in gone {
            sqlx::query("DELETE FROM saml_keys WHERE organization_id = $1 AND id = $2")
                .bind(tx.organization())
                .bind(key.as_uuid())
                .execute(tx.connection())
                .await?;
            tx.record(Actor::Operator, &Event::SamlKeyEnded { key })
                .await?;
        }
        if let (None, Some((by, new))) = (stays, new) {
            tx.add_saml_key(by, new, true, now).await?;
        }
        Ok(Ok(()))
    }
}

fn lost_event(change: &TakeOut, lost: &BTreeMap<SealedWhat, u32>) -> Event {
    let named = lost
        .iter()
        .map(|(what, count)| (what.name().to_owned(), *count));
    Event::RingKeyLost {
        ring_keys: change.ring_keys.iter().cloned().collect(),
        lost: named.collect(),
    }
}

impl<S> Tx<S> {
    async fn sealed(&mut self, sql: &'static str, of: Option<Uuid>) -> Result<Vec<SealedValue>> {
        let query = sqlx::query(sql);
        let query = match of {
            Some(id) => query.bind(id),
            None => query,
        };
        let rows = query.fetch_all(self.connection()).await?;
        rows.iter().map(value).collect()
    }

    async fn run_for(&mut self, sql: &'static str, row: Uuid) -> Result<()> {
        sqlx::query(sql)
            .bind(row)
            .execute(self.connection())
            .await?;
        Ok(())
    }
}

fn value(row: &sqlx::postgres::PgRow) -> Result<SealedValue> {
    let what: String = row.try_get("what")?;
    Ok(SealedValue {
        what: SealedWhat::from_name(&what).ok_or_else(|| sqlx::Error::Decode(what.into()))?,
        owner: row.try_get("owner")?,
        row: row.try_get("row")?,
        sealed: row.try_get("sealed")?,
    })
}

impl Tx<System> {
    /// Each is read as the person whose it is, which nobody else can, and all in one trip.
    async fn second_steps_of(&mut self, people: &[Uuid]) -> Result<Vec<SealedValue>> {
        let mut asked = String::new();
        for id in people {
            let there: Settings = AsPerson::new(PersonId::from_uuid(*id)).into();
            // A UUID cannot hold a quote.
            asked += &format!(
                "{}; SELECT CASE WHEN confirmed_at IS NULL THEN 'second_step_begun' ELSE 'second_step' END AS what, person_id AS owner, id AS row, sealed FROM second_steps
                WHERE person_id = '{id}' AND kind = 'totp'; ",
                there.sql()
            );
        }
        let back: Settings = System::Operator.into();
        asked += &back.sql();
        let found = sqlx::raw_sql(AssertSqlSafe(asked));
        let rows = found.fetch_all(self.connection()).await?;
        rows.iter().map(value).collect()
    }
}

impl Tx<AsPerson> {
    /// They still have a second step, or whoever knows their password alone would get in and set up another. Its
    /// digits are never right any more. One that was only begun goes.
    async fn lose_second_step(&mut self, step: &SealedValue, instead: &[u8]) -> Result<()> {
        let query = if step.what == SealedWhat::SecondStep {
            sqlx::query("UPDATE second_steps SET sealed = $3 WHERE person_id = $1 AND id = $2")
        } else {
            sqlx::query(
                "DELETE FROM second_steps WHERE person_id = $1 AND id = $2 AND $3 <> ''::bytea",
            )
        };
        query
            .bind(self.person())
            .bind(step.row)
            .bind(instead)
            .execute(self.connection())
            .await?;
        Ok(())
    }
}

impl Tx<InOrganization> {
    /// Nothing for what nobody enters again.
    async fn named(&mut self, one: &SealedValue) -> Result<Option<LostThing>> {
        let title = match one.what {
            SealedWhat::MailPassword => "SELECT NULL WHERE $2::uuid IS NOT NULL",
            SealedWhat::AppToken => {
                "SELECT title::text FROM apps WHERE organization_id = $1 AND id = $2"
            }
            SealedWhat::OutsideSecret => {
                "SELECT title::text FROM outside_logins WHERE organization_id = $1 AND id = $2"
            }
            _ => return Ok(None),
        };
        let sql =
            format!("SELECT name::text, title::text, ({title}) FROM organizations WHERE id = $1");
        let (name, organization, title): (String, String, Option<String>) =
            sqlx::query_as(AssertSqlSafe(sql))
                .bind(self.organization())
                .bind(one.row)
                .fetch_one(self.connection())
                .await?;
        Ok(Some(LostThing {
            what: one.what,
            organization: (name, organization),
            title,
        }))
    }

    async fn lose(&mut self, one: &SealedValue, instead: &[u8]) -> Result<()> {
        let sql = match one.what {
            // Where it is and who it writes as stay. Without a login the server says what is missing.
            SealedWhat::MailPassword => {
                "UPDATE mail_settings SET login = NULL, password = NULL, version = version + 1
                WHERE organization_id = $1 AND organization_id = $2"
            }
            // Nobody can say yes to it, and the agent asks again.
            SealedWhat::Approval => {
                "UPDATE approvals SET outdated_at = now(), request = NULL
                WHERE organization_id = $1 AND id = $2"
            }
            // What is known of the accounts there stays, and nothing is asked of the app before somebody enters
            // another token.
            SealedWhat::AppToken => {
                sqlx::query(
                    "UPDATE provisioning SET token = $3, stopped = 'token_refused'
                    WHERE organization_id = $1 AND app_id = $2",
                )
                .bind(self.organization())
                .bind(one.row)
                .bind(instead)
                .execute(self.connection())
                .await?;
                return Ok(());
            }
            _ => "DELETE FROM outside_secrets WHERE organization_id = $1 AND login_id = $2",
        };
        sqlx::query(sql)
            .bind(self.organization())
            .bind(one.row)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// The titles of the apps that use SAML, each with the key that it is answered with.
    async fn saml_apps_with_keys(&mut self, active: SamlKeyId) -> Result<Vec<(String, SamlKeyId)>> {
        let rows: Vec<(String, Uuid)> = sqlx::query_as(
            "SELECT p.title::text, coalesce(s.key_id, $2) FROM saml_connections c
            JOIN apps p ON p.organization_id = $1 AND p.id = c.app_id
            LEFT JOIN saml_apps_staying s ON s.organization_id = $1 AND s.app_id = c.app_id
            WHERE c.organization_id = $1 ORDER BY p.title, p.id",
        )
        .bind(self.organization())
        .bind(active.as_uuid())
        .fetch_all(self.connection())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(title, key)| (title, SamlKeyId::from_uuid(key)))
            .collect())
    }
}
