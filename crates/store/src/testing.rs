//! A Postgres database for each test, dropped when the test ends, also when it fails.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "only tests use this, and a test that cannot reach its database should stop"
)]

use std::str::FromStr;
use std::thread;

use sqlx::postgres::{PgConnectOptions, PgPool};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Executor};
use uuid::Uuid;

/// The Postgres server tests use. `scripts/check` sets it.
const SERVER: &str = "HALLKEEP_TEST_DATABASE_URL";

/// An empty database of a test's own.
pub struct TestDatabase {
    server: PgConnectOptions,
    name: String,
    pool: PgPool,
}

impl TestDatabase {
    pub async fn create() -> Self {
        let url = std::env::var(SERVER).unwrap_or_else(|_| {
            panic!("{SERVER} is not set. Run `scripts/check`, or set it to what `scripts/test-postgres` prints")
        });
        let server = PgConnectOptions::from_str(&url).expect("the test database URL is readable");
        // `scripts/test-postgres` reads the age of a database left behind out of this id.
        let name = format!("hallkeep_test_{}", Uuid::now_v7().simple());
        execute(&server, format!("CREATE DATABASE {name}"))
            .await
            .expect("a test database can be created");
        let pool = PgPool::connect_with(server.clone().database(&name))
            .await
            .expect("the new test database can be reached");
        Self { server, name, pool }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// The address of this database, for a program that connects by itself.
    pub fn url(&self) -> String {
        let options = self.server.clone().database(&self.name);
        options.to_url_lossy().to_string()
    }
}

impl Drop for TestDatabase {
    fn drop(&mut self) {
        let server = self.server.clone();
        // FORCE, because the pool's connections and those of a program under test may still be open.
        let sql = format!("DROP DATABASE {} WITH (FORCE)", self.name);
        // Drop cannot wait inside the test's own runtime, so the work gets a thread and a runtime.
        let dropped = thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime can be built")
                .block_on(execute(&server, sql))
        })
        .join();
        // A second panic while a failed test unwinds would end the whole test program.
        if !matches!(dropped, Ok(Ok(()))) && !thread::panicking() {
            panic!(
                "the test database {} was not dropped: {dropped:?}",
                self.name
            );
        }
    }
}

async fn execute(server: &PgConnectOptions, sql: String) -> Result<(), sqlx::Error> {
    let mut connection = server.connect().await?;
    connection.execute(AssertSqlSafe(sql)).await?;
    connection.close().await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn name_at(options: PgConnectOptions) -> Result<String, sqlx::Error> {
        let mut connection = options.connect().await?;
        sqlx::query_scalar("SELECT current_database()::text")
            .fetch_one(&mut connection)
            .await
    }

    #[tokio::test]
    async fn each_test_gets_its_own_database() {
        let (a, b) = (TestDatabase::create().await, TestDatabase::create().await);
        a.pool().execute("CREATE TABLE only_in_a ()").await.unwrap();
        assert!(b.pool().execute("SELECT FROM only_in_a").await.is_err());
    }

    #[tokio::test]
    async fn the_url_leads_to_the_same_database() {
        let database = TestDatabase::create().await;
        let options = PgConnectOptions::from_str(&database.url()).unwrap();
        assert_eq!(name_at(options).await.unwrap(), database.name);
    }

    #[tokio::test]
    async fn the_database_is_gone_after_a_test_that_fails() {
        let database = TestDatabase::create().await;
        let options = database.server.clone().database(&database.name);
        assert!(name_at(options.clone()).await.is_ok());

        let test = tokio::spawn(async move {
            let _database = database;
            panic!("this test fails on purpose");
        });
        assert!(test.await.unwrap_err().is_panic());

        let error = name_at(options).await.unwrap_err();
        let code = error.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("3D000"), "{error}");
    }

    #[tokio::test]
    async fn a_test_that_leaves_its_database_behind_fails() {
        let mut database = TestDatabase::create().await;
        let leftover = std::mem::replace(&mut database.name, "hallkeep_test_missing".to_owned());

        let test = tokio::spawn(async move { drop(database) });
        assert!(test.await.unwrap_err().is_panic());

        let server = PgConnectOptions::from_str(&std::env::var(SERVER).unwrap()).unwrap();
        execute(&server, format!("DROP DATABASE {leftover} WITH (FORCE)"))
            .await
            .unwrap();
    }
}
