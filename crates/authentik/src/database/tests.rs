use std::future::Future;
use std::io::Write;
use std::sync::{Arc, Mutex};

use sqlx::AssertSqlSafe;
use tracing_subscriber::fmt::MakeWriter;
use uuid::Uuid;

use super::*;
use crate::moving::{KnownAs, Person};

const HASH: &str = "pbkdf2_sha256$1000000$c2FsdHNhbHQ$LCIqolhHUvuyW9ecXmNkmXeMiTXI+sttKJPOtTUlcnk=";
const KEY: &str = "3132333435363738393031323334353637383930";
const KEYS_END: &str = "32333435363738393031323334353637383930";

/// Both releases, as their own migrations make the tables. `core_user` has more, and one of it is here.
const TABLES: [(&str, &str, &str); 2] = [
    (
        "2026.11.1",
        include_str!("../../../../docs/moving/login-2026.11.sql"),
        "CREATE TABLE authentik_core_user (id serial PRIMARY KEY, username text NOT NULL);
        CREATE TABLE authentik_stages_password_passworddevice (id serial PRIMARY KEY,
            user_id integer NOT NULL UNIQUE, password varchar(128) NOT NULL,
            password_change_date timestamptz NOT NULL, failed_attempts integer NOT NULL DEFAULT 0,
            locked_at timestamptz);",
    ),
    (
        "2026.8.7",
        include_str!("../../../../docs/moving/login-2026.8.sql"),
        "CREATE TABLE authentik_core_user (id serial PRIMARY KEY, username text NOT NULL DEFAULT '',
            password varchar(128) NOT NULL, password_change_date timestamptz NOT NULL);",
    ),
];
const DIGITS_TABLE: &str = "CREATE TABLE authentik_stages_authenticator_totp_totpdevice (
    id serial PRIMARY KEY, user_id integer NOT NULL, name text NOT NULL DEFAULT '',
    confirmed boolean NOT NULL DEFAULT true, key varchar(80) NOT NULL, step smallint NOT NULL DEFAULT 30,
    t0 bigint NOT NULL DEFAULT 0, digits smallint NOT NULL DEFAULT 6);";

/// A database as authentik would have it, and a login as docs/moving makes it.
struct There {
    version: &'static str,
    admin: PgConnectOptions,
    login: String,
}

impl There {
    /// Goes with everything in it, whatever came of the test.
    async fn with<F: Future<Output = ()> + Send + 'static>(
        at: usize,
        test: impl FnOnce(Arc<Self>) -> F,
    ) {
        let server = std::env::var("HALLKEEP_TEST_DATABASE_URL").expect(
            "HALLKEEP_TEST_DATABASE_URL names a Postgres server: scripts/test-postgres starts one",
        );
        let server: PgConnectOptions = server.parse().unwrap();
        let name = format!("hk_authentik_{}", Uuid::now_v7().simple());
        let login = format!("hk_import_{}", Uuid::now_v7().simple());
        run(&server, &format!("CREATE DATABASE {name}")).await;
        let (version, statements, tables) = TABLES[at];
        let there = Arc::new(Self {
            version,
            admin: server.clone().database(&name),
            login,
        });
        there.run(tables).await;
        there.run(DIGITS_TABLE).await;
        there.run(statements).await;
        let came_of_it = tokio::spawn(test(there.clone())).await;
        run(&server, &format!("DROP DATABASE {name} WITH (FORCE)")).await;
        run(&server, &format!("DROP ROLE {}", there.login)).await;
        if let Err(failed) = came_of_it {
            std::panic::resume_unwind(failed.into_panic());
        }
    }

    /// As whoever runs that database. `hallkeep_import` is the login of this test.
    async fn run(&self, statements: &str) {
        run(
            &self.admin,
            &statements.replace("hallkeep_import", &self.login),
        )
        .await;
    }

    async fn has_password(&self, person: i64, hash: &str, moment: OffsetDateTime) {
        let into = if self.version.starts_with("2026.11") {
            "authentik_stages_password_passworddevice (user_id"
        } else {
            "authentik_core_user (id"
        };
        self.run(&format!(
            "INSERT INTO {into}, password, password_change_date) VALUES ({person}, '{hash}', to_timestamp({}))",
            moment.unix_timestamp()
        ))
        .await;
    }

    fn database(&self) -> Database {
        let address = format!(
            "postgres://{}@{}:{}/{}",
            self.login,
            self.admin.get_host(),
            self.admin.get_port(),
            self.admin.get_database().unwrap()
        );
        Database::at(&address, Secret::new("not asked for".to_owned())).unwrap()
    }

    async fn read(&self) -> Result<Proofs, NotOpened> {
        self.database().read(&self.moving(1..10)).await
    }

    /// These people, whose passwords are all from the same moment.
    fn moving(&self, people: std::ops::Range<i64>) -> Moving {
        let people = people.map(|number| {
            let known_as = KnownAs {
                hashed: String::new(),
                number: TheirPerson(number),
                uuid: Uuid::nil(),
                login: format!("person{number}"),
                address: String::new(),
                upn: None,
            };
            let person = Person {
                name: String::new(),
                address: None,
                changes_address: false,
                password_set_at: Some(moment()),
                known_as,
            };
            (TheirPerson(number), person)
        });
        Moving {
            version: self.version.to_owned(),
            people: people.collect(),
            disabled: BTreeMap::new(),
            groups: BTreeMap::new(),
            apps: BTreeMap::new(),
            gates: Vec::new(),
            left: Vec::new(),
        }
    }
}

