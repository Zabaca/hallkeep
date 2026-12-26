//! An agent that speaks MCP, against the running program: what it can do, what waits for a person, and
//! what it is told. Run with `--nocapture` it prints all that is said.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use hallkeep_core::{Acting, Management, NewKey, Role, Sessions, SignedInBy};
use hallkeep_keys::{RandomToken, TokenKind};
use hallkeep_store::Store;
use hallkeep_store::testing::{Fixture, Side};
use serde_json::{Value, json};
use support::{Browser, ISSUER, SESSION, Server, field};
use tempfile::TempDir;
use time::{Duration, OffsetDateTime};

struct Place {
    server: Server,
    store: Store,
    a: Side,
}

/// `hallkeep mcp`, and the lines between it and whoever started it.
struct Agent {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    asked: u32,
    _home: TempDir,
}

impl Place {
    async fn new() -> Self {
        let Fixture {
            store, a, database, ..
        } = Fixture::create().await;
        database
            .run("DELETE FROM approvals; DELETE FROM access_lost; DELETE FROM key_ring_checks")
            .await;
        Self {
            server: Server::over(database, store.clone()),
            store,
            a,
        }
    }

    /// A key that was made at the machine, so that it goes back to nobody.
    async fn key(&self, agent: &str, role: Role) -> String {
        let secret = RandomToken::new(TokenKind::Key).unwrap();
        let now = OffsetDateTime::now_utc();
        let new = NewKey {
            agent: agent.to_owned(),
            role: Some(role),
            read_only: false,
            apps: None,
            expires_at: now + Duration::days(30),
            may_end_sooner: false,
            hash: *secret.hash().as_bytes(),
        };
        let by = Acting::operator(self.a.organization);
        self.store.add_key(&by, &new, None, now).await.unwrap();
        secret.expose().to_owned()
    }

    async fn admin(&self) -> Browser {
        let token = RandomToken::new(TokenKind::Session).unwrap();
        let hash = *token.hash().as_bytes();
        let now = OffsetDateTime::now_utc();
        let person = self.a.admin.person;
        let by = SignedInBy::Passkey;
        let started = self.store.start_session(person, by, hash, now).await;
        started.unwrap().unwrap();
        let mut browser = self.server.browser();
        let cookie = (SESSION.to_owned(), token.expose().to_owned());
        browser.cookies.extend([cookie]);
        browser
    }

    fn mcp(&self, key: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hallkeep"));
        command
            .arg("mcp")
            .env_clear()
            .env("HALLKEEP_SERVER", &self.server.base)
            .env("HALLKEEP_KEY", key)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn agent(&self, key: &str) -> Agent {
        let home = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let mut child = self.mcp(key).env("HOME", home.path()).spawn().unwrap();
        Agent {
            to: child.stdin.take(),
            from: BufReader::new(child.stdout.take().unwrap()),
            child,
            asked: 0,
            _home: home,
        }
    }
}

impl Agent {
    fn send(&mut self, message: &Value) {
        writeln!(self.to.as_mut().unwrap(), "{message}").unwrap();
    }

    fn hears(&mut self) -> Value {
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line:?}"))
    }

    /// As the protocol of 2026-07-28 has it: each request stands alone and says what it speaks.
    fn asks(&mut self, method: &str, mut params: Value) -> Value {
        self.asked += 1;
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let id = self.asked;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let heard = self.hears();
        assert_eq!(
            (&heard["jsonrpc"], &heard["id"]),
            (&json!("2.0"), &json!(id))
        );
        heard
    }

