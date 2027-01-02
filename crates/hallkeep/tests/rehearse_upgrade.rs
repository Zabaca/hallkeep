//! An update as `docs/updating.md` has it for two copies behind a front, from an older version of the program to a newer
//! one, while people sign in, an admin changes things and an agent looks around: `scripts/rehearse-upgrade` builds the
//! older one and starts this. It prints what failed, how long people waited and how long each migration held the tables,
//! and is red when anybody failed.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;
#[path = "../src/mail/test_server.rs"]
mod test_server;
mod two_copies;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use hallkeep_store::testing::{TestDatabase, open};
use serde_json::{Value, json};
use support::listens::Listens;
use support::{Browser, ISSUER, PROGRAM, Server};
use test_server::{Answers, Security, TestServer};
use tokio::time::sleep;
use two_copies::{APP, Load, Running};

const HERE: &str = "/api/v1/organizations/northwind-dental";
/// So many sign in while nothing is changed, in each part.
const MEANWHILE: usize = 50;
/// So many are in the app all the time.
const AT_WORK: usize = 4;
/// What an agent looks through, as far as the older version has it.
const LISTS: [&str; 11] = [
    "people",
    "groups",
    "apps",
    "access",
    "invitations",
    "agents",
    "audit-log",
    "outside-logins",
    "keys",
    "approvals",
    "rules",
];

/// The file that Postgres has each table in. It is another once the table was written anew, and then whoever began to
/// read before that finds the table empty.
const FILES: &str = "SELECT json_object_agg(relname, pg_relation_filenode(oid)) FROM pg_class
    WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'";

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// Whoever looks after the organization, in a browser and through an agent.
struct Admin {
    owner: Browser,
    agent: Browser,
    app: Listens,
    lists: Vec<&'static str>,
}

impl Admin {
    /// What they do in a minute or so: each thing at the next copy.
    async fn looks_after(&mut self, load: &Load, round: usize) {
        let (owner, agent) = (&mut self.owner, &mut self.agent);
        let group = json!({ "name": format!("group-{round}"), "title": "A group" });
        let made = load.at(owner, "an admin changes", async |browser| {
            browser.post(&format!("{HERE}/groups"), &group).await
        });
        let made = made.await;
        assert_eq!(made.status, 201, "{}", made.body);
        let group = format!("{HERE}/groups/group-{round}");

        let address = format!("new{round}@example.com");
        let invited = load.at(agent, "an agent changes", async |browser| {
            let body = json!({ "address": address, "name": "Pat Lee" });
            browser.post(&format!("{HERE}/invitations"), &body).await
        });
        let invited = invited.await;
        assert_eq!(invited.status, 201, "{}", invited.body);
        let letter = load.letter(&address).await;
        let link = letter.lines().map(str::trim);
        let mut link = link.filter_map(|line| line.strip_prefix(ISSUER));
        let link = link.next().unwrap_or_else(|| panic!("{letter}"));
        let mut pat = owner.clone();
        pat.cookies.clear();
        let opened = load.at(&mut pat, "opens an invitation", async |browser| {
            browser.get(link).await
        });
        let opened = opened.await;
        assert_eq!(opened.status, 200, "{}", opened.body);

        // Somebody leaves who is in the app. It is told, and keeps nothing that works.
        let who = load.signs_in(&pat).await;
        let told = self.app.told.lock().unwrap().len();
        let leaves = format!("{HERE}/people/{}", self.membership(load, who.person).await);
        let left = load.at(&mut self.owner, "an admin ends a place", async |browser| {
            browser.delete(&leaves).await
        });
        let left = left.await;
        assert_eq!(left.status, 200, "{}", left.body);
        let refused = load.refreshes(&mut pat, &who.refresh).await;
        assert_eq!(refused.status, 400, "{}", refused.body);
        for looks in 0.. {
            if self.app.told.lock().unwrap().len() > told {
                break;
            }
            assert!(looks < 600, "the app is not told that they left");
            sleep(Duration::from_millis(50)).await;
        }

        let gone = load.at(&mut self.owner, "an admin changes", async |browser| {
            browser.delete(&group).await
        });
        let gone = gone.await;
        assert!(gone.status < 300, "{}", gone.body);
        for list in &self.lists {
            let list = format!("{HERE}/{list}");
            let read = load.at(&mut self.agent, "an agent reads", async |browser| {
                browser.get(&list).await
            });
            let read = read.await;
            assert_eq!(read.status, 200, "{list}: {}", read.body);
        }
    }

