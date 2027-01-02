//! The worst days, done for real: `scripts/rehearse-loss` starts a Postgres for each and runs these. Each prints what
//! somebody sees, and is red when it is not so. The commands for the restore are those of `docs/backups.md`.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use std::collections::BTreeSet;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_store::Store;
use hallkeep_store::testing::{TestDatabase, open, until};
use serde_json::{Value, json};
use sqlx::{Connection, Executor, PgConnection};
use support::wiki::{code, code_in, connect, exchange, refresh};
use support::{Browser, ISSUER, Page, Passkey, Server, link_in, run};

const HERE: &str = "/api/v1/organizations/northwind-dental";
const GUIDE: &str = include_str!("../../../docs/backups.md");

fn setting(name: &str) -> String {
    let value = std::env::var(name);
    value.unwrap_or_else(|_| panic!("{name} is not set: run scripts/rehearse-loss"))
}

/// The commands under this heading of the guide, or its statements, as they stand there.
fn in_guide(heading: &str, kind: &str) -> Vec<String> {
    let (_, part) = GUIDE
        .split_once(&format!("\n## {heading}\n"))
        .unwrap_or_else(|| panic!("the guide has no part \"{heading}\""));
    let part = part.split("\n## ").next().unwrap();
    let mut found = Vec::new();
    let mut lines = part.lines();
    while let Some(line) = lines.next() {
        if line.trim() == format!("```{kind}") {
            let block = lines.by_ref().take_while(|line| line.trim() != "```");
            found.push(block.map(str::trim).collect::<Vec<_>>().join("\n"));
        }
    }
    assert!(!found.is_empty(), "nothing to type under \"{heading}\"");
    found
}

/// A machine with Postgres's commands, Hallkeep's, and a folder for the backup.
struct Machine {
    postgres: String,
    folder: std::path::PathBuf,
    url: String,
}

impl Machine {
    /// Types it in a shell where Postgres's own commands are those of its container.
    fn types(&self, lines: &str) -> (bool, String) {
        println!("  $ {}", lines.replace('\n', "\n  $ "));
        let commands = ["psql", "pg_dump", "pg_restore", "createdb", "dropdb"];
        let commands: String = commands
            .iter()
            .map(|name| {
                format!(
                    "{name}() {{ docker exec -i {} {name} \"$@\"; }}\n",
                    self.postgres
                )
            })
            .collect();
        let hallkeep = env!("CARGO_BIN_EXE_hallkeep");
        let script = format!("set -eu\n{commands}hallkeep() {{ {hallkeep} \"$@\"; }}\n{lines}");
        let done = Command::new("bash")
            .args(["-c", &script])
            .current_dir(&self.folder)
            .env("HALLKEEP_DATABASE_URL", &self.url)
            .output()
            .unwrap();
        let said = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        println!("    {}", said.trim_end().replace('\n', "\n    "));
        (done.status.success(), said)
    }

    fn good(&self, lines: &str) -> String {
        let (good, said) = self.types(lines);
        assert!(good, "{lines}\n{said}");
        said
    }
}

/// A connection to another database of the same server, as its superuser.
async fn superuser(server: &Server) -> PgConnection {
    let url = server.database.url().replace("/hallkeep", "/postgres");
    PgConnection::connect(&url).await.unwrap()
}

/// What this test itself has open, which whoever follows the guide has not.
async fn nobody_else_is_there(server: &Server) {
    let mut db = superuser(server).await;
    let end = "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = 'hallkeep'";
    db.execute(end).await.unwrap();
    db.close().await.unwrap();
}

/// A Hallkeep in the database `hallkeep`, which belongs to the login `hallkeep`, as the README has it made.
async fn start() -> Server {
    let postgres = setting("HALLKEEP_TEST_DATABASE_URL");
    let mut db = PgConnection::connect(&postgres).await.unwrap();
    db.execute("CREATE ROLE hallkeep LOGIN CREATEROLE")
        .await
        .unwrap();
    db.close().await.unwrap();
    let database = TestDatabase::create_called("hallkeep", "OWNER hallkeep").await;
    let url = as_login(&database, "hallkeep");
    let store: Store = open(&url).await;
    let mut server = Server::over(database, store);
    server.stop();
    server.settings.push(("HALLKEEP_DATABASE_URL", url.leak()));
    server.start_again();
    server
}

