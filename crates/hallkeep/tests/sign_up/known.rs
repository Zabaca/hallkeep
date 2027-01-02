//! Signing up as somebody who is signed in, with a passkey, and by an app's own button (ticket 41, part 2).

use hallkeep_core::{PersonId, Sessions as _, SignedInBy};
use hallkeep_keys::{RandomToken, TokenKind};
use hallkeep_store::testing::without_tokens;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::{Browser, ISSUER, Page, Passkey, SCRIPT_LOST, SESSION};
use crate::{KIM, NOT_OPEN, OPS, Place, THERE, request_of};

pub const ROBIN: &str = "robin@example.com";
const JOIN: &str = "/sign-up/as-i-am/join";
const ELSE: &str = "You cannot sign up with this address";
/// Before the names of all that they belong to.
const WHOM: &str = "asks the admins of ";

/// The last line of every page on the way to the app.
const LINE: &str = "It is for <bdi>Notes</bdi>, an app of <bdi>Northwind Dental</bdi>.</p>";

/// What a page sends with the button of this form, without what somebody fills in.
pub fn sent_by(page: &Page, action: &str) -> Vec<(String, String)> {
    let mark = format!("action=\"{ISSUER}{action}\"");
    let (_, form) = page
        .body
        .split_once(&mark)
        .unwrap_or_else(|| panic!("no {action} in {}", page.body));
    let form = form.split("</form>").next().unwrap();
    let hidden = form.split("<input type=\"hidden\" name=\"").skip(1);
    hidden
        .map(|one| {
            let (name, rest) = one.split_once("\" value=\"").unwrap();
            (name.to_owned(), rest.split('"').next().unwrap().to_owned())
        })
        .collect()
}

/// The names of the boxes, with what each is about.
fn boxes(page: &Page) -> Vec<(String, String)> {
    let all = page.body.split("<input type=\"checkbox\" name=\"").skip(1);
    all.map(|one| {
        let (name, rest) = one.split_once('"').unwrap();
        let (_, what) = rest.split_once("<b class=\"address\">").unwrap();
        (
            name.to_owned(),
            what.split("</b>").next().unwrap().to_owned(),
        )
    })
    .collect()
}

pub async fn send(browser: &mut Browser, action: &str, fields: &[(String, String)]) -> Page {
    let mut url = reqwest::Url::parse(ISSUER).unwrap();
    url.query_pairs_mut().extend_pairs(fields);
    browser
        .submit(action, url.query().unwrap().to_owned())
        .await
}

/// Presses the button to sign up, with these boxes ticked.
pub async fn press(browser: &mut Browser, page: &Page, ticks: impl Fn(&str) -> bool) -> Page {
    let mut fields = sent_by(page, JOIN);
    let ticked = boxes(page).into_iter().filter(|one| ticks(&one.1));
    fields.extend(ticked.map(|(name, _)| (name, "yes".to_owned())));
    send(browser, JOIN, &fields).await
}

impl Place {
    /// With the app open to whoever signs up, and Robin from elsewhere, where the app is open too and not to them.
    /// The address counts as theirs.
    pub async fn with_robin() -> Self {
        let place = Self::open().await;
        place.robin_is_elsewhere().await;
        place
    }

    pub async fn robin_is_elsewhere(&self) {
        self.run(
                "SET session_replication_role = replica;
                INSERT INTO organizations (id, name, title, rules)
                    SELECT md5('bakery')::uuid, 'lakeside-bakery', 'Lakeside Bakery', rules
                    FROM organizations WHERE name = 'northwind-dental';
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title,
                        served_name, served_title)
                    SELECT organization_id, id, md5('bakery')::uuid, 'Northwind Dental', 'lakeside-bakery',
                        'Lakeside Bakery' FROM apps;
                DELETE FROM membership_roles;
                UPDATE memberships SET organization_id = md5('bakery')::uuid;
                UPDATE person_emails SET verified_at = now()",
        )
        .await;
    }

    /// Whether anybody can sign up, as an admin says.
    async fn takes_people(&self, on: bool) {
        let since = if on { "now()" } else { "NULL" };
        self.run(&format!("UPDATE sign_ups SET on_since = {since}"))
            .await;
    }

    /// Robin opens the app, is turned away and takes the button there.
    pub async fn robin_signs_up(&mut self) -> String {
        let mut robin = self.owner.clone();
        let refused = self.opens_notes(&mut robin).await;
        self.owner = robin;
        assert!(refused.starts_with("/no-access?"), "{refused}");
        let page = self.owner.get(&refused).await;
        let to = refused.replace("/no-access?", "/sign-up?");
        let link = format!("<a class=\"b yes\" href=\"{ISSUER}{to}\">Sign up to Notes</a>");
        assert!(page.body.contains(&link), "{}", page.body);
        // One button leads on, and asking an admin is there beside it.
        assert_eq!(page.body.matches("class=\"b yes\"").count(), 1);
        assert!(page.body.contains("Ask for access"), "{}", page.body);
        assert!(!page.body.contains(WHOM), "{}", page.body);
        to
    }

    /// Robin in a browser that is signed in by the outside login of the bakery, and by nothing else.
    async fn by_an_outside_login(&self) -> Browser {
        let token = RandomToken::new(TokenKind::Session).unwrap();
        let bytes = *token.hash().as_bytes();
        let hash: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        self.run(&format!(
            "INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                SELECT md5('outside')::uuid, person_id, decode('{hash}', 'hex'), now() + interval '1 day'
                FROM person_emails WHERE address = '{ROBIN}';
            INSERT INTO outside_logins (id, organization_id, kind, title)
                SELECT id, id, 'google', 'Google' FROM organizations WHERE title = 'Lakeside Bakery';
            INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at,
                    outside_login_id, outside_edition)
                SELECT gen_random_uuid(), s.id, s.person_id, 'outside_login', o.organization_id, now(),
                    o.login_id, o.edition
                FROM sessions s, outside_editions o WHERE s.id = md5('outside')::uuid"
        ))
        .await;
        let mut there = self.server.browser();
        let cookie = token.expose().to_owned();
        there.cookies.insert(SESSION.to_owned(), cookie);
        there
    }

    pub async fn asks_to_sign_up(&self, browser: &mut Browser, prompt: &str) -> Page {
        let asked = self.asked(prompt).await;
        browser.get(&format!("/oauth/authorize?{asked}")).await
    }

    /// What the app sends.
    async fn asked(&self, prompt: &str) -> String {
        let app = self.value("SELECT md5('notes')::uuid").await;
        format!(
            "client_id={app}&redirect_uri=https%3A%2F%2Fnotes.example.com%2Fcallback\
            &response_type=code&scope=openid+email&state=s&nonce=n&code_challenge_method=S256\
            &code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&prompt={prompt}"
        )
    }
}

