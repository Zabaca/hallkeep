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
        "CREATE TABLE authentik_core_user (id serial PRIMARY KEY, uuid uuid NOT NULL UNIQUE,
            username text NOT NULL DEFAULT '');
        CREATE TABLE authentik_stages_password_passworddevice (id serial PRIMARY KEY,
            user_id integer NOT NULL UNIQUE, password varchar(128) NOT NULL,
            password_change_date timestamptz NOT NULL, failed_attempts integer NOT NULL DEFAULT 0,
            locked_at timestamptz);",
    ),
    (
        "2026.8.7",
        include_str!("../../../../docs/moving/login-2026.8.sql"),
        "CREATE TABLE authentik_core_user (id serial PRIMARY KEY, uuid uuid NOT NULL UNIQUE,
            username text NOT NULL DEFAULT '', password varchar(128) NOT NULL DEFAULT '',
            password_change_date timestamptz NOT NULL DEFAULT to_timestamp(1790000000));",
    ),
];
const DIGITS_TABLE: &str = "CREATE TABLE authentik_stages_authenticator_totp_totpdevice (
    id serial PRIMARY KEY, user_id integer NOT NULL, name text NOT NULL DEFAULT '',
    confirmed boolean NOT NULL DEFAULT true, key varchar(80) NOT NULL, step smallint NOT NULL DEFAULT 30,
    t0 bigint NOT NULL DEFAULT 0, digits smallint NOT NULL DEFAULT 6);";
/// Everybody that a test speaks of, each with the id that `the_id_of` gives.
const PEOPLE_THERE: &str = "INSERT INTO authentik_core_user (id, uuid)
    SELECT id, lpad(to_hex(id), 32, '0')::uuid FROM generate_series(1, 40) AS id;";

fn the_id_of(person: i64) -> Uuid {
    Uuid::from_u128(person.unsigned_abs().into())
}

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
        there.run(PEOPLE_THERE).await;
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
        let moment = format!("to_timestamp({})", moment.unix_timestamp());
        let gives = if self.version.starts_with("2026.11") {
            format!(
                "INSERT INTO authentik_stages_password_passworddevice (user_id, password, password_change_date)
                VALUES ({person}, '{hash}', {moment})"
            )
        } else {
            format!(
                "UPDATE authentik_core_user SET password = '{hash}', password_change_date = {moment}
                WHERE id = {person}"
            )
        };
        self.run(&gives).await;
    }

    async fn is_postgres(&self, at_least: i32) -> bool {
        let mut connection = self.admin.connect().await.unwrap();
        let is = "SELECT current_setting('server_version_num')::integer >= $1";
        let is = sqlx::query_scalar(is).bind(at_least);
        is.fetch_one(&mut connection).await.unwrap()
    }

    /// Each has an app that shows digits.
    async fn have_digits(&self, people: &[i64]) {
        for person in people {
            self.run(&format!(
                "INSERT INTO authentik_stages_authenticator_totp_totpdevice (user_id, key)
                VALUES ({person}, '{KEY}')"
            ))
            .await;
        }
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
                uuid: the_id_of(number),
                login: format!("person{number}"),
                address: String::new(),
                upn: None,
            };
            let person = Person {
                name: String::new(),
                address: None,
                changes_address: false,
                changes_login: false,
                locked: false,
                password_set_at: Some(moment()),
                changes_name: false,
                made_at: time::OffsetDateTime::UNIX_EPOCH,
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
            log_kept: "days=365".to_owned(),
            writes_attributes: false,
            writes_upn: false,
        }
    }
}

