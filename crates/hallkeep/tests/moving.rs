//! Moving in from an authentik with the real program (ticket 36d): an owner is asked, says yes, and whoever still is
//! as they read is brought.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use hallkeep_core::MoveList;
use hallkeep_keys::{Totp, text_print};
use hallkeep_store::testing::until;
use serde_json::{Value, json};
use sqlx::Executor;
use support::authentik::{ItsDatabase, an_app_is_told_of, an_authentik};
use support::{Browser, Passkey, Server};
use time::OffsetDateTime;
use uuid::Uuid;

/// With the password of this hash.
const PASSWORD: &str = "correct horse battery staple";
const HASH: &str =
    "pbkdf2_sha256$1000000$Jm2sQ0dVbT7xYp4cRk9LwA$LCIqolhHUvuyW9ecXmNkmXeMiTXI+sttKJPOtTUlcnk=";
const SET_AT: &str = "2026-01-05T09:00:00Z";

fn person(number: u64, name: &str) -> Value {
    json!({
        "pk": number, "uuid": Uuid::from_u128(u128::from(number)), "uid": format!("hash-{number}"),
        "username": format!("login{number}"), "name": name, "email": format!("person{number}@example.com"),
        "is_active": true, "date_joined": "2020-01-01T09:00:00Z", "password_change_date": SET_AT,
        "type": "internal", "groups": [Uuid::from_u128(2)], "attributes": {},
    })
}

/// Hallkeep with its owner, and an authentik beside it.
struct Move {
    server: Server,
    owner: (Browser, Passkey),
    people: Arc<Mutex<Value>>,
    authentik: String,
    its: ItsDatabase,
}

impl Move {
    async fn of(all: Vec<Value>) -> Self {
        let its = ItsDatabase::create().await;
        for one in &all {
            let number = one["pk"].as_u64().unwrap();
            its.password(number, HASH, SET_AT).await;
            if one["has_digits"] == true {
                its.digits(number, ItsDatabase::KEY).await;
            }
        }
        let people = Arc::new(Mutex::new(json!(all)));
        let server = Server::start().await;
        Self {
            owner: server.set_up().await,
            server,
            authentik: an_authentik(people.clone()).await,
            people,
            its,
        }
    }

    fn command(&self, more: &str) -> Command {
        let typed = format!(
            "import authentik people {} --authentik-database {} --organization northwind-dental {more}",
            self.authentik,
            self.its.address()
        );
        let typed: Vec<_> = typed.split_whitespace().collect();
        let mut command = support::command(&self.server.database, &typed);
        command
            .env("AUTHENTIK_TOKEN", "open-sesame")
            .env("AUTHENTIK_DATABASE_PASSWORD", ItsDatabase::PASSWORD)
            .env("HALLKEEP_KEY_RING", self.server.ring());
        command
    }

    fn types(&self, more: &str) -> (i32, String) {
        let done = self.command(more).output().unwrap();
        let said = [done.stdout, done.stderr].map(|said| String::from_utf8(said).unwrap());
        let said = said.concat();
        println!("$ ... people {more}\n{said}\n");
        for never in [
            PASSWORD,
            HASH,
            "open-sesame",
            ItsDatabase::PASSWORD,
            "3132333435",
        ] {
            assert!(!said.contains(never), "{said}");
        }
        (done.status.code().unwrap(), said)
    }

    /// The id of a page that was made, and its path.
    fn asks(&self) -> (String, String) {
        let (exit, said) = self.types("--json");
        assert_eq!(exit, 0, "{said}");
        let asked: Value = serde_json::from_str(&said).unwrap();
        let link = asked["link"].as_str().unwrap();
        let path = link[link.find("/moves/").unwrap()..].to_owned();
        (asked["move"].as_str().unwrap().to_owned(), path)
    }

    async fn says_yes(&mut self, path: &str) {
        let (browser, _) = &mut self.owner;
        let page = browser.get(path).await;
        let seen = support::field(&page.body, "seen");
        let sent = format!("form={}&seen={seen}", page.form_token());
        browser.submit(path, sent).await;
        let page = browser.get(path).await;
        assert!(page.body.contains("said yes just now"), "{}", page.body);
    }

    async fn agreed(&mut self) -> String {
        let (id, path) = self.asks();
        self.says_yes(&path).await;
        id
    }

    fn brings(&self, id: &str, more: &str) -> Value {
        let (exit, said) = self.types(&format!("--move {id} --json {more}"));
        assert_eq!(exit, 0, "{said}");
        serde_json::from_str(&said).unwrap()
    }

    /// A key of an owner, for whoever types commands elsewhere than at the machine.
    async fn key(&self) -> String {
        let alone = "UPDATE organizations SET agents_need_approval = false";
        self.server.database.run(alone).await;
        let (_, said) = support::run(&self.server.database, &["key", "create", "--owner"]);
        let mut lines = said.lines().map(str::trim);
        let key = lines.find(|line| line.starts_with("hk_key_"));
        key.unwrap().to_owned()
    }

    fn types_elsewhere(&self, key: &str, words: &[&str]) -> String {
        let (exit, said, error) = self.tries_elsewhere(key, words);
        assert_eq!((exit, &*error), (0, ""), "{said}");
        said
    }

    /// With what it ends, its answer and what went wrong.
    fn tries_elsewhere(&self, key: &str, words: &[&str]) -> (i32, String, String) {
        let mut command = support::command(&self.server.database, words);
        command
            .env("HALLKEEP_SERVER", &self.server.base)
            .env("AUTHENTIK_TOKEN", "open-sesame");
        let done = command.env("HALLKEEP_KEY", key).output().unwrap();
        let [said, error] = [done.stdout, done.stderr].map(|said| String::from_utf8(said).unwrap());
        (done.status.code().unwrap(), said, error)
    }

    /// Whether the app is to be switched, for people and for programs, which are told the same.
    fn checks(&self, key: &str, app: &str) -> (i32, String, Value) {
        let check = ["import", "authentik", "check", &self.authentik, app];
        // The group "Clinic" is "clinic" here.
        let typed = [&check[..], &["--noted", "groups"]].concat();
        let (exit, said, error) = self.tries_elsewhere(key, &typed);
        assert_eq!(error, "");
        let (again, answer, error) = self.tries_elsewhere(key, &[&typed[..], &["--json"]].concat());
        assert_eq!((again, &*error), (exit, ""));
        println!("$ ... check {app}\n{said}\n(ends with {exit})\n");
        let answer: Value = serde_json::from_str(&answer).unwrap();
        // No id gets out by this.
        for id in ["hash-", "kept_id"] {
            assert!(
                !said.contains(id) && !answer.to_string().contains(id),
                "{said}"
            );
        }
        (exit, said, answer["apps"][0].clone())
    }

    /// The files of the groups and of the app are planned and applied as they were written.
    async fn applies(&self, folder: &Path) {
        let key = self.key().await;
        for file in ["groups.toml", "app-wiki.toml"] {
            let file = folder.join(file).display().to_string();
            let planned = self.types_elsewhere(&key, &["plan", &file]);
            if planned.contains("There is nothing to change") {
                continue;
            }
            let plan = planned.trim().rsplit(' ').next().unwrap();
            self.types_elsewhere(&key, &["apply", plan]);
        }
    }

    async fn value(&self, sql: &str) -> String {
        self.server.database.value(sql).await
    }

    /// Whoever comes third is held up for some seconds, halfway into the database.
    async fn slow_third(&self) {
        let third = Uuid::from_u128(3);
        self.server
            .database
            .run(format!(
                "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS
                    $$ BEGIN PERFORM pg_sleep(5); RETURN NEW; END $$;
                CREATE TRIGGER slow BEFORE INSERT ON known_elsewhere FOR EACH ROW
                    WHEN (NEW.id_there = '{third}') EXECUTE FUNCTION slow();"
            ))
            .await;
    }

    async fn is_slow(&self) {
        until("somebody is held up", async || {
            self.value(SLEEPS).await == "1"
        })
        .await;
    }

    /// They open the app as a member of this organization, and it gets a code.
    async fn opens_from(&self, browser: &mut Browser, organization: &str) {
        let of = format!("SELECT id FROM organizations WHERE name = '{organization}'");
        let of = self.value(&of).await;
        let about = "SELECT client_id || ' ' || redirect_addresses[1] FROM oidc_connections";
        let about = self.value(about).await;
        let (client, back) = about.split_once(' ').unwrap();
        let asks = format!(
            "/oauth/authorize?client_id={client}&redirect_uri={back}&response_type=code&scope=openid%20profile\
            &state=s&nonce=n&organization={of}&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM\
            &code_challenge_method=S256"
        );
        let mut page = browser.get(&asks).await;
        if let Some((_, on)) = page.header("location").split_once("/address?") {
            let on = on.to_owned();
            let form = browser.get(&format!("/address?{on}")).await.form_token();
            let not_now = format!("/address/not-now?{on}");
            let not_now = browser.send_in(&not_now, &form, &[]).await;
            page = browser.get(&not_now.onward()).await;
        }
        assert!(page.header("location").contains("code="), "{}", page.body);
    }

    /// Not by who sleeps: Postgres wakes everybody for a moment when any database goes, and whoever sleeps on is
    /// then not seen to.
    async fn nobody_works(&self) {
        until("what was held up is over", async || {
            self.value(WORKS).await == "0"
        })
        .await;
    }
}

const SLEEPS: &str = "SELECT count(*) FROM pg_stat_activity
    WHERE datname = current_database() AND wait_event = 'PgSleep'";
/// The lock is `hallkeep` as a number, which whoever opens the database takes first.
const SET_UP_ELSEWHERE: &str = "BEGIN; SELECT pg_advisory_xact_lock(7521412065599513968)";
const WAITS_TO_SET_UP: &str = "SELECT count(*) FROM pg_stat_activity
    WHERE datname = current_database() AND wait_event = 'advisory'";
const WORKS: &str = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()
    AND state <> 'idle' AND pid <> pg_backend_pid()";
/// Of each: a member, a person, who they were there, and a password.
const WHOLE: &str =
    "SELECT concat_ws(' ', count(*), count(DISTINCT m.person_id), count(DISTINCT k.id_there),
        count(p.person_id), count(DISTINCT m.address))
    FROM memberships m JOIN known_elsewhere k ON k.membership_id = m.id
    LEFT JOIN passwords p ON p.person_id = m.person_id";
/// Of anybody there is nothing halfway.
const HALF: &str = "SELECT (SELECT count(*) FROM people) - (SELECT count(*) FROM memberships)";

fn names(all: &Value) -> Vec<(&str, &str)> {
    let all = all.as_array().unwrap().iter();
    all.map(|one| (one["name"].as_str().unwrap(), one["code"].as_str().unwrap()))
        .collect()
}