const PEOPLE: &str = "SELECT count(*) FROM people";

#[tokio::test]
async fn somebody_signed_in_signs_up_as_who_they_are() {
    let mut place = Place::with_robin().await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    assert_eq!(page.status, 200, "{}", page.body);
    for says in [
        "Sign up to Notes as Robin Vega?",
        "Customers of Notes will show <b class=\"address\">robin@example.com</b> as yours.",
        "Northwind Dental sees who there uses Notes.",
        "The server of Notes may invite people there, and give and take access to Notes.",
        "I am not Robin Vega",
    ] {
        assert!(page.body.contains(says), "{says}: {}", page.body);
    }
    // Looking at it signs nobody up.
    assert_eq!(place.value(THERE).await, "");
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "robin@example.com true");
    assert_eq!(place.value(PEOPLE).await, "1");
    // No letter was needed, and from now on there is nothing to sign up for.
    let letters = "SELECT count(*) FROM jobs WHERE kind = 'send_code'";
    assert_eq!(place.value(letters).await, "0");
    let mut robin = place.owner.clone();
    let to = place.asks_to_sign_up(&mut robin, "create").await.onward();
    let page = robin.get(&to).await;
    assert!(
        page.body.contains("You have Notes already"),
        "{}",
        page.body
    );
    // Whoever is new uses the same browser: the page for an address, and nothing of who is signed in.
    let page = robin.get(&format!("{to}&new")).await;
    assert!(page.body.contains("Your email address"), "{}", page.body);
    let read = without_tokens(&page.body);
    assert!(!read.contains("Robin"), "{}", page.body);
}

/// Each look at the page counts for the network that it comes from, as each at the page that turns them away does.
#[tokio::test]
async fn the_page_for_somebody_known_is_counted() {
    let mut place = Place::with_robin().await;
    let to = place.robin_signs_up().await;
    assert_eq!(place.owner.get(&to).await.status, 200);
    // As when many have looked from there. The page that turned them away made the count.
    let many =
        "UPDATE tries SET held_until = now() + interval '1 hour' WHERE kind = 'no_access_page'";
    place.run(many).await;
    let page = place.owner.get(&to).await;
    assert_eq!(page.status, 429, "{}", page.body);
}

/// What the page holds is of one person and one sign-in.
#[tokio::test]
async fn nobody_is_signed_up_by_a_page_that_is_not_theirs() {
    let mut place = Place::with_robin().await;
    place
        .run(
            "SET session_replication_role = replica;
            INSERT INTO people (id, name) VALUES (md5('kim')::uuid, 'Kim');
            INSERT INTO person_emails (id, person_id, address, verified_at)
                VALUES (md5('kim')::uuid, md5('kim')::uuid, 'kim@example.com', now())",
        )
        .await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let mut fields = sent_by(&page, JOIN);
    let change = |fields: &mut Vec<(String, String)>, name: &str, value: &str| {
        let one = fields.iter_mut().find(|one| one.0 == name).unwrap();
        value.clone_into(&mut one.1);
    };
    // Another session than the one that is here.
    let session = "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5f";
    change(&mut fields, "session", session);
    let other = send(&mut place.owner, JOIN, &fields).await;
    assert_eq!(other.status, 409, "{}", other.body);
    assert!(other.body.contains("Who is signed in here has changed"));

    // An address of somebody else is no address of theirs, and nothing says whose it is.
    let mut fields = sent_by(&page, JOIN);
    let kims = place.value("SELECT md5('kim')::uuid").await;
    change(&mut fields, "with", &kims);
    let other = send(&mut place.owner, JOIN, &fields).await;
    assert!(
        other.body.contains("Which address is it?"),
        "{}",
        other.body
    );
    assert!(!other.body.contains(KIM), "{}", other.body);
    let other = place.owner.get(&format!("{to}&with={kims}")).await;
    assert!(!other.body.contains(KIM), "{}", other.body);

    // Nobody is signed in, and the form is one of this server's all the same.
    let mut nobody = place.server.browser();
    let sign_in = place.opens_notes(&mut nobody).await;
    let form = nobody.get(&sign_in).await.form_token();
    let mut fields = sent_by(&page, JOIN);
    change(&mut fields, "form", &form);
    let request = sign_in.split_once("request=").unwrap().1;
    change(&mut fields, "request", request);
    let sent = send(&mut nobody, JOIN, &fields).await;
    assert!(sent.onward().starts_with("/sign-in?"));

    // They signed in too long ago. The page says no more than their name, and its button signs in again.
    place
        .run(
            "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '16 minutes'",
        )
        .await;
    let old = place.owner.get(&to).await;
    assert!(old.body.contains("Sign in again first"), "{}", old.body);
    assert!(old.body.contains("then=sign-up"), "{}", old.body);
    assert!(!old.body.contains(ROBIN), "{}", old.body);
    let sent = press(&mut place.owner, &page, |_| true).await;
    assert!(sent.body.contains("Sign in again first"), "{}", sent.body);

    // Whoever runs an outside login says who this is, and would read here what is theirs elsewhere.
    let own = "SELECT person_id || ' ' || organization_id FROM memberships";
    let own = place.value(own).await;
    let (person, organization) = own.split_once(' ').unwrap();
    let organization = organization.parse().unwrap();
    let login = place.server.database.outside_login(organization).await;
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let started = place.server.store.start_session(
        PersonId::from_uuid(person.parse().unwrap()),
        SignedInBy::OutsideLogin(login),
        *token.hash().as_bytes(),
        OffsetDateTime::now_utc(),
    );
    started.await.unwrap().unwrap();
    let mut outside = place.owner.clone();
    let cookie = token.expose().to_owned();
    outside.cookies.insert(crate::SESSION.to_owned(), cookie);
    let sent = press(&mut outside, &page, |_| true).await;
    let outside = outside.get(&to).await;
    for answer in [outside, sent] {
        let to = answer.onward();
        assert!(
            to.starts_with("/sign-in?") && to.ends_with("&then=sign-up"),
            "{to}"
        );
    }
    assert_eq!(place.value(THERE).await, "");
}

