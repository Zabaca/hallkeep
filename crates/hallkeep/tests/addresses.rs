//! An email address is the same however its domain is typed, and never looks like somebody else's: at every
//! way in, against the running program (refusal R31).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;
#[path = "../src/mail/test_server.rs"]
mod test_server;

use std::process::Command;
use std::time::Duration;

use serde_json::{Value, json};
use support::{Browser, ISSUER, Page, Passkey, SESSION, Server, link_in, run};
use test_server::{Answers, Security, TestServer};
use tokio::time::sleep;

const HERE: &str = "/api/v1/organizations/northwind-dental";
const PASSWORD: &str = "seven green boats";
/// As the owner types it, in two ways, and as it is kept.
const TYPED: &str = "robin@m\u{fc}ller.example";
const SHOUTED: &str = "Robin@MU\u{308}LLER.example";
const KEPT: &str = "robin@xn--mller-kva.example";
/// The first letter of the domain is a Cyrillic one.
const LIKE_SAMS: &str = "sam@\u{435}xample.com";
const NOT_SAMS: &str = "sam@xn--xample-2of.com";
/// The second letter is one.
const NOT_PLAIN: &str = "s\u{430}m@example.com";
const SAYS: &str = "looks like \"a\"";

struct Place {
    server: Server,
    mail: TestServer,
    owner: Browser,
}

impl Place {
    /// Set up by somebody whose domain is of another alphabet, who typed it as people do.
    async fn new() -> Self {
        let mail = TestServer::start(Security::None, Answers::default()).await;
        let server = Server::start_with(Some(mail.port)).await;
        let mut owner = server.browser();
        let mut typed = support::owner();
        let link = server.setup_link();
        typed["address"] = json!(NOT_PLAIN);
        let form = owner.get(&link).await.form_token();
        let sent = json!({ "form": form, "data": typed });
        let refused = owner.post(&format!("{link}/start"), &sent).await;
        assert_eq!(refused.code(), "fields_wrong");
        assert!(message(&refused).contains(SAYS), "{}", refused.body);
        typed["address"] = json!(TYPED);
        let done = owner.make(&link, typed, &mut Passkey::new()).await;
        assert_eq!(done.status, 200, "{}", done.body);
        Self {
            server,
            mail,
            owner,
        }
    }

    async fn value(&self, sql: &str) -> String {
        self.server.database.value(sql).await
    }

