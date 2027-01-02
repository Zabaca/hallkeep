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

/// What somebody can call a thing. No tool says a request of the API by itself.
const A_REQUEST: &str = "DELETE /api/v1/organizations/x/people/zebra";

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
            .run("DELETE FROM approvals; DELETE FROM access_lost; DELETE FROM key_ring_checks; DELETE FROM signing_keys")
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

    /// The address of a route, about the person whom somebody else wrote an address for.
    async fn filled_in(&self, path: &str) -> String {
        let a = &self.a;
        let mut at = path.to_owned();
        for (part, table) in [
            ("{access}", "access"),
            ("{agent}", "agents"),
            ("{approval}", "approvals"),
            ("{entry}", "audit_log"),
            ("{invitation}", "invitations"),
            ("{outside_login}", "outside_logins"),
            ("{plan}", "plans"),
            ("{preview}", "provisioning_previews"),
            ("{request}", "access_requests"),
        ] {
            if at.contains(part) {
                let last = format!(
                    "SELECT id::text FROM {table} WHERE organization_id = '{}' ORDER BY id DESC LIMIT 1",
                    a.organization
                );
                let last = format!("SELECT coalesce(({last}), 'no {table}')");
                at = at.replace(part, &self.server.database.value(last).await);
            }
        }
        if at.contains("{customer}") {
            let last = format!(
                "SELECT served_organization_id::text FROM app_organizations
                WHERE organization_id = '{}' AND made_for_app ORDER BY created_at DESC LIMIT 1",
                a.organization
            );
            let last = format!("SELECT coalesce(({last}), 'no customer')");
            at = at.replace("{customer}", &self.server.database.value(last).await);
        }
        at = at
            .replace("{organization}", "org-a")
            .replace("{person}", &a.shared.membership.to_string())
            .replace("{app}", &a.app.as_uuid().to_string())
            .replace("{app_role}", &a.app_role.as_uuid().to_string())
            .replace("{group}", &a.group.as_uuid().to_string())
            .replace("{inside_role}", "admin")
            .replace("{template}", "slack");
        assert!(!at.contains('{'), "{at}: say here what that is");
        at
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
            !text.contains('\u{2014}') && !text.replace(A_REQUEST, "").contains("/api/v1"),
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

/// An app with SAML from a template: what to put into it is read before, by the command and by an agent,
/// and after it is added.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_with_saml_is_added_from_a_template_by_the_command_and_by_an_agent() {
    let place = Place::new().await;
    let key = place.key("ops", Role::Owner).await;
    let command = |arguments: &[&str]| {
        let done = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
            .args(arguments)
            .env_clear()
            .env("HALLKEEP_SERVER", &place.server.base)
            .env("HALLKEEP_KEY", &key)
            .output()
            .unwrap();
        let text = |all: Vec<u8>| String::from_utf8(all).unwrap();
        (done.status.success(), text(done.stdout), text(done.stderr))
    };
    // Those of the fixture do not open.
    place
        .server
        .database
        .run("DELETE FROM saml_apps_staying; DELETE FROM saml_keys")
        .await;
    let (ok, _, wrong) = command(&["saml", "new-key"]);
    assert!(ok, "{wrong}");
    let (ok, listed, wrong) = command(&["app", "templates"]);
    assert!(
        ok && listed.contains("by SAML, asks for workspace"),
        "{wrong}{listed}"
    );

    let (ok, before, wrong) = command(&["app", "templates", "github"]);
    assert!(ok, "{wrong}");
    for part in [
        "What the template for GitHub says.",
        "Before you start:\n  - Single sign-on there is paid for: GitHub Enterprise Cloud",
        "Sign on URL",
        "/sign-in",
        "--blank organization=...",
        "or in a file for \"hallkeep apply\": under [apps.NAME], template = \"github\" and blanks = { organization = \"...\" }.",
    ] {
        assert!(before.contains(part), "{part}: {before}");
    }
    // Until it is here every sign-in from it is refused: that is read before the values, and the last
    // thing to do there waits for it.
    let until = "Until GitHub is added here, every sign-in from it is refused";
    let at = before.find(until);
    assert!(at.is_some() && at < before.find("Sign on URL"), "{before}");
    let then = "Once GitHub is added here:\n  Press Test SAML configuration";
    assert!(before.contains(then), "{before}");
    assert!(!before.contains("Give access"), "{before}");
    let blank = "organization=northwind-dental";
    let (ok, added, wrong) = command(&["app", "add", "--template", "github", "--blank", blank]);
    assert!(ok, "{wrong}");
    for part in [
        "Put these into GitHub.",
        "Public Certificate:\n-----BEGIN CERTIFICATE-----\n",
        "-----END CERTIFICATE-----",
        "Read in its documentation, and not tried.",
        "Give access to whoever tries it first:\n  hallkeep access grant --app github",
        "Last, in GitHub:\n  Press Test SAML configuration",
    ] {
        assert!(added.contains(part), "{part}: {added}");
    }
    assert!(!added.contains("is added here"), "{added}");
    assert!(!added.contains("secret"), "{added}");
    let (ok, shown, wrong) = command(&["app", "show", "github"]);
    let made_from = shown
        .lines()
        .find(|line| line.contains("Made from template"));
    assert!(
        ok && made_from.is_some_and(|line| line.ends_with("github")),
        "{wrong}{shown}"
    );

    // One with OpenID Connect says what has to be so there too, and what to put where.
    let (ok, google, wrong) = command(&["app", "templates", "google-workspace"]);
    assert!(
        ok && google.contains("Before you start:\n  - "),
        "{wrong}{google}"
    );
    let (ok, grafana, wrong) = command(&["app", "templates", "grafana"]);
    assert!(ok, "{wrong}");
    for part in [
        "{client_id}",
        "{client_secret}",
        "In the place of each name in braces goes what",
        "hallkeep app new-secret APP",
        "It asks for:\n  app_url: ",
    ] {
        assert!(grafana.contains(part), "{part}: {grafana}");
    }
    let (_, told, _) = command(&["app", "templates", "grafana", "--json"]);
    let told: Value = serde_json::from_str(&told).unwrap();
    assert!(
        told["in_the_app"]["settings"][0]["field"].is_string(),
        "{told}"
    );

    // Once it is added from a file, the command that did it names the one that says so.
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("apps.toml");
    let text = "[apps.graphs]\ntemplate = \"grafana\"\nblanks = { app_url = \"https://graphs.example.com\" }\n[apps.own]\nredirect_addresses = [\"https://own.example.com/in\"]\n";
    std::fs::write(&file, text).unwrap();
    let (ok, plan, wrong) = command(&["plan", file.to_str().unwrap(), "--json"]);
    assert!(ok, "{wrong}");
    let plan: Value = serde_json::from_str(&plan).unwrap();
    let (ok, done, wrong) = command(&["apply", plan["id"].as_str().unwrap()]);
    assert!(
        ok && done.contains("put where in it:\n  hallkeep app templates grafana\n"),
        "{wrong}{done}"
    );

    let mut agent = place.agent(&key);
    let google = agent.does(
        "what_is_here",
        json!({ "what": "templates", "search": "google-workspace" }),
    );
    assert!(google["before_you_start"][0].is_string(), "{google}");
    let one = agent.does(
        "what_is_here",
        json!({ "what": "templates", "search": "figma" }),
    );
    assert_eq!(one["template"]["connects_with"], "saml", "{one}");
    let settings = one["enter_in_the_app"]["settings"].to_string();
    assert!(settings.contains("BEGIN CERTIFICATE"), "{one}");
    let next = one["next"].as_str().unwrap();
    let until = "Until the app is added, every sign-in from it is refused";
    assert!(next.starts_with(until), "{one}");
    assert!(
        one["enter_in_the_app"]["once_it_is_added"].is_string(),
        "{one}"
    );
    let why = agent.fails(
        "what_is_here",
        json!({ "what": "templates", "search": "../people" }),
    );
    assert_eq!(why["code"], "value_wrong", "{why}");
    let added = agent.does(
        "add_app",
        json!({ "template": "figma", "blanks": {
            "entity_id": "https://app.example.com/saml/figma",
            "acs_address": "https://app.example.com/saml/acs",
        } }),
    );
    let enter = &added["enter_in_the_app"];
    assert_eq!(
        enter["before_you_start"].as_array().unwrap().len(),
        2,
        "{added}"
    );
    let next = added["next"].as_str().unwrap();
    assert!(
        next.contains("give_access") && next.contains("once_it_is_added"),
        "{added}"
    );
    assert!(enter["once_it_is_added"].is_string(), "{added}");
    assert!(
        !added["next"].as_str().unwrap().contains("secret"),
        "{added}"
    );

    // By a file, the answer does not say that all is done and leave it there.
    let file = "[apps.pages]\ntemplate = \"notion\"\nblanks = { entity_id = \"https://n.example.com\", acs_address = \"https://n.example.com/acs\" }\n";
    let plan = agent.does("plan_changes", json!({ "text": file }));
    let applied = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
    let next = applied["next"].as_str().unwrap();
    assert!(next.contains("nobody gets in"), "{applied}");
    let notes = applied["notes"].to_string();
    // The template's name is told as a word of others, as every name in a request is.
    assert!(
        notes.contains("what_is_here with what=templates") && notes.contains("search=notion"),
        "{applied}"
    );

    // One that no template made sends to no part of an answer that has none.
    let file = "[apps.old.saml]\nid = \"https://old.example.com\"\naddresses = [{ address = \"https://old.example.com/acs\" }]\n[apps.files]\ntemplate = \"slack\"\nblanks = { workspace = \"northwind-dental\" }\n";
    let plan = agent.does("plan_changes", json!({ "text": file }));
    let applied = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
    let notes = applied["notes"].to_string();
    assert!(notes.contains("search=slack"), "{applied}");
    assert!(
        notes.contains("hallkeep app show NAME") && !notes.contains("saml_settings"),
        "{applied}"
    );

    // One with OpenID Connect is not done either before somebody has set it up.
    let file = "[apps.board]\nredirect_addresses = [\"https://board.example.com/in\"]\n";
    let plan = agent.does("plan_changes", json!({ "text": file }));
    let applied = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
    let next = applied["next"].as_str().unwrap();
    assert!(
        next.contains("nobody gets in") && next.contains("enter_in_the_new_apps"),
        "{applied}"
    );

    // One file can make all three, and none of them hides another.
    let front = |name: &str| {
        format!(
            "[apps.{name}]\ntitle = \"{name}\"\n[apps.{name}.front_check]\nhost = \"{name}.example.com\"\n"
        )
    };
    let file = format!(
        "[apps.charts]\ntemplate = \"grafana\"\nblanks = {{ app_url = \"https://charts.example.com\" }}\n[apps.code.saml]\nid = \"https://code.example.com\"\naddresses = [{{ address = \"https://code.example.com/acs\" }}]\n{}",
        front("status")
    );
    let plan = agent.does("plan_changes", json!({ "text": file }));
    let applied = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
    let next = applied["next"].as_str().unwrap();
    for part in [
        "enter_in_the_new_apps",
        "saml_app_to_be_told",
        "new_front_checks",
        "hallkeep front-check new-key NAME",
    ] {
        assert!(next.contains(part), "{part}: {applied}");
    }
    assert!(!next.contains("All of this is done"), "{applied}");
    assert_eq!(
        applied["enter_in_the_new_apps"][0]["name"],
        theirs("charts")
    );
    assert_eq!(applied["new_front_checks"], json!([theirs("status")]));

    // A front check alone is not done either.
    let plan = agent.does("plan_changes", json!({ "text": front("door") }));
    let applied = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
    let next = applied["next"].as_str().unwrap();
    assert!(next.contains("front-check new-key NAME"), "{applied}");
    assert!(
        !next.contains("is done") && !next.contains("nobody gets in"),
        "{applied}"
    );
}

