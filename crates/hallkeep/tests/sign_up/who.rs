//! That only some can sign up, and that whoever has done so waits for a yes (ticket 41, part 6).

use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::sleep;

use super::known::{ROBIN, press, send, sent_by};
use crate::support::{Browser, Page};
use crate::{HERE, Place, THERE, request_of};

const SHOW: &str = "/sign-up/as-i-am/show";
const SOME: &str = "Only addresses at certain domains can sign up";

impl Place {
    /// Signing up to the app, as the owner says it is.
    pub(super) async fn says(&mut self, body: &Value) -> Page {
        let sign_up = format!("{HERE}/apps/notes/sign-up");
        self.owner.post(&sign_up, body).await
    }

    /// The path of the organization that they become members of, with the owner in it who lets people in.
    async fn customers(&mut self) -> String {
        self.run(
            "SET session_replication_role = replica;
            UPDATE person_emails SET verified_at = now();
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                SELECT md5('boss')::uuid, o.id, m.person_id, m.name, m.address, true FROM memberships m, organizations o
                WHERE o.title = 'Customers of Notes' AND m.organization_id <> o.id
                ORDER BY m.id LIMIT 1;
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT m.organization_id, m.id, r.id FROM memberships m
                JOIN roles r ON r.organization_id = m.organization_id AND r.key = 'owner' AND r.app_id IS NULL
                WHERE m.id = md5('boss')::uuid",
        )
        .await;
        let title = "SELECT name FROM organizations WHERE title = 'Customers of Notes'";
        format!("/api/v1/organizations/{}", self.value(title).await)
    }

    async fn becomes(&self, browser: &mut Browser, address: &str) -> Page {
        let name = self.to_the_name(browser, address, 0).await;
        let page = browser.get(&name).await;
        let sent = [("name", "Robin New")];
        browser.send_in(&name, &page.form_token(), &sent).await
    }
}

#[tokio::test]
async fn whoever_signs_up_waits_until_somebody_there_says_yes() {
    let mut place = Place::open().await;
    let on = place.says(&json!({ "waits": true })).await;
    assert_eq!(on.status, 200, "{}", on.body);
    let there = place.customers().await;
    let mut robin = place.server.browser();
    let first = place.signs_up(&mut robin).await;
    let first = robin.get(&first).await;
    let says = "Then somebody there says yes before you can open Notes.";
    assert!(first.body.contains(says), "{}", first.body);
    assert!(!first.body.contains(SOME), "{}", first.body);

    let name = place.to_the_name(&mut robin, "robin@new.example", 0).await;
    let page = robin.get(&name).await;
    let says = "It does not open at once: somebody at Customers of Notes sees your name and address and says yes first.";
    assert!(page.body.contains(says), "{}", page.body);
    let sent = [("name", "Robin New")];
    let on = robin.send_in(&name, &page.form_token(), &sent).await;
    let on = on.onward();
    let opened = robin.get(&on).await.onward();
    assert!(opened.starts_with("/no-access?"), "{opened}");
    let page = robin.get(&opened).await;
    assert!(
        page.body.contains("You asked for <b>Notes</b> on"),
        "{}",
        page.body
    );

    let letter = place.letter(ROBIN, 0).await;
    let says = "Somebody who came by themselves asks for access to Notes";
    assert!(letter.contains(says), "{letter}");
    assert!(!letter.contains("new.example"), "{letter}");
    let who = place.owner.get(&format!("{there}/access-requests")).await;
    let who = who.json()["items"].take();
    assert_eq!(who.as_array().unwrap().len(), 1, "{who}");
    assert_eq!(who[0]["person"]["address"], "robin@new.example");
    assert_eq!(who[0]["person"]["is_from_outside"], true);
    let id = who[0]["id"].as_str().unwrap();
    let yes = format!("{there}/access-requests/{id}/accept");
    let yes = place.owner.post(&yes, &json!({})).await;
    assert_eq!(yes.status, 200, "{}", yes.body);
    let app = place.value("SELECT md5('notes')::uuid").await;
    assert!(Place::is_opened(&mut robin, &request_of(&app)).await);
}

/// The first page says that there are such, and not which. Whether theirs is one stands after the digits.
#[tokio::test]
async fn nobody_from_another_domain_signs_up() {
    let mut place = Place::open().await;
    let on = place
        .says(&json!({ "domains": ["northwind.example"] }))
        .await;
    assert_eq!(on.json()["domains"], json!(["northwind.example"]));
    let mut kim = place.server.browser();
    let first = place.signs_up(&mut kim).await;
    let page = kim.get(&first).await;
    assert!(page.body.contains(SOME), "{}", page.body);
    assert!(!page.body.contains("northwind.example"), "{}", page.body);

    for address in ["kim@example.com", "kim@mail.northwind.example"] {
        let to = place.asks(&mut kim, address).await;
        let form = kim.get(&to).await.form_token();
        let digits = place.digits(address, 0).await;
        let name = kim.fill_in(&to, &[("code", &digits)]).await.onward();
        let page = kim.get(&name).await;
        assert_eq!(page.status, 403, "{}", page.body);
        let says = "This address cannot sign up";
        assert!(page.body.contains(says), "{}", page.body);
        assert!(!page.body.contains("northwind.example"), "{}", page.body);
        // Nor by the button, which they never saw.
        let sent = [("name", "Kim New")];
        assert_eq!(kim.send_in(&name, &form, &sent).await.status, 403);
    }
    let new = "SELECT count(*) FROM people WHERE name LIKE 'Kim%'";
    assert_eq!(place.value(new).await, "0");
    assert_eq!(place.value(THERE).await, "");

    let mut robin = place.server.browser();
    let on = place.becomes(&mut robin, "robin@northwind.example").await;
    assert!(Place::is_opened(&mut robin, &on.onward()).await);
    assert_eq!(place.value(THERE).await, "robin@northwind.example true");
}

