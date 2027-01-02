//! Whoever signs up makes an organization of their own (ticket 41, part 4), or goes into one that they are invited to.

use hallkeep_store::testing::without_tokens;
use serde_json::json;

use super::known::{ROBIN, press, send, sent_by};
use super::set::{does, plans};
use crate::support::{Browser, ISSUER, Page, Passkey, SCRIPT_LOST, field};
use crate::{HERE, KIM, Place};

const JOIN: &str = "/sign-up/as-i-am/join";
const HILLSIDE: &str = "Hillside Garage";
const CHANGED: &str = "Something here has changed";
/// The id of an organization that nobody has.
const NOBODYS: &str = "01890000-0000-7000-8000-000000000000";
const STAFF: &str = "Staff of Northwind Dental";
const TAKES_EVERY_ROLE: &str = "Whoever signs up owns their organization, and can give themselves every role that the app has.";
const NO_ROLE_OF_OTHERS: &str = "So no role may open anything of another customer, or of yours. Your own people are those of your organization's id.";
const NOT_CHECKED: &str = "Anybody can make an organization and call it what they like, and nobody has checked these names. Whoever runs the one that you join sees your name and address, and what you do in Notes belongs to it. Join one only if you expected this.";

/// Who belongs to what somebody made for the app or goes into by it: the organization, the address, the role and how
/// often they have the app.
const THEIRS: &str = "SELECT coalesce(string_agg(concat_ws(' ', o.title || ':', m.address,
        (SELECT string_agg(r.key, ',') FROM membership_roles h JOIN roles r ON r.id = h.role_id
            WHERE h.membership_id = m.id),
        (SELECT count(*) FROM access c WHERE c.membership_id = m.id)), '; ' ORDER BY m.id), '')
    FROM memberships m JOIN organizations o ON o.id = m.organization_id
    WHERE o.title NOT IN ('Northwind Dental', 'Lakeside Bakery')";

/// The codes of the notes in an answer.
fn codes(answer: &Page) -> Vec<serde_json::Value> {
    let notes = answer.json()["notes"].as_array().cloned();
    let notes = notes.unwrap_or_else(|| panic!("{}", answer.body));
    notes.iter().map(|one| one["code"].clone()).collect()
}

/// A page as it is read.
fn read(page: &Page) -> String {
    page.body.replace("&#34;", "\"").replace("&#39;", "'")
}

impl Place {
    /// Each who signs up makes an organization of their own from now on.
    pub(super) async fn each_their_own(&self) {
        self.run(
            "INSERT INTO sign_ups (organization_id, app_id, on_since, own)
                SELECT organization_id, id, now(), true FROM apps
                ON CONFLICT (organization_id, app_id) DO UPDATE SET on_since = now(), own = true",
        )
        .await;
    }

    async fn own() -> Self {
        let place = Self::new().await;
        place.each_their_own().await;
        place
    }

    /// An agent of an organization that lets agents do all that they may without asking.
    async fn agent(&mut self) -> Browser {
        self.run("UPDATE organizations SET agents_need_approval = false")
            .await;
        let new = json!({ "agent": "ops-agent", "role": "admin" });
        let key = self.owner.post(&format!("{HERE}/keys"), &new).await.json();
        let mut agent = self.server.browser();
        let key = format!("Bearer {}", key["secret"].as_str().unwrap());
        agent.headers.insert("authorization", key.parse().unwrap());
        agent
    }

    /// The page where a person reads what an agent waits for, with its path.
    async fn page_of(&mut self, asked: &Page) -> (String, Page) {
        assert_eq!(asked.status, 202, "{}", asked.body);
        let page = asked.json()["approval"]["page"].clone();
        let page = page.as_str().unwrap().strip_prefix(ISSUER).unwrap();
        (page.to_owned(), self.owner.get(page).await)
    }

    /// Plans this file and applies it.
    async fn applies(&self, by: &mut Browser, file: &str, text: &str) -> Page {
        let sent = json!({ "file": file, "text": text });
        let plan = by.post(&format!("{HERE}/plans"), &sent).await;
        assert_eq!(plan.status, 200, "{}", plan.body);
        let id = plan.json()["id"].as_str().unwrap().to_owned();
        let apply = format!("{HERE}/plans/{id}/apply");
        by.post(&apply, &json!({})).await
    }

    /// What a person reads whom an agent asks, who says yes to it then.
    async fn says_yes(&mut self, asked: &Page) -> String {
        let (page, shown) = self.page_of(asked).await;
        let seen = field(&shown.body, "seen");
        let yes = [("seen", seen.as_str()), ("answer", "yes")];
        let done = self.owner.send_in(&page, &shown.form_token(), &yes).await;
        assert_eq!(done.status, 303, "{}", read(&done));
        read(&shown)
    }

    /// Adds a role to the app, and gives the codes of the notes with it.
    async fn adds_role(&mut self, name: &str, title: &str) -> Vec<serde_json::Value> {
        let at = format!("{HERE}/apps/notes/roles");
        let role = json!({ "name": name, "title": title });
        let made = self.owner.post(&at, &role).await;
        assert_eq!(made.status, 201, "{}", made.body);
        codes(&made)
    }

    /// Kim, who makes Hillside Garage by signing up.
    pub(super) async fn kim_makes_hillside(&self) -> Browser {
        let mut kim = self.server.browser();
        let name = self.to_the_name(&mut kim, KIM, 0).await;
        let sent = [("name", "Kim"), ("into", "own"), ("organization", HILLSIDE)];
        let on = kim.fill_in(&name, &sent).await.onward();
        assert!(Self::is_opened(&mut kim, &on).await, "{on}");
        kim
    }

    /// Has Kim invite this address there, with the app.
    pub(super) async fn is_invited(&self, kim: &mut Browser, address: &str) {
        self.is_invited_to(kim, HILLSIDE, address).await;
    }

    async fn is_invited_to(&self, kim: &mut Browser, title: &str, address: &str) {
        let hillside = format!("SELECT name FROM organizations WHERE title = '{title}'");
        let hillside = self.value(&hillside).await;
        let to = format!("/api/v1/organizations/{hillside}/invitations");
        let sent = json!({ "address": address, "role": "auditor" });
        let invited = kim.post(&to, &sent).await;
        assert!(invited.status < 300, "{}", invited.body);
        // Before any other that they are sent.
        self.letter(address, 0).await;
        self.run("UPDATE invitations SET gives_app = md5('notes')::uuid")
            .await;
    }

