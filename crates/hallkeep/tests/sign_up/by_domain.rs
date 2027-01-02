//! Joining a customer of the app by the domain of one's address, on the pages (ticket 42g, refusal R73).

use serde_json::json;

use super::known::{press, send, sent_by};
use crate::support::{Page, Passkey, field};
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

/// Where the page to join one, or make one's own, leads for this organization.
fn choice_of(page: &Page, title: &str) -> String {
    let (before, _) = page
        .body
        .split_once(&format!("<span>Join {title}<small>"))
        .unwrap_or_else(|| panic!("{}", page.body));
    let to = before
        .rsplit_once("href=\"")
        .unwrap()
        .1
        .trim_end_matches("\">")
        .replace("&#38;", "&");
    to.strip_prefix(crate::support::ISSUER).unwrap().to_owned()
}

const JOIN_OR_MAKE: &str = "Join one of these, or make your own?";
const THEIRS: &str = "Your address is at a domain of theirs.";

#[tokio::test]
async fn where_each_makes_their_own_the_organization_of_the_domain_is_offered_beside_it() {
    let mut place = Place::open().await;
    place.lets_in("Harbor Books", AT).await;
    place.each_their_own().await;
    let mut noa = place.server.browser();
    let name = place.to_the_name(&mut noa, NEW, 0).await;
    let page = noa.get(&name).await;
    // Nothing is chosen for them, though only one lets them in.
    for said in [JOIN_OR_MAKE, THEIRS, "Make an organization of my own"] {
        assert!(page.body.contains(said), "{said}: {}", page.body);
    }
    assert!(!page.body.contains("<form"), "{}", page.body);
    let chosen = choice_of(&page, "Harbor Books");
    let page = noa.get(&chosen).await;
    let says = "Your address is at a domain of Harbor Books, so you join it.";
    assert!(page.body.contains(says), "{}", page.body);
    assert!(page.body.contains("Choose another"), "{}", page.body);

    // It stops before the press: nothing is done, and the page says where they would come now.
    place.run("UPDATE domains SET joins = false").await;
    let refused = says_name(&mut noa, &name, &page).await;
    assert_eq!(refused.status, 409, "{}", refused.body);
    let now = "Now you would make an organization of your own.";
    assert!(refused.body.contains(now), "{}", refused.body);
    assert_eq!(place.is_at(NEW).await, "");

    place.run("UPDATE domains SET joins = true").await;
    let page = noa.get(&chosen).await;
    let on = says_name(&mut noa, &name, &page).await.onward();
    assert!(Place::is_opened(&mut noa, &on).await, "{on}");
    assert_eq!(place.is_at(NEW).await, "Harbor Books");
}

#[tokio::test]
async fn where_each_makes_their_own_somebody_signed_in_chooses_it_after_showing_the_address() {
    let mut place = Place::open().await;
    place.lets_in("Harbor Books", "example.com").await;
    place.each_their_own().await;
    place.robin_is_elsewhere().await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let says = "lets you join without being invited";
    assert!(page.body.contains(says), "{}", page.body);
    assert!(!page.body.contains("Harbor Books"), "{}", page.body);
    let fields = sent_by(&page, SHOW);
    let digits_at = send(&mut place.owner, SHOW, &fields).await.onward();
    let digits = place.digits("robin@example.com", 0).await;
    let typed = [("code", digits.as_str())];
    let back = place.owner.fill_in(&digits_at, &typed).await.onward();
    let page = place.owner.get(&back).await;
    assert!(page.body.contains(JOIN_OR_MAKE), "{}", page.body);
    let chosen = choice_of(&page, "Harbor Books");
    let page = place.owner.get(&chosen).await;
    let says = "Your address is at a domain of Harbor Books, so you join it.";
    assert!(page.body.contains(says), "{}", page.body);
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
    assert_eq!(
        place.is_at("robin@example.com").await,
        "Harbor Books, Lakeside Bakery"
    );
}

