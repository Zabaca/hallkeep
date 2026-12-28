//! What authentik shows in no answer: the hashes of passwords, and the keys of the apps that show digits.
//! They come out of its database, by a login that is made for it (docs/moving) and can read nothing else.
//!
//! **A hash is only read here.** It is in memory that is wiped, in no error, log or `Debug`, and cannot be
//! copied or written as JSON. What the driver itself held of it, its rows and the texts of errors, is given
//! back and not wiped.
//!
//! **Nobody gets somebody else's.** Whom a row belongs to is a mere number, which another authentik has
//! too. So nothing is read of anybody whose random id is not the one that authentik names for that number.
//!
//! **An older copy of the same authentik has the same ids.** Most of what changed since is told by the
//! moment of the password, but not that somebody's password or app was taken away. So it has to be the
//! database that authentik runs on.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgRow, PgSslMode};
use sqlx::{ConnectOptions, Connection, PgConnection, Postgres, Row, Transaction};
use time::OffsetDateTime;
use url::{Host, Url};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::left::seen;
use crate::moving::{Moving, TheirPerson};
use crate::secret::Secret;

/// For all of it. Rows that somebody holds are given up on sooner.
const PATIENCE: Duration = Duration::from_secs(120);
/// Our login lets in one at a time, and Postgres still counts the one before for a moment after it has gone.
const TRIES: usize = 50;
const BETWEEN_TRIES: Duration = Duration::from_millis(100);
/// More rows than there are people that the API is asked for.
const MOST: i64 = 200_000;
/// How many tables a refusal names.
const NAMED: usize = 5;

/// By an operator, for one, that authentik finds there and that runs with authentik's rights.
const AND_SO: &str = ", and by them do whatever authentik can";

const PEOPLE: &str = "authentik_core_user";
const PEOPLE_COLUMNS: &[(&str, &str)] = &[("id", "integer"), ("uuid", "uuid")];

const DIGITS: &str = "authentik_stages_authenticator_totp_totpdevice";
const DIGITS_COLUMNS: &[(&str, &str)] = &[
    ("id", "integer"),
    ("user_id", "integer"),
    ("key", "character varying(80)"),
    ("step", "smallint"),
    ("t0", "bigint"),
    ("digits", "smallint"),
    ("confirmed", "boolean"),
];

/// Where a release keeps passwords.
struct Layout {
    table: &'static str,
    /// Beside those of `PEOPLE`.
    columns: &'static [(&'static str, &'static str)],
    /// Of these people, each with the moment that authentik names. A hash that does not count stays there.
    passwords: &'static str,
}

const SINCE_2026_11: Layout = Layout {
    table: "authentik_stages_password_passworddevice",
    columns: &[
        ("user_id", "integer"),
        ("password", "character varying(128)"),
        ("password_change_date", "timestamp with time zone"),
        ("locked_at", "timestamp with time zone"),
    ],
    passwords: "SELECT user_id::bigint AS person, password_change_date AS set_at, \
        coalesce(password_change_date = known.set_at, false) AS as_known, \
        locked_at IS NOT NULL AS locked, \
        CASE WHEN password_change_date = known.set_at AND locked_at IS NULL THEN password END AS password \
        FROM authentik_stages_password_passworddevice \
        JOIN unnest($1::bigint[], $2::timestamptz[]) AS known (person, set_at) ON user_id = person \
        LIMIT $3",
};

const IN_2026_8: Layout = Layout {
    table: PEOPLE,
    columns: &[
        ("password", "character varying(128)"),
        ("password_change_date", "timestamp with time zone"),
    ],
    passwords: "SELECT id::bigint AS person, password_change_date AS set_at, \
        coalesce(password_change_date = known.set_at, false) AS as_known, false AS locked, \
        CASE WHEN password_change_date = known.set_at THEN password END AS password \
        FROM authentik_core_user \
        JOIN unnest($1::bigint[], $2::timestamptz[]) AS known (person, set_at) ON id = person \
        LIMIT $3",
};

impl Layout {
    fn of(version: &str) -> Option<&'static Self> {
        let mut parts = version.split('.');
        match (parts.next(), parts.next()) {
            (Some("2026"), Some("11")) => Some(&SINCE_2026_11),
            (Some("2026"), Some("8")) => Some(&IN_2026_8),
            _ => None,
        }
    }

    /// Every column that is read, with its table and its type.
    fn all(&self) -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
        let of = |table, columns: &'static [(&'static str, &'static str)]| {
            columns
                .iter()
                .map(move |(name, kind)| (table, *name, *kind))
        };
        of(PEOPLE, PEOPLE_COLUMNS)
            .chain(of(self.table, self.columns))
            .chain(of(DIGITS, DIGITS_COLUMNS))
    }
}

