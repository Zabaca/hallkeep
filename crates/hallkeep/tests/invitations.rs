//! From an invitation to someone signed in, against the running program, and everybody who is not let in
//! by one.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

#[path = "../src/mail/test_server.rs"]
mod mail_server;
mod support;

use std::time::Duration;

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_core::{Acting, AppId, Asks, OrganizationId, Organizations, PersonId};
use hallkeep_store::testing::until;
use hallkeep_store::testing::without_tokens;
use mail_server::{Answers, HANGS_UP, REFUSED, Security, TestServer, UNKNOWN};
use reqwest::Url;
use serde_json::{Value, json};
use support::{
    Browser, ISSUER, Page, Passkey, SCRIPT_LOST, SESSION, Server, altered, field, link_in, run,
    text,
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

/// What a page asks about: the name of each box by which someone says that it is theirs, and what it is.
fn boxes(page: &Page) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for one in page.body.split("<input type=\"checkbox\" name=\"").skip(1) {
        let (name, rest) = one.split_once('"').unwrap();
        let (_, what) = rest.split_once("<b class=\"address\">").unwrap();
        let what = what.split_once("</b>").unwrap().0;
        all.push((name.to_owned(), what.to_owned()));
    }
    all
}

/// The names of the fields that the first button of a page sends without being asked, but for its form and
/// its session.
fn sent_along(page: &Page) -> Vec<String> {
    let first = page.body.split("</form>").next().unwrap();
    let hidden = first.split("<input type=\"hidden\" name=\"").skip(1);
    let named = hidden.filter_map(|one| Some(one.split_once("\" value=\"yes\"")?.0));
    let named = named.filter(|name| !name.contains('"'));
    named.map(str::to_owned).collect()
}

/// Presses the button that joins, on a page that has it, and ticks that all of it is theirs.
async fn press_join(browser: &mut Browser, link: &str, page: &Page) -> Page {
    press_join_with(browser, link, page, |_| true).await
}

/// The same, with only the boxes that they tick, by what they are about. Where a page says what stops
/// working, they go on.
async fn press_join_with(
    browser: &mut Browser,
    link: &str,
    page: &Page,
    ticks: impl Fn(&str) -> bool,
) -> Page {
    let mut names = sent_along(page);
    let boxes = boxes(page).into_iter();
    names.extend(boxes.filter(|one| ticks(&one.1)).map(|one| one.0));
    let next = press(browser, link, page, &names).await;
    let goes_on = sent_along(&next);
    if next.status != 200 || !goes_on.iter().any(|name| name == "sure") {
        return next;
    }
    assert!(next.body.contains("This stops working"), "{}", next.body);
    press(browser, link, &next, &goes_on).await
}

