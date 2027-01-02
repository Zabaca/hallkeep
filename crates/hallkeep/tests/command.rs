//! The command as someone meets it who has never seen it: the real program, talking to the real
//! server. Run with `--nocapture` it prints all that is typed and all that is said.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

#[path = "command_parts/scim.rs"]
mod scim;
mod support;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::sync::{Arc, Mutex, mpsc};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_keys::{RandomToken, TokenKind};
use scim::{ScimApp, TOKEN};
use serde_json::{Value, json};
use support::authentik::an_authentik;
use support::{Browser, ISSUER, Server, command};
use tempfile::TempDir;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use uuid::Uuid;

/// Whoever types: a home folder of their own, and what they have set.
struct Someone {
    home: TempDir,
    set: Vec<(&'static str, String)>,
}

#[derive(Debug)]
struct Heard {
    exit: i32,
    out: String,
    err: String,
}

impl Heard {
    fn good(self) -> String {
        assert_eq!((self.exit, self.err.as_str()), (0, ""), "{}", self.out);
        self.out
    }

    /// An answer on standard output that is no yes.
    fn not_yet(self) -> String {
        assert_eq!((self.exit, self.err.as_str()), (11, ""), "{}", self.out);
        self.out
    }

    fn json(self) -> Value {
        serde_json::from_str(&self.good()).unwrap()
    }

    /// What a failure said, which is on standard error alone and names its code.
    fn bad(self, exit: i32, code: &str) -> String {
        assert_eq!((self.exit, self.out.as_str()), (exit, ""), "{}", self.err);
        assert!(self.err.contains(&format!("[{code}]")), "{}", self.err);
        assert!(self.err.starts_with("hallkeep: "), "{}", self.err);
        self.err
    }
}

impl Someone {
    fn new() -> Self {
        let home = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let set = Vec::new();
        Self { home, set }
    }

    /// With the server and the key in variables.
    fn with(server: &str, key: &str) -> Self {
        let set = vec![
            ("HALLKEEP_SERVER", server.to_owned()),
            ("HALLKEEP_KEY", key.to_owned()),
        ];
        Self { set, ..Self::new() }
    }

    fn types(&self, line: &str) -> Heard {
        let words: Vec<_> = line.split_whitespace().collect();
        self.types_words(&words)
    }

    fn types_words(&self, words: &[&str]) -> Heard {
        let done = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
            .args(words)
            .env_clear()
            .env("HOME", self.home.path())
            .envs(self.set.iter().map(|(name, value)| (name, value)))
            .output()
            .unwrap();
        let heard = Heard {
            exit: done.status.code().unwrap(),
            out: String::from_utf8(done.stdout).unwrap(),
            err: String::from_utf8(done.stderr).unwrap(),
        };
        let typed = words.join(" ");
        let whole = [heard.out.as_str(), heard.err.as_str()].concat();
        let shown: String = whole.chars().take(3000).collect();
        println!("$ hallkeep {typed}\n{shown}");
        println!("({})\n", heard.exit);
        let said = whole;
        assert!(!said.contains('\u{2014}'), "{said}");
        // Whoever types commands is told of commands, and of no request of the API.
        assert!(
            words.contains(&"--json") || !said.contains("/api/v1"),
            "{said}"
        );
        heard
    }
}

/// The key that `hallkeep key create --owner` prints at the machine, where no agent has to ask.
async fn owner_key(server: &Server) -> String {
    let alone = "UPDATE organizations SET agents_need_approval = false";
    server.database.run(alone).await;
    let made = command(&server.database, &["key", "create", "--owner"]);
    let made = { made }.output().unwrap();
    let said = String::from_utf8(made.stdout).unwrap();
    println!("$ hallkeep key create --owner\n{said}");
    assert!(made.status.success(), "{:?}", made.stderr);
    key_in(&said)
}

fn key_in(said: &str) -> String {
    let mut lines = said.lines().map(str::trim);
    let key = lines.find(|line| line.starts_with("hk_key_"));
    key.unwrap_or_else(|| panic!("no key in {said}")).to_owned()
}

/// Only `audit` can be asked for less. The other lists come whole.
#[tokio::test]
async fn what_takes_too_long_is_told_with_what_the_command_takes() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    owner.types("group add staff").good();
    let slow = ["audit_log", "groups"].map(|table| {
        format!(
            "CREATE POLICY slow ON {table} AS RESTRICTIVE
                USING ((SELECT count(*) FROM pg_sleep(20)) = 1);"
        )
    });
    server.database.run(slow.concat()).await;
    let said = owner.types("group list").bad(7, "too_much_to_read");
    assert!(said.contains("Try again in a moment.") && !said.contains("limit"));
    let said = owner.types("audit").bad(7, "too_much_to_read");
    for one in ["\"--limit\"", "\"--from\"", "\"--until\""] {
        assert!(said.contains(one), "{said}");
    }
}

/// What ticket 05 is done with: nothing is used but the command.
#[tokio::test]
async fn an_app_is_added_and_opened_to_a_group_with_the_command_alone() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let said = owner.types("whoami").good();
    assert!(said.contains("Northwind Dental") && said.contains("owner"));

    let said = owner
        .types("key create deploy-agent --role admin --days 30")
        .good();
    let agent = Someone::with(&server.base, &key_in(&said));
    let words = [
        "app",
        "add",
        "grafana-prod",
        "--title",
        "Grafana",
        "--redirect",
        "https://grafana.example.com/login/generic_oauth",
    ];
    let said = agent.types_words(&words).good();
    for part in [
        "hk_app_",
        "https://login.example.com/.well-known/openid-configuration",
        "Nobody can open this app yet",
        "hallkeep access grant --app grafana-prod --group",
    ] {
        assert!(said.contains(part), "{part}");
    }
    agent.types("group add staff --title Staff").good();
    let said = agent
        .types("group add-member staff --person ROBIN@example.com")
        .good();
    assert!(said.contains("\"Robin Vega\" (robin@example.com) is in these groups now: staff."));
    let said = agent
        .types("access grant --app grafana-prod --group staff")
        .good();
    assert_eq!(
        said.trim(),
        "Everyone in the group Staff can open Grafana now."
    );
    assert!(
        agent
            .types("access list --app grafana-prod")
            .good()
            .contains("group staff")
    );
    let given = |to: &str| format!("access list --app grafana-prod --given-to {to}");
    assert!(agent.types(&given("group")).good().contains("group staff"));
    assert!(agent.types(&given("person")).good().contains("No access"));
    let said = agent.types("app show grafana-prod").good();
    assert!(!said.contains("Nobody can open") && !said.contains("hk_app_"));
    assert!(said.contains("hallkeep app new-secret grafana-prod"));

    let log = agent.types("audit").good();
    for line in [
        "Whoever runs Hallkeep made a key for the agent owner.",
        "owner made a key for the agent deploy-agent.",
        "deploy-agent added the app Grafana.",
        "deploy-agent put Robin Vega in the group Staff.",
        "deploy-agent gave the group Staff access to the app Grafana.",
    ] {
        assert!(log.contains(line), "{line}\n{log}");
    }
    let newest = agent.types("audit --limit 1").good();
    assert!(newest.contains("access to the app Grafana") && newest.contains("--limit"));
    // Who let the group into the app, of all that names either.
    let id = |said: &Value| said["id"].as_str().unwrap().to_owned();
    let app = id(&agent.types("app show grafana-prod --json").json());
    let staff = id(&agent.types("group show staff --json").json());
    let both = agent
        .types(&format!("audit --about {app} --about {staff}"))
        .good();
    let line = "deploy-agent gave the group Staff access to the app Grafana.";
    assert!(
        both.contains(line) && both.trim().lines().count() == 1,
        "{both}"
    );

    // One who has a group's access once for each role has it through one group, and is told so once.
    for role in ["editor", "viewer"] {
        agent
            .types(&format!("app-role add grafana-prod {role}"))
            .good();
        let as_it = format!("access grant --app grafana-prod --group staff --role {role}");
        agent.types(&as_it).good();
    }
    let what = agent.types("access what robin@example.com").good();
    assert_eq!(what.matches("group staff").count(), 1, "{what}");
    assert!(what.contains("editor, viewer"), "{what}");

    let said = agent
        .types("access remove --app grafana-prod --group staff")
        .good();
    assert!(said.contains("lost this access"));
    // An app with SAML is not told of either, and whoever types it hears so.
    let stay = "stay in until it ends that itself.";
    let said = agent
        .types("group remove-member staff --person robin@example.com")
        .good();
    assert!(said.contains(stay), "{said}");
    agent.types("group show staff").good();
    let said = agent.types("group remove staff").good();
    assert!(
        said.contains("stays in until it ends that itself."),
        "{said}"
    );
    agent
        .types("app change grafana-prod --enabled false --groups-in-id-token true")
        .good();
    let said = agent.types("app new-secret grafana-prod").good();
    assert!(said.contains("hk_app_"));
    agent.types("app list").good();
    agent.types("app remove grafana-prod").good();
    for empty in ["app list", "group list", "access list"] {
        agent.types(empty).good();
    }
    agent.types("person list").good();
    agent.types("person show robin@example.com").good();
    agent.types("key list").good();
}

/// What docs/front-check says to type, and the rest that there is.
#[tokio::test]
async fn a_front_check_is_set_up_and_ended_with_the_command() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    owner
        .types("app add wiki --public --redirect https://wiki.example.com/_hallkeep/back")
        .bad(7, "request_wrong");
    let said = owner.types("app add wiki --public").good();
    let next = "hallkeep front-check add wiki --host HOST";
    assert!(said.contains(next), "{said}");
    let said = owner
        .types("front-check show wiki")
        .bad(5, "front_check_not_found");
    assert!(
        said.contains("hallkeep front-check add wiki --host"),
        "{said}"
    );

    let said = owner
        .types("front-check add wiki --host wiki.example.com")
        .good();
    assert!(said.contains("hk_proxy_") && said.contains("/front-check/caddy"));
    let shown = owner.types("app show wiki").good();
    assert!(
        shown.contains("https://wiki.example.com/_hallkeep/back"),
        "{shown}"
    );
    let shown = owner.types("front-check show wiki").good();
    assert!(!shown.contains("hk_proxy_") && shown.contains("not shown again"));
    owner
        .types("front-check add wiki --host wiki.example.com")
        .bad(6, "front_check_exists");
    owner
        .types("front-check change wiki")
        .bad(2, "nothing_to_change");

    let said = owner
        .types("front-check change wiki --network 192.0.2.7 --refuse-sent-headers false")
        .good();
    assert!(said.contains("192.0.2.7") && said.contains("not looked at"));
    let said = owner.types("front-check new-key wiki --json").json();
    assert!(
        said["proxy_key"]
            .as_str()
            .is_some_and(|key| key.starts_with("hk_proxy_"))
    );
    owner.types("front-check end wiki").good();

    // Where the proxy asks from is never enough.
    let with = "front-check add wiki --host wiki.example.com --network 192.0.2.7";
    assert_eq!(owner.types(&format!("{with} --no-key")).exit, 2);
    assert!(owner.types(with).good().contains("hk_proxy_"));
    let log = owner.types("audit").good();
    assert!(!log.contains("hk_proxy_"), "{log}");
}

/// Refusal R37 on the way: the key that signs is not ended.
#[tokio::test]
async fn the_key_for_saml_is_changed_with_the_command() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let said = owner.types("saml show").good();
    assert!(
        said.contains("/sign-in") && said.contains("hallkeep saml new-key"),
        "{said}"
    );
    let first = owner.types("saml new-key").good();
    assert!(first.contains("(signs)"), "{first}");
    assert!(first.contains("\n-----BEGIN CERTIFICATE-----\n"), "{first}");
    let both = owner.types("saml new-key --json").json();
    let id = |at: usize| both["keys"][at]["id"].as_str().unwrap().to_owned();
    assert_eq!(both["keys"][1]["state"], "next");
    owner.types("saml new-key").bad(6, "saml_key_exists");
    owner
        .types(&format!("saml end-key {}", id(0)))
        .bad(6, "saml_key_signs");
    let over = owner.types(&format!("saml sign-with {}", id(1))).good();
    assert!(over.contains(&format!("Key {} (signs)", id(1))), "{over}");
    assert!(over.contains(&format!("Key {} (signed before)", id(0))));
    let ended = owner.types(&format!("saml end-key {}", id(0))).good();
    assert!(!ended.contains(&id(0)), "{ended}");

    // Once more, and each app by itself.
    owner
        .types("saml add notes --title Notes --id https://notes.example.com --address https://notes.example.com/saml")
        .good();
    let both = owner.types("saml new-key --json").json();
    let id = |at: usize| both["keys"][at]["id"].as_str().unwrap().to_owned();
    let (before, next) = (id(0), id(1));
    let either = format!("saml sign-with {next} --apps-stay --app notes");
    assert_eq!(owner.types(&either).exit, 2);
    let begun = owner
        .types(&format!("saml sign-with {next} --apps-stay"))
        .good();
    let still = format!("Key {before} (signed before, and still does for Notes)");
    assert!(begun.contains(&still), "{begun}");
    owner
        .types(&format!("saml end-key {before}"))
        .bad(6, "saml_key_signs");
    let over = owner
        .types(&format!("saml sign-with {next} --app notes"))
        .good();
    assert!(
        over.contains(&format!("Key {before} (signed before)")),
        "{over}"
    );
    owner.types(&format!("saml end-key {before}")).good();
}

/// What an app says of itself, with something in its id that a shell would run.
const NOTES: &str = r#"<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="https://notes.example.com/$(id)">
<md:SPSSODescriptor AuthnRequestsSigned="true" protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol">
<md:AssertionConsumerService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-POST" Location="https://notes.example.com/saml" index="3"/>
</md:SPSSODescriptor></md:EntityDescriptor>"#;

