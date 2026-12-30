//! What somebody agreed to as they signed up, and when (ticket 41, part 7).

use serde_json::{Value, json};

use crate::known::{ROBIN, press, send, sent_by};
use crate::support::{Browser, Page};
use crate::{HERE, Place, THERE};

const SAID: &str = "By signing up you agree to the terms of Northwind Dental, linked on this page.";
const MOVED: &str = "The terms or the privacy notice moved while this page was open";
const TERMS: &str = "https://example.com/terms";
const NEWER: &str = "https://example.com/terms-of-2027";
const PRIVACY: &str = "https://example.com/privacy";

/// What is written down, and by which organization.
const AGREED: &str = "SELECT coalesce(string_agg(concat_ws(' ', o.name, a.name, e.address, g.terms_address,
        g.privacy_address, (g.agreed_at > now() - interval '1 minute')::text), '; ' ORDER BY g.agreed_at), '')
    FROM agreements g JOIN organizations o ON o.id = g.organization_id JOIN apps a ON a.id = g.app_id
    JOIN person_emails e ON e.person_id = g.person_id";

impl Place {
    /// What the app of Notes says of itself.
    async fn says_of_itself(&mut self, look: Value) {
        let said = self
            .owner
            .patch(&format!("{HERE}/apps/notes/look"), &look)
            .await;
        assert_eq!(said.status, 200, "{}", said.body);
    }
}

/// The page on which they say what they are called, sent with these of its hidden fields.
async fn sends(there: &mut Browser, name: &str, form: &str, terms: &str, privacy: &str) -> Page {
    let sent = [
        ("name", "Robin New"),
        ("terms", terms),
        ("privacy", privacy),
    ];
    there.send_in(name, form, &sent).await
}

/// Refusal R57: nobody signs up, and is written down to have agreed, with terms that were not on the page on which
/// they pressed the button.
#[tokio::test]
async fn what_is_kept_is_what_stood_on_the_page_where_they_pressed() {
    let mut place = Place::open().await;
    place
        .says_of_itself(json!({ "terms_address": TERMS, "privacy_address": PRIVACY }))
        .await;
    let mut there = place.server.browser();
    let first = place.signs_up(&mut there).await;
    let asks = there.get(&first).await.body;
    assert!(asks.contains(&format!("href=\"{TERMS}\"")), "{asks}");
    assert!(!asks.contains(SAID), "{asks}");

    let name = place
        .to_the_name(&mut there, "robin.new@example.com", 0)
        .await;
    let page = there.get(&name).await;
    for part in [
        SAID.to_owned(),
        format!("href=\"{TERMS}\""),
        format!("href=\"{PRIVACY}\""),
        format!("name=\"terms\" value=\"{TERMS}\""),
        format!("name=\"privacy\" value=\"{PRIVACY}\""),
    ] {
        assert!(page.body.contains(&part), "{part}: {}", page.body);
    }

    // The terms are at another address by the time that they press.
    place
        .says_of_itself(json!({ "terms_address": NEWER }))
        .await;
    let form = page.form_token();
    for (terms, privacy) in [
        (TERMS, PRIVACY),
        ("", ""),
        (NEWER, ""),
        ("https://example.com/other", PRIVACY),
    ] {
        let again = sends(&mut there, &name, &form, terms, privacy).await;
        assert_eq!(again.status, 409, "{terms} {privacy}: {}", again.body);
        assert!(again.body.contains(MOVED), "{}", again.body);
        let now = format!("name=\"terms\" value=\"{NEWER}\"");
        assert!(again.body.contains(&now), "{}", again.body);
    }
    // Also where the page is shown again for something else that they left out.
    let unnamed = [("name", " "), ("terms", TERMS), ("privacy", PRIVACY)];
    let unnamed = there.send_in(&name, &form, &unnamed).await;
    assert_eq!(unnamed.status, 422, "{}", unnamed.body);
    assert!(unnamed.body.contains(MOVED), "{}", unnamed.body);
    // Nor does their device make a passkey for it.
    let data = json!({ "name": "Robin New", "terms": TERMS, "privacy": PRIVACY });
    let sent = json!({ "form": form, "data": data });
    let path = name.replace("/name?", "/name/start?");
    let start = there.post(&path, &sent).await;
    assert_eq!(start.code(), "sign_up_terms_moved", "{}", start.body);
    assert_eq!(place.value(THERE).await, "");
    assert_eq!(place.value(AGREED).await, "");

    let done = sends(&mut there, &name, &form, NEWER, PRIVACY).await;
    let on = done.onward();
    assert!(Place::is_opened(&mut there, &on).await, "{on}");
    let kept = format!("northwind-dental notes robin.new@example.com {NEWER} {PRIVACY} true");
    assert_eq!(place.value(AGREED).await, kept);
}