/// Each of these happens while the page is open.
#[tokio::test]
async fn nobody_known_gets_in_by_what_was_so_a_moment_ago() {
    let mut place = Place::with_robin().await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    place.takes_people(false).await;
    let refused = press(&mut place.owner, &page, |_| true).await;
    assert_eq!(refused.status, 404);
    assert!(refused.body.contains(NOT_OPEN), "{}", refused.body);
    assert_eq!(place.owner.get(&to).await.status, 404);
    place.takes_people(true).await;

    // The address does not count as theirs any more.
    let counts = |at: &str| format!("UPDATE person_emails SET verified_at = {at}");
    place.run(&counts("NULL")).await;
    let refused = press(&mut place.owner, &page, |_| true).await;
    let says = "First show that an address is yours";
    assert!(refused.body.contains(says), "{}", refused.body);
    place.run(&counts("now()")).await;

    // Another gets in as them since, which they were not asked about.
    let asks = "UPDATE organizations SET rules = '{\"methods\":[\"passkey\",\"email_code\"],\"second_step\":false}'";
    place.run(asks).await;
    let more = "INSERT INTO person_emails (id, person_id, address, verified_at)
        SELECT md5('more')::uuid, id, 'vega@example.com', now() FROM people";
    let before = place.owner.get(&to).await;
    place.run(more).await;
    // Nor does their device make a passkey for it, or for a page of another session.
    let mut data: serde_json::Map<_, _> = sent_by(&before, JOIN)
        .into_iter()
        .map(|(name, value)| (name, json!(value)))
        .collect();
    for (session, code) in [
        (None, "own_means_unseen"),
        (Some(Uuid::now_v7()), "signed_in_as_someone_else"),
    ] {
        if let Some(session) = session {
            data.insert("session".to_owned(), json!(session));
        }
        let sent = json!({ "form": before.form_token(), "data": data });
        let start = place.owner.post("/sign-up/as-i-am/start", &sent).await;
        assert_eq!(start.code(), code, "{}", start.body);
    }
    let new = press(&mut place.owner, &before, |_| true).await;
    assert_eq!(new.status, 409, "{}", new.body);
    assert!(new.body.contains("Something here is new"), "{}", new.body);
    assert_eq!(place.value(THERE).await, "");
    // What they do not tick stops working, and that is said before it does.
    let stops = press(&mut place.owner, &new, |_| false).await;
    assert!(stops.body.contains("This stops working"), "{}", stops.body);
    assert_eq!(place.value(THERE).await, "");
    let fields = sent_by(&stops, JOIN);
    assert!(fields.iter().any(|one| one.0 == "sure"), "{fields:?}");
    let on = send(&mut place.owner, JOIN, &fields).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "robin@example.com true");
    let left = "SELECT string_agg(address, ' ') FROM person_emails WHERE verified_at IS NOT NULL";
    assert_eq!(place.value(left).await, ROBIN);
}

#[tokio::test]
async fn whoever_has_several_addresses_says_which_and_whoever_has_none_shows_one() {
    let mut place = Place::with_robin().await;
    place
        .run(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT md5('more')::uuid, id, 'vega@example.com', now() FROM people;
            INSERT INTO person_emails (id, person_id, address)
                SELECT md5('not')::uuid, id, 'not.shown@example.com' FROM people",
        )
        .await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    assert!(page.body.contains("Which address is it?"), "{}", page.body);
    for (address, is_there) in [
        (ROBIN, true),
        ("vega@example.com", true),
        ("not.shown@example.com", false),
    ] {
        assert_eq!(page.body.contains(address), is_there, "{}", page.body);
    }
    let not_shown = place.value("SELECT md5('not')::uuid").await;
    let page = place.owner.get(&format!("{to}&with={not_shown}")).await;
    assert!(page.body.contains("Which address is it?"), "{}", page.body);
    let more = place.value("SELECT md5('more')::uuid").await;
    let page = place.owner.get(&format!("{to}&with={more}")).await;
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "vega@example.com true");

    let mut place = Place::with_robin().await;
    place
        .run("UPDATE person_emails SET verified_at = NULL")
        .await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let says = "First show that an address is yours";
    assert!(page.body.contains(says), "{}", page.body);
    assert!(!page.body.contains(ROBIN), "{}", page.body);
    // They show it on the page about their own, and come back.
    let request = to.split_once('?').unwrap().1;
    let shows = format!("/ways-in?{request}&then=sign-up");
    let link = format!("{ISSUER}{}", shows.replace('&', "&#38;"));
    assert!(page.body.contains(&link), "{}", page.body);
    let page = place.owner.get(&shows).await;
    let id = place.value("SELECT id FROM person_emails").await;
    let action = format!("/ways-in/addresses/{id}");
    let fields = sent_by(&page, &action);
    let digits_at = send(&mut place.owner, &action, &fields).await.onward();
    let digits = place.digits(ROBIN, 0).await;
    let back = place
        .owner
        .fill_in(&digits_at, &[("code", &digits)])
        .await
        .onward();
    assert_eq!(back, to);
    let page = place.owner.get(&back).await;
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
}

