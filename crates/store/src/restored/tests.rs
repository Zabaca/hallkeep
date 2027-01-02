use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

use hallkeep_core::{Acting, Organizations};
use sqlx::postgres::{PgConnectOptions, PgSslMode};
use sqlx::{ConnectOptions, Connection, PgConnection, PgPool};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::error::Error;
use crate::testing::{self, Fixture, TestLogin};

/// What becomes of a table's rows when a copy brings them back.
enum Becomes {
    /// Ends here. The query finds what would still let somebody in, or do something.
    Ends(&'static str),
    /// Only somebody who knows what happened since can judge it: `docs/backups.md` says how.
    LookedAt,
    /// Lets nobody in and takes nothing away from anybody. Why.
    Nothing(&'static str),
}
use Becomes::{Ends, LookedAt, Nothing};

const LOG: &str = "says what happened, and nothing rests on it";
const SHOWN: &str = "only for what a page shows, or what a letter says";
const COUNTS: &str = "holds somebody back for a while, and counts anew";
const ON_IT: &str = "is part of something else here, and of no use without it";
const ONCE: &str = "only keeps the same thing from being done twice";

/// Every table. A new one is red until somebody has thought about what a copy of it does.
const COMES_BACK: &[(&str, Becomes)] = &[
    ("access", LookedAt),
    ("access_lost", Nothing(SHOWN)),
    ("access_requests", LookedAt),
    ("accounts_once_known", Nothing(ONCE)),
    ("admissions", LookedAt),
    (
        "agent_sign_ins",
        Ends("SELECT FROM agent_sign_ins s JOIN keys k ON k.id = s.key_id WHERE k.ended_at IS NULL"),
    ),
    ("agents", LookedAt),
    ("agreements", Nothing(LOG)),
    ("app_access_taken", Nothing(ONCE)),
    ("app_accounts", LookedAt),
    ("app_offers", LookedAt),
    ("app_organizations", LookedAt),
    ("app_person_ids", Nothing("an app knows its people by it, as before")),
    ("app_sessions", Ends("SELECT FROM app_sessions WHERE ended_at IS NULL")),
    ("app_their_ids", Nothing("an app knows its customers by it, as before")),
    (
        "approvals",
        Ends("SELECT FROM approvals WHERE answered_at IS NULL AND outdated_at IS NULL OR request IS NOT NULL
            AND done_at IS NULL AND outdated_at IS NULL"),
    ),
    ("apps", LookedAt),
    ("apps_that_worked", Nothing(SHOWN)),
    ("asked_access", LookedAt),
    ("audit_log", Nothing(LOG)),
    ("audit_log_about", Nothing(LOG)),
    ("auth_codes", Ends("SELECT FROM auth_codes WHERE used_at IS NULL")),
    ("created_once", Nothing(ONCE)),
    ("customer_letters", Nothing(COUNTS)),
    ("customer_logins", Nothing(SHOWN)),
    ("customers_by_sign_up", Nothing(COUNTS)),
    ("departure_apps", Nothing(LOG)),
    ("departure_ticks", Nothing(LOG)),
    ("departures", Nothing(LOG)),
    ("domains", LookedAt),
    ("email_codes", Ends("SELECT FROM email_codes WHERE used_at IS NULL")),
    ("first_steps", Ends("SELECT FROM first_steps")),
    ("front_checks", LookedAt),
    (
        "front_sessions",
        Ends("SELECT FROM front_sessions f JOIN app_sessions s ON s.id = f.app_session_id WHERE s.ended_at IS NULL"),
    ),
    ("group_members", LookedAt),
    ("groups", LookedAt),
    ("invitation_groups", Nothing(ON_IT)),
    (
        "invitations",
        Ends("SELECT FROM invitations WHERE used_at IS NULL AND revoked_at IS NULL"),
    ),
    ("issuers", Nothing("is the address, which the program is given at its start")),
    (
        "jobs",
        // Who is told that somebody was signed out is told again, which takes nothing away.
        Ends("SELECT FROM jobs WHERE done_at IS NULL AND kind NOT LIKE 'end\\_sign\\_ins%'
            AND kind NOT IN ('tell_signed_out', 'pass_on_asking')"),
    ),
    ("kept_hosts", Nothing("keeps an address from somebody else for a while")),
    ("key_apps", Nothing(ON_IT)),
    ("key_ring_checks", Nothing("finds out whether the key ring is the right one")),
    ("keys", Ends("SELECT FROM keys WHERE ended_at IS NULL")),
    ("known_elsewhere", LookedAt),
    ("known_files", Nothing(SHOWN)),
    ("last_chosen", Nothing(SHOWN)),
    ("last_opened", Nothing(SHOWN)),
    ("last_told", Nothing(SHOWN)),
    ("last_turns", Nothing(COUNTS)),
    ("leaving_dates", LookedAt),
    ("log_to_read", Nothing(LOG)),
    ("looks", Nothing(SHOWN)),
    ("mail_settings", LookedAt),
    ("managed", Nothing(SHOWN)),
    ("membership_roles", LookedAt),
    ("memberships", LookedAt),
    ("moves", Ends("SELECT FROM moves")),
    ("named_in_files", Nothing(SHOWN)),
    ("named_in_plans", Nothing(SHOWN)),
    ("not_told", Nothing(SHOWN)),
    ("offers_taken_back", Nothing(SHOWN)),
    ("oidc_connections", LookedAt),
    ("organization_ends", LookedAt),
    ("organizations", LookedAt),
    ("outside_begun", Ends("SELECT FROM outside_begun")),
    ("outside_certificates", LookedAt),
    ("outside_editions", LookedAt),
    ("outside_known_keys", LookedAt),
    ("outside_logins", LookedAt),
    ("outside_people", LookedAt),
    ("outside_secrets", LookedAt),
    ("passkey_steps", Ends("SELECT FROM passkey_steps")),
    ("passkeys", LookedAt),
    ("passwords", LookedAt),
    ("pending_requests", Ends("SELECT FROM pending_requests")),
    ("people", LookedAt),
    ("person_emails", LookedAt),
    ("pictures", Nothing(SHOWN)),
    ("plans", Ends("SELECT FROM plans WHERE used_at IS NULL")),
    ("provisioning", Ends("SELECT FROM provisioning WHERE agreed_at IS NOT NULL")),
    ("provisioning_previews", Ends("SELECT FROM provisioning_previews")),
    ("provisioning_steps", Ends("SELECT FROM provisioning_steps")),
    ("recovery_links", Ends("SELECT FROM recovery_links WHERE used_at IS NULL")),
    (
        "refresh_tokens",
        Ends("SELECT FROM refresh_tokens WHERE revoked_at IS NULL"),
    ),
    ("removed_apps", Nothing(SHOWN)),
    ("roles", LookedAt),
    ("said_to_be_one", LookedAt),
    ("saml_addresses", LookedAt),
    ("saml_app_ids", Nothing("an app's own name for itself")),
    ("saml_apps_staying", LookedAt),
    ("saml_connections", LookedAt),
    ("saml_keys", LookedAt),
    ("saml_names", LookedAt),
    ("saml_other_accounts", Nothing(SHOWN)),
    ("saml_person_ids", LookedAt),
    ("saml_requests", Nothing(ONCE)),
    // An answer is taken only for a sign-in that was begun here, and all of those end.
    ("saml_seen", Nothing(ONCE)),
    (
        "second_steps",
        Ends("SELECT FROM second_steps WHERE kind = 'recovery_code' AND used_at IS NULL
            OR confirmed_at IS NOT NULL AND coalesce(last_step, 0) < extract(epoch FROM now() - interval '1 minute') / 30"),
    ),
    ("session_presence", Nothing(ON_IT)),
    ("session_proofs", Nothing(ON_IT)),
    ("sessions", Ends("SELECT FROM sessions WHERE revoked_at IS NULL")),
    ("setup_links", Ends("SELECT FROM setup_links WHERE used_at IS NULL")),
    ("sign_ups", LookedAt),
    ("signing_keys", Ends("SELECT FROM signing_keys WHERE state <> 'past'")),
    ("silent_lines", Nothing(COUNTS)),
    ("subjects", Nothing("an app knows its people by it, as before")),
    ("taken_accounts", LookedAt),
    ("told_addresses", Nothing(ONCE)),
    ("told_to_read", Nothing(SHOWN)),
    ("tries", Nothing(COUNTS)),
];

/// What the fixture leaves out, or has as over, and of which a copy can have some that are alive.
const ALSO_ALIVE: &str = "SET session_replication_role = replica;
    INSERT INTO second_steps (id, person_id, kind, code_hash)
        SELECT gen_random_uuid(), id, 'recovery_code', sha256(gen_random_uuid()::text::bytea) FROM people;
    UPDATE second_steps SET confirmed_at = now() WHERE kind = 'totp';
    UPDATE provisioning SET agreed_at = now(), stopped = NULL;
    UPDATE auth_codes SET used_at = NULL WHERE app_session_id IN (SELECT id FROM app_sessions WHERE ended_at IS NULL);
    UPDATE refresh_tokens SET revoked_at = NULL WHERE app_session_id IN (SELECT id FROM app_sessions WHERE ended_at IS NULL);
    UPDATE approvals SET answered_at = NULL, answered_by = NULL, approved = NULL, outdated_at = NULL, done_at = NULL,
        request = 'sealed';
    UPDATE plans SET used_at = NULL;
    INSERT INTO jobs (id, organization_id, kind, key)
        SELECT gen_random_uuid(), id, 'send_mail', gen_random_uuid() FROM organizations;";

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// The connection that a test keeps behind the walls is somebody else's too, so it is closed first.
async fn say(fixture: &Fixture, is_sure: bool) -> Restored {
    let kept = fixture.database.superuser().await;
    kept.close().await.unwrap();
    fixture.store.restored(is_sure, now()).await.unwrap()
}

async fn alive(fixture: &Fixture) -> Vec<(&'static str, i64)> {
    let mut found = Vec::new();
    for (table, becomes) in COMES_BACK {
        if let Ends(sql) = becomes {
            let many = fixture
                .database
                .value(format!("SELECT count(*) FROM ({sql}) alive"));
            found.push((*table, many.await.parse().unwrap()));
        }
    }
    found
}

#[tokio::test]
async fn every_table_is_thought_of() {
    let fixture = Fixture::create().await;
    let mut db = fixture.database.superuser().await;
    let sql = "SELECT tablename::text FROM pg_tables WHERE schemaname = 'hallkeep'
        AND tablename <> '_sqlx_migrations' ORDER BY 1";
    let there: Vec<String> = sqlx::query_scalar(sql).fetch_all(&mut db).await.unwrap();
    let listed: Vec<_> = COMES_BACK.iter().map(|(table, _)| *table).collect();
    assert_eq!(there, listed);
    let why = COMES_BACK.iter().filter_map(|(_, becomes)| match becomes {
        Nothing(why) => Some(why),
        Ends(_) | LookedAt => None,
    });
    assert!(why.into_iter().all(|why| !why.is_empty()));
}

#[tokio::test]
async fn nothing_that_a_copy_brought_back_is_alive_afterwards() {
    let fixture = Fixture::create().await;
    fixture.database.run(ALSO_ALIVE).await;
    let before = alive(&fixture).await;
    for (table, many) in &before {
        assert!(
            *many > 0,
            "nothing of {table} was alive, so this shows nothing"
        );
    }

    // It only counts first.
    let Restored::Would(would) = say(&fixture, false).await else {
        panic!("it was sure");
    };
    assert_eq!(alive(&fixture).await, before);

    let Restored::Now(did) = say(&fixture, true).await else {
        panic!("it did nothing");
    };
    assert_eq!(did, would);
    for (table, many) in alive(&fixture).await {
        assert_eq!(many, 0, "{table} is alive");
    }
    assert_eq!(did.organizations.len(), 2);
    assert_eq!(did.keys, 2);
    assert_eq!(did.signing_keys, 1);
    assert!(did.known_until.is_some());
    let entries =
        "SELECT count(DISTINCT organization_id) FROM audit_log WHERE kind = 'database_restored'";
    assert_eq!(fixture.database.value(entries).await, "2");
    // Refusal: neither is told how much there was in the other.
    let most =
        "SELECT max((details->>'keys')::int) FROM audit_log WHERE kind = 'database_restored'";
    assert_eq!(fixture.database.value(most).await, "1");
}

#[tokio::test]
async fn an_organization_that_has_ended_is_no_way_around_it() {
    let fixture = Fixture::create().await;
    fixture.database.run(ALSO_ALIVE).await;
    let operator = Acting::operator(fixture.a.organization);
    fixture
        .store
        .end_organization(&operator, "org-a")
        .await
        .unwrap();
    // As the copy has one whose end was taken back and came again: nothing of it was ended with it.
    fixture.database.run(ALSO_ALIVE).await;

    let Restored::Now(did) = say(&fixture, true).await else {
        panic!("it did nothing");
    };
    assert_eq!(did.ended.len(), 1);
    assert_eq!(did.organizations.len(), 1);
    for (table, many) in alive(&fixture).await {
        assert_eq!(many, 0, "{table} is alive");
    }
}

#[tokio::test]
async fn it_can_be_said_twice() {
    let fixture = Fixture::create().await;
    assert!(matches!(say(&fixture, true).await, Restored::Now(_)));
    let entries = "SELECT count(*) FROM audit_log";
    let written = fixture.database.value(entries).await;
    assert!(matches!(say(&fixture, true).await, Restored::Before(_)));
    assert!(matches!(say(&fixture, false).await, Restored::Before(_)));
    assert_eq!(fixture.database.value(entries).await, written);

    // Something happened since, though nothing is alive.
    let member = fixture.a.organization;
    let happened = format!(
        "INSERT INTO audit_log (id, organization_id, kind, actor, at)
        VALUES (gen_random_uuid(), '{member}', 'session_ended', 'system', now() + interval '1 second')"
    );
    fixture.database.run(happened).await;
    assert!(matches!(say(&fixture, false).await, Restored::Would(_)));

    // Something came to life since, as when the same copy was restored once more over this.
    let again = "SET session_replication_role = replica; UPDATE keys SET ended_at = NULL";
    fixture.database.run(again).await;
    let Restored::Now(did) = say(&fixture, true).await else {
        panic!("the keys are alive");
    };
    assert_eq!(did.keys, 2);
}

/// A connection of this login that calls itself so, and has asked something.
async fn connects(url: &str, name: &str) -> PgConnection {
    let options: PgConnectOptions = url.parse().unwrap();
    let options = options.application_name(name);
    options.connect().await.unwrap()
}

async fn in_the_way(fixture: &Fixture) -> Vec<Connected> {
    match say(fixture, false).await {
        Restored::InUse(others) => others,
        Restored::Would(_) => Vec::new(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn it_is_refused_while_anything_is_connected_that_could_serve() {
    let fixture = Fixture::create().await;
    let before = alive(&fixture).await;
    let url = fixture.database.url();
    let other = testing::open(&url).await;
    other.organizations().await.unwrap();
    let kept = fixture.database.superuser().await;
    kept.close().await.unwrap();
    let Restored::InUse(others) = fixture.store.restored(true, now()).await.unwrap() else {
        panic!("another copy is connected");
    };
    let one = others.first().unwrap();
    assert!(one.program.starts_with("hallkeep "), "{others:?}");
    assert_eq!(one.role, "postgres");
    assert!(one.came_from.is_some() && one.since.is_some(), "{one:?}");
    assert_eq!(alive(&fixture).await, before);
}

/// Stands between Hallkeep and Postgres, and gives every connection the same name on its way.
async fn all_by_one_name(url: &str) -> String {
    let straight: PgConnectOptions = url.parse().unwrap();
    let to = (straight.get_host().to_owned(), straight.get_port());
    let listens = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listens.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut from, _)) = listens.accept().await {
            let to = to.clone();
            tokio::spawn(async move {
                // The first that a connection says is its length, the version, and then names and values.
                let length = from.read_u32().await.unwrap();
                let mut says = vec![0; usize::try_from(length).unwrap() - 4];
                from.read_exact(&mut says).await.unwrap();
                let key = b"application_name\0";
                let at = says.windows(key.len()).position(|part| part == key);
                let name = says[at.unwrap() + key.len()..].iter_mut();
                name.take_while(|one| **one != 0)
                    .for_each(|one| *one = b'p');
                let mut there = TcpStream::connect(to).await.unwrap();
                there.write_u32(length).await.unwrap();
                there.write_all(&says).await.unwrap();
                let _ = copy_bidirectional(&mut from, &mut there).await;
            });
        }
    });
    let through = straight.host("127.0.0.1").port(port);
    let through = through.ssl_mode(PgSslMode::Disable);
    through.to_url_lossy().to_string()
}

/// Another copy has the same name then, and cannot be told from this one's own connections.
#[tokio::test]
async fn it_is_refused_where_its_connection_has_another_name_on_the_way() {
    let fixture = Fixture::create().await;
    let before = alive(&fixture).await;
    let kept = fixture.database.superuser().await;
    kept.close().await.unwrap();
    fixture.store.pool.close().await;
    let url = all_by_one_name(&fixture.database.url()).await;
    let (serves, says) = (testing::open(&url).await, testing::open(&url).await);
    serves.organizations().await.unwrap();
    for is_sure in [false, true] {
        let said = says.restored(is_sure, now()).await;
        assert_eq!(said, Err(Error::Renamed));
    }
    assert_eq!(alive(&fixture).await, before);
}

/// Whatever the address calls it, Postgres keeps the whole name that Hallkeep makes of it.
#[tokio::test]
async fn a_long_name_or_one_in_another_script_is_kept_on_the_way() {
    let fixture = Fixture::create().await;
    let kept = fixture.database.superuser().await;
    kept.close().await.unwrap();
    fixture.store.pool.close().await;
    let url = fixture.database.url();
    let and = if url.contains('?') { '&' } else { '?' };
    for name in ["%E3%83%AD".repeat(36), "a%20name%20".repeat(9)] {
        let store = testing::open(&format!("{url}{and}application_name={name}")).await;
        assert!(!store.own_name().starts_with("hallkeep"));
        let said = store.restored(false, now()).await;
        assert!(matches!(said, Ok(Restored::Would(_))), "{name}: {said:?}");
        store.pool.close().await;
    }
}

/// Whoever holds one of the tables that this writes, the log among them, is named and not waited for. A hold that
/// nobody can be named for is no reason to go on either.
#[tokio::test]
async fn whoever_holds_a_table_is_in_the_way() {
    let fixture = Fixture::create().await;
    let before = alive(&fixture).await;
    let kept = fixture.database.superuser().await;
    kept.close().await.unwrap();
    let mut holds = connects(&fixture.database.url(), "psql").await;
    let lock = "BEGIN; LOCK TABLE hallkeep.audit_log IN SHARE MODE";
    holds.execute(lock).await.unwrap();
    let Restored::InUse(others) = fixture.store.restored(true, now()).await.unwrap() else {
        panic!("somebody holds the log");
    };
    assert_eq!(others[0].program, "psql");
    holds.close().await.unwrap();

    // By the name of this very program, as another connection of its own.
    let own = "SELECT current_setting('application_name')";
    let own = fixture
        .store
        .in_organization(fixture.a.organization, |mut tx| async move {
            let own: String = sqlx::query_scalar(own).fetch_one(tx.connection()).await?;
            Ok((tx, own))
        });
    let mut holds = connects(&fixture.database.url(), &own.await.unwrap()).await;
    let lock = "BEGIN; LOCK TABLE hallkeep.keys IN SHARE MODE";
    holds.execute(lock).await.unwrap();
    let said = fixture.store.restored(true, now()).await;
    assert_eq!(said, Err(Error::Busy));
    holds.close().await.unwrap();
    assert_eq!(alive(&fixture).await, before);
}

/// A copy from before this had no name, and its login can be another that only switches to Hallkeep's role.
#[tokio::test]
async fn whatever_may_change_something_is_in_the_way_and_who_only_reads_is_not() {
    let fixture = Fixture::create().await;
    let (reads, serves) = (
        TestLogin::create("").await,
        TestLogin::create("NOINHERIT").await,
    );
    let roles = format!(
        "GRANT pg_read_all_data, pg_monitor TO {}; GRANT hallkeep_app TO {}",
        reads.name, serves.name
    );
    fixture.database.run(roles).await;
    let mut monitor = connects(&fixture.database.url_as(&reads), "a-monitor").await;
    let looks = connects(&fixture.database.url(), "psql").await;
    assert_eq!(in_the_way(&fixture).await, []);

    // It reads, and has not ended its transaction.
    let reading = "BEGIN; SELECT count(*) FROM hallkeep.sessions";
    monitor.execute(reading).await.unwrap();
    let others = in_the_way(&fixture).await;
    assert!(
        others.iter().any(|one| one.program == "a-monitor"),
        "{others:?}"
    );
    monitor.execute("COMMIT").await.unwrap();

    let old = connects(&fixture.database.url_as(&serves), "").await;
    let others = in_the_way(&fixture).await;
    let found: Vec<_> = others
        .iter()
        .map(|one| (&*one.role, &*one.program))
        .collect();
    assert_eq!(found, [(&*serves.name, "")]);
    for one in [monitor, looks, old] {
        one.close().await.unwrap();
    }
}

/// `comes` begins once the look at who is connected is over and before anything has ended for others.
async fn comes_meanwhile(comes: impl AsyncFn(&Fixture)) {
    let fixture = Fixture::create().await;
    let url = fixture.database.url();
    let kept = fixture.database.superuser().await;
    kept.close().await.unwrap();
    // Somebody is in the way of the last step for a while, and of nothing that is looked at before.
    let options: PgConnectOptions = url.parse().unwrap();
    let options = options.application_name("psql");
    let mut holds = options.connect().await.unwrap();
    let looks = PgPool::connect_lazy_with(options);
    let waiting = async || -> i64 {
        let sql = "SELECT count(*) FROM pg_stat_activity
            WHERE datname = current_database() AND wait_event_type = 'Lock'";
        sqlx::query_scalar(sql).fetch_one(&looks).await.unwrap()
    };
    let lock = "BEGIN; LOCK TABLE hallkeep.saml_keys IN ACCESS EXCLUSIVE MODE";
    holds.execute(lock).await.unwrap();
    let has_begun = AtomicBool::new(false);
    let says = async {
        let said = fixture.store.restored(true, now()).await.unwrap();
        assert!(matches!(said, Restored::Now(_)));
    };
    let starts = async {
        testing::until("it waits for the keys", async || waiting().await == 1).await;
        has_begun.store(true, SeqCst);
        comes(&fixture).await;
    };
    let goes = async {
        testing::until("the other starts", async || has_begun.load(SeqCst)).await;
        // It has all the time that it needs. When it does not wait, it is red by what it finds.
        let waits = testing::until("both wait", async || waiting().await == 2);
        let _ = tokio::time::timeout(Duration::from_secs(3), waits).await;
        holds.execute("COMMIT").await.unwrap();
    };
    tokio::join!(says, starts, goes);
}

const OPEN: &str = "SELECT count(*) FROM sessions WHERE revoked_at IS NULL";

/// Whoever starts Hallkeep a moment too early does not serve beside it.
#[tokio::test]
async fn a_copy_that_starts_meanwhile_waits_until_all_has_ended() {
    comes_meanwhile(async |fixture| {
        let _store = testing::open(&fixture.database.url()).await;
        assert_eq!(
            fixture.database.value(OPEN).await,
            "0",
            "it serves beside it"
        );
    })
    .await;
}

/// One that was never stopped, and had no connection left when the database was exchanged, connects again by itself.
#[tokio::test]
async fn a_copy_that_comes_back_meanwhile_reads_nothing_of_before() {
    comes_meanwhile(async |fixture| {
        assert_eq!(
            fixture.database.value(OPEN).await,
            "0",
            "it read what was alive"
        );
    })
    .await;
}

/// Keys are looked up at one moment, which is not from before the wait.
#[tokio::test]
async fn a_key_that_is_looked_up_meanwhile_is_over() {
    comes_meanwhile(async |fixture| {
        let organization = fixture.a.organization;
        let live = "SELECT count(*) FROM keys WHERE organization_id = $1 AND ended_at IS NULL";
        let found = fixture
            .store
            .at_one_moment(organization, |mut tx| async move {
                let own = tx.organization();
                let live = sqlx::query_scalar(live).bind(own);
                let live: i64 = live.fetch_one(tx.connection()).await?;
                Ok((tx, live))
            });
        assert_eq!(found.await.unwrap(), 0, "it read a key that was alive");
    })
    .await;
}

/// The role of `docs/backups.md` sees every organization at once. A program that ran as it would have no walls.
#[tokio::test]
async fn hallkeep_does_not_run_as_the_role_that_copies() {
    let fixture = Fixture::create().await;
    let login = TestLogin::create("BYPASSRLS").await;
    let may_read = format!("GRANT pg_read_all_data TO {}", login.name);
    fixture.database.run(may_read).await;
    let url = fixture.database.url_as(&login);
    let error = crate::Store::open(&url).await.err().expect("it was let in");
    assert_eq!(error.code(), "database_role_skips_walls");
    let pool = PgPool::connect(&url).await.unwrap();
    let write = sqlx::query("DELETE FROM hallkeep.sessions")
        .execute(&pool)
        .await;
    assert!(write.is_err(), "it can write");
}