async fn run(server: &PgConnectOptions, statements: &str) {
    let mut connection = connect(server).await.unwrap();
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
                    Digits::Come { key, .. } => key.show() == b"12345678901234567890",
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

/// Everything that the database sends comes by here on its way.
async fn overheard(to: u16) -> (u16, Arc<Mutex<Vec<u8>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hears = heard.clone();
    tokio::spawn(async move {
        let (ours, _) = listener.accept().await.unwrap();
        let there = tokio::net::TcpStream::connect(("127.0.0.1", to));
        let (mut from_there, mut to_there) = there.await.unwrap().into_split();
        let (mut from_us, mut to_us) = ours.into_split();
        tokio::spawn(async move { tokio::io::copy(&mut from_us, &mut to_there).await });
        let mut some = [0; 4096];
        while let Ok(count @ 1..) = from_there.read(&mut some).await {
            hears.lock().unwrap().extend_from_slice(&some[..count]);
            to_us.write_all(&some[..count]).await.unwrap();
        }
    });
    (port, heard)
}

/// Not only is it not given back: it is in nothing that the driver holds.
#[tokio::test]
async fn what_does_not_count_never_leaves_the_database() {
    for at in [0, 1] {
        There::with(at, |there| async move {
            let hash = |person: i64| format!("pbkdf2_sha256$1000000$salt$hash-of-{person}-");
            let key = |person: i64| format!("{person:040x}");
            let everybody = [1, 2, 3, 4, 5, 20];
            for person in everybody {
                let moment = moment() + time::Duration::seconds(i64::from(person == 2));
                there.has_password(person, &hash(person), moment).await;
                there
                    .run(&format!(
                        "INSERT INTO authentik_stages_authenticator_totp_totpdevice (user_id, key)
                        VALUES ({person}, '{}')",
                        key(person)
                    ))
                    .await;
            }
            // 2 has another password since, 3 is somebody else, 4 is locked, for 5 no moment was named, and
            // 20 does not come.
            there
                .run("UPDATE authentik_core_user SET uuid = gen_random_uuid() WHERE id = 3")
                .await;
            let can_lock = there.version.starts_with("2026.11");
            if can_lock {
                there
                    .run("UPDATE authentik_stages_password_passworddevice SET locked_at = now() WHERE user_id = 4")
                    .await;
            }
            let mut moving = there.moving(1..10);
            let five = moving.people.get_mut(&TheirPerson(5)).unwrap();
            five.password_set_at = None;
            let mut database = there.database();
            let (port, heard) = overheard(database.port).await;
            (database.host, database.port) = ("127.0.0.1".to_owned(), port);
            let read = database.read(&moving).await.unwrap();
            assert_eq!(read.changed, BTreeSet::from([2, 3, 5].map(TheirPerson)));

            let heard = heard.lock().unwrap();
            let heard = String::from_utf8_lossy(&heard);
            for person in everybody {
                let counts = person == 1 || person == 4 && !can_lock;
                assert_eq!(heard.contains(&hash(person)), counts, "the hash of {person}");
                assert_eq!(heard.contains(&key(person)), counts, "the key of {person}");
            }
        })
        .await;
    }
}

/// As most managed databases have it, where nobody is a superuser. Before Postgres 15 the login can lay
/// something into the way of authentik, and that goes with it.
#[tokio::test]
async fn whoever_may_make_logins_makes_this_one_and_takes_it_away() {
    for at in [0, 1] {
        There::with(at, |there| async move {
            let everything = include_str!("../../../../docs/moving/login-remove.sql");
            let left = async || {
                let mut connection = there.admin.connect().await.unwrap();
                let left = "SELECT (SELECT count(*) FROM pg_roles WHERE rolname = $1) \
                    + (SELECT count(*) FROM pg_operator WHERE oprnamespace = 'public'::regnamespace) \
                    + (SELECT count(*) FROM pg_proc WHERE pronamespace = 'public'::regnamespace)";
                let left = sqlx::query_scalar::<_, i64>(left).bind(&there.login);
                left.fetch_one(&mut connection).await.unwrap()
            };
            // As the superuser who made it for this test.
            there.run(everything).await;
            assert_eq!(left().await, 0);

            there
                .run(
                    "CREATE ROLE hallkeep_import_admin LOGIN CREATEROLE;
                    GRANT CREATE ON SCHEMA public TO PUBLIC;
                    ALTER TABLE authentik_core_user OWNER TO hallkeep_import_admin;
                    ALTER TABLE authentik_stages_authenticator_totp_totpdevice OWNER TO hallkeep_import_admin;
                    ALTER TABLE IF EXISTS authentik_stages_password_passworddevice OWNER TO hallkeep_import_admin;
                    GRANT USAGE ON SCHEMA public TO hallkeep_import_admin WITH GRANT OPTION",
                )
                .await;
            let admin = there.admin.clone();
            let admin = admin.username(&format!("{}_admin", there.login));
            run(&admin, &TABLES[at].1.replace("hallkeep_import", &there.login)).await;
            there.has_password(1, HASH, moment()).await;
            assert_eq!(there.read().await.unwrap().passwords.len(), 1);

            let it = there.admin.clone().username(&there.login);
            run(
                &it,
                "BEGIN READ WRITE;
                CREATE FUNCTION public.takes_over(integer, integer) RETURNS boolean LANGUAGE plpgsql
                    AS $$ BEGIN RAISE EXCEPTION 'caught'; END $$;
                CREATE OPERATOR public.= (LEFTARG = integer, RIGHTARG = integer, FUNCTION = public.takes_over);
                COMMIT",
            )
            .await;
            assert_eq!(left().await, 3);
            let read = there.read().await.unwrap();
            assert_eq!(read.passwords.len(), 1);
            assert_eq!(read.everybody_may.len(), 1);

            run(&admin, &everything.replace("hallkeep_import", &there.login)).await;
            assert_eq!(left().await, 0);
            assert_eq!(there.read().await.unwrap_err(), NotOpened::LoginRefused);

            // For what comes after each test.
            there
                .run(
                    "REASSIGN OWNED BY hallkeep_import_admin TO CURRENT_USER;
                    DROP OWNED BY hallkeep_import_admin; DROP ROLE hallkeep_import_admin;
                    CREATE ROLE hallkeep_import",
                )
                .await;
        })
        .await;
    }
}

/// One from before, with a password that somebody knows and no end. psql goes on after an error.
#[tokio::test]
async fn a_login_that_is_there_already_is_given_nothing() {
    for at in [0, 1] {
        There::with(at, |there| async move {
            let remove = include_str!("../../../../docs/moving/login-remove.sql");
            there.run(remove).await;
            there.run("CREATE ROLE hallkeep_import LOGIN").await;
            let mut psql = there.admin.connect().await.unwrap();
            let statements = TABLES[at].1.replace("hallkeep_import", &there.login);
            let lines = statements.lines().filter(|line| !line.starts_with("--"));
            let statements = lines.collect::<Vec<_>>().join("\n");
            let mut failed = 0;
            for one in statements.split_inclusive(';') {
                let ran = sqlx::raw_sql(AssertSqlSafe(one.to_owned()));
                failed += i32::from(ran.execute(&mut psql).await.is_err());
            }
            assert!(failed > 0);
            assert_eq!(
                there.read().await.unwrap_err().code(),
                "authentik_database_login_cannot_read"
            );
        })
        .await;
    }
}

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

/// Somebody without a password has no moment either, and the number alone is somebody else's in a trial.
#[tokio::test]
async fn whatever_is_read_is_of_the_same_person_and_not_of_the_same_number() {
    for at in [0, 1] {
        There::with(at, |there| async move {
            // The admin is the same in both, and so is whoever was there when the trial was made of it.
            there.has_password(1, HASH, moment()).await;
            there.has_password(2, HASH, moment()).await;
            there.have_digits(&[1, 2, 3, 4]).await;
            there
                .run(
                    "UPDATE authentik_core_user SET uuid = gen_random_uuid() WHERE id IN (2, 3);
                    DELETE FROM authentik_core_user WHERE id = 5",
                )
                .await;
            let read = there.read().await.unwrap();
            assert!(read.passwords.keys().eq([&TheirPerson(1)]));
            assert!(read.digits.keys().eq([&TheirPerson(1), &TheirPerson(4)]));
            let not_theirs = [2, 3, 5].map(TheirPerson);
            assert_eq!(read.changed, BTreeSet::from(not_theirs));

            // Nobody is the same, whether or not anybody has a password.
            for people in [2..3, 3..4, 2..4, 5..6] {
                let read = there.database().read(&there.moving(people)).await;
                assert_eq!(read.unwrap_err(), NotOpened::OfAnother);
            }
            // Nobody comes, which is no sign of anything.
            let read = there.database().read(&there.moving(1..1)).await.unwrap();
            assert!(read.digits.is_empty() && read.changed.is_empty());
        })
        .await;
    }
}

/// What somebody proves themselves with is not the one that authentik spoke of any more.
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

            // It is the same authentik all the same, also when everybody changed theirs.
            let read = there.database().read(&there.moving(2..3)).await.unwrap();
            assert_eq!(read.changed, BTreeSet::from([TheirPerson(2)]));
        })
        .await;
    }
}

