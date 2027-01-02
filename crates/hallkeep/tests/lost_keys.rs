//! A key ring, one of its keys or a signing key that is lost for good, by the commands (refusal R77).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use std::process::Stdio;
use std::str::FromStr;
use std::time::Duration;

use hallkeep_core::SamlLogins;
use hallkeep_keys::{KeyRing, Place, Purpose, Sealed};
use hallkeep_saml_sign_in::new_key;
use hallkeep_store::testing::{self, Fixture, TestDatabase};
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection, Executor, PgConnection};
use support::{Server, command, run};
use time::OffsetDateTime;
use uuid::Uuid;

/// Each column with something sealed: its table, the column, whose it is, its row and which rows.
const SEALED: [(&str, &str, &str, &str, &str, Purpose); 10] = [
    (
        "signing_keys",
        "private_key",
        "issuer_id",
        "id",
        "state <> 'past'",
        Purpose::SigningKey,
    ),
    (
        "second_steps",
        "sealed",
        "person_id",
        "id",
        "kind = 'totp'",
        Purpose::SecondStep,
    ),
    (
        "jobs",
        "sealed",
        "coalesce(organization_id, person_id, id)",
        "id",
        "done_at IS NULL",
        Purpose::Job,
    ),
    (
        "email_codes",
        "sealed",
        "id",
        "id",
        "used_at IS NULL",
        Purpose::EmailCode,
    ),
    (
        "mail_settings",
        "password",
        "organization_id",
        "organization_id",
        "true",
        Purpose::MailPassword,
    ),
    (
        "approvals",
        "request",
        "organization_id",
        "id",
        "true",
        Purpose::Approval,
    ),
    (
        "saml_keys",
        "private_key",
        "organization_id",
        "id",
        "true",
        Purpose::SamlKey,
    ),
    (
        "provisioning",
        "token",
        "organization_id",
        "app_id",
        "true",
        Purpose::AppToken,
    ),
    (
        "outside_secrets",
        "sealed",
        "organization_id",
        "login_id",
        "true",
        Purpose::OutsideSecret,
    ),
    (
        "outside_begun",
        "sealed",
        "login_id",
        "id",
        "true",
        Purpose::OutsideBegun,
    ),
];
/// What is sealed stands in no message and no log.
const SECRET: &str = "a-secret-nobody-may-read";

/// A fixture with something in every one of those columns that `of` gives a ring for, and its program stopped.
struct Lost {
    server: Server,
    a: Uuid,
    b: Uuid,
}

fn line() -> String {
    KeyRing::new_line().unwrap().to_string()
}

fn ring(lines: &str) -> KeyRing {
    KeyRing::parse(lines).unwrap()
}

/// What its line is called in messages.
fn name(line: &str) -> String {
    ring(line).names().pop().unwrap()
}

impl Lost {
    /// With `b`'s rows sealed by another ring key, when there is one. Those of nobody in `a` go with `b`.
    async fn with(first: &str, second: Option<&str>) -> Self {
        let Fixture {
            database,
            store,
            a,
            b,
            ..
        } = Fixture::create().await;
        let (a, b) = (a.organization, b.organization);
        database
            .run(
                "DELETE FROM signing_keys; DELETE FROM key_ring_checks;
                DELETE FROM saml_apps_staying; DELETE FROM saml_keys",
            )
            .await;
        let mut server = Server::over(database, store);
        server.stop();
        // Hallkeep has used both, and each has its mark.
        let all = format!("{first}\n{}", second.unwrap_or_default());
        server
            .database
            .run("DELETE FROM signing_keys; DELETE FROM key_ring_checks")
            .await;
        for lines in [first, &all] {
            server.give_ring(lines);
            server.start_again();
            server.stop();
        }
        let now = OffsetDateTime::now_utc();
        for id in [a, b] {
            let by = hallkeep_core::Acting::operator(id);
            let new = new_key(&ring(first), id, now).unwrap();
            server.store.begin_saml(&by, &new, now).await.unwrap();
        }
        server
            .database
            .run(
                "UPDATE mail_settings SET login = 'letters', password = '';
                INSERT INTO jobs (id, organization_id, kind, key, sealed)
                    SELECT gen_random_uuid(), id, 'test_mail', 'letter', '' FROM organizations",
            )
            .await;
        let lost = Self {
            server,
            a: a.as_uuid(),
            b: b.as_uuid(),
        };
        let (first, second) = (ring(first), second.map(ring));
        for (table, column, owner, row, which, purpose) in SEALED {
            if matches!(purpose, Purpose::SigningKey | Purpose::SamlKey) {
                continue;
            }
            let rows = format!(
                "SELECT coalesce(string_agg({owner} || ' ' || {row}, ','), '') FROM {table}
                WHERE {which} AND {column} IS NOT NULL"
            );
            for one in lost.value(rows).await.split(',') {
                let (owner_id, row_id) = one
                    .split_once(' ')
                    .unwrap_or_else(|| panic!("nothing in {table}"));
                let place = Place {
                    purpose,
                    owner: owner_id.parse().unwrap(),
                    row: row_id.parse().unwrap(),
                };
                let ring = match &second {
                    Some(second) if place.owner == lost.b => second,
                    _ => &first,
                };
                let sealed = hex(ring.seal(&place, SECRET.as_bytes()).unwrap().as_bytes());
                lost.run(format!(
                    "UPDATE {table} SET {column} = decode('{sealed}', 'hex') WHERE {owner} = '{owner_id}' AND {row} = '{row_id}'"
                ))
                .await;
            }
        }
        lost
    }