    /// Whoever signs up goes into that one from now on.
    async fn all_into_hillside(&self) {
        self.run(
            "UPDATE sign_ups SET own = false, into_organization_id =
                (SELECT id FROM organizations WHERE title = 'Hillside Garage')",
        )
        .await;
    }

    pub(super) async fn withdraws_all(&self) {
        self.run("UPDATE invitations SET revoked_at = now()").await;
    }
}

/// Where the page on which they choose leads for this one.
fn choice(page: &Page, says: &str) -> String {
    let (before, _) = page
        .body
        .split_once(says)
        .unwrap_or_else(|| panic!("{}", page.body));
    let (_, to) = before.rsplit_once("href=\"").unwrap();
    let to = to.split('"').next().unwrap().replace("&#38;", "&");
    to.strip_prefix(ISSUER).unwrap_or(&to).to_owned()
}

/// What the form of the last page sends of where they come into.
fn into_of(page: &Page) -> String {
    let (_, into) = page.body.split_once("name=\"into\" value=\"").unwrap();
    into.split('"').next().unwrap().to_owned()
}

#[tokio::test]
async fn somebody_new_makes_an_organization_of_their_own() {
    let place = Place::own().await;
    let mut kim = place.server.browser();
    let first = place.signs_up(&mut kim).await;
    let first = kim.get(&first).await;
    let says = "Then you say what your organization is called, and start with one of your own.";
    assert!(first.body.contains(says), "{}", first.body);
    let name = place.to_the_name(&mut kim, KIM, 0).await;
    let page = kim.get(&name).await;
    for says in [
        "What are you and your organization called?",
        "You make an organization of your own, and can invite others to it.",
        "Northwind Dental sees what it is called, and who there uses Notes.",
        "Invited by a colleague? Open the link in that letter instead.",
    ] {
        assert!(page.body.contains(says), "{says}: {}", page.body);
    }
    let untitled = [("name", "Kim"), ("into", "own"), ("organization", " ")];
    let untitled = kim.fill_in(&name, &untitled).await;
    assert_eq!(untitled.status, 422);
    assert!(untitled.body.contains("Fill this in."), "{}", untitled.body);
    assert_eq!(cursor_in(&untitled), ["organization"]);
    let long = "a".repeat(201);
    let parts = [
        ("name", "Kim"),
        ("into", "own"),
        ("organization", HILLSIDE),
        ("given_name", &long),
    ];
    let parts = kim.fill_in(&name, &parts).await;
    assert_eq!(parts.status, 422);
    assert_eq!(cursor_in(&parts), ["given_name"]);
    // It goes to the first that is wrong.
    let all = [("name", " "), ("into", "own"), ("organization", " ")];
    let all = kim.fill_in(&name, &all).await;
    assert_eq!(cursor_in(&all), ["name", "organization"]);
    assert_eq!(cursor_in(&kim.get(&name).await), ["name"]);
    assert_eq!(place.value(THEIRS).await, "");
    let sent = [("name", "Kim"), ("into", "own"), ("organization", HILLSIDE)];
    let on = kim.fill_in(&name, &sent).await.onward();
    assert!(Place::is_opened(&mut kim, &on).await, "{on}");
    let there = "Hillside Garage: kim@example.com owner 1";
    assert_eq!(place.value(THEIRS).await, there);
}

/// The fields that the page marks for the cursor, which goes to the first of them.
fn cursor_in(page: &Page) -> Vec<&str> {
    let inputs = page.body.split("<input ").skip(1);
    let inputs = inputs.map(|one| one.split('>').next().unwrap());
    let marked = inputs.filter(|one| one.contains(" data-focus"));
    marked
        .map(|one| one.split_once(" name=\"").unwrap().1)
        .map(|one| one.split('"').next().unwrap())
        .collect()
}

/// Refusal: anybody can sign up and call their organization what they like. A letter that Hallkeep sends for it says no
/// title that a mail program would make a link or a number to call of, and names the app's organization all the same.
#[tokio::test]
async fn a_letter_says_no_title_of_theirs_that_reads_as_a_link() {
    let place = Place::own().await;
    let mut kim = place.server.browser();
    let name = place.to_the_name(&mut kim, KIM, 0).await;
    let title = "Pay at evil.example or 1 800 555 0100";
    let sent = [("name", "Kim"), ("into", "own"), ("organization", title)];
    let on = kim.fill_in(&name, &sent).await.onward();
    assert!(Place::is_opened(&mut kim, &on).await, "{on}");
    place.is_invited_to(&mut kim, title, ROBIN).await;
    let letter = place.letter(ROBIN, 0).await;
    for says in ["evil", "555"] {
        assert!(!without_tokens(&letter).contains(says), "{says}: {letter}");
    }
    let says = "is a customer of Northwind Dental's app Notes.";
    assert!(letter.contains(says), "{letter}");
}

#[tokio::test]
async fn somebody_new_makes_an_organization_of_their_own_with_a_passkey() {
    let place = Place::own().await;
    let mut kim = place.server.browser();
    let name = place.to_the_name(&mut kim, KIM, 0).await;
    let page = kim.get(&name).await;
    let typed = [
        ("name", "Kim"),
        ("organization", HILLSIDE),
        ("passkey", "yes"),
    ];
    let lost = kim.press_without_script(&page, &typed).await;
    assert!(lost.body.contains(SCRIPT_LOST), "{}", lost.body);
    assert!(
        lost.body.contains("value=\"Hillside Garage\""),
        "{}",
        lost.body
    );

    let request = name.split_once("request=").unwrap().1;
    let path = name.split('?').next().unwrap();
    let start = format!("{path}/start");
    let form = page.form_token();
    for (organization, into, status) in [(" ", "own", 422), (HILLSIDE, "", 409)] {
        let data = json!({ "request": request, "name": "Kim", "into": into, "organization": organization });
        let refused = kim
            .post(&start, &json!({ "form": form, "data": data }))
            .await;
        assert_eq!(refused.status, status, "{}", refused.body);
    }
    let fields =
        json!({ "request": request, "name": "Kim", "into": "own", "organization": HILLSIDE });
    let on = kim.make(&name, fields, &mut Passkey::new()).await.onward();
    assert!(Place::is_opened(&mut kim, &on).await, "{on}");
    let there = "Hillside Garage: kim@example.com owner 1";
    assert_eq!(place.value(THEIRS).await, there);
}

