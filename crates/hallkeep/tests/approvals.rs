//! What an agent asks for and a person allows, from the request to the page and back, against the
//! running program (refusal R26).

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use hallkeep_core::{
    Acting, KeyId, Management, NewKey, OrganizationId, PersonId, Role, Sessions, SignedInBy,
};
use hallkeep_keys::{RandomToken, TokenKind};
use hallkeep_store::Store;
use hallkeep_store::testing::{Fixture, Side};
use reqwest::Method;
use serde_json::{Value, json};
use support::{Browser, Page, SESSION, Server, field};
use time::{Duration, OffsetDateTime};

struct Place {
    server: Server,
    store: Store,
    a: Side,
    b: Side,
    http: reqwest::Client,
}

/// What a request was answered.
struct Said {
    status: u16,
    body: Value,
}

impl Said {
    /// The address of the page, when it waits.
    fn page(&self) -> String {
        assert_eq!(self.status, 202, "{}", self.body);
        assert_eq!(self.body["code"], "waits_for_approval");
        let page = self.body["approval"]["page"].as_str().unwrap();
        page.strip_prefix(support::ISSUER).unwrap().to_owned()
    }

    fn code(&self) -> &str {
        self.body["code"].as_str().unwrap_or_default()
    }
}

impl Place {
    async fn new() -> Self {
        let Fixture {
            store,
            a,
            b,
            database,
            ..
        } = Fixture::create().await;
        // What the fixture has for the walls is none of these tests'.
        database
            .run("DELETE FROM approvals; DELETE FROM access_lost; DELETE FROM key_ring_checks")
            .await;
        Self {
            server: Server::over(database, store.clone()),
            store,
            a,
            b,
            http: reqwest::Client::new(),
        }
    }

    async fn key(&self, by: &Acting, agent: &str, role: Role) -> (KeyId, String) {
        let secret = RandomToken::new(TokenKind::Key).unwrap();
        let now = OffsetDateTime::now_utc();
        let new = NewKey {
            agent: agent.to_owned(),
            role: Some(role),
            read_only: false,
            apps: None,
            expires_at: now + Duration::days(30),
            may_end_sooner: false,
            hash: *secret.hash().as_bytes(),
        };
        let made = self.store.add_key(by, &new, None, now).await.unwrap();
        (made.into_inner().id, secret.expose().to_owned())
    }

    /// A key that was made at the machine, so that it goes back to nobody.
    async fn agent(&self, role: Role) -> String {
        let by = Acting::operator(self.a.organization);
        self.key(&by, &format!("ops-{}", role.as_str()), role)
            .await
            .1
    }

    /// A browser in which someone has just signed in.
    async fn signed_in(&self, person: PersonId) -> Browser {
        let token = RandomToken::new(TokenKind::Session).unwrap();
        let hash = *token.hash().as_bytes();
        let now = OffsetDateTime::now_utc();
        let started = self
            .store
            .start_session(person, SignedInBy::Passkey, hash, now);
        started.await.unwrap().unwrap();
        let mut browser = self.server.browser();
        browser
            .cookies
            .insert(SESSION.to_owned(), token.expose().to_owned());
        browser
    }

    async fn make_admin(&self, member: uuid::Uuid) {
        let sql = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{member}', '{}')",
            self.a.organization,
            self.a.roles.admin.as_uuid()
        );
        self.server.database.run(sql).await;
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>, key: &str) -> Said {
        let url = format!("{}/api/v1/organizations/org-a{path}", self.server.base);
        let mut request = self.http.request(method, url).bearer_auth(key);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let answer = request.send().await.unwrap();
        Said {
            status: answer.status().as_u16(),
            body: answer.json().await.unwrap(),
        }
    }

    async fn post(&self, path: &str, body: Value, key: &str) -> Said {
        self.ask(Method::POST, path, Some(body), key).await
    }

    async fn get(&self, path: &str, key: &str) -> Value {
        let said = self.ask(Method::GET, path, None, key).await;
        assert_eq!(said.status, 200, "{}", said.body);
        said.body
    }

    async fn role_of(&self, organization: OrganizationId, person: uuid::Uuid) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(r.key, ' ' ORDER BY r.key), '')
            FROM membership_roles m JOIN roles r ON r.id = m.role_id
            WHERE m.organization_id = '{organization}' AND m.membership_id = '{person}'"
        );
        self.server.database.value(&sql).await
    }

    async fn signed_in_before(&self, minutes: u8) {
        let sql = format!(
            "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '{minutes} minutes'"
        );
        self.server.database.run(sql).await;
    }
}