fn as_login(database: &TestDatabase, login: &str) -> String {
    database
        .url()
        .replace("//postgres@", &format!("//{login}@"))
}

/// Somebody else joins, by an invitation.
async fn joins(server: &Server, owner: &mut Browser) -> (Browser, Passkey, String) {
    let body = json!({ "address": "pat@example.com", "name": "Pat Lee" });
    let invited = owner.post(&format!("{HERE}/invitations"), &body).await;
    assert_eq!(invited.status, 201, "{}", invited.body);
    let invited = invited.json();
    let link = invited["link"].as_str().unwrap();
    let link = link.strip_prefix(ISSUER).unwrap().to_owned();
    let (mut browser, mut passkey) = (server.browser(), Passkey::new());
    let joined = browser.make(&link, json!({ "name": "Pat Lee" }), &mut passkey);
    let joined = joined.await;
    assert!(joined.status < 400, "{}", joined.body);
    let people = owner.get(&format!("{HERE}/people")).await.json();
    let people = people["items"].as_array().unwrap();
    let pat = people.iter().find(|one| one["name"] == "Pat Lee").unwrap();
    (browser, passkey, pat["id"].as_str().unwrap().to_owned())
}

async fn first_key(server: &Server) {
    let mut asks = server.browser();
    let since = Instant::now();
    while asks.get("/oauth/keys").await.status != 200 {
        assert!(since.elapsed() < Duration::from_secs(90), "no signing key");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
#[ignore = "scripts/rehearse-loss starts the Postgres for it"]
async fn lost_and_restored() {
    println!("\n== The database is lost, and restored from before some changes");
    let mut server = start().await;
    let (mut owner, mut passkey) = server.set_up().await;
    let (mut pat, mut pats_passkey, pats_id) = joins(&server, &mut owner).await;
    let app = connect(&server).await;
    let machine = Machine {
        postgres: setting("HALLKEEP_REHEARSE_POSTGRES"),
        folder: setting("HALLKEEP_REHEARSE_FOLDER").into(),
        url: as_login(&server.database, "hallkeep"),
    };

    // The role that copies, and that Hallkeep's own login cannot.
    for statements in in_guide("Make the role that copies", "sql") {
        server.database.run(statements).await;
    }
    let backup = in_guide("Make a backup", "sh").remove(0);
    let by_itself = backup.replace("hallkeep_backup@", "hallkeep@");
    let (good, said) = machine.types(&by_itself);
    assert!(!good && said.contains("row-level security"), "{said}");
    let (good, _) = machine.types(&by_itself.replace("--format", "--enable-row-security --format"));
    assert!(good);
    // The guide's own look at a backup finds that out.
    let check = in_guide("See that a backup is whole", "sh").remove(0);
    let empty = machine.good(&check);
    let numbers = empty
        .lines()
        .find(|line| line.contains(" | ") && line.contains(" 0 "));
    let numbers: Vec<_> = numbers.unwrap().split('|').map(str::trim).collect();
    assert_eq!(numbers, ["0", "0", ""], "{empty}");
    println!("-- made by the wrong role it has no rows, and the look at it says so");
    let rows = "pg_restore --data-only --table=person_emails --file=- <hallkeep.dump | grep -c @example.com || true";
    assert_eq!(
        machine.good(rows).trim(),
        "0",
        "it has rows now: the guide says it has none"
    );

    // What is alive when the backup is made.
    let used_later = code_in(&code(&mut pat, &app).await);
    let first = code_in(&code(&mut pat, &app).await);
    let tokens = exchange(&server, &app, &first).await.json();
    let refreshes = tokens["refresh_token"].as_str().unwrap().to_owned();
    let key = run(&server.database, &["key", "create", "--owner"]).1;
    let key = key
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("hk_key_"));
    let bearer = format!("Bearer {}", key.unwrap());
    machine.good(&backup);
    assert_eq!(machine.good(rows).trim(), "2");
    let whole = machine.good(&check);
    let numbers = whole.lines().find(|line| line.contains(" | 20"));
    let numbers: Vec<_> = numbers.unwrap().split('|').map(str::trim).collect();
    assert_eq!(numbers[..2], ["1", "2"], "{whole}");

    // What happened since.
    assert_eq!(exchange(&server, &app, &used_later).await.status, 200);
    let next = refresh(&server, &app, &refreshes).await;
    assert_eq!(next.status, 200, "{}", next.body);
    let mut since = server.browser();
    assert_eq!(since.sign_in("/sign-in", &mut passkey).await.status, 200);
    let gone = owner.delete(&format!("{HERE}/people/{pats_id}")).await;
    assert_eq!(gone.status, 200, "{}", gone.body);
    assert_eq!(refresh(&server, &app, &refreshes).await.status, 400);

    let says = in_guide("Say that it was restored", "sh");
    let (good, said) = machine.types(&says[1]);
    assert!(!good && said.contains("[database_in_use]"), "{said}");
    let copies = said
        .lines()
        .filter(|line| line.contains("as the role hallkeep, from "));
    let copies: Vec<_> = copies.collect();
    assert!(
        copies.len() == 1 && !copies[0].contains("does not say"),
        "{said}"
    );
    println!("-- refused while Hallkeep runs, which it names");

    println!("-- the bad day");
    server.stop();
    nobody_else_is_there(&server).await;
    for lines in in_guide("Restore", "sh") {
        machine.good(&lines);
    }
    let back =
        "SELECT count(*) FROM hallkeep.sessions s JOIN hallkeep.memberships m USING (person_id)
        WHERE m.name = 'Pat Lee' AND m.ended_at IS NULL AND s.revoked_at IS NULL";
    assert_eq!(server.database.value(back).await, "1");
    println!("-- Pat had left, and is a member with a session again");
    let lost = in_guide("After a restore", "sh").remove(0);
    let lost = machine.good(&lost.replace("TIME", "2020-01-01"));
    assert!(lost.contains("membership_ended"), "{lost}");
    println!("-- the lost database says so");
    nobody_else_is_there(&server).await;
    let (good, said) = machine.types(&says[0]);
    assert!(!good && said.contains("[not_sure]"), "{said}");
    let said = machine.good(&says[1]);
    assert!(said.contains("members in this backup: 2"), "{said}");
    assert!(!said.contains("hk_"), "it tells a secret");

    server.start_again();
    first_key(&server).await;
    let mut refused = vec![
        (
            "the code that was used",
            exchange(&server, &app, &used_later).await,
        ),
        (
            "the refresh token",
            refresh(&server, &app, &refreshes).await,
        ),
    ];
    for (what, browser) in [
        ("the owner's session", &mut owner),
        ("Pat's session", &mut pat),
        ("the session from after the backup", &mut since),
    ] {
        browser.base.clone_from(&server.base);
        refused.push((what, browser.get(HERE).await));
    }
    let mut agent = server.browser().with("authorization", &bearer);
    refused.push(("the agent's key", agent.get(HERE).await));
    for (what, page) in refused {
        println!("  {what}: {} {}", page.status, code_of(&page));
        assert!(matches!(page.status, 400 | 401), "{what}: {}", page.body);
    }

    // The command said that it cannot know this, and the guide has it looked at first.
    let mut again = server.browser();
    assert_eq!(again.sign_in("/sign-in", &mut passkey).await.status, 200);
    let gone = again.delete(&format!("{HERE}/people/{pats_id}")).await;
    assert_eq!(gone.status, 200, "{}", gone.body);
    let mut pat = server.browser();
    pat.sign_in("/sign-in", &mut pats_passkey).await;
    assert_ne!(pat.get(HERE).await.status, 200);
    println!(
        "  the owner signs in with their passkey and ends Pat's place again; Pat gets nowhere"
    );
}

fn code_of(page: &Page) -> String {
    let said: Value = serde_json::from_str(&page.body).unwrap_or_default();
    let code = said["code"].as_str().or(said["error"].as_str());
    code.unwrap_or("(a page)").to_owned()
}

/// Makes groups, one after the other, until there is no answer. Gives those that it was told are there.
async fn makes_groups(mut browser: Browser, who: usize, made: Arc<AtomicUsize>) -> Vec<String> {
    let mut told = Vec::new();
    for at in 0..10_000 {
        let name = format!("group-{who}-{at}");
        let body = json!({ "name": name, "title": "Made while it ends" });
        // `Browser` takes no answer for a fault of the test, and here it is what happens.
        let asked = tokio::spawn(async move {
            let page = browser.post(&format!("{HERE}/groups"), &body).await;
            (browser, page.status)
        });
        match asked.await {
            Ok((back, 201)) => {
                made.fetch_add(1, Ordering::SeqCst);
                told.push(name);
                browser = back;
            }
            Ok((_, status)) => panic!("{name}: {status}"),
            Err(_) => return told,
        }
    }
    panic!("it was never ended");
}

#[tokio::test]
#[ignore = "scripts/rehearse-loss starts the Postgres for it"]
async fn killed_as_it_writes() {
    println!("\n== One of two copies of Hallkeep is killed as it writes");
    let server = start().await;
    let (mut owner, _) = server.set_up().await;
    let copy = server.copy();
    let made = Arc::<AtomicUsize>::default();
    let writers = (0..8).map(|who| {
        let mut browser = owner.clone();
        browser.base.clone_from(&copy.base);
        tokio::spawn(makes_groups(browser, who, made.clone()))
    });
    let writers: Vec<_> = writers.collect();
    // One person may change something 120 times a minute.
    until("it writes", async || made.load(Ordering::SeqCst) >= 60).await;
    // Each writer is cut off in the middle, which is no fault of the test.
    std::panic::set_hook(Box::new(|_| {}));
    // By SIGKILL.
    drop(copy);
    let mut told = BTreeSet::new();
    for writer in writers {
        told.extend(writer.await.unwrap());
    }
    let _ = std::panic::take_hook();
    assert!(told.len() > 20, "it wrote only {} groups", told.len());

    // What was under way ends with its connection, which Postgres notices at once.
    let under_way = "SELECT count(*) FROM pg_stat_activity WHERE datname = 'hallkeep' AND xact_start IS NOT NULL
        AND pid <> pg_backend_pid() AND backend_type = 'client backend'";
    until("nothing is under way", async || {
        server.database.value(under_way).await == "0"
    })
    .await;
    let list = |sql: &str| {
        let all = format!("SELECT coalesce(json_agg(name), '[]') FROM ({sql}) s (name)");
        let all = server.database.value(all);
        async { serde_json::from_str::<BTreeSet<String>>(&all.await).unwrap() }
    };
    let there = list("SELECT name::text FROM hallkeep.groups WHERE name LIKE 'group-%'").await;
    let logged =
        "SELECT details #>> '{group,name}' FROM hallkeep.audit_log WHERE kind = 'group_added'";
    let logged = list(logged).await;
    let lost: Vec<_> = told.difference(&there).collect();
    assert!(
        lost.is_empty(),
        "told that these are there, and they are not: {lost:?}"
    );
    assert_eq!(
        there, logged,
        "a group without its entry, or an entry without its group"
    );
    println!(
        "  {} groups were said to be made, and each is there with its entry in the audit log",
        told.len()
    );
    println!(
        "  {} more are there whose answer never came, each with its entry too",
        there.len() - told.len()
    );
    let page = owner.get(HERE).await;
    assert_eq!(page.status, 200, "{}", page.body);
    println!("  the other copy goes on: {}", page.status);
}

/// Postgres has a clock that is five minutes ahead or behind. Hallkeep, whoever signs in and their app have another:
/// it is the same as if Hallkeep's were wrong and Postgres's right.
#[tokio::test]
#[ignore = "scripts/rehearse-loss starts the Postgres for it"]
async fn a_clock_is_wrong() {
    let by: i64 = setting("HALLKEEP_REHEARSE_CLOCK").parse().unwrap();
    println!("\n== The clock of Postgres is {by} seconds from that of Hallkeep");
    let server = start().await;
    let off = "SELECT round(extract(epoch FROM clock_timestamp()))::bigint";
    let off: i64 = server.database.value(off).await.parse().unwrap();
    let off = off - time::OffsetDateTime::now_utc().unix_timestamp();
    assert!((off - by).abs() <= 2, "the clock is {off} seconds off");

    let (mut owner, mut passkey) = server.set_up().await;
    let app = connect(&server).await;
    let mut again = server.browser();
    let page = again.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert_eq!(again.get(HERE).await.status, 200);
    println!("  signing in with a passkey works, and so does the console after it");
    let old = code_in(&code(&mut again, &app).await);
    let tokens = exchange(&server, &app, &code_in(&code(&mut again, &app).await)).await;
    assert_eq!(tokens.status, 200, "{}", tokens.body);
    let tokens = tokens.json();
    let refreshes = tokens["refresh_token"].as_str().unwrap();
    assert_eq!(refresh(&server, &app, refreshes).await.status, 200);
    let invited = json!({ "address": "pat@example.com" });
    let invited = owner.post(&format!("{HERE}/invitations"), &invited).await;
    let link = invited.json()["link"].as_str().unwrap().to_owned();
    let link = link.strip_prefix(ISSUER).unwrap();
    assert_eq!(server.browser().get(link).await.status, 200);
    let recovery = link_in(&run(&server.database, &["recover-owner"]).1).unwrap();
    assert_eq!(server.browser().get(&recovery).await.status, 200);
    println!("  codes, refresh tokens, invitations and links for recovery are good at once");

    // By the right clock, if Hallkeep's is the wrong one.
    let token = tokens["id_token"].as_str().unwrap();
    let claims = URL_SAFE_NO_PAD
        .decode(token.split('.').nth(1).unwrap())
        .unwrap();
    let claims: Value = serde_json::from_slice(&claims).unwrap();
    let right = time::OffsetDateTime::now_utc().unix_timestamp() + off;
    let (from, until) = (
        claims["iat"].as_i64().unwrap(),
        claims["exp"].as_i64().unwrap(),
    );
    if by > 0 {
        assert!(until <= right + 5, "{claims}");
        println!(
            "  where Hallkeep's clock is behind, its tokens have run out when an app gets them: nobody gets into the app"
        );
    } else {
        assert!(from >= right + 200, "{claims}");
        println!(
            "  where Hallkeep's clock is ahead, its tokens are from the future: an app that looks at that refuses them"
        );
    }

    // Refusal: a code is good for a minute, and not for five more.
    tokio::time::sleep(Duration::from_secs(62)).await;
    let late = exchange(&server, &app, &old).await;
    assert_eq!(
        (late.status, code_of(&late)),
        (400, "invalid_grant".to_owned())
    );
    println!("  a code that is older than a minute is refused, as ever");
}

#[tokio::test]
#[ignore = "scripts/rehearse-loss starts the Postgres for it"]
async fn the_disk_is_full() {
    println!("\n== The disk of Postgres is full");
    let postgres = setting("HALLKEEP_REHEARSE_POSTGRES");
    let inside = |line: &str| {
        let done = Command::new("docker")
            .args(["exec", &postgres, "sh", "-c", line])
            .output();
        String::from_utf8(done.unwrap().stdout).unwrap()
    };
    let server = start().await;
    let (mut owner, mut passkey) = server.set_up().await;
    inside("cat /dev/zero >/var/lib/postgresql/filler");
    let mut group = async |at: usize| {
        let body = json!({ "name": format!("group-{at}"), "title": "Made on a full disk" });
        owner.post(&format!("{HERE}/groups"), &body).await
    };
    let mut told = BTreeSet::new();
    let mut refused = None;
    // What fits into pages that are there already is still saved.
    for at in 0..100 {
        let made = group(at).await;
        if made.status != 201 {
            refused = Some(made);
            break;
        }
        told.insert(format!("group-{at}"));
    }
    let refused = refused.expect("the disk is full, and everything was saved");
    println!("  a change: {} {}", refused.status, code_of(&refused));
    assert_eq!(
        (refused.status, code_of(&refused)),
        (503, "database_unavailable".to_owned())
    );
    let log = server.logged().await;
    assert!(log.contains("the disk of the database is full"), "{log}");
    println!("  the log of Hallkeep says that the disk of the database is full");
    let names =
        "SELECT coalesce(json_agg(name), '[]') FROM hallkeep.groups WHERE name LIKE 'group-%'";
    let there: BTreeSet<String> =
        serde_json::from_str(&server.database.value(names).await).unwrap();
    assert_eq!(
        there, told,
        "what was refused is there, or what was said to be done is not"
    );

    inside("rm /var/lib/postgresql/filler");
    let since = Instant::now();
    loop {
        let made = group(1000).await;
        if made.status == 201 {
            break;
        }
        assert!(since.elapsed() < Duration::from_secs(60), "{}", made.body);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    println!("  there is room again: the same change is done, and nobody started anything again");
    let page = server.browser().sign_in("/sign-in", &mut passkey).await;
    assert_eq!(page.status, 200, "{}", page.body);
}