    async fn run(&self, sql: impl Into<String>) {
        self.server.database.run(sql).await;
    }

    async fn value(&self, sql: impl Into<String>) -> String {
        self.server.database.value(sql).await
    }

    /// Every row of what the commands may touch.
    async fn all(&self) -> String {
        let mut all = String::new();
        let tables = SEALED.map(|one| one.0);
        for table in tables
            .into_iter()
            .chain(["key_ring_checks", "saml_apps_staying", "audit_log"])
        {
            let rows = format!(
                "SELECT coalesce(string_agg(t::text, ';' ORDER BY t::text), '') FROM {table} t"
            );
            all += &format!("{table}: {}\n", self.value(rows).await);
        }
        all
    }

    /// How many values in every column open with this ring, and how many are there.
    async fn opening(&self, ring: &KeyRing, of: Option<Uuid>) -> Vec<(&'static str, usize, usize)> {
        let mut all = Vec::new();
        for (table, column, owner, row, which, purpose) in SEALED {
            let of = of.map_or_else(String::new, |of| format!("AND {owner} = '{of}'"));
            let rows = format!(
                "SELECT coalesce(string_agg({owner} || ' ' || {row} || ' ' || encode({column}, 'hex'), ','), '')
                FROM {table} WHERE {which} AND {column} IS NOT NULL {of}"
            );
            let rows = self.value(rows).await;
            let rows: Vec<_> = rows.split(',').filter(|row| !row.is_empty()).collect();
            let opens = rows.iter().filter(|one| {
                let parts: Vec<_> = one.split(' ').collect();
                let place = Place {
                    purpose,
                    owner: parts[0].parse().unwrap(),
                    row: parts[1].parse().unwrap(),
                };
                ring.open(&place, &Sealed::from_bytes(bytes(parts[2])))
                    .is_ok()
            });
            all.push((table, opens.count(), rows.len()));
        }
        all
    }

    fn says(&self, ring: &str, arguments: &[&str]) -> (bool, String) {
        says(&self.server.database, ring, arguments)
    }

    /// The same with nobody else connected.
    async fn alone(&self, ring: &str, arguments: &[&str]) -> (bool, String) {
        self.leave().await;
        self.says(ring, arguments)
    }

    /// Ends the connections of the test itself, which count as somebody else's.
    async fn leave(&self) {
        let mut db = self.server.database.superuser().await;
        sqlx::query(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
            WHERE datname = current_database() AND pid <> pg_backend_pid()",
        )
        .execute(&mut db)
        .await
        .unwrap();
        db.close().await.unwrap();
    }

    async fn connect_as(&self, name: &str) -> PgConnection {
        let options = PgConnectOptions::from_str(&self.server.database.url()).unwrap();
        let mut there = options.application_name(name).connect().await.unwrap();
        there.execute("SET search_path = hallkeep").await.unwrap();
        there
    }
}

/// Where another connection is. Opening the database takes the lock of the setup too, for a moment: so each of these
/// says more than that.
const YES_FINDS_A_TABLE_HELD: &str = "state = 'idle in transaction' AND query = 'ROLLBACK TO SAVEPOINT looks'
    AND EXISTS (SELECT FROM pg_locks l WHERE l.pid = a.pid AND locktype = 'advisory' AND granted AND classid = 1751215212)";
const YES_STANDS_AT_ITS_LAST_STEP: &str = "EXISTS (SELECT FROM pg_locks l
    WHERE l.pid = a.pid AND locktype = 'advisory' AND NOT granted AND classid = 0 AND objid = 53)";
const A_COPY_WAITS_AT_THE_SETUP: &str = "EXISTS (SELECT FROM pg_locks l
    WHERE l.pid = a.pid AND locktype = 'advisory' AND NOT granted AND classid = 1751215212)";