/// A hash as authentik keeps it.
pub struct Hash(pub(crate) Zeroizing<String>);

impl Hash {
    /// The hash itself, for whoever keeps it.
    pub fn show(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str("Hash(not shown)")
    }
}

/// How a hash was made, which is all that is ever said of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Form {
    /// authentik's own, with how often it goes round.
    Pbkdf2Sha256 {
        rounds: u32,
    },
    Pbkdf2Sha1,
    Argon2,
    BcryptSha256,
    Scrypt,
    Unknown,
}

impl Form {
    /// None when nobody can sign in with it: there is none, or it was made unusable.
    pub(crate) fn of(hash: &str) -> Option<Self> {
        if hash.is_empty() || hash.starts_with('!') {
            return None;
        }
        let mut parts = hash.split('$');
        Some(match parts.next() {
            Some("pbkdf2_sha256") => match parts.next().map(str::parse) {
                Some(Ok(rounds)) => Self::Pbkdf2Sha256 { rounds },
                _ => Self::Unknown,
            },
            Some("pbkdf2_sha1") => Self::Pbkdf2Sha1,
            Some("argon2") => Self::Argon2,
            Some("bcrypt_sha256") => Self::BcryptSha256,
            Some("scrypt") => Self::Scrypt,
            _ => Self::Unknown,
        })
    }
}

#[derive(Debug)]
pub struct Password {
    pub hash: Hash,
    pub form: Form,
    pub set_at: OffsetDateTime,
}

/// The key of an app that shows digits, 20 bytes.
pub struct DigitsKey(Zeroizing<Vec<u8>>);

impl DigitsKey {
    const LENGTH: usize = 20;

    pub(crate) fn read(hex: &str) -> Option<Self> {
        if hex.len() != 2 * Self::LENGTH || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        // As long as it gets from the beginning, so that no part of it is left behind in memory.
        let mut key = Zeroizing::new(Vec::with_capacity(Self::LENGTH));
        for at in (0..hex.len()).step_by(2) {
            key.push(u8::from_str_radix(hex.get(at..at + 2)?, 16).ok()?);
        }
        Some(Self(key))
    }

    /// The key itself, for whoever seals it.
    pub fn show(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for DigitsKey {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str("DigitsKey(not shown)")
    }
}

/// An app that shows somebody digits.
#[derive(Debug)]
pub enum Digits {
    /// It shows the six that Hallkeep asks for. `app` is the number that authentik gave it when it was set up, which
    /// is of no other and tells nothing of the key.
    Come { app: i32, key: DigitsKey },
    /// It shows eight, or in another rhythm, or has a key of another length.
    Differ,
}

/// What people prove themselves with there. Only of those who come.
#[derive(Debug, Default)]
pub struct Proofs {
    /// Whoever is in none of this, `locked` and `changed` has none.
    pub passwords: BTreeMap<TheirPerson, Password>,
    /// Each that somebody finished setting up.
    pub digits: BTreeMap<TheirPerson, Vec<Digits>>,
    /// authentik and this database do not say the same of them, so nothing of theirs is here: their password
    /// is from another moment, they are gone, or their number is somebody else's.
    pub changed: BTreeSet<TheirPerson>,
    /// authentik takes their password no more, after too many wrong ones or by an admin's word. Its hash is
    /// not sent by the database, nor are the keys of their digits.
    pub locked: BTreeSet<TheirPerson>,
    /// What everybody may do in this database beside reading, which nobody can take from this login alone.
    /// Whoever has its password can become an admin of authentik by it, so it has to be told, and the login
    /// has to go as soon as this is over.
    pub everybody_may: Vec<String>,
    /// The login does not end by itself, as one of docs/moving does.
    pub has_no_end: bool,
}

/// Why nothing was read. None of them has in it what the database sent, since its own errors can quote a
/// value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotOpened {
    #[error("This is not the address of a Postgres database with a login.")]
    NoAddress,
    #[error("The password stands in the address, where the history of the shell keeps it.")]
    PasswordInAddress,
    #[error("No database answers there, or it broke off.")]
    Unreachable,
    #[error("The certificate that PGSSLROOTCERT names cannot be read.")]
    CertificateUnreadable,
    #[error("PGSSLCERT and PGSSLKEY only work together, and one of them is not set.")]
    HalfACertificate,
    #[error("{0} is set here, and it leads to another address than the one that was given.")]
    LedElsewhere(&'static str),
    #[error(
        "The way to this database is not safe: it offers no TLS, or a certificate that this machine does not trust."
    )]
    NotSafe,
    #[error("The database does not take this login.")]
    LoginRefused,
    #[error("Somebody else is using the login {0}.")]
    InUse(String),
    #[error("There is no database with this name.")]
    NoDatabase,
    #[error("This login can do more than read what is needed: {}.", .0.join(", "))]
    CanDoMore(Vec<String>),
    #[error("This login may not read {table}.{column}.")]
    MayNotRead {
        table: &'static str,
        column: &'static str,
    },
    #[error("Hallkeep does not know where authentik {0} keeps passwords.")]
    Version(String),
    #[error("{table} is not as Hallkeep knows it, at {column}.")]
    OtherLayout {
        table: &'static str,
        column: &'static str,
    },
    #[error("There are {0} of {1} in this database, and not one.")]
    NotOne(usize, &'static str),
    #[error(
        "Nobody who comes from this authentik is in this database, so it is the database of another one."
    )]
    OfAnother,
    #[error("There is more in it than Hallkeep reads.")]
    TooMuch,
    #[error("It took too long.")]
    TooLong,
    /// With the five letters and digits by which Postgres names each error.
    #[error("The database failed ({0}).")]
    Fails(String),
}

