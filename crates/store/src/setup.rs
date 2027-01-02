//! Getting a database ready: its schema, the role the program works as, and the refusal to run with
//! a role that the walls do not hold.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::mail_address;
use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::{PgArguments, PgConnectOptions, PgPoolOptions, PgRow};
use sqlx::query::QueryAs;
use sqlx::{
    AssertSqlSafe, ConnectOptions, Connection, Executor, FromRow, PgConnection, PgPool, Postgres,
};
use tokio::sync::Semaphore;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use uuid::Uuid;

use crate::error::Error;
use crate::scope::{Limits, Settings, System, limits};
use crate::turns::Turns;
use crate::{Lane, Store};

/// Any number will do, as long as every copy of the program uses the same one in a database.
pub(crate) const SETUP_LOCK: i64 = 0x6861_6c6c_6b65_6570;
pub(crate) const PATIENCE: Duration = Duration::from_secs(10);
/// How many connections one copy of the program opens at most, when nobody says.
pub const USUAL_CONNECTIONS: u32 = 20;
/// With fewer, a single organization could take all that there are for changes.
pub const FEWEST_CONNECTIONS: u32 = 8;
/// Of those, the ones for signing in. See [`Store::with_connections`].
pub(crate) const CONNECTIONS: u32 = USUAL_CONNECTIONS / 5 * 2;
/// How many notes that people are there are written at once, over the connections for signing in.
pub(crate) const NOTING: usize = 2;
/// How long a copy waits while another sets the database up, and longer than one that went away in
/// the middle keeps it waiting.
const SETUP_WAIT: Duration = Duration::from_secs(60);
const SETUP_IDLE: Duration = Duration::from_secs(30);
/// How long the migrations wait for a table that is in use before they give way and begin again, and how
/// often they do, which is for about a minute. Everyone else who wants that table waits behind them
/// meanwhile. It is much less than the second after which Postgres looks whether two wait for each other
/// and cuts one off, which can be someone who signs in.
const GIVES_WAY_AFTER: Duration = Duration::from_millis(100);
const PAUSE: Duration = Duration::from_millis(200);
const MOST_TRIES: u32 = 200;
/// How long a connection of the pool may take to answer before it is given up. One that hangs says
/// nothing, and the library would wait for it as long as the network does.
pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(2);

/// The migration from which on an address is in plain letters alone.
const PLAIN_ADDRESSES: i64 = 20;

fn migrations() -> Migrator {
    let mut migrations = sqlx::migrate!();
    // `prepare` has a lock of its own. The library's belongs to the connection, which behind
    // PgBouncer is another one from statement to statement.
    migrations.set_locking(false);
    migrations
}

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
    #[error(
        "Postgres does not let Hallkeep in: {reason}. The role or the password in the database's address is wrong, or this role may not log in from here."
    )]
    Login { reason: String },
    #[error(
        "This is Postgres {found}, and Hallkeep needs 18 or later. Nothing was changed. Use a newer Postgres."
    )]
    TooOld { found: String },
    #[error(
        "Hallkeep would work as the database role {role}, which {why}, so Postgres would not keep organizations apart. {fix}"
    )]
    SkipsWalls {
        role: String,
        why: &'static str,
        /// What to do about it.
        fix: String,
    },
    #[error(
        "The database login {login} may not set up or use Hallkeep's tables. Use the login that owns the database. To keep this one, run `hallkeep migrate` as a superuser first, and then: GRANT hallkeep_app TO {login};"
    )]
    NoRights { login: String },
    #[error(
        "The schema hallkeep in this database belongs to {owner}, and the login {login} may not use it, or not bring it up to date. Run `hallkeep migrate` as {owner} or a superuser. If that is not enough, as a superuser: GRANT hallkeep_app TO {login};"
    )]
    SchemaOfAnother { login: String, owner: String },
    #[error(
        "Something else has held Hallkeep's tables for too long, probably another copy that is setting them up. Nothing was changed. Start Hallkeep again. If this goes on, pg_stat_activity shows what holds them."
    )]
    Locked,
    #[error(
        "This database was set up by a newer Hallkeep. Run that version or a later one; an older one cannot use it."
    )]
    NewerSchema,
    #[error(
        "This database is empty, or an older Hallkeep set it up, and nothing was changed. If it is the right one, give this command in the version that it was used with, or bring it up to date first with `hallkeep migrate`."
    )]
    Behind,
    #[error(
        "The database could not be brought up to date, and nothing was changed: {reason}. Please report this."
    )]
    Migration { reason: String },
    #[error(
        "This database has email addresses with a letter of another alphabet, by which one can look like somebody else's. Hallkeep keeps them in plain letters alone, so it did not start, and nothing was changed. Write each of these anew as a superuser of the database, and then start Hallkeep again. Where it says ADDRESS, only you can know which one it should be.{changes}"
    )]
    AddressesNotPlain {
        /// A statement for each.
        changes: String,
    },
    #[error(
        "The database went away during setup. Start Hallkeep again: what was done is kept, and the rest is done then."
    )]
    Interrupted,
}

impl SetupError {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Address => "database_address_unreadable",
            Self::Connect { .. } => "database_connection_failed",
            Self::Login { .. } => "database_login_refused",
            Self::TooOld { .. } => "database_too_old",
            Self::SkipsWalls { .. } => "database_role_skips_walls",
            Self::NoRights { .. } => "database_role_without_rights",
            Self::SchemaOfAnother { .. } => "database_schema_of_another",
            Self::Locked => "database_locked",
            Self::NewerSchema => "database_schema_newer",
            Self::Behind => "database_schema_older",
            Self::Migration { .. } => "database_migration_failed",
            Self::AddressesNotPlain { .. } => "database_addresses_not_plain",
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
    ///
    /// Every statement here is short, and to compile one takes most of a second. Postgres does that when it
    /// counts on a long one, which an old count is enough for.
    pub(crate) fn set_local(self) -> String {
        format!(
            "SET LOCAL ROLE {}; SET LOCAL search_path = hallkeep, pg_temp; SET LOCAL jit = off",
            self.name()
        )
    }
}

/// Brings the database at `url` up to date and says how many steps that took. The login needs the
/// right to create a schema there. Several copies of the program can do this at once.
pub async fn migrate(url: &str) -> Result<usize, SetupError> {
    let mut connection = connect(&options(url)?, PATIENCE).await?;
    let (_, steps) = prepare(&mut connection, false, SETUP_WAIT, any_ring).await?;
    Ok(steps)
}

impl Store {
    /// Brings the database at `url` up to date and opens it, or says why Hallkeep must not run on it.
    pub async fn open(url: &str) -> Result<Self, SetupError> {
        Self::open_with(options(url)?, PATIENCE, CONNECTIONS).await
    }

    /// The same, but first gives `judge` the check values of every ring key the database was used
    /// with. If it returns an error, nothing in the database is changed: a copy with the wrong key
    /// ring must not bring it to a schema that the right ones do not know.
    ///
    /// This stores no check. [`Store::check_key_ring`] does, once there is a table for it.
    pub async fn open_if<E: From<SetupError>>(
        url: &str,
        judge: impl FnOnce(&[Vec<u8>]) -> Result<(), E>,
    ) -> Result<Self, E> {
        let options = options(url)?;
        Self::open_as(options, PATIENCE, CONNECTIONS, judge).await
    }

    /// Opens a database that is up to date, and leaves another as it is. For whoever looks at one of which it is not
    /// known yet whether the right key ring was given.
    pub async fn open_as_it_is(url: &str) -> Result<Self, SetupError> {
        let options = options(url)?;
        let mut connection = connect(&options, PATIENCE).await?;
        let login = Login::of(&mut connection).await.map_err(setup_error)?;
        let refused = |error| login.refused(error);
        let role = role(&mut connection).await.map_err(refused)?;
        let done = migrations_done(&mut connection, role, &login).await?;
        let wanted = migrations();
        let knows = |version| done.iter().any(|(there, _)| *there == version);
        if !wanted.iter().all(|one| knows(one.version)) {
            return Err(SetupError::Behind);
        }
        // Nothing of it is missing, so this changes nothing. It holds the role against the walls.
        Self::open_as(options, PATIENCE, CONNECTIONS, any_ring).await
    }

    /// The same database over this many connections in all, none of which is open yet. A fifth is for
    /// changes, a fifth for what the API reads, a fifth for finding out who calls it, and the rest for
    /// signing in.
    pub fn with_connections(&self, all: u32) -> Self {
        let judging = (all / 5).max(1);
        // One organization has half of these at most.
        let others = (all / 5).max(2);
        let signing_in = all.saturating_sub(judging + 2 * others).max(1);
        let options = PgConnectOptions::clone(&self.pool.connect_options());
        let connections = [signing_in, judging, others];
        Self {
            sends_mail: self.sends_mail,
            letters_a_day: self.letters_a_day,
            ..Self::over_new(options, self.role, self.patience, connections)
        }
    }

    /// `connections` are those for signing in. There are half as many of each other kind.
    pub(crate) async fn open_with(
        options: PgConnectOptions,
        patience: Duration,
        connections: u32,
    ) -> Result<Self, SetupError> {
        Self::open_as(options, patience, connections, any_ring).await
    }

    async fn open_as<E: From<SetupError>>(
        options: PgConnectOptions,
        patience: Duration,
        connections: u32,
        judge: impl FnOnce(&[Vec<u8>]) -> Result<(), E>,
    ) -> Result<Self, E> {
        let (store, connection) = Self::set_up(options, patience, connections, judge).await?;
        // Nothing waits on how it closes.
        let _ = connection.close().await;
        Ok(store)
    }

    /// The same, with the connection that set it up, which nothing needs any more.
    pub(crate) async fn set_up<E: From<SetupError>>(
        options: PgConnectOptions,
        patience: Duration,
        connections: u32,
        judge: impl FnOnce(&[Vec<u8>]) -> Result<(), E>,
    ) -> Result<(Self, PgConnection), E> {
        let mut connection = connect(&options, patience).await?;
        let (role, _) = prepare(&mut connection, true, SETUP_WAIT, judge).await?;
        let others = (connections / 2).max(1);
        let connections = [connections, others, others];
        let store = Self::over_new(options, role, patience, connections);
        Ok((store, connection))
    }

    fn over_new(
        options: PgConnectOptions,
        role: Role,
        patience: Duration,
        [signing_in, judging, others]: [u32; 3],
    ) -> Self {
        let lane = |connections| Lane {
            pool: pool(options.clone(), role, patience, connections),
            open: Arc::default(),
            most: Arc::default(),
        };
        let Lane { pool, open, most } = lane(signing_in);
        Self {
            pool,
            role,
            patience,
            open,
            most,
            heard: Arc::default(),
            limits: Limits::USUAL,
            judging: lane(judging),
            reading: lane(others),
            changing: lane(others),
            turns: Arc::default(),
            signing_up: Arc::default(),
            callers: Arc::new(Turns::with(half(judging))),
            known: Arc::default(),
            readers: Arc::new(Turns::with(half(others))),
            counting: Arc::new(Turns::with(half(signing_in))),
            people: Arc::new(Turns::with(half(signing_in))),
            noting: Arc::new(Semaphore::new(NOTING)),
            asked_by: None,
            yes: None,
            sends_mail: false,
            kept: None,
            memory: Arc::default(),
            pages: Arc::default(),
            letters_a_day: hallkeep_core::LETTERS_IN_A_DAY,
            sign_up_letters: hallkeep_core::SIGN_UP_LETTERS,
            #[cfg(any(test, feature = "testing"))]
            begun: Arc::default(),
        }
    }
}

fn half(connections: u32) -> usize {
    usize::try_from(connections / 2).unwrap_or(1).max(1)
}

fn pool(options: PgConnectOptions, role: Role, patience: Duration, connections: u32) -> PgPool {
    PgPoolOptions::new()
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
        // In place of the library's own check, which has no limit.
        .test_before_acquire(false)
        .before_acquire(|connection, _| Box::pin(answers(connection)))
        // Whoever stopped waiting for a query left its answer to come. This waits for it, and
        // lets go of a connection on which it does not.
        .after_release(|connection, _| Box::pin(answers(connection)))
        .connect_lazy_with(options)
}

/// An error is what makes the pool drop the connection without a word to the other side.
async fn answers(connection: &mut PgConnection) -> Result<bool, sqlx::Error> {
    match timeout(ANSWER_WAIT, connection.ping()).await {
        Ok(answered) => answered.map(|()| true),
        Err(_) => Err(sqlx::Error::Io(std::io::ErrorKind::TimedOut.into())),
    }
}

pub(crate) fn options(url: &str) -> Result<PgConnectOptions, SetupError> {
    // The library takes any scheme and would then fail on something less clear.
    if !["postgres://", "postgresql://"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
    {
        return Err(SetupError::Address);
    }
    let options = PgConnectOptions::from_str(url).map_err(|_| SetupError::Address)?;
    // Each copy has a name of its own among those who are connected, so that [`Store::restored`] tells its own
    // connections from those of another.
    let called = options.get_application_name().unwrap_or("hallkeep");
    // Postgres writes every other character as several, and cuts what is long.
    let plain = called.chars().filter(|one| matches!(one, ' '..='~'));
    let called: String = plain.take(30).collect();
    let copy = Uuid::now_v7().simple();
    Ok(options.application_name(&format!("{called} {copy}")))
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
                let reason = error.to_string();
                return Err(if has_state(&error, &["28P01", "28000"]) {
                    SetupError::Login { reason }
                } else {
                    SetupError::Connect { reason }
                });
            }
        }
        sleep(Duration::from_millis(250)).await;
    }
}