async fn until(psql: &mut PgConnection, place: &str) {
    let there = format!(
        "SELECT count(*) FROM pg_stat_activity a WHERE datname = current_database() AND {place}"
    );
    for _ in 0..1000 {
        // In a transaction the list stays as it was first seen.
        psql.execute("SELECT pg_stat_clear_snapshot()")
            .await
            .unwrap();
        let there = sqlx::query_scalar(sqlx::AssertSqlSafe(there.clone()));
        let there: i64 = there.fetch_one(&mut *psql).await.unwrap();
        if there > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nobody is there: {place}");
}

fn says(database: &TestDatabase, ring: &str, arguments: &[&str]) -> (bool, String) {
    let mut command = command(database, arguments);
    let out = command.env(KeyRing::VARIABLE, ring).output().unwrap();
    let said = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
    for line in ring.lines() {
        assert!(!said.contains(line), "the key ring is on the screen");
    }
    assert!(!said.contains(SECRET));
    (out.status.success(), said)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn bytes(hex: &str) -> Vec<u8> {
    let pairs = hex.as_bytes().chunks(2);
    pairs
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// Refusal R77. Until somebody names what is lost, a key ring that is the wrong one costs nothing.
#[tokio::test]
async fn a_wrong_key_ring_takes_nothing_out() {
    let (right, wrong) = (line(), line());
    let lost = Lost::with(&right, None).await;
    lost.run("UPDATE second_steps SET confirmed_at = now() WHERE id <> (SELECT min(id::text)::uuid FROM second_steps)")
        .await;
    let before = lost.all().await;
    let (right_name, other_name) = (name(&right), name(&wrong));

    let (good, said) = lost.says(&wrong, &["key-ring", "lost"]);
    assert!(!good && said.contains("[not_sure]"), "{said}");
    for part in [
        "Nothing in this database opens with this key ring",
        "wrong file",
        &format!("hk_ring_{right_name}"),
        &format!("This one has {other_name}"),
        "Authenticator apps of people: 6.",
        "Authenticator apps that somebody was only setting up: 1.",
        "Mail servers of organizations: 2",
        "enters both again: Organization a (org-a), Organization b (org-b).",
        "loses theirs: Wiki of Organization a (org-a), Wiki of Organization b (org-b).",
        // Right beside the command.
        &format!("if a line with hk_ring_{right_name} still exists anywhere, it opens all of this"),
        "Outside logins: ",
        "Apps in which Hallkeep looks after the accounts: 2",
        "The certificate that apps trust",
    ] {
        assert!(said.contains(part), "{part} is not in: {said}");
    }
    let whole = wrong.trim();
    for (named, code) in [
        (vec![other_name.as_str()], "[ring_key_not_named]"),
        (
            vec![right_name.as_str(), other_name.as_str()],
            "[ring_key_not_named]",
        ),
        (vec![whole], "[value_wrong]"),
    ] {
        let arguments = [&["key-ring", "lost"][..], &named, &["--yes"]].concat();
        let (good, said) = lost.says(&wrong, &arguments);
        assert!(!good && said.contains(code), "{said}");
        assert!(!said.contains(whole));
        // Or the next yes would be given without a look.
        assert!(named.contains(&right_name.as_str()) || !said.contains(&right_name));
    }
    let (good, said) = lost.says(&wrong, &["key-ring", "lost", "--json"]);
    let told: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert!(
        !good && told["code"] == "not_sure" && told["done"] == false,
        "{said}"
    );
    assert_eq!(told["ring_keys"], serde_json::json!([right_name]));
    assert_eq!(told["lost"]["second_step_begun"], 1);
    assert_eq!(
        told["to_enter_again"].as_array().unwrap().len(),
        6,
        "{said}"
    );
    let (good, said) = lost.says(&right, &["key-ring", "lost", "--json"]);
    let told: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert!(good && told["ring_keys"] == serde_json::json!([]), "{said}");
    // A yes names what is lost.
    assert!(!lost.says(&wrong, &["key-ring", "lost", "--yes"]).0);
    let (good, said) = lost.says(&right, &["key-ring", "lost"]);
    assert!(good && said.contains("No ring key is missing"), "{said}");
    assert_eq!(lost.all().await, before);

    let sure = ["key-ring", "lost", &right_name, "--yes"];
    // Behind a pooler it has another name, and an older one has none.
    let pooler = lost.connect_as("some pooler").await;
    let (good, said) = lost.says(&wrong, &sure);
    assert!(!good && said.contains("[database_in_use]"), "{said}");
    assert!(said.contains("some pooler"), "{said}");
    pooler.close().await.unwrap();
    assert_eq!(lost.all().await, before);

    // One that serves has the right one, and can be the last that has it.
    let _serves = lost.server.copy();
    let before = lost.opening(&ring(&right), None).await;
    for sure in [&sure[..], &["key-ring", "lost"]] {
        let (good, said) = lost.says(&wrong, sure);
        assert!(!good, "{said}");
        for part in [
            "hallkeep 0",
            "as the role postgres, from ",
            ", since 2",
            "HALLKEEP_KEY_RING_FILE",
            "do not stop it yet",
        ] {
            assert!(said.contains(part), "{part} is not in: {said}");
        }
    }
    assert_eq!(lost.opening(&ring(&right), None).await, before);
}

/// Refusal R77. Behind something that gives all connections one name, a copy that serves cannot be told from the
/// command's own connection.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_where_its_connection_has_another_name_on_the_way() {
    let (right, wrong) = (line(), line());
    let lost = Lost::with(&right, None).await;
    let before = lost.all().await;
    let database = &lost.server.database;
    let url = testing::all_by_one_name(&database.url()).await;
    let serves = testing::open(&url).await;
    serves.organizations().await.unwrap();
    for arguments in [
        &["key-ring", "lost"][..],
        &["key-ring", "lost", &name(&right), "--yes"],
    ] {
        let mut command = command(database, arguments);
        let command = command.env("HALLKEEP_DATABASE_URL", &url);
        let out = command.env(KeyRing::VARIABLE, &wrong).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(6), "{said}");
        assert!(said.contains("[database_through_pooler]"), "{said}");
    }
    assert_eq!(lost.all().await, before);
}

/// Refusal R77. Something is sealed between the look and the yes, which the yes does not name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_sealed_since_the_look_gives_all_of_it_up() {
    let (old, new, third) = (line(), line(), line());
    let lost = Lost::with(&old, None).await;
    let b = lost.b;
    lost.run(format!(
        "DELETE FROM saml_keys WHERE organization_id = '{b}'"
    ))
    .await;
    let place = |purpose| Place {
        purpose,
        owner: b,
        row: b,
    };
    let password = ring(&third).seal(&place(Purpose::MailPassword), SECRET.as_bytes());
    let organization = hallkeep_core::OrganizationId::from_uuid(b);
    let key = new_key(&ring(&old), organization, OffsetDateTime::now_utc()).unwrap();
    let certificate = hex(&key.certificate);
    let private_key = hex(&key.private_key.0);
    // By the lost one, where the change has no new key for SAML ready; and by a third ring key.
    for write in [
        format!(
            "INSERT INTO saml_keys
                (organization_id, id, signs, has_signed, since, certificate, ends_at, private_key)
            VALUES ('{b}', '{}', true, true, now(), decode('{certificate}', 'hex'),
                now() + interval '5 years', decode('{private_key}', 'hex'))",
            key.id
        ),
        format!(
            "UPDATE mail_settings SET password = decode('{}', 'hex') WHERE organization_id = '{b}'",
            hex(password.unwrap().as_bytes())
        ),
    ] {
        lost.leave().await;
        let mut psql = lost.connect_as("psql").await;
        psql.execute("BEGIN; LOCK TABLE signing_keys IN ROW EXCLUSIVE MODE")
            .await
            .unwrap();
        // A `psql` is no Hallkeep, so this one may stay.
        let sure = ["key-ring", "lost", &name(&old), "--yes"];
        let (good, said) = tokio::task::block_in_place(|| {
            std::thread::scope(|all| {
                let yes = all.spawn(|| lost.says(&new, &sure));
                tokio::runtime::Handle::current().block_on(async {
                    until(&mut psql, YES_FINDS_A_TABLE_HELD).await;
                    psql.execute(sqlx::AssertSqlSafe(write)).await.unwrap();
                    psql.execute("COMMIT").await.unwrap();
                });
                yes.join().unwrap()
            })
        });
        psql.close().await.unwrap();
        assert!(!good && said.contains("[changed_meanwhile]"), "{said}");
        let gone = "SELECT count(*) FROM audit_log WHERE kind = 'ring_key_lost'";
        assert_eq!(lost.value(gone).await, "0");
        let old = lost.opening(&ring(&old), Some(lost.a)).await;
        assert!(
            old.iter().all(|(_, opens, there)| opens == there),
            "{old:?}"
        );
        assert!(
            old.iter()
                .any(|(table, opens, _)| *table == "mail_settings" && *opens == 1)
        );
    }
}