impl NotOpened {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoAddress => "authentik_database_address_wrong",
            Self::PasswordInAddress => "authentik_database_password_in_address",
            Self::Unreachable => "authentik_database_unreachable",
            Self::LedElsewhere(_) => "authentik_database_led_elsewhere",
            Self::CertificateUnreadable => "authentik_database_certificate_unreadable",
            Self::HalfACertificate => "authentik_database_half_a_certificate",
            Self::NotSafe => "authentik_database_not_safe",
            Self::LoginRefused => "authentik_database_login_refused",
            Self::InUse(_) => "authentik_database_login_in_use",
            Self::NoDatabase => "authentik_database_not_found",
            Self::CanDoMore(_) => "authentik_database_login_can_do_more",
            Self::MayNotRead { .. } => "authentik_database_login_cannot_read",
            Self::Version(_) => "authentik_database_version",
            Self::OtherLayout { .. } => "authentik_database_other_layout",
            Self::NotOne(..) => "authentik_database_not_one",
            Self::OfAnother => "authentik_database_of_another",
            Self::TooMuch => "authentik_database_too_much",
            Self::TooLong => "authentik_database_too_slow",
            Self::Fails(_) => "authentik_database_fails",
        }
    }

    pub fn fix(&self) -> &'static str {
        match self {
            Self::NoAddress => {
                "Give one such as postgres://hallkeep_import@db.example.com:5432/authentik, with nothing after the name of the database."
            }
            Self::PasswordInAddress => {
                "Give the address without it, and the password in the variable. Give the login another password, since this one is known now."
            }
            Self::Unreachable => {
                "See whether it can be reached from this machine. A database that is closed to the outside can be brought here with ssh -L."
            }
            Self::LedElsewhere(_) => {
                "Take it out of the environment, and give the address of the database itself."
            }
            Self::CertificateUnreadable => {
                "Give the path of a file that this login can read, with a certificate in it (PEM)."
            }
            Self::HalfACertificate => {
                "Set both, or neither if the database asks for a password alone."
            }
            Self::NotSafe => {
                "Name your own authority's certificate in PGSSLROOTCERT, or bring the database to this machine with ssh -L."
            }
            Self::InUse(_) => {
                "It lets in one at a time, so wait until they are done. If nobody should be using it, give it another password. If nobody is, the database has no room for anybody more: try again later."
            }
            Self::LoginRefused => {
                "Look at its name and its password, and whether it has ended. docs/moving has the statements that make one."
            }
            Self::NoDatabase => "authentik has the name in AUTHENTIK_POSTGRESQL__NAME.",
            Self::CanDoMore(_) => {
                "Make one of its own with the statements in docs/moving. Never give authentik's own login. What everybody may (PUBLIC) can be taken back only from all logins, so see first that authentik does not live by it."
            }
            Self::MayNotRead { .. } => {
                "Give it that right, with the statements in docs/moving for your release."
            }
            Self::Version(_) | Self::OtherLayout { .. } => "Ask for a newer Hallkeep.",
            Self::NotOne(..) => {
                "Hallkeep reads an installation with one organization, in one schema."
            }
            Self::OfAnother => {
                "Give the database that this authentik runs on, and not that of a trial."
            }
            Self::TooMuch => "Tell us how many people there are.",
            Self::TooLong => "Try again when less is going on there.",
            Self::Fails(_) => "Its own log says why.",
        }
    }
}