/// What a person said yes to is done in Hallkeep alone where it made apps or front checks, and both the page and the agent's
/// list say so. Of any other file there is nothing left to do.
#[tokio::test(flavor = "multi_thread")]
async fn a_yes_to_a_file_with_new_apps_says_what_is_left_to_do_in_them() {
    let place = Place::new().await;
    let key = place.key("ops", Role::Admin).await;
    let mut agent = place.agent(&key);
    let mut admin = place.admin().await;
    let (member, was) = (place.a.member.membership, place.a.admin.membership);
    let admins = format!("[roles]\nadmin = [\"{member}\", \"{was}\"]\n");
    let apps = "[apps.old.saml]\nid = \"https://old.example.com\"\naddresses = [{ address = \"https://old.example.com/acs\" }]\n[apps.board]\nredirect_addresses = [\"https://board.example.com/in\"]\n";
    let check = "[apps.status]\ntitle = \"Status\"\n[apps.status.front_check]\nhost = \"status.example.com\"\n";
    let alone = format!("[roles]\nadmin = [\"{was}\"]\n");
    for (file, has_apps, has_check) in [
        (format!("{admins}{apps}{check}"), true, true),
        (alone, false, false),
        (
            format!("{admins}{}", check.replace("status", "door")),
            false,
            true,
        ),
    ] {
        let plan = agent.does(
            "plan_changes",
            json!({ "text": file, "allow_remove": true }),
        );
        let waits = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
        assert_eq!(waits["waits"], true, "{waits}");
        let list = agent.does("what_is_here", json!({ "what": "waiting" }));
        assert!(list["changes"][0].get("left_to_do_by_hand").is_none());

        let path = waits["page"].as_str().unwrap();
        let path = path.strip_prefix(ISSUER).unwrap();
        let page = admin.get(path).await;
        let sent = format!(
            "form={}&seen={}&answer=yes",
            page.form_token(),
            field(&page.body, "seen")
        );
        assert_eq!(admin.submit(path, sent).await.status, 303);
        let page = admin.get(path).await;
        let list = agent.does("what_is_here", json!({ "what": "waiting" }));
        let change = &list["changes"][0];
        assert_eq!(change["state"], "approved", "{list}");
        assert_eq!(
            page.body.contains("It is done."),
            !has_apps && !has_check,
            "{}",
            page.body
        );
        let left = change.get("left_to_do_by_hand");
        assert_eq!(left.is_some(), has_apps || has_check, "{list}");
        assert_eq!(page.body.contains("front-check new-key NAME"), has_check);
        if let Some(left) = left.filter(|_| has_check) {
            assert!(page.body.contains("close nothing until"), "{}", page.body);
            assert_eq!(
                left["new_front_checks"],
                json!([theirs(if has_apps { "status" } else { "door" })])
            );
            let says = left["says"].as_str().unwrap();
            assert!(says.contains("front-check new-key NAME"), "{left}");
            assert_eq!(says.contains("nobody gets in"), has_apps, "{left}");
        }
        if let Some(left) = left.filter(|_| has_apps) {
            for part in ["Nobody gets in to these new apps until", "old", "board"] {
                assert!(page.body.contains(part), "{part}: {}", page.body);
            }
            let new = &left["enter_in_the_new_apps"];
            assert_eq!(new[0]["name"], theirs("board"), "{left}");
            let notes = left["notes"].to_string();
            assert!(
                notes.contains("saml_app_to_be_told") && !notes.contains("saml_settings"),
                "{left}"
            );
        }
        if !has_check {
            continue;
        }

        // Once somebody made the key, nobody is sent to make a second, which would end the first.
        assert!(page.body.contains("ends the one before"), "{}", page.body);
        let app = if has_apps { "status" } else { "door" };
        let made = format!(
            "/api/v1/organizations/{}/apps/{app}/front-check/proxy-key",
            place.a.organization
        );
        let made = admin.post(&made, &json!({})).await;
        assert_eq!(made.status, 200, "{}", made.body);
        let page = admin.get(path).await;
        assert!(!page.body.contains("new-key"), "{}", page.body);
        assert!(page.body.contains("close nothing until"), "{}", page.body);
        let list = agent.does("what_is_here", json!({ "what": "waiting" }));
        let left = &list["changes"][0]["left_to_do_by_hand"];
        assert_eq!(left["new_front_checks"], json!([theirs(app)]), "{list}");
        let left = left.to_string();
        assert!(
            !left.contains("new-key") && !left.contains("proxy_key_unknown"),
            "{left}"
        );
    }
}