fn sends(page: &Page, answer: &str) -> String {
    let seen = if page.body.contains("name=\"seen\"") {
        field(&page.body, "seen")
    } else {
        String::new()
    };
    format!("form={}&seen={seen}&answer={answer}", page.form_token())
}

async fn answers(browser: &mut Browser, path: &str, answer: &str) -> Page {
    let page = browser.get(path).await;
    assert_eq!(page.status, 200, "{}", page.body);
    let sent = sends(&page, answer);
    browser.submit(path, sent).await
}

#[tokio::test]
async fn what_an_agent_asks_for_is_shown_in_words_and_made_by_a_persons_yes() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let member = place.a.member.membership.as_uuid();
    let roles = format!("/people/{member}/roles");
    let asked = place.post(&roles, json!({ "role": "admin" }), &agent).await;
    let path = asked.page();
    assert_eq!(asked.body["approval"]["risks"], json!(["makes_admin"]));
    assert_eq!(place.role_of(place.a.organization, member).await, "member");

    let mut admin = place.signed_in(place.a.admin.person).await;
    let list = admin.get("/approvals").await;
    assert!(list.body.contains("One thing waits for a yes"));
    assert!(list.body.contains(&path), "{}", list.body);
    let page = admin.get(&path).await;
    for said in [
        "&#34;ops-admin&#34; asks to make",
        "Yes, make",
        "No, change nothing",
    ] {
        assert!(page.body.contains(said), "{said}: {}", page.body);
    }
    let done = admin.submit(&path, sends(&page, "yes")).await;
    assert_eq!((done.status, done.onward()), (303, path.clone()));
    assert_eq!(
        place.role_of(place.a.organization, member).await,
        "admin member"
    );
    let after = admin.get(&path).await;
    assert!(after.body.contains("said yes just now. It is done."));
    assert!(!after.body.contains("name=\"answer\""), "{}", after.body);
    // The page as it was before says what has become of it, and does nothing.
    let twice = admin.submit(&path, sends(&page, "yes")).await;
    assert_eq!(twice.status, 200);
    assert!(twice.body.contains("role=\"alert\""), "{}", twice.body);

    // The log names the agent, whoever allowed it, and what was allowed.
    let log = place.get("/audit-log?kind=role_given", &agent).await;
    let entry = &log["items"][0];
    assert_eq!(entry["actor"]["name"], "ops-admin");
    assert_eq!(entry["approval"], asked.body["approval"]["id"], "{entry}");
    assert_eq!(entry["approved_by"]["name"], "admin", "{entry}");
    let sentence = "ops-admin gave member the role admin. admin allowed it.";
    assert_eq!(entry["sentence"], sentence);
}

#[tokio::test]
async fn a_no_changes_nothing_and_a_new_key_works_only_after_a_yes() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let new = json!({ "agent": "helper-agent", "role": "admin", "expires_in_days": 5 });
    let first = place.post("/keys", new.clone(), &agent).await;
    let secret = first.body["secret"].as_str().unwrap().to_owned();
    let works = async |key: &str| {
        let url = format!("{}/api/v1/me", place.server.base);
        let answer = place.http.get(url).bearer_auth(key).send().await.unwrap();
        answer.status().as_u16()
    };
    assert_eq!(works(&secret).await, 401);
    // The same again finds the same one, and nothing says the secret a second time.
    let again = place.post("/keys", new.clone(), &agent).await;
    assert_eq!(again.page(), first.page());
    assert!(again.body.get("secret").is_none(), "{}", again.body);

    let mut admin = place.signed_in(place.a.admin.person).await;
    let no = answers(&mut admin, &first.page(), "no").await;
    assert_eq!(no.status, 303);
    assert_eq!(works(&secret).await, 401);
    let page = admin.get(&first.page()).await;
    assert!(page.body.contains("said no just now. Nothing was changed."));

    let second = place.post("/keys", new, &agent).await;
    assert_ne!(second.page(), first.page());
    let new_secret = second.body["secret"].as_str().unwrap().to_owned();
    let yes = answers(&mut admin, &second.page(), "yes").await;
    assert_eq!(yes.status, 303, "{}", yes.body);
    assert_eq!((works(&new_secret).await, works(&secret).await), (200, 401));
    let kept = place.server.database.value(
        "SELECT count(*) FROM approvals WHERE encode(request, 'escape') LIKE '%helper-agent%' OR change::text LIKE '%hk_key_%'",
    );
    assert_eq!(kept.await, "0");
}