    /// By their address, as somebody finds them in the list.
    async fn membership(&mut self, load: &Load, person: usize) -> String {
        let list = format!("{HERE}/people?address=person{person}@example.com");
        let found = load.at(&mut self.agent, "an agent reads", async |browser| {
            browser.get(&list).await
        });
        let found = found.await;
        assert_eq!(found.status, 200, "{}", found.body);
        let id = &found.json()["items"][0]["id"];
        id.as_str().unwrap().to_owned()
    }
}

/// Somebody works in the app, which asks for new tokens without a pause. So however short a time nobody is answered,
/// it is seen.
async fn works_in_the_app(load: &Load, mut browser: Browser) {
    let who = load.signs_in(&browser).await;
    let mut token = who.refresh;
    while !load.is_over.load(Ordering::Relaxed) {
        let again = load.refreshes(&mut browser, &token).await;
        assert_eq!(again.status, 200, "person{}: {}", who.person, again.body);
        again.json()["refresh_token"]
            .as_str()
            .unwrap()
            .clone_into(&mut token);
        sleep(Duration::from_millis(20)).await;
    }
}

/// Entries of the log from before, which a migration may have to read: somebody's address was changed, again and again.
async fn fill_the_log(server: &Server, entries: usize) {
    let fill = format!(
        r#"INSERT INTO audit_log (id, organization_id, at, kind, actor, details)
            SELECT gen_random_uuid(), m.organization_id, now() - n * interval '1 minute', 'member_changed', 'operator',
                jsonb_build_object('kind', 'member_changed',
                    'member', jsonb_build_object('id', m.id, 'name', m.name),
                    'changes', jsonb_build_array(jsonb_build_object('field', 'address',
                        'from', 'before' || n || '@example.com', 'to', m.address)))
            FROM generate_series(1, {entries}) n
            JOIN memberships m ON m.id = md5('m' || n % 4000)::uuid;
        ANALYZE"#
    );
    server.database.run(fill).await;
}

/// The times of one kind of request in one part, the longest last.
fn told(times: &[Duration]) -> String {
    let at = |share: usize| times[(times.len() - 1) * share / 100].as_millis();
    format!(
        "{:>6} {:>7} {:>7} {:>7}",
        times.len(),
        at(50),
        at(99),
        at(100)
    )
}