impl From<sqlx::Error> for NotOpened {
    /// What the error says itself is left out, all of it.
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::Database(error) => match error.code().as_deref() {
                Some("28P01" | "28000") => Self::LoginRefused,
                Some("3D000") => Self::NoDatabase,
                Some("55P03" | "57014") => Self::TooLong,
                Some(code)
                    if code.len() == 5 && code.bytes().all(|b| b.is_ascii_alphanumeric()) =>
                {
                    Self::Fails(code.to_owned())
                }
                _ => Self::Fails("no code".to_owned()),
            },
            sqlx::Error::Tls(_) => Self::NotSafe,
            // What the certificate of the other side lacks arrives as this.
            sqlx::Error::Io(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                Self::NotSafe
            }
            sqlx::Error::Io(_) | sqlx::Error::Protocol(_) => Self::Unreachable,
            _ => Self::Fails("unreadable".to_owned()),
        }
    }
}

/// The database of an authentik, and the login to read it with.
#[derive(Debug)]
pub struct Database {
    host: String,
    port: u16,
    name: String,
    login: String,
    password: Secret,
    is_here: bool,
}

impl Database {
    /// Over TLS with a certificate that is checked, unless the database is on this machine.
    pub fn at(address: &str, password: Secret) -> Result<Self, NotOpened> {
        Self::found(address, password).map_err(|why| match why {
            NotOpened::NoAddress if holds_a_password(address) => NotOpened::PasswordInAddress,
            why => why,
        })
    }

    fn found(address: &str, password: Secret) -> Result<Self, NotOpened> {
        let at = Url::parse(address.trim()).map_err(|_| NotOpened::NoAddress)?;
        if at.password().is_some() {
            return Err(NotOpened::PasswordInAddress);
        }
        let name = at.path().trim_start_matches('/');
        // Something after it could say how safe the way is, and it would be passed over.
        let plain = at.query().is_none() && at.fragment().is_none();
        let word = |word: &str| !word.is_empty() && !word.contains(['%', '/']);
        if !matches!(at.scheme(), "postgres" | "postgresql")
            || !plain
            || !word(name)
            || !word(at.username())
        {
            return Err(NotOpened::NoAddress);
        }
        let host = match at.host() {
            Some(Host::Ipv6(ip)) => ip.to_string(),
            Some(host) => host.to_string(),
            None => String::new(),
        };
        // A path would be a socket, and the address is of no use to say so.
        if host.is_empty() || host.contains(['%', '/']) {
            return Err(NotOpened::NoAddress);
        }
        let is_here = host.eq_ignore_ascii_case("localhost")
            || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
        Ok(Self {
            host,
            port: at.port().unwrap_or(5432),
            name: name.to_owned(),
            login: at.username().to_owned(),
            password,
            is_here,
        })
    }

    /// The hashes and the keys of those who come from that authentik.
    pub async fn read(&self, moving: &Moving) -> Result<Proofs, NotOpened> {
        let layout =
            Layout::of(&moving.version).ok_or_else(|| NotOpened::Version(seen(&moving.version)))?;
        let read = tokio::time::timeout(PATIENCE, self.read_with(layout, moving));
        read.await.map_err(|_| NotOpened::TooLong)?
    }

    async fn open(&self) -> Result<PgConnection, NotOpened> {
        // The driver goes there whatever the host is, also with what is meant for this machine alone. All
        // else that it takes from the environment is set below, or leads nowhere else.
        if std::env::var_os("PGHOSTADDR").is_some_and(|there| !there.is_empty()) {
            return Err(NotOpened::LedElsewhere("PGHOSTADDR"));
        }
        is_certified(|name| std::env::var(name).ok(), self.is_here)?;
        let options = PgConnectOptions::new_without_pgpass()
            .host(&self.host)
            .port(self.port)
            .database(&self.name)
            .username(&self.login)
            .password(self.password.show())
            .application_name("hallkeep import")
            .ssl_mode(if self.is_here {
                PgSslMode::Prefer
            } else {
                PgSslMode::VerifyFull
            })
            .disable_statement_logging();
        connect(&options).await.map_err(|error| {
            if is_full(&error) {
                NotOpened::InUse(seen(&self.login))
            } else {
                error.into()
            }
        })
    }

    async fn read_with(&self, layout: &Layout, moving: &Moving) -> Result<Proofs, NotOpened> {
        let mut connection = self.open().await?;
        let read = async {
            let mut within = begin(&mut connection).await?;
            let (everybody_may, has_no_end) =
                can_do_no_more(&mut within, layout, &self.login).await?;
            let schema = is_as_known(&mut within, layout).await?;
            sqlx::query("SELECT set_config('search_path', quote_ident($1), true)")
                .bind(schema)
                .execute(&mut *within)
                .await?;
            let proofs = proofs(&mut within, layout, moving).await?;
            Ok(Proofs {
                everybody_may,
                has_no_end,
                ..proofs
            })
        };
        let read = read.await;
        // It has what it came for. How it ends says nothing about that.
        let _ = connection.close().await;
        read
    }
}