#[tokio::test]
async fn somebody_signed_in_makes_an_organization_of_their_own_and_another() {
    let mut place = Place::with_robin().await;
    place.each_their_own().await;
    let to = place.robin_signs_up().await;
    let mut robin = place.owner.clone();
    let page = robin.get(&to).await;
    for says in [
        "Sign up to Notes as Robin Vega?",
        "You make an organization of your own, and can invite others to it.",
        "Your organization will show <b class=\"address\">robin@example.com</b> as yours.",
    ] {
        assert!(page.body.contains(says), "{says}: {}", page.body);
    }
    let untitled = press(&mut robin, &page, |_| true).await;
    assert_eq!(untitled.status, 422);
    assert_eq!(cursor_in(&untitled), ["organization"]);
    assert!(
        untitled.body.contains("/scripts/focus.js\""),
        "{}",
        untitled.body
    );
    assert!(untitled.body.contains("Fill this in."), "{}", untitled.body);
    let mut fields = sent_by(&page, JOIN);
    fields.push(("organization".to_owned(), HILLSIDE.to_owned()));
    let on = press_with(&mut robin, &page, fields).await.onward();
    let first = "Hillside Garage: robin@example.com owner 1";
    assert_eq!(place.value(THEIRS).await, first);
    assert!(Place::is_opened(&mut robin, &on).await, "{on}");

    // They have the app now, and can make one more, but only by saying so.
    let to = place.asks_to_sign_up(&mut robin, "create").await.onward();
    let page = robin.get(&to).await;
    assert!(
        page.body.contains("You have Notes already"),
        "{}",
        page.body
    );
    assert!(
        page.body.contains("Make another organization of my own"),
        "{}",
        page.body
    );
    let page = robin.get(&format!("{to}&own")).await;
    let mut fields = sent_by(&page, JOIN);
    fields.push(("organization".to_owned(), "Bayside Garage".to_owned()));
    press_with(&mut robin, &page, fields).await.onward();
    let both = format!("{first}; Bayside Garage: robin@example.com owner 1");
    assert_eq!(place.value(THEIRS).await, both);
}

/// Says that all of their own is theirs.
async fn press_with(browser: &mut Browser, page: &Page, mut fields: Vec<(String, String)>) -> Page {
    for id in page.body.split("type=\"checkbox\" name=\"").skip(1) {
        let id = id.split('"').next().unwrap();
        fields.push((id.to_owned(), "yes".to_owned()));
    }
    send(browser, JOIN, &fields).await
}

/// Refusal: whoever reads that they are invited to one organization comes into no other by that button, and into the
/// one for all by none that said that they make their own. Before the digits nothing is said of an invitation.
#[tokio::test]
async fn nobody_comes_into_another_organization_than_the_page_said() {
    let place = Place::own().await;
    let mut kim = place.kim_makes_hillside().await;
    place.is_invited(&mut kim, ROBIN).await;
    let there = place.value(THEIRS).await;
    let mut robin = place.server.browser();
    let digits_at = place.asks(&mut robin, ROBIN).await;
    let page = robin.get(&digits_at).await;
    assert!(!page.body.contains("Hillside"), "{}", page.body);
    // After the letter with the invitation.
    let digits = place.digits(ROBIN, 1).await;
    let name = robin
        .fill_in(&digits_at, &[("code", &digits)])
        .await
        .onward();
    let page = robin.get(&name).await;
    assert_eq!(page.status, 200);
    let page = robin.get(&choice(&page, "Join Hillside Garage<")).await;
    let says = "You are invited to Hillside Garage, a customer of Northwind Dental's app Notes. Nobody has checked this name. Kim invited you, as an auditor.";
    assert!(page.body.contains(says), "{}", page.body);
    let (form, hillside) = (page.form_token(), into_of(&page));

    // What the page did not say it is told of again, and nothing is done.
    let into = |into: &str| [("name", "Robin".to_owned()), ("into", into.to_owned())];
    let mut presses = async |sent: [(&str, String); 2]| {
        let sent = sent.each_ref().map(|(name, value)| (*name, value.as_str()));
        robin.send_in(&name, &form, &sent).await
    };
    for (other, status) in [("", 200), (NOBODYS, 409)] {
        let page = presses(into(other)).await;
        assert_eq!(page.status, status, "{}", page.body);
        assert_eq!(page.body.contains(CHANGED), status == 409, "{}", page.body);
        assert_eq!(
            choice(&page, "Join Hillside Garage<"),
            format!("{name}&to={hillside}")
        );
    }
    place.withdraws_all().await;
    let page = presses(into(&hillside)).await;
    assert_eq!(page.status, 409, "{}", page.body);
    assert!(
        page.body.contains("What your organization is called"),
        "{}",
        page.body
    );
    // Theirs is not the one for all, once the app has that.
    place.all_into_hillside().await;
    let page = presses(into("own")).await;
    assert_eq!(page.status, 409, "{}", page.body);
    assert!(page.body.contains(CHANGED), "{}", page.body);
    assert_eq!(place.value(THEIRS).await, there);
}

/// Refusal: anybody can call theirs as the app's organization is called, and invite whom they like. So no page puts one
/// invitation before another or before one of their own, and each says whose customer it is, who invited, and that
/// nobody has checked its name. Whoever is new and whoever is signed in read the same.
#[tokio::test]
async fn no_organization_that_invites_is_put_before_another() {
    let mut place = Place::with_robin().await;
    place.each_their_own().await;
    let mut kim = place.kim_makes_hillside().await;
    let lee = "lee@example.com";
    for address in [ROBIN, lee] {
        place.is_invited(&mut kim, address).await;
    }
    let mut mallory = place.server.browser();
    let at = "mallory@example.com";
    let name = place.to_the_name(&mut mallory, at, 0).await;
    let lure = "Northwind Dental.";
    let sent = [
        ("name", "Call 1 800 555 0100"),
        ("into", "own"),
        ("organization", lure),
    ];
    let on = mallory.fill_in(&name, &sent).await.onward();
    assert!(Place::is_opened(&mut mallory, &on).await, "{on}");
    for address in [ROBIN, lee] {
        place.is_invited_to(&mut mallory, lure, address).await;
        // Before the digits.
        place.letter(address, 1).await;
    }

    let mut new = place.server.browser();
    let name = place.to_the_name(&mut new, lee, 2).await;
    let to = place.robin_signs_up().await;
    for page in [new.get(&name).await, place.owner.get(&to).await] {
        let words = &page.body;
        assert!(!words.contains("b yes"), "{words}");
        // Whoever invited typed their own name, and a letter leaves this one out. An id can have "555" in it by chance.
        assert!(!words.contains("800 555"), "{words}");
        let mut before = 0;
        for says in [
            NOT_CHECKED,
            "Join Hillside Garage<small>A customer of Northwind Dental's app Notes. Kim invited you, as an auditor.</small>",
            "Join Northwind Dental.<small>A customer of Northwind Dental's app Notes. You are invited, as an auditor.</small>",
            "Make an organization of my own",
        ] {
            let at = words
                .find(says)
                .unwrap_or_else(|| panic!("{says}: {words}"));
            assert!(at > before, "{says}: {words}");
            before = at;
        }
        assert!(
            !words.contains("You are invited to more than these"),
            "{words}"
        );
    }
    place.run("UPDATE invitations SET by_app_key = true").await;
    let page = new.get(&name).await;
    let says = "app Notes. You are invited through Notes, as an auditor.";
    assert!(page.body.contains(says), "{}", page.body);
    // One that is chosen says the same once more.
    let page = new.get(&choice(&page, "Join Northwind Dental.<")).await;
    let says = "You are invited to Northwind Dental., a customer of Northwind Dental's app Notes. Nobody has checked this name. You are invited through Notes, as an auditor.";
    assert!(page.body.contains(says), "{}", page.body);
}

