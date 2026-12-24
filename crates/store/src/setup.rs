//! Getting a database ready: its schema, the role the program works as, and the refusal to run with
//! a role that the walls do not hold.

use std::str::FromStr;
use std::time::Duration;

use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Executor, PgConnection};
use tokio::time::{Instant, sleep, timeout_at};

use crate::Store;
use crate::error::Error;

static MIGRATIONS: Migrator = sqlx::migrate!();

/// Any number will do, as long as every copy of the program uses the same one in a database.
const SETUP_LOCK: i64 = 0x6861_6c6c_6b65_6570;
const PATIENCE: Duration = Duration::from_secs(10);
const CONNECTIONS: u32 = 10;

/// Why Hallkeep cannot start on this database.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SetupError {
    // The address is not repeated: it usually holds a password.
    #[error(
        "The address of the database cannot be read. It looks like postgres://name:password@host:5432/database, with special characters in the password percent-encoded."
    )]
    Address,
    #[error(
        "Hallkeep cannot connect to the database: {reason}. Check its address and that it runs."
    )]
    Connect { reason: String },
    #[error("This is Postgres {found}, and Hallkeep needs 16 or later. Use a newer Postgres.")]
    TooOld { found: String },
    #[error(
        "Hallkeep would work as the database role {role}, which {why}, so Postgres would not keep organizations apart. Give Hallkeep a login that is neither a superuser nor has BYPASSRLS and that owns its database, or let this login switch to the role made for it. As a superuser: CREATE ROLE hallkeep_app NOLOGIN; GRANT hallkeep_app TO {login};"
    )]
    SkipsWalls {
        role: String,
        login: String,
        why: &'static str,
    },
    #[error(
        "The database login {login} may not set up or use Hallkeep's tables. Use the login that owns the database. To keep this one, run `hallkeep migrate` as a superuser first, and then: GRANT hallkeep_app TO {login};"
    )]
    NoRights { login: String },
    #[error(
        "This database was set up by a newer Hallkeep. Run that version or a later one; an older one cannot use it."
    )]
    NewerSchema,
    #[error(
        "The database could not be brought up to date, and its last step was undone: {reason}. Please report this."
    )]
    Migration { reason: String },
    #[error(
        "The database went away during setup. Start Hallkeep again: setup continues where it was."
    )]
    Interrupted,
}

impl SetupError {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Address => "database_address_unreadable",
            Self::Connect { .. } => "database_connection_failed",
            Self::TooOld { .. } => "database_too_old",
            Self::SkipsWalls { .. } => "database_role_skips_walls",
            Self::NoRights { .. } => "database_role_without_rights",
            Self::NewerSchema => "database_schema_newer",
            Self::Migration { .. } => "database_migration_failed",
            Self::Interrupted => "database_interrupted",
        }
    }
}

/// The role the program's queries run as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// `hallkeep_app`, which owns nothing and has only the rights in `rights.sql`.
    App,
    /// The login itself, where it may not create or use `hallkeep_app`. The walls hold for it too,
    /// although it owns the tables, because row security is forced.
    Login,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::App => "hallkeep_app",
            Self::Login => "NONE",
        }
    }

    /// For a whole connection. `pg_temp` is named so that Postgres does not put it first.
    fn set(self) -> String {
        format!(
            "SET ROLE {}; SET search_path = hallkeep, pg_temp",
            self.name()
        )
    }

    /// For a transaction, whatever the connection was left with.
    pub(crate) fn set_local(self) -> String {
        format!(
            "SET LOCAL ROLE {}; SET LOCAL search_path = hallkeep, pg_temp",
            self.name()
        )
    }
}

/// Brings the database at `url` up to date and says how many steps that took. The login needs the
/// right to create a schema there. Several copies of the program can do this at once.
pub async fn migrate(url: &str) -> Result<usize, SetupError> {
    let mut connection = connect(&options(url)?, PATIENCE).await?;
    let (_, steps) = prepare(&mut connection, false).await?;
    Ok(steps)
}

impl Store {
    /// Brings the database at `url` up to date and opens it, or says why Hallkeep must not run on it.
    pub async fn open(url: &str) -> Result<Self, SetupError> {
        Self::open_with(options(url)?, PATIENCE, CONNECTIONS).await
    }