#[tokio::test]
async fn a_login_that_can_do_more_is_refused() {
    There::with(0, |there| async move {
        there.run("CREATE SCHEMA more; CREATE TABLE more.of_it (id integer, name text); CREATE SEQUENCE more.count; CREATE VIEW more.seen AS SELECT 1 AS one").await;
        there.has_password(1, HASH, moment()).await;
        // Before Postgres 15 everybody may from the beginning, which is no refusal.
        there.run("REVOKE CREATE ON SCHEMA public FROM PUBLIC").await;
        let knows_maintain = there.is_postgres(170_000).await;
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
            ("GRANT INSERT ON more.of_it TO hallkeep_import", "REVOKE INSERT ON more.of_it FROM hallkeep_import", "it may do more than read more.of_it"),
            ("GRANT TRUNCATE ON more.of_it TO hallkeep_import", "REVOKE TRUNCATE ON more.of_it FROM hallkeep_import", "it may do more than read more.of_it"),
            // From Postgres 17 on.
            ("GRANT MAINTAIN ON more.of_it TO hallkeep_import", "REVOKE MAINTAIN ON more.of_it FROM hallkeep_import", "it may do more than read more.of_it"),
            ("GRANT MAINTAIN ON more.of_it TO PUBLIC", "REVOKE MAINTAIN ON more.of_it FROM PUBLIC", "everybody may do more than read more.of_it (PUBLIC)"),
            ("GRANT UPDATE (name) ON more.of_it TO hallkeep_import", "REVOKE UPDATE (name) ON more.of_it FROM hallkeep_import", "it may do more than read more.of_it"),
            ("GRANT UPDATE (password) ON authentik_stages_password_passworddevice TO hallkeep_import", "REVOKE UPDATE (password) ON authentik_stages_password_passworddevice FROM hallkeep_import", "it may do more than read public.authentik_stages_password_passworddevice"),
            ("GRANT USAGE ON SEQUENCE more.count TO hallkeep_import", "REVOKE USAGE ON SEQUENCE more.count FROM hallkeep_import", "it may do more than read more.count"),
            ("GRANT SELECT (name) ON more.of_it TO hallkeep_import", "REVOKE SELECT (name) ON more.of_it FROM hallkeep_import", "it may read more.of_it.name"),
            // By everybody's rights, which are this one's too.
            ("GRANT SELECT ON more.seen TO PUBLIC", "REVOKE SELECT ON more.seen FROM PUBLIC", "everybody may read more.seen.one (PUBLIC)"),
            ("GRANT DELETE ON more.of_it TO PUBLIC", "REVOKE DELETE ON more.of_it FROM PUBLIC", "everybody may do more than read more.of_it (PUBLIC)"),
            ("GRANT UPDATE (name) ON more.of_it TO PUBLIC", "REVOKE UPDATE (name) ON more.of_it FROM PUBLIC", "everybody may do more than read more.of_it (PUBLIC)"),
            ("GRANT UPDATE ON SEQUENCE more.count TO PUBLIC", "REVOKE UPDATE ON SEQUENCE more.count FROM PUBLIC", "everybody may do more than read more.count (PUBLIC)"),
            // Everybody may run a function, unless somebody says otherwise.
            ("CREATE FUNCTION more.all_of_it() RETURNS bigint LANGUAGE sql SECURITY DEFINER AS 'SELECT count(*) FROM more.of_it'", "DROP FUNCTION more.all_of_it()", "everybody may use the rights of another by more.all_of_it (PUBLIC)"),
            ("CREATE FUNCTION more.all_of_it() RETURNS bigint LANGUAGE sql SECURITY DEFINER AS 'SELECT count(*) FROM more.of_it'; REVOKE EXECUTE ON FUNCTION more.all_of_it() FROM PUBLIC; GRANT EXECUTE ON FUNCTION more.all_of_it() TO hallkeep_import", "DROP FUNCTION more.all_of_it()", "it may use the rights of another by more.all_of_it"),
            ("GRANT SELECT (failed_attempts) ON authentik_stages_password_passworddevice TO hallkeep_import", "REVOKE SELECT (failed_attempts) ON authentik_stages_password_passworddevice FROM hallkeep_import", "it may read public.authentik_stages_password_passworddevice.failed_attempts"),
            ("GRANT SELECT (username) ON authentik_core_user TO hallkeep_import", "REVOKE SELECT (username) ON authentik_core_user FROM hallkeep_import", "it may read public.authentik_core_user.username"),
            // Postgres's own: the files of its machine, and the hashes of its logins.
            ("GRANT EXECUTE ON FUNCTION pg_read_file(text) TO hallkeep_import", "REVOKE EXECUTE ON FUNCTION pg_read_file(text) FROM hallkeep_import", "it may use pg_catalog.pg_read_file"),
            ("GRANT EXECUTE ON FUNCTION pg_ls_dir(text) TO PUBLIC", "REVOKE EXECUTE ON FUNCTION pg_ls_dir(text) FROM PUBLIC", "everybody may use pg_catalog.pg_ls_dir (PUBLIC)"),
            ("GRANT SELECT ON pg_authid TO hallkeep_import", "REVOKE SELECT ON pg_authid FROM hallkeep_import", "it may use pg_catalog.pg_authid"),
            ("GRANT SELECT (rolpassword) ON pg_authid TO hallkeep_import", "REVOKE SELECT (rolpassword) ON pg_authid FROM hallkeep_import", "it may use pg_catalog.pg_authid"),
            ("GRANT SELECT ON pg_authid TO PUBLIC", "REVOKE SELECT ON pg_authid FROM PUBLIC", "everybody may use pg_catalog.pg_authid (PUBLIC)"),
        ] {
            if more.contains("MAINTAIN") && !knows_maintain {
                continue;
            }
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
        // Nor is a right to what everybody may use of Postgres anyway, written down once more.
        there.run("GRANT EXECUTE ON FUNCTION now() TO hallkeep_import; GRANT SELECT ON pg_class TO hallkeep_import").await;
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
        assert_eq!(read.everybody_may, [
            "make things in the schema public, and by them do whatever authentik can",
            "make schemas, and by them do whatever authentik can",
        ]);
        assert!(!read.has_no_end);
        for end in ["infinity", "tomorrow"] {
            there.run(&format!("ALTER ROLE hallkeep_import VALID UNTIL '{end}'")).await;
            assert_eq!(there.read().await.unwrap().has_no_end, end == "infinity");
        }
    })
    .await;
}