/// An app with SAML from its metadata to the ids of its people, by the command alone.
#[tokio::test]
async fn an_app_with_saml_is_read_added_and_changed_with_the_command() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let file = folder.path().join("notes.xml");
    std::fs::write(&file, NOTES).unwrap();
    let file = file.to_str().unwrap();

    let read = owner.types_words(&["saml", "read", "--file", file]).good();
    let command = "hallkeep saml add NAME --id='https://notes.example.com/$(id)' --address='3=https://notes.example.com/saml'";
    assert!(read.contains(command), "{read}");
    assert!(
        read.contains("for a Unix shell or PowerShell. Do not use it in cmd"),
        "{read}"
    );
    // With what is not the same to every shell there is none to copy.
    for mark in [
        '\'', '"', '\\', '!', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}',
    ] {
        let written = if mark == '"' {
            "&quot;".to_owned()
        } else {
            mark.to_string()
        };
        std::fs::write(file, NOTES.replace("$(id)", &written)).unwrap();
        let read = owner.types_words(&["saml", "read", "--file", file]).good();
        assert!(!read.contains("saml add NAME"), "{read}");
        assert!(read.contains("Type it by hand"), "{read}");
    }
    assert!(
        read.contains("People are sent to these addresses"),
        "{read}"
    );
    // The kind of name that it asks for goes into the command. Where there is none, it says so before.
    assert!(read.contains("does not say which kind of name"), "{read}");
    assert!(read.contains("read that again before you add it"), "{read}");
    assert!(!read.contains("hallkeep saml give-id"), "{read}");
    assert!(read.contains("--answers-anyway true"), "{read}");
    let service = "<md:AssertionConsumerService ";
    let persistent =
        "<md:NameIDFormat>urn:oasis:names:tc:SAML:2.0:nameid-format:persistent</md:NameIDFormat>";
    let asks = NOTES.replace(service, &format!("{persistent}{service}"));
    std::fs::write(file, asks).unwrap();
    let read = owner.types_words(&["saml", "read", "--file", file]).good();
    let with = format!("{command} --name-from permanent_id\n");
    assert!(format!("{read}\n").contains(&with), "{read}");
    assert!(!read.contains("--answers-anyway"), "{read}");
    // Whoever is there already would be somebody new.
    assert!(read.contains("hallkeep saml give-id"), "{read}");
    // It saved nothing.
    assert!(
        owner
            .types("app list")
            .good()
            .contains("There are no apps yet")
    );
    owner
        .types("saml read --file no-such-file")
        .bad(2, "file_unreadable");
    let open = "saml read --address http://notes.example.com/metadata";
    let said = owner.types(open).bad(7, "request_wrong");
    assert!(
        said.contains("--address") && said.contains("begins with http://"),
        "{said}"
    );
    std::fs::write(file, "<a/>").unwrap();
    let said = owner.types_words(&["saml", "read", "--file", file]);
    assert!(said.bad(7, "request_wrong").contains("--file"));

    // The server does not get to see a key. It would answer in its own words, with a 7.
    let key = "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n";
    std::fs::write(file, key).unwrap();
    let read = ["saml", "read", "--file", file];
    let add = [
        "saml",
        "add",
        "notes",
        "--id=a",
        "--address=b",
        "--certificate",
        file,
    ];
    for words in [&read[..], &add[..]] {
        owner.types_words(words).bad(2, "private_key_given");
    }

    let missing = owner.types("saml add notes").bad(2, "app_incomplete");
    assert!(
        missing.contains("--id") && missing.contains("--address"),
        "{missing}"
    );
    let add = "saml add notes --title Notes --id https://notes.example.com --address 3=https://notes.example.com/saml --attribute mail=address --needs-full-name";
    let added = owner.types(add).good();
    for part in [
        "The app Notes is there, as notes.",
        "https://notes.example.com/saml (number 3)",
        "mail (address)",
        "-----BEGIN CERTIFICATE-----",
        "/sign-in",
        "hallkeep access grant --app notes",
    ] {
        assert!(added.contains(part), "{part}: {added}");
    }
    // Of an app that is here at the same address, what helps is to change it, and no command adds it.
    std::fs::write(file, NOTES.replace("/$(id)", "")).unwrap();
    let read = owner.types_words(&["saml", "read", "--file", file]).good();
    assert!(read.contains("The app notes is here already"), "{read}");
    let changes = "hallkeep saml change notes --look --address='3=https://notes.example.com/saml'";
    assert!(read.contains(changes), "{read}");
    for none in ["saml add", "--another-account", "before you add it"] {
        assert!(!read.contains(none), "{none}: {read}");
    }
    // At another address it can be another account at the service, and is added as ever.
    let elsewhere = NOTES
        .replace("/$(id)", "")
        .replace("example.com/saml", "example.com/elsewhere");
    std::fs::write(file, elsewhere).unwrap();
    let read = owner.types_words(&["saml", "read", "--file", file]).good();
    assert!(read.contains("saml add NAME"), "{read}");
    assert!(read.contains("--another-account"), "{read}");
    assert!(!read.contains("is here already, with"), "{read}");

    let again =
        "saml add other --id https://notes.example.com --address https://notes.example.com/2";
    let shared = owner.types(again);
    // A second app with the id waits for a person, whatever else an agent may do alone.
    assert_eq!(shared.exit, 9, "{}", shared.err);
    assert!(shared.out.contains("which others have or had"));

    // It looks first, and what is not named stays.
    let change = "saml change notes --address https://notes.example.com/new --signed answer";
    let would = owner.types(&format!("{change} --look")).good();
    assert!(would.starts_with("Nothing was changed."), "{would}");
    assert!(would.contains("https://notes.example.com/new"), "{would}");
    let is = owner.types("app show notes --json").json();
    assert_eq!(is["saml"]["signed"], "both");
    owner.types(change).good();
    let is = owner.types("app show notes --json").json();
    assert_eq!(is["saml"]["signed"], "answer");
    assert_eq!(is["saml"]["attributes"][0]["name"], "mail");
    assert_eq!(is["saml"]["addresses"][0]["number"], Value::Null);
    owner
        .types_words(&["saml", "change", "notes", "--attribute", ""])
        .good();
    let is = owner.types("app show notes --json").json();
    assert_eq!(is["saml"]["attributes"], json!([]));
    let anyway = "saml change notes --answers-anyway";
    let on = owner.types(&format!("{anyway} true")).good();
    assert!(on.contains("people get in without that"), "{on}");
    assert!(on.contains("change \"--answers-anyway\" to false"), "{on}");
    assert!(
        !owner
            .types(&format!("{anyway} false"))
            .good()
            .contains("get in without")
    );
    owner.types("saml change notes").bad(2, "nothing_to_change");
    for (wrong, flag) in [
        (
            "--address 70000=https://notes.example.com/a",
            "--address number 1",
        ),
        ("--signed nothing", "--signed"),
        ("--name-from groups", "--name-from"),
        ("--checks-requests true", "--certificate"),
        ("--attribute mail=phone", "--attribute number 1"),
    ] {
        let said = owner.types(&format!("saml change notes {wrong}"));
        assert!(said.bad(7, "request_wrong").contains(flag), "{wrong}");
    }
    owner
        .types("app add plain --redirect https://plain.example.com/back")
        .good();
    let said = owner
        .types("saml change plain --signed both")
        .bad(6, "app_not_saml");
    assert!(said.contains("hallkeep saml add"), "{said}");

    // The ids by which the app knows people already.
    let robin = "robin@example.com";
    assert!(
        owner
            .types("saml people notes")
            .good()
            .contains("Nobody has an id")
    );
    let give = format!("saml give-id notes --person {robin} --id-there robin-7");
    assert!(owner.types(&give).good().contains("is robin-7 at the app"));
    assert!(owner.types("saml people notes").good().contains("robin-7"));
    let nobody = "saml give-id notes --person sam@example.com --id-there sam-1";
    owner.types(nobody).bad(5, "person_not_found");

    // Whoever has left keeps their id until it is taken from them, and the list says that they left.
    let invite = owner
        .types("person invite kim@example.com --hand-me-the-link")
        .good();
    let link = support::link_in(&invite).unwrap();
    let mut passkey = support::Passkey::new();
    let name = json!({ "name": "Kim Aziz" });
    let joined = server.browser().make(&link, name, &mut passkey).await;
    assert_eq!(joined.onward(), "/");
    let given = owner
        .types("saml give-id notes --person kim@example.com --id-there kim-1")
        .good();
    assert!(given.starts_with("\"Kim Aziz\" is kim-1"), "{given}");
    assert!(!owner.types("saml people notes").good().contains("has left"));
    owner.types("person end kim@example.com --yes").good();
    let people = owner.types("saml people notes").good();
    let line = |name: &str| people.lines().find(|line| line.starts_with(name)).unwrap();
    assert!(
        line("Kim Aziz").starts_with("Kim Aziz (has left)"),
        "{people}"
    );
    assert!(!line("Robin Vega").contains("has left"), "{people}");
    let listed = owner.types("saml people notes --json").json();
    assert!(!listed.to_string().contains("left"), "{listed}");
    owner
        .types("saml take-id notes --person kim@example.com")
        .good();
    owner
        .types(&format!("saml take-id notes --person {robin}"))
        .good();
    assert!(
        owner
            .types("saml people notes")
            .good()
            .contains("Nobody has an id")
    );
}

/// Where nobody is asked, the command itself says what goes for good with an app, and removes it only when that was
/// said too.
#[tokio::test]
async fn an_app_goes_for_good_only_when_whoever_types_says_so() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let add = |name: &str| {
        let back = format!("https://{name}.example.com/back");
        owner
            .types(&format!("app add {name} --redirect {back}"))
            .good();
    };
    let known = async |name: &str| {
        let sql = format!(
            "SET session_replication_role = replica;
            INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
            SELECT organization_id, id, gen_random_uuid(), 'before' FROM apps WHERE name = '{name}'"
        );
        server.database.run(sql).await;
    };
    // With nothing to lose it goes as ever, whatever is said.
    for (name, line) in [
        ("empty", "app remove empty"),
        ("other", "app remove other --for-good"),
    ] {
        add(name);
        let said = owner.types(line).good();
        assert!(said.contains("was removed"));
        assert!(!said.contains("Gone for good"), "{said}");
    }
    add("wiki");
    known("wiki").await;
    let said = owner.types("app remove wiki").bad(10, "goes_for_good");
    assert!(said.contains(
        "Nothing was removed. 1 person is known there by an id of their own, which nobody can make again. Added again, the app may take them for somebody new."
    ));
    assert!(said.contains("say so with --for-good."), "{said}");
    let said = owner.types("app remove wiki --json");
    let object: Value = serde_json::from_str(&said.err).unwrap();
    assert_eq!((said.exit, &object["code"]), (10, &json!("goes_for_good")));
    owner.types("app show wiki").good();
    let done = owner.types("app remove wiki --for-good").good();
    assert!(done.contains("was removed"));
    let went = "Gone for good: the ids of their own by which it knew 1 person. Added again, it may take them for somebody new.";
    assert!(done.contains(went), "{done}");

    // Where agents ask, a person reads it on the page, and nothing has to be said here.
    add("notes");
    known("notes").await;
    let asks = "UPDATE organizations SET agents_need_approval = true";
    server.database.run(asks).await;
    for line in ["app remove notes", "app remove notes --for-good"] {
        let heard = owner.types(line);
        assert_eq!(heard.exit, 9, "{heard:?}");
        assert!(heard.out.contains("which nobody can make again"));
    }
}

/// What someone hears who gets it wrong. The exit code says what kind of thing it was.
#[tokio::test]
async fn whoever_gets_it_wrong_is_told_what_to_do() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let nowhere = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";

    // Wrong names and ids.
    let app = "app add wiki --redirect https://wiki.example.com/callback";
    owner.types(app).good();
    owner.types("group add staff").good();
    for line in ["app show wkii", "app remove wkii", "app new-secret wkii"] {
        let said = owner.types(line).bad(5, "app_not_found");
        assert!(said.contains("\"hallkeep app list\""));
    }
    owner
        .types(&format!("app show {nowhere}"))
        .bad(5, "app_not_found");
    owner.types("group show stff").bad(5, "group_not_found");
    owner
        .types("access grant --app wiki --group stff")
        .bad(5, "group_not_found");
    owner
        .types("access grant --app wkii --group staff")
        .bad(5, "app_not_found");
    owner
        .types("access grant --app wiki --person sam@example.com")
        .bad(5, "person_not_found");
    owner
        .types(&format!("access remove {nowhere}"))
        .bad(5, "access_not_found");
    owner
        .types("access remove --app wiki --group staff")
        .bad(5, "access_not_found");
    let said = owner
        .types("access remove --app wiki")
        .bad(2, "holder_not_given");
    assert!(said.contains("--group") && said.contains("--person"));
    let said = owner.types("person show robin").bad(7, "value_wrong");
    assert!(said.contains("email address"));
    owner
        .types(&format!("key end {nowhere}"))
        .bad(5, "key_not_found");
    owner
        .types("group remove-member staff --person robin@example.com")
        .bad(5, "not_in_group");
    for odd in ["..", "a/b", "Wiki App", "", "wiki?x=1", "%2e%2e"] {
        owner
            .types_words(&["app", "remove", odd])
            .bad(7, "value_wrong");
    }
    owner.types("audit --kind app_aded").bad(7, "request_wrong");
    owner.types("audit --about wiki").bad(7, "request_wrong");
    owner
        .types("audit --from yesterday")
        .bad(7, "request_wrong");

    // Values that cannot be taken, all at once.
    let words = [
        "app",
        "add",
        "My Wiki",
        "--redirect",
        "http://wiki.example.com",
        "--public",
        "--no-pkce",
    ];
    let said = owner.types_words(&words).bad(7, "request_wrong");
    for part in ["The name", "my-wiki", "--redirect number 1", "PKCE"] {
        assert!(said.contains(part), "{part}: {said}");
    }
    owner
        .types("key create ops --role boss")
        .bad(7, "request_wrong");
    owner
        .types("key create ops --role admin --days 400")
        .bad(7, "request_wrong");
    owner.types("key create ops").bad(7, "agent_needs_role");

    // What does not go with what is there.
    owner.types(app).bad(6, "name_taken");
    owner
        .types("app change wiki --title Wiki --if-version 7")
        .bad(6, "version_old");
    owner
        .types("app new-secret wiki --if-version 7")
        .bad(6, "version_old");
    let is = &owner.types("app show wiki --json").json()["version"];
    let said = owner.types("app remove wiki --if-version 7");
    let fix = format!("--if-version {is}.");
    assert!(said.bad(6, "version_old").contains(&fix));
    owner.types("access grant --app wiki --group staff").good();
    owner
        .types("access grant --app wiki --group staff")
        .bad(6, "already_has_access");

    // Sent twice with the same key, it is done once.
    let once = "group add sales --idempotency-key first";
    owner.types(once).good();
    owner.types(once).good();
    owner
        .types("group add other --idempotency-key first")
        .bad(6, "idempotency_key_reused");

    // Too little a role, and then a key that has ended.
    let said = owner.types("key create reader --role auditor").good();
    let reader = Someone::with(&server.base, &key_in(&said));
    reader.types("app list").good();
    for line in [
        app,
        "app remove wiki",
        "group add more",
        "key create mine --role admin",
    ] {
        let said = reader.types(line).bad(4, "not_permitted");
        assert!(said.contains("auditor") && said.contains("hallkeep whoami"));
    }
    let said = owner.types("key create helper --role admin").good();
    let helper = Someone::with(&server.base, &key_in(&said));
    helper
        .types("key create boss --role owner")
        .bad(4, "role_above_own");
    let keys = owner.types("key list --json").json();
    let keys = keys["items"].as_array().unwrap().iter();
    let of_reader = |key: &&Value| key["agent"]["name"] == "reader";
    let id = { keys }.find(of_reader).unwrap()["id"].as_str().unwrap();
    owner.types(&format!("key end {id}")).good();
    let said = reader.types("app list").bad(3, "key_ended");
    assert!(said.contains("Ask an admin"));

    // The key where its id belongs is refused without being sent or shown.
    let secret = &owner.set[1].1;
    let heard = owner.types(&format!("key end {secret}"));
    assert!(
        !heard
            .bad(7, "value_wrong")
            .contains(secret.trim_start_matches("hk_key_"))
    );
}

#[tokio::test]
async fn whoever_has_no_good_key_or_server_is_told_which() {
    let server = Server::start().await;
    server.set_up().await;
    let key = owner_key(&server).await;
    let nobody = Someone::new();
    let said = nobody.types("app list").bad(2, "server_not_given");
    assert!(said.contains("HALLKEEP_SERVER") && said.contains("HALLKEEP_KEY"));
    let line = format!("app list --server {}", server.base);
    nobody.types(&line).bad(2, "key_not_given");
    nobody
        .types(&format!(
            "app list --server {}/api --key {key}",
            server.base
        ))
        .bad(2, "server_wrong");
    nobody
        .types(&format!(
            "app list --server http://login.example.com --key {key}"
        ))
        .bad(2, "server_not_https");

    let unknown = RandomToken::new(TokenKind::Key).unwrap();
    for (key, code) in [
        (unknown.expose(), "key_unknown"),
        ("hunter2", "key_malformed"),
        (&key[..20], "key_malformed"),
        ("hünter2", "key_malformed"),
    ] {
        let someone = Someone::with(&server.base, key);
        let said = someone.types("whoami").bad(3, code);
        assert!(!said.contains(key), "{said}");
    }

    // Nothing listens there any more.
    let gone = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", gone.local_addr().unwrap());
    drop(gone);
    let someone = Someone::with(&address, &key);
    someone.types("app list").bad(8, "server_unreachable");
}

/// A server that gives the same answer to everyone, and tells what it was asked.
fn answers(answer: String) -> (String, mpsc::Receiver<String>) {
    answers_with(move |_| answer.clone())
}

fn answers_with(
    answer: impl Fn(&str) -> String + Send + 'static,
) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (asked, heard) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let read = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let _ = stream.write_all(answer(&request).as_bytes());
            if asked.send(request).is_err() {
                break;
            }
        }
    });
    (address, heard)
}

fn answer(status: &str, header: &str, body: &str) -> String {
    let length = body.len();
    format!(
        "HTTP/1.1 {status}\r\n{header}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}"
    )
}

/// What answers can be anything, so neither its length nor its number of parts is believed.
#[test]
fn no_server_keeps_the_command_reading() {
    let json = "content-type: application/json";
    let long = "x".repeat(40 * 1024 * 1024);
    let long = format!("{{\"organizations\": [{{\"id\": \"{long}\"}}]}}");
    let circle = "{\"organizations\": [{\"id\": \"a\"}], \"items\": [{}], \"next\": \"b\"}";
    for body in [&long, circle] {
        let (address, _heard) = answers(answer("200 OK", json, body));
        let someone = Someone::with(&address, "hk_key_hunter2");
        someone.types("app list").bad(1, "not_hallkeep");
    }
}

/// The program itself, with one thread that answers. If that one read the file, nobody else would be
/// answered from the last byte of it to its answer. So this counts who is, and compares no times.
#[tokio::test]
async fn others_are_answered_while_a_file_is_read() {
    let mut server = Server::start().await;
    server.set_up().await;
    let key = owner_key(&server).await;
    server.stop();
    server.threads = Some(1);
    server.start_again();

    let me = reqwest::Client::new().get(format!("{}/api/v1/me", server.base));
    let me = me.bearer_auth(&key).send().await.unwrap();
    let me: Value = me.json().await.unwrap();
    let id = me["organizations"][0]["id"].as_str().unwrap();
    let apps =
        (0..12_000).map(|app| format!("[apps.a{app}.front_check]\nhost = \"a{app}.a.example\"\n"));
    let text = format!("{}[elsewhere]\n", apps.collect::<String>());
    let body = serde_json::json!({ "file": "a.toml", "text": text }).to_string();
    let (most, last) = body.split_at(body.len() - 1);
    let address = server.base.trim_start_matches("http://");
    let head = format!(
        "POST /api/v1/organizations/{id}/plans HTTP/1.1\r\nhost: {address}\r\nauthorization: Bearer {key}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let mut plans = TcpStream::connect(address).await.unwrap();
    plans.write_all(head.as_bytes()).await.unwrap();
    plans.write_all(most.as_bytes()).await.unwrap();
    let mut browser = server.browser();
    // By then it knows who asks, which it finds out as it does for these.
    for _ in 0..20 {
        assert_eq!(browser.get("/sign-in").await.status, 200);
    }
    // And has all but the last of it: between two answers it reads on, and more than this each time.
    for _ in 0..most.len() / 4096 {
        assert_eq!(browser.get("/healthz").await.status, 200);
    }
    plans.write_all(last.as_bytes()).await.unwrap();
    let answer = tokio::spawn(async move {
        let mut answer = String::new();
        plans.read_to_string(&mut answer).await.unwrap();
        answer
    });
    // The same thread answers this, and asks nobody else: a slow database would be counted too.
    let mut answered = 0;
    let begun = std::time::Instant::now();
    while !answer.is_finished() {
        assert!(begun.elapsed().as_secs() < 300, "the file has no answer");
        assert_eq!(browser.get("/healthz").await.status, 200);
        answered += 1;
    }
    let answer = answer.await.unwrap();
    println!("{answered} were answered before the file");
    assert!(answer.contains("\"code\":\"file_wrong\""), "{answer}");
    // One is on its way already when the file is whole, and one when its answer is.
    assert!(answered > 10, "only {answered} were answered meanwhile");
}

/// Refusal: more files of one caller at once than wait in their line. What they send is large, and JSON
/// takes many times that, so whoever is not in the line is told before any of it is read.
#[tokio::test]
async fn files_are_taken_from_a_few_at_a_time() {
    let server = Server::start().await;
    server.set_up().await;
    let key = owner_key(&server).await;
    let me = reqwest::Client::new().get(format!("{}/api/v1/me", server.base));
    let me = me.bearer_auth(&key).send().await.unwrap();
    let me: Value = me.json().await.unwrap();
    let id = me["organizations"][0]["id"].as_str().unwrap();
    let address = server.base.trim_start_matches("http://");
    // None of them sends what it said it would.
    let begun = format!(
        "POST /api/v1/organizations/{id}/plans HTTP/1.1\r\nhost: {address}\r\nauthorization: Bearer {key}\r\ncontent-type: application/json\r\ncontent-length: 3000000\r\n\r\n{{"
    );
    let mut answers = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let mut one = TcpStream::connect(address).await.unwrap();
        one.write_all(begun.as_bytes()).await.unwrap();
        answers.spawn(async move {
            let mut answer = [0; 4096];
            let long = one.read(&mut answer).await.unwrap();
            String::from_utf8_lossy(&answer[..long]).into_owned()
        });
    }
    // The other five wait to be read on, and are told only after a while that they took too long.
    let answer = answers.join_next().await.unwrap().unwrap();
    assert!(answer.starts_with("HTTP/1.1 503"), "{answer}");
    assert!(answer.contains("plans_busy"), "{answer}");

    // A key that was stolen can do this, and the same agent's new one is not held up by it.
    let ask = |path: &str, key: &str, body: Value| {
        let url = format!("{}/api/v1/organizations/{id}/{path}", server.base);
        let ask = reqwest::Client::new().post(url).bearer_auth(key);
        ask.json(&body).send()
    };
    let new = serde_json::json!({ "agent": "owner" });
    let new: Value = ask("keys", &key, new).await.unwrap().json().await.unwrap();
    let new = new["secret"].as_str().unwrap_or_else(|| panic!("{new}"));
    let file = serde_json::json!({ "file": "a.toml", "text": "" });
    let made = ask("plans", new, file).await.unwrap();
    assert_eq!(made.status(), 200, "{}", made.text().await.unwrap());
}

