//! The issuer's signing keys and the check values of the key ring, as rows. What they mean is the
//! `keys` crate's business, and the `hallkeep` crate brings the two together.
//!
//! Whoever changes them has to have read them first, and nothing may have changed in between. A check
//! value is judged with every other running copy held back. A signing key takes too long to make for
//! that: it is made between two transactions, and the second does nothing when they changed.

use hallkeep_core::{Actor, Event, IssuerId};
use serde_json::Value;
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::scope::{System, Tx};

#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct SigningKeyRow {
    pub id: Uuid,
    #[sqlx(rename = "issuer_id")]
    pub issuer: Uuid,
    pub algorithm: String,
    pub state: String,
    /// When it entered its state.
    pub since: OffsetDateTime,
    pub public_key: Value,
    /// Sealed.
    pub private_key: Vec<u8>,
}

/// The public half of a key that was removed, which stays for good. A key signs for three months, so
/// there are four a year.
#[derive(Clone, Debug, PartialEq, FromRow)]
pub struct PastKeyRow {
    pub id: Uuid,
    pub algorithm: String,
    pub public_key: Value,
}

#[derive(Debug)]
pub enum SigningKeyChange {
    Add(SigningKeyRow),
    Activate(Uuid),
    Retire(Uuid),
    /// Its private half goes, and it is among the [`Store::past_signing_keys`].
    Remove(Uuid),
}

/// What has to change in an issuer's signing keys.
#[derive(Debug)]
pub struct JudgedKeys {
    /// The keys it was worked out from.
    pub rows: Vec<SigningKeyRow>,
    pub changes: Vec<SigningKeyChange>,
    /// When that was begun, by the clock of this machine.
    pub begun: OffsetDateTime,
}

impl JudgedKeys {
    /// A machine can stand still for days after a key was made. Stored then, it would count as published
    /// since before any app could see it, and sign at once.
    pub fn is_late(&self) -> bool {
        OffsetDateTime::now_utc() - self.begun >= time::Duration::MINUTE
    }
}

impl Store {
    /// Gives `judge` every check value there is, and stores the one it returns. An error of its own
    /// comes back inside, and then nothing is stored.
    pub async fn check_key_ring<E>(
        &self,
        judge: impl Fn(&[Vec<u8>]) -> Result<Option<Vec<u8>>, E>,
    ) -> Result<Result<(), E>> {
        let judge = &judge;
        self.system(System::Signing, |mut tx| async move {
            tx.lock("key_ring_checks").await?;
            let checks: Vec<Vec<u8>> =
                sqlx::query_scalar("SELECT sealed FROM key_ring_checks ORDER BY id")
                    .fetch_all(tx.connection())
                    .await?;
            let new = match judge(&checks) {
                Ok(new) => new,
                Err(error) => return Ok((tx, Err(error))),
            };
            if let Some(sealed) = new {
                sqlx::query("INSERT INTO key_ring_checks (id, sealed) VALUES ($1, $2)")
                    .bind(Uuid::now_v7())
                    .bind(sealed)
                    .execute(tx.connection())
                    .await?;
                tx.record(Actor::System, &Event::RingKeyAdded).await?;
            }
            Ok((tx, Ok(())))
        })
        .await
    }

    /// There is none until setup has made one.
    pub async fn issuers(&self) -> Result<Vec<IssuerId>> {
        self.system(System::Signing, |mut tx| async move {
            let issuers: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM issuers ORDER BY id")
                .fetch_all(tx.connection())
                .await?;
            Ok((tx, issuers.into_iter().map(IssuerId::from_uuid).collect()))
        })
        .await
    }

    /// The issuer's signing keys, but for those that were removed.
    pub async fn signing_keys(&self, issuer: IssuerId) -> Result<Vec<SigningKeyRow>> {
        self.system(System::Signing, |mut tx| async move {
            let keys = tx.signing_keys(issuer).await?;
            Ok((tx, keys))
        })
        .await
    }

    /// Makes the changes in their order, and answers with the keys as they are then. When another copy
    /// was first, nothing is changed. None when it is too late for them, and nothing is changed either.
    pub async fn change_signing_keys(
        &self,
        issuer: IssuerId,
        now: OffsetDateTime,
        judged: &JudgedKeys,
    ) -> Result<Option<Vec<SigningKeyRow>>> {
        self.system(System::Signing, |mut tx| async move {
            tx.lock("signing_keys").await?;
            let keys = tx.signing_keys(issuer).await?;
            if keys != judged.rows {
                return Ok((tx, Some(keys)));
            }
            // Only here: whatever was in the way of the lock is over.
            if judged.is_late() {
                return Ok((tx, None));
            }
            for change in &judged.changes {
                if let Some(event) = tx.change_signing_key(change, issuer, now).await? {
                    tx.record(Actor::System, &event).await?;
                }
            }
            let keys = tx.signing_keys(issuer).await?;
            Ok((tx, Some(keys)))
        })
        .await
    }