async fn press(browser: &mut Browser, link: &str, page: &Page, names: &[String]) -> Page {
    let (form, session) = (page.form_token(), hidden(page, "session"));
    let mut body = format!("form={form}&session={session}");
    for name in names {
        body += &format!("&{name}=yes");
    }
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

    /// What the app sends a browser to, for `verifier`.
    fn asks(&self, verifier: &str) -> String {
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
        format!("/oauth/authorize?{}", url.query().unwrap())
    }

    /// Goes there in a browser that is signed in, and gives what the app is told of the person. Whoever is asked
    /// about their address on the way goes on without it.
    async fn opened_by(&self, browser: &mut Browser) -> Value {
        let verifier = "a".repeat(43);
        let mut answer = browser.get(&self.asks(&verifier)).await;
        let to = answer.header("location").to_owned();
        if let Some(on) = to.strip_prefix(&format!("{ISSUER}/address?")) {
            let form = browser.get(&format!("/address?{on}")).await.form_token();
            let not_now = format!("/address/not-now?{on}");
            let not_now = browser.send_in(&not_now, &form, &[]).await;
            answer = browser.get(&not_now.onward()).await;
        }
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

/// An only owner whose address goes to somebody else leaves the organization with nobody who gets in as its
/// owner, so `vouch` says who that is, before anything is done.
#[tokio::test]
async fn whose_an_address_is_comes_with_what_they_are_there_and_an_only_owner_is_marked() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let says = async |what: &str| {
        let (good, said) = run(&server.database, &["vouch", "robin@example.com"]);
        assert!(!good && said.contains("[not_sure]"), "{said}");
        let expected = format!("Robin Vega (northwind-dental: {what}),");
        assert!(said.contains(&expected), "{expected} {said}");
    };
    says("only owner").await;

    let link = invite(&mut owner, json!({ "address": SAM, "role": "owner" })).await;
    let mut browser = server.browser();
    let done = browser
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(done.onward(), "/");
    says("owner").await;

    // One who is disabled signs in to nothing, and counts as no other owner.
    let disabled = "UPDATE people SET disabled_at = now() WHERE id =
        (SELECT person_id FROM memberships WHERE name = 'Sam Ito')";
    server.database.run(disabled).await;
    says("only owner").await;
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
    assert!(
        said.contains("Sam Ito (northwind-dental: member)"),
        "{said}"
    );
    assert!(said.contains("accepted an invitation to it"), "{said}");
    assert!(said.contains("able to sign in as them"), "{said}");
    let claims = app.opened_by(&mut browser).await;
    assert_eq!(claims.get("email"), None, "{claims}");
    let (good, said) = run(&server.database, &["vouch", "SAM@example.com", "--yes"]);
    assert!(
        good && said.contains("Sam Ito (northwind-dental: member)"),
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
    assert!(said.contains("They are signed out"), "{said}");
    let (good, said) = run(&server.database, &back);
    assert!(!good && said.contains("[address_not_found]"), "{said}");
    let again = browser.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(again.onward(), "/");
    let claims = app.opened_by(&mut browser).await;
    assert_eq!(claims.get("email"), None, "{claims}");
    let written = "SELECT string_agg(actor || ' ' || kind, ', ' ORDER BY id) FROM audit_log
        WHERE kind LIKE 'address_%'";
    assert_eq!(
        server.database.value(written).await,
        "operator address_vouched, operator address_taken_back"
    );
}

/// Whoever starts a recovery is told what to do when no letter comes, the same for everybody. Both ways that it
/// names bring somebody back who has shown no address.
#[tokio::test]
async fn whoever_gets_no_letter_to_come_back_is_helped_as_the_answer_says() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let link = invite(&mut owner, json!({ "address": SAM })).await;
    let mut sam = server.browser();
    let mut passkey = Passkey::new();
    let joined = sam.make(&link, called("Sam Ito"), &mut passkey);
    assert_eq!(joined.await.onward(), "/");
    let start = format!("{}/recovery", person_with(&mut owner, SAM).await);
    let before = owner.post(&start, &json!({})).await;
    assert_eq!(before.status, 200, "{}", before.body);
    let fix = before.json()["note"]["fix"].as_str().unwrap().to_owned();
    assert!(fix.contains("\"hallkeep vouch\"") && fix.contains("invite them again"));
    let left = "SELECT count(*) FROM jobs WHERE done_at IS NULL AND kind = 'send_recovery'";
    for _ in 0..1000 {
        if server.database.value(left).await == "0" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(server.database.value(left).await, "0");
    assert!(mail.letters().iter().all(|letter| letter.to != SAM));

    let (good, said) = run(&server.database, &["vouch", SAM, "--yes"]);
    assert!(good, "{said}");
    let after = owner.post(&start, &json!({})).await;
    assert_eq!(after.body, before.body);
    letter_with(&mail, SAM, "/recover/").await;

    // The other way, for somebody whom nobody vouches for.
    let kim = "kim@example.com";
    let link = invite(&mut owner, json!({ "address": kim })).await;
    let joined = server
        .browser()
        .make(&link, called("Kim Aziz"), &mut Passkey::new())
        .await;
    assert_eq!(joined.onward(), "/");
    let before = person_with(&mut owner, kim).await;
    let ended = owner.delete(&before).await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    let link = invite(&mut owner, json!({ "address": kim })).await;
    let mut again = server.browser();
    let mut passkey = Passkey::new();
    let joined = again.make(&link, called("Kim Aziz"), &mut passkey);
    assert_eq!(joined.await.onward(), "/");
    assert_ne!(person_with(&mut owner, kim).await, before);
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
    let until = format!(">{}</time>.", hallkeep_core::day_and_time(until));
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
    for address in ["other@example.com", work] {
        let changed = owner.patch(&sam, &json!({ "address": address })).await;
        assert_eq!(changed.status, 200, "{}", changed.body);
        all_said.push(said(&changed.json()["notes"], address));
        assert_eq!(shown(&app.opened_by(&mut browser).await), as_sam(None));
    }
    assert_eq!(all_said[0], all_said[1]);
    // Only Sam says that it is, with a press. They went on without it above, so the app asks no more, and they
    // find it on the page of their apps.
    let apps = browser.get("/apps").await.body;
    let (_, link) = apps
        .split_once(&format!("href=\"{ISSUER}/address?"))
        .unwrap();
    let (on, _) = link.split_once('"').unwrap();
    let press = browser.get(&format!("/address?{on}")).await;
    assert!(press.body.contains("Yes, it is mine"), "{}", press.body);
    let form = press.form_token();
    let yes = browser
        .submit("/address", format!("form={form}&{on}&address={work}"))
        .await;
    assert_eq!(yes.onward(), "/ways-in?said=address-shown", "{}", yes.body);
    assert_eq!(
        shown(&app.opened_by(&mut browser).await),
        as_sam(Some(work))
    );

    // Nor does the log, which every admin reads, and each agent that may: of the one that is theirs in
    // Southwind it says the same as of one that is nobody's.
    let mut log = Vec::new();
    for address in ["nobody@example.com", private] {
        let changed = owner.patch(&sam, &json!({ "address": address })).await;
        assert_eq!(changed.status, 200, "{}", changed.body);
        assert_eq!(shown(&app.opened_by(&mut browser).await), as_sam(None));
        let path = format!("{HERE}/audit-log?kind=app_opened&limit=1");
        let mut one = owner.get(&path).await.json()["items"][0].take();
        assert_eq!(one["details"]["email"], "not_said");
        for differs in ["id", "at"] {
            one[differs].take();
        }
        one["details"]["sign_in"].take();
        log.push(one);
    }
    assert_eq!(log[0], log[1]);
    let changed = owner.patch(&sam, &json!({ "address": work })).await;
    assert_eq!(changed.status, 200, "{}", changed.body);
    let named = owner.patch(&sam, &json!({ "name": "Sam Ito" })).await;
    assert_eq!(named.json()["notes"], json!([]));

    // Whoever has shown it already is not asked about it when they are invited with it, only about the other.
    let create = ["organization", "create", "Eastwind", "--owner", work];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let page = browser.get(&link).await;
    let asks: Vec<_> = boxes(&page).into_iter().map(|one| one.1).collect();
    assert_eq!(asks, [private]);
}

/// Where an organization takes a password, somebody new can set one in the place of a passkey, if the link
/// came to their address.
#[tokio::test]
async fn somebody_new_joins_with_a_password_by_the_link_in_a_letter() {
    const PASSWORD: &str = "eight red kites here";
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let invitations = format!("{HERE}/invitations");
    let sam = json!({ "address": SAM, "name": "Sam Ito" });
    assert_eq!(owner.post(&invitations, &sam).await.status, 201);
    let link = link_in_letter(&mail, 1).await;
    let mut browser = server.browser();
    let page = browser.get(&link).await;
    assert!(page.body.contains("Make your passkey"), "{}", page.body);
    assert!(page.body.contains("Set a password instead"));
    let to = format!("{link}/password");
    let typed =
        |name: &'static str, password: &'static str| [("name", name), ("password", password)];

    // Why not stands beside what is wrong, and nothing is lost by it.
    for (name, password, why) in [
        ("Sam Ito", "kites", "Use at least 12 characters"),
        ("Sam Ito", "sam@example.com", "little more than your name"),
        ("Sam Ito", "Northwind Dental", "little more than your name"),
        ("Sam Ito", "password1234", "it is tried first"),
        (" ", PASSWORD, "id=\"name-wrong\""),
    ] {
        let again = browser.fill_in(&to, &typed(name, password)).await;
        assert_eq!(again.status, 422, "{password}: {}", again.body);
        assert!(again.body.contains(why), "{password}: {}", again.body);
        let shown = format!("value=\"{password}\"");
        assert!(password == SAM || !again.body.contains(&shown));
    }
    assert_eq!(count(&server, "people").await, "1");
    // Nor from another site, or with the page of another browser.
    let form = server.browser().get(&to).await.form_token();
    let foreign = browser.send_in(&to, &form, &typed("Sam", PASSWORD)).await;
    assert_eq!(foreign.status, 403);

    // A link that was passed on shows no address to be theirs, so it takes a passkey.
    let by_hand = invite(&mut owner, json!({ "address": "kim@example.com" })).await;
    let form = browser.get(&to).await.form_token();
    let page = browser.get(&by_hand).await;
    assert!(!page.body.contains("Set a password"), "{}", page.body);
    let hand = format!("{by_hand}/password");
    let refused = browser.send_in(&hand, &form, &typed("Kim", PASSWORD)).await;
    assert_eq!(
        (refused.status, browser.get(&hand).await.status),
        (409, 409)
    );
    // Nor does one that is over.
    let over = "SET session_replication_role = replica;
        UPDATE invitations SET created_at = created_at - interval '8 days',
            expires_at = expires_at - interval '8 days'";
    server.database.run(over).await;
    let late = browser.send_in(&to, &form, &typed("Sam", PASSWORD)).await;
    assert_eq!(late.status, 404, "{}", late.body);
    server.database.run(&over.replace(" - ", " + ")).await;

    // Where a passkey opens nothing, none is made.
    let rules =
        "UPDATE organizations SET rules = '{\"methods\": [\"password\"], \"second_step\": false}'";
    server.database.run(rules).await;
    let page = browser.get(&link).await;
    assert!(!page.body.contains("Make your passkey"), "{}", page.body);
    assert!(page.body.contains("Set a password to join"));
    let page = browser.get(&to).await;
    assert!(page.body.contains("value=\"Sam Ito\""), "{}", page.body);
    let mut second = server.browser();
    let of_second = second.get(&to).await.form_token();
    let done = browser
        .send_in(&to, &page.form_token(), &typed("Samira Ito", PASSWORD))
        .await;
    assert_eq!(done.onward(), "/", "{}", done.body);
    // It works once.
    let again = second
        .send_in(&to, &of_second, &typed("Robin", PASSWORD))
        .await;
    assert_eq!(again.status, 404);
    assert_eq!(
        members(&server).await,
        "northwind-dental Robin Vega, northwind-dental Samira Ito"
    );
    let inside = browser.get(&format!("{HERE}/people")).await;
    assert_eq!(inside.code(), "not_permitted", "{}", inside.body);
    let signs_in = [("address", SAM), ("password", PASSWORD)];
    let mut elsewhere = server.browser();
    let signed_in = elsewhere.fill_in("/sign-in/password", &signs_in).await;
    assert_eq!(signed_in.onward(), "/");

    // Whoever signs in here already does that, and becomes nobody new.
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let by_letter = "ALTER TABLE invitations DROP CONSTRAINT invitations_check2;
        UPDATE invitations SET by_mail = true";
    server.database.run(by_letter).await;
    let known = browser.get(&format!("{link}/password")).await;
    assert_eq!(known.status, 409);
    assert!(known.body.contains("signs in with this address already"));
}

/// One link makes Hallkeep hash so many passwords and no more, wherever it is used from.
#[tokio::test]
async fn a_link_alone_has_no_password_after_password_hashed() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let body = json!({ "address": SAM, "name": "Sam Ito" });
    let made = owner.post(&format!("{HERE}/invitations"), &body).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = link_in_letter(&mail, 1).await;
    // Each is hashed, and then the link turns out to be used.
    let hold = "CREATE FUNCTION no_password() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN RAISE EXCEPTION 'not now'; END $$;
        CREATE TRIGGER no_password BEFORE INSERT ON passwords FOR EACH ROW EXECUTE FUNCTION no_password()";
    server.database.run(hold).await;
    let mut browser = server.browser();
    let to = format!("{link}/password");
    let form = browser.get(&to).await.form_token();
    let typed = [("name", "Sam"), ("password", "eight red kites here")];
    let mut said = Vec::new();
    for _ in 0..12 {
        said.push(browser.send_in(&to, &form, &typed).await.status);
    }
    assert_eq!(said.first(), Some(&500));
    assert_eq!(said.last(), Some(&429), "{said:?}");
}

/// The newest letter to `to` that has this in it.
async fn letter_with(mail: &TestServer, to: &str, has: &str) -> String {
    for _ in 0..1000 {
        let mut all = mail.letters().into_iter().rev();
        if let Some(one) = all.find(|one| one.to == to && one.text.contains(has)) {
            return one.text;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no letter to {to} with {has}");
}

/// Refusal R12. Sam has left, and the mailbox is Lee's now. Who reads its mail is not who had it before:
/// Lee gets in as somebody new, for each app too, and nothing of Sam's leads to Lee.
#[tokio::test]
async fn whoever_has_the_mailbox_of_somebody_who_left_is_somebody_else() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let rules = "UPDATE organizations SET rules =
        '{\"methods\": [\"passkey\", \"email_code\"], \"second_step\": false}'";
    server.database.run(rules).await;
    let (invitations, home) = (format!("{HERE}/invitations"), "home@example.com");
    let body = json!({ "address": SAM, "groups": ["staff"] });
    assert_eq!(owner.post(&invitations, &body).await.status, 201);
    let link = link_in_letter(&mail, 1).await;
    let (mut sam, mut sams) = (server.browser(), Passkey::new());
    let done = sam.make(&link, called("Sam Ito"), &mut sams).await;
    assert_eq!(done.onward(), "/");
    let first = app.opened_by(&mut sam).await;
    assert_eq!(first["email"], SAM);
    // Another address of Sam's counts too.
    let create = ["organization", "create", "Southwind", "--owner", home];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let page = sam.get(&link).await;
    assert_eq!(press_join(&mut sam, &link, &page).await.onward(), "/");
    let typed = send_a_code(&mut sam, "/ways-in", home).await;
    let code = digits_in_letter(&mail, 2, home).await;
    let shown = sam.fill_in(&typed, &[("code", &code)]).await;
    assert_eq!(shown.status, 303, "{}", shown.body);
    let ends = "UPDATE memberships SET ended_at = now() WHERE address = 'home@example.com'";
    server.database.run(ends).await;
    // Sam leaves. The same address is invited again, and its letters go to Lee.
    let people = owner.get(&format!("{HERE}/people")).await.json();
    let mut people = people["items"].as_array().unwrap().iter();
    let id = people.find(|one| one["address"] == SAM).unwrap()["id"].clone();
    let ended = owner
        .delete(&format!("{HERE}/people/{}", id.as_str().unwrap()))
        .await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    let made = owner.post(&invitations, &body).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = link_in_letter(&mail, 3).await;

    // Neither a link nor a code opens who had the address, and only the letter says so.
    let mut lee = server.browser();
    for (page, says) in [
        ("/recover", "You belong to no organization here at present"),
        ("/sign-in/code", "so there is none"),
    ] {
        let asked = lee.fill_in(page, &[("address", SAM)]).await;
        let nobody = lee.fill_in(page, &[("address", "who@example.com")]).await;
        assert_eq!((asked.status, nobody.status), (303, 303));
        let letter = letter_with(&mail, SAM, says).await;
        assert!(!letter.contains("/recover/"), "{letter}");
        let is_code = |line: &str| line.trim().len() == 6 && line.trim().parse::<u32>().is_ok();
        assert!(!letter.lines().any(is_code), "{letter}");
    }
    let page = lee.get(&link).await;
    let at = |text: &str| {
        let at = page.body.find(text);
        at.unwrap_or_else(|| panic!("{text}: {}", page.body))
    };
    assert!(at("Sign in to join") < at("I am new here, or cannot sign in that way any more"));
    // The other way has a page of its own.
    assert!(!page.body.contains("Make your passkey"), "{}", page.body);
    let page = lee.get(&format!("{link}?new")).await;
    let known = page
        .body
        .find("may take you for whoever had this one before");
    let make = page.body.find("Make your passkey");
    assert!(known.is_some() && known < make, "{}", page.body);
    let done = lee
        .make(&link, called("Lee Park"), &mut Passkey::new())
        .await;
    assert_eq!(done.onward(), "/");
    let second = app.opened_by(&mut lee).await;
    assert_eq!(second["email"], SAM);
    assert_ne!(second["sub"], first["sub"]);

    // Sam is still Sam, who belongs nowhere, and nothing brings them in as Lee.
    let mut sam = server.browser();
    for (page, says) in [
        ("/recover", "You belong to no organization here at present"),
        ("/sign-in/code", "so there is none"),
    ] {
        let asked = sam.fill_in(page, &[("address", home)]).await;
        assert_eq!(asked.status, 303);
        letter_with(&mail, home, says).await;
    }
    let to = sam.sign_in("/sign-in", &mut sams).await.onward();
    assert_eq!(to, "/");
    let page = sam.get("/").await;
    assert!(!page.body.contains("Lee Park"), "{}", page.body);
    assert_ne!(sam.get(&format!("{HERE}/people")).await.status, 200);
    assert_eq!(
        members(&server).await,
        "northwind-dental Robin Vega, northwind-dental Lee Park"
    );
    // The organization hears that somebody joined, and not who had the address before.
    let log = owner.get(&format!("{HERE}/audit-log")).await.body;
    assert_eq!(log.matches("\"invitation_accepted\"").count(), 2, "{log}");
    assert!(!log.contains("address_taken_back"), "{log}");
}

/// The page asks which of the two they are, also when it is another organization that they left. Whoever
/// belongs somewhere still signs in.
#[tokio::test]
async fn whoever_belonged_elsewhere_is_asked_whether_they_are_new() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut sam = server.browser();
    let new = sam
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let (good, said) = run(&server.database, &["vouch", SAM, "--yes"]);
    assert!(good, "{said}");
    let made = owner
        .post(&format!("{HERE}/invitations"), &json!({ "address": SAM }))
        .await;
    assert!(!made.body.contains("begins_again"), "{}", made.body);
    let link = link_in_letter(&mail, 1).await;
    let mut lee = server.browser();
    let page = lee.get(&link).await;
    assert!(
        page.body
            .contains("You sign in here with this address already")
    );
    assert!(!page.body.contains("Your name"), "{}", page.body);
    let begins = json!({ "form": page.form_token(), "data": called("Lee Park") });
    let refused = lee.post(&format!("{link}/start"), &begins).await;
    assert_eq!(refused.code(), "signs_in_already");
    // They leave the only organization that they belong to.
    let leave = "UPDATE memberships SET ended_at = now() WHERE address = 'sam@example.com'";
    server.database.run(leave).await;
    let page = lee.get(&link).await;
    assert!(
        page.body
            .contains("Somebody signed in here with this address before")
    );
    assert!(!page.body.contains("belonged to Northwind Dental"));
    let done = lee
        .make(&link, called("Lee Park"), &mut Passkey::new())
        .await;
    assert_eq!(done.onward(), "/");
    let whose =
        "SELECT string_agg(p.name, ', ') FROM person_emails e JOIN people p ON p.id = e.person_id
        WHERE e.verified_at IS NOT NULL AND e.address = 'sam@example.com'";
    assert_eq!(server.database.value(whose).await, "Lee Park");
}

/// The six digits in the newest letter to `to`, once there are so many letters.
async fn digits_in_letter(mail: &TestServer, letters: usize, to: &str) -> String {
    for _ in 0..1000 {
        if mail.letters().len() >= letters {
            let letter = mail.letters().pop().unwrap();
            assert_eq!(letter.to, to);
            let mut lines = letter.text.lines().map(str::trim);
            let is_code = |line: &&str| line.len() == 6 && line.parse::<u32>().is_ok();
            return lines.find(is_code).unwrap().to_owned();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no letter came");
}

/// Refusal R12: a code by mail shows whose the address is that an organization calls somebody's.
#[tokio::test]
async fn an_app_is_told_an_address_once_a_code_has_shown_whose_it_is() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let (private, work) = ("private@example.com", "work@example.com");
    let create = ["organization", "create", "Southwind", "--owner", private];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut browser = server.browser();
    let new = browser
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let link = invite(&mut owner, json!({ "address": work, "groups": ["staff"] })).await;
    let page = browser.get(&link).await;
    assert_eq!(press_join(&mut browser, &link, &page).await.onward(), "/");
    assert_eq!(app.opened_by(&mut browser).await.get("email"), None);
    // Where the apps are, it is said that they are told none, with the way to change that.
    let page = browser.get("/apps").await;
    assert!(page.body.contains("Some apps need your address"));

    // Nobody presses it who only finds the browser open.
    let old = "UPDATE session_proofs SET proven_at = proven_at - interval '16 minutes'";
    server.database.run(old).await;
    let to = send_a_code(&mut browser, "/apps", work).await;
    assert!(to.starts_with("/sign-in?"), "{to}");
    server.database.run(&old.replace(" - ", " + ")).await;
    assert_eq!(count(&server, "email_codes").await, "0");

    let to = send_a_code(&mut browser, "/apps", work).await;
    assert!(to.starts_with("/ways-in/codes/"), "{to}");
    let digits = digits_in_letter(&mail, 1, work).await;
    let typed = [("code", digits.as_str())];
    // Good in the browser that asked, for whoever asked.
    let form = owner.get(&to).await.form_token();
    assert_eq!(owner.send_in(&to, &form, &typed).await.status, 403);
    let done = browser.fill_in(&to, &typed).await.onward();
    assert_eq!(done, "/ways-in?said=address-shown");
    assert_eq!(app.opened_by(&mut browser).await["email"], work);

    // An admin shows another. Apps are told none until they have shown that one too.
    let people = owner.get(&format!("{HERE}/people")).await.json();
    let mut people = people["items"].as_array().unwrap().iter();
    let sam = people.find(|one| one["address"] == work).unwrap();
    let sam = format!("{HERE}/people/{}", sam["id"].as_str().unwrap());
    let other = "other@example.com";
    let changed = owner.patch(&sam, &json!({ "address": other })).await;
    let fix = changed.json()["notes"][0]["fix"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(fix.contains("asked when they next open an app"), "{fix}");
    let told = app.opened_by(&mut browser).await;
    assert_eq!(told.get("email"), None, "{told}");
    let page = browser.get("/ways-in").await;
    assert!(
        page.body.contains("Shown as yours by Northwind Dental."),
        "{}",
        page.body
    );
    let to = send_a_code(&mut browser, "/ways-in", other).await;
    let digits = digits_in_letter(&mail, 2, other).await;
    let done = browser.fill_in(&to, &[("code", &digits)]).await;
    assert_eq!(done.onward(), "/ways-in?said=address-shown");
    assert_eq!(app.opened_by(&mut browser).await["email"], other);

    // Where it takes an address to get in, that is what is asked for, and then they go on.
    server
        .database
        .run(
            "UPDATE person_emails SET verified_at = NULL;
            UPDATE organizations SET rules =
                '{\"methods\": [\"email_code\"], \"second_step\": false}'
                WHERE name = 'northwind-dental'",
        )
        .await;
    let asks = app.asks(&"a".repeat(43));
    let page = browser.get(&asks).await;
    let page = match page.status {
        303 => browser.get(&page.onward()).await,
        _ => page,
    };
    assert!(page.body.contains("Show that it is yours"), "{}", page.body);
    let (before, _) = page.body.split_once("Show that it is yours").unwrap();
    let (_, to) = before.rsplit_once("href=\"").unwrap();
    let to = to.split_once('"').unwrap().0;
    let to = to.strip_prefix(ISSUER).unwrap().replace("&#38;", "&");
    let to = send_a_code(&mut browser, &to, other).await;
    let digits = digits_in_letter(&mail, 3, other).await;
    let on = browser.fill_in(&to, &[("code", &digits)]).await.onward();
    assert!(on.starts_with("/oauth/"), "{on}");
}

/// Where somebody goes who asks for an app that does not open yet.
async fn asks_in_vain(app: &App, browser: &mut Browser) -> Page {
    let page = browser.get(&app.asks(&"a".repeat(43))).await;
    match page.status {
        303 => browser.get(&page.onward()).await,
        _ => page,
    }
}

/// An app that takes nobody without an address turns them away, and they would not know why.
#[tokio::test]
async fn whoever_joined_by_a_link_passed_on_is_told_that_apps_get_no_address() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let mut server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let sam = json!({ "address": SAM, "groups": ["staff"] });
    let link = invite(&mut owner, sam).await;
    let mut browser = server.browser();
    let mut passkey = Passkey::new();
    let done = browser.make(&link, called("Sam Ito"), &mut passkey).await;
    assert_eq!(done.onward(), "/");
    assert_eq!(browser.get("/").await.onward(), "/apps");
    let page = browser.get("/apps").await;
    let says = "Some apps need your address";
    assert!(page.body.contains(says), "{}", page.body);
    let button = format!("Send a code to {SAM}");
    assert_eq!(page.body.matches(&button).count(), 1, "{}", page.body);
    // Where something else is missing too, that page says it as well.
    server
        .database
        .run(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT uuidv7(), person_id, 'home@example.com', now() FROM memberships
                WHERE name = 'Sam Ito';
            UPDATE organizations SET rules = '{\"methods\": [\"password\"], \"second_step\": false}'",
        )
        .await;
    let page = asks_in_vain(&app, &mut browser).await;
    assert!(page.body.contains("Set a password"), "{}", page.body);
    assert!(
        page.body.contains("will be told no address of yours"),
        "{}",
        page.body
    );
    server
        .database
        .run("UPDATE organizations SET rules = '{}'; DELETE FROM person_emails WHERE address = 'home@example.com'")
        .await;

    // Long after they signed in, they do so again first.
    let earlier = "SET session_replication_role = replica;
        UPDATE sessions SET created_at = created_at - interval '16 minutes';
        UPDATE session_proofs SET proven_at = proven_at - interval '16 minutes'";
    server.database.run(earlier).await;
    let to = send_a_code(&mut browser, "/apps", SAM).await;
    assert_eq!(to, "/sign-in?then=ways-in");
    assert_eq!(
        browser.sign_in(&to, &mut passkey).await.onward(),
        "/ways-in"
    );
    let to = send_a_code(&mut browser, "/apps", SAM).await;
    let digits = digits_in_letter(&mail, 1, SAM).await;
    let done = browser.fill_in(&to, &[("code", &digits)]).await;
    assert_eq!(done.onward(), "/ways-in?said=address-shown");
    assert!(!browser.get("/apps").await.body.contains(says));
    assert_eq!(app.opened_by(&mut browser).await["email"], SAM);

    // Without a mail server nobody is offered a code.
    let taken_back = "UPDATE person_emails SET verified_at = NULL";
    server.database.run(taken_back).await;
    server.restart_with(None);
    browser.base = server.base.clone();
    let page = browser.get("/apps").await;
    assert!(
        page.body.contains("Whoever runs Hallkeep can say"),
        "{}",
        page.body
    );
    assert!(!page.body.contains("Send a code to"), "{}", page.body);
}

/// What a link that was passed on cannot do, and what is asked for after it.
#[tokio::test]
async fn an_invitation_says_what_the_organization_asks_for_beside_a_passkey() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let by_hand = invite(&mut owner, json!({ "address": SAM })).await;
    let kim = json!({ "address": "kim@example.com" });
    let made = owner.post(&format!("{HERE}/invitations"), &kim).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let letter = link_in_letter(&mail, 1).await;
    let (code, password) = (
        "lets people in with a code by email",
        "lets people in with a password",
    );
    let (rather, signed_in) = ("Would you rather have a password?", "and are signed in");
    let all = [code, password, rather, signed_in];
    for (methods, link, says) in [
        ("\"passkey\"", &by_hand, &[signed_in][..]),
        ("\"passkey\", \"password\"", &by_hand, &[rather, signed_in]),
        ("\"passkey\", \"password\"", &letter, &[signed_in]),
        ("\"password\"", &by_hand, &[password]),
        ("\"password\"", &letter, &[]),
        ("\"email_code\"", &by_hand, &[code]),
        ("\"email_code\"", &letter, &[code]),
    ] {
        let rules = format!(
            "UPDATE organizations SET rules = '{{\"methods\": [{methods}], \"second_step\": false}}'"
        );
        server.database.run(rules).await;
        let page = server.browser().get(link).await;
        for one in all {
            let expected = says.contains(&one);
            assert_eq!(
                page.body.contains(one),
                expected,
                "{methods} {one} {}",
                page.body
            );
        }
    }
}

/// The code was right, and whoever showed it first keeps it.
#[tokio::test]
async fn an_address_that_is_somebody_elses_does_not_go_over_by_a_code() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut sam = server.browser();
    let new = sam
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let taken = "UPDATE person_emails SET address = 'kim@example.com', verified_at = now()
        WHERE person_id = (SELECT person_id FROM memberships WHERE name = 'Robin Vega')";
    server.database.run(taken).await;
    let link = invite(&mut owner, json!({ "address": "KIM@example.com" })).await;
    let page = sam.get(&link).await;
    assert_eq!(press_join(&mut sam, &link, &page).await.onward(), "/");
    let to = send_a_code(&mut sam, "/ways-in", "KIM@example.com").await;
    let digits = digits_in_letter(&mail, 1, "KIM@example.com").await;
    let refused = sam.fill_in(&to, &[("code", &digits)]).await;
    assert_eq!(refused.status, 409);
    for says in ["This address belongs to someone else here", "Was that you?"] {
        assert!(refused.body.contains(says), "{says} {}", refused.body);
    }
    let whose =
        "SELECT string_agg(p.name, ',') FROM person_emails e JOIN people p ON p.id = e.person_id
        WHERE lower(e.address) = 'kim@example.com' AND e.verified_at IS NOT NULL";
    assert_eq!(server.database.value(whose).await, "Robin Vega");
}