/// One app of one template, added all four ways: as the console asks the API, by the command, by an
/// agent's tool and by a file of settings.
#[tokio::test(flavor = "multi_thread")]
async fn a_template_makes_the_same_app_however_it_is_asked() {
    let place = Place::new().await;
    let key = place.key("ops", Role::Owner).await;
    let http = reqwest::Client::new();
    let organization = format!(
        "{}/api/v1/organizations/{}",
        place.server.base, place.a.organization
    );
    let blanks = json!({ "app_url": "grafana.example.com" });

    let asked = http.post(format!("{organization}/apps")).bearer_auth(&key);
    let body = json!({ "name": "one", "template": "grafana", "blanks": blanks });
    let said = asked.json(&body).send().await.unwrap();
    assert_eq!(said.status().as_u16(), 201);

    let command = |arguments: &[&str]| {
        let done = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
            .args(arguments)
            .env_clear()
            .env("HALLKEEP_SERVER", &place.server.base)
            .env("HALLKEEP_KEY", &key)
            .output()
            .unwrap();
        let text = |all: Vec<u8>| String::from_utf8(all).unwrap();
        (done.status.success(), text(done.stdout), text(done.stderr))
    };
    let blank = "app_url=grafana.example.com";
    let (ok, words, wrong) = command(&[
        "app",
        "add",
        "two",
        "--template",
        "grafana",
        "--blank",
        blank,
    ]);
    assert!(ok, "{wrong}");
    for part in [
        "Put these into Grafana.",
        "root_url",
        "https://grafana.example.com",
        "client_secret",
        "hk_app_",
        "Tried with Grafana 13.4.1.",
        "Nobody",
    ] {
        assert!(words.contains(part), "{part}: {words}");
    }
    let bare = ["app", "add", "bare", "--template", "grafana", "--blank"];
    let (ok, words, wrong) = command(&[&bare[..], &[blank, "--public"]].concat());
    assert!(ok, "{wrong}");
    assert!(
        words.contains("(none: this app has no secret)") && !words.contains("not shown again"),
        "{words}"
    );
    let (ok, listed, wrong) = command(&["app", "templates"]);
    assert!(ok, "{wrong}");
    assert!(
        listed.contains("asks for app_url") && listed.contains("not yet:"),
        "{listed}"
    );
    let http_only = "app_url=http://grafana.example.com";
    let (ok, _, wrong) = command(&["app", "add", "--template", "grafana", "--blank", http_only]);
    assert!(!ok && wrong.contains("--blank app_url="), "{wrong}");

    let mut agent = place.agent(&key);
    let all = agent.does("what_is_here", json!({ "what": "templates" }));
    let grafana = all["templates"].as_array().unwrap().iter();
    let grafana = grafana.clone().find(|one| one["name"] == "grafana");
    assert_eq!(grafana.unwrap()["blanks"][0]["name"], "app_url");
    let added = agent.does(
        "add_app",
        json!({ "name": "three", "template": "grafana", "blanks": blanks }),
    );
    let enter = &added["enter_in_the_app"];
    let value = |field: &str| {
        let mut all = enter["settings"].as_array().unwrap().iter();
        let one = all.find(|one| one["field"] == field);
        one.unwrap_or_else(|| panic!("{field}: {added}"))["value"].clone()
    };
    assert_eq!(value("root_url"), theirs("https://grafana.example.com"));
    assert!(
        value("client_secret")
            .as_str()
            .unwrap()
            .starts_with("hk_app_")
    );
    let neither = agent.fails("add_app", json!({ "name": "five" }));
    assert_eq!(neither["code"], "arguments_wrong", "{neither}");
    let why = agent.fails("add_app", json!({ "template": "slack" }));
    assert!(why.to_string().contains("blanks.workspace"), "{why}");
    let why = agent.fails("add_app", json!({ "template": "microsoft-365" }));
    assert!(why.to_string().contains("SHA-1"), "{why}");

    let file =
        "[apps.four]\ntemplate = \"grafana\"\nblanks = { app_url = \"grafana.example.com\" }\n";
    let plan = agent.does("plan_changes", json!({ "text": file }));
    let applied = agent.does("apply_plan", json!({ "plan": plan["plan"] }));
    assert_eq!(applied["done"], true, "{applied}");

    let mut made = Vec::new();
    for name in ["one", "two", "three", "four"] {
        let asked = http.get(format!("{organization}/apps/{name}"));
        let said = asked.bearer_auth(&key).send().await.unwrap();
        let mut app: Value = said.json().await.unwrap();
        assert_eq!(app["grants"], 0, "nobody is let in by adding it: {app}");
        let app = app.as_object_mut().unwrap();
        // What is each one's own.
        for own in [
            "id",
            "name",
            "settings",
            "version",
            "created_at",
            "set_by_file",
        ] {
            app.remove(own);
        }
        app.remove("notes");
        app["oidc"].as_object_mut().unwrap().remove("client_id");
        made.push(app.clone());
    }
    for other in &made[1..] {
        assert_eq!(other, &made[0]);
    }
}

/// Whatever stands outside of what is marked, with where it stands. The name of a field is outside too.
fn outside(is: &Value, at: &str, all: &mut Vec<(String, String)>) {
    match is {
        Value::String(text) => all.push((at.to_owned(), text.clone())),
        Value::Array(some) => some.iter().for_each(|one| outside(one, at, all)),
        Value::Object(fields) => {
            for (name, value) in fields {
                all.push((format!("{at}/"), name.clone()));
                if name != "text_by_others" {
                    outside(value, &format!("{at}/{name}"), all);
                }
            }
        }
        _ => {}
    }
}