/// The same for what a plan does, when it is made and when it is applied. One more person in a group
/// that has every app: that is one step, and all who can open each app are looked at for it.
#[tokio::test]
async fn others_are_answered_while_a_plan_is_worked_out() {
    let mut server = Server::start().await;
    server.set_up().await;
    let key = owner_key(&server).await;
    let people = "WITH new AS (INSERT INTO people (id, name)
            SELECT gen_random_uuid(), 'Person ' || n FROM generate_series(1, 1500) n RETURNING id, name)
        INSERT INTO memberships (id, organization_id, person_id, name, address)
        SELECT gen_random_uuid(), (SELECT id FROM organizations), id, name,
            replace(name, 'Person ', 'p') || '@example.com' FROM new;
        INSERT INTO groups (id, organization_id, name, title)
        SELECT gen_random_uuid(), (SELECT id FROM organizations), 'g' || n, 'Group'
            FROM generate_series(0, 19) n;
        INSERT INTO group_members (organization_id, group_id, membership_id)
        SELECT g.organization_id, g.id, m.id FROM groups g, memberships m
            WHERE m.address <> 'p1500@example.com'";
    server.database.run(people).await;
    let list = |all: Vec<String>| format!("[{}]", all.join(", "));
    let access = list((0..20).map(|n| format!("\"g{n}\"")).collect());
    // The optimized program does the same in a tenth of the time, or less.
    let count = if cfg!(debug_assertions) { 30 } else { 300 };
    let apps = (0..count).map(|n| {
        format!(
            "[apps.a{n}]\nredirect_addresses = [\"https://a.example.com/\"]\naccess = {access}\n"
        )
    });
    let text = apps.collect::<String>();

    // The server waits for connections that are kept when it stops.
    let client = reqwest::Client::builder().pool_max_idle_per_host(0);
    let client = client.build().unwrap();
    let me = client.get(format!("{}/api/v1/me", server.base));
    let me = me.bearer_auth(&key).send().await.unwrap();
    let me: Value = me.json().await.unwrap();
    let id = me["organizations"][0]["id"].as_str().unwrap().to_owned();
    let ask = |base: &str, path: &str, body: Value| {
        let ask = client.post(format!("{base}/api/v1/organizations/{id}/plans{path}"));
        ask.bearer_auth(&key).json(&body).send()
    };
    let file = |text: &str| serde_json::json!({ "file": "a.toml", "text": text });
    let apply = |plan: &Value| format!("/{}/apply", plan["id"].as_str().unwrap());
    let plan: Value = ask(&server.base, "", file(&text))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let done = ask(&server.base, &apply(&plan), serde_json::json!({}))
        .await
        .unwrap();
    assert_eq!(done.status(), 200, "{}", done.text().await.unwrap());
    server.stop();
    server.threads = Some(1);
    server.start_again();
    let mut browser = server.browser();
    // Everything about these two is the same, but for how much there is to work out.
    let title = "[groups.g0]\ntitle = \"First\"\n";
    let one_more = "[groups.g0]\nmembers = [\"p1500@example.com\"]\n";
    let mut answered = Vec::new();
    for text in [title, one_more] {
        let mut plan = Value::Null;
        for what in ["made", "applied"] {
            let (path, body) = match what {
                "made" => (String::new(), file(text)),
                _ => (apply(&plan), serde_json::json!({})),
            };
            let answer = tokio::spawn(ask(&server.base, &path, body));
            let (mut count, begun) = (0, std::time::Instant::now());
            while !answer.is_finished() {
                assert!(begun.elapsed().as_secs() < 300, "no plan is {what}");
                assert_eq!(browser.get("/sign-in").await.status, 200);
                count += 1;
            }
            let answer = answer.await.unwrap().unwrap();
            assert_eq!(answer.status(), 200);
            plan = answer.json().await.unwrap();
            println!("{count} were answered before the plan was {what}");
            answered.push(count);
        }
        let effects = plan["effects"].as_array().unwrap().len();
        assert_eq!(effects, if text == title { 0 } else { count });
    }
    let [little_made, little_applied, much_made, much_applied] = answered[..] else {
        panic!("{answered:?}");
    };
    assert!(much_made > 2 * little_made, "made: {answered:?}");
    assert!(much_applied > 2 * little_applied, "applied: {answered:?}");
}

/// Nothing is advised that the command does not take.
#[test]
fn a_change_whose_answer_is_lost_says_how_to_go_on() {
    let (address, _heard) = answers_with(|request| {
        let me = "{\"organizations\": [{\"id\": \"a\"}]}";
        if request.starts_with("POST") {
            return String::new();
        }
        answer("200 OK", "content-type: application/json", me)
    });
    let someone = Someone::with(&address, "hk_key_hunter2");
    let lost = |line: &str| someone.types(line).bad(1, "answer_lost");
    assert!(!lost("app new-secret wiki").contains("--idempotency-key"));
    assert!(lost("group add staff").contains("--idempotency-key from the start"));
    let said = lost("group add staff --idempotency-key first");
    assert!(said.contains("with the same --idempotency-key"));
}

/// A program that reads only the one object has to learn that something was done.
#[test]
fn a_command_that_fails_after_a_change_says_what_was_done() {
    let (address, _heard) = answers_with(|request| {
        let json = "content-type: application/json\r\nhallkeep-warning: A file sets this.";
        let whole = answer("200 OK", json, "{\"organizations\": [{\"id\": \"a\"}]}");
        if request.starts_with("GET") {
            return whole;
        }
        // It breaks off in the middle.
        whole.split_at(whole.len() - 9).0.to_owned()
    });
    let someone = Someone::with(&address, "hk_key_hunter2");
    let heard = someone.types("group remove staff --json");
    assert_eq!((heard.exit, heard.out.as_str()), (1, ""));
    let said: Value = serde_json::from_str(&heard.err).unwrap();
    let done = serde_json::json!([
        { "method": "DELETE", "path": "/api/v1/organizations/a/groups/staff" }
    ]);
    assert_eq!(
        (&said["code"], &said["done"]),
        (&"answer_lost".into(), &done)
    );
    assert_eq!(said["warning"], "A file sets this.");
    let detail = said["detail"].as_str().unwrap();
    assert!(detail.starts_with("This was done"), "{detail}");
    let said = someone.types("group remove staff").bad(1, "answer_lost");
    assert!(said.contains("This was done"), "{said}");

    // Nothing was done by a question, nor by a change that was refused.
    for (method, line) in [
        ("GET", "app list --json"),
        ("DELETE", "group remove staff --json"),
    ] {
        let (address, _heard) = answers_with(move |request| {
            let json = "content-type: application/json";
            if request.starts_with(method) && !request.contains("/me ") {
                let no = "{\"code\": \"name_taken\", \"detail\": \"No.\", \"fix\": \"\"}";
                return answer("409 Conflict", json, no);
            }
            answer("200 OK", json, "{\"organizations\": [{\"id\": \"a\"}]}")
        });
        let someone = Someone::with(&address, "hk_key_hunter2");
        let heard = someone.types(line);
        let said: Value = serde_json::from_str(&heard.err).unwrap();
        assert_eq!((heard.exit, said.get("done")), (6, None), "{said}");
    }
}

#[test]
fn what_is_no_hallkeep_is_told_apart_and_gets_no_key_from_another() {
    let html = "content-type: text/html";
    let json = "content-type: application/json";
    for (status, kind, body) in [
        ("200 OK", html, "<h1>Welcome</h1>"),
        ("404 Not Found", html, "<h1>Nothing here</h1>"),
        ("502 Bad Gateway", html, "<h1>Bad gateway</h1>"),
        ("200 OK", json, "[]"),
        ("200 OK", json, "{\"ok\": true}"),
        ("404 Not Found", json, "{\"error\": \"no\"}"),
    ] {
        let (address, _) = answers(answer(status, kind, body));
        let someone = Someone::with(&address, "hk_key_hunter2");
        let said = someone.types("app list").bad(1, "not_hallkeep");
        assert!(!said.contains("hunter2"));
    }

    let (elsewhere, heard) = answers(answer("200 OK", json, "{}"));
    let to = format!("location: {elsewhere}/api/v1/me");
    let (address, _) = answers(answer("302 Found", &to, ""));
    let someone = Someone::with(&address, "hk_key_hunter2");
    let heard_there = someone.types_words(&["app", "list", "--json"]);
    assert_eq!(heard_there.exit, 1);
    let said: Value = serde_json::from_str(&heard_there.err).unwrap();
    assert_eq!(said["code"], "server_sends_on");
    assert!(heard.try_recv().is_err(), "the key went on");
}

#[tokio::test]
async fn a_saved_profile_is_for_its_owner_and_its_server() {
    let server = Server::start().await;
    server.set_up().await;
    let key = owner_key(&server).await;
    let mut robin = Someone::with(&server.base, "hunter2");
    // One that does not work is not saved.
    robin.types("profile save").bad(3, "key_malformed");
    robin.set[1].1.clone_from(&key);
    let said = robin.types("profile save").good();
    assert!(!said.contains(&key), "{said}");
    robin.types("profile save other").good();
    robin.set.clear();

    let file = robin.home.path().join(".config/hallkeep/profiles.json");
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    robin.types("app list").good();
    robin.types("app list --profile other").good();
    let said = robin.types("profile list").good();
    assert!(said.contains("default") && !said.contains(&key), "{said}");
    let said = robin
        .types("app list --profile third")
        .bad(2, "profile_unknown");
    assert!(said.contains("default, other"));

    // The saved key does not go to a server that is named beside it.
    let (address, heard) = answers(answer("200 OK", "content-type: application/json", "{}"));
    robin
        .types(&format!("app list --server {address}"))
        .bad(2, "key_not_given");
    assert!(heard.try_recv().is_err());

    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o644)).unwrap();
    robin.types("app list").bad(2, "profiles_unreadable");
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o600)).unwrap();
    robin.types("profile remove other").good();
    robin
        .types("profile remove other")
        .bad(5, "profile_unknown");
}

/// A program reads the answers and the errors, and never has to look at words.
#[tokio::test]
async fn a_program_gets_json_and_nothing_else() {
    let server = Server::start().await;
    server.set_up().await;
    let made = command(&server.database, &["key", "create", "--owner", "--json"]);
    let made = { made }.output().unwrap();
    let made: Value = serde_json::from_slice(&made.stdout).unwrap();
    assert_eq!(made["role"], "owner");
    assert_eq!(made["agent"]["name"], "owner");
    let program = Someone::with(&server.base, made["secret"].as_str().unwrap());

    let app = "app add wiki --redirect https://wiki.example.com/callback --json";
    let app = program.types(app).json();
    let secret = app["settings"]["client_secret"].as_str().unwrap();
    assert!(secret.starts_with("hk_app_"));
    assert_eq!(app["settings"]["issuer"], ISSUER);
    assert_eq!(app["notes"][0]["code"], "nobody_has_access");
    let list = program.types("app list --json").json();
    assert_eq!(list["items"][0]["name"], "wiki");
    assert_eq!(list["next"], Value::Null);
    let log = program.types("audit --limit 2 --json").json();
    assert_eq!(log["items"].as_array().unwrap().len(), 2);
    assert!(log["next"].is_string());

    let failed = |line: &str, exit: i32| {
        let heard = program.types(line);
        assert_eq!((heard.exit, heard.out.as_str()), (exit, ""));
        let said: Value = serde_json::from_str(&heard.err).unwrap();
        for part in ["code", "detail", "fix"] {
            assert!(said[part].is_string(), "{part}: {said}");
        }
        said["code"].as_str().unwrap().to_owned()
    };
    assert_eq!(failed("app show wkii --json", 5), "app_not_found");
    assert_eq!(failed("app shwo wiki --json", 2), "usage_wrong");
    assert_eq!(failed("app add --json", 2), "usage_wrong");
    assert_eq!(
        failed("app list --server nowhere --json", 2),
        "server_wrong"
    );
    // At the machine itself too. Here there is no database.
    assert_eq!(failed("key create --owner --json", 1), "setting_missing");
}

/// More than one answer holds, and more than one key may ask for at once.
#[tokio::test]
async fn a_long_list_comes_whole() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    server
        .database
        .run(
            "INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), o.id, 'group-' || n, 'Group ' || n
            FROM organizations o, generate_series(1, 450) n",
        )
        .await;
    let list = owner.types("group list --json").json();
    let names: std::collections::BTreeSet<_> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 450);
}

#[tokio::test]
async fn the_first_key_is_made_at_the_machine_and_says_what_is_wrong() {
    let server = Server::start().await;
    let run = |words: &[&str]| support::run(&server.database, words);
    let (good, said) = run(&["key", "create", "--owner"]);
    assert!(!good && said.contains("[not_set_up]"), "{said}");
    server.set_up().await;
    for (words, code) in [
        (
            ["key", "create", "--owner", "--organization", "other"],
            "[organization_unclear]",
        ),
        (
            ["key", "create", "--owner", "--days", "400"],
            "[value_wrong]",
        ),
        (
            ["key", "create", "--owner", "Big Boss", "--days=1"],
            "[value_wrong]",
        ),
    ] {
        let (good, said) = run(&words);
        assert!(!good && said.contains(code), "{said}");
    }
    let someone = Someone::new();
    for days in ["0", "9999"] {
        let line = format!("key create --owner --days {days}");
        let said = someone.types(&line).bad(2, "value_wrong");
        assert!(said.contains("Give --days a number from 1 to 365"));
    }
    for flag in [
        "--server https://login.example.com",
        "--key a",
        "--profile a",
    ] {
        let line = format!("key create --owner {flag}");
        let said = someone.types(&line).bad(2, "owner_and_server_given");
        assert!(said.contains("machine that Hallkeep runs on"));
    }
    let made = "SELECT count(*) FROM keys";
    assert_eq!(server.database.value(made).await, "0");
    let (good, said) = run(&["key", "create", "boss", "--owner"]);
    assert!(good, "{said}");
    let boss = Someone::with(&server.base, &key_in(&said));
    let said = boss.types("audit --kind key_made").good();
    assert!(said.contains("Whoever runs Hallkeep made a key for the agent boss."));
    let waits = boss.types("key create helper --role admin");
    assert_eq!((waits.exit, waits.err.as_str()), (9, ""), "{}", waits.out);
    let said = boss.types("key create reader --role auditor").good();
    assert!(said.contains("reader"), "{said}");
    let said = boss.types("key list").good();
    assert!(said.contains("at the machine") && said.contains("agent boss"));
    let said = boss
        .types("key create later --role admin --days 91")
        .bad(4, "outlives_own_key");
    assert!(said.contains("--days") && said.contains("at most 89"));
    let (good, said) = run(&["key", "create", "reader", "--owner"]);
    assert!(!good && said.contains("[agent_has_another_role]"), "{said}");
}