/// That the first page says what is so, with asking as the way on, and that all of signing up leads there: a page
/// that was open already as well.
async fn leads_to_asking(place: &mut Place, to: &str, open: &Page, says: &str, whom: &str) {
    let no_access = to.replace("/sign-up?", "/no-access?");
    let pressed = press(&mut place.owner, open, |_| true).await;
    let again = place.owner.get(to).await;
    for page in [pressed, again] {
        assert_eq!(page.onward(), no_access, "{says}");
    }
    let page = place.owner.get(&no_access).await;
    assert!(page.body.contains(says), "{}", page.body);
    for other in ["Sign up to Notes", "You can sign up", "/sign-up?"] {
        assert!(!page.body.contains(other), "{other}: {}", page.body);
    }
    // All that they belong to, and not whether the app is open there.
    let whom = format!("{WHOM}{whom}. They see it if they can open Notes to you.");
    assert!(page.body.contains(&whom), "{}", page.body);
    let asks = "<button class=\"b yes\">Ask for access</button>";
    assert!(page.body.contains(asks), "{}", page.body);
    assert_eq!(page.body.matches("class=\"b yes\"").count(), 1);
    // Once they have asked there is no such button to speak of.
    let mut asked = place.owner.clone();
    let fields = sent_by(&page, "/no-access/ask");
    let on = send(&mut asked, "/no-access/ask", &fields).await;
    assert_eq!(on.status, 303, "{}", on.body);
    let page = asked.get(&no_access).await;
    assert!(page.body.contains("You asked for"), "{}", page.body);
    assert!(!page.body.contains(WHOM), "{}", page.body);
    // The asking first, as the job that passes it on takes them. The other way round each can wait for the
    // other, and a request that the job makes in between stays.
    place
        .run("DELETE FROM asked_access; DELETE FROM access_requests")
        .await;
}

#[tokio::test]
async fn whoever_belongs_there_or_was_ended_there_reads_so() {
    let mut place = Place::with_robin().await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    press(&mut place.owner, &page, |_| true).await.onward();
    // It is theirs, and asks for another way to sign in than the one they are here by.
    let methods = |all: &str| {
        format!(
            "UPDATE organizations SET rules = '{{\"methods\":[{all}],\"second_step\":false}}'
                WHERE title = 'Customers of Notes'"
        )
    };
    place.run(&methods("\"email_code\"")).await;
    let has = place.owner.get(&to).await;
    assert!(has.body.contains("You have Notes already"), "{}", has.body);
    assert!(has.body.contains(LINE), "{}", has.body);
    place.run(&methods("\"passkey\",\"email_code\"")).await;
    // Their access is taken, and they stay.
    place
        .run(
            "SET session_replication_role = replica;
            DELETE FROM access",
        )
        .await;
    let belongs = "You belong to Customers of Notes, and Notes is not open to you there.";
    leads_to_asking(
        &mut place,
        &to,
        &page,
        belongs,
        "Customers of Notes and Lakeside Bakery",
    )
    .await;

    place
        .run(
            "SET session_replication_role = replica;
            UPDATE memberships m SET ended_at = now() FROM organizations o
                WHERE o.id = m.organization_id AND o.title = 'Customers of Notes'",
        )
        .await;
    let was = "You cannot sign up to Notes by yourself any more. An admin of Customers of Notes can invite you.";
    leads_to_asking(&mut place, &to, &page, was, "Lakeside Bakery").await;
    assert_eq!(place.value(THERE).await, "robin@example.com false");
}

/// Asking goes to those whom they belong to, or to the one that the app named alone. Where that is nobody, no button
/// says that they can.
#[tokio::test]
async fn whoever_belongs_nowhere_is_offered_no_asking_that_reaches_nobody() {
    let mut place = Place::with_robin().await;
    let customers = "SELECT id FROM organizations WHERE title = 'Customers of Notes'";
    let customers = place.value(customers).await;
    place
        .run(
            "SET session_replication_role = replica;
            INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
                SELECT gen_random_uuid(), o.id, e.person_id, 'Robin Vega', e.address, now()
                FROM organizations o, person_emails e
                WHERE o.title IN ('Northwind Dental', 'Customers of Notes')
                    AND e.address = 'robin@example.com'",
        )
        .await;
    let notes = place.value("SELECT md5('notes')::uuid").await;
    // Where they belong today, and whether asking reaches anybody, without a name and where the app names the one
    // that people come into. At the owner it is said first that they go by its word, wherever else they belong.
    for (belongs_to, asks, asks_named) in [
        ("", false, false),
        ("Lakeside Bakery", true, false),
        ("Northwind Dental", true, false),
        ("Customers of Notes", true, true),
    ] {
        let change = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = CASE WHEN organization_id =
                (SELECT id FROM organizations WHERE title = '{belongs_to}') THEN NULL ELSE now() END
            WHERE person_id = (SELECT person_id FROM person_emails WHERE address = 'robin@example.com')"
        );
        place.run(&change).await;
        for (named, asks) in [
            (String::new(), asks),
            (format!("&organization={customers}"), asks_named),
        ] {
            let mut robin = place.owner.clone();
            let request = format!("{}{named}", request_of(&notes));
            let at = robin.get(&request).await.onward();
            let page = robin.get(&at).await;
            let what = format!("{belongs_to}, {named}: {}", page.body);
            assert!(
                page.body.contains("You do not have access to Notes"),
                "{what}"
            );
            assert_eq!(page.body.contains("Ask for access"), asks, "{what}");
            assert_eq!(page.body.contains("/no-access/ask"), asks, "{what}");
            // There is always one way on.
            assert_eq!(page.body.matches("class=\"b yes\"").count(), 1, "{what}");
        }
    }
    // Somebody who can sign up, and belongs nowhere, reads of that alone.
    place
        .run(
            "SET session_replication_role = replica;
            DELETE FROM memberships
                WHERE person_id = (SELECT person_id FROM person_emails WHERE address = 'robin@example.com')",
        )
        .await;
    let at = place.opens_notes(&mut place.owner.clone()).await;
    let page = place.owner.get(&at).await;
    assert!(page.body.contains("Sign up to Notes</a>"), "{}", page.body);
    for not in ["ask an admin", "Ask for access"] {
        assert!(!page.body.contains(not), "{not}: {}", page.body);
    }
}

