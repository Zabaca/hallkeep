//! Who can sign up, as a file says it, and that no change of it undoes another (ticket 41, part 5).

use serde_json::{Value, json};

use crate::support::{Browser, ISSUER, Page, field};
use crate::{HERE, NOT_OPEN, OPS, Place};

const SIGN_UP: &str = "/api/v1/organizations/northwind-dental/apps/notes/sign-up";

pub(super) async fn plans(browser: &mut Browser, of_notes: &str) -> Page {
    let text = format!("[apps.notes.sign_up]\n{of_notes}");
    let sent = json!({ "file": "hallkeep.toml", "text": text });
    browser.post(&format!("{HERE}/plans"), &sent).await
}

/// What the plan says, and what came of applying it.
pub(super) async fn does(browser: &mut Browser, of_notes: &str) -> (Value, Page) {
    let plan = plans(browser, of_notes).await;
    assert_eq!(plan.status, 200, "{}", plan.body);
    let plan = plan.json();
    let apply = format!("{HERE}/plans/{}/apply", plan["id"].as_str().unwrap());
    let done = browser.post(&apply, &json!({})).await;
    (plan, done)
}

/// Whether the page of the sign-in leads whoever is new to one to sign up.
async fn takes_people(place: &Place) -> bool {
    let mut guest = place.server.browser();
    let to = place.opens_notes(&mut guest).await;
    let to = to.replace("/sign-in?", "/sign-up?");
    !guest.get(&to).await.body.contains(NOT_OPEN)
}

#[tokio::test]
async fn a_file_lets_people_sign_up_and_stops_it() {
    let mut place = Place::new().await;
    // Nobody is made an owner by a file.
    let first = plans(&mut place.owner, "open = true").await;
    assert_eq!(first.status, 422, "{}", first.body);
    let fault = first.json()["faults"][0].take();
    assert_eq!(fault["code"], "sign_up_by_hand", "{}", first.body);
    assert_eq!(fault["field"], "apps.notes.sign_up.open");
    assert!(fault["fix"].as_str().unwrap().contains("--owner"));
    assert_eq!(place.value("SELECT count(*) FROM organizations").await, "1");

    let on = place.owner.post(SIGN_UP, &json!({ "owner": OPS })).await;
    let into = on.json()["organization"].take();
    let (plan, done) = does(&mut place.owner, "open = false\ndomains = [\"a.example\"]").await;
    assert_eq!(done.status, 200, "{}", done.body);
    assert_eq!(plan["takes_away"], true, "{plan}");
    let says = "Change the app \"Notes\" (notes): sign_up.open becomes \"false\" and was \"true\"; sign_up.domains becomes \"a.example\".";
    assert_eq!(plan["changes"][0]["says"], says);
    let is = place.owner.get(SIGN_UP).await.json();
    assert_eq!((&is["open"], &is["organization"]), (&json!(false), &into));
    assert_eq!(is["domains"], json!(["a.example"]));
    assert!(!takes_people(&place).await);

    // On again it goes on with the same organization, and the plan says who comes in by it.
    let (plan, done) = does(&mut place.owner, "open = true\nwaits = true").await;
    assert_eq!(done.status, 200, "{}", done.body);
    let notes = plan["notes"].as_array().unwrap();
    assert!(
        notes.iter().any(|one| one["code"] == "strangers_sign_up"),
        "{plan}"
    );
    let is = place.owner.get(SIGN_UP).await.json();
    assert_eq!((&is["open"], &is["organization"]), (&json!(true), &into));
    assert_eq!(
        (&is["domains"], &is["waits"]),
        (&json!(["a.example"]), &json!(true))
    );
    assert!(takes_people(&place).await);
    let kinds = "SELECT string_agg(kind, ' ' ORDER BY at, id) FROM audit_log
        WHERE kind LIKE 'sign_up%'";
    let kinds = place.value(kinds).await;
    assert_eq!(
        kinds,
        "sign_up_turned_on sign_up_changed sign_up_turned_off sign_up_turned_on"
    );

    let all = plans(&mut place.owner, "domains = []").await;
    assert!(all.body.contains("any_address_signs_up"), "{}", all.body);

    // The same once more is nothing, and what is written asks for what is there.
    let again = plans(&mut place.owner, "open = true\nwaits = true").await;
    assert_eq!(again.json()["changes"], json!([]), "{}", again.body);
    let export = place.owner.get(&format!("{HERE}/export")).await;
    let text = export.json()["text"].take();
    let text = text.as_str().unwrap();
    let table = "[apps.notes.sign_up]\nopen = true\ndomains = [\"a.example\"]\nwaits = true\n";
    assert!(text.contains(table), "{text}");

    // Without a mail server nobody could show an address, so no plan turns it on.
    place.owner.delete(SIGN_UP).await;
    let early = plans(&mut place.owner, "open = true").await.json();
    place.server.restart_with(None);
    place.owner.base.clone_from(&place.server.base);
    let none = plans(&mut place.owner, "open = true").await;
    assert_eq!(none.code(), "no_mail_server", "{}", none.body);
    let apply = format!("{HERE}/plans/{}/apply", early["id"].as_str().unwrap());
    let none = place.owner.post(&apply, &json!({})).await;
    assert_eq!(none.code(), "no_mail_server", "{}", none.body);
    assert_eq!(place.owner.get(SIGN_UP).await.json()["open"], false);
}