    /// What is left of the issuer's keys that were removed.
    pub async fn past_signing_keys(&self, issuer: IssuerId) -> Result<Vec<PastKeyRow>> {
        self.system(System::Signing, |mut tx| async move {
            let keys = sqlx::query_as(
                "SELECT id, algorithm, public_key FROM signing_keys
                WHERE issuer_id = $1 AND state = 'past' ORDER BY id",
            )
            .bind(issuer.as_uuid())
            .fetch_all(tx.connection())
            .await?;
            Ok((tx, keys))
        })
        .await
    }
}

impl Tx<System> {
    /// Until the transaction ends, no other can lock or change the table. Reading it goes on.
    pub(crate) async fn lock(&mut self, table: &'static str) -> Result<()> {
        let sql = format!("LOCK TABLE {table} IN SHARE ROW EXCLUSIVE MODE");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(self.connection())
            .await?;
        Ok(())
    }

    async fn signing_keys(&mut self, issuer: IssuerId) -> Result<Vec<SigningKeyRow>> {
        let keys = sqlx::query_as(
            "SELECT id, issuer_id, algorithm, state, since, public_key, private_key
            FROM signing_keys WHERE issuer_id = $1 AND state <> 'past' ORDER BY id",
        )
        .bind(issuer.as_uuid())
        .fetch_all(self.connection())
        .await?;
        Ok(keys)
    }