/// Has a code sent to one of the addresses on the page about how one signs in, and gives where it is typed.
async fn send_a_code(browser: &mut Browser, page: &str, address: &str) -> String {
    let query = page.split_once('?').map(|(_, query)| format!("?{query}"));
    let page = browser.get(page).await;
    let button = format!(">Send a code to {address}<");
    let after = match page.body.split_once(&button) {
        Some((before, _)) => before.rsplit_once("/ways-in/addresses/"),
        None => {
            let (_, after) = page.body.split_once(&format!(">{address}<")).unwrap();
            after.split_once("/ways-in/addresses/")
        }
    };
    let (id, form) = after.unwrap().1.split_once('"').unwrap();
    let form = form.split("</form>").next().unwrap();
    let button = format!("/ways-in/addresses/{id}{}", query.unwrap_or_default());
    // The page about how one signs in names the organizations that show it.
    let named = form
        .contains("name=\"named\"")
        .then(|| field(form, "named"));
    let named = named.map(|ids| ("named", ids));
    let named: Vec<_> = named.iter().map(|(name, ids)| (*name, &**ids)).collect();
    let sent = browser.send_in(&button, &page.form_token(), &named).await;
    sent.onward()
}

/// Refusal R12. Somebody else can have signed in to the same browser since it was asked for, and gets no
/// address of whoever asked.
#[tokio::test]
async fn a_code_shows_an_address_only_for_the_person_who_asked_for_it() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut browser, mut robins) = server.set_up().await;
    let link = invite(&mut browser, json!({ "address": SAM })).await;
    let to = send_a_code(&mut browser, "/ways-in", "robin@example.com").await;
    let code = digits_in_letter(&mail, 1, "robin@example.com").await;
    let sam = format!("{link}?new");
    let done = browser
        .make(&sam, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(done.onward(), "/");
    let refused = browser.fill_in(&to, &[("code", &code)]).await;
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert!(refused.body.contains("These digits do not work"));
    let shown = "SELECT count(*) FROM person_emails WHERE verified_at IS NOT NULL";
    assert_eq!(server.database.value(shown).await, "0");
    // The code is used up by it, also for Robin.
    assert_eq!(
        browser
            .sign_in("/sign-in?then=ways-in", &mut robins)
            .await
            .status,
        200
    );
    let refused = browser.fill_in(&to, &[("code", &code)]).await;
    assert_eq!(refused.status, 403, "{}", refused.body);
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

    let theirs = "sam.ito@example.com";
    for address in ["work@example.com", "kim@example.com"] {
        let one = person_with(&mut owner, address).await;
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
    assert_eq!(boxes(&page)[0].1, "kim.vega@example.com");
    assert_eq!(server.database.value(verified).await, "1");
    let joined = press_join_with(&mut kim, &link, &page, |_| false).await;
    assert_eq!(joined.onward(), "/");
    assert_eq!(server.database.value(verified).await, "0");
    // Kim never said to Northwind that it was, so nobody there reads that it is not any more. Southwind never
    // showed it, and learns nothing of it either.
    let log = owner
        .get(&format!("{HERE}/audit-log?kind=address_given_up"))
        .await;
    assert_eq!(log.json()["items"], json!([]));
    let there = sam.get("/api/v1/organizations/southwind/audit-log").await;
    assert!(
        !there.body.contains("kim.vega@example.com"),
        "{}",
        there.body
    );

    // The way that the refusal names.
    let one = person_with(&mut owner, theirs).await;
    let ended = owner.delete(&one).await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    let link = invite(&mut owner, invitation(theirs)).await;
    let page = sam.get(&link).await;
    assert_eq!(press_join(&mut sam, &link, &page).await.onward(), "/");
    let (good, said) = vouch(theirs);
    assert!(good && said.contains("southwind"), "{said}");
    let log = owner.get(&format!("{HERE}/audit-log")).await;
    assert!(log.body.contains("address_vouched"), "{}", log.body);
    let there = sam.get("/api/v1/organizations/southwind/audit-log").await;
    assert!(!there.body.contains("address_vouched"), "{}", there.body);
}

/// Where somebody of an organization is changed.
async fn person_with(owner: &mut Browser, address: &str) -> String {
    let people = owner.get(&format!("{HERE}/people")).await.json();
    let mut people = people["items"].as_array().unwrap().iter();
    let one = people.find(|one| one["address"] == address).unwrap();
    format!("{HERE}/people/{}", one["id"].as_str().unwrap())
}

/// Northwind's admin invites a mailbox of their own, passes the link on to Sam, who is new, and then shows
/// Sam's real address. Southwind invites Sam at that one. Gives Sam's browser and the link to Southwind.
async fn joins_by_a_forwarded_letter(
    server: &Server,
    mail: &TestServer,
    owner: &mut Browser,
) -> (Browser, String) {
    let create = ["organization", "create", "Southwind", "--owner"];
    let create = [&create[..], &["kim@example.com"]].concat();
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut kim = server.browser();
    let new = kim
        .make(&link, called("Kim Vega"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let invitation = json!({ "address": "admins-own@example.com", "name": "Sam Ito" });
    let made = owner
        .post(&format!("{HERE}/invitations"), &invitation)
        .await;
    assert_eq!(made.status, 201);
    let forwarded = link_in_letter(mail, 1).await;
    let mut sam = server.browser();
    let page = sam.get(&forwarded).await;
    let says = "Whoever reads the mail that comes there can get in as you";
    assert!(page.body.contains(says), "{}", page.body);
    let new = sam
        .make(&forwarded, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let person = person_with(owner, "admins-own@example.com").await;
    let shown = owner.patch(&person, &json!({ "address": SAM })).await;
    assert_eq!(shown.status, 200, "{}", shown.body);
    let invitations = "/api/v1/organizations/southwind/invitations";
    let new = json!({ "address": SAM, "send": false });
    let made = kim.post(invitations, &new).await.json();
    let link = made["link"].as_str().unwrap().strip_prefix(ISSUER).unwrap();
    (sam, link.to_owned())
}

/// The operator's word was not needed for it: a letter that is passed on shows the address of whoever
/// passed it on. Nothing tells the two apart but Sam.
#[tokio::test]
async fn no_admin_gets_into_another_organization_by_a_letter_that_they_passed_on() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let (mut sam, link) = joins_by_a_forwarded_letter(&server, &mail, &mut owner).await;

    let page = sam.get(&link).await;
    assert_eq!(boxes(&page)[0].1, "admins-own@example.com");
    assert!(!page.body.contains(" checked"), "{}", page.body);
    let joined = press_join_with(&mut sam, &link, &page, |_| false).await;
    assert_eq!(joined.onward(), "/");
    let verified = "SELECT count(*) FROM person_emails WHERE verified_at IS NOT NULL
        AND address IN ('admins-own@example.com', 'sam@example.com')";
    assert_eq!(server.database.value(verified).await, "0");
    // Sam is told where it is changed, and can show it again there.
    let ways = sam.get("/ways-in").await;
    assert!(
        ways.body
            .contains("Until a code has shown that it is yours"),
        "{}",
        ways.body
    );

    // The admin starts a recovery, and asks for one and for a code at their own mailbox.
    let person = person_with(&mut owner, SAM).await;
    let started = owner.post(&format!("{person}/recovery"), &json!({})).await;
    assert_eq!(started.status, 200, "{}", started.body);
    let mut thief = server.browser();
    for page in ["/recover", "/sign-in/code"] {
        let address = [("address", "admins-own@example.com")];
        thief.fill_in(page, &address).await.onward();
    }
    let waiting = "SELECT count(*) FROM jobs WHERE done_at IS NULL AND kind <> 'upkeep'";
    // Not what is being done, or it would be begun again and again.
    let due = "UPDATE jobs SET next_at = now() WHERE done_at IS NULL AND attempts = 0";
    for _ in 0..200 {
        if server.database.value(waiting).await == "0" {
            break;
        }
        server.database.run(due).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(server.database.value(waiting).await, "0");
    assert_eq!(mail.letters().len(), 1, "only the invitation");
}

/// The same admin is quicker: they get in as Sam by that mailbox before Sam is asked, and make a passkey
/// that would last. Sam is shown that there is one more, and it does not come along.
#[tokio::test]
async fn whoever_got_in_before_does_not_come_along_to_another_organization() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let (mut sam, link) = joins_by_a_forwarded_letter(&server, &mail, &mut owner).await;
    let before = sam.get(&link).await;
    let asks = |page: &Page| boxes(page).into_iter().map(|one| one.1).collect::<Vec<_>>();
    assert_eq!(asks(&before), ["admins-own@example.com"]);

    let person = person_with(&mut owner, SAM).await;
    let started = owner.post(&format!("{person}/recovery"), &json!({})).await;
    assert_eq!(started.status, 200, "{}", started.body);
    let back = link_in_letter(&mail, 2).await;
    let (mut thief, mut thiefs) = (server.browser(), Passkey::new());
    let done = thief
        .make(&back, json!({ "old": "keep" }), &mut thiefs)
        .await;
    assert_eq!(done.onward(), "/");

    // Also on a page from before, that Sam left open.
    let refused = press_join(&mut sam, &link, &before).await;
    assert_eq!(refused.status, 409);
    assert!(refused.body.contains("Something here is new"));
    assert!(!members(&server).await.contains("southwind Sam Ito"));
    // That page asks again, with what is new and nothing ticked.
    assert_eq!(
        asks(&refused),
        ["Passkey made in recovery", "admins-own@example.com"]
    );
    assert!(!refused.body.contains(" checked"), "{}", refused.body);

    // Before anything stops working it is said.
    let none = sent_along(&refused);
    let stops = press(&mut sam, &link, &refused, &none).await;
    for says in [
        "This stops working",
        "Passkey made in recovery",
        "Go on",
        "Back",
    ] {
        assert!(stops.body.contains(says), "{says} {}", stops.body);
    }
    assert!(!members(&server).await.contains("southwind Sam Ito"));
    assert_eq!(count(&server, "passkeys").await, "4");
    let joined = press_join_with(&mut sam, &link, &refused, |_| false).await;
    assert_eq!(joined.onward(), "/");
    assert!(members(&server).await.contains("southwind Sam Ito"));
    assert_eq!(thief.get("/ways-in").await.status, 303);
    assert_eq!(thief.sign_in("/sign-in", &mut thiefs).await.status, 403);
}

/// An admin of Northwind who reads Sam's mail there made a passkey as Sam. Then the address went over to
/// somebody new, or whoever runs the machine took it back, so nothing says any more how they got in. Sam is
/// asked all the same, before Southwind opens to it.
#[tokio::test]
async fn whoever_joins_is_asked_about_every_passkey_also_when_their_address_is_gone() {
    for goes_over in [true, false] {
        let mail = TestServer::start(Security::None, Answers::default()).await;
        let server = Server::start_with(Some(mail.port)).await;
        let (mut owner, _) = server.set_up().await;
        let create = [
            "organization",
            "create",
            "Southwind",
            "--owner",
            "kim@example.com",
        ];
        let link = link_in(&run(&server.database, &create).1).unwrap();
        let mut kim = server.browser();
        let mut kims = Passkey::new();
        let new = kim.make(&link, called("Kim Vega"), &mut kims).await;
        assert_eq!(new.onward(), "/");
        let rules = "UPDATE organizations SET rules =
            '{\"methods\": [\"passkey\", \"email_code\"], \"second_step\": false}'
            WHERE name = 'northwind-dental'";
        server.database.run(rules).await;
        let (invitations, body) = (format!("{HERE}/invitations"), json!({ "address": SAM }));
        assert_eq!(owner.post(&invitations, &body).await.status, 201);
        let first = link_in_letter(&mail, 1).await;
        let mut sams = Passkey::new();
        let new = server
            .browser()
            .make(&first, called("Sam Ito"), &mut sams)
            .await;
        assert_eq!(new.onward(), "/");

        let (mut thief, mut thiefs) = (server.browser(), Passkey::new());
        let asked = thief.fill_in("/recover", &[("address", SAM)]).await;
        asked.onward();
        let letter = letter_with(&mail, SAM, "/recover/").await;
        let (_, link) = letter.split_once(ISSUER).unwrap();
        let link = link.split_whitespace().next().unwrap();
        let old = json!({ "old": "keep" });
        thief.make(link, old, &mut thiefs).await.onward();

        if goes_over {
            let sam = person_with(&mut owner, SAM).await;
            assert_eq!(owner.delete(&sam).await.status, 200);
            assert_eq!(owner.post(&invitations, &body).await.status, 201);
            // What says that a recovery was done comes before it or after.
            let mut again = first.clone();
            while again == first {
                tokio::time::sleep(Duration::from_millis(20)).await;
                let letter = letter_with(&mail, SAM, "/invitation/").await;
                let (_, after) = letter.split_once(ISSUER).unwrap();
                again = after.split_whitespace().next().unwrap().to_owned();
            }
            let mut lees = Passkey::new();
            let new = server
                .browser()
                .make(&again, called("Lee Park"), &mut lees)
                .await;
            assert_eq!(new.onward(), "/");
        } else {
            let (good, said) = run(&server.database, &["vouch", SAM, "--take-back"]);
            assert!(good, "{said}");
        }
        let verified = "SELECT count(*) FROM person_emails e JOIN people p ON p.id = e.person_id
            WHERE p.name = 'Sam Ito' AND e.verified_at IS NOT NULL";
        assert_eq!(server.database.value(verified).await, "0");

        // Kim hands Sam a link.
        let new = json!({ "address": "home@example.com", "send": false });
        let made = kim
            .post("/api/v1/organizations/southwind/invitations", &new)
            .await;
        let link = made.json()["link"].as_str().unwrap().to_owned();
        let link = link.strip_prefix(ISSUER).unwrap();
        let mut sam = server.browser();
        assert_eq!(sam.sign_in("/sign-in", &mut sams).await.status, 200);
        let page = sam.get(link).await;
        assert_eq!(boxes(&page)[0].1, "Passkey made in recovery");
        assert_eq!(boxes(&page).len(), 1);
        let joined = press_join_with(&mut sam, link, &page, |_| false).await;
        assert_eq!(joined.onward(), "/");
        let refused = server.browser().sign_in("/sign-in", &mut thiefs).await;
        assert_eq!(refused.status, 403);
        assert_eq!(
            server.browser().sign_in("/sign-in", &mut sams).await.status,
            200
        );
    }
}

/// Southwind invites Sam at the very address that the admin of Northwind reads. Nobody asks about that one,
/// and the passkey that the admin made as Sam is asked about all the same.
#[tokio::test]
async fn whoever_joins_at_the_address_that_an_admin_reads_is_asked_about_the_admins_passkey() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let work = "sam@northwind.example.com";
    let invited = owner
        .post(&format!("{HERE}/invitations"), &json!({ "address": work }))
        .await;
    assert_eq!(invited.status, 201, "{}", invited.body);
    let link = link_in_letter(&mail, 1).await;
    let mut sam = server.browser();
    let new = sam
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let person = person_with(&mut owner, work).await;
    let started = owner.post(&format!("{person}/recovery"), &json!({})).await;
    assert_eq!(started.status, 200, "{}", started.body);
    let back = link_in_letter(&mail, 2).await;
    let (mut thief, mut thiefs) = (server.browser(), Passkey::new());
    let old = json!({ "old": "keep" });
    thief.make(&back, old, &mut thiefs).await.onward();
    // They call it what everybody's first is called.
    let ways = thief.get("/ways-in").await;
    let (before, _) = ways
        .body
        .split_once("value=\"Passkey made in recovery\"")
        .unwrap();
    let (_, id) = before.rsplit_once("/ways-in/passkeys/").unwrap();
    let id = id.split_once('/').unwrap().0;
    let named = [("name", "First passkey")];
    let name = format!("/ways-in/passkeys/{id}/name");
    let named = thief.send_in(&name, &ways.form_token(), &named).await;
    assert_eq!(named.status, 303, "{}", named.body);

    let create = ["organization", "create", "Southwind", "--owner", work];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let page = sam.get(&link).await;
    let asks: Vec<_> = boxes(&page).into_iter().map(|one| one.1).collect();
    assert_eq!(asks, ["First passkey"]);
    assert!(
        page.body.contains("The passkey you just used stays."),
        "{}",
        page.body
    );
    let gets_in = "Whoever reads its mail can get into Southwind as you.";
    assert!(!page.body.contains(gets_in), "{}", page.body);
    let codes = r#"{"methods":["passkey","email_code"],"second_step":false}"#;
    let codes = format!("UPDATE organizations SET rules = '{codes}' WHERE name = 'southwind'");
    server.database.run(codes).await;
    let page = sam.get(&link).await;
    assert!(page.body.contains(gets_in), "{}", page.body);
    let joined = press_join_with(&mut sam, &link, &page, |_| false).await;
    assert_eq!(joined.onward(), "/");
    assert!(members(&server).await.contains("southwind Sam Ito"));
    assert_eq!(thief.get("/apps").await.status, 303);
    let refused = server.browser().sign_in("/sign-in", &mut thiefs).await;
    assert_eq!(refused.status, 403);
}

/// They forgot one, and go back. What they ticked is still ticked, and only that. A link cannot tick anything.
#[tokio::test]
async fn whoever_goes_back_finds_what_they_ticked() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let two = "INSERT INTO person_emails (id, person_id, address, verified_at)
        SELECT gen_random_uuid(), p.id, a.address, now()
        FROM people p, (VALUES ('one@example.com'), ('two@example.com')) a (address)";
    server.database.run(two).await;
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let ticked = |page: &Page| {
        let boxes = page.body.split("<input type=\"checkbox\" ").skip(1);
        let ticked = boxes.filter(|one| one.split_once('>').unwrap().0.contains(" checked"));
        ticked
            .map(|one| {
                let (_, what) = one.split_once("<b class=\"address\">").unwrap();
                what.split_once("</b>").unwrap().0.to_owned()
            })
            .collect::<Vec<_>>()
    };
    let page = owner.get(&link).await;
    assert_eq!(boxes(&page).len(), 2, "{}", page.body);
    assert!(ticked(&page).is_empty(), "{}", page.body);
    // The passkey they used is no row, and no other is either, so nothing is said of it.
    assert!(!page.body.contains("The passkey you just used"));
    let mut names = sent_along(&page);
    let one = boxes(&page)
        .into_iter()
        .find(|one| one.1 == "one@example.com");
    let one = one.unwrap().0;
    names.push(one.clone());
    let crafted = owner.get(&format!("{link}?{one}=yes&back=yes")).await;
    assert!(ticked(&crafted).is_empty(), "{}", crafted.body);

    let stops = press(&mut owner, &link, &page, &names).await;
    assert!(
        stops.body.contains("<title>This stops working</title>"),
        "{}",
        stops.body
    );
    let mut back = sent_along(&stops);
    back.retain(|name| name != "sure");
    assert!(stops.body.contains("name=\"back\" value=\"yes\""));
    back.push("back".to_owned());
    let again = press(&mut owner, &link, &stops, &back).await;
    assert_eq!(again.status, 200, "{}", again.body);
    assert_eq!(ticked(&again), ["one@example.com"]);
    let new = "Something here is new";
    assert!(!again.body.contains(new), "{}", again.body);
    // What the page did not ask about is new.
    back.retain(|name| !name.ends_with(one.strip_prefix("mine-").unwrap()));
    let again = press(&mut owner, &link, &stops, &back).await;
    assert!(again.body.contains(new), "{}", again.body);
    let left = "SELECT count(verified_at) FROM person_emails";
    assert_eq!(server.database.value(left).await, "2");
    // Nor does somebody else's page go back in this browser.
    let other = [("session", "x"), ("back", "yes")];
    let other = owner
        .send_in(&format!("{link}/join"), &page.form_token(), &other)
        .await;
    assert_eq!(other.status, 409, "{}", other.body);
}

/// Somebody who did not tick an address of theirs has no way back to it without a mail server, but for
/// whoever runs the machine. An admin who asks for it is not them, so the operator reads what was said.
#[tokio::test]
async fn an_address_that_was_given_up_counts_again_only_after_the_operator_reads_so() {
    let server = Server::start().await;
    let (_, _) = server.set_up().await;
    let create = ["organization", "create", "Southwind", "--owner", SAM];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut sam = server.browser();
    let new = sam
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    assert!(run(&server.database, &["vouch", SAM, "--yes"]).0);
    let other = "sam@books.example.com";
    let create = ["organization", "create", "Harbor Books", "--owner", other];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let page = sam.get(&link).await;
    assert!(!page.body.contains("other devices"), "{}", page.body);
    let none = sent_along(&page);
    let stops = press(&mut sam, &link, &page, &none).await;
    let says = "only whoever runs it can give you an address back";
    assert!(stops.body.contains(says), "{}", stops.body);
    let joined = press_join_with(&mut sam, &link, &page, |_| false).await;
    assert_eq!(joined.onward(), "/");

    let verified = "SELECT count(*) FROM person_emails WHERE verified_at IS NOT NULL";
    let (good, said) = run(&server.database, &["vouch", SAM]);
    assert!(!good && said.contains("[not_sure]"), "{said}");
    assert!(said.contains("that it is not theirs"), "{said}");
    assert!(said.contains("So ask them, and nobody else"), "{said}");
    assert_eq!(server.database.value(verified).await, "0");
    // A program is told so too.
    let given_up = "SELECT to_char(given_up_at AT TIME ZONE 'UTC', 'YYYY-MM-DD') FROM person_emails
        WHERE given_up_at IS NOT NULL";
    let given_up = server.database.value(given_up).await;
    let (good, said) = run(&server.database, &["vouch", SAM, "--yes", "--json"]);
    let said: Value = serde_json::from_str(&said).unwrap();
    let at = said["gave_it_up_at"].as_str().unwrap();
    assert!(
        good && said["counts"] == true && at.starts_with(&given_up),
        "{said}"
    );
    let again = "UPDATE person_emails SET given = false, given_up_at = now(), verified_at = NULL
        WHERE address = 'sam@example.com'";
    server.database.run(again).await;
    let (good, said) = run(&server.database, &["vouch", SAM, "--yes"]);
    assert!(good && said.contains("They had said on"), "{said}");
    assert_eq!(server.database.value(verified).await, "1");
    // From then on it is theirs like any other.
    assert!(run(&server.database, &["vouch", SAM, "--take-back"]).0);
    let (good, said) = run(&server.database, &["vouch", SAM]);
    assert!(!good && said.contains("They typed it themselves"), "{said}");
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
        // An app that goes by the address knows it, whoever has it by now.
        assert!(
            made["notes"].to_string().contains("close the old account"),
            "{made}"
        );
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
    assert!(at("Sign in to join") < at("I am new here, or cannot sign in that way any more"));
    assert!(!page.body.contains("Make your passkey"), "{}", page.body);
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
    // It counts as that of who they were, who belongs nowhere any more, and that is said first.
    let (good, said) = run(&server.database, &["vouch", SAM]);
    let from = "It counts now as the address of Sam Ito (northwind-dental: has left), who belongs to no organization";
    assert!(!good && said.contains(from), "{said}");
    // Whoever was disabled keeps it, as when somebody new is invited, and the operator reads why.
    let disabled = |at: &str| {
        let who = "(SELECT person_id FROM person_emails WHERE verified_at IS NOT NULL)";
        format!("UPDATE people SET disabled_at = {at} WHERE id = {who}")
    };
    server.database.run(disabled("now()")).await;
    let (good, said) = run(&server.database, &vouch);
    assert!(
        !good && said.contains("is disabled and so keeps it"),
        "{said}"
    );
    assert!(said.contains("address_of_somebody_disabled"), "{said}");
    server.database.run(disabled("NULL")).await;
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
        "host": "127.0.0.1", "port": 2525, "security": "tls",
        "login": "northwind", "password": "correct-horse-battery",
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
    // Signing in again would lose what was typed, so the names are asked afterwards.
    assert!(!page.body.contains("given_name"), "{}", page.body);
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
    // The button without one leads to a page that asks for it.
    let asks = press_join(&mut browser, &link, &page).await;
    assert!(
        asks.body.contains("Make a passkey to join"),
        "{}",
        asks.body
    );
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

/// With a password they sign in at their address, and say that it is not theirs alone.
#[tokio::test]
async fn whoever_keeps_no_address_makes_a_passkey_to_join() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let rules = "UPDATE organizations
        SET rules = '{\"methods\": [\"password\"], \"second_step\": false}'";
    let made = owner
        .post(&format!("{HERE}/invitations"), &json!({ "address": SAM }))
        .await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = link_in_letter(&mail, 1).await;
    let create = ["organization", "create", "Southwind", "--owner"];
    let create = [&create[..], &["work@example.com"]].concat();
    let other = link_in(&run(&server.database, &create).1).unwrap();
    server.database.run(rules).await;
    let mut sam = server.browser();
    let typed = [("name", "Sam Ito"), ("password", "seven green boats")];
    let new = sam.fill_in(&format!("{link}/password"), &typed).await;
    assert_eq!(new.onward(), "/");

    let page = sam.get(&other).await;
    // They have just typed the password, so it is not asked about.
    let asks: Vec<_> = boxes(&page).into_iter().map(|one| one.1).collect();
    assert_eq!(asks, [SAM]);
    let page = press_join_with(&mut sam, &other, &page, |_| false).await;
    for says in ["This stops working", SAM, "Make a passkey and join"] {
        assert!(page.body.contains(says), "{says} {}", page.body);
    }
    assert!(!page.body.contains("Go on"), "{}", page.body);
    // A letter can bring the address back.
    assert!(!page.body.contains("sends no mail here"), "{}", page.body);
    // Without the script it comes back with what stops working, and with what they said.
    assert!(!page.body.contains(SCRIPT_LOST));
    let again = sam.press_without_script(&page, &[]).await;
    assert_eq!(again.status, 200, "{}", again.body);
    for says in ["This stops working", SAM, SCRIPT_LOST] {
        assert!(again.body.contains(says), "{says} {}", again.body);
    }
    assert_eq!(sent_along(&again), sent_along(&page));
    assert!(
        sent_along(&page)
            .iter()
            .any(|name| name.starts_with("asked-"))
    );
    // Where they were not asked about it, they are.
    let unseen = Page {
        body: page.body.replace("asked-", "passed-"),
        ..page
    };
    let asks = sam.press_without_script(&unseen, &[]).await;
    assert_eq!(asks.status, 409);
    assert!(asks.body.contains("Something here is new"), "{}", asks.body);
    let page = again;
    let (form, session) = (page.form_token(), hidden(&page, "session"));
    let data = json!({ "session": session });
    let sent = json!({ "form": form, "data": data });
    let refused = sam.post(&format!("{other}/start"), &sent).await;
    assert_eq!(refused.status, 409);
    assert_eq!(refused.json()["code"], "own_means_unseen");
    let mut passkey = Passkey::new();
    let mut data = json!({ "session": session });
    for name in sent_along(&page) {
        data[name] = json!("yes");
    }
    assert_eq!(sam.make(&other, data, &mut passkey).await.onward(), "/");
    let verified = "SELECT count(*) FROM person_emails WHERE verified_at IS NOT NULL";
    assert_eq!(server.database.value(verified).await, "0");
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

    // Somebody whose address was another's says first that they are new.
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
    assert!(page.body.contains("cannot sign in that way any more"));
    assert!(!page.body.contains("data-passkey"));
    let page = other.get(&format!("{link}?new")).await;
    let again = other
        .press_without_script(&page, &[("name", "Sam Ito")])
        .await;
    assert!(again.body.contains(&value("Sam Ito")) && again.body.contains(SCRIPT_LOST));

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
    assert!(!without_tokens(&mail.letters()[0].text).contains("evil"));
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
    assert!(seen[0].contains("ask an admin there to send it again"));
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

/// Refusal R12. The same when Sam had a password. A code goes with it as a second thing, and is not enough
/// for somebody who does not know it.
#[tokio::test]
async fn whoever_has_the_mailbox_does_not_get_in_beside_a_password_that_they_do_not_know() {
    const PASSWORD: &str = "eight red kites here";
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let rules = "UPDATE organizations SET rules =
        '{\"methods\": [\"passkey\", \"password\", \"email_code\"], \"second_step\": false}'";
    server.database.run(rules).await;
    let (invitations, body) = (format!("{HERE}/invitations"), json!({ "address": SAM }));
    assert_eq!(owner.post(&invitations, &body).await.status, 201);
    let link = link_in_letter(&mail, 1).await;
    let mut sam = server.browser();
    let typed = [("name", "Sam Ito"), ("password", PASSWORD)];
    let done = sam.fill_in(&format!("{link}/password"), &typed).await;
    assert_eq!(done.onward(), "/");
    let people = owner.get(&format!("{HERE}/people")).await.json();
    let mut people = people["items"].as_array().unwrap().iter();
    let id = people.find(|one| one["address"] == SAM).unwrap()["id"].clone();
    let ended = owner
        .delete(&format!("{HERE}/people/{}", id.as_str().unwrap()))
        .await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    assert_eq!(owner.post(&invitations, &body).await.status, 201);
    let link = link_in_letter(&mail, 2).await;

    let mut lee = server.browser();
    let asked = lee.fill_in("/sign-in/code", &[("address", SAM)]).await;
    let code = digits_in_letter(&mail, 3, SAM).await;
    let shown = lee.fill_in(&asked.onward(), &[("code", &code)]).await;
    assert_eq!(shown.onward(), "/");
    // Nothing of Sam's is changed or taken along without the password.
    let to = lee.get("/ways-in").await.onward();
    assert_eq!(to, "/sign-in/password?then=ways-in");
    let page = lee.get(&link).await;
    assert!(page.body.contains("Sign in again to"), "{}", page.body);
    let sent = [("session", &*hidden(&page, "session"))];
    let button = format!("{link}/join");
    let joined = lee.send_in(&button, &page.form_token(), &sent).await;
    let to = joined.onward();
    assert!(to.starts_with("/sign-in/password"), "{to}");
    assert_eq!(members(&server).await, "northwind-dental Robin Vega");

    // They join as somebody new, also from there, and the address is no longer Sam's.
    let page = lee.get(&format!("{link}?new")).await;
    assert_eq!(page.status, 200);
    let new = &mut Passkey::new();
    let done = lee.make(&link, called("Lee Park"), new).await;
    assert_eq!(done.onward(), "/");
    assert_eq!(
        members(&server).await,
        "northwind-dental Robin Vega, northwind-dental Lee Park"
    );
    let typed = [("address", SAM), ("password", PASSWORD)];
    let page = server.browser().fill_in("/sign-in/password", &typed).await;
    assert_eq!(page.status, 403, "{}", page.body);
}

/// An admin who reads Sam's mail got in as Sam with a passkey of their own, and removed it again. Their
/// session stays, and nothing of it is left to ask Sam about.
#[tokio::test]
async fn whoever_got_in_and_removed_what_they_used_does_not_come_along() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let work = "sam@northwind.example.com";
    let new = json!({ "address": work });
    let invited = owner.post(&format!("{HERE}/invitations"), &new).await;
    assert_eq!(invited.status, 201, "{}", invited.body);
    let link = link_in_letter(&mail, 1).await;
    let mut sams = Passkey::new();
    let new = server
        .browser()
        .make(&link, called("Sam Ito"), &mut sams)
        .await;
    assert_eq!(new.onward(), "/");
    let person = person_with(&mut owner, work).await;
    let started = owner.post(&format!("{person}/recovery"), &json!({})).await;
    assert_eq!(started.status, 200, "{}", started.body);
    let back = link_in_letter(&mail, 2).await;
    let (mut thief, mut thiefs) = (server.browser(), Passkey::new());
    let old = json!({ "old": "keep" });
    thief.make(&back, old, &mut thiefs).await.onward();
    let theirs = "SELECT id FROM passkeys ORDER BY created_at DESC LIMIT 1";
    let theirs = server.database.value(theirs).await;
    let form = thief.get("/ways-in").await.form_token();
    let remove = format!("/ways-in/passkeys/{theirs}/remove");
    let removed = thief.send_in(&remove, &form, &[]).await;
    assert_eq!(removed.status, 303, "{}", removed.body);

    // Southwind has the usual rules. Sam signs in, is asked nothing, and joins.
    let create = ["organization", "create", "Southwind", "--owner", work];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut sam = server.browser();
    sam.sign_in("/sign-in", &mut sams).await.onward();
    let page = sam.get(&link).await;
    let asked = boxes(&page);
    // Nobody else would know why they are signed out there.
    let says = "On your other devices you sign in again.";
    assert!(page.body.contains(says), "{}", page.body);
    let joined = press_join_with(&mut sam, &link, &page, |_| false).await;
    assert_eq!(joined.onward(), "/");

    let there = thief.get("/api/v1/organizations/southwind/people").await;
    assert_ne!(there.status, 200, "asked {asked:?}: {}", there.body);
}

/// Ticket 25b. The organization has no mail server of its own, so the letter that somebody asks for access goes
/// through that of the installation, which the program itself has to know of where it passes requests on.
#[tokio::test]
async fn an_admin_hears_of_who_asks_through_the_installations_mail_server() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    run(&server.database, &["vouch", "robin@example.com", "--yes"]);
    let made = json!({ "name": "wiki", "title": "Wiki",
        "oidc": { "redirect_addresses": ["https://wiki.example.com/callback"] } });
    let made = owner.post(&format!("{HERE}/apps"), &made).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let sam = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e";
    let joins = format!(
        "INSERT INTO people (id, name) VALUES ('{sam}', 'Sam Ito');
        INSERT INTO memberships (id, organization_id, person_id, name, address)
        SELECT '{sam}', id, '{sam}', 'Sam Ito', '{SAM}' FROM organizations"
    );
    server.database.run(joins).await;
    let wiki = server.database.value("SELECT id FROM apps").await;
    let (person, wiki) = (sam.parse().unwrap(), wiki.parse().unwrap());
    let why = Some("Look at https://example.org");
    let asked = server.store.ask_for_access(
        PersonId::from_uuid(person),
        AppId::from_uuid(wiki),
        "Wiki",
        why,
        None,
        OffsetDateTime::now_utc(),
    );
    asked.await.unwrap();
    until("the owner has the letter", async || {
        !mail.letters().is_empty()
    })
    .await;
    let letters = mail.letters();
    let to: Vec<_> = letters.iter().map(|letter| letter.to.as_str()).collect();
    assert_eq!(to, ["robin@example.com"]);
    let text = &letters[0].text;
    assert!(
        text.contains(&format!(
            "Sam Ito ({SAM}) asks for access to Wiki at Northwind Dental. Nothing here shows"
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!("{ISSUER}/console/northwind-dental")),
        "{text}"
    );
    assert!(!text.contains("example.org"), "{text}");
    assert!(
        text.contains("This is the only letter while anybody waits"),
        "{text}"
    );

    // And each answer goes to whoever asked, once: also when nobody knew that they ask.
    run(&server.database, &["vouch", SAM, "--yes"]);
    let answers = || {
        let all = mail.letters().into_iter();
        let all = all.filter(|letter| letter.to == SAM);
        all.map(|letter| letter.text.replace("\r\n", "\n"))
            .collect::<Vec<_>>()
    };
    let requests = format!("{HERE}/access-requests");
    let waits = owner.get(&requests).await.json();
    let decline = format!(
        "{requests}/{}/decline",
        waits["items"][0]["id"].as_str().unwrap()
    );
    let reason = json!({ "reason": "Call pay.example.org." });
    assert_eq!(owner.post(&decline, &reason).await.status, 200);
    until("the answer no is there", async || answers().len() == 1).await;
    let no = &answers()[0];
    let says = "You asked for access to Wiki. The answer is no. The reason is with your apps";
    assert!(
        no.contains(says) && no.contains(&format!("{ISSUER}/apps")),
        "{no}"
    );
    assert!(!no.contains("example.org"), "{no}");

    server.database.run("DELETE FROM asked_access").await;
    let asked = server.store.ask_for_access(
        PersonId::from_uuid(person),
        AppId::from_uuid(wiki),
        "Wiki",
        None,
        None,
        OffsetDateTime::now_utc(),
    );
    asked.await.unwrap();
    let give = json!({ "app": "wiki", "person": sam });
    let given = owner.post(&format!("{HERE}/access"), &give).await;
    assert_eq!(given.status, 201, "{}", given.body);
    until("the answer yes is there", async || answers().len() == 2).await;
    let yes = &answers()[1];
    let says = "Hello Sam Ito,

You asked for access to Wiki. The answer is yes: it is open to you.";
    assert!(yes.contains(says), "{yes}");
    let waiting = "SELECT count(*) FROM jobs WHERE done_at IS NULL";
    until("nothing is left to do", async || {
        server.database.value(waiting).await == "0"
    })
    .await;
    assert_eq!(answers().len(), 2);
}

/// Whoever joins may give a first and a last name, both, one or none, and the app reads exactly what the
/// organization that they come through has. Nothing is put into the fields from a name.
#[tokio::test]
async fn whoever_joins_may_give_a_first_and_a_last_name() {
    const PASSWORD: &str = "eight red kites here";
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let told = |claims: &Value| {
        let part = |name: &str| {
            claims
                .get(name)
                .map(|part| part.as_str().unwrap().to_owned())
        };
        (part("given_name"), part("family_name"))
    };
    let some = |part: &str| Some(part.to_owned());
    let one_step = "UPDATE organizations
        SET rules = '{\"methods\": [\"passkey\", \"password\"], \"second_step\": false}'";
    server.database.run(one_step).await;
    const EMPTY: [&str; 2] = [
        "autocomplete=\"given-name\" value=\"\"",
        "autocomplete=\"family-name\" value=\"\"",
    ];
    let sam = json!({ "address": SAM, "name": "Sam Ito", "groups": ["staff"] });
    let made = owner.post(&format!("{HERE}/invitations"), &sam).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = link_in_letter(&mail, 1).await;
    let mut browser = server.browser();
    let to = format!("{link}/password");
    let page = browser.get(&to).await;
    assert!(
        EMPTY.iter().all(|one| page.body.contains(one)),
        "{}",
        page.body
    );

    // What is refused of a name is refused here, said beside the field, and nothing typed is lost.
    let long = "x".repeat(201);
    let fields = [
        ("name", "Sam Ito"),
        ("given_name", "Sam"),
        ("family_name", long.as_str()),
        ("password", PASSWORD),
    ];
    let again = browser.fill_in(&to, &fields).await;
    assert_eq!(again.status, 422, "{}", again.body);
    assert!(again.body.contains("Use at most 200 characters"));
    assert!(again.body.contains("value=\"Sam\""), "{}", again.body);

    // One of the two, and the other holds only what cannot be seen.
    let fields = [
        ("name", "Sam Ito"),
        ("given_name", " Sam "),
        ("family_name", "\u{200b}"),
        ("password", PASSWORD),
    ];
    let done = browser.fill_in(&to, &fields).await;
    assert_eq!(done.onward(), "/", "{}", done.body);
    assert_eq!(
        told(&app.opened_by(&mut browser).await),
        (some("Sam"), None)
    );

    // Somebody new with a passkey, elsewhere. What they say there is not said here, and is not put into
    // the fields when they join here.
    let private = "private@example.com";
    let create = ["organization", "create", "Southwind", "--owner", private];
    let link = link_in(&run(&server.database, &create).1).unwrap();
    let mut other = server.browser();
    let fields = json!({ "name": "Kim Lee", "given_name": "Kim", "family_name": "Lee" });
    let new = other.make(&link, fields, &mut Passkey::new()).await;
    assert_eq!(new.onward(), "/");
    let work = json!({ "address": "kim@example.com", "name": "Kim", "groups": ["staff"] });
    let link = invite(&mut owner, work).await;
    let page = other.get(&link).await;
    assert!(
        EMPTY.iter().all(|one| page.body.contains(one)),
        "{}",
        page.body
    );
    // What is typed goes along to the page that says what stops working, and from there.
    let (form, session) = (page.form_token(), hidden(&page, "session"));
    let mut body = format!("form={form}&session={session}&given_name=&family_name=Lee-Work");
    for name in sent_along(&page) {
        body += &format!("&{name}=yes");
    }
    for (name, _) in boxes(&page) {
        body += &format!("&{name}=yes");
    }
    let done = other.submit(&format!("{link}/join"), body).await;
    assert_eq!(done.onward(), "/", "{}", done.body);
    assert_eq!(
        told(&app.opened_by(&mut other).await),
        (None, some("Lee-Work"))
    );

    let kept =
        "SELECT string_agg(coalesce(given_name, '-') || ' ' || coalesce(family_name, '-'), ', '
        ORDER BY created_at) FROM memberships";
    assert_eq!(
        server.database.value(kept).await,
        "- -, Sam -, Kim Lee, - Lee-Work"
    );
}