    /// What the tool said, and whether that was a mistake.
    fn calls(&mut self, tool: &str, arguments: Value) -> (Value, bool) {
        println!("> {tool} {arguments}");
        let params = json!({ "name": tool, "arguments": arguments });
        let heard = self.asks("tools/call", params)["result"].clone();
        let said = heard["structuredContent"].clone();
        println!("{said:#}\n");
        // Those that show a model text alone show it the same.
        let text = heard["content"][0]["text"].as_str().unwrap();
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), said);
        assert!(
            !text.contains('\u{2014}') && !text.contains("/api/v1"),
            "{text}"
        );
        (said, heard["isError"] == true)
    }

    fn does(&mut self, tool: &str, arguments: Value) -> Value {
        let (said, wrong) = self.calls(tool, arguments);
        assert!(!wrong, "{said}");
        said
    }

    fn fails(&mut self, tool: &str, arguments: Value) -> Value {
        let (said, wrong) = self.calls(tool, arguments);
        assert!(wrong, "{said}");
        said
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn theirs(text: &str) -> Value {
    json!({ "text_by_others": text })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_connects_an_app_and_is_stopped_at_making_an_admin() {
    let place = Place::new().await;
    let key = place.key("ops", Role::Admin).await;
    let mut agent = place.agent(&key);

    let here = agent.does("what_is_here", json!({}));
    assert_eq!(here["organization"]["name"], theirs("org-a"));
    assert_eq!(
        here["you"],
        json!({ "name": theirs("ops"), "role": "admin" })
    );

    let app = json!({
        "name": "notes", "title": "Notes", "redirect_addresses": ["https://notes.example.com/callback"],
    });
    let added = agent.does("add_app", app.clone());
    let enter = &added["enter_in_the_app"];
    assert_eq!(enter["issuer"], ISSUER);
    let secret = enter["client_secret"].as_str().unwrap();
    assert!(secret.starts_with("hk_"), "{added}");
    let twice = agent.fails("add_app", app);
    assert_eq!(twice["code"], "name_taken", "{twice}");

    let nobody = agent.does("who_can_use", json!({ "app": "notes" }));
    assert_eq!(nobody["people"], json!([]));
    let groups = agent.does("what_is_here", json!({ "what": "groups" }));
    let group = groups["groups"][0]["name"]["text_by_others"].as_str();
    let group = group.unwrap().to_owned();
    let give = json!({ "app": "notes", "group": group });
    let given = agent.does("give_access", give.clone());
    assert_eq!(given["access"]["group"]["name"], theirs(&group));
    assert_eq!(
        agent.fails("give_access", give)["code"],
        "already_has_access"
    );
    let who = agent.does("who_can_use", json!({ "app": "notes" }));
    let first = who["people"][0].clone();
    assert_eq!(first["can_open_it"], true, "{who}");
    assert_eq!(first["through"][0]["group"], theirs(&group));

    // One of a few changes: it makes someone an admin, so all of it waits.
    let member = place.a.member.membership;
    let file = format!(
        "[roles]\nadmin = [\"{member}\", \"{}\"]\n",
        place.a.admin.membership
    );
    let plan = agent.does("plan_changes", json!({ "text": file }));
    let says = plan["changes"].to_string();
    assert!(says.contains("admin"), "{plan}");
    let apply = json!({ "plan": plan["plan"] });
    let waits = agent.does("apply_plan", apply.clone());
    assert_eq!(
        (&waits["waits"], &waits["done"]),
        (&json!(true), &json!(false))
    );
    let roles = "SELECT count(*) FROM membership_roles m JOIN roles r ON r.id = m.role_id
        WHERE r.key = 'admin' AND m.membership_id = '";
    let roles = format!("{roles}{member}'");
    assert_eq!(place.server.database.value(&roles).await, "0");
    // The same again asks nobody twice.
    let again = agent.does("apply_plan", apply);
    assert_eq!(again["page"], waits["page"]);
    let waiting = agent.does("what_is_here", json!({ "what": "waiting" }));
    assert_eq!(waiting["changes"][0]["state"], "waits");

    let page = waits["page"].as_str().unwrap();
    let path = page.strip_prefix(ISSUER).unwrap();
    let mut admin = place.admin().await;
    let page = admin.get(path).await;
    let sent = format!(
        "form={}&seen={}&answer=yes",
        page.form_token(),
        field(&page.body, "seen")
    );
    assert_eq!(admin.submit(path, sent).await.status, 303);
    assert_eq!(place.server.database.value(&roles).await, "1");
    let waiting = agent.does("what_is_here", json!({ "what": "waiting" }));
    assert_eq!(waiting["changes"][0]["state"], "approved");
    let log = agent.does("search_log", json!({ "kind": "role_given" }));
    assert_eq!(log["entries"][0]["by"]["name"], theirs("ops"));
    assert_eq!(log["entries"][0]["approved_by"], theirs("admin"));

    // Inviting somebody goes at once and hands the agent no link. To be handed it waits, and so does
    // inviting an admin.
    let no_mail = "DELETE FROM mail_settings";
    place.server.database.run(no_mail).await;
    let robin = json!({ "address": "robin@example.com", "groups": [group] });
    let invited = agent.does("invite_person", robin.clone());
    assert!(invited.get("link").is_none(), "{invited}");
    assert!(
        invited["next"]
            .as_str()
            .unwrap()
            .contains("nobody has the link")
    );
    let twice = agent.fails("invite_person", robin);
    assert_eq!(twice["code"], "already_invited", "{twice}");
    let how = twice["fix"].to_string() + &twice["faults"].to_string();
    assert!(how.contains("invite_person with new_link"), "{twice}");
    let anew = json!({ "address": "robin@example.com", "new_link": true });
    let anew = agent.does("invite_person", anew);
    assert_eq!(anew["done"], true, "{anew}");
    let mine =
        json!({ "address": "robin@example.com", "new_link": true, "hand_me_the_link": true });
    let mine = agent.does("invite_person", mine);
    assert_eq!(
        (&mine["waits"], &mine["done"]),
        (&json!(true), &json!(false))
    );
    let all = json!({ "what": "invitations", "search": "robin@example.com" });
    let all = agent.does("what_is_here", all);
    let states = |at: usize| all["invitations"][at]["state"].as_str();
    assert_eq!((states(0), states(1)), (Some("ended"), Some("open")));
    let boss = json!({ "address": "boss@example.com", "role": "admin" });
    let boss = agent.does("invite_person", boss);
    assert_eq!(
        (&boss["waits"], &boss["done"]),
        (&json!(true), &json!(false))
    );
    let open = "SELECT count(*) FROM invitations WHERE address = 'boss@example.com'";
    assert_eq!(place.server.database.value(open).await, "0");

    // Why somebody does not get in, and what lets them.
    let stranger = json!({ "person": "admin@example.com", "app": "notes" });
    let told = agent.does("explain_sign_in", stranger);
    assert!(told["opens_now"].is_boolean(), "{told}");

    let ended = agent.does("end_access", json!({ "app": "notes", "group": group }));
    assert_eq!(ended["ended"]["app"]["name"], theirs("notes"));
    let gone = agent.fails("end_access", json!({ "app": "notes", "group": group }));
    assert_eq!(gone["code"], "access_not_found");
    let log = agent.does("search_log", json!({ "about": "notes" }));
    assert_eq!(log["entries"][0]["kind"], "access_taken", "{log}");
    assert!(!log.to_string().contains(secret));
}

/// A role is one change, and a plan says whether it will wait before anybody applies it.
#[tokio::test(flavor = "multi_thread")]
async fn a_role_is_given_by_itself_and_a_plan_says_that_it_will_wait() {
    let place = Place::new().await;
    let mut agent = place.agent(&place.key("ops", Role::Admin).await);
    let member = place.a.member.membership.to_string();
    let helper = json!({ "person": member, "role": "helper" });
    let given = agent.does("give_role", helper);
    assert_eq!(given["done"], true, "{given}");
    assert!(given["roles"].to_string().contains("helper"), "{given}");
    let taken = json!({ "person": member, "role": "helper", "take_away": true });
    let taken = agent.does("give_role", taken);
    assert!(!taken["roles"].to_string().contains("helper"), "{taken}");
    let admin = json!({ "person": member, "role": "admin" });
    let admin = agent.does("give_role", admin);
    assert_eq!(
        (&admin["waits"], &admin["done"]),
        (&json!(true), &json!(false))
    );
    let marks = "SELECT count(*) FROM managed WHERE kind LIKE 'role_%'";
    let marks_before = place.server.database.value(marks).await;

    let rules = "[rules]\nlongest_hours = 100\n";
    let new_app =
        "[apps.lamp]\ntitle = \"Lamp\"\nredirect_addresses = [\"https://lamp.example.com/back\"]\n";
    let admins = format!(
        "[roles]\nadmin = [\"{member}\", \"{}\"]\n",
        place.a.admin.membership
    );
    for (text, waits) in [
        ("[groups.lab]\ntitle = \"Lab\"\n", false),
        (new_app, false),
        (rules, true),
        (&admins, true),
    ] {
        let plan = agent.does("plan_changes", json!({ "text": text }));
        let notes = plan["notes"].to_string();
        assert_eq!(notes.contains("waits_for_approval"), waits, "{plan}");
        assert!(!notes.contains("may_wait"), "{plan}");
        assert!(!notes.contains("file_takes_up"), "{plan}");
        let apply = json!({ "plan": plan["plan"] });
        let applied = agent.does("apply_plan", apply);
        assert_eq!(applied["waits"] == true, waits, "{text} {applied}");
        // The same once more, in a plan of its own, asks nobody twice.
        if waits {
            let plan = agent.does("plan_changes", json!({ "text": text }));
            let again = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
            assert_eq!(again["page"], applied["page"]);
        }
    }
    // Two that do not do the same wait beside each other.
    let waiting = agent.does("what_is_here", json!({ "what": "waiting" }));
    assert_eq!(waiting["changes"].as_array().unwrap().len(), 3, "{waiting}");
    assert_eq!(place.server.database.value(marks).await, marks_before);
}

/// Refusal: one of two people of a name, taken because the other stands further on than a list reaches.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_done_for_one_of_two_people_with_the_same_name() {
    let place = Place::new().await;
    let kims = format!(
        "SET session_replication_role = replica;
        CREATE TEMP TABLE new AS SELECT n, gen_random_uuid() AS id,
            CASE WHEN n IN (3, 60) THEN 'Kim' ELSE 'Kim Number ' || n END AS name
            FROM generate_series(1, 60) AS n ORDER BY n;
        INSERT INTO people (id, name) SELECT id, name FROM new;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT ('0193e0a2-7b1c-7c3e-9f52-' || lpad(n::text, 12, '0'))::uuid, '{}', id, name,
                'kim-' || n || '@example.com' FROM new",
        place.a.organization
    );
    place.server.database.run(kims).await;
    let mut agent = place.agent(&place.key("ops", Role::Admin).await);
    let app = "SELECT name FROM apps WHERE id = ";
    let app = format!("{app}'{}'", place.a.app);
    let app = place.server.database.value(&app).await;
    for (tool, sent) in [
        ("give_access", json!({ "app": app, "person": "Kim" })),
        ("end_access", json!({ "app": app, "person": "kim" })),
        ("give_role", json!({ "person": "Kim", "role": "helper" })),
        ("person_leaves", json!({ "person": "Kim", "now": true })),
        ("explain_sign_in", json!({ "person": "Kim", "app": app })),
        ("who_can_use", json!({ "app": app, "person": "Kim" })),
        ("search_log", json!({ "about": "Kim" })),
    ] {
        let said = agent.fails(tool, sent);
        assert_eq!(said["code"], "person_unclear", "{tool}: {said}");
        assert!(said["says"].as_str().unwrap().starts_with("2 people"));
    }
    let none = agent.fails(
        "give_role",
        json!({ "person": "Kim Number", "role": "helper" }),
    );
    assert_eq!(none["code"], "person_not_found");
    assert!(
        none["says"]
            .as_str()
            .unwrap()
            .contains("Several people have it as a part")
    );
    // Two that somebody reads as one name are one name, however they are written.
    let twins = [
        ("Jos\u{e9} Mar", "Jose\u{301} Mar"),
        ("Kim Six", "Kim  Six"),
        ("Kim Seven", "Kim\u{a0}Seven"),
        ("Kim Eight", "Kim\u{200b} Eight"),
        ("Gro\u{df} Karl", "GROSS KARL"),
    ];
    for (n, (one, two)) in twins.iter().enumerate() {
        for (twin, name) in [("a", one), ("b", two)] {
            let add = format!(
                "SET session_replication_role = replica;
                INSERT INTO people (id, name) VALUES (md5('{twin}{n}')::uuid, '{name}');
                INSERT INTO memberships (id, organization_id, person_id, name, address)
                    VALUES (md5('{twin}{n}')::uuid, '{}', md5('{twin}{n}')::uuid, '{name}',
                        'twin-{twin}{n}@example.com')",
                place.a.organization
            );
            place.server.database.run(add).await;
        }
        for name in [one, two] {
            let said = agent.fails("give_role", json!({ "person": name, "role": "helper" }));
            assert_eq!(said["code"], "person_unclear", "{name:?}: {said}");
        }
    }
    // Whom it was given to is told with the address, which no two have.
    let given = json!({ "app": app, "person": "kim-7@example.com" });
    let given = agent.does("give_access", given);
    assert_eq!(
        given["access"]["person"]["address"],
        theirs("kim-7@example.com")
    );
    // One whose address is a part of those of many others is among them wherever they stand.
    let one = json!({ "app": app, "person": "kim-6@example.com" });
    let told = agent.does("who_can_use", one);
    assert_eq!(told["person"]["address"], Value::Null, "{told}");
    assert_eq!(told["person"]["name"], theirs("Kim Number 6"), "{told}");
}

/// What a plan says of waiting is what applying it does, also when it is the sum of a day that waits.
#[tokio::test(flavor = "multi_thread")]
async fn a_plan_knows_what_agents_have_taken_that_day() {
    let place = Place::new().await;
    let ops = place.key("ops", Role::Admin).await;
    let mut agent = place.agent(&ops);
    let address = |n: usize| format!("many-{n}@example.com");
    let people = format!(
        "SET session_replication_role = replica;
        CREATE TEMP TABLE new AS SELECT n, gen_random_uuid() AS id FROM generate_series(1, 12) AS n;
        INSERT INTO people (id, name) SELECT id, 'Many ' || n FROM new;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT id, '{}', id, 'Many ' || n, 'many-' || n || '@example.com' FROM new",
        place.a.organization
    );
    place.server.database.run(people).await;
    let mut change = |members: Vec<String>| {
        let text = format!(
            "[groups.many]\nmembers = {}\n[apps.lamp]\nredirect_addresses = [\"https://lamp.example.com/back\"]\naccess = [\"many\"]\n",
            json!(members)
        );
        let sent = json!({ "text": text, "allow_remove": true });
        let plan = agent.does("plan_changes", sent);
        let applied = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
        let said = plan["notes"].to_string().contains("waits_for_approval");
        assert_eq!(said, applied["waits"] == true, "{plan} {applied}");
        said
    };
    assert!(!change((1..=12).map(address).collect()));
    assert!(
        !change((11..=12).map(address).collect()),
        "ten are few enough"
    );
    assert!(change(vec![address(12)]), "one more that day is too many");
}

/// Somebody leaves: first what will end, then the end of it.
#[tokio::test(flavor = "multi_thread")]
async fn somebody_leaves_with_a_tool() {
    let place = Place::new().await;
    let mut agent = place.agent(&place.key("ops", Role::Admin).await);
    let member = place.a.member.membership.to_string();
    let first = agent.does("person_leaves", json!({ "person": member }));
    assert_eq!(first["done"], false);
    assert!(first["groups"].is_array(), "{first}");
    let ended = format!("SELECT ended_at IS NOT NULL FROM memberships WHERE id = '{member}'");
    assert_eq!(place.server.database.value(&ended).await, "false");
    let done = agent.does("person_leaves", json!({ "person": member, "now": true }));
    assert_eq!(done["done"], true, "{done}");
    assert_eq!(place.server.database.value(&ended).await, "true");
    for who in [member.as_str(), "member@example.com"] {
        let again = agent.fails("person_leaves", json!({ "person": who, "now": true }));
        assert_eq!(again["code"], "person_left", "{again}");
    }
    let admin = place.a.admin.membership.to_string();
    let first = agent.does("person_leaves", json!({ "person": admin }));
    let will = first["will_it_wait"].as_str().unwrap();
    assert!(will.starts_with("Yes. An admin or an owner"), "{first}");
    let waits = agent.does("person_leaves", json!({ "person": admin, "now": true }));
    assert!(waits["left_to_do_by_hand"].is_string(), "{waits}");
    assert_eq!(
        (&waits["waits"], &waits["done"]),
        (&json!(true), &json!(false))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn it_can_do_what_its_key_can_and_ends_with_it() {
    let place = Place::new().await;
    let reads = place.key("reader", Role::Auditor).await;
    let mut agent = place.agent(&reads);
    let here = agent.does("what_is_here", json!({}));
    assert_eq!(here["you"]["role"], "auditor");
    assert!(here["next"].as_str().unwrap().contains("change nothing"));
    let app =
        json!({ "name": "notes", "redirect_addresses": ["https://notes.example.com/callback"] });
    assert_eq!(agent.fails("add_app", app)["code"], "not_permitted");
    let give = json!({ "app": "wiki", "group": "staff" });
    assert_eq!(agent.fails("give_access", give)["code"], "not_permitted");
    // It may look at what a file would do, and not do it.
    let file = json!({ "text": "[groups.sales]\ntitle = \"Sales\"\n" });
    let plan = agent.does("plan_changes", file)["plan"].clone();
    let apply = agent.fails("apply_plan", json!({ "plan": plan }));
    assert_eq!(apply["code"], "not_permitted");
    let end = "UPDATE keys SET ended_at = now()";
    place.server.database.run(end).await;
    for (tool, sent) in [("what_is_here", json!({})), ("search_log", json!({}))] {
        assert_eq!(agent.fails(tool, sent)["code"], "key_ended");
    }
    // Started with such a key it says so at once, and nothing where the protocol is.
    let done = place.mcp(&reads).stdin(Stdio::null()).output().unwrap();
    assert_eq!(done.status.code(), Some(3));
    assert!(done.stdout.is_empty());
    assert!(
        String::from_utf8(done.stderr)
            .unwrap()
            .contains("[key_ended]")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn programs_of_either_age_are_understood_and_the_end_is_quiet() {
    let place = Place::new().await;
    let key = place.key("ops", Role::Admin).await;
    let mut agent = place.agent(&key);
    let about = agent.asks("server/discover", json!({}));
    let about = &about["result"];
    assert!(
        about["supportedVersions"]
            .to_string()
            .contains("2026-07-28"),
        "{about}"
    );
    assert!(
        about["instructions"]
            .as_str()
            .unwrap()
            .contains("text_by_others")
    );
    let first = agent.asks("tools/list", json!({}));
    assert_eq!(first["result"]["tools"].as_array().unwrap().len(), 12);
    assert_eq!(
        first["result"]["tools"],
        agent.asks("tools/list", json!({}))["result"]["tools"]
    );
    let none = agent.asks(
        "tools/call",
        json!({ "name": "make_me_owner", "arguments": {} }),
    );
    assert_eq!(none["error"]["code"], -32602);
    assert!(
        none["error"]["message"]
            .as_str()
            .unwrap()
            .contains("what_is_here")
    );

    // One that speaks as it was before begins with a greeting.
    let mut older = place.agent(&key);
    let hello = json!({
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "old", "version": "1" },
    });
    older.send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello }));
    let greeted = older.hears();
    assert_eq!(
        greeted["result"]["protocolVersion"], "2025-06-18",
        "{greeted}"
    );
    assert_eq!(greeted["result"]["serverInfo"]["name"], "hallkeep");
    older.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    let call = json!({ "name": "what_is_here", "arguments": {} });
    older.send(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": call }));
    assert_eq!(
        older.hears()["result"]["structuredContent"]["organization"]["name"],
        theirs("org-a")
    );

    for mut one in [agent, older] {
        drop(one.to.take());
        let mut rest = String::new();
        while one.from.read_line(&mut rest).unwrap() > 0 {}
        assert_eq!(rest, "");
        assert_eq!(one.child.wait().unwrap().code(), Some(0));
    }
}