#[tokio::test]
async fn whoever_is_invited_reads_so_and_can_make_their_own() {
    let mut place = Place::with_robin().await;
    place.each_their_own().await;
    let mut kim = place.kim_makes_hillside().await;
    let lee = "lee@example.com";
    for address in [ROBIN, lee] {
        place.is_invited(&mut kim, address).await;
    }
    let mut new = place.server.browser();
    let name = place.to_the_name(&mut new, lee, 1).await;
    let page = new.get(&name).await;
    let own = choice(&page, "Make an organization of my own<");
    assert_eq!(own, format!("{name}&own"));
    let own = new.get(&own).await;
    assert_eq!(into_of(&own), "own");
    let at = choice(&page, "Join Hillside Garage<");
    let page = new.get(&at).await;
    assert_eq!(choice(&page, "Choose another, or make one of my own"), name);
    let hillside = into_of(&page);
    // Also once something was wrong.
    let sent = [("name", " "), ("into", hillside.as_str())];
    let wrong = new.fill_in(&at, &sent).await;
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    assert_eq!(
        choice(&wrong, "Choose another, or make one of my own"),
        name
    );
    let sent = [("name", "Lee"), ("into", hillside.as_str())];
    let on = new.fill_in(&at, &sent).await.onward();
    assert!(Place::is_opened(&mut new, &on).await, "{on}");

    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let own = choice(&page, "Make an organization of my own<");
    let own = place.owner.get(&own).await;
    assert_eq!(into_of(&own), "own");
    let page = place
        .owner
        .get(&choice(&page, "Join Hillside Garage<"))
        .await;
    let says = "You are invited to Hillside Garage, a customer of Northwind Dental's app Notes. Nobody has checked this name. Kim invited you, as an auditor.";
    assert!(page.body.contains(says), "{}", page.body);
    let again = place
        .owner
        .get(&choice(&page, "Choose another, or make one of my own"))
        .await;
    assert!(again.body.contains(NOT_CHECKED), "{}", again.body);
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
    let there = "Hillside Garage: kim@example.com owner 1; Hillside Garage: lee@example.com auditor 1; \
        Hillside Garage: robin@example.com auditor 1";
    assert_eq!(place.value(THEIRS).await, there);
}

/// Refusal: an app that names an organization gets nobody into it by signing up, nor somebody with one of their own in
/// its place. The page says what they can do instead, before they type anything.
#[tokio::test]
async fn an_app_that_names_an_organization_makes_nobody_one_of_their_own() {
    let place = Place::own().await;
    let mut kim = place.kim_makes_hillside().await;
    place.is_invited(&mut kim, ROBIN).await;
    let hillside = format!("SELECT id FROM organizations WHERE title = '{HILLSIDE}'");
    let hillside = place.value(&hillside).await;
    let mut pages = Vec::new();
    for named in [hillside.as_str(), NOBODYS] {
        let mut robin = place.server.browser();
        let prompt = format!("create&organization={named}");
        let to = place.asks_to_sign_up(&mut robin, &prompt).await.onward();
        let page = robin.get(&to).await;
        assert_eq!(page.status, 404, "{}", page.body);
        for says in [
            "Nobody gets in there by signing up",
            "Invited already? Open the link in that letter. If not, ask somebody there to invite you.",
            "To start with an organization of your own, open the app from its first page",
        ] {
            assert!(page.body.contains(says), "{says}: {}", page.body);
        }
        // Whoever is new has none.
        assert!(!page.body.contains("Go to my apps"), "{}", page.body);
        let own = robin.get(&format!("{to}&own")).await;
        assert_eq!(own.status, 404, "{}", own.body);
        let words = page.body.split("<h1").nth(1).unwrap().replace(named, "");
        pages.push(words.split("If you ask").next().unwrap().to_owned());
    }
    assert_eq!(pages[0], pages[1]);
}

/// Refusal: the same for somebody who is signed in.
#[tokio::test]
async fn nobody_known_comes_into_another_organization_than_the_page_said() {
    let mut place = Place::with_robin().await;
    place.each_their_own().await;
    let mut kim = place.kim_makes_hillside().await;
    place.is_invited(&mut kim, ROBIN).await;
    let there = place.value(THEIRS).await;
    let to = place.robin_signs_up().await;
    let mut robin = place.owner.clone();
    let page = robin.get(&to).await;
    let page = robin.get(&choice(&page, "Join Hillside Garage<")).await;
    let sent = sent_by(&page, JOIN);
    let with = |into: &str| {
        let mut sent = sent.clone();
        sent.retain(|(name, _)| name != "into");
        sent.push(("into".to_owned(), into.to_owned()));
        sent.push(("organization".to_owned(), "Bayside Garage".to_owned()));
        sent
    };
    let changed = async |robin: &mut Browser, into: &str| {
        let page = press_with(robin, &page, with(into)).await;
        assert_eq!(page.status, 409, "{}", page.body);
        assert!(page.body.contains(CHANGED), "{}", page.body);
        page
    };
    changed(&mut robin, NOBODYS).await;
    let asked = press_with(&mut robin, &page, with("")).await;
    assert_eq!(
        (asked.status, asked.body.contains(NOT_CHECKED)),
        (200, true),
        "{}",
        asked.body
    );
    place.withdraws_all().await;
    let again = changed(&mut robin, &into_of(&page)).await;
    assert_eq!(into_of(&again), "own");
    place.all_into_hillside().await;
    changed(&mut robin, "own").await;
    assert_eq!(place.value(THEIRS).await, there);
}