/// Whoever is invited chose the address. In the command it stands only when it is one plain word.
#[tokio::test]
async fn the_command_that_takes_an_address_back_has_a_plain_word_in_it() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    for (address, word) in [
        ("sam+home@example.com", "sam+home@example.com"),
        ("sam&kim@example.com", "ADDRESS"),
    ] {
        let link = invite(&mut owner, json!({ "address": address })).await;
        let mut browser = server.browser();
        let mut passkey = Passkey::new();
        browser.make(&link, called("Sam Ito"), &mut passkey).await;
        let (good, said) = run(&server.database, &["vouch", address, "--yes"]);
        assert!(good && said.starts_with(address), "{said}");
        let command = format!("\"hallkeep vouch {word} --take-back\"");
        assert!(said.contains(&command), "{said}");

        let title = format!("Of {address}");
        let create = ["organization", "create", &title, "--owner", address];
        let (good, said) = run(&server.database, &create);
        assert!(
            good && said.contains(&format!("to {address} and")),
            "{said}"
        );
        let command = format!("\"hallkeep invitation send-again {word}\"");
        assert!(said.contains(&command), "{said}");
    }
}

/// Ticket 42: whoever is to own an app's new customer reads who sees that they use the app, before they join, and
/// has it by joining.
#[tokio::test]
async fn the_owner_of_an_apps_new_customer_has_the_app_by_joining() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let app = App::add(&mut owner).await;
    let lakeside = json!({ "title": "Lakeside Bakery", "owner": SAM, "their_id": "shop-7" });
    let made = owner
        .post(&format!("{HERE}/apps/wiki/customers"), &lakeside)
        .await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = made.json()["link"].as_str().unwrap().to_owned();
    let link = link.strip_prefix(ISSUER).unwrap().to_owned();

    let mut browser = server.browser();
    let page = browser.get(&link).await;
    for shown in [
        "Join Lakeside Bakery",
        "You can open Wiki once you join.",
        "Somebody there chose that name, and nobody has checked it. Whoever runs it sees your name and address, and what you do in Wiki belongs to it. Join only if you expected this.",
        "Northwind Dental sees who there uses Wiki.",
        "The server of Wiki may invite people there, and give and take access to Wiki.",
    ] {
        assert!(page.body.contains(shown), "{shown}: {}", page.body);
    }
    let mut passkey = Passkey::new();
    let done = browser.make(&link, called("Sam Ito"), &mut passkey).await;
    assert_eq!(done.onward(), "/");
    let claims = app.opened_by(&mut browser).await;
    assert_eq!(claims["organization"]["id"], made.json()["id"], "{claims}");

    let found = owner
        .get(&format!("{HERE}/apps/wiki/customers?their_id=shop-7"))
        .await;
    assert_eq!(found.json()["items"][0]["id"], made.json()["id"]);
}