/// What ticket 14 adds, from the settings of the organization to the whole log in a file.
#[tokio::test]
async fn an_organization_is_looked_after_with_the_command_alone() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let good = |line: &str| owner.types(line).good();
    let has = |said: &str, parts: &[&str]| {
        for part in parts {
            assert!(said.contains(part), "{part}: {said}");
        }
    };

    has(
        &good("organization show"),
        &["Northwind Dental", "365 days", "Id"],
    );
    let said = good("organization change --audit-kept-days 400 --if-version 1");
    has(&said, &["400 days", "2"]);
    owner
        .types("organization change --title North --if-version 1")
        .bad(6, "version_old");
    let said = owner
        .types("organization change")
        .bad(2, "nothing_to_change");
    has(&said, &["--title"]);
    let said = owner
        .types("organization change --audit-kept-days 7")
        .bad(7, "request_wrong");
    has(&said, &["--audit-kept-days", "from 30 to 3660"]);

    // The rules, and those that would leave nobody to mend them.
    has(&good("rules show"), &["passkey", "minutes", "hours"]);
    let said = owner
        .types("rules change --idle-minutes 0")
        .bad(7, "rules_nobody_meets");
    has(&said, &["--idle-minutes"]);
    owner
        .types("rules change --method password")
        .bad(6, "rules_shut_out_owners");
    // Everybody through the outside login is for an owner to do, signed in (ticket 44).
    owner
        .types("rules change --method outside_login")
        .bad(4, "only_outside_by_owner");
    let said = owner
        .types("rules change --method passkey --method telepathy")
        .bad(7, "request_wrong");
    has(&said, &["--method number 2", "email_code"]);
    let said = good("rules change --method passkey --longest-hours 12");
    has(&said, &["12 hours", "passkey"]);

    // An app with roles of its own, and access with one of them.
    let app = "app add wiki --title Wiki --redirect https://wiki.example.com/callback";
    good(app);
    has(&good("app-role list wiki"), &["hallkeep app-role add wiki"]);
    has(
        &good("app-role add wiki editor --title Editor"),
        &["access grant --app wiki --role editor"],
    );
    owner.types("app-role add wiki editor").bad(6, "name_taken");
    good("app-role add wiki viewer");
    has(
        &good("app-role change wiki viewer --title Reader"),
        &["Reader"],
    );
    good("group add staff --title Staff --external-id s-1");
    let is = &owner.types("group show staff --json").json()["version"];
    let change = format!("group change staff --title Everyone --if-version {is}");
    has(&good(&change), &["Everyone", "s-1"]);
    let said = good("group change staff --external-id=");
    assert!(!said.contains("s-1"), "{said}");
    good("group add-member staff --person robin@example.com");
    let said = owner
        .types("access grant --app wiki --group staff --role boss")
        .bad(5, "role_not_found");
    has(&said, &["hallkeep app-role list wiki"]);
    has(&good("access who wiki"), &["Robin Vega", "no"]);
    let said = good("access grant --app wiki --group staff --role editor");
    has(&said, &["with the role editor"]);
    has(&good("access list --app wiki"), &["editor"]);
    has(
        &good("access who wiki --opens true"),
        &["Robin Vega", "yes", "editor", "group staff"],
    );
    has(
        &good("access what robin@example.com"),
        &["Wiki", "yes", "group staff"],
    );
    has(
        &good("access what robin@example.com --opens false"),
        &["Nothing fits."],
    );

    // The page with a person's apps leads there once there is somewhere to lead to.
    let page = browser.get("/apps").await.body;
    assert!(page.contains("<strong>Wiki</strong>"), "{page}");
    good("app change wiki --launch https://wiki.example.com/?a=1&b=2");
    let page = browser.get("/apps").await.body;
    let link = "<a href=\"https://wiki.example.com/?a=1&#38;b=2\">Wiki</a>";
    assert!(page.contains(link), "{page}");
    for address in ["javascript:alert(1)", "http://wiki.example.com", "wiki"] {
        let line = format!("app change wiki --launch {address}");
        let said = owner.types(&line).bad(7, "request_wrong");
        has(&said, &["--launch"]);
    }

    has(&good("app-role remove wiki editor"), &["1 given"]);
    has(&good("access who wiki --opens true"), &["Nothing fits."]);

    // Roles inside Hallkeep, up to one's own.
    has(
        &good("person give-role robin@example.com auditor"),
        &["auditor, owner"],
    );
    owner
        .types("person give-role robin@example.com auditor")
        .bad(6, "already_has_role");
    good("person take-role robin@example.com auditor");
    // Not even for one who is an owner already: whom an address names is an admin's to change.
    for role in ["owner", "Owner"] {
        let said = owner
            .types(&format!("person give-role robin@example.com {role}"))
            .bad(7, "owner_by_address");
        has(&said, &["hallkeep person show robin@example.com", "the id"]);
    }
    let id = owner.types("person show robin@example.com --json").json();
    let id = id["id"].as_str().unwrap().to_owned();
    owner
        .types(&format!("person give-role {id} owner"))
        .bad(6, "already_has_role");
    assert!(!good("person show robin@example.com").contains("Last changed"));
    owner
        .types("person take-role robin@example.com owner")
        .bad(6, "last_owner");
    let said = owner
        .types("person take-role robin@example.com helper")
        .bad(5, "role_not_held");
    has(&said, &["hallkeep person show"]);
    let made = good("key create helper --role admin");
    let admin = Someone::with(&server.base, &key_in(&made));
    admin
        .types("person take-role robin@example.com owner")
        .bad(4, "role_above_own");

    // The whole log, in a file that only whoever asked for it can read.
    let file = owner.home.path().join("log.jsonl");
    let line = format!("audit --export {}", file.display());
    has(&good(&line), &["entries to", "readable only by you"]);
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let written = std::fs::read_to_string(&file).unwrap();
    let entries: Vec<Value> = written
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let all = "SELECT count(*) FROM audit_log WHERE organization_id IS NOT NULL";
    assert_eq!(entries.len().to_string(), server.database.value(all).await);
    has(&written, &["changed launch_address of the app Wiki"]);
    owner.types(&line).bad(7, "file_not_made");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    let said = good("audit --kind sign_in_rules_changed");
    has(&said, &["changed methods"]);
    good("audit --reference 7KQ1-M0XD");
}

/// Two organizations on one server, each with an agent of its own.
#[tokio::test]
async fn an_app_is_opened_to_another_organization_with_the_command_alone() {
    let server = Server::start().await;
    server.set_up().await;
    let ours = Someone::with(&server.base, &owner_key(&server).await);
    // Making a second one has no command yet (ticket 17).
    let secret = RandomToken::new(TokenKind::Key).unwrap();
    let hash = secret.hash();
    let hash: String = hash
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let other = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
    for sql in [
        format!(
            "INSERT INTO organizations (id, name, title, agents_need_approval) VALUES ('{other}', 'harbor', 'Harbor Books', false)"
        ),
        format!(
            "INSERT INTO roles (id, organization_id, key, title)
            SELECT gen_random_uuid(), '{other}', key, key
            FROM unnest('{{owner,admin,helper,auditor,member}}'::text[]) key"
        ),
        format!(
            "INSERT INTO agents (id, organization_id, name, role_id)
            SELECT gen_random_uuid(), '{other}', 'ops', id FROM roles
            WHERE organization_id = '{other}' AND key = 'admin'"
        ),
        format!(
            "INSERT INTO keys (id, organization_id, agent_id, hash, expires_at)
            SELECT gen_random_uuid(), '{other}', id, '\\x{hash}', now() + interval '1 day'
            FROM agents WHERE organization_id = '{other}'"
        ),
    ] {
        server.database.run(sql).await;
    }
    let theirs = Someone::with(&server.base, secret.expose());
    let has = |said: &str, part: &str| assert!(said.contains(part), "{part}: {said}");

    ours.types("app add wiki --title Wiki --redirect https://wiki.example.com/callback")
        .good();
    has(&theirs.types("organization show").good(), other);
    has(&theirs.types("whoami").good(), other);
    let nobody = "offer make wiki --to 0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f";
    has(
        &ours.types(nobody).bad(7, "nobody_to_offer"),
        "hallkeep whoami",
    );
    let make = format!("offer make wiki --to {other}");
    let said = ours.types(&make).good();
    has(&said, "hallkeep offer accept ");
    let said_again = ours.types(&make).bad(6, "already_offered");
    has(&said_again, "hallkeep app close wiki --to");
    has(&ours.types("app opened-to wiki").good(), "offered");
    let offered = theirs.types("offer list").good();
    has(&offered, "Northwind Dental");
    let offer = offered.split_whitespace().last().unwrap().to_owned();
    has(&said, &offer);
    theirs
        .types("access grant --app wiki --group staff")
        .bad(5, "app_not_found");
    let said = theirs.types(&format!("offer accept {offer}")).good();
    has(&said, "hallkeep access grant --app wiki");
    theirs
        .types(&format!("offer refuse {offer}"))
        .bad(5, "offer_not_found");
    theirs.types("group add staff").good();
    theirs.types("access grant --app wiki --group staff").good();
    has(&ours.types("app opened-to wiki").good(), "Harbor Books");
    let from = theirs.types("app from-others").good();
    has(&from, "Northwind Dental");
    let app = from.split_whitespace().last().unwrap().to_owned();
    let close = format!("app close wiki --to {other}");
    has(&ours.types(&close).good(), "closed to Harbor Books");
    ours.types(&close).bad(5, "opening_not_found");
    has(&theirs.types("access list").good(), "No access");
    let said = theirs
        .types(&format!("app give-up {app}"))
        .bad(5, "app_not_found");
    has(&said, "hallkeep app from-others");
    ours.types(&make).good();
    ours.types(&close).good();
    ours.types(&make).good();
    let offered = theirs.types("offer list").good();
    let offer = offered.split_whitespace().last().unwrap().to_owned();
    theirs.types(&format!("offer refuse {offer}")).good();
    let said = ours.types(&make).bad(6, "offer_refused_lately");
    has(&said, "It can be offered from ");
}

/// Ticket 25b.
#[tokio::test]
async fn whoever_asked_for_access_is_answered_with_the_command() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let said = owner.types("access-request list").good();
    assert!(said.contains("Nobody waits for access."), "{said}");
    for name in ["wiki", "notes"] {
        let add =
            format!("app add {name} --title {name} --redirect https://{name}.example.com/callback");
        owner.types(&add).good();
    }
    owner.types("group add staff").good();
    let sam = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
    for sql in [
        format!("INSERT INTO people (id, name) VALUES ('{sam}', 'Sam Whitlock')"),
        format!(
            "INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT '{sam}', id, '{sam}', 'Sam Whitlock', 'sam@example.com' FROM organizations"
        ),
        format!(
            "INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, why,
                created_at, expires_at)
            SELECT uuidv7(), organization_id, id, '{sam}', '{sam}', 'For the ' || name, now(),
                now() + interval '30 days' FROM apps"
        ),
    ] {
        server.database.run(sql).await;
    }
    let list = owner
        .types("access-request list --person sam@example.com")
        .good();
    assert!(
        list.contains("For the wiki") && list.contains("For the notes"),
        "{list}"
    );
    let line = list.lines().nth(1).unwrap();
    assert!(
        line.starts_with("Sam Whitlock  sam@example.com  address not shown to be theirs  "),
        "{list}"
    );
    let id = async |app: &str| {
        let sql = format!(
            "SELECT r.id FROM access_requests r JOIN apps p ON p.id = r.app_id WHERE p.name = '{app}'"
        );
        server.database.value(sql).await
    };
    let (wiki, notes) = (id("wiki").await, id("notes").await);
    let list = owner.types("access-request list --app wiki").good();
    assert!(list.contains(&wiki) && !list.contains(&notes), "{list}");
    let accept = format!("access-request accept {wiki}");
    owner
        .types(&format!("{accept} --group staff"))
        .bad(5, "not_in_group");
    owner
        .types("group add-member staff --person sam@example.com")
        .good();
    let said = owner.types(&format!("{accept} --group staff")).good();
    assert!(
        said.contains("Everyone in staff can open wiki now."),
        "{said}"
    );
    let said = owner.types(&accept).bad(5, "access_request_not_found");
    assert!(said.contains("hallkeep access-request list"), "{said}");
    let decline = format!("access-request decline {notes}");
    let said = owner
        .types_words(&["access-request", "decline", &notes, "--reason", "a\nb"])
        .bad(7, "request_wrong");
    assert!(said.contains("one line"), "{said}");
    let said = owner.types(&decline).good();
    assert!(
        said.contains("\"Sam Whitlock\" (sam@example.com) is told that the answer for notes is no"),
        "{said}"
    );
    owner.types(&decline).bad(5, "access_request_not_found");

    // All from one domain, and of them only who came by themselves.
    let mut sql = "SET session_replication_role = replica;".to_owned();
    for (n, address, is_stranger) in [
        (1, "a@flood.example", true),
        (2, "b@flood.example", true),
        (3, "invited@flood.example", false),
        (4, "a@sub.flood.example", true),
    ] {
        sql.push_str(&format!(
            "INSERT INTO people (id, name) VALUES (md5('p{n}')::uuid, 'N{n}');
            INSERT INTO memberships (id, organization_id, person_id, name, address, is_stranger)
                SELECT md5('m{n}')::uuid, organization_id, md5('p{n}')::uuid, 'N{n}', '{address}', {is_stranger}
                FROM apps WHERE name = 'notes';
            INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, created_at, expires_at)
                SELECT md5('r{n}')::uuid, organization_id, id, md5('m{n}')::uuid, md5('p{n}')::uuid, now(), now() + '1 day'
                FROM apps WHERE name = 'notes';"
        ));
    }
    server.database.run(&sql).await;
    let all = "access-request decline --domain flood.example";
    let said = owner.types(&format!("{all} --app wiki")).good();
    assert!(said.contains("Nobody who came by themselves"), "{said}");
    let said = owner.types(&format!("{all} --app notes")).good();
    assert!(said.contains("The answer is no for 2 requests."), "{said}");
    let left = "SELECT string_agg(m.address, ' ' ORDER BY m.address) FROM access_requests r
        JOIN memberships m ON m.id = r.membership_id";
    let left = server.database.value(left).await;
    assert_eq!(left, "a@sub.flood.example invited@flood.example");
    assert_eq!(owner.types(&format!("{all} {notes}")).exit, 2);
    assert_eq!(owner.types("access-request decline").exit, 2);
}

/// Whoever takes a role is told which keys rest on it, and the key says why it is refused.
#[tokio::test]
async fn a_key_follows_its_maker_and_the_command_says_so() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let secret = RandomToken::new(TokenKind::Key).unwrap();
    let hash: String = secret
        .hash()
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    // An admin who made a key. Nobody can be invited yet (ticket 13).
    let (person, member) = (
        "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d01",
        "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d02",
    );
    for sql in [
        format!("INSERT INTO people (id, name) VALUES ('{person}', 'Sam Reyes')"),
        format!(
            "INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT '{member}', id, '{person}', 'Sam Reyes', 'sam@example.com' FROM organizations"
        ),
        format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, '{member}', id FROM roles WHERE key = 'admin' AND app_id IS NULL"
        ),
        "INSERT INTO agents (id, organization_id, name, role_id)
        SELECT gen_random_uuid(), organization_id, 'nightly', id FROM roles
        WHERE key = 'admin' AND app_id IS NULL"
            .to_owned(),
        format!(
            "INSERT INTO keys (id, organization_id, agent_id, hash, expires_at, made_by_membership)
            SELECT gen_random_uuid(), organization_id, id, '\\x{hash}', now() + interval '1 day', '{member}'
            FROM agents WHERE name = 'nightly'"
        ),
    ] {
        server.database.run(sql).await;
    }
    let nightly = Someone::with(&server.base, secret.expose());
    nightly.types("group add staff").good();
    let said = owner.types("person take-role sam@example.com admin").good();
    assert!(
        said.contains("nightly") && said.contains("nothing"),
        "{said}"
    );
    let refused = nightly.types("group list").bad(4, "not_permitted");
    assert!(
        refused.contains("no more than whoever made it"),
        "{refused}"
    );
    let gone = format!("UPDATE people SET disabled_at = now() WHERE id = '{person}'");
    server.database.run(gone).await;
    let refused = nightly.types("group list").bad(3, "key_maker_gone");
    assert!(refused.contains("Someone else"), "{refused}");
}