/// As by hand: also where the organization lets its agents do all else without a word.
#[tokio::test]
async fn whoever_an_agents_file_lets_in_waits_for_a_persons_yes() {
    let mut place = Place::open().await;
    let only = json!({ "domains": ["a.example"], "waits": true });
    place.owner.post(SIGN_UP, &only).await;
    place
        .run("UPDATE organizations SET agents_need_approval = false")
        .await;
    let new = json!({ "agent": "ops-agent", "role": "admin" });
    let key = place.owner.post(&format!("{HERE}/keys"), &new).await.json();
    let mut agent = place.server.browser();
    let key = format!("Bearer {}", key["secret"].as_str().unwrap());
    agent.headers.insert("authorization", key.parse().unwrap());
    let is = "SELECT concat(on_since IS NOT NULL, ' ', domains, ' ', waits) FROM sign_ups";
    assert_eq!(place.value(is).await, "t {a.example} t");

    for more in [
        "domains = []",
        "domains = [\"a.example\", \"b.example\"]",
        "waits = false",
        // Off, and wide open for whoever turns it on after that.
        "open = false\nwaits = false",
    ] {
        let (_, asked) = does(&mut agent, more).await;
        assert_eq!(asked.status, 202, "{more}: {}", asked.body);
        assert_eq!(place.value(is).await, "t {a.example} t");
    }
    // Fewer, and nobody, goes at once.
    let (_, done) = does(&mut agent, "open = false").await;
    assert_eq!(done.status, 200, "{}", done.body);
    assert_eq!(place.value(is).await, "f {a.example} t");
    let (_, asked) = does(&mut agent, "open = true").await;
    assert_eq!(asked.status, 202, "{}", asked.body);
    let page = asked.json()["approval"]["page"].take();
    let page = page
        .as_str()
        .unwrap()
        .strip_prefix(ISSUER)
        .unwrap()
        .to_owned();
    let shown = place.owner.get(&page).await;
    let says = "sign up to the app";
    assert!(shown.body.contains(says), "{}", shown.body);
    assert!(shown.body.contains("a.example"), "{}", shown.body);
    let seen = field(&shown.body, "seen");
    let yes = [("seen", seen.as_str()), ("answer", "yes")];
    let done = place.owner.send_in(&page, &shown.form_token(), &yes).await;
    assert_eq!(done.status, 303, "{}", done.body);
    assert_eq!(place.value(is).await, "t {a.example} t");
}