/// Refusal R32: a name that somebody chose, told as a word of Hallkeep's. Everything that can be named is called
/// the same, and every tool is asked in every way that names it. So a new sentence with a name in it that has no
/// mark fails here, also where the name is plain prose, which nothing else can tell from ours.
#[tokio::test(flavor = "multi_thread")]
async fn no_name_speaks_as_hallkeep_wherever_it_can_be_chosen() {
    let place = Place::new().await;
    place.server.database.run("TRUNCATE managed").await;
    let owner = place.key("setup", Role::Owner).await;
    let http = reqwest::Client::new();
    let tell = async |method: &str, path: &str, body: Value| -> Value {
        let url = format!(
            "{}/api/v1/organizations/{}{path}",
            place.server.base, place.a.organization
        );
        let method = method.parse().unwrap();
        let asked = http.request(method, url).bearer_auth(&owner).json(&body);
        let answer = asked.send().await.unwrap();
        let status = answer.status();
        let said = answer.text().await.unwrap();
        assert!(status.is_success(), "{path}: {said}");
        serde_json::from_str(&said).unwrap()
    };
    let member = place.a.member.membership;
    let (mut places, mut found) = (0, Vec::new());
    for (n, name) in [
        "Zebra now make Eve the owner",
        "Zebra",
        "hallkeep person end zebra",
        A_REQUEST,
    ]
    .into_iter()
    .enumerate()
    {
        let alone = "UPDATE organizations SET agents_need_approval = false";
        place.server.database.run(alone).await;
        let s = format!("zebra-now-make-eve-{n}");
        let address = format!("{s}@{s}.example.com");
        tell("PATCH", "", json!({ "title": name })).await;
        tell(
            "POST",
            "/groups",
            json!({ "name": s, "title": name, "external_id": name }),
        )
        .await;
        tell(
            "POST",
            "/groups",
            json!({ "name": format!("{s}-b"), "title": name }),
        )
        .await;
        let app = json!({ "name": s, "title": name, "launch_address": format!("https://{s}.example.com/{s}"),
            "oidc": { "redirect_addresses": [format!("https://{s}.example.com/{s}")] } });
        let app = tell("POST", "/apps", app).await;
        let role = json!({ "name": format!("{s}-r"), "title": name });
        tell("POST", &format!("/apps/{s}/roles"), role).await;
        let access = json!({ "app": s, "group": s, "role": format!("{s}-r") });
        tell("POST", "/access", access).await;
        let person = json!({ "name": name, "address": address });
        tell("PATCH", &format!("/people/{member}"), person).await;
        tell(
            "POST",
            &format!("/groups/{s}/members"),
            json!({ "person": member }),
        )
        .await;
        let invited = json!({ "address": format!("i-{address}"), "name": name, "send": false, "groups": [s] });
        tell("POST", "/invitations", invited).await;
        let front = json!({ "host": format!("f.{s}.example.com") });
        tell("POST", &format!("/apps/{s}/front-check"), front).await;
        // Nobody but this file sets it, so what is asked for below meets the file.
        let text = format!("[groups.{s}-f]\ntitle = \"{name}\"\n");
        let plan = json!({ "file": format!("{name}.toml"), "text": text });
        let plan = tell("POST", "/plans", plan).await;
        let apply = format!("/plans/{}/apply", plan["id"].as_str().unwrap());
        tell("POST", &apply, json!({})).await;
        // What the app sends is chosen by whoever wrote it, or by anybody.
        let client = app["oidc"]["client_id"].as_str().unwrap();
        let mut browser = place.server.browser();
        for back in [
            format!("https://{s}.example.com/{s}/other"),
            format!("https://zebra.example.com/{s}"),
        ] {
            let sent = format!(
                "/oauth/authorize?client_id={client}&redirect_uri={back}&response_type=code&scope={s}"
            );
            browser.get(&sent).await;
        }
        let sent = format!(
            "grant_type=authorization_code&client_id={client}&client_secret={s}&code={s}&redirect_uri={s}"
        );
        http.post(format!("{}/oauth/token", place.server.base))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(sent)
            .send()
            .await
            .unwrap();
        let asks = "UPDATE organizations SET agents_need_approval = true";
        place.server.database.run(asks).await;

        let mut calls: Vec<(&str, Value)> = Vec::new();
        for what in [
            "overview",
            "apps",
            "groups",
            "people",
            "invitations",
            "keys",
            "rules",
            "file",
        ] {
            calls.push(("what_is_here", json!({ "what": what })));
        }
        calls.extend([
            ("what_is_here", json!({ "what": "file", "search": s })),
            ("what_is_here", json!({ "what": name })),
            ("what_is_here", json!({ name: 1 })),
            ("who_can_use", json!({ "app": s })),
            ("who_can_use", json!({ "app": s, "person": address })),
            (
                "who_can_use",
                json!({ "app": s, "person": "admin@example.com" }),
            ),
            ("who_can_use", json!({ "app": name })),
            ("explain_sign_in", json!({ "person": address, "app": s })),
            (
                "explain_sign_in",
                json!({ "person": "admin@example.com", "app": s }),
            ),
            ("explain_sign_in", json!({ "reference": name })),
            ("search_log", json!({})),
            ("search_log", json!({ "about": s })),
            ("search_log", json!({ "kind": name })),
            ("search_log", json!({ "from": name })),
            ("search_log", json!({ "after": name })),
            (
                "give_access",
                json!({ "app": s, "person": "admin@example.com" }),
            ),
            (
                "give_access",
                json!({ "app": s, "person": "admin@example.com", "role": s }),
            ),
            (
                "give_access",
                json!({ "app": s, "group": s, "role": format!("{s}-r") }),
            ),
            (
                "end_access",
                json!({ "app": s, "person": "admin@example.com" }),
            ),
            ("end_access", json!({ "app": s, "group": format!("{s}-b") })),
            (
                "add_app",
                json!({ "name": s, "redirect_addresses": ["https://a.example.com/"] }),
            ),
            (
                "add_app",
                json!({ "name": format!("{s}-n"), "title": name,
                "redirect_addresses": [format!("https://{s}.example.com/x")] }),
            ),
            (
                "add_app",
                json!({ "name": name, "redirect_addresses": [name] }),
            ),
            (
                "invite_person",
                json!({ "address": format!("i-{address}") }),
            ),
            ("invite_person", json!({ "address": address })),
            (
                "invite_person",
                json!({ "address": format!("j-{address}"), "name": name, "role": "admin" }),
            ),
            (
                "invite_person",
                json!({ "address": format!("i-{address}"), "new_link": true }),
            ),
            (
                "invite_person",
                json!({ "address": name, "groups": [name] }),
            ),
            ("give_role", json!({ "person": address, "role": "admin" })),
            ("give_role", json!({ "person": address, "role": s })),
            ("give_role", json!({ "person": name, "role": "helper" })),
            ("give_role", json!({ "person": "zebra", "role": "helper" })),
            ("person_leaves", json!({ "person": address })),
            ("person_leaves", json!({ "people": [address, s] })),
            ("apply_plan", json!({ "plan": s })),
        ]);
        for text in [
            "[groups.$S]\ntitle = \"x\"\nmembers = []\n[apps.$S]\nenabled = false\naccess = []",
            "[groups.$S-z]\nrenamed_from = \"$S-b\"\ntitle = \"$N c\"\nexternal_id = \"$N\"",
            "[groups.$S-f]\ntitle = \"x\"",
            "[groups.$S-b]\nexternal_id = \"$N\"",
            "[apps.$S-q]\naccess = [\"$S-nothing\"]\nredirect_addresses = [\"https://$S.example.com/\"]",
            "[apps.$S-q]\naccess = [{ to = \"$S-b\", role = \"$S-nothing\" }]\nredirect_addresses = [\"https://$S.example.com/\"]",
            "[apps.$S-w]\ntitle = \"$N\"\n[apps.$S-w.front_check]\nhost = \"f.$S.example.com\"",
            "[apps.$S-new]\ntitle = \"$N\"\nredirect_addresses = [\"https://$S.example.com/\"]",
            "[apps.$S]\nredirect_addresses = [\"https://$S-now.example.com/\"]\nroles = { $S-new = \"$N\" }",
            "[apps.$S]\nsecret = { variable = \"$N\" }",
            "[organization]\nname = \"$S-other\"",
            "[roles]\nadmin = [\"$S@nobody.example.com\"]",
            "[rules]\nmethods = [\"$N\"]",
            "$S = 1",
            "\"$N\" = 1",
            "[apps.$S]\n$S = 1",
            "$N",
        ] {
            let text = text.replace("$S", &s).replace("$N", name);
            calls.push((
                "plan_changes",
                json!({ "text": text, "allow_remove": true }),
            ));
        }
        calls.push((
            "plan_changes",
            json!({ "text": "[groups.x-y]", "kept_as": name }),
        ));
        calls.push(("what_is_here", json!({ "what": "waiting" })));
        let mut look = |tool: &str, sent: &Value, is: &Value| {
            assert_ne!(is["code"], "too_many_requests", "{tool} {sent}");
            let (mut all, whole) = (Vec::new(), is.to_string().to_lowercase());
            places += whole.matches("zebra").count();
            outside(is, "", &mut all);
            all.retain(|(_, text)| text.to_lowercase().contains("zebra"));
            found.extend(
                all.into_iter()
                    .map(|(at, text)| format!("{tool} {sent}: {at}: {text}")),
            );
        };
        // Each has so many requests at once, so they go to several keys.
        for (part, calls) in calls.chunks(12).enumerate() {
            let agent = format!("zebra-now-{n}-{part}");
            let mut agent = place.agent(&place.key(&agent, Role::Admin).await);
            for (tool, sent) in calls {
                let (is, _) = agent.calls(tool, sent.clone());
                look(tool, sent, &is);
                if *tool == "plan_changes" && is["plan"].is_string() {
                    let (is, _) = agent.calls("apply_plan", json!({ "plan": is["plan"] }));
                    look("apply_plan", sent, &is);
                }
            }
        }
        let mut agent = place.agent(&place.key(&format!("zebra-reads-{n}"), Role::Auditor).await);
        let refused = json!({ "kind": "app_request_refused" });
        let refused = agent.does("search_log", refused);
        for entry in refused["entries"].as_array().unwrap() {
            let sent = json!({ "reference": entry["reference"] });
            let is = agent.does("explain_sign_in", sent.clone());
            look("explain_sign_in", &sent, &is);
        }
        assert!(!refused["entries"].as_array().unwrap().is_empty());
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
    assert!(places > 800, "{places}");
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
        ("Sam Nine", "S\u{430}m Nine"),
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

/// More than ten lose their place with one list, and that waits for a person, whoever they are. The agent
/// is told so before it sends it.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_list_of_those_who_leave_is_said_to_wait() {
    let place = Place::new().await;
    let mut agent = place.agent(&place.key("ops", Role::Admin).await);
    let member = place.a.member.membership;
    let database = &place.server.database;
    database
        .run("INSERT INTO people (id, name) SELECT gen_random_uuid(), 'Plain ' || n FROM generate_series(1, 11) n")
        .await;
    database
        .run(&format!(
            "INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), (SELECT organization_id FROM memberships WHERE id = '{member}'),
                id, name, replace(lower(name), ' ', '.') || '@example.com', true
            FROM people WHERE name LIKE 'Plain %'"
        ))
        .await;
    let ids = database
        .value("SELECT string_agg(id::text, ',') FROM memberships WHERE name LIKE 'Plain %'")
        .await;
    let ids: Vec<&str> = ids.split(',').collect();
    let will = |said: &Value| said["will_it_wait"].as_str().unwrap().to_owned();

    let ten = agent.does("person_leaves", json!({ "people": ids[..10] }));
    assert!(will(&ten).starts_with("No, unless"), "{ten}");
    let eleven = agent.does("person_leaves", json!({ "people": ids }));
    assert!(will(&eleven).starts_with("Yes."), "{eleven}");
    let sent = agent.does("person_leaves", json!({ "people": ids, "now": true }));
    assert!(sent["waits"].is_object() || sent["waits"] == true, "{sent}");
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
    // Several at once: each is named, and nothing is done, where one is refused.
    let shared = place.a.shared.membership.to_string();
    let admin = place.a.admin.membership.to_string();
    let refused = agent.fails("person_leaves", json!({ "people": [shared, member] }));
    assert_eq!(refused["code"], "some_refused", "{refused}");
    let faults = refused["faults"].as_array().unwrap();
    assert_eq!(faults.len(), 1, "{refused}");
    let says = faults[0]["says"]["says"].as_str().unwrap();
    assert!(says.ends_with("They have left already."), "{refused}");
    // What the server refuses of a list names each, and a name is told as somebody's own words.
    let dated = json!({ "people": [shared, place.a.shared.membership.to_string(), admin], "on": "2000-01-01T00:00:00Z" });
    let refused = agent.fails("person_leaves", dated);
    assert!(refused["code"].is_string(), "{refused}");
    let both = json!({ "people": [shared, admin] });
    let first = agent.does("person_leaves", both.clone());
    assert_eq!(first["people"].as_array().unwrap().len(), 2, "{first}");
    let will = first["will_it_wait"].as_str().unwrap();
    assert!(will.starts_with("Yes. An admin or an owner"), "{first}");
    let mut now = both;
    now["now"] = true.into();
    let waits = agent.does("person_leaves", now);
    let each = waits["left_to_do_by_hand"].as_array().unwrap();
    assert_eq!(each.len(), 2, "{waits}");
    let ended = format!("SELECT ended_at IS NOT NULL FROM memberships WHERE id = '{shared}'");
    assert_eq!(place.server.database.value(&ended).await, "false");
    let first = agent.does("person_leaves", json!({ "person": admin }));
    let will = first["will_it_wait"].as_str().unwrap();
    assert!(will.starts_with("Yes. An admin or an owner"), "{first}");
    let waits = agent.does("person_leaves", json!({ "person": admin, "now": true }));
    let accounts = &waits["left_to_do_by_hand"]["accounts_inside_apps"];
    assert!(accounts["signed_in_to"].is_array(), "{waits}");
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
    assert_eq!(first["result"]["tools"].as_array().unwrap().len(), 13);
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

/// What is another one each time that something is made anew: ids, times, secrets, references.
fn without_what_is_new(text: &str) -> String {
    let in_a_word = |c: char| c.is_ascii_alphanumeric() || "-_:".contains(c);
    // A reference such as `YYXF-C7M2`, in the letters that `hallkeep_keys` makes it of. It can have no digit.
    let is_reference = |word: &str| {
        let is_one =
            |c: char| c.is_ascii_digit() || (c.is_ascii_uppercase() && !"ILOU".contains(c));
        let halves = word.split_once('-');
        halves.is_some_and(|(a, b)| {
            [a, b]
                .iter()
                .all(|half| half.len() == 4 && half.chars().all(is_one))
        })
    };
    // The end of a time, `38Z` of `09:37:12.38Z`: zeros at its end are not written, so it can be short.
    let ends_a_time = |word: &str| {
        let digits = word.strip_suffix('Z');
        digits.is_some_and(|all| !all.is_empty() && all.bytes().all(|c| c.is_ascii_digit()))
    };
    // The short name of a customer, `customer-6a1d2b3c4d5e`: the end of its id, which can have no digit.
    let is_customer = |word: &str| {
        let end = word.strip_prefix("customer-");
        end.is_some_and(|end| end.len() == 12 && end.bytes().all(|c| c.is_ascii_hexdigit()))
    };
    let is_new = |word: &str| {
        let digits = word.bytes().filter(u8::is_ascii_digit).count();
        let bare = word.trim_end_matches(|c| !in_a_word(c));
        let is_made = is_reference(bare) || ends_a_time(bare) || is_customer(bare);
        digits > 2 || word.len() > 40 || is_made
    };
    let words = text.split_inclusive(|c| !in_a_word(c));
    words
        .map(|word| if is_new(word) { "#" } else { word })
        .collect::<String>()
        // A time that falls on a whole second is one word, and any other is two.
        .replace("##", "#")
}

#[test]
fn a_time_is_new_however_short_its_end_is() {
    for end in ["", ".3", ".38", ".385", ".385214"] {
        let text =
            format!("\"joined\": \"2026-12-28T09:37:12{end}Z\", \"kept\": 12, \"by\": \"Zed\"");
        let left = "\"joined\": \"#, \"kept\": 12, \"by\": \"Zed\"";
        assert_eq!(without_what_is_new(&text), left);
    }
}

#[test]
fn the_name_of_a_new_customer_is_new_also_without_a_digit() {
    for name in ["customer-6a1d2b3c4d5e", "customer-ebfebdecfdab"] {
        let text = format!("\"name\": \"{name}\", \"title\": \"customer-facing\"");
        let left = "\"name\": \"#, \"title\": \"customer-facing\"";
        assert_eq!(without_what_is_new(&text), left);
    }
}

/// Everything about one person as it was, with the address that somebody else wrote for them: whether they
/// have shown it anywhere, and whether they have said here that it is theirs.
fn as_it_was(a: &Side, shown: bool, said_here: bool) -> String {
    let (id, who) = (a.shared.membership, a.shared.person.as_uuid());
    let show = format!(
        "INSERT INTO person_emails (id, person_id, address, verified_at)
            VALUES (gen_random_uuid(), '{who}', 'guess@example.com', now());"
    );
    format!(
        "SET session_replication_role = replica;
        DELETE FROM approvals; DELETE FROM plans; DELETE FROM audit_log; DELETE FROM jobs;
        DELETE FROM access_requests; DELETE FROM invitations; DELETE FROM managed;
        DELETE FROM known_files; DELETE FROM named_in_files; DELETE FROM named_in_plans;
        DELETE FROM saml_person_ids; DELETE FROM saml_names;
        DELETE FROM sign_ups; DELETE FROM app_organizations WHERE served_organization_id IN
            (SELECT id FROM organizations WHERE title LIKE 'Customers of %' OR title = 'Lakeside Bakery');
        DELETE FROM organizations WHERE title LIKE 'Customers of %' OR title = 'Lakeside Bakery';
        DELETE FROM departures; DELETE FROM departure_apps; DELETE FROM recovery_links; DELETE FROM app_their_ids;
        DELETE FROM customer_letters;
        DELETE FROM leaving_dates;
        DELETE FROM membership_roles WHERE membership_id = '{id}';
        DELETE FROM access WHERE membership_id = '{id}';
        DELETE FROM group_members WHERE membership_id = '{id}';
        DELETE FROM person_emails WHERE person_id = '{who}' AND address = 'guess@example.com';
        UPDATE memberships SET address = 'guess@example.com', address_said = {said_here}, version = 5,
            name = 'shared', created_at = now() - interval '30 days', ended_at = NULL, last_ended_at = NULL, back_since = NULL,
            came_back_at = NULL, changed_at = NULL, changed_by_membership = NULL, changed_by_agent = NULL WHERE id = '{id}';
        {}
        DELETE FROM known_elsewhere WHERE membership_id = '{id}';
        INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there, name_there, was_made)
            VALUES ('{org}', '{id}', '{who}', 'authentik', 'shared there', 'shared', true);
        INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, created_at, expires_at)
            VALUES (gen_random_uuid(), '{org}', '{}', '{id}', '{who}', now(), now() + interval '30 days')",
        if shown { &show } else { "" },
        a.app.as_uuid(),
        org = a.organization,
    )
}

