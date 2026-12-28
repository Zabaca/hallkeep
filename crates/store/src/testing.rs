//! A Postgres database for each test, dropped when the test ends, also when it fails, and two
//! organizations to fill it with.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "only tests use this, and a test that cannot reach its database should stop"
)]

use std::str::FromStr;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use hallkeep_core::{
    Acting, KeyLowered, MembershipId, OrganizationId, OutsideLogin, OutsideLoginId, Permission,
};
use sqlx::postgres::{PgConnectOptions, PgPool};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Executor, PgConnection};
use time::OffsetDateTime;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::turns::Caller;
use crate::{Result, SetupError, Store, setup};

mod fixture;
mod ready;

pub use fixture::{Fixture, Member, Roles, Side};

/// An outside login that nobody set up, of an organization that is not there.
pub fn nobodys_login() -> OutsideLogin {
    OutsideLogin::of(OrganizationId::new(), OutsideLoginId::new(), Uuid::nil())
}

/// Ends a membership as whoever may do so does.
pub async fn end_membership(store: &Store, by: &Acting, membership: MembershipId) -> Result<()> {
    keys_after_ending(store, by, membership).await.map(drop)
}

/// The same, with the keys that do nothing any more because of it.
pub async fn keys_after_ending(
    store: &Store,
    by: &Acting,
    membership: MembershipId,
) -> Result<Vec<KeyLowered>> {
    let now = OffsetDateTime::now_utc();
    let departure = store
        .take_away(by, Permission::ManagePeople, |tx, taking| async move {
            tx.end_membership(&taking, by, membership, now).await
        })
        .await?;
    Ok(departure.keys)
}

/// Takes one turn after another until there is none left, and gives them all. Where a broken line lets
/// everyone in, this would go on for ever, and take all the memory there is.
pub async fn all_turns<T>(one_more: impl AsyncFn() -> Result<T>) -> Vec<T> {
    let mut turns = Vec::new();
    while let Ok(turn) = one_more().await {
        turns.push(turn);
        assert!(turns.len() < 100, "no line has so many turns");
    }
    assert!(!turns.is_empty(), "somebody else has them");
    turns
}

/// Looks again and again until it is so, for much longer than anything takes on a slow machine.
pub async fn until(what: &str, is_so: impl AsyncFn() -> bool) {
    // Real time, also where a test has stopped the clock.
    let begun = std::time::Instant::now();
    while !is_so().await {
        assert!(begun.elapsed().as_secs() < 60, "never came: {what}");
        sleep(Duration::from_millis(5)).await;
    }
}

/// For what goes on until the program ends it.
pub async fn within_a_minute<T>(what: &str, done: impl Future<Output = T>) -> T {
    let done = timeout(Duration::from_secs(60), done).await;
    done.unwrap_or_else(|_| panic!("still goes on: {what}"))
}

/// Takes every turn that there is in the line of a person or an app, until this is dropped.
pub async fn hold_line(store: &Store, of: Uuid) -> impl Sized + use<> {
    let caller = Some(Caller::Unknown);
    all_turns(async || store.people.wait(of, caller, Instant::now()).await).await
}

/// Until so many wait for a turn there.
pub async fn until_waiting(store: &Store, line: Uuid, count: usize) {
    let there = async || store.people.waiting(line) >= count;
    until("so many wait in the line", there).await;
}

/// Lets nothing be changed in the organization until this is dropped, and whatever was read before it stays so.
pub async fn hold_changes(store: &Store, of: hallkeep_core::OrganizationId) -> impl Sized + use<> {
    all_turns(async || store.turns.wait(of.as_uuid(), None, Instant::now()).await).await
}

/// Until so many changes wait there.
pub async fn until_changes_wait(store: &Store, of: hallkeep_core::OrganizationId, count: usize) {
    let there = async || store.turns.changes_waiting(of.as_uuid()) >= count;
    until("so many changes wait", there).await;
}

/// Waits there behind those who do, and has a turn until this is dropped.
pub async fn turn_in(store: &Store, line: Uuid) -> impl Sized + use<> {
    let until = Instant::now() + Duration::from_secs(60);
    let turn = store.people.wait(line, Some(Caller::Unknown), until);
    turn.await.expect("there is a turn in a minute")
}

/// For a test that holds a lock until it has seen who waits. The program gives up a lock after a few
/// seconds, and on a slow server that is over before the test has looked.
#[cfg(test)]
pub(crate) fn patient(store: &Store) -> Store {
    Store {
        limits: crate::scope::Limits::PATIENT,
        ..store.with_patience(Duration::from_secs(60))
    }
}