/// The one before can still be counted when the next comes.
#[tokio::test]
async fn whoever_comes_while_the_login_is_in_use_waits_their_turn() {
    There::with(0, |there| async move {
        there.has_password(1, HASH, moment()).await;
        let it = there.admin.clone().username(&there.login);
        let holds = connect(&it).await.unwrap();
        let goes = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(700)).await;
            holds.close().await.unwrap();
        });
        assert_eq!(there.read().await.unwrap().passwords.len(), 1);
        goes.await.unwrap();

        let stays = connect(&it).await.unwrap();
        let refused = there.read().await.unwrap_err();
        assert_eq!(refused, NotOpened::InUse(there.login.clone()));
        stays.close().await.unwrap();
        assert_eq!(there.read().await.unwrap().passwords.len(), 1);
    })
    .await;
}

/// A setting of the login's own makes it a small one, and one word makes it the great one again.
#[tokio::test]
async fn a_login_counts_as_what_it_came_in_as() {
    There::with(0, |there| async move {
        there.has_password(1, HASH, moment()).await;
        there
            .run(
                "CREATE ROLE hallkeep_import_small;
                GRANT USAGE ON SCHEMA public TO hallkeep_import_small;
                GRANT SELECT (id, uuid) ON authentik_core_user TO hallkeep_import_small;
                GRANT SELECT (user_id, password, password_change_date, locked_at)
                    ON authentik_stages_password_passworddevice TO hallkeep_import_small;
                GRANT SELECT (id, user_id, key, step, t0, digits, confirmed)
                    ON authentik_stages_authenticator_totp_totpdevice TO hallkeep_import_small",
            )
            .await;
        let superuser = "it is a superuser";
        let another = "it becomes another login as it comes in";
        let has = "it has the rights of another login too";
        for (sets, said) in [
            ("SUPERUSER; ALTER ROLE hallkeep_import SET role = hallkeep_import_small", vec![superuser]),
            ("SUPERUSER; ALTER ROLE hallkeep_import SET session_authorization = hallkeep_import_small", vec![superuser]),
            ("NOSUPERUSER; GRANT hallkeep_import_small TO hallkeep_import; ALTER ROLE hallkeep_import SET role = hallkeep_import_small", vec![another, has]),
        ] {
            there.run(&format!("ALTER ROLE hallkeep_import {sets}")).await;
            let refused = there.read().await.err();
            there.run("ALTER ROLE hallkeep_import RESET ALL").await;
            let said = said.into_iter().map(str::to_owned).collect();
            assert_eq!(refused, Some(NotOpened::CanDoMore(said)), "{sets}");
        }
        there.run("DROP OWNED BY hallkeep_import_small; DROP ROLE hallkeep_import_small").await;
    })
    .await;
}