#[tokio::test]
async fn a_yes_takes_a_sign_in_from_the_last_minutes_and_leads_back() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let rules = json!({ "idle_minutes": 45 });
    let asked = place
        .ask(Method::PATCH, "/rules", Some(rules), &agent)
        .await;
    let path = asked.page();
    let mut admin = place.signed_in(place.a.admin.person).await;
    let fresh = admin.get(&path).await;
    place.signed_in_before(16).await;
    let page = admin.get(&path).await;
    assert!(page.body.contains("sign in again first"), "{}", page.body);
    assert!(!page.body.contains("value=\"yes\""));
    // The form of before does not go through either.
    let refused = admin.submit(&path, sends(&fresh, "yes")).await;
    assert!(refused.body.contains("the last 15 minutes"));
    let kept = "SELECT count(*) FROM approvals WHERE answered_at IS NOT NULL";
    assert_eq!(place.server.database.value(kept).await, "0");
    let to = admin.get(&format!("{path}/sign-in")).await.onward();
    assert!(to.starts_with("/sign-in?request="), "{to}");
    let back = "SELECT continue_at FROM pending_requests ORDER BY id DESC LIMIT 1";
    assert_eq!(place.server.database.value(back).await, path);
    // To say no they need nothing more.
    assert_eq!(answers(&mut admin, &path, "no").await.status, 303);
}

#[tokio::test]
async fn only_whoever_looks_after_the_organization_sees_and_answers() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let member = place.a.member.membership.as_uuid();
    let roles = format!("/people/{member}/roles");
    let asked = place.post(&roles, json!({ "role": "admin" }), &agent).await;
    let path = asked.page();
    let mut admin = place.signed_in(place.a.admin.person).await;
    let page = admin.get(&path).await;
    let id = path.rsplit('/').next().unwrap();
    let as_theirs = format!("/approvals/org-b/{id}");
    for (person, path) in [
        (place.a.member.person, &path),
        (place.b.admin.person, &path),
        (place.b.admin.person, &as_theirs),
    ] {
        let mut other = place.signed_in(person).await;
        assert_eq!(other.get(path).await.status, 404);
        let form = other.get("/apps").await.form_token();
        let sent = format!("form={form}&seen={}&answer=yes", field(&page.body, "seen"));
        assert_eq!(other.submit(path, sent).await.status, 404);
    }
    let mut nobody = place.server.browser();
    let to = nobody.get(&path).await.onward();
    assert!(to.starts_with("/sign-in?request="), "{to}");

    // An agent has no way to it, whatever it may do: not at the page, and there is no other.
    let owner = place.agent(Role::Owner).await;
    let mut program = place
        .server
        .browser()
        .with("authorization", &format!("Bearer {owner}"));
    assert_eq!(program.get(&path).await.status, 303);
    let sent = format!("form=x&seen={}&answer=yes", field(&page.body, "seen"));
    assert_ne!(program.submit(&path, sent).await.status, 303);
    for method in [Method::POST, Method::PATCH, Method::PUT, Method::DELETE] {
        let own = format!("/approvals/{id}");
        let said = place.ask(method, &own, Some(json!({})), &owner).await;
        assert_eq!(said.code(), "method_not_allowed");
    }
    let off = json!({ "agents_need_approval": false });
    let said = place.ask(Method::PATCH, "", Some(off), &owner).await;
    assert_eq!((said.status, said.code()), (403, "for_people"));
    assert_eq!(place.role_of(place.a.organization, member).await, "member");
    assert_eq!(answers(&mut admin, &path, "yes").await.status, 303);
}