/// Two admins at one page. What one of them read is over once the other has saved, also the app's name.
#[tokio::test]
async fn a_change_that_rests_on_what_is_over_changes_nothing() {
    let mut place = Place::open().await;
    let read = place.owner.get(SIGN_UP).await;
    let version = read.json()["version"].as_i64().unwrap();
    let tag = format!("\"{version}\"");
    assert_eq!(read.header("etag"), tag);
    let mut other = place.server.browser();
    other.clone_from(&place.owner);
    place.owner.headers.insert("if-match", tag.parse().unwrap());

    assert_eq!(other.delete(SIGN_UP).await.status, 200);
    // It would turn it on again.
    let more = json!({ "domains": ["a.example"] });
    let old = place.owner.post(SIGN_UP, &more).await;
    assert_eq!(old.code(), "version_old", "{}", old.body);
    let is = other.get(SIGN_UP).await.json();
    assert_eq!((&is["open"], &is["domains"]), (&json!(false), &json!([])));

    let tag = format!("\"{}\"", is["version"]);
    place.owner.headers.insert("if-match", tag.parse().unwrap());
    let on = place.owner.post(SIGN_UP, &more).await;
    assert_eq!(on.status, 200, "{}", on.body);
    // What changes nothing leaves the version as it is.
    let same = other.post(SIGN_UP, &more).await.json();
    assert_eq!(same["version"], on.json()["version"]);
    assert_ne!(same["version"], is["version"]);
}

/// Refusal: whoever turns it on by hand, as the file's refusal says, lets in nobody whom the file does not. Also for
/// an app that comes with the file, which is not there yet to be turned on.
#[tokio::test]
async fn what_the_file_says_holds_from_the_first_time_by_hand() {
    let mut place = Place::new().await;
    let app = "redirect_addresses = [\"https://fresh.example.com/callback\"]";
    for (name, before) in [
        ("notes", String::new()),
        ("fresh", format!("[apps.fresh]\n{app}\n")),
    ] {
        let file = |open: bool| {
            let says = format!("open = {open}\ndomains = [\"a.example\"]\nwaits = true");
            json!({ "file": format!("{name}.toml"), "text": format!("{before}[apps.{name}.sign_up]\n{says}") })
        };
        let at = format!("{HERE}/plans");
        let refused = place.owner.post(&at, &file(true)).await;
        assert_eq!(refused.code(), "file_wrong", "{}", refused.body);
        let fix = refused.json()["faults"][0]["fix"].take();
        let (first, then) = fix.as_str().unwrap().split_once("--owner").unwrap();
        assert!(
            first.contains("\"open = false\"") && then.contains("\"open = true\""),
            "{fix}"
        );

        let plan = place.owner.post(&at, &file(false)).await.json();
        let apply = format!("{at}/{}/apply", plan["id"].as_str().unwrap());
        assert_eq!(place.owner.post(&apply, &json!({})).await.status, 200);
        let by_hand = format!("{HERE}/apps/{name}/sign-up");
        let owner = json!({ "owner": format!("{name}@example.com") });
        let is = place.owner.post(&by_hand, &owner).await.json();
        assert_eq!(
            (&is["open"], &is["waits"]),
            (&json!(true), &json!(true)),
            "{is}"
        );
        assert_eq!(is["domains"], json!(["a.example"]));
        let fits = place.owner.post(&at, &file(true)).await;
        assert_eq!(fits.json()["changes"], json!([]), "{}", fits.body);
    }
}

/// A form that is still open and a plan that was read, each from before a file let in more people: neither turns it on
/// for those.
#[tokio::test]
async fn what_was_read_before_a_file_let_in_more_turns_nothing_on() {
    let mut place = Place::open().await;
    let only = json!({ "domains": ["a.example"], "waits": true });
    place.owner.post(SIGN_UP, &only).await;
    let off = place.owner.delete(SIGN_UP).await;
    let before = plans(&mut place.owner, "open = true").await.json();
    let (_, wider) = does(&mut place.owner, "domains = []").await;
    assert_eq!(wider.status, 200, "{}", wider.body);

    let apply = format!("{HERE}/plans/{}/apply", before["id"].as_str().unwrap());
    let late = place.owner.post(&apply, &json!({})).await;
    assert_eq!(late.code(), "plan_outdated", "{}", late.body);
    let tag = off.header("etag").to_owned();
    place.owner.headers.insert("if-match", tag.parse().unwrap());
    let late = place.owner.post(SIGN_UP, &json!({})).await;
    assert_eq!(late.code(), "version_old", "{}", late.body);
    place.owner.headers.remove("if-match");
    assert_eq!(place.owner.get(SIGN_UP).await.json()["open"], false);
}