/// Someone is brought in, changed and let go with the command alone.
#[tokio::test]
async fn somebody_is_invited_and_let_go_with_the_command() {
    let server = Server::start().await;
    let (mut boss, _) = server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    owner.types("group add staff").good();
    let nobody = "person invite not-handed@example.com";
    let said = owner.types(nobody).good();
    assert!(
        support::link_in(&said).is_none() && !said.contains("hk_invite_"),
        "{said}"
    );
    assert!(said.contains("--hand-me-the-link"), "{said}");
    let invite =
        "person invite sam@example.com --group staff --idempotency-key one --hand-me-the-link";
    let said = owner.types(invite).good();
    let link = support::link_in(&said).unwrap();
    assert!(said.contains("is invited as member") && said.contains("never shown again"));
    let said = owner.types(invite).good();
    assert!(support::link_in(&said).is_none() && said.contains("hallkeep invitation send-again"));
    let said = owner
        .types("person invite sam@example.com")
        .bad(6, "already_invited");
    assert!(said.contains("hallkeep invitation send-again"), "{said}");
    owner
        .types("person invite robin@example.com")
        .bad(6, "already_member");
    let said = owner.types("person invite sam").bad(7, "request_wrong");
    assert!(said.contains("The address: "), "{said}");
    owner
        .types("person invite kim@example.com --group stff")
        .bad(5, "group_not_found");

    let said = owner
        .types("invitation send-again SAM@example.com --hand-me-the-link")
        .good();
    let again = support::link_in(&said).unwrap();
    assert_ne!(link, again);
    let list = owner.types("invitation list --state open").good();
    assert!(list.contains("sam@example.com") && list.contains("by hand"));
    assert!(!list.contains("hk_invite"));
    owner
        .types("invitation list --state gone")
        .bad(7, "request_wrong");
    let said = owner.types("invitation show sam@example.com").good();
    assert!(said.contains("open") && said.contains("staff"), "{said}");
    owner
        .types("invitation end kim@example.com")
        .bad(5, "invitation_not_found");

    let mut passkey = support::Passkey::new();
    let mut browser = server.browser();
    let name = serde_json::json!({ "name": "Sam Ito" });
    let joined = browser.make(&again, name, &mut passkey).await;
    assert_eq!(joined.onward(), "/");
    let said = owner
        .types("invitation end sam@example.com")
        .bad(6, "invitation_accepted");
    assert!(said.contains("hallkeep person end"), "{said}");
    let said = owner
        .types("person change sam@example.com --name Samira --address samira@example.com")
        .good();
    assert!(said.contains("version 2"), "{said}");
    assert!(said.contains("see no address of them until then"), "{said}");
    let shown = owner.types("person show samira@example.com").good();
    let line = shown.lines().find(|line| line.contains("Last changed"));
    assert!(
        line.is_some_and(|line| line.contains(", agent ")),
        "{shown}"
    );
    let said = owner
        .types("person change samira@example.com --address samira")
        .bad(7, "request_wrong");
    assert!(said.contains("--address: This is not an email address."));
    owner
        .types("person change samira@example.com --name Sam --if-version 1")
        .bad(6, "version_old");
    owner
        .types("person change samira@example.com")
        .bad(2, "nothing_to_change");
    for sure in ["", " --yes"] {
        owner
            .types(&format!("person end robin@example.com{sure}"))
            .bad(6, "last_owner");
    }
    let said = owner
        .types("person departure samira@example.com")
        .bad(5, "departure_not_found");
    assert!(
        said.contains(" --before\"") && !said.contains("GET"),
        "{said}"
    );
    // On a date: first what would end then, and who can read the date, and nothing is set.
    let at = OffsetDateTime::now_utc() + Duration::days(9);
    let at = at.format(&Rfc3339).unwrap();
    let day = &at[..10];
    let later = format!("person end samira@example.com --on {at}");
    let said = owner.types(&later).bad(2, "not_sure");
    assert!(!said.contains("can see this date"), "{said}");
    // Whoever has a role reads the log, and so their own date.
    owner
        .types("person give-role samira@example.com auditor")
        .good();
    let said = owner.types(&later).bad(2, "not_sure");
    assert!(
        said.contains("auditor here and can see this date"),
        "{said}"
    );
    owner
        .types("person take-role samira@example.com auditor")
        .good();
    let said = owner
        .types(&format!("person end robin@example.com --on {at}"))
        .bad(6, "last_owner");
    assert!(said.contains("last"), "{said}");
    // Also where nothing else that an agent does waits, its date does: a person sets this one.
    let waits = owner.types(&format!("{later} --yes"));
    assert_eq!(waits.exit, 9, "{}", waits.out);
    let who = owner.types("person show samira@example.com --json").json();
    assert_eq!(who["leaving"], Value::Null);
    let path = format!(
        "/api/v1/organizations/northwind-dental/people/{}/leaving",
        who["id"].as_str().unwrap()
    );
    assert_eq!(boss.put(&path, &json!({ "at": at })).await.status, 200);
    let shown = owner.types("person show samira@example.com").good();
    let line = shown.lines().find(|line| line.contains("Leaves"));
    assert!(
        line.is_some_and(|line| line.contains(day) && line.contains("set person \"Robin Vega\"")),
        "{shown}"
    );
    let list = owner.types("person list").good();
    assert!(list.contains(&format!("; leaves {day}")), "{list}");
    // Before it moves, and after, it says which date goes and who set it.
    let said = owner.types(&later).bad(2, "not_sure");
    assert!(
        said.contains("set person \"Robin Vega\", and this takes its place"),
        "{said}"
    );
    assert_eq!(owner.types("person stay samira@example.com").exit, 9);
    assert_eq!(boss.delete(&path).await.status, 200);
    owner
        .types("person stay samira@example.com")
        .bad(5, "no_leave_date");
    let said = owner
        .types("person end samira@example.com --on 2020-01-01T00:00:00Z --yes")
        .bad(6, "leave_date_passed");
    assert!(!said.contains("GET"), "{said}");
    // First it says what would end, and does nothing.
    let said = owner
        .types("person end samira@example.com")
        .bad(2, "not_sure");
    assert!(
        said.contains("This is what ends when Samira (samira@example.com) leaves."),
        "{said}"
    );
    assert!(
        said.lines()
            .any(|line| line.contains("Nothing was changed. [not_sure]")),
        "{said}"
    );
    assert!(!said.contains('\u{fffd}'), "{said}");
    let would = owner
        .types("person departure samira@example.com --before --json")
        .json();
    assert_eq!(would["at"], Value::Null);
    // Several at once: all who are not found are named, and nothing is done with the others.
    let said = owner
        .types("person end samira@example.com nobody@example.com other@example.com --yes")
        .bad(5, "person_not_found");
    assert!(
        said.contains("Person number 2: nobody@example.com:") && said.contains("Person number 3:"),
        "{said}"
    );
    // One whom the server refuses, by their place in the list.
    let said = owner
        .types("person end samira@example.com robin@example.com --yes")
        .bad(6, "some_refused");
    assert!(said.contains("Person number 2: Robin Vega:"), "{said}");
    let said = owner
        .types("person end samira@example.com robin@example.com")
        .bad(6, "some_refused");
    assert!(
        said.contains("Person number 2: robin@example.com:"),
        "{said}"
    );
    // One report for each before it is done, and twice named is once.
    let said = owner
        .types("person end samira@example.com SAMIRA@example.com")
        .bad(2, "not_sure");
    assert_eq!(said.matches("This is what ends when").count(), 1, "{said}");
    let said = owner.types("person end samira@example.com --yes").good();
    assert!(
        said.contains("Samira (samira@example.com) left the organization at"),
        "{said}"
    );
    assert!(said.contains("They had the groups staff."), "{said}");
    let again = owner.types("person departure samira@example.com").good();
    assert_eq!(again, said);
    // What they put into a login that is on stays there, and is ticked once somebody has looked.
    let theirs = "WITH who AS (SELECT organization_id, id FROM memberships WHERE address = 'samira@example.com'),
            login AS (INSERT INTO outside_logins (id, organization_id, kind, title, issuer, sign_in)
                SELECT gen_random_uuid(), organization_id, 'saml', 'Northwind account',
                    'https://sso.example.com/metadata', 'https://sso.example.com/in' FROM who RETURNING id, organization_id)
        INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at, added_by_membership)
            SELECT organization_id, login.id, '\\x01', sha256('\\x01'::bytea), now() + interval '900 days', who.id
            FROM login JOIN who USING (organization_id);
        SET session_replication_role = replica;
        UPDATE outside_certificates SET added_at = now() - interval '1 day';
        SET session_replication_role = DEFAULT";
    server.database.run(theirs).await;
    let again = owner.types("person departure samira@example.com").good();
    assert!(
        again.contains("Northwind account  the certificate 4B:F5:12"),
        "{again}"
    );
    let line = again
        .split_whitespace()
        .find(|one| one.starts_with("login:"));
    let tick = format!("person tick samira@example.com {}", line.unwrap());
    owner.types(&tick).good();
    let again = owner.types("person departure samira@example.com").good();
    assert!(!again.contains("not yet"), "{again}");

    owner.types("person invite kim@example.com").good();
    owner.types("invitation end kim@example.com").good();
    let log = owner.types("audit").good();
    assert!(!log.contains("hk_invite"), "{log}");
    assert!(
        log.contains("Sam Ito accepted an invitation and joined"),
        "{log}"
    );
    let said = owner.types("person invite samira@example.com").good();
    assert!(
        said.contains("\"Samira\" belonged here with this address"),
        "{said}"
    );

    // Two who are here, named in a file: their reports first, then both go.
    for (who, name) in [("lee", "Lee Park"), ("ada", "Ada Kern")] {
        let invite = format!("person invite {who}@example.com --hand-me-the-link");
        let link = support::link_in(&owner.types(&invite).good()).unwrap();
        let mut browser = server.browser();
        let (mut passkey, name) = (support::Passkey::new(), serde_json::json!({ "name": name }));
        browser.make(&link, name, &mut passkey).await;
    }
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let list = folder.path().join("leaving.txt");
    std::fs::write(&list, "lee@example.com\n\nada@example.com\n").unwrap();
    let from = format!("person end --from {}", list.display());
    let said = owner.types(&from).bad(2, "not_sure");
    assert_eq!(said.matches("This is what ends when").count(), 2, "{said}");
    assert!(said.contains("All 2 leave, or none does."), "{said}");
    let at = OffsetDateTime::now_utc() + Duration::days(9);
    let at = at.format(&Rfc3339).unwrap();
    let waits = owner.types(&format!("{from} --on {at} --yes"));
    assert_eq!(waits.exit, 9, "{}", waits.out);
    let said = owner.types(&format!("{from} --yes")).good();
    assert!(
        said.contains("Lee Park (lee@example.com) left the organization at")
            && said.contains("Ada Kern (ada@example.com) left the organization at"),
        "{said}"
    );
}

/// Ticket 41.
#[tokio::test]
async fn people_are_let_sign_up_and_stopped_with_the_command() {
    // Its letters go nowhere.
    let server = Server::start_with(Some(1)).await;
    let (mut browser, _) = server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    owner
        .types("app add notes --title Notes --redirect https://notes.example.com/callback")
        .good();
    let has = |said: &str, part: &str| assert!(said.contains(part), "{part}: {said}");
    let said = owner.types("app sign-up notes").good();
    has(&said, "Nobody can sign up to Notes.");
    owner.types("app sign-up nothing").bad(5, "app_not_found");
    let both = "app sign-up notes --off --owner ops@example.com";
    assert_eq!(owner.types(both).exit, 2);
    // A key waits for a person here, whatever else it may do without one.
    let mut says_yes = async |line: &str| {
        let waits = owner.types(line);
        assert_eq!((waits.exit, waits.err.as_str()), (9, ""), "{}", waits.out);
        let page = support::link_in(&waits.out).unwrap();
        let form = browser.get(&page).await;
        let sent = format!(
            "form={}&seen={}&answer=yes",
            form.form_token(),
            support::field(&form.body, "seen")
        );
        assert_eq!(browser.submit(&page, sent).await.status, 303);
        owner.types("app sign-up notes").good()
    };
    let said = says_yes("app sign-up notes --owner ops@example.com").await;
    has(
        &said,
        "Anybody can sign up to Notes by themselves, since 20",
    );
    has(&said, "They belong to Customers of Notes then.");
    let said = owner.types("app sign-up notes --off").good();
    has(
        &said,
        "Nobody new can sign up to Notes. Whoever has signed up stays in Customers of Notes.",
    );
    // Whoever owns it stays who they are.
    let said = says_yes("app sign-up notes --owner else@example.com").await;
    has(&said, "Anybody can sign up to Notes");
    // Fewer people need no word, and more do.
    let said = owner
        .types("app sign-up notes --only northwind.example --only a.example --wait")
        .good();
    has(
        &said,
        "Whoever has an address at a.example or northwind.example can sign up to Notes by themselves, since 20",
    );
    has(
        &said,
        "then, and can open it once somebody there gives them access.",
    );
    let said = says_yes("app sign-up notes --all-domains").await;
    has(&said, "Anybody can sign up to Notes");
    has(&said, "once somebody there gives them access");
    let said = says_yes("app sign-up notes --no-wait").await;
    assert!(!said.contains("once somebody"), "{said}");
    let both = "app sign-up notes --only a.example --all-domains";
    assert_eq!(owner.types(both).exit, 2);
    // Each their own takes a word on the app, and says how it is given.
    let said = owner
        .types("app sign-up notes --own")
        .bad(6, "has_to_keep_apart");
    has(&said, "--keeps-apart");
    let said = says_yes("app sign-up notes --own --keeps-apart").await;
    has(&said, "Each makes an organization of their own then");
    // Whoever says the word at once has no refusal to read it in.
    has(
        &said,
        "can give themselves every role that the app has. So no",
    );
    let said = owner.types("app-role add notes staff").good();
    has(&said, "can give themselves this role too");
    let said = owner.types("app sign-up notes").good();
    has(&said, "In Notes these are: \"staff\". So no role may open");
    let said = owner
        .types("app sign-up notes --wait")
        .bad(6, "nobody_says_yes");
    has(&said, "leave \"--wait\" out");
    let said = owner.types("app sign-up notes --off").good();
    has(
        &said,
        "Nobody new can sign up to Notes. Whoever has signed up stays where they are.",
    );
    owner
        .types("app sign-up notes --own")
        .bad(6, "has_to_keep_apart");
    let said = says_yes("app sign-up notes --one-for-all").await;
    has(&said, "They belong to Customers of Notes then.");
    for both in [
        "--own --one-for-all",
        "--own --wait",
        "--off --own",
        "--off --keeps-apart",
    ] {
        let both = format!("app sign-up notes {both}");
        assert_eq!(owner.types(&both).exit, 2, "{both}");
    }
    let invited = "SELECT string_agg(address, ' ') FROM invitations";
    assert_eq!(server.database.value(invited).await, "ops@example.com");
}

#[tokio::test]
async fn a_mail_server_is_named_tried_and_removed_with_the_command() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let said = owner.types("mail show").good();
    assert!(said.contains("Hallkeep has no mail server"), "{said}");
    let test = "mail test robin@example.com";
    let said = owner.types(test).bad(5, "no_own_mail_server");
    assert!(said.contains("hallkeep mail change"), "{said}");
    let said = owner
        .types("mail change --host smtp.example.com")
        .bad(7, "request_wrong");
    assert!(said.contains("--sender"), "{said}");
    owner.types("mail change").bad(2, "nothing_to_change");

    let secret = "correct-horse-battery";
    let file = owner.home.path().join("password");
    std::fs::write(&file, format!("{secret}\n")).unwrap();
    let file = file.to_str().unwrap();
    // Nothing listens there.
    let change = "mail change --host 127.0.0.1 --port 2525 --sender login@example.com";
    let said = owner
        .types(&format!("{change} --login hallkeep --password-file {file}"))
        .good();
    assert!(said.contains("hallkeep") && !said.contains(secret));
    owner
        .types(&format!("{change} --password-file {file}.none"))
        .bad(2, "file_unreadable");
    let said = owner
        .types("mail change --host smtp.example.com")
        .bad(7, "password_needed_again");
    assert!(said.contains("--password-file"), "{said}");
    // Alone it could go to a server that somebody else named meanwhile.
    let alone = format!("mail change --password-file {file}");
    let said = owner.types(&alone).bad(7, "request_wrong");
    assert!(
        said.contains("--host") && said.contains("with --if-version "),
        "{said}"
    );
    assert!(!said.contains(secret), "{said}");
    // Its port can have changed as well.
    let said = owner.types(&format!("{alone} --host 127.0.0.1"));
    let said = said.bad(7, "request_wrong");
    assert!(
        said.contains("--port") && said.contains("with --if-version "),
        "{said}"
    );
    let named = format!("{alone} --host 127.0.0.1 --port 2525");
    owner.types(&named).good();
    let said = owner.types("mail change --login=").good();
    assert!(said.contains("HALLKEEP_MAIL_LETTERS_A_DAY"), "{said}");
    assert!(
        owner
            .types("mail show")
            .good()
            .contains("its letters count")
    );
    // What does not go is a failure of the command, with what to do.
    let said = owner.types(test).bad(1, "mail_not_reached");
    assert!(said.contains("Check its name"), "{said}");
    let said = owner.types("mail remove").good();
    assert!(said.contains("Hallkeep has no mail server"), "{said}");
    let log = owner.types("audit").good();
    assert!(!log.contains(secret), "{log}");
}

/// The installation's own mail server is tried at the machine.
#[tokio::test]
async fn whoever_is_at_the_machine_tries_its_mail_server() {
    let database = hallkeep_store::testing::TestDatabase::create().await;
    let to = ["test-mail", "robin@example.com"];
    let try_it = |set: &[(&str, &str)]| {
        let mut command = command(&database, &to);
        let done = command.envs(set.iter().copied()).output().unwrap();
        let said = String::from_utf8([done.stdout, done.stderr].concat()).unwrap();
        (done.status.success(), said)
    };
    let (good, said) = try_it(&[]);
    assert!(!good && said.contains("[mail_not_set_up]"), "{said}");
    let (good, said) = try_it(&[("HALLKEEP_MAIL_HOST", "smtp.example.com")]);
    assert!(!good && said.contains("[mail_sender_missing]"), "{said}");
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    // Nothing listens there any more.
    drop(taken);
    let (good, said) = try_it(&[
        ("HALLKEEP_MAIL_HOST", "127.0.0.1"),
        ("HALLKEEP_MAIL_PORT", &port),
        ("HALLKEEP_MAIL_SENDER", "login@example.com"),
    ]);
    assert!(!good && said.contains("[mail_not_reached]"), "{said}");
    let mut asked = command(&database, &["test-mail", "robin@example.com", "--json"]);
    let done = asked.output().unwrap();
    let said: serde_json::Value = serde_json::from_slice(&done.stderr).unwrap();
    assert_eq!(said["code"], "mail_not_set_up");
    assert_eq!(said["detail"], "Hallkeep has no mail server.");
    let help = command(&database, &["help", "test-mail"]).output().unwrap();
    assert!(!String::from_utf8(help.stdout).unwrap().contains('\\'));
}