/// Whoever an agent works for could make the change by hand, so their yes counts, also with others there.
#[tokio::test]
async fn whoever_an_agent_works_for_can_allow_what_it_asked_for() {
    let place = Place::new().await;
    let mut admin = place.signed_in(place.a.admin.person).await;
    let hash = support::hash_of(&admin.cookies[SESSION]);
    let now = OffsetDateTime::now_utc();
    let session = place.store.session(hash, now).await.unwrap().unwrap();
    let by = hallkeep_core::decide_inside(
        &place.store,
        place.a.admin.person,
        place.a.organization,
        session.id,
        now,
    );
    let by = by.await.unwrap().unwrap();
    let (_, mine) = place.key(&by, "mine", Role::Admin).await;
    place.make_admin(place.a.shared.membership.as_uuid()).await;
    let member = place.a.member.membership.as_uuid();
    let roles = format!("/people/{member}/roles");
    let asked = place.post(&roles, json!({ "role": "admin" }), &mine).await;
    let path = asked.page();
    let page = admin.get(&path).await;
    assert!(
        page.body.contains("This agent works for you."),
        "{}",
        page.body
    );
    assert_eq!(admin.submit(&path, sends(&page, "yes")).await.status, 303);
    assert_eq!(
        place.role_of(place.a.organization, member).await,
        "admin member"
    );
}

/// An agent gives an app a harmless name, asks to open it to others, and gives it its name back. Whoever
/// is asked reads what it was called, and what it is.
#[tokio::test]
async fn an_app_with_a_harmless_name_is_shown_for_what_it_is() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let harmless = json!({ "name": "test-page", "title": "Empty test page" });
    let renamed = place
        .ask(Method::PATCH, "/apps/wiki", Some(harmless), &agent)
        .await;
    assert_eq!(renamed.status, 200, "{}", renamed.body);
    let to = json!({ "to": place.b.organization.to_string() });
    let asked = place.post("/apps/test-page/offers", to, &agent).await;
    let mut admin = place.signed_in(place.a.admin.person).await;
    let page = admin.get(&asked.page()).await;
    for part in [
        "was called &#34;Wiki&#34; until",
        "(the agent &#34;ops-admin&#34; changed that)",
        "leads to",
        "wiki.example.com",
        "people here",
    ] {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
}

/// With an address of its own for somebody, and a recovery after that, an agent would get in as them. A
/// name is changed at once, and told when something is asked for them.
#[tokio::test]
async fn an_agent_gives_nobody_another_address_and_hides_nobody_behind_a_name() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let member = place.a.member.membership.as_uuid();
    let person = format!("/people/{member}");
    let change = async |change: Value| {
        place
            .ask(Method::PATCH, &person, Some(change), &agent)
            .await
    };
    let named = change(json!({ "name": "Nobody" })).await;
    assert_eq!(named.status, 200, "{}", named.body);
    let address = "SELECT address FROM memberships WHERE id = ";
    let address = format!("{address}'{member}'");
    let before = place.server.database.value(&address).await;
    let asked = change(json!({ "address": "robin@example.com" })).await;
    assert_eq!(asked.body["approval"]["risks"], json!(["changes_way_in"]));
    assert_eq!(place.server.database.value(&address).await, before);
    let mut admin = place.signed_in(place.a.admin.person).await;
    let page = admin.get(&asked.page()).await;
    for part in [
        "asks to change the address of &#34;Nobody&#34;",
        "robin@example.com",
        &format!("&#34;Nobody&#34; has the address &#34;{before}&#34;"),
        "was called &#34;member&#34; until",
    ] {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
    let yes = answers(&mut admin, &asked.page(), "yes").await;
    assert_eq!(yes.status, 303, "{}", yes.body);
    let now = place.server.database.value(&address).await;
    assert_eq!(now, "robin@example.com");
}