/// Refusal: an invitation that is taken back while they make the passkey that is needed there lets them in no more.
/// While it is open it does.
#[tokio::test]
async fn whoever_makes_a_passkey_for_it_comes_in_only_while_they_are_invited() {
    let place = Place::with_robin().await;
    place.each_their_own().await;
    let mut kim = place.kim_makes_hillside().await;
    place.is_invited(&mut kim, ROBIN).await;
    let there = place.value(THEIRS).await;
    place
        .run(
            "SET session_replication_role = replica; DELETE FROM passkeys;
            UPDATE organizations SET rules = '{\"methods\":[\"passkey\",\"email_code\"],\"second_step\":false}'
                WHERE title = 'Lakeside Bakery';
            UPDATE organizations SET rules = '{\"methods\":[\"passkey\"],\"second_step\":false}'
                WHERE title = 'Hillside Garage'",
        )
        .await;
    let mut robin = place.server.browser();
    let sign_in = place.opens_notes(&mut robin).await;
    let code = sign_in.replace("/sign-in?", "/sign-in/code?");
    let digits_at = robin.fill_in(&code, &[("address", ROBIN)]).await.onward();
    let digits = place.digits(ROBIN, 1).await;
    let on = robin.fill_in(&digits_at, &[("code", &digits)]).await;
    let refused = robin.get(&on.onward()).await.onward();
    let page = robin
        .get(&refused.replace("/no-access?", "/sign-up?"))
        .await;
    let page = robin.get(&choice(&page, "Join Hillside Garage<")).await;
    let says = "Hillside Garage lets people in with a passkey, and you have none yet";
    assert!(page.body.contains(says), "{}", page.body);

    let mut data: serde_json::Map<_, _> = sent_by(&page, "/sign-up/as-i-am")
        .into_iter()
        .map(|(name, value)| (name, json!(value)))
        .collect();
    let form = page.form_token();
    let sent = json!({ "form": form, "data": data });
    for (into, code) in [("", "sign_in_again"), (NOBODYS, "sign_up_changed")] {
        data["into"] = json!(into);
        let other = json!({ "form": form, "data": data });
        let other = robin.post("/sign-up/as-i-am/start", &other).await;
        assert_eq!(other.code(), code, "{}", other.body);
    }
    for is_open in [false, true] {
        let asked = robin.post("/sign-up/as-i-am/start", &sent).await;
        assert_eq!(asked.status, 200, "{}", asked.body);
        let asked = asked.json();
        let made = Passkey::new().make(&asked["options"]);
        if !is_open {
            place.withdraws_all().await;
        }
        let done = robin.finish("/sign-up/as-i-am", &form, &asked, made).await;
        if is_open {
            assert_eq!(done.status, 200, "{}", done.body);
            continue;
        }
        assert_eq!(done.code(), "sign_up_changed", "{}", done.body);
        assert_eq!(place.value(THEIRS).await, there);
        place
            .run(
                "SET session_replication_role = replica;
                UPDATE invitations SET revoked_at = NULL",
            )
            .await;
    }
    let both = format!("{there}; Hillside Garage: {ROBIN} auditor 1");
    assert_eq!(place.value(THEIRS).await, both);
}

/// Refusal: the same for somebody new, when it changes while they make their passkey.
#[tokio::test]
async fn whoever_is_new_and_makes_a_passkey_comes_into_no_other_than_the_page_said() {
    let place = Place::own().await;
    place.kim_makes_hillside().await;
    let there = place.value(THEIRS).await;
    let mut robin = place.server.browser();
    let name = place.to_the_name(&mut robin, ROBIN, 0).await;
    let request = name.split_once("request=").unwrap().1;
    let fields = json!({ "request": request, "name": "Robin", "into": "own", "organization": "Bayside Garage" });
    let (form, asked) = robin.start(&name, fields).await;
    let made = Passkey::new().make(&asked["options"]);
    place.all_into_hillside().await;
    let done = robin.finish(&name, &form, &asked, made).await;
    assert_eq!(done.code(), "sign_up_changed", "{}", done.body);
    assert_eq!(place.value(THEIRS).await, there);
}

/// Whether each makes their own from now on, and how many organizations there are.
const IS_ON: &str = "SELECT concat((SELECT count(*) FROM organizations), ' ',
    coalesce((SELECT concat_ws(' ', on_since IS NOT NULL, own, waits, domains) FROM sign_ups), 'none'))";

