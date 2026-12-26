//! From an invitation to someone signed in, against the running program, and everybody who is not let in
//! by one.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

#[path = "../src/mail/test_server.rs"]
mod mail_server;
mod support;

use std::time::Duration;

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_store::testing::until;
use mail_server::{Answers, HANGS_UP, REFUSED, Security, TestServer, UNKNOWN};
use reqwest::Url;
use serde_json::{Value, json};
use support::{
    Browser, ISSUER, Page, Passkey, SCRIPT_LOST, SESSION, Server, altered, link_in, run, text,
};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::task::JoinSet;

const HERE: &str = "/api/v1/organizations/northwind-dental";
const SAM: &str = "sam@example.com";

/// Invites somebody by hand, as the owner does in the console, and gives the link.
async fn invite(owner: &mut Browser, body: Value) -> String {
    let mut body = body;
    body["send"] = json!(false);
    let made = owner.post(&format!("{HERE}/invitations"), &body).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = made.json()["link"].as_str().unwrap().to_owned();
    link.strip_prefix(ISSUER).unwrap().to_owned()
}

fn called(name: &str) -> Value {
    json!({ "name": name })
}

/// The value of a hidden field on a page.
fn hidden(page: &Page, name: &str) -> String {
    let start = format!("name=\"{name}\" value=\"");
    let (_, after) = page.body.split_once(&start).unwrap();
    after.split_once('"').unwrap().0.to_owned()
}

/// Presses the button that joins, on a page that has it.
async fn press_join(browser: &mut Browser, link: &str, page: &Page) -> Page {
    let (form, session) = (page.form_token(), hidden(page, "session"));
    let body = format!("form={form}&session={session}");
    browser.submit(&format!("{link}/join"), body).await
}

/// Where the forms of a page lead, without the last part.
fn place_of(page: &Page) -> String {
    let (_, after) = page
        .body
        .split_once(&format!("{ISSUER}/invitation/"))
        .unwrap();
    let id = after.split(['/', '"', '?']).next().unwrap();
    format!("/invitation/{id}")
}

/// Everybody who belongs somewhere, as `organization: name roles`.
async fn members(server: &Server) -> String {
    let sql = "SELECT string_agg(o.name || ' ' || m.name, ', ' ORDER BY o.id, m.id)
        FROM memberships m JOIN organizations o ON o.id = m.organization_id WHERE m.ended_at IS NULL";
    server.database.value(sql).await
}

async fn count(server: &Server, table: &str) -> String {
    let sql = format!("SELECT count(*) FROM {table}");
    server.database.value(sql).await
}

/// An app of the first organization, for one of its groups.
struct App {
    client_id: String,
    secret: String,
}

const CALLBACK: &str = "https://wiki.example.com/callback";

impl App {
    async fn add(owner: &mut Browser) -> Self {
        let group = json!({ "name": "staff", "title": "Staff" });
        let group = owner.post(&format!("{HERE}/groups"), &group).await;
        assert_eq!(group.status, 201, "{}", group.body);
        let app = json!({
            "name": "wiki", "title": "Wiki", "oidc": { "redirect_addresses": [CALLBACK] },
        });
        let app = owner.post(&format!("{HERE}/apps"), &app).await;
        assert_eq!(app.status, 201, "{}", app.body);
        let access = json!({ "app": "wiki", "group": "staff" });
        let access = owner.post(&format!("{HERE}/access"), &access).await;
        assert_eq!(access.status, 201, "{}", access.body);
        let settings = &app.json()["settings"];
        let of = |name: &str| settings[name].as_str().unwrap().to_owned();
        Self {
            client_id: of("client_id"),
            secret: of("client_secret"),
        }
    }