/// Refusal R69: an invitation gives only the app that its organization is a customer of, while it has it open, and
/// only where it is named. An agent that names it waits where giving it would.
#[tokio::test]
async fn an_invitation_gives_only_the_app_that_its_organization_is_a_customer_of() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    // The app's own organization is nobody's customer.
    let named = json!({ "address": "kim@example.com", "app": "wiki", "send": false });
    let refused = owner.post(&format!("{HERE}/invitations"), &named).await;
    assert_eq!(refused.json()["code"], "not_the_customers_app");

    let lakeside = json!({ "title": "Lakeside Bakery", "owner": SAM });
    let made = owner
        .post(&format!("{HERE}/apps/wiki/customers"), &lakeside)
        .await
        .json();
    let link = made["link"].as_str().unwrap().strip_prefix(ISSUER).unwrap();
    let mut sam = server.browser();
    let mut passkey = Passkey::new();
    let done = sam.make(link, called("Sam Ito"), &mut passkey).await;
    assert_eq!(done.onward(), "/");
    let there = format!("/api/v1/organizations/{}", made["id"].as_str().unwrap());
    let invitations = format!("{there}/invitations");
    let of = sam.get("/api/v1/me").await.json()["organizations"][0]["customer_of"].take();
    assert_eq!(
        (&of["title"], &of["from"]),
        (&json!("Wiki"), &json!("Northwind Dental"))
    );
    let wiki = of["app"].as_str().unwrap().to_owned();

    for (address, app) in [("ana@example.com", None), ("kim@example.com", Some("wiki"))] {
        let mut new = json!({ "address": address, "send": false });
        if let Some(app) = app {
            new["app"] = json!(app);
        }
        let invited = sam.post(&invitations, &new).await;
        assert_eq!(invited.status, 201, "{}", invited.body);
        let invited = invited.json();
        assert_eq!(invited["app"]["title"].as_str(), app.map(|_| "Wiki"));
        let link = invited["link"].as_str().unwrap().strip_prefix(ISSUER);
        let mut theirs = server.browser();
        let shown = theirs.get(link.unwrap()).await.body;
        let says = shown.contains("You can open Wiki once you join.");
        assert_eq!(says, app.is_some(), "{shown}");
        let done = theirs
            .make(link.unwrap(), called("New Here"), &mut Passkey::new())
            .await;
        assert_eq!(done.onward(), "/");
        let given = format!(
            "SELECT count(*)::text FROM access a JOIN memberships m ON m.id = a.membership_id
            WHERE m.address = '{address}' AND a.app_id = '{wiki}'"
        );
        let given = server.database.value(&given).await;
        assert_eq!(given, if app.is_some() { "1" } else { "0" }, "{address}");
    }
    let log = sam
        .get(&format!("{there}/audit-log?kind=invitation_made"))
        .await;
    let told = "invited kim@example.com with the role member, to open Wiki once they join";
    assert!(log.body.contains(told), "{}", log.body);

    // Not another app, also one of their own.
    let desk = json!({ "name": "desk", "title": "Desk", "oidc": { "public": true } });
    assert_eq!(sam.post(&format!("{there}/apps"), &desk).await.status, 201);
    let other = json!({ "address": "lee@example.com", "app": "desk", "send": false });
    let refused = sam.post(&invitations, &other).await;
    assert_eq!(refused.json()["code"], "not_the_customers_app");

    // Giving a member the app is done at once by an agent, and so is inviting one who is to have it. One who is
    // to be an admin waits, and whoever says yes reads that they get the app.
    let key = json!({ "agent": "ops", "role": "admin", "expires_in_days": 1 });
    let key = sam.post(&format!("{there}/keys"), &key).await.json();
    let key = key["secret"].as_str().unwrap().to_owned();
    for (role, answered) in [("member", 201), ("admin", 202)] {
        let new = json!({ "address": format!("{role}@example.com"), "role": role, "app": "wiki" });
        let url = format!("{}{invitations}", server.base);
        let asked = server.http.post(url).bearer_auth(&key).json(&new);
        let asked = asked.send().await.unwrap();
        assert_eq!(asked.status().as_u16(), answered, "{role}");
        let asked: Value = asked.json().await.unwrap();
        if answered == 202 {
            let page = asked["approval"]["page"].as_str().unwrap();
            let page = sam.get(page.strip_prefix(ISSUER).unwrap()).await.body;
            let said = "They can open the app &#34;Wiki&#34; (wiki) once they join.";
            assert!(page.contains(said), "{page}");
        }
    }

    // Nor the app once the customer has closed it.
    let closed = sam
        .delete(&format!("{there}/apps-from-others/{wiki}"))
        .await;
    assert_eq!(closed.status, 200, "{}", closed.body);
    let me = sam.get("/api/v1/me").await.json();
    assert!(me["organizations"][0]["customer_of"].is_null(), "{me}");
    let late = json!({ "address": "late@example.com", "app": wiki, "send": false });
    let refused = sam.post(&invitations, &late).await;
    assert_eq!(refused.json()["code"], "app_not_found", "{}", refused.body);
}