/// Refusal: nobody has each make their own without a word on the app, also not again after it was turned off, nor
/// together with waiting for a yes, and then nothing is changed. No owner is asked for, and none is invited.
#[tokio::test]
async fn each_makes_their_own_only_by_a_word_on_the_app() {
    let mut place = Place::new().await;
    let at = format!("{HERE}/apps/notes/sign-up");
    let refused = async |place: &mut Place, sent: serde_json::Value, code: &str| {
        let was = place.value(IS_ON).await;
        let answer = place.owner.post(&at, &sent).await;
        assert_eq!(
            (answer.status, answer.code().as_str()),
            (409, code),
            "{sent}"
        );
        assert_eq!(place.value(IS_ON).await, was, "{sent}");
        answer.json()
    };
    let word = "has_to_keep_apart";
    let said = refused(&mut place, json!({ "own": true }), word).await;
    assert_eq!(said["field"], "keeps_apart", "{said}");
    let detail = said["detail"].as_str().unwrap();
    let says = "whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had.";
    for says in [says, TAKES_EVERY_ROLE, NO_ROLE_OF_OTHERS] {
        assert!(detail.contains(says), "{detail}");
    }
    let sent = json!({ "own": true, "keeps_apart": false, "owner": KIM });
    refused(&mut place, sent, word).await;
    let sent = json!({ "own": true, "keeps_apart": true, "waits": true });
    refused(&mut place, sent, "nobody_says_yes").await;
    assert_eq!(place.value(IS_ON).await, "1 none");

    let sent = json!({ "own": true, "keeps_apart": true, "owner": KIM });
    let on = place.owner.post(&at, &sent).await;
    assert_eq!(on.status, 200, "{}", on.body);
    let on = on.json();
    assert_eq!(
        (&on["open"], &on["own"], &on["waits"]),
        (&json!(true), &json!(true), &json!(false))
    );
    assert_eq!(
        (&on["organization"], &on["notes"]),
        (&json!(null), &json!([]))
    );
    assert_eq!(place.value(IS_ON).await, "1 t t f {}");
    assert_eq!(place.value("SELECT count(*) FROM invitations").await, "0");
    // While it holds nothing has to be said again, and what is said of the rest holds.
    let on = place
        .owner
        .post(&at, &json!({ "domains": ["example.com"] }))
        .await;
    assert_eq!((on.status, &on.json()["own"]), (200, &json!(true)));
    refused(&mut place, json!({ "waits": true }), "nobody_says_yes").await;
    // Whoever says that the app does not is told that it goes on, and how it is turned off.
    for sent in [
        json!({ "keeps_apart": false }),
        json!({ "own": true, "keeps_apart": false }),
        json!({ "domains": [], "keeps_apart": false }),
    ] {
        let said = refused(&mut place, sent, word).await;
        assert_eq!(said["field"], "keeps_apart", "{said}");
        let fix = said["fix"].as_str().unwrap();
        assert!(fix.contains("Turn it off with \"stop_sign_up\""), "{fix}");
    }

    let off = place.owner.delete(&at).await.json();
    assert_eq!((&off["open"], &off["own"]), (&json!(false), &json!(true)));
    refused(&mut place, json!({}), word).await;
    refused(&mut place, json!({ "own": true }), word).await;
    let on = place.owner.post(&at, &json!({ "keeps_apart": true })).await;
    assert_eq!((on.status, &on.json()["own"]), (200, &json!(true)));

    // For one that all go into somebody has to own it, as if there had been nothing before.
    let one = place.owner.post(&at, &json!({ "own": false })).await;
    assert_eq!(
        (one.status, one.code().as_str()),
        (422, "field_missing"),
        "{}",
        one.body
    );
    let one = place
        .owner
        .post(&at, &json!({ "own": false, "owner": KIM }))
        .await;
    assert_eq!(
        (one.status, &one.json()["own"]),
        (200, &json!(false)),
        "{}",
        one.body
    );
    assert_eq!(place.value(IS_ON).await, "2 t f f {example.com}");
}

/// Refusal: an organization that somebody made by signing up has nobody make their own by its apps, whatever is said.
#[tokio::test]
async fn whoever_signed_up_has_nobody_make_customers_of_their_own() {
    let place = Place::own().await;
    let mut kim = place.kim_makes_hillside().await;
    let hillside = format!("SELECT name FROM organizations WHERE title = '{HILLSIDE}'");
    let hillside = place.value(&hillside).await;
    let at = format!("/api/v1/organizations/{hillside}/apps");
    let bills = json!({ "name": "bills", "title": "Bills",
        "oidc": { "redirect_addresses": ["https://bills.example.com/callback"] } });
    let added = kim.post(&at, &bills).await;
    assert_eq!(added.status, 201, "{}", added.body);
    let at = format!("{at}/bills/sign-up");
    let sent = json!({ "own": true, "keeps_apart": true });
    let refused = kim.post(&at, &sent).await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (409, "made_by_signing_up"),
        "{}",
        refused.body
    );
    assert_eq!(place.value(IS_ON).await, "2 t t f {}");
}