/// Refusal R41: whoever is not as the owner read them any more is left out, by name, and nobody comes with a
/// password that was set since. Whoever is, signs in with what they had there.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_still_is_as_the_owner_read_them_comes_with_what_they_had() {
    let mut kim = person(3, "Kim Aziz");
    kim["has_digits"] = json!(true);
    let all = [
        person(1, "Same Alone"),
        person(2, "New Password"),
        kim,
        person(4, "New Address"),
        person(5, "New Name"),
        person(6, "Gone Since"),
        person(7, "Writes Address"),
        person(8, "Locked Since"),
    ];
    let mut there = Move::of(all.to_vec()).await;
    let (id, path) = there.asks();
    let with = format!("--move {id}");
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    for (more, exit, code) in [
        (with.as_str(), 8, "move_not_agreed"),
        (
            "--move 019b5e0c-6b1f-7c52-8a43-0d6f1c2b7e90",
            5,
            "move_not_there",
        ),
        ("--move nothing", 5, "move_not_there"),
        ("--move 1 --let-past sign-in", 2, "--let-past"),
        ("--into somewhere", 2, "--move"),
    ] {
        let (is, said) = there.types(more);
        assert!(is == exit && said.contains(code), "{is} {said}");
    }
    there.says_yes(&path).await;
    // Without its database everybody would come without a password, and by another authentik's the wrong ones.
    for (typed, code) in [
        (there.authentik.clone(), "authentik_database_not_given"),
        ("http://127.0.0.1:1".to_owned(), "move_from_elsewhere"),
    ] {
        let typed = ["import", "authentik", "people", &typed, "--move", &id];
        let mut command = support::command(&there.server.database, &typed);
        command.env("AUTHENTIK_TOKEN", "open-sesame");
        let done = command
            .env("HALLKEEP_KEY_RING", there.server.ring())
            .output();
        let done = done.unwrap();
        let said = String::from_utf8(done.stderr).unwrap();
        assert!(
            done.status.code() == Some(2) && said.contains(code),
            "{said}"
        );
    }
    let mut command = there.command(&with);
    let other = hallkeep_keys::KeyRing::new_line().unwrap();
    let done = command.env("HALLKEEP_KEY_RING", other.as_str()).output();
    let said = String::from_utf8(done.unwrap().stderr).unwrap();
    assert!(said.contains("[key_ring_wrong]"), "{said}");
    assert_eq!(
        there.value("SELECT count(*) FROM known_elsewhere").await,
        "0"
    );

    // Nor by a yes to the page of another version, which may have named fewer of them.
    let older = "SET session_replication_role = replica;
        CREATE TABLE kept AS SELECT id, shown FROM moves; UPDATE moves SET shown = shown - 'page'";
    there.server.database.run(older).await;
    let (exit, said) = there.types(&with);
    assert!(exit == 6 && said.contains("move_changed"), "{said}");
    assert_eq!(there.owner.0.get(&path).await.status, 410);
    let back = "SET session_replication_role = replica;
        UPDATE moves m SET shown = kept.shown FROM kept WHERE kept.id = m.id; DROP TABLE kept";
    there.server.database.run(back).await;

    // All this happens between the owner's look and the doing.
    {
        let mut people = there.people.lock().unwrap();
        let all = people.as_array_mut().unwrap();
        all[1]["password_change_date"] = json!("2026-06-06T09:00:00Z");
        all[3]["email"] = json!("boss@example.com");
        all[4]["name"] = json!("The Boss");
        all[5]["is_active"] = json!(false);
        all[6]["attributes"] = json!({ "goauthentik.io/user/can-change-email": true });
        all[7]["password_locked"] = json!(true);
        all.push(person(9, "Never Read Of"));
    }
    there.its.password(2, HASH, "2026-06-06T09:00:00Z").await;
    there.its.password(9, HASH, SET_AT).await;
    let into = format!("--into {}", folder.display());
    let done = there.brings(&id, &into);
    let counts = ["brought", "of", "new", "were_members", "came_before"];
    assert_eq!(counts.map(|of| done[of].as_u64().unwrap()), [3, 8, 3, 0, 0]);
    let left_out = [
        ("Gone Since", "gone_there"),
        ("Locked Since", "stays_behind"),
        ("New Address", "changed_there"),
        ("New Name", "changed_there"),
        ("Writes Address", "stays_behind"),
    ];
    assert_eq!(names(&done["not_brought"]), left_out);
    assert_eq!(
        names(&done["need_a_letter"]),
        [("New Password", "password_changed")]
    );
    let here = "SELECT string_agg(name || ' ' || address, ', ' ORDER BY address) FROM memberships
        WHERE address <> 'robin@example.com'";
    assert_eq!(
        there.value(here).await,
        "Same Alone person1@example.com, New Password person2@example.com, Kim Aziz person3@example.com"
    );
    assert_eq!(there.value(WHOLE).await, "3 3 3 2 3");

    // The files name them and nobody else, so that they can be planned as they are.
    let groups = folder.join("groups.toml");
    let text = std::fs::read_to_string(&groups).unwrap();
    let members =
        "members = [\"person1@example.com\", \"person2@example.com\", \"person3@example.com\"]";
    assert!(text.contains(members), "{text}");
    there.applies(&folder).await;
    let in_it = "SELECT count(*) FROM group_members";
    assert_eq!(there.value(in_it).await, "3");
    // Again: they are here, no file is written over, and one that is gone comes back.
    std::fs::write(&groups, "# Mine").unwrap();
    std::fs::remove_file(folder.join("app-wiki.toml")).unwrap();
    let again = there.brings(&id, &into);
    assert_eq!(
        counts.map(|of| again[of].as_u64().unwrap()),
        [3, 8, 0, 0, 3]
    );
    assert_eq!(again["files_left_as_they_were"], json!(["groups.toml"]));
    assert_eq!(std::fs::read_to_string(&groups).unwrap(), "# Mine");
    assert!(folder.join("app-wiki.toml").exists());
    assert_eq!(there.value(WHOLE).await, "3 3 3 2 3");

    // The password and the digits that they had there are enough here, by the usual rules.
    let mut browser = there.server.browser();
    let sent = [("address", "person3@example.com"), ("password", PASSWORD)];
    let page = browser.fill_in("/sign-in/password", &sent).await;
    let digits = Totp::kept(ItsDatabase::KEY).unwrap();
    let digits = digits.digits_at(OffsetDateTime::now_utc());
    let page = browser.fill_in(&page.onward(), &[("code", &digits)]).await;
    assert_eq!(page.onward(), "/", "{}", page.body);
    // Whose password changed there since gets in with neither.
    let sent = [("address", "person2@example.com"), ("password", PASSWORD)];
    let page = there
        .server
        .browser()
        .fill_in("/sign-in/password", &sent)
        .await;
    assert_eq!(page.status, 403, "{}", page.body);
    let (_, said) = there.types(&with);
    assert!(
        said.contains("Brought 3 of 8 to Northwind Dental. 5 were not brought."),
        "{said}"
    );
    assert!(
        said.contains("Not as the owner read it any more: their address."),
        "{said}"
    );
    assert!(
        said.contains("3 of them came with an earlier run."),
        "{said}"
    );
    assert!(said.contains("login-remove.sql"), "{said}");

    // An owner who is none any more has said yes to nothing.
    let no_owner = "SET session_replication_role = replica;
        UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE app_id IS NULL AND key = 'admin')";
    there.server.database.run(no_owner).await;
    let (exit, said) = there.types(&with);
    assert!(exit == 6 && said.contains("move_not_agreed"), "{said}");
}

/// Refusal R41: a secret in a file goes no other way than one that is made. An app that is here gets neither while it
/// would know nobody again, and of a new one it is said what comes first.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_gives_an_app_no_secret_before_it_knows_people() {
    let all = [
        person(1, "Kim Aziz"),
        person(2, "Lee Boro"),
        person(3, "Mo Cole"),
    ];
    let mut there = Move::of(all.to_vec()).await;
    let id = there.agreed().await;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    there.brings(&id, &format!("--into {}", folder.display()));
    there.applies(&folder).await;
    let key = there.key().await;
    let secret = there.types_elsewhere(&key, &["new-secret", "app"]);
    std::fs::write(folder.join("wiki.secret"), &secret).unwrap();
    let text = std::fs::read_to_string(folder.join("app-wiki.toml")).unwrap();
    let with_secret = |app: &str| {
        let table = format!("[apps.{app}]\nsecret = {{ file = \"wiki.secret\" }}\n");
        let file = folder.join(format!("app-{app}.toml"));
        std::fs::write(&file, text.replace("[apps.wiki]\n", &table)).unwrap();
        file.display().to_string()
    };
    let wiki = with_secret("wiki");
    let plans = ["plan", &wiki];
    let id_of = |planned: &str| planned.trim().rsplit(' ').next().unwrap().to_owned();
    let is_refused = |words: &[&str], told: bool| {
        let (exit, _, said) = there.tries_elsewhere(&key, words);
        assert!(exit == 6 && said.contains("[ids_not_kept]"), "{said}");
        for part in [
            "3 people came from another login server",
            "with --move once more",
            "of each app that has the short name here that is in its file from there",
            "send it again with --without-ids",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert_eq!(said.contains("1 of them opened it"), told, "{said}");
        assert!(!said.contains(secret.trim()), "{said}");
    };
    let had = "SELECT client_secret_hash::text FROM oidc_connections";
    let before = there.value(had).await;
    is_refused(&plans, false);
    // Nor by giving people the app with the same plan.
    let access = "SET session_replication_role = replica; DELETE FROM access";
    there.server.database.run(access).await;
    is_refused(&plans, false);
    // Nor before anybody has access to it, nor while it is off: both are over in a moment.
    let secret_of_wiki = ["app", "new-secret", "wiki"];
    is_refused(&secret_of_wiki, false);
    let grant = ["access", "grant", "--app", "wiki", "--group", "clinic"];
    assert_eq!(there.tries_elsewhere(&key, &grant).0, 0);
    for (enabled, is_off) in [("false", true), ("true", false)] {
        let turned = ["app", "change", "wiki", "--enabled", enabled];
        assert_eq!(there.tries_elsewhere(&key, &turned).0, 0);
        is_refused(&secret_of_wiki, false);
        is_refused(&plans, false);
        let off = there
            .value("SELECT disabled_at IS NOT NULL FROM apps")
            .await;
        assert_eq!(off, is_off.to_string());
    }
    // Whoever knows better says so, and reads what it means.
    let knows_better = there.types_elsewhere(&key, &["plan", &wiki, "--without-ids"]);
    let planned = &knows_better;
    assert!(
        planned.contains("it would know 0 again. No id is kept for 3"),
        "{planned}"
    );

    // An app that the plan makes can have none yet, and both say what comes before its secret is used.
    let planned = there.types_elsewhere(&key, &["plan", &with_secret("notes")]);
    let applied = there.types_elsewhere(&key, &["apply", &id_of(&planned)]);
    for said in [planned, applied] {
        assert!(
            said.contains("know nobody yet who came from another login server: notes")
                && said.contains("only after \"hallkeep import authentik people\" with --move"),
            "{said}"
        );
    }
    // Added by hand it gets its secret too, with the same words, also for a program.
    let add = [
        "app",
        "add",
        "desk",
        "--redirect",
        "https://desk.example.com/back",
    ];
    let added = there.types_elsewhere(&key, &add);
    let more = [
        "app",
        "add",
        "till",
        "--redirect",
        "https://till.example.com/back",
        "--json",
    ];
    let as_json: Value = serde_json::from_str(&there.types_elsewhere(&key, &more)).unwrap();
    let notes = as_json["notes"].as_array().unwrap();
    let note = notes.iter().find(|note| note["code"] == "ids_missing");
    let note = note.unwrap_or_else(|| panic!("{as_json:#}")).to_string();
    for said in [added, note] {
        for part in [
            "it would know 0 again. No id is kept for 3",
            "let nobody open it from here, before",
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }
    for name in ["desk", "till"] {
        let removed = ["app", "remove", name, "--for-good"];
        assert_eq!(there.tries_elsewhere(&key, &removed).0, 0);
    }
    let removed = ["app", "remove", "notes", "--for-good"];
    assert_eq!(there.tries_elsewhere(&key, &removed).0, 0);
    // Without one it is not led to put one into the file.
    let new = with_secret("notes").replace("app-notes", "app-later");
    std::fs::write(&new, text.replace("[apps.wiki]", "[apps.later]")).unwrap();
    let planned = there.types_elsewhere(&key, &["plan", &new]);
    assert!(
        planned.contains("get a secret that nobody knows") && !planned.contains("refer to one"),
        "{planned}"
    );
    assert_eq!(there.value(had).await, before);

    // Kim came in too early, and of Lee and Mo none is kept: both ways count as `check` does.
    let opened = "INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
        SELECT m.organization_id, m.id, a.id, now(), 'wiki', 'Wiki' FROM memberships m, apps a
        WHERE m.address = 'person1@example.com' AND a.name = 'wiki'";
    there.server.database.run(opened).await;
    let (_, _, app) = there.checks(&key, "wiki");
    assert_eq!(app["known_again"], json!(0));
    let count = |of: &str| app[of].as_array().unwrap().len();
    assert_eq!((count("none_kept"), count("told_already")), (2, 1));
    is_refused(&secret_of_wiki, true);
    is_refused(&plans, true);
    there.server.database.run("DELETE FROM last_opened").await;

    // Once they are kept the file gives it, but not when they went while the plan waited.
    there.brings(&id, "");
    let plan = id_of(&there.types_elsewhere(&key, &plans));
    let gone = "SET session_replication_role = replica; DELETE FROM app_person_ids";
    there.server.database.run(gone).await;
    is_refused(&["apply", &plan], false);
    // What it says of them is so as it is done, and not as it was when the plan was made.
    there.brings(&id, "");
    let applied = there.types_elsewhere(&key, &["apply", &id_of(&knows_better)]);
    assert!(!applied.contains("No id is kept"), "{applied}");
    assert_ne!(there.value(had).await, before);
    let another = there.types_elsewhere(&key, &["new-secret", "app"]);
    std::fs::write(folder.join("wiki.secret"), &another).unwrap();
    let plan = there.types_elsewhere(&key, &plans);
    assert!(!plan.contains("No id is kept"), "{plan}");
    let one = format!("{gone} WHERE called <> 'hash-2'");
    there.server.database.run(one).await;
    let applied = there.types_elsewhere(&key, &["apply", &id_of(&plan)]);
    assert!(
        applied.contains("it would know 1 again. No id is kept for 2"),
        "{applied}"
    );
}

/// Once the app is here, the same command keeps the ids by which it knew people, and it knows them again. Refusal
/// R41: whoever is another there by now, or opened the app from here before, keeps none, and is named.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_knows_whoever_came_by_the_id_that_it_had_of_them() {
    let mut kim = person(1, "Kim Aziz");
    kim["has_digits"] = json!(true);
    let all = [
        kim,
        person(2, "Another Id"),
        person(3, "Another Login"),
        person(4, "Opened Before"),
        person(5, "As Before"),
    ];
    let all = all.map(|mut one| {
        one["is_told_by_login"] = json!(true);
        one
    });
    let mut there = Move::of(all.to_vec()).await;
    let id = there.agreed().await;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    let into = format!("--into {}", folder.display());
    let done = there.brings(&id, &into);
    let wiki = &done["apps"][0];
    assert_eq!(
        (&wiki["name"], &wiki["is_here"], &wiki["of"], &wiki["kept"]),
        (&json!("wiki"), &json!(false), &json!(5), &json!(0))
    );
    let (_, said) = there.types(&format!("--move {id}"));
    assert!(said.contains("Not here yet is wiki."), "{said}");
    there.applies(&folder).await;

    let key = there.key().await;
    // Refusal: an app that would know nobody again gets no secret before somebody says that it may.
    let secret = ["app", "new-secret", "wiki"];
    let (exit, _, said) = there.tries_elsewhere(&key, &secret);
    assert!(exit == 6 && said.contains("[ids_not_kept]"), "{said}");
    assert!(
        said.contains("5 people came") && said.contains("send it again with --without-ids"),
        "{said}"
    );
    let path = "/api/v1/organizations/northwind-dental/apps/wiki/secret";
    let by_page = there.owner.0.post(path, &json!({})).await;
    assert_eq!(
        (by_page.status, by_page.json()["code"].as_str()),
        (409, Some("ids_not_kept"))
    );
    let (exit, said, _) = there.tries_elsewhere(&key, &[&secret[..], &["--without-ids"]].concat());
    assert!(exit == 0 && said.contains("has a new secret"), "{said}");
    // Until the ids are kept the app must not be switched, and that is still to be put right.
    let (exit, said, app) = there.checks(&key, "wiki");
    assert_eq!((exit, &app["switch"]), (11, &json!("no")));
    assert_eq!(app["none_kept"].as_array().unwrap().len(), 5);
    assert!(said.contains("Do not switch this app"), "{said}");
    assert!(
        said.contains("which says of whom it can be put right"),
        "{said}"
    );

    // All this happens between the owner's look and the ids.
    {
        let mut people = there.people.lock().unwrap();
        let all = people.as_array_mut().unwrap();
        all[1]["uid"] = json!("hash-of-the-boss");
        all[2]["username"] = json!("boss");
        // Whoever only changed their name is who they were.
        all[4]["name"] = json!("As Before-Lee");
    }
    let opened = "INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
        SELECT m.organization_id, m.id, a.id, now(), 'wiki', 'Wiki' FROM memberships m, apps a
        WHERE m.address = 'person4@example.com' AND a.name = 'wiki'";
    there.server.database.run(opened).await;
    let done = there.brings(&id, "");
    let wiki = &done["apps"][0];
    let not_kept = [
        ("Another Id", "id_changed_there"),
        ("Another Login", "login_changed_there"),
        ("Opened Before", "app_opened_already"),
    ];
    assert_eq!(names(&wiki["not_kept"]), not_kept, "{done:#}");
    assert_eq!(
        (&wiki["kept"], &wiki["kept_before"]),
        (&json!(2), &json!(0))
    );
    let compare = wiki["compare"].as_array().unwrap().iter();
    let compare: Vec<_> = compare.map(|one| one["id"].as_str().unwrap()).collect();
    assert_eq!(compare, ["hash-5", "hash-1"]);
    let kept = "SELECT string_agg(i.called || ' ' || i.tells_name || ' ' || k.name_there, ', ' ORDER BY i.called)
        FROM app_person_ids i JOIN known_elsewhere k USING (organization_id, person_id)";
    let expected = "hash-1 true login1, hash-5 true login5";
    assert_eq!(there.value(kept).await, expected);
    let (exit, said, warned) = there.tries_elsewhere(&key, &secret);
    assert!(exit == 0 && said.contains("has a new secret"), "{said}");
    assert!(
        warned.contains("leaves what it says nothing of"),
        "{warned}"
    );
    // Again nothing is kept twice, and what stands in the way still does.
    let again = there.brings(&id, "");
    let wiki = &again["apps"][0];
    assert_eq!(
        (&wiki["kept"], &wiki["kept_before"]),
        (&json!(2), &json!(2))
    );
    assert_eq!(names(&wiki["not_kept"]), not_kept);
    assert_eq!(there.value(kept).await, expected);
    let (_, said) = there.types(&format!("--move {id}"));
    for part in [
        "Wiki (wiki): an id is kept of 2 of 5.",
        "3 are not, and would start from nothing in it:",
        "Another Id (person2@example.com)",
        "Kim Aziz (person1@example.com): hash-1",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    // Refusal R41: whom an id can still be kept of is told apart from whom the app was told of already.
    let (exit, _, app) = there.checks(&key, "wiki");
    assert_eq!((exit, &app["known_again"]), (11, &json!(2)));
    assert_eq!(
        (&app["none_kept"], &app["told_already"], &app["another"]),
        (
            &json!(["person2@example.com", "person3@example.com"]),
            &json!(["person4@example.com"]),
            &json!([])
        )
    );

    // The app takes Kim for who they were there, and is told what they signed in as there.
    let mut browser = there.server.browser();
    let sent = [("address", "person1@example.com"), ("password", PASSWORD)];
    let page = browser.fill_in("/sign-in/password", &sent).await;
    let digits = Totp::kept(ItsDatabase::KEY).unwrap();
    let digits = digits.digits_at(OffsetDateTime::now_utc());
    browser.fill_in(&page.onward(), &[("code", &digits)]).await;
    let told = an_app_is_told_of(&there.server, &mut browser, "wiki").await;
    assert_eq!(
        (&told["sub"], &told["preferred_username"]),
        (&json!("hash-1"), &json!("login1")),
        "{told:#}"
    );

    // Refusal: from then on no yes gives the app another name of Kim. Whom it was not told of gets theirs.
    there.people.lock().unwrap()[0]["username"] = json!("kim");
    let (id, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    for says in [
        "Wiki was told the one here already",
        "1 person gets another sign-in name here",
    ] {
        assert!(page.contains(says), "{says}: {page}");
    }
    there.says_yes(&path).await;
    let done = there.brings(&id, "");
    assert_eq!(done["sign_in_names_put_right"], 1);
    assert_eq!(
        names(&done["other_sign_in_name"]),
        [("Kim Aziz", "came_with_another_login")]
    );
    let told = an_app_is_told_of(&there.server, &mut browser, "wiki").await;
    assert_eq!(told["preferred_username"], "login1", "{told:#}");
}

/// Refusal R41: another app that shows digits, put in the place of the one that the owner read of, does not come, nor
/// the password without it.
#[tokio::test(flavor = "multi_thread")]
async fn digits_that_somebody_got_after_the_yes_do_not_come() {
    let mut kim = person(3, "Kim Aziz");
    kim["has_digits"] = json!(true);
    let mut there = Move::of(vec![kim]).await;
    let id = there.agreed().await;
    let other = b"ABCDEFGHIJKLMNOPQRST";
    there.its.digits(3, other).await;
    let done = there.brings(&id, "");
    assert_eq!(done["new"], 1);
    assert_eq!(
        names(&done["need_a_letter"]),
        [("Kim Aziz", "password_changed")]
    );
    let has = "SELECT (SELECT count(*) FROM passwords p JOIN known_elsewhere k USING (person_id)) || ' ' ||
        (SELECT count(*) FROM second_steps s JOIN known_elsewhere k USING (person_id))";
    assert_eq!(there.value(has).await, "0 0");
}

/// Two at once find the same people not here yet. Whoever comes second finds them brought, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_command_twice_at_once_brings_everybody_once_and_says_so() {
    let all = (1..=5).map(|number| person(number, &format!("Person {number}")));
    let mut there = Move::of(all.collect()).await;
    let id = there.agreed().await;
    let begin = || {
        let mut command = there.command(&format!("--move {id} --json"));
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        command.spawn().unwrap()
    };
    // Until there is a table of this name, and for twenty seconds at most.
    let held = "BEGIN; SET LOCAL session_replication_role = replica;
        SELECT FROM organizations FOR NO KEY UPDATE;
        DO $$ BEGIN FOR n IN 1..200 LOOP
            EXIT WHEN EXISTS (SELECT FROM pg_class WHERE relname = 'let_go'); PERFORM pg_sleep(0.1);
        END LOOP; END $$; COMMIT";
    let waits = "SELECT count(*) FROM pg_stat_activity
        WHERE datname = current_database() AND wait_event_type = 'Lock'";
    let ((), both) = tokio::join!(there.server.database.run(held), async {
        there.is_slow().await;
        let one = begin();
        until("one waits", async || there.value(waits).await == "1").await;
        let two = begin();
        until("two wait", async || there.value(waits).await == "2").await;
        there
            .server
            .database
            .run("CREATE TABLE public.let_go ()")
            .await;
        [one, two]
    });
    let mut new = 0;
    for one in both {
        let done = one.wait_with_output().unwrap();
        let said = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        let done: Value = serde_json::from_str(&said).unwrap_or_else(|_| panic!("{said}"));
        assert_eq!(done["brought"], 5, "{said}");
        assert_eq!(names(&done["not_brought"]), []);
        new += done["new"].as_u64().unwrap();
    }
    assert_eq!(new, 5);
    assert_eq!(there.value(WHOLE).await, "5 5 5 5 5");
    assert_eq!(there.value(HALF).await, "0");
}

/// When nobody comes, everybody is named all the same.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_left_out_is_named_also_when_nobody_comes() {
    let all = [person(1, "New Name"), person(2, "Gone Since")];
    let mut there = Move::of(all.to_vec()).await;
    let id = there.agreed().await;
    {
        let mut people = there.people.lock().unwrap();
        people[0]["name"] = json!("The Boss");
        people[1]["is_active"] = json!(false);
    }
    let (exit, said) = there.types(&format!("--move {id} --json"));
    assert_eq!(exit, 7, "{said}");
    let done: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(done["code"], "nobody_brought");
    let left_out = [("Gone Since", "gone_there"), ("New Name", "changed_there")];
    assert_eq!(names(&done["not_brought"]), left_out);
    let (_, said) = there.types(&format!("--move {id}"));
    assert!(said.contains("2 people were left out"), "{said}");
    for one in [
        "Not as the owner read it any more: their name.",
        "    New Name (person1@example.com)",
        "    Gone Since (person2@example.com)",
    ] {
        assert!(said.contains(one), "{said}");
    }
}