/// Whoever showed it long ago may read the mail there no more, as with a domain that they have left since.
#[tokio::test]
async fn whoever_is_known_shows_the_address_again_on_the_way() {
    let mut place = Place::with_robin().await;
    place
        .run("UPDATE sign_ups SET domains = '{example.com}'")
        .await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let says = "Do you still read the mail at this address?";
    assert!(page.body.contains(says), "{}", page.body);
    assert_eq!(place.value(THERE).await, "");
    let fields = sent_by(&page, SHOW);
    let mut other = fields.clone();
    other.retain(|one| one.0 != "with");
    other.push(("with".to_owned(), uuid::Uuid::nil().to_string()));
    assert_eq!(send(&mut place.owner, SHOW, &other).await.status, 409);

    let digits_at = send(&mut place.owner, SHOW, &fields).await.onward();
    let digits = place.digits("robin@example.com", 0).await;
    let typed = [("code", digits.as_str())];
    let back = place.owner.fill_in(&digits_at, &typed).await.onward();
    assert_eq!(back, to);
    let page = place.owner.get(&back).await;
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "robin@example.com true");

    // Theirs is at none of them: that is said only to whoever shows it now.
    let mut place = Place::with_robin().await;
    place
        .run("UPDATE sign_ups SET domains = '{northwind.example}'")
        .await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    assert!(page.body.contains(says), "{}", page.body);
    // Whoever is signed in signs up with no other address before they have shown it here. That is done there, and
    // brings them back.
    let request = to.split_once('?').unwrap().1;
    let ways_in = format!("/ways-in?{request}&then=sign-up").replace('&', "&#38;");
    let ways_in = format!("href=\"{}{ways_in}\"", crate::support::ISSUER);
    assert!(page.body.contains(&ways_in), "{}", page.body);
    let fields = sent_by(&page, SHOW);
    let digits_at = send(&mut place.owner, SHOW, &fields).await.onward();
    let digits = place.digits("robin@example.com", 0).await;
    let typed = [("code", digits.as_str())];
    let back = place.owner.fill_in(&digits_at, &typed).await.onward();
    let page = place.owner.get(&back).await;
    assert_eq!(page.status, 403, "{}", page.body);
    assert!(page.body.contains("This address cannot sign up"));
    assert!(page.body.contains("href=\"/ways-in\""), "{}", page.body);
}

#[tokio::test]
async fn who_can_sign_up_is_said_and_read_by_the_api() {
    let mut place = Place::open().await;
    for (domains, says) in [
        (json!(["com"]), "This is no domain that somebody has"),
        (
            json!(["kim@northwind.example"]),
            "This is no domain that somebody has",
        ),
        (json!("northwind.example"), "list"),
        (json!(vec!["a.example"; 101]), "100"),
    ] {
        let wrong = place.says(&json!({ "domains": domains })).await;
        assert_eq!(wrong.status, 422, "{}", wrong.body);
        assert!(wrong.body.contains(says), "{}", wrong.body);
    }
    let both = json!({ "domains": ["Northwind.Example", "a.example"], "waits": true });
    let on = place.says(&both).await.json();
    assert_eq!(on["domains"], json!(["a.example", "northwind.example"]));
    assert_eq!((&on["waits"], &on["waiting"]), (&json!(true), &json!(0)));
    // What is not said stays.
    let on = place.says(&json!({ "domains": [] })).await.json();
    assert_eq!((&on["domains"], &on["waits"]), (&json!([]), &json!(true)));

    let mut robin = place.server.browser();
    place
        .becomes(&mut robin, "robin@new.example")
        .await
        .onward();
    // It is passed on beside the page.
    let mut on = place.says(&json!({})).await.json();
    for _ in 0..500 {
        if on["waiting"] == 1 {
            break;
        }
        sleep(Duration::from_millis(20)).await;
        on = place.says(&json!({})).await.json();
    }
    assert_eq!((&on["waiting"], &on["notes"]), (&json!(1), &json!([])));
    let off = place.says(&json!({ "waits": false })).await.json();
    assert_eq!(off["waiting"], 1);
    assert_eq!(off["notes"][0]["code"], "still_wait");
    let says = "1 person who has signed up still waits for a yes in \"Customers of Notes\". This lets none of them in.";
    assert_eq!(off["notes"][0]["detail"], says, "{off}");
    let to = place.opens_notes(&mut robin).await;
    assert!(to.starts_with("/no-access?"), "{to}");

    // They are found by their domain, and by no other.
    let there = place.customers().await;
    for (domain, many) in [("new.example", 1), ("example", 0), ("other.example", 0)] {
        let at = format!("{there}/access-requests?domain={domain}");
        let found = place.owner.get(&at).await;
        if domain == "example" {
            assert_eq!(found.status, 422, "{}", found.body);
            continue;
        }
        let found = found.json();
        assert_eq!(found["items"].as_array().unwrap().len(), many, "{found}");
    }
}