/// What people noticed between one moment and the next.
fn tell(load: &Load, parts: &[(&str, Instant)]) {
    let asked = load.asked.lock().unwrap();
    let failed = load.failed.lock().unwrap();
    for (at, (part, begins)) in parts.iter().enumerate() {
        let ends = parts.get(at + 1).map(|(_, ends)| *ends);
        let is_in =
            |from: Instant, until: Instant| until >= *begins && ends.is_none_or(|ends| from < ends);
        let mut kinds = BTreeMap::<&str, Vec<Duration>>::new();
        for one in asked.iter().filter(|one| is_in(one.at, one.at + one.took)) {
            kinds.entry(one.what).or_default().push(one.took);
        }
        let took = ends.unwrap_or_else(Instant::now) - *begins;
        println!("\n== {part}, {:.1} s", took.as_secs_f32());
        println!(
            "  {:<28}{:>6} {:>7} {:>7} {:>7}",
            "ms", "times", "usual", "99%", "longest"
        );
        for (what, mut times) in kinds {
            times.sort();
            println!("  {what:<28}{}", told(&times));
        }
        let failed = failed.iter().filter(|(when, _)| is_in(*when, *when));
        let failed: Vec<_> = failed.collect();
        println!("  failed: {}", failed.len());
        for (_, why) in failed.iter().take(5) {
            println!("    {}", why.chars().take(600).collect::<String>());
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "scripts/rehearse-upgrade builds the older version for it"]
async fn an_update_while_people_sign_in() {
    let old = setting("HALLKEEP_REHEARSE_OLD").expect("run scripts/rehearse-upgrade");
    let new = setting("HALLKEEP_REHEARSE_NEW").unwrap_or_else(|| PROGRAM.to_owned());
    let entries =
        setting("HALLKEEP_REHEARSE_ENTRIES").map_or(100_000, |said| said.parse().unwrap());

    let mail = TestServer::start(Security::None, Answers::default()).await;
    let elsewhere = TestDatabase::create().await;
    let store = open(&elsewhere.url()).await;
    let database = TestDatabase::create().await;
    let server = Server::of_version(&old, database, store, mail.port);
    let mut running = Running::start(server, mail, true).await;
    let app = Listens::start();
    let tells = format!(
        "UPDATE oidc_connections SET tell_sign_out_address = '{}' WHERE app_id = '{APP}'",
        app.address
    );
    running.server.database.run(tells).await;
    fill_the_log(&running.server, entries).await;
    let (good, said) = running.server.run(&["key", "create", "--owner", "--json"]);
    assert!(good, "{said}");
    let key: Value = serde_json::from_str(&said).unwrap();
    let bearer = format!("Bearer {}", key["secret"].as_str().unwrap());
    let mut agent = running.server.browser().with("authorization", &bearer);
    running.copies[0].base.clone_into(&mut agent.base);
    let mut lists = Vec::new();
    for list in LISTS {
        if agent.get(&format!("{HERE}/{list}")).await.code() != "route_not_found" {
            lists.push(list);
        }
    }
    let admin = Admin {
        owner: running.owner.clone(),
        agent,
        app,
        lists,
    };
    let load = running.load.clone();
    running.work.spawn(async move {
        let who = Arc::new(tokio::sync::Mutex::new(admin));
        for round in 0.. {
            if load.is_over.load(Ordering::Relaxed) {
                break;
            }
            let (load_now, who) = (load.clone(), who.clone());
            let round = async move { who.lock().await.looks_after(&load_now, round).await };
            if let Err(error) = tokio::spawn(round).await {
                load.fails(error);
            }
            sleep(Duration::from_secs(1)).await;
        }
    });
    for _ in 0..AT_WORK {
        let (load, browser) = (running.load.clone(), running.server.browser());
        running.work.spawn(async move {
            while !load.is_over.load(Ordering::Relaxed) {
                let (load_now, browser) = (load.clone(), browser.clone());
                let works = async move { works_in_the_app(&load_now, browser).await };
                if let Err(error) = tokio::spawn(works).await {
                    load.fails(error);
                    sleep(Duration::from_secs(1)).await;
                }
            }
        });
    }
    let done = "SELECT max(version) FROM _sqlx_migrations";
    let before = running.value(done).await;
    let files: BTreeMap<String, String> =
        serde_json::from_str(&running.value(FILES).await).unwrap();

    let mut parts = vec![("Two copies of the old version", Instant::now())];
    running.so_many_more(MEANWHILE).await;

    parts.push(("One is stopped, and the new one starts", Instant::now()));
    running.take_one_out().await;
    running.server.program = new;
    let starts = Instant::now();
    let first = running.start_one();
    let took = starts.elapsed();
    parts.push(("The old one alone, on the newer database", Instant::now()));
    running.so_many_more(MEANWHILE).await;
    parts.push(("One old and one new", Instant::now()));
    running.put_in(first).await;
    running.so_many_more(MEANWHILE).await;

    // Whoever starts the old one anew by now is told that it is too late for that, and nothing is changed.
    let new = std::mem::replace(&mut running.server.program, old);
    let said = tokio::task::block_in_place(|| running.server.try_to_start());
    let is_newer = running.value(&format!("({done}) > {before}")).await == "true";
    assert_eq!(said.contains("[database_schema_newer]"), is_newer, "{said}");
    running.server.program = new;

    parts.push(("The other is changed too", Instant::now()));
    running.take_one_out().await;
    let second = running.start_one();
    running.put_in(second).await;
    parts.push(("Two copies of the new version", Instant::now()));
    running.so_many_more(MEANWHILE).await;
    running.ends().await;

    tell(&running.load, &parts);
    println!("\nThe new one had started after {} ms.", took.as_millis());
    let each = format!(
        "SELECT coalesce(string_agg(format('  %s ms  %s %s', lpad((execution_time / 1000000)::text, 6), lpad(version::text, 4, '0'),
            description), E'\\n' ORDER BY version), '  none') FROM _sqlx_migrations WHERE version > {before} OR installed_on >
            (SELECT max(installed_on) FROM _sqlx_migrations WHERE version = {before})"
    );
    println!(
        "Every table was held for all of these together:\n{}",
        running.value(&each).await
    );
    println!(
        "Told to try again, since a copy did as much as it could: {}",
        running.busy.load(Ordering::Relaxed)
    );
    let after: BTreeMap<String, String> =
        serde_json::from_str(&running.value(FILES).await).unwrap();
    let anew = files
        .iter()
        .filter(|(table, file)| after.get(*table) != Some(*file));
    let anew: Vec<_> = anew.map(|(table, _)| table.as_str()).collect();
    println!("Tables that were written anew: {}", anew.join(" "));
    let warned = running.server.warned();
    println!("What the copies warned of: {}", warned.len());
    for line in warned.iter().take(20) {
        println!("  {line}");
    }
    let failed = running.load.failed.lock().unwrap().len();
    // Or it would print all that the copies said.
    drop(running);
    assert_eq!(failed, 0, "so many failed");
}