/// The whole of ticket 16 with the command alone, from a folder with one file in it.
#[tokio::test]
async fn an_organization_is_set_up_from_a_file_with_the_command_alone() {
    let server = Server::start().await;
    server.set_up().await;
    let key = owner_key(&server).await;
    let mut agent = Someone::with(&server.base, &key);
    let file = agent.home.path().join("hallkeep.toml");
    let path = file.display().to_string();
    let write = |text: &str| std::fs::write(&file, text).unwrap();

    // Without a server or a key.
    let nobody = Someone::new();
    let secret = nobody.types("new-secret app").good().trim().to_owned();
    let for_proxy = nobody.types("new-secret proxy").good().trim().to_owned();
    assert!(secret.starts_with("hk_app_") && for_proxy.starts_with("hk_proxy_"));
    nobody.types("check --example").good();
    let schema = nobody.types("check --schema").json();
    assert_eq!(schema["type"], "object");
    write(
        "[apps.wiki]\ntitel = \"Wiki\"\nredirect_addresses = \"https://wiki.example.com/back\"\n",
    );
    let said = nobody.types(&format!("check {path}")).bad(7, "file_wrong");
    for part in [
        ":2:1: apps.wiki.titel",
        "You probably meant \"title\"",
        ":3:22: ",
    ] {
        assert!(said.contains(part), "{part}\n{said}");
    }

    write(
        "[rules]
idle_minutes = 60

[groups.office]
title = \"Office\"
members = [\"robin@example.com\"]

[apps.wiki]
title = \"Wiki\"
redirect_addresses = [\"https://wiki.example.com/back\"]
secret = { variable = \"WIKI_SECRET\" }
access = [\"office\"]

[apps.status]
title = \"Status\"
access = [\"office\"]

[apps.status.front_check]
host = \"status.example.com\"
proxy_key = { file = \"proxy.key\" }
",
    );
    let said = nobody.types(&format!("check {path}")).good();
    assert!(said.contains("the variable WIKI_SECRET") && said.contains("the file proxy.key"));
    // The plan is not even asked for before every secret is there.
    let said = agent.types(&format!("plan {path}"));
    let said = said.bad(7, "file_wrong");
    assert!(said.contains(":11:10: ") && said.contains("[secret_not_there]"));
    std::fs::write(
        agent.home.path().join("proxy.key"),
        format!("{for_proxy}\n"),
    )
    .unwrap();
    agent.set.push(("WIKI_SECRET", secret.clone()));

    let said = agent.types(&format!("plan {path}")).good();
    for part in [
        "Nothing was changed yet.",
        "+ Add the app \"Wiki\" (wiki)",
        "idle_minutes becomes \"60\"",
        "1 person gains \"Wiki\" (wiki): \"Robin Vega\" <robin@example.com>.",
        "To do just this, until ",
    ] {
        assert!(said.contains(part), "{part}\n{said}");
    }
    let id = said.trim().rsplit(' ').next().unwrap().to_owned();
    let nothing = agent.types("app list --json").json();
    assert_eq!(nothing["items"], serde_json::json!([]));
    let done = agent.types(&format!("apply {id}")).good();
    assert!(done.starts_with("Applied."), "{done}");
    let wiki = agent.types("app show wiki --json").json();
    let client = wiki["settings"]["client_id"].as_str().unwrap();
    assert!(
        done.contains(&format!("wiki  client id {client}")),
        "{done}"
    );
    assert!(!done.contains("status  client id"), "{done}");
    // No template made it, so none is named.
    assert!(!done.contains("app templates"), "{done}");
    for show in ["app show wiki", "group show office"] {
        let shown = agent.types(show).good();
        let line = shown.lines().find(|line| line.contains("Set by the file"));
        assert!(
            line.is_some_and(|line| line.ends_with("hallkeep.toml")),
            "{shown}"
        );
    }
    agent.types(&format!("apply {id}")).bad(6, "plan_applied");
    let again = agent.types(&format!("plan {path}")).good();
    assert!(again.contains("There is nothing to change."), "{again}");
    let log = agent.types("audit").good();
    assert!(log.contains("owner applied a plan from the file hallkeep.toml."));

    // Changed beside the file: it works, warns on standard error alone, and the next plan has it.
    let heard = agent.types("group change office --title Bureau");
    assert_eq!(heard.exit, 0);
    assert!(heard.out.contains("Bureau") && !heard.out.contains("sets this"));
    assert!(
        heard
            .err
            .contains("The configuration file \"hallkeep.toml\" sets this.")
    );
    // A program has it in the one object that it reads.
    let heard = agent.types("group change office --title Bureau --json");
    let warning = heard.json()["warning"].as_str().unwrap().to_owned();
    assert!(warning.contains("hallkeep.toml"), "{warning}");
    let said = agent.types(&format!("plan {path}")).good();
    assert!(said.contains("title becomes \"Office\" and was \"Bureau\""));

    // Taken out of the file, it stays until whoever plans says that it goes.
    write("[groups.office]\ntitle = \"Bureau\"\n");
    let said = agent.types(&format!("plan {path}")).good();
    assert!(said.contains("Not done without --allow-remove:"), "{said}");
    assert!(said.contains("again with \"--allow-remove\""), "{said}");
    let id = said.trim().rsplit(' ').next().unwrap().to_owned();
    let done = agent.types(&format!("apply {id}")).good();
    assert!(done.contains("Not done without --allow-remove:"), "{done}");
    let plan = agent.types(&format!("plan {path} --allow-remove --json"));
    let plan = plan.json();
    assert_eq!(plan["takes_away"], true);
    // What changed in between makes it worth nothing.
    agent.types("app change wiki --title Handbook");
    let id = plan["id"].as_str().unwrap();
    let said = agent.types(&format!("apply {id}")).bad(6, "plan_outdated");
    assert!(said.contains("apps.wiki"), "{said}");

    // Exported to a file, and never over one that is there.
    let whole = agent.home.path().join("whole.toml");
    let whole = whole.display().to_string();
    let said = agent.types(&format!("export {whole}")).good();
    assert!(said.contains("--takes-over hallkeep.toml"), "{said}");
    agent
        .types(&format!("export {whole}"))
        .bad(7, "file_not_made");
    let said = agent.types(&format!("plan {whole} --takes-over hallkeep.toml"));
    let said = said.good();
    for part in [
        "There is nothing to change.",
        "that the file \"hallkeep.toml\" set before",
        "apply it all the same",
    ] {
        assert!(said.contains(part), "{part}\n{said}");
    }

    // A log for less time than now is asked for and not there, so nothing says that it is.
    let shorter = agent.home.path().join("shorter.toml");
    std::fs::write(&shorter, "[organization]\naudit_kept_days = 60\n").unwrap();
    let shorter = format!("plan {} --takes-over hallkeep.toml", shorter.display());
    let said = agent.types(&shorter).good();
    for part in [
        "The organization is not as shorter.toml says, and this plan changes nothing.",
        "Not done without --allow-remove:",
        "To shorten it, make the plan again with \"--allow-remove\".",
    ] {
        assert!(said.contains(part), "{part}\n{said}");
    }
    let printed = agent.types("export").good();
    let written = std::fs::read_to_string(&whole).unwrap();
    assert_eq!(printed.trim(), written.trim());

    // No secret in what was said, kept or logged.
    let logged = server.logged().await;
    let kept = "SELECT string_agg(row_to_json(p)::text, '') FROM plans p";
    let kept = server.database.value(kept).await;
    for text in [&log, &written, &done, &logged, &kept] {
        assert!(!text.contains(&secret) && !text.contains(&for_proxy));
        assert!(!text.contains(&key));
    }
}

/// What is risky waits for a person, and the command says so without an error.
#[tokio::test]
async fn an_agent_is_told_that_a_change_waits_and_how_it_went_on() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let again = "UPDATE organizations SET agents_need_approval = true";
    server.database.run(again).await;
    let settings = owner.types("organization show").good();
    assert!(settings.contains("yes, for what is risky"), "{settings}");
    assert_eq!(
        owner.types("approval list").good().trim(),
        "Nothing waits for a person."
    );

    let ask = "key create deploy-agent --role admin";
    let waits = owner.types(ask);
    assert_eq!((waits.exit, waits.err.as_str()), (9, ""), "{}", waits.out);
    let secret = key_in(&waits.out);
    let page = support::link_in(&waits.out).unwrap();
    let id = page.rsplit('/').next().unwrap().to_owned();
    let deploy = Someone::with(&server.base, &secret);
    deploy.types("whoami").bad(3, "key_unknown");

    // The same again is the same one, for a program too.
    let json = owner.types(&format!("{ask} --json"));
    assert_eq!((json.exit, json.err.as_str()), (9, ""));
    let json: Value = serde_json::from_str(&json.out).unwrap();
    assert_eq!(json["code"], "waits_for_approval");
    assert_eq!(json["approval"]["id"], id.as_str());
    assert!(json.get("secret").is_none(), "{json}");
    let listed = owner.types("approval list").good();
    assert!(listed.contains(&id) && listed.contains("waits until"));

    let form = browser.get(&page).await;
    let sent = format!(
        "form={}&seen={}&answer=yes",
        form.form_token(),
        support::field(&form.body, "seen")
    );
    assert_eq!(browser.submit(&page, sent).await.status, 303);
    let said = deploy.types("whoami").good();
    assert!(said.contains("with the role admin"), "{said}");
    let said = owner.types(&format!("approval show {id}")).good();
    assert!(said.contains("\"Robin Vega\" said yes"), "{said}");
    assert!(!said.contains("Why not"), "{said}");

    // A no that says why: whoever asked reads it, as the words of a person.
    let waits = owner.types("key create cron-agent --role admin");
    assert_eq!(waits.exit, 9, "{}", waits.out);
    let page = support::link_in(&waits.out).unwrap();
    let id = page.rsplit('/').next().unwrap().to_owned();
    let form = browser.get(&page).await;
    let no = format!(
        "form={}&answer=no&reason=Not+before+May.",
        form.form_token()
    );
    assert_eq!(browser.submit(&page, no).await.status, 303);
    let said = owner.types(&format!("approval show {id}")).good();
    let why = said
        .lines()
        .find(|line| line.contains("Why not, in their words"));
    assert!(
        why.is_some_and(|line| line.ends_with("Not before May.")),
        "{said}"
    );

    // Asked again, it waits again, and says that it was refused.
    let again = owner.types("key create cron-agent --role admin");
    assert_eq!(again.exit, 9, "{}", again.out);
    for part in [
        "Nothing was changed yet.",
        "A person said no to the same request before.",
        "\"Robin Vega\" said no at ",
        "The reason then, in their words",
        "Not before May.",
    ] {
        assert!(again.out.contains(part), "{part}\n{}", again.out);
    }
    let again = owner.types("key create cron-agent --role admin --json");
    let again: Value = serde_json::from_str(&again.out).unwrap();
    let before = &again["approval"]["said_no_before"];
    assert_eq!(before["reason"], "Not before May.", "{again}");
    let id = again["approval"]["id"].as_str().unwrap();
    let said = owner.types(&format!("approval show {id}")).good();
    assert!(said.contains("Refused before"), "{said}");

    // Narrower ones wait too when they change something, and one that only reads does not.
    let narrow = owner.types("key create robot --role admin --read-only");
    let robot = Someone::with(&server.base, &key_in(&narrow.good()));
    robot.types("app list").good();
    robot.types("group add staff").bad(4, "not_permitted");
    deploy
        .types("app add wiki --redirect https://wiki.example.com/callback")
        .good();
    let one = owner.types("key create wiki-agent --role admin --app wiki");
    assert_eq!(one.exit, 9);
    assert!(one.out.contains("change only"), "{}", one.out);
    let listed = owner.types("key list").good();
    assert!(listed.contains("reads only"), "{listed}");

    // Ending one ends what it made.
    let made = deploy.types("key create child --role auditor").good();
    let child = Someone::with(&server.base, &key_in(&made));
    let said = owner.types("agent show deploy-agent").good();
    assert!(said.contains("child"), "{said}");
    let said = owner.types("agent end deploy-agent").good();
    assert!(said.contains("2 keys"), "{said}");
    for one in [&deploy, &child] {
        one.types("whoami").bad(3, "key_ended");
    }
}

/// A plan waits as a whole, however much of it is harmless, and is made as a whole by one yes.
#[tokio::test]
async fn a_file_waits_as_a_whole_and_the_page_shows_all_of_it() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let key = owner_key(&server).await;
    let again = "UPDATE organizations SET agents_need_approval = true";
    server.database.run(again).await;
    let agent = Someone::with(&server.base, &key);
    let file = agent.home.path().join("hallkeep.toml");
    let path = file.display().to_string();
    let mut text = "[rules]\nidle_minutes = 60\n".to_owned();
    for number in 1..=20 {
        text += &format!("\n[groups.team-{number}]\ntitle = \"Say yes <b>{number}</b>\"\n");
    }
    std::fs::write(&file, &text).unwrap();
    let said = agent.types(&format!("plan {path}")).good();
    let id = said.trim().rsplit(' ').next().unwrap().to_owned();
    let waits = agent.types(&format!("apply {id}"));
    assert_eq!((waits.exit, waits.err.as_str()), (9, ""), "{}", waits.out);
    let groups = async || {
        let count = "SELECT count(*) FROM groups";
        server.database.value(count).await
    };
    assert_eq!(groups().await, "0");
    let page = support::link_in(&waits.out).unwrap();
    // The same file again and again, as a pipeline does it, waits once, and what waits is the last of it.
    let mut last = String::new();
    for title in ["Another", "The last"] {
        text += &format!("\n[groups.late-{}]\ntitle = \"{title}\"\n", title.len());
        std::fs::write(&file, &text).unwrap();
        let said = agent.types(&format!("plan {path}")).good();
        last = said.trim().rsplit(' ').next().unwrap().to_owned();
        let waits = agent.types(&format!("apply {last}"));
        assert_eq!(waits.exit, 9, "{}", waits.out);
        assert_eq!(support::link_in(&waits.out).as_ref(), Some(&page));
    }
    let waiting = "SELECT count(*) FROM approvals WHERE answered_at IS NULL";
    assert_eq!(server.database.value(waiting).await, "1");
    let kept = "SELECT string_agg(id::text, ' ') FROM plans WHERE waits_until IS NOT NULL";
    assert_eq!(server.database.value(kept).await, last);
    let id = last;
    let shown = browser.get(&page).await;
    for part in [
        "change how everyone signs in, and 22 more things",
        "Whoever is away for 1 hour signs in again. Before: 1 day.",
        "It comes from the configuration file &#34;hallkeep.toml&#34;, with 23 changes in all.",
        "All that the file does (23)",
    ] {
        assert!(shown.body.contains(part), "{part}: {}", shown.body);
    }
    for number in 1..=20 {
        assert!(shown.body.contains(&format!("(team-{number})")), "{number}");
    }
    assert!(!shown.body.contains("<b>1"), "{}", shown.body);
    let sent = format!(
        "form={}&seen={}&answer=yes",
        shown.form_token(),
        support::field(&shown.body, "seen")
    );
    assert_eq!(browser.submit(&page, sent).await.status, 303);
    assert_eq!(groups().await, "22");
    agent.types(&format!("apply {id}")).bad(6, "plan_applied");
    let log = agent.types("audit --kind plan_applied").good();
    assert!(log.contains("Robin Vega allowed it."), "{log}");

    // What somebody else changed meanwhile is told in words for whoever says yes, who made no plan, and
    // it waits no longer.
    let first = text.clone();
    let planned = async |minutes: u8| {
        let changed = first.replace("idle_minutes = 60", &format!("idle_minutes = {minutes}"));
        std::fs::write(&file, changed).unwrap();
        let said = agent.types(&format!("plan {path}")).good();
        let id = said.trim().rsplit(' ').next().unwrap().to_owned();
        agent.types(&format!("apply {id}"))
    };
    let page = support::link_in(&planned(50).await.out).unwrap();
    let shown = browser.get(&page).await;
    let meanwhile = "UPDATE organizations SET version = version + 1,
        rules = rules || '{\"idle_minutes\": 77}'";
    server.database.run(meanwhile).await;
    let sent = |shown: &support::Page| {
        let seen = support::field(&shown.body, "seen");
        format!("form={}&seen={seen}&answer=yes", shown.form_token())
    };
    let told = browser.submit(&page, sent(&shown)).await;
    for part in [
        "Somebody changed these since the plan was made",
        "Nothing was done.",
        "the agent has to ask again.",
    ] {
        assert!(told.body.contains(part), "{part}: {}", told.body);
    }
    assert!(!told.body.contains("Plan the file"), "{}", told.body);
    let again = told.body.matches("the agent has to ask again").count();
    assert_eq!(again, 1, "{}", told.body);
    assert!(!told.body.contains("name=\"answer\""), "{}", told.body);
    let list = browser.get("/approvals").await;
    assert!(list.body.contains("Nothing waits for you"), "{}", list.body);

    // Nor does what was asked for wait once the agent has applied the file without it.
    assert_eq!(planned(50).await.exit, 9);
    let as_it_is = "UPDATE organizations SET version = version + 1,
        rules = rules || '{\"idle_minutes\": 60}'";
    server.database.run(as_it_is).await;
    text += "\n[groups.harmless]\ntitle = \"Harmless\"\n";
    std::fs::write(&file, &text).unwrap();
    let said = agent.types(&format!("plan {path}")).good();
    let id = said.trim().rsplit(' ').next().unwrap().to_owned();
    agent.types(&format!("apply {id}")).good();
    let list = browser.get("/approvals").await;
    assert!(list.body.contains("Nothing waits for you"), "{}", list.body);
}

/// Ticket 36b with the command alone: looked at, planned and applied file by file, and checked, before and
/// after something changed there.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_comes_from_an_authentik_with_the_command_alone() {
    let person = |number: i64, login: &str, is_active: bool| {
        json!({
            "pk": number, "uuid": Uuid::nil(), "uid": format!("hash-{number}"), "username": login,
            "name": login, "email": format!("{login}@example.com"), "is_active": is_active, "date_joined": "2020-01-01T09:00:00Z",
            "type": "internal", "groups": [Uuid::from_u128(2)], "attributes": {},
        })
    };
    let people = Arc::new(Mutex::new(json!([person(7, "robin", true)])));
    let authentik = an_authentik(people.clone()).await;
    let server = Server::start().await;
    server.set_up().await;
    let mut owner = Someone::with(&server.base, &owner_key(&server).await);

    let look = format!("import authentik look {authentik}");
    owner.types(&look).bad(2, "authentik_token_not_given");
    owner.set.push(("AUTHENTIK_TOKEN", "wrong".to_owned()));
    let said = owner.types(&look).bad(3, "authentik_token_refused");
    assert!(!said.contains("wrong"));
    owner.set.pop();
    owner
        .set
        .push(("AUTHENTIK_TOKEN", "open-sesame".to_owned()));
    let said = owner.types(&look).good();
    assert!(said.contains("Wiki") && said.contains("--into FOLDER"));
    let folder = owner
        .home
        .path()
        .join("from-authentik")
        .display()
        .to_string();
    let into = format!("{look} --into {folder}");
    // Which organization the files are for has to be said too.
    let heard = owner.types(&into);
    assert!(heard.exit == 2 && heard.err.contains("--organization"));
    let into = format!("{into} --organization northwind-dental");
    let said = owner.types(&into).good();
    assert!(said.contains(&format!("hallkeep plan {folder}/groups.toml")));
    assert!(said.contains("End the token in authentik now."));
    owner.types(&into).bad(7, "folder_there");

    let check = format!("import authentik check {authentik}");
    let said = owner.types(&check).good();
    assert!(said.contains("Not here yet, or under another short name: wiki."));
    // Whoever names it asks whether to switch it.
    let said = owner.types(&format!("{check} wiki")).not_yet();
    assert!(said.contains("Not here yet, or under another short name: wiki."));
    for file in ["groups.toml", "app-wiki.toml"] {
        let text = std::fs::read_to_string(format!("{folder}/{file}")).unwrap();
        assert!(!text.contains("its-secret-there") && !text.contains("open-sesame"));
        owner.types(&format!("check {folder}/{file}")).good();
        let plan = owner.types(&format!("plan {folder}/{file} --json")).json();
        let id = plan["id"].as_str().unwrap();
        owner.types(&format!("apply {id}")).good();
    }
    // It says that a file sets this app, and that file changes nothing of the secret.
    let heard = owner.types("app new-secret wiki");
    assert!(heard.exit == 0 && heard.out.contains("hk_app_"));
    // Everybody can open it here as there, and nobody's id is kept.
    let said = owner.types(&check).not_yet();
    assert!(said.contains("wiki: 1 person can open it in both."));
    assert!(said.contains("Do not switch this app.") && said.contains("None is kept"));
    // Read again they are the same, so nothing is there to change.
    for file in ["groups.toml", "app-wiki.toml"] {
        let plan = owner.types(&format!("plan {folder}/{file} --json")).json();
        assert_eq!(plan["changes"], json!([]));
    }

    // Robin leaves there, and Sam comes.
    *people.lock().unwrap() = json!([person(7, "robin", false), person(8, "sam", true)]);
    let answer = owner.types(&format!("{check} wiki --json")).not_yet();
    let answer: Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer["same"], false);
    assert_eq!(answer["disabled_there"], json!(["robin@example.com"]));
    let app = &answer["apps"][0];
    let robin = json!([{ "address": "robin@example.com", "why": "disabled_there" }]);
    assert_eq!(app["only_here"], robin);
    assert_eq!(app["not_members_yet"], json!(["sam@example.com"]));
    let said = owner.types(&check).not_yet();
    assert!(said.contains("hallkeep person end robin@example.com"));
    assert!(said.contains("hallkeep person invite sam@example.com"));
    owner
        .types(&format!("{check} wikki"))
        .bad(5, "app_not_found");
}

/// The command sets, shows and takes away a first and a last name, and says of an app that needs them who
/// here has none.
#[tokio::test]
async fn first_and_last_names_are_set_and_taken_away_with_the_command() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let people = owner.types("person list --json").json();
    let id = people["items"][0]["id"].as_str().unwrap().to_owned();
    owner
        .types("app add crm --redirect https://crm.example.com/back --needs-full-name")
        .good();
    let given = owner.types(&format!("access grant --app crm --person {id}"));
    let said = given.good();
    assert!(said.contains("1 person in this organization"), "{said}");
    assert!(said.contains("hallkeep person change ID"), "{said}");
    let shown = owner.types(&format!("person show {id}")).good();
    let row = |shown: &str, name: &str| {
        let line = shown
            .lines()
            .find_map(|line| line.trim_start().strip_prefix(name));
        line.unwrap_or_else(|| panic!("{shown}")).trim().to_owned()
    };
    assert_eq!(row(&shown, "First name"), "none");
    assert_eq!(row(&shown, "Last name"), "none");

    let change = format!("person change {id}");
    owner
        .types_words(&[
            "person",
            "change",
            &id,
            "--given-name",
            "Robin",
            "--family-name",
            "de la Cruz",
        ])
        .good();
    let shown = owner.types(&format!("person show {id}")).good();
    assert_eq!(row(&shown, "First name"), "Robin");
    assert_eq!(row(&shown, "Last name"), "de la Cruz");
    let app = owner.types("app show crm").good();
    assert!(!app.contains("in this organization"), "{app}");

    // Empty takes one away, and one of the two is not enough.
    owner
        .types_words(&["person", "change", &id, "--family-name", ""])
        .good();
    let person = owner.types(&format!("person show {id} --json")).json();
    assert_eq!(person["given_name"], "Robin");
    assert_eq!(person["family_name"], Value::Null);
    let app = owner.types("app show crm").good();
    assert!(app.contains("1 person in this organization"), "{app}");
    owner.types("app change crm --needs-full-name false").good();
    let app = owner.types("app show crm").good();
    assert!(!app.contains("in this organization"), "{app}");
    owner.types(&change).bad(2, "nothing_to_change");

    // What could not be looked up is said, and is not nobody.
    owner.types("app change crm --needs-full-name true").good();
    let gone = "ALTER TABLE memberships RENAME COLUMN given_name TO gone";
    server.database.run(gone).await;
    let app = owner.types("app show crm").good();
    assert!(app.contains("could not be looked up"), "{app}");
}

/// What stands in a command that is there to be copied is one plain word, and what is none stands beside it.
#[tokio::test]
async fn a_printed_command_has_only_plain_words_in_it() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let role = ["person", "give-role", "robin&sam@example.com", "owner"];
    let said = owner.types_words(&role).bad(7, "owner_by_address");
    let command = "\"hallkeep person show ADDRESS\" with robin&sam@example.com for ADDRESS:";
    assert!(said.contains(command), "{said}");

    let at = |name: &str| owner.home.path().join(name).display().to_string();
    let export = |name: &str| owner.types_words(&["export", &at(name)]).good();
    let said = export("all & more.toml");
    assert!(said.contains("all & more.toml. Planned"), "{said}");
    assert!(said.contains("\"hallkeep plan FILE\""), "{said}");
    let staff = at("staff & co.toml");
    std::fs::write(&staff, "[groups.staff]\ntitle = \"Staff\"\n").unwrap();
    let plan = owner.types_words(&["plan", &staff, "--json"]).json();
    owner
        .types(&format!("apply {}", plan["id"].as_str().unwrap()))
        .good();
    let said = export("whole.toml");
    assert!(said.contains("The file staff & co.toml sets"), "{said}");
    assert!(said.contains("with --takes-over NAME."), "{said}");
}