/// Refusal R41: with the address of a member, somebody of whom no owner has read puts that member into no group.
#[tokio::test(flavor = "multi_thread")]
async fn the_files_name_nobody_of_whom_the_owner_did_not_read() {
    let all = [person(1, "As Before"), person(2, "New Address")];
    let mut there = Move::of(all.to_vec()).await;
    // Two members who have said that their address is theirs.
    let members = "SET session_replication_role = replica;
        UPDATE memberships SET address_said = true;
        WITH p AS (INSERT INTO people (id, name) VALUES (gen_random_uuid(), 'Lee Hart') RETURNING id)
        INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), o.id, p.id, 'Lee Hart', 'lee@example.com', true FROM organizations o, p;
        INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), person_id, address, now() FROM memberships";
    there.server.database.run(members).await;
    let id = there.agreed().await;
    {
        let mut people = there.people.lock().unwrap();
        let all = people.as_array_mut().unwrap();
        all[1]["email"] = json!("lee@example.com");
        let mut added = person(9, "Added Since");
        added["email"] = json!("robin@example.com");
        all.push(added);
    }
    there.its.password(9, HASH, SET_AT).await;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    let done = there.brings(&id, &format!("--into {}", folder.display()));
    assert_eq!(
        names(&done["not_read_of"]),
        [("Added Since", "not_read_of")]
    );
    assert_eq!(
        names(&done["not_brought"]),
        [("New Address", "changed_there")]
    );
    let groups = std::fs::read_to_string(folder.join("groups.toml")).unwrap();
    assert!(
        groups.contains("members = [\"person1@example.com\"]"),
        "{groups}"
    );
    let (_, said) = there.types(&format!("--move {id}"));
    assert!(
        said.contains("Not in the files, since the owner did not read that they come"),
        "{said}"
    );

    // Whoever came before and stays behind on the next page is in no file by the yes to it, whatever they are by then.
    let locks = |is: bool| there.people.lock().unwrap()[0]["password_locked"] = json!(is);
    locks(true);
    let (id, path) = there.asks();
    locks(false);
    there.says_yes(&path).await;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    let done = there.brings(&id, &format!("--into {}", folder.display()));
    assert_eq!(names(&done["not_read_of"]), [("As Before", "not_read_of")]);
    let groups = std::fs::read_to_string(folder.join("groups.toml")).unwrap();
    assert!(!groups.contains("person1@example.com"), "{groups}");
}

