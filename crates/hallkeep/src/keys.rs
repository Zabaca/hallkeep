//! The key ring and the signing keys, brought together with the tables they are kept in. `keys`
//! judges, and `store` changes nothing when another running copy was faster.

use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::IssuerId;
use hallkeep_keys::{
    Algorithm, Change, KeyRing, KeySet, KnownKeys, LibraryFailed, PastKey, RingCheck, RingError,
    Sealed, SigningKey, State, rotate,
};
use hallkeep_keys::{Keys, KeysNow, NoKeys};
use hallkeep_store::{JudgedKeys, PastKeyRow, SetupError, SigningKeyChange, SigningKeyRow, Store};
use time::OffsetDateTime;
use tokio::sync::{Mutex, Notify, watch};
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use uuid::Uuid;

/// How often the signing keys are looked at. `keys` counts on it: see `READ_AGAIN_WITHIN` there.
const EVERY: Duration = Duration::from_secs(60 * 60);
/// How soon again when that failed.
const AGAIN: Duration = Duration::from_secs(60);
/// How soon again while there is no signing key, without which nobody can sign in to an app.
const SOON: Duration = Duration::from_secs(2);

/// Why Hallkeep does not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Ring(#[from] RingError),
    #[error(transparent)]
    Setup(#[from] SetupError),
    #[error(transparent)]
    Store(#[from] hallkeep_store::Error),
}

/// Why the signing keys could not be looked after.
#[derive(Debug, thiserror::Error)]
pub enum KeysError {
    #[error(transparent)]
    Store(#[from] hallkeep_store::Error),
    #[error(transparent)]
    Library(#[from] LibraryFailed),
    #[error(
        "The stored signing key {id} is not one this version of Hallkeep knows. Run the version that wrote it, or a later one."
    )]
    Unknown { id: Uuid },
    #[error(
        "It took longer than a minute to work out what changes in the signing keys, so nothing was changed. It is tried again. If this goes on, the machine is too slow."
    )]
    Late,
}

impl StartError {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Ring(error) => error.code(),
            Self::Setup(error) => error.code(),
            Self::Store(error) => error.code(),
        }
    }
}

impl KeysError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Store(error) => error.code(),
            Self::Library(error) => error.code(),
            Self::Unknown { .. } => "signing_key_unknown",
            Self::Late => "signing_keys_late",
        }
    }
}

/// A database that is ready, and the key ring that opens it. There is no other way to begin: with a
/// key ring that lacks a ring key the database was used with, nothing starts.
pub struct Opened {
    store: Store,
    ring: Arc<KeyRing>,
    /// The keys as they were last read, for whoever signs.
    keys: watch::Sender<Result<Arc<Keys>, NoKeys>>,
    /// What could not be saved the last time, so that no key is made for each try.
    unsaved: Mutex<Option<JudgedKeys>>,
}

impl Opened {
    pub async fn open(database_url: &str, ring: KeyRing) -> Result<Self, StartError> {
        let verify = |checks: &[Vec<u8>]| {
            let checks: Vec<_> = checks.iter().cloned().map(Sealed::from_bytes).collect();
            ring.verify(&checks)
        };
        // Once before the database is brought up to date, and once when it has the table for it.
        let store = Store::open_if(database_url, |checks| -> Result<(), StartError> {
            // Whether there is one to store is for the second time.
            Ok(verify(checks).map(drop)?)
        })
        .await?;
        store
            .check_key_ring(|checks| {
                Ok(match verify(checks)? {
                    RingCheck::Known => None,
                    RingCheck::Store(check) => Some(check.as_bytes().to_vec()),
                })
            })
            .await?
            .map_err(StartError::Ring)?;
        let keys = watch::Sender::new(Err(NoKeys::NotYet));
        Ok(Self {
            store,
            ring: Arc::new(ring),
            keys,
            unsaved: Mutex::default(),
        })
    }

    /// For whoever seals or opens what is private.
    pub fn ring(&self) -> Arc<KeyRing> {
        self.ring.clone()
    }

    /// The signing keys as they are now, always.
    pub fn keys(&self) -> KeysNow {
        self.keys.subscribe()
    }