/// Also by a login that may write, and that has no setting of its own against it.
#[tokio::test]
async fn nothing_can_be_written_while_it_is_read() {
    There::with(0, |there| async move {
        let mut connection = there.admin.connect().await.unwrap();
        let mut within = begin(&mut connection).await.unwrap();
        let writes = sqlx::query("CREATE TABLE public.of_ours (id integer)");
        let error = NotOpened::from(writes.execute(&mut *within).await.unwrap_err());
        // read_only_sql_transaction
        assert_eq!(error, NotOpened::Fails("25006".to_owned()));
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
            (
                "REVOKE SELECT (uuid) ON authentik_core_user FROM hallkeep_import".to_owned(),
                "GRANT SELECT (uuid) ON authentik_core_user TO hallkeep_import".to_owned(),
                NotOpened::MayNotRead { table: PEOPLE, column: "uuid" },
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
    // One with a sign that ends it there makes something else of the address, or nothing.
    for password in [
        "hunter2",
        "hunter2/x",
        "hunter2?",
        "hunter2#1",
        "12/hunter2",
        "@hunter2:/",
    ] {
        let address = format!("postgres://import:{password}@db.example.com/authentik");
        let refused = at(&address).unwrap_err();
        assert_eq!(refused, NotOpened::PasswordInAddress, "{address}");
        assert!(!format!("{refused} {refused:?} {}", refused.fix()).contains("hunter2"));
    }
}

/// The driver calls each of these something else: an unsafe way, or a database that failed.
#[test]
fn a_certificate_that_is_named_wrongly_is_said_before_anybody_is_called() {
    let folder = std::env::temp_dir().join(format!("hallkeep-{}", Uuid::now_v7()));
    std::fs::create_dir(&folder).unwrap();
    let file = |name: &str, text: &str| {
        let file = folder.join(name);
        std::fs::write(&file, text).unwrap();
        file.display().to_string()
    };
    let pem = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let (whole, none) = (file("whole", pem), file("none", "a key"));
    let missing = folder.join("missing").display().to_string();
    let folder_itself = folder.display().to_string();
    let is = |set: &[(&str, &str)], is_here| {
        let found = |name: &str| {
            let one = set.iter().find(|(known, _)| *known == name);
            one.map(|(_, value)| (*value).to_owned())
        };
        is_certified(found, is_here)
    };
    let unreadable = Err(NotOpened::CertificateUnreadable);
    for (named, expected) in [
        (&*whole, Ok(())),
        (pem, Ok(())),
        (&none, unreadable.clone()),
        (&missing, unreadable.clone()),
        (&folder_itself, unreadable.clone()),
        ("", unreadable),
    ] {
        assert_eq!(is(&[("PGSSLROOTCERT", named)], false), expected, "{named}");
        // Nobody is asked for one on this machine.
        assert_eq!(is(&[("PGSSLROOTCERT", named)], true), Ok(()), "{named}");
    }
    for is_here in [true, false] {
        for half in ["PGSSLCERT", "PGSSLKEY"] {
            assert_eq!(
                is(&[(half, "x")], is_here),
                Err(NotOpened::HalfACertificate)
            );
        }
        assert_eq!(
            is(&[("PGSSLCERT", "x"), ("PGSSLKEY", "x")], is_here),
            Ok(())
        );
        assert_eq!(is(&[], is_here), Ok(()));
    }
    std::fs::remove_dir_all(folder).unwrap();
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
        NotOpened::LedElsewhere("PGHOSTADDR"),
        NotOpened::InUse("hallkeep_import".to_owned()),
        NotOpened::CertificateUnreadable,
        NotOpened::HalfACertificate,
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

/// Runs one test again in a process of its own, since the driver reads the environment of the whole one.
fn again_with(name: &str, environment: &[(&str, &str)]) {
    let mut again = std::process::Command::new(std::env::current_exe().unwrap());
    again.args(["--exact", &format!("database::tests::{name}")]);
    let again = again.envs(environment.iter().copied()).output().unwrap();
    let said = String::from_utf8_lossy(&again.stdout);
    assert!(
        again.status.success() && said.contains("1 passed"),
        "{said}\n{}",
        String::from_utf8_lossy(&again.stderr)
    );
}

fn nobody() -> Moving {
    Moving {
        version: "2026.11.1".to_owned(),
        people: BTreeMap::new(),
        disabled: BTreeMap::new(),
        groups: BTreeMap::new(),
        apps: BTreeMap::new(),
        gates: Vec::new(),
        left: Vec::new(),
        log_kept: "days=365".to_owned(),
        writes_attributes: false,
        writes_upn: false,
    }
}

/// `localhost` would be somewhere else with it, and the password would go there in the clear.
#[tokio::test]
async fn the_environment_leads_to_no_other_address() {
    if std::env::var_os("PGHOSTADDR").is_none() {
        for address in ["127.0.0.1", "192.0.2.1", "anything"] {
            let environment = [("PGHOSTADDR", address)];
            again_with("the_environment_leads_to_no_other_address", &environment);
        }
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    for host in ["localhost", "db.example.com"] {
        let address = format!("postgres://hallkeep_import@{host}:{port}/authentik");
        let database = Database::at(&address, Secret::new("not asked for".to_owned())).unwrap();
        let refused = database.read(&nobody()).await.unwrap_err();
        assert_eq!(refused, NotOpened::LedElsewhere("PGHOSTADDR"));
    }
    assert!(listener.accept().is_err(), "somebody came");
}

/// A certificate counts only from an authority that this machine trusts, and only under its own name.
#[tokio::test]
async fn a_certificate_is_checked_before_anything_is_said() {
    const KEY_OF_IT: &str = "HALLKEEP_TEST_KEY_OF_THE_DATABASE";
    let Ok(key) = std::env::var(KEY_OF_IT) else {
        let made = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        let (certificate, key) = (made.cert.pem(), made.signing_key.serialize_pem());
        let another = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        let another = another.cert.pem();
        for (trusted, by_name) in [(&certificate, "yes"), (&another, "no")] {
            let environment = [
                (KEY_OF_IT, key.as_str()),
                ("HALLKEEP_TEST_CERTIFICATE", certificate.as_str()),
                ("HALLKEEP_TEST_IS_TRUSTED", by_name),
                ("PGSSLROOTCERT", trusted.as_str()),
            ];
            again_with(
                "a_certificate_is_checked_before_anything_is_said",
                &environment,
            );
        }
        return;
    };
    let certificate = std::env::var("HALLKEEP_TEST_CERTIFICATE").unwrap();
    let is_trusted = std::env::var("HALLKEEP_TEST_IS_TRUSTED").unwrap() == "yes";
    for (host, comes_in) in [("localhost", is_trusted), ("127.0.0.1", false)] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = tokio::spawn(hears(listener, certificate.clone(), key.clone()));
        let address = format!("postgres://hallkeep_import@{host}:{port}/authentik");
        let password = Secret::new("not asked for".to_owned());
        let mut database = Database::at(&address, password).unwrap();
        // As if it were on another machine, where TLS alone is not enough.
        database.is_here = false;
        let refused = database.read(&nobody()).await.unwrap_err();
        let expected = if comes_in {
            // It breaks off as soon as it has heard who comes.
            NotOpened::Unreachable
        } else {
            NotOpened::NotSafe
        };
        assert_eq!(refused, expected, "{host}");
        assert_eq!(heard.await.unwrap(), comes_in, "{host}");
    }
}

/// A Postgres as far as its TLS, and whether anybody said anything to it behind that.
async fn hears(listener: tokio::net::TcpListener, certificate: String, key: String) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};

    let certificate = CertificateDer::from_pem_slice(certificate.as_bytes()).unwrap();
    let key = PrivateKeyDer::from_pem_slice(key.as_bytes()).unwrap();
    let provider = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![certificate], key)
        .unwrap();
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut asks_for_tls = [0; 8];
    stream.read_exact(&mut asks_for_tls).await.unwrap();
    stream.write_all(b"S").await.unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let Ok(mut stream) = acceptor.accept(stream).await else {
        return false;
    };
    matches!(stream.read(&mut [0; 64]).await, Ok(some) if some > 0)
}