/// How long a store waits for the database in the tests of this crate. What the program has is over when
/// a machine that is busy with other things stops for a moment. A test that is about giving up says for
/// itself how long that takes. Those of other crates try the program as it is.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 10 });

/// Opens the store as whoever runs the program does: when a slow server has not answered in time, once
/// more.
pub async fn open(url: &str) -> Store {
    for _ in 0..10 {
        let options = setup::options(url).expect("the address is one of a database");
        match Store::open_with(options, PATIENCE, setup::CONNECTIONS).await {
            Err(SetupError::Connect { .. }) => {}
            opened => return opened.expect("the store opens on this database"),
        }
    }
    panic!("the test server does not answer");
}

/// How many transactions this store and its clones began.
pub fn begun(store: &Store) -> u32 {
    store.begun.load(Ordering::Relaxed)
}

/// The Postgres server tests use. `scripts/check` sets it.
const SERVER: &str = "HALLKEEP_TEST_DATABASE_URL";

/// An empty database of a test's own.
///
/// Dropping it holds up the thread until Postgres is done, which can take seconds, so that a test that
/// leaves one behind fails. Where one test runs several cases at once, each with its own, they share a
/// thread: give the databases back and drop them when all are done, or the first case to finish freezes
/// the others halfway.
pub struct TestDatabase {
    server: PgConnectOptions,
    name: String,
    pool: PgPool,
}

impl TestDatabase {
    pub async fn create() -> Self {
        Self::create_with("").await
    }

    /// One that belongs to a login, as where someone made a login and a database for Hallkeep.
    pub async fn create_for(owner: &TestLogin) -> Self {
        Self::create_with(&format!("OWNER {}", owner.name)).await
    }

    async fn create_with(options: &str) -> Self {
        let created = Self::try_create(options).await;
        created.expect("a test database can be created")
    }