    /// The same, over this many connections to the database.
    pub fn with_connections(self, connections: u32) -> Self {
        Self {
            store: self.store.with_connections(connections),
            ..self
        }
    }

    /// The same, with as many letters a day for each organization.
    pub fn with_letters_a_day(self, letters: i64) -> Self {
        Self {
            store: self.store.with_letters_a_day(letters),
            ..self
        }
    }

    /// The same, with as many letters to people who sign up to one app.
    pub fn with_sign_up_letters(self, letters: u32) -> Self {
        Self {
            store: self.store.with_sign_up_letters(letters),
            ..self
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Makes, activates, retires and removes the signing keys of every issuer as their time comes.
    /// Safe to call at any time and from several copies at once. Says how soon to do it again.
    pub async fn rotate_signing_keys(&self, now: OffsetDateTime) -> Result<Duration, KeysError> {
        // `now` as this machine has it, which goes on while a key is made.
        let begun = OffsetDateTime::now_utc();
        let issuers = self.store.issuers().await?;
        for issuer in &issuers {
            self.rotate_keys_of(*issuer, now, begun).await?;
        }
        Ok(match self.keys.borrow().is_ok() {
            true => EVERY,
            // Another copy can be the one that is set up.
            false if issuers.is_empty() => SOON,
            // The one there is does not open, which somebody has to put right.
            false => AGAIN,
        })
    }

    async fn rotate_keys_of(
        &self,
        issuer: IssuerId,
        now: OffsetDateTime,
        begun: OffsetDateTime,
    ) -> Result<(), KeysError> {
        let rows = self.store.signing_keys(issuer).await?;
        let judged = match self.unsaved.lock().await.take() {
            Some(judged) if judged.rows == rows && !judged.is_late() => judged,
            _ => self.judge(issuer, rows, now, begun).await?,
        };
        let rows = self.save(issuer, judged, now).await?;
        // One that does not open is noticed here, and not first by someone who signs in.
        let rows = read(&rows)?;
        let (published, left_out) = KeySet::published(&self.ring, &rows, issuer.as_uuid(), now);
        for error in left_out {
            tracing::error!(code = error.code(), "{error}");
        }
        let active = rows.iter().find(|key| key.state == State::Active);
        let past = self.store.past_signing_keys(issuer).await?;
        let past = past.iter().map(read_past).collect::<Result<Vec<_>, _>>()?;
        if let Some(Ok(signer)) = active.map(|key| key.open(&self.ring, now)) {
            let keys = Arc::new(Keys {
                signer,
                known: KnownKeys::new(&published, &past),
                published,
            });
            let _ = self.keys.send_replace(Ok(keys));
        } else {
            self.does_not_open(now);
        }
        Ok(())
    }

    /// What has to change now in the stored keys. Making a key can take seconds: no transaction is open
    /// meanwhile, since Postgres ends one in which nothing happens, and nobody else waits for it.
    async fn judge(
        &self,
        issuer: IssuerId,
        rows: Vec<SigningKeyRow>,
        now: OffsetDateTime,
        begun: OffsetDateTime,
    ) -> Result<JudgedKeys, KeysError> {
        let (ring, keys, id) = (self.ring(), read(&rows)?, Uuid::now_v7());
        let (issuer, algorithm) = (issuer.as_uuid(), Algorithm::default());
        let judged = spawn_blocking(move || rotate(&ring, issuer, algorithm, &keys, id, now));
        // Only a panic ends it early.
        let changes = judged.await.map_err(|_| LibraryFailed)??;
        let changes = changes.into_iter().map(stored).collect::<Result<_, _>>()?;
        Ok(JudgedKeys {
            rows,
            changes,
            begun,
        })
    }

    /// The keys as they are then.
    async fn save(
        &self,
        issuer: IssuerId,
        judged: JudgedKeys,
        now: OffsetDateTime,
    ) -> Result<Vec<SigningKeyRow>, KeysError> {
        if judged.changes.is_empty() {
            return Ok(judged.rows);
        }
        let saved = self.store.change_signing_keys(issuer, now, &judged).await;
        if saved.is_err() {
            *self.unsaved.lock().await = Some(judged);
        }
        saved?.ok_or(KeysError::Late)
    }

    /// What was read before goes on until it is too old.
    fn does_not_open(&self, now: OffsetDateTime) {
        if Keys::now(&self.keys(), now).is_err() {
            let _ = self.keys.send_replace(Err(NoKeys::Closed));
        }
    }

    /// Looks after the signing keys for as long as the program runs, and at once when setup has made
    /// an issuer that has none. One time that fails is made up for by the next.
    pub async fn keep_signing_keys(&self, set_up: &Notify) {
        loop {
            let next = self
                .look_after_signing_keys(OffsetDateTime::now_utc())
                .await;
            let _ = timeout(next, set_up.notified()).await;
        }
    }

    /// Once. Says how soon to do it again.
    async fn look_after_signing_keys(&self, now: OffsetDateTime) -> Duration {
        let looked = self.rotate_signing_keys(now).await;
        looked.unwrap_or_else(|error| {
            tracing::error!(code = error.code(), "{error}");
            match error {
                // Trying does not help against that.
                KeysError::Unknown { .. } => {
                    self.does_not_open(now);
                    AGAIN
                }
                _ if self.keys.borrow().as_ref().err() == Some(&NoKeys::NotYet) => SOON,
                _ => AGAIN,
            }
        })
    }
}

fn read(rows: &[SigningKeyRow]) -> Result<Vec<SigningKey>, KeysError> {
    rows.iter()
        .map(|row| read_one(row).ok_or(KeysError::Unknown { id: row.id }))
        .collect()
}

pub(crate) fn read_one(row: &SigningKeyRow) -> Option<SigningKey> {
    Some(SigningKey {
        id: row.id,
        issuer: row.issuer,
        algorithm: Algorithm::from_name(&row.algorithm)?,
        state: State::from_name(&row.state)?,
        since: row.since,
        private_key: Sealed::from_bytes(row.private_key.clone()),
        public_key: serde_json::from_value(row.public_key.clone()).ok()?,
    })
}

pub(crate) fn read_past(row: &PastKeyRow) -> Result<PastKey, KeysError> {
    let read = || {
        Some(PastKey {
            id: row.id,
            algorithm: Algorithm::from_name(&row.algorithm)?,
            public_key: serde_json::from_value(row.public_key.clone()).ok()?,
        })
    };
    read().ok_or(KeysError::Unknown { id: row.id })
}

fn stored(change: Change) -> Result<SigningKeyChange, KeysError> {
    Ok(match change {
        Change::Add(key) => SigningKeyChange::Add(SigningKeyRow {
            id: key.id,
            issuer: key.issuer,
            algorithm: key.algorithm.as_str().to_owned(),
            state: key.state.as_str().to_owned(),
            since: key.since,
            public_key: serde_json::to_value(key.public_key).map_err(|_| LibraryFailed)?,
            private_key: key.private_key.as_bytes().to_vec(),
        }),
        Change::Activate(id) => SigningKeyChange::Activate(id),
        Change::Retire(id) => SigningKeyChange::Retire(id),
        Change::Remove(id) => SigningKeyChange::Remove(id),
    })
}

#[cfg(test)]
mod tests {
    use hallkeep_keys::{ACTIVE_FOR, PUBLISHED_AHEAD, READ_AGAIN_WITHIN, RETIRED_FOR};
    use hallkeep_store::testing::{Fixture, TestDatabase};

    use super::*;

    fn ring() -> String {
        KeyRing::new_line().unwrap().to_string()
    }

    async fn open(database: &TestDatabase, ring: &str) -> Result<Opened, StartError> {
        Opened::open(&database.url(), KeyRing::parse(ring).unwrap()).await
    }

    async fn refused(database: &TestDatabase, ring: &str) -> &'static str {
        open(database, ring).await.err().unwrap().code()
    }

    #[tokio::test]
    async fn a_database_opens_only_with_every_ring_key_it_was_used_with() {
        let database = TestDatabase::create().await;
        let (first, second) = (ring(), ring());
        for _ in 0..2 {
            open(&database, &first).await.unwrap();
        }
        assert_eq!(refused(&database, &second).await, "key_ring_wrong");
        open(&database, &format!("{first}{second}")).await.unwrap();
        for lacking in [&first, &second] {
            assert_eq!(refused(&database, lacking).await, "key_ring_wrong");
        }
        let checks = database.value("SELECT count(*) FROM key_ring_checks").await;
        assert_eq!(checks, "2");
        database
            .run("UPDATE key_ring_checks SET sealed = 'nonsense'")
            .await;
        let both = format!("{first}{second}");
        assert_eq!(refused(&database, &both).await, "key_ring_check_damaged");
    }

    /// The wrong copy must not bring the database to a schema that the right ones do not know.
    #[tokio::test]
    async fn a_wrong_key_ring_leaves_an_older_database_as_it_is() {
        let database = TestDatabase::create().await;
        let (right, wrong) = (ring(), ring());
        open(&database, &right).await.unwrap();
        // As if the last migration were still to come.
        let last = "(SELECT max(version) FROM hallkeep._sqlx_migrations)";
        database
            .run(format!(
                "DELETE FROM _sqlx_migrations WHERE version = {last}"
            ))
            .await;
        let done = "SELECT count(*) FROM hallkeep._sqlx_migrations";
        let before = database.value(done).await;
        assert_eq!(refused(&database, &wrong).await, "key_ring_wrong");
        assert_eq!(database.value(done).await, before);
        // The right one does go on to it. It is there already, which stops it here unless it can be done
        // twice.
        match open(&database, &right).await {
            Ok(_) => assert_ne!(database.value(done).await, before),
            Err(stopped) => {
                let went_on = stopped.code();
                assert!(went_on.starts_with("database_"), "{went_on}");
            }
        }
    }

    #[tokio::test]
    async fn two_copies_with_different_new_key_rings_do_not_both_start() {
        let database = TestDatabase::create().await;
        let (one, two) = (ring(), ring());
        let (one, two) = tokio::join!(open(&database, &one), open(&database, &two));
        let refused = match (one, two) {
            (Ok(_), Err(refused)) | (Err(refused), Ok(_)) => refused,
            _ => panic!("both or neither started"),
        };
        assert_eq!(refused.code(), "key_ring_wrong");
    }

    /// Each key as "state" in the order they were made.
    async fn states(database: &TestDatabase) -> String {
        let sql = "SELECT string_agg(state, ' ' ORDER BY id) FROM signing_keys";
        database.value(sql).await
    }

    const ISSUER: &str = "https://login.example.com";

    fn signed(signer: &hallkeep_keys::Signer, now: OffsetDateTime) -> String {
        let binding = hallkeep_keys::Binding {
            token_type: hallkeep_keys::TokenType::Id,
            issuer: ISSUER,
            audience: "wiki",
        };
        let claims = serde_json::json!({ "sub": "ann" });
        signer
            .sign(&binding, &claims, now, time::Duration::MINUTE)
            .unwrap()
    }

    #[tokio::test]
    async fn signing_keys_follow_their_calendar_whichever_copy_looks() {
        let database = TestDatabase::create().await;
        let ring = ring();
        let copies = [
            open(&database, &ring).await.unwrap(),
            open(&database, &ring).await.unwrap(),
        ];
        let start = OffsetDateTime::now_utc();
        let look = async |at| {
            let (one, two) = tokio::join!(
                copies[0].rotate_signing_keys(at),
                copies[1].rotate_signing_keys(at)
            );
            let (one, two) = (one.unwrap(), two.unwrap());
            assert_eq!(one, two);
            one
        };
        // Before setup there is no issuer, and so nothing to do but to look again soon.
        assert_eq!(look(start).await, SOON);
        let signs = copies.each_ref().map(Opened::keys);
        assert!(signs.iter().all(|keys| keys.borrow().is_err()));
        assert_eq!(
            database.value("SELECT count(*) FROM signing_keys").await,
            "0"
        );
        database
            .run("INSERT INTO issuers (id, origin, passkey_domain) VALUES (gen_random_uuid(), 'https://login.example.com', 'login.example.com')")
            .await;
        let mut first = None;
        for (after, expected) in [
            (time::Duration::ZERO, "active"),
            (ACTIVE_FOR - PUBLISHED_AHEAD, "active next"),
            (ACTIVE_FOR, "retired active"),
            (ACTIVE_FOR + RETIRED_FOR, "past active"),
        ] {
            assert_eq!(look(start + after).await, EVERY);
            assert_eq!(states(&database).await, expected, "after {after}");
            // Each copy has what it just read, and shows as many keys as there are.
            for keys in &signs {
                let keys = keys.borrow().clone().unwrap();
                assert!(keys.signer.is_fresh(start + after));
                let shown = keys.published.jwks(start + after).unwrap();
                let published = expected.split(' ').filter(|state| *state != "past");
                assert_eq!(shown.keys.len(), published.count());
                // What the first of them signed is known by it for good.
                let hint = keys.known.check_hint::<serde_json::Value>(
                    first.get_or_insert_with(|| signed(&keys.signer, start)),
                    ISSUER,
                    start + after,
                );
                assert!(hint.is_ok(), "{hint:?} after {after}");
            }
        }

        // What is stored opens with the ring, and says what it is.
        let rows = copies[0].store.issuers().await.unwrap();
        let now = start + ACTIVE_FOR;
        let rows = copies[0].store.signing_keys(rows[0]).await.unwrap();
        let keys = read(&rows).unwrap();
        assert_eq!(keys[0].algorithm, Algorithm::Rs256);
        assert!(keys[0].open(&copies[1].ring, now).is_ok());
    }

    #[tokio::test]
    async fn without_a_signing_key_it_is_tried_again_within_seconds() {
        let fixture = Fixture::create().await;
        let database = &fixture.database;
        let ring = ring();
        // The fixture's own are no real ones.
        database.run("DELETE FROM key_ring_checks").await;
        let opened = open(database, &ring).await.unwrap();
        let look = || opened.look_after_signing_keys(OffsetDateTime::now_utc());
        let (away, back) = (
            "ALTER TABLE signing_keys RENAME TO away",
            "ALTER TABLE away RENAME TO signing_keys",
        );

        database.run("DELETE FROM signing_keys").await;
        database.run(away).await;
        assert_eq!(look().await, SOON);
        database.run(back).await;
        assert_eq!(look().await, EVERY);
        assert_eq!(states(database).await, "active");
        // Now there is one to go on with.
        database.run(away).await;
        assert_eq!(look().await, AGAIN);
        database.run(back).await;

        // Another copy, for which trying does not help: somebody has to put the key right.
        let other = open(database, &ring).await.unwrap();
        for wrong in ["private_key = 'nonsense'", "public_key = '{}'"] {
            let wrong = format!("UPDATE signing_keys SET {wrong}");
            database.run(wrong).await;
            let next = other.look_after_signing_keys(OffsetDateTime::now_utc());
            assert_eq!(next.await, AGAIN);
            let keys = other.keys().borrow().clone();
            assert_eq!(keys.unwrap_err(), NoKeys::Closed);
        }
        assert_eq!(states(database).await, "active");

        // The first copy goes on with what it read, until that is too old.
        let now = OffsetDateTime::now_utc();
        opened.look_after_signing_keys(now).await;
        assert!(Keys::now(&opened.keys(), now).is_ok());
        let late = now + READ_AGAIN_WITHIN;
        opened.look_after_signing_keys(late).await;
        let keys = Keys::now(&opened.keys(), late);
        assert_eq!(keys.unwrap_err(), NoKeys::Closed);
    }

    const FULL: &str = "CREATE TRIGGER full_disk BEFORE INSERT ON signing_keys
        FOR EACH ROW EXECUTE FUNCTION full_disk()";

    #[tokio::test]
    async fn a_signing_key_that_could_not_be_saved_is_kept_for_the_next_try() {
        let fixture = Fixture::create().await;
        let database = &fixture.database;
        let full = "DELETE FROM key_ring_checks; DELETE FROM signing_keys;
            CREATE FUNCTION full_disk() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN RAISE EXCEPTION 'no space left'; END $$";
        database.run(full).await;
        database.run(FULL).await;
        let opened = open(database, &ring()).await.unwrap();
        let look = || opened.look_after_signing_keys(OffsetDateTime::now_utc());
        let made = async || match opened.unsaved.lock().await.as_ref() {
            Some(judged) => match judged.changes.as_slice() {
                [SigningKeyChange::Add(key)] => Some(key.id),
                other => panic!("{other:?}"),
            },
            None => None,
        };
        assert_eq!(look().await, SOON);
        let first = made().await.unwrap();
        assert_eq!(look().await, SOON);
        assert_eq!(made().await, Some(first));
        // What is a minute old is not kept, nor saved when it took that long to make.
        opened.unsaved.lock().await.as_mut().unwrap().begun -= time::Duration::MINUTE;
        assert_eq!(look().await, SOON);
        let second = made().await.unwrap();
        assert_ne!(first, second);
        database.run("DROP TRIGGER full_disk ON signing_keys").await;
        let issuer = opened.store.issuers().await.unwrap()[0];
        let mut late = opened.unsaved.lock().await.take().unwrap();
        late.begun -= time::Duration::MINUTE;
        let now = OffsetDateTime::now_utc();
        let refused = opened.save(issuer, late, now).await.unwrap_err();
        assert_eq!(refused.code(), "signing_keys_late");
        assert_eq!(opened.store.signing_keys(issuer).await.unwrap(), []);

        database.run(FULL).await;
        assert_eq!(look().await, SOON);
        let first = made().await.unwrap();
        database.run("DROP TRIGGER full_disk ON signing_keys").await;
        assert_eq!(look().await, EVERY);
        assert_eq!(made().await, None);
        let stored = database.value("SELECT id::text FROM signing_keys").await;
        assert_eq!(stored, first.to_string());
        // What was worked out from other keys is not used: another copy was faster.
        let rows = opened.store.signing_keys(issuer).await.unwrap();
        let old = JudgedKeys {
            rows: Vec::new(),
            changes: vec![SigningKeyChange::Retire(first)],
            begun: OffsetDateTime::now_utc(),
        };
        *opened.unsaved.lock().await = Some(old);
        assert_eq!(look().await, EVERY);
        assert_eq!(opened.store.signing_keys(issuer).await.unwrap(), rows);
    }

    /// `docs/signing-key.md` says what to do when a key is lost for good. This does just that.
    #[tokio::test]
    async fn the_guide_leads_from_a_lost_key_ring_to_a_new_signing_key() {
        let guide = include_str!("../../../docs/signing-key.md");
        let mut steps = guide.split("```sql\n").skip(1);
        let mut step = || steps.next().unwrap().split("```").next().unwrap();
        let (one_key, whole_ring) = (step(), step());
        let database = TestDatabase::create().await;
        let (lost, new) = (ring(), ring());
        open(&database, &lost).await.unwrap();
        database
            .run("INSERT INTO issuers (id, origin, passkey_domain) VALUES (gen_random_uuid(), 'https://login.example.com', 'login.example.com')")
            .await;
        let look = async |ring: &str| {
            let opened = open(&database, ring).await.unwrap();
            let next = opened.look_after_signing_keys(OffsetDateTime::now_utc());
            assert_eq!(next.await, EVERY);
            database.value("SELECT id::text FROM signing_keys").await
        };
        let first = look(&lost).await;
        database.run(one_key).await;
        let second = look(&lost).await;
        assert_ne!(first, second);
        assert_eq!(refused(&database, &new).await, "key_ring_wrong");
        database.run(whole_ring).await;
        let third = look(&new).await;
        assert_ne!(second, third);
    }

    #[tokio::test]
    async fn a_signing_key_of_an_unknown_kind_is_reported() {
        let row = SigningKeyRow {
            id: Uuid::from_u128(7),
            issuer: Uuid::from_u128(1),
            algorithm: "RS256".to_owned(),
            state: "asleep".to_owned(),
            since: OffsetDateTime::UNIX_EPOCH,
            public_key: serde_json::Value::Null,
            private_key: Vec::new(),
        };
        let error = read(&[row]).unwrap_err();
        assert_eq!(error.code(), "signing_key_unknown");
        assert!(error.to_string().contains(&Uuid::from_u128(7).to_string()));
    }
}