/// Ticket 43: the pages of an invitation that brings an app look as the app does, also those that few see: the
/// one for a password, and the one that is shown again when something is new.
#[tokio::test]
async fn the_password_page_and_something_is_new_look_as_the_app_too() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let look = json!({ "colour": "#990000", "line": "Ask the wiki desk." });
    let said = owner.patch(&format!("{HERE}/apps/wiki/look"), &look).await;
    assert_eq!(said.status, 200, "{}", said.body);
    let as_the_app = |page: &Page| {
        for part in [
            "/look/990000.css",
            "Ask the wiki desk.",
            "<bdi>Northwind Dental</bdi> says",
        ] {
            assert!(page.body.contains(part), "{part}: {}", page.body);
        }
    };
    let customers = format!("{HERE}/apps/wiki/customers");

    let sam = json!({ "address": SAM, "name": "Sam Ito" });
    let invitations = format!("{HERE}/invitations");
    assert_eq!(owner.post(&invitations, &sam).await.status, 201);
    let first = link_in_letter(&mail, 1).await;
    let mut sam = server.browser();
    let mut passkey = Passkey::new();
    let done = sam.make(&first, called("Sam Ito"), &mut passkey).await;
    assert_eq!(done.onward(), "/");

    let lakeside = json!({ "title": "Lakeside Bakery", "owner": "kim@example.com" });
    let made = owner.post(&customers, &lakeside).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let link = link_in_letter(&mail, 2).await;
    // A new customer takes no password until it says so.
    let id = made.json()["id"].as_str().unwrap().to_owned();
    server
        .database
        .run(format!(
            "UPDATE organizations SET rules = '{{\"methods\": [\"password\"], \"second_step\": false}}'
            WHERE id = '{id}'"
        ))
        .await;
    let mut kim = server.browser();
    let by_password = format!("{link}/password");
    let page = kim.get(&by_password).await;
    assert_eq!(page.status, 200, "{}", page.body);
    as_the_app(&page);
    // The same page again, with what is wrong on it.
    let short = [("name", "Kim Aziz"), ("password", "short")];
    let wrong = kim.send_in(&by_password, &page.form_token(), &short).await;
    assert!(wrong.body.contains("class=\"wrong\""), "{}", wrong.body);
    as_the_app(&wrong);

    let harbour = json!({ "title": "Harbour Books", "owner": SAM });
    assert_eq!(owner.post(&customers, &harbour).await.status, 201);
    let link = link_in_letter(&mail, 3).await;
    let before = sam.get(&link).await;
    as_the_app(&before);
    // A passkey that is made for them while the page is open is something new.
    let person = person_with(&mut owner, SAM).await;
    let started = owner.post(&format!("{person}/recovery"), &json!({})).await;
    assert_eq!(started.status, 200, "{}", started.body);
    let back = link_in_letter(&mail, 4).await;
    let mut other = Passkey::new();
    let done = server
        .browser()
        .make(&back, json!({ "old": "keep" }), &mut other)
        .await;
    assert_eq!(done.onward(), "/");
    let again = press_join(&mut sam, &link, &before).await;
    assert_eq!(again.status, 409, "{}", again.body);
    assert!(
        again.body.contains("Something here is new"),
        "{}",
        again.body
    );
    as_the_app(&again);
    // What stops working when they keep nothing of it.
    let stops = press(&mut sam, &link, &again, &sent_along(&again)).await;
    assert!(stops.body.contains("This stops working"), "{}", stops.body);
    as_the_app(&stops);
}

/// Ticket 43: the letter of an invitation has the title and the colour that its page has, its organization's or
/// its app's, and its subject says where the sign-in is beside the title.
#[tokio::test]
async fn the_letter_of_an_invitation_looks_as_its_page_does() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let letter = async |letters| {
        link_in_letter(&mail, letters).await;
        mail.letters().pop().unwrap().text
    };

    // With no look there is the title, and no colour.
    let invitations = format!("{HERE}/invitations");
    let kim = json!({ "address": "kim@example.com" });
    assert_eq!(owner.post(&invitations, &kim).await.status, 201);
    let plain = letter(1).await;
    for part in [
        "Subject: Join Northwind Dental at login.example.com\r\n",
        "<bdi>Northwind Dental</bdi></p>",
        "This is the sign-in at login.example.com.",
    ] {
        assert!(plain.contains(part), "{part}: {plain}");
    }

    let look = json!({ "colour": "#1a7f64" });
    let said = owner.patch(&format!("{HERE}/look"), &look).await;
    assert_eq!(said.status, 200, "{}", said.body);
    let sam = json!({ "address": SAM });
    assert_eq!(owner.post(&invitations, &sam).await.status, 201);
    let ours = letter(2).await;
    assert!(ours.contains("background:#1a7f64;color:#"), "{ours}");

    // The one that brings an app is in the app's colour, under its owner's title.
    let look = json!({ "colour": "#990000" });
    let said = owner.patch(&format!("{HERE}/apps/wiki/look"), &look).await;
    assert_eq!(said.status, 200, "{}", said.body);
    let lakeside = json!({ "title": "Lakeside Bakery", "owner": "lee@example.com" });
    let customers = format!("{HERE}/apps/wiki/customers");
    assert_eq!(owner.post(&customers, &lakeside).await.status, 201);
    let theirs = letter(3).await;
    assert!(theirs.contains("background:#990000;color:#"), "{theirs}");
    assert!(
        theirs.contains("<bdi>Northwind Dental</bdi></p>"),
        "{theirs}"
    );
    assert!(!theirs.contains("#1a7f64"), "{theirs}");

    // Through the organization's own mail server it looks the same. A long title is cut in the subject.
    let named = |title: &str| {
        let change =
            format!("UPDATE organizations SET title = '{title}' WHERE name = 'northwind-dental'");
        server.database.run(change)
    };
    let own = TestServer::start(Security::None, Answers::default()).await;
    let its =
        json!({ "host": "127.0.0.1", "port": 2525, "security": "none", "sender": "a@example.com" });
    let set = owner.patch(&format!("{HERE}/mail"), &its).await;
    assert_eq!(set.status, 200, "{}", set.body);
    // The test's one listens where no setting may lead.
    let there = format!("UPDATE mail_settings SET port = {}", own.port);
    server.database.run(there).await;
    named(&"N".repeat(70)).await;
    let pia = json!({ "address": "pia@example.com" });
    assert_eq!(owner.post(&invitations, &pia).await.status, 201);
    link_in_letter(&own, 1).await;
    let through = own.letters().pop().unwrap().text;
    assert!(through.contains("background:#1a7f64;color:#"), "{through}");
    // A long subject goes over several lines.
    let unfolded = through.replace("\r\n ", " ");
    let cut = format!(
        "Subject: Join {}... at login.example.com\r\n",
        "N".repeat(60)
    );
    assert!(unfolded.contains(&cut), "{through}");

    // A title that a mail program makes a link of is nowhere in it, at the top either.
    named("Pay at evil.example.com").await;
    let tom = json!({ "address": "tom@example.com" });
    assert_eq!(owner.post(&invitations, &tom).await.status, 201);
    link_in_letter(&own, 2).await;
    let linked = own.letters().pop().unwrap().text;
    assert!(!without_tokens(&linked).contains("evil"), "{linked}");
}

/// Ticket 42 and refusal R26: an agent makes no customer without a person's yes, and the yes makes the one that
/// was shown, by its id.
#[tokio::test]
async fn an_agents_customer_is_the_one_that_a_persons_yes_makes() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let key = json!({ "agent": "ops", "role": "admin", "expires_in_days": 1 });
    let key = owner.post(&format!("{HERE}/keys"), &key).await;
    let key = key.json()["secret"].as_str().unwrap().to_owned();
    let lakeside = json!({ "title": "Lakeside Bakery", "owner": SAM, "their_id": "shop-7" });
    let url = format!("{}{HERE}/apps/wiki/customers", server.base);
    let asked = server.http.post(url).bearer_auth(key).json(&lakeside);
    let asked = asked.send().await.unwrap();
    assert_eq!(asked.status().as_u16(), 202);
    let asked: Value = asked.json().await.unwrap();
    let there = "SELECT count(*) FROM organizations";
    assert_eq!(server.database.value(there).await, "1");

    let path = asked["approval"]["page"].as_str().unwrap();
    let path = path.strip_prefix(ISSUER).unwrap().to_owned();
    let page = owner.get(&path).await;
    for shown in [
        "Lakeside Bakery",
        "It is not made yet.",
        "nothing here",
        "shop-7",
    ] {
        assert!(page.body.contains(shown), "{shown}: {}", page.body);
    }
    // By it the app finds its customer, so whoever says yes reads it wherever they are asked.
    let id = asked["approval"]["id"].as_str().unwrap();
    for elsewhere in ["/approvals", &format!("{HERE}/approvals/{id}")] {
        let shown = owner.get(elsewhere).await.body;
        assert!(shown.contains("shop-7"), "{elsewhere}: {shown}");
    }
    let seen = field(&page.body, "seen");
    let yes = format!("form={}&seen={seen}&answer=yes", page.form_token());
    let done = owner.submit(&path, yes).await;
    assert!(done.status < 400, "{}", done.body);

    // What waited has the id of the organization in it, and the yes made that one.
    let made = "SELECT id FROM organizations WHERE title = 'Lakeside Bakery'";
    let made = server.database.value(made).await;
    let kept = format!("SELECT count(*) FROM approvals WHERE change::text LIKE '%{made}%'");
    assert_eq!(server.database.value(&kept).await, "1", "{made}");
    // It is written down with that id in the log of the app's organization, and not in the customer's.
    let logged = "SELECT string_agg(o.name, ' ') FROM audit_log l JOIN organizations o
        ON o.id = l.organization_id WHERE l.kind = 'organization_made' AND l.details::text LIKE '%shop-7%'";
    assert_eq!(server.database.value(logged).await, "northwind-dental");
}

