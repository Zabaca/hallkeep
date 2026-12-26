//! The key ring and the signing keys, brought together with the tables they are kept in. `keys`
//! judges and `store` holds other running copies back meanwhile.

use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::IssuerId;
use hallkeep_keys::{
    Algorithm, Change, KeyRing, KeySet, KnownKeys, LibraryFailed, PastKey, RingCheck, RingError,
    Sealed, SigningKey, State, rotate,
};
use hallkeep_keys::{Keys, KeysNow};
use hallkeep_store::{PastKeyRow, SetupError, SigningKeyChange, SigningKeyRow, Store};
use time::OffsetDateTime;
use tokio::sync::{Notify, watch};
use tokio::time::timeout;
use uuid::Uuid;

/// How often the signing keys are looked at. `keys` counts on it: see `READ_AGAIN_WITHIN` there.
const EVERY: Duration = Duration::from_secs(60 * 60);
/// How soon again when that failed, or when there is no issuer yet whose keys could be made.
const AGAIN: Duration = Duration::from_secs(60);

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
        }
    }
}

/// A database that is ready, and the key ring that opens it. There is no other way to begin: with a
/// key ring that lacks a ring key the database was used with, nothing starts.
pub struct Opened {
    store: Store,
    ring: Arc<KeyRing>,
    /// The keys as they were last read, for whoever signs.
    keys: watch::Sender<Option<Arc<Keys>>>,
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
        let keys = watch::Sender::new(None);
        Ok(Self {
            store,
            ring: Arc::new(ring),
            keys,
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

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Makes, activates, retires and removes the signing keys of every issuer as their time comes.
    /// Safe to call at any time and from several copies at once. Says how soon to do it again.
    pub async fn rotate_signing_keys(&self, now: OffsetDateTime) -> Result<Duration, KeysError> {
        let issuers = self.store.issuers().await?;
        for issuer in &issuers {
            self.rotate_keys_of(*issuer, now).await?;
        }
        Ok(if issuers.is_empty() { AGAIN } else { EVERY })
    }

    async fn rotate_keys_of(&self, issuer: IssuerId, now: OffsetDateTime) -> Result<(), KeysError> {
        let judge = |rows: &[SigningKeyRow]| {
            let (keys, id) = (read(rows)?, Uuid::now_v7());
            let algorithm = Algorithm::default();
            let changes = rotate(&self.ring, issuer.as_uuid(), algorithm, &keys, id, now)?;
            changes.into_iter().map(stored).collect()
        };
        let rows = self.store.change_signing_keys(issuer, now, judge).await??;
        // One that does not open is noticed here, and not first by someone who signs in.
        let rows = read(&rows)?;
        let (published, left_out) = KeySet::published(&self.ring, &rows, issuer.as_uuid(), now);
        for error in left_out {
            tracing::error!(code = error.code(), "{error}");
        }
        let active = rows.iter().find(|key| key.state == State::Active);
        let past = self.store.past_signing_keys(issuer).await?;
        let past = past.iter().map(read_past).collect::<Result<Vec<_>, _>>()?;
        // Without one that signs, what was read before goes on until it is too old.
        if let Some(Ok(signer)) = active.map(|key| key.open(&self.ring, now)) {
            let keys = Arc::new(Keys {
                signer,
                known: KnownKeys::new(&published, &past),
                published,
            });
            self.keys.send_replace(Some(keys));
        }
        Ok(())
    }

    /// Looks after the signing keys for as long as the program runs, and at once when setup has made
    /// an issuer that has none. One time that fails is made up for by the next.
    pub async fn keep_signing_keys(&self, set_up: &Notify) {
        loop {
            let looked = self.rotate_signing_keys(OffsetDateTime::now_utc()).await;
            let next = looked.unwrap_or_else(|error| {
                tracing::error!(code = error.code(), "{error}");
                AGAIN
            });
            let _ = timeout(next, set_up.notified()).await;
        }
    }
}

fn read(rows: &[SigningKeyRow]) -> Result<Vec<SigningKey>, KeysError> {
    let read = |row: &SigningKeyRow| {
        Some(SigningKey {
            id: row.id,
            issuer: row.issuer,
            algorithm: Algorithm::from_name(&row.algorithm)?,
            state: State::from_name(&row.state)?,
            since: row.since,
            private_key: Sealed::from_bytes(row.private_key.clone()),
            public_key: serde_json::from_value(row.public_key.clone()).ok()?,
        })
    };
    rows.iter()
        .map(|row| read(row).ok_or(KeysError::Unknown { id: row.id }))
        .collect()
}

fn read_past(row: &PastKeyRow) -> Result<PastKey, KeysError> {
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
    use hallkeep_keys::{ACTIVE_FOR, PUBLISHED_AHEAD, RETIRED_FOR};
    use hallkeep_store::testing::TestDatabase;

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
        // The right one does go on to it. It is there already, which is what stops it here.
        let went_on = refused(&database, &right).await;
        assert!(went_on.starts_with("database_"), "{went_on}");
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
        assert_eq!(look(start).await, AGAIN);
        let signs = copies.each_ref().map(Opened::keys);
        assert!(signs.iter().all(|keys| keys.borrow().is_none()));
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
        let nothing = |_: &[SigningKeyRow]| Ok::<_, ()>(Vec::new());
        let now = start + ACTIVE_FOR;
        let rows = copies[0].store.change_signing_keys(rows[0], now, nothing);
        let keys = read(&rows.await.unwrap().unwrap()).unwrap();
        assert_eq!(keys[0].algorithm, Algorithm::Rs256);
        assert!(keys[0].open(&copies[1].ring, now).is_ok());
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