/// Refusal R77. It waits until the yes is over, and then its key ring is the wrong one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hallkeep_that_starts_meanwhile_waits_and_looks_again() {
    let (old, new) = (line(), line());
    let mut lost = Lost::with(&old, None).await;
    // It stands still at its last step for as long as this says.
    lost.run(
        "CREATE FUNCTION public.stands() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
            IF NEW.kind = 'ring_key_lost' THEN PERFORM pg_advisory_xact_lock(53); END IF;
            RETURN NEW; END $$;
        CREATE TRIGGER stands BEFORE INSERT ON audit_log FOR EACH ROW EXECUTE FUNCTION public.stands()",
    )
    .await;
    lost.leave().await;
    let mut psql = lost.connect_as("psql").await;
    psql.execute("SELECT pg_advisory_lock(53)").await.unwrap();
    let mut yes = command(
        &lost.server.database,
        &["key-ring", "lost", &name(&old), "--yes"],
    );
    let yes = yes
        .env(KeyRing::VARIABLE, &new)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let yes = yes.spawn().unwrap();
    until(&mut psql, YES_STANDS_AT_ITS_LAST_STEP).await;
    let said = tokio::task::block_in_place(|| {
        std::thread::scope(|all| {
            let starts = all.spawn(|| lost.server.try_to_start());
            tokio::runtime::Handle::current().block_on(async {
                until(&mut psql, A_COPY_WAITS_AT_THE_SETUP).await;
                psql.execute("SELECT pg_advisory_unlock(53)").await.unwrap();
            });
            starts.join().unwrap()
        })
    });
    let yes = yes.wait_with_output().unwrap();
    assert!(
        yes.status.success(),
        "{}",
        String::from_utf8_lossy(&yes.stderr)
    );
    assert!(said.contains("[key_ring_wrong]"), "{said}");
}