/// The one that they join takes a passkey alone, and they have none yet. At both kinds of app, and also where the
/// domain stops letting anybody join while the device makes it.
#[tokio::test]
async fn somebody_signed_in_makes_a_passkey_on_the_way_to_the_one_of_their_domain() {
    for (own, stops) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut place = Place::open().await;
        place.lets_in("Harbor Books", "example.com").await;
        if own {
            place.each_their_own().await;
        }
        place.robin_is_elsewhere().await;
        place
            .run(
                "SET session_replication_role = replica; DELETE FROM passkeys;
                UPDATE organizations SET rules = '{\"methods\":[\"passkey\",\"email_code\"],\"second_step\":false}'
                    WHERE title = 'Lakeside Bakery';
                UPDATE organizations SET rules = '{\"methods\":[\"passkey\"],\"second_step\":false}'
                    WHERE title = 'Harbor Books'",
            )
            .await;
        let mut robin = place.server.browser();
        let sign_in = place.opens_notes(&mut robin).await;
        let code = sign_in.replace("/sign-in?", "/sign-in/code?");
        let robins = [("address", "robin@example.com")];
        let digits_at = robin.fill_in(&code, &robins).await.onward();
        let digits = place.digits("robin@example.com", 0).await;
        let on = robin.fill_in(&digits_at, &[("code", &digits)]).await;
        let refused = robin.get(&on.onward()).await.onward();
        let mut page = robin
            .get(&refused.replace("/no-access?", "/sign-up?"))
            .await;
        if own {
            page = robin.get(&choice_of(&page, "Harbor Books")).await;
        }
        let says = "Your address is at a domain of Harbor Books, so you join it.";
        assert!(page.body.contains(says), "{own}: {}", page.body);
        let data: serde_json::Map<_, _> = sent_by(&page, "/sign-up/as-i-am")
            .iter()
            .map(|(name, value)| (name.clone(), json!(value)))
            .collect();
        let form = page.form_token();
        let sent = json!({ "form": form, "data": data });
        let asked = robin.post("/sign-up/as-i-am/start", &sent).await;
        assert_eq!(asked.status, 200, "{own}: {}", asked.body);
        let asked = asked.json();
        let made = Passkey::new().make(&asked["options"]);
        if stops {
            place.run("UPDATE domains SET joins = false").await;
        }
        let done = robin.finish("/sign-up/as-i-am", &form, &asked, made).await;
        let is_at = place.is_at("robin@example.com").await;
        if stops {
            assert_eq!(done.code(), "sign_up_changed", "{own}: {}", done.body);
            assert_eq!(is_at, "Lakeside Bakery", "{own}");
        } else {
            assert_eq!(done.status, 200, "{own}: {}", done.body);
            assert_eq!(is_at, "Harbor Books, Lakeside Bakery", "{own}");
        }
    }
}

/// Where each makes their own, somebody new who is invited by one and at the domain of another comes into whichever
/// they choose. Refusal: an invitation that is withdrawn after they read of it lets them in no more.
#[tokio::test]
async fn whoever_is_new_and_invited_by_one_can_choose_the_one_of_their_domain() {
    let mut place = Place::open().await;
    place.lets_in("Harbor Books", AT).await;
    place.each_their_own().await;
    let mut kim = place.kim_makes_hillside().await;
    place.is_invited(&mut kim, NEW).await;
    let mut noa = place.server.browser();
    let name = place.to_the_name(&mut noa, NEW, 1).await;
    let page = noa.get(&name).await;
    assert!(page.body.contains(JOIN_OR_MAKE), "{}", page.body);
    let invited = choice_of(&page, "Hillside Garage");
    let domains = choice_of(&page, "Harbor Books");

    let page = noa.get(&invited).await;
    place.withdraws_all().await;
    let refused = says_name(&mut noa, &name, &page).await;
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert!(refused.body.contains(CHANGED), "{}", refused.body);
    assert_eq!(place.is_at(NEW).await, "");
    place
        .run(
            "SET session_replication_role = replica;
            UPDATE invitations SET revoked_at = NULL",
        )
        .await;

    let page = noa.get(&domains).await;
    let says = "Your address is at a domain of Harbor Books, so you join it.";
    assert!(page.body.contains(says), "{}", page.body);
    let on = says_name(&mut noa, &name, &page).await.onward();
    assert!(Place::is_opened(&mut noa, &on).await, "{on}");
    assert_eq!(place.is_at(NEW).await, "Harbor Books");
}