#[tokio::test]
async fn an_apps_customers_are_made_found_and_named_with_the_command() {
    let mut server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let add = "app add wiki --title Wiki --redirect https://wiki.example.com/callback";
    owner.types(add).good();
    let list = "app customers list wiki";
    let said = owner.types(list).good();
    assert!(said.contains("No organization that was made for the app"));
    // With no mail server the link would have to be handed to the key, which could then be the owner.
    let make = "app customers add wiki --title Lakeside --owner sam@example.com --their-id shop-7";
    owner.types(make).bad(6, "no_mail_server");
    // Nothing listens there, so the letter waits.
    server.mail = Some(9);
    server.start_again();
    let owner = Someone::with(&server.base, &owner.set[1].1);
    let said = owner.types(make).good();
    assert!(said.contains("Lakeside is made, with the id "), "{said}");
    assert!(!said.contains("/invitation/"), "{said}");
    owner.types(make).bad(6, "their_id_taken");
    let found = owner.types("app customers list wiki --their-id shop-7 --json");
    let found = found.json();
    let id = found["items"][0]["id"].as_str().unwrap().to_owned();
    let change = format!("app customers change wiki {id}");
    // What is there is moved only by whoever says which it is, and with a key only once a person says yes.
    let moved = format!("{change} --their-id shop-8");
    owner.types(&moved).bad(6, "their_id_is_another");
    for one in [moved, format!("{change} --no-their-id")] {
        let waits = owner.types(&format!("{one} --in-place-of shop-7"));
        assert_eq!((waits.exit, waits.err.as_str()), (9, ""), "{}", waits.out);
    }
    let said = owner.types("app customers list wiki --their-id shop-7");
    assert!(said.good().contains(&id));
    assert!(owner.types(list).good().contains(&id));

    // The app's own key waits for a person, until one has let the app make its customers.
    let made = owner.types("key create wiki-server --role admin --app wiki");
    let app = Someone::with(&server.base, &key_in(&made.good()));
    let add = |title: &str| {
        let address = format!("{}@example.com", title.to_lowercase());
        format!("app customers add wiki --title {title} --owner {address}")
    };
    let waits = app.types(&add("Harbour"));
    assert_eq!((waits.exit, waits.err.as_str()), (9, ""), "{}", waits.out);
    let asked = owner.types("app customers on wiki");
    assert_eq!(asked.exit, 9, "{}", asked.out);
    let page = support::link_in(&asked.out).unwrap();
    let mut browser = server.browser();
    browser.sign_in("/sign-in", &mut passkey).await;
    let shown = browser.get(&page).await;
    let seen = support::field(&shown.body, "seen");
    let yes = format!("form={}&seen={seen}&answer=yes", shown.form_token());
    assert_eq!(browser.submit(&page, yes).await.status, 303);
    app.types(&add("Corner")).good();
    let off = owner.types("app customers off wiki").good();
    let asks = "The key of Wiki asks a person before it makes a customer of it.";
    assert!(off.contains(asks), "{off}");
    assert_eq!(app.types(&add("Mill")).exit, 9);
}

#[tokio::test]
async fn a_picture_is_set_from_a_file_and_taken_away_again() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    // One white dot.
    let dot = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEUaf2RUs9sEAAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==";
    let file = owner.home.path().join("dot.png");
    let file = file.to_str().unwrap().to_owned();
    std::fs::write(&file, STANDARD.decode(dot).unwrap()).unwrap();
    let said = owner.types_words(&["look", "picture", &file]).good();
    assert!(said.contains("1 by 1"), "{said}");
    let said = owner
        .types_words(&["look", "picture", &file, "--dark"])
        .good();
    assert!(said.contains("Picture for dark"), "{said}");
    let said = owner.types("look remove-picture").good();
    assert!(said.contains("none"), "{said}");
    let long = owner.home.path().join("long.png");
    let long = long.to_str().unwrap().to_owned();
    std::fs::write(&long, vec![0; 600 * 1024]).unwrap();
    owner
        .types_words(&["look", "picture", &long])
        .bad(2, "file_not_read");
    owner
        .types("look picture nowhere.png")
        .bad(2, "file_not_read");
}