/// Refusal R41: nobody gets another sign-in name here than the owner read and said yes to. The page of a later move
/// has both, asks the owner to look before the yes, and the command puts them right, also of two who swapped. The
/// name that an app was told stays, and page and command say which app that was.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_yes_puts_a_sign_in_name_right_until_an_app_was_told_it() {
    let all = [
        person(1, "Lee Hart"),
        person(2, "Kim Aziz"),
        person(3, "Max Roth"),
        person(4, "As Before"),
    ];
    let all = all.map(|mut one| {
        one["is_told_by_login"] = json!(true);
        one
    });
    let mut there = Move::of(all.to_vec()).await;
    let first = there.agreed().await;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    there.brings(&first, &format!("--into {}", folder.display()));
    there.applies(&folder).await;
    there.brings(&first, "");
    let kept = "SELECT string_agg(k.name_there || ' ' || i.called, ', ' ORDER BY k.id_there)
        FROM known_elsewhere k JOIN app_person_ids i USING (organization_id, person_id)";
    let before = "login1 hash-1, login2 hash-2, login3 hash-3, login4 hash-4";
    assert_eq!(there.value(kept).await, before);
    let people = there.people.clone();
    let by_now = |number: usize, login: &str| {
        people.lock().unwrap()[number - 1]["username"] = json!(login);
    };
    by_now(1, "login2");
    by_now(2, "login1");
    by_now(3, "max");

    let (second, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    for says in [
        "is login1 here, and login2 at the old login by now",
        "is login3 here, and max at the old login by now",
        "is still called max in Wiki",
        "Wiki can know people by it",
        "Look at this before you say yes",
        // From beside the button it leads there.
        "<li><a href=\"#look-3\">3 people get another sign-in name here",
        "<details class=\"one\" id=\"look-3\" open>",
    ] {
        assert!(page.contains(says), "{says}: {page}");
    }
    assert!(!page.contains("do not switch Wiki"), "{page}");
    // Nothing is changed by the page alone, nor by the yes from before.
    there.brings(&first, "");
    assert_eq!(there.value(kept).await, before);
    there.says_yes(&path).await;
    // Whoever has yet another one by now is left as they were, and so is whoever waits for theirs.
    by_now(2, "kim");
    let done = there.brings(&second, "");
    assert_eq!(done["sign_in_names_put_right"], 1);
    assert_eq!(names(&done["not_brought"]), [("Kim Aziz", "changed_there")]);
    // Whoever is left out is here from before all the same, and an app is told the name here.
    assert_eq!(
        names(&done["other_sign_in_name"]),
        [
            ("Kim Aziz", "came_with_another_login"),
            ("Lee Hart", "came_with_another_login")
        ]
    );
    let after = "login1 hash-1, login2 hash-2, max hash-3, login4 hash-4";
    assert_eq!(there.value(kept).await, after);
    by_now(2, "login1");
    let (_, said) = there.types(&format!("--move {second}"));
    assert!(
        said.contains("2 of them have the sign-in name here now that authentik has."),
        "{said}"
    );
    assert!(!said.contains("Have another sign-in name"), "{said}");
    let after = "login2 hash-1, login1 hash-2, max hash-3, login4 hash-4";
    assert_eq!(there.value(kept).await, after);

    // Somebody has opened the app.
    let told = "UPDATE app_person_ids i SET told_at = now() FROM known_elsewhere k
        WHERE k.person_id = i.person_id AND k.name_there = 'max'";
    there.server.database.run(told).await;
    by_now(3, "max.roth");
    let (third, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    for says in [
        "is max here, and max.roth at the old login by now",
        "Wiki was told the one here already",
        "do not switch Wiki",
    ] {
        assert!(page.contains(says), "{says}: {page}");
    }
    there.says_yes(&path).await;
    let done = there.brings(&third, "");
    assert_eq!(done["sign_in_names_put_right"], 0);
    assert_eq!(
        names(&done["other_sign_in_name"]),
        [("Max Roth", "came_with_another_login")]
    );
    let (_, said) = there.types(&format!("--move {third}"));
    assert!(
        said.contains(
            "They came with the sign-in name max, and have max.roth there by now. An app was told the sign-in name with which they came, or can have been,"
        ),
        "{said}"
    );
    assert_eq!(there.value(kept).await, after);
}

/// Refusal R41: somebody came as the boss and was put right there, and does not come by today's list. No app gets an
/// id of theirs, by the yes from before or by a new one, since it would be told that they are the boss. And the page
/// and the command name them.
#[tokio::test(flavor = "multi_thread")]
async fn no_app_is_told_a_name_from_before_of_whoever_stays_behind_by_now() {
    let all = [
        person(1, "Writes Address"),
        person(2, "Is Disabled"),
        person(3, "Is Gone"),
        person(4, "As Before"),
    ];
    let all = all.map(|mut one| {
        one["is_told_by_login"] = json!(true);
        one
    });
    let mut there = Move::of(all.to_vec()).await;
    let first = there.agreed().await;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    there.brings(&first, &format!("--into {}", folder.display()));
    there.applies(&folder).await;
    {
        let mut people = there.people.lock().unwrap();
        let all = people.as_array_mut().unwrap();
        for one in &mut all[..3] {
            one["username"] = json!(format!("right{}", one["pk"]));
        }
        all[0]["attributes"] = json!({ "goauthentik.io/user/can-change-email": true });
        all[1]["is_active"] = json!(false);
        all.remove(2);
    }
    let gone = [("Is Disabled", "gone_there"), ("Is Gone", "gone_there")];
    let named = [("Writes Address", "came_with_another_login")];
    let ids = "SELECT string_agg(k.name_there || ' ' || i.called, ', ')
        FROM app_person_ids i JOIN known_elsewhere k USING (organization_id, person_id)";
    let done = there.brings(&first, "");
    assert_eq!(names(&done["other_sign_in_name"]), named);
    assert_eq!(names(&done["gone_there"]), gone);
    assert_eq!(there.value(ids).await, "login4 hash-4");
    let (second, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    for says in [
        "is login1 here, and right1 at the old login by now",
        "is login2 here",
        "is login3 here",
    ] {
        assert!(page.contains(says), "{says}: {page}");
    }
    there.says_yes(&path).await;
    let done = there.brings(&second, "");
    assert_eq!(names(&done["other_sign_in_name"]), named);
    assert_eq!(names(&done["gone_there"]), gone);
    assert_eq!(there.value(ids).await, "login4 hash-4");
    let (_, said) = there.types(&format!("--move {second}"));
    // Whoever is gone has no other name there, and is not said to.
    let (_, after) = said.split_once("Have another sign-in name").unwrap();
    let (other, gone) = after
        .split_once("Are here, and are disabled in authentik or gone from it:")
        .unwrap();
    assert!(
        other.contains("Writes Address") && !other.contains("Is Gone"),
        "{said}"
    );
    for says in ["name login2", "Is Disabled", "name login3", "Is Gone"] {
        assert!(gone.contains(says), "{says}: {said}");
    }
}

/// Refusal R41: a page of another version is not shown, and a yes to it brings nobody, though nothing of it was
/// changed since: its print is its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_yes_to_the_page_of_another_version_brings_nobody() {
    let mut there = Move::of(vec![person(1, "Kim Aziz")]).await;
    let (id, path) = there.asks();
    there.says_yes(&path).await;
    let shown = there.value("SELECT shown::text FROM moves").await;
    let mut list: MoveList = serde_json::from_str(&shown).unwrap();
    for (page, is_ours) in [
        (MoveList::PAGE - 1, false),
        (MoveList::PAGE + 1, false),
        (MoveList::PAGE, true),
    ] {
        list.page = page;
        let text = serde_json::to_string(&list).unwrap();
        let print: String = text_print(&text)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let of_another = format!(
            "SET session_replication_role = replica;
            UPDATE moves SET shown = '{}', print = decode('{print}', 'hex')",
            text.replace('\'', "''")
        );
        there.server.database.run(of_another).await;
        let status = there.owner.0.get(&path).await.status;
        assert_eq!(status, if is_ours { 200 } else { 410 }, "{page}");
        let (exit, said) = there.types(&format!("--move {id}"));
        let is_refused = exit == 6 && said.contains("move_changed");
        assert_eq!(
            (exit == 0, is_refused),
            (is_ours, !is_ours),
            "{page} {said}"
        );
    }
}

/// The command that is printed for after the yes is copied into any shell, so an address in it is one word there, or
/// is not in it.
#[tokio::test(flavor = "multi_thread")]
async fn the_command_for_after_the_yes_is_the_same_to_every_shell() {
    let mut there = Move::of(vec![person(1, "Kim Aziz")]).await;
    let (_, said) = there.types("--json");
    let asked: Value = serde_json::from_str(&said).unwrap();
    let link = asked["link"].as_str().unwrap();
    there.says_yes(&link[link.find("/moves/").unwrap()..]).await;
    // Typed as it stands there, it brings them.
    let next = asked["then"].as_str().unwrap();
    let typed: Vec<_> = next.split(' ').skip(1).collect();
    let folder = tempfile::tempdir().unwrap();
    let mut command = support::command(&there.server.database, &typed);
    command
        .current_dir(&folder)
        .env("AUTHENTIK_TOKEN", "open-sesame")
        .env("AUTHENTIK_DATABASE_PASSWORD", ItsDatabase::PASSWORD)
        .env("HALLKEEP_KEY_RING", there.server.ring());
    let done = command.output().unwrap();
    let said = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
    assert!(done.status.success(), "{next}\n{said}");
    assert_eq!(there.value(WHOLE).await, "1 1 1 1 1");

    // All three are where this authentik is, and shells read two of them in their own ways.
    let plain = there.authentik.clone();
    let hints = ["Do not use it in cmd", "type it there by hand"];
    for (more, stands, said_beside) in [
        ("", plain.clone(), [false, false]),
        ("/;/..", format!("'{plain}/;/..'"), [true, false]),
        ("/!/..", "ADDRESS".to_owned(), [false, true]),
    ] {
        there.authentik = format!("{plain}{more}");
        let (exit, said) = there.types("");
        let stands = format!("hallkeep import authentik people {stands} --authentik-database ");
        assert!(exit == 0 && said.contains(&stands), "{said}");
        assert_eq!(hints.map(|hint| said.contains(hint)), said_beside, "{said}");
    }
}

/// Broken off by a program that is killed and by a database that goes away, the same command brings the rest, and
/// nobody twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_is_broken_off_goes_on_with_the_same_command() {
    let all = (1..=6).map(|number| person(number, &format!("Person {number}")));
    let mut there = Move::of(all.collect()).await;
    let id = there.agreed().await;
    let with = format!("--move {id}");
    there.slow_third().await;

    let mut killed = there.command(&with);
    let mut killed = killed
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    there.is_slow().await;
    killed.kill().unwrap();
    assert!(!killed.wait().unwrap().success());
    // Postgres ends what it was at when it has something to tell the one who is gone.
    there.nobody_works().await;
    until("the first two are here and nobody else", async || {
        there.value(WHOLE).await == "2 2 2 2 2"
    })
    .await;
    assert_eq!(there.value(HALF).await, "0");

    let cut = there
        .command(&with)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let cut = cut.unwrap();
    there.is_slow().await;
    let ours = there.value("SELECT current_database()").await;
    let opens = |is: bool| format!("ALTER DATABASE {ours} ALLOW_CONNECTIONS {is}");
    there.its.run_beside(opens(false)).await;
    let ends =
        format!("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{ours}'");
    there.its.run_beside(ends).await;
    let done = cut.wait_with_output().unwrap();
    let said = String::from_utf8(done.stderr).unwrap();
    assert_eq!(done.status.code(), Some(1), "{said}");
    assert!(
        said.contains("2 people were brought by then, of 6"),
        "{said}"
    );
    assert!(said.contains("Give the same command again"), "{said}");
    there.its.run_beside(opens(true)).await;
    assert_eq!(there.value(WHOLE).await, "2 2 2 2 2");

    // It goes away again, before the command has more of it than a connection: another one sets it up just now.
    // Held until the command was seen to wait for it, however late it starts.
    let mut elsewhere = there.server.database.superuser().await;
    elsewhere.execute(SET_UP_ELSEWHERE).await.unwrap();
    let cut = there
        .command(&with)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    until("the command waits", async || {
        there.value(WAITS_TO_SET_UP).await == "1"
    })
    .await;
    let ends = format!(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
        WHERE datname = '{ours}' AND wait_event = 'advisory'"
    );
    there.its.run_beside(ends).await;
    let cut = cut.wait_with_output().unwrap();
    elsewhere.execute("COMMIT").await.unwrap();
    there.server.database.keep(elsewhere).await;
    let said = String::from_utf8(cut.stderr).unwrap();
    assert_eq!(cut.status.code(), Some(1), "{said}");
    assert!(
        said.contains("nobody was brought by it") && said.contains("Give the same command again"),
        "{said}"
    );
    assert!(!said.contains("Start Hallkeep"), "{said}");

    there
        .server
        .database
        .run("DROP TRIGGER slow ON known_elsewhere")
        .await;
    let done = there.brings(&id, "");
    let counts = ["brought", "of", "new", "came_before"];
    assert_eq!(counts.map(|of| done[of].as_u64().unwrap()), [6, 6, 4, 2]);
    assert_eq!(names(&done["not_brought"]), []);
    assert_eq!(there.value(WHOLE).await, "6 6 6 6 6");
    assert_eq!(there.value(HALF).await, "0");
    assert!(!Path::new("from-authentik").exists());
}