/// Refusal R77. A look brings no database up to date, and an empty one stays empty.
#[tokio::test]
async fn a_database_that_is_not_up_to_date_is_left_as_it_is() {
    let database = TestDatabase::create().await;
    for arguments in [&["key-ring", "lost"][..], &["signing-key", "new"]] {
        let (good, said) = says(&database, &line(), arguments);
        assert!(!good && said.contains("[database_schema_older]"), "{said}");
    }
    let there = "SELECT count(*) FROM information_schema.schemata WHERE schema_name = 'hallkeep'";
    assert_eq!(database.value(there).await, "0");
}

#[tokio::test]
async fn a_lost_key_ring_is_given_up_and_hallkeep_goes_on_with_another() {
    let (old, new) = (line(), line());
    let mut lost = Lost::with(&old, None).await;
    let (a, b) = (lost.a, lost.b);
    // Also what an organization has that has ended and can be brought back.
    lost.run(format!(
        "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{b}', now())"
    ))
    .await;
    // One of them was only setting it up.
    lost.run("UPDATE second_steps SET confirmed_at = now() WHERE id <> (SELECT min(id::text)::uuid FROM second_steps)")
        .await;
    let steps: usize = lost
        .value("SELECT count(*) FROM second_steps")
        .await
        .parse()
        .unwrap();
    let old_name = name(&old);

    // It is stopped half way, at its last step.
    lost.run(
        "CREATE FUNCTION public.stops() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
            IF NEW.kind = 'ring_key_lost' AND NEW.organization_id IS NULL THEN RAISE EXCEPTION 'stopped'; END IF;
            RETURN NEW; END $$;
        CREATE TRIGGER stops BEFORE INSERT ON audit_log FOR EACH ROW EXECUTE FUNCTION public.stops()",
    )
    .await;
    let before = lost.all().await;
    let sure = ["key-ring", "lost", &old_name, "--yes"];
    assert!(!lost.alone(&new, &sure).await.0);
    assert_eq!(lost.all().await, before);
    lost.run("DROP TRIGGER stops ON audit_log").await;

    let (good, said) = lost.alone(&new, &sure).await;
    assert!(good && said.starts_with("Done."), "{said}");
    // Whatever is left opens with the new one, and nobody gets in with less than before.
    let left = lost.opening(&ring(&new), None).await;
    for (table, opens, there) in &left {
        assert_eq!(opens, there, "{table}");
    }
    let of = |table| left.iter().find(|one| one.0 == table).unwrap().2;
    assert_eq!(of("second_steps"), steps - 1);
    assert_eq!(of("provisioning"), 2);
    assert_eq!(of("saml_keys"), 2);
    for table in [
        "signing_keys",
        "jobs",
        "email_codes",
        "mail_settings",
        "approvals",
        "outside_secrets",
        "outside_begun",
    ] {
        assert_eq!(of(table), 0, "{table}");
    }
    assert_eq!(
        lost.value(
            "SELECT count(*) FROM mail_settings WHERE host = 'mail.example.com' AND login IS NULL"
        )
        .await,
        "2"
    );
    assert_eq!(
        lost.value("SELECT count(*) FROM provisioning WHERE stopped = 'token_refused'")
            .await,
        "2"
    );
    assert_eq!(
        lost.value("SELECT count(*) FROM approvals WHERE outdated_at IS NULL")
            .await,
        "0"
    );
    assert_eq!(
        lost.value("SELECT count(*) FROM key_ring_checks").await,
        "1"
    );

    let logged = "SELECT coalesce(string_agg(t::text, ';'), '') FROM audit_log t WHERE kind IN ('ring_key_lost', 'ring_key_added', 'saml_key_added', 'saml_key_ended')";
    let logged = lost.value(logged).await;
    assert!(logged.contains(&old_name));
    for secret in [SECRET, old.trim(), new.trim()] {
        assert!(!logged.contains(secret));
    }
    // Two starts wrote one each before this.
    let added = "SELECT count(*) FROM audit_log WHERE kind = 'ring_key_added'";
    assert_eq!(lost.value(added).await, "3");
    for id in [a, b] {
        let own = format!(
            "SELECT count(*) FROM audit_log WHERE kind = 'ring_key_lost' AND organization_id = '{id}'"
        );
        assert_eq!(lost.value(own).await, "1");
    }
    let (good, said) = lost.says(&new, &["key-ring", "lost"]);
    assert!(good && said.contains("No ring key is missing"), "{said}");

    // From now on the old one is the wrong one.
    assert!(lost.server.try_to_start().contains("key_ring_wrong"));
    lost.server.give_ring(&new);
    lost.server.start_again();
    assert_eq!(
        lost.value("SELECT count(*) FROM signing_keys WHERE state <> 'past'")
            .await,
        "1"
    );
}