async fn run(server: &PgConnectOptions, statements: &str) {
    let mut connection = server.connect().await.unwrap();
    let ran = sqlx::raw_sql(AssertSqlSafe(statements.to_owned()));
    ran.execute(&mut connection).await.unwrap();
    connection.close().await.unwrap();
}

fn moment() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_790_000_000).unwrap()
}

#[tokio::test]
async fn passwords_and_digits_are_read_of_whoever_comes() {
    for at in [0, 1] {
        There::with(at, |there| async move {
            for (person, hash) in [
                (1, HASH),
                (2, "argon2$argon2id$v=19$m=102400,t=2,p=8$c2FsdA$aGFzaA"),
                (3, "!unusable"),
                (4, ""),
                // They do not come, so nothing of theirs is asked for.
                (40, HASH),
            ] {
                there.has_password(person, hash, moment()).await;
            }
            there
                .run(&format!(
                    "INSERT INTO authentik_stages_authenticator_totp_totpdevice
                        (user_id, key, confirmed, step, t0, digits)
                    VALUES (1, '{KEY}', true, 30, 0, 6), (1, '{KEY}', true, 30, 0, 8),
                        (2, '{KEY}', true, 60, 0, 6), (3, '{KEY}', true, 30, 1, 6),
                        (4, '{KEY}ff', true, 30, 0, 6), (5, '{KEY}', false, 30, 0, 6),
                        (6, 'zz{}', true, 30, 0, 6), (40, '{KEY}', true, 30, 0, 6)",
                    KEYS_END
                ))
                .await;
            let read = there.read().await.unwrap();
            let forms: Vec<_> = read
                .passwords
                .iter()
                .map(|(id, one)| (id.0, one.form))
                .collect();
            assert_eq!(
                forms,
                [
                    (1, Form::Pbkdf2Sha256 { rounds: 1_000_000 }),
                    (2, Form::Argon2)
                ]
            );
            let first = &read.passwords[&TheirPerson(1)];
            assert_eq!((first.hash.show(), first.set_at), (HASH, moment()));
            assert!(read.changed.is_empty());

            let digits = read.digits.iter().map(|(id, all)| {
                let all = all.iter().map(|one| match one {
                    Digits::Come(key) => key.show() == b"12345678901234567890",
                    Digits::Differ => false,
                });
                (id.0, all.filter(|come| *come).count(), all_of(&read, *id))
            });
            let digits: Vec<_> = digits.collect();
            assert_eq!(
                digits,
                [(1, 1, 2), (2, 0, 1), (3, 0, 1), (4, 0, 1), (6, 0, 1)]
            );
        })
        .await;
    }
}

fn all_of(read: &Proofs, person: TheirPerson) -> usize {
    read.digits[&person].len()
}