    /// Goes there in a browser that is signed in, and gives what the app is told of the person.
    async fn opened_by(&self, browser: &mut Browser) -> Value {
        let verifier = "a".repeat(43);
        let challenge = text(digest(&SHA256, verifier.as_bytes()).as_ref());
        let mut url = Url::parse(ISSUER).unwrap();
        url.query_pairs_mut().extend_pairs([
            ("client_id", self.client_id.as_str()),
            ("redirect_uri", CALLBACK),
            ("response_type", "code"),
            ("scope", "openid profile email groups"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        let asked = format!("/oauth/authorize?{}", url.query().unwrap());
        let answer = browser.get(&asked).await;
        assert_eq!(answer.status, 303, "{}", answer.body);
        let back = Url::parse(answer.header("location")).unwrap();
        assert!(back.as_str().starts_with(CALLBACK), "{back}");
        let code = back.query_pairs().find(|(name, _)| name == "code");
        let code = code.unwrap().1.into_owned();
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", CALLBACK),
            ("client_id", &self.client_id),
            ("client_secret", &self.secret),
            ("code_verifier", &verifier),
        ];
        let tokens = browser.send_form("/oauth/token", &fields).await;
        assert_eq!(tokens.status, 200, "{}", tokens.body);
        let token = tokens.json()["access_token"].as_str().unwrap().to_owned();
        let app = browser.clone();
        let mut app = app.with("authorization", &format!("Bearer {token}"));
        let told = app.get("/oauth/userinfo").await;
        assert_eq!(told.status, 200, "{}", told.body);
        told.json()
    }
}

/// The link in the newest letter, once there are so many.
async fn link_in_letter(mail: &TestServer, letters: usize) -> String {
    for _ in 0..1000 {
        if mail.letters().len() >= letters {
            let letter = mail.letters().pop().unwrap();
            let (_, after) = letter.text.split_once(ISSUER).unwrap();
            let link = after.split_whitespace().next().unwrap();
            return link.to_owned();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no letter came");
}

/// What the ticket is done with.
#[tokio::test]
async fn a_letter_brings_somebody_new_in_and_to_an_app_with_their_address() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let sam = json!({ "address": SAM, "name": "Sam Ito", "groups": ["staff"] });
    let made = owner.post(&format!("{HERE}/invitations"), &sam).await;
    assert_eq!(made.json()["link"], Value::Null);
    let link = link_in_letter(&mail, 1).await;
    assert_eq!(mail.letters()[0].to, SAM);

    let mut browser = server.browser();
    // A mail program looks before anyone does, which uses nothing up.
    for _ in 0..2 {
        let page = browser.get(&link).await;
        for shown in ["Join Northwind Dental", SAM, "value=\"Sam Ito\""] {
            assert!(page.body.contains(shown), "{}", page.body);
        }
    }
    let nameless = json!({ "form": browser.get(&link).await.form_token(), "data": called(" ") });
    let nameless = browser.post(&format!("{link}/start"), &nameless).await;
    assert_eq!(nameless.code(), "fields_wrong");
    let mut passkey = Passkey::new();
    let done = browser
        .make(&link, called("Samira Ito"), &mut passkey)
        .await;
    assert_eq!(done.onward(), "/");
    let claims = app.opened_by(&mut browser).await;
    assert_eq!(
        (
            &claims["email"],
            &claims["email_verified"],
            &claims["groups"]
        ),
        (&json!(SAM), &json!(true), &json!(["staff"]))
    );
    assert_eq!(
        members(&server).await,
        "northwind-dental Robin Vega, northwind-dental Samira Ito"
    );
    let mut elsewhere = server.browser();
    let signed_in = elsewhere.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(signed_in.onward(), "/");

    // To someone who is known now, the letter of another organization says so. Nobody else learns it.
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let (good, said) = run(&server.database, &create);
    assert!(good, "{said}");
    let by_hand = server.browser().get(&link_in(&said).unwrap()).await;
    assert!(by_hand.body.contains("Your name"), "{}", by_hand.body);
}

/// Refusal R12, for an address that is only said to be somebody's.
#[tokio::test]
async fn a_link_that_was_passed_on_proves_no_address_and_the_operators_word_does() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let link = invite(&mut owner, json!({ "address": SAM, "groups": ["staff"] })).await;
    let mut browser = server.browser();
    let mut passkey = Passkey::new();
    let done = browser.make(&link, called("Sam Ito"), &mut passkey).await;
    assert_eq!(done.onward(), "/");
    let claims = app.opened_by(&mut browser).await;
    assert_eq!(claims.get("email"), None, "{claims}");

    let (good, said) = run(&server.database, &["vouch", "nobody@example.com"]);
    assert!(!good && said.contains("[address_not_found]"), "{said}");
    // First it says whose it would be, for whoever types it to see.
    let (good, said) = run(&server.database, &["vouch", "SAM@example.com"]);
    assert!(!good && said.contains("[not_sure]"), "{said}");
    assert!(said.contains("Sam Ito (northwind-dental)"), "{said}");
    assert!(said.contains("accepted an invitation to it"), "{said}");
    assert!(said.contains("able to sign in as them"), "{said}");
    let claims = app.opened_by(&mut browser).await;
    assert_eq!(claims.get("email"), None, "{claims}");
    let (good, said) = run(&server.database, &["vouch", "SAM@example.com", "--yes"]);
    assert!(
        good && said.contains("Sam Ito (northwind-dental)"),
        "{said}"
    );
    let (good, said) = run(&server.database, &["vouch", SAM]);
    assert!(good && said.contains("already"), "{said}");
    let claims = app.opened_by(&mut browser).await;
    assert_eq!(
        (&claims["email"], &claims["email_verified"]),
        (&json!(SAM), &json!(true))
    );
    let back = ["vouch", SAM, "--take-back"];
    let (good, said) = run(&server.database, &back);
    assert!(good && said.contains("Sam Ito"), "{said}");
    let (good, said) = run(&server.database, &back);
    assert!(!good && said.contains("[address_not_found]"), "{said}");
    let claims = app.opened_by(&mut browser).await;
    assert_eq!(claims.get("email"), None, "{claims}");
    let written = "SELECT string_agg(actor || ' ' || kind, ', ' ORDER BY id) FROM audit_log
        WHERE kind LIKE 'address_%'";
    assert_eq!(
        server.database.value(written).await,
        "operator address_vouched, operator address_taken_back"
    );
}

/// Somebody signs in with the address already, and has the letter that says so. They are told before they
/// make a passkey for nothing. Both pages say until when the link works.
#[tokio::test]
async fn whoever_signs_in_already_is_told_before_they_make_a_passkey() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let sam = json!({ "address": SAM });
    owner.post(&format!("{HERE}/invitations"), &sam).await;
    let link = link_in_letter(&mail, 1).await;
    let mut sams = server.browser();
    let done = sams.make(&link, called("Sam"), &mut Passkey::new()).await;
    assert_eq!(done.onward(), "/");

    let create = [
        "organization",
        "create",
        "Southwind",
        "--owner",
        "kim@example.com",
    ];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut kim = server.browser();
    let done = kim.make(&link, called("Kim"), &mut Passkey::new()).await;
    assert_eq!(done.onward(), "/");
    let invitations = "/api/v1/organizations/southwind/invitations";
    let made = kim.post(invitations, &sam).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let until = made.json()["expires_at"].as_str().unwrap().to_owned();
    let until = OffsetDateTime::parse(&until, &Rfc3339).unwrap();
    let until = format!("It works until {}.", hallkeep_core::day_and_time(until));
    let link = link_in_letter(&mail, 2).await;
    let mut browser = server.browser();
    let page = browser.get(&link).await;
    assert!(page.body.contains(&until), "{until} {}", page.body);
    let start = json!({ "form": page.form_token(), "data": called("Sam") });
    let start = browser.post(&format!("{link}/start"), &start).await;
    assert_eq!(start.code(), "signs_in_already");
    let page = sams.get(&link).await;
    assert!(page.body.contains(&until), "{until} {}", page.body);
    assert_eq!(press_join(&mut sams, &link, &page).await.onward(), "/");
}

/// Who presses the button is signed out at that moment. They sign in, and come back to the invitation.
#[tokio::test]
async fn whoever_is_signed_out_while_they_join_comes_back_to_the_invitation() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut passkey = Passkey::new();
    let mut sam = server.browser();
    let done = sam.make(&link, called("Sam"), &mut passkey).await;
    assert_eq!(done.onward(), "/");
    let link = invite(&mut owner, json!({ "address": SAM })).await;
    let page = sam.get(&link).await;
    let session = hidden(&page, "session");