/// One line is missing in the key ring, and what was sealed with the others goes on as it was.
#[tokio::test]
async fn only_what_was_sealed_with_the_lost_key_goes() {
    let (gone, kept) = (line(), line());
    let lost = Lost::with(&gone, Some(&kept)).await;
    let (a, b) = (lost.a, lost.b);
    // Its ring key is there, so nobody says of it that it is lost.
    lost.run(format!(
        "UPDATE outside_secrets SET sealed = set_byte(sealed, length(sealed) - 1, get_byte(sealed, length(sealed) - 1) # 1)
        WHERE organization_id = '{b}'"
    ))
    .await;
    let rows = async |table: &str, of: Uuid| {
        let rows = format!(
            "SELECT coalesce(string_agg(t::text, ';' ORDER BY t::text), '') FROM {table} t WHERE organization_id = '{of}'"
        );
        lost.value(rows).await
    };
    let tables = [
        "mail_settings",
        "approvals",
        "provisioning",
        "outside_secrets",
        "jobs",
    ];
    let mut before = Vec::new();
    for table in tables {
        before.push((rows(table, a).await, rows(table, b).await));
    }
    let gone_name = name(&gone);
    let (_, said) = lost.says(&kept, &["key-ring", "lost"]);
    assert!(said.contains("a line is missing in it"), "{said}");
    assert!(said.contains("Mail servers of organizations: 1"), "{said}");
    assert!(!said.contains(&name(&kept)), "{said}");

    let (good, said) = lost
        .alone(&kept, &["key-ring", "lost", &gone_name, "--yes", "--json"])
        .await;
    assert!(good, "{said}");
    let told: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(told["ring_keys"], serde_json::json!([gone_name]));
    assert_eq!(told["lost"]["mail_password"], 1);
    for (table, (of_a, of_b)) in tables.into_iter().zip(before) {
        assert_ne!(rows(table, a).await, of_a, "{table}");
        assert_eq!(rows(table, b).await, of_b, "{table}");
    }
    assert_eq!(told["others"]["outside_secret"], 1);
    for (table, opens, there) in lost.opening(&ring(&kept), None).await {
        let changed = usize::from(table == "outside_secrets");
        assert_eq!(opens + changed, there, "{table}");
    }
}