/// R63. The first id is written as an app's server does after each sign-up. One that is there is another customer's
/// data at the app, and so is moved or taken off only with a person's yes, and by whoever says which one it is.
#[tokio::test]
async fn an_apps_id_for_a_customer_is_moved_only_with_a_persons_yes() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let key = json!({ "agent": "ops", "role": "admin", "expires_in_days": 1 });
    let key = owner.post(&format!("{HERE}/keys"), &key).await;
    let key = key.json()["secret"].as_str().unwrap().to_owned();
    let lakeside = json!({ "title": "Lakeside Bakery", "owner": SAM });
    let customers = format!("{HERE}/apps/wiki/customers");
    let made = owner.post(&customers, &lakeside).await;
    let made = made.json()["id"].as_str().unwrap().to_owned();
    let url = format!("{}{HERE}/apps/wiki/customers/{made}", server.base);
    let change = async |body: Value| {
        let sent = server.http.patch(&url).bearer_auth(&key).json(&body);
        let answer = sent.send().await.unwrap();
        let status = answer.status().as_u16();
        (status, answer.json::<Value>().await.unwrap())
    };
    let called =
        "SELECT coalesce(max(their_id), 'nothing') FROM app_organizations WHERE made_for_app";

    let (status, _) = change(json!({ "their_id": "shop-7" })).await;
    assert_eq!(status, 200);
    for wrong in [
        json!({ "their_id": "shop-8" }),
        json!({ "their_id": "shop-8", "in_place_of": "shop-6" }),
        json!({ "their_id": null }),
    ] {
        let (status, body) = change(wrong.clone()).await;
        assert_eq!(
            (status, body["code"].as_str()),
            (409, Some("their_id_is_another")),
            "{wrong}: {body}"
        );
    }
    for (moved, shown) in [
        (
            json!({ "their_id": "shop-8", "in_place_of": "shop-7" }),
            &["shop-7", "shop-8"][..],
        ),
        (
            json!({ "their_id": null, "in_place_of": "shop-7" }),
            &["shop-7"],
        ),
    ] {
        let (status, asked) = change(moved.clone()).await;
        assert_eq!(status, 202, "{moved}: {asked}");
        assert_eq!(server.database.value(called).await, "shop-7", "{moved}");
        let path = asked["approval"]["page"].as_str().unwrap();
        let page = owner.get(path.strip_prefix(ISSUER).unwrap()).await;
        for shown in shown {
            assert!(page.body.contains(shown), "{shown}: {}", page.body);
        }
    }
    let path = change(json!({ "their_id": "shop-8", "in_place_of": "shop-7" }))
        .await
        .1;
    let path = path["approval"]["page"].as_str().unwrap();
    let path = path.strip_prefix(ISSUER).unwrap();
    let page = owner.get(path).await;
    let seen = field(&page.body, "seen");
    let yes = format!("form={}&seen={seen}&answer=yes", page.form_token());
    let done = owner.submit(path, yes).await;
    assert!(done.status < 400, "{}", done.body);
    assert_eq!(server.database.value(called).await, "shop-8");
    let logged = "SELECT details::text FROM audit_log WHERE kind = 'customer_changed' ORDER BY id DESC LIMIT 1";
    let logged = server.database.value(logged).await;
    assert!(
        logged.contains("shop-7") && logged.contains("shop-8"),
        "{logged}"
    );

    // An id that another customer had is no first one, also when that one has closed the app: whatever the app
    // keeps under it would be taken for the new one's. A person reads whose it was.
    let harbour = json!({ "title": "Harbour Florist", "owner": "kim@example.com" });
    let harbour = owner.post(&customers, &harbour).await;
    let harbour = harbour.json()["id"].as_str().unwrap().to_owned();
    let other = format!("{}{HERE}/apps/wiki/customers/{harbour}", server.base);
    let call = async |url: &str, body: Value| {
        let sent = if url.ends_with("/customers") {
            server.http.post(url)
        } else {
            server.http.patch(url)
        };
        let answer = sent.bearer_auth(&key).json(&body).send().await.unwrap();
        let status = answer.status().as_u16();
        (status, answer.json::<Value>().await.unwrap())
    };
    let of_harbour = "SELECT coalesce(max(their_id), 'nothing') FROM app_organizations WHERE served_title = 'Harbour Florist'";
    let opening = format!("{HERE}/apps/wiki/organizations/{made}");
    // Lakeside takes another name, which is its own matter. And an agent waits for this also where agents
    // otherwise wait for nothing.
    let renamed = format!(
        "UPDATE organizations SET title = 'Name of today' WHERE id = '{made}';
        UPDATE organizations SET agents_need_approval = false"
    );
    server.database.run(renamed).await;
    for is_closed in [false, true] {
        if is_closed {
            assert!(owner.delete(&opening).await.status < 300);
        }
        let had = if is_closed { "shop-8" } else { "shop-7" };
        let (status, asked) = call(&other, json!({ "their_id": had })).await;
        assert_eq!(status, 202, "{had}: {asked}");
        assert_eq!(server.database.value(of_harbour).await, "nothing", "{had}");
        let path = asked["approval"]["page"].as_str().unwrap();
        let page = owner.get(path.strip_prefix(ISSUER).unwrap()).await;
        assert!(
            page.body.contains("Lakeside Bakery") && page.body.contains("before"),
            "{had}: {}",
            page.body
        );
        let third = json!({ "title": "Corner Deli", "owner": "lee@example.com", "their_id": had });
        let all = format!("{}{customers}", server.base);
        let (status, asked) = call(&all, third).await;
        assert_eq!(status, 202, "{had}: {asked}");
        let path = asked["approval"]["page"].as_str().unwrap();
        let page = owner.get(path.strip_prefix(ISSUER).unwrap()).await;
        assert!(
            page.body.contains("Lakeside Bakery") && page.body.contains("before"),
            "{had}: {}",
            page.body
        );
        // What the yes is pressed on says what is done. Nothing is taken from anybody here.
        assert!(
            page.body.contains("to a new customer") && !page.body.contains("take access"),
            "{had}: {}",
            page.body
        );
        assert!(!page.body.contains("Name of today"), "{had}: {}", page.body);
    }
    // The list of what waits says the ids too.
    let list = owner.get(&format!("{HERE}/approvals")).await.body;
    for said in ["shop-7", "shop-8", "Lakeside Bakery"] {
        assert!(list.contains(said), "{said}: {list}");
    }
    assert!(!list.to_lowercase().contains("take access"), "{list}");
    assert!(!list.contains("Name of today"), "{list}");
    // One that nobody had is written freely, and so is one's own again after it was taken off.
    assert_eq!(call(&other, json!({ "their_id": "shop-9" })).await.0, 200);
    let off = format!("{HERE}/apps/wiki/customers/{harbour}");
    let taken = json!({ "their_id": null, "in_place_of": "shop-9" });
    assert_eq!(owner.patch(&off, &taken).await.status, 200);
    assert_eq!(call(&other, json!({ "their_id": "shop-9" })).await.0, 200);
    assert_eq!(server.database.value(of_harbour).await, "shop-9");

    // A person is refused once with whose it was, and then says it knowingly.
    let to = json!({ "their_id": "shop-8", "in_place_of": "shop-9" });
    for wrong in [
        to.clone(),
        json!({ "their_id": "shop-8", "in_place_of": "shop-9", "had_by": harbour }),
    ] {
        let refused = owner.patch(&off, &wrong).await;
        assert_eq!(
            (refused.status, refused.json()["code"].as_str()),
            (409, Some("their_id_was_anothers")),
            "{}",
            refused.body
        );
        for said in ["Lakeside Bakery", made.as_str()] {
            assert!(refused.body.contains(said), "{said}: {}", refused.body);
        }
    }
    assert_eq!(server.database.value(of_harbour).await, "shop-9");
    let knowingly = json!({ "their_id": "shop-8", "in_place_of": "shop-9", "had_by": made });
    assert_eq!(owner.patch(&off, &knowingly).await.status, 200);
    let entries = format!("{HERE}/audit-log?kind=customer_changed");
    let log = owner.get(&entries).await.body;
    assert!(
        log.contains("as it called the customer Lakeside Bakery before"),
        "{log}"
    );
    let third = json!({ "title": "Corner Deli", "owner": "lee@example.com", "their_id": "shop-7" });
    let refused = owner.post(&customers, &third).await;
    assert_eq!(
        refused.json()["code"],
        "their_id_was_anothers",
        "{}",
        refused.body
    );

    // Whose it was last, when more than one had it.
    let taken = json!({ "their_id": null, "in_place_of": "shop-8" });
    assert_eq!(owner.patch(&off, &taken).await.status, 200);
    let fourth = json!({ "title": "Fourth", "owner": "lee@example.com", "their_id": "shop-8" });
    let refused = owner.post(&customers, &fourth).await;
    assert!(
        refused.body.contains("Harbour Florist") && !refused.body.contains("Lakeside"),
        "{}",
        refused.body
    );

    // Once it is removed for good, only that it is gone is said.
    let old = OrganizationId::from_uuid(made.parse().unwrap());
    let name = format!("SELECT name FROM organizations WHERE id = '{made}'");
    let name = server.database.value(&name).await;
    let ended = server
        .store
        .end_organization(&Acting::operator(old), &name)
        .await;
    ended.unwrap();
    let long_ago = "SET session_replication_role = replica;
        UPDATE organization_ends SET ended_at = now() - interval '31 days'";
    server.database.run(long_ago).await;
    server.store.remove_ended().await.unwrap();
    let there = format!("SELECT count(*) FROM organizations WHERE id = '{made}'");
    assert_eq!(server.database.value(&there).await, "0");
    let refused = owner.post(&customers, &third).await;
    for page in [refused.body, owner.get(&entries).await.body] {
        assert!(page.contains("a customer that is gone for good"), "{page}");
        assert!(!page.contains("called the customer Lakeside"), "{page}");
    }
    let mut third = third;
    third["had_by"] = json!(made);
    let done = owner.post(&customers, &third).await;
    assert!(done.status < 300, "{}", done.body);
}

/// A customer can call itself like any other organization, so whoever is invited to one reads whose customer it is,
/// in the letter and on the page, and also once the app is closed to it.
#[tokio::test]
async fn an_invitation_to_a_customer_says_whose_customer_it_is() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let lakeside = json!({ "title": "Lakeside Bakery", "owner": SAM });
    let customers = format!("{HERE}/apps/wiki/customers");
    let made = owner.post(&customers, &lakeside).await;
    let made = made.json()["id"].as_str().unwrap().to_owned();
    let link = link_in_letter(&mail, 1).await;
    let letter = mail.letters().last().unwrap().text.clone();
    let says = "Lakeside Bakery is a customer of Northwind Dental's app Wiki.";
    assert!(letter.contains(says), "{letter}");
    let page = server.browser().get(&link).await.body;
    assert!(page.contains(says), "{page}");
    // So does every letter that the customer sends later.
    let mut sam = server.browser();
    let joined = sam
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert!(joined.status < 400, "{}", joined.body);
    let later = json!({ "address": "later@example.com" });
    let invited = format!("/api/v1/organizations/{made}/invitations");
    assert_eq!(sam.post(&invited, &later).await.status, 201);
    let link = link_in_letter(&mail, 2).await;
    let letter = mail.letters().last().unwrap().text.clone();
    assert!(letter.contains(says), "{letter}");
    let opening = format!("{HERE}/apps/wiki/organizations/{made}");
    assert!(owner.delete(&opening).await.status < 300);
    let page = server.browser().get(&link).await.body;
    assert!(page.contains(says), "{page}");
    // The organization that was there before is nobody's customer.
    let other = invite(&mut owner, json!({ "address": "new@example.com" })).await;
    let page = server.browser().get(&other).await.body;
    assert!(!page.contains("is a customer of"), "{page}");
}

/// Ticket 42e: the app's own key asks a person before it makes a customer, whatever its organization says of its
/// agents, until a person has let the app do it. Every other agent goes by what the organization says, and no agent
/// gives an id that another customer had without a person.
#[tokio::test]
async fn an_apps_own_key_makes_customers_only_once_a_person_has_let_it() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let notes = json!({
        "name": "notes", "title": "Notes", "oidc": { "redirect_addresses": ["https://notes.example.com/callback"] },
    });
    let notes = owner.post(&format!("{HERE}/apps"), &notes).await;
    assert_eq!(notes.status, 201, "{}", notes.body);
    let mut keys = Vec::new();
    for new in [
        json!({ "agent": "wiki-server", "role": "admin", "apps": ["wiki"] }),
        json!({ "agent": "notes-server", "role": "admin", "apps": ["notes"] }),
        json!({ "agent": "wiki-reader", "role": "auditor", "apps": ["wiki"] }),
        json!({ "agent": "ops", "role": "admin" }),
    ] {
        let made = owner.post(&format!("{HERE}/keys"), &new).await;
        keys.push(made.json()["secret"].as_str().unwrap().to_owned());
    }
    let [wiki, notes, reader, ops] = keys.try_into().unwrap();
    // Agents here wait for nothing that they need not wait for.
    let alone = "UPDATE organizations SET agents_need_approval = false";
    server.database.run(alone).await;

    let customers = format!("{HERE}/apps/wiki/customers");
    let making = format!("{HERE}/apps/wiki/customer-making");
    let send = async |method: reqwest::Method, path: &str, key: &str, body: Value| {
        let url = format!("{}{path}", server.base);
        let sent = server.http.request(method, url).bearer_auth(key);
        let sent = if body.is_null() {
            sent
        } else {
            sent.json(&body)
        };
        let answer = sent.send().await.unwrap();
        let status = answer.status().as_u16();
        (status, answer.json::<Value>().await.unwrap())
    };
    let new = |title: &str, their_id: &str| {
        let owner = format!("{}@example.com", title.to_lowercase());
        json!({ "title": title, "owner": owner, "their_id": their_id })
    };
    let made = async || {
        let count = "SELECT count(*) FROM app_organizations WHERE made_for_app";
        server.database.value(count).await
    };
    let post = reqwest::Method::POST;

    let agents_wait = async |waits: bool| {
        let rule = format!("UPDATE organizations SET agents_need_approval = {waits}");
        server.database.run(&rule).await;
    };

    // Off: the app's own key waits all the same, and another agent does as the organization says.
    let (status, asked) = send(post.clone(), &customers, &wiki, new("Early", "shop-0")).await;
    assert_eq!(status, 202, "{asked}");
    assert_eq!(made().await, "0");
    agents_wait(true).await;
    let (status, asked) = send(post.clone(), &customers, &ops, new("Open", "o")).await;
    assert_eq!(status, 202, "{asked}");
    agents_wait(false).await;
    let (status, body) = send(post.clone(), &customers, &ops, new("Open", "o")).await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(made().await, "1");

    // No agent lets the app do it. A person does, who signed in just now.
    let (status, asked) = send(post.clone(), &making, &wiki, Value::Null).await;
    assert_eq!(status, 202, "{asked}");
    let path = asked["approval"]["page"].as_str().unwrap();
    let page = owner.get(path.strip_prefix(ISSUER).unwrap()).await;
    assert!(
        page.body.contains("From then on the server of"),
        "{}",
        page.body
    );
    let long_ago = "UPDATE session_proofs SET proven_at = now() - interval '16 minutes'";
    server.database.run(long_ago).await;
    let late = owner.post(&making, &json!({})).await;
    assert_eq!(late.json()["code"], "sign_in_again", "{}", late.body);
    let is = owner.get(&making).await;
    assert_eq!(is.json()["on"], false, "{}", is.body);
    let now = "UPDATE session_proofs SET proven_at = now()";
    server.database.run(now).await;
    let is = owner.post(&making, &json!({})).await;
    assert_eq!(is.json()["on"], true, "{}", is.body);

    // On: at once for the key of this app, whether or not agents here otherwise wait.
    for (title, waits) in [("Lakeside", false), ("Harbour", true)] {
        agents_wait(waits).await;
        let (status, body) = send(post.clone(), &customers, &wiki, new(title, title)).await;
        assert_eq!(status, 201, "{title}: {body}");
    }
    assert_eq!(made().await, "3");
    // The switch says nothing of any other agent.
    let (status, asked) = send(post.clone(), &customers, &ops, new("Corner", "c")).await;
    assert_eq!(status, 202, "{asked}");
    agents_wait(false).await;

    // Refusals. A key of another app, and one whose role is too low.
    for (key, code) in [(&notes, "other_apps"), (&reader, "not_permitted")] {
        let (status, body) = send(post.clone(), &customers, key, new("Corner", "c")).await;
        assert_eq!((status, body["code"].as_str()), (403, Some(code)), "{body}");
    }
    // An id that another customer had is a person's to give, switch or none.
    let listed = owner.get(&format!("{customers}?their_id=Lakeside")).await;
    let lakeside = listed.json()["items"][0]["id"].as_str().unwrap().to_owned();
    let off = json!({ "their_id": null, "in_place_of": "Lakeside" });
    let taken = owner.patch(&format!("{customers}/{lakeside}"), &off).await;
    assert_eq!(taken.status, 200, "{}", taken.body);
    for key in [&wiki, &ops] {
        let (status, asked) = send(post.clone(), &customers, key, new("Third", "Lakeside")).await;
        assert_eq!(status, 202, "{asked}");
    }
    assert_eq!(made().await, "3");

    // Stopping it needs nobody, and from then on the key waits again. What was made stays.
    let (status, is) = send(reqwest::Method::DELETE, &making, &ops, Value::Null).await;
    assert_eq!((status, is["on"].as_bool()), (200, Some(false)), "{is}");
    let (status, asked) = send(post, &customers, &wiki, new("Fourth", "d")).await;
    assert_eq!(status, 202, "{asked}");
    assert_eq!(made().await, "3");
    let log = owner.get(&format!("{HERE}/audit-log")).await.body;
    for said in [
        "let the app's own key make customers of the app Wiki without asking anybody",
        "had the app's own key ask a person again before it makes a customer of the app Wiki",
    ] {
        assert!(log.contains(said), "{said}: {log}");
    }
}