/// Ticket 36d: whoever runs Hallkeep asks, an owner reads who comes and says yes on the page, and nobody else can.
#[tokio::test(flavor = "multi_thread")]
async fn an_owner_reads_who_comes_from_an_authentik_and_says_yes() {
    let person = |number: u64, name: &str| {
        json!({
            "pk": number, "uuid": Uuid::from_u128(u128::from(number)), "uid": format!("hash-{number}"),
            "username": format!("login{number}"), "name": name,
            "email": format!("person{number}@example.com"), "is_active": number != 9, "date_joined": "2020-01-01T09:00:00Z",
            "type": "internal", "groups": [Uuid::from_u128(2)], "attributes": {},
        })
    };
    let mut odd = person(8, "Sam Writes");
    odd["attributes"] = json!({ "goauthentik.io/user/can-change-email": true });
    let all = json!([person(7, "Robin <b>Lee</b>"), odd, person(9, "Gone")]);
    let people = Arc::new(Mutex::new(all));
    let authentik = an_authentik(people.clone()).await;
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let types = |more: &str, set: &[(&str, &str)]| {
        let typed = format!("import authentik people {authentik} {more}");
        let typed: Vec<_> = typed.split_whitespace().collect();
        let mut command = support::command(&server.database, &typed);
        command
            .env("AUTHENTIK_TOKEN", "open-sesame")
            .envs(set.iter().copied());
        let done = command.output().unwrap();
        let said = [done.stdout, done.stderr].map(|said| String::from_utf8(said).unwrap());
        (done.status.code().unwrap(), said.concat())
    };
    let database = "--authentik-database postgres://hallkeep_import@127.0.0.1:1/authentik";
    let with_password =
        "--authentik-database postgres://hallkeep_import:hunter2/@127.0.0.1:1/authentik";
    let known: &[(&str, &str)] = &[("AUTHENTIK_DATABASE_PASSWORD", "hidden")];
    for (more, set, exit, code) in [
        (
            "--server https://login.example.com",
            &[][..],
            2,
            "machine_and_server_given",
        ),
        ("--organization nowhere", &[], 2, "organization_unclear"),
        ("--unused-days 0", &[], 2, "unused-days"),
        ("--let-past nothing", &[], 5, "authentik_no_such_flow"),
        (database, &[], 2, "authentik_database_password_not_given"),
        (
            with_password,
            known,
            2,
            "authentik_database_password_in_address",
        ),
        (database, known, 1, "authentik_database_unreachable"),
    ] {
        let (is, said) = types(more, set);
        assert!(is == exit && said.contains(code), "{more}: {is} {said}");
        assert!(
            !said.contains("hunter2") && !said.contains("hidden"),
            "{said}"
        );
        // The login is there until somebody removes it, also when it was of no use.
        assert_eq!(said.contains("login-remove.sql"), exit == 1, "{said}");
    }
    assert_eq!(
        server.database.value("SELECT count(*) FROM moves").await,
        "0"
    );

    let (exit, said) = types("--json", &[]);
    assert_eq!(exit, 0, "{said}");
    let asked: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(
        (
            &asked["come"],
            &asked["stay"],
            &asked["need_a_letter"],
            &asked["reminder"]
        ),
        (&json!(1), &json!(2), &json!(1), &Value::Null)
    );
    let link = asked["link"].as_str().unwrap();
    let path = &link[link.find("/moves/").unwrap()..];
    let page = browser.get(path).await;
    assert_eq!(page.status, 200, "{}", page.body);
    for part in [
        "Copy 1 person from your old login to the new one?",
        "<dd>127.0.0.1:",
        "Robin &#60;b&#62;Lee&#60;/b&#62;",
        "person7@example.com",
        "the new login cannot send mail yet",
        "nobody can tell whether they typed their own address",
        "Sam Writes",
        "login9",
        "3 people are in the old login: 1 comes, 2 stay behind.",
        "Put this right before any app is switched",
        "What cannot be undone",
        "Yes, copy 1 person",
    ] {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
    for never in ["hash-7", "open-sesame"] {
        assert!(!page.body.contains(never), "{never}: {}", page.body);
    }

    // Whoever is not signed in signs in first, and to an admin it is not there.
    let mut nobody = server.browser();
    let there = nobody.get(path).await;
    assert!(
        there.header("location").contains("/sign-in?request="),
        "{}",
        there.body
    );
    assert_eq!(browser.get(&format!("{path}/people")).await.status, 404);
    let becomes = |role: &str| {
        format!(
            "UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE app_id IS NULL AND key = '{role}')"
        )
    };
    let is_admin = format!(
        "SET session_replication_role = replica; {}",
        becomes("admin")
    );
    server.database.run(is_admin).await;
    assert_eq!(browser.get(path).await.status, 404);
    let sent = |page: &support::Page| {
        let seen = support::field(&page.body, "seen");
        format!("form={}&seen={seen}", page.form_token())
    };
    assert_eq!(browser.submit(path, sent(&page)).await.status, 404);
    let is_owner = format!(
        "SET session_replication_role = replica; {}",
        becomes("owner")
    );
    server.database.run(is_owner).await;

    // A yes to something else, and one long after they signed in.
    let agreed = "SELECT count(*) FROM moves WHERE agreed_at IS NOT NULL";
    let other = format!("form={}&seen={}", page.form_token(), "A".repeat(43));
    browser.submit(path, other).await;
    assert_eq!(server.database.value(agreed).await, "0");
    let long_ago = "SET session_replication_role = replica;
        UPDATE session_proofs SET proven_at = proven_at - interval '16 minutes'";
    server.database.run(long_ago).await;
    browser.submit(path, sent(&page)).await;
    assert_eq!(server.database.value(agreed).await, "0");
    let late = browser.get(path).await;
    assert!(late.body.contains("Sign in again") && !late.body.contains("Yes, copy"));
    let again = browser.get(&format!("{path}/sign-in")).await;
    let to_sign_in = again.header("location").to_owned();
    let to_sign_in = &to_sign_in[to_sign_in.find("/sign-in").unwrap()..];
    let done = browser.sign_in(to_sign_in, &mut passkey).await;
    assert_eq!(done.status, 200, "{}", done.body);

    let page = browser.get(path).await;
    let done = browser.submit(path, sent(&page)).await;
    assert_eq!(server.database.value(agreed).await, "1", "{}", done.body);
    let page = browser.get(path).await;
    assert!(page.body.contains("said yes just now") && !page.body.contains("Yes, copy"));
    // The print is of what is kept, whatever the database made of the text.
    let read = "SELECT shown::text FROM moves WHERE agreed_at IS NOT NULL";
    let read: hallkeep_core::MoveList =
        serde_json::from_str(&server.database.value(read).await).unwrap();
    let print = hallkeep_keys::text_print(&serde_json::to_string(&read).unwrap());
    let kept = "SELECT encode(print, 'hex') FROM moves WHERE agreed_at IS NOT NULL";
    let print: String = print.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(server.database.value(kept).await, print);

    // Nobody is left who could come.
    *people.lock().unwrap() = json!([person(9, "Gone")]);
    let (exit, said) = types("", &[]);
    assert!(
        exit == 7 && said.contains("nobody_to_bring"),
        "{exit} {said}"
    );
}

impl Move {
    /// Everybody is brought, the app is here, and its ids are kept.
    async fn whole(&mut self) -> String {
        let id = self.agreed().await;
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("from-authentik");
        self.brings(&id, &format!("--into {}", folder.display()));
        self.applies(&folder).await;
        self.brings(&id, "");
        id
    }
}

/// Whoever opened an app before their id was kept is somebody new to it. Removed, applied again from its file and with
/// the ids kept anew, it knows them again, and nothing stumbles over what is left of the one that was removed.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_is_removed_and_applied_again_knows_people_as_they_were() {
    let mut there = Move::of([person(1, "Kim Aziz"), person(2, "Robin Lee")].to_vec()).await;
    let id = there.agreed().await;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    there.brings(&id, &format!("--into {}", folder.display()));
    there.applies(&folder).await;
    let opened = "INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
        SELECT m.organization_id, m.id, a.id, now(), 'wiki', 'Wiki' FROM memberships m, apps a
        WHERE m.address = 'person1@example.com' AND a.name = 'wiki'";
    there.server.database.run(opened).await;
    let wiki = there.brings(&id, "")["apps"][0].clone();
    assert_eq!(
        names(&wiki["not_kept"]),
        [("Kim Aziz", "app_opened_already")]
    );
    let key = there.key().await;
    let (exit, _, app) = there.checks(&key, "wiki");
    assert_eq!(
        (exit, &app["told_already"]),
        (11, &json!(["person1@example.com"]))
    );

    let gone = there.tries_elsewhere(&key, &["app", "remove", "wiki", "--for-good"]);
    assert_eq!(gone.0, 0, "{gone:?}");
    let left = "SELECT count(*) FROM app_person_ids i WHERE NOT EXISTS (SELECT FROM apps a WHERE a.id = i.app_id)";
    assert_eq!(there.value(left).await, "1");
    there.applies(&folder).await;
    let wiki = there.brings(&id, "")["apps"][0].clone();
    assert_eq!((&wiki["kept"], &wiki["of"]), (&json!(2), &json!(2)));
    let (exit, said, _) = there.checks(&key, "wiki");
    assert_eq!(exit, 0, "{said}");
    // So is the next page made.
    there.asks();
}

/// Refusal: whoever has another sign-in name there by now is not helped by adding the app anew, which costs its secret,
/// and `check` sends nobody that way. With the name of before the app is right again as it is. An admin there who is in
/// no group here holds up the yes.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_an_app_was_told_stays_and_is_put_right_there() {
    let all = [person(1, "Kim Aziz"), person(2, "Robin Lee")].map(|mut one| {
        one["is_told_by_login"] = json!(true);
        one
    });
    let mut there = Move::of(all.to_vec()).await;
    let id = there.agreed().await;
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("from-authentik");
    there.brings(&id, &format!("--into {}", folder.display()));
    there.applies(&folder).await;
    let key = there.key().await;
    there.brings(&id, "");
    // One of two is kept: there is a secret, and it says for how many none is.
    let lost = "SET session_replication_role = replica; DELETE FROM app_person_ids WHERE called = 'hash-2'";
    there.server.database.run(lost).await;
    let secret = ["app", "new-secret", "wiki"];
    let (exit, said, _) = there.tries_elsewhere(&key, &secret);
    assert_eq!(exit, 0, "{said}");
    assert!(
        said.contains("Of 2 people who came")
            && said.contains("it would know 1 again. No id is kept for 1"),
        "{said}"
    );
    there.brings(&id, "");
    let (_, said, _) = there.tries_elsewhere(&key, &secret);
    assert!(!said.contains("came from another login"), "{said}");

    let told = "UPDATE app_person_ids SET told_at = now();
        INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
        SELECT m.organization_id, m.id, a.id, now(), 'wiki', 'Wiki' FROM memberships m, apps a
        WHERE m.address LIKE 'person%' AND a.name = 'wiki'";
    there.server.database.run(told).await;
    there.people.lock().unwrap()[0]["username"] = json!("kim.new");
    let (exit, said, app) = there.checks(&key, "wiki");
    assert_eq!(
        (exit, &app["told_another_name"], &app["told_already"]),
        (11, &json!(["person1@example.com"]), &json!([]))
    );
    assert!(said.contains("Give them that name again there"), "{said}");
    assert!(!said.contains("app remove"), "{said}");
    there.people.lock().unwrap()[0]["username"] = json!("login1");
    assert_eq!(there.checks(&key, "wiki").0, 0);

    for typed in [
        &[
            "access",
            "grant",
            "--app",
            "wiki",
            "--person",
            "person1@example.com",
        ][..],
        &[
            "group",
            "remove-member",
            "clinic",
            "--person",
            "person1@example.com",
        ],
    ] {
        assert_eq!(there.tries_elsewhere(&key, typed).0, 0, "{typed:?}");
    }
    let (exit, said, app) = there.checks(&key, "wiki");
    assert_eq!((exit, &app["switch"]), (11, &json!("needs_more")));
    let mends = "hallkeep group add-member clinic --person person1@example.com";
    assert!(said.contains(mends), "{said}");
}

/// Refusal: an id that is kept and is somebody else's there by now is told of by the page, by the command and by
/// `check`, before an app is switched (R41). The next yes puts it right, unless the app was told of them by it.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_id_that_is_anothers_by_now_is_not_said_to_be_right() {
    for (mode, key, desk, new, is_told) in [
        (
            "user_email",
            "email",
            "desk@example.com",
            "kim@example.com",
            false,
        ),
        (
            "user_email",
            "email",
            "desk@example.com",
            "kim@example.com",
            true,
        ),
        ("user_username", "username", "desk", "kim", false),
        ("user_username", "username", "desk", "kim", true),
    ] {
        let mut all = [person(1, "Kim Aziz"), person(2, "Lee Hart")].to_vec();
        all[0]["sub_mode"] = json!(mode);
        all[0][key] = json!(desk);
        let mut there = Move::of(all).await;
        let before = there.whole().await;
        if is_told {
            // As when each of them opened it from here.
            let told = "SET session_replication_role = replica;
                UPDATE app_person_ids SET told_at = now();
                INSERT INTO last_opened (organization_id, app_id, membership_id, at, name, title)
                    SELECT m.organization_id, i.app_id, m.id, now(), 'wiki', 'Wiki' FROM app_person_ids i
                    JOIN memberships m ON m.organization_id = i.organization_id AND m.person_id = i.person_id";
            there.server.database.run(told).await;
        }
        there.people.lock().unwrap()[0][key] = json!(new);
        there.people.lock().unwrap()[1][key] = json!(desk);
        // Neither the yes from before puts it right, nor does it hide it.
        let (exit, said) = there.types(&format!("--move {before}"));
        assert_ne!(exit, 0, "both are another than the owner read: {said}");
        let key_here = there.key().await;
        let (exit, checked, app) = there.checks(&key_here, "wiki");
        for untrue in ["can be switched", "There is no difference"] {
            assert!(!checked.contains(untrue), "{untrue}: {checked}");
        }
        assert_eq!((exit, &app["switch"]), (11, &json!("no")), "{checked}");
        let by_address = mode == "user_email";
        let at = if is_told { "told_already" } else { "another" };
        // Refusal: Lee has Kim's address there by now, and with it all by which the app knows Kim. Here it is Kim's.
        if by_address {
            assert_eq!(app["somebody_else"], json!([desk]), "{app:#}");
        } else {
            let both = json!(["person1@example.com", "person2@example.com"]);
            assert_eq!(app[at], both, "{app:#}");
        }

        let (id, path) = there.asks();
        let page = there.owner.0.get(&path).await.body;
        let right = "What was copied for Wiki is put right for 2 people";
        let stays = [
            "What was copied for Wiki is not right any more for 2 people",
            "Wiki must not be switched until it is put right",
        ];
        assert_eq!(page.contains(right), !is_told, "{page}");
        assert!(page.contains("has what is Lee Hart&#39;s by now"), "{page}");
        for says in stays {
            assert_eq!(page.contains(says), is_told, "{says}: {page}");
        }
        let good = page.contains("find their own things again");
        // Whether they wrote their sign-in names themselves nobody can say here, so with those it stays in doubt.
        assert_eq!(good, !is_told && mode == "user_email", "{page}");
        there.says_yes(&path).await;
        let (exit, said) = there.types(&format!("--move {id}"));
        assert_eq!(exit, 0, "{said}");
        let ids = "SELECT string_agg(called, ' ' ORDER BY called) FROM app_person_ids";
        let ids = there.value(ids).await;
        let (_, answer) = there.types(&format!("--move {id} --json"));
        let answer: Value = serde_json::from_str(&answer).unwrap();
        let wiki = &answer["apps"][0];
        assert_eq!(wiki["kept"], 2, "{wiki:#}");
        assert!(!said.contains("start from nothing"), "{said}");
        // Once it is put right the same command says so, and otherwise it does not.
        if by_address {
            let (exit, _, app) = there.checks(&key_here, "wiki");
            assert_eq!((exit, &app["somebody_else"]), (11, &json!([desk])));
            let mended = format!(
                "SET session_replication_role = replica; UPDATE memberships m SET address =
                    CASE k.id_there WHEN '{}' THEN '{new}' ELSE '{desk}' END
                FROM known_elsewhere k WHERE k.membership_id = m.id",
                Uuid::from_u128(1)
            );
            there.server.database.run(mended).await;
        }
        let (exit, checked, app) = there.checks(&key_here, "wiki");
        if is_told {
            assert_eq!(app[at].as_array().unwrap().len(), 2, "{app:#}");
        }
        let (ends, switch) = if is_told { (11, "no") } else { (0, "yes") };
        assert_eq!((exit, &app["switch"]), (ends, &json!(switch)), "{checked}");
        assert_eq!(app["not_looked_at"], json!([]));
        if !is_told {
            assert_eq!(ids, format!("{desk} {new}"));
            assert!(said.contains("it knows 2 of 2 again"), "{said}");
            assert_eq!(wiki["kept_otherwise"], json!([]));
            continue;
        }
        assert!(!ids.contains(new), "{ids}");
        for says in [
            "2 are known to it by another id than authentik tells it today. Do not switch this app",
            &format!("{desk} here, {new} there. There {desk} is Lee Hart by now. The app was told"),
        ] {
            assert!(said.contains(says), "{says}: {said}");
        }
        assert_eq!(wiki["kept_otherwise"][0]["name"], "Kim Aziz", "{wiki:#}");
        assert_eq!(wiki["kept_otherwise"][0]["now_of"], "Lee Hart");
        assert_eq!(wiki["compare"], json!([]));
    }
}