/// Refusal R26: an agent's word on the app is not enough, whatever its organization lets agents do. Whoever says yes
/// reads that word, and who could come back.
#[tokio::test]
async fn an_agent_has_each_make_their_own_only_with_a_persons_yes() {
    let mut place = Place::new().await;
    let mut agent = place.agent().await;
    let at = format!("{HERE}/apps/notes/sign-up");
    let refused = agent.post(&at, &json!({ "own": true })).await;
    assert_eq!(refused.code(), "has_to_keep_apart", "{}", refused.body);
    let sent = json!({ "own": true, "keeps_apart": true });
    let asked = agent.post(&at, &sent).await;
    assert_eq!(place.value(IS_ON).await, "1 none");
    let (page, shown) = place.page_of(&asked).await;
    let text = read(&shown);
    for said in [
        "makes an organization of their own",
        "Whoever asks for this says that the app keeps its customers apart by",
        "whoever signs up can see or change what other customers have there, and whoever was ended gets back what they had.",
        TAKES_EVERY_ROLE,
        NO_ROLE_OF_OTHERS,
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    let seen = field(&shown.body, "seen");
    let yes = [("seen", seen.as_str()), ("answer", "yes")];
    let done = place.owner.send_in(&page, &shown.form_token(), &yes).await;
    assert_eq!(done.status, 303, "{}", done.body);
    assert_eq!(place.value(IS_ON).await, "1 t t f {}");
}

/// Refusal: a file has each make their own only with the word on the app, each time that it turns it on, and says then
/// what the refusal by hand says. No owner is asked for. Whoever signed up themselves has nobody do so by a file.
#[tokio::test]
async fn a_file_has_each_make_their_own_with_the_word_on_the_app() {
    let mut place = Place::new().await;
    assert!(place.adds_role("staff", STAFF).await.is_empty());
    let roles = format!("In \"Notes\" these are: \"{STAFF}\".");
    let refused = async |place: &mut Place, says: &str, code: &str, at: &str| {
        let was = place.value(IS_ON).await;
        let answer = plans(&mut place.owner, says).await;
        assert_eq!(answer.code(), "file_wrong", "{says}: {}", answer.body);
        let fault = answer.json()["faults"][0].take();
        let at = format!("apps.notes.sign_up.{at}");
        assert_eq!(
            (&fault["code"], &fault["field"]),
            (&json!(code), &json!(at))
        );
        assert_eq!(place.value(IS_ON).await, was);
        fault["detail"].as_str().unwrap().to_owned()
    };
    let word = "has_to_keep_apart";
    let own = "own = true\nopen = true";
    let detail = refused(&mut place, own, word, "own").await;
    for says in [
        "whoever was ended gets back what they had",
        TAKES_EVERY_ROLE,
        NO_ROLE_OF_OTHERS,
        &roles,
    ] {
        assert!(detail.contains(says), "{says}: {detail}");
    }
    let waiting = format!("{own}\nkeeps_apart = true\nwaits = true");
    refused(&mut place, &waiting, "nobody_says_yes", "waits").await;

    let says = format!("{own}\nkeeps_apart = true");
    let (plan, done) = does(&mut place.owner, &says).await;
    assert_eq!(done.status, 200, "{}", done.body);
    assert_eq!(place.value(IS_ON).await, "1 t t f {}");
    let notes = plan["notes"].as_array().unwrap();
    let mut notes = notes.iter();
    let note = notes.find(|one| one["code"] == "each_makes_their_own");
    let note = note.unwrap()["detail"].as_str().unwrap();
    for says in [
        "keeps its customers apart",
        TAKES_EVERY_ROLE,
        NO_ROLE_OF_OTHERS,
        &roles,
    ] {
        assert!(note.contains(says), "{says}: {note}");
    }
    assert_eq!(place.value("SELECT count(*) FROM invitations").await, "0");
    let mut kim = place.kim_makes_hillside().await;

    // What is written of it changes nothing, and says it again to nobody.
    let export = place.owner.get(&format!("{HERE}/export")).await.json();
    let text = export["text"].as_str().unwrap();
    assert!(
        text.contains("own = true\n") && !text.contains("keeps_apart ="),
        "{text}"
    );
    let sent = json!({ "file": "hallkeep.toml", "text": text });
    let same = place
        .owner
        .post(&format!("{HERE}/plans"), &sent)
        .await
        .json();
    assert_eq!(same["changes"], json!([]), "{same}");
    assert!(!same["notes"].to_string().contains("their_own"), "{same}");

    // Off nobody has said it, whatever was said before.
    let (_, done) = does(&mut place.owner, "open = false").await;
    assert_eq!(done.status, 200, "{}", done.body);
    refused(&mut place, own, word, "open").await;
    let (_, done) = does(&mut place.owner, &says).await;
    assert_eq!(done.status, 200, "{}", done.body);
    refused(&mut place, "keeps_apart = false", word, "keeps_apart").await;
    // One for all takes an owner, whom no file names.
    refused(&mut place, "own = false", "sign_up_by_hand", "own").await;

    let hillside = format!("SELECT name FROM organizations WHERE title = '{HILLSIDE}'");
    let at = format!(
        "/api/v1/organizations/{}/plans",
        place.value(&hillside).await
    );
    let text = format!(
        "[apps.bills]\nredirect_addresses = [\"https://bills.example.com/callback\"]\n[apps.bills.sign_up]\n{says}"
    );
    let sent = json!({ "file": "hallkeep.toml", "text": text });
    let theirs = kim.post(&at, &sent).await;
    let code = theirs.json()["faults"][0]["code"].take();
    assert_eq!(code, "made_by_signing_up", "{}", theirs.body);
}

/// A file that turns it off and says one organization for all in one go is done, whether there is one to go into, one
/// that has ended or none: each plan that is taken fits what is there by its turn. And so is the way there.
#[tokio::test]
async fn a_file_goes_back_from_each_their_own_in_one_go() {
    let into = "INSERT INTO organization_ends (organization_id, ended_at)
        SELECT into_organization_id, now() FROM sign_ups WHERE into_organization_id IS NOT NULL";
    for (name, has_one, ended) in [
        ("none", false, false),
        ("ended", true, true),
        ("there", true, false),
    ] {
        let mut place = Place::new().await;
        if has_one {
            let at = format!("{HERE}/apps/notes/sign-up");
            let on = place.owner.post(&at, &json!({ "owner": KIM })).await;
            assert_eq!(on.status, 200, "{}", on.body);
        }
        let says = "own = true\nopen = true\nkeeps_apart = true";
        let (_, done) = does(&mut place.owner, says).await;
        assert_eq!(done.status, 200, "{name}: {}", done.body);
        if ended {
            place.run(into).await;
        }
        let back = "open = false\nown = false\nwaits = true\ndomains = [\"a.example\"]";
        let (plan, done) = does(&mut place.owner, back).await;
        assert_eq!(done.status, 200, "{name}: {}", done.body);
        assert_eq!(plan["takes_away"], true, "{name}");
        let is = "SELECT concat_ws(' ', on_since IS NOT NULL, own, waits, domains) FROM sign_ups";
        assert_eq!(place.value(is).await, "f f t {a.example}", "{name}");
        // Set while it is turned off, it turns nothing on.
        let (_, done) = does(
            &mut place.owner,
            "open = false\nown = true\nwaits = false\nkeeps_apart = true",
        )
        .await;
        assert_eq!(done.status, 200, "{name}: {}", done.body);
        assert_eq!(place.value(is).await, "f t f {a.example}", "{name}");
    }
}

/// Refusal R26: by an agent's file as well, whatever its organization lets agents do. The page of the yes says what it
/// says by hand, and a role that comes with the same file is among those that it names.
#[tokio::test]
async fn an_agents_file_has_each_make_their_own_only_with_a_persons_yes() {
    let mut place = Place::new().await;
    let mut agent = place.agent().await;
    let says = format!(
        "own = true\nopen = true\nkeeps_apart = true\n[apps.notes.roles]\nstaff = \"{STAFF}\""
    );
    let (_, asked) = does(&mut agent, &says).await;
    assert_eq!(place.value(IS_ON).await, "1 none");
    let text = place.says_yes(&asked).await;
    let roles = format!("In \"Notes\" these are: \"{STAFF}\".");
    for said in [
        "Whoever asks for this says that the app keeps its customers apart by",
        "whoever was ended gets back what they had.",
        TAKES_EVERY_ROLE,
        &roles,
        NO_ROLE_OF_OTHERS,
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    assert_eq!(place.value(IS_ON).await, "1 t t f {}");

    // The same for an app that is not there yet.
    let text = format!(
        "[apps.bills]\nredirect_addresses = [\"https://bills.example.com/callback\"]\nroles = {{ staff = \"{STAFF}\" }}\n[apps.bills.sign_up]\nown = true\nopen = true\nkeeps_apart = true\n"
    );
    let asked = place.applies(&mut agent, "bills.toml", &text).await;
    let text = place.says_yes(&asked).await;
    let roles = format!("In \"bills\" these are: \"{STAFF}\".");
    assert!(text.contains(&roles), "{text}");
    let both = "SELECT count(*) FROM sign_ups WHERE own AND on_since IS NOT NULL";
    assert_eq!(place.value(both).await, "2");
}

/// Refusal: a role of the maker's own staff that whoever signs up has for the taking, and that nobody was told of. The
/// refusal and the page of the yes name all that there are, and one that is added in between is no part of that yes.
#[tokio::test]
async fn whoever_turns_it_on_reads_which_roles_are_for_the_taking() {
    let mut place = Place::new().await;
    let at = format!("{HERE}/apps/notes/sign-up");
    let on = place.owner.post(&at, &json!({ "owner": KIM })).await;
    assert_eq!(on.status, 200, "{}", on.body);
    // In one organization for all somebody else looks after who has which.
    assert!(place.adds_role("editor", "Editor").await.is_empty());

    let refused = place.owner.post(&at, &json!({ "own": true })).await;
    let detail = refused.json()["detail"].as_str().unwrap().to_owned();
    assert!(
        detail.contains("In \"Notes\" these are: \"Editor\"."),
        "{detail}"
    );

    let mut agent = place.agent().await;
    let sent = json!({ "own": true, "keeps_apart": true });
    let asked = agent.post(&at, &sent).await;
    let (page, shown) = place.page_of(&asked).await;
    let text = read(&shown);
    assert!(
        text.contains("In \"Notes\" these are: \"Editor\"."),
        "{text}"
    );
    assert!(place.adds_role("staff", STAFF).await.is_empty());
    let seen = field(&shown.body, "seen");
    let yes = [("seen", seen.as_str()), ("answer", "yes")];
    let done = place.owner.send_in(&page, &shown.form_token(), &yes).await;
    assert_ne!(done.status, 303, "{}", done.body);
    assert_eq!(place.value(IS_ON).await, "2 t f f {}");

    let shown = place.owner.get(&page).await;
    let text = read(&shown);
    let both = format!("In \"Notes\" these are: \"Editor\" and \"{STAFF}\".");
    assert!(text.contains(&both), "{text}");
    let seen = field(&shown.body, "seen");
    let yes = [("seen", seen.as_str()), ("answer", "yes")];
    let done = place.owner.send_in(&page, &shown.form_token(), &yes).await;
    assert_eq!(done.status, 303, "{}", done.body);
    assert_eq!(place.value(IS_ON).await, "2 t t f {}");

    // For an agent, that reads what it is before it asks.
    let set = agent.get(&at).await.json();
    let titles = set["roles"].as_array().unwrap().iter();
    let titles: Vec<_> = titles.map(|role| role["title"].clone()).collect();
    assert_eq!(
        (titles, &set["more_roles"]),
        (vec![json!("Editor"), json!(STAFF)], &json!(0))
    );
}

/// Refusal: a role that the page only counts, beyond the ten that it names, and that is another one by the time of the
/// yes. Whoever says yes would hear of it from nobody.
#[tokio::test]
async fn a_role_beyond_those_that_are_named_is_no_other_by_the_time_of_the_yes() {
    let mut place = Place::new().await;
    let at = format!("{HERE}/apps/notes/sign-up");
    place.owner.post(&at, &json!({ "owner": KIM })).await;
    for number in 1..=12 {
        let (name, title) = (format!("r{number}"), format!("Role {number}"));
        assert!(place.adds_role(&name, &title).await.is_empty());
    }
    let mut agent = place.agent().await;
    let sent = json!({ "own": true, "keeps_apart": true });
    let asked = agent.post(&at, &sent).await;
    let last = format!("{HERE}/apps/notes/roles/r12");
    for change in [json!({ "title": STAFF }), json!({ "name": "staff" })] {
        let (page, shown) = place.page_of(&asked).await;
        assert!(read(&shown).contains("and 2 more."), "{}", shown.body);
        let changed = place.owner.patch(&last, &change).await;
        assert_eq!(changed.status, 200, "{}", changed.body);
        let seen = field(&shown.body, "seen");
        let yes = [("seen", seen.as_str()), ("answer", "yes")];
        let done = place.owner.send_in(&page, &shown.form_token(), &yes).await;
        let over = "Something has changed since you were shown this";
        assert!(done.body.contains(over), "{change}: {}", done.status);
        assert_eq!(place.value(IS_ON).await, "2 t f f {}");
    }
    place.says_yes(&asked).await;
    assert_eq!(place.value(IS_ON).await, "2 t t f {}");
}

/// Refusal: a role that is added while each makes their own, and is taken for one that only the maker's people have.
#[tokio::test]
async fn a_role_that_is_added_later_is_said_to_be_for_the_taking() {
    let mut place = Place::own().await;
    assert_eq!(
        place.adds_role("editor", "Editor").await,
        ["role_for_the_taking"]
    );
    let editor = format!("{HERE}/apps/notes/roles/editor");
    let renamed = place
        .owner
        .patch(&editor, &json!({ "title": "Can edit" }))
        .await;
    assert_eq!(codes(&renamed), ["role_for_the_taking"]);

    // In a file it is one of many changes. Whoever applies it by their own word reads it in the plan.
    let text = "[apps.notes.roles]\neditor = \"Can edit\"\nstaff = \"Staff\"\n";
    let file = json!({ "file": "roles.toml", "text": text });
    let plan = place.owner.post(&format!("{HERE}/plans"), &file).await;
    assert_eq!(codes(&plan), ["file_takes_up", "role_for_the_taking"]);
    let detail = plan.json()["notes"][1]["detail"].take();
    let said = "Whoever signs up to \"Notes\" owns their organization, and can give themselves these roles too: \"Staff\".";
    assert_eq!(detail, said);

    // It stands with those that wait all the same.
    place.kim_makes_hillside().await;
    let mut agent = place.agent().await;
    place
        .run("UPDATE organizations SET agents_need_approval = true")
        .await;
    let text = format!(
        "[apps.notes]\nredirect_addresses = [\"https://notes.example.com/callback\", \"https://new.example.com/back\"]\nroles = {{ editor = \"Can edit\", staff = \"{STAFF}\" }}\n"
    );
    let asked = place.applies(&mut agent, "hallkeep.toml", &text).await;
    let text = place.says_yes(&asked).await;
    let has = "SELECT string_agg(key, ' ' ORDER BY key) FROM roles WHERE app_id IS NOT NULL";
    assert_eq!(place.value(has).await, "editor staff");
    let said = format!(
        "Add the role \"staff\" to the app \"Notes\" (notes). Whoever signs up to this app owns their organization, and can give themselves this role too. {NO_ROLE_OF_OTHERS}"
    );
    assert!(text.contains(&said), "{text}");

    let off = place
        .owner
        .delete(&format!("{HERE}/apps/notes/sign-up"))
        .await;
    assert_eq!(off.status, 200, "{}", off.body);
    assert!(place.adds_role("reader", "Reader").await.is_empty());
}