    // Whoever joins waits for the organization, and is signed out by then.
    let ends = format!(
        "BEGIN; SELECT FROM organizations FOR UPDATE; SELECT pg_advisory_xact_lock(11);
        DO $$ BEGIN FOR tries IN 1..1000 LOOP
            PERFORM pg_stat_clear_snapshot();
            EXIT WHEN EXISTS (SELECT FROM pg_stat_activity
                WHERE datname = current_database() AND wait_event_type = 'Lock');
            PERFORM pg_sleep(0.01);
        END LOOP; END $$;
        UPDATE sessions SET revoked_at = now() WHERE id = '{session}'; COMMIT"
    );
    let presses = async {
        let held = "SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid = l.database
            WHERE d.datname = current_database() AND l.locktype = 'advisory'
                AND l.classid = 0 AND l.objid = 11";
        until("the session is being ended", async || {
            server.database.value(held).await != "0"
        })
        .await;
        press_join(&mut sam, &link, &page).await
    };
    let ((), pressed) = tokio::join!(server.database.run(ends), presses);
    let to = pressed.onward();
    assert_ne!(to, "/");
    assert_eq!(members(&server).await.matches("Sam").count(), 1);
    let back = sam.sign_in(&to, &mut passkey).await.onward();
    let page = sam.get(&back).await;
    let joined = press_join(&mut sam, &place_of(&page), &page).await;
    assert_eq!(joined.onward(), "/");
    assert_eq!(members(&server).await.matches("Sam").count(), 2);
}