/// Not even their hash leaves the database, nor the key of their digits.
#[tokio::test]
async fn whoever_is_locked_there_is_named_and_nothing_of_theirs_is_read() {
    There::with(0, |there| async move {
        for person in [1, 2] {
            there.has_password(person, HASH, moment()).await;
        }
        there
            .run(&format!(
                "UPDATE authentik_stages_password_passworddevice SET locked_at = now() WHERE user_id = 1;
                INSERT INTO authentik_stages_authenticator_totp_totpdevice (user_id, key)
                VALUES (1, '{KEY}'), (2, '{KEY}')"
            ))
            .await;
        let read = there.read().await.unwrap();
        assert_eq!(read.locked, BTreeSet::from([TheirPerson(1)]));
        assert!(read.passwords.keys().eq([&TheirPerson(2)]));
        assert!(read.digits.keys().eq([&TheirPerson(2)]));
    })
    .await;
}

/// The number alone would give somebody the password of whoever has that number in another authentik.
#[tokio::test]
async fn a_hash_counts_only_with_the_moment_that_authentik_names() {
    for at in [0, 1] {
        There::with(at, |there| async move {
            let later = moment() + time::Duration::SECOND;
            there.has_password(1, HASH, moment()).await;
            there.has_password(2, HASH, later).await;
            there
                .run(&format!(
                    "INSERT INTO authentik_stages_authenticator_totp_totpdevice (user_id, key)
                    VALUES (1, '{KEY}'), (2, '{KEY}')"
                ))
                .await;
            let read = there.read().await.unwrap();
            assert!(read.passwords.keys().eq([&TheirPerson(1)]));
            assert!(read.digits.keys().eq([&TheirPerson(1)]));
            assert_eq!(read.changed, BTreeSet::from([TheirPerson(2)]));

            // authentik named no moment for them.
            let mut moving = there.moving(1..3);
            moving
                .people
                .get_mut(&TheirPerson(2))
                .unwrap()
                .password_set_at = None;
            let read = there.database().read(&moving).await.unwrap();
            assert!(read.passwords.keys().eq([&TheirPerson(1)]));

            // Of nobody it is the one.
            let another = there.database().read(&there.moving(2..3)).await;
            assert_eq!(another.unwrap_err(), NotOpened::OfAnother);
        })
        .await;
    }
}