    /// None when there is no such key, and so nothing was changed.
    pub(crate) async fn change_signing_key(
        &mut self,
        change: &SigningKeyChange,
        issuer: IssuerId,
        now: OffsetDateTime,
    ) -> Result<Option<Event>> {
        let enter = "UPDATE signing_keys SET state = $3, since = $4
            WHERE issuer_id = $1 AND id = $2 AND state <> 'past'";
        let (query, event) = match change {
            SigningKeyChange::Add(key) => (
                sqlx::query(
                    "INSERT INTO signing_keys
                        (issuer_id, id, algorithm, state, since, public_key, private_key)
                    VALUES ($1, $2, $3, $4, $5, $6, $7)",
                )
                .bind(issuer.as_uuid())
                .bind(key.id)
                .bind(&key.algorithm)
                .bind(&key.state)
                .bind(key.since)
                .bind(&key.public_key)
                .bind(&key.private_key),
                Event::SigningKeyAdded { key: key.id },
            ),
            &SigningKeyChange::Activate(key) => (
                sqlx::query(enter)
                    .bind(issuer.as_uuid())
                    .bind(key)
                    .bind("active")
                    .bind(now),
                Event::SigningKeyActivated { key },
            ),
            &SigningKeyChange::Retire(key) => (
                sqlx::query(enter)
                    .bind(issuer.as_uuid())
                    .bind(key)
                    .bind("retired")
                    .bind(now),
                Event::SigningKeyRetired { key },
            ),
            &SigningKeyChange::Remove(key) => (
                sqlx::query(
                    "UPDATE signing_keys SET state = 'past', since = $3, private_key = NULL
                    WHERE issuer_id = $1 AND id = $2 AND state <> 'past'",
                )
                .bind(issuer.as_uuid())
                .bind(key)
                .bind(now),
                Event::SigningKeyRemoved { key },
            ),
        };
        let changed = query.execute(self.connection()).await?.rows_affected();
        Ok((changed > 0).then_some(event))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use tokio::sync::Barrier;
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::{Fixture, TestDatabase, open};

    fn row(id: u128, issuer: Uuid, state: &str, since: OffsetDateTime) -> SigningKeyRow {
        SigningKeyRow {
            id: Uuid::from_u128(id),
            issuer,
            algorithm: "ES256".to_owned(),
            state: state.to_owned(),
            since,
            public_key: json!({ "id": id.to_string() }),
            private_key: vec![7; 3],
        }
    }

    /// Just worked out from these.
    fn judged(rows: &[SigningKeyRow], changes: impl Into<Vec<SigningKeyChange>>) -> JudgedKeys {
        JudgedKeys {
            rows: rows.to_vec(),
            changes: changes.into(),
            begun: OffsetDateTime::now_utc(),
        }
    }

    async fn log(database: &TestDatabase) -> String {
        let sql = "SELECT string_agg(kind || ' ' || details || ' ' || actor, ', ' ORDER BY id)
            FROM audit_log WHERE kind LIKE '%_key_%'";
        database.value(sql).await
    }

    /// Two copies of the program with key rings of their own, each of which would be the first.
    #[tokio::test]
    async fn of_two_key_rings_at_once_on_a_new_database_one_is_refused() {
        let database = TestDatabase::create().await;
        let mut tries = JoinSet::new();
        // Opened first, so that nothing but the check itself keeps them apart.
        let mut stores = Vec::new();
        for _ in 0..20 {
            stores.push(open(&database.url()).await);
        }
        let together = Arc::new(Barrier::new(stores.len()));
        for (store, ring) in stores.into_iter().zip(0_u8..) {
            let together = together.clone();
            tries.spawn(async move {
                let judge = |checks: &[Vec<u8>]| match checks {
                    [] => Ok(Some(vec![ring % 2])),
                    [check] if *check == [ring % 2] => Ok(None),
                    _ => Err(()),
                };
                store.issuers().await.unwrap();
                together.wait().await;
                store.check_key_ring(judge).await.unwrap()
            });
        }
        let opened = tries.join_all().await.iter().filter(|r| r.is_ok()).count();
        assert_eq!(opened, 10);
        let stored = database.value("SELECT count(*) FROM key_ring_checks").await;
        assert_eq!(stored, "1");
        assert_eq!(log(&database).await, "ring_key_added {} system");
    }

    #[tokio::test]
    async fn of_20_copies_that_miss_a_signing_key_one_makes_it() {
        let fixture = Fixture::create().await;
        let (issuer, now) = (fixture.issuer, OffsetDateTime::UNIX_EPOCH);
        let mut tries = JoinSet::new();
        let together = Arc::new(Barrier::new(20));
        for id in 1..=20 {
            let (store, together) = (fixture.store.clone(), together.clone());
            tries.spawn(async move {
                let before = store.signing_keys(issuer).await.unwrap();
                // All of them have found that it is missing before the first makes it.
                together.wait().await;
                let new = SigningKeyChange::Add(row(id, issuer.as_uuid(), "active", now));
                let judged = judged(&before, [new]);
                let keys = store.change_signing_keys(issuer, now, &judged).await;
                let keys = keys.unwrap().unwrap();
                assert_eq!(keys.len(), before.len() + 1);
                keys
            });
        }
        let found = tries.join_all().await;
        assert!(found.iter().all(|keys| *keys == found[0]));
        assert_eq!(
            log(&fixture.database).await.matches("_added").count(),
            1,
            "the others said that they made one too"
        );
    }

    /// Another copy was faster, with a change to a key that is there.
    #[tokio::test]
    async fn what_was_judged_on_other_signing_keys_is_not_done() {
        let fixture = Fixture::create().await;
        let (store, issuer) = (&fixture.store, fixture.issuer);
        fixture.database.run("DELETE FROM signing_keys").await;
        let now = OffsetDateTime::UNIX_EPOCH;
        let add = |id| SigningKeyChange::Add(row(id, issuer.as_uuid(), "active", now));
        let change = async |judged| store.change_signing_keys(issuer, now, &judged).await;
        let first = change(judged(&[], [add(1)])).await.unwrap().unwrap();
        assert_eq!(store.signing_keys(issuer).await.unwrap(), first);
        let id = Uuid::from_u128(1);
        let retired = change(judged(&first, [SigningKeyChange::Retire(id)])).await;
        let retired = retired.unwrap().unwrap();
        assert_eq!(retired[0].state, "retired");
        let before = log(&fixture.database).await;
        for late in [
            vec![SigningKeyChange::Remove(id)],
            vec![SigningKeyChange::Retire(id), add(2)],
        ] {
            let keys = change(judged(&first, late)).await;
            assert_eq!(keys.unwrap().as_ref(), Some(&retired));
        }
        assert_eq!(log(&fixture.database).await, before);
    }

    /// The machine stood still, or something was in the way, and the minute ended meanwhile.
    #[tokio::test]
    async fn a_signing_key_that_comes_too_late_is_not_stored() {
        let fixture = Fixture::create().await;
        let (store, issuer) = (&fixture.store, fixture.issuer);
        fixture.database.run("DELETE FROM signing_keys").await;
        let mut lock = fixture.database.superuser().await;
        let hold = "BEGIN; LOCK TABLE signing_keys IN SHARE ROW EXCLUSIVE MODE";
        sqlx::raw_sql(hold).execute(&mut lock).await.unwrap();
        let now = OffsetDateTime::now_utc();
        let new = SigningKeyChange::Add(row(1, issuer.as_uuid(), "active", now));
        let mut judged = judged(&[], [new]);
        judged.begun -= time::Duration::seconds(59);
        let let_go = async {
            fixture.database.until_one_waits().await;
            while !judged.is_late() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            sqlx::raw_sql("COMMIT").execute(&mut lock).await.unwrap();
        };
        let changed = store.change_signing_keys(issuer, now, &judged);
        let (changed, ()) = tokio::join!(changed, let_go);
        assert_eq!(changed, Ok(None));
        assert_eq!(store.signing_keys(issuer).await.unwrap(), []);
    }

    #[tokio::test]
    async fn signing_keys_change_in_order_or_not_at_all() {
        let fixture = Fixture::create().await;
        let (store, issuer) = (&fixture.store, fixture.issuer);
        assert_eq!(store.issuers().await.unwrap(), [issuer]);
        fixture.database.run("DELETE FROM signing_keys").await;
        let (then, now) = (
            OffsetDateTime::UNIX_EPOCH,
            OffsetDateTime::UNIX_EPOCH + time::Duration::DAY,
        );
        let key = |id, state, since| row(id, issuer.as_uuid(), state, since);
        let id = Uuid::from_u128;

        let add = [("retired", 1), ("active", 2), ("next", 3)];
        let add = add.map(|(state, id)| SigningKeyChange::Add(key(id, state, then)));
        let change = async |now, judged| {
            let changed = store.change_signing_keys(issuer, now, &judged).await;
            changed.map(Option::unwrap)
        };
        let keys = change(then, judged(&[], add)).await;
        let before = vec![
            key(1, "retired", then),
            key(2, "active", then),
            key(3, "next", then),
        ];
        assert_eq!(keys.unwrap(), before);

        // Only one can be active, so in another order the database refuses, and nothing is changed.
        let wrong = [
            SigningKeyChange::Remove(id(1)),
            SigningKeyChange::Activate(id(3)),
            SigningKeyChange::Retire(id(2)),
        ];
        assert!(change(now, judged(&before, wrong)).await.is_err());
        let rotate = [
            SigningKeyChange::Retire(id(2)),
            SigningKeyChange::Activate(id(3)),
            SigningKeyChange::Remove(id(1)),
        ];
        let keys = change(now, judged(&before, rotate)).await;
        let after = vec![key(2, "retired", now), key(3, "active", now)];
        assert_eq!(keys.unwrap(), after);

        // Another issuer's keys are not touched, and nothing is said to have happened.
        let every = |key| {
            [
                SigningKeyChange::Activate(key),
                SigningKeyChange::Retire(key),
                SigningKeyChange::Remove(key),
            ]
        };
        let (other, changes) = (IssuerId::new(), judged(&[], every(id(3))));
        let keys = store.change_signing_keys(other, now, &changes).await;
        assert_eq!(keys.unwrap(), Some(vec![]));
        assert_eq!(store.signing_keys(issuer).await.unwrap(), after);

        // What is left of the one that was removed, which comes back to no other state.
        let past = PastKeyRow {
            id: id(1),
            algorithm: "ES256".to_owned(),
            public_key: json!({ "id": "1" }),
        };
        let keys = change(now, judged(&after, every(id(1)))).await;
        assert_eq!(keys.unwrap(), after);
        let kept = store.past_signing_keys(issuer).await.unwrap();
        assert_eq!(kept, [past]);
        let none = store.past_signing_keys(IssuerId::new()).await.unwrap();
        assert_eq!(none, []);
        let private = "SELECT count(private_key) FROM signing_keys WHERE state = 'past'";
        assert_eq!(fixture.database.value(private).await, "0");

        let kinds: Vec<_> = log(&fixture.database)
            .await
            .split(", ")
            .map(|entry| entry.split(' ').next().unwrap().to_owned())
            .collect();
        assert_eq!(
            kinds,
            [
                "signing_key_added",
                "signing_key_added",
                "signing_key_added",
                "signing_key_retired",
                "signing_key_activated",
                "signing_key_removed"
            ]
        );
    }
}