/// An organization learns from its apps no name or address that somebody has elsewhere, whatever it shows of
/// them and whenever.
#[tokio::test]
async fn an_app_is_told_what_its_organization_shows() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let (private, work) = ("private@example.com", "work@example.com");
    let create = ["organization", "create", "Southwind", "--owner", private];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut browser = server.browser();
    let new = browser
        .make(&link, called("Private Sam"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let new = json!({ "address": work, "name": "Work Sam", "groups": ["staff"] });
    let link = invite(&mut owner, new).await;
    let page = browser.get(&link).await;
    let none = format!(
        "Its apps will see no address until you have shown that <b class=\"address\">{work}</b> is yours."
    );
    assert!(page.body.contains(&none), "{}", page.body);
    assert_eq!(press_join(&mut browser, &link, &page).await.onward(), "/");

    let shown = |told: &Value| (told["name"].clone(), told.get("email").cloned());
    let as_sam = |address: Option<&str>| (json!("Work Sam"), address.map(|address| json!(address)));
    assert_eq!(shown(&app.opened_by(&mut browser).await), as_sam(None));
    // Nor when the one that Southwind shows is theirs, which Northwind never heard of.
    let vouch = |address: &str| {
        let (good, said) = run(&server.database, &["vouch", address, "--yes"]);
        assert!(good, "{said}");
    };
    vouch(private);
    assert_eq!(shown(&app.opened_by(&mut browser).await), as_sam(None));
    vouch(work);
    assert_eq!(
        shown(&app.opened_by(&mut browser).await),
        as_sam(Some(work))
    );

    // An admin shows something else, and is told what comes of it. Nothing says whether it is theirs.
    let people = owner.get(&format!("{HERE}/people")).await.json();
    let mut people = people["items"].as_array().unwrap().iter();
    let sam = people.find(|one| one["address"] == work).unwrap();
    let sam = format!("{HERE}/people/{}", sam["id"].as_str().unwrap());
    let said = |notes: &Value, address: &str| {
        let detail = notes[0]["detail"].as_str().unwrap();
        assert_eq!(notes[0]["code"], "address_to_be_shown");
        detail.replace(address, "it")
    };
    let mut all_said = Vec::new();
    for (address, told) in [("other@example.com", None), (work, Some(work))] {
        let changed = owner.patch(&sam, &json!({ "address": address })).await;
        assert_eq!(changed.status, 200, "{}", changed.body);
        all_said.push(said(&changed.json()["notes"], address));
        assert_eq!(shown(&app.opened_by(&mut browser).await), as_sam(told));
    }
    assert_eq!(all_said[0], all_said[1]);
    let named = owner.patch(&sam, &json!({ "name": "Sam Ito" })).await;
    assert_eq!(named.json()["notes"], json!([]));

    // Whoever has shown it already reads so before they join.
    let create = ["organization", "create", "Eastwind", "--owner", work];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let page = browser.get(&link).await;
    let sees = format!("Its apps will see your address {work}.");
    assert!(page.body.contains(&sees), "{}", page.body);
}

/// Northwind's admin shows a mailbox of their own for Sam, who also owns Southwind.
#[tokio::test]
async fn no_admin_gets_into_another_organization_by_the_operators_word() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut sam = server.browser();
    let new = sam
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let invitation = |address: &str| json!({ "address": address });
    let link = invite(&mut owner, invitation("work@example.com")).await;
    let page = sam.get(&link).await;
    assert_eq!(press_join(&mut sam, &link, &page).await.onward(), "/");
    // Kim belongs to Northwind alone.
    let link = invite(&mut owner, invitation("kim@example.com")).await;
    let mut kim = server.browser();
    let new = kim
        .make(&link, called("Kim Vega"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");

    let person = async |owner: &mut Browser, address: &str| {
        let people = owner.get(&format!("{HERE}/people")).await.json();
        let mut people = people["items"].as_array().unwrap().iter();
        let one = people.find(|one| one["address"] == address).unwrap();
        format!("{HERE}/people/{}", one["id"].as_str().unwrap())
    };
    let theirs = "sam.ito@example.com";
    for address in ["work@example.com", "kim@example.com"] {
        let one = person(&mut owner, address).await;
        let shown = if address.starts_with("kim") {
            "kim.vega@example.com"
        } else {
            theirs
        };
        let changed = owner.patch(&one, &invitation(shown)).await;
        assert_eq!(changed.status, 200, "{}", changed.body);
    }
    let vouch = |address: &str| run(&server.database, &["vouch", address, "--yes"]);
    let (good, said) = vouch(theirs);
    assert!(!good && said.contains("[address_only_shown]"), "{said}");
    assert!(said.contains("shown with it by northwind-dental"), "{said}");
    let verified = "SELECT count(*) FROM person_emails WHERE verified_at IS NOT NULL";
    assert_eq!(server.database.value(verified).await, "0");
    // Of Kim it says where the address comes from.
    let (good, said) = run(&server.database, &["vouch", "kim.vega@example.com"]);
    assert!(
        !good && said.contains("only northwind-dental shows it of them"),
        "{said}"
    );
    let (good, said) = vouch("kim.vega@example.com");
    assert!(good, "{said}");

    // The other way round: Kim, whose address the operator took from Northwind, joins Southwind too.
    let invitations = "/api/v1/organizations/southwind/invitations";
    let new = json!({ "address": "kim@example.com", "send": false });
    let made = sam.post(invitations, &new).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = made.json()["link"].as_str().unwrap().to_owned();
    let link = link.strip_prefix(ISSUER).unwrap().to_owned();
    let page = kim.get(&link).await;
    let loses =
        "<b class=\"address\">kim.vega@example.com</b> will not count as your address any more";
    assert!(page.body.contains(loses), "{}", page.body);
    assert_eq!(server.database.value(verified).await, "1");
    assert_eq!(press_join(&mut kim, &link, &page).await.onward(), "/");
    assert_eq!(server.database.value(verified).await, "0");
    for (who, place) in [(&mut owner, "northwind-dental"), (&mut sam, "southwind")] {
        let log = format!("/api/v1/organizations/{place}/audit-log?kind=address_taken_back");
        let log = who.get(&log).await.json();
        assert_eq!(log["items"].as_array().unwrap().len(), 1, "{log}");
    }

    // The way that the refusal names.
    let one = person(&mut owner, theirs).await;
    let ended = owner.delete(&one).await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    let link = invite(&mut owner, invitation(theirs)).await;
    let page = sam.get(&link).await;
    assert_eq!(press_join(&mut sam, &link, &page).await.onward(), "/");
    let (good, said) = vouch(theirs);
    assert!(good && said.contains("southwind"), "{said}");
    let log = sam.get("/api/v1/organizations/southwind/audit-log").await;
    assert!(log.body.contains("address_vouched"), "{}", log.body);
}

/// Without a mail server: whoever comes back is offered the way that begins their membership again, and
/// whoever takes the other is not at a dead end.
#[tokio::test]
async fn whoever_comes_back_is_asked_to_be_who_they_were() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let sam = || json!({ "address": SAM, "name": "Sam Ito", "groups": ["staff"], "send": false });
    let link = invite(&mut owner, sam()).await;
    let mut sams = server.browser();
    let mut passkey = Passkey::new();
    let done = sams.make(&link, called("Sam Ito"), &mut passkey).await;
    assert_eq!(done.onward(), "/");
    let vouch = ["vouch", SAM, "--yes", "--json"];
    let (good, said) = run(&server.database, &vouch);
    assert!(good, "{said}");
    let said: Value = serde_json::from_str(&said).unwrap();
    let person = json!({ "name": "Sam Ito", "organizations": ["northwind-dental"] });
    let expected = json!({ "address": SAM, "person": person, "counts": true, "changed": true });
    assert_eq!(said, expected);
    let first = app.opened_by(&mut sams).await;

    let leaves = async |owner: &mut Browser| {
        let people = owner.get(&format!("{HERE}/people")).await.json();
        let people = people["items"].as_array().unwrap().clone();
        let is_here = |one: &&Value| one["address"] == SAM && one["ended_at"].is_null();
        let id = people.iter().find(is_here).unwrap()["id"].clone();
        let id = id.as_str().unwrap();
        let ended = owner.delete(&format!("{HERE}/people/{id}")).await;
        assert_eq!(ended.status, 200, "{}", ended.body);
        let made = owner.post(&format!("{HERE}/invitations"), &sam()).await;
        assert_eq!(made.status, 201, "{}", made.body);
        let made = made.json();
        let notes = made["notes"].as_array().unwrap();
        let note = notes.iter().find(|note| note["code"] == "begins_again");
        let note = note.unwrap()["detail"].as_str().unwrap();
        assert!(note.starts_with("\"Sam Ito\" belonged here"), "{note}");
        let link = made["link"].as_str().unwrap();
        link.strip_prefix(ISSUER).unwrap().to_owned()
    };
    let link = leaves(&mut owner).await;
    let mut browser = server.browser();
    let page = browser.get(&link).await;
    let at = |text: &str| {
        page.body
            .find(text)
            .unwrap_or_else(|| panic!("{}", page.body))
    };
    assert!(at("Sign in to join") < at("I cannot sign in that way any more"));
    assert!(at("I cannot sign in that way any more") < at("Make your passkey"));
    let sign_in = format!("form={}", page.form_token());
    let to = browser.submit(&format!("{link}/sign-in"), sign_in).await;
    let back = browser.sign_in(&to.onward(), &mut passkey).await.onward();
    let page = browser.get(&back).await;
    let joined = press_join(&mut browser, &place_of(&page), &page).await;
    assert_eq!(joined.onward(), "/");
    let again = app.opened_by(&mut browser).await;
    assert_eq!(
        (&again["sub"], &again["email"]),
        (&first["sub"], &json!(SAM))
    );

    // The next time their passkey is lost.
    let link = leaves(&mut owner).await;
    let mut browser = server.browser();
    let new = browser
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    assert_eq!(app.opened_by(&mut browser).await.get("email"), None);
    let (good, said) = run(&server.database, &vouch);
    let refused: Value = serde_json::from_str(&said).unwrap();
    assert!(!good && refused["code"] == "address_taken", "{said}");
    let fix = refused["fix"].as_str().unwrap();
    assert!(
        fix.contains("hallkeep vouch sam@example.com --take-back"),
        "{fix}"
    );
    let (good, said) = run(&server.database, &["vouch", SAM, "--take-back", "--json"]);
    let said: Value = serde_json::from_str(&said).unwrap();
    assert!(good && said["counts"] == false, "{said}");
    let (good, said) = run(&server.database, &vouch);
    assert!(good, "{said}");
    let told = app.opened_by(&mut browser).await;
    assert_eq!(told["email"], SAM);
    assert_ne!(told["sub"], first["sub"]);

    // Of an address that is known elsewhere only, nothing is said.
    let elsewhere = "kim@example.com";
    let create = ["organization", "create", "Southwind", "--owner", elsewhere];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let kim = server
        .browser()
        .make(&link, called("Kim"), &mut Passkey::new())
        .await;
    assert_eq!(kim.onward(), "/");
    let kim = json!({ "address": elsewhere, "send": false });
    let made = owner.post(&format!("{HERE}/invitations"), &kim).await;
    assert!(!made.body.contains("begins_again"), "{}", made.body);
}

/// Waits until an invitation says this.
async fn says(owner: &mut Browser, id: &str, what: &str) -> Value {
    let mut body = String::new();
    for _ in 0..600 {
        let one = owner.get(&format!("{HERE}/invitations/{id}")).await;
        if one.body.contains(what) {
            return one.json();
        }
        body = one.body;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{body}");
}

/// The mail server is given each letter, and hangs up before it says that it took it.
#[tokio::test]
async fn a_letter_that_may_have_arrived_is_not_sent_every_few_minutes() {
    let answers = Answers {
        letter: HANGS_UP,
        ..Answers::default()
    };
    let mail = TestServer::start(Security::None, answers).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let made = owner
        .post(&format!("{HERE}/invitations"), &json!({ "address": SAM }))
        .await;
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let one = says(&mut owner, &id, "it may have arrived").await;
    assert_eq!(one["letter"]["state"], "waiting");
    let waits =
        "SELECT (next_at - now()) > interval '110 minutes' FROM jobs WHERE kind = 'send_mail'";
    assert_eq!(server.database.value(waits).await, "true");
    // The next one goes out all the same.
    mail.answer(Answers::default());
    let kim = json!({ "address": "kim@example.com" });
    owner.post(&format!("{HERE}/invitations"), &kim).await;
    link_in_letter(&mail, 1).await;
    assert_eq!(mail.given(), 2);
    let due = "UPDATE jobs SET next_at = now() WHERE done_at IS NULL AND kind = 'send_mail'";
    server.database.run(due).await;
    let one = says(&mut owner, &id, "\"sent\"").await;
    assert_eq!(one["letter"]["why"], Value::Null);
    assert_eq!(mail.given(), 3);
}

/// Whoever invited lost the right to before the letter went out.
#[tokio::test]
async fn a_letter_with_a_link_that_does_not_work_is_not_sent() {
    let busy = Answers {
        greeting: "421 later",
        ..Answers::default()
    };
    let mail = TestServer::start(Security::None, busy).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let key = json!({ "agent": "nightly", "role": "admin", "expires_in_days": 1 });
    let key = owner.post(&format!("{HERE}/keys"), &key).await;
    assert_eq!(key.status, 201, "{}", key.body);
    let key = key.json();
    let secret = key["secret"].as_str().unwrap();
    let mut agent = server
        .browser()
        .with("authorization", &format!("Bearer {secret}"));
    let mut ids = Vec::new();
    for address in [SAM, "kim@example.com"] {
        let made = agent
            .post(
                &format!("{HERE}/invitations"),
                &json!({ "address": address }),
            )
            .await;
        assert_eq!(made.status, 201, "{}", made.body);
        ids.push(made.json()["id"].as_str().unwrap().to_owned());
        // The second waits behind the first from the start, so none is on its way when the server is well.
        let wrong = "Something is wrong with the mail server";
        let one = says(&mut owner, &ids[0], wrong).await;
        assert_eq!((&one["state"], &one["why"]), (&json!("open"), &Value::Null));
    }
    let ended = owner
        .delete(&format!("{HERE}/keys/{}", key["id"].as_str().unwrap()))
        .await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    mail.answer(Answers::default());
    let due = "DELETE FROM silent_lines; UPDATE jobs SET next_at = now() WHERE done_at IS NULL";
    server.database.run(due).await;
    for id in &ids {
        let one = says(&mut owner, id, "so the letter with the link was not sent").await;
        assert_eq!(
            (&one["state"], &one["letter"]["state"]),
            (&json!("suspended"), &json!("not_sent"))
        );
        let why = one["why"].as_str().unwrap();
        assert!(why.contains("Send the invitation again"), "{why}");
    }
    assert_eq!(mail.given(), 0);
    let again = format!("{HERE}/invitations/{}/send-again", ids[0]);
    let again = owner.post(&again, &json!({})).await;
    assert_eq!(again.status, 200, "{}", again.body);
    link_in_letter(&mail, 1).await;
    assert!(
        mail.letters()[0]
            .text
            .contains("Robin Vega invites you to join Northwind Dental.")
    );
}

/// What goes through the installation's mail server is counted, whatever an admin does with a server of
/// their own.
#[tokio::test]
async fn a_letter_for_a_server_that_was_removed_goes_no_other_way() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    // Nobody listens there. With a login of its own the organization can send as many as it likes.
    let own = json!({
        "host": "127.0.0.1", "port": 2525, "sender": "a@example.com",
        "login": "northwind", "password": "correct-horse-battery",
    });
    let mut last: Option<String> = None;
    for _ in 1..=7 {
        let set = owner.patch(&format!("{HERE}/mail"), &own).await;
        assert_eq!(set.status, 200, "{}", set.body);
        let much = json!({ "address": "much@example.com" });
        let made = match &last {
            None => owner.post(&format!("{HERE}/invitations"), &much).await,
            Some(id) => {
                let again = format!("{HERE}/invitations/{id}/send-again");
                owner.post(&again, &json!({})).await
            }
        };
        assert!(made.status < 300, "{}", made.body);
        let id = made.json()["id"].as_str().unwrap().to_owned();
        let removed = owner.delete(&format!("{HERE}/mail")).await;
        assert!(removed.status < 300, "{}", removed.body);
        let one = owner.get(&format!("{HERE}/invitations/{id}")).await;
        assert!(
            one.body.contains("Send the invitation again"),
            "{}",
            one.body
        );
        last = Some(id);
    }
    // Nor one that was made in the moment before they were removed, and is found after.
    owner.patch(&format!("{HERE}/mail"), &own).await;
    let late = json!({ "address": "late@example.com" });
    let late = owner.post(&format!("{HERE}/invitations"), &late).await;
    assert_eq!(late.status, 201, "{}", late.body);
    let found = "DELETE FROM mail_settings; DELETE FROM silent_lines;
        UPDATE jobs SET next_at = now() WHERE done_at IS NULL";
    server.database.run(found).await;
    let late = late.json()["id"].as_str().unwrap().to_owned();
    let late = format!("{HERE}/invitations/{late}");
    let mut said = String::new();
    for _ in 0..600 {
        said = owner.get(&late).await.body;
        if said.contains("Send the invitation again") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(said.contains("Send the invitation again"), "{said}");
    assert_eq!(mail.letters().len(), 0);
    // Sent again it goes through the installation's, and counts there.
    let mut id = last.unwrap();
    for number in 1..=6 {
        let again = format!("{HERE}/invitations/{id}/send-again");
        let sent = owner.post(&again, &json!({})).await;
        assert_eq!(sent.status < 300, number <= 5, "{number}: {}", sent.body);
        if number <= 5 {
            id = sent.json()["id"].as_str().unwrap().to_owned();
            link_in_letter(&mail, number).await;
        }
    }
    assert_eq!(mail.letters().len(), 5);
}

/// The installation's mail server has many names, and may ask nobody on its own network for a login. So
/// whatever goes without one is counted as if it went through there.
#[tokio::test]
async fn letters_through_a_mail_server_without_a_login_are_counted() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let (mail, invitations) = (format!("{HERE}/mail"), format!("{HERE}/invitations"));
    // Nobody listens there.
    let own =
        json!({ "host": "127.0.0.1", "port": 2525, "security": "none", "sender": "a@example.com" });
    let set = owner.patch(&mail, &own).await;
    assert_eq!(set.status, 200, "{}", set.body);
    for said in [set.json(), owner.get(&mail).await.json()] {
        assert_eq!(said["notes"][0]["code"], "letters_are_counted", "{said}");
        let fix = said["notes"][0]["fix"].as_str().unwrap();
        assert!(fix.contains("HALLKEEP_MAIL_LETTERS_A_DAY"), "{fix}");
    }
    let much = owner
        .post(&invitations, &json!({ "address": "much@example.com" }))
        .await;
    let mut id = much.json()["id"].as_str().unwrap().to_owned();
    for number in 2..=6 {
        let sent = format!("{invitations}/{id}/send-again");
        let sent = owner.post(&sent, &json!({})).await;
        assert_eq!(sent.status < 300, number <= 5, "{number}: {}", sent.body);
        if number <= 5 {
            id = sent.json()["id"].as_str().unwrap().to_owned();
        } else {
            assert_eq!(sent.json()["code"], "too_many_letters");
        }
    }
    // With a login there is no such limit, for as long as there is one.
    let login = json!({
        "login": "northwind", "password": "correct-horse-battery", "security": "tls",
    });
    let set = owner.patch(&mail, &login).await;
    assert_eq!(set.json()["notes"], json!([]), "{}", set.body);
    let sent = format!("{invitations}/{id}/send-again");
    let sent = owner.post(&sent, &json!({})).await;
    assert_eq!(sent.status, 200, "{}", sent.body);
    let id = sent.json()["id"].as_str().unwrap().to_owned();
    let none = owner.patch(&mail, &json!({ "login": null })).await;
    assert_eq!(none.status, 200, "{}", none.body);
    let due = "DELETE FROM silent_lines; UPDATE jobs SET next_at = now() WHERE done_at IS NULL";
    server.database.run(due).await;
    let one = says(&mut owner, &id, "was taken out before this letter went out").await;
    assert_eq!(one["letter"]["state"], "not_sent");
}

/// Some mail servers refuse one address in the words that others use for whoever sends.
#[tokio::test]
async fn a_letter_waits_behind_none_that_is_refused() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let invitations = format!("{HERE}/invitations");
    for number in 0..12 {
        let refused = json!({ "address": format!("n{number}{REFUSED}") });
        let made = owner.post(&invitations, &refused).await;
        assert_eq!(made.status, 201, "{}", made.body);
    }
    let made = owner.post(&invitations, &json!({ "address": SAM })).await;
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let asked = std::time::Instant::now();
    link_in_letter(&mail, 1).await;
    assert!(
        asked.elapsed() < Duration::from_secs(8),
        "{:?}",
        asked.elapsed()
    );
    says(&mut owner, &id, "\"sent\"").await;
    // The others go on being tried, each by itself, and not one to a mailbox that is not there.
    let nobody = json!({ "address": format!("robin{UNKNOWN}") });
    let made = owner.post(&invitations, &nobody).await;
    let id = made.json()["id"].as_str().unwrap().to_owned();
    let one = says(&mut owner, &id, "did not take this letter").await;
    assert_eq!(one["letter"]["state"], "not_sent");
    let waiting = "SELECT count(*) FROM jobs WHERE kind = 'send_mail' AND done_at IS NULL";
    assert_eq!(server.database.value(waiting).await, "12");
}