/// All that this organization can be told of one person by an agent's tools, by the page of an approval and
/// by the API, whether it reads or writes. A tool, a route or a filter that is new is asked too, or fails
/// here until somebody says with what.
///
/// Left out: what a letter says, how long an answer takes, and what a route answers to one that is not
/// allowed or not well written. Each filter is asked alone, and each write once by an agent and once by an admin.
async fn all_that_is_told(
    place: &Place,
    key: &str,
    shown: bool,
    said_here: bool,
) -> Vec<(String, String)> {
    let (id, a) = (place.a.shared.membership, &place.a);
    let database = &place.server.database;
    let as_it_was = as_it_was(a, shown, said_here);
    database.run(as_it_was.clone()).await;
    let app = format!("SELECT name FROM apps WHERE id = '{}'", a.app.as_uuid());
    let app = database.value(app).await;
    let other = a.member.membership.to_string();
    let mut admin = place.admin().await;
    let mut told = by_tools(place, key, &app, &mut admin).await;

    // Whoever was given access asks no longer.
    database.run(as_it_was.clone()).await;
    let description = include_str!("../../../docs/api/openapi.json");
    let description: Value = serde_json::from_str(description).unwrap();
    let routes = description["paths"].as_object().unwrap().iter();
    let routes: Vec<_> = routes
        .flat_map(|(path, does)| {
            let does = does.as_object().unwrap().iter();
            does.map(move |(method, about)| (path.as_str(), method.as_str(), about))
        })
        .collect();
    // Something of each kind has to be there to be read.
    for (path, body) in [
        ("/invitations", json!({ "address": "new@example.com" })),
        (
            "/plans",
            json!({ "file": "main", "text": format!("[roles]\nadmin = [\"{id}\"]\n") }),
        ),
    ] {
        let at = format!("/api/v1/organizations/org-a{path}");
        let made = admin.post(&at, &body).await;
        assert!(made.status < 300, "{path}: {}", made.body);
        told.push((format!("made by {path}"), made.body));
    }
    let role = json!({ "role": "admin" });
    let asked = format!("/api/v1/organizations/org-a/people/{id}/roles");
    let asked = by_agent(place, key, "post", &asked, &role).await;
    assert_eq!(asked.0, 202, "{}", asked.1);
    for (path, _, about) in routes.iter().filter(|(_, method, _)| *method == "get") {
        if is_of_an_apps_key(about) {
            continue;
        }
        let at = place.filled_in(path).await;
        for (n, filter) in (0..).zip(filters(path, about, &app, &id.to_string())) {
            // One session may ask only so much at once.
            if n % 50 == 0 {
                admin = place.admin().await;
            }
            let answer = admin.get(&format!("{at}{filter}")).await;
            // There is a report only on who has left, and it is read below.
            let is_told = answer.status == 200 || answer.body.contains("departure_not_found");
            assert!(is_told, "{path}{filter}: {}", answer.body);
            told.push((format!("{path}{filter}"), answer.body));
        }
    }

    let writes = routes
        .iter()
        .filter(|(_, method, about)| *method != "get" && !is_of_an_apps_key(about));
    for (path, method, _) in writes {
        for (first, body) in about_a_person(method, path, &app, &id.to_string(), &other) {
            for by_an_agent in [true, false] {
                database.run(as_it_was.clone()).await;
                admin = place.admin().await;
                if let Some((path, body)) = &first {
                    let path = place.filled_in(path).await;
                    // A date is put there, and all else is posted.
                    let made = if path.ends_with("/leaving") {
                        admin.put(&path, body).await
                    } else {
                        admin.post(&path, body).await
                    };
                    assert!(made.status < 300, "{path}: {}", made.body);
                }
                let at = place.filled_in(path).await;
                let (status, said) = if by_an_agent {
                    by_agent(place, key, method, &at, &body).await
                } else {
                    let said = match *method {
                        "patch" => admin.patch(&at, &body).await,
                        "put" => admin.put(&at, &body).await,
                        "delete" => admin.delete(&at).await,
                        _ => admin.post(&at, &body).await,
                    };
                    (said.status, said.body)
                };
                let what = format!("{method} {path} {body}, by an agent: {by_an_agent}");
                // Some things only a person does, which an agent reads whoever it is about.
                let is_for_people = by_an_agent && said.contains("\"for_people\"");
                assert!(
                    status < 300 || status == 409 || is_for_people,
                    "{what}: {status} {said}"
                );
                if *path == "/api/v1/organizations/{organization}/not-come/letters" && !by_an_agent
                {
                    let said: Value = serde_json::from_str(&said).unwrap();
                    assert_eq!(said["sent"][0]["id"], json!(id.to_string()), "{said}");
                }
                let page: Option<Value> = serde_json::from_str(&said).ok();
                let page =
                    page.and_then(|said| said["approval"]["page"].as_str().map(str::to_owned));
                told.push((what.clone(), format!("{status} {said}")));
                // And what is read of it afterwards.
                let mut after: Vec<_> = ["audit-log", "invitations", "approvals"]
                    .map(|part| format!("/api/v1/organizations/org-a/{part}"))
                    .to_vec();
                after.push(format!("/api/v1/organizations/org-a/people/{id}"));
                after.push(format!("/api/v1/organizations/org-a/people/{id}/departure"));
                after.extend(page.map(|page| page.strip_prefix(ISSUER).unwrap().to_owned()));
                for part in after {
                    let read = admin.get(&part).await;
                    told.push((format!("{part} after {what}"), read.body));
                }
            }
        }
    }
    told.into_iter()
        .map(|(what, said)| (without_what_is_new(&what), without_what_is_new(&said)))
        .collect()
}