    pub(crate) async fn open_with(
        options: PgConnectOptions,
        patience: Duration,
        connections: u32,
    ) -> Result<Self, SetupError> {
        let mut connection = connect(&options, patience).await?;
        let (role, _) = prepare(&mut connection, true).await?;
        // Nothing waits on how it closes.
        let _ = connection.close().await;

        let pool = PgPoolOptions::new()
            .max_connections(connections)
            .acquire_timeout(patience)
            // Each transaction sets this again. It is set here too so that a statement outside one
            // would find nothing, not everything.
            .after_connect(move |connection, _| {
                Box::pin(async move {
                    connection.execute(AssertSqlSafe(role.set())).await?;
                    Ok(())
                })
            })
            .connect_lazy_with(options);
        Ok(Self {
            pool,
            role,
            patience,
        })
    }
}

fn options(url: &str) -> Result<PgConnectOptions, SetupError> {
    // The library takes any scheme and would then fail on something less clear.
    if !["postgres://", "postgresql://"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
    {
        return Err(SetupError::Address);
    }
    PgConnectOptions::from_str(url).map_err(|_| SetupError::Address)
}

/// Connects, and waits a while for a database that is starting.
async fn connect(
    options: &PgConnectOptions,
    patience: Duration,
) -> Result<PgConnection, SetupError> {
    let deadline = Instant::now() + patience;
    let mut reason = "it does not answer".to_owned();
    loop {
        match timeout_at(deadline, options.connect()).await {
            Err(_) => return Err(SetupError::Connect { reason }),
            Ok(Ok(connection)) => return Ok(connection),
            Ok(Err(error @ sqlx::Error::Io(_))) => reason = error.to_string(),
            // Starting or stopping, or no connection is free.
            Ok(Err(error)) if has_state(&error, &["57P03", "53300"]) => reason = error.to_string(),
            Ok(Err(error)) => {
                return Err(SetupError::Connect {
                    reason: error.to_string(),
                });
            }
        }
        sleep(Duration::from_millis(250)).await;
    }
}

/// Before 16, Postgres has no separate right to switch to a role, which this asks for and gives.
fn is_too_old(version: i32) -> bool {
    version < 160_000
}

/// Everything before the first query. `guarded` refuses a role that the walls do not hold, before
/// anything is changed.
async fn prepare(
    connection: &mut PgConnection,
    guarded: bool,
) -> Result<(Role, usize), SetupError> {
    let login: String = sqlx::query_scalar("SELECT session_user::text")
        .fetch_one(&mut *connection)
        .await
        .map_err(|error| setup_error(error, ""))?;
    let refused = |error| setup_error(error, &login);

    let (number, found): (i32, String) = sqlx::query_as(
        "SELECT current_setting('server_version_num')::int, current_setting('server_version')",
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(refused)?;
    if is_too_old(number) {
        return Err(SetupError::TooOld { found });
    }

    // Held until this connection closes. Another copy waits here and then finds the work done.
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(SETUP_LOCK)
        .execute(&mut *connection)
        .await
        .map_err(refused)?;

    let role = role(connection).await.map_err(refused)?;
    if guarded {
        check(connection, role, &login).await?;
    }
    let steps = bring_up_to_date(connection, role, &login).await?;
    // Restored from a backup, which does not hold what roles may do.
    if !may_use(connection, role).await.map_err(refused)? {
        give_rights(connection, role).await.map_err(refused)?;
    }
    if guarded && !may_use(connection, role).await.map_err(refused)? {
        return Err(SetupError::NoRights { login });
    }
    Ok((role, steps))
}

async fn give_rights(connection: &mut PgConnection, role: Role) -> Result<(), sqlx::Error> {
    // A login that works as itself owns the tables, or can do nothing about it.
    if role == Role::App {
        connection.execute(include_str!("rights.sql")).await?;
    }
    Ok(())
}

/// Which role to work as: `hallkeep_app` if this login can switch to it, made if it is missing.
///
/// Roles belong to the whole Postgres server, so another installation may have made it. A login that
/// cannot switch to it works as itself, and `hallkeep_app` then gets no rights here.
async fn role(connection: &mut PgConnection) -> Result<Role, sqlx::Error> {
    Ok(if can_have_role(connection, Role::App.name()).await? {
        Role::App
    } else {
        Role::Login
    })
}

/// Makes the role if there is none and the login may, and says whether the login can switch to it.
async fn can_have_role(connection: &mut PgConnection, name: &str) -> Result<bool, sqlx::Error> {
    let (superuser, makes_roles): (bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolsuper OR rolcreaterole FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&mut *connection)
    .await?;
    if makes_roles && !role_exists(connection, name).await? {
        let made = connection
            .execute(AssertSqlSafe(format!(
                "CREATE ROLE {name} NOLOGIN NOSUPERUSER NOBYPASSRLS"
            )))
            .await;
        // Another installation on this server may have made it a moment ago.
        let made = match made {
            Ok(_) => true,
            Err(error) if has_state(&error, &["42710", "23505"]) => false,
            Err(error) => return Err(error),
        };
        if made && !superuser {
            // Who makes a role may give it to others, and has to give it to themself to use it.
            connection
                .execute(AssertSqlSafe(format!(
                    "GRANT {name} TO CURRENT_USER WITH INHERIT FALSE, SET TRUE"
                )))
                .await?;
        }
    }
    let can: Option<bool> =
        sqlx::query_scalar("SELECT pg_has_role(oid, 'SET') FROM pg_roles WHERE rolname = $1")
            .bind(name)
            .fetch_optional(connection)
            .await?;
    Ok(can.unwrap_or(false))
}

async fn role_exists(connection: &mut PgConnection, name: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_roles WHERE rolname = $1)")
        .bind(name)
        .fetch_one(connection)
        .await
}

/// Switches to the role as every query will, and asks Postgres whether the walls hold it.
async fn check(connection: &mut PgConnection, role: Role, login: &str) -> Result<(), SetupError> {
    let refused = |error| setup_error(error, login);
    let mut tx = connection.begin().await.map_err(refused)?;
    tx.execute(AssertSqlSafe(role.set_local()))
        .await
        .map_err(refused)?;
    let (name, superuser, bypasses): (String, bool, bool) = sqlx::query_as(
        "SELECT rolname::text, rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(refused)?;
    tx.rollback().await.map_err(refused)?;

    let why = match (superuser, bypasses) {
        (true, _) => "is a superuser",
        (_, true) => "has BYPASSRLS",
        _ => return Ok(()),
    };
    Err(SetupError::SkipsWalls {
        role: name,
        login: login.to_owned(),
        why,
    })
}

/// Whether the role can reach every table.
async fn may_use(connection: &mut PgConnection, role: Role) -> Result<bool, sqlx::Error> {
    let mut tx = connection.begin().await?;
    tx.execute(AssertSqlSafe(role.set_local())).await?;
    let may = sqlx::query_scalar(
        "SELECT has_schema_privilege('hallkeep', 'USAGE')
            AND bool_and(has_table_privilege(oid, 'INSERT'))
        FROM pg_class
        WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'
            AND relname <> '_sqlx_migrations'",
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(may)
}

/// Runs the migrations that are missing and says how many there were. A login without the right to
/// change the schema can start on one that is up to date.
async fn bring_up_to_date(
    connection: &mut PgConnection,
    role: Role,
    login: &str,
) -> Result<usize, SetupError> {
    let refused = |error| setup_error(error, login);
    let done = migrations_done(connection).await.map_err(refused)?;
    let wanted: Vec<_> = MIGRATIONS
        .iter()
        .map(|m| (m.version, m.checksum.to_vec()))
        .collect();
    if done == wanted {
        return Ok(0);
    }

    let schema: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_namespace WHERE nspname = 'hallkeep')")
            .fetch_one(&mut *connection)
            .await
            .map_err(refused)?;
    if !schema {
        connection
            .execute("CREATE SCHEMA hallkeep")
            .await
            .map_err(refused)?;
    }
    connection
        .execute(AssertSqlSafe(Role::Login.set()))
        .await
        .map_err(refused)?;
    MIGRATIONS
        .run(&mut *connection)
        .await
        .map_err(|error| match error {
            MigrateError::VersionMissing(_) => SetupError::NewerSchema,
            MigrateError::Execute(error) | MigrateError::ExecuteMigration(error, _) => {
                refused(error)
            }
            other => SetupError::Migration {
                reason: other.to_string(),
            },
        })?;
    give_rights(connection, role).await.map_err(refused)?;
    Ok(wanted.len().saturating_sub(done.len()))
}

async fn migrations_done(
    connection: &mut PgConnection,
) -> Result<Vec<(i64, Vec<u8>)>, sqlx::Error> {
    let started: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM pg_class
            WHERE relname = '_sqlx_migrations' AND relnamespace = to_regnamespace('hallkeep'))",
    )
    .fetch_one(&mut *connection)
    .await?;
    if !started {
        return Ok(Vec::new());
    }
    sqlx::query_as("SELECT version, checksum FROM hallkeep._sqlx_migrations ORDER BY version")
        .fetch_all(&mut *connection)
        .await
}