    async fn letter(&self, to: &str) -> String {
        for _ in 0..1000 {
            let mut letters = self.mail.letters().into_iter();
            if let Some(letter) = letters.find(|letter| letter.to == to) {
                return letter.text;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("no letter came to {to}");
    }

    /// The command, as an agent of the owner types it somewhere else.
    fn types(&self, words: &[&str]) -> (bool, String) {
        let made = run(&self.server.database, &["key", "create", "--owner"]).1;
        let key = made.lines().map(str::trim);
        let key = key.into_iter().find(|line| line.starts_with("hk_key_"));
        let home = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let done = Command::new(env!("CARGO_BIN_EXE_hallkeep"))
            .args(words)
            .env_clear()
            .env("HOME", home.path())
            .env("HALLKEEP_SERVER", &self.server.base)
            .env("HALLKEEP_KEY", key.unwrap())
            .output()
            .unwrap();
        let said = [done.stdout, done.stderr].concat();
        (done.status.success(), String::from_utf8(said).unwrap())
    }
}

/// What an answer says of the first field that is wrong.
fn message(page: &Page) -> String {
    page.json()["fields"][0]["message"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// What the API says is wrong, with what to do about it.
fn told(page: &Page) -> String {
    assert_eq!(page.status, 422, "{}", page.body);
    page.body.replace("\\\"", "\"")
}

#[tokio::test]
async fn in_the_api_an_address_never_looks_like_another() {
    let mut place = Place::new().await;
    let owner = &mut place.owner;
    let (invitations, people) = (format!("{HERE}/invitations"), format!("{HERE}/people"));
    let invited = |address: &str| json!({ "address": address, "send": false });
    let made = owner.post(&invitations, &invited(LIKE_SAMS)).await;
    assert_eq!(made.status, 201, "{}", made.body);
    assert_eq!(made.json()["address"], NOT_SAMS);
    assert!(!made.body.contains('\u{435}'), "{}", made.body);
    // Typed another way it is the same one, and Sam's is not.
    let again = owner.post(&invitations, &invited(NOT_SAMS)).await;
    assert_eq!(again.code(), "already_invited");
    let sams = owner.post(&invitations, &invited("sam@example.com")).await;
    assert_eq!(sams.status, 201, "{}", sams.body);
    for (typed, kept) in [
        (LIKE_SAMS, NOT_SAMS),
        ("SAM@example.com", "sam@example.com"),
    ] {
        let list = owner
            .get(&asked(&invitations, "address", typed))
            .await
            .json();
        let found: Vec<_> = list["items"].as_array().unwrap().iter().collect();
        assert_eq!(found.len(), 1, "{list}");
        assert_eq!(found[0]["address"], kept);
    }
    for (what, typed) in [
        ("address", TYPED),
        ("address", SHOUTED),
        ("search", TYPED),
        ("search", "robin"),
        ("search", "m\u{fc}ller.example"),
        ("search", "Robin @M\u{dc}LLER"),
        ("search", "xn--mller"),
    ] {
        let list = owner.get(&asked(&people, what, typed)).await.json();
        assert_eq!(list["items"][0]["address"], KEPT, "{typed} {list}");
    }

    let id = owner.get(&people).await.json()["items"][0]["id"].clone();
    let robin = format!("{people}/{}", id.as_str().unwrap());
    // A name is no address, and is found as it is.
    let named = owner
        .patch(&robin, &json!({ "name": "Zo\u{eb} Vega" }))
        .await;
    assert_eq!(named.status, 200, "{}", named.body);
    for (typed, found) in [
        ("zo\u{eb}", 1),
        ("zo\u{eb} m\u{fc}ller", 1),
        ("m\u{fc}nster", 0),
    ] {
        let list = owner.get(&asked(&people, "search", typed)).await.json();
        assert_eq!(list["items"].as_array().unwrap().len(), found, "{typed}");
    }
    // One of each kind: a name with a mark and a plain address, a plain one of each, and an address of
    // another alphabet. Each is found by what is typed, and the number is of all that are found.
    let more = "WITH one (id, name, address) AS (VALUES
            (uuidv7(), 'E\u{301}va Lind', 'eva@example.com'),
            (uuidv7(), 'Tom Lind', 'tom@example.com'),
            (uuidv7(), 'Ada Holm', 'ada@xn--mller-kva.example')),
        made AS (INSERT INTO people (id, name) SELECT id, name FROM one)
        INSERT INTO memberships (id, organization_id, person_id, name, address)
        SELECT uuidv7(), o.id, one.id, one.name, one.address FROM one, organizations o";
    place.server.database.run(more).await;
    for (typed, found) in [
        ("eva", &["eva@example.com"][..]),
        ("\u{c9}VA lind", &["eva@example.com"]),
        ("lind", &["eva@example.com", "tom@example.com"]),
        ("tom@example.com", &["tom@example.com"]),
        ("example.com", &["eva@example.com", "tom@example.com"]),
        ("ada@m\u{fc}ller.example", &["ada@xn--mller-kva.example"]),
        ("m\u{fc}ller", &["ada@xn--mller-kva.example", KEPT]),
        ("xn--mller", &["ada@xn--mller-kva.example", KEPT]),
        ("holm m\u{fc}ller.example", &["ada@xn--mller-kva.example"]),
        ("eva m\u{fc}ller", &[]),
    ] {
        let search = asked(&people, "search", typed);
        let list = owner.get(&search).await.json();
        let items = list["items"].as_array().unwrap().iter();
        let shown: Vec<_> = items.map(|one| one["address"].as_str().unwrap()).collect();
        assert_eq!(
            (&shown[..], &list["total"]),
            (found, &json!(found.len())),
            "{typed}"
        );
        let first = owner.get(&format!("{search}&limit=1")).await.json();
        assert_eq!(first["total"], found.len(), "{typed}");
    }
    let changed = owner.patch(&robin, &json!({ "address": LIKE_SAMS })).await;
    assert_eq!(changed.json()["address"], NOT_SAMS, "{}", changed.body);
    let mail = json!({ "address": NOT_PLAIN });
    for refused in [
        owner.post(&invitations, &invited(NOT_PLAIN)).await,
        owner.patch(&robin, &mail).await,
        owner.post(&format!("{HERE}/mail/test"), &mail).await,
    ] {
        assert!(told(&refused).contains(SAYS), "{}", refused.body);
    }
    for list in [&people, &invitations] {
        let refused = owner.get(&asked(list, "address", NOT_PLAIN)).await;
        assert!(
            refused.body.contains("another alphabet"),
            "{}",
            refused.body
        );
    }
    let written = "SELECT count(*) FROM audit_log WHERE details::text ~ '@[^\" ]*[^[:ascii:]]'";
    assert_eq!(place.value(written).await, "0");
}

/// A path with one thing asked for.
fn asked(path: &str, name: &str, value: &str) -> String {
    let mut url = reqwest::Url::parse(ISSUER).unwrap();
    url.query_pairs_mut().append_pair(name, value);
    format!("{path}?{}", url.query().unwrap())
}

#[tokio::test]
async fn whoever_types_a_command_reads_whose_address_it_is() {
    let place = Place::new().await;
    let (good, said) = place.types(&["person", "show", TYPED]);
    assert!(good && said.contains(KEPT), "{said}");
    let (good, said) = place.types(&["person", "invite", LIKE_SAMS, "--by-hand"]);
    assert!(good && said.contains(NOT_SAMS), "{said}");
    assert!(!said.contains('\u{435}'), "{said}");
    let (good, said) = place.types(&["invitation", "show", LIKE_SAMS]);
    assert!(good && said.contains(NOT_SAMS), "{said}");
    let (good, said) = place.types(&["person", "give-role", LIKE_SAMS, "owner"]);
    assert!(!good && said.contains(NOT_SAMS), "{said}");
    for words in [
        ["person", "show", NOT_PLAIN].as_slice(),
        &["person", "invite", NOT_PLAIN],
        &["person", "give-role", NOT_PLAIN, "admin"],
    ] {
        let (good, said) = place.types(words);
        assert!(!good && said.contains(SAYS), "{said}");
    }

    // At the machine itself.
    let run = |words: &[&str]| run(&place.server.database, words);
    let (good, said) = run(&["vouch", TYPED, "--yes"]);
    assert!(good && said.contains(KEPT), "{said}");
    let (good, said) = run(&["recover-owner", "--address", SHOUTED]);
    assert!(good && said.contains(KEPT), "{said}");
    let (good, said) = run(&["vouch", TYPED, "--take-back"]);
    assert!(good && said.contains(KEPT), "{said}");
    let create = |owner| run(&["organization", "create", "Southwind", "--owner", owner]);
    for (good, said) in [
        run(&["vouch", NOT_PLAIN, "--yes"]),
        run(&["vouch", NOT_PLAIN, "--take-back"]),
        run(&["recover-owner", "--address", NOT_PLAIN]),
        run(&["test-mail", NOT_PLAIN]),
        create(NOT_PLAIN),
    ] {
        assert!(!good && said.contains(SAYS), "{said}");
        assert!(said.contains("[value_wrong]"), "{said}");
    }
    let (good, said) = create(LIKE_SAMS);
    assert!(good && said.contains(NOT_SAMS), "{said}");
    let mut browser = place.server.browser();
    let page = browser.get(&link_in(&said).unwrap()).await;
    assert!(page.body.contains(NOT_SAMS), "{}", page.body);
}

#[tokio::test]
async fn a_file_names_the_same_people_as_everything_else() {
    let mut place = Place::new().await;
    let plans = format!("{HERE}/plans");
    let file = |text: &str| json!({ "file": "a.toml", "text": text });
    let group = |who: &str| format!("[groups.staff]\nmembers = [\"{who}\"]\n");
    let refused = place.owner.post(&plans, &file(&group(NOT_PLAIN))).await;
    assert!(
        refused.body.replace('\\', "").contains(SAYS),
        "{}",
        refused.body
    );
    let twice = group(&format!("{TYPED}\", \"{KEPT}"));
    let refused = place.owner.post(&plans, &file(&twice)).await;
    assert_eq!(refused.code(), "file_wrong", "{}", refused.body);
    // It is a plain address and nobody's here, so it says so.
    let nobody = place.owner.post(&plans, &file(&group(LIKE_SAMS))).await;
    assert!(nobody.body.contains("person_not_found"), "{}", nobody.body);

    let plan = place.owner.post(&plans, &file(&group(TYPED))).await;
    assert_eq!(plan.status, 200, "{}", plan.body);
    let apply = format!("{plans}/{}/apply", plan.json()["id"].as_str().unwrap());
    let applied = place.owner.post(&apply, &json!({})).await;
    assert_eq!(applied.status, 200, "{}", applied.body);
    let (good, exported) = place.types(&["export"]);
    assert!(
        good && exported.contains(&format!("\"{KEPT}\"")),
        "{exported}"
    );
    assert!(exported.is_ascii(), "{exported}");
}

/// Each way to sign in or to get back in finds the person, and asks nothing about a letter that no address
/// here can have.
#[tokio::test]
async fn whoever_signs_in_types_their_address_as_they_are_used_to() {
    let mut place = Place::new().await;
    let shown = "UPDATE person_emails SET verified_at = now();
        UPDATE organizations SET rules = '{\"methods\":[\"passkey\",\"password\",\"email_code\"],\"second_step\":false}'";
    place.server.database.run(shown).await;
    let set = [("password", PASSWORD)];
    let done = place.owner.fill_in("/ways-in/password", &set).await;
    assert_eq!(done.onward(), "/ways-in?said=password-set");
    for typed in [TYPED, SHOUTED, KEPT] {
        let mut browser = place.server.browser();
        let sent = [("address", typed), ("password", PASSWORD)];
        let done = browser.fill_in("/sign-in/password", &sent).await;
        assert_eq!(done.onward(), "/", "{typed}");
        assert!(browser.cookies.contains_key(SESSION));
    }
    let mut browser = place.server.browser();
    let next = browser
        .fill_in("/sign-in/code", &[("address", TYPED)])
        .await;
    assert!(next.onward().starts_with("/sign-in/code/"));
    let letter = place.letter(KEPT).await;
    assert!(letter.lines().any(|line| {
        let line = line.trim();
        line.len() == 6 && line.bytes().all(|byte| byte.is_ascii_digit())
    }));
    let next = browser.fill_in("/recover", &[("address", SHOUTED)]).await;
    assert_eq!(next.onward(), "/recover/asked");
    for _ in 0..1000 {
        if place.mail.letters().len() > 1 {
            break;
        }
        sleep(Duration::from_millis(20)).await;
    }
    let letters = place.mail.letters();
    let recovers = |letter: &test_server::Letter| letter.text.contains("/recover/");
    assert!(
        letters
            .iter()
            .any(|letter| letter.to == KEPT && recovers(letter))
    );

    for path in ["/sign-in/password", "/sign-in/code", "/recover"] {
        let sent = [("address", NOT_PLAIN), ("password", PASSWORD)];
        let page = browser.fill_in(path, &sent).await;
        assert_eq!(page.status, 422, "{path}");
        let body = page.body.replace("&#34;", "\"").replace("&quot;", "\"");
        assert!(body.contains(SAYS), "{body}");
    }
    let tries: Value = json!(place.value("SELECT count(*) FROM email_codes").await);
    assert_eq!(tries, "1");
}