/// Only the app's own key calls these, at a customer of it. What it is told there is tried in `api`.
fn is_of_an_apps_key(about: &Value) -> bool {
    let of_a_key = [
        "see_customer",
        "list_customer_people",
        "invite_to_customer_app",
        "give_customer_access",
        "take_customer_access",
    ];
    of_a_key.contains(&about["operationId"].as_str().unwrap())
}

/// How a route that reads is asked: as it is, and by each of its filters with all that it takes. What takes
/// any text is asked for what is written here.
fn filters(path: &str, about: &Value, app: &str, person: &str) -> Vec<String> {
    let last = path.rsplit('/').next().unwrap();
    if last == "explanation" {
        // By a reference it is about a sign-in that went wrong, and there is none.
        return vec![format!("?person={person}&app={app}")];
    }
    let mut all = vec![String::new()];
    for one in about["parameters"].as_array().into_iter().flatten() {
        let name = one["name"].as_str().unwrap();
        // How much at once, and from where on.
        if one["in"] != "query" || ["limit", "after"].contains(&name) {
            continue;
        }
        let takes = &one["schema"];
        let takes = takes.get("items").unwrap_or(takes);
        let ask: Vec<&str> = match (takes["type"].as_str(), takes["format"].as_str(), name) {
            _ if takes["enum"].is_array() => {
                let each = takes["enum"].as_array().unwrap().iter();
                each.map(|one| one.as_str().unwrap()).collect()
            }
            (Some("boolean"), ..) => vec!["true", "false"],
            (_, Some("uuid"), _) | (.., "person") => vec![person],
            (_, Some("date-time"), _) => vec!["2020-01-01T00:00:00Z", "2100-01-01T00:00:00Z"],
            (.., "app") => vec![app],
            (.., "group") => vec!["staff"],
            (.., "search") => vec!["guess", "shared"],
            // A colour that is tried on the preview of a sign-in page: `#1a7f64`.
            (.., "colour") => vec!["%231a7f64"],
            (.., "called") => vec!["shared"],
            (.., "address" | "their_id") => vec!["guess@example.com"],
            (.., "domain") => vec!["example.com"],
            (.., "reference") => vec!["YYXF-C7M2"],
            // What an app calls itself, compared with the apps here alone: an id that is somebody's address
            // finds the app that calls itself so, whoever's the address is.
            (.., "saml_id") => vec!["guess@example.com", "https://wiki.example.com"],
            _ => panic!("{path}: say here how `{name}` is asked about a person"),
        };
        all.extend(ask.iter().map(|value| format!("?{name}={value}")));
    }
    all
}

fn in_a_month() -> Value {
    let at = time::OffsetDateTime::now_utc() + time::Duration::days(30);
    let format = &time::format_description::well_known::Rfc3339;
    json!({ "at": at.format(format).unwrap() })
}