fn has_state(error: &sqlx::Error, states: &[&str]) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .is_some_and(|state| states.contains(&state.as_ref()))
}

fn setup_error(error: sqlx::Error, login: &str) -> SetupError {
    if has_state(&error, &["42501"]) {
        return SetupError::NoRights {
            login: login.to_owned(),
        };
    }
    let reason = error.to_string();
    match Error::from(error) {
        Error::Unavailable => SetupError::Interrupted,
        _ => SetupError::Migration { reason },
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::OrganizationId;

    use super::*;
    use crate::scope::Settings;
    use crate::testing::{TestDatabase, TestLogin};

    async fn superuser(database: &TestDatabase, sql: String) {
        let mut superuser = database.superuser().await;
        superuser.execute(AssertSqlSafe(sql)).await.unwrap();
    }

    async fn open(url: &str) -> Result<Store, SetupError> {
        Store::open_with(options(url)?, Duration::from_millis(500), 2).await
    }

    /// Whom the program works as, in a transaction like any other.
    async fn works_as(store: &Store) -> String {
        let mut tx = store.begin(Settings::default()).await.unwrap();
        sqlx::query_scalar("SELECT current_user::text FROM (SELECT count(*) FROM people) p")
            .fetch_one(tx.connection())
            .await
            .unwrap()
    }

    async fn is_empty(database: &TestDatabase) -> bool {
        sqlx::query_scalar("SELECT to_regnamespace('hallkeep') IS NULL")
            .fetch_one(database.pool())
            .await
            .unwrap()
    }

    /// Each copy has a thread and a runtime of its own, as a program would.
    #[tokio::test]
    async fn copies_that_start_at_once_set_up_the_database_once() {
        let database = TestDatabase::create().await;
        let start = |url: String| {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let steps = migrate(&url).await.unwrap();
                Store::open(&url).await.unwrap();
                steps
            })
        };
        let copies: Vec<_> = (0..8)
            .map(|_| {
                let url = database.url();
                std::thread::spawn(move || start(url))
            })
            .collect();
        let steps: usize = copies.into_iter().map(|copy| copy.join().unwrap()).sum();
        assert_eq!(steps, MIGRATIONS.iter().count());
        assert_eq!(migrate(&database.url()).await, Ok(0));
    }

    #[tokio::test]
    async fn a_superuser_works_as_the_role_without_its_powers() {
        let database = TestDatabase::create().await;
        let store = open(&database.url()).await.unwrap();
        assert_eq!(works_as(&store).await, "hallkeep_app");
        let id = OrganizationId::new();
        let found = store
            .in_organization(id, |mut tx| async move {
                let groups = tx.groups().await?;
                Ok((tx, groups))
            })
            .await;
        assert_eq!(found, Ok(Vec::new()));
    }

    #[tokio::test]
    async fn a_role_that_skips_the_walls_is_refused_before_anything_is_changed() {
        let login = TestLogin::create("BYPASSRLS").await;
        let database = TestDatabase::create_for(&login).await;
        let error = open(&database.url_as(&login)).await.err().unwrap();
        assert_eq!(error.code(), "database_role_skips_walls");
        let says = error.to_string();
        assert!(says.contains(&format!(
            "the database role {}, which has BYPASSRLS",
            login.name
        )));
        assert!(says.contains(&format!("GRANT hallkeep_app TO {};", login.name)));
        assert!(is_empty(&database).await);

        // What the message says to do works.
        let made = "DO $$ BEGIN CREATE ROLE hallkeep_app NOLOGIN;
            EXCEPTION WHEN duplicate_object OR unique_violation THEN END $$";
        superuser(
            &database,
            format!("{made}; GRANT hallkeep_app TO {}", login.name),
        )
        .await;
        let store = open(&database.url_as(&login)).await.unwrap();
        assert_eq!(works_as(&store).await, "hallkeep_app");
    }

    #[tokio::test]
    async fn a_superuser_that_could_not_switch_would_be_refused() {
        let database = TestDatabase::create().await;
        let mut connection = database.superuser().await;
        let error = check(&mut connection, Role::Login, "root")
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("which is a superuser"),
            "{error}"
        );
        open(&database.url()).await.unwrap();
        assert_eq!(check(&mut connection, Role::App, "root").await, Ok(()));
    }

    /// As on hosted Postgres, where the login may make roles and is no superuser.
    #[tokio::test]
    async fn a_login_that_may_make_roles_makes_one_and_can_use_it() {
        let login = TestLogin::create("CREATEROLE").await;
        let database = TestDatabase::create_for(&login).await;
        let mut connection = options(&database.url_as(&login))
            .unwrap()
            .connect()
            .await
            .unwrap();
        let name = format!("{}_app", login.name);
        for _ in 0..2 {
            assert!(can_have_role(&mut connection, &name).await.unwrap());
            assert!(role_exists(&mut connection, &name).await.unwrap());
        }
        let switched = connection.execute(AssertSqlSafe(format!("SET ROLE {name}; RESET ROLE")));
        switched.await.unwrap();
        connection
            .execute(AssertSqlSafe(format!("DROP ROLE {name}")))
            .await
            .unwrap();

        let plain = TestLogin::create("").await;
        let mut connection = options(&database.url_as(&plain))
            .unwrap()
            .connect()
            .await
            .unwrap();
        assert!(!can_have_role(&mut connection, &name).await.unwrap());
        assert!(!role_exists(&mut connection, &name).await.unwrap());
    }

    /// Two installations are set up at the same moment, and the other one is first.
    #[tokio::test]
    async fn a_role_made_by_another_meanwhile_is_not_an_error() {
        let login = TestLogin::create("CREATEROLE").await;
        let database = TestDatabase::create_for(&login).await;
        let mut connection = options(&database.url_as(&login))
            .unwrap()
            .connect()
            .await
            .unwrap();
        let name = format!("{}_app", login.name);
        let mut other = database.superuser().await;
        let create = AssertSqlSafe(format!("BEGIN; CREATE ROLE {name}"));
        other.execute(create).await.unwrap();
        let (can, ()) = tokio::join!(can_have_role(&mut connection, &name), async {
            sleep(Duration::from_millis(300)).await;
            other.execute("COMMIT").await.unwrap();
        });
        assert!(!can.unwrap(), "it was not made for this login");
        let drop = AssertSqlSafe(format!("DROP ROLE {name}"));
        other.execute(drop).await.unwrap();

        // Any other failure is told.
        can_have_role(&mut connection, "no name").await.unwrap_err();
    }

    #[test]
    fn postgres_16_is_new_enough() {
        assert!(is_too_old(159_999));
        assert!(!is_too_old(160_000));
        assert!(!is_too_old(180_007));
    }

    /// Two installations on one Postgres server: `hallkeep_app` is the other one's.
    #[tokio::test]
    async fn a_role_that_is_not_ours_gets_no_rights() {
        let ours = TestDatabase::create().await;
        open(&ours.url()).await.unwrap();
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let store = open(&database.url_as(&login)).await.unwrap();
        assert_eq!(works_as(&store).await, login.name);
        let may: bool =
            sqlx::query_scalar("SELECT has_schema_privilege('hallkeep_app', 'hallkeep', 'USAGE')")
                .fetch_one(database.pool())
                .await
                .unwrap();
        assert!(!may);
    }

    #[tokio::test]
    async fn a_login_without_rights_of_its_own_can_run_what_another_set_up() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create().await;
        let refused = Some(SetupError::NoRights {
            login: login.name.clone(),
        });
        let url = database.url_as(&login);
        assert_eq!(open(&url).await.err(), refused, "nothing is set up");
        migrate(&database.url()).await.unwrap();
        assert_eq!(open(&url).await.err(), refused, "it is given nothing");
        superuser(&database, format!("GRANT hallkeep_app TO {}", login.name)).await;
        let store = open(&url).await.unwrap();
        assert_eq!(works_as(&store).await, "hallkeep_app");
    }

    /// A backup of a database does not hold its server's roles, nor what they were given.
    #[tokio::test]
    async fn rights_that_are_missing_are_given_again() {
        let database = TestDatabase::create().await;
        open(&database.url()).await.unwrap();
        superuser(
            &database,
            "REVOKE ALL ON SCHEMA hallkeep FROM hallkeep_app;
            REVOKE ALL ON ALL TABLES IN SCHEMA hallkeep FROM hallkeep_app"
                .to_owned(),
        )
        .await;
        let store = open(&database.url()).await.unwrap();
        assert_eq!(works_as(&store).await, "hallkeep_app");
    }

    #[tokio::test]
    async fn a_schema_this_version_does_not_know_is_refused() {
        let database = TestDatabase::create().await;
        open(&database.url()).await.unwrap();
        superuser(
            &database,
            "UPDATE _sqlx_migrations SET checksum = 'other'".to_owned(),
        )
        .await;
        let error = open(&database.url()).await.err().unwrap();
        assert_eq!(error.code(), "database_migration_failed");
        superuser(
            &database,
            "INSERT INTO _sqlx_migrations SELECT 9999, 'later', now(), true, 'x', 0".to_owned(),
        )
        .await;
        let error = open(&database.url()).await.err();
        assert_eq!(error, Some(SetupError::NewerSchema));
    }

    #[tokio::test]
    async fn what_is_wrong_with_the_address_is_said_without_its_password() {
        for url in [
            "",
            "mysql://x:hunter2@localhost/x",
            "postgres://x:hunter2@localhost:port/x",
        ] {
            let error = open(url).await.err().unwrap();
            assert_eq!(error, SetupError::Address);
        }
        // Nothing listens on port 1.
        let started = Instant::now();
        let error = open("postgres://x:hunter2@127.0.0.1:1/x")
            .await
            .err()
            .unwrap();
        assert_eq!(error.code(), "database_connection_failed");
        assert!(!format!("{error} {error:?}").contains("hunter2"));
        assert!(error.to_string().contains("refused"), "{error}");
        assert!(
            started.elapsed() >= Duration::from_millis(400),
            "it is given time to start"
        );

        let database = TestDatabase::create().await;
        let missing = database.url().replace("hallkeep_test_", "missing_");
        let started = Instant::now();
        let error = Store::open(&missing).await.err().unwrap();
        assert!(error.to_string().contains("does not exist"), "{error}");
        assert!(started.elapsed() < PATIENCE / 2, "waiting would not help");
    }

    #[tokio::test]
    async fn a_free_connection_is_waited_for() {
        let login = TestLogin::create("CONNECTION LIMIT 1").await;
        let database = TestDatabase::create_for(&login).await;
        let options = options(&database.url_as(&login)).unwrap();
        let only = options.connect().await.unwrap();
        let error = connect(&options, Duration::from_millis(300))
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("too many connections"),
            "{error}"
        );
        let (connected, ()) = tokio::join!(connect(&options, PATIENCE), async {
            sleep(Duration::from_millis(300)).await;
            only.close().await.unwrap();
        });
        connected.unwrap();
    }

    #[tokio::test]
    async fn a_database_lost_during_setup_is_told_from_a_fault() {
        let lost = setup_error(sqlx::Error::PoolTimedOut, "x");
        assert_eq!(lost, SetupError::Interrupted);
        let fault = setup_error(sqlx::Error::RowNotFound, "x");
        assert_eq!(fault.code(), "database_migration_failed");
    }
}