/// Refusal R12: someone who is signed in is asked, and joins as who they are or not at all.
#[tokio::test]
async fn nobody_joins_by_opening_a_link_or_as_someone_else_than_was_shown() {
    let server = Server::start().await;
    let (mut robins, mut robin) = server.set_up().await;
    let link = invite(&mut robins, json!({ "address": SAM })).await;
    let mut sams = server.browser();
    let mut sam = Passkey::new();
    let done = sams.make(&link, called("Sam Ito"), &mut sam).await;
    assert_eq!(done.onward(), "/");

    // Robin belongs there already. Nothing happens, and the link is still good.
    let link = invite(&mut robins, json!({ "address": "kim@example.com" })).await;
    let page = robins.get(&link).await;
    assert_eq!(page.status, 409);
    assert!(page.body.contains("You belong there already"));

    let (good, said) = run(
        &server.database,
        &[
            "organization",
            "create",
            "Southwind",
            "--owner",
            "kim@example.com",
        ],
    );
    assert!(good, "{said}");
    let link = link_in(&said).unwrap();
    let before = members(&server).await;
    let page = sams.get(&link).await;
    for shown in [
        "Join Southwind as Sam Ito?",
        "kim@example.com",
        "You have not joined yet",
    ] {
        assert!(page.body.contains(shown), "{}", page.body);
    }
    assert_eq!(members(&server).await, before);

    // Robin signs in there before the button is pressed that says Sam.
    let robins_session = robins.cookies[SESSION].clone();
    let sams_session = sams.cookies.insert(SESSION.to_owned(), robins_session);
    let changed = press_join(&mut sams, &link, &page).await;
    assert_eq!(changed.status, 409);
    assert!(changed.body.contains("Who is signed in here has changed"));
    assert_eq!(members(&server).await, before);
    sams.cookies
        .insert(SESSION.to_owned(), sams_session.unwrap());

    // Neither does a page of another site press it, nor one that was made for another browser.
    let body = format!(
        "form={}&session={}",
        page.form_token(),
        hidden(&page, "session")
    );
    let join = format!("{link}/join");
    let elsewhere = sams.send_form(&join, &[("form", "x")]).await;
    assert_eq!(elsewhere.status, 403);
    assert_eq!(robins.submit(&join, body).await.status, 403);
    assert_eq!(members(&server).await, before);

    // Somebody new can use the link in a browser where Sam is signed in, by saying so.
    let new = sams.get(&format!("{link}?new")).await;
    assert!(new.body.contains("Your name"));
    // And whoever signs in here already can do that first, as whoever they are.
    let sign_in = format!("form={}", page.form_token());
    let to = sams
        .submit(&format!("{link}/sign-in"), sign_in)
        .await
        .onward();
    assert!(to.starts_with("/sign-in?request="), "{to}");
    let back = sams.sign_in(&to, &mut robin).await.onward();
    assert!(back.starts_with("/invitation?request="), "{back}");
    assert!(!back.contains("hk_invite"));
    let page = sams.get(&back).await;
    assert!(page.body.contains("Join Southwind as Robin Vega?"));
    // Nobody else goes on with that request.
    let mut other = server.browser();
    assert_eq!(other.get(&back).await.status, 410);
    let joined = press_join(&mut sams, &place_of(&page), &page).await;
    assert_eq!(joined.onward(), "/");
    assert_eq!(count(&server, "people").await, "2");
    assert_eq!(
        members(&server).await,
        format!("{before}, southwind Robin Vega")
    );
}