/// Names are compared with `casefold` and `pg_unicode_fast`, which Postgres has since 18. A migration that
/// fails at them would say so in Postgres' words.
fn is_too_old(version: i32) -> bool {
    version < 180_000
}

/// Who sets up, for the messages. The names are quoted as SQL needs them.
struct Login {
    name: String,
    /// The role that the schema belongs to, where this login may not act as it.
    owner: Option<String>,
}

impl Login {
    async fn of(connection: &mut PgConnection) -> Result<Self, sqlx::Error> {
        let (name, owner) = sqlx::query_as(
            "SELECT quote_ident(session_user), (
                SELECT quote_ident(pg_get_userbyid(nspowner)) FROM pg_namespace
                WHERE nspname = 'hallkeep' AND NOT pg_has_role(session_user, nspowner, 'USAGE'))",
        )
        .fetch_one(connection)
        .await?;
        Ok(Self { name, owner })
    }

    fn no_rights(&self) -> SetupError {
        let login = self.name.clone();
        match self.owner.clone() {
            Some(owner) => SetupError::SchemaOfAnother { login, owner },
            None => SetupError::NoRights { login },
        }
    }

    fn refused(&self, error: sqlx::Error) -> SetupError {
        if has_state(&error, &["42501"]) {
            return self.no_rights();
        }
        setup_error(error)
    }
}