/// An app that never was there gets a new secret by the command, though the key has to ask: it is shown with the
/// question, the one before is good until the yes, and then the new one is.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_secret_that_waits_for_a_yes_is_lost_nowhere() {
    let mut there = Move::of(vec![person(1, "Kim Aziz")]).await;
    let id = there.agreed().await;
    there.brings(&id, "");
    let key = there.key().await;
    let back = "https://desk.example.com/back";
    let add = ["app", "add", "desk", "--redirect", back, "--json"];
    let added: Value = serde_json::from_str(&there.types_elsewhere(&key, &add)).unwrap();
    let settings = &added["settings"];
    let [client, old] = ["client_id", "client_secret"].map(|at| settings[at].as_str().unwrap());
    let http = reqwest::Client::new();
    let url = format!("{}/oauth/introspect", there.server.base);
    let works = async |secret: &str| {
        let asked = http.post(&url).basic_auth(client, Some(secret));
        let asked = asked.header("content-type", "application/x-www-form-urlencoded");
        let answer = asked.body("token=nothing").send().await.unwrap();
        answer.status().as_u16()
    };
    let asks = "UPDATE organizations SET agents_need_approval = true";
    there.server.database.run(asks).await;
    let mut now = old.to_owned();
    for answer in ["no", "yes"] {
        let new = ["app", "new-secret", "desk", "--without-ids"];
        let (exit, said, _) = there.tries_elsewhere(&key, &new);
        assert_eq!(exit, 9, "{said}");
        let word = |begins: &str| {
            let mut words = said.split_whitespace();
            let found = words.find(|word| word.starts_with(begins));
            found
                .unwrap_or_else(|| panic!("{begins}: {said}"))
                .to_owned()
        };
        assert!(said.contains("until then the one before is"), "{said}");
        let new = word("hk_app_");
        assert_eq!((works(&now).await, works(&new).await), (200, 401));
        let page = word(&format!("{}/approvals/", support::ISSUER));
        let page = page.strip_prefix(support::ISSUER).unwrap();
        let (browser, _) = &mut there.owner;
        let shown = browser.get(page).await;
        let seen = support::field(&shown.body, "seen");
        let sent = format!("form={}&answer={answer}&seen={seen}", shown.form_token());
        let done = browser.submit(page, sent).await;
        assert_eq!(done.status, 303, "{}", done.body);
        if answer == "yes" {
            assert_eq!((works(&now).await, works(&new).await), (401, 200));
            now = new;
        } else {
            assert_eq!((works(&now).await, works(&new).await), (200, 401));
        }
    }
    assert_ne!(now, old);
}

/// The page of Kim, who signs in with the password and the digits that they had there.
async fn comes_in(there: &Move, address: &str) -> Browser {
    let mut browser = there.server.browser();
    let sent = [("address", address), ("password", PASSWORD)];
    let page = browser.fill_in("/sign-in/password", &sent).await;
    let digits = Totp::kept(ItsDatabase::KEY).unwrap();
    let digits = digits.digits_at(OffsetDateTime::now_utc());
    let page = browser.fill_in(&page.onward(), &[("code", &digits)]).await;
    assert_eq!(page.onward(), "/", "{}", page.body);
    browser
}

/// Refusal R41: Kim has another name there, and with it another sign-in name and another address. The app goes by the
/// sign-in name, and would be told the old one.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_has_another_name_and_another_address_there_is_no_yes() {
    let mut all = [person(1, "Kim Aziz"), person(2, "Lee Hart")].to_vec();
    all[0]["sub_mode"] = json!("user_username");
    all[0]["has_digits"] = json!(true);
    let mut there = Move::of(all).await;
    there.whole().await;
    let key = there.key().await;
    assert_eq!(there.checks(&key, "wiki").0, 0);
    there.people.lock().unwrap()[0]["username"] = json!("kim.hart");
    let (exit, _, app) = there.checks(&key, "wiki");
    assert_eq!(
        (exit, &app["another"]),
        (11, &json!(["person1@example.com"]))
    );
    there.people.lock().unwrap()[0]["email"] = json!("kim.hart@example.com");
    let (exit, said, app) = there.checks(&key, "wiki");
    assert_eq!((exit, &app["switch"]), (11, &json!("not_known")), "{said}");
    assert_eq!(app["not_found_there"], json!(["person1@example.com"]));
    let mut kim = comes_in(&there, "person1@example.com").await;
    let told = an_app_is_told_of(&there.server, &mut kim, "wiki").await;
    assert_eq!(told["sub"], "login1");
}

/// Refusal R41: whose address is gone there, is somebody else's as well or is disabled, and who cannot open the app
/// there just now, is held against nothing. The id that is kept of Kim is not the one of today in any of these.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_not_found_there_any_more_is_no_yes() {
    for how in ["none", "shared", "not_open_there", "disabled"] {
        let all = [
            (1, "Kim Aziz"),
            (2, "Lee Hart"),
            (3, "Sam Oak"),
            (4, "Max Oak"),
        ];
        let mut there = Move::of(all.map(|(number, name)| person(number, name)).to_vec()).await;
        there.whole().await;
        let key = there.key().await;
        {
            let mut people = there.people.lock().unwrap();
            people[0]["uid"] = json!("hash-of-today");
            match how {
                "none" => people[0]["email"] = json!(""),
                "shared" => people[3]["email"] = json!("person1@example.com"),
                "disabled" => people[0]["is_active"] = json!(false),
                _ => people[0]["groups"] = json!([]),
            }
        }
        let (exit, said, app) = there.checks(&key, "wiki");
        assert_eq!(
            (exit, &app["switch"]),
            (11, &json!("not_known")),
            "{how}: {said}"
        );
        let who = app["not_found_there"].as_array().unwrap();
        assert!(
            who.contains(&json!("person1@example.com")),
            "{how}: {app:#}"
        );
    }
}

/// Refusal R41: a mapping of the company's own tells the app the address in place of the sign-in name, and from here it
/// would be told the sign-in name.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_name_that_a_mapping_makes_is_no_yes() {
    let all = [person(1, "Kim Aziz"), person(2, "Lee Hart")].map(|mut one| {
        one["is_told_by_login"] = json!(true);
        one["has_digits"] = json!(true);
        one["told_name"] = one["email"].clone();
        one
    });
    let mut there = Move::of(all.to_vec()).await;
    there.whole().await;
    let key = there.key().await;
    let (exit, said, app) = there.checks(&key, "wiki");
    assert_eq!((exit, &app["switch"]), (11, &json!("no")), "{said}");
    let both = json!(["person1@example.com", "person2@example.com"]);
    assert_eq!(app["named_otherwise"], both);
    let mut kim = comes_in(&there, "person1@example.com").await;
    let told = an_app_is_told_of(&there.server, &mut kim, "wiki").await;
    assert_eq!(told["preferred_username"], "login1");
}

/// What is sent of somebody is all that the app is told of them, or nothing: with a part of it the answer would be
/// about something else than was asked.
#[tokio::test(flavor = "multi_thread")]
async fn half_of_what_an_app_is_told_there_is_no_question() {
    let mut there = Move::of([person(1, "Kim Aziz")].to_vec()).await;
    there.whole().await;
    let key = there.key().await;
    let kim = "SELECT id::text FROM memberships WHERE address = 'person1@example.com'";
    let kim = there.value(kim).await;
    let at = "/api/v1/organizations/northwind-dental/apps/wiki/people/known-again";
    let asks = async |mut one: Value| {
        one["person"] = json!(kim);
        let asked = reqwest::Client::new()
            .post(format!("{}{at}", there.server.base))
            .bearer_auth(&key)
            .json(&json!({ "people": [one] }));
        let said = asked.send().await.unwrap();
        (said.status().as_u16(), said.json::<Value>().await.unwrap())
    };
    for (half, missing) in [
        (json!({ "id": "x" }), "person_there"),
        (json!({ "person_there": "x" }), "id"),
        (json!({ "person_there": "x", "sign_in_name": "x" }), "id"),
    ] {
        let (status, said) = asks(half).await;
        assert_eq!(status, 422, "{said:#}");
        assert!(
            said.to_string().contains(&format!("people[0].{missing}")),
            "{said:#}"
        );
    }
    let (status, said) = asks(json!({})).await;
    assert_eq!(
        (status, &said["people"][0]["known"]),
        (200, &json!("from_there"))
    );
    // Refusal: a key that is good for other apps alone learns nothing about this one.
    let narrow = "SET session_replication_role = replica; UPDATE keys SET only_named_apps = true";
    there.server.database.run(narrow).await;
    let (status, said) = asks(json!({})).await;
    assert_eq!(
        (status, &said["code"]),
        (403, &json!("other_apps")),
        "{said:#}"
    );
}

/// Whoever joined here meanwhile is nobody there. The app is ready all the same, and they are named.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_joined_here_meanwhile_does_not_hold_an_app_up() {
    let mut there = Move::of([person(1, "Kim Aziz"), person(2, "Lee Hart")].to_vec()).await;
    there.whole().await;
    let key = there.key().await;
    let lee = "(SELECT person_id FROM memberships WHERE address = 'person2@example.com')";
    let joined = format!(
        "SET session_replication_role = replica;
        DELETE FROM app_person_ids WHERE person_id = {lee};
        DELETE FROM known_elsewhere WHERE person_id = {lee}"
    );
    there.server.database.run(joined).await;
    let gone = there.people.lock().unwrap().as_array_mut().unwrap().pop();
    assert!(gone.is_some());
    let (exit, said, app) = there.checks(&key, "wiki");
    assert_eq!((exit, &app["switch"]), (0, &json!("yes")), "{said}");
    assert_eq!(app["not_looked_at"], json!(["person2@example.com"]));
}

/// Once an app's ids are kept, the same command does not say that there are none, whatever is another by then.
#[tokio::test(flavor = "multi_thread")]
async fn ids_that_are_kept_are_not_said_to_be_missing() {
    for by_username in [true, false] {
        let mut all = [person(1, "Kim Aziz"), person(2, "Robin Lee")].to_vec();
        if by_username {
            all[0]["sub_mode"] = json!("user_username");
        }
        let mut there = Move::of(all).await;
        let id = there.whole().await;
        let again = format!("--move {id}");
        let (_, said) = there.types(&again);
        assert!(said.contains("it knows 2 of 2 again"), "{said}");
        if by_username {
            there.people.lock().unwrap()[1]["username"] = json!("robin-new");
        } else {
            let south = Uuid::now_v7();
            let serves = format!(
                "INSERT INTO organizations (id, name, title) VALUES ('{south}', 'south', 'Southwind');
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                    SELECT organization_id, id, '{south}' FROM apps"
            );
            there.server.database.run(serves).await;
        }
        let (_, said) = there.types(&again);
        assert_eq!(
            there.value("SELECT count(*) FROM app_person_ids").await,
            "2"
        );
        for untrue in ["no ids are kept", "takes everybody"] {
            assert!(!said.contains(untrue), "{untrue}: {said}");
        }
        assert!(
            said.contains("no more ids are kept than the 2 from before, of 2"),
            "{said}"
        );
        assert_eq!(
            said.contains("Do not switch this app"),
            by_username,
            "{said}"
        );
        let (_, said) = there.types(&format!("{again} --json"));
        let said: Value = serde_json::from_str(&said).unwrap();
        let wiki = &said["apps"][0];
        assert_eq!(
            (&wiki["kept"], &wiki["kept_before"]),
            (&json!(2), &json!(2))
        );
        let otherwise = wiki["kept_otherwise"].as_array().unwrap().len();
        assert_eq!(otherwise, usize::from(by_username), "{wiki:#}");
    }
}

/// Whoever gets no id by the page is counted and named by the command too.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_gets_no_id_by_the_page_is_named_when_the_others_do() {
    let names = ["Kim Aziz", "Lee Hart", "Robin Lee", "Sam Roe"];
    let mut all: Vec<_> = (1..)
        .zip(names)
        .map(|(at, name)| person(at, name))
        .collect();
    all[0]["uid"] = json!("Same");
    all[1]["uid"] = json!("same");
    let mut there = Move::of(all).await;
    let id = there.whole().await;
    let (_, said) = there.types(&format!("--move {id}"));
    assert!(said.contains("it knows 2 of 4 again"), "{said}");
    let (_, named) = said
        .split_once("2 are not, and would start from nothing in it:")
        .unwrap();
    assert!(
        named.contains("Kim Aziz") && named.contains("Lee Hart"),
        "{said}"
    );
}