/// Of the address alone, since it was somebody else who left with it.
#[tokio::test]
async fn whoever_has_the_address_of_somebody_who_left_reads_what_else_they_can_do() {
    let mut place = Place::with_robin().await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    place
        .run(&format!(
            "SET session_replication_role = replica;
            INSERT INTO people (id, name) VALUES (md5('before')::uuid, 'Alex Reyes');
            INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
                SELECT md5('before')::uuid, id, md5('before')::uuid, 'Alex Reyes', '{ROBIN}', now()
                FROM organizations WHERE title = 'Customers of Notes'"
        ))
        .await;
    for page in [
        place.owner.get(&to).await,
        press(&mut place.owner, &page, |_| true).await,
    ] {
        assert_eq!(page.status, 409, "{}", page.body);
        assert!(page.body.contains(ELSE), "{}", page.body);
        assert!(!page.body.contains("Alex"), "{}", page.body);
    }
}

/// Refusal: an admin of the organization that the app is from says whether it opens to whoever belongs there, or
/// did. Signing up is no way around that, since the app would know them as who they were.
#[tokio::test]
async fn whoever_has_a_place_where_the_app_is_from_reads_who_opens_it() {
    let mut place = Place::with_robin().await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let joins = "SET session_replication_role = replica;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
        SELECT md5('there')::uuid, o.id, p.id, 'Robin Vega', 'robin@example.com' FROM organizations o, people p
        WHERE o.name = 'northwind-dental'";
    let ended = "SET session_replication_role = replica;
        UPDATE memberships SET ended_at = now() WHERE id = md5('there')::uuid";
    for (change, whom) in [
        (joins, "Lakeside Bakery and Northwind Dental"),
        (ended, "Lakeside Bakery"),
    ] {
        place.run(change).await;
        let word = "You cannot sign up to Notes by yourself, since it is from Northwind Dental. Whoever belongs or belonged there needs the word of an admin.";
        leads_to_asking(&mut place, &to, &page, word, whom).await;
        // The button of the app.
        let mut robin = place.owner.clone();
        let own = place.asks_to_sign_up(&mut robin, "create").await.onward();
        let own = robin.get(&own).await.onward();
        assert!(own.starts_with("/no-access?"), "{own}");
        assert_eq!(place.value(THERE).await, "");
    }
    // One that has ended is named no more, as anywhere else.
    place
        .run(
            "INSERT INTO organization_ends (organization_id, ended_at) VALUES (md5('bakery')::uuid, now())",
        )
        .await;
    let page = place
        .owner
        .get(&to.replace("/sign-up?", "/no-access?"))
        .await;
    assert!(
        page.body
            .contains("You cannot sign up to Notes by yourself"),
        "{}",
        page.body
    );
    assert!(!page.body.contains("Lakeside Bakery"), "{}", page.body);
}

/// Refusal: the page without access says the same to every session that has no sign-in of its own, and what it
/// says is so for each of them.
#[tokio::test]
async fn whoever_has_no_sign_in_of_their_own_reads_the_same_whoever_they_are() {
    let place = Place::with_robin().await;
    let mut there = place.by_an_outside_login().await;
    let no_access = place.opens_notes(&mut there).await;
    assert!(no_access.starts_with("/no-access?"), "{no_access}");
    let to = no_access.replace("/no-access?", "/sign-up?");
    let member = |id: &str, title: &str, ended: &str| {
        format!(
            "SET session_replication_role = replica;
            DELETE FROM memberships WHERE id IN (md5('ours')::uuid, md5('customers')::uuid);
            INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
                SELECT md5('{id}')::uuid, o.id, p.person_id, 'Robin Vega', '{ROBIN}', {ended}
                FROM organizations o, person_emails p WHERE o.title = '{title}' AND p.address = '{ROBIN}'"
        )
    };
    let mut all = Vec::new();
    for change in [
        "SELECT 1".to_owned(),
        member("ours", "Northwind Dental", "NULL"),
        member("ours", "Northwind Dental", "now()"),
        member("customers", "Customers of Notes", "NULL"),
        // And has the app there.
        "INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT md5('has')::uuid, organization_id, md5('notes')::uuid, id FROM memberships
            WHERE id = md5('customers')::uuid"
            .to_owned(),
        member("customers", "Customers of Notes", "now()"),
        // The app is not open to the organization whose login it is.
        "DELETE FROM app_organizations WHERE served_organization_id = md5('bakery')::uuid"
            .to_owned(),
    ] {
        place.run(&change).await;
        let page = there.get(&no_access).await;
        assert_eq!(page.status, 200, "{}", page.body);
        let form = page.form_token();
        let on = there.get(&to).await;
        let (at, way) = (on.header("location").to_owned(), on.status);
        let (headers, sign_in) = (page.headers.len(), there.get(&on.onward()).await);
        let sign_in = sign_in.body.replace(&sign_in.form_token(), "");
        all.push((page.body.replace(&form, ""), headers, at, way, sign_in));
    }
    all.dedup();
    assert_eq!(all.len(), 1, "{all:?}");
    let (page, _, at, ..) = &all[0];
    for says in [
        "You came in by the login of an organization alone.",
        "If you have none, ask an admin of your organization.",
        &format!("<a class=\"b yes\" href=\"{ISSUER}{to}\">Sign in in a way of your own</a>"),
    ] {
        assert!(page.contains(says), "{says}: {page}");
    }
    assert!(!page.contains(WHOM), "{page}");
    assert!(
        at.contains("/sign-in?") && at.ends_with("&then=sign-up"),
        "{at}"
    );
    // The same person by a way of their own.
    let mut robin = place.owner.clone();
    let own_at = place.opens_notes(&mut robin).await;
    let own = robin.get(&own_at).await;
    assert!(
        own.body
            .contains("An admin of Customers of Notes can invite you."),
        "{}",
        own.body
    );
    // Where nobody signs up, no names are said to either.
    place.takes_people(false).await;
    for (browser, at) in [(&mut there, &no_access), (&mut robin, &own_at)] {
        let page = browser.get(at).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert!(!page.body.contains(WHOM), "{}", page.body);
    }
}