/// What a key beside the one that signs is good for, when either is lost.
#[tokio::test]
async fn a_key_for_saml_that_opens_takes_the_place_of_a_lost_one() {
    let (gone, kept) = (line(), line());
    let lost = Lost::with(&gone, Some(&kept)).await;
    let now = OffsetDateTime::now_utc();
    let signs = async |of: Uuid| {
        lost.value(format!("SELECT string_agg(id::text, ',') FROM saml_keys WHERE organization_id = '{of}' AND signs")).await
    };
    // In `a` the next one opens. In `b` the one that signs does, and the one beside it is lost.
    let (of_a, of_b) = (
        hallkeep_core::OrganizationId::from_uuid(lost.a),
        hallkeep_core::OrganizationId::from_uuid(lost.b),
    );
    let next = new_key(&ring(&kept), of_a, now).unwrap();
    let by = hallkeep_core::Acting::operator(of_a);
    lost.server
        .store
        .add_next_saml_key(&by, &next, now)
        .await
        .unwrap();
    let by = hallkeep_core::Acting::operator(of_b);
    let stays = new_key(&ring(&kept), of_b, now).unwrap();
    lost.server
        .store
        .add_next_saml_key(&by, &stays, now)
        .await
        .unwrap();
    lost.server
        .store
        .sign_with_saml_key(&by, stays.id, &hallkeep_core::SamlSignsFor::Every, now)
        .await
        .unwrap();

    let (_, said) = lost.says(&kept, &["key-ring", "lost"]);
    assert!(
        said.contains("signs with its other certificate for SAML"),
        "{said}"
    );
    assert!(!said.contains("gets a new certificate"), "{said}");
    let (good, said) = lost
        .alone(&kept, &["key-ring", "lost", &name(&gone), "--yes"])
        .await;
    assert!(good, "{said}");
    assert_eq!(signs(lost.a).await, next.id.to_string());
    assert_eq!(signs(lost.b).await, stays.id.to_string());
    assert_eq!(lost.value("SELECT count(*) FROM saml_keys").await, "2");
}

/// One beside it that no app could go over to, since it ran out or was changed, takes no place.
#[tokio::test]
async fn a_key_for_saml_that_is_of_no_use_is_not_gone_over_to() {
    let (gone, kept) = (line(), line());
    let lost = Lost::with(&gone, Some(&kept)).await;
    let now = OffsetDateTime::now_utc();
    for id in [lost.a, lost.b].map(hallkeep_core::OrganizationId::from_uuid) {
        let by = hallkeep_core::Acting::operator(id);
        let next = new_key(&ring(&kept), id, now).unwrap();
        let store = &lost.server.store;
        store.add_next_saml_key(&by, &next, now).await.unwrap();
    }
    lost.run(format!(
        "SET session_replication_role = replica;
        UPDATE saml_keys SET ends_at = now() WHERE organization_id = '{}' AND NOT signs;
        UPDATE saml_keys SET private_key = set_byte(private_key, length(private_key) - 1, get_byte(private_key, length(private_key) - 1) # 1)
            WHERE organization_id = '{}' AND NOT signs",
        lost.a, lost.b
    ))
    .await;
    let were = lost
        .value("SELECT string_agg(id::text, ',') FROM saml_keys")
        .await;
    let (good, said) = lost
        .alone(&kept, &["key-ring", "lost", &name(&gone), "--yes"])
        .await;
    assert!(good, "{said}");
    assert_eq!(
        said.matches("gets a new certificate for SAML").count(),
        2,
        "{said}"
    );
    let signs = lost
        .value("SELECT string_agg(id::text, ',') FROM saml_keys WHERE signs")
        .await;
    assert_eq!(signs.split(',').count(), 2);
    assert!(signs.split(',').all(|key| !were.contains(key)));
    // Those are not lost, so they stay as they are, as it says.
    assert_eq!(
        lost.value("SELECT count(*) FROM saml_keys WHERE NOT signs")
            .await,
        "2"
    );
    assert!(said.contains("1 more do not open"), "{said}");
}

/// A signing key whose row was changed goes, and no other. Hallkeep may be at work meanwhile.
#[tokio::test]
async fn a_signing_key_that_does_not_open_gives_way_to_a_new_one() {
    let right = line();
    let mut lost = Lost::with(&right, None).await;
    let keys = "SELECT coalesce(string_agg(id::text, ',' ORDER BY id), '') FROM signing_keys";
    let first = lost.value(keys).await;
    let (good, said) = lost.says(&right, &["signing-key", "new", "--yes"]);
    assert!(good && said.contains("nothing was changed"), "{said}");
    let (good, said) = lost.says(&line(), &["signing-key", "new", "--yes"]);
    assert!(!good && said.contains("[key_ring_wrong]"), "{said}");
    assert!(said.contains("hallkeep key-ring lost"), "{said}");
    assert_eq!(lost.value(keys).await, first);

    lost.server.start_again();
    lost.run("UPDATE signing_keys SET private_key = set_byte(private_key, length(private_key) - 1, get_byte(private_key, length(private_key) - 1) # 1)")
        .await;
    let (good, said) = lost.says(&right, &["signing-key", "new"]);
    assert!(!good && said.contains("[not_sure]"), "{said}");
    assert_eq!(lost.value(keys).await, first);
    let (good, said) = lost.says(&right, &["signing-key", "new", "--yes"]);
    assert!(good && said.starts_with("Done."), "{said}");
    assert!(!lost.value(keys).await.contains(&first));
    let removed = format!(
        "SELECT count(*) FROM audit_log WHERE kind = 'signing_key_removed' AND details::text LIKE '%{first}%'"
    );
    assert_eq!(lost.value(removed).await, "1");
    // The one that runs is not in the way of the next, which makes one at once.
    let _next = lost.server.copy();
    let second = lost.value(keys).await;
    assert!(!second.is_empty() && second != first);
    assert_eq!(lost.server.browser().get("/readyz").await.status, 200);
}

/// `docs/signing-key.md` says what to do when a key is lost for good. This gives every command in it, in turn.
#[tokio::test]
async fn the_guide_leads_from_a_lost_key_ring_to_a_new_signing_key() {
    let guide = include_str!("../../../docs/signing-key.md");
    let steps = guide.split("```sh\n").skip(1);
    let steps: Vec<_> = steps
        .map(|step| step.split("```").next().unwrap().trim())
        .collect();
    let right = line();
    let mut lost = Lost::with(&right, None).await;
    let key = "SELECT string_agg(id::text, ',') FROM signing_keys WHERE state <> 'past'";
    lost.run("UPDATE signing_keys SET private_key = 'changed'")
        .await;
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("key-ring");
    let file = file.to_str().unwrap();
    let mut given = 0;
    let mut give = |lost: &Lost, ring: Option<&str>, lead_on: bool| {
        let words = steps[given].replace("<ring key>", &name(&right));
        let words = words.replace("<file>", file);
        given += 1;
        let words: Vec<_> = words.split(' ').skip(1).collect();
        let mut command = command(&lost.server.database, &words);
        if let Some(ring) = ring {
            command.env(KeyRing::VARIABLE, ring);
        }
        let out = command.output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.success(), lead_on, "{words:?}: {said}");
        assert!(lead_on || said.contains("[not_sure]"), "{said}");
        // What it says to give next has the same key ring.
        let same = format!("--yes --key-ring-file {file}\"");
        assert!(lead_on || ring.is_some() || said.contains(&same), "{said}");
    };
    give(&lost, Some(&right), false);
    give(&lost, Some(&right), true);
    lost.server.start_again();
    lost.server.stop();
    let second = lost.value(key).await;

    give(&lost, None, true);
    give(&lost, None, false);
    lost.leave().await;
    give(&lost, None, true);
    assert_eq!(
        given,
        steps.len(),
        "a command in the guide that is not tried"
    );
    lost.server
        .give_ring(&std::fs::read_to_string(file).unwrap());
    lost.server.start_again();
    assert_ne!(lost.value(key).await, second);
}