#[tokio::test]
async fn a_login_that_can_do_more_is_refused() {
    There::with(0, |there| async move {
        there.run("CREATE SCHEMA more; CREATE TABLE more.of_it (id integer, name text); CREATE SEQUENCE more.count; CREATE VIEW more.seen AS SELECT 1 AS one").await;
        there.has_password(1, HASH, moment()).await;
        for (more, back, said) in [
            ("ALTER ROLE hallkeep_import SUPERUSER", "ALTER ROLE hallkeep_import NOSUPERUSER", "it is a superuser"),
            ("ALTER ROLE hallkeep_import CREATEROLE", "ALTER ROLE hallkeep_import NOCREATEROLE", "it may make logins"),
            ("ALTER ROLE hallkeep_import CREATEDB", "ALTER ROLE hallkeep_import NOCREATEDB", "it may make databases"),
            ("ALTER ROLE hallkeep_import REPLICATION", "ALTER ROLE hallkeep_import NOREPLICATION", "it may copy the whole server"),
            ("ALTER ROLE hallkeep_import BYPASSRLS", "ALTER ROLE hallkeep_import NOBYPASSRLS", "it passes over the rules for rows"),
            // With no right of its own that this one lacks.
            ("CREATE ROLE hallkeep_import_another; GRANT hallkeep_import_another TO hallkeep_import", "DROP ROLE hallkeep_import_another", "it has the rights of another login too"),
            ("GRANT pg_read_server_files TO hallkeep_import", "REVOKE pg_read_server_files FROM hallkeep_import", "it has the rights of another login too"),
            ("GRANT CREATE ON SCHEMA more TO hallkeep_import", "REVOKE CREATE ON SCHEMA more FROM hallkeep_import", "it may make tables"),
            ("GRANT INSERT ON more.of_it TO hallkeep_import", "REVOKE INSERT ON more.of_it FROM hallkeep_import", "it may write to more.of_it"),
            ("GRANT TRUNCATE ON more.of_it TO hallkeep_import", "REVOKE TRUNCATE ON more.of_it FROM hallkeep_import", "it may write to more.of_it"),
            ("GRANT UPDATE (name) ON more.of_it TO hallkeep_import", "REVOKE UPDATE (name) ON more.of_it FROM hallkeep_import", "it may write to more.of_it"),
            ("GRANT UPDATE (password) ON authentik_stages_password_passworddevice TO hallkeep_import", "REVOKE UPDATE (password) ON authentik_stages_password_passworddevice FROM hallkeep_import", "it may write to public.authentik_stages_password_passworddevice"),
            ("GRANT USAGE ON SEQUENCE more.count TO hallkeep_import", "REVOKE USAGE ON SEQUENCE more.count FROM hallkeep_import", "it may write to more.count"),
            ("GRANT SELECT (name) ON more.of_it TO hallkeep_import", "REVOKE SELECT (name) ON more.of_it FROM hallkeep_import", "it may read more.of_it.name"),
            // By everybody's rights, which are this one's too.
            ("GRANT SELECT ON more.seen TO PUBLIC", "REVOKE SELECT ON more.seen FROM PUBLIC", "everybody may read more.seen.one (PUBLIC)"),
            ("GRANT DELETE ON more.of_it TO PUBLIC", "REVOKE DELETE ON more.of_it FROM PUBLIC", "everybody may write to more.of_it (PUBLIC)"),
            ("GRANT UPDATE (name) ON more.of_it TO PUBLIC", "REVOKE UPDATE (name) ON more.of_it FROM PUBLIC", "everybody may write to more.of_it (PUBLIC)"),
            ("GRANT UPDATE ON SEQUENCE more.count TO PUBLIC", "REVOKE UPDATE ON SEQUENCE more.count FROM PUBLIC", "everybody may write to more.count (PUBLIC)"),
            // Everybody may run a function, unless somebody says otherwise.
            ("CREATE FUNCTION more.all_of_it() RETURNS bigint LANGUAGE sql SECURITY DEFINER AS 'SELECT count(*) FROM more.of_it'", "DROP FUNCTION more.all_of_it()", "everybody may use the rights of another by more.all_of_it (PUBLIC)"),
            ("CREATE FUNCTION more.all_of_it() RETURNS bigint LANGUAGE sql SECURITY DEFINER AS 'SELECT count(*) FROM more.of_it'; REVOKE EXECUTE ON FUNCTION more.all_of_it() FROM PUBLIC; GRANT EXECUTE ON FUNCTION more.all_of_it() TO hallkeep_import", "DROP FUNCTION more.all_of_it()", "it may use the rights of another by more.all_of_it"),
            ("GRANT SELECT (failed_attempts) ON authentik_stages_password_passworddevice TO hallkeep_import", "REVOKE SELECT (failed_attempts) ON authentik_stages_password_passworddevice FROM hallkeep_import", "it may read public.authentik_stages_password_passworddevice.failed_attempts"),
            ("GRANT SELECT (username) ON authentik_core_user TO hallkeep_import", "REVOKE SELECT (username) ON authentik_core_user FROM hallkeep_import", "it may read public.authentik_core_user.username"),
        ] {
            there.run(more).await;
            let refused = there.read().await.err();
            there.run(back).await;
            let expected = NotOpened::CanDoMore(vec![said.to_owned()]);
            assert_eq!(refused, Some(expected), "{more}");
        }
        let database = format!("DATABASE {}", there.admin.get_database().unwrap());
        there.run(&format!("GRANT CREATE ON {database} TO hallkeep_import")).await;
        let refused = there.read().await.unwrap_err();
        assert_eq!(refused, NotOpened::CanDoMore(vec!["it may make schemas".to_owned()]));
        there.run(&format!("REVOKE CREATE ON {database} FROM hallkeep_import")).await;
        // What came with an extension is nothing of authentik's.
        there.run("CREATE EXTENSION pg_stat_statements").await;
        // Nor is a function without rights of its own.
        there
            .run("CREATE FUNCTION more.plain() RETURNS integer LANGUAGE sql AS 'SELECT 1'")
            .await;
        let read = there.read().await.unwrap();
        assert_eq!(read.passwords.len(), 1);
        assert_eq!(read.everybody_may, [""; 0]);
        // As every database was made before Postgres 15, and authentik may live by it.
        there.run(&format!("GRANT CREATE ON SCHEMA public TO PUBLIC; GRANT CREATE ON {database} TO PUBLIC")).await;
        let read = there.read().await.unwrap();
        assert_eq!(read.passwords.len(), 1);
        assert_eq!(read.everybody_may, ["make tables in the schema public", "make schemas"]);
    })
    .await;
}