/// As on every page on the way to an app: the last line says what it is for, before anybody types anything.
#[tokio::test]
async fn every_page_of_signing_up_says_which_app_it_is_for_and_whose() {
    let mut place = Place::with_robin().await;
    let mut new = place.server.browser();
    let to = place.signs_up(&mut new).await;
    let mut pages = vec![
        new.get(&to).await,
        new.fill_in(&to, &[("address", "sam")]).await,
    ];
    let digits_to = place.asks(&mut new, "sam@example.com").await;
    pages.push(new.get(&digits_to).await);
    pages.push(new.fill_in(&digits_to, &[("code", "000000")]).await);
    let digits = place.digits("sam@example.com", 0).await;
    let name = new.fill_in(&digits_to, &[("code", &digits)]).await.onward();
    pages.push(new.get(&name).await);
    pages.push(new.fill_in(&name, &[("name", " ")]).await);

    let to = place.robin_signs_up().await;
    let known = place.owner.get(&to).await;
    let mut too_long = sent_by(&known, JOIN);
    too_long.push(("given_name".to_owned(), "x".repeat(300)));
    pages.push(send(&mut place.owner, JOIN, &too_long).await);
    place
        .run(
            "INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), id, 'vega@example.com', now() FROM people p WHERE EXISTS
                    (SELECT FROM person_emails e WHERE e.person_id = p.id AND address = 'robin@example.com')",
        )
        .await;
    pages.push(known);
    pages.push(place.owner.get(&to).await);
    let id = "SELECT id FROM person_emails WHERE address = 'robin@example.com'";
    let with = format!("{to}&with={}", place.value(id).await);
    let known = place.owner.get(&with).await;
    pages.push(press(&mut place.owner, &known, |_| false).await);
    place
        .run(
            "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '1 hour'",
        )
        .await;
    pages.push(place.owner.get(&to).await);
    let mut headings = Vec::new();
    for page in &pages {
        let heading = page.body.split("<h1").nth(1).unwrap();
        let heading = heading.split_once('>').unwrap().1;
        headings.push(heading.split("</h1>").next().unwrap());
        assert!(page.body.contains(LINE), "{} {headings:?}", page.status);
    }
    let all = [
        "Sign up to Notes",
        "Sign up to Notes",
        "Look at your email",
        "Look at your email",
        "What are you called?",
        "What are you called?",
        "Sign up to Notes as Robin Vega?",
        "Sign up to Notes as Robin Vega?",
        "Which address is it?",
        "This stops working",
        "Sign up to Notes as Robin Vega?",
    ];
    assert_eq!(headings, all);
    assert!(pages[10].body.contains("Sign in again first"));
}

/// An invitation that is open to their address says what they are there.
#[tokio::test]
async fn somebody_signed_in_is_what_their_invitation_says() {
    let mut place = Place::with_robin().await;
    let theirs = format!("UPDATE person_emails SET address = '{OPS}'");
    place.run(&theirs).await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let says = "You are invited to Customers of Notes, as its owner.";
    assert!(page.body.contains(says), "{}", page.body);
    let on = press(&mut place.owner, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut place.owner, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "ops@example.com true owner");
}

/// They take a place in the line where all wait who sign up there, as somebody new does.
#[tokio::test]
async fn whoever_is_known_counts_for_their_network_too() {
    let mut place = Place::with_robin().await;
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    let mut other = place.server.browser();
    let name = place.to_the_name(&mut other, KIM, 0).await;
    other.fill_in(&name, &[("name", "Kim")]).await.onward();
    place
        .run("UPDATE tries SET held_until = now() + interval '10 minutes' WHERE kind = 'sign_up'")
        .await;
    let held = press(&mut place.owner, &page, |_| true).await;
    assert_eq!(held.status, 429, "{}", held.body);
    assert_eq!(place.value(THERE).await, "kim@example.com true");
}

#[tokio::test]
async fn an_apps_own_button_leads_straight_to_signing_up() {
    let place = Place::with_robin().await;
    let mut there = place.server.browser();
    let to = place.asks_to_sign_up(&mut there, "create").await.onward();
    assert!(to.starts_with("/sign-up?request="), "{to}");
    let digits_at = there.fill_in(&to, &[("address", KIM)]).await.onward();
    let digits = place.digits(KIM, 0).await;
    let name = there
        .fill_in(&digits_at, &[("code", &digits)])
        .await
        .onward();
    // They are not led there again on the way back.
    let on = there.fill_in(&name, &[("name", "Kim")]).await.onward();
    assert!(Place::is_opened(&mut there, &on).await, "{on}");
    // Nor is anybody let in without a word who is there already: the app wanted them to sign up.
    let again = place.asks_to_sign_up(&mut there, "create").await.onward();
    let page = there.get(&again).await;
    assert!(page.body.contains("You have Notes already"));
    let on = again.replace("/sign-up?", "/oauth/continue?");
    assert!(page.body.contains(&on), "{}", page.body);
    assert!(Place::is_opened(&mut there, &on).await, "{on}");

    // Somebody who is signed in and has it not is asked as who they are.
    let mut robin = place.owner.clone();
    let to = place.asks_to_sign_up(&mut robin, "create").await.onward();
    let page = robin.get(&to).await;
    assert!(page.body.contains("as Robin Vega?"), "{}", page.body);

    // An app can send its request as a form too.
    let asked = place.asked("create").await;
    let mut new = place.server.browser();
    let to = new.submit("/oauth/authorize", asked).await.onward();
    assert!(to.starts_with("/sign-up?request="), "{to}");
    assert_eq!(new.get(&to).await.status, 200);

    // Beside another value it is refused, and the app is told.
    for beside in ["create+login", "none+create"] {
        let page = place.asks_to_sign_up(&mut there, beside).await;
        let to = page.header("location");
        assert!(to.contains("error=invalid_request"), "{to}");
    }
    // An app that takes nobody has no such page.
    place.takes_people(false).await;
    let to = place.asks_to_sign_up(&mut there, "create").await.onward();
    let page = there.get(&to).await;
    assert_eq!(page.status, 404);
    assert!(page.body.contains(NOT_OPEN), "{}", page.body);
}

