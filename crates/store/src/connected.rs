//! Who else is connected to the database, for what may not be done beside a Hallkeep that serves (refusals R76, R77).
//!
//! Anything that is connected counts, whatever it calls itself: a copy can be behind a pooler, which renames it, and an
//! older version has no name of its own. Only a `psql` does not, which is of whoever does this.

use std::time::Duration;

use sqlx::Executor;
use time::OffsetDateTime;
use tokio::time::sleep;

use crate::error::Result;
use crate::scope::{System, Tx};
use crate::setup::SETUP_LOCK;

/// How long is waited for whoever is connected to go, since a program that has just stopped can still be there.
const WAITS: Duration = Duration::from_millis(250);
const LOOKS: u32 = 12;

/// One program on one machine, with all its connections.
#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
pub struct Connected {
    /// What it calls itself, or else its login.
    pub name: String,
    /// None when it is on the machine of the database, or has another login, of which Postgres does not tell.
    pub address: Option<String>,
    pub since: Option<OffsetDateTime>,
}

impl Tx<System> {
    /// Nobody, once this has found nobody: whoever starts Hallkeep after it waits until this transaction is over, and
    /// then finds what came of it.
    pub(crate) async fn alone(&mut self) -> Result<Vec<Connected>> {
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(SETUP_LOCK)
            .execute(self.connection())
            .await?;
        let mut others = Vec::new();
        for look in 0..LOOKS {
            if look > 0 {
                sleep(WAITS).await;
            }
            others = self.who_else_is_connected().await?;
            if others.is_empty() {
                break;
            }
        }
        Ok(others)
    }

    pub(crate) async fn who_else_is_connected(&mut self) -> Result<Vec<Connected>> {
        // A transaction sees the same list each time, until it is told to look again.
        self.connection()
            .execute("SELECT pg_stat_clear_snapshot()")
            .await?;
        // The role that the walls are for is told neither addresses nor times. The login itself is, of its own.
        let role: String = sqlx::query_scalar("SELECT current_setting('role')")
            .fetch_one(self.connection())
            .await?;
        self.take_role("none").await?;
        let others = sqlx::query_as(
            "SELECT coalesce(nullif(application_name, ''), usename::text) AS name, host(client_addr) AS address,
                min(backend_start) AS since
            FROM pg_stat_activity
            WHERE datname = current_database() AND usename IS NOT NULL
                AND application_name NOT IN ('psql', current_setting('application_name'))
            GROUP BY 1, 2 ORDER BY 1, 2",
        );
        let others = others.fetch_all(self.connection()).await?;
        self.take_role(&role).await?;
        Ok(others)
    }

    async fn take_role(&mut self, role: &str) -> Result<()> {
        sqlx::query("SELECT set_config('role', $1, true)")
            .bind(role)
            .execute(self.connection())
            .await?;
        Ok(())
    }
}