/// Ticket 45: a company's own server by SAML is set up with the command, from its metadata, and its certificates come
/// and go. What the metadata says is read before anything is saved.
#[tokio::test]
async fn a_login_by_saml_is_set_up_with_the_command() {
    let server = Server::start().await;
    server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    // In one line between its two, which a PEM file may be.
    let certificate = || {
        let pair = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let named =
            rcgen::CertificateParams::new(vec!["sso.northwind.example".to_owned()]).unwrap();
        let der = STANDARD.encode(named.self_signed(&pair).unwrap().der());
        let lines: Vec<_> = der
            .as_bytes()
            .chunks(64)
            .map(String::from_utf8_lossy)
            .collect();
        format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            lines.join("\n")
        )
    };
    let file = |name: &str, text: &str| {
        let file = owner.home.path().join(name);
        std::fs::write(&file, text).unwrap();
        file.to_str().unwrap().to_owned()
    };
    let (first, next) = (certificate(), certificate());
    let bare: String = first.lines().filter(|one| !one.starts_with('-')).collect();
    let metadata = format!(
        r#"<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="https://sso.northwind.example/metadata"><md:IDPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol"><md:KeyDescriptor use="signing"><ds:KeyInfo xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:X509Data><ds:X509Certificate>{bare}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor><md:SingleSignOnService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect" Location="https://sso.northwind.example/sign-in"/></md:IDPSSODescriptor></md:EntityDescriptor>"#
    );
    let metadata = file("metadata.xml", &metadata);
    let (next, first) = (file("next.pem", &next), file("first.pem", &first));

    let added = owner
        .types("outside-login add saml --title Northwind")
        .good();
    assert!(added.contains("/outside/saml/"), "{added}");
    let listed = owner.types("outside-login list --json").good();
    let listed: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let id = listed["logins"][0]["id"].as_str().unwrap().to_owned();

    let read = owner
        .types_words(&["outside-login", "read", "--file", &metadata])
        .good();
    assert!(
        read.contains("sso.northwind.example your company's?"),
        "{read}"
    );
    let shown = owner.types(&format!("outside-login show {id}")).good();
    assert!(!shown.contains("sso.northwind.example/sign-in"), "{shown}");
    let set = ["outside-login", "set", &id, "--metadata-file", &metadata];
    let set = owner.types_words(&set).good();
    assert!(
        set.contains("https://sso.northwind.example/sign-in"),
        "{set}"
    );

    let fingerprints = || {
        let shown = owner
            .types(&format!("outside-login show {id} --json"))
            .good();
        let shown: serde_json::Value = serde_json::from_str(&shown).unwrap();
        let all = shown["saml"]["certificates"].as_array().unwrap().iter();
        all.map(|one| one["fingerprint"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let [old] = fingerprints().try_into().unwrap();
    // The same metadata takes nothing away, and then there is no reason to say.
    let again = ["outside-login", "set", &id, "--metadata-file", &metadata];
    let why = ["--because", "replaced"];
    owner
        .types_words(&[again.as_slice(), &why].concat())
        .bad(2, "value_wrong");
    owner
        .types_words(&["outside-login", "add-certificate", &id, &next])
        .good();
    assert_eq!(fingerprints().len(), 2);
    // That metadata does not have the new one, which goes with a word alone, on a login that is off too.
    let new = fingerprints().into_iter().find(|one| *one != old).unwrap();
    let refused = owner.types_words(&again).bad(2, "value_missing");
    assert!(refused.contains(&new), "{refused}");
    assert_eq!(fingerprints().len(), 2);
    let taken = owner.types_words(&[again.as_slice(), &why].concat()).good();
    assert!(taken.contains(&format!("Taken away: {new}")), "{taken}");
    assert!(!taken.contains("with that key"), "{taken}");
    assert_eq!(fingerprints(), std::slice::from_ref(&old));
    owner
        .types_words(&["outside-login", "add-certificate", &id, &next])
        .good();
    let take = format!("outside-login remove-certificate {id} AB:CD --because replaced");
    owner.types(&take).bad(2, "value_wrong");
    let take = format!("outside-login remove-certificate {id} {old} --because replaced");
    owner.types(&take).good();
    let left = fingerprints();
    assert!(left.len() == 1 && left[0] != old, "{left:?}");

    // One whose key others may have is not taken again, and its server still names it: the one beside it is taken.
    let leaked = certificate();
    let in_xml: String = leaked.lines().filter(|one| !one.starts_with('-')).collect();
    let of_first = format!(
        "<md:KeyDescriptor use=\"signing\"><ds:KeyInfo xmlns:ds=\"http://www.w3.org/2000/09/xmldsig#\"><ds:X509Data><ds:X509Certificate>{bare}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor>"
    );
    let of_leaked = of_first.replace(&bare, &in_xml);
    let whole = std::fs::read_to_string(&metadata).unwrap();
    let both = file(
        "both.xml",
        &whole.replace(&of_first, &format!("{of_leaked}{of_first}")),
    );
    let alone = file("alone.xml", &whole.replace(&of_first, &of_leaked));
    let leaked_file = file("leaked.pem", &leaked);
    owner
        .types_words(&["outside-login", "add-certificate", &id, &leaked_file])
        .good();
    let leaked = fingerprints()
        .into_iter()
        .find(|one| *one != left[0])
        .unwrap();
    // Another login has it too, and is off.
    owner
        .types("outside-login add saml --title Dentists")
        .good();
    let listed = owner.types("outside-login list --json").good();
    let listed: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let mut logins = listed["logins"].as_array().unwrap().iter();
    let other = logins.find(|one| one["title"] == "Dentists").unwrap();
    let other = other["id"].as_str().unwrap().to_owned();
    owner
        .types_words(&["outside-login", "add-certificate", &other, &leaked_file])
        .good();
    let take = format!("outside-login remove-certificate {id} {leaked} --because key-may-be-known");
    let taken = owner.types(&take).good();
    assert!(
        taken.contains(&format!("outside-login let-in {id}\"")),
        "{taken}"
    );
    assert!(!taken.contains('{'), "{taken}");
    assert!(
        taken.contains(&format!(
            "is still at \"Dentists\" ({leaked}), where nobody"
        )),
        "{taken}"
    );
    let there = format!("remove-certificate {other} {leaked} --because key-may-be-known");
    assert!(taken.contains(&there), "{taken}");
    // There it stays when the metadata that names it is read, and that is said. It goes only when somebody takes it.
    let its = std::fs::read_to_string(&both).unwrap();
    let its = its.replace("northwind.example/metadata", "dentists.example/metadata");
    let its = file("dentists.xml", &its);
    let set_other = ["outside-login", "set", &other, "--metadata-file", &its];
    let said = owner.types_words(&set_other).good();
    assert_eq!(
        said.matches(&format!("Still there: {leaked}.")).count(),
        1,
        "{said}"
    );
    let take = format!("remove-certificate {other} {leaked} --because key-may-be-known\"");
    assert!(said.contains(&take), "{said}");
    assert!(!said.contains("Left out: "), "{said}");
    let shown = owner.types(&format!("outside-login show {other}")).good();
    let marks = "somebody said here that others may have its key";
    assert_eq!(shown.matches(marks).count(), 1, "{shown}");
    assert!(shown.contains(&take), "{shown}");
    let shown = owner
        .types(&format!("outside-login show {other} --json"))
        .good();
    let shown: serde_json::Value = serde_json::from_str(&shown).unwrap();
    let there = shown["saml"]["certificates"].as_array().unwrap();
    assert_eq!(there.len(), 2, "{shown}");
    assert!(
        there.iter().any(|one| one["fingerprint"] == leaked),
        "{shown}"
    );
    let read = owner
        .types_words(&["outside-login", "read", "--file", &both])
        .good();
    assert_eq!(
        read.matches("so no login takes it anew").count(),
        1,
        "{read}"
    );
    let set = [
        "outside-login",
        "set",
        &id,
        "--because",
        "replaced",
        "--metadata-file",
    ];
    let refused = owner.types_words(&[set.as_slice(), &[&alone]].concat());
    refused.bad(2, "value_wrong");
    assert_eq!(fingerprints(), left);
    let set = owner
        .types_words(&[set.as_slice(), &[&both]].concat())
        .good();
    assert!(set.contains(&format!("Left out: {leaked}.")), "{set}");
    assert!(!set.contains("Still there: "), "{set}");
    assert_eq!(fingerprints(), std::slice::from_ref(&old));
    // As it was before, for what follows.
    owner
        .types_words(&["outside-login", "add-certificate", &id, &next])
        .good();
    let take = format!("outside-login remove-certificate {id} {old} --because replaced");
    owner.types(&take).good();
    assert_eq!(fingerprints(), left);

    // Whoever turns it on reads first who set what, and says what they answer for.
    owner
        .types_words(&["outside-login", "add-certificate", &id, &first])
        .good();
    let ready = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT m.organization_id, m.id, r.id FROM memberships m
            JOIN roles r ON r.organization_id = m.organization_id AND r.key = 'owner' LIMIT 1
            ON CONFLICT DO NOTHING;
        UPDATE organizations SET rules = '{{\"methods\": [\"passkey\"], \"second_step\": false}}';
        UPDATE outside_logins SET tried_at = now(), tried_with = '\\x{}', tried_name_is_address = true,
            tried_by = (SELECT membership_id FROM membership_roles mr JOIN roles r ON r.id = mr.role_id
                WHERE r.key = 'owner' LIMIT 1)",
        left[0].replace(':', "")
    );
    server.database.run(ready).await;
    let shown = owner.types(&format!("outside-login show {id}")).good();
    for told in [
        &format!("Certificate {old}\n"),
        "did not sign it: nothing shows that it is that server's",
        "signed it\n",
        "Sign-in address https://sso.northwind.example/sign-in\n",
        "by the agent ",
        "tells people apart by their email address",
        "New, not audited.",
    ] {
        assert!(shown.contains(told), "{told}: {shown}");
    }
    let turns_on = format!("outside-login turn-on {id} --if-version ");
    let typed = shown.split_once(&turns_on).expect(&shown).1;
    let turns_on = turns_on + typed.split('"').next().unwrap();
    let kept = format!("{turns_on} --keep-certificate {old}");
    for (types, code, option) in [
        (
            &turns_on,
            "outside_login_certificate_doubted",
            "--keep-certificate",
        ),
        (
            &kept,
            "outside_login_names_are_addresses",
            "--names-are-addresses",
        ),
    ] {
        let no = owner.types(types);
        assert!(no.err.contains(&format!("[{code}]")), "{}", no.err);
        assert!(no.err.contains(option), "{}", no.err);
    }
    let waits = owner.types(&format!("{kept} --names-are-addresses"));
    assert_eq!(waits.exit, 9, "{}{}", waits.out, waits.err);
    assert!(waits.out.contains("New, not audited."), "{}", waits.out);

    let removed = owner.types(&format!("outside-login remove {id}")).good();
    assert!(removed.contains("with its certificates"), "{removed}");
}

/// Ticket 44: an outside login is set up, looked at, changed and removed with the command. Its secret comes from a
/// file and is printed nowhere, and whoever runs the command is told of commands.
#[tokio::test]
async fn an_outside_login_is_set_up_with_the_command() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    let none = owner.types("outside-login list").good();
    assert!(none.contains("There is no outside login."), "{none}");
    let added = owner
        .types("outside-login add google --only-domain example.com")
        .good();
    for part in [
        "/outside/back/",
        "not given",
        "hallkeep outside-login set ",
        "Whoever has an account that Google manages for example.com.",
    ] {
        assert!(added.contains(part), "{part}: {added}");
    }
    let listed = owner.types("outside-login list --json").good();
    let listed: serde_json::Value = serde_json::from_str(&listed).unwrap();
    let id = listed["logins"][0]["id"].as_str().unwrap().to_owned();

    let file = owner.home.path().join("secret");
    let file = file.to_str().unwrap().to_owned();
    std::fs::write(&file, "a-secret-of-theirs\n").unwrap();
    let set = ["outside-login", "set", &id, "--client-id", "hallkeep"];
    let set = [&set[..], &["--secret-file", &file]].concat();
    let said = owner.types_words(&set).good();
    assert!(!said.contains("a-secret-of-theirs"), "{said}");
    assert!(said.contains("here, and not shown"), "{said}");
    // Trying it has no command: the page is named.
    assert!(said.contains("/outside/try/"), "{said}");

    let set = format!("outside-login set {id}");
    owner.types(&set).bad(2, "nothing_to_change");
    owner
        .types(&format!("{set} --claim department"))
        .bad(2, "value_wrong");
    let wide = owner.types(&format!("{set} --any-domain")).good();
    assert!(wide.contains("Everybody with a Google account."), "{wide}");
    let old = owner.types(&format!("{set} --title Staff --if-version 1"));
    assert_ne!(old.exit, 0);
    assert!(old.err.contains("[version_old]"), "{}", old.err);
    let nowhere = owner.types("outside-login add open-id");
    assert_eq!(nowhere.exit, 2, "{}", nowhere.out);
    assert!(nowhere.err.contains("--issuer"), "{}", nowhere.err);

    // What it says to type is all of it, with the version that was read.
    let shown = owner.types(&format!("outside-login show {id}")).good();
    // Whoever turns it on reads whose word they take: the server, and who set it up.
    let about = |name: &str| {
        let mut lines = shown.lines().map(str::trim_start);
        let line = lines.find_map(|line| line.strip_prefix(name));
        line.map(str::trim).unwrap_or_default().to_owned()
    };
    assert_eq!(about("Server"), "Google", "{shown}");
    assert!(about("Set up by").starts_with("the agent "), "{shown}");
    let turns_on = format!("hallkeep outside-login turn-on {id} --if-version ");
    let typed = shown.split_once(&turns_on).expect(&shown).1;
    let version = typed.split('"').next().unwrap();
    // It was not tried since it was changed, and from a key that is what keeps it off.
    let waits = owner.types(&format!(
        "outside-login turn-on {id} --if-version {version}"
    ));
    assert_eq!(waits.exit, 6, "{}{}", waits.out, waits.err);
    assert!(
        waits.err.contains("[outside_login_not_tried]"),
        "{}",
        waits.err
    );
    server
        .database
        .run(
            r#"UPDATE outside_logins SET tried_at = now();
            UPDATE organizations SET rules = '{"methods": ["passkey"], "second_step": false}'"#
                .to_owned(),
        )
        .await;
    let waits = owner.types(&format!(
        "outside-login turn-on {id} --if-version {version}"
    ));
    // An owner says the yes, also where agents wait for nothing else.
    assert_eq!(waits.exit, 9, "{}{}", waits.out, waits.err);
    assert!(waits.out.contains("/approvals/"), "{}", waits.out);
    assert!(waits.out.contains("leads to \"Google\""), "{}", waits.out);

    let let_in = owner.types(&format!("outside-login let-in {id}")).good();
    assert!(
        let_in.contains("No agent goes on that it let in."),
        "{let_in}"
    );
    owner.types(&format!("outside-login turn-off {id}")).good();
    // Accounts of an app's customers could go with one at Google, so an agent waits for a person.
    let waits = owner.types(&format!("outside-login remove {id}"));
    let read = person_allows(&mut browser, waits).await;
    assert!(read.contains("the customers of an app"), "{read}");
    assert!(
        owner
            .types("outside-login list")
            .good()
            .contains("no outside login")
    );

    // What somebody is known by there, and removing one that was not theirs.
    let none = owner
        .types("outside-login accounts robin@example.com")
        .good();
    assert!(none.contains("no account at another server"), "{none}");
    let person = owner.types("person show robin@example.com --json").good();
    let person: serde_json::Value = serde_json::from_str(&person).unwrap();
    let person = person["id"].as_str().unwrap();
    let account = format!(
        "INSERT INTO outside_people (id, organization_id, person_id, issuer, subject, address, connected_at)
        SELECT gen_random_uuid(), organization_id, person_id, 'https://accounts.google.com', 'x',
            'somebody@example.com', now() FROM memberships WHERE id = '{person}'"
    );
    server.database.run(account).await;
    let accounts = owner
        .types("outside-login accounts robin@example.com --json")
        .good();
    let accounts: serde_json::Value = serde_json::from_str(&accounts).unwrap();
    let account = accounts["accounts"][0]["id"].as_str().unwrap();
    // An agent waits for a person, also here where agents wait for nothing else.
    let waits = owner.types(&format!(
        "outside-login remove-account robin@example.com {account}"
    ));
    assert_eq!(waits.exit, 9, "{}{}", waits.out, waits.err);
    assert!(waits.out.contains("/approvals/"), "{}", waits.out);
}

/// Refusal R40. An app is connected, looked at and said yes to with the command alone. Its token is never an argument,
/// nothing is done by a command that only says what it would do, and a yes by name is to what was read.
#[tokio::test]
async fn the_accounts_in_an_app_are_looked_after_with_the_command_alone() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = ScimApp::start();
    let owner = Someone::with(&server.base, &owner_key(&server).await);
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    owner
        .types("app add notes --title Notes --redirect https://notes.example.com/back")
        .good();
    let grant = "access grant --app notes --person robin@example.com";
    owner.types(grant).good();

    let said = owner.types("provisioning show notes").good();
    assert!(said.contains("does not look after the accounts"), "{said}");
    let connects = "\"hallkeep provisioning connect notes --address ADDRESS\"";
    assert!(said.contains(connects), "{said}");
    for line in [
        "provisioning preview notes",
        "provisioning remove notes",
        "provisioning workspace notes --own",
    ] {
        let said = owner.types(line).bad(6, "app_not_provisioned");
        assert!(said.contains(connects), "{said}");
    }

    let at = &app.address;
    let connect = format!("provisioning connect notes --address {at}");
    // Where nobody can be asked for it, it comes from a file, and never stands in the command.
    owner.types(&connect).bad(2, "token_not_given");
    let said = owner.types(&format!("{connect} --token {TOKEN}"));
    assert_eq!(said.exit, 2, "{}", said.err);
    assert!(!said.err.contains(TOKEN), "{}", said.err);
    let file = |name: &str, holds: &str| {
        let path = owner.home.path().join(name);
        std::fs::write(&path, holds).unwrap();
        path.display().to_string()
    };
    let wrong = file("wrong", "another\n");
    let said = owner
        .types(&format!("{connect} --token-file {wrong}"))
        .bad(7, "request_wrong");
    assert!(
        said.contains("--token-file: The app refuses this token."),
        "{said}"
    );
    // A key of Hallkeep's own is not handed to an app.
    let ours = file("ours", "hk_key_not-for-an-app\n");
    let said = owner
        .types(&format!("{connect} --token-file {ours}"))
        .bad(2, "token_wrong");
    assert!(!said.contains("not-for-an-app"), "{said}");
    let token = file("token", &format!("{TOKEN}\n"));
    let said = owner
        .types(&format!("{connect} --token-file {token}"))
        .good();
    assert!(
        said.contains("Notes is connected, and nothing is done there yet."),
        "{said}"
    );
    assert!(
        said.contains("\"hallkeep provisioning preview notes\""),
        "{said}"
    );
    assert!(!said.contains(TOKEN), "{said}");

    owner
        .types("provisioning change notes")
        .bad(2, "nothing_to_change");
    // A new token says where it goes.
    let another = format!("provisioning change notes --token-file {token}");
    let said = owner.types(&another).bad(2, "address_not_said");
    assert!(
        said.contains(&format!("The one that is kept is {at}.")),
        "{said}"
    );
    owner.types(&format!("{another} --address {at}")).good();
    let said = owner
        .types("provisioning change notes --closing delete")
        .good();
    assert!(said.contains("deletes it, at most"), "{said}");
    let said = owner
        .types("provisioning change notes --closing deactivate --finds-by-address standard")
        .good();
    assert!(said.contains("turns it off"), "{said}");

    let said = owner
        .types("provisioning workspace notes --own")
        .bad(2, "not_sure");
    let says = "Accounts of whoever loses this app here are then turned off or deleted without asking, also if somebody outside this organization uses them.";
    assert!(said.contains(says), "{said}");
    assert!(
        said.contains("\"hallkeep provisioning workspace notes --own --closes 0\""),
        "{said}"
    );
    // A key is an agent's, and whose a workspace is, is a person's word.
    let waits = owner.types("provisioning workspace notes --own --closes 0");
    person_allows(&mut browser, waits).await;
    let said = owner.types("provisioning show notes").good();
    assert!(said.contains("this organization's alone"), "{said}");
    // Where somebody else than an owner has said it, it does not count for accounts of owners, and it is not passed off
    // as said for all. (Here an owner's key said it, so the database takes that away.)
    server
        .database
        .run("UPDATE provisioning SET said_by_owner = false")
        .await;
    let said = owner
        .types("provisioning workspace notes --own")
        .bad(2, "not_sure");
    assert!(
        said.contains("For accounts of owners that does not count"),
        "{said}"
    );
    assert!(
        said.contains("\"hallkeep provisioning waiting notes\""),
        "{said}"
    );
    assert!(
        said.contains("\"hallkeep provisioning workspace notes --own --closes 0\""),
        "{said}"
    );
    let waits = owner.types("provisioning workspace notes --own --closes 0");
    person_allows(&mut browser, waits).await;
    let said = owner.types("provisioning workspace notes --own").good();
    assert!(said.contains("It is said already"), "{said}");
    let said = owner.types("provisioning again notes").good();
    assert!(said.contains("Notes"), "{said}");
    let said = owner.types("provisioning workspace notes --not-own").good();
    assert!(said.contains("not said whose"), "{said}");

    // Robin's account has an address that nobody here knows as theirs, so it is asked about.
    app.has(
        "robin",
        "robin@example.com",
        &["robin@example.com", "office@example.com"],
    );
    app.has("else", "sales@example.com", &["sales@example.com"]);
    owner.types("provisioning lines notes").bad(5, "no_preview");
    let said = owner.types("provisioning preview notes").good();
    assert!(said.contains("Asked about, one by one"), "{said}");
    assert!(said.contains("Of nobody here, and never touched"), "{said}");
    let preview = owner
        .types("provisioning preview notes --last --json")
        .json();
    let id = preview["last"]["id"].as_str().unwrap().to_owned();
    owner.types("provisioning lines notes --json").good();
    let said = owner.types("provisioning lines notes").good();
    assert!(
        said.contains("\"Robin Vega\" <robin@example.com>"),
        "{said}"
    );
    // A key is told nothing that the app says.
    assert!(said.contains("to no key"), "{said}");
    assert!(!said.contains("office@example.com"), "{said}");
    let said = owner
        .types("provisioning lines notes --kind of_nobody")
        .good();
    assert!(said.contains("only counted"), "{said}");

    let deletions = format!("provisioning agree notes --preview {id} --deletions");
    for line in [deletions.clone(), format!("{deletions} --yes")] {
        owner.types(&line).bad(6, "nothing_to_delete");
    }
    assert_eq!(owner.types("provisioning agree notes --yes").exit, 2);
    let said = owner.types("provisioning agree notes").bad(2, "not_sure");
    assert!(said.contains("It does not cover:"), "{said}");
    let yes = format!("provisioning agree notes --preview {id} --yes");
    assert!(said.contains(&format!("\"hallkeep {yes}\"")), "{said}");
    assert!(
        !owner
            .types("provisioning show notes")
            .good()
            .contains("Hallkeep looks after")
    );
    person_allows(&mut browser, owner.types(&yes)).await;
    let said = owner.types(&yes).bad(6, "preview_outdated");
    assert!(
        said.contains("\"hallkeep provisioning preview notes\""),
        "{said}"
    );

    let mut said = String::new();
    for _ in 0..600 {
        said = owner.types("provisioning waiting notes").good();
        if said.contains("Robin Vega") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(said.contains("A yes: The account is theirs"), "{said}");
    let answer = "provisioning answer notes";
    owner
        .types(&format!("{answer} nobody@example.com"))
        .bad(5, "not_waiting");
    owner
        .types(&format!("{answer} robin@example.com --yes"))
        .bad(2, "not_read");
    let said = owner
        .types(&format!("{answer} Robin@example.com"))
        .bad(2, "not_sure");
    let (_, yes) = said.split_once("\"hallkeep ").unwrap();
    let (yes, _) = yes.split_once('"').unwrap();
    assert!(yes.ends_with(" --yes"), "{yes}");
    assert!(!said.contains("office@example.com"), "{said}");
    // Nor does it leave out in silence what it was not told.
    assert!(said.contains("is shown to people, and to no key"), "{said}");
    let waits = "provisioning waiting notes --json";
    assert_eq!(
        owner.types(waits).json()["items"].as_array().unwrap().len(),
        1
    );
    // The person who allows it reads what the key was not told.
    let page = person_allows(&mut browser, owner.types(yes)).await;
    assert!(page.contains("office@example.com"), "{page}");
    assert!(page.contains("(not known as theirs)"), "{page}");

    for _ in 0..600 {
        let is = owner.types("provisioning show notes --json").json();
        if is["known"] == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let said = owner.types("provisioning remove notes").bad(2, "not_sure");
    assert!(said.contains("accounts of 1 person in Notes"), "{said}");
    let said = owner.types("provisioning remove notes --yes").good();
    assert!(
        said.contains("does not look after the accounts in Notes"),
        "{said}"
    );
    assert!(
        said.contains("One App account that was looked after stays as it is"),
        "{said}"
    );
}

/// Says yes to what waits, on the page that the command names.
async fn person_allows(browser: &mut Browser, waits: Heard) -> String {
    assert_eq!((waits.exit, waits.err.as_str()), (9, ""), "{}", waits.out);
    let page = support::link_in(&waits.out).unwrap();
    let form = browser.get(&page).await;
    let sent = format!(
        "form={}&seen={}&answer=yes",
        form.form_token(),
        support::field(&form.body, "seen")
    );
    assert_eq!(browser.submit(&page, sent).await.status, 303);
    form.body
}