/// Everything before the first query, in one transaction, so that it is done whole or not at all.
/// Nothing in it outlives the transaction on the connection, which PgBouncer may give to another.
/// `guarded` refuses a role that the walls do not hold, and `judge` a key ring that is not the
/// database's, before anything is changed.
async fn prepare<E: From<SetupError>>(
    connection: &mut PgConnection,
    guarded: bool,
    wait: Duration,
    judge: impl FnOnce(&[Vec<u8>]) -> Result<(), E>,
) -> Result<(Role, usize), E> {
    let mut tx = connection.begin().await.map_err(setup_error)?;
    let start = format!("{}; {}", Role::Login.set_local(), limits(wait, SETUP_IDLE));
    tx.execute(AssertSqlSafe(start))
        .await
        .map_err(setup_error)?;

    let (number, found): (i32, String) = sqlx::query_as(
        "SELECT current_setting('server_version_num')::int, current_setting('server_version')",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(setup_error)?;
    if is_too_old(number) {
        return Err(SetupError::TooOld { found }.into());
    }

    // Another copy waits here and then finds the work done.
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(SETUP_LOCK)
        .execute(&mut *tx)
        .await
        .map_err(setup_error)?;

    let login = Login::of(&mut tx).await.map_err(setup_error)?;
    let refused = |error| login.refused(error);
    let role = role(&mut tx).await.map_err(refused)?;
    if guarded {
        check(&mut tx, role, &login).await?;
    }
    judge(&ring_checks(&mut tx, role, &login).await?)?;
    let steps = bring_up_to_date(&mut tx, role, &login, wait).await?;
    // Restored from a backup, which does not hold what roles may do.
    if !may_use(&mut tx, role).await.map_err(refused)? {
        give_rights(&mut tx, role).await.map_err(refused)?;
    }
    if !close_to_others(&mut tx).await.map_err(refused)? {
        tracing::warn!(
            "some functions in the schema hallkeep are open to every role of this Postgres, and this login does not own them: run \"hallkeep migrate\" once as the login that owns the schema"
        );
    }
    if guarded && !may_use(&mut tx, role).await.map_err(refused)? {
        return Err(login.no_rights().into());
    }
    tx.commit().await.map_err(refused)?;
    Ok((role, steps))
}

/// For whoever has no key ring to check.
pub(crate) fn any_ring(_: &[Vec<u8>]) -> Result<(), SetupError> {
    Ok(())
}

async fn give_rights(connection: &mut PgConnection, role: Role) -> Result<(), sqlx::Error> {
    // A login that works as itself owns the tables, or can do nothing about it.
    if role == Role::App {
        connection.execute(include_str!("rights.sql")).await?;
    }
    Ok(())
}

/// Postgres lets everybody on the server run a new function. One that works with the rights of its owner would let a
/// role write that can only read, as the one that makes backups. Gives whether all
/// are closed now: whoever does not own them can do nothing about it.
async fn close_to_others(connection: &mut PgConnection) -> Result<bool, sqlx::Error> {
    connection
        .execute(
            "DO $$ DECLARE one regprocedure; BEGIN
                FOR one IN SELECT p.oid FROM pg_proc p
                    WHERE p.pronamespace = 'hallkeep'::regnamespace AND p.prosecdef
                        AND pg_has_role(p.proowner, 'USAGE')
                        AND EXISTS (SELECT FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner)))
                            WHERE grantee = 0)
                LOOP EXECUTE format('REVOKE EXECUTE ON FUNCTION %s FROM PUBLIC', one); END LOOP;
            END $$",
        )
        .await?;
    sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT FROM pg_proc p, aclexplode(coalesce(p.proacl, acldefault('f', p.proowner)))
            WHERE p.pronamespace = 'hallkeep'::regnamespace AND p.prosecdef AND grantee = 0)",
    )
    .fetch_one(connection)
    .await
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
        let mut making = connection.begin().await?;
        let made = making
            .execute(AssertSqlSafe(format!(
                "CREATE ROLE {name} NOLOGIN NOSUPERUSER NOBYPASSRLS"
            )))
            .await;
        // Another installation on this server may have made it a moment ago.
        let made = match made {
            Ok(_) => {
                making.commit().await?;
                true
            }
            Err(error) if has_state(&error, &["42710", "23505"]) => {
                making.rollback().await?;
                false
            }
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
async fn check(connection: &mut PgConnection, role: Role, login: &Login) -> Result<(), SetupError> {
    let refused = |error| login.refused(error);
    let mut tx = connection.begin().await.map_err(refused)?;
    tx.execute(AssertSqlSafe(role.set_local()))
        .await
        .map_err(refused)?;
    let (name, superuser, bypasses): (String, bool, bool) = sqlx::query_as(
        "SELECT quote_ident(rolname), rolsuper, rolbypassrls FROM pg_roles
        WHERE rolname = current_user",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(refused)?;
    tx.rollback().await.map_err(refused)?;
    match skips_walls(role, name, superuser, bypasses, &login.name) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn skips_walls(
    role: Role,
    name: String,
    superuser: bool,
    bypasses: bool,
    login: &str,
) -> Option<SetupError> {
    let (why, without) = match (superuser, bypasses) {
        (true, _) => ("is a superuser", "NOSUPERUSER NOBYPASSRLS"),
        (_, true) => ("has BYPASSRLS", "NOBYPASSRLS"),
        _ => return None,
    };
    let fix = match role {
        Role::App => format!(
            "Hallkeep needs that role without it. As a superuser: ALTER ROLE {name} {without};"
        ),
        Role::Login => format!(
            "Give Hallkeep a login that is neither a superuser nor has BYPASSRLS and that owns its database, or let this login switch to the role made for it. As a superuser: CREATE ROLE hallkeep_app NOLOGIN; GRANT hallkeep_app TO {login};"
        ),
    };
    Some(SetupError::SkipsWalls {
        role: name,
        why,
        fix,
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
///
/// Another copy goes on signing people in meanwhile, and takes the same tables in another order.
async fn bring_up_to_date(
    connection: &mut PgConnection,
    role: Role,
    login: &Login,
    wait: Duration,
) -> Result<usize, SetupError> {
    let refused = |error| login.refused(error);
    let done = migrations_done(connection, role, login).await?;
    let migrations = migrations();
    let wanted: Vec<_> = migrations
        .iter()
        .map(|m| (m.version, m.checksum.to_vec()))
        .collect();
    if done == wanted {
        return Ok(0);
    }
    if done
        .iter()
        .any(|(version, _)| !migrations.version_exists(*version))
    {
        return Err(SetupError::NewerSchema);
    }
    if login.owner.is_some() {
        return Err(login.no_rights());
    }

    connection
        .execute("CREATE SCHEMA IF NOT EXISTS hallkeep")
        .await
        .map_err(refused)?;
    let looks = !done.iter().any(|(version, _)| *version == PLAIN_ADDRESSES);
    keep_tidying_away(connection).await.map_err(refused)?;
    let mut first = Vec::new();
    for tried in 1.. {
        // Undone as a whole, it holds none of the tables any more, and still the lock of `prepare`.
        let mut part = connection.begin().await.map_err(refused)?;
        let limits = limits(GIVES_WAY_AFTER, SETUP_IDLE);
        part.execute(AssertSqlSafe(limits)).await.map_err(refused)?;
        let found = match take_tables(&mut part, &mut first).await {
            Ok(()) if looks => addresses_to_change(&mut part).await,
            taken => taken.map(|()| String::new()),
        };
        let ran = match found {
            Ok(changes) if changes.is_empty() => migrations.run(&mut *part).await,
            Ok(changes) => return Err(SetupError::AddressesNotPlain { changes }),
            Err(error) => Err(MigrateError::Execute(error)),
        };
        let error = match ran {
            Ok(()) => {
                part.commit().await.map_err(refused)?;
                break;
            }
            Err(MigrateError::Execute(error) | MigrateError::ExecuteMigration(error, _)) => error,
            Err(other) => {
                return Err(SetupError::Migration {
                    reason: other.to_string(),
                });
            }
        };
        if tried == MOST_TRIES || !has_state(&error, &["40P01", "55P03"]) {
            return Err(refused(error));
        }
        part.rollback().await.map_err(refused)?;
        sleep(PAUSE).await;
    }
    let usual = limits(wait, SETUP_IDLE);
    connection
        .execute(AssertSqlSafe(usual))
        .await
        .map_err(refused)?;
    give_rights(connection, role).await.map_err(refused)?;
    Ok(wanted.len().saturating_sub(done.len()))
}

/// Postgres tidies a large table for minutes, and nothing can change one meanwhile. It stops for whoever has
/// waited a second, which [`GIVES_WAY_AFTER`] does not. This lock waits that long, nobody who reads or writes
/// waits for it, and as long as it is held no more tidying begins.
async fn keep_tidying_away(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    let take = "DO $$ DECLARE one name; BEGIN
        FOR one IN SELECT relname FROM pg_class
            WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r' ORDER BY relname
        LOOP
            EXECUTE format('LOCK TABLE hallkeep.%I IN SHARE UPDATE EXCLUSIVE MODE', one);
        END LOOP;
    END $$";
    connection.execute(take).await.map(|_| ())
}

/// Takes every table there is before anything is done, so that a migration never waits for one while it has
/// changed another. All of it takes no longer than [`GIVES_WAY_AFTER`], or is given back.
///
/// Postgres takes them one by one, and those who sign in at another copy do it in an order of their own. Whoever
/// has one that is still to come and wants one that is taken here stands still, and so does this. So the one that
/// it was given up for is noted in `first` and is the first to be taken the next time: then they wait there
/// before they have anything.
async fn take_tables(
    connection: &mut PgConnection,
    first: &mut Vec<String>,
) -> Result<(), sqlx::Error> {
    let order: Vec<_> = first.iter().map(|table| in_plain_sql(table)).collect();
    let take = format!(
        "DO $$ DECLARE
            taken name;
            until timestamptz := clock_timestamp() + interval '{wait} ms';
        BEGIN
            FOR taken IN SELECT relname FROM pg_class
                WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'
                ORDER BY array_position(ARRAY[{order}]::name[], relname), relname
            LOOP
                -- None would be no limit.
                PERFORM set_config('lock_timeout', greatest(1,
                    ceil(extract(milliseconds FROM until - clock_timestamp())))::int::text, true);
                EXECUTE format('LOCK TABLE hallkeep.%I IN ACCESS EXCLUSIVE MODE', taken);
            END LOOP;
            PERFORM set_config('lock_timeout', '{wait}', true);
        EXCEPTION WHEN lock_not_available OR deadlock_detected THEN
            RAISE lock_not_available USING TABLE = taken;
        END $$",
        wait = GIVES_WAY_AFTER.as_millis(),
        order = order.join(", "),
    );
    let taken = connection.execute(AssertSqlSafe(take)).await;
    if let Err(sqlx::Error::Database(error)) = &taken
        && let Some(table) = error.table()
    {
        first.retain(|one| one != table);
        first.insert(0, table.to_owned());
    }
    taken.map(|_| ())
}

/// What to say to the database so that it holds no address that [`PLAIN_ADDRESSES`] refuses. It is told at
/// most so many at once, and the next start tells the others.
async fn addresses_to_change(connection: &mut PgConnection) -> Result<String, sqlx::Error> {
    const TOLD: usize = 20;
    let mut tx = connection.begin().await?;
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT quote_ident(c.relname), quote_ident(a.attname)
        FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
        WHERE a.atttypid = to_regtype('hallkeep.address') AND c.relkind = 'r' AND NOT a.attisdropped
        ORDER BY c.relname, a.attname",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut changes = Vec::new();
    for (table, column) in columns {
        // Whoever owns the tables sees no row of theirs until then. It is taken back below.
        let unforced = format!("ALTER TABLE hallkeep.{table} NO FORCE ROW LEVEL SECURITY");
        tx.execute(AssertSqlSafe(unforced)).await?;
        let found: Vec<(String,)> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT DISTINCT {column}::text FROM hallkeep.{table}
            WHERE octet_length({column}) <> length({column}) ORDER BY 1 LIMIT {TOLD}"
        )))
        .fetch_all(&mut *tx)
        .await?;
        changes.extend(found.iter().map(|(address,)| {
            let plain = mail_address(address).unwrap_or_else(|_| "ADDRESS".to_owned());
            format!(
                "\n  UPDATE hallkeep.{table} SET {column} = {} WHERE {column} = {};",
                in_plain_sql(&plain),
                in_plain_sql(address)
            )
        }));
    }
    tx.rollback().await?;
    changes.truncate(TOLD);
    Ok(changes.concat())
}

/// A text for a statement, in which each letter of another alphabet is a number. So it can be told from the
/// plain one that it looks like, and be typed.
fn in_plain_sql(text: &str) -> String {
    let mut quoted = String::new();
    for letter in text.chars() {
        match letter {
            '\'' => quoted.push_str("''"),
            '\\' => quoted.push_str("\\\\"),
            ' '..='~' => quoted.push(letter),
            _ => quoted.push_str(&format!("\\+{:06X}", u32::from(letter))),
        }
    }
    if quoted.contains('\\') {
        format!("U&'{quoted}'")
    } else {
        format!("'{quoted}'")
    }
}

async fn migrations_done(
    connection: &mut PgConnection,
    role: Role,
    login: &Login,
) -> Result<Vec<(i64, Vec<u8>)>, SetupError> {
    let query = sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations ORDER BY version");
    read(connection, role, login, "_sqlx_migrations", query).await
}

/// The check values of the ring keys the database was used with.
async fn ring_checks(
    connection: &mut PgConnection,
    role: Role,
    login: &Login,
) -> Result<Vec<Vec<u8>>, SetupError> {
    let query = sqlx::query_as("SELECT sealed FROM key_ring_checks ORDER BY id");
    let checks: Vec<(Vec<u8>,)> = read(connection, role, login, "key_ring_checks", query).await?;
    Ok(checks.into_iter().map(|(sealed,)| sealed).collect())
}

/// All that a query finds in a table, and nothing when there is no such table yet. The login may be
/// able to read it only as the role: when it inherits nothing.
async fn read<T>(
    connection: &mut PgConnection,
    role: Role,
    login: &Login,
    table: &str,
    query: QueryAs<'_, Postgres, T, PgArguments>,
) -> Result<Vec<T>, SetupError>
where
    T: Send + Unpin + for<'r> FromRow<'r, PgRow>,
{
    let refused = |error| login.refused(error);
    for role in [Role::Login, role] {
        let mut tx = connection.begin().await.map_err(refused)?;
        let scope = Settings::from(System::Signing);
        tx.execute(AssertSqlSafe(format!(
            "{}; {}",
            role.set_local(),
            scope.sql()
        )))
        .await
        .map_err(refused)?;
        let readable: Option<bool> = sqlx::query_scalar(
            "SELECT has_schema_privilege(n.oid, 'USAGE') AND has_table_privilege(c.oid, 'SELECT')
            FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = 'hallkeep' AND c.relname = $1",
        )
        .bind(table)
        .fetch_optional(&mut *tx)
        .await
        .map_err(refused)?;
        if readable == Some(false) {
            tx.rollback().await.map_err(refused)?;
            continue;
        }
        let found = match readable {
            None => Vec::new(),
            Some(_) => query.fetch_all(&mut *tx).await.map_err(refused)?,
        };
        // Back to the role and the scope there was.
        tx.rollback().await.map_err(refused)?;
        return Ok(found);
    }
    Err(login.no_rights())
}

fn has_state(error: &sqlx::Error, states: &[&str]) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .is_some_and(|state| states.contains(&state.as_ref()))
}

fn setup_error(error: sqlx::Error) -> SetupError {
    if has_state(&error, &["55P03"]) {
        return SetupError::Locked;
    }
    let reason = error.to_string();
    match Error::from(error) {
        Error::Unavailable => SetupError::Interrupted,
        _ => SetupError::Migration { reason },
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::Connections;
    use std::collections::BTreeSet;

    use hallkeep_core::{
        AppSessionId, OrganizationId, PersonId, ProofRow, Proven, SecondStep, Sessions, SignedInBy,
        decide_again,
    };
    use sqlx::migrate::Migration;
    use time::OffsetDateTime;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::scope::Settings;
    use crate::testing::{TestDatabase, TestLogin};

    async fn superuser(database: &TestDatabase, sql: String) {
        let mut superuser = database.superuser().await;
        superuser.execute(AssertSqlSafe(sql)).await.unwrap();
    }

    async fn open(url: &str) -> Result<Store, SetupError> {
        Store::open_with(options(url)?, PATIENCE, 2).await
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
        assert_eq!(steps, migrations().iter().count());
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
                let all = hallkeep_core::Page {
                    after: None,
                    limit: 100,
                };
                let groups = tx.groups(None, all).await?;
                Ok((tx, groups))
            })
            .await;
        assert_eq!(found.unwrap().items, []);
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
        let root = Login {
            name: "root".to_owned(),
            owner: None,
        };
        let error = check(&mut connection, Role::Login, &root)
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("which is a superuser"),
            "{error}"
        );
        open(&database.url()).await.unwrap();
        assert_eq!(check(&mut connection, Role::App, &root).await, Ok(()));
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
    fn postgres_18_is_new_enough() {
        assert!(is_too_old(170_010));
        assert!(!is_too_old(180_000));
        assert!(!is_too_old(190_000));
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
        let error = open(&url).await.err().unwrap();
        assert_eq!(error.code(), "database_schema_of_another");
        let says = error.to_string();
        assert!(says.contains(&format!("GRANT hallkeep_app TO {};", login.name)));
        superuser(&database, format!("GRANT hallkeep_app TO {}", login.name)).await;
        let store = open(&url).await.unwrap();
        assert_eq!(works_as(&store).await, "hallkeep_app");

        // Nor does it take inheriting anything.
        superuser(&database, format!("ALTER ROLE {} NOINHERIT", login.name)).await;
        superuser(
            &database,
            format!(
                "REVOKE hallkeep_app FROM {0}; GRANT hallkeep_app TO {0}",
                login.name
            ),
        )
        .await;
        let store = open(&url).await.unwrap();
        assert_eq!(works_as(&store).await, "hallkeep_app");

        // The program is newer than the tables, which are not its own to change.
        let all =
            "CREATE TABLE kept AS SELECT * FROM _sqlx_migrations; DELETE FROM _sqlx_migrations";
        superuser(&database, all.to_owned()).await;
        let error = open(&url).await.err().unwrap();
        assert_eq!(error.code(), "database_schema_of_another");
        // It is older than them.
        let later = "INSERT INTO _sqlx_migrations SELECT * FROM kept;
            INSERT INTO _sqlx_migrations SELECT 9999, 'later', now(), true, 'x', 0";
        superuser(&database, later.to_owned()).await;
        assert_eq!(open(&url).await.err(), Some(SetupError::NewerSchema));
    }

    /// The login owns the database, and the schema was there before it.
    #[tokio::test]
    async fn a_schema_that_belongs_to_another_role_is_said_to() {
        let (login, other) = (TestLogin::create("").await, TestLogin::create("").await);
        let database = TestDatabase::create_for(&login).await;
        let sql = format!("CREATE SCHEMA hallkeep AUTHORIZATION {}", other.name);
        superuser(&database, sql).await;
        let error = migrate(&database.url_as(&login)).await.unwrap_err();
        let expected = SetupError::SchemaOfAnother {
            login: login.name.clone(),
            owner: other.name.clone(),
        };
        assert_eq!(error, expected);
        assert!(
            error
                .to_string()
                .contains(&format!("belongs to {}", other.name))
        );
        assert_eq!(
            migrate(&database.url()).await,
            Ok(migrations().iter().count())
        );
    }

    /// The tests share the server's one `hallkeep_app`, so none of them can take its walls away.
    #[test]
    fn a_role_that_skips_the_walls_is_told_how_to_stop() {
        let says = |role: Role, superuser, bypasses| {
            let name = "some_role".to_owned();
            skips_walls(role, name, superuser, bypasses, "me").map(|error| error.to_string())
        };
        assert_eq!(says(Role::App, false, false), None);
        let app = says(Role::App, false, true).unwrap();
        assert!(app.contains("some_role, which has BYPASSRLS"), "{app}");
        assert!(app.contains(": ALTER ROLE some_role NOBYPASSRLS;"), "{app}");
        assert!(!app.contains("GRANT"), "{app}");
        let app = says(Role::App, true, true).unwrap();
        assert!(
            app.contains("ALTER ROLE some_role NOSUPERUSER NOBYPASSRLS;"),
            "{app}"
        );
        let login = says(Role::Login, true, false).unwrap();
        assert!(login.contains("GRANT hallkeep_app TO me;"), "{login}");
    }

    #[tokio::test]
    async fn another_copy_is_waited_for_and_not_for_ever() {
        let database = TestDatabase::create().await;
        let mut other = database.superuser().await;
        let hold = format!("BEGIN; SELECT pg_advisory_xact_lock({SETUP_LOCK})");
        other.execute(AssertSqlSafe(hold)).await.unwrap();
        let options = options(&database.url()).unwrap();
        let mut connection = options.connect().await.unwrap();
        let started = Instant::now();
        let wait = Duration::from_millis(300);
        let error = prepare(&mut connection, true, wait, any_ring)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "database_locked");
        assert!(started.elapsed() >= wait);
        assert!(is_empty(&database).await);

        let (prepared, ()) =
            tokio::join!(prepare(&mut connection, true, PATIENCE, any_ring), async {
                sleep(wait).await;
                other.execute("COMMIT").await.unwrap();
            });
        prepared.unwrap();
        // Nothing is left on the connection for whoever PgBouncer gives it to.
        let left: (String, String, String, i64) = sqlx::query_as(
            "SELECT current_setting('role'), current_setting('lock_timeout'),
                current_setting('search_path'),
                (SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND pid = pg_backend_pid())",
        )
        .fetch_one(&mut connection)
        .await
        .unwrap();
        let clean = ("none", "0", "\"$user\", public", 0);
        assert_eq!((&*left.0, &*left.1, &*left.2, left.3), clean);
    }

    /// Someone signs in at a copy of the version before, and takes two tables in the other order. The setup
    /// gives way, whichever of the two finds out first, and nobody who signs in is cut off.
    #[tokio::test]
    async fn a_migration_gives_way_to_who_signs_in_and_begins_again() {
        // The look for addresses that are not plain is not made after that migration.
        for (version, finds_out_by_itself) in [
            (PLAIN_ADDRESSES, false),
            (PLAIN_ADDRESSES, true),
            (21, false),
            (21, true),
        ] {
            let database = TestDatabase::create().await;
            migrate_before(version, &database.url()).await;
            if finds_out_by_itself {
                let soon =
                    "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET deadlock_timeout = 20',
                    current_database()); END $$";
                superuser(&database, soon.to_owned()).await;
            }
            let mut signs_in = database.superuser().await;
            let holds = "SET deadlock_timeout = '1min'; SET search_path = hallkeep; BEGIN;
                LOCK TABLE sessions IN ROW EXCLUSIVE MODE";
            signs_in.execute(holds).await.unwrap();
            let goes_on = async {
                database.until_one_waits().await;
                // The setup has this one already.
                let takes = "LOCK TABLE people IN ROW EXCLUSIVE MODE; COMMIT";
                signs_in.execute(takes).await.map(|_| ())
            };
            let url = database.url();
            let (opened, signed_in) = tokio::join!(open(&url), goes_on);
            assert!(signed_in.is_ok(), "{signed_in:?}");
            assert!(opened.is_ok(), "{:?}", opened.err());
        }
    }

    /// Of two tables that somebody takes in the other order, the one that it was given up for comes first the
    /// next time, and what it has is all of them or none.
    #[tokio::test]
    async fn all_tables_are_taken_or_none_and_the_one_it_waited_for_comes_first_the_next_time() {
        let database = TestDatabase::create().await;
        open(&database.url()).await.unwrap();
        let mut other = database.superuser().await;
        let hold = async |table: &str, other: &mut PgConnection| {
            let hold = format!("BEGIN; LOCK TABLE hallkeep.{table} IN ACCESS SHARE MODE");
            other.execute(AssertSqlSafe(hold)).await.unwrap();
        };
        let mut connection = connect(&options(&database.url()).unwrap(), PATIENCE)
            .await
            .unwrap();
        let mut first = Vec::new();
        for (table, then) in [
            ("sessions", vec!["sessions"]),
            ("people", vec!["people", "sessions"]),
            ("sessions", vec!["sessions", "people"]),
        ] {
            hold(table, &mut other).await;
            let mut part = connection.begin().await.unwrap();
            let begun = Instant::now();
            let refused = take_tables(&mut part, &mut first).await.unwrap_err();
            assert!(
                begun.elapsed() < GIVES_WAY_AFTER * 5,
                "{:?}",
                begun.elapsed()
            );
            assert!(has_state(&refused, &["55P03"]), "{refused:?}");
            assert_eq!(first, then);
            part.rollback().await.unwrap();
            other.execute("ROLLBACK").await.unwrap();
        }
        let mut part = connection.begin().await.unwrap();
        take_tables(&mut part, &mut first).await.unwrap();
        let free = "SELECT count(*) FROM pg_class c
            WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r' AND NOT EXISTS (
                SELECT FROM pg_locks WHERE relation = c.oid AND mode = 'AccessExclusiveLock' AND granted)";
        assert_eq!(database.value(free).await, "0");
        let wait: String = sqlx::query_scalar("SELECT current_setting('lock_timeout')")
            .fetch_one(&mut *part)
            .await
            .unwrap();
        assert_eq!(wait, "100ms");
    }

    /// Postgres stops tidying a table only for whoever waits for it longer than the setup waits for those who
    /// sign in, and they do not wait behind it.
    #[tokio::test]
    async fn the_setup_waits_for_a_table_that_is_tidied_and_holds_nobody_up() {
        let database = TestDatabase::create().await;
        migrate_before(21, &database.url()).await;
        let mut tidies = database.superuser().await;
        // The lock that this takes.
        let holds = "BEGIN; LOCK TABLE hallkeep.audit_log IN SHARE UPDATE EXCLUSIVE MODE";
        tidies.execute(holds).await.unwrap();
        let meanwhile = async {
            database.until_one_waits().await;
            let waits = "SELECT string_agg(relation::regclass::text || ' ' || mode || ' ' || waitstart, ',')
                FROM pg_locks WHERE NOT granted
                    AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";
            let at_first = database.value(waits).await;
            assert!(
                at_first.contains("audit_log ShareUpdateExclusiveLock"),
                "{at_first}"
            );
            sleep(Duration::from_millis(1500)).await;
            assert_eq!(database.value(waits).await, at_first, "it still waits");
            let all = "SET lock_timeout = 1000; DO $$ DECLARE one regclass; BEGIN
                FOR one IN SELECT oid FROM pg_class
                    WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'
                LOOP EXECUTE format('LOCK TABLE %s IN ROW EXCLUSIVE MODE', one); END LOOP;
            END $$";
            superuser(&database, all.to_owned()).await;
            tidies.execute("ROLLBACK").await.unwrap();
        };
        let url = database.url();
        let (opened, ()) = tokio::join!(open(&url), meanwhile);
        assert!(opened.is_ok(), "{:?}", opened.err());
    }

    #[tokio::test]
    async fn a_migration_that_is_refused_for_another_reason_is_tried_once() {
        let database = TestDatabase::create().await;
        migrate_before(21, &database.url()).await;
        // What a sequence counted is not undone with the migration.
        let refuses = "CREATE SEQUENCE public.tries;
            CREATE FUNCTION public.refuses() RETURNS event_trigger LANGUAGE plpgsql AS $$ BEGIN
                PERFORM nextval('public.tries');
                RAISE 'the disk is full' USING ERRCODE = 'disk_full';
            END $$;
            CREATE EVENT TRIGGER refuses ON ddl_command_start WHEN TAG IN ('ALTER TABLE', 'CREATE TABLE')
                EXECUTE FUNCTION public.refuses()";
        superuser(&database, refuses.to_owned()).await;
        assert!(open(&database.url()).await.is_err());
        let tries = "SELECT last_value FROM public.tries WHERE is_called";
        assert_eq!(database.value(tries).await, "1");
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

    /// Refusal R76: who can only read, as the role that makes backups, changes nothing by a function that works with the
    /// rights of its owner. Each such function there is, also in a database that was set up before or restored.
    #[tokio::test]
    async fn nobody_else_runs_a_function_with_its_owners_rights() {
        let database = TestDatabase::create().await;
        open(&database.url()).await.unwrap();
        let count = |more: &str| {
            format!(
                "SELECT count(*) FROM pg_proc p WHERE pronamespace = 'hallkeep'::regnamespace AND prosecdef {more}"
            )
        };
        assert_ne!(database.value(count("")).await, "0");
        let open_to_all = count(
            "AND EXISTS (SELECT FROM aclexplode(coalesce(proacl, acldefault('f', proowner))) WHERE grantee = 0)",
        );
        assert_eq!(database.value(&open_to_all).await, "0");

        superuser(
            &database,
            "GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA hallkeep TO PUBLIC".to_owned(),
        )
        .await;
        assert_ne!(database.value(&open_to_all).await, "0");
        let store = open(&database.url()).await.unwrap();
        assert_eq!(works_as(&store).await, "hallkeep_app");
        assert_eq!(database.value(&open_to_all).await, "0");
        let ours = count("AND NOT has_function_privilege('hallkeep_app', p.oid, 'EXECUTE')");
        assert_eq!(database.value(ours).await, "0");

        // A login that serves and does not own them says so, and serves. The owner's `migrate` closes them.
        let login = TestLogin::create("").await;
        let open_again = format!(
            "GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA hallkeep TO PUBLIC; GRANT hallkeep_app TO {}",
            login.name
        );
        superuser(&database, open_again).await;
        let url = database.url_as(&login);
        let mut other = connect(&options(&url).unwrap(), PATIENCE).await.unwrap();
        assert!(!close_to_others(&mut other).await.unwrap());
        open(&url).await.unwrap();
        migrate(&database.url()).await.unwrap();
        assert!(close_to_others(&mut other).await.unwrap());
    }

    /// Brings an empty database to where it was before one of the migrations.
    async fn migrate_before(version: i64, url: &str) {
        migrate_only(|one| one.version < version, url).await;
    }

    async fn migrate_only(which: impl Fn(&Migration) -> bool, url: &str) {
        let mut connection = connect(&options(url).unwrap(), PATIENCE).await.unwrap();
        let mut some = migrations();
        some.migrations = some.iter().filter(|one| which(one)).cloned().collect();
        connection
            .execute("CREATE SCHEMA hallkeep; SET search_path = hallkeep, pg_temp")
            .await
            .unwrap();
        some.run(&mut connection).await.unwrap();
    }

    /// 0097 came to main while 0096 was with its readers. Neither rests on the other.
    #[tokio::test]
    async fn the_keys_that_are_known_come_after_a_step_with_a_higher_number_too() {
        let login = TestLogin::create("").await;
        let tables = "SELECT string_agg(concat_ws(' ', table_name, column_name, data_type), E'\\n'
            ORDER BY table_name, column_name) FROM information_schema.columns WHERE table_schema = 'hallkeep'";
        let mut found = Vec::new();
        for is_late in [false, true] {
            let database = TestDatabase::create_for(&login).await;
            let url = database.url_as(&login);
            if is_late {
                migrate_only(|one| one.version != 96, &url).await;
                assert!(!database.value(tables).await.contains("outside_known_keys"));
            }
            open(&url).await.unwrap();
            found.push(database.value(tables).await);
        }
        assert!(found[0].contains("outside_known_keys"));
        assert_eq!(found[0], found[1]);
    }

    /// Two branches had their numbers before either was done, and the higher one was done first. Whoever ran
    /// that version gets the lower one with the next, and has then what everybody has.
    #[tokio::test]
    async fn a_step_with_a_lower_number_than_the_last_is_caught_up_with() {
        let login = TestLogin::create("").await;
        let in_order = TestDatabase::create_for(&login).await;
        migrate(&in_order.url_as(&login)).await.unwrap();

        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        let there = |one: &Migration| one.version < 55 || [56, 67, 68, 69].contains(&one.version);
        migrate_only(there, &url).await;
        let ids = [(); 8].map(|()| uuid::Uuid::now_v7());
        let [
            organization,
            person,
            member,
            app,
            issuer,
            session,
            sign_in,
            asked,
        ] = ids;
        let rows = format!(
            "SET search_path = hallkeep;
            INSERT INTO issuers (id, origin, passkey_domain)
                VALUES ('{issuer}', 'https://id.example.com', 'id.example.com');
            INSERT INTO organizations (id, name, title) VALUES ('{organization}', 'org', 'Org');
            INSERT INTO people (id, name) VALUES ('{person}', 'Robin Vega');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES ('{member}', '{organization}', '{person}', 'Robin Vega', 'robin@example.com');
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                VALUES ('{app}', '{organization}', '{issuer}', 'wiki', 'Wiki');
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{organization}', '{app}', '{organization}');
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{organization}', '{app}', '{member}');
            INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                VALUES ('{session}', '{person}', decode(repeat('07', 32), 'hex'), now() + interval '1 day');
            INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
                VALUES (gen_random_uuid(), '{session}', '{person}', 'passkey', now());
            INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    session_id, issuer_id, auth_time, methods, ended_at)
                VALUES ('{sign_in}', '{organization}', '{app}', '{member}', '{person}', '{session}',
                    '{issuer}', now(), '{{passkey}}', now());
            INSERT INTO last_chosen (person_id, app_id, chosen)
                VALUES ('{person}', '{app}', '{organization}');
            INSERT INTO asked_access (id, person_id, app_id, app_title, named, created_at, expires_at)
                VALUES ('{asked}', '{person}', '{app}', 'Wiki', '{organization}', now(),
                    now() + interval '30 days')"
        );
        superuser(&database, rows).await;
        let kept = "SELECT jsonb_build_array(
            (SELECT to_jsonb(t) FROM people t), (SELECT to_jsonb(t) FROM memberships t),
            (SELECT to_jsonb(t) FROM access t), (SELECT to_jsonb(t) FROM sessions t),
            (SELECT to_jsonb(t) FROM session_proofs t), (SELECT to_jsonb(t) FROM app_sessions t),
            (SELECT to_jsonb(t) FROM last_chosen t), (SELECT to_jsonb(t) FROM asked_access t))";
        let before = database.value(kept).await;
        let one_lacks = format!("SELECT ({kept}) @> '[null]'");
        assert_eq!(database.value(one_lacks).await, "false", "{before}");

        let missing = migrations().iter().filter(|one| !there(one)).count();
        assert!(missing > 0);
        assert_eq!(migrate(&url).await, Ok(missing));
        // A later step may give a row one more column.
        let all_kept = format!("SELECT ({kept}) @> '{before}'");
        assert_eq!(database.value(all_kept).await, "true");
        assert_eq!(all_there_is(&database).await, all_there_is(&in_order).await);
        let store = open(&url).await.unwrap();
        let found = store
            .session([7; 32], OffsetDateTime::now_utc())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found.proofs.len(), 1, "{found:?}");
        let organization = OrganizationId::from_uuid(organization);
        database.outside_login(organization).await;
    }

    /// The columns, rules, walls, triggers, functions and rights of Hallkeep's tables, a line for each. In which
    /// order a table has its columns is not told: nothing asks for them by that.
    async fn all_there_is(database: &TestDatabase) -> Vec<String> {
        let all = "SELECT string_agg(line, chr(1) ORDER BY line COLLATE \"C\") FROM (
            SELECT concat_ws(' ', 'column', c.relname, a.attname, format_type(a.atttypid, a.atttypmod),
                a.attnotnull, pg_get_expr(d.adbin, d.adrelid), a.attacl) line
            FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid
                LEFT JOIN pg_attrdef d ON (d.adrelid, d.adnum) = (a.attrelid, a.attnum)
            WHERE c.relnamespace = 'hallkeep'::regnamespace AND c.relkind = 'r' AND a.attnum > 0
                AND NOT a.attisdropped
            UNION ALL SELECT concat_ws(' ', 'table', relname, relkind, relrowsecurity, relforcerowsecurity, relacl)
            FROM pg_class WHERE relnamespace = 'hallkeep'::regnamespace
            UNION ALL SELECT concat_ws(' ', 'rule', conrelid::regclass, conname, pg_get_constraintdef(oid))
            FROM pg_constraint WHERE connamespace = 'hallkeep'::regnamespace
            UNION ALL SELECT indexdef FROM pg_indexes WHERE schemaname = 'hallkeep'
            UNION ALL SELECT concat_ws(' ', 'wall', p) FROM pg_policies p WHERE schemaname = 'hallkeep'
            UNION ALL SELECT pg_get_triggerdef(t.oid) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid
            WHERE c.relnamespace = 'hallkeep'::regnamespace AND NOT t.tgisinternal
            UNION ALL SELECT concat_ws(' ', pg_get_functiondef(oid), proacl) FROM pg_proc
            WHERE pronamespace = 'hallkeep'::regnamespace AND prokind IN ('f', 'p')) lines";
        let lines = database.value(all).await;
        lines.split('\u{1}').map(str::to_owned).collect()
    }

    /// Migration 0050 came to main after some with a higher number. Where they ran first the walls are the same as in
    /// a new database, also where one of them made a table for an organization, with the policies for its removal.
    #[tokio::test]
    async fn the_walls_are_the_same_whether_the_end_of_an_organization_came_first_or_last() {
        let walls = "SELECT string_agg(concat_ws(' ', polrelid::regclass, polname, polcmd,
                pg_get_expr(polqual, polrelid), pg_get_expr(polwithcheck, polrelid)), E'\\n'
                ORDER BY polrelid::regclass::text, polname)
            FROM pg_policy WHERE polrelid::regclass::text NOT LIKE '%came_first'";
        let mut found = Vec::new();
        for is_last in [false, true] {
            let login = TestLogin::create("").await;
            let database = TestDatabase::create_for(&login).await;
            let url = database.url_as(&login);
            if is_last {
                // It makes these policies for what was there. Whatever makes its own came to main after it, as
                // do 0061, 0077, 0079, 0080, 0081, 0083, 0084, 0085, 0089, 0093 and 0094, which build on tables of some
                // of those.
                let is_after = |one: &Migration| {
                    [61, 77, 79, 80, 81, 83, 84, 85, 89, 93, 94].contains(&one.version)
                        || one.sql.as_str().contains("removal_reads")
                };
                migrate_only(|one| !is_after(one), &url).await;
                let table = "SET search_path = hallkeep;
                    CREATE TABLE came_first (organization_id uuid NOT NULL REFERENCES organizations);
                    CREATE POLICY removal_reads ON came_first FOR SELECT USING (true);
                    CREATE POLICY removal_removes ON came_first FOR DELETE USING (true);
                    DO $$ BEGIN EXECUTE format('ALTER TABLE came_first OWNER TO %I',
                        (SELECT relowner::regrole::text FROM pg_class WHERE oid = 'organizations'::regclass));
                    END $$";
                superuser(&database, table.to_owned()).await;
            }
            open(&url).await.unwrap();
            found.push(database.value(walls).await);
        }
        assert!(found[0].contains("removal_removes"));
        assert_eq!(found[0], found[1]);
    }

    /// The customers that were made before 0057 know from it whose they are.
    #[tokio::test]
    async fn a_customer_from_before_knows_whose_it_is_from_the_start() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(57, &url).await;
        let rows = "SET search_path = hallkeep;
            SET session_replication_role = replica;
            INSERT INTO organizations (id, name, title)
                VALUES (md5('maker')::uuid, 'maker', 'Maker'), (md5('one')::uuid, 'one', 'One'),
                    (md5('other')::uuid, 'other', 'Other');
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                VALUES (md5('app')::uuid, md5('maker')::uuid, md5('issuer')::uuid, 'app', 'App');
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id,
                    owner_title, served_name, served_title, made_for_app)
                VALUES (md5('maker')::uuid, md5('app')::uuid, md5('one')::uuid, 'Maker', 'one', 'One', true),
                    (md5('maker')::uuid, md5('app')::uuid, md5('other')::uuid, 'Maker', 'other', 'Other', false)";
        superuser(&database, rows.to_owned()).await;
        open(&url).await.unwrap();
        let known = "SELECT string_agg(concat_ws(' ', name,
                customer_of_organization = md5('maker')::uuid, customer_of_app = md5('app')::uuid),
                ', ' ORDER BY name) FROM hallkeep.organizations";
        assert_eq!(database.value(known).await, "maker, one t t, other");
    }

    /// Nobody noted whether they had said that an address is theirs. Whoever joined with it had.
    #[tokio::test]
    async fn an_address_that_was_changed_before_is_asked_about_once() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(42, &url).await;
        let mut rows = "SET search_path = hallkeep;
            INSERT INTO organizations (id, name, title) VALUES (md5('org')::uuid, 'org', 'Org');"
            .to_owned();
        for (name, changed_at, back_since) in [
            ("joined", "NULL", "NULL"),
            ("changed", "now()", "NULL"),
            ("back", "now()", "now()"),
            ("changed since", "now()", "now() - interval '1 day'"),
        ] {
            rows += &format!(
                "INSERT INTO people (id, name) VALUES (md5('{name}')::uuid, '{name}');
                INSERT INTO memberships
                    (id, organization_id, person_id, name, address, changed_at, back_since)
                VALUES (gen_random_uuid(), md5('org')::uuid, md5('{name}')::uuid, '{name}',
                    'sam@example.com', {changed_at}, {back_since});"
            );
        }
        superuser(&database, rows).await;
        open(&url).await.unwrap();
        let said =
            "SELECT string_agg(name, ', ' ORDER BY name) FROM memberships WHERE address_said";
        assert_eq!(database.value(said).await, "back, joined");
        // From now on, nothing is told of one that is made without a thought of it.
        let more = "SET search_path = hallkeep;
            INSERT INTO people (id, name) VALUES (md5('new')::uuid, 'new');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
            VALUES (gen_random_uuid(), md5('org')::uuid, md5('new')::uuid, 'new', 'new@example.com')";
        superuser(&database, more.to_owned()).await;
        assert_eq!(database.value(said).await, "back, joined");
        assert_eq!(forced(&database).await.len(), walled(&database).await);
    }

    /// What people showed before a proof named its login goes on, here and in an app. An outside login that
    /// nobody can name says nothing, if there ever was one.
    #[tokio::test]
    async fn what_was_proven_before_logins_were_named_goes_on() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(48, &url).await;
        let ids = [(); 7].map(|()| uuid::Uuid::now_v7());
        let [organization, person, member, app, issuer, session, sign_in] = ids;
        let rows = format!(
            "SET search_path = hallkeep;
            INSERT INTO issuers (id, origin, passkey_domain)
                VALUES ('{issuer}', 'https://id.example.com', 'id.example.com');
            INSERT INTO organizations (id, name, title) VALUES ('{organization}', 'org', 'Org');
            INSERT INTO people (id, name) VALUES ('{person}', 'Robin Vega');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES ('{member}', '{organization}', '{person}', 'Robin Vega', 'robin@example.com');
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                VALUES ('{app}', '{organization}', '{issuer}', 'wiki', 'Wiki');
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{organization}', '{app}', '{organization}');
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{organization}', '{app}', '{member}');
            INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                VALUES ('{session}', '{person}', decode(repeat('07', 32), 'hex'), now() + interval '1 day');
            INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at)
                SELECT gen_random_uuid(), '{session}', '{person}', method,
                    CASE method WHEN 'outside_login' THEN '{organization}'::uuid END, now()
                FROM unnest(ARRAY['passkey', 'password', 'totp', 'outside_login']) method;
            INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    session_id, issuer_id, auth_time, methods)
                VALUES ('{sign_in}', '{organization}', '{app}', '{member}', '{person}', '{session}',
                    '{issuer}', now(), '{{passkey,password,totp,outside_login}}')"
        );
        superuser(&database, rows).await;
        let store = open(&url).await.unwrap();
        let (person, now) = (PersonId::from_uuid(person), OffsetDateTime::now_utc());
        let found = store.session([7; 32], now).await.unwrap().unwrap();
        let own = [
            Proven::SignIn(SignedInBy::Passkey),
            Proven::SignIn(SignedInBy::Password),
            Proven::SecondStep(SecondStep::Totp),
        ];
        let is_own = |proofs: &[ProofRow]| {
            proofs.len() == own.len() && proofs.iter().all(|proof| own.contains(&proof.proven))
        };
        assert!(is_own(&found.proofs), "{found:?}");
        let again = decide_again(&store, person, AppSessionId::from_uuid(sign_in), now).await;
        let granted = again.unwrap().unwrap();
        assert!(is_own(granted.proofs()), "{granted:?}");
        assert_eq!(forced(&database).await.len(), walled(&database).await);
    }

    /// One organization's mistake from before it was refused holds nobody up.
    #[tokio::test]
    async fn rules_from_before_that_nobody_can_meet_do_not_keep_hallkeep_from_starting() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(7, &url).await;
        let rows = r#"SET search_path = hallkeep;
            INSERT INTO organizations (id, name, title, rules) VALUES
                (gen_random_uuid(), 'a', 'A', '{"methods": []}'),
                (gen_random_uuid(), 'b', 'B', '{"idle_minutes": 0}'),
                (gen_random_uuid(), 'c', 'C', '{"longest_hours": 0}'),
                (gen_random_uuid(), 'd', 'D', '{}')"#;
        superuser(&database, rows.to_owned()).await;
        assert!(open(&url).await.is_ok());
        let kept = "SELECT string_agg(name || rules, ' ' ORDER BY name) FROM organizations";
        let expected = r#"a{"methods": []} b{"idle_minutes": 0} c{"longest_hours": 0} d{}"#;
        assert_eq!(database.value(kept).await, expected);
        // Each has the new role, and can be given rules that somebody meets.
        let roles = "SELECT count(*) FROM roles WHERE key = 'helper'";
        assert_eq!(database.value(roles).await, "4");
        database
            .run("UPDATE organizations SET rules = '{}' WHERE name <> 'd'")
            .await;
    }

    /// Names from before they were kept as they are read are found like new ones, whoever writes one next.
    #[tokio::test]
    async fn names_from_before_are_kept_as_they_are_read() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(39, &url).await;
        let organization = uuid::Uuid::now_v7();
        let mut rows = format!(
            "SET search_path = hallkeep;
            INSERT INTO organizations (id, name, title) VALUES ('{organization}', 'org', 'Org');"
        );
        for name in [
            "Eva Lind",
            "\u{415}va  Lind",
            "\u{c9}va\u{200b} Lind",
            "Robin Vega",
        ] {
            let id = uuid::Uuid::now_v7();
            rows += &format!(
                "INSERT INTO people (id, name) VALUES ('{id}', '{name}');
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                    VALUES ('{id}', '{organization}', '{id}', '{name}', '{id}@example.com');"
            );
        }
        superuser(&database, rows).await;
        assert!(open(&url).await.is_ok());
        let named =
            format!("SELECT count(*) FROM memberships WHERE name_here = '{organization} eva lind'");
        assert_eq!(database.value(named.clone()).await, "3");
        let renamed = "UPDATE memberships SET name = 'EVA LIND' WHERE name = 'Robin Vega'";
        superuser(&database, format!("SET search_path = hallkeep; {renamed}")).await;
        assert_eq!(database.value(named).await, "4");
    }

    /// Whoever had come back before this was written down counts as somebody who did, since a while ago.
    #[tokio::test]
    async fn who_came_back_before_it_was_written_down_did_so_at_their_last_change() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(23, &url).await;
        let organization = uuid::Uuid::now_v7();
        let mut rows = format!(
            "SET search_path = hallkeep;
            INSERT INTO organizations (id, name, title) VALUES ('{organization}', 'org', 'Org');"
        );
        for (name, then) in [
            ("stayed", ""),
            (
                "left",
                "UPDATE memberships SET ended_at = '2026-02-01Z' WHERE name = 'left';",
            ),
            (
                "back",
                "UPDATE memberships SET ended_at = '2026-02-01Z' WHERE name = 'back';
                UPDATE memberships SET ended_at = NULL, last_ended_at = '2026-02-01Z',
                    changed_at = '2026-03-01Z' WHERE name = 'back';",
            ),
            (
                "back unchanged",
                "UPDATE memberships SET ended_at = '2026-02-01Z' WHERE name = 'back unchanged';
                UPDATE memberships SET ended_at = NULL, last_ended_at = '2026-02-01Z'
                    WHERE name = 'back unchanged';",
            ),
        ] {
            let person = uuid::Uuid::now_v7();
            rows += &format!(
                "INSERT INTO people (id, name) VALUES ('{person}', 'Robin');
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES (gen_random_uuid(), '{organization}', '{person}', '{name}', 'a@example.com');
                SELECT set_config('hallkeep.organization', '{organization}', false),
                    set_config('hallkeep.person', '{person}', false); {then}"
            );
        }
        superuser(&database, rows).await;
        open(&url).await.unwrap();
        let back =
            "SELECT string_agg(concat_ws(' ', name, (came_back_at AT TIME ZONE 'UTC')::date),
            ', ' ORDER BY name) FROM memberships";
        let expected = "back 2026-03-01, back unchanged 2026-02-01, left, stayed";
        assert_eq!(database.value(back).await, expected);
    }

    #[test]
    fn a_text_for_a_statement_ends_where_it_should() {
        for (text, quoted) in [
            ("o'neil@example.com", "'o''neil@example.com'"),
            (r"a\b", r"U&'a\\b'"),
            ("\u{1f600}' ~", r"U&'\+01F600'' ~'"),
            ("\u{1b}[0m", r"U&'\+00001B[0m'"),
        ] {
            assert_eq!(in_plain_sql(text), quoted);
        }
    }

    /// What to do is said so that it can be done as it stands, by whoever is no superuser in the program.
    #[tokio::test]
    async fn an_address_from_before_that_is_not_plain_is_named_with_what_to_do() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(PLAIN_ADDRESSES, &url).await;
        let rows = "SET search_path = hallkeep;
            INSERT INTO people (id, name) VALUES (md5('sam')::uuid, 'Sam');
            INSERT INTO organizations (id, name, title) VALUES (md5('org')::uuid, 'org', 'Org');
            INSERT INTO person_emails (id, person_id, address) VALUES
                (gen_random_uuid(), md5('sam')::uuid, 'sam@example.com'),
                (gen_random_uuid(), md5('sam')::uuid, 'o''neil@\u{435}xample.com');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES (gen_random_uuid(), md5('org')::uuid, md5('sam')::uuid, 'Sam', 's\u{430}m@example.com')";
        superuser(&database, rows.to_owned()).await;
        let error = open(&url).await.err().unwrap();
        assert_eq!(error.code(), "database_addresses_not_plain");
        let said = error.to_string();
        assert!(said.is_ascii(), "{said}");
        let statements: Vec<_> = said.lines().skip(1).map(str::trim).collect();
        assert_eq!(
            statements,
            [
                r"UPDATE hallkeep.memberships SET address = 'ADDRESS' WHERE address = U&'s\+000430m@example.com';",
                r"UPDATE hallkeep.person_emails SET address = 'o''neil@xn--xample-2of.com' WHERE address = U&'o''neil@\+000435xample.com';",
            ]
        );
        // Nothing was changed, and the walls stand.
        let done = "SELECT max(version) FROM _sqlx_migrations";
        assert_eq!(database.value(done).await, "19");
        assert_eq!(forced(&database).await.len(), walled(&database).await);

        let known = statements
            .join(" ")
            .replace("'ADDRESS'", "'sam@example.com'");
        superuser(&database, known).await;
        open(&url).await.unwrap();
        let kept = "SELECT string_agg(address, ' ' ORDER BY address) FROM person_emails";
        let expected = "o'neil@xn--xample-2of.com sam@example.com";
        assert_eq!(database.value(kept).await, expected);
    }

    /// Refusal: an id from before 0051 can be put right only where it is known that no app was told it. What is known of
    /// a sign-in goes with the log, after 30 days at the earliest, so one that is older counts as told.
    #[tokio::test]
    async fn an_id_from_before_counts_as_told_where_nobody_can_say() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(51, &url).await;
        let rows = "SET search_path = hallkeep;
            INSERT INTO organizations (id, name, title) SELECT md5(name)::uuid, name, name
                FROM (VALUES ('org'), ('other')) AS of (name);
            CREATE TEMP TABLE ids (name text, days integer, opened_at text);
            INSERT INTO ids VALUES ('young', 29, NULL), ('old', 31, NULL), ('opened', 1, 'org'),
                ('through-another', 1, 'other');
            INSERT INTO people (id, name) SELECT md5(name)::uuid, name FROM ids;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT md5(at || i.name)::uuid, md5(at)::uuid, md5(i.name)::uuid, i.name, i.name || '@example.com'
                FROM ids i, (VALUES ('org'), ('other')) AS of (at);
            INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
                SELECT md5(opened_at)::uuid, md5(opened_at || name)::uuid, md5('wiki')::uuid, now(), 'wiki', 'Wiki'
                FROM ids WHERE opened_at IS NOT NULL;
            INSERT INTO app_person_ids (organization_id, app_id, person_id, called, created_at)
                SELECT md5('org')::uuid, md5('wiki')::uuid, md5(name)::uuid, name, now() - make_interval(days => days)
                FROM ids";
        superuser(&database, rows.to_owned()).await;
        open(&url).await.unwrap();
        let told =
            "SELECT string_agg(called, ' ' ORDER BY called) FROM app_person_ids WHERE told_at IS ";
        let expected = "old opened through-another";
        assert_eq!(database.value(format!("{told} NOT NULL")).await, expected);
        assert_eq!(database.value(format!("{told} NULL")).await, "young");
    }

    /// Refusal: an id from before 0082 stays for everybody alike where the app is open to others, or was by the log.
    #[tokio::test]
    async fn the_ids_from_before_of_an_app_that_was_open_to_others_count_as_told() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(82, &url).await;
        let rows = "SET search_path = hallkeep; SET session_replication_role = replica;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT md5('org')::uuid, md5(app)::uuid, md5(served)::uuid
                FROM (VALUES ('own', 'org'), ('open', 'org'), ('open', 'other'), ('closed', 'org')) AS of (app, served);
            INSERT INTO audit_log (id, organization_id, kind, actor, details)
                SELECT gen_random_uuid(), md5('org')::uuid, kind, 'system',
                    jsonb_build_object('app', jsonb_build_object('id', md5(app)::uuid))
                FROM (VALUES ('closed', 'app_closed_to'), ('own', 'app_changed')) AS of (app, kind);
            INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
                SELECT md5('org')::uuid, md5(app)::uuid, md5(name)::uuid, app || '-' || name
                FROM unnest(ARRAY['own', 'open', 'closed']) AS app, unnest(ARRAY['kim', 'max']) AS name";
        superuser(&database, rows.to_owned()).await;
        open(&url).await.unwrap();
        let told =
            "SELECT string_agg(called, ' ' ORDER BY called) FROM app_person_ids WHERE told_at IS ";
        let expected = "closed-kim closed-max open-kim open-max";
        assert_eq!(database.value(format!("{told} NOT NULL")).await, expected);
        let expected = "own-kim own-max";
        assert_eq!(database.value(format!("{told} NULL")).await, expected);
        let walled = walled(&database).await;
        assert_eq!(forced(&database).await.len(), walled);
    }

    /// Refusal R58: which addresses somebody had before is known from the log for the time before 0092, but not of
    /// whoever's name was taken out. From then on it is written down with each change, and goes with the name.
    #[tokio::test]
    async fn the_addresses_that_somebody_had_are_known_from_the_log_and_then_by_themselves() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(92, &url).await;
        let rows = r#"SET search_path = hallkeep; SET session_replication_role = replica;
            INSERT INTO people (id, name) VALUES (md5('sam')::uuid, 'Sam');
            INSERT INTO organizations (id, name, title) VALUES (md5('org')::uuid, 'org', 'Org');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT md5(name)::uuid, md5('org')::uuid, md5(name)::uuid, name, name || '@example.com'
                FROM unnest(ARRAY['kim', 'max', 'gone']) AS name;
            INSERT INTO audit_log (id, organization_id, kind, actor, details)
                SELECT gen_random_uuid(), md5('org')::uuid, 'member_changed', 'system', jsonb_build_object(
                    'member', jsonb_build_object('id', md5(name)::uuid), 'changes', jsonb_build_array(
                        jsonb_build_object('field', 'name', 'from', 'A', 'to', 'B'),
                        jsonb_build_object('field', 'address', 'from', was, 'to', 'any')))
                FROM (VALUES ('kim', 'Kim.One@example.com'), ('kim', 'kim.two@example.com'), ('gone', '')) AS of (name, was)"#;
        superuser(&database, rows.to_owned()).await;
        open(&url).await.unwrap();
        let had = "SELECT string_agg(name || ':' || coalesce(array_to_string(earlier_addresses, ','), '-'), ' '
            ORDER BY name) FROM memberships";
        let expected = "gone:- kim:kim.one@example.com,kim.two@example.com max:-";
        assert_eq!(database.value(had).await, expected);
        for (change, expected) in [
            ("address = 'MAX@example.com'", "-"),
            ("address = 'max.two@example.com'", "max@example.com"),
            ("earlier_addresses = '{}'", "max@example.com"),
            (
                "address = 'max@example.com'",
                "max@example.com,max.two@example.com",
            ),
            (
                "address = 'max.two@example.com'",
                "max@example.com,max.two@example.com",
            ),
            ("address = 'removed@invalid', name_removed_at = now()", "-"),
            ("address = 'max@example.com'", "-"),
        ] {
            let sql = format!(
                "SET search_path = hallkeep; UPDATE memberships SET {change} WHERE name = 'max'"
            );
            superuser(&database, sql).await;
            let has =
                "SELECT coalesce(array_to_string(earlier_addresses, ','), '-') FROM memberships
                WHERE name = 'max'";
            assert_eq!(database.value(has).await, expected, "{change}");
        }
        let walled = walled(&database).await;
        assert_eq!(forced(&database).await.len(), walled);
    }

    /// Refusal R74: who set up a login from before 0094, and who chose its client, is known as far as the log still says
    /// it, and not known otherwise. Nobody who came in by it is signed out by that.
    #[tokio::test]
    async fn who_set_up_a_login_from_before_is_known_from_the_log_or_not_at_all() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(94, &url).await;
        let rows = r#"SET search_path = hallkeep; SET session_replication_role = replica;
            INSERT INTO organizations (id, name, title) VALUES (md5('org')::uuid, 'org', 'Org');
            INSERT INTO people (id, name) SELECT md5(name)::uuid, name FROM unnest(ARRAY['ana', 'kim', 'max']) AS name;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT md5(name)::uuid, md5('org')::uuid, md5(name)::uuid, name, name || '@example.com'
                FROM unnest(ARRAY['ana', 'kim', 'max']) AS name;
            INSERT INTO roles (id, organization_id, key, title)
                VALUES (md5('role')::uuid, md5('org')::uuid, 'admin', 'Admin');
            INSERT INTO agents (id, organization_id, name, role_id)
                VALUES (md5('ops')::uuid, md5('org')::uuid, 'ops', md5('role')::uuid);
            INSERT INTO keys (id, organization_id, agent_id, hash, expires_at, made_by_membership)
                VALUES (md5('key')::uuid, md5('org')::uuid, md5('ops')::uuid, sha256('key'::bytea), now(), md5('kim')::uuid);
            INSERT INTO outside_logins (id, organization_id, kind, issuer, title, client_id)
                SELECT md5(name)::uuid, md5('org')::uuid, 'open_id', 'https://login.example.com', name, 'hallkeep'
                FROM unnest(ARRAY['by ana', 'asked', 'at once', 'machine', 'half', 'forgotten']) AS name;
            INSERT INTO outside_editions (edition, organization_id, login_id)
                SELECT gen_random_uuid(), organization_id, id FROM outside_logins;
            INSERT INTO audit_log (id, at, organization_id, kind, actor, actor_id, key_id, approval_id, details)
                SELECT gen_random_uuid(), now() - days * interval '1 day', md5('org')::uuid, kind, actor,
                    CASE WHEN who <> '' THEN md5(who)::uuid END, CASE actor WHEN 'agent' THEN md5('key')::uuid END,
                    CASE WHEN yes THEN md5('yes')::uuid END, jsonb_build_object('login',
                        jsonb_build_object('id', md5(name)::uuid)) || more::jsonb
                FROM (VALUES
                    ('by ana', 9, 'outside_login_added', 'person', 'ana', false, '{"set_up": {"client_id": "first"}}'),
                    ('by ana', 8, 'outside_login_changed', 'person', 'kim', false, '{"changes": [{"field": "client_id"}]}'),
                    ('by ana', 7, 'outside_login_changed', 'person', 'max', false, '{"changes": [{"field": "client_secret"}]}'),
                    ('asked', 9, 'outside_login_added', 'agent', 'ops', true, '{"set_up": {"client_id": "one"}}'),
                    ('asked', 9, 'approval_answered', 'person', 'max', true, '{}'),
                    ('at once', 9, 'outside_login_added', 'agent', 'ops', false, '{"set_up": {"client_id": "one"}}'),
                    ('machine', 9, 'outside_login_added', 'operator', '', false, '{"set_up": {"client_id": "one"}}'),
                    ('half', 9, 'outside_login_changed', 'person', 'ana', false, '{"changes": [{"field": "client_id"}]}')
                ) AS of (name, days, kind, actor, who, yes, more)"#;
        superuser(&database, rows.to_owned()).await;
        let editions = "SELECT string_agg(edition::text, ' ' ORDER BY login_id) FROM hallkeep.outside_editions";
        let before = database.value(editions).await;
        open(&url).await.unwrap();
        assert_eq!(database.value(editions).await, before);
        let who = "SELECT string_agg(concat_ws(' ', l.title || ':',
                extract(day FROM now() - set_up_at), s.name, sa.name, sw.name, '/',
                extract(day FROM now() - client_set_at), c.name, ca.name, cw.name), ', ' ORDER BY l.title)
            FROM hallkeep.outside_logins l
            LEFT JOIN hallkeep.memberships s ON s.id = set_up_by_membership
            LEFT JOIN hallkeep.agents sa ON sa.id = set_up_by_agent
            LEFT JOIN hallkeep.memberships sw ON sw.id = set_up_on_word_of
            LEFT JOIN hallkeep.memberships c ON c.id = client_set_by_membership
            LEFT JOIN hallkeep.agents ca ON ca.id = client_set_by_agent
            LEFT JOIN hallkeep.memberships cw ON cw.id = client_set_on_word_of";
        assert_eq!(
            database.value(who).await,
            "asked: 9 ops max / 9 ops max, at once: 9 ops kim / 9 ops kim, by ana: 9 ana / 8 kim, forgotten: /, \
            half: / 9 ana, machine: 9 / 9"
        );
        // From then on nobody says that it was somebody else.
        let another = "SET search_path = hallkeep; DO $$ BEGIN
                UPDATE outside_logins SET set_up_by_membership = md5('max')::uuid WHERE title = 'by ana';
                RAISE 'it was changed'; EXCEPTION WHEN restrict_violation THEN NULL; END $$;
            DO $$ BEGIN
                UPDATE outside_logins SET client_set_by_membership = md5('max')::uuid WHERE title = 'by ana';
                RAISE 'it was changed'; EXCEPTION WHEN restrict_violation THEN NULL; END $$";
        superuser(&database, another.to_owned()).await;
        assert_eq!(forced(&database).await.len(), walled(&database).await);
    }

    /// Refusal R40: a yes to turning an account off from before 0091 is one to no more than that, also where the app refused it or
    /// was away.
    #[tokio::test]
    async fn the_yeses_from_before_say_how_much_they_were_to() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(91, &url).await;
        let rows = r#"SET search_path = hallkeep; SET session_replication_role = replica;
            INSERT INTO app_accounts (organization_id, app_id, membership_id, known_as, waits, waits_since)
                SELECT md5('org')::uuid, md5('wiki')::uuid, md5(what || how)::uuid, ARRAY[what || '-' || how],
                    CASE what WHEN 'step' THEN close ELSE jsonb_build_object(what, close || '{ "why": "", "until": 1 }') END, now()
                FROM unnest(ARRAY['step', 'agreed', 'refused', 'given_up']) AS what,
                    unnest(ARRAY['deactivate', 'delete']) AS how,
                    jsonb_build_object('step', jsonb_build_object('close', jsonb_build_object('how', how))) AS close"#;
        superuser(&database, rows.to_owned()).await;
        open(&url).await.unwrap();
        let only_off = "SELECT string_agg(known_as[1], ' ' ORDER BY known_as) FROM app_accounts WHERE only_off";
        let expected = "agreed-deactivate given_up-deactivate refused-deactivate";
        assert_eq!(database.value(only_off).await, expected);
        let walled = walled(&database).await;
        assert_eq!(forced(&database).await.len(), walled);
    }

    /// The log from before is read after the start, in parts, and until then it is said since when all is known.
    /// Whoever signs in meanwhile loses nothing by it, nor does one of two copies that read at once.
    #[tokio::test]
    async fn the_log_from_before_is_read_after_the_start() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(22, &url).await;
        let rows = r#"SET search_path = hallkeep;
            INSERT INTO people (id, name) VALUES (md5('sam')::uuid, 'Sam');
            INSERT INTO organizations (id, name, title) VALUES (md5('org')::uuid, 'org', 'Org');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES (md5('here')::uuid, md5('org')::uuid, md5('sam')::uuid, 'Sam', 'sam@example.com');
            INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, details)
                SELECT gen_random_uuid(), md5('org')::uuid, now() - make_interval(days => days), 'app_opened', 'person',
                    md5('here')::uuid, jsonb_build_object('app', jsonb_build_object(
                        'id', md5(app)::uuid, 'name', app, 'title', app || ' ' || days))
                FROM (VALUES ('wiki', 9), ('wiki', 2), ('wiki', 5), ('crm', 7), ('old', 4000)) AS opened (app, days)
                UNION ALL SELECT gen_random_uuid(), md5('org')::uuid, now() - interval '3 days', 'group_added',
                    'system', NULL, '{}' FROM generate_series(1, 4)"#;
        superuser(&database, rows.to_owned()).await;
        let store = open(&url).await.unwrap();
        let known = "SELECT coalesce(string_agg(title, ', ' ORDER BY name), '-') FROM last_opened";
        assert_eq!(database.value(known).await, "-", "a start reads no log");
        let since = "SELECT coalesce((SELECT extract(day FROM now() - known_since)::text FROM log_to_read), '-')";
        assert_eq!(database.value(since).await, "0");
        let here = OrganizationId::from_uuid(
            database
                .value("SELECT id FROM organizations")
                .await
                .parse()
                .unwrap(),
        );
        let part = |up_to: i32| {
            store.in_organization(here, move |mut tx| async move {
                let more: bool = sqlx::query_scalar("SELECT read_log_further($1)")
                    .bind(up_to)
                    .fetch_one(tx.connection())
                    .await?;
                Ok((tx, more))
            })
        };
        assert!(part(2).await.unwrap());
        assert_eq!(database.value(known).await, "wiki 2");
        assert_eq!(database.value(since).await, "3");
        // They open it again before the rest is read.
        let again = r#"INSERT INTO audit_log (id, organization_id, kind, actor, actor_id, details)
            SELECT gen_random_uuid(), organization_id, kind, actor, actor_id, details || '{"app": {"name": "crm", "title": "crm now"}}'::jsonb
                || jsonb_build_object('app', details -> 'app' || '{"title": "crm now"}')
            FROM audit_log WHERE details #>> '{app,title}' = 'crm 7'"#;
        database.run(again).await;
        assert_eq!(database.value(known).await, "crm now, wiki 2");
        // Another copy is at it, and one that is stopped in the middle leaves it as it was.
        let mut other = database.superuser().await;
        other
            .execute("BEGIN; SELECT FROM log_to_read FOR UPDATE")
            .await
            .unwrap();
        assert!(!part(2).await.unwrap());
        other.execute("ROLLBACK").await.unwrap();
        assert_eq!(database.value(since).await, "3");
        store.read_logs_further().await.unwrap();
        assert_eq!(database.value(known).await, "crm now, wiki 2");
        assert_eq!(database.value(since).await, "-", "all of it is known");
        store.read_logs_further().await.unwrap();
    }

    /// Someone replaced an app's list of redirect addresses, and what its front check needs was in it.
    #[tokio::test]
    async fn an_app_whose_front_check_lost_its_address_has_it_back() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(17, &url).await;
        let [organization, issuer] = [(); 2].map(|()| uuid::Uuid::now_v7());
        let mut rows = format!(
            "SET search_path = hallkeep;
            INSERT INTO issuers (id, origin, passkey_domain)
                VALUES ('{issuer}', 'https://login.example.com', 'login.example.com');
            INSERT INTO organizations (id, name, title) VALUES ('{organization}', 'org', 'Org');"
        );
        let own = "https://a.example.com/callback";
        for (name, list) in [
            ("lost", own.to_owned()),
            (
                "kept",
                format!(
                    "https://kept.example.com/_hallkeep/back,{own},https://b.example.com/_hallkeep/back/2"
                ),
            ),
            (
                "moved",
                "https://old.example.com:8443/_hallkeep/back,http://localhost:3000/_hallkeep/back"
                    .to_owned(),
            ),
        ] {
            let app = uuid::Uuid::now_v7();
            rows += &format!(
                "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    VALUES ('{app}', '{organization}', '{issuer}', '{name}', '{name}');
                INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                    VALUES ('{organization}', '{app}', '{name}', '{{{list}}}');
                INSERT INTO front_checks (organization_id, app_id, host, proxy_key_hash)
                    VALUES ('{organization}', '{app}', '{name}.example.com', pg_catalog.sha256('{name}'::bytea));"
            );
        }
        superuser(&database, rows).await;
        let store = open(&url).await.unwrap();
        let allowed = async |name: &str| {
            let app = store.connected_app(name).await.unwrap().unwrap();
            app.redirect_addresses.join(" ")
        };
        assert_eq!(
            allowed("lost").await,
            format!("{own} https://lost.example.com/_hallkeep/back")
        );
        assert_eq!(
            allowed("kept").await,
            format!(
                "{own} https://b.example.com/_hallkeep/back/2 https://kept.example.com/_hallkeep/back"
            )
        );
        assert_eq!(
            allowed("moved").await,
            "https://moved.example.com/_hallkeep/back"
        );
        let forced = "SELECT relforcerowsecurity FROM pg_class WHERE relname = 'oidc_connections'";
        assert_eq!(database.value(forced).await, "true");
    }

    /// The sign-ins that there are tell it of the apps that were there before.
    #[tokio::test]
    async fn an_app_that_works_when_it_is_first_kept_is_known_to_have_worked() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(21, &url).await;
        let [organization, issuer] = [(); 2].map(|()| uuid::Uuid::now_v7());
        let mut rows = format!(
            "SET session_replication_role = replica; SET search_path = hallkeep;
            INSERT INTO issuers (id, origin, passkey_domain)
                VALUES ('{issuer}', 'https://login.example.com', 'login.example.com');
            INSERT INTO organizations (id, name, title) VALUES ('{organization}', 'org', 'Org');"
        );
        // Whether its sign-in is over, and its code, which goes some time after it was used.
        for (name, ended, code) in [
            ("came", "NULL", Some("now()")),
            ("came-long-ago", "NULL", None),
            ("never-came", "NULL", Some("NULL")),
            ("over", "now()", None),
        ] {
            let [app, sign_in, someone] = [(); 3].map(|()| uuid::Uuid::now_v7());
            rows += &format!(
                "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    VALUES ('{app}', '{organization}', '{issuer}', '{name}', '{name}');
                INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    issuer_id, auth_time, methods, ended_at)
                    VALUES ('{sign_in}', '{organization}', '{app}', '{someone}', '{someone}',
                        '{issuer}', now(), '{{passkey}}', {ended});"
            );
            if name == "came" {
                rows += &format!(
                    "INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                    VALUES ('{organization}', '{app}', '{name}', '{{https://a.example.com/}}');"
                );
            }
            if let Some(used) = code {
                rows += &format!(
                    "INSERT INTO auth_codes (hash, organization_id, person_id, app_id, app_session_id,
                        redirect_address, scopes, expires_at, used_at)
                    VALUES (pg_catalog.sha256('{name}'::bytea), '{organization}', '{someone}', '{app}',
                        '{sign_in}', 'https://a.example.com/', '{{openid}}', now(), {used});"
                );
            }
        }
        rows += "UPDATE apps SET created_at = '2027-01-01';
            INSERT INTO audit_log (id, organization_id, actor, kind, at, details)
            SELECT gen_random_uuid(), organization_id, 'person', kind, day::timestamptz,
                jsonb_build_object('app', jsonb_build_object('id', id))
            FROM apps, (VALUES ('app_changed', '2027-01-02'), ('proxy_key_made', '2027-01-03'),
                ('app_opened', '2027-01-04')) AS log (kind, day)
            WHERE name = 'came';";
        superuser(&database, rows).await;
        open(&url).await.unwrap();
        let worked = "SELECT string_agg(a.name, ' ' ORDER BY a.name)
            FROM apps_that_worked w JOIN apps a ON a.id = w.app_id";
        assert_eq!(database.value(worked).await, "came came-long-ago");
        // When it was set as it is, as far as the log has it.
        let set_at = "SELECT string_agg(DISTINCT concat_ws(' ', a.name = 'came', a.set_at::date,
                c.set_at::date), ', ')
            FROM apps a LEFT JOIN oidc_connections c ON c.app_id = a.id";
        assert_eq!(
            database.value(set_at).await,
            "f 2027-01-01, t 2027-01-03 2027-01-03"
        );
        let forced = "SELECT bool_and(relforcerowsecurity) FROM pg_class
            WHERE relname IN ('apps', 'app_sessions', 'auth_codes', 'apps_that_worked',
                'oidc_connections', 'front_checks', 'audit_log')";
        assert_eq!(database.value(forced).await, "true");
    }

    /// Whoever sets up may own the tables without being let past their walls.
    #[tokio::test]
    async fn a_log_from_before_can_be_asked_for_what_it_is_about() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(5, &url).await;
        let [organization, entry, app, agent] = [(); 4].map(|()| uuid::Uuid::now_v7());
        let rows = format!(
            r#"SET session_replication_role = replica; SET search_path = hallkeep;
            INSERT INTO organizations (id, name, title) VALUES ('{organization}', 'org', 'Org');
            INSERT INTO audit_log (id, organization_id, kind, actor, details) VALUES
                ('{entry}', '{organization}', 'app_added', 'system',
                    '{{"app": {{"id": "{app}", "name": "x"}}, "to": [{{"id": "{agent}"}}]}}'),
                (gen_random_uuid(), NULL, 'started', 'system', '{{"id": "{app}"}}')"#
        );
        superuser(&database, rows).await;
        assert!(open(&url).await.is_ok());
        let about = "SELECT string_agg(concat_ws(' ', organization_id, about, entry_id), ','
            ORDER BY about) FROM audit_log_about";
        let expected = [app, agent].map(|id| format!("{organization} {id} {entry}"));
        assert_eq!(database.value(about).await, expected.join(","));
        let forced = "SELECT relforcerowsecurity FROM pg_class WHERE relname = 'audit_log'";
        assert_eq!(database.value(forced).await, "true");
    }

    /// There was no admission that it could rest on, so whoever is signed in to an app signs in to it once
    /// more, and the app hears nothing it could misunderstand. All else goes on, also where the login that
    /// owns the tables is not let past their walls.
    #[tokio::test]
    async fn a_sign_in_to_an_app_from_before_admissions_is_over_and_the_next_is_not() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(9, &url).await;
        let ids = [(); 9].map(|()| uuid::Uuid::now_v7());
        let [
            organization,
            person,
            member,
            app,
            issuer,
            session,
            sign_in,
            later,
            job,
        ] = ids;
        let signs_in = |id| {
            format!(
                "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    session_id, issuer_id, auth_time, methods)
                VALUES ('{id}', '{organization}', '{app}', '{member}', '{person}', '{session}',
                    '{issuer}', now(), '{{passkey}}')"
            )
        };
        let rows = format!(
            "SET session_replication_role = replica; SET search_path = hallkeep;
            INSERT INTO issuers (id, origin, passkey_domain)
                VALUES ('{issuer}', 'https://id.example.com', 'id.example.com');
            INSERT INTO organizations (id, name, title) VALUES ('{organization}', 'org', 'Org');
            INSERT INTO people (id, name) VALUES ('{person}', 'Robin Vega');
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES ('{member}', '{organization}', '{person}', 'Robin Vega', 'robin@example.com');
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                VALUES ('{app}', '{organization}', '{issuer}', 'wiki', 'Wiki');
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{organization}', '{app}', '{organization}');
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{organization}', '{app}', '{member}');
            INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                VALUES ('{session}', '{person}', pg_catalog.sha256('x'), now() + interval '1 day');
            INSERT INTO jobs (id, organization_id, kind, key)
                VALUES ('{job}', '{organization}', 'send_mail', 'x');
            {}",
            signs_in(sign_in)
        );
        superuser(&database, rows).await;
        assert!(open(&url).await.is_ok());
        let is_over = async |id| {
            let sql = format!("SELECT sign_in_is_over(s) FROM app_sessions s WHERE id = '{id}'");
            database.value(sql).await
        };
        assert_eq!(is_over(sign_in).await, "true");
        database.run(signs_in(later)).await;
        assert_eq!(is_over(later).await, "false");
        let waits = "SELECT concat_ws(' ', count(*), min(line), min(share)) FROM jobs";
        let line = format!("send_mail {organization}");
        assert_eq!(database.value(waits).await, format!("1 {line} {line}"));
    }

    /// Refusal R19. What an agent made before it was written down whom its key goes back to is ended, and
    /// whoever left finds none of theirs when they come back, also where they left before that.
    #[tokio::test]
    async fn keys_from_before_do_no_more_than_new_ones() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let url = database.url_as(&login);
        migrate_before(10, &url).await;
        let rows = "SET search_path = hallkeep;
            INSERT INTO organizations (id, name, title)
                VALUES ('00000000-0000-0000-0000-00000000000a', 'a', 'A');
            INSERT INTO roles (id, organization_id, key, title)
                VALUES ('00000000-0000-0000-0000-0000000000e1',
                    '00000000-0000-0000-0000-00000000000a', 'admin', 'Admin');
            SET session_replication_role = replica;
            INSERT INTO people (id, name) VALUES ('00000000-0000-0000-0000-0000000000b1', 'Left');
            INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
                VALUES ('00000000-0000-0000-0000-0000000000c1',
                    '00000000-0000-0000-0000-00000000000a',
                    '00000000-0000-0000-0000-0000000000b1', 'Left', 'left@example.com', now());
            INSERT INTO agents (id, organization_id, name, role_id)
                VALUES ('00000000-0000-0000-0000-0000000000d1',
                    '00000000-0000-0000-0000-00000000000a', 'chief',
                    '00000000-0000-0000-0000-0000000000e1');
            INSERT INTO keys (id, organization_id, agent_id, hash, expires_at, created_at,
                    made_by_membership, made_by_agent)
                SELECT gen_random_uuid(), '00000000-0000-0000-0000-00000000000a',
                    '00000000-0000-0000-0000-0000000000d1', decode(repeat(hash, 32), 'hex'),
                    now() + interval '9 days', now() - interval '1 hour', member::uuid, agent::uuid
                FROM (VALUES ('01', NULL, NULL),
                    ('02', NULL, '00000000-0000-0000-0000-0000000000d1'),
                    ('03', '00000000-0000-0000-0000-0000000000c1', NULL)) k (hash, member, agent)";
        superuser(&database, rows.to_owned()).await;
        let store = open(&url).await.unwrap();
        let judged = async |hash: u8| {
            let now = time::OffsetDateTime::now_utc();
            let judged = hallkeep_core::decide_key(&store, [hash; 32], now).await;
            let judged = judged.unwrap().map(|by| by.role());
            judged.map_err(|refused| refused.code())
        };
        let admin = Ok(hallkeep_core::Role::Admin);
        assert_eq!(judged(1).await, admin, "made at the machine");
        assert_eq!(judged(2).await, Err("key_ended"));
        assert_eq!(judged(3).await, Err("key_maker_gone"));
        let back = "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL;
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT organization_id, id, '00000000-0000-0000-0000-0000000000e1' FROM memberships";
        database.run(back).await;
        assert_eq!(judged(3).await, Err("key_maker_gone"), "and came back");
        assert_eq!(forced(&database).await.len(), walled(&database).await);
    }

    /// The tables whose walls hold for whoever owns them too.
    async fn forced(database: &TestDatabase) -> BTreeSet<String> {
        let names = "SELECT relname::text FROM pg_class
            WHERE relnamespace = 'hallkeep'::regnamespace AND relforcerowsecurity";
        let names = sqlx::query_scalar(names).fetch_all(database.pool()).await;
        names.unwrap().into_iter().collect()
    }

    async fn walled(database: &TestDatabase) -> usize {
        let count = "SELECT count(*) FROM pg_class
            WHERE relnamespace = 'hallkeep'::regnamespace AND relrowsecurity";
        database.value(count).await.parse().unwrap()
    }

    /// The statements of a migration, without its comments. Those inside of a `DO` are taken for its
    /// own, and those of a function are not, since they run later and for someone.
    fn statements(sql: &str) -> Vec<String> {
        let mut statements = vec![String::new()];
        let (mut quoted, mut body, mut atomic) = (false, false, false);
        let lines = sql
            .lines()
            .map(|line| line.split("--").next().unwrap_or_default());
        for word in lines.flat_map(|line| line.split_inclusive(char::is_whitespace).chain([" "])) {
            for part in word.split_inclusive(';') {
                let current = statements.last_mut().unwrap();
                current.push_str(part);
                quoted ^= part.matches('\'').count() % 2 == 1;
                body ^= part.matches("$$").count() % 2 == 1;
                let function = current.trim_start().starts_with("CREATE") && {
                    atomic |= part.trim() == "ATOMIC";
                    atomic &= part.trim() != "END;";
                    body || atomic
                };
                if part.ends_with(';') && !quoted && !function {
                    statements.push(String::new());
                }
            }
        }
        statements
    }

    /// The statements that change rows and name a table whose walls hold for whoever owns it, which would
    /// find no row there and say nothing. `forced` are those tables from before.
    fn finds_no_rows(mut forced: BTreeSet<String>, sql: &str) -> Vec<String> {
        let mut found = Vec::new();
        for statement in statements(sql) {
            let words: Vec<_> = statement
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .filter(|word| !word.is_empty() && *word != "hallkeep")
                .collect();
            if let ["ALTER", "TABLE", table, rest @ ..] = &words[..] {
                match rest {
                    ["NO", "FORCE", ..] => forced.remove(*table),
                    ["FORCE", ..] => forced.insert((*table).to_owned()),
                    _ => false,
                };
            }
            // In what a wall or a trigger is for, or a key does, it follows one of these.
            let said_of = ["FOR", "ON", "BEFORE", "AFTER", "OR"];
            let changes = ["UPDATE", "DELETE", "INSERT", "MERGE"];
            let changes = (0..words.len()).any(|at| {
                let after = at.checked_sub(1).map(|before| words[before]);
                changes.contains(&words[at]) && !after.is_some_and(|word| said_of.contains(&word))
            });
            let about_rows = !matches!(
                words.first(),
                Some(&("CREATE" | "ALTER" | "GRANT" | "REVOKE"))
            );
            if changes && about_rows && words.iter().any(|word| forced.contains(*word)) {
                found.push(statement.trim().to_owned());
            }
        }
        found
    }

    /// Whoever sets up an installation owns the tables and is mostly no superuser. A migration that
    /// fills or changes what is there has to put `NO FORCE` around that, or it does nothing and nobody
    /// hears of it.
    #[tokio::test]
    async fn no_migration_changes_rows_that_it_cannot_see() {
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let options = options(&database.url_as(&login)).unwrap();
        let mut connection = connect(&options, PATIENCE).await.unwrap();
        let schema = "CREATE SCHEMA hallkeep; SET search_path = hallkeep, pg_temp";
        connection.execute(schema).await.unwrap();
        let mut looked_at = 0;
        for up_to in migrations().iter() {
            let before = forced(&database).await;
            let hidden = finds_no_rows(before, up_to.sql.as_str());
            assert!(
                hidden.is_empty(),
                "migration {} needs NO FORCE ROW LEVEL SECURITY around this, as 0007 has it: {hidden:?}",
                up_to.version
            );
            let mut some = migrations();
            let taken = some.iter().filter(|one| one.version <= up_to.version);
            some.migrations = taken.cloned().collect();
            some.run(&mut connection).await.unwrap();
            looked_at += 1;
        }
        assert!(looked_at > 7, "{looked_at}");
        assert_eq!(forced(&database).await.len(), walled(&database).await);
    }

    #[test]
    fn a_change_of_rows_behind_the_walls_is_found_in_a_migration() {
        let found = |sql: &str| finds_no_rows(["keys".to_owned()].into(), sql).len();
        for hidden in [
            "UPDATE keys SET ended_at = now();",
            "ALTER TABLE keys ADD x int; UPDATE hallkeep.keys k SET x = 1",
            "DELETE FROM keys;",
            "INSERT INTO other SELECT id FROM keys;",
            "WITH old AS (SELECT id FROM keys) DELETE FROM other USING old;",
            "DO $$ BEGIN PERFORM 1; UPDATE keys SET x = 1; END $$;",
            "DO $$ BEGIN EXECUTE 'UPDATE keys SET x = 1'; END $$;",
            "ALTER TABLE keys NO FORCE ROW LEVEL SECURITY; ALTER TABLE keys FORCE ROW LEVEL SECURITY;
                UPDATE keys SET x = 1;",
            "CREATE FUNCTION f() RETURNS void LANGUAGE sql BEGIN ATOMIC SELECT 1; END; DELETE FROM keys;",
            "CREATE FUNCTION f() RETURNS void AS $$ BEGIN RETURN; END $$; DELETE FROM keys;",
            "ALTER TABLE late FORCE ROW LEVEL SECURITY; UPDATE late SET x = 'a;b';",
        ] {
            assert_eq!(found(hidden), 1, "{hidden}");
        }
        for fine in [
            "ALTER TABLE keys NO FORCE ROW LEVEL SECURITY; UPDATE keys SET x = 1;
                ALTER TABLE keys FORCE ROW LEVEL SECURITY;",
            "UPDATE other SET x = 1; -- UPDATE keys",
            "CREATE TRIGGER t BEFORE UPDATE ON keys FOR EACH ROW EXECUTE FUNCTION f();",
            "CREATE FUNCTION f() RETURNS void AS $$ BEGIN DELETE FROM keys; RETURN; END $$;",
            "CREATE FUNCTION f() RETURNS void LANGUAGE sql BEGIN ATOMIC SELECT 1; DELETE FROM keys; END;",
            "DO $$ BEGIN EXECUTE format('CREATE POLICY p ON keys FOR UPDATE USING (true)'); END $$;",
            "CREATE POLICY p ON keys FOR DELETE USING (true); GRANT UPDATE ON keys TO someone;",
        ] {
            assert_eq!(found(fine), 0, "{fine}");
        }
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
        let nowhere = options("postgres://x:hunter2@127.0.0.1:1/x").unwrap();
        let error = Store::open_with(nowhere, Duration::from_millis(500), 2)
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

    /// Postgres answers a wrong password so, where the one for the tests asks for none.
    #[tokio::test]
    async fn a_login_that_is_refused_is_told_from_a_database_that_is_away() {
        for (state, code) in [
            ("28P01", "database_login_refused"),
            ("28000", "database_login_refused"),
            ("3D000", "database_connection_failed"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let refuse = async {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut said = [0; 1024];
                // It asks for TLS first, and then to be let in.
                assert_eq!(stream.read(&mut said).await.unwrap(), 8);
                stream.write_all(b"N").await.unwrap();
                assert!(stream.read(&mut said).await.unwrap() > 8);
                let fields = format!("SFATAL\0VFATAL\0C{state}\0Mthis is why\0\0");
                let length = u32::try_from(fields.len() + 4).unwrap().to_be_bytes();
                let answer = [b"E", length.as_slice(), fields.as_bytes()].concat();
                stream.write_all(&answer).await.unwrap();
            };
            let url = format!("postgres://robin:hunter2@127.0.0.1:{port}/x");
            let (error, ()) = tokio::join!(Store::open(&url), refuse);
            let error = error.err().unwrap();
            assert_eq!(error.code(), code);
            assert!(error.to_string().contains("this is why"), "{error}");
            assert!(!format!("{error} {error:?}").contains("hunter2"));
        }
    }

    /// To compile a statement takes most of a second, and an old count is enough to set it off. PgBouncer
    /// gives each transaction another connection, so each says it for itself.
    #[tokio::test]
    async fn no_transaction_compiles_its_statements() {
        let database = TestDatabase::create().await;
        // Until 18 it does so unless it is told not to, and since 19 only when it is told to.
        let compiles = "DO $$ BEGIN
            EXECUTE format('ALTER DATABASE %I SET jit = on', current_database()); END $$";
        database.run(compiles).await;
        let store = open(&database.url()).await.unwrap();
        let ask = "SHOW jit";
        let outside = sqlx::query_scalar::<_, String>(ask).fetch_one(&store.pool);
        assert_eq!(outside.await.unwrap(), "on");
        let mut tx = store.begin(Settings::default()).await.unwrap();
        let inside = sqlx::query_scalar::<_, String>(ask).fetch_one(tx.connection());
        assert_eq!(inside.await.unwrap(), "off");
    }

    #[tokio::test]
    async fn a_free_connection_is_waited_for() {
        let login = TestLogin::create("CONNECTION LIMIT 1").await;
        let database = TestDatabase::create_for(&login).await;
        let options = options(&database.url_as(&login)).unwrap();
        let only = options.connect().await.unwrap();
        let mut patience = Duration::from_millis(300);
        let error = loop {
            let error = connect(&options, patience).await.unwrap_err();
            // On a busy machine the database may not have answered at all in so short a time.
            let silent = error.to_string().contains("it does not answer");
            if !silent || patience > PATIENCE {
                break error;
            }
            patience *= 2;
        };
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
        let lost = setup_error(sqlx::Error::PoolTimedOut);
        assert_eq!(lost, SetupError::Interrupted);
        let fault = setup_error(sqlx::Error::RowNotFound);
        assert_eq!(fault.code(), "database_migration_failed");
    }
}