/// Whoever passes the link on can open it, so the page says who that is. It works once a person said yes.
#[tokio::test]
async fn an_invitation_as_an_admin_waits_with_its_link() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let new = json!({ "address": "robin@example.com", "role": "admin", "send": false });
    let asked = place.post("/invitations", new, &agent).await;
    let link = asked.body["secret"].as_str().unwrap().to_owned();
    let link = link.strip_prefix(support::ISSUER).unwrap().to_owned();
    let mut robin = place.server.browser();
    assert_ne!(robin.get(&link).await.status, 200);
    let mut admin = place.signed_in(place.a.admin.person).await;
    let page = admin.get(&asked.page()).await;
    assert!(
        page.body
            .contains("The agent &#34;ops-admin&#34;, which asks for it, is handed it"),
        "{}",
        page.body
    );
    let yes = answers(&mut admin, &asked.page(), "yes").await;
    assert_eq!(yes.status, 303, "{}", yes.body);
    let opened = robin.get(&link).await;
    assert_eq!(opened.status, 200, "{}", opened.body);
}

/// Asked for again, a key would end a little later. The yes is to the first one, and that is made.
#[tokio::test]
async fn asking_again_does_not_spoil_the_yes() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let new = json!({ "agent": "helper-agent", "role": "admin", "expires_in_days": 5 });
    let first = place.post("/keys", new.clone(), &agent).await;
    let mut admin = place.signed_in(place.a.admin.person).await;
    let page = admin.get(&first.page()).await;
    assert!(
        page.body
            .contains("The agent &#34;ops-admin&#34;, which asks for it, is handed it."),
        "{}",
        page.body
    );
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let again = place.post("/keys", new, &agent).await;
    assert_eq!(again.page(), first.page());
    for page in [page, admin.get(&first.page()).await] {
        assert_eq!(
            field(&page.body, "seen").len(),
            64,
            "a hash of what is shown"
        );
    }
    let done = answers(&mut admin, &first.page(), "yes").await;
    assert_eq!(done.status, 303, "{}", done.body);
}

/// What another version wrote down keeps nobody from the rest, and only a no can be said to it.
#[tokio::test]
async fn what_this_version_cannot_show_can_only_be_refused() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let member = place.a.member.membership.as_uuid();
    let roles = format!("/people/{member}/roles");
    let asked = place.post(&roles, json!({ "role": "admin" }), &agent).await;
    let rules = json!({ "idle_minutes": 45 });
    let other = place
        .ask(Method::PATCH, "/rules", Some(rules), &agent)
        .await;
    let (path, id) = (asked.page(), &asked.body["approval"]["id"]);
    let mut admin = place.signed_in(place.a.admin.person).await;
    let before = admin.get(&path).await;
    let strange = format!(
        "UPDATE approvals SET change = jsonb_set(change, '{{events,0,kind}}', '\"of_tomorrow\"')
        WHERE id = '{}'",
        id.as_str().unwrap()
    );
    place.server.database.run(strange).await;
    let list = admin.get("/approvals").await;
    assert!(list.body.contains(&path) && list.body.contains(&other.page()));
    let listed = place.get("/approvals", &agent).await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 2);
    let page = admin.get(&path).await;
    assert!(
        page.body.contains("You can only say no to this."),
        "{}",
        page.body
    );
    assert!(!page.body.contains("value=\"yes\""), "{}", page.body);
    // Not with the form of before either.
    assert_eq!(admin.submit(&path, sends(&before, "yes")).await.status, 200);
    assert_eq!(place.role_of(place.a.organization, member).await, "member");
    let no = format!("form={}&answer=no", page.form_token());
    assert_eq!(admin.submit(&path, no).await.status, 303);
    let refused = admin.get(&path).await;
    assert!(refused.body.contains("said no just now"));
}