/// A column of bytes that is new is named here: among what the command goes through, or as nothing sealed.
#[tokio::test]
async fn every_sealed_column_is_gone_through() {
    let database = TestDatabase::ready().await;
    let columns =
        "SELECT string_agg(table_name || '.' || column_name, ' ' ORDER BY table_name, column_name)
        FROM information_schema.columns WHERE table_schema = 'hallkeep' AND data_type = 'bytea'";
    let there = database.value(columns).await;
    let open: Vec<_> = there
        .split(' ')
        .filter(|column| *column != "key_ring_checks.sealed")
        .filter(|column| {
            !SEALED
                .iter()
                .any(|one| *column == format!("{}.{}", one.0, one.1))
        })
        .collect();
    assert_eq!(open, NOT_SEALED.split_whitespace().collect::<Vec<_>>());
    let (good, said) = run(&database, &["key-ring", "lost", "--help"]);
    assert!(good && said.contains("--yes"));
}

/// Hashes, pictures, certificates and the like.
const NOT_SEALED: &str = "
    _sqlx_migrations.checksum agent_sign_ins.access agent_sign_ins.code agent_sign_ins.refresh
    agent_sign_ins.refresh_before agent_sign_ins.salt approvals.link_hash approvals.request_hash auth_codes.hash
    created_once.request_hash customer_letters.address_mark customers_by_sign_up.address_hash
    email_codes.browser_hash first_steps.browser_hash front_checks.proxy_key_hash front_sessions.cookie_hash
    invitations.token_hash jobs.came_from keys.hash last_turns.came_from looks.picture looks.picture_dark
    moves.print oidc_connections.client_secret_hash outside_begun.browser_hash outside_begun.share
    outside_begun.state_hash outside_certificates.certificate outside_certificates.fingerprint
    outside_certificates.key_hash outside_known_keys.key_hash outside_logins.tried_with
    passkey_steps.browser_hash passkey_steps.share passkeys.credential_id pending_requests.browser_hash
    pending_requests.share pictures.hash pictures.png provisioning_previews.print recovery_links.browser_hash
    recovery_links.token_hash refresh_tokens.hash refresh_tokens.salt saml_keys.certificate saml_names.name
    saml_requests.hash saml_seen.assertion_hash second_steps.code_hash sessions.cookie_hash
    setup_links.token_hash told_addresses.address tries.what
";
