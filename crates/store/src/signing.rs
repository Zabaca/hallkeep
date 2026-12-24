//! The issuer's signing keys and the check values of the key ring, as rows. What they mean is the
//! `keys` crate's business, and the `hallkeep` crate brings the two together.
//!
//! Whoever changes them has to have read them first, with every other running copy held back in
//! between. So reading for a change, judging and changing is one call.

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

#[derive(Debug)]
pub enum SigningKeyChange {
    Add(SigningKeyRow),
    Activate(Uuid),
    Retire(Uuid),
    Remove(Uuid),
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

    /// Gives `judge` the issuer's signing keys, makes the changes it returns in their order, and
    /// answers with the keys as they are then. An error of its own comes back inside, and then
    /// nothing is changed.
    pub async fn change_signing_keys<E>(
        &self,
        issuer: IssuerId,
        now: OffsetDateTime,
        judge: impl Fn(&[SigningKeyRow]) -> Result<Vec<SigningKeyChange>, E>,
    ) -> Result<Result<Vec<SigningKeyRow>, E>> {
        let judge = &judge;
        self.system(System::Signing, |mut tx| async move {
            tx.lock("signing_keys").await?;
            let keys = tx.signing_keys(issuer).await?;
            let changes = match judge(&keys) {
                Ok(changes) => changes,
                Err(error) => return Ok((tx, Err(error))),
            };
            for change in changes {
                let event = tx.change_signing_key(change, issuer, now).await?;
                tx.record(Actor::System, &event).await?;
            }
            let keys = tx.signing_keys(issuer).await?;
            Ok((tx, Ok(keys)))
        })
        .await
    }
}

impl Tx<System> {
    /// Until the transaction ends, no other can lock or change the table. Reading it goes on.
    async fn lock(&mut self, table: &'static str) -> Result<()> {
        let sql = format!("LOCK TABLE {table} IN SHARE ROW EXCLUSIVE MODE");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(self.connection())
            .await?;
        Ok(())
    }

    async fn signing_keys(&mut self, issuer: IssuerId) -> Result<Vec<SigningKeyRow>> {
        let keys = sqlx::query_as(
            "SELECT id, issuer_id, algorithm, state, since, public_key, private_key
            FROM signing_keys WHERE issuer_id = $1 ORDER BY id",
        )
        .bind(issuer.as_uuid())
        .fetch_all(self.connection())
        .await?;
        Ok(keys)
    }

    async fn change_signing_key(
        &mut self,
        change: SigningKeyChange,
        issuer: IssuerId,
        now: OffsetDateTime,
    ) -> Result<Event> {
        let enter = "UPDATE signing_keys SET state = $3, since = $4
            WHERE issuer_id = $1 AND id = $2";
        let (query, event) = match change {
            SigningKeyChange::Add(key) => (
                sqlx::query(
                    "INSERT INTO signing_keys
                        (issuer_id, id, algorithm, state, since, public_key, private_key)
                    VALUES ($1, $2, $3, $4, $5, $6, $7)",
                )
                .bind(issuer.as_uuid())
                .bind(key.id)
                .bind(key.algorithm)
                .bind(key.state)
                .bind(key.since)
                .bind(key.public_key)
                .bind(key.private_key),
                Event::SigningKeyAdded { key: key.id },
            ),
            SigningKeyChange::Activate(key) => (
                sqlx::query(enter)
                    .bind(issuer.as_uuid())
                    .bind(key)
                    .bind("active")
                    .bind(now),
                Event::SigningKeyActivated { key },
            ),
            SigningKeyChange::Retire(key) => (
                sqlx::query(enter)
                    .bind(issuer.as_uuid())
                    .bind(key)
                    .bind("retired")
                    .bind(now),
                Event::SigningKeyRetired { key },
            ),
            SigningKeyChange::Remove(key) => (
                sqlx::query("DELETE FROM signing_keys WHERE issuer_id = $1 AND id = $2")
                    .bind(issuer.as_uuid())
                    .bind(key),
                Event::SigningKeyRemoved { key },
            ),
        };
        query.execute(self.connection()).await?;
        Ok(event)
    }
}