    async fn try_create(options: &str) -> std::result::Result<Self, sqlx::Error> {
        let server = server();
        let name = new_name();
        execute(&server, format!("CREATE DATABASE {name} {options}")).await?;
        let pool = PgPool::connect_with(server.clone().database(&name))
            .await
            .expect("the new test database can be reached");
        Ok(Self { server, name, pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// A connection behind the walls: it sees and changes the rows of every organization.
    pub async fn superuser(&self) -> PgConnection {
        let options = self.server.clone().database(&self.name);
        let mut connection = options.connect().await.expect("the database answers");
        connection
            .execute("SET search_path = hallkeep, pg_temp")
            .await
            .expect("the search path can be set");
        connection
    }

    /// Runs statements behind the walls, to set up what a test needs.
    pub async fn run(&self, sql: impl Into<String>) {
        let sql = sql.into();
        let done = self.superuser().await.execute(AssertSqlSafe(sql)).await;
        done.expect("the test's own statement runs");
    }

    /// Sets up one more outside login of this organization.
    pub async fn outside_login(&self, organization: OrganizationId) -> OutsideLogin {
        let id = OutsideLoginId::new();
        self.run(format!(
            "INSERT INTO outside_logins (id, organization_id) VALUES ('{id}', '{organization}')"
        ))
        .await;
        self.outside_login_now(organization, id).await
    }

    /// An outside login of this organization, which is turned on, as it is set up now.
    pub async fn outside_login_now(
        &self,
        organization: OrganizationId,
        id: OutsideLoginId,
    ) -> OutsideLogin {
        let edition = format!("SELECT edition FROM outside_editions WHERE login_id = '{id}'");
        let edition = self.value(edition).await.parse().expect("an edition");
        OutsideLogin::of(organization, id, edition)
    }

    /// The one value that a query finds behind the walls, as text.
    pub async fn value(&self, sql: impl Into<String>) -> String {
        let sql = format!("SELECT ({})::text", sql.into());
        sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut self.superuser().await)
            .await
            .expect("the test's own query finds one value")
    }

    /// Waits until a statement in this database waits for what another has locked, so that a test
    /// can put two things in the order it is about.
    #[cfg(test)]
    pub(crate) async fn until_one_waits(&self) {
        self.until_waiting(1, || false).await;
    }

    /// The same for so many statements, or until something else is so.
    #[cfg(test)]
    pub(crate) async fn until_waiting(&self, count: i64, or: impl Fn() -> bool) {
        self.until_so_many(count, "wait_event_type = 'Lock'", or)
            .await;
    }

    #[cfg(test)]
    async fn until_so_many(&self, count: i64, are: &str, or: impl Fn() -> bool) {
        // One connection for all of it: on a slow machine what waits can be over before the next is open.
        let mut connection = self.superuser().await;
        // Much longer than it takes on such a machine.
        let begun = std::time::Instant::now();
        loop {
            let there: i64 = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT count(*) FROM pg_stat_activity
                WHERE datname = current_database() AND {are}"
            )))
            .fetch_one(&mut connection)
            .await
            .expect("the database says who waits");
            if there >= count || or() {
                return;
            }
            assert!(begun.elapsed().as_secs() < 60, "never so many: {are}");
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    /// Waits until a statement in this database sleeps, which a test has put into a trigger.
    #[cfg(test)]
    pub(crate) async fn until_one_sleeps(&self) {
        self.until_so_many(1, "wait_event = 'PgSleep'", || false)
            .await;
    }

    /// The address of this database, for a program that connects by itself.
    pub fn url(&self) -> String {
        let options = self.server.clone().database(&self.name);
        options.to_url_lossy().to_string()
    }

    /// The address of this database for another login.
    pub fn url_as(&self, login: &TestLogin) -> String {
        let options = self
            .server
            .clone()
            .database(&self.name)
            .username(&login.name)
            .password(PASSWORD);
        options.to_url_lossy().to_string()
    }
}

/// Protects nothing: the login exists for one test, on a throwaway server.
const PASSWORD: &str = "only-for-tests";

/// A login for one test. Create it before the database it is to own, so that it is dropped after.
pub struct TestLogin {
    server: PgConnectOptions,
    pub name: String,
}

impl TestLogin {
    /// `attributes` are those of `CREATE ROLE`, such as `BYPASSRLS`.
    pub async fn create(attributes: &str) -> Self {
        let server = server();
        let name = format!("hallkeep_test_{}", Uuid::now_v7().simple());
        let sql = format!("CREATE ROLE {name} LOGIN PASSWORD '{PASSWORD}' {attributes}");
        execute(&server, sql)
            .await
            .expect("a test login can be created");
        Self { server, name }
    }
}

impl Drop for TestLogin {
    fn drop(&mut self) {
        let dropped = execute_in_drop(&self.server, format!("DROP ROLE {}", self.name));
        if dropped.is_err() && !thread::panicking() {
            panic!("the test login {} was not dropped: {dropped:?}", self.name);
        }
    }
}

impl Drop for TestDatabase {
    fn drop(&mut self) {
        // FORCE, because the pool's connections and those of a program under test may still be open.
        let sql = format!("DROP DATABASE {} WITH (FORCE)", self.name);
        let dropped = execute_in_drop(&self.server, sql);
        // A second panic while a failed test unwinds would end the whole test program.
        if dropped.is_err() && !thread::panicking() {
            panic!(
                "the test database {} was not dropped: {dropped:?}",
                self.name
            );
        }
    }
}

/// `scripts/test-postgres` reads the age of a database left behind out of the id in it.
fn new_name() -> String {
    format!("hallkeep_test_{}", Uuid::now_v7().simple())
}

fn server() -> PgConnectOptions {
    let url = std::env::var(SERVER).unwrap_or_else(|_| {
        panic!("{SERVER} is not set. Run `scripts/check`, or set it to what `scripts/test-postgres` prints")
    });
    PgConnectOptions::from_str(&url).expect("the test database URL is readable")
}

/// Drop cannot wait inside the test's own runtime, so the work gets a thread and a runtime.
fn execute_in_drop(server: &PgConnectOptions, sql: String) -> Result<(), String> {
    let server = server.clone();
    thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime can be built")
            .block_on(execute(&server, sql))
            .map_err(|error| error.to_string())
    })
    .join()
    .unwrap_or_else(|_| Err("the thread for it panicked".to_owned()))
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

    async fn exists(login: &str) -> bool {
        let mut connection = server().connect().await.unwrap();
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_roles WHERE rolname = $1)")
            .bind(login)
            .fetch_one(&mut connection)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_login_is_gone_after_its_test_and_one_left_behind_fails_it() {
        let login = TestLogin::create("").await;
        let name = login.name.clone();
        assert!(exists(&name).await);
        drop(login);
        assert!(!exists(&name).await);

        let missing = TestLogin {
            server: server(),
            name,
        };
        let test = tokio::spawn(async move { drop(missing) });
        assert!(test.await.unwrap_err().is_panic());
    }
}
