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
        "The database login {login} may not set up or use Hallkeep's tables. Run `hallkeep migrate` with the login that owns the database, then, with that login: GRANT hallkeep_app TO {login};"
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
    PgConnectOptions::from_str(url).map_err(|_| SetupError::Address)
}

/// Connects, and waits a while for a database that is starting.
async fn connect(
    options: &PgConnectOptions,
    patience: Duration,
) -> Result<PgConnection, SetupError> {
    let deadline = Instant::now() + patience;
    loop {
        let reason = match timeout_at(deadline, options.connect()).await {
            Ok(Ok(connection)) => return Ok(connection),
            Ok(Err(sqlx::Error::Database(error))) => {
                let state = error.code().unwrap_or_default().into_owned();
                let reason = error.message().to_owned();
                if !matches!(state.as_str(), "57P03" | "53300") {
                    return Err(SetupError::Connect { reason });
                }
                reason
            }
            Ok(Err(error @ sqlx::Error::Io(_))) => error.to_string(),
            Ok(Err(error)) => {
                return Err(SetupError::Connect {
                    reason: error.to_string(),
                });
            }
            Err(_) => "it did not answer".to_owned(),
        };
        let pause = Duration::from_millis(250);
        if Instant::now() + pause >= deadline {
            return Err(SetupError::Connect { reason });
        }
        sleep(pause).await;
    }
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
    if number < 160_000 {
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
    let steps = bring_up_to_date(connection, &login).await?;
    if role == Role::App && (steps > 0 || !may_use(connection, role).await.map_err(refused)?) {
        connection
            .execute(include_str!("rights.sql"))
            .await
            .map_err(refused)?;
    }
    if guarded && !may_use(connection, role).await.map_err(refused)? {
        return Err(SetupError::NoRights { login });
    }
    Ok((role, steps))
}

/// Which role to work as. `hallkeep_app` is made if it is missing and the login may make it.
///
/// It is used, and given rights, only if this login can switch to it. Roles belong to the whole
/// Postgres server, so it may have been made by another installation, which must get nothing here.
async fn role(connection: &mut PgConnection) -> Result<Role, sqlx::Error> {
    let (superuser, creates_roles): (bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolsuper OR rolcreaterole FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&mut *connection)
    .await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_roles WHERE rolname = 'hallkeep_app')")
            .fetch_one(&mut *connection)
            .await?;

    if !exists && creates_roles {
        let made = connection
            .execute("CREATE ROLE hallkeep_app NOLOGIN NOSUPERUSER NOBYPASSRLS")
            .await;
        // Another installation on this server may have made it a moment ago.
        if let Err(error) = made
            && !has_state(&error, &["42710", "23505"])
        {
            return Err(error);
        }
        if !superuser {
            // Whoever makes a role may give it to others, but cannot use it before saying so.
            let given = connection
                .execute("GRANT hallkeep_app TO CURRENT_USER WITH INHERIT FALSE, SET TRUE")
                .await;
            if let Err(error) = given
                && !has_state(&error, &["42501"])
            {
                return Err(error);
            }
        }
    }

    let can_switch: Option<bool> = sqlx::query_scalar(
        "SELECT pg_has_role(oid, 'SET') FROM pg_roles WHERE rolname = 'hallkeep_app'",
    )
    .fetch_optional(&mut *connection)
    .await?;
    Ok(if can_switch == Some(true) {
        Role::App
    } else {
        Role::Login
    })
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

/// Whether the role can reach the tables.
async fn may_use(connection: &mut PgConnection, role: Role) -> Result<bool, sqlx::Error> {
    let mut tx = connection.begin().await?;
    tx.execute(AssertSqlSafe(role.set_local())).await?;
    let may = sqlx::query_scalar(
        "SELECT has_schema_privilege('hallkeep', 'USAGE') AND has_table_privilege(oid, 'INSERT')
        FROM pg_class
        WHERE relname = 'audit_log' AND relnamespace = to_regnamespace('hallkeep')",
    )
    .fetch_optional(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(may.unwrap_or(false))
}

/// Runs the migrations that are missing and says how many there were. A login without the right to
/// change the schema can start on one that is up to date.
async fn bring_up_to_date(connection: &mut PgConnection, login: &str) -> Result<usize, SetupError> {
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