/// Refusal: an app that wants somebody to sign up into an organization that takes nobody in hears of nobody, and
/// they read so before they type anything: the same page whether there is such an organization or not, and
/// whoever they are.
#[tokio::test]
async fn an_app_that_names_an_organization_has_people_sign_up_into_that_one_or_none() {
    let mut place = Place::with_robin().await;
    let id = |title: &str| format!("SELECT id FROM organizations WHERE title = '{title}'");
    let customers = place.value(&id("Customers of Notes")).await;
    let ours = place.value(&id("Northwind Dental")).await;
    let theirs = place.value(&id("Lakeside Bakery")).await;
    let nowhere = Uuid::new_v4().to_string();
    // Robin has the app already, by the bakery.
    place
        .run(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), organization_id, md5('notes')::uuid, id FROM memberships
                WHERE organization_id = md5('bakery')::uuid",
        )
        .await;
    let people = place.value(PEOPLE).await;
    let mut pages = Vec::new();
    for named in [&ours, &theirs, &nowhere] {
        for mut browser in [place.server.browser(), place.owner.clone()] {
            let to = place
                .asks_to_sign_up(&mut browser, &format!("create&organization={named}"))
                .await
                .onward();
            let page = browser.get(&to).await;
            assert_eq!(page.status, 404, "{}", page.body);
            let words = page.body.split("<h1").nth(1).unwrap();
            assert!(
                words.contains("Nobody gets in there by signing up"),
                "{words}"
            );
            pages.push(
                words
                    .replace(named.as_str(), "")
                    .split("If you ask")
                    .next()
                    .unwrap()
                    .to_owned(),
            );
            // Past the page.
            let sign_in = browser.get(&to.replace("/sign-up?", "/sign-in?")).await;
            let form = sign_in.form_token();
            let late = [("address", "sam@example.com")];
            let late = browser.send_in(&to, &form, &late).await;
            let says = "Nobody gets in there by signing up";
            assert!(late.body.contains(says), "{} {}", late.status, late.body);
        }
    }
    pages.dedup();
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert!(
        place
            .mail
            .letters()
            .iter()
            .all(|one| one.to != "sam@example.com")
    );
    assert_eq!(place.value(PEOPLE).await, people);

    let create = format!("create&organization={customers}");
    let mut new = place.server.browser();
    let to = place.asks_to_sign_up(&mut new, &create).await.onward();
    let digits_at = new.fill_in(&to, &[("address", KIM)]).await.onward();
    let digits = place.digits(KIM, 0).await;
    let name = new.fill_in(&digits_at, &[("code", &digits)]).await.onward();
    let on = new.fill_in(&name, &[("name", "Kim")]).await.onward();
    assert!(Place::is_opened(&mut new, &on).await, "{on}");
    // That it is open to them elsewhere is no way into the one that the app named.
    let mut robin = place.owner.clone();
    let to = place.asks_to_sign_up(&mut robin, &create).await.onward();
    let page = robin.get(&to).await;
    assert!(page.body.contains("as Robin Vega?"), "{}", page.body);
    let on = press(&mut robin, &page, |_| true).await.onward();
    assert!(Place::is_opened(&mut robin, &on).await, "{on}");
    let to = place.asks_to_sign_up(&mut robin, &create).await.onward();
    let page = robin.get(&to).await;
    assert!(
        page.body.contains("You have Notes already"),
        "{}",
        page.body
    );
    // Asking goes to the one that the app named, and so no other is said.
    place
        .run("SET session_replication_role = replica; DELETE FROM access")
        .await;
    let page = robin.get(&to.replace("/sign-up?", "/no-access?")).await;
    let belongs = "You belong to Customers of Notes, and Notes is not open to you there.";
    assert!(page.body.contains(belongs), "{}", page.body);
    assert!(page.body.contains("Ask for access"), "{}", page.body);
    assert!(!page.body.contains(WHOM), "{}", page.body);
    place.owner = robin;
}