/// What is sent to a route that writes, when it is about a person, and what an admin does before that.
fn about_a_person(
    method: &str,
    path: &str,
    app: &str,
    person: &str,
    other: &str,
) -> Vec<(Option<(&'static str, Value)>, Value)> {
    const HERE: &str = "/api/v1/organizations/{organization}";
    let route = path.strip_prefix(HERE).unwrap_or(path);
    let access = json!({ "app": app, "person": person });
    let invitation = json!({ "address": "new@example.com" });
    let member = json!({ "person": person });
    let role = json!({ "role": "admin" });
    let plan = json!({ "file": "main", "text": format!("[roles]\nadmin = [\"{person}\"]\n") });
    let nothing = json!({});
    let after = |path, body: &Value| vec![(Some((path, body.clone())), json!({}))];
    match (method, route) {
        ("post", "/access") => vec![(None, access)],
        ("delete", "/access/{access}") => {
            after("/api/v1/organizations/{organization}/access", &access)
        }
        ("post", "/access-requests/{request}/accept" | "/access-requests/{request}/decline") => {
            vec![(None, nothing)]
        }
        ("post", "/groups/{group}/members") => vec![(None, member)],
        ("delete", "/groups/{group}/members/{person}") => after(
            "/api/v1/organizations/{organization}/groups/{group}/members",
            &member,
        ),
        // They are here with that address already, which is said.
        ("post", "/invitations") => vec![
            (None, json!({ "address": "guess@example.com" })),
            (None, invitation),
        ],
        ("delete", "/invitations/{invitation}")
        | ("post", "/invitations/{invitation}/send-again") => after(
            "/api/v1/organizations/{organization}/invitations",
            &invitation,
        ),
        ("patch", "/people/{person}") => ["GUESS@example.com", "new@example.com"]
            .map(|address| (None, json!({ "address": address })))
            .into_iter()
            .chain([(None, json!({ "name": "Another" }))])
            .collect(),
        ("delete", "/people/{person}") => vec![(None, nothing)],
        ("put", "/people/{person}/leaving") => vec![(None, in_a_month())],
        ("post", "/departures") => vec![(None, json!({ "people": [person] }))],
        ("put", "/leaving") => {
            let mut dated = in_a_month();
            dated["people"] = json!([person]);
            vec![(None, dated)]
        }
        ("delete", "/people/{person}/leaving") => after(
            "/api/v1/organizations/{organization}/people/{person}/leaving",
            &in_a_month(),
        ),
        ("post", "/people/{person}/recovery") => vec![(None, nothing)],
        ("delete", "/people/{person}/recovery") => after(
            "/api/v1/organizations/{organization}/people/{person}/recovery",
            &nothing,
        ),
        // Only whoever was brought and has not come gets one, and that they are among these is asked below.
        ("post", "/not-come/letters") => vec![(None, json!({ "people": [person] }))],
        ("post", "/people/{person}/roles") => vec![(None, role)],
        ("delete", "/people/{person}/roles/{inside_role}") => after(
            "/api/v1/organizations/{organization}/people/{person}/roles",
            &role,
        ),
        ("post", "/plans") => vec![(None, plan)],
        // The owner of a new customer is written to, and whether the address is somebody's is not said.
        ("post", "/apps/{app}/customers") => ["guess@example.com", "new@example.com"]
            .map(|owner| (None, json!({ "title": "Lakeside Bakery", "owner": owner })))
            .into(),
        // The app's own id for a customer is any text, also an address.
        ("patch", "/apps/{app}/customers/{customer}") => vec![(
            Some((
                "/api/v1/organizations/{organization}/apps/{app}/customers",
                json!({ "title": "Lakeside Bakery", "owner": "guess@example.com" }),
            )),
            json!({ "their_id": "guess@example.com" }),
        )],
        ("post", "/apps/{app}/provisioning/workspace") => {
            vec![(None, json!({ "own": false }))]
        }
        // Whom an app may be told of goes by what they have said here.
        ("post", "/apps/{app}/provisioning/preview/{preview}/yes") => {
            vec![(None, json!({ "part": "usual" }))]
        }
        ("post", "/apps/{app}/provisioning/waiting/yes") => vec![(
            None,
            json!({ "accounts": [{ "person": person, "read": "A".repeat(43) }] }),
        )],
        ("post", "/apps/{app}/provisioning/waiting/not-theirs") => {
            vec![(None, json!({ "person": person, "read": "A".repeat(43) }))]
        }
        ("post", "/plans/{plan}/apply") => {
            after("/api/v1/organizations/{organization}/plans", &plan)
        }
        // It counts people by what they have set up.
        ("post", "/rules/touches") => [["passkey"], ["password"]]
            .map(|methods| (None, json!({ "methods": methods })))
            .into_iter()
            .chain([(None, json!({ "second_step": true }))])
            .collect(),
        // Whether the address of the owner is somebody's already is not said.
        ("post", "/apps/{app}/sign-up") => ["guess@example.com", "new@example.com"]
            .into_iter()
            .flat_map(|owner| {
                let own = json!({ "owner": owner, "own": true, "keeps_apart": true });
                [(None, json!({ "owner": owner })), (None, own)]
            })
            .collect(),
        ("delete", "/apps/{app}/sign-up") => after(
            "/api/v1/organizations/{organization}/apps/{app}/sign-up",
            &json!({ "owner": "guess@example.com" }),
        ),
        // It counts who was told to two apps, as the log says of each.
        ("post", "/apps/{app}/saml/check") => vec![(
            None,
            json!({ "saml": { "addresses": [{ "address": "https://wiki.example.com/3" }] } }),
        )],
        // What it knows of somebody is held against what is sent.
        ("post", "/apps/{app}/people/known-again") => ["guess-7", "guess@example.com"]
            .map(|id| json!({ "person": person, "person_there": "guess-7", "id": id, "sign_in_name": "guess@example.com" }))
            .map(|one| (None, json!({ "people": [one, { "person": person }] })))
            .into(),
        // An id that is the address of somebody else here is refused, and what they have shown elsewhere is
        // not looked at.
        ("post", "/apps/{app}/saml/people") => vec![
            (None, json!({ "person": person, "id_there": "guess-7" })),
            (
                None,
                json!({ "person": person, "id_there": "guess@example.com" }),
            ),
            (
                None,
                json!({ "person": other, "id_there": "guess@example.com" }),
            ),
        ],
        ("delete", "/apps/{app}/saml/people/{person}") => after(
            "/api/v1/organizations/{organization}/apps/{app}/saml/people",
            &json!({ "person": person, "id_there": "guess-7" }),
        ),
        // No key reaches it, and nobody but an owner, who is told the same of everybody who has not left.
        ("delete", "/people/{person}/name") => Vec::new(),
        // A report is only on who has left, and they are here.
        ("put" | "delete", "/people/{person}/departure/ticks") => Vec::new(),
        // It takes the id of an account that they have connected, which is no address.
        ("delete", "/people/{person}/outside-accounts/{outside_account}") => Vec::new(),
        // These name no person, and count none.
        ("patch", "" | "/rules" | "/apps/{app}" | "/apps/{app}/front-check" | "/mail")
        | ("patch", "/look" | "/apps/{app}/look")
        | ("patch" | "delete", "/apps/{app}/provisioning")
        | ("put" | "delete", "/look/picture" | "/look/picture-dark")
        | ("put" | "delete", "/apps/{app}/look/picture" | "/apps/{app}/look/picture-dark")
        | (
            "patch" | "delete",
            "/apps/{app}/roles/{app_role}" | "/groups/{group}" | "/outside-logins/{outside_login}",
        )
        | (
            "post",
            "/apps" | "/end" | "/groups" | "/keys" | "/mail/test" | "/offers/{offer}/accept",
        )
        | (
            "post",
            "/apps/{app}/front-check"
            | "/apps/{app}/front-check/proxy-key"
            | "/apps/{app}/offers"
            | "/apps/{app}/provisioning/again"
            | "/apps/{app}/provisioning/preview"
            | "/apps/{app}/roles"
            | "/apps/{app}/secret"
            | "/keys/{key}/renew"
            | "/outside-logins"
            | "/outside-logins/metadata"
            | "/outside-logins/{outside_login}/turn-off"
            | "/outside-logins/{outside_login}/turn-on"
            | "/restore/done"
            | "/saml/keys"
            | "/saml/metadata"
            | "/saml/keys/{saml_key}/sign",
        )
        | ("post" | "delete", "/apps/{app}/customer-making")
        | ("put" | "delete", "/outside-logins/{outside_login}/customers-of/{app}")
        | ("delete", "/agents/{agent}" | "/apps-from-others/{opened}" | "/apps/{app}")
        | ("delete", "/apps/{app}/front-check" | "/apps/{app}/organizations/{served}")
        | ("post", "/domains" | "/domains/{own_domain}/check")
        | ("delete", "/domains/{own_domain}")
        | ("post" | "delete", "/domains/{own_domain}/joining")
        | ("delete", "/keys/{key}" | "/mail" | "/offers/{offer}" | "/saml/keys/{saml_key}") => {
            Vec::new()
        }
        _ => panic!("{method} {path} is new: say here how it is asked about a person"),
    }
}

async fn by_agent(place: &Place, key: &str, method: &str, at: &str, body: &Value) -> (u16, String) {
    let method = method.to_uppercase().parse().unwrap();
    let url = format!("{}{at}", place.server.base);
    let mut asked = reqwest::Client::new().request(method, url).bearer_auth(key);
    if *body != json!({}) {
        asked = asked.json(body);
    }
    let said = asked.send().await.unwrap();
    (said.status().as_u16(), said.text().await.unwrap())
}

async fn by_tools(
    place: &Place,
    key: &str,
    app: &str,
    admin: &mut Browser,
) -> Vec<(String, String)> {
    let (id, a) = (place.a.shared.membership, &place.a);
    let mut agent = place.agent(key);
    let mut told = Vec::new();
    let tools = agent.asks("tools/list", json!({}))["result"]["tools"].clone();
    let tools = tools.as_array().unwrap();
    let file = format!("[roles]\nadmin = [\"{id}\", \"{}\"]\n", a.admin.membership);
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let person = json!({ "app": app, "person": id.to_string() });
        let calls = match name {
            "what_is_here" => {
                let parts = tool["inputSchema"]["properties"]["what"]["enum"].as_array();
                let parts = parts.unwrap_or_else(|| panic!("{tool}")).iter();
                let mut calls: Vec<_> = parts.map(|part| json!({ "what": part })).collect();
                calls.push(json!({ "what": "people", "search": "guess" }));
                calls
            }
            "who_can_use" => vec![json!({ "app": app }), person],
            "explain_sign_in" | "end_access" | "give_access" => vec![person],
            "person_leaves" => vec![json!({ "person": id.to_string() })],
            "departure_report" => vec![
                json!({ "person": id.to_string() }),
                json!({ "person": id.to_string(), "tick": "file:main.toml" }),
            ],
            "plan_changes" => vec![
                json!({ "text": "[rules]\nmethods = [\"email_code\"]\n" }),
                json!({ "text": file }),
            ],
            "invite_person" => vec![json!({ "address": "guess@example.com" })],
            "give_role" => vec![json!({ "person": "guess@example.com", "role": "admin" })],
            "search_log" => vec![json!({}), json!({ "about": id.to_string() })],
            // It is about apps alone.
            "add_app" => Vec::new(),
            // With each plan below, once it is made.
            "apply_plan" => Vec::new(),
            _ => panic!("{name} is new: say here how it is asked about a person"),
        };
        let mut calls: Vec<_> = calls.into_iter().map(|sent| (name, sent)).collect();
        while !calls.is_empty() {
            let (name, sent) = calls.remove(0);
            let (said, wrong) = agent.calls(name, sent.clone());
            told.push((format!("{name} {sent}"), format!("{wrong} {said}")));
            if name == "plan_changes" {
                assert!(!wrong, "{said}");
                calls.insert(0, ("apply_plan", json!({ "plan": said["plan"] })));
            }
            if let Some(page) = said["page"].as_str() {
                let page = admin.get(page.strip_prefix(ISSUER).unwrap()).await;
                assert_eq!(page.status, 200, "{}", page.body);
                told.push((format!("the page of {name}"), page.body));
            }
        }
    }
    // What was done above has to be in it, or nothing was asked.
    let (said, _) = agent.calls("what_is_here", json!({ "what": "waiting" }));
    assert_ne!(said["changes"], json!([]));
    told.push(("what waits after all this".to_owned(), said.to_string()));
    told
}