/// Refusal: nobody gets a sign-in name that they could write themselves, also when they can only since the yes. It
/// could be the free name of somebody who left (R41).
#[tokio::test(flavor = "multi_thread")]
async fn whoever_can_write_their_sign_in_name_keeps_the_one_that_they_came_with() {
    let writes = json!({ "goauthentik.io/user/can-change-username": true });
    for since_the_yes in [false, true] {
        let mut there = Move::of([person(1, "Kim Aziz"), person(2, "Lee Hart")].to_vec()).await;
        there.whole().await;
        let change = |people: &Mutex<Value>, key: &str, to: Value| {
            people.lock().unwrap()[0][key] = to;
        };
        change(&there.people, "username", json!("boss"));
        if !since_the_yes {
            change(&there.people, "attributes", writes.clone());
        }
        let (id, path) = there.asks();
        let page = there.owner.0.get(&path).await.body;
        let right = page.contains("1 person gets another sign-in name here");
        assert_eq!(right, since_the_yes, "{page}");
        there.says_yes(&path).await;
        change(&there.people, "attributes", writes.clone());
        let done = there.brings(&id, "");
        assert_eq!(done["sign_in_names_put_right"], 0, "{done:#}");
        let kept = there
            .value("SELECT string_agg(name_there, ' ' ORDER BY id_there) FROM known_elsewhere");
        assert_eq!(kept.await, "login1 login2");
    }
}

/// Refusal R41: an app that is told a sign-in name of somebody who has another one there is not said to know everybody
/// again, also when the ids are right and when they were left out of this run. And nobody gets a name of which the
/// owner read that it stays, also when nothing is in its way any more.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_is_told_a_name_that_stays_is_not_said_to_be_right() {
    let all = ["Kim Aziz", "Lee Hart", "Max Roth", "Ann Same"];
    let all = all.iter().zip(1..).map(|(name, number)| {
        let mut one = person(number, name);
        one["is_told_by_login"] = json!(true);
        one
    });
    let mut there = Move::of(all.collect()).await;
    there.whole().await;
    let people = there.people.clone();
    let set = |at: usize, key: &str, to: Value| people.lock().unwrap()[at][key] = to;
    // Max left, and Kim has their name there by now. It is still that of Max here.
    set(2, "username", json!("max"));
    set(2, "is_active", json!(false));
    set(0, "username", json!("login3"));
    set(1, "username", json!("lee"));
    // Ann can change theirs, until the owner has read it.
    set(3, "username", json!("ann"));
    let writes = json!({ "goauthentik.io/user/can-change-username": true });
    set(3, "attributes", writes);
    let (id, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    assert!(
        page.contains("can change the one at the old login themselves"),
        "{page}"
    );
    there.says_yes(&path).await;
    set(3, "attributes", json!({}));
    set(1, "username", json!("lee.hart"));

    let done = there.brings(&id, "");
    assert_eq!(names(&done["not_brought"]), [("Lee Hart", "changed_there")]);
    let others = [
        ("Ann Same", "came_with_another_login"),
        ("Kim Aziz", "came_with_another_login"),
        ("Lee Hart", "came_with_another_login"),
    ];
    assert_eq!(names(&done["other_sign_in_name"]), others);
    assert_eq!(names(&done["gone_there"]), [("Max Roth", "gone_there")]);
    assert_eq!(done["apps"][0]["kept"], done["apps"][0]["of"]);
    assert_eq!(done["apps"][0]["told_another_sign_in_name"], 4);
    let kept = "SELECT string_agg(name_there, ' ' ORDER BY id_there) FROM known_elsewhere";
    assert_eq!(there.value(kept).await, "login1 login2 login3 login4");
    let (_, said) = there.types(&format!("--move {id}"));
    for says in [
        "They came with the sign-in name login1, and have login3 there by now.",
        "They came with the sign-in name login2, and have lee.hart there by now. That is not as the owner read it",
        "Until then, do not switch an app that is told one.",
        "4 people are here with one that is not what they sign in with there, as said above. Where it is not their own, do not switch this app",
    ] {
        assert!(said.contains(says), "{says}: {said}");
    }
    assert!(
        !said.contains(" again.\n") && !said.contains("it knows"),
        "{said}"
    );

    // Max is back, each has a name of their own there, and the owner reads it. Then it is right.
    set(2, "username", json!("login3"));
    set(2, "is_active", json!(true));
    set(0, "username", json!("kim"));
    let (id, path) = there.asks();
    there.says_yes(&path).await;
    let (_, said) = there.types(&format!("--move {id}"));
    assert!(said.contains("it knows 4 of 4 again."), "{said}");
    assert!(!said.contains("do not switch"), "{said}");
    assert_eq!(there.value(kept).await, "kim lee.hart login3 ann");
}

/// Refusal R41: whoever wrote what they sign in as in authentik themselves, by its log, is named with it on the page and
/// by the command, also when they come for the first time. The owner may say yes to it all the same.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_wrote_their_sign_in_name_is_named_as_known() {
    let all = ["Kim Aziz", "Lee Hart"].iter().zip(1..);
    let all = all.map(|(name, number)| {
        let mut one = person(number, name);
        one["is_told_by_login"] = json!(true);
        // Since the log goes back, so that of Lee it is known that they wrote nothing.
        one["date_joined"] = json!("2026-06-02T10:00:00Z");
        one
    });
    let mut there = Move::of(all.collect()).await;
    let people = there.people.clone();
    people.lock().unwrap()[0]["wrote_login"] = json!("login1");
    let known = "Kim Aziz wrote this sign-in name themselves.";
    for (login, right) in [("login1", 0), ("kim", 1)] {
        people.lock().unwrap()[0]["username"] = json!(login);
        people.lock().unwrap()[0]["wrote_login"] = json!(login);
        let (id, path) = there.asks();
        let page = there.owner.0.get(&path).await.body;
        assert!(
            page.contains(known) && !page.contains("may have written"),
            "{page}"
        );
        there.says_yes(&path).await;
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("from-authentik");
        let done = there.brings(&id, &format!("--into {}", folder.display()));
        assert_eq!(done["sign_in_names_put_right"], right);
        if right == 0 {
            there.applies(&folder).await;
        }
        let done = there.brings(&id, "");
        let wrote = &done["wrote_sign_in_name_themselves"];
        assert_eq!(names(wrote), [("Kim Aziz", "wrote_sign_in_name")]);
        assert_eq!(done["apps"][0]["told_sign_in_name_they_wrote"], 1);
        let (_, said) = there.types(&format!("--move {id}"));
        for says in [
            "Wrote the sign-in name themselves that they have in authentik:",
            &format!("An app that is told one is told {login}. Look whether it is their own"),
            "1 person wrote theirs themselves, as said above.",
        ] {
            assert!(said.contains(says), "{says}: {said}");
        }
        assert!(!said.contains("it knows"), "{said}");
    }
}

/// Refusal R41: somebody wrote the sign-in name of the boss themselves, and an admin there put it right, as the command
/// says. Of the name that they were given then nobody says that they wrote it: it would look like the wrong one.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_was_put_right_there_is_not_said_to_be_their_own_writing() {
    let mut kim = person(1, "Kim Aziz");
    kim["is_told_by_login"] = json!(true);
    kim["date_joined"] = json!("2026-06-02T10:00:00Z");
    kim["username"] = json!("robin.boss");
    kim["wrote_login"] = json!("robin.boss");
    let mut there = Move::of(vec![kim]).await;
    let known = "wrote this sign-in name themselves";
    let (_, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    assert!(page.contains(known), "{page}");
    there.whole().await;
    there.people.lock().unwrap()[0]["username"] = json!("kim.aziz");
    let (id, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    assert!(!page.contains(known), "{page}");
    there.says_yes(&path).await;
    let done = there.brings(&id, "");
    assert_eq!(done["sign_in_names_put_right"], 1);
    assert_eq!(done["wrote_sign_in_name_themselves"], json!([]));
}

/// Refusal R41: whoever is here is named as having written their sign-in name also when this run left them out, and
/// whoever is not here is not. Of how many nobody can say it is said as well, with where they are named.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_left_out_and_is_here_is_named_as_having_written_theirs() {
    let all = ["Kim Aziz", "Lee Hart", "Max Roth"].iter().zip(1..);
    let all = all.map(|(name, number)| {
        let mut one = person(number, name);
        one["is_told_by_login"] = json!(true);
        // Max was there before the log begins.
        if number < 3 {
            one["date_joined"] = json!("2026-06-02T10:00:00Z");
            one["wrote_login"] = json!(format!("login{number}"));
        }
        one
    });
    let mut there = Move::of(all.collect()).await;
    let people = there.people.clone();
    let set = |at: usize, key: &str, to: &str| people.lock().unwrap()[at][key] = json!(to);
    let id = there.agreed().await;
    set(1, "name", "Lee Hart Since");
    let done = there.brings(&id, "");
    let left_out = |done: &Value, name| {
        assert_eq!(names(&done["not_brought"]), [(name, "changed_there")]);
    };
    let wrote = |done: &Value| {
        let wrote = &done["wrote_sign_in_name_themselves"];
        assert_eq!(names(wrote), [("Kim Aziz", "wrote_sign_in_name")]);
        assert_eq!(done["may_have_written_sign_in_name"], 1);
    };
    left_out(&done, "Lee Hart");
    wrote(&done);

    // Lee is as before, but only in the page: they never came. Kim did, and is left out by now.
    set(0, "name", "Kim Aziz Since");
    let done = there.brings(&id, "");
    assert_eq!(
        names(&done["not_brought"]),
        [("Kim Aziz", "changed_there"), ("Lee Hart", "changed_there")]
    );
    let named = &done["wrote_sign_in_name_themselves"];
    assert_eq!(names(named), [("Kim Aziz Since", "wrote_sign_in_name")]);

    let (_, said) = there.types(&format!("--move {id}"));
    let says = "Of 1 person nobody can say whether they wrote the sign-in name themselves that they have in authentik. The page that the owner read names them.";
    assert!(said.contains(says), "{said}");
    let (_, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    assert!(page.contains("may have written that themselves"), "{page}");
}

/// Once ids are kept, a later page on which nothing can be read of the app does not make the command say that there
/// are none.
#[tokio::test(flavor = "multi_thread")]
async fn ids_that_are_kept_are_not_said_to_be_missing_when_the_app_cannot_be_read() {
    let mut there = Move::of(vec![person(1, "Kim Aziz"), person(2, "Robin Lee")]).await;
    there.whole().await;
    // authentik fails by now when it is asked what the app is told.
    for one in there.people.lock().unwrap().as_array_mut().unwrap() {
        one["is_not_told"] = json!(true);
    }
    let (id, path) = there.asks();
    there.says_yes(&path).await;
    let (exit, said) = there.types(&format!("--move {id}"));
    assert_eq!(exit, 0, "{said}");
    let (_, json) = there.types(&format!("--move {id} --json"));
    let json: Value = serde_json::from_str(&json).unwrap();
    let wiki = &json["apps"][0];
    assert_eq!(
        (&wiki["kept"], &wiki["of"]),
        (&json!(2), &json!(2)),
        "{wiki:#}"
    );
    assert_eq!(
        there.value("SELECT count(*) FROM app_person_ids").await,
        "2"
    );
    for untrue in ["no ids are kept", "takes everybody"] {
        assert!(!said.contains(untrue), "{untrue}: {said}");
    }
}

const THREE: [&str; 3] = ["Kim Aziz", "Lee Hart", "Max Roth"];

impl Move {
    /// Three people, of whom Wiki is told by the name with which they sign in.
    async fn of_three() -> Self {
        let all = (1..).zip(THREE).map(|(at, name)| {
            let mut one = person(at, name);
            one["is_told_by_login"] = json!(true);
            one["has_digits"] = json!(true);
            one
        });
        Self::of(all.collect()).await
    }

    /// Kim and Max belong to the other one too, and can open the app from there.
    async fn opens_to_southwind(&self) {
        let other = "INSERT INTO organizations (id, name, title) VALUES (gen_random_uuid(), 'southwind', 'Southwind');
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                SELECT gen_random_uuid(), o.id, m.person_id, m.name, m.address, true
                FROM organizations o, memberships m
                WHERE o.name = 'southwind' AND m.name IN ('Kim Aziz', 'Max Roth');
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT a.organization_id, a.id, o.id FROM apps a, organizations o WHERE o.name = 'southwind';
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), o.id, a.id, m.id FROM apps a, organizations o
                JOIN memberships m ON m.organization_id = o.id WHERE o.name = 'southwind'";
        self.server.database.run(other).await;
    }

    /// As its owner closes it.
    async fn closes_to_southwind(&mut self) {
        let here = "/api/v1/organizations/northwind-dental/apps/wiki/organizations";
        let open = self.owner.0.get(here).await.json();
        let open = open["items"].as_array().unwrap().iter();
        let mut open = open.map(|one| one["id"].as_str().unwrap());
        let own = self
            .value("SELECT id FROM organizations WHERE name = 'northwind-dental'")
            .await;
        let other = open.find(|one| *one != own).unwrap();
        let closed = self.owner.0.delete(&format!("{here}/{other}")).await;
        assert!((200..300).contains(&closed.status), "{}", closed.body);
    }

    /// Max, signed in.
    async fn max(&self) -> Browser {
        let mut max = self.server.browser();
        let sent = [("address", "person3@example.com"), ("password", PASSWORD)];
        let page = max.fill_in("/sign-in/password", &sent).await;
        let digits = Totp::kept(ItsDatabase::KEY).unwrap();
        let digits = digits.digits_at(OffsetDateTime::now_utc());
        max.fill_in(&page.onward(), &[("code", &digits)]).await;
        max
    }
}

