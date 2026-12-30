//! Joining a customer of the app by the domain of one's address, on the pages (ticket 42g, refusal R73).

use serde_json::json;

use super::known::{press, send, sent_by};
use crate::support::{Page, field};
use crate::{HERE, Place, THERE};

const AT: &str = "lakeside.example";
const NEW: &str = "noa@lakeside.example";
const SHOW: &str = "/sign-up/as-i-am/show";
const WHICH: &str = "Which one do you join?";
const CHANGED: &str = "Something here has changed";

impl Place {
    /// A customer of the app that has proven the domain and lets whoever is there join.
    async fn lets_in(&mut self, title: &str, domain: &str) {
        let customers = format!("{HERE}/apps/notes/customers");
        let sent = json!({ "title": title, "owner": "boss@example.net" });
        let made = self.owner.post(&customers, &sent).await;
        assert_eq!(made.status, 201, "{}", made.body);
        self.run(&format!(
            "INSERT INTO domains (organization_id, domain, value, added_at, seen_at, joins)
            SELECT id, '{domain}', 'v', now(), now(), true FROM organizations WHERE title = '{title}'"
        ))
        .await;
    }

    async fn is_at(&self, address: &str) -> String {
        self.value(&format!(
            "SELECT coalesce(string_agg(o.title, ', ' ORDER BY o.title), '') FROM memberships m
            JOIN organizations o ON o.id = m.organization_id
            WHERE m.address = '{address}' AND m.ended_at IS NULL"
        ))
        .await
    }
}

/// Presses the button of the page that asks what they are called, with all that the page holds.
async fn says_name(browser: &mut crate::support::Browser, at: &str, page: &Page) -> Page {
    let path = at.split_once('?').unwrap().0;
    let mut fields = sent_by(page, path);
    fields.push(("name".to_owned(), "Noa Berg".to_owned()));
    send(browser, path, &fields).await
}

/// Where the link of the page to choose leads.
fn link_of(page: &Page, title: &str) -> String {
    let (before, _) = page.body.split_once(&format!("\">{title}</a>")).unwrap();
    let to = before
        .rsplit_once("href=\"")
        .unwrap()
        .1
        .replace("&#38;", "&");
    to.strip_prefix(crate::support::ISSUER).unwrap().to_owned()
}

#[tokio::test]
async fn somebody_new_at_a_proven_domain_reads_where_they_go_and_is_there_at_once() {
    let mut place = Place::open().await;
    let waits = place.says(&json!({ "waits": true })).await;
    assert_eq!(waits.status, 200, "{}", waits.body);
    place.lets_in("Lakeside Bakery", AT).await;
    let mut noa = place.server.browser();
    let name = place.to_the_name(&mut noa, NEW, 0).await;
    let page = noa.get(&name).await;
    let says = "Your address is at a domain of Lakeside Bakery, so you join it.";
    assert!(page.body.contains(says), "{}", page.body);
    assert!(!page.body.contains("says yes"), "{}", page.body);
    assert_eq!(place.is_at(NEW).await, "");
    let on = says_name(&mut noa, &name, &page).await.onward();
    assert!(Place::is_opened(&mut noa, &on).await, "{on}");
    assert_eq!(place.is_at(NEW).await, "Lakeside Bakery");
}

#[tokio::test]
async fn of_two_they_choose_one_and_a_button_names_none_that_lets_them_in_no_more() {
    let mut place = Place::open().await;
    place.lets_in("Lakeside Bakery", AT).await;
    place.lets_in("Harbor Books", AT).await;
    let mut noa = place.server.browser();
    let name = place.to_the_name(&mut noa, NEW, 0).await;
    let page = noa.get(&name).await;
    assert!(page.body.contains(WHICH), "{}", page.body);
    // Nothing is sent from there but by a link, and no name is taken before one is chosen.
    assert!(!page.body.contains("<form"), "{}", page.body);
    let chosen = link_of(&page, "Harbor Books");
    let page = noa.get(&chosen).await;
    assert!(
        page.body.contains("a domain of Harbor Books"),
        "{}",
        page.body
    );

    place
        .run(
            "UPDATE domains SET joins = false WHERE organization_id =
            (SELECT id FROM organizations WHERE title = 'Harbor Books')",
        )
        .await;
    let refused = says_name(&mut noa, &name, &page).await;
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert!(refused.body.contains(CHANGED), "{}", refused.body);
    assert_eq!(place.is_at(NEW).await, "");
    // The one that is left is offered, and no other.
    let page = noa.get(&name).await;
    assert!(
        page.body.contains("a domain of Lakeside Bakery"),
        "{}",
        page.body
    );
    let on = says_name(&mut noa, &name, &page).await.onward();
    assert!(Place::is_opened(&mut noa, &on).await, "{on}");
    assert_eq!(place.is_at(NEW).await, "Lakeside Bakery");
}

#[tokio::test]
async fn whoever_is_signed_in_shows_the_address_and_then_reads_where_they_go() {
    let mut place = Place::open().await;
    place.lets_in("Harbor Books", "example.com").await;
    place.robin_is_elsewhere().await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let says = "lets you join without being invited";
    assert!(page.body.contains(says), "{}", page.body);
    // Who is let in there is said to nobody who has not shown the address now.
    assert!(!page.body.contains("Harbor Books"), "{}", page.body);
    let fields = sent_by(&page, SHOW);
    let digits_at = send(&mut place.owner, SHOW, &fields).await.onward();
    let digits = place.digits("robin@example.com", 0).await;
    let typed = [("code", digits.as_str())];
    let back = place.owner.fill_in(&digits_at, &typed).await.onward();
    let page = place.owner.get(&back).await;
    let says = "Your address is at a domain of Harbor Books, so you join it.";
    assert!(page.body.contains(says), "{}", page.body);
    assert!(!field(&page.body, "into").is_empty());
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
    assert_eq!(
        place.is_at("robin@example.com").await,
        "Harbor Books, Lakeside Bakery"
    );
    assert_eq!(place.value(THERE).await, "");
}