#[tokio::test]
async fn what_is_not_as_it_was_is_refused() {
    let passwords = "authentik_stages_password_passworddevice";
    There::with(0, move |there| async move {
        there.has_password(1, HASH, moment()).await;
        for (change, back, refused) in [
            (
                format!("ALTER TABLE {passwords} RENAME password TO secret"),
                format!("ALTER TABLE {passwords} RENAME secret TO password"),
                // By its name it is another column, and one that this login has no business with.
                NotOpened::CanDoMore(vec![format!("it may read public.{passwords}.secret")]),
            ),
            (
                format!("ALTER TABLE {passwords} ALTER password TYPE varchar(256)"),
                format!("ALTER TABLE {passwords} ALTER password TYPE varchar(128)"),
                NotOpened::OtherLayout { table: passwords, column: "password" },
            ),
            (
                format!("ALTER TABLE {DIGITS} ALTER t0 TYPE integer"),
                format!("ALTER TABLE {DIGITS} ALTER t0 TYPE bigint"),
                NotOpened::OtherLayout { table: DIGITS, column: "t0" },
            ),
            (
                format!("REVOKE SELECT (locked_at) ON {passwords} FROM hallkeep_import"),
                format!("GRANT SELECT (locked_at) ON {passwords} TO hallkeep_import"),
                NotOpened::MayNotRead { table: passwords, column: "locked_at" },
            ),
            // It would hide everybody, and they would look as if they had no password.
            (
                format!("ALTER TABLE {passwords} ENABLE ROW LEVEL SECURITY"),
                format!("ALTER TABLE {passwords} DISABLE ROW LEVEL SECURITY"),
                NotOpened::OtherLayout { table: passwords, column: "the table itself" },
            ),
            // Another organization of the same installation.
            (
                format!("CREATE SCHEMA t_two; CREATE TABLE t_two.{DIGITS} (id integer)"),
                "DROP SCHEMA t_two CASCADE".to_owned(),
                NotOpened::NotOne(2, DIGITS),
            ),
            (
                format!("CREATE SCHEMA aside; ALTER TABLE {DIGITS} SET SCHEMA aside; GRANT USAGE ON SCHEMA aside TO hallkeep_import"),
                format!("ALTER TABLE aside.{DIGITS} SET SCHEMA public; DROP SCHEMA aside"),
                NotOpened::NotOne(2, "authentik's schema"),
            ),
            (
                format!("CREATE SCHEMA closed; ALTER TABLE {passwords} SET SCHEMA closed"),
                format!("ALTER TABLE closed.{passwords} SET SCHEMA public; DROP SCHEMA closed"),
                NotOpened::MayNotRead { table: passwords, column: "*" },
            ),
        ] {
            there.run(&change).await;
            let is = there.read().await.unwrap_err();
            there.run(&back).await;
            assert_eq!(is, refused, "{change}");
        }
        assert_eq!(there.read().await.unwrap().passwords.len(), 1);

        // The other release has no such table, and one that nobody tried is not read at all.
        let mut moving = there.moving(1..2);
        for (version, refused) in [
            ("2026.8.7", NotOpened::CanDoMore(Vec::new()).code()),
            ("2027.2.0", NotOpened::Version(String::new()).code()),
            ("2026.1.1", NotOpened::Version(String::new()).code()),
            ("", NotOpened::Version(String::new()).code()),
        ] {
            moving.version = version.to_owned();
            let is = there.database().read(&moving).await.unwrap_err();
            assert_eq!(is.code(), refused, "{version}");
        }
        there.run(&format!("DROP TABLE {passwords}")).await;
        assert_eq!(there.read().await.unwrap_err(), NotOpened::NotOne(0, passwords));
    })
    .await;
}

/// authentik can be set up in another schema, and the name of one can be anything.
#[tokio::test]
async fn the_tables_are_found_in_whatever_schema_they_are() {
    There::with(1, |there| async move {
        there.has_password(1, HASH, moment()).await;
        there
            .run("ALTER SCHEMA public RENAME TO \"Log in, pg_temp\"")
            .await;
        assert_eq!(there.read().await.unwrap().passwords.len(), 1);
    })
    .await;
}