/// Whoever finds an open browser does not join with it, and a passkey is made where one is needed.
#[tokio::test]
async fn joining_takes_a_sign_in_from_a_moment_ago() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let old = "UPDATE session_proofs SET proven_at = now() - interval '16 minutes'";
    server.database.run(old).await;
    let page = browser.get(&link).await;
    assert!(page.body.contains("Sign in again to join"));
    let to = press_join(&mut browser, &link, &page).await.onward();
    assert!(to.starts_with("/sign-in?request="), "{to}");
    assert_eq!(count(&server, "memberships").await, "1");
    let back = browser.sign_in(&to, &mut passkey).await.onward();
    let page = browser.get(&back).await;
    assert!(page.body.contains("Join as Robin Vega"));
    let place = place_of(&page);
    assert_eq!(press_join(&mut browser, &place, &page).await.onward(), "/");
    assert_eq!(count(&server, "memberships").await, "2");
    let over = press_join(&mut browser, &place, &page).await;
    assert_eq!(over.status, 404);
}

/// Once they belong there they could not make one any more, so it is asked for before.
#[tokio::test]
async fn whoever_has_no_passkey_makes_one_to_join_where_it_takes_one() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    // As someone is who came in with a password.
    server
        .database
        .run("DELETE FROM passkeys; UPDATE organizations SET rules = rules || '{\"methods\": [\"passkey\", \"password\"]}' WHERE name <> 'southwind'")
        .await;
    let page = browser.get(&link).await;
    assert!(page.body.contains("you have none yet"), "{}", page.body);
    let (form, session) = (page.form_token(), hidden(&page, "session"));
    // The button without one leads back to the page that asks for it.
    let to = press_join(&mut browser, &link, &page).await.onward();
    assert_eq!(to, link);
    let sent = json!({ "form": form, "data": { "session": session } });
    let asked = browser.post(&format!("{link}/start"), &sent).await;
    assert_eq!(asked.status, 200, "{}", asked.body);
    assert_eq!(asked.json()["options"]["user"]["displayName"], "Robin Vega");
    let made = passkey.make(&asked.json()["options"]);
    let done = browser.finish(&link, &form, &asked.json(), made).await;
    assert_eq!(done.onward(), "/");
    assert_eq!(count(&server, "people").await, "1");
    assert_eq!(count(&server, "passkeys").await, "1");
    let signed_in = server.browser().sign_in("/sign-in", &mut passkey).await;
    assert_eq!(signed_in.onward(), "/");
}