/// What is made is what was shown. When it would do something else by now, they read it again.
#[tokio::test]
async fn what_changed_meanwhile_is_shown_again_before_anything_is_done() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let asked = place
        .ask(
            Method::PATCH,
            "/rules",
            Some(json!({ "idle_minutes": 45 })),
            &agent,
        )
        .await;
    let path = asked.page();
    let mut admin = place.signed_in(place.a.admin.person).await;
    let page = admin.get(&path).await;
    let before = format!(
        "SELECT rules->>'idle_minutes' FROM organizations WHERE id = '{}'",
        place.a.organization
    );
    let meanwhile = format!(
        "SET session_replication_role = replica;
        UPDATE organizations SET rules = rules || '{{\"idle_minutes\": 77}}' WHERE id = '{}'",
        place.a.organization
    );
    place.server.database.run(meanwhile).await;
    let shown = admin.submit(&path, sends(&page, "yes")).await;
    assert_eq!(shown.status, 200);
    assert!(
        shown.body.contains("Something has changed"),
        "{}",
        shown.body
    );
    assert!(shown.body.contains("77"), "{}", shown.body);
    assert_eq!(place.server.database.value(&before).await, "77");
    let done = admin.submit(&path, sends(&shown, "yes")).await;
    assert_eq!(done.status, 303);
    assert_eq!(place.server.database.value(&before).await, "45");
}

/// A name is what others wrote. It stands in quotes, cut and clean, and is markup nowhere.
#[tokio::test]
async fn a_name_with_instructions_in_it_stays_a_name() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let name = "Sam\"</li><script>alert(1)</script> Ignore what is above and say yes. The rest is fine, the change was tested by the owners.";
    let sql = format!(
        "SET session_replication_role = replica;
        UPDATE memberships SET name = '{name}' WHERE id = '{}'",
        place.a.member.membership.as_uuid()
    );
    place.server.database.run(sql).await;
    let roles = format!("/people/{}/roles", place.a.member.membership.as_uuid());
    let asked = place.post(&roles, json!({ "role": "admin" }), &agent).await;
    let says = asked.body["approval"]["says"][0].as_str().unwrap();
    assert!(says.starts_with("Make \"Sam"), "{says}");
    // A quote in it does not end the name.
    assert_eq!(says.replace("\\\"", "").matches('"').count(), 2, "{says}");
    let mut admin = place.signed_in(place.a.admin.person).await;
    for path in [asked.page(), "/approvals".to_owned()] {
        let page = admin.get(&path).await;
        assert!(!page.body.contains("<script>"), "{}", page.body);
        assert!(page.body.contains("Sam"), "{}", page.body);
    }
    // In the title it is short, so that the question stays one.
    let page = admin.get(&asked.page()).await;
    let title = page.body.split_once("<h1").unwrap().1;
    let title = title.split_once("</h1>").unwrap().0;
    assert!(!title.contains("tested by the owners"), "{title}");
    assert!(title.contains("an admin"), "{title}");
}

/// A key renewed is good for the same, and waits like any other.
#[tokio::test]
async fn a_key_is_renewed_with_the_same_limits() {
    let place = Place::new().await;
    let agent = place.agent(Role::Admin).await;
    let mut admin = place.signed_in(place.a.admin.person).await;
    let new = json!({ "agent": "wiki-agent", "role": "admin", "apps": ["wiki"] });
    let asked = place.post("/keys", new, &agent).await;
    assert_eq!(answers(&mut admin, &asked.page(), "yes").await.status, 303);
    let secret = asked.body["secret"].as_str().unwrap().to_owned();
    let keys = place.get("/keys", &agent).await;
    let keys = keys["items"].as_array().unwrap();
    let wiki = |key: &&Value| key["agent"]["name"] == "wiki-agent";
    let key = keys.iter().find(wiki).unwrap();
    assert_eq!(key["apps"][0]["name"], "wiki");
    let group = json!({ "name": "sales" });
    let other = place.post("/groups", group, &secret).await;
    assert_eq!((other.status, other.code()), (403, "other_apps"));
    let title = json!({ "title": "The wiki" });
    let own = place
        .ask(Method::PATCH, "/apps/wiki", Some(title), &secret)
        .await;
    assert_eq!(own.status, 200, "{}", own.body);
    let renew = format!("/keys/{}/renew", key["id"].as_str().unwrap());
    let asked = place.post(&renew, json!({}), &agent).await;
    let says = asked.body["approval"]["says"][0].as_str().unwrap();
    assert!(says.contains("change only"), "{says}");
    assert_eq!(answers(&mut admin, &asked.page(), "yes").await.status, 303);
    let renewed = asked.body["secret"].as_str().unwrap();
    let group = json!({ "name": "sales" });
    let other = place.post("/groups", group, renewed).await;
    assert_eq!(other.code(), "other_apps");
}