/// Everything that is said, at its most talkative.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, some: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(some);
        Ok(some.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Log {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

#[tokio::test]
async fn nothing_that_comes_out_has_a_hash_or_a_key_in_it() {
    There::with(0, |there| async move {
        there.has_password(1, HASH, moment()).await;
        there
            .has_password(2, HASH, moment() + time::Duration::SECOND)
            .await;
        there
            .run(&format!(
                "INSERT INTO authentik_stages_authenticator_totp_totpdevice (user_id, key)
                VALUES (1, '{KEY}'), (3, 'zz{}')",
                KEYS_END
            ))
            .await;
        let log = Log::default();
        let listens = tracing_subscriber::fmt()
            .with_max_level(tracing_subscriber::filter::LevelFilter::TRACE)
            .with_writer(log.clone())
            .finish();
        let mut said = Vec::new();
        {
            let _here = tracing_subscriber::util::SubscriberInitExt::set_default(listens);
            let database = there.database();
            said.push(format!("{database:?}"));
            said.push(format!("{:#?}", there.read().await.unwrap()));
        }
        // What Postgres itself says of a value it cannot read has the value in it.
        let mut connection = there.admin.connect().await.unwrap();
        for (value, code) in [(HASH, "22P02"), (KEY, "22003")] {
            let read = format!("SELECT '{value}'::text::integer");
            let read = sqlx::query(AssertSqlSafe(read)).execute(&mut connection);
            let error = read.await.unwrap_err();
            assert!(error.to_string().contains(value), "{error}");
            let refusal = NotOpened::from(error);
            assert_eq!(refusal, NotOpened::Fails(code.to_owned()));
            said.push(format!("{refusal} {refusal:?} {}", refusal.fix()));
        }
        let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        said.push(log);
        let said = said.join("\n");
        assert!(said.contains("Hash(not shown)") && said.contains("DigitsKey(not shown)"));
        let bytes = format!("{:?}", b"12345678901234567890");
        let salt_and_hash = HASH.split('$').skip(2);
        for secret in salt_and_hash.chain([KEY, KEYS_END, bytes.as_str(), "not asked for"]) {
            assert!(!said.contains(secret), "{secret} is in\n{said}");
        }
    })
    .await;
}

#[tokio::test]
async fn a_row_that_somebody_holds_is_waited_for_and_given_up_on() {
    There::with(0, |there| async move {
        let mut holds = there.admin.connect().await.unwrap();
        let lock =
            "BEGIN; LOCK TABLE authentik_stages_password_passworddevice IN ACCESS EXCLUSIVE MODE";
        sqlx::raw_sql(lock).execute(&mut holds).await.unwrap();
        assert_eq!(there.read().await.unwrap_err(), NotOpened::TooLong);
        holds.close().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn whoever_is_not_let_in_is_told_why() {
    There::with(0, |there| async move {
        let mut database = there.database();
        database.login = "nobody_has_this_login".to_owned();
        let moving = there.moving(1..2);
        assert_eq!(
            database.read(&moving).await.unwrap_err(),
            NotOpened::LoginRefused
        );
        let mut database = there.database();
        database.name = "nobody_has_this_database".to_owned();
        assert_eq!(
            database.read(&moving).await.unwrap_err(),
            NotOpened::NoDatabase
        );
        // This server has no TLS, and elsewhere than here that is not enough.
        let mut database = there.database();
        database.is_here = false;
        assert_eq!(
            database.read(&moving).await.unwrap_err(),
            NotOpened::NotSafe
        );
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut database = there.database();
        database.port = free.local_addr().unwrap().port();
        drop(free);
        assert_eq!(
            database.read(&moving).await.unwrap_err(),
            NotOpened::Unreachable
        );
    })
    .await;
}

#[test]
fn an_address_is_of_a_database_and_has_no_password() {
    let at = |address: &str| Database::at(address, Secret::new("hidden".to_owned()));
    for (address, host, port, is_here) in [
        (
            "postgres://import@db.example.com/authentik",
            "db.example.com",
            5432,
            false,
        ),
        (
            " postgresql://import@db.example.com:6000/authentik\n",
            "db.example.com",
            6000,
            false,
        ),
        (
            "postgres://import@localhost/authentik",
            "localhost",
            5432,
            true,
        ),
        (
            "postgres://import@127.0.0.1:1/authentik",
            "127.0.0.1",
            1,
            true,
        ),
        ("postgres://import@[::1]/authentik", "::1", 5432, true),
        (
            "postgres://import@192.0.2.7/authentik",
            "192.0.2.7",
            5432,
            false,
        ),
        // It only sounds like this machine.
        (
            "postgres://import@localhost.example.com/authentik",
            "localhost.example.com",
            5432,
            false,
        ),
        (
            "postgres://import@127.0.0.1.example.com/authentik",
            "127.0.0.1.example.com",
            5432,
            false,
        ),
    ] {
        let at = at(address).unwrap();
        assert_eq!(
            (&*at.host, at.port, at.is_here),
            (host, port, is_here),
            "{address}"
        );
        assert_eq!((&*at.login, &*at.name), ("import", "authentik"));
        assert!(!format!("{at:?}").contains("hidden"));
    }
    for address in [
        "",
        "authentik",
        "https://import@db.example.com/authentik",
        "postgres://db.example.com/authentik",
        "postgres://import@db.example.com",
        "postgres://import@db.example.com/",
        "postgres://import@db.example.com/a/b",
        "postgres://import@/authentik",
        "postgres://import@%2Fvar%2Frun/authentik",
        // It would be passed over, and the way be thought to be another.
        "postgres://import@db.example.com/authentik?sslmode=disable",
        "postgres://import@db.example.com/authentik#x",
    ] {
        assert_eq!(at(address).unwrap_err(), NotOpened::NoAddress, "{address}");
    }
    let refused = at("postgres://import:hunter2@db.example.com/authentik").unwrap_err();
    assert_eq!(refused, NotOpened::PasswordInAddress);
    assert!(!format!("{refused} {refused:?} {}", refused.fix()).contains("hunter2"));
}

#[test]
fn a_form_is_named_and_nothing_else_of_a_hash() {
    for (hash, form) in [
        (HASH, Some(Form::Pbkdf2Sha256 { rounds: 1_000_000 })),
        ("pbkdf2_sha256$many$salt$hash", Some(Form::Unknown)),
        ("pbkdf2_sha256", Some(Form::Unknown)),
        ("pbkdf2_sha1$1000$salt$hash", Some(Form::Pbkdf2Sha1)),
        (
            "argon2$argon2id$v=19$m=1,t=1,p=1$salt$hash",
            Some(Form::Argon2),
        ),
        ("bcrypt_sha256$$2b$12$hash", Some(Form::BcryptSha256)),
        ("scrypt$16384$salt$8$1$hash", Some(Form::Scrypt)),
        ("hunter2", Some(Form::Unknown)),
        ("", None),
        ("!", None),
        ("!pbkdf2_sha256$1$salt$hash", None),
    ] {
        assert_eq!(Form::of(hash), form, "{hash}");
    }
}

#[test]
fn every_refusal_has_a_code_and_says_what_to_do() {
    let (table, column) = (DIGITS, "key");
    let all = [
        NotOpened::NoAddress,
        NotOpened::PasswordInAddress,
        NotOpened::Unreachable,
        NotOpened::NotSafe,
        NotOpened::LoginRefused,
        NotOpened::NoDatabase,
        NotOpened::CanDoMore(vec!["it may make logins".to_owned()]),
        NotOpened::MayNotRead { table, column },
        NotOpened::Version("2027.2.0".to_owned()),
        NotOpened::OtherLayout { table, column },
        NotOpened::NotOne(0, DIGITS),
        NotOpened::OfAnother,
        NotOpened::TooMuch,
        NotOpened::TooLong,
        NotOpened::Fails("22P02".to_owned()),
    ];
    let codes: BTreeSet<_> = all.iter().map(NotOpened::code).collect();
    assert_eq!(codes.len(), all.len());
    for refusal in all {
        assert!(refusal.code().starts_with("authentik_database_"));
        assert!(
            refusal.to_string().ends_with('.') && refusal.fix().ends_with('.'),
            "{refusal}"
        );
    }
}