/// Refusal R30.
#[tokio::test]
async fn a_button_that_lost_its_script_gives_the_invitation_back() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let sam = json!({ "address": SAM, "name": "Sam" });
    let link = invite(&mut owner, sam).await;
    let value = |name: &str| format!(" value=\"{name}\" required");

    let mut sams = server.browser();
    let page = sams.get(&link).await;
    assert!(page.body.contains(&value("Sam")) && !page.body.contains(SCRIPT_LOST));
    for typed in ["Sam Ito", ""] {
        let again = sams.press_without_script(&page, &[("name", typed)]).await;
        assert_eq!(again.status, 200, "{}", again.body);
        assert!(again.body.contains(SCRIPT_LOST));
        assert!(again.body.contains(&value(typed)), "{}", again.body);
        assert!(!again.body.contains(" open>"), "{}", again.body);
    }
    // Somebody new stays that in a browser where someone else is signed in.
    let page = owner.get(&format!("{link}?new")).await;
    let again = owner
        .press_without_script(&page, &[("name", "Sam Ito")])
        .await;
    assert!(again.body.contains(&value("Sam Ito")), "{}", again.body);
    let log = server.logged().await;
    assert!(!log.contains("Sam") && !log.contains("hk_invite"), "{log}");

    // What the button is in for somebody who comes back is closed at first.
    let done = sams
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(done.onward(), "/");
    let place = "SELECT id FROM memberships ORDER BY id DESC LIMIT 1";
    let place = server.database.value(place).await;
    let ended = owner.delete(&format!("{HERE}/people/{place}")).await;
    assert!(ended.status < 300, "{}", ended.body);
    let link = invite(&mut owner, json!({ "address": SAM })).await;
    let mut other = server.browser();
    let page = other.get(&link).await;
    assert!(page.body.contains("I cannot sign in that way any more"));
    assert!(!page.body.contains(" open>"));
    let again = other
        .press_without_script(&page, &[("name", "Sam Ito")])
        .await;
    assert!(again.body.contains(" open>") && again.body.contains(SCRIPT_LOST));

    // Someone who is signed in and makes a passkey to join.
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    server
        .database
        .run("DELETE FROM passkeys; UPDATE organizations SET rules = rules || '{\"methods\": [\"passkey\", \"password\"]}' WHERE name <> 'southwind'")
        .await;
    let page = owner.get(&link).await;
    assert!(page.body.contains("you have none yet"), "{}", page.body);
    let again = owner.press_without_script(&page, &[]).await;
    assert_eq!(again.status, 200, "{}", again.body);
    assert!(again.body.contains("you have none yet") && again.body.contains(SCRIPT_LOST));
    assert_eq!(hidden(&again, "session"), hidden(&page, "session"));
    // The page named somebody else than who is signed in by now.
    let other = "00000000-0000-7000-8000-000000000000";
    let page = Page {
        body: page.body.replace(&hidden(&page, "session"), other),
        ..page
    };
    let changed = owner.press_without_script(&page, &[]).await;
    assert_eq!(changed.status, 409);
    let over = format!("form={}", page.form_token());
    let over = owner.submit("/invitation/x", over).await;
    assert_eq!(over.status, 404);
}