/// Without terms nothing is said and nothing kept, whatever else the app says of itself.
#[tokio::test]
async fn an_app_without_terms_asks_nothing() {
    let mut place = Place::open().await;
    place
        .says_of_itself(json!({ "privacy_address": PRIVACY }))
        .await;
    let mut there = place.server.browser();
    let name = place
        .to_the_name(&mut there, "robin.new@example.com", 0)
        .await;
    let page = there.get(&name).await;
    assert!(!page.body.contains("you agree"), "{}", page.body);
    assert!(!page.body.contains("name=\"terms\""), "{}", page.body);
    // Terms that appear while the page is open are read first.
    place
        .says_of_itself(json!({ "terms_address": TERMS }))
        .await;
    let again = there
        .send_in(&name, &page.form_token(), &[("name", "Robin New")])
        .await;
    assert_eq!(again.status, 409, "{}", again.body);
    assert!(again.body.contains(SAID), "{}", again.body);
    // And terms that are gone are not agreed to.
    place.says_of_itself(json!({ "terms_address": null })).await;
    let form = page.form_token();
    let gone = sends(&mut there, &name, &form, TERMS, PRIVACY).await;
    assert_eq!(gone.status, 409, "{}", gone.body);
    assert!(!gone.body.contains("you agree"), "{}", gone.body);
    let done = there.send_in(&name, &form, &[("name", "Robin New")]).await;
    done.onward();
    assert_eq!(place.value("SELECT count(*) FROM agreements").await, "0");
}

#[tokio::test]
async fn whoever_is_signed_in_agrees_in_the_same_way() {
    let mut place = Place::with_robin().await;
    let look = format!(
        "INSERT INTO looks (organization_id, app_id, terms_address)
            SELECT organization_id, id, '{TERMS}' FROM apps"
    );
    place.run(&look).await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    assert!(page.body.contains(SAID), "{}", page.body);
    assert!(
        sent_by(&page, "/sign-up/as-i-am/join").contains(&("terms".to_owned(), TERMS.to_owned())),
        "{}",
        page.body
    );

    place
        .run(&format!("UPDATE looks SET terms_address = '{NEWER}'"))
        .await;
    let again = press(&mut place.owner, &page, |_| true).await;
    assert_eq!(again.status, 409, "{}", again.body);
    assert!(again.body.contains(MOVED), "{}", again.body);
    assert_eq!(place.value("SELECT count(*) FROM agreements").await, "0");

    press(&mut place.owner, &again, |_| true).await.onward();
    let kept = format!("northwind-dental notes {ROBIN} {NEWER} true");
    assert_eq!(place.value(AGREED).await, kept);
}

/// Where each makes their own organization, the app's organization keeps it, not the one that is made: the terms are
/// its own.
#[tokio::test]
async fn the_apps_organization_keeps_it_where_each_makes_their_own() {
    let mut place = Place::with_robin().await;
    let open = format!(
        "UPDATE sign_ups SET own = true;
        INSERT INTO looks (organization_id, app_id, terms_address)
            SELECT organization_id, id, '{TERMS}' FROM apps"
    );
    place.run(&open).await;
    let mut there = place.server.browser();
    let name = place.to_the_name(&mut there, "kim@example.com", 0).await;
    let page = there.get(&name).await;
    assert!(page.body.contains(SAID), "{}", page.body);
    let sent = [
        ("name", "Kim"),
        ("into", "own"),
        ("organization", "Hillside Garage"),
        ("terms", TERMS),
        ("privacy", ""),
    ];
    there.fill_in(&name, &sent).await.onward();

    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    assert!(page.body.contains(SAID), "{}", page.body);
    let join = "/sign-up/as-i-am/join";
    let mut fields = sent_by(&page, join);
    fields.push(("organization".to_owned(), "Bayside Garage".to_owned()));
    send(&mut place.owner, join, &fields).await.onward();
    let kept = format!(
        "northwind-dental notes kim@example.com {TERMS} true; \
        northwind-dental notes {ROBIN} {TERMS} true"
    );
    assert_eq!(place.value(AGREED).await, kept);
}
