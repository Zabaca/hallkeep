//! A database that is set up once and copied for each test, because the migrations take Postgres longer
//! than most tests do.

use std::fmt::Write;

use aws_lc_rs::digest::{Context, SHA256};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Executor};

use super::{TestDatabase, execute, new_name, server};
use crate::setup::migrate;

/// Any number that nothing else on the server locks.
const LOCK: i64 = 0x6861_6c6c_7265_6164;

impl TestDatabase {
    /// One that is set up and otherwise empty. What tests the setup starts from [`Self::create`].
    /// A table has the same id in each copy, so whoever reads `pg_locks` has to name the database too, or
    /// finds the locks of other tests.
    pub async fn ready() -> Self {
        let model = model();
        let options = format!("TEMPLATE {model}");
        match Self::try_create(&options).await {
            // There is none to copy yet.
            Err(error)
                if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("3D000") =>
            {
                make(&model)
                    .await
                    .expect("a database can be set up to copy");
                Self::try_create(&options).await
            }
            created => created,
        }
        .expect("a test database can be copied")
    }
}

/// The name says all that decides what is in it. Every worktree and every test program on the machine
/// shares the server, and one that has other migrations, or a broken setup, must not leave its own to
/// the others.
fn model() -> String {
    let mut all = Context::new(&SHA256);
    for one in sqlx::migrate!().iter() {
        // Also the number: one that was given another is applied again by no copy.
        all.update(&one.version.to_le_bytes());
        all.update(&one.checksum);
    }
    all.update(include_bytes!("../rights.sql"));
    all.update(include_bytes!("../setup.rs"));
    let mut name = "hallkeep_ready_".to_owned();
    for byte in all.finish().as_ref().iter().take(16) {
        write!(name, "{byte:02x}").expect("a string takes everything");
    }
    name
}

/// It gets its name when it is finished, so nobody copies half of one.
async fn make(model: &str) -> Result<(), sqlx::Error> {
    let server = server();
    // All tests begin at once, and one of them is enough. The lock ends with the connection.
    let mut lock = server.connect().await?;
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(LOCK)
        .execute(&mut lock)
        .await?;
    let made: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_database WHERE datname = $1)")
            .bind(model)
            .fetch_one(&mut lock)
            .await?;
    if !made {
        let name = new_name();
        execute(&server, format!("CREATE DATABASE {name}")).await?;
        let url = server.clone().database(&name).to_url_lossy();
        migrate(url.as_str()).await.expect("the migrations run");
        // One that somebody is connected to cannot be copied.
        for change in ["ALLOW_CONNECTIONS false", &format!("RENAME TO {model}")] {
            let sql = format!("ALTER DATABASE {name} {change}");
            lock.execute(AssertSqlSafe(sql)).await?;
        }
    }
    lock.close().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_ready_database_lacks_no_step_and_an_empty_one_all() {
        let (ready, empty) = (TestDatabase::ready().await, TestDatabase::create().await);
        assert_eq!(migrate(&ready.url()).await.unwrap(), 0);
        let all = sqlx::migrate!().iter().count();
        assert_eq!(migrate(&empty.url()).await.unwrap(), all);
    }

    #[tokio::test]
    async fn what_a_test_does_to_a_ready_database_stays_there() {
        let ready = TestDatabase::ready().await;
        ready.run("CREATE TABLE only_here ()").await;
        let found = "SELECT to_regclass('hallkeep.only_here') IS NOT NULL";
        assert_eq!(ready.value(found).await, "true");
        assert_eq!(TestDatabase::ready().await.value(found).await, "false");
    }
}