const BY_DOMAIN: &str = "a domain of Harbor Books";
const SHOWS: &str = "lets you join without being invited";

#[tokio::test]
async fn where_the_app_names_an_organization_none_is_offered_by_a_domain() {
    let mut place = Place::open().await;
    place.lets_in("Harbor Books", AT).await;
    place.lets_in("Corner Cafe", "example.com").await;
    let into = "SELECT id::text FROM organizations WHERE title = 'Customers of Notes'";
    let named = format!("&through={}&only=1", place.value(into).await);

    let mut noa = place.server.browser();
    let name = place.to_the_name(&mut noa, NEW, 0).await;
    let name = format!("{name}{named}");
    let page = noa.get(&name).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(!page.body.contains(BY_DOMAIN), "{}", page.body);
    let on = says_name(&mut noa, &name, &page).await.onward();
    assert!(Place::is_opened(&mut noa, &on).await, "{on}");
    assert_eq!(place.is_at(NEW).await, "Customers of Notes");

    // The same for whoever is signed in, who is not asked to show the address for it either.
    place.robin_is_elsewhere().await;
    let to = format!("{}{named}", place.robin_signs_up().await);
    let page = place.owner.get(&to).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(!page.body.contains(SHOWS), "{}", page.body);
}

/// A list of the domains that anybody can have an address at can have grown since one was proven.
#[tokio::test]
async fn nobody_is_offered_an_organization_by_a_domain_that_anybody_can_use() {
    let mut place = Place::open().await;
    place.lets_in("Harbor Books", "co.uk").await;
    let mut noa = place.server.browser();
    let name = place.to_the_name(&mut noa, "noa@co.uk", 0).await;
    let page = noa.get(&name).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(!page.body.contains("Harbor Books"), "{}", page.body);

    place.robin_is_elsewhere().await;
    place
        .run(
            "SET session_replication_role = replica;
            UPDATE person_emails SET address = 'robin@co.uk' WHERE address = 'robin@example.com';
            UPDATE memberships SET address = 'robin@co.uk' WHERE address = 'robin@example.com'",
        )
        .await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(!page.body.contains(SHOWS), "{}", page.body);
}

/// Somebody signed in is invited by an organization that lets their domain join as well.
#[tokio::test]
async fn an_invitation_and_a_domain_of_one_organization_offer_it_once() {
    const ROBIN: &str = "robin@example.com";
    let mut place = Place::open().await;
    place.each_their_own().await;
    place.robin_is_elsewhere().await;
    let mut kim = place.kim_makes_hillside().await;
    place.is_invited(&mut kim, ROBIN).await;
    place
        .run(
            "INSERT INTO domains (organization_id, domain, value, added_at, seen_at, joins)
            SELECT id, 'example.com', 'v', now(), now(), true FROM organizations
            WHERE title = 'Hillside Garage'",
        )
        .await;
    let to = place.robin_signs_up().await;

    // Whoever chose the invitation needs to show nothing for it.
    let id = "SELECT id::text FROM organizations WHERE title = 'Hillside Garage'";
    let chosen = format!("{to}&to={}", place.value(id).await);
    let invited = place.owner.get(&chosen).await;
    assert_eq!(invited.status, 200, "{}", invited.body);
    assert!(!invited.body.contains(SHOW), "{}", invited.body);
    assert!(!field(&invited.body, "into").is_empty());

    let page = place.owner.get(&to).await;
    let fields = sent_by(&page, SHOW);
    let digits_at = send(&mut place.owner, SHOW, &fields).await.onward();
    // The letter that invites them came first.
    let digits = place.digits(ROBIN, 1).await;
    let typed = [("code", digits.as_str())];
    let back = place.owner.fill_in(&digits_at, &typed).await.onward();
    let page = place.owner.get(&back).await;
    let join = "<span>Join Hillside Garage<small>";
    assert_eq!(page.body.matches(join).count(), 1, "{}", page.body);
}