/// Whether an address that cannot be read had a password in it. One with a `/`, a `?` or a `#` makes it end there.
fn holds_a_password(address: &str) -> bool {
    let login = address.split_once("//").map(|(_, rest)| rest);
    let login = login.and_then(|rest| rest.rsplit_once('@'));
    login.is_some_and(|(login, _)| login.contains(':'))
}

/// What the driver takes from the environment to show itself and to know the other side. When it is wrong, the
/// driver says so in words that are of something else.
fn is_certified(set: impl Fn(&str) -> Option<String>, is_here: bool) -> Result<(), NotOpened> {
    const BEGINS: &str = "-----BEGIN CERTIFICATE-----";
    if set("PGSSLCERT").is_some() != set("PGSSLKEY").is_some() {
        return Err(NotOpened::HalfACertificate);
    }
    // On this machine nobody is asked for one. It can stand in the variable itself, too.
    let named = set("PGSSLROOTCERT").filter(|named| !is_here && !named.contains(BEGINS));
    if let Some(named) = named {
        let there = std::fs::read_to_string(named).ok();
        there
            .filter(|there| there.contains(BEGINS))
            .ok_or(NotOpened::CertificateUnreadable)?;
    }
    Ok(())
}

/// too_many_connections, whether of this login or of all.
fn is_full(error: &sqlx::Error) -> bool {
    let error = error.as_database_error();
    error.and_then(|error| error.code()).as_deref() == Some("53300")
}

/// Waits its turn, for some seconds at most.
async fn connect(options: &PgConnectOptions) -> Result<PgConnection, sqlx::Error> {
    for _ in 1..TRIES {
        match options.connect().await {
            Err(error) if is_full(&error) => tokio::time::sleep(BETWEEN_TRIES).await,
            done => return done,
        }
    }
    options.connect().await
}

/// All tables as they are at one moment, and nothing can be written, whatever goes wrong here.
async fn begin(connection: &mut PgConnection) -> Result<Transaction<'_, Postgres>, NotOpened> {
    let mut within = connection
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .await?;
    for limit in [
        // So that only Postgres's own functions decide what this login can do.
        "SET LOCAL search_path = pg_catalog",
        "SET LOCAL lock_timeout = '10s'",
        "SET LOCAL statement_timeout = '60s'",
    ] {
        sqlx::query(limit).execute(&mut *within).await?;
    }
    Ok(within)
}