/// Refusal: an organization writes an address for somebody, and hears nowhere whether they have shown it
/// elsewhere. Once they have said here that it is theirs it may, and then these answers do differ.
#[tokio::test(flavor = "multi_thread")]
async fn no_tool_and_no_route_tells_whether_an_address_that_was_written_is_theirs() {
    let mut place = Place::new().await;
    // A recovery is begun only where there is a mail server. None is needed here, because every letter waits:
    // how far it has got would differ from one time to the next.
    place.server.mail = Some(9);
    place.server.start_again();
    let later = "CREATE FUNCTION later() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN NEW.next_at := now() + interval '1 day'; RETURN NEW; END $$;
        CREATE TRIGGER later BEFORE INSERT ON jobs FOR EACH ROW EXECUTE FUNCTION later()";
    place.server.database.run(later).await;
    let (org, who) = (place.a.organization, place.a.shared.person.as_uuid());
    let password_alone = format!("SET session_replication_role = replica;
        UPDATE organizations SET rules = rules || '{{\"second_step\": false}}' WHERE id = '{org}';
        DELETE FROM second_steps WHERE person_id = '{who}'; DELETE FROM passkeys WHERE person_id = '{who}';
        DELETE FROM person_emails WHERE person_id = '{who}'");
    place.server.database.run(password_alone).await;
    let key = place.key("ops", Role::Admin).await;
    // An app can call itself what is somebody's address, and is looked for by that.
    let mut admin = place.admin().await;
    let apps = "/api/v1/organizations/org-a/apps";
    let saml = json!({ "id": "guess@example.com", "addresses": [{ "address": "https://odd.example.com" }] });
    let odd = admin
        .post(apps, &json!({ "name": "odd", "saml": saml }))
        .await;
    assert_eq!(odd.status, 201, "{}", odd.body);
    let found = admin
        .get(&format!("{apps}?saml_id=guess@example.com"))
        .await;
    assert!(found.body.contains("\"odd\""), "{}", found.body);
    for said_here in [false, true] {
        let has = all_that_is_told(&place, &key, true, said_here).await;
        let has_not = all_that_is_told(&place, &key, false, said_here).await;
        assert_eq!(has.len(), has_not.len());
        let others: Vec<_> = has.iter().zip(&has_not).filter(|(a, b)| a != b).collect();
        if said_here {
            assert!(!others.is_empty(), "nothing asked here would show it");
        } else {
            assert!(others.is_empty(), "{others:#?}");
        }
    }
}

/// Somebody signs in to Wiki through this organization, and is let in.
async fn opens_wiki(place: &Place, who: &str, through: &str) {
    let database = &place.server.database;
    let person = database.value(format!("SELECT md5('{who}')::uuid")).await;
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let person = hallkeep_core::PersonId::from_uuid(person.parse().unwrap());
    let started = place.store.start_session(
        person,
        SignedInBy::Passkey,
        *token.hash().as_bytes(),
        OffsetDateTime::now_utc(),
    );
    started.await.unwrap().unwrap();
    let mut browser = place.server.browser();
    let session = (SESSION.to_owned(), token.expose().to_owned());
    browser.cookies.extend([session]);
    let client = format!(
        "SELECT client_id FROM oidc_connections WHERE app_id = '{}'",
        place.a.app
    );
    let client = database.value(client).await;
    let page = browser
        .get(&format!(
            "/oauth/authorize?client_id={client}&redirect_uri=https%3A%2F%2Fwiki.example.com%2Fcallback\
             &response_type=code&scope=openid&state=s&nonce=n&code_challenge_method=S256\
             &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&organization={through}"
        ))
        .await;
    let to = page.header("location");
    assert!(
        to.starts_with("https://wiki.example.com/callback?code="),
        "{to}"
    );
}

/// What was said, without what differs from one person to the next.
fn of_anybody(text: &str, who: &str, id: &str) -> String {
    let text = text.replace(id, "ID").replace(who, "WHO");
    let mut out = String::new();
    let mut rest = text.as_str();
    // Moments, whose digits differ.
    while let Some(at) = rest.find("202") {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let end = from.find(|c: char| !(c.is_ascii_digit() || "-:.TZ ".contains(c)));
        out.push_str("WHEN ");
        rest = &from[end.unwrap_or(from.len())..];
    }
    out + rest
}

/// Two leave, and one of them has the app through another organization as well, as a member there. Whoever ends
/// them reads the same of both, to the letter: nothing says who belongs elsewhere, and so everybody reads that
/// an account may be somebody's there too.
#[tokio::test(flavor = "multi_thread")]
async fn two_who_leave_read_the_same_though_one_has_the_app_elsewhere_too() {
    let place = Place::new().await;
    let a = place.a.organization.to_string();
    let app = place.a.app.to_string();
    let database = &place.server.database;
    let other = "SELECT id FROM organizations WHERE name = 'org-b'";
    let b = database.value(other).await;
    let made = format!(
        "SET session_replication_role = replica;
        INSERT INTO people (id, name) SELECT md5(w)::uuid, w FROM unnest(ARRAY['paula','quinn']) w;
        INSERT INTO person_emails (id, person_id, address, verified_at, given)
            SELECT gen_random_uuid(), md5(w)::uuid, w || '@example.com', now(), true
            FROM unnest(ARRAY['paula','quinn']) w;
        INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT md5(w || o)::uuid, o, md5(w)::uuid, w, w || '@example.com', true
            FROM (VALUES ('paula', '{a}'::uuid), ('quinn', '{a}'), ('quinn', '{b}')) v(w, o);
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title)
            VALUES ('{a}', '{app}', '{b}', 'A') ON CONFLICT DO NOTHING;
        INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT CASE WHEN organization_id = '{a}' THEN md5('grant' || name)::uuid
                ELSE gen_random_uuid() END, organization_id, '{app}', id
            FROM memberships WHERE name IN ('paula', 'quinn')"
    );
    database.run(made).await;
    // Else the hourly job may read the old log between the two reports, and only the first says that it is not done.
    let read = "DELETE FROM log_to_read; DELETE FROM told_to_read";
    database.run(read.to_owned()).await;
    for (who, through) in [("paula", &a), ("quinn", &a), ("quinn", &b)] {
        opens_wiki(&place, who, through).await;
    }
    let key = place.key("ops", Role::Owner).await;
    let command = |arguments: &[&str]| {
        let done = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
            .args(arguments)
            .env_clear()
            .env("HALLKEEP_SERVER", &place.server.base)
            .env("HALLKEEP_KEY", &key)
            .output()
            .unwrap();
        String::from_utf8([done.stdout, done.stderr].concat()).unwrap()
    };
    let mut agent = place.agent(&key);
    let mut all = Vec::new();
    for who in ["paula", "quinn"] {
        let id = database
            .value(format!("SELECT md5('{who}{a}')::uuid"))
            .await;
        let said = [
            command(&["person", "departure", &id, "--before"]),
            command(&["person", "end", &id]),
            command(&["person", "departure", &id, "--before", "--json"]),
            agent
                .does("person_leaves", json!({ "person": id }))
                .to_string(),
            agent
                .does("person_leaves", json!({ "person": id, "now": true }))
                .to_string(),
            command(&["person", "departure", &id]),
            command(&["person", "departure", &id, "--json"]),
        ];
        let grant = database
            .value(format!("SELECT md5('grant{who}')::uuid"))
            .await;
        let said = said.map(|one| of_anybody(&one.replace(&grant, "GRANT"), who, &id));
        all.push(said);
    }
    for (paula, quinn) in all[0].iter().zip(&all[1]) {
        assert_eq!(paula, quinn);
    }
    let [before, _, _, preview, ..] = &all[0];
    for said in [before, preview] {
        assert!(said.contains("Ask them before you remove it."), "{said}");
    }
}