/// Refusal R14, and that the log of the program keeps no link.
#[tokio::test]
async fn a_link_leads_to_the_issuer_and_is_not_logged() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (owner, _) = server.set_up().await;
    let mut hostile = owner
        .with("host", "evil.example.net")
        .with("x-forwarded-host", "evil.example.net")
        .with("forwarded", "host=evil.example.net");
    let sam = json!({ "address": SAM });
    let made = hostile.post(&format!("{HERE}/invitations"), &sam).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = link_in_letter(&mail, 1).await;
    assert!(!mail.letters()[0].text.contains("evil"));
    hostile.cookies.clear();
    let page = hostile.get(&link).await;
    assert!(page.body.contains(SAM) && !page.body.contains("evil"));
    let log = server.logged().await;
    assert!(!log.contains("hk_invite") && !log.contains(SAM), "{log}");
}

/// Refusal R18, and R19 for what is asked when it is accepted. All of them read the same.
#[tokio::test]
async fn a_link_that_is_over_says_so_and_nothing_else() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let mut links = Vec::new();
    for number in 1..=6 {
        let body = json!({ "address": format!("new-{number}@example.com") });
        links.push(invite(&mut owner, body).await);
    }
    let id = "SELECT id FROM invitations WHERE address = ";
    let used = server
        .browser()
        .make(&links[0], called("One"), &mut Passkey::new())
        .await;
    assert_eq!(used.onward(), "/");
    // Begun before it ended, and finished after.
    let mut late = server.browser();
    let (form, asked) = late.start(&links[1], called("Two")).await;
    let made = Passkey::new().make(&asked["options"]);
    let two = server.database.value(format!("{id}'new-2@example.com'"));
    let two = format!("{HERE}/invitations/{}/send-again", two.await);
    let again = owner.post(&two, &json!({ "send": false })).await;
    assert_eq!(again.status, 200, "{}", again.body);
    let finished = late.finish(&links[1], &form, &asked, made).await;
    assert_eq!(finished.code(), "invitation_over");
    for (address, change) in [
        ("new-3", "revoked_at = now()"),
        ("new-4", "expires_at = now() - interval '1 second'"),
    ] {
        let sql = format!(
            "SET session_replication_role = replica;
            UPDATE invitations SET {change} WHERE address = '{address}@example.com'"
        );
        server.database.run(sql).await;
    }
    let other = altered(&links[4]);
    // A step belongs to the link it was made with.
    let mut moved = server.browser();
    let (form, asked) = moved.start(&links[4], called("Five")).await;
    let made = Passkey::new().make(&asked["options"]);
    let step = moved.finish(&links[5], &form, &asked, made).await;
    assert_eq!(step.code(), "passkey_step_over");

    let mut seen = Vec::new();
    for link in [
        &links[0],
        &links[1],
        &links[2],
        &links[3],
        &other,
        "/invitation/x",
    ] {
        let page = server.browser().get(link).await;
        assert_eq!(page.status, 404, "{link}");
        seen.push(page.body);
    }
    assert!(seen[0].contains("ask whoever invited you to send it again"));
    assert!(seen.iter().all(|page| *page == seen[0]));
    assert_eq!(count(&server, "people").await, "2");
}

/// Refusal R18, through the pages.
#[tokio::test]
async fn of_50_who_use_a_link_at_once_one_joins() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let link = invite(&mut owner, json!({ "address": SAM })).await;
    let mut ready = Vec::new();
    for number in 0..50 {
        let mut browser = server.browser();
        let (form, asked) = browser.start(&link, called(&format!("No {number}"))).await;
        let made = Passkey::new().make(&asked["options"]);
        ready.push((browser, form, asked, made));
    }
    let mut all = JoinSet::new();
    for (mut browser, form, asked, made) in ready {
        let link = link.clone();
        all.spawn(async move { browser.finish(&link, &form, &asked, made).await });
    }
    let all = all.join_all().await;
    let joined = all.iter().filter(|page| page.status == 200).count();
    assert_eq!(joined, 1);
    assert_eq!(count(&server, "people").await, "2");
    assert_eq!(count(&server, "passkeys").await, "2");
}

/// The command that makes an organization says the same whoever has the address.
#[tokio::test]
async fn another_organization_is_made_without_a_word_of_whom_hallkeep_knows() {
    let server = Server::start().await;
    let create = |title: &str, owner: &str, more: &[&str]| {
        let words = ["organization", "create", title, "--owner", owner];
        run(&server.database, &[&words, more].concat())
    };
    let (good, said) = create("Southwind", SAM, &[]);
    assert!(!good && said.contains("[not_set_up]"), "{said}");
    server.set_up().await;
    let mut seen = Vec::new();
    for owner in ["robin@example.com", "zelda@example.com"] {
        let (good, said) = create("Southwind", owner, &["--name", &owner[..5]]);
        assert!(good, "{said}");
        let link = link_in(&said).unwrap();
        let page = server.browser().get(&link).await;
        let form = page.form_token();
        let (_, until) = page.body.split_once("It works until ").unwrap();
        let (until, _) = until.split_once('.').unwrap();
        let same = |text: &str| {
            let text = text.replace(&link, "LINK").replace(&form, "FORM");
            // The second is a moment later.
            let text = text.replace(until, "UNTIL");
            text.replace(owner, "OWNER").replace(&owner[..5], "NAME")
        };
        seen.push((same(&said), same(&page.body)));
    }
    assert_eq!(seen[0], seen[1]);
    let (good, said) = create("Southwind", SAM, &["--name", "robin"]);
    assert!(!good && said.contains("[name_taken]"), "{said}");
    let (_, said) = create("Southwind", SAM, &["--name", "robin", "--json"]);
    let refused: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(refused["code"], "name_taken");
    assert_eq!(
        refused["detail"],
        "There is an organization with this short name."
    );
    assert_eq!(
        refused["fix"],
        "Give another with --name. Nothing was made."
    );
    let (good, said) = create("Southwind", "sam", &[]);
    assert!(!good && said.contains("[value_wrong]"), "{said}");
    let (good, said) = create("Eastwind", SAM, &["--json"]);
    let made: Value = serde_json::from_str(&said).unwrap();
    assert!(good && made["name"] == "eastwind");
    let link = made["invitation"]["link"].as_str().unwrap();
    assert!(link.starts_with(&format!("{ISSUER}/invitation/hk_invite_")));
    let (_, said) = create("Eastwind", SAM, &["--server", "https://login.example.com"]);
    assert!(said.contains("[machine_and_server_given]"), "{said}");
}