/// Refuses a login that somebody took because it was at hand. What everybody may read, write or run counts
/// too, and is told as that. That everybody may make tables does not, since authentik can live by it: it is
/// given back, to be told, and so is whether this login has no end.
async fn can_do_no_more(
    within: &mut PgConnection,
    layout: &Layout,
    login: &str,
) -> Result<(Vec<String>, bool), NotOpened> {
    let itself = "SELECT rolsuper, rolcreaterole, rolcreatedb, rolreplication, rolbypassrls, \
        EXISTS (SELECT FROM pg_auth_members WHERE member = pg_roles.oid) AS in_another, \
        has_database_privilege(current_database(), 'CREATE') \
            AND NOT has_database_privilege('public', current_database(), 'CREATE') AS makes_schemas, \
        has_database_privilege('public', current_database(), 'CREATE') AS all_make_schemas, \
        EXISTS (SELECT FROM pg_namespace WHERE has_schema_privilege(pg_namespace.oid, 'CREATE') \
            AND NOT has_schema_privilege('public', pg_namespace.oid, 'CREATE') \
            AND nspname !~ '^pg_(toast_)?temp_') AS makes_tables, \
        coalesce(rolvaliduntil = 'infinity', true) AS has_no_end, \
        current_user <> rolname OR session_user <> rolname AS is_another, \
        current_setting('server_version_num')::integer >= 170000 AS knows_maintain \
        FROM pg_roles WHERE rolname = $1";
    // By the name it came in with. A setting of its own can make it another one, and it can go back.
    let itself = sqlx::query(itself).bind(login);
    let itself = itself.fetch_optional(&mut *within).await?;
    let becomes_another = "it becomes another login as it comes in";
    let itself = itself.ok_or_else(|| NotOpened::CanDoMore(vec![becomes_another.to_owned()]))?;
    // A superuser may do all that follows, and naming it helps nobody.
    if itself.try_get("rolsuper")? {
        return Err(NotOpened::CanDoMore(vec!["it is a superuser".to_owned()]));
    }
    let mut can = Vec::new();
    for (what, called) in [
        ("is_another", becomes_another),
        ("rolcreaterole", "it may make logins"),
        ("rolcreatedb", "it may make databases"),
        ("rolreplication", "it may copy the whole server"),
        ("rolbypassrls", "it passes over the rules for rows"),
        ("in_another", "it has the rights of another login too"),
        ("makes_schemas", "it may make schemas"),
        ("makes_tables", "it may make tables"),
    ] {
        if itself.try_get(what)? {
            can.push(called.to_owned());
        }
    }
    // To name one that a server does not know is an error.
    let mut beside_reading = "INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER".to_owned();
    if itself.try_get("knows_maintain")? {
        beside_reading.push_str(", MAINTAIN");
    }
    // What an extension brought is not authentik's, and everybody may read some of it.
    let writes = "SELECT nspname || '.' || relname AS called, CASE relkind \
            WHEN 'S' THEN has_sequence_privilege('public', pg_class.oid, 'USAGE, UPDATE') ELSE \
            has_table_privilege('public', pg_class.oid, $2) \
            OR has_any_column_privilege('public', pg_class.oid, 'INSERT, UPDATE, REFERENCES') \
            END AS as_all \
        FROM pg_class JOIN pg_namespace ON pg_namespace.oid = relnamespace \
        WHERE nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast') \
        AND nspname !~ '^pg_(toast_)?temp_' \
        AND NOT EXISTS (SELECT FROM pg_depend \
            WHERE classid = 'pg_class'::regclass AND objid = pg_class.oid AND deptype = 'e') \
        AND CASE relkind \
            WHEN 'S' THEN has_sequence_privilege(pg_class.oid, 'USAGE, UPDATE') \
            WHEN 'r' THEN true WHEN 'p' THEN true WHEN 'v' THEN true \
            WHEN 'm' THEN true WHEN 'f' THEN true ELSE false END \
        AND CASE relkind WHEN 'S' THEN true ELSE \
            has_table_privilege(pg_class.oid, $2) \
            OR has_any_column_privilege(pg_class.oid, 'INSERT, UPDATE, REFERENCES') END \
        ORDER BY 1 LIMIT $1";
    let most = i64::try_from(NAMED).unwrap_or(i64::MAX);
    let writes = sqlx::query(writes).bind(most).bind(beside_reading);
    for row in writes.fetch_all(&mut *within).await? {
        can.push(may("do more than read", &row)?);
    }
    let (tables, columns): (Vec<_>, Vec<_>) = layout
        .all()
        .map(|(table, column, _)| (table, column))
        .unzip();
    let reads = "SELECT nspname || '.' || relname || '.' || attname AS called, \
        has_column_privilege('public', pg_class.oid, attnum, 'SELECT') AS as_all \
        FROM pg_class JOIN pg_namespace ON pg_namespace.oid = relnamespace \
        JOIN pg_attribute ON attrelid = pg_class.oid AND attnum > 0 AND NOT attisdropped \
        WHERE nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast') \
        AND nspname !~ '^pg_(toast_)?temp_' AND relkind IN ('r', 'p', 'v', 'm', 'f') \
        AND NOT EXISTS (SELECT FROM pg_depend \
            WHERE classid = 'pg_class'::regclass AND objid = pg_class.oid AND deptype = 'e') \
        AND has_column_privilege(pg_class.oid, attnum, 'SELECT') \
        AND NOT EXISTS (SELECT FROM unnest($1::text[], $2::text[]) AS needed (relation, col) \
            WHERE relation = relname AND col = attname) \
        ORDER BY 1 LIMIT $3";
    let reads = sqlx::query(reads).bind(tables).bind(columns).bind(most);
    for row in reads.fetch_all(&mut *within).await? {
        can.push(may("read", &row)?);
    }
    // One that runs with the rights of whoever made it can do for this login what it may not.
    let runs = "SELECT nspname || '.' || proname AS called, \
        has_function_privilege('public', pg_proc.oid, 'EXECUTE') AS as_all \
        FROM pg_proc JOIN pg_namespace ON pg_namespace.oid = pronamespace \
        WHERE prosecdef AND nspname NOT IN ('pg_catalog', 'information_schema') \
        AND NOT EXISTS (SELECT FROM pg_depend \
            WHERE classid = 'pg_proc'::regclass AND objid = pg_proc.oid AND deptype = 'e') \
        AND has_function_privilege(pg_proc.oid, 'EXECUTE') ORDER BY 1 LIMIT $1";
    let runs = sqlx::query(runs).bind(most).fetch_all(&mut *within);
    for row in runs.await? {
        can.push(may("use the rights of another by", &row)?);
    }
    // Of Postgres's own, all that nobody had when the server was made: its files, its logins' hashes.
    let own = "WITH own AS ( \
            SELECT 'pg_class'::regclass AS kind, pg_class.oid, 0 AS part, relname AS called, \
                relnamespace AS schema, relacl AS acl FROM pg_class \
            UNION ALL SELECT 'pg_class'::regclass, attrelid, attnum, relname, relnamespace, attacl \
                FROM pg_attribute JOIN pg_class ON pg_class.oid = attrelid \
            UNION ALL SELECT 'pg_proc'::regclass, pg_proc.oid, 0, proname, pronamespace, proacl \
                FROM pg_proc), \
        given AS (SELECT DISTINCT own.kind, own.oid, part, nspname || '.' || called AS called, \
                right_to.grantee = 0 AS as_all, right_to.privilege_type AS may \
            FROM own JOIN pg_namespace ON pg_namespace.oid = schema, aclexplode(acl) AS right_to \
            WHERE nspname = 'pg_catalog' \
            AND right_to.grantee IN (0, (SELECT oid FROM pg_roles WHERE rolname = $1))) \
        SELECT DISTINCT called, as_all FROM given \
        WHERE NOT EXISTS (SELECT FROM pg_init_privs, aclexplode(initprivs) AS first \
            WHERE classoid = kind AND objoid = given.oid AND objsubid = part AND privtype = 'i' \
            AND first.grantee = 0 AND first.privilege_type = may) \
        AND (kind = 'pg_class'::regclass OR EXISTS (SELECT FROM pg_init_privs \
            WHERE classoid = kind AND objoid = given.oid)) \
        ORDER BY 1 LIMIT $2";
    let own = sqlx::query(own).bind(login).bind(most);
    for row in own.fetch_all(&mut *within).await? {
        can.push(may("use", &row)?);
    }
    if !can.is_empty() {
        return Err(NotOpened::CanDoMore(can));
    }
    let all = "SELECT nspname::text AS called FROM pg_namespace \
        WHERE has_schema_privilege('public', oid, 'CREATE') ORDER BY 1 LIMIT $1";
    let all = sqlx::query(all).bind(most).fetch_all(&mut *within).await?;
    let all = all.iter().map(|row| {
        let schema = seen(row.try_get("called")?);
        Ok(format!("make things in the schema {schema}{AND_SO}"))
    });
    let mut all = all.collect::<Result<Vec<_>, NotOpened>>()?;
    if itself.try_get("all_make_schemas")? {
        all.push(format!("make schemas{AND_SO}"));
    }
    Ok((all, itself.try_get("has_no_end")?))
}