/// Refusal R41: once an app is open to another organization, the names and the ids that are kept for it stay for
/// everybody alike, whoever opened it from where, also when it is closed again.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_name_stays_for_everybody_once_an_app_is_open_to_others() {
    for closes in [false, true] {
        let names = THREE;
        let mut there = Move::of_three().await;
        there.whole().await;
        let key = there.key().await;
        there.opens_to_southwind().await;
        for (at, login) in ["kim.a", "lee.h", "max.r"].into_iter().enumerate() {
            let mut people = there.people.lock().unwrap();
            people[at]["username"] = json!(login);
            people[at]["uid"] = json!(format!("hash-new-{at}"));
        }
        let mut max = there.max().await;

        let mut before = None;
        for opens in [false, true] {
            if opens {
                there.opens_from(&mut max, "southwind").await;
            }
            if opens && closes {
                there.closes_to_southwind().await;
            }
            let (_, path) = there.asks();
            let page = there.owner.0.get(&path).await.body;
            assert!(
                page.contains("3 people keep another sign-in name here"),
                "{page}"
            );
            let wrong = "What was copied for Wiki is not right any more for 3 people";
            assert!(page.contains(wrong), "{page}");
            for right in [
                "is put right for",
                "gets another sign-in name",
                "get another sign-in name",
            ] {
                assert!(!page.contains(right), "{right}: {page}");
            }
            let of = |line: &&str| names.iter().any(|name| line.contains(name));
            let lines: Vec<_> = page.lines().filter(of).map(ToOwned::to_owned).collect();
            let (_, _, mut check) = there.checks(&key, "wiki");
            // That it is open to others is said of the app, and until when none is kept once it is closed.
            check["other_organizations"].take();
            check["no_ids_until"].take();
            let read = (lines, check);
            assert_eq!(*before.get_or_insert_with(|| read.clone()), read);
        }

        let (id, path) = there.asks();
        there.says_yes(&path).await;
        let done = there.brings(&id, "");
        assert_eq!(done["sign_in_names_put_right"], 0, "{done:#}");
        assert_eq!(done["other_sign_in_name"].as_array().unwrap().len(), 3);
        let changed = "SELECT count(*) FROM audit_log WHERE kind = 'brought_name_changed'";
        assert_eq!(there.value(changed).await, "0");
        let kept = "SELECT string_agg(k.name_there || ' ' || i.called, ', ' ORDER BY k.id_there)
            FROM known_elsewhere k JOIN app_person_ids i USING (organization_id, person_id)";
        let as_they_came = "login1 hash-1, login2 hash-2, login3 hash-3";
        assert_eq!(there.value(kept).await, as_they_came);
    }
}

/// Refusal R41: who came to an app from another organization, and whether anybody did, is told to nobody here when the
/// ids are kept. The page, `check` and the command say one time, a day after the closing, and after it they go on.
#[tokio::test(flavor = "multi_thread")]
async fn that_an_app_was_opened_from_elsewhere_is_told_to_nobody_here() {
    for opens in [false, true] {
        let mut there = Move::of_three().await;
        // They are brought, and the app is made after that, so no id is kept yet.
        let id = there.agreed().await;
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("from-authentik");
        there.brings(&id, &format!("--into {}", folder.display()));
        there.applies(&folder).await;
        let key = there.key().await;
        there.opens_to_southwind().await;
        if opens {
            let mut max = there.max().await;
            there.opens_from(&mut max, "southwind").await;
        }
        let (_, path) = there.asks();
        let page = there.owner.0.get(&path).await.body;
        let open =
            "What Wiki knows people by is not copied while it is open to another organization";
        assert!(page.contains(open), "{page}");
        assert!(!page.contains("find their own things again"), "{page}");
        let times = THREE.map(|name| page.matches(name).count());
        assert_eq!(times, [times[0]; 3], "{page}");
        there.closes_to_southwind().await;

        let (id, path) = there.asks();
        let page = there.owner.0.get(&path).await.body;
        there.says_yes(&path).await;
        let done = there.brings(&id, "");
        let wiki = &done["apps"][0];
        assert_eq!(wiki["code"], "app_served_others", "{wiki:#}");
        assert_eq!((&wiki["kept"], &wiki["of"]), (&json!(0), &json!(3)));
        assert_eq!(wiki["not_kept"], json!([]));
        let kept = "SELECT count(*) FROM audit_log WHERE kind = 'app_person_id_kept'";
        assert_eq!(there.value(kept).await, "0");
        let (exit, _, check) = there.checks(&key, "wiki");
        assert_eq!(exit, 11, "{check:#}");
        let until = check["no_ids_until"].as_str().unwrap();
        let form = &time::format_description::well_known::Rfc3339;
        let until = OffsetDateTime::parse(until, form).unwrap();
        let said = hallkeep_core::day_and_time(until);
        assert!(
            wiki["fix"].as_str().unwrap().contains(&said),
            "{said}: {wiki:#}"
        );
        // Whoever wants its secret now reads from when on the ids can be kept.
        let (exit, _, refused) = there.tries_elsewhere(&key, &["app", "new-secret", "wiki"]);
        let wait = format!("wait until {said}");
        assert!(exit == 6 && refused.contains(&wait), "{refused}");
        let of_wiki = format!("What Wiki knows people by is not copied before {said}");
        assert!(page.contains(&of_wiki), "{page}");
        // What is said of one of them is said of all.
        for text in [&page, &check.to_string(), &wiki.to_string()] {
            let times = THREE.map(|name| text.matches(name).count());
            assert_eq!(times, [times[0]; 3], "{text}");
        }

        let day = "SET session_replication_role = replica;
            UPDATE audit_log SET at = at - interval '1442 minutes' WHERE kind = 'app_closed_to'";
        there.server.database.run(day).await;
        let (id, path) = there.asks();
        assert!(
            !there
                .owner
                .0
                .get(&path)
                .await
                .body
                .contains("is not copied before")
        );
        there.says_yes(&path).await;
        let done = there.brings(&id, "");
        assert_eq!(done["apps"][0]["kept"], 3, "{opens}: {done:#}");
    }
}

/// Refusal R41: an app that was here before under the short name of one there is not taken for it without a word.
/// Whoever says yes reads both before, and the command says it as it keeps the ids.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_was_here_before_is_not_taken_for_another_without_a_word() {
    let mut program = person(3, "Outpost");
    program["type"] = json!("internal_service_account");
    let all = [person(1, "Kim Aziz"), person(2, "Lee Boro"), program];
    let mut there = Move::of(all.to_vec()).await;
    let key = there.key().await;
    let (old, new) = (
        "https://wiki.example.com/back",
        "https://desk.example.com/back",
    );
    let add = ["app", "add", "wiki", "--title", "Desk", "--redirect", new];
    there.types_elsewhere(&key, &add);
    let asks = "Is Wiki at the old login the same app as Desk here?";
    let may_be = "It may be another app than Wiki at authentik";

    let (exit, said) = there.types("");
    assert!(
        exit == 0 && said.contains("1 service account is there"),
        "{said}"
    );
    assert!(said.contains(": login3. If it asks"), "{said}");
    let (id, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    for part in [
        asks,
        old,
        new,
        "told of up to 2 people",
        "Look at this before you say yes",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert!(!page.contains("find their own things again"), "{page}");
    there.says_yes(&path).await;
    let (exit, said) = there.types(&format!("--move {id}"));
    assert_eq!(exit, 0, "{said}");
    for part in [may_be, old, new, "an id is kept of 2 of 2."] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("it knows 2 of 2 again"), "{said}");

    // The next run says it again, and the next page does not: an owner read it and said yes.
    let (_, said) = there.types(&format!("--move {id}"));
    assert!(
        said.contains(may_be) && !said.contains("it knows"),
        "{said}"
    );
    let (_, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    assert!(!page.contains(asks), "{page}");

    // With one address of both it is the same app, and nothing is said.
    there
        .server
        .database
        .run("DELETE FROM app_person_ids")
        .await;
    let both = [
        "app",
        "change",
        "wiki",
        "--redirect",
        new,
        "--redirect",
        old,
    ];
    there.types_elsewhere(&key, &both);
    let (id, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    assert!(
        !page.contains(asks) && page.contains("find their own things again"),
        "{page}"
    );
    there.says_yes(&path).await;
    let (_, said) = there.types(&format!("--move {id}"));
    assert!(
        !said.contains(may_be) && said.contains("it knows 2 of 2 again"),
        "{said}"
    );
}

/// Refusal R41: that an app may be another is said for as long as no owner has read it, also of one that was added
/// while the people came, and however the run ends. `check` is no yes to it, and whoever knows it from before is not
/// sent to the way that would give the wrong app the same ids again.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_of_which_no_owner_read_is_said_to_be_another_until_one_has() {
    let all = [
        person(1, "Kim Aziz"),
        person(2, "Lee Boro"),
        person(3, "Max Cole"),
    ];
    let mut there = Move::of(all.to_vec()).await;
    let key = there.key().await;
    let id = there.agreed().await;
    let with = format!("--move {id}");
    let may_be = "It may be another app than Wiki";
    let asks = "Is Wiki at the old login the same app as Desk here?";

    let back = "https://desk.example.com/back";
    let add = ["app", "add", "desk", "--title", "Desk", "--redirect", back];
    there.types_elsewhere(&key, &add);

    there.slow_third().await;
    let mut first = there.command(&with);
    let first = first.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let first = first.unwrap();
    there.is_slow().await;
    // By hand, since a command waits until the third one is in.
    let named =
        "SET session_replication_role = replica; UPDATE apps SET name = 'wiki' WHERE name = 'desk'";
    there.server.database.run(named).await;
    let done = first.wait_with_output().unwrap();
    let said = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
    assert!(
        said.contains(may_be) && said.contains("an id is kept of 3 of 3."),
        "{said}"
    );
    there
        .server
        .database
        .run("DROP TRIGGER slow ON known_elsewhere")
        .await;
    for _ in 0..2 {
        let (exit, said) = there.types(&with);
        assert!(exit == 0 && said.contains(may_be), "{said}");
        assert!(!said.contains("it knows 3 of 3 again"), "{said}");
    }

    // Whoever can open it is known to it as authentik has them, and it is no yes.
    for number in 1..=3 {
        let who = format!("person{number}@example.com");
        let grant = ["access", "grant", "--app", "wiki", "--person", &who];
        there.types_elsewhere(&key, &grant);
    }
    let (exit, said, app) = there.checks(&key, "wiki");
    assert_eq!((exit, &app["switch"]), (11, &json!("needs_more")), "{said}");
    assert!(
        said.contains(may_be) && !said.contains("it can be switched"),
        "{said}"
    );

    // The page of the next day asks, and says that the ids are there already.
    let (id, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    for part in [
        asks,
        back,
        "knows 3 people by",
        "added anew under another short name",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    for untrue in ["makes nobody somebody else", "find their own things again"] {
        assert!(!page.contains(untrue), "{untrue}: {page}");
    }

    // One of them opened it from here, and no id is kept of anybody.
    let opened = "SET session_replication_role = replica; DELETE FROM app_person_ids;
        INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
        SELECT m.organization_id, m.id, a.id, now(), 'wiki', 'Desk' FROM memberships m, apps a
        WHERE m.address = 'person3@example.com' AND a.name = 'wiki'";
    there.server.database.run(opened).await;
    there.says_yes(&path).await;
    // The run ends at the ids, and says it all the same.
    let fails = "CREATE FUNCTION fails() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN RAISE EXCEPTION 'no'; END $$;
        CREATE TRIGGER fails BEFORE INSERT ON app_person_ids FOR EACH ROW EXECUTE FUNCTION fails()";
    there.server.database.run(fails).await;
    let (exit, said) = there.types(&format!("--move {id}"));
    assert!(
        exit != 0 && said.contains("It stopped at the ids of wiki"),
        "{said}"
    );
    assert!(said.contains(may_be), "{said}");
    let works = "DROP TRIGGER fails ON app_person_ids";
    there.server.database.run(works).await;
    let (_, said) = there.types(&format!("--move {id}"));
    assert!(
        said.contains("First settle what is said above") && !said.contains("What works is to add"),
        "{said}"
    );
    let (_, path) = there.asks();
    let page = there.owner.0.get(&path).await.body;
    assert!(!page.contains(asks), "{page}");
    let (exit, said, app) = there.checks(&key, "wiki");
    assert_eq!((exit, &app["switch"]), (11, &json!("no")), "{said}");
    let (first, then) = (
        said.find(may_be),
        said.find("If it is the same app, go by this"),
    );
    assert!(first.is_some() && first < then, "{said}");
    assert!(then < said.find("--for-good"), "{said}");
}

/// Refusal R41: also an app that is another only since the run looked at it, and before its ids were kept, is said to
/// be perhaps another by that run.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_is_another_as_its_ids_are_kept_is_said_to_be_by_that_run() {
    let all = [person(1, "Kim Aziz"), person(2, "Lee Boro")];
    let mut there = Move::of(all.to_vec()).await;
    let key = there.key().await;
    let back = "https://wiki.example.com/back";
    let add = ["app", "add", "wiki", "--title", "Desk", "--redirect", back];
    there.types_elsewhere(&key, &add);
    let id = there.agreed().await;
    // As the first id goes in, and so after the last look before it.
    let becomes = "CREATE FUNCTION becomes() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS $$ BEGIN
            UPDATE hallkeep.oidc_connections SET redirect_addresses = ARRAY['https://desk.example.com/back'];
            RETURN NULL; END $$;
        CREATE TRIGGER becomes AFTER INSERT ON app_person_ids
            FOR EACH STATEMENT EXECUTE FUNCTION becomes()";
    there.server.database.run(becomes).await;
    let (exit, said) = there.types(&format!("--move {id}"));
    assert!(
        exit == 0 && said.contains("an id is kept of 2 of 2."),
        "{said}"
    );
    assert!(said.contains("It may be another app than Wiki"), "{said}");
    assert!(!said.contains("it knows 2 of 2 again"), "{said}");
}