/// Ticket 42e: each customer counts its own letters and begins at none, so the app's organization counts what goes
/// to one address about any of them, whoever causes it.
#[tokio::test]
async fn one_address_is_written_to_five_times_a_day_about_an_apps_customers() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let key = json!({ "agent": "wiki-server", "role": "admin", "apps": ["wiki"] });
    let key = owner.post(&format!("{HERE}/keys"), &key).await;
    let key = key.json()["secret"].as_str().unwrap().to_owned();
    let customers = format!("{HERE}/apps/wiki/customers");
    let new = |title: &str, address: &str| json!({ "title": title, "owner": address });
    let mut ids = Vec::new();
    for title in ["One", "Two", "Three", "Four"] {
        let made = owner.post(&customers, &new(title, SAM)).await;
        assert_eq!(made.status, 201, "{}", made.body);
        ids.push(made.json()["id"].as_str().unwrap().to_owned());
    }
    let other = owner
        .post(&customers, &new("Other", "kim@example.com"))
        .await;
    let other = other.json()["id"].as_str().unwrap().to_owned();
    let invite = async |customer: &str, address: &str| {
        let url = format!("{}{customers}/{customer}/invitations", server.base);
        let sent = server.http.post(url).bearer_auth(&key);
        let sent = sent.json(&json!({ "address": address }));
        let answer = sent.send().await.unwrap();
        let status = answer.status().as_u16();
        (status, answer.json::<Value>().await.unwrap())
    };

    // The fifth is the app's key's, and says so: the customer knows nothing of it.
    let (status, body) = invite(&other, SAM).await;
    assert!(status < 300, "{body}");
    let says = "The app Wiki invites you to join Other. Other is a customer of Northwind Dental's app Wiki.";
    let mut letters = Vec::new();
    for _ in 0..1000 {
        letters = mail.letters();
        if letters.iter().any(|one| one.text.contains(says)) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let by_app = letters.iter().filter(|one| one.text.contains(says));
    assert_eq!(by_app.count(), 1, "no letter says: {says}");
    let (status, body) = invite(&other, SAM).await;
    assert!(status < 300, "one that waits sends nothing more: {body}");

    // Neither writes to them again that day, in whatever letters the address is written, nor to another address
    // of the same mailbox.
    let shouted = SAM.to_uppercase();
    let sorted = ["+1@", "+2@"].map(|tag| SAM.replacen('@', tag, 1));
    for address in [SAM, &shouted, &sorted[0], &sorted[1]] {
        let refused = owner.post(&customers, &new("Six", address)).await;
        assert_eq!(
            (refused.status, refused.json()["code"].as_str()),
            (429, Some("too_many_letters")),
            "{}",
            refused.body
        );
    }
    let (status, body) = invite(&ids[0], "lee@example.com").await;
    assert!(status < 300, "{body}");
    let third = owner
        .post(&customers, &new("Third", "lee@example.com"))
        .await;
    assert_eq!(third.status, 201, "{}", third.body);
    let fifth = third.json()["id"].as_str().unwrap().to_owned();
    for address in [SAM, &sorted[0]] {
        let (status, body) = invite(&fifth, address).await;
        assert_eq!(
            (status, body["code"].as_str()),
            (429, Some("too_many_letters")),
            "{address}: {body}"
        );
    }
    let made = "SELECT count(*) FROM app_organizations WHERE made_for_app";
    assert_eq!(server.database.value(made).await, "6");

    // Each app is counted by itself, so that a key learns of its own app's customers alone.
    let notes = json!({
        "name": "notes", "title": "Notes", "oidc": { "redirect_addresses": ["https://notes.example.com/callback"] },
    });
    let notes = owner.post(&format!("{HERE}/apps"), &notes).await;
    assert_eq!(notes.status, 201, "{}", notes.body);
    let there = format!("{HERE}/apps/notes/customers");
    let theirs = owner.post(&there, &new("Theirs", SAM)).await;
    assert_eq!(theirs.status, 201, "{}", theirs.body);
    // Nobody's key makes the organization that people sign up into, and it is not counted.
    let sign_up = format!("{HERE}/apps/wiki/sign-up");
    let on = owner.post(&sign_up, &json!({ "owner": SAM })).await;
    assert_eq!(on.status, 200, "{}", on.body);
    // What is kept of an address is not one that anybody could try against it.
    let tried = format!(
        "SELECT count(*) FROM customer_letters WHERE address_mark = sha256('{SAM}'::bytea)"
    );
    assert_eq!(server.database.value(tried).await, "0");

    // A day later they can be written to again.
    let day = "SET session_replication_role = replica;
        UPDATE customer_letters SET at = at - interval '1 day'";
    server.database.run(day).await;
    let again = owner.post(&customers, &new("Six", SAM)).await;
    assert_eq!(again.status, 201, "{}", again.body);
}

/// What whoever is invited will find is said before they join, as it is when they read it: the apps that are open to
/// the groups of the invitation, and the one that it brings, with the role in it.
#[tokio::test]
async fn an_invitation_says_which_apps_open_by_it_now() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let on = async |is: bool| {
        let off = if is { "NULL" } else { "now()" };
        let set = format!("UPDATE apps SET disabled_at = {off} WHERE name = 'wiki'");
        server.database.run(set).await;
    };
    let none = "No app is open to you there at first.";
    let plain = invite(&mut owner, json!({ "address": "ana@example.com" })).await;
    let staff = json!({ "address": SAM, "groups": ["staff"] });
    let staff = invite(&mut owner, staff).await;
    let mut browser = server.browser();
    let page = browser.get(&plain).await.body;
    assert!(page.contains(none) && !page.contains("Wiki"), "{page}");
    let page = browser.get(&staff).await.body;
    assert!(page.contains("You can open Wiki once you join."), "{page}");
    assert!(!page.contains(none), "{page}");
    // Of an app that is off it says nothing, and it is read again each time.
    on(false).await;
    let page = browser.get(&staff).await.body;
    assert!(page.contains(none) && !page.contains("Wiki"), "{page}");
    on(true).await;
    // Many are not all named.
    server
        .database
        .run(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT gen_random_uuid(), a.organization_id, a.issuer_id, 'app-' || n, 'App ' || n
                FROM apps a, generate_series(1, 6) n WHERE a.name = 'wiki';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT organization_id, id, organization_id FROM apps WHERE name LIKE 'app-%';
            INSERT INTO access (id, organization_id, app_id, group_id)
                SELECT gen_random_uuid(), a.organization_id, a.id, g.id FROM apps a, groups g
                WHERE a.name LIKE 'app-%'",
        )
        .await;
    let page = browser.get(&staff).await.body;
    let some = "You can open App 1, App 2, App 3, App 4, App 5 and 2 more once you join.";
    assert!(page.contains(some), "{page}");

    // The app that the invitation brings.
    let lakeside = json!({ "title": "Lakeside Bakery", "owner": "kim@example.com" });
    let made = owner
        .post(&format!("{HERE}/apps/wiki/customers"), &lakeside)
        .await;
    let link = made.json()["link"].as_str().unwrap().to_owned();
    let link = link.strip_prefix(ISSUER).unwrap();
    let page = browser.get(link).await.body;
    assert!(page.contains("You can open Wiki once you join."), "{page}");
    assert!(!page.contains(none), "{page}");
    server
        .database
        .run(
            "INSERT INTO roles (id, organization_id, app_id, key, title)
                SELECT gen_random_uuid(), organization_id, id, 'editor', 'Editor' FROM apps WHERE name = 'wiki';
            UPDATE invitations SET gives_role = (SELECT id FROM roles WHERE key = 'editor')
                WHERE gives_app IS NOT NULL",
        )
        .await;
    let page = browser.get(link).await.body;
    let says = "You can open Wiki once you join, with the role Editor.";
    assert!(page.contains(says), "{page}");
    on(false).await;
    let page = browser.get(link).await.body;
    let says = "Wiki is turned off now. Once you have joined and it is on again, you can open it, with the role Editor.";
    assert!(
        page.contains(says) && !page.contains("You can open"),
        "{page}"
    );
}

/// Whoever says yes to an agent reads what the invitation opens: nothing at first, or the app that it brings with the
/// role in it, also when it is one that the app's own key made.
#[tokio::test]
async fn a_yes_to_an_invitation_says_what_opens_by_it() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    App::add(&mut owner).await;
    let lakeside = json!({ "title": "Lakeside Bakery", "owner": SAM });
    let made = owner
        .post(&format!("{HERE}/apps/wiki/customers"), &lakeside)
        .await
        .json();
    let link = made["link"].as_str().unwrap().strip_prefix(ISSUER).unwrap();
    let mut sam = server.browser();
    let done = sam.make(link, called("Sam Ito"), &mut Passkey::new()).await;
    assert_eq!(done.onward(), "/");
    let there = format!("/api/v1/organizations/{}", made["id"].as_str().unwrap());
    let kim = json!({ "address": "kim@example.com", "app": "wiki", "send": false });
    let kim = sam.post(&format!("{there}/invitations"), &kim).await.json();
    // As the key of the app makes one that brings a role.
    server
        .database
        .run(
            "INSERT INTO roles (id, organization_id, app_id, key, title)
                SELECT gen_random_uuid(), organization_id, id, 'editor', 'Editor' FROM apps WHERE name = 'wiki';
            UPDATE invitations SET gives_role = (SELECT id FROM roles WHERE key = 'editor')
                WHERE address = 'kim@example.com'",
        )
        .await;
    let key = json!({ "agent": "ops", "role": "admin", "expires_in_days": 1 });
    let key = sam.post(&format!("{there}/keys"), &key).await.json();
    let key = key["secret"].as_str().unwrap().to_owned();
    let asks = async |sam: &mut Browser, path: &str, body: Value| {
        let url = format!("{}{there}/{path}", server.base);
        let asked = server.http.post(url).bearer_auth(&key).json(&body);
        let asked = asked.send().await.unwrap();
        assert_eq!(asked.status().as_u16(), 202);
        let asked: Value = asked.json().await.unwrap();
        let page = asked["approval"]["page"].as_str().unwrap();
        sam.get(page.strip_prefix(ISSUER).unwrap()).await
    };
    let again = format!("invitations/{}/send-again", kim["id"].as_str().unwrap());
    let handed = json!({ "send": false, "hand_me_the_link": true });
    let page = asks(&mut sam, &again, handed).await;
    let says = "They can open the app &#34;Wiki&#34; (wiki) with the role &#34;editor&#34; once they join.";
    assert!(page.body.contains(says), "{}", page.body);
    let none = "They are put in no group, so no app is open to them at first.";
    assert!(!page.body.contains(none), "{}", page.body);

    let lee = json!({ "address": "lee@example.com", "send": false, "hand_me_the_link": true });
    let page = asks(&mut sam, "invitations", lee).await;
    assert!(page.body.contains(none), "{}", page.body);
}

/// The apps may still know somebody by an address that they had before, or by theirs without what stands behind a
/// plus sign. Whoever invites there reads whose it was, and the invitation's page tells its reader of none of it.
#[tokio::test]
async fn whoever_invites_reads_of_a_mailbox_that_somebody_had() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let link = invite(&mut owner, json!({ "address": "sam+old@example.com" })).await;
    let new = server
        .browser()
        .make(&link, called("Sam Ito"), &mut Passkey::new())
        .await;
    assert_eq!(new.onward(), "/");
    let people = owner.get(&format!("{HERE}/people")).await.json();
    let people = people["items"].as_array().unwrap();
    let id = people.iter().find(|one| one["name"] == "Sam Ito").unwrap()["id"].clone();
    let at = format!("{HERE}/people/{}", id.as_str().unwrap());
    let changed = owner
        .patch(&at, &json!({ "address": "ito@books.example.com" }))
        .await;
    assert_eq!(changed.status, 200, "{}", changed.body);
    let note = async |owner: &mut Browser, address: &str| {
        let new = json!({ "address": address, "send": false });
        let made = owner.post(&format!("{HERE}/invitations"), &new).await;
        assert_eq!(made.status, 201, "{}", made.body);
        let made = made.json();
        let notes = made["notes"].as_array().unwrap();
        let note = notes.iter().find(|note| note["code"] == "begins_again");
        let link = made["link"].as_str().unwrap().strip_prefix(ISSUER).unwrap();
        let page = server.browser().get(link).await.body;
        (
            note.map(|note| note["detail"].as_str().unwrap().to_owned()),
            page,
        )
    };
    // Not while they are here.
    assert_eq!(note(&mut owner, "sam@example.com").await.0, None);
    let ended = owner.delete(&at).await;
    assert_eq!(ended.status, 200, "{}", ended.body);
    for (address, says) in [
        (
            "sam+old@example.com",
            "\"Sam Ito\" belonged here with this address and has left.",
        ),
        (
            "Sam+new@example.com",
            "\"Sam Ito\" belonged here with \"sam+old@example.com\", whose mail comes to the same mailbox, and has left.",
        ),
        (
            "ito+x@books.example.com",
            "\"Sam Ito\" belonged here with \"ito@books.example.com\", whose mail comes to the same mailbox, and has left.",
        ),
    ] {
        let (told, page) = note(&mut owner, address).await;
        let told = told.unwrap_or_default();
        assert!(told.starts_with(says), "{address}: {told}");
        assert!(!page.contains("belonged to"), "{address}: {page}");
    }
    assert_eq!(note(&mut owner, "samuel@example.com").await.0, None);
}