/// What a login may do, by itself or as everybody may.
fn may(what: &str, row: &PgRow) -> Result<String, NotOpened> {
    let called = seen(row.try_get("called")?);
    Ok(if row.try_get("as_all")? {
        format!("everybody may {what} {called} (PUBLIC)")
    } else {
        format!("it may {what} {called}")
    })
}

/// The schema of the tables, when each is there once and has every column as it is written here.
async fn is_as_known(within: &mut PgConnection, layout: &Layout) -> Result<String, NotOpened> {
    let mut schemas = BTreeSet::new();
    for table in BTreeSet::from([PEOPLE, layout.table, DIGITS]) {
        // One that hides rows would look as if people had no password.
        let there = "SELECT nspname::text AS schema, relkind = 'r' AND NOT relrowsecurity AS plain, \
            has_schema_privilege(pg_namespace.oid, 'USAGE') AS opens \
            FROM pg_class JOIN pg_namespace ON pg_namespace.oid = relnamespace \
            WHERE relname = $1 AND relkind IN ('r', 'p', 'v', 'm', 'f')";
        let there = sqlx::query(there).bind(table).fetch_all(&mut *within);
        let there = there.await?;
        let [one] = there.as_slice() else {
            return Err(NotOpened::NotOne(there.len(), table));
        };
        if !one.try_get::<bool, _>("plain")? {
            return Err(NotOpened::OtherLayout {
                table,
                column: "the table itself",
            });
        }
        if !one.try_get::<bool, _>("opens")? {
            return Err(NotOpened::MayNotRead { table, column: "*" });
        }
        schemas.insert(one.try_get::<String, _>("schema")?);
    }
    let (Some(schema), None) = (schemas.pop_first(), schemas.pop_first()) else {
        return Err(NotOpened::NotOne(2, "authentik's schema"));
    };
    for (table, column, kind) in layout.all() {
        let there = "SELECT format_type(atttypid, atttypmod) AS kind, \
            has_column_privilege(pg_class.oid, attnum, 'SELECT') AS reads \
            FROM pg_class JOIN pg_attribute ON attrelid = pg_class.oid \
            WHERE relname = $1 AND relnamespace = (SELECT oid FROM pg_namespace WHERE nspname = $2) \
            AND attname = $3 AND NOT attisdropped";
        let there = sqlx::query(there).bind(table).bind(&schema).bind(column);
        let there = there.fetch_optional(&mut *within).await?;
        let there = there.ok_or(NotOpened::OtherLayout { table, column })?;
        if there.try_get::<String, _>("kind")? != kind {
            return Err(NotOpened::OtherLayout { table, column });
        }
        if !there.try_get::<bool, _>("reads")? {
            return Err(NotOpened::MayNotRead { table, column });
        }
    }
    Ok(schema)
}