#[tokio::test]
async fn somebody_new_makes_a_passkey_at_the_last_step() {
    let place = Place::open().await;
    let mut there = place.server.browser();
    let name = place.to_the_name(&mut there, KIM, 0).await;
    let page = there.get(&name).await;
    // Without the script the button says so, and what they typed stays.
    let typed = [("name", "Kim"), ("passkey", "yes")];
    let lost = there.press_without_script(&page, &typed).await;
    assert!(lost.body.contains(SCRIPT_LOST), "{}", lost.body);
    assert!(lost.body.contains(LINE), "{}", lost.body);
    assert!(lost.body.contains("value=\"Kim\""), "{}", lost.body);
    assert_eq!(place.value(THERE).await, "");

    let request = name.split_once("request=").unwrap().1;
    let fields = json!({ "request": request, "name": "Kim", "given_name": "Kim" });
    let form = page.form_token();
    let path = name.split('?').next().unwrap();
    let nameless = json!({ "form": form, "data": { "request": request, "name": " " } });
    let nameless = there.post(&format!("{path}/start"), &nameless).await;
    assert_eq!(nameless.status, 422, "{}", nameless.body);

    let mut passkey = Passkey::new();
    let (form, asked) = there.start(&name, fields.clone()).await;
    let made = passkey.make(&asked["options"]);
    // The answer is good for the digits that it was asked with, and for no others.
    let to = format!("/sign-up?request={request}");
    let sam = "sam@example.com";
    let second = there.fill_in(&to, &[("address", sam)]).await.onward();
    let digits = place.digits(sam, 0).await;
    let second = there.fill_in(&second, &[("code", &digits)]).await.onward();
    let wrong = there.finish(&second, &form, &asked, made.clone()).await;
    assert_eq!(wrong.code(), "passkey_step_over", "{}", wrong.body);
    let once = there.finish(&name, &form, &asked, made).await;
    assert_eq!(once.code(), "passkey_step_over", "{}", once.body);
    assert_eq!(place.value(THERE).await, "");

    let done = there.make(&name, fields, &mut passkey).await;
    let on = done.onward();
    assert!(Place::is_opened(&mut there, &on).await, "{on}");
    assert_eq!(place.value(THERE).await, "kim@example.com true");
    assert_eq!(
        place
            .value("SELECT count(*) FROM people WHERE name = 'Kim'")
            .await,
        "1"
    );
    // From then on it signs them in.
    let mut later = place.server.browser();
    let sign_in = place.opens_notes(&mut later).await;
    let on = later.sign_in(&sign_in, &mut passkey).await.onward();
    assert!(Place::is_opened(&mut later, &on).await, "{on}");
}

/// The organization of those who sign up takes a passkey alone, and Robin has only a password.
#[tokio::test]
async fn whoever_needs_a_passkey_there_makes_one_on_the_way() {
    let place = Place::with_robin().await;
    place
        .run("SET session_replication_role = replica; DELETE FROM passkeys")
        .await;
    let mut kim = place.server.browser();
    let name = place.to_the_name(&mut kim, KIM, 0).await;
    let called = json!({ "name": "Kim" });
    kim.make(&name, called, &mut Passkey::new()).await.onward();
    let rules = |methods: &str, whose: &str| {
        format!(
            "UPDATE organizations SET rules = '{{\"methods\":[{methods}],\"second_step\":false}}'
                WHERE title = '{whose}'"
        )
    };
    let both = rules("\"passkey\",\"email_code\"", "Lakeside Bakery");
    place.run(&both).await;
    place.run(&rules("\"passkey\"", "Customers of Notes")).await;
    let mut robin = place.server.browser();
    let sign_in = place.opens_notes(&mut robin).await;
    let code = sign_in.replace("/sign-in?", "/sign-in/code?");
    let digits_at = robin.fill_in(&code, &[("address", ROBIN)]).await.onward();
    let digits = place.digits(ROBIN, 0).await;
    let on = robin.fill_in(&digits_at, &[("code", &digits)]).await;
    let refused = robin.get(&on.onward()).await.onward();
    let to = refused.replace("/no-access?", "/sign-up?");
    let page = robin.get(&to).await;
    let says = "lets people in with a passkey, and you have none yet";
    assert!(page.body.contains(says), "{}", page.body);
    let fields = sent_by(&page, "/sign-up/as-i-am");
    let lost = robin
        .press_without_script(&page, &[("given_name", "Robin")])
        .await;
    assert!(lost.body.contains(SCRIPT_LOST), "{}", lost.body);
    assert!(lost.body.contains(LINE), "{}", lost.body);
    // The button of a page that needs none does not do without it.
    let without = send(&mut robin, JOIN, &fields).await;
    assert_eq!(without.status, 200, "{}", without.body);
    assert_eq!(place.value(THERE).await, "kim@example.com true");

    let data: serde_json::Map<_, _> = fields
        .iter()
        .map(|(name, value)| (name.clone(), json!(value)))
        .collect();
    let form = page.form_token();
    let sent = json!({ "form": form, "data": data });
    let begin = async |robin: &mut Browser| {
        let asked = robin.post("/sign-up/as-i-am/start", &sent).await;
        assert_eq!(asked.status, 200, "{}", asked.body);
        let asked = asked.json();
        let made = Passkey::new().make(&asked["options"]);
        (asked, made)
    };
    // Whoever has the browser by then is somebody else.
    let (asked, made) = begin(&mut robin).await;
    let mut other = robin.clone();
    other.cookies.insert(
        crate::SESSION.to_owned(),
        kim.cookies[crate::SESSION].clone(),
    );
    let done = other.finish("/sign-up/as-i-am", &form, &asked, made).await;
    assert_eq!(done.code(), "signed_in_as_someone_else", "{}", done.body);
    assert_eq!(place.value(THERE).await, "kim@example.com true");
    let (asked, made) = begin(&mut robin).await;
    let done = robin.finish("/sign-up/as-i-am", &form, &asked, made).await;
    assert_eq!(done.status, 200, "{}", done.body);
    let there = "kim@example.com true; robin@example.com true";
    assert_eq!(place.value(THERE).await, there);
    assert_eq!(place.value("SELECT count(*) FROM passkeys").await, "2");
}

#[tokio::test]
async fn the_letter_to_somebody_known_elsewhere_does_not_say_that_there_is_nothing_to_sign_up_for()
{
    let mut place = Place::with_robin().await;
    let mut browser = place.server.browser();
    place.asks(&mut browser, ROBIN).await;
    let letter = place.letter(ROBIN, 0).await.replace("=\r\n", "");
    assert!(letter.contains("no code in this letter"), "{letter}");
    assert!(!letter.contains("nothing to sign up for"), "{letter}");
    let to = place.robin_signs_up().await;
    let page = place.owner.get(&to).await;
    press(&mut place.owner, &page, |_| true).await;
    assert_eq!(place.value(THERE).await, "robin@example.com true");
}