async fn proofs(
    within: &mut PgConnection,
    layout: &Layout,
    moving: &Moving,
) -> Result<Proofs, NotOpened> {
    let all: Vec<i64> = moving.people.keys().map(|person| person.0).collect();
    let people = "SELECT id::bigint AS person, uuid FROM authentik_core_user WHERE id = ANY ($1)";
    let rows = sqlx::query(people).bind(&all).fetch_all(&mut *within);
    let mut ids = BTreeMap::new();
    for row in rows.await? {
        ids.insert(
            TheirPerson(row.try_get("person")?),
            row.try_get::<Uuid, _>("uuid")?,
        );
    }
    let is_the_same = |id: &TheirPerson| {
        let person = moving.people.get(id);
        person.is_some_and(|person| ids.get(id) == Some(&person.known_as.uuid))
    };
    let (same, others): (BTreeSet<_>, BTreeSet<_>) =
        moving.people.keys().copied().partition(is_the_same);
    if same.is_empty() && !others.is_empty() {
        return Err(NotOpened::OfAnother);
    }
    let known = same
        .iter()
        .filter_map(|id| Some((id.0, moving.people.get(id)?.password_set_at)));
    let (who, moments): (Vec<i64>, Vec<Option<OffsetDateTime>>) = known.unzip();
    let mut proofs = Proofs {
        changed: others,
        ..Proofs::default()
    };
    let rows = sqlx::query(layout.passwords)
        .bind(who)
        .bind(moments)
        .bind(MOST);
    let rows = rows.fetch_all(&mut *within).await?;
    is_all(&rows)?;
    for row in &rows {
        let person = TheirPerson(row.try_get("person")?);
        if !row.try_get::<bool, _>("as_known")? {
            proofs.changed.insert(person);
            continue;
        }
        if row.try_get("locked")? {
            proofs.locked.insert(person);
            continue;
        }
        let set_at = row.try_get("set_at")?;
        let hash = Hash(Zeroizing::new(row.try_get("password")?));
        if let Some(form) = Form::of(hash.show()) {
            let password = Password { hash, form, set_at };
            proofs.passwords.insert(person, password);
        }
    }
    let rows = "SELECT id AS app, user_id::bigint AS person, key, step, t0, digits \
        FROM authentik_stages_authenticator_totp_totpdevice \
        WHERE confirmed AND user_id = ANY ($1) LIMIT $2";
    // Nobody else's key leaves the database.
    let is_out = |id: &TheirPerson| proofs.changed.contains(id) || proofs.locked.contains(id);
    let who = same.iter().filter(|id| !is_out(id));
    let who: Vec<i64> = who.map(|person| person.0).collect();
    let rows = sqlx::query(rows).bind(who).bind(MOST);
    let rows = rows.fetch_all(&mut *within).await?;
    is_all(&rows)?;
    for row in &rows {
        let person = TheirPerson(row.try_get("person")?);
        let key: Zeroizing<String> = Zeroizing::new(row.try_get("key")?);
        let is_usual = row.try_get::<i16, _>("step")? == 30
            && row.try_get::<i64, _>("t0")? == 0
            && row.try_get::<i16, _>("digits")? == 6;
        let key = is_usual.then(|| DigitsKey::read(&key)).flatten();
        let app = row.try_get("app")?;
        let digits = key.map_or(Digits::Differ, |key| Digits::Come { app, key });
        proofs.digits.entry(person).or_default().push(digits);
    }
    Ok(proofs)
}

fn is_all(rows: &[PgRow]) -> Result<(), NotOpened> {
    let count = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    if count < MOST {
        Ok(())
    } else {
        Err(NotOpened::TooMuch)
    }
}

#[cfg(test)]
mod tests;
