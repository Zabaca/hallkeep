//! The API as its callers meet it, over the fixture of two organizations. Every route is called as
//! each kind of caller, so a new one is tested before anyone thinks of it.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hallkeep_api::{Api as Mounted, Code, Route, description, table};
use hallkeep_core::{
    ASKS, Acting, Asking, Customers, DomainName, DrawsPreview, Event, ForCustomer, GroupId, KeyId,
    Mail, Management, MayTry, NewCustomer, NewKey, NewLink, NotAnswered, OrganizationId,
    Organizations, OwnMailServer, Permission, PersonId, Postbox, Preview, ReadsRecords, Ref, Role,
    SamlLogins, SamlSetup, Sessions, SignedInBy, Undelivered, decide_for_customer,
};
use hallkeep_keys::{KeyRing, RandomToken, TokenHash, TokenKind};
use hallkeep_saml_sign_in::{ReadsMetadata, Setup};
use hallkeep_scim::Sends;
use hallkeep_store::Store;
use hallkeep_store::testing::{Fixture, Side, keys_after_ending};
use reqwest::{Method, RequestBuilder};
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use at_customer::AT_A_CUSTOMER;
use parts::PARTS;

mod at_customer;
mod parts;
mod saml_set_up;

const ISSUER: &str = "https://login.example.com";
const LINES: &str = "application/x-ndjson";

/// An installation with a mail server. An organization's own takes every letter but those to nobody.
struct Post;

impl Postbox for Post {
    fn has_server(&self) -> bool {
        true
    }

    fn send_through<'a>(
        &'a self,
        _: OrganizationId,
        _: OwnMailServer,
        mail: &'a Mail,
    ) -> Pin<Box<dyn Future<Output = Result<(), Undelivered>> + Send + 'a>> {
        let refused = Undelivered {
            code: "mail_recipient_refused",
            detail: "The mail server does not take letters for this recipient (550).".to_owned(),
            fix: "Check the address.".to_owned(),
        };
        let sent = if mail.to.starts_with("nobody@") {
            Err(refused)
        } else {
            Ok(())
        };
        Box::pin(async { sent })
    }
}

/// DNS in which no domain has a record, and in which anybody can have an address at one domain.
struct Dns;

impl ReadsRecords for Dns {
    fn texts<'a>(
        &'a self,
        _: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<String>, NotAnswered>> + Send + 'a>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn is_for_anybody(&self, domain: &DomainName) -> bool {
        domain.as_str() == "mail.example"
    }
}

/// The metadata of one app. At any other address there is none.
struct Metadata;

impl ReadsMetadata for Metadata {
    fn metadata_at<'a>(
        &'a self,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>> {
        let read = if address == "https://notes.example.com/metadata" {
            Ok(saml_set_up::METADATA.to_owned())
        } else {
            Err("It answered with 404.".to_owned())
        };
        Box::pin(async { read })
    }
}

/// Apps that speak SCIM and have nobody in them, but for those whose host says something else. It counts what it is asked.
struct Apps(Arc<AtomicUsize>);

impl Sends for Apps {
    async fn send(
        &self,
        request: hallkeep_scim::Request,
    ) -> Result<hallkeep_scim::Answer, hallkeep_scim::NotSent> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let nobody = r#"{ "schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"], "totalResults": 0, "Resources": [] }"#;
        let (status, body) = match request.address.host_str().unwrap_or_default() {
            "silent.example.com" => return Err(hallkeep_scim::NotSent::NoAnswer),
            "stuck.example.com" => std::future::pending().await,
            "slow.example.com" => {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                (200, nobody)
            }
            "busy.example.com" => (429, ""),
            "elsewhere.example.com" => (302, ""),
            "page.example.com" => (200, "<html>Welcome</html>"),
            _ if request.authorization().ends_with("-refused") => (401, ""),
            _ if request.authorization().ends_with("-reads") => (403, ""),
            _ => (200, nobody),
        };
        Ok(hallkeep_scim::Answer {
            status,
            retry_after: None,
            body: body.into(),
        })
    }
}

struct Api {
    fixture: Fixture,
    base: String,
    http: reqwest::Client,
    /// How often an app was asked.
    asked: Arc<AtomicUsize>,
}

/// How a request says who sends it.
#[derive(Clone)]
enum As {
    Nobody,
    Key(String),
    /// A browser with this session, on a page at this address.
    Console(String, Option<&'static str>),
}

struct Said {
    status: u16,
    headers: reqwest::header::HeaderMap,
    text: String,
}

impl Said {
    /// Of an answer in lines, a list of them.
    fn json(&self) -> Value {
        if self.header("content-type") == LINES {
            let lines = self.text.lines().map(serde_json::from_str::<Value>);
            return lines.map(Result::unwrap).collect();
        }
        serde_json::from_str(&self.text).unwrap_or_else(|_| panic!("{}", self.text))
    }

    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .map_or("", |value| value.to_str().unwrap())
    }

    /// The code of a problem, after a look at whether it is whole.
    fn problem(&self) -> String {
        assert_eq!(self.header("content-type"), "application/problem+json");
        let said = self.json();
        assert_eq!(said["status"], self.status, "{said}");
        for part in ["title", "detail", "fix", "reference"] {
            assert!(
                said[part].as_str().is_some_and(|text| !text.is_empty()),
                "{part}: {said}"
            );
        }
        assert!(!self.text.contains('\u{2014}'), "{said}");
        assert!(
            !said["fix"].as_str().unwrap().contains("{organization}"),
            "{said}"
        );
        // What it says to do can be done as it stands.
        for name in ["{organization}", "{app}", "{person}", "{group}"] {
            assert!(!self.text.contains(name), "{said}");
        }
        said["code"].as_str().unwrap().to_owned()
    }

    fn good(self) -> Value {
        assert!(
            matches!(self.status, 200 | 201),
            "{} {}",
            self.status,
            self.text
        );
        self.json()
    }
}

/// The sign-in page draws the preview, as in the program.
struct Draws;

impl DrawsPreview for Draws {
    fn sign_in(&self, of: &Preview) -> Result<String, String> {
        hallkeep_signin::preview(of).map_err(|failed| failed.to_string())
    }
}

/// What a request is made of.
fn asked_of(path: &str, body: Value) -> Asked {
    Asked {
        path: path.to_owned(),
        body: Some(body),
        version: None,
    }
}

#[derive(Clone, Default)]
struct Asked {
    path: String,
    body: Option<Value>,
    /// Where it does nothing without one.
    version: Option<String>,
}

impl Api {
    /// The agents of these tests may do what their role lets them. What waits for a person is tested in
    /// `approvals`.
    async fn start() -> Self {
        let fixture = Fixture::create().await;
        fixture.agents_need_no_approval().await;
        let ring = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
        let ring = Arc::new(ring);
        let saml = Setup {
            ring: ring.clone(),
            reads: Metadata,
        };
        // Those of the fixture do not open.
        fixture
            .database
            .run("DELETE FROM saml_apps_staying; DELETE FROM saml_keys")
            .await;
        for side in [&fixture.a, &fixture.b] {
            let now = OffsetDateTime::now_utc();
            let key = saml.new_key(side.organization, now).unwrap();
            let by = Acting::operator(side.organization);
            fixture.store.begin_saml(&by, &key, now).await.unwrap();
        }
        let store = fixture.store.clone();
        let asked = Arc::default();
        let apps = hallkeep_scim::Setup {
            sends: Apps(Arc::clone(&asked)),
        };
        let api = Mounted::new(
            store,
            ring,
            Arc::new(Post),
            Arc::new(saml),
            Arc::new(Draws),
            Arc::new(apps),
            Arc::new(Dns),
        );
        let router = api.routes();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async { axum::serve(listener, router).await.unwrap() });
        Self {
            fixture,
            asked,
            base,
            http: reqwest::Client::new(),
        }
    }

    async fn key(&self, of: OrganizationId, role: Role) -> (KeyId, As) {
        let secret = RandomToken::new(TokenKind::Key).unwrap();
        let new = NewKey {
            agent: format!("test-{}", role.as_str()),
            role: Some(role),
            read_only: false,
            apps: None,
            expires_at: OffsetDateTime::now_utc() + Duration::days(200),
            may_end_sooner: false,
            hash: *secret.hash().as_bytes(),
        };
        let by = Acting::operator(of);
        let made = self
            .fixture
            .store
            .add_key(&by, &new, None, OffsetDateTime::now_utc());
        let key = made.await.unwrap().into_inner();
        (key.id, As::Key(secret.expose().to_owned()))
    }

    async fn admin(&self, of: &Side) -> As {
        self.key(of.organization, Role::Admin).await.1
    }

    /// It was tried, the rules want no second step, and the admin is an owner. Says its version.
    async fn can_be_turned_on(&self, login: &str) -> i64 {
        let a = &self.fixture.a;
        let ready = format!(
            "UPDATE outside_logins SET disabled_at = now(), client_id = 'hallkeep' WHERE NOT by_saml;
            INSERT INTO outside_secrets (organization_id, login_id, sealed)
                SELECT organization_id, id, 'sealed' FROM outside_logins WHERE NOT by_saml
                ON CONFLICT DO NOTHING;
            UPDATE outside_logins SET tried_at = now() WHERE NOT by_saml;
            UPDATE organizations SET rules = '{{\"methods\": [\"passkey\"], \"second_step\": false}}';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                VALUES ('{}', '{}', '{}') ON CONFLICT DO NOTHING",
            a.organization, a.admin.membership, a.roles.owner
        );
        self.fixture.database.run(ready).await;
        let version = format!("SELECT version::text FROM outside_logins WHERE id = '{login}'");
        self.fixture.database.value(version).await.parse().unwrap()
    }

    async fn console(&self, person: PersonId) -> As {
        let token = RandomToken::new(TokenKind::Session).unwrap();
        let now = OffsetDateTime::now_utc();
        let hash = *token.hash().as_bytes();
        let started = self
            .fixture
            .store
            .start_session(person, SignedInBy::Passkey, hash, now);
        started.await.unwrap().unwrap();
        As::Console(token.expose().to_owned(), Some(ISSUER))
    }

    fn request(&self, method: &Method, path: &str, by: &As) -> RequestBuilder {
        let request = self
            .http
            .request(method.clone(), format!("{}{path}", self.base));
        match by {
            As::Nobody => request,
            As::Key(key) => request.bearer_auth(key),
            As::Console(session, from) => {
                let request = request.header("cookie", format!("__Host-hk_session={session}"));
                match from {
                    Some(origin) => request.header("origin", *origin),
                    None => request,
                }
            }
        }
    }

    async fn send(&self, request: RequestBuilder) -> Said {
        let response = request.send().await.unwrap();
        let said = Said {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
            text: response.text().await.unwrap(),
        };
        assert_eq!(said.header("cache-control"), "no-store");
        assert_eq!(said.header("x-content-type-options"), "nosniff");
        said
    }

    async fn ask(&self, method: &Method, asked: &Asked, by: &As) -> Said {
        let mut request = self.request(method, &asked.path, by);
        if let Some(body) = &asked.body {
            request = request.json(body);
        }
        if let Some(version) = &asked.version {
            request = request.header("if-match", version);
        }
        self.send(request).await
    }

    async fn get(&self, path: &str, by: &As) -> Said {
        self.send(self.request(&Method::GET, path, by)).await
    }

    async fn post(&self, path: &str, body: Value, by: &As) -> Said {
        self.send(self.request(&Method::POST, path, by).json(&body))
            .await
    }

    /// The ids of everything of one side, by the names that addresses, parameters and bodies use.
    async fn ids(&self, side: &Side) -> BTreeMap<&'static str, String> {
        let by = Acting::operator(side.organization);
        let first = hallkeep_core::Page {
            after: None,
            limit: 1,
        };
        let any = hallkeep_core::GrantFilter::default();
        let grants = self.fixture.store.grants(&by, &any, first).await;
        let access = grants.unwrap().items.remove(0).id;
        let page = hallkeep_core::Page {
            after: None,
            limit: 1,
        };
        let key = self
            .fixture
            .store
            .keys(&by, page)
            .await
            .unwrap()
            .items
            .remove(0)
            .id;
        let mut ids = BTreeMap::from([
            ("organization", side.organization.to_string()),
            ("app", side.app.to_string()),
            ("group", side.group.to_string()),
            ("person", side.admin.membership.to_string()),
            ("access", access.to_string()),
            ("key", key.to_string()),
            // One of those whose app is read with what the organization's login is to it.
            ("template", "slack".to_owned()),
        ]);
        for sql in PARTS.iter().flat_map(|part| part.lacks) {
            let sql = sql.replace("{organization}", &ids["organization"]);
            self.fixture.database.run(sql).await;
        }
        for (name, sql) in PARTS.iter().flat_map(|part| part.ids) {
            let sql = sql.replace("{organization}", &ids["organization"]);
            ids.insert(name, self.fixture.database.value(&sql).await);
        }
        ids
    }

    /// Everything that can be read of an organization, by whoever may read it.
    async fn all_of(&self, side: &Side, by: &As) -> Vec<Value> {
        let ids = self.ids(side).await;
        let mut all = Vec::new();
        for route in of_an_organization() {
            if route.method == Method::GET && route.id != "whoami" {
                let asked = asked(&route, &ids, &ids["organization"]);
                let mut said = self.ask(&Method::GET, &asked, by).await.good();
                forget_last_used(&mut said);
                all.push(said);
            }
        }
        all
    }
}

/// Reading is a use of the key, which is written down again after five minutes: in a list, and where one key is read.
fn forget_last_used(said: &mut Value) {
    match said {
        Value::Object(fields) => {
            for (name, value) in fields {
                if name == "last_used_at" {
                    *value = Value::Null;
                } else {
                    forget_last_used(value);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(forget_last_used),
        _ => {}
    }
}

/// The routes but for those at a customer, which only the app's key may call. Those are tried in `at_customer`.
fn of_an_organization() -> Vec<Route<Store>> {
    let mut routes = table::<Store>();
    routes.retain(|route| route.for_customer().is_none());
    routes
}

/// A request to a route that is right in every way, with these ids wherever it names something.
fn asked(route: &Route<Store>, ids: &BTreeMap<&str, String>, organization: &str) -> Asked {
    let mut path = route.whole_path();
    let mut queries = PARTS.iter().flat_map(|part| part.queries);
    if let Some((_, query)) = queries.find(|(id, _)| *id == route.id) {
        path = format!("{path}?{query}");
    }
    path = path.replace("{organization}", organization);
    for (name, id) in ids {
        path = path.replace(&format!("{{{name}}}"), id);
    }
    assert!(!path.contains('{'), "{path}");
    let all = description::<Store>();
    let place = &all["paths"][route.whole_path()][route.method.as_str().to_lowercase()];
    let mut body = place["requestBody"]["content"]["application/json"]["example"].clone();
    if let Some(fields) = body.as_object_mut() {
        for (name, value) in fields.iter_mut() {
            if let Some(id) = ids.get(name.as_str()) {
                *value = json!(id);
            }
        }
        let people = fields.get_mut("people").and_then(Value::as_array_mut);
        for one in people.into_iter().flatten() {
            if let Some(person) = one.get_mut("person") {
                *person = json!(ids["person"]);
            }
            // Or the list is of the ids of those who are ended.
            if one.is_string() && route.id != "write_to_not_come" {
                *one = json!(ids["person"]);
            }
        }
        // Taken by the fixture itself.
        if route.id == "add_group" {
            fields["name"] = json!("sales");
        }
        for (id, field, text) in PARTS.iter().flat_map(|part| part.instead) {
            if route.id == *id {
                fields[*field] = json!(text);
            }
        }
    }
    Asked {
        path,
        body: Some(body).filter(Value::is_object),
        version: route.needs_version.then(|| etag(1)),
    }
}

/// What each route needs, written a second time: whoever changes one has to mean it. The routes of
/// the tickets of stage 2 are in `parts`.
const NEEDS: &str = "
GET    /api/v1/me                                                         -
GET    /api/v1/organizations/{organization}/people                        read
GET    /api/v1/organizations/{organization}/people/{person}               read
GET    /api/v1/organizations/{organization}/groups                        read
POST   /api/v1/organizations/{organization}/groups                        manage_groups
GET    /api/v1/organizations/{organization}/groups/{group}                read
PATCH  /api/v1/organizations/{organization}/groups/{group}                manage_groups
DELETE /api/v1/organizations/{organization}/groups/{group}                manage_groups
GET    /api/v1/organizations/{organization}/groups/{group}/members        read
POST   /api/v1/organizations/{organization}/groups/{group}/members        manage_groups
DELETE /api/v1/organizations/{organization}/groups/{group}/members/{person} manage_groups
GET    /api/v1/organizations/{organization}/apps                          read
POST   /api/v1/organizations/{organization}/apps                          manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}                    read
PATCH  /api/v1/organizations/{organization}/apps/{app}                    manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}                    manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/secret             manage_apps
GET    /api/v1/organizations/{organization}/templates                      read
GET    /api/v1/organizations/{organization}/templates/{template}           read
GET    /api/v1/organizations/{organization}/access                        read
POST   /api/v1/organizations/{organization}/access                        manage_access
DELETE /api/v1/organizations/{organization}/access/{access}               manage_access
GET    /api/v1/organizations/{organization}/keys                          read
POST   /api/v1/organizations/{organization}/keys                          manage_agents
POST   /api/v1/organizations/{organization}/keys/{key}/renew              manage_agents
DELETE /api/v1/organizations/{organization}/keys/{key}                    manage_agents
GET    /api/v1/organizations/{organization}/audit-log                     read_audit_log
GET    /api/v1/organizations/{organization}/audit-log/{entry}             read_audit_log
GET    /api/v1/organizations/{organization}/audit-log/export              read_audit_log
";

/// What the console's log and settings show (ticket 24).
#[tokio::test]
async fn settings_say_which_file_sets_them_and_whom_a_change_touches() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let (_, admin) = api.key(a.organization, Role::Admin).await;
    let home = "/api/v1/organizations/org-a";
    let get = async |path: &str| api.get(&format!("{home}{path}"), &admin).await;
    for path in ["", "/rules"] {
        assert_eq!(get(path).await.good()["set_by_file"], Value::Null);
    }
    let managed = format!(
        "INSERT INTO managed (organization_id, kind, object_id, file)
        VALUES ('{0}', 'rules', '{0}', 'sign-in.toml')",
        a.organization
    );
    api.fixture.database.run(managed).await;
    assert_eq!(get("").await.good()["set_by_file"], Value::Null);
    assert_eq!(get("/rules").await.good()["set_by_file"], "sign-in.toml");

    let was = get("/rules").await.good();
    // Everybody here has just joined, and of those nothing more is said.
    let nothing = json!({ "ready": 0, "second_step": 0, "another_way": 0, "no_way": 0 });
    let change = json!({ "methods": ["password"], "second_step": true });
    let touches = format!("{home}/rules/touches");
    let lately = api.post(&touches, change.clone(), &admin).await.good();
    assert_eq!(
        (&lately["people"], &lately["joined_lately"]),
        (&json!(3), &json!(3))
    );
    assert_eq!((&lately["now"], &lately["then"]), (&nothing, &nothing));
    let long_ago = "UPDATE memberships SET created_at = now() - interval '30 days'";
    api.fixture.database.run(long_ago).await;
    let said = api.post(&touches, change, &admin).await.good();
    let (now, then) = (&said["now"], &said["then"]);
    assert_eq!((&said["people"], &now["ready"]), (&json!(3), &json!(3)));
    let sum = |by: &Value| {
        let by = by.as_object().unwrap().values();
        by.map(|count| count.as_u64().unwrap()).sum::<u64>()
    };
    assert_eq!((sum(now), sum(then)), (3, 3));
    // Whoever has a passkey can sign in with it, and nobody has shown a second step.
    assert_eq!(
        (&then["ready"], &then["second_step"]),
        (&json!(0), &json!(3))
    );
    let worse = json!({ "second_step": 3, "another_way": 0, "no_way": 0 });
    assert_eq!(
        (&said["worse"], &said["joined_lately"]),
        (&worse, &json!(0))
    );
    let told: Vec<_> = said.as_object().unwrap().keys().collect();
    assert_eq!(
        told,
        [
            "address_not_said",
            "joined_lately",
            "now",
            "people",
            "then",
            "worse"
        ]
    );
    let text = said.to_string();
    for theirs in ["example.com", &a.member.membership.to_string(), "Member"] {
        assert!(!text.contains(theirs), "{text}");
    }
    assert_eq!(get("/rules").await.good(), was);
    let nobody = api.post(&touches, json!({ "methods": [] }), &admin).await;
    assert_eq!(nobody.problem(), "rules_nobody_meets");

    // One entry, as it is in the list, and none of another organization's.
    let entry = get("/audit-log?limit=1").await.good()["items"][0].clone();
    let id = entry["id"].as_str().unwrap();
    assert_eq!(get(&format!("/audit-log/{id}")).await.good(), entry);
    let (_, other) = api.key(b.organization, Role::Admin).await;
    let theirs = format!("/api/v1/organizations/org-b/audit-log/{id}");
    assert_eq!(api.get(&theirs, &other).await.problem(), "entry_not_found");
}

#[test]
fn each_route_needs_the_permission_it_should() {
    let needs = table::<Store>().into_iter().map(|route| {
        let name = |needs| {
            serde_json::to_value(needs)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        };
        // An app's key at its customer needs each of these of its role in the app's organization.
        let at_customer = route.for_customer().map(|needs| {
            let needs = needs.iter().map(|what| name(what.needs()));
            format!("app_key:{}", needs.collect::<Vec<_>>().join("+"))
        });
        let needs = route.needs().map(name).or(at_customer);
        let needs = needs.unwrap_or_else(|| "-".to_owned());
        format!("{} {} {needs}", route.method, route.whole_path())
    });
    let written = PARTS.iter().flat_map(|part| part.needs.lines());
    let written = NEEDS.lines().chain(written).filter(|line| !line.is_empty());
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(
        needs.collect::<Vec<_>>(),
        written.map(words).collect::<Vec<_>>()
    );
}

/// Refusal R17, on every route, for a key and for the console's session. A session is not tied to an
/// organization, so what the address names is all that says which one is meant.
#[tokio::test]
async fn no_route_reaches_another_organization() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let admin_a = api.admin(a).await;
    api.get("/api/v1/me", &admin_a).await.good();
    let before = api.all_of(a, &admin_a).await;
    let (ids_a, ids_b) = (api.ids(a).await, api.ids(b).await);
    let mut held = 0;
    let routes = table::<Store>();
    let callers = [false, true].into_iter();
    for (console, route) in callers
        .flat_map(|console| routes.iter().map(move |route| (console, route)))
        .filter(|(_, route)| route.needs().is_some())
    {
        // One caller may not ask for so much at once.
        let admin_b = if console {
            api.console(b.admin.person).await
        } else {
            api.admin(b).await
        };
        let place = format!("{} {} {console}", route.method, route.whole_path());
        for named in [
            &ids_a["organization"],
            "org-a",
            "org-c",
            &GroupId::new().to_string(),
        ] {
            let said = api
                .ask(&route.method, &asked(route, &ids_a, named), &admin_b)
                .await;
            let code = said.problem();
            assert_ne!(
                said.status, 503,
                "Hallkeep gave up on its database, so nobody was let through and this says nothing about the wall. \
                It is the machine's load when it does not come again. {place} as {named}: {}",
                said.text
            );
            assert_eq!(
                code, "organization_not_found",
                "{place} as {named}: {}",
                said.text
            );
            assert_eq!(said.status, 404, "{place} as {named}: {}", said.text);
        }

        // In their own organization, with what belongs to the other one.
        let asked_b = asked(route, &ids_a, &ids_b["organization"]);
        let takes_ids = asked_b != asked(route, &ids_b, &ids_b["organization"]);
        let said = api.ask(&route.method, &asked_b, &admin_b).await;
        if takes_ids {
            held += 1;
            assert_eq!(said.status, 404, "{place}: {}", said.text);
            let code = said.problem();
            assert!(code.ends_with("_not_found"), "{place}: {}", said.text);
        } else if route.id == "end_organization" {
            assert_eq!(said.problem(), "ended_by_owner", "{place}");
        } else if route.id == "end_restore" && console {
            assert_eq!(said.problem(), "restore_done_by_owner", "{place}");
        } else if ["write_to_not_come", "end_restore"].contains(&route.id) && !console {
            assert_eq!(said.problem(), "for_people", "{place}");
        } else if said.status == 409 {
            // The key made the same before.
            assert!(console, "{place}: {}", said.text);
        } else {
            let said = said.good().to_string();
            // A role inside Hallkeep has a name, which is the same everywhere.
            for id in ids_a.values().filter(|id| id.len() == 36) {
                assert!(!said.contains(id), "{place}: {said}");
            }
        }
        for one in route
            .parameters
            .iter()
            .filter(|one| ids_a.contains_key(one.name))
        {
            // This one thing is the other's, and all else is their own.
            let mut mixed = ids_b.clone();
            mixed.insert(one.name, ids_a[one.name].clone());
            let mut path = asked(route, &mixed, &ids_b["organization"]).path;
            if !path.contains('?') {
                path = format!("{path}?{}={}", one.name, ids_a[one.name]);
            }
            let said = api.get(&path, &admin_b).await;
            assert_eq!(said.status, 404, "{path}: {}", said.text);
        }
    }
    let others: usize = PARTS.iter().map(|part| part.held).sum();
    assert_eq!(held, 2 * (18 + others));
    let admin_b = api.admin(b).await;
    let about = format!(
        "/api/v1/organizations/org-b/audit-log?about={}",
        ids_a["app"]
    );
    assert_eq!(api.get(&about, &admin_b).await.good()["items"], json!([]));
    assert_eq!(api.all_of(a, &admin_a).await, before);
}

/// Refusal R52: a key of the app that an organization was made for gets into it by no route but those that ask
/// `decide_for_customer`. To the others the organization is not there, as to anybody else.
#[tokio::test]
async fn an_apps_key_reaches_a_customer_by_no_other_route() {
    let api = Api::start().await;
    let (a, store) = (&api.fixture.a, &api.fixture.store);
    let now = OffsetDateTime::now_utc();
    let new = NewCustomer {
        id: OrganizationId::new(),
        app: a.app,
        title: "Lakeside Bakery".to_owned(),
        owner: "owner@example.com".to_owned(),
        owner_mark: None,
        link: NewLink {
            hash: [7; 32],
            letter: None,
            handed: false,
        },
        their_id: None,
        had_by: None,
    };
    let owner = Acting::operator(a.organization);
    store.make_customer(&owner, &new, None, now).await.unwrap();
    let ids = api.ids(a).await;
    let customer = new.id.to_string();
    let short_name = format!("SELECT name FROM organizations WHERE id = '{customer}'");
    let short_name = api.fixture.database.value(short_name).await;
    let there = ["organizations", "app_organizations", "invitations", "audit_log"].map(|table| {
        let whose = match table {
            "organizations" => "id",
            "app_organizations" => "served_organization_id",
            _ => "organization_id",
        };
        format!(
            "(SELECT string_agg(t::text, ' ' ORDER BY t::text) FROM {table} t WHERE {whose} = '{customer}')"
        )
    });
    let there = format!("SELECT concat_ws(' ', {})", there.join(", "));
    let before = api.fixture.database.value(&there).await;

    let routes = table::<Store>();
    let of_customers = |route: &&Route<Store>| AT_A_CUSTOMER.iter().any(|(id, _)| *id == route.id);
    assert_eq!(
        routes.iter().filter(of_customers).count(),
        AT_A_CUSTOMER.len()
    );
    let mut tried = 0;
    for route in routes.iter().filter(|route| route.needs().is_some()) {
        if of_customers(&route) {
            continue;
        }
        // One for each, or it would soon ask for more than a key may.
        let secret = RandomToken::new(TokenKind::Key).unwrap();
        let hash = *secret.hash().as_bytes();
        let key = NewKey {
            agent: "app".to_owned(),
            role: Some(Role::Admin),
            read_only: false,
            apps: Some(vec![Ref::Id(a.app)]),
            expires_at: now + Duration::HOUR,
            may_end_sooner: false,
            hash,
        };
        store.add_key(&owner, &key, None, now).await.unwrap();
        // It is good, and for this very customer.
        let door = decide_for_customer(store, hash, a.app, new.id, now).await;
        assert_eq!(door.unwrap().unwrap().customer(), new.id);
        let by = As::Key(secret.expose().to_owned());
        for named in [&customer, &short_name] {
            let said = api
                .ask(&route.method, &asked(route, &ids, named), &by)
                .await;
            assert_eq!(
                (said.status, said.problem().as_str()),
                (404, "organization_not_found"),
                "{} as {named}: {}",
                route.id,
                said.text
            );
        }
        tried += 1;
        // An agent has only so many keys at once.
        let end = "UPDATE keys SET ended_at = now() WHERE ended_at IS NULL AND only_named_apps";
        api.fixture.database.run(end).await;
    }
    assert!(tried > 50, "{tried}");
    assert_eq!(api.fixture.database.value(&there).await, before);
}

/// Someone who belongs to both acts in the one that the address names, with the role they have there.
#[tokio::test]
async fn someone_in_two_organizations_acts_in_the_one_they_name() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let make_admin = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id)
        VALUES ('{}', '{}', '{}')",
        b.organization,
        b.shared.membership,
        b.roles.admin.as_uuid()
    );
    api.fixture.database.run(make_admin).await;
    let both = api.console(api.fixture.shared).await;
    let group = json!({ "name": "sales" });
    let add = async |to: &str| {
        let path = format!("/api/v1/organizations/{to}/groups");
        api.post(&path, group.clone(), &both).await
    };
    assert_eq!(add("org-a").await.problem(), "not_permitted");
    assert_eq!(
        add(&a.organization.to_string()).await.problem(),
        "not_permitted"
    );
    assert_eq!(add("org-b").await.status, 201);
    let made = "SELECT string_agg(organization_id::text, ' ') FROM groups WHERE name = 'sales'";
    let made = api.fixture.database.value(made).await;
    assert_eq!(made, b.organization.to_string());
}

/// What does not exist and what is another's are answered alike.
#[tokio::test]
async fn nobody_can_tell_whether_something_of_another_organization_exists() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let theirs = api.ids(a).await;
    // A template is Hallkeep's, and nothing of an organization.
    let nowhere = theirs
        .iter()
        .map(|(name, id)| match *name {
            "template" => (*name, id.clone()),
            _ => (*name, GroupId::new().to_string()),
        })
        .collect();
    for route in table::<Store>()
        .iter()
        .filter(|route| route.needs().is_some())
    {
        // One for each, or it would soon ask for more than a key may.
        let admin_b = api.admin(b).await;
        for organization in ["org-a", "org-b"] {
            let answers = [&theirs, &nowhere].map(|ids| asked(route, ids, organization));
            if answers[0] == answers[1] {
                continue;
            }
            let mut said = Vec::new();
            for asked in answers {
                let answer = api.ask(&route.method, &asked, &admin_b).await;
                let mut answer = answer.json();
                answer["reference"] = Value::Null;
                let mut text = answer.to_string();
                for ids in [&theirs, &nowhere] {
                    for id in ids.values() {
                        text = text.replace(id, "id");
                    }
                }
                said.push(text);
            }
            assert_eq!(said[0], said[1], "{} in {organization}", route.id);
        }
    }
}

#[tokio::test]
async fn no_route_does_what_the_callers_role_does_not_allow() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    let admin = api.admin(a).await;
    let member = api.console(a.member.person).await;
    let (_, auditor) = api.key(a.organization, Role::Auditor).await;
    // The first time that each key is used is noted.
    for by in [&admin, &auditor] {
        api.get("/api/v1/me", by).await.good();
    }
    let before = api.all_of(a, &admin).await;
    for route in table::<Store>()
        .iter()
        .filter(|route| route.needs().is_some())
    {
        let place = format!("{} {}", route.method, route.whole_path());
        let asked = asked(route, &ids, "org-a");
        for by in [&As::Nobody, &member] {
            let said = api.ask(&route.method, &asked, by).await;
            let (status, code) = match by {
                As::Nobody => (401, "not_signed_in"),
                _ => (403, "not_permitted"),
            };
            assert_eq!(
                (said.status, said.problem().as_str()),
                (status, code),
                "{place}"
            );
        }
        let said = api.ask(&route.method, &asked, &auditor).await;
        // A plan is a question too, though it is sent with a file. What an app says of people is for whoever manages it, and
        // whoever may turn off a login may read what of people is counted by it.
        let is_read = route.method == Method::GET
            && route.needs() != Some(Permission::ManageApps)
            && route.id != "get_outside_login_let_in"
            && route.id != "list_outside_accounts";
        if is_read || route.id == "make_plan" {
            said.good();
        } else {
            assert_eq!(
                (said.status, said.problem().as_str()),
                (403, "not_permitted"),
                "{place}"
            );
        }
    }
    assert_eq!(api.all_of(a, &admin).await, before);
}

/// Refusal R23, for every change there is.
#[tokio::test]
async fn a_change_with_the_consoles_session_comes_from_our_own_page() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    let As::Console(session, _) = api.console(a.admin.person).await else {
        panic!("the console has a session");
    };
    let from = |origin| As::Console(session.clone(), origin);
    let ours = from(Some(ISSUER));
    let changes = || {
        table::<Store>()
            .into_iter()
            .filter(|route| route.method != Method::GET)
    };
    for route in changes() {
        let asked = asked(&route, &ids, "org-a");
        let elsewhere = [
            None,
            Some("null"),
            Some(""),
            Some("https://evil.example.com"),
            Some("http://login.example.com"),
            Some("https://login.example.com:8443"),
            Some("https://login.example.com.evil.example.com"),
        ];
        for origin in elsewhere {
            let said = api.ask(&route.method, &asked, &from(origin)).await;
            assert_eq!(said.status, 403);
            assert_eq!(
                said.problem(),
                "request_from_elsewhere",
                "{} {origin:?}",
                route.id
            );
        }
        let mut twice = api.request(&route.method, &asked.path, &ours);
        twice = twice.header("origin", "https://evil.example.com");
        assert_eq!(api.send(twice).await.problem(), "request_from_elsewhere");
        let same_site = api.request(&route.method, &asked.path, &ours);
        let same_site = same_site.header("sec-fetch-site", "same-site");
        assert_eq!(
            api.send(same_site).await.problem(),
            "request_from_elsewhere"
        );
    }
    // The same requests from our own page, in an order in which each still finds what it names. The
    // admin is not in the group.
    // Those at a customer are for the app's key and no session.
    let mut good: Vec<_> = changes()
        .filter(|route| route.for_customer().is_none())
        .collect();
    // Their own place goes last, and the session with it.
    good.sort_by_key(|route| {
        let their_own = route.id == "end_membership";
        let others = route.id == "end_memberships";
        (their_own, others, route.method == Method::DELETE)
    });
    let mut ended = BTreeSet::new();
    for route in good {
        let mut right = asked(&route, &ids, "org-a");
        // Somebody else, or the session would end before the last.
        if let ("end_memberships", Some(body)) = (route.id, &mut right.body) {
            body["people"] = json!([a.member.membership.to_string()]);
        }
        let said = api.ask(&route.method, &right, &ours).await;
        if said.status >= 400 {
            ended.insert(said.problem());
        }
    }
    // Removing the group first leaves nobody to take out of it, and the app takes its access along.
    // An admin takes out nobody's name: that is for an owner.
    let mut left = vec![
        "access_not_found",
        "group_not_found",
        "already_has_access",
        "name_removed_by_owner",
    ];
    left.extend(PARTS.iter().flat_map(|part| part.left));
    assert!(
        ended.iter().all(|code| left.contains(&code.as_str())),
        "{ended:?}"
    );
    // A key counts alone, and an old cookie beside it changes nothing.
    let mut both = api.request(&Method::GET, "/api/v1/me", &ours);
    both = both.bearer_auth("hk_key_wrong");
    assert_eq!(api.send(both).await.problem(), "key_malformed");
}

#[tokio::test]
async fn a_key_that_opens_nothing_is_told_why() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let (id, key) = api.key(a.organization, Role::Admin).await;
    let me = "/api/v1/me";
    assert_eq!(
        api.get(me, &key).await.good()["organizations"][0]["name"],
        "org-a"
    );
    let by = Acting::operator(a.organization);
    api.fixture
        .store
        .end_key(&by, id, OffsetDateTime::now_utc())
        .await
        .unwrap();
    let new = |kind| As::Key(RandomToken::new(kind).unwrap().expose().to_owned());
    let As::Key(ended) = key.clone() else {
        panic!()
    };
    for (key, code) in [
        (key, "key_ended"),
        (new(TokenKind::Key), "key_unknown"),
        (new(TokenKind::AppSecret), "key_malformed"),
        (As::Key(ended[..20].to_owned()), "key_malformed"),
        (As::Key(String::new()), "key_malformed"),
    ] {
        for path in [
            me,
            "/api/v1/organizations/org-a/apps",
            "/api/v1/organizations/none",
        ] {
            let said = api.get(path, &key).await;
            assert_eq!((said.status, said.problem().as_str()), (401, code));
            assert!(said.header("www-authenticate").starts_with("Bearer"));
            assert!(!said.text.contains(&ended[..20]));
        }
    }
    let secret = RandomToken::new(TokenKind::Key).unwrap();
    let new = NewKey {
        agent: "brief".to_owned(),
        role: Some(Role::Admin),
        read_only: false,
        apps: None,
        expires_at: OffsetDateTime::now_utc() + Duration::milliseconds(300),
        may_end_sooner: false,
        hash: *secret.hash().as_bytes(),
    };
    let now = OffsetDateTime::now_utc();
    api.fixture
        .store
        .add_key(&by, &new, None, now)
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    let brief = As::Key(secret.expose().to_owned());
    assert_eq!(api.get(me, &brief).await.problem(), "key_expired");
    let basic = api
        .http
        .get(format!("{}{me}", api.base))
        .basic_auth("a", Some("b"));
    assert_eq!(api.send(basic).await.problem(), "key_malformed");
}

/// Refusals R17 and R20: no field chooses an id, and nothing that is sent ends in a fault of ours.
#[tokio::test]
async fn what_is_sent_wrong_is_refused_in_words_and_changes_nothing() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    // Several keys, because one may not ask for so much at once.
    for route in of_an_organization() {
        let admin = api.admin(a).await;
        let good = asked(&route, &ids, "org-a");
        let place = route.id;
        let all = description::<Store>();
        let method = &route.method;
        // Every field and parameter of the description is known, and no other.
        let query = format!("{}?zzz=1&zzz=2&limit=1&limit=1", good.path);
        let said = api.get_or(method, &query, &admin).await;
        if route.needs().is_none() || *method == Method::GET {
            assert_eq!(said.status, 422, "{place}");
            let known: Vec<_> = route.parameters.iter().map(|one| one.name).collect();
            let fix = said.json()["faults"][0]["fix"].as_str().unwrap().to_owned();
            assert!(fix.contains(&known.join(", ")), "{place}: {fix}");
        }
        if *method == Method::GET {
            continue;
        }
        let chosen = json!({ "id": GroupId::new().to_string(), "organization": "org-b" });
        let said = api
            .ask(
                method,
                &Asked {
                    body: Some(chosen),
                    ..good.clone()
                },
                &admin,
            )
            .await;
        assert_eq!(said.status, 422, "{place}: {}", said.text);
        let faults = said.json()["faults"].clone();
        let unknown: Vec<_> = faults
            .as_array()
            .unwrap()
            .iter()
            .filter(|fault| fault["code"] == "field_unknown")
            .collect();
        assert_eq!(unknown.len(), 2, "{place}: {faults}");
        if route.takes.is_some() {
            let schema = &all["paths"][route.whole_path()][method.as_str().to_lowercase()]["requestBody"]
                ["content"]["application/json"]["schema"];
            let mut names = Vec::new();
            leaves(schema, &all, "", &mut names);
            let fix = unknown[0]["fix"].as_str().unwrap();
            let listed = fix
                .rsplit("here are: ")
                .next()
                .unwrap()
                .trim_end_matches('.');
            let listed: BTreeSet<_> = listed.split(", ").map(str::to_owned).collect();
            assert_eq!(listed, names.into_iter().collect(), "{place}");
        }

        let deep = format!("{}1{}", "[".repeat(5000), "]".repeat(5000));
        let nul = r#"{"name":"a\u0000","title":"\u0000","app":"\u0000","group":"\u0000","agent":"\u0000"}"#;
        let bodies: [&[u8]; 9] = [
            b"{",
            b"[]",
            b"null",
            b"\xff\xfe",
            br#"{"name":"\ud800"}"#,
            deep.as_bytes(),
            nul.as_bytes(),
            br#"{"name":1e999,"oidc":{"redirect_addresses":{}}}"#,
            br#"{"name":[[]],"agent":{},"expires_in_days":99999999999999999999,"role":[],"person":-1,"app":{},"group":[]}"#,
        ];
        for body in bodies {
            let request = api.request(method, &good.path, &admin);
            let request = request
                .header("content-type", "application/json")
                .body(body.to_vec());
            let said = api.send(request).await;
            assert!((400..500).contains(&said.status), "{place}: {}", said.text);
            said.problem();
        }
        let request = api.request(method, &good.path, &admin).body("name=a");
        assert_eq!(api.send(request).await.problem(), "content_type_wrong");
        let long = format!("{{\"name\":\"{}\"}}", "a".repeat(route.longest));
        let request = api.request(method, &good.path, &admin);
        let request = request
            .header("content-type", "application/json")
            .body(long);
        assert_eq!(api.send(request).await.problem(), "body_too_long");
        // Shorter, and it would take a hundred times its length once it is read (refusal R54).
        let made = format!("{{\"name\":[{}1]}}", "{\"\":0},".repeat(9_000));
        let request = api.request(method, &good.path, &admin);
        let request = request
            .header("content-type", "application/json")
            .body(made);
        let said = api.send(request).await;
        assert_eq!(said.problem(), "body_too_long");
        assert!(said.text.contains("too many objects"), "{}", said.text);
    }
    let admin = api.admin(a).await;
    for path in [
        "/api",
        "/api/",
        "/api/v1/none",
        "/api/v1/organizations",
        "/api/v1/organizations//apps",
        "/api/v1/organizations/org-a/apps/",
        "/api/v1/organizations/org-a/apps/%00",
        "/api/v1/organizations/org-a/apps/%ff",
        "/api/v1/organizations/%00/apps",
        "/api/v1/organizations/org-a/people/robin",
        "/api/v1/organizations/org-a/people/%27%20OR%201=1",
        "/api/v1/organizations/org-a/apps/..%2F..%2Fme",
    ] {
        let said = api.get(path, &admin).await;
        assert_eq!(said.status, 404, "{path}");
        assert!(said.problem().ends_with("_not_found"), "{path}");
    }
    let query = "/api/v1/organizations/org-a/";
    for wrong in [
        "apps?limit=0",
        "apps?limit=201",
        "apps?limit=-1",
        "apps?limit=99999999999",
        "apps?after=wiki",
        "apps?after=%00",
        "people?address=%00",
        "people?after=wiki",
        "people?after=0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
        // Without an id, and with what the database takes in no text.
        "people?after=WyJhIiwiYiIsImMiXQ",
        "people?after=WyJcdTAwMDAiLCJiIiwiMDE5M2UwYTItN2IxYy03YzNlLTlmNTItNmExZDJiM2M0ZDVlIl0",
        "invitations?after=%00",
        "people?search=%00",
        "people?search=%20",
        "groups?search=",
        "apps?search=a%00",
        "apps?saml_id=",
        "apps?saml_id=a%00",
        "audit-log?reference=7KQ2",
        "audit-log?reference=%27%20OR%201=1",
        "people?ended=yes",
        "audit-log?kind=app",
        "audit-log?from=today",
        "audit-log?actor=robin",
        "audit-log?from=2027-01-02T00:00:00Z&until=2027-01-01T00:00:00Z",
        "access?person=robin",
        "access?group=Staff",
        "access?given_to=agent",
        "access?given_to=group&person=0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
        "access?given_to=person&group=staff",
    ] {
        let said = api.get(&format!("{query}{wrong}"), &admin).await;
        assert_eq!(said.status, 422, "{wrong}: {}", said.text);
        assert_eq!(said.problem(), "request_wrong");
    }
    let put = api.request(
        &Method::PUT,
        "/api/v1/organizations/org-a/apps/wiki",
        &admin,
    );
    let said = api.send(put).await;
    assert_eq!(
        (said.status, said.problem().as_str()),
        (405, "method_not_allowed")
    );
    assert_eq!(said.header("allow"), "GET,HEAD,PATCH,DELETE");
}

/// Refusal R20: a time at the end of the calendar, thousands of things wrong at once, a field that is
/// there twice.
#[tokio::test]
async fn no_input_panics_or_is_answered_at_great_length() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let short = |said: &Said| {
        assert_eq!(said.status, 422, "{:.300}", said.text);
        assert!(said.text.len() < 64 * 1024, "{}", said.text.len());
        let said = said.json();
        assert!(said["faults"].as_array().unwrap().len() <= 20);
        said
    };
    for name in ["from", "until"] {
        let late = "9999-12-31T23:59:59-23:59";
        let path = format!("/api/v1/organizations/org-a/audit-log?{name}={late}");
        assert_eq!(short(&api.get(&path, &admin).await)["field"], name);
        for good in ["9999-12-31T23:59:59Z", "0000-01-01T00:00:00%2B23:59"] {
            let path = format!("/api/v1/organizations/org-a/audit-log?{name}={good}");
            api.get(&path, &admin).await.good();
        }
    }
    let ones = json!({ "name": "notes", "oidc": { "redirect_addresses": vec![1; 12_000] } });
    let said = short(&api.post(APPS, ones, &admin).await);
    assert_eq!(said["field"], "oidc.redirect_addresses");
    let unknown: serde_json::Map<_, _> = (0..6000).map(|at| (format!("x{at}"), json!(1))).collect();
    let get = api.request(&Method::GET, APPS, &admin).json(&unknown);
    let said = short(&api.send(get).await);
    assert!(said["detail"].as_str().unwrap().starts_with("6000 things"));
    // Of a list too, whose items are looked at one by one.
    let addresses = json!({ "name": "notes", "oidc": { "redirect_addresses": vec![1; 30] } });
    let said = short(&api.post(APPS, addresses, &admin).await);
    assert_eq!(said["faults"].as_array().unwrap().len(), 20);
    assert!(said["detail"].as_str().unwrap().starts_with("30 things"));
    // No question takes a body.
    for route in of_an_organization() {
        if route.method == Method::GET {
            let asked = asked(&route, &api.ids(&api.fixture.a).await, "org-a");
            let get = api.request(&route.method, &asked.path, &admin);
            let said = short(&api.send(get.json(&json!({ "x": 1 }))).await);
            assert_eq!(said["faults"][0]["code"], "field_unknown", "{}", route.id);
        }
    }
    let parameters = "x=1&".repeat(6000);
    let said = short(&api.get(&format!("{APPS}?{parameters}"), &admin).await);
    assert!(said["detail"].as_str().unwrap().starts_with("6000 things"));

    let twice = r#"{"name":"notes","name":"other","oidc":{"redirect_addresses":["https://a.example.com"]}}"#;
    let twice = api.request(&Method::POST, APPS, &admin).body(twice);
    let said = short(
        &api.send(twice.header("content-type", "application/json"))
            .await,
    );
    assert_eq!(
        (&said["field"], &said["faults"][0]["code"]),
        (&json!("name"), &json!("field_twice"))
    );
}

/// A header that says to be careful is never passed over in silence.
#[tokio::test]
async fn a_header_is_taken_or_refused_and_never_ignored() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    let mut taken = Vec::new();
    for route in of_an_organization() {
        let admin = api.admin(a).await;
        let asked = asked(&route, &ids, "org-a");
        // Neither value would let a route that takes the header do anything.
        for (name, value, takes) in [
            ("If-Match", "\"99\"", route.versioned),
            ("Idempotency-Key", "a b", route.creates),
        ] {
            let request = api.request(&route.method, &asked.path, &admin);
            let request = request.header(name, value);
            let said = api
                .send(match &asked.body {
                    Some(body) => request.json(body),
                    None => request,
                })
                .await;
            let problem = said.problem();
            if takes {
                taken.push(format!("{} {name}", route.id));
                assert!(["version_old", "request_wrong"].contains(&problem.as_str()));
                assert_ne!(said.json()["faults"][0]["code"], "header_not_taken");
            } else {
                assert_eq!(said.status, 422, "{}", route.id);
                let said = said.json();
                assert_eq!(said["field"], name);
                assert_eq!(said["faults"][0]["code"], "header_not_taken");
            }
        }
    }
    taken.sort();
    let mut expected = vec![
        "add_app Idempotency-Key",
        "add_group Idempotency-Key",
        "add_key Idempotency-Key",
        "change_app If-Match",
        "change_group If-Match",
        "grant_access Idempotency-Key",
        "new_app_secret If-Match",
        "remove_app If-Match",
    ];
    expected.extend(PARTS.iter().flat_map(|part| part.headers));
    expected.sort_unstable();
    assert_eq!(taken, expected);
}

/// Refusal R19: what an owner reads and sends to have everybody come through the outside login. What one of them has to
/// sign in with is told to nobody.
#[tokio::test]
async fn everybody_has_to_come_through_it_by_the_word_of_an_owner_who_is_there() {
    let api = Api::start().await;
    let (a, store) = (&api.fixture.a, &api.fixture.store);
    api.can_be_turned_on(&a.outside.id.to_string()).await;
    let on = "UPDATE outside_logins SET disabled_at = NULL WHERE NOT by_saml;
        UPDATE organizations SET rules = '{\"methods\": [\"outside_login\", \"passkey\"], \"second_step\": false}'";
    api.fixture.database.run(on).await;
    let path = "/api/v1/organizations/org-a/rules";
    let (me, other) = (
        a.admin.membership.to_string(),
        a.member.membership.to_string(),
    );
    let owner = api.console(a.admin.person).await;
    // A key that somebody made who had signed in by something else goes on, and the rule says so.
    let new = json!({ "agent": "watcher", "role": "admin" });
    let keys = "/api/v1/organizations/org-a/keys";
    let made = api.post(keys, new, &owner).await.good();
    let agent = As::Key(made["secret"].as_str().unwrap().to_owned());
    let sets = async |by: &As, owners: Value| {
        let body = json!({ "methods": ["outside_login"], "owners_with_passkey": owners });
        let asked = Asked {
            path: path.to_owned(),
            body: Some(body),
            version: None,
        };
        api.ask(&Method::PATCH, &asked, by).await
    };
    for (by, owners, status, code) in [
        (
            &api.admin(a).await,
            json!([me]),
            403,
            "only_outside_by_owner",
        ),
        (&owner, json!([]), 409, "only_outside_not_ready"),
        (&owner, json!([me, other]), 409, "only_outside_not_ready"),
        (&owner, json!(["Robin"]), 422, "request_wrong"),
        // They did not come by it.
        (&owner, json!([me]), 409, "only_outside_not_ready"),
    ] {
        let said = sets(by, owners).await;
        assert_eq!(
            (said.status, said.problem().as_str()),
            (status, code),
            "{}",
            said.text
        );
    }
    // Now they do, and show a passkey beside it.
    let login = api
        .fixture
        .database
        .outside_login_now(a.organization, a.outside.id)
        .await;
    let hash = || {
        *RandomToken::new(TokenKind::Session)
            .unwrap()
            .hash()
            .as_bytes()
    };
    let (now, person) = (OffsetDateTime::now_utc(), a.admin.person);
    let session = store.start_session(person, SignedInBy::OutsideLogin(login), hash(), now);
    let session = session.await.unwrap().unwrap();
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let passkey = hallkeep_core::Proven::SignIn(SignedInBy::Passkey);
    let session = store.step_up(person, session, passkey, *token.hash().as_bytes(), now);
    session.await.unwrap().unwrap();
    let owner = As::Console(token.expose().to_owned(), Some(ISSUER));
    let is = sets(&owner, json!([me])).await.good();
    assert_eq!(is["methods"], json!(["outside_login"]), "{is}");
    assert_eq!(is["owners_with_passkey"], json!([me]), "{is}");
    // The page of the member who has a passkey leads to the login from then on, and the owner's does not.
    let member = api.console(a.member.person).await;
    let refused = api.get("/api/v1/organizations/org-a", &member).await;
    assert!(refused.status >= 400, "{}", refused.text);
    let named = api.console(a.admin.person).await;
    api.get("/api/v1/organizations/org-a", &named).await.good();
    api.get("/api/v1/organizations/org-a", &agent).await.good();
}

/// Refusal R73: the lists of domains that anybody can have an address at can have grown since one was added.
#[tokio::test]
async fn a_domain_that_anybody_can_use_lets_nobody_join_though_it_was_added() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let proven = format!(
        "INSERT INTO domains (organization_id, domain, value, added_at, seen_at)
        VALUES ('{}', 'mail.example', 'v', now(), now())",
        a.organization
    );
    api.fixture.database.run(proven).await;
    let path = "/api/v1/organizations/org-a/domains/mail.example/joining";
    let owner = api.console(a.admin.person).await;
    let said = api.post(path, json!({}), &owner).await;
    assert_eq!(said.problem(), "domain_for_anybody", "{}", said.text);
    let joins = "SELECT joins::text FROM domains WHERE domain = 'mail.example'";
    assert_eq!(api.fixture.database.value(joins).await, "false");
}

/// Refusal R60: whoever turns an outside login on answers for what it is, so they say which one they read. A key
/// asks a person for nothing before it has said so either.
#[tokio::test]
async fn one_is_turned_on_only_at_the_version_that_was_read() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let login = a.outside.id.to_string();
    let version = api.can_be_turned_on(&login).await;
    let path = format!("/api/v1/organizations/org-a/outside-logins/{login}/turn-on");
    let owner = api.console(a.admin.person).await;
    let turn_on = async |by: &As, version: Option<&str>| {
        let asked = Asked {
            path: path.clone(),
            body: None,
            version: version.map(str::to_owned),
        };
        api.ask(&Method::POST, &asked, by).await
    };
    for by in [&owner, &api.admin(a).await] {
        for none in [None, Some("*")] {
            let said = turn_on(by, none).await;
            assert_eq!(said.status, 422, "{}", said.text);
            let said = said.json();
            assert_eq!(said["field"], "If-Match", "{said}");
            assert_eq!(said["faults"][0]["code"], "field_missing", "{said}");
        }
        let old = turn_on(by, Some(&etag(version - 1))).await;
        assert_eq!(
            (old.status, old.problem().as_str()),
            (412, "version_old"),
            "{}",
            old.text
        );
    }
    let on = turn_on(&owner, Some(&etag(version))).await.good();
    assert_eq!(on["enabled"], true, "{on}");
}

/// The console saves by the version, so that nobody undoes what another did meanwhile without
/// knowing.
#[test]
fn whatever_can_be_changed_has_a_version_and_a_change_can_be_tied_to_it() {
    let all = table::<Store>();
    let mut changes = 0;
    // It says which id it takes the place of, so that of two at once the second takes nothing of the first.
    let versioned = |route: &&Route<Store>| route.id != "change_customer";
    let changing = all.iter().filter(|route| route.method == Method::PATCH);
    for change in changing.filter(versioned) {
        changes += 1;
        assert!(change.versioned && change.tells_version, "{}", change.id);
        let mut same = all.iter().filter(|route| route.path == change.path);
        let shows = same.find(|route| route.method == Method::GET);
        assert!(shows.is_some_and(|it| it.tells_version), "{}", change.id);
    }
    assert!(changes > 0);
}

/// A key bounds whoever holds it: none that it makes works longer.
#[tokio::test]
async fn a_key_makes_no_key_that_outlives_it() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let keys = "/api/v1/organizations/org-a/keys";
    let admin = api.admin(a).await;
    let make = async |by: &As, name: &str, days: Option<u16>| {
        let mut body = json!({ "agent": name, "role": "admin" });
        if let Some(days) = days {
            body["expires_in_days"] = json!(days);
        }
        api.post(keys, body, by).await
    };
    let month = make(&admin, "monthly", Some(30)).await.good();
    assert_eq!(
        (&month["made_by"]["kind"], &month["made_by"]["name"]),
        (&json!("agent"), &json!("test-admin"))
    );
    let by = As::Key(month["secret"].as_str().unwrap().to_owned());
    let refused = make(&by, "next", Some(31)).await;
    assert_eq!(
        (refused.status, refused.problem().as_str()),
        (403, "outlives_own_key")
    );
    let said = refused.json();
    assert_eq!(said["field"], "expires_in_days");
    assert!(
        said["fix"].as_str().unwrap().contains("at most 29"),
        "{said}"
    );
    // What the fix says to do works.
    assert_eq!(make(&by, "next", Some(29)).await.status, 201);
    let same = make(&by, "next", None).await.good();
    assert_eq!(same["expires_at"], month["expires_at"]);

    let person = api.console(a.admin.person).await;
    let year = make(&person, "yearly", Some(365)).await.good();
    let maker = json!({ "kind": "person", "id": a.admin.membership, "name": "admin" });
    assert_eq!(year["made_by"], maker);
    let all = api.get(&format!("{keys}?limit=200"), &admin).await.good();
    let of = |name: &str| {
        let mut all = all["items"].as_array().unwrap().iter();
        all.find(|key| key["agent"]["name"] == name).unwrap()["made_by"].clone()
    };
    assert_eq!(of("yearly"), maker);
    let operator = json!({ "kind": "operator", "id": null, "name": null });
    assert_eq!(of("test-admin"), operator);
}

/// Of many requests at once for an agent that is not there yet, one makes the agent, and each gets
/// its key, up to as many as one agent can have.
#[tokio::test]
async fn keys_for_one_new_agent_can_be_asked_for_at_once() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let mut running = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let path = "/api/v1/organizations/org-a/keys";
        let request = api.request(&Method::POST, path, &admin);
        running.spawn(
            request
                .json(&json!({ "agent": "new", "role": "admin" }))
                .send(),
        );
    }
    let done = running.join_all().await.into_iter();
    let mut done: Vec<_> = done.map(|said| said.unwrap().status().as_u16()).collect();
    done.sort_unstable();
    assert_eq!(done, [[201; 10], [409; 10]].concat());
    let agents = "SELECT count(*) FROM agents WHERE name = 'new'";
    assert_eq!(api.fixture.database.value(agents).await, "1");
}

impl Api {
    async fn get_or(&self, method: &Method, path: &str, by: &As) -> Said {
        self.send(self.request(method, path, by)).await
    }
}

impl PartialEq for Asked {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.body == other.body
    }
}

/// The names of the fields of a schema, those of its parts by their whole names.
fn leaves(schema: &Value, all: &Value, at: &str, names: &mut Vec<String>) {
    let schema = found(schema, all);
    for (name, field) in schema["properties"].as_object().unwrap() {
        let whole = format!("{at}{name}");
        let field = found(field, all);
        if field["properties"].is_object() {
            leaves(&field, all, &format!("{whole}."), names);
        } else {
            names.push(whole);
        }
    }
}

/// The schema that this one points at, if it does, and without that it may be null.
fn found(schema: &Value, all: &Value) -> Value {
    if let Some(name) = schema["$ref"].as_str() {
        return found(&all.pointer(&name[1..]).unwrap().clone(), all);
    }
    if let Some(ways) = schema["oneOf"].as_array() {
        let way = ways.iter().find(|way| way["type"] != "null").unwrap();
        return found(way, all);
    }
    schema.clone()
}

/// The fields of all the schemas that this one is made of, and of those that they are made of.
fn whole(schema: &Value, all: &Value) -> Value {
    let schema = found(schema, all);
    let Some(parts) = schema["allOf"].as_array() else {
        return schema;
    };
    let mut whole = json!({ "type": "object", "properties": {}, "required": [] });
    for part in parts.iter().map(|part| self::whole(part, all)) {
        let fields = part["properties"].as_object().unwrap().clone();
        whole["properties"].as_object_mut().unwrap().extend(fields);
        if let Some(required) = part["required"].as_array() {
            let known = whole["required"].as_array_mut().unwrap();
            known.extend(required.clone());
        }
    }
    whole
}

/// Whether a value is what the schema says. Says where it is not.
fn fits(value: &Value, schema: &Value, all: &Value, at: &str) -> Result<(), String> {
    if let Some(name) = schema["$ref"].as_str() {
        let Some(schema) = all.pointer(&name[1..]) else {
            return Err(format!("{at} is {name}, which is not there"));
        };
        return fits(value, schema, all, at);
    }
    if let Some(ways) = schema["oneOf"].as_array() {
        let tried = ways.iter().map(|way| fits(value, way, all, at));
        let mut wrong = tried.filter_map(Result::err);
        return if ways.len() == wrong.by_ref().count() {
            Err(format!("{at} is none of what it can be: {value}"))
        } else {
            Ok(())
        };
    }
    if schema["allOf"].is_array() {
        return fits(value, &whole(schema, all), all, at);
    }
    let types = match &schema["type"] {
        Value::Array(types) => types.clone(),
        one => vec![one.clone()],
    };
    let is = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "integer",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    if !types.contains(&json!(is)) {
        return Err(format!("{at} is {is} and not {types:?}"));
    }
    if let (Some(one), Some(can)) = (value.as_str(), schema["enum"].as_array())
        && !can.contains(&json!(one))
    {
        return Err(format!("{at} is {one}"));
    }
    if let Some(items) = value.as_array() {
        for (index, item) in items.iter().enumerate() {
            fits(item, &schema["items"], all, &format!("{at}[{index}]"))?;
        }
    }
    let (Some(fields), Some(known)) = (value.as_object(), schema["properties"].as_object()) else {
        return Ok(());
    };
    for name in schema["required"].as_array().into_iter().flatten() {
        if !fields.contains_key(name.as_str().unwrap()) {
            return Err(format!("{at}.{name} is missing"));
        }
    }
    for (name, field) in fields {
        let required = schema["required"].as_array();
        let required = required.is_some_and(|all| all.contains(&json!(name)));
        if field.is_null() && !required {
            return Err(format!("{at}.{name} is always there, and that is not said"));
        }
        let Some(schema) = known.get(name) else {
            return Err(format!("{at}.{name} is not described"));
        };
        fits(field, schema, all, &format!("{at}.{name}"))?;
    }
    Ok(())
}

/// Every example in the description fits what it is an example of, every example of a body is taken,
/// and every answer is as described.
#[tokio::test]
async fn the_description_is_true() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    let admin = api.admin(a).await;
    let all = description::<Store>();
    let mut routes = of_an_organization();
    // First what reads and adds, then what takes away: the smaller things before what holds them.
    routes.sort_by_key(|route| {
        let first = ["remove_access", "remove_group_member", "remove_group"];
        let of_parts = PARTS.iter().flat_map(|part| part.last.iter().copied());
        let holds = ["remove_app", "end_memberships", "end_membership"];
        let mut last = first.into_iter().chain(of_parts).chain(holds);
        last.position(|id| id == route.id).map_or(0, |at| at + 1)
    });
    for route in &routes {
        let place = &all["paths"][route.whole_path()][route.method.as_str().to_lowercase()];
        // An answer in lines is described by what each of them is.
        let lines = route.in_lines;
        let kind = if lines { LINES } else { "application/json" };
        let content = |of: &Value, kind: &str| of["content"][kind].clone();
        let mut examples = vec![content(&place["responses"]["200"], kind)];
        if route.takes.is_some() {
            examples.push(content(&place["requestBody"], "application/json"));
        }
        for one in examples {
            assert!(one["example"].is_object(), "{}: {one}", route.id);
            assert_eq!(
                fits(&one["example"], &one["schema"], &all, route.id),
                Ok(())
            );
        }
        let mut right = asked(route, &ids, "org-a");
        // The admin has access already, and is in no group yet.
        if route.id == "grant_access" {
            right.body = Some(json!({ "app": "grafana-prod", "group": "staff" }));
        }
        // Without a letter, which is when somebody has to pass the link on.
        if let ("invite" | "invite_again", Some(body)) = (route.id, &mut right.body) {
            body["send"] = false.into();
        }
        // Accepting it used the one offer up.
        if route.id == "refuse_offer" {
            let again = format!(
                "INSERT INTO app_offers (id, organization_id, app_id, served_organization_id, app_title, organization_title)
                VALUES ('{}', '{org}', '{}', '{org}', 'Wiki', 'Organization')",
                ids["offer"],
                ids["app"],
                org = ids["organization"],
            );
            api.fixture.database.run(again).await;
        }
        // So did the yes with who asked.
        if route.id == "decline_access_request" {
            let again = format!(
                "INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, created_at, expires_at)
                SELECT '{}', organization_id, '{}', id, person_id, now(), now() + interval '30 days'
                FROM memberships WHERE organization_id = '{}' AND name = 'member'",
                ids["request"], ids["app"], ids["organization"],
            );
            api.fixture.database.run(again).await;
        }
        // Another than the one whom the route for one ends after it.
        if let ("end_memberships", Some(body)) = (route.id, &mut right.body) {
            body["people"] = json!([a.shared.membership.to_string()]);
        }
        // The example's day comes, and a date has to be still to come.
        if let ("set_leave_date" | "set_leave_dates", Some(body)) = (route.id, &mut right.body) {
            let at = OffsetDateTime::now_utc() + Duration::days(30);
            body["at"] = at.format(&Rfc3339).unwrap().into();
        }
        // The key that is asked for signs already, and the one that was made before this is the next.
        if route.id == "sign_with_saml_key" {
            let next = "SELECT id::text FROM saml_keys WHERE NOT signs";
            let next = api.fixture.database.value(next).await;
            right.path = right.path.replace(&ids["saml_key"], &next);
        }
        // Only a domain that is proven lets anybody join.
        if route.id == "let_join_by_domain" {
            let seen = "UPDATE domains SET seen_at = now()";
            api.fixture.database.run(seen).await;
        }
        if route.id == "turn_on_outside_login" {
            let version = api.can_be_turned_on(&ids["outside_login"]).await;
            right.version = Some(etag(version));
        }
        if ["turn_off_outside_login", "open_outside_login_to_customers"].contains(&route.id) {
            // The admin is one again, whom others may end.
            let on = format!(
                "UPDATE outside_logins SET disabled_at = NULL WHERE NOT by_saml;
                DELETE FROM membership_roles WHERE membership_id = '{}' AND role_id = '{}'",
                a.admin.membership, a.roles.owner
            );
            api.fixture.database.run(on).await;
        }
        // While it is open to customers, it stays.
        if route.id == "remove_outside_login" {
            let none = "DELETE FROM customer_logins";
            api.fixture.database.run(none).await;
        }
        // Somebody else's, of a person who belongs here still: your own is on your own page.
        if route.id == "remove_outside_account" {
            let insert = format!(
                "INSERT INTO outside_people (id, organization_id, person_id, issuer, subject, connected_at)
                SELECT gen_random_uuid(), organization_id, person_id, 'https://accounts.google.com',
                    'removed here', now()
                FROM memberships WHERE organization_id = '{}' AND ended_at IS NULL AND id <> '{}'
                ORDER BY id LIMIT 1",
                ids["organization"], ids["person"]
            );
            api.fixture.database.run(insert).await;
            let theirs = "SELECT o.id::text || ' ' || m.id::text FROM outside_people o
                JOIN memberships m USING (organization_id, person_id) WHERE o.subject = 'removed here'";
            let theirs = api.fixture.database.value(theirs).await;
            let (account, whose) = theirs.split_once(' ').unwrap();
            right.path = right
                .path
                .replace(&ids["outside_account"], account)
                .replace(&ids["person"], whose);
        }
        // The app that is there stayed with it.
        if route.id == "end_saml_key" {
            let none = "DELETE FROM saml_apps_staying";
            api.fixture.database.run(none).await;
        }
        // Others can open the app by now.
        if route.id == "agree_to_preview" {
            let sql =
                parts::provisioning::EVERYBODY.replace("{organization}", &ids["organization"]);
            api.fixture.database.run(sql).await;
        }
        // Nobody waits for that.
        if route.id == "say_whose_workspace" {
            right.body = Some(json!({ "own": true, "closes": 0 }));
        }
        // A yes is to the question that was read.
        if route.id == "agree_to_accounts" {
            let list = right.path.trim_end_matches("/yes");
            let console = api.console(a.admin.person).await;
            let one = &api.get(list, &console).await.good()["items"][0];
            right.body = Some(
                json!({ "accounts": [{ "person": one["person"]["id"], "read": one["read"] }] }),
            );
        }
        if route.id == "say_account_not_theirs" {
            // The yes to it is a question again.
            let again = "UPDATE app_accounts SET waits = jsonb_build_object('step', waits #> '{agreed,step}')
                WHERE waits ? 'agreed'";
            api.fixture.database.run(again).await;
            let list = right.path.trim_end_matches("/not-theirs");
            let console = api.console(a.admin.person).await;
            let one = &api.get(list, &console).await.good()["items"][0];
            right.body = Some(json!({ "person": one["person"]["id"], "read": one["read"] }));
        }
        // An agent waits for a person there, also where it waits for nothing else.
        let by = match route.id {
            "let_people_sign_up"
            | "let_app_make_customers"
            | "write_to_not_come"
            | "end_restore"
            | "set_leave_date"
            | "set_leave_dates"
            | "take_back_leave_date"
            | "turn_on_outside_login"
            | "turn_off_outside_login"
            | "say_whose_workspace"
            | "agree_to_preview"
            | "agree_to_accounts"
            | "say_account_not_theirs"
            | "remove_outside_login"
            | "open_outside_login_to_customers"
            | "close_outside_login_to_customers"
            | "remove_outside_account" => &api.console(a.admin.person).await,
            _ => &admin,
        };
        let said = api.ask(&route.method, &right, by).await;
        // Google and GitHub are to be tried first. The store's `customer_logins` opens one.
        if route.id == "open_outside_login_to_customers" {
            assert_eq!(said.json()["code"], "outside_login_kind_not_tried");
            continue;
        }
        // The two things that no key does. `ending.rs` and `forgetting.rs` do them as an owner.
        if route.id == "end_organization" {
            assert_eq!(said.json()["code"], "ended_by_owner");
            continue;
        }
        if route.id == "end_restore" {
            assert_eq!(said.json()["code"], "restore_done_by_owner");
            continue;
        }
        if route.id == "remove_name" {
            assert_eq!(said.json()["code"], "name_removed_by_owner");
            continue;
        }
        assert_eq!(
            said.status,
            if route.creates { 201 } else { 200 },
            "{}: {}",
            route.id,
            said.text
        );
        // Whatever an agent asks, it is handed nothing with which it would be a person.
        let has_door = TokenKind::lets_in_with(&said.text);
        assert!(!has_door, "{}: {}", route.id, said.text);
        let answer = &place["responses"]["200"];
        let schema = &content(answer, kind)["schema"];
        let said_it = said.json();
        let each = if lines {
            let each = said_it.as_array().unwrap();
            assert!(!each.is_empty());
            each.clone()
        } else {
            vec![said_it]
        };
        for one in each {
            assert_eq!(fits(&one, schema, &all, route.id), Ok(()));
        }
        let etag = answer["headers"]["ETag"].is_object();
        assert_eq!(!said.header("etag").is_empty(), etag, "{}", route.id);
    }
    // Every kind of entry that an organization finds in its log has the shape that is described.
    let (id, now) = (GroupId::new(), "2027-01-10T12:00:00Z");
    let robin = json!({ "id": id, "name": "Robin" });
    let wiki = json!({ "id": id, "name": "wiki", "title": "Wiki" });
    let mut entries = String::new();
    let of_parts = PARTS.iter().flat_map(|part| part.entries);
    let of_parts = of_parts.map(|(kind, details)| {
        let details = details.replace("{id}", &id.to_string());
        (*kind, serde_json::from_str(&details).unwrap())
    });
    for (kind, details) in [
        (
            "organization_made",
            json!({ "organization": wiki, "for_app": wiki }),
        ),
        ("organization_ended", json!({ "organization": wiki })),
        ("organization_brought_back", json!({ "organization": wiki })),
        (
            "database_restored",
            json!({ "known_until": now, "sign_ins": 4, "keys": 3, "invitations": 2, "approvals": 1 }),
        ),
        ("restore_looked_through", json!({})),
        ("signed_up", json!({ "member": robin, "app": wiki })),
        (
            "joined_by_outside_login",
            json!({ "member": robin, "login": { "id": uuid::Uuid::nil(), "name": "Google" } }),
        ),
        ("recovery_link_made", json!({ "owner": robin })),
        ("app_opened", json!({ "app": wiki })),
        (
            "app_request_refused",
            json!({ "app": wiki, "why": "redirect_address", "sign_in": id, "sent": "a", "allowed": ["b"],
                "saml": "address" }),
        ),
        (
            "app_refused",
            json!({ "app": wiki, "reason": { "proof_missing": { "method": ["passkey"] } } }),
        ),
        ("role_given", json!({ "to": robin, "role": "admin" })),
        ("role_taken", json!({ "from": robin, "role": "admin" })),
        (
            "membership_ended",
            json!({ "member": robin, "roles": ["member", "owner"] }),
        ),
        (
            "access_taken",
            json!({ "app": wiki, "from": { "person": robin } }),
        ),
        (
            "key_made",
            json!({ "agent": robin, "key": id, "expires_at": now }),
        ),
    ]
    .into_iter()
    .chain(of_parts)
    {
        entries += &format!(
            "INSERT INTO audit_log (id, organization_id, kind, actor, details)
            VALUES (gen_random_uuid(), '{}', '{kind}', 'operator', '{details}');",
            a.organization
        );
    }
    api.fixture.database.run(entries).await;
    let log = "/api/v1/organizations/org-a/audit-log?limit=200";
    let log = api.get(log, &admin).await.good();
    let schema = json!({ "$ref": "#/components/schemas/AuditEntryList" });
    assert_eq!(fits(&log, &schema, &all, "log"), Ok(()));
    let entries = log["items"].as_array().unwrap();
    let refused = entries.iter().find(|entry| entry["kind"] == "app_refused");
    let reason = &refused.unwrap()["details"]["reason"];
    assert_eq!(reason, "sign_in_method_missing");
    let kinds: BTreeSet<_> = entries
        .iter()
        .map(|one| one["kind"].as_str().unwrap())
        .collect();
    let missing: Vec<_> = Event::KINDS
        .iter()
        .filter(|kind| !kinds.contains(*kind))
        .collect();
    // Those about a person's own sign-in and the installation's keys, what the program writes when it finds that a
    // date of leaving cannot be done, and the one that no key does (`forgetting.rs`).
    let of_nobody_else = [
        "session_started",
        "session_stepped_up",
        "sign_in_refused",
        "passkey_added",
        "leave_date_held",
        "name_removed",
        "ring_key_added",
        "ring_key_lost",
        "signing_key_added",
        "signing_key_activated",
        "signing_key_retired",
        "signing_key_removed",
        "passkey_removed",
        "password_set",
        "password_removed",
        "second_step_set",
        "second_step_removed",
        "recovery_codes_made",
        "recovery_codes_removed",
        "signed_out_elsewhere",
        "recovered",
        // Only a job writes these, before an app is asked for something and when it has taken it
        // (`provisioning/tests/report.rs`).
        "account_write_sent",
        "account_written",
        // Only an app's key writes it, whose routes are tried in `at_customer`.
        "customer_invited",
    ];
    assert_eq!(missing, of_nobody_else.iter().collect::<Vec<_>>());
    // None is told in the words for a kind that this version does not know.
    for entry in entries {
        let sentence = entry["sentence"].as_str().unwrap();
        assert!(
            !sentence.contains(entry["kind"].as_str().unwrap()),
            "{sentence}"
        );
    }
    let problem = &all["components"]["responses"]["Problem"]["content"]["application/problem+json"];
    assert_eq!(
        fits(&problem["example"], &problem["schema"], &all, "problem"),
        Ok(())
    );
    let wrong = api
        .post("/api/v1/organizations/org-a/apps", json!({}), &admin)
        .await
        .json();
    assert_eq!(fits(&wrong, &problem["schema"], &all, "problem"), Ok(()));
}

#[test]
fn a_code_is_of_its_own_and_never_changes_its_form() {
    let codes: BTreeSet<_> = Code::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(codes.len(), Code::ALL.len());
    for code in Code::ALL {
        assert_eq!(serde_json::to_value(code).unwrap(), code.as_str());
        assert!(
            code.as_str()
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        );
    }
}

/// `docs/api/openapi.json` is what the server answers. `HALLKEEP_WRITE=1` writes it.
#[tokio::test]
async fn description_is_committed() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/api/openapi.json");
    let made = serde_json::to_string_pretty(&description::<Store>()).unwrap() + "\n";
    if std::env::var_os("HALLKEEP_WRITE").is_some() {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, &made).unwrap();
    }
    let committed = std::fs::read_to_string(&file).unwrap_or_default();
    assert!(
        committed == made,
        "docs/api/openapi.json is not what the API is now. Run HALLKEEP_WRITE=1 cargo test -p hallkeep --test api description"
    );
    let api = Api::start().await;
    let served = api.get("/api/openapi.json", &As::Nobody).await.good();
    assert_eq!(served, serde_json::from_str::<Value>(&committed).unwrap());
    assert!(!committed.contains('\u{2014}'));
}

const APPS: &str = "/api/v1/organizations/org-a/apps";

/// The version in the header of an answer.
fn version(said: &Said) -> i64 {
    said.header("etag").trim_matches('"').parse().unwrap()
}

fn etag(version: i64) -> String {
    format!("\"{version}\"")
}

fn wiki2() -> Value {
    json!({ "name": "notes", "oidc": { "redirect_addresses": ["https://notes.example.com/back"] } })
}

#[tokio::test]
async fn an_app_is_added_with_all_that_its_settings_need() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let said = api.post(APPS, wiki2(), &admin).await;
    assert_eq!(said.status, 201);
    let first = version(&said);
    let app = said.good();
    assert_eq!(app["version"], first);
    let (settings, id) = (&app["settings"], app["id"].as_str().unwrap());
    assert_eq!(
        (&app["title"], &app["grants"]),
        (&json!("notes"), &json!(0))
    );
    assert_eq!(app["oidc"]["pkce_required"], true);
    assert_eq!(settings["issuer"], ISSUER);
    assert_eq!(settings["client_id"], id);
    let secret = settings["client_secret"].as_str().unwrap();
    assert!(secret.starts_with("hk_app_"));
    let codes = |app: &Value| -> Vec<String> {
        let notes = app["notes"].as_array().unwrap().iter();
        notes
            .map(|note| note["code"].as_str().unwrap().to_owned())
            .collect()
    };
    // There are people here who came from another login server, and it could be theirs.
    let expected = ["nobody_has_access", "secret_shown_once", "ids_missing"];
    assert_eq!(codes(&app), expected);
    // The secret is nowhere else.
    let again = api.get(&format!("{APPS}/notes"), &admin).await;
    assert!(!again.text.contains(secret));
    let again = again.good();
    let expected = ["nobody_has_access", "secret_not_shown", "ids_missing"];
    assert_eq!(codes(&again), expected);
    assert_eq!(again["settings"]["client_secret"], Value::Null);

    let new = api
        .post(
            &format!("{APPS}/{id}/secret?without_ids=true"),
            json!({}),
            &admin,
        )
        .await;
    assert_eq!(new.header("etag"), etag(first + 1));
    assert_ne!(new.good()["settings"]["client_secret"], secret);

    let public = json!({ "name": "phone", "oidc": {
        "public": true, "redirect_addresses": ["com.example.app:/back"],
    } });
    let public = api.post(APPS, public, &admin).await.good();
    assert_eq!(public["settings"]["client_secret"], Value::Null);
    assert_eq!(public["settings"]["client_authentication"], json!(["none"]));
    assert_eq!(codes(&public), ["nobody_has_access", "ids_missing"]);
    let refused = api
        .post(&format!("{APPS}/phone/secret"), json!({}), &admin)
        .await;
    assert_eq!(
        (refused.status, refused.problem().as_str()),
        (409, "app_is_public")
    );

    // For a front check.
    let closed = json!({ "name": "closed", "oidc": { "public": true } });
    let closed = api.post(APPS, closed, &admin).await.good();
    assert_eq!(closed["oidc"]["front_check_address"], Value::Null);
    let expected = ["nobody_has_access", "no_redirect_address", "ids_missing"];
    assert_eq!(codes(&closed), expected);
    let said = api.post(APPS, json!({ "name": "b" }), &admin).await;
    assert_eq!(said.json()["field"], "oidc");

    let taken = api.post(APPS, wiki2(), &admin).await;
    assert_eq!(
        (taken.status, taken.problem().as_str()),
        (409, "name_taken")
    );
    assert_eq!(taken.json()["field"], "name");
}

fn grafana() -> Value {
    json!({ "template": "grafana", "blanks": { "app_url": "grafana.example.com/" } })
}

#[tokio::test]
async fn an_app_of_a_template_is_made_of_what_the_template_asks_for() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let said = api.post(APPS, grafana(), &admin).await;
    assert_eq!(said.status, 201, "{}", said.text);
    let app = said.good();
    let settings = &app["settings"];
    assert_eq!(
        (
            &app["name"],
            &app["title"],
            &app["launch_address"],
            &app["grants"]
        ),
        (
            &json!("grafana"),
            &json!("Grafana"),
            &json!("https://grafana.example.com"),
            &json!(0)
        )
    );
    let oidc = &app["oidc"];
    assert_eq!(
        oidc["redirect_addresses"],
        json!(["https://grafana.example.com/login/generic_oauth"])
    );
    for on in ["pkce_required", "groups_in_id_token", "offline_access"] {
        assert_eq!(oidc[on], true, "{on}");
    }
    let told = &app["in_the_app"];
    let value = |field: &str| {
        let all = told["settings"].as_array().unwrap().iter();
        let mut of = all.filter(|one| one["field"] == field);
        let one = of.next().unwrap_or_else(|| panic!("{field}: {told}"));
        (one["value"].clone(), one["secret"].clone())
    };
    assert_eq!(value("root_url").0, "https://grafana.example.com");
    assert_eq!(value("client_id").0, settings["client_id"]);
    assert_eq!(
        value("client_secret"),
        (settings["client_secret"].clone(), json!(true))
    );
    assert_eq!(value("auth_url").0, settings["authorization_address"]);
    assert_eq!(
        (&told["tried"], &told["version"]),
        (&json!(true), &json!("13.4.1"))
    );
    // Nobody can be told the secret a second time, and so no settings come with it either.
    let again = api.get(&format!("{APPS}/grafana"), &admin).await.good();
    assert_eq!(again["in_the_app"], Value::Null);

    // What is sent counts, and the template stands for the rest.
    let mut own = grafana();
    own["name"] = json!("graphs");
    own["title"] = json!("Graphs");
    own["oidc"] = json!({ "groups_in_id_token": false });
    let own = api.post(APPS, own, &admin).await.good();
    assert_eq!(
        (
            &own["name"],
            &own["title"],
            &own["oidc"]["groups_in_id_token"]
        ),
        (&json!("graphs"), &json!("Graphs"), &json!(false))
    );
    assert_eq!(
        own["oidc"]["redirect_addresses"],
        oidc["redirect_addresses"]
    );

    let listed = api
        .get("/api/v1/organizations/org-a/templates", &admin)
        .await;
    let listed = listed.good();
    let listed = listed["items"].as_array().unwrap();
    let called = |name: &str| listed.iter().find(|one| one["name"] == name);
    let grafana = called("grafana").unwrap();
    assert_eq!(
        (&grafana["cannot"], &grafana["blanks"][0]["name"]),
        (&Value::Null, &json!("app_url"))
    );
    assert_eq!(grafana["connects_with"], "oidc");
    let slack = called("slack").unwrap();
    assert_eq!(
        (&slack["cannot"], &slack["connects_with"], &slack["fills"]),
        (&Value::Null, &json!("saml"), &Value::Null)
    );
    assert_eq!(slack["blanks"][0]["name"], "workspace");
    let microsoft = called("microsoft-365").unwrap();
    let cannot = microsoft["cannot"].as_str().unwrap();
    assert!(cannot.contains("SHA-1"), "{cannot}");
    assert_eq!(
        (&microsoft["connects_with"], &microsoft["blanks"]),
        (&Value::Null, &json!([]))
    );
    assert!(called("any-oidc").is_none() && called("any-saml").is_none());
}

const SAML: &str = "/api/v1/organizations/org-a/saml";

fn slack(workspace: &str) -> Value {
    json!({ "template": "slack", "blanks": { "workspace": workspace } })
}

/// The value that is put into the setting of this name.
fn entered(told: &Value, field: &str) -> Value {
    let mut all = told["settings"].as_array().unwrap().iter();
    let one = all.find(|one| one["field"] == field);
    one.unwrap_or_else(|| panic!("{field}: {told}"))["value"].clone()
}

fn codes(notes: &Value) -> Vec<String> {
    let notes = notes.as_array().unwrap().iter();
    notes
        .map(|note| note["code"].as_str().unwrap().to_owned())
        .collect()
}

/// An app with SAML mostly wants our values before it shows its own, so they are read before it is added.
/// Reading them makes nothing.
#[tokio::test]
async fn what_to_put_into_an_app_with_saml_is_read_before_it_is_added() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let slack = "/api/v1/organizations/org-a/templates/slack";
    let certificate = "x.509 Certificate";
    api.fixture
        .database
        .run("DELETE FROM saml_apps_staying; DELETE FROM saml_keys")
        .await;
    let without = api.get(slack, &admin).await.good();
    let told = &without["in_the_app"];
    assert_eq!(codes(&without["notes"]), ["no_saml_key"]);
    assert_eq!(entered(told, certificate), Value::Null);
    let login = api.get(SAML, &admin).await.good();
    assert_eq!(
        entered(told, "SAML 2.0 Endpoint URL"),
        login["sign_in_address"]
    );
    assert_eq!(entered(told, "Identity Provider Issuer URL"), login["id"]);
    assert_eq!(login["keys"], json!([]));
    // What it costs there, and what has to be so, come before the settings.
    let first = told["first"].as_array().unwrap();
    assert!(
        first[0].as_str().unwrap().contains("Business+"),
        "{first:?}"
    );
    assert_eq!(first.len(), 2);
    // Before it is added there is nothing to give access to, and what is done last waits for that.
    assert!(!told["first"].to_string().contains("Give access"), "{told}");
    let last = told["once_added"].as_str().unwrap();
    assert!(last.contains("Requiring it of everybody"), "{last}");
    let before = told["where"]["text"].as_str().unwrap();
    assert!(!before.contains("Turn it on"), "{before}");

    let keys = format!("{SAML}/keys");
    let login = api.post(&keys, json!({}), &admin).await.good();
    let signs = &login["keys"][0]["certificate"]["pem"];
    let with = api.get(slack, &admin).await.good();
    assert_eq!(&entered(&with["in_the_app"], certificate), signs);
    assert_eq!(codes(&with["notes"]), [""; 0]);

    // While a key is being replaced, a new app gets the one that signs now, and it is said.
    let login = api.post(&keys, json!({}), &admin).await.good();
    let next = &login["keys"][1];
    let both = api.get(slack, &admin).await.good();
    assert_eq!(&entered(&both["in_the_app"], certificate), signs);
    assert_eq!(codes(&both["notes"]), ["saml_two_keys"]);
    let sign = format!("{keys}/{}/sign", next["id"].as_str().unwrap());
    api.post(&sign, json!({}), &admin).await.good();
    let after = api.get(slack, &admin).await.good();
    assert_eq!(
        entered(&after["in_the_app"], certificate),
        next["certificate"]["pem"]
    );
    assert_eq!(codes(&after["notes"]), ["saml_two_keys"]);

    // An app with no page that begins signing in says what was not checked of it.
    let figma = "/api/v1/organizations/org-a/templates/figma";
    let figma = api.get(figma, &admin).await.good();
    let notes = figma["in_the_app"]["notes"].to_string();
    assert!(notes.contains("was not checked"), "{notes}");
    assert!(
        !with["in_the_app"]["notes"]
            .to_string()
            .contains("not checked")
    );
    // Nothing to put anywhere before an app with OpenID Connect is there, and no template of another name.
    let grafana = "/api/v1/organizations/org-a/templates/grafana";
    assert_eq!(
        api.get(grafana, &admin).await.good()["in_the_app"],
        Value::Null
    );
    let none = "/api/v1/organizations/org-a/templates/nothing-of-ours";
    assert_eq!(api.get(none, &admin).await.json()["field"], "template");
}

#[tokio::test]
async fn an_app_with_saml_is_made_of_a_template_as_it_would_be_typed() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let said = api.post(APPS, slack("northwind-dental"), &admin).await;
    assert_eq!(said.status, 201, "{}", said.text);
    let app = said.good();
    // Nobody is chosen beforehand.
    assert_eq!((&app["name"], &app["grants"]), (&json!("slack"), &json!(0)));
    assert_eq!(app["launch_address"], "https://northwind-dental.slack.com");
    let saml = &app["saml"];
    assert_eq!(
        saml,
        &json!({
            "id": "https://slack.com",
            "addresses": [{ "address": "https://northwind-dental.slack.com/sso/saml", "number": null }],
            "certificates": [],
            "checks_requests": false,
            "naming": {
                "format": "persistent",
                "from": "permanent_id",
                "within": "northwind-dental.slack.com",
                "meant_for": "https://slack.com",
            },
            "attributes": [
                { "name": "User.Email", "from": "address" },
                { "name": "first_name", "from": "given_name" },
                { "name": "last_name", "from": "family_name" },
            ],
            "signed": "both",
            "answers_anyway": false,
        })
    );
    // The first key came with the app, and its certificate is the one to enter.
    let told = &app["in_the_app"];
    let pem = &app["saml_settings"]["certificates"][0]["pem"];
    assert_eq!(&entered(told, "x.509 Certificate"), pem);
    assert_eq!(told["first"].as_array().unwrap().len(), 2);
    assert!(told["once_added"].is_string(), "{told}");

    // What waits for a person when it is typed waits from a template too: every workspace of Slack has
    // the one id, so another one says who is who.
    let mut second = slack("other");
    second["name"] = json!("chat");
    let said = api.post(APPS, second, &admin).await;
    assert_eq!(said.json()["code"], "waits_for_approval", "{}", said.text);

    // What is sent counts, and the template stands for the rest.
    let own = json!({
        "template": "github",
        "blanks": { "organization": "northwind-dental" },
        "saml": { "attributes": [{ "name": "email", "from": "address" }] },
    });
    let own = api.post(APPS, own, &admin).await.good();
    assert_eq!(
        own["saml"]["attributes"],
        json!([{ "name": "email", "from": "address" }])
    );
    assert_eq!(
        own["saml"]["addresses"][0]["address"],
        "https://github.com/orgs/northwind-dental/saml/consume"
    );
}

/// What goes into an address decides where people's sign-ins are sent (R56).
#[tokio::test]
async fn a_blank_sends_no_sign_in_to_another_host() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let before = api.get(APPS, &admin).await.good();
    for workspace in [
        "evil.example.net/",
        "evil.example.net#",
        "a.b",
        "a@b",
        "a:1",
        "a%2eb",
        "\u{430}cme",
        "xn--a",
    ] {
        let said = api.post(APPS, slack(workspace), &admin).await;
        assert_eq!(
            (said.status, &said.json()["field"]),
            (422, &json!("blanks.workspace")),
            "{workspace}: {}",
            said.text
        );
    }
    for organization in ["a/b", "..", "a?b", "a#b"] {
        let body = json!({ "template": "github", "blanks": { "organization": organization } });
        let said = api.post(APPS, body, &admin).await;
        assert_eq!(
            said.json()["field"],
            "blanks.organization",
            "{organization}: {}",
            said.text
        );
    }
    let body = json!({ "template": "figma", "blanks": {
        "entity_id": "https://app.example.com/saml",
        "acs_address": "http://app.example.com/saml/acs",
    } });
    let said = api.post(APPS, body, &admin).await;
    assert_eq!(said.json()["field"], "blanks.acs_address", "{}", said.text);
    // What no app with SAML is saved with is refused of a template too, at the blank that it comes from.
    let one = "https://app.example.com/saml/acs";
    for addresses in [format!("{one} {one}"), format!("{one},{one}")] {
        let body = json!({ "template": "aws-iam-identity-center", "blanks": {
            "entity_id": "https://app.example.com/saml/aws",
            "acs_addresses": addresses,
        } });
        let said = api.post(APPS, body, &admin).await;
        assert_eq!(
            said.json()["field"],
            "blanks.acs_addresses",
            "{addresses}: {}",
            said.text
        );
    }
    let mut both = slack("northwind-dental");
    both["oidc"] = json!({ "redirect_addresses": ["https://example.com/back"] });
    let said = api.post(APPS, both, &admin).await;
    assert_eq!(said.json()["field"], "saml", "{}", said.text);
    assert_eq!(api.get(APPS, &admin).await.good(), before);
}

/// By a file of settings it is the very app that the template makes when it is asked for, and the
/// template counts when the app is made and never after.
#[tokio::test]
async fn an_app_with_saml_is_the_same_by_a_file() {
    let api = Api::start().await;
    let (a, b) = (
        api.admin(&api.fixture.a).await,
        api.admin(&api.fixture.b).await,
    );
    let by_api = api.post(APPS, slack("northwind-dental"), &a).await.good();
    let there = "/api/v1/organizations/org-b";
    let applied = async |text: &str| {
        let file = json!({ "file": "apps.toml", "text": text });
        let plan = api.post(&format!("{there}/plans"), file, &b).await.good();
        let apply = format!("{there}/plans/{}/apply", plan["id"].as_str().unwrap());
        api.post(&apply, json!({}), &b).await.good();
        plan
    };
    let text =
        "[apps.slack]\ntemplate = \"slack\"\nblanks = { workspace = \"northwind-dental\" }\n";
    applied(text).await;
    let at = format!("{there}/apps/slack");
    let by_file = api.get(&at, &b).await.good();
    for field in [
        "title",
        "launch_address",
        "needs_full_name",
        "enabled",
        "saml",
    ] {
        assert_eq!(by_file[field], by_api[field], "{field}");
    }

    // What is changed by hand stays, and other blanks change nothing.
    let change = json!({ "saml": { "signed": "assertion" } });
    let changed = api.patch(&at, change, &b).await.good();
    assert_eq!(changed["saml"]["signed"], "assertion");
    let again = applied(&text.replace("northwind-dental", "other")).await;
    assert_eq!(again["empty"], true, "{again}");
    let notes = again["notes"].to_string();
    assert!(
        notes.contains("template_left") && notes.contains("is there already"),
        "{notes}"
    );
    let is = api.get(&at, &b).await.good();
    assert_eq!(is["saml"], changed["saml"]);
    assert_eq!(is["launch_address"], by_api["launch_address"]);
}

/// Whoever shows an app can tell by it what the template says of the product. However it was added it has the
/// name, an app that was written out has none, and neither a change nor a file gives it another.
#[tokio::test]
async fn an_app_keeps_the_name_of_the_template_that_made_it() {
    let api = Api::start().await;
    let (a, b) = (
        api.admin(&api.fixture.a).await,
        api.admin(&api.fixture.b).await,
    );
    let applied = async |organization: &str, by: &As, text: &str| {
        let here = format!("/api/v1/organizations/{organization}");
        let file = json!({ "file": "apps.toml", "text": text });
        let plan = api.post(&format!("{here}/plans"), file, by).await.good();
        let apply = format!("{here}/plans/{}/apply", plan["id"].as_str().unwrap());
        api.post(&apply, json!({}), by).await.good();
        plan
    };
    let template = async |organization: &str, by: &As, app: &str| {
        let at = format!("/api/v1/organizations/{organization}/apps/{app}");
        api.get(&at, by).await.good()["template"].clone()
    };

    for (body, name) in [(grafana(), "grafana"), (slack("northwind-dental"), "slack")] {
        let added = api.post(APPS, body, &a).await.good();
        assert_eq!(added["template"], name, "{added}");
        assert_eq!(template("org-a", &a, name).await, name);
    }
    let written =
        json!({ "name": "own", "oidc": { "redirect_addresses": ["https://own.example.com/in"] } });
    let written = api.post(APPS, written, &a).await.good();
    assert_eq!(written["template"], Value::Null);
    let change = json!({ "name": "graphs" });
    let changed = api.patch(&format!("{APPS}/grafana"), change, &a).await;
    assert_eq!(changed.good()["template"], "grafana");

    let files = "[apps.graphs]\ntemplate = \"grafana\"\nblanks = { app_url = \"https://graphs.example.com\" }\n[apps.chat]\ntemplate = \"slack\"\nblanks = { workspace = \"northwind-dental\" }\n";
    applied("org-b", &b, files).await;
    assert_eq!(template("org-b", &b, "graphs").await, "grafana");
    assert_eq!(template("org-b", &b, "chat").await, "slack");
    // An app that is there is not made by a file, whatever the file names.
    let named =
        "[apps.own]\ntemplate = \"grafana\"\nblanks = { app_url = \"https://own.example.com\" }\n";
    applied("org-a", &a, named).await;
    assert_eq!(template("org-a", &a, "own").await, Value::Null);

    let exported = api.get(&format!("{HERE}/export"), &a).await.good();
    let exported = exported["text"].as_str().unwrap();
    assert!(
        exported.contains("[apps.graphs]\n# Made from the template \"grafana\".\n"),
        "{exported}"
    );
    assert!(!exported.contains("\ntemplate = "), "{exported}");
}

/// Once a file has added apps with SAML, it says where each is told what it has to be told: of an app
/// that a template makes, the template says what has to be so there first.
#[tokio::test]
async fn a_file_says_where_to_read_what_each_new_app_with_saml_has_to_be_told() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let fix = async |file: &str, text: &str| {
        let plan = json!({ "file": file, "text": text });
        let plan = api
            .post(&format!("{HERE}/plans"), plan, &admin)
            .await
            .good();
        let apply = format!("{HERE}/plans/{}/apply", plan["id"].as_str().unwrap());
        let done = api.post(&apply, json!({}), &admin).await.good();
        let notes = done["notes"].as_array().unwrap().iter();
        let mut told = notes.filter(|note| note["code"] == "saml_app_to_be_told");
        told.next().unwrap()["fix"].as_str().unwrap().to_owned()
    };
    let chat = "[apps.chat]\ntemplate = \"slack\"\nblanks = { workspace = \"northwind-dental\" }\n";
    let one = fix("a.toml", chat).await;
    assert!(
        one.ends_with(
            "/templates/slack\" says what has to be so in the app first, and what to put where."
        ),
        "{one}"
    );
    let two = "[apps.design]\ntemplate = \"figma\"\nblanks = { entity_id = \"https://f.example.com\", acs_address = \"https://f.example.com/acs\" }\n[apps.old.saml]\nid = \"https://old.example.com\"\naddresses = [{ address = \"https://old.example.com/acs\" }]\n";
    let two = fix("b.toml", two).await;
    for part in [
        "/templates/figma\" says what has to be so",
        "For an app that no template made",
        "saml_settings",
    ] {
        assert!(two.contains(part), "{part}: {two}");
    }
}

/// Names that come from elsewhere than a template says are of the kind that goes with that, by a file as
/// by the API, and the plan says so.
#[tokio::test]
async fn a_file_takes_the_kind_of_name_that_goes_with_where_names_come_from() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    for (name, template, blanks, from, format) in [
        (
            "notes",
            "notion",
            json!({ "entity_id": "https://n.example.com", "acs_address": "https://n.example.com/acs" }),
            "permanent_id",
            "persistent",
        ),
        (
            "code",
            "github",
            json!({ "organization": "northwind-dental" }),
            "address",
            "email",
        ),
        (
            "chat",
            "slack",
            json!({ "workspace": "northwind-dental" }),
            "permanent_id",
            "persistent",
        ),
    ] {
        let said: Vec<_> = blanks.as_object().unwrap().iter().collect();
        let said: Vec<_> = said
            .iter()
            .map(|(name, value)| format!("{name} = {value}"))
            .collect();
        let text = format!(
            "[apps.{name}]\ntemplate = \"{template}\"\nblanks = {{ {} }}\n[apps.{name}.saml]\nnaming = {{ from = \"{from}\" }}\n",
            said.join(", ")
        );
        let file = json!({ "file": format!("{name}.toml"), "text": text });
        let plan = api
            .post(&format!("{HERE}/plans"), file, &admin)
            .await
            .good();
        let says = plan["changes"][0]["says"].as_str().unwrap();
        let is_told = says.contains(&format!("saml.naming.format is \"{format}\""));
        // Slack's own kind is not told when nothing about it differs from what is usual.
        assert!(is_told || template == "slack", "{says}");
        let apply = format!("{HERE}/plans/{}/apply", plan["id"].as_str().unwrap());
        api.post(&apply, json!({}), &admin).await.good();
        let is = api.get(&format!("{APPS}/{name}"), &admin).await.good();
        assert_eq!(is["saml"]["naming"]["format"], format, "{is}");
    }
}

/// Refusal: what is filled into a template in a file is held to the checks of an app that is written
/// out, and told at the blanks.
#[tokio::test]
async fn a_file_takes_nothing_into_a_saml_template_that_is_not_taken_written() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let text = "[apps.aws]\ntemplate = \"aws-iam-identity-center\"\nblanks = { entity_id = \"https://aws.example.com\", acs_addresses = \"https://aws.example.com/acs https://aws.example.com/acs\" }\n";
    let file = json!({ "file": "apps.toml", "text": text });
    let said = api.post(&format!("{HERE}/plans"), file, &admin).await;
    assert_eq!(said.problem(), "file_wrong", "{}", said.text);
    let fault = said.json()["faults"][0].to_string();
    assert!(fault.contains("apps.aws.blanks"), "{fault}");
}

/// A template is a way to say what an app is, and no way round what is checked of one.
#[tokio::test]
async fn a_template_takes_nothing_past_the_checks_of_an_app() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let with = |change: Value| {
        let mut body = grafana();
        let into = body.as_object_mut().unwrap();
        into.extend(change.as_object().unwrap().clone());
        body
    };
    let many: serde_json::Map<_, _> = (0..100).map(|at| (format!("x{at}"), json!("y"))).collect();
    for (body, field) in [
        (with(json!({ "template": "nothing-of-ours" })), "template"),
        (with(json!({ "template": 1 })), "template"),
        (
            with(json!({ "template": "microsoft-365", "blanks": {} })),
            "template",
        ),
        (with(json!({ "blanks": [] })), "blanks"),
        (with(json!({ "blanks": { "app_url": 1 } })), "blanks"),
        (with(json!({ "blanks": many })), "blanks"),
        (with(json!({ "blanks": {} })), "blanks.app_url"),
        (
            with(json!({ "blanks": { "app_url": "http://grafana.example.com" } })),
            "blanks.app_url",
        ),
        (
            with(json!({ "blanks": { "app_url": "https://a.example.com", "team": "x" } })),
            "blanks.team",
        ),
        (
            with(json!({ "oidc": { "redirect_addresses": ["https://a.example.com/*"] } })),
            "oidc.redirect_addresses[0]",
        ),
        (
            with(json!({ "oidc": { "public": true, "pkce_required": false } })),
            "oidc.pkce_required",
        ),
        (with(json!({ "oidc": "none" })), "oidc"),
        (with(json!({ "name": "Not A Name" })), "name"),
        (with(json!({ "colour": "red" })), "colour"),
        (
            json!({ "blanks": {}, "name": "notes", "oidc": { "public": true } }),
            "blanks",
        ),
    ] {
        let said = api.post(APPS, body.clone(), &admin).await;
        assert_eq!(
            (said.status, &said.json()["field"]),
            (422, &json!(field)),
            "{body}: {}",
            said.text
        );
        assert!(said.text.len() < 8 * 1024, "{}", said.text.len());
    }
    let apps = api.get(APPS, &admin).await.good();
    assert_eq!(apps["items"].as_array().unwrap().len(), 1, "{apps}");
}

#[tokio::test]
async fn a_change_leaves_the_rest_and_an_old_one_is_refused() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let wiki = format!("{APPS}/wiki");
    let patch = async |body: Value, version: Option<&str>| {
        let mut request = api.request(&Method::PATCH, &wiki, &admin).json(&body);
        if let Some(version) = version {
            request = request.header("if-match", version);
        }
        api.send(request).await
    };
    let before = api.get(&wiki, &admin).await.good();
    let first = before["version"].as_i64().unwrap();
    let groups = json!({ "oidc": { "groups_in_id_token": true } });
    let after = patch(groups, Some(&etag(first))).await;
    assert_eq!(after.header("etag"), etag(first + 1));
    let mut expected = before.clone();
    expected["version"] = json!(first + 1);
    expected["oidc"]["groups_in_id_token"] = json!(true);
    assert_eq!(after.good(), expected);

    let title = json!({ "title": "Notes" });
    for old in [
        etag(first),
        first.to_string(),
        format!("W/{}", etag(first)),
        etag(first + 2),
        etag(1),
    ] {
        let said = patch(title.clone(), Some(&old)).await;
        assert_eq!((said.status, said.problem().as_str()), (412, "version_old"));
        assert!(
            said.json()["fix"]
                .as_str()
                .unwrap()
                .contains(&format!("If-Match: {}", etag(first + 1)))
        );
    }
    for wrong in ["", "x", "\"1\", \"2\"", "99999999999999999999"] {
        let said = patch(title.clone(), Some(wrong)).await;
        assert_eq!(said.json()["field"], "If-Match", "{wrong}");
    }
    // What changes nothing is no change.
    for nothing in [json!({}), json!({ "title": "Wiki" }), json!({ "oidc": {} })] {
        assert_eq!(patch(nothing, None).await.good()["version"], first + 1);
    }
    assert_eq!(patch(title, Some("*")).await.good()["version"], first + 2);
    let log = "/api/v1/organizations/org-a/audit-log?kind=app_changed";
    let log = api.get(log, &admin).await.good();
    assert_eq!(log["items"].as_array().unwrap().len(), 2);
    let said = &log["items"][0];
    assert_eq!(
        said["sentence"],
        "test-admin changed title of the app Notes."
    );
    let change = json!({ "field": "title", "from": "Wiki", "to": "Notes" });
    assert_eq!(said["details"]["changes"], json!([change]));

    for (body, field) in [
        (json!({ "title": null }), "title"),
        (json!({ "version": 3 }), "version"),
        (json!({ "oidc": { "public": true } }), "oidc.public"),
        (
            json!({ "oidc": { "redirect_addresses": ["https://a.example.com", "https://a.example.com/_hallkeep/back"] } }),
            "oidc.redirect_addresses[1]",
        ),
    ] {
        let said = patch(body, None).await;
        assert_eq!((said.status, &said.json()["field"]), (422, &json!(field)));
    }
    // This one has a front check, and an app without one would be left with nowhere to go.
    api.post(APPS, wiki2(), &admin).await.good();
    let none = json!({ "oidc": { "redirect_addresses": [] } });
    let request = api.request(&Method::PATCH, &format!("{APPS}/notes"), &admin);
    let said = api.send(request.json(&none)).await;
    let field = json!("oidc.redirect_addresses");
    assert_eq!((said.status, &said.json()["field"]), (422, &field));
    let request = api.request(&Method::DELETE, &wiki, &admin);
    let said = api.send(request.header("if-match", etag(first + 1))).await;
    assert_eq!(said.problem(), "version_old");
    let gone = api
        .send(api.request(&Method::DELETE, &wiki, &admin))
        .await
        .good();
    assert_eq!(gone["title"], "Notes");
    let access = api
        .get("/api/v1/organizations/org-a/access", &admin)
        .await
        .good();
    assert_eq!(access["items"], json!([]));
}

/// PKCE is all that an app without a secret has to show that it is the one that asked.
#[tokio::test]
async fn an_app_without_a_secret_keeps_pkce() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let mut public = wiki2();
    public["name"] = json!("phone");
    public["oidc"]["public"] = json!(true);
    api.post(APPS, public, &admin).await.good();
    let without = json!({ "oidc": { "pkce_required": false } });
    let patch = async |app: &str, body: &Value| {
        let path = format!("{APPS}/{app}");
        api.send(api.request(&Method::PATCH, &path, &admin).json(body))
            .await
    };
    let said = patch("phone", &without).await;
    assert_eq!(
        (said.status, &said.json()["field"]),
        (422, &json!("oidc.pkce_required"))
    );
    let other = patch("phone", &json!({ "title": "Phone" })).await.good();
    assert_eq!(other["oidc"]["pkce_required"], true);
    // One with a secret may go without, for apps that cannot do it.
    let wiki = patch("wiki", &without).await.good();
    assert_eq!(wiki["oidc"]["pkce_required"], false);
}

#[tokio::test]
async fn the_same_request_creates_once() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let (admin, other) = (
        api.admin(a).await,
        api.key(a.organization, Role::Owner).await.1,
    );
    let send = async |path: &str, body: &Value, by: &As| {
        let request = api.request(&Method::POST, path, by).json(body);
        api.send(request.header("idempotency-key", "one")).await
    };
    let place = |route: &str| format!("/api/v1/organizations/org-a/{route}");
    // Twenty at once make one.
    let app = wiki2();
    let mut said = Vec::new();
    let mut running = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let request = api.request(&Method::POST, APPS, &admin).json(&app);
        running.spawn(request.header("idempotency-key", "one").send());
    }
    while let Some(done) = running.join_next().await {
        let answer = done.unwrap().unwrap();
        let replay = answer.headers().contains_key("idempotent-replay");
        said.push((
            answer.status().as_u16(),
            replay,
            answer.json::<Value>().await.unwrap(),
        ));
    }
    let now = said
        .iter()
        .filter(|(status, replay, _)| (*status, *replay) == (201, false));
    assert_eq!(now.count(), 1);
    let ids: BTreeSet<_> = said
        .iter()
        .map(|(_, _, app)| app["id"].to_string())
        .collect();
    assert_eq!(ids.len(), 1);
    for (status, _, app) in &said {
        assert_eq!(
            app["settings"]["client_secret"].is_null(),
            *status == 200,
            "{app}"
        );
    }

    let reused = send(APPS, &json!({ "name": "b" }), &admin).await;
    assert_eq!(reused.problem(), "request_wrong");
    let mut different = app.clone();
    different["title"] = json!("Other");
    let reused = send(APPS, &different, &admin).await;
    assert_eq!(
        (reused.status, reused.problem().as_str()),
        (409, "idempotency_key_reused")
    );
    let reused = send(&place("groups"), &json!({ "name": "notes" }), &admin).await;
    assert_eq!(reused.problem(), "idempotency_key_reused");
    // It is the caller's own.
    assert_eq!(send(APPS, &app, &other).await.problem(), "name_taken");
    let admin_b = api.admin(b).await;
    let theirs = send("/api/v1/organizations/org-b/apps", &app, &admin_b).await;
    assert_eq!(theirs.status, 201);

    let gone = api.request(&Method::DELETE, &format!("{APPS}/notes"), &admin);
    api.send(gone).await.good();
    assert_eq!(send(APPS, &app, &admin).await.problem(), "made_and_removed");
    api.fixture
        .database
        .run("UPDATE created_once SET expires_at = now() - interval '1 minute'")
        .await;
    assert_eq!(send(APPS, &app, &admin).await.status, 201);

    // A key that was lost on the way is not shown again.
    api.fixture.database.run("DELETE FROM created_once").await;
    let key = json!({ "agent": "deploy", "role": "auditor" });
    let first = send(&place("keys"), &key, &admin).await;
    assert_eq!(first.status, 201);
    let second = send(&place("keys"), &key, &admin).await;
    assert_eq!(
        (second.status, second.header("idempotent-replay")),
        (200, "true")
    );
    let (first, second) = (first.good(), second.good());
    assert_eq!(first["id"], second["id"]);
    assert!(second["secret"].is_null() && first["secret"].is_string());
    let wrong = api.request(&Method::POST, APPS, &admin).json(&app);
    let wrong = api.send(wrong.header("idempotency-key", "a b")).await;
    assert_eq!(wrong.json()["field"], "Idempotency-Key");
}

/// Refusal R19, for keys.
#[tokio::test]
async fn nobody_makes_or_ends_a_key_above_their_own_role() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let (_, admin) = api.key(a.organization, Role::Admin).await;
    let (owners, owner) = api.key(a.organization, Role::Owner).await;
    let keys = "/api/v1/organizations/org-a/keys";
    let make = async |body: Value, by: &As| api.post(keys, body, by).await;
    for body in [
        json!({ "agent": "new", "role": "owner" }),
        // The one that is there has it.
        json!({ "agent": "test-owner" }),
        json!({ "agent": "test-owner", "role": "owner" }),
    ] {
        let said = make(body.clone(), &admin).await;
        assert_eq!(
            (said.status, said.problem().as_str()),
            (403, "role_above_own")
        );
        assert_eq!(make(body, &owner).await.status, 201);
    }
    let end = api.request(&Method::DELETE, &format!("{keys}/{owners}"), &admin);
    assert_eq!(api.send(end).await.problem(), "role_above_own");
    let said = make(json!({ "agent": "test-owner", "role": "admin" }), &owner).await;
    assert_eq!(
        (said.status, said.problem().as_str()),
        (409, "agent_has_another_role")
    );
    let said = make(json!({ "agent": "nobody" }), &owner).await;
    assert_eq!(
        (said.status, said.problem().as_str()),
        (422, "agent_needs_role")
    );
    for wrong in ["member", "root", "Owner"] {
        let said = make(json!({ "agent": "new-2", "role": wrong }), &owner).await;
        assert_eq!((said.status, &said.json()["field"]), (422, &json!("role")));
    }
    for days in [json!(0), json!(366), json!("90"), json!(1.5)] {
        let said = make(
            json!({ "agent": "test-owner", "expires_in_days": days }),
            &owner,
        )
        .await;
        assert_eq!(said.json()["field"], "expires_in_days");
    }

    // One that was made opens the API, and is over at once when it is ended, also by itself.
    let made = make(
        json!({ "agent": "deploy", "role": "admin", "expires_in_days": 1 }),
        &admin,
    );
    let made = made.await.good();
    let deploy = As::Key(made["secret"].as_str().unwrap().to_owned());
    api.get(APPS, &deploy).await.good();
    let path = format!("{keys}/{}", made["id"].as_str().unwrap());
    let ended = api
        .send(api.request(&Method::DELETE, &path, &deploy))
        .await
        .good();
    assert_eq!(ended["state"], "ended");
    assert_eq!(api.get(APPS, &deploy).await.problem(), "key_ended");
    let again = api
        .send(api.request(&Method::DELETE, &path, &admin))
        .await
        .good();
    assert_eq!(again["ended_at"], ended["ended_at"]);
    // That is written down once, since the second time nothing happened.
    let log = "/api/v1/organizations/org-a/audit-log?kind=key_ended";
    let log = api.get(log, &admin).await.good();
    let told: Vec<_> = log["items"].as_array().unwrap().iter().collect();
    assert_eq!(told.len(), 1);
    assert_eq!(
        told[0]["sentence"],
        "deploy ended a key of the agent deploy."
    );
    let all = api.get(keys, &admin).await.good();
    let one = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|key| key["id"] == made["id"]);
    assert!(one.unwrap()["last_used_at"].is_string());
    assert!(!all.to_string().contains("hk_key_"));
}

/// Refusal R20: hundreds of keys would be a way to keep everyone else waiting.
#[tokio::test]
async fn an_agent_and_an_organization_have_only_so_many_keys() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let console = api.console(a.admin.person).await;
    let keys = "/api/v1/organizations/org-a/keys";
    let make = async |agent: &str| {
        let body = json!({ "agent": agent, "role": "admin" });
        api.post(keys, body, &console).await
    };
    let mut last = Value::Null;
    for _ in 0..10 {
        last = make("deploy").await.good();
    }
    let said = make("deploy").await;
    assert_eq!(
        (said.status, said.problem().as_str(), &said.json()["field"]),
        (409, "too_many_keys", &json!("agent"))
    );
    let path = format!("{keys}/{}", last["id"].as_str().unwrap());
    let end = api.request(&Method::DELETE, &path, &console);
    api.send(end).await.good();
    assert_eq!(make("deploy").await.status, 201);

    let fill = "INSERT INTO keys (id, organization_id, agent_id, hash, expires_at)
        SELECT gen_random_uuid(), organization_id, id, sha256(n::text::bytea), now() + interval '1 day'
        FROM agents, generate_series(1, 200) n WHERE name = 'deploy'";
    api.fixture.database.run(fill).await;
    let said = make("other").await;
    assert_eq!(
        (said.status, said.problem().as_str()),
        (409, "too_many_keys")
    );
    assert!(said.json()["field"].is_null());
}

#[tokio::test]
async fn access_is_given_to_one_and_names_what_is_not_there() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let admin = api.admin(a).await;
    let access = "/api/v1/organizations/org-a/access";
    let give = async |body: Value| api.post(access, body, &admin).await;
    api.post(APPS, wiki2(), &admin).await.good();
    let (robin, ended) = (a.member.membership, a.ended.membership);
    for (body, status, code, field) in [
        (
            json!({ "app": "nots", "group": "staff" }),
            404,
            "app_not_found",
            "app",
        ),
        (
            json!({ "app": "notes", "group": "stuff" }),
            404,
            "group_not_found",
            "group",
        ),
        (
            json!({ "app": "notes", "person": GroupId::new() }),
            404,
            "person_not_found",
            "person",
        ),
        // Someone who has left.
        (
            json!({ "app": "notes", "person": ended }),
            404,
            "person_not_found",
            "person",
        ),
        (
            json!({ "app": "notes", "person": "robin@example.com" }),
            422,
            "request_wrong",
            "person",
        ),
        (
            json!({ "app": "Notes!", "person": robin }),
            422,
            "request_wrong",
            "app",
        ),
        (json!({ "app": "notes" }), 422, "request_wrong", "group"),
        (
            json!({ "app": "notes", "person": robin, "group": "staff" }),
            422,
            "request_wrong",
            "group",
        ),
    ] {
        let said = give(body.clone()).await;
        assert_eq!(
            (said.status, said.problem().as_str()),
            (status, code),
            "{body}"
        );
        assert_eq!(said.json()["field"], field, "{body}");
    }
    let given = give(json!({ "app": "notes", "group": "staff" }))
        .await
        .good();
    assert_eq!(
        (&given["group"]["name"], &given["person"]),
        (&json!("staff"), &Value::Null)
    );
    let again = give(json!({ "app": "notes", "group": a.group })).await;
    assert_eq!(
        (again.status, again.problem().as_str()),
        (409, "already_has_access")
    );
    let person = give(json!({ "app": "notes", "person": robin }))
        .await
        .good();
    assert_eq!(
        (&person["person"]["name"], &person["group"]),
        (&json!("member"), &Value::Null)
    );
    let list = async |filter: &str| {
        let said = api.get(&format!("{access}?{filter}"), &admin).await.good();
        said["items"].as_array().unwrap().len()
    };
    assert_eq!(list("").await, 4);
    assert_eq!(list("app=notes").await, 2);
    assert_eq!(list("app=notes&group=staff").await, 1);
    assert_eq!(list(&format!("person={robin}")).await, 1);
    let path = format!("{access}/{}", given["id"].as_str().unwrap());
    // Only the answer to giving it says who lacks a name.
    let mut given = given;
    assert_eq!(
        given.as_object_mut().unwrap().remove("lacking_names"),
        Some(Value::Null)
    );
    let looked = given
        .as_object_mut()
        .unwrap()
        .remove("lacking_names_not_looked_up");
    assert_eq!(looked, Some(json!(false)));
    assert_eq!(
        api.send(api.request(&Method::DELETE, &path, &admin))
            .await
            .good(),
        given
    );
    let again = api.send(api.request(&Method::DELETE, &path, &admin)).await;
    assert_eq!(again.problem(), "access_not_found");
    assert_eq!(list("app=notes").await, 1);
}

#[tokio::test]
async fn a_group_has_members_and_a_list_goes_on_where_it_stopped() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let admin = api.admin(a).await;
    let members = "/api/v1/organizations/org-a/groups/staff/members";
    let ids = async |path: &str| -> Vec<String> {
        let said = api.get(path, &admin).await.good();
        let items = said["items"].as_array().unwrap().iter();
        items
            .map(|one| one["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let of = |id: &hallkeep_core::MembershipId| id.to_string();
    let (member, shared) = (of(&a.member.membership), of(&a.shared.membership));
    assert_eq!(ids(members).await, [member.clone(), shared.clone()]);
    let chief = of(&a.admin.membership);
    let added = api
        .post(members, json!({ "person": chief }), &admin)
        .await
        .good();
    assert_eq!(added["groups"][0]["name"], "staff");
    let again = api.post(members, json!({ "person": chief }), &admin).await;
    assert_eq!(
        (again.status, again.problem().as_str()),
        (409, "already_in_group")
    );
    let left = api
        .post(members, json!({ "person": a.ended.membership }), &admin)
        .await;
    assert_eq!(
        (left.problem().as_str(), &left.json()["field"]),
        ("person_not_found", &json!("person"))
    );

    let people = "/api/v1/organizations/org-a/people";
    let mut all = Vec::new();
    let mut after = String::new();
    loop {
        let page = api
            .get(&format!("{people}?limit=1{after}"), &admin)
            .await
            .good();
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        all.push(items[0]["id"].as_str().unwrap().to_owned());
        let Some(next) = page["next"].as_str() else {
            break;
        };
        after = format!("&after={next}");
        assert!(all.len() < 100, "the list never ends");
    }
    assert_eq!(all, [chief.clone(), member.clone(), shared]);
    assert_eq!(ids(&format!("{people}?ended=true")).await.len(), 4);
    assert_eq!(
        ids(&format!("{people}?address=MEMBER@example.com")).await,
        [member]
    );
    assert_eq!(ids(&format!("{people}?group=staff")).await.len(), 3);
    // A person is never shown by the id that other organizations could know them by.
    let everyone = api.get(&format!("{people}?ended=true"), &admin).await.text;
    for one in [&a.admin, &a.member, &a.shared, &a.ended] {
        assert!(!everyone.contains(&one.person.as_uuid().to_string()));
    }

    let one = format!("{members}/{chief}");
    let out = api
        .send(api.request(&Method::DELETE, &one, &admin))
        .await
        .good();
    assert_eq!(out["groups"], json!([]));
    let again = api.send(api.request(&Method::DELETE, &one, &admin)).await;
    assert_eq!(
        (again.status, again.problem().as_str()),
        (404, "not_in_group")
    );
}

/// Ticket 25b: who waits is found by the app and by the person, a yes that cannot be is told why at its field,
/// and the second answer finds nothing to answer.
#[tokio::test]
async fn whoever_asked_for_access_is_answered_once() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let admin = api.admin(a).await;
    let requests = "/api/v1/organizations/org-a/access-requests";
    api.post(APPS, wiki2(), &admin).await.good();
    // The admin asked as well, for the other app.
    let asked = format!(
        "DELETE FROM access_requests;
        INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, why,
            created_at, expires_at)
        SELECT uuidv7(), m.organization_id, p.id, m.id, m.person_id, 'For <b>June</b>', now(),
            now() + interval '30 days'
        FROM memberships m, apps p
        WHERE p.name = 'notes' AND m.id IN ('{}', '{}')",
        a.member.membership, a.admin.membership
    );
    api.fixture.database.run(asked).await;
    let list = async |filter: String| {
        let said = api.get(&format!("{requests}?{filter}"), &admin).await;
        said.good()["items"].as_array().unwrap().clone()
    };
    assert_eq!(list(String::new()).await.len(), 2);
    assert_eq!(list("app=notes".to_owned()).await.len(), 2);
    assert_eq!(list("app=wiki".to_owned()).await.len(), 0);
    let member = list(format!("person={}", a.member.membership)).await;
    let own = list(format!("app=notes&person={}", a.admin.membership)).await;
    assert_eq!((member.len(), own.len()), (1, 1));
    assert_eq!(member[0]["why"], "For <b>June</b>");
    // The fixture's people joined with addresses that nobody has shown to be theirs.
    let person = &member[0]["person"];
    assert_eq!(person["address"], "member@example.com");
    assert_eq!(
        (&person["address_is_verified"], &person["name_is_shared"]),
        (&json!(false), &json!(false))
    );
    for (filter, code) in [
        ("app=nots".to_owned(), "app_not_found"),
        (format!("person={}", GroupId::new()), "person_not_found"),
    ] {
        let said = api.get(&format!("{requests}?{filter}"), &admin).await;
        assert_eq!(said.problem(), code);
    }

    let path =
        |one: &Value, what: &str| format!("{requests}/{}/{what}", one["id"].as_str().unwrap());
    let group = json!({ "name": "nobody", "title": "Nobody" });
    api.post("/api/v1/organizations/org-a/groups", group, &admin)
        .await
        .good();
    let yes = path(&member[0], "accept");
    let no = path(&member[0], "decline");
    for (path, body, code, field, fix) in [
        (
            &yes,
            json!({ "group": "nobody" }),
            "not_in_group",
            None,
            "that they are in",
        ),
        (
            &yes,
            json!({ "group": "nots" }),
            "group_not_found",
            Some("group"),
            "",
        ),
        (
            &yes,
            json!({ "role": "nots" }),
            "role_not_found",
            Some("role"),
            "",
        ),
        (
            &no,
            json!({ "reason": "" }),
            "request_wrong",
            Some("reason"),
            "one line",
        ),
        (
            &no,
            json!({ "reason": "a\nb" }),
            "request_wrong",
            Some("reason"),
            "one line",
        ),
        (
            &no,
            json!({ "reason": "a".repeat(301) }),
            "request_wrong",
            Some("reason"),
            "one line",
        ),
    ] {
        let said = api.post(path, body.clone(), &admin).await;
        assert_eq!(said.problem(), code, "{body}");
        let said = said.json();
        assert_eq!(said["field"].as_str(), field, "{said}");
        assert!(said["fix"].as_str().unwrap().contains(fix), "{said}");
    }
    // Whoever asked has the right to answer, and not this one.
    let person = api.console(a.admin.person).await;
    for (what, body) in [("accept", json!({})), ("decline", json!({}))] {
        let said = api.post(&path(&own[0], what), body, &person).await;
        assert_eq!((said.status, said.problem().as_str()), (403, "own_request"));
    }
    assert_eq!(list(String::new()).await.len(), 2);

    let given = api.post(&yes, json!({}), &admin).await.good();
    assert_eq!(given["person"]["id"], a.member.membership.to_string());
    for path in [&yes, &no] {
        let again = api.post(path, json!({}), &admin).await;
        assert_eq!(again.problem(), "access_request_not_found");
    }
    let said = json!({ "reason": "The office does that." });
    let told = api.post(&path(&own[0], "decline"), said, &admin).await;
    assert_eq!(told.good(), own[0]);
    assert_eq!(list(String::new()).await.len(), 0);
}

/// Whoever adds what is there is told which it is.
#[tokio::test]
async fn a_group_that_is_there_already_is_named() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let groups = "/api/v1/organizations/org-a/groups";
    let made = json!({ "name": "night-shift", "title": "Night shift" });
    api.post(groups, made.clone(), &admin).await.good();
    let again = api.post(groups, made, &admin).await;
    assert_eq!(again.problem(), "name_taken");
    assert_eq!(again.json()["field"], "name");
    assert_eq!(
        again.json()["detail"],
        "There is a group called night-shift already."
    );
}

/// Nobody is called something that a reader does not see, by whichever field it is sent.
#[tokio::test]
async fn a_name_that_reads_like_another_is_not_taken() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let here = "/api/v1/organizations/org-a";
    let member = format!("{here}/people/{}", api.fixture.a.member.membership);
    let made = json!({ "name": "front", "title": "Front" });
    api.post(&format!("{here}/groups"), made, &admin)
        .await
        .good();
    for (path, field) in [
        (here.to_owned(), "title"),
        (format!("{here}/apps/wiki"), "title"),
        (format!("{here}/groups/front"), "title"),
        (member, "name"),
    ] {
        for bad in [
            "\u{202e}kraP miK",
            "Kim\u{2066} Park",
            "Kim\u{2028}Park",
            "\u{3164}",
        ] {
            let said = api.patch(&path, json!({ field: bad }), &admin).await;
            assert_eq!(said.problem(), "request_wrong", "{path} {bad:?}");
            assert_eq!(said.json()["field"], field);
        }
        for (sent, kept) in [
            ("Kim\u{200b}\u{a0}Park\u{200f}", "Kim Park"),
            ("علی\u{200c}رضا", "علی\u{200c}رضا"),
            ("דוד בן־גוריון", "דוד בן־גוריון"),
        ] {
            let said = api.patch(&path, json!({ field: sent }), &admin).await;
            assert_eq!(said.good()[field], kept, "{path}");
        }
    }
}

/// What stands in a database from before there was a rule for names is read without its marks, whatever the
/// question is, and nothing fails over it.
#[tokio::test]
async fn an_old_name_is_told_without_its_marks() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let mark = r#"SET session_replication_role = replica;
        DO $$ DECLARE one record; BEGIN
            FOR one IN SELECT c.table_name, c.column_name FROM information_schema.columns c
                JOIN information_schema.tables t USING (table_schema, table_name)
                WHERE c.table_schema = 'hallkeep' AND c.domain_name = 'title'
                    AND t.table_type = 'BASE TABLE'
            LOOP
                EXECUTE format('UPDATE hallkeep.%I SET %2$I = U&''\202E'' || %2$I || U&''\200B''
                    WHERE %2$I IS NOT NULL', one.table_name, one.column_name);
            END LOOP;
        END $$;
        UPDATE audit_log SET actor_name = U&'\202E' || actor_name;
        UPDATE audit_log SET details = replace(details::text, '"title": "', U&'"title": "\202E')::jsonb"#;
    let ids = api.ids(a).await;
    api.fixture.database.run(mark).await;
    let marked = "SELECT count(*) FROM apps WHERE title LIKE U&'\\202E%\\200B'";
    assert_ne!(api.fixture.database.value(marked).await, "0");
    let mut said = 0;
    for route in of_an_organization() {
        if route.method == Method::GET {
            let asked = asked(&route, &ids, "org-a");
            let admin = api.admin(a).await;
            let told = api.ask(&Method::GET, &asked, &admin).await;
            assert_eq!(told.status, 200, "{}: {}", route.id, told.text);
            assert!(
                !told.text.contains(['\u{202e}', '\u{200b}']),
                "{}: {}",
                route.id,
                told.text
            );
            said += 1;
        }
    }
    assert!(said > 20, "{said}");
}

/// What is typed is only ever looked for, and only among what the organization has (refusal R17).
#[tokio::test]
async fn people_groups_and_apps_are_found_by_what_they_are_called() {
    let api = Api::start().await;
    let admin = api.admin(&api.fixture.a).await;
    let group = json!({ "name": "front-desk", "title": "Réception 100%_ready" });
    api.post("/api/v1/organizations/org-a/groups", group, &admin)
        .await
        .good();
    let found = async |path: &str| -> Vec<String> {
        let path = format!("/api/v1/organizations/org-a/{path}");
        let said = api.get(&path, &admin).await.good();
        let items = said["items"].as_array().unwrap().iter();
        items
            .map(|one| one["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let desk = ["front-desk".to_owned()];
    for typed in [
        "FRONT",
        "desk%20front",
        "R%C3%89CEP",
        "100%25",
        "%25_",
        "k%20r",
    ] {
        assert_eq!(
            found(&format!("groups?search={typed}")).await,
            desk,
            "{typed}"
        );
    }
    for typed in ["front%20staff", "%25desk", "f_ont", "%27", "%5C", "org-b"] {
        let found = found(&format!("groups?search={typed}")).await;
        assert_eq!(found, [""; 0], "{typed}");
    }
    assert_eq!(found("apps?search=WIK").await, ["wiki"]);
    assert_eq!(found("apps?search=nothing").await, [""; 0]);
    let member = found("people?address=member@example.com").await;
    assert_eq!(found("people?search=MEMBER@example").await, member);
    let everyone = found("people").await;
    assert_eq!(found("people?search=example.com").await, everyone);
    let ended = "people?search=example.com&ended=true";
    assert_eq!(found(ended).await.len(), everyone.len() + 1);
}

#[tokio::test]
async fn the_log_says_who_did_what_and_can_be_searched() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let admin = api.admin(a).await;
    let console = api.console(a.admin.person).await;
    let app = api.post(APPS, wiki2(), &admin).await.good();
    let grant = json!({ "app": "notes", "group": "staff" });
    api.post("/api/v1/organizations/org-a/access", grant, &console)
        .await
        .good();
    let log = async |filter: &str| -> Vec<(String, String)> {
        let path = format!("/api/v1/organizations/org-a/audit-log?{filter}");
        let said = api.get(&path, &admin).await.good();
        let items = said["items"].as_array().unwrap().iter();
        items
            .map(|one| {
                let text = |name: &str| one[name].as_str().unwrap().to_owned();
                (text("kind"), text("sentence"))
            })
            .collect()
    };
    let given = "admin gave the group Staff access to the app notes.";
    let about = log(&format!("about={}", app["id"].as_str().unwrap())).await;
    let about: Vec<_> = about.iter().map(|(_, said)| said.as_str()).collect();
    assert_eq!(about, [given, "test-admin added the app notes."]);
    // Given twice, what names both, and an entry that names one of them alone is not there.
    let (notes, staff) = (app["id"].as_str().unwrap(), a.group);
    for both in [
        format!("about={notes}&about={staff}"),
        format!("about={staff}&about={notes}&kind=access_given"),
    ] {
        let both = log(&both).await;
        assert_eq!(both, [("access_given".to_owned(), given.to_owned())]);
    }
    assert_eq!(log(&format!("about={notes}&about={notes}")).await.len(), 2);
    assert_eq!(
        log(&format!("about={notes}&about={}", a.admin.membership)).await,
        []
    );
    for (wrong, field) in [
        ("about=notes".to_owned(), "about"),
        (format!("about={notes}&about=staff"), "about[1]"),
        (
            format!("about={notes}&about={staff}&about={notes}"),
            "about",
        ),
    ] {
        let path = format!("/api/v1/organizations/org-a/audit-log?{wrong}");
        let said = api.get(&path, &admin).await;
        assert_eq!(said.status, 422, "{wrong}");
        assert_eq!(said.json()["faults"][0]["field"], field, "{wrong}");
    }
    assert_eq!(log("kind=access_given").await.len(), 1);
    let by = log(&format!("actor={}", a.admin.membership)).await;
    assert_eq!(by[0].1, given);
    let made = log("kind=key_made").await;
    assert_eq!(
        made[0].1,
        "Whoever runs Hallkeep made a key for the agent test-admin."
    );
    assert_eq!(log("until=2020-01-01T00:00:00Z").await, []);
    assert!(!log("from=2020-01-01T00:00:00Z").await.is_empty());

    let of = |organization: OrganizationId, reference: &str| {
        format!(
            "INSERT INTO audit_log (id, organization_id, kind, actor, reference, details)
            VALUES (gen_random_uuid(), '{organization}', 'app_refused', 'person', '{reference}', '{{}}');"
        )
    };
    let told = [
        of(a.organization, "7KQ1-M0XD"),
        of(api.fixture.b.organization, "8KQ1-M0XD"),
    ];
    api.fixture.database.run(told.concat()).await;
    for typed in ["7KQ1-M0XD", "7kql-moxd", "7kq1m0xd"] {
        assert_eq!(log(&format!("reference={typed}")).await.len(), 1, "{typed}");
    }
    assert_eq!(log("reference=8KQ1-M0XD").await, []);
}

#[tokio::test]
async fn everyone_is_told_who_they_are_and_what_they_may_do() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let me = async |by: &As| api.get("/api/v1/me", by).await.good();
    let agent = me(&api.admin(a).await).await;
    assert_eq!(agent["kind"], "agent");
    assert_eq!(agent["organizations"][0]["caller_name"], "test-admin");
    let may = agent["organizations"][0]["permissions"].as_array().unwrap();
    assert!(may.contains(&json!("manage_apps")));
    // They belong to both, and each knows them by another id.
    let shared = me(&api.console(api.fixture.shared).await).await;
    assert_eq!(shared["kind"], "person");
    let places = shared["organizations"].as_array().unwrap();
    let ids: Vec<_> = places.iter().map(|one| &one["caller_id"]).collect();
    assert_eq!(
        ids,
        [&json!(a.shared.membership), &json!(b.shared.membership)]
    );
    assert_eq!(places[0]["notes"][0]["code"], "not_permitted");
    let person = api.fixture.shared.as_uuid().to_string();
    assert!(!shared.to_string().contains(&person));

    // Whether an address is theirs is asked of the one that each organization shows, as apps are told it.
    assert_eq!(
        agent["organizations"][0]["address_is_verified"],
        Value::Null
    );
    let console = api.console(api.fixture.shared).await;
    let verified = async || {
        let places = me(&console).await["organizations"].clone();
        [0, 1].map(|n| places[n]["address_is_verified"].as_bool().unwrap())
    };
    let shows = async |side: &Side, address: &str, is_said: bool| {
        let sql = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET address = '{address}', address_said = {is_said} WHERE id = '{}'",
            side.shared.membership
        );
        api.fixture.database.run(sql).await;
    };
    let known = format!(
        "DELETE FROM person_emails WHERE person_id = '{person}';
        INSERT INTO person_emails (id, person_id, address, verified_at) VALUES
            (gen_random_uuid(), '{person}', 'Mine@example.com', now()),
            (gen_random_uuid(), '{person}', 'typed@example.com', NULL)"
    );
    api.fixture.database.run(known).await;
    shows(a, "mine@example.com", true).await;
    shows(b, "typed@example.com", true).await;
    assert_eq!(verified().await, [true, false]);
    // Nor of one that they have not said to be theirs: whoever runs an outside login can come in as them.
    shows(a, "mine@example.com", false).await;
    assert_eq!(verified().await, [false, false]);
    // One that is verified for somebody else.
    let theirs = format!(
        "INSERT INTO person_emails (id, person_id, address, verified_at) VALUES
            (gen_random_uuid(), '{}', 'theirs@example.com', now())",
        a.admin.person.as_uuid()
    );
    api.fixture.database.run(theirs).await;
    shows(a, "theirs@example.com", true).await;
    shows(b, "mine@example.com", true).await;
    assert_eq!(verified().await, [false, true]);

    // One passkey and nothing else: without its device they are out. A password is another way.
    assert_eq!(agent["only_one_passkey"], json!(false));
    assert_eq!(me(&console).await["only_one_passkey"], json!(false));
    let alone = format!("DELETE FROM passwords WHERE person_id = '{person}'");
    api.fixture.database.run(alone).await;
    assert_eq!(me(&console).await["only_one_passkey"], json!(true));

    // An organization that asks for more than they have proven.
    let rules = "UPDATE organizations SET rules = '{\"methods\": [\"outside_login\"]}' WHERE name = 'org-a'";
    api.fixture.database.run(rules).await;
    let console = api.console(a.admin.person).await;
    let held = me(&console).await["organizations"][0].clone();
    let refused = api.get(APPS, &console).await;
    assert_eq!(held["role"], Value::Null, "{held}");
    assert_eq!(held["address_is_verified"], Value::Null);
    assert_eq!(held["notes"][0]["code"], refused.problem());
    assert_eq!(refused.status, 403);
}

#[tokio::test]
async fn a_caller_who_asks_too_much_is_told_to_wait_and_others_are_not() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let (one, other) = (api.admin(a).await, api.admin(a).await);
    api.get("/api/v1/me", &one).await.good();
    // All that they may ask at once, and that in a minute: on a slow machine each tenth of a second
    // would give them another one before it is asked for.
    let As::Key(key) = &one else {
        panic!("an admin has a key");
    };
    let hash = TokenHash::of_presented(TokenKind::Key, key).unwrap();
    let in_a_minute = OffsetDateTime::now_utc() + Duration::MINUTE;
    let mut asked = 0;
    while api
        .fixture
        .store
        .may_ask(*hash.as_bytes(), in_a_minute)
        .await
        == Ok(MayTry::Now)
    {
        asked += 1;
        assert!(asked <= ASKS.at_once, "one key may ask for ever");
    }
    assert_eq!(asked, ASKS.at_once);
    let held = api.get("/api/v1/me", &one).await;
    assert_eq!(held.problem(), "too_many_requests");
    assert_eq!(held.status, 429);
    let wait: u64 = held.header("retry-after").parse().unwrap();
    assert!((1..=61).contains(&wait), "{wait}");
    api.get("/api/v1/me", &other).await.good();
}

/// Postgres stops each of these for taking too long. What can be made less is said, and only that.
#[tokio::test]
async fn what_takes_too_long_is_told_with_what_this_question_can_leave_out() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let by = api.admin(a).await;
    let slow = ["audit_log", "groups", "passwords"].map(|table| {
        format!(
            "CREATE POLICY slow ON {table} AS RESTRICTIVE
                USING ((SELECT count(*) FROM pg_sleep(20)) = 1);"
        )
    });
    // Of whoever joined lately nothing is asked.
    let long_ago = "UPDATE memberships SET created_at = now() - interval '30 days';";
    let slow = slow.concat() + long_ago;
    api.fixture.database.run(slow).await;
    let of = |path| format!("/api/v1/organizations/{}{path}", a.organization);
    let (log, groups, export, touches) = (
        of("/audit-log"),
        of("/groups"),
        of("/audit-log/export"),
        of("/rules/touches"),
    );
    let rules = json!({ "second_step": true });
    let (log, groups, export, touches) = tokio::join!(
        api.get(&log, &by),
        api.get(&groups, &by),
        api.get(&export, &by),
        api.post(&touches, rules, &by),
    );
    for (said, less) in [
        (
            log,
            "Ask for less at once: a shorter time, with \"from\" and \"until\", or a smaller \"limit\". If that does not help, tell whoever runs Hallkeep.",
        ),
        (
            groups,
            "Ask for less at once: a smaller \"limit\". If that does not help, tell whoever runs Hallkeep.",
        ),
        (
            export,
            "Ask for less at once: a shorter time, with \"from\" and \"until\". If that does not help, tell whoever runs Hallkeep.",
        ),
        (
            touches,
            "Try again in a moment. If it goes on, tell whoever runs Hallkeep.",
        ),
    ] {
        assert_eq!(
            (said.status, said.problem().as_str()),
            (422, "too_much_to_read"),
            "{}",
            said.text
        );
        assert_eq!(said.json()["fix"], less);
    }
}

#[tokio::test]
async fn before_setup_the_api_says_so() {
    let api = Api::start().await;
    // Also the log, which nothing empties while its rules hold.
    let empties = "SET session_replication_role = replica; TRUNCATE issuers CASCADE";
    api.fixture.database.run(empties).await;
    let said = api.get("/api/v1/me", &As::Nobody).await;
    assert_eq!((said.status, said.problem().as_str()), (503, "not_set_up"));
}

/// Whoever runs one organization's outside login can come in there as anyone it has, and must not
/// find out where else that person belongs.
#[tokio::test]
async fn an_outside_login_opens_nothing_of_other_organizations() {
    let api = Api::start().await;
    let (a, shared) = (&api.fixture.a, api.fixture.shared);
    api.fixture
        .database
        .run(r#"UPDATE organizations SET rules = '{"methods":["outside_login","passkey"]}'"#)
        .await;
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let by = SignedInBy::OutsideLogin(a.outside);
    let hash = *token.hash().as_bytes();
    let started = api
        .fixture
        .store
        .start_session(shared, by, hash, OffsetDateTime::now_utc());
    started.await.unwrap().unwrap();
    let console = As::Console(token.expose().to_owned(), Some(ISSUER));
    let me = api.get("/api/v1/me", &console).await.good();
    let organizations = me["organizations"].as_array().unwrap();
    assert_eq!(organizations.len(), 1, "{me}");
    assert_eq!(organizations[0]["name"], "org-a");
    let said = |name: &str| {
        let path = format!("/api/v1/organizations/{name}/apps");
        let (api, console) = (&api, &console);
        async move {
            let mut said = api.get(&path, console).await.json();
            said["reference"] = Value::Null;
            said
        }
    };
    assert_eq!(said("org-a").await["code"], "not_permitted");
    assert_eq!(said("org-b").await, said("org-c").await);
}

/// How many an outside login let in is for whoever may ask for that, and not for whoever only reads what waits.
#[tokio::test]
async fn a_reader_of_a_removal_is_not_told_how_many_came_by_the_login() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let off = "DELETE FROM customer_logins; UPDATE outside_logins SET disabled_at = now()";
    api.fixture.database.run(off).await;
    let asker = api.key(a.organization, Role::Admin).await.1;
    let login = format!("{HERE}/outside-logins/{}", a.outside.id);
    let asked = api.delete(&login, &asker).await;
    let asked = asked.json()["approval"]["id"].as_str().unwrap().to_owned();
    let asked = format!("{HERE}/approvals/{asked}");
    let admin = api.console(a.admin.person).await;
    let said = api.get(&asked, &admin).await.good();
    assert!(said.to_string().contains("connected to it"), "{said}");
    let auditor = api.key(a.organization, Role::Auditor).await.1;
    let said = api.get(&asked, &auditor).await.good();
    assert!(!said.to_string().contains("connected to it"), "{said}");
}

/// Where the organization of side A is.
const HERE: &str = "/api/v1/organizations/org-a";

impl Api {
    async fn patch(&self, path: &str, body: Value, by: &As) -> Said {
        self.send(self.request(&Method::PATCH, path, by).json(&body))
            .await
    }

    async fn delete(&self, path: &str, by: &As) -> Said {
        self.send(self.request(&Method::DELETE, path, by)).await
    }

    /// Someone signed in on the console, in this way and just now.
    async fn signed_in(&self, person: PersonId, how: SignedInBy) -> As {
        let token = RandomToken::new(TokenKind::Session).unwrap();
        let hash = *token.hash().as_bytes();
        let now = OffsetDateTime::now_utc();
        let started = self.fixture.store.start_session(person, how, hash, now);
        started.await.unwrap().unwrap();
        As::Console(token.expose().to_owned(), Some(ISSUER))
    }

    async fn make_owner(&self, side: &Side, membership: &hallkeep_core::MembershipId) {
        let sql = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{membership}', '{}')",
            side.organization,
            side.roles.owner.as_uuid()
        );
        self.fixture.database.run(sql).await;
    }

    /// Rules that nobody can meet too, as an organization can have them from before they were
    /// refused.
    async fn break_rules(&self, side: &Side, rules: &str) {
        let sql = format!(
            "DO $$ DECLARE rule text; BEGIN
                SELECT pg_get_constraintdef(oid) INTO rule FROM pg_constraint
                    WHERE conname = 'rules_can_be_met';
                ALTER TABLE organizations DROP CONSTRAINT rules_can_be_met;
                UPDATE organizations SET rules = '{rules}' WHERE id = '{}';
                EXECUTE 'ALTER TABLE organizations ADD CONSTRAINT rules_can_be_met ' || rule;
            END $$",
            side.organization
        );
        self.fixture.database.run(sql).await;
    }

    /// So many entries more in the log of one side, longer than most are.
    async fn fill_log(&self, side: &Side, count: u32) {
        let sql = format!(
            "INSERT INTO audit_log (id, organization_id, kind, actor, details)
            SELECT gen_random_uuid(), '{}', 'group_added', 'system', jsonb_build_object('group',
                jsonb_build_object('id', gen_random_uuid(), 'name', 'g', 'title', repeat('x', 180)))
            FROM generate_series(1, {count})",
            side.organization
        );
        self.fixture.database.run(sql).await;
    }

    /// The newest sentence in the log of side A.
    async fn newest(&self, by: &As) -> String {
        let log = self.get(&format!("{HERE}/audit-log?limit=1"), by).await;
        let log = log.good();
        log["items"][0]["sentence"].as_str().unwrap().to_owned()
    }
}

/// Refusal R19, for people. Every pair of roles is gone through in the store's own test.
#[tokio::test]
async fn nobody_gives_or_takes_a_role_above_their_own() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    api.make_owner(a, &a.shared.membership).await;
    let admin = api.console(a.admin.person).await;
    let owner = api.console(a.shared.person).await;
    let roles = |of: &hallkeep_core::MembershipId| format!("{HERE}/people/{of}/roles");
    let (own, member, chief) = (
        roles(&a.admin.membership),
        roles(&a.member.membership),
        roles(&a.shared.membership),
    );
    let role = |role: &str| json!({ "role": role });
    let refused = |said: &Said, status: u16, code: &str| {
        assert_eq!((said.status, said.problem().as_str()), (status, code));
    };
    // To themselves, to another, and to and from someone above them.
    for path in [&own, &member] {
        let said = api.post(path, role("owner"), &admin).await;
        refused(&said, 403, "role_above_own");
    }
    refused(
        &api.post(&chief, role("helper"), &admin).await,
        403,
        "role_above_own",
    );
    refused(
        &api.delete(&format!("{chief}/owner"), &admin).await,
        403,
        "role_above_own",
    );
    refused(
        &api.delete(&format!("{chief}/owner"), &owner).await,
        409,
        "last_owner",
    );

    let given = api.post(&member, role("helper"), &admin).await.good();
    assert_eq!(given["roles"], json!(["member", "helper"]));
    assert_eq!(
        api.newest(&admin).await,
        "admin gave member the role helper."
    );
    refused(
        &api.post(&member, role("helper"), &admin).await,
        409,
        "already_has_role",
    );
    let taken = api.delete(&format!("{member}/helper"), &admin).await.good();
    assert_eq!(taken["roles"], json!(["member"]));
    for none in ["helper", "boss", "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"] {
        let said = api.delete(&format!("{member}/{none}"), &admin).await;
        refused(&said, 404, "role_not_held");
    }
    let said = api.post(&member, role("boss"), &admin).await;
    refused(&said, 422, "request_wrong");
    let fix = said.json()["fix"].as_str().unwrap().to_owned();
    assert!(
        fix.contains("member, auditor, helper, admin, owner"),
        "{fix}"
    );
}

/// Refusal R19: a key does no more than whoever made it may do at that moment, so nobody keeps in a
/// key what was taken from them.
#[tokio::test]
async fn a_key_never_does_more_than_its_maker_may_now() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    api.make_owner(a, &a.shared.membership).await;
    api.make_owner(a, &a.admin.membership).await;
    let (maker, other) = (
        api.console(a.admin.person).await,
        api.console(a.shared.person).await,
    );
    let (_, machine) = api.key(a.organization, Role::Owner).await;
    let keys = format!("{HERE}/keys");
    let make = async |agent: &str, role: &str, by: &As| {
        let body = json!({ "agent": agent, "role": role });
        let made = api.post(&keys, body, by).await.good();
        let secret = As::Key(made["secret"].as_str().unwrap().to_owned());
        (made["id"].clone(), secret)
    };
    let (mine_id, mine) = make("mine", "owner", &maker).await;
    // A key that a key made stands on the same person's word.
    let (next_id, next) = make("next", "owner", &mine).await;
    let (_, reader) = make("reader", "auditor", &mine).await;
    let (_, others) = make("others", "owner", &other).await;

    let of = |one: &hallkeep_core::MembershipId| format!("{HERE}/people/{one}/roles");
    let (own, member) = (of(&a.admin.membership), of(&a.member.membership));
    let owner = json!({ "role": "owner" });
    let lost = |said: &Value| {
        let mut keys: Vec<_> = said["keys"].as_array().unwrap().clone();
        keys.sort_by_key(|key| key["agent"]["name"].to_string());
        keys
    };

    // An admin still, and their keys are no more than that.
    let taken = api.delete(&format!("{own}/owner"), &other).await.good();
    let less = lost(&taken);
    assert_eq!(less.len(), 2, "{taken}");
    for (key, (id, name)) in less.iter().zip([(&mine_id, "mine"), (&next_id, "next")]) {
        assert_eq!((&key["id"], &key["agent"]["name"]), (id, &json!(name)));
        assert_eq!(key["role"], "admin");
    }
    for key in [&mine, &next] {
        for path in [&own, &member] {
            let said = api.post(path, owner.clone(), key).await;
            assert_eq!(
                (said.status, said.problem().as_str()),
                (403, "role_above_own")
            );
        }
        let me = api.get("/api/v1/me", key).await.good();
        assert_eq!(me["organizations"][0]["role"], "admin", "{me}");
    }
    let said = api.post(&member, json!({ "role": "helper" }), &mine).await;
    said.good();

    // No role is left, so the keys may nothing, not even read.
    let taken = api.delete(&format!("{own}/admin"), &other).await.good();
    let less = lost(&taken);
    assert_eq!(less.len(), 3, "{taken}");
    assert!(less.iter().all(|key| key["role"] == "member"), "{taken}");
    for key in [&mine, &next, &reader] {
        for path in [&own, &member] {
            let said = api.post(path, owner.clone(), key).await;
            assert_eq!(
                (said.status, said.problem().as_str()),
                (403, "not_permitted")
            );
        }
        assert_eq!(api.get(APPS, key).await.problem(), "not_permitted");
    }

    // Their role is given again, and the keys do as much as before.
    api.post(&own, json!({ "role": "auditor" }), &other)
        .await
        .good();
    for key in [&mine, &next, &reader] {
        api.get(APPS, key).await.good();
    }

    // Whoever is disabled, or has left, has no key that does anything.
    let person = a.admin.person.as_uuid();
    let disabled = |at: &str| format!("UPDATE people SET disabled_at = {at} WHERE id = '{person}'");
    api.fixture.database.run(disabled("now()")).await;
    let refused = async || {
        let mut fixes = Vec::new();
        for key in [&mine, &next, &reader] {
            let asked = [
                api.get(APPS, key).await,
                api.get("/api/v1/me", key).await,
                api.post(&member, owner.clone(), key).await,
            ];
            for said in asked {
                assert_eq!(
                    (said.status, said.problem().as_str()),
                    (401, "key_maker_gone")
                );
                fixes.push(said.json()["fix"].as_str().unwrap().to_owned());
            }
        }
        fixes
    };
    assert!(refused().await[0].contains("Someone else"));
    api.fixture.database.run(disabled("NULL")).await;
    api.get(APPS, &reader).await.good();
    let by = Acting::operator(a.organization);
    let ended = keys_after_ending(&api.fixture.store, &by, a.admin.membership).await;
    assert_eq!(ended.unwrap().len(), 3);
    refused().await;

    // Nobody else's key lost anything: another owner's, and one that was made at the machine.
    for key in [&others, &machine] {
        let said = api.post(&member, owner.clone(), key).await.good();
        assert!(said["roles"].as_array().unwrap().contains(&json!("owner")));
        api.delete(&format!("{member}/owner"), key).await.good();
    }
}

/// Rules that would leave nobody to mend them are refused, with what to do about it (refusal R21).
#[tokio::test]
async fn sign_in_rules_that_shut_people_out_are_refused_with_the_way_to_do_it() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    api.make_owner(a, &a.shared.membership).await;
    let agent = api.admin(a).await;
    let rules = format!("{HERE}/rules");
    let before = api.get(&rules, &agent).await;
    assert_eq!(before.header("etag"), "\"1\"");
    let before = before.good();
    assert_eq!(before["notes"], json!([]));
    let by_password = api.signed_in(a.admin.person, SignedInBy::Password).await;
    // What is there wants a second step beside a password.
    let looser = json!({ "methods": ["passkey", "password"], "second_step": false });
    let now = api.patch(&rules, looser, &agent).await;
    assert_eq!(now.header("etag"), "\"2\"");
    let now = now.good();
    for (by, body, status, code, field) in [
        (
            &agent,
            json!({ "methods": [] }),
            422,
            "rules_nobody_meets",
            json!("methods"),
        ),
        (
            &agent,
            json!({ "idle_minutes": 0 }),
            422,
            "rules_nobody_meets",
            json!("idle_minutes"),
        ),
        (
            &agent,
            json!({ "longest_hours": 0 }),
            422,
            "rules_nobody_meets",
            json!("longest_hours"),
        ),
        (
            &by_password,
            json!({ "methods": ["passkey"] }),
            409,
            "rules_shut_out_maker",
            Value::Null,
        ),
        (
            &by_password,
            json!({ "second_step": true }),
            409,
            "rules_shut_out_maker",
            Value::Null,
        ),
        // No owner has one that counts.
        (
            &agent,
            json!({ "methods": ["outside_login"] }),
            403,
            "only_outside_by_owner",
            Value::Null,
        ),
        (
            &agent,
            json!({ "methods": ["passkeys"] }),
            422,
            "request_wrong",
            json!("methods[0]"),
        ),
        (
            &agent,
            json!({ "idle_minutes": 44641 }),
            422,
            "request_wrong",
            json!("idle_minutes"),
        ),
        (
            &agent,
            json!({ "longest_hours": "24" }),
            422,
            "request_wrong",
            json!("longest_hours"),
        ),
        (
            &agent,
            json!({ "second_step": null }),
            422,
            "request_wrong",
            json!("second_step"),
        ),
    ] {
        let said = api.patch(&rules, body.clone(), by).await;
        assert_eq!(
            (said.status, said.problem().as_str()),
            (status, code),
            "{body}: {}",
            said.text
        );
        let said = said.json();
        assert_eq!(said["field"], field, "{body}");
        assert!(!said["fix"].as_str().unwrap().contains('{'), "{said}");
    }
    assert_eq!(api.get(&rules, &agent).await.good(), now);

    // What the fix says to do works.
    let by_passkey = api.console(a.admin.person).await;
    let done = api
        .patch(&rules, json!({ "methods": ["passkey"] }), &by_passkey)
        .await;
    assert_eq!(done.good()["methods"], json!(["passkey"]));
    // It counts at once, for those who are signed in too.
    let said = api.get(APPS, &by_password).await;
    assert_eq!(said.status, 403);
    assert!(
        api.newest(&agent)
            .await
            .starts_with("admin changed methods of")
    );
}

/// ADR 0007: rules that are broken already shut everyone out, and an agent's key still mends them.
#[tokio::test]
async fn broken_rules_are_told_and_come_before_any_other_setting() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let rules = format!("{HERE}/rules");
    let whole = json!({
        "methods": ["passkey"], "second_step": true, "idle_minutes": 60, "longest_hours": 12,
    });
    for (stored, note, part) in [
        (
            r#"{"idle_minutes": 0}"#,
            "rules_nobody_meets",
            Some(json!({ "idle_minutes": 60 })),
        ),
        (r#"{"methods": "all"}"#, "rules_unreadable", None),
        (r#"{"later": 1}"#, "rules_unreadable", None),
    ] {
        api.break_rules(a, stored).await;
        let shown = api.get(&rules, &agent).await.good();
        assert_eq!(shown["notes"][0]["code"], note, "{shown}");
        let title = json!({ "title": stored });
        let mended = if let Some(part) = part {
            // The database takes no change of a row that breaks what it asks of every row.
            let said = api.patch(HERE, title.clone(), &agent).await;
            assert_eq!((said.status, said.problem().as_str()), (409, "rules_first"));
            api.patch(&rules, part, &agent).await
        } else {
            let part = api
                .patch(&rules, json!({ "idle_minutes": 60 }), &agent)
                .await;
            assert_eq!(
                (part.status, part.problem().as_str()),
                (409, "rules_unreadable")
            );
            api.patch(&rules, whole.clone(), &agent).await
        };
        assert_eq!(mended.good()["notes"], json!([]));
        api.patch(HERE, title, &agent).await.good();
    }
}

#[tokio::test]
async fn an_organization_is_changed_by_its_version_and_keeps_its_log_for_so_long() {
    let api = Api::start().await;
    let agent = api.admin(&api.fixture.a).await;
    let before = api.get(HERE, &agent).await;
    assert_eq!(before.header("etag"), "\"1\"");
    assert_eq!(before.good()["audit_kept_days"], 365);
    let change = json!({ "title": "Northwind", "audit_kept_days": 30 });
    let old = api.request(&Method::PATCH, HERE, &agent).json(&change);
    let old = api.send(old.header("if-match", "\"2\"")).await;
    assert_eq!(old.problem(), "version_old");
    // What is older would be gone for good, so it takes an owner. More days do not.
    let shorter = api.patch(HERE, change.clone(), &agent).await;
    assert_eq!(
        (shorter.status, shorter.problem().as_str()),
        (403, "log_shortened_by_owner")
    );
    let (_, owner) = api.key(api.fixture.a.organization, Role::Owner).await;
    let done = api.patch(HERE, change, &owner).await;
    assert_eq!(done.header("etag"), "\"2\"");
    assert_eq!(done.good()["audit_kept_days"], 30);
    let said = api.newest(&agent).await;
    assert!(
        said.contains("title") && said.contains("audit_kept_days"),
        "{said}"
    );
    for (body, status, code, field) in [
        (json!({ "name": "org-b" }), 409, "name_taken", "name"),
        (
            json!({ "audit_kept_days": 29 }),
            422,
            "request_wrong",
            "audit_kept_days",
        ),
        (
            json!({ "audit_kept_days": 3661 }),
            422,
            "request_wrong",
            "audit_kept_days",
        ),
        (json!({ "title": "" }), 422, "request_wrong", "title"),
        (json!({ "rules": {} }), 422, "request_wrong", "rules"),
    ] {
        let said = api.patch(HERE, body.clone(), &agent).await;
        assert_eq!(
            (said.status, said.problem().as_str(), &said.json()["field"]),
            (status, code, &json!(field)),
            "{body}"
        );
    }
    let longer = api.patch(HERE, json!({ "audit_kept_days": 31 }), &agent);
    assert_eq!(longer.await.good()["audit_kept_days"], 31);
    // By its new name from then on, and the old one is nobody's.
    let renamed = api.patch(HERE, json!({ "name": "north" }), &agent).await;
    assert_eq!(renamed.good()["name"], "north");
    api.get("/api/v1/organizations/north/apps", &agent)
        .await
        .good();
    assert_eq!(
        api.get(APPS, &agent).await.problem(),
        "organization_not_found"
    );
}

#[tokio::test]
async fn a_group_is_changed_and_has_an_outside_id_of_its_own() {
    let api = Api::start().await;
    let agent = api.admin(&api.fixture.a).await;
    let groups = format!("{HERE}/groups");
    let new = json!({ "name": "sales", "external_id": "s-1" });
    let sales = api.post(&groups, new, &agent).await;
    assert_eq!(sales.good()["external_id"], "s-1");
    let staff = format!("{groups}/staff");
    let first = version(&api.get(&staff, &agent).await);
    for (body, code, field) in [
        (
            json!({ "external_id": "s-1" }),
            "external_id_taken",
            "external_id",
        ),
        (json!({ "name": "sales" }), "name_taken", "name"),
    ] {
        let said = api.patch(&staff, body, &agent).await;
        assert_eq!((said.status, said.problem().as_str()), (409, code));
        assert_eq!(said.json()["field"], field);
    }
    let again = json!({ "name": "more", "external_id": "s-1" });
    let again = api.post(&groups, again, &agent).await;
    assert_eq!(again.problem(), "external_id_taken");
    let change = json!({ "name": "everyone", "external_id": null });
    let old = api.request(&Method::PATCH, &staff, &agent).json(&change);
    let old = api.send(old.header("if-match", "\"7\"")).await;
    assert_eq!(old.problem(), "version_old");
    let done = api.patch(&staff, change, &agent).await;
    assert_eq!(done.header("etag"), etag(first + 1));
    assert_eq!(done.good()["external_id"], Value::Null);
    // The access that it has stays.
    let access = api
        .get(&format!("{HERE}/access?group=everyone"), &agent)
        .await;
    assert_eq!(access.good()["items"].as_array().unwrap().len(), 1);
}

/// For whoever wants to know what each group opens, without reading what thousands of people were given.
#[tokio::test]
async fn what_was_given_to_groups_is_a_list_of_its_own() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let access = format!("{HERE}/access");
    let body = json!({ "app": "wiki", "person": a.member.membership });
    assert_eq!(api.post(&access, body, &agent).await.status, 201);
    let sales = json!({ "name": "sales", "title": "Sales" });
    let groups = format!("{HERE}/groups");
    assert_eq!(api.post(&groups, sales, &agent).await.status, 201);
    let body = json!({ "app": "wiki", "group": "sales" });
    assert_eq!(api.post(&access, body, &agent).await.status, 201);
    // To whom, each a person or a group, and whether the app is on. Two pages of one each at least.
    let list = async |narrowed: &str| {
        let (mut all, mut after) = (Vec::new(), String::new());
        loop {
            let path = format!("{access}?limit=1{narrowed}{after}");
            let page = api.get(&path, &agent).await.good();
            for one in page["items"].as_array().unwrap() {
                let to = if one["group"].is_null() {
                    "person"
                } else {
                    "group"
                };
                all.push((to, one["app_enabled"].as_bool().unwrap()));
            }
            let Some(next) = page["next"].as_str() else {
                return all;
            };
            after = format!("&after={next}");
        }
    };
    let all = list("").await;
    for to in ["person", "group"] {
        let of_them: Vec<_> = all.iter().filter(|one| one.0 == to).copied().collect();
        assert!(!of_them.is_empty());
        assert_eq!(list(&format!("&given_to={to}")).await, of_them);
    }
    assert!(list("&given_to=group").await.len() > 1);
    assert_eq!(list("&given_to=group&group=sales").await, [("group", true)]);
    let person = format!("&given_to=person&person={}", a.member.membership);
    assert!(!list(&person).await.is_empty());
    let both = format!("{access}?given_to=person&group=sales");
    let both = api.get(&both, &agent).await;
    assert_eq!(both.status, 422, "{}", both.text);
    assert!(both.text.contains("leaves out all that"), "{}", both.text);

    // What is turned off opens nothing, and what was removed is not there.
    let off = json!({ "enabled": false });
    let off = api.patch(&format!("{APPS}/wiki"), off, &agent).await;
    assert_eq!(off.status, 200, "{}", off.text);
    assert_eq!(
        list("&given_to=group&group=sales").await,
        [("group", false)]
    );
    let wiki = format!("{APPS}/wiki");
    let gone = api.send(api.request(&Method::DELETE, &wiki, &agent)).await;
    assert_eq!(gone.status, 200, "{}", gone.text);
    assert_eq!(list("&group=sales").await, []);
}

/// What the lists say is what the decision says: the store's test holds the two against each other.
#[tokio::test]
async fn who_can_open_an_app_and_what_someone_can_open_say_through_what_and_why_not() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let role = json!({ "name": "viewer", "title": "Can look" });
    let roles = format!("{APPS}/wiki/roles");
    assert_eq!(api.post(&roles, role.clone(), &agent).await.status, 201);
    assert_eq!(
        api.post(&roles, role, &agent).await.json()["field"],
        json!("name")
    );
    let access = format!("{HERE}/access");
    let give = async |role: &str| {
        let body = json!({ "app": "wiki", "person": a.member.membership, "role": role });
        api.post(&access, body, &agent).await
    };
    let unknown = give("boss").await;
    assert_eq!(
        (
            unknown.status,
            unknown.problem().as_str(),
            &unknown.json()["field"]
        ),
        (404, "role_not_found", &json!("role"))
    );
    let given = give("viewer").await.good();
    assert_eq!(given["role"], "viewer");
    assert_eq!(
        api.newest(&agent).await,
        "test-admin gave member access to the app Wiki with the role viewer."
    );

    let who = async |query: &str| {
        let path = format!("{APPS}/wiki/people?{query}");
        api.get(&path, &agent).await.good()["items"]
            .as_array()
            .unwrap()
            .clone()
    };
    let one = who("search=member").await;
    assert_eq!(one.len(), 1);
    assert_eq!(who("search=M%C3%89mber").await, one);
    // As it is typed in Chinese or Japanese, which is the same address.
    assert_eq!(who("search=member@example%E3%80%82com").await, one);
    assert_eq!(
        (&one[0]["opens"], &one[0]["roles"], &one[0]["reason"]),
        (&json!(true), &json!(["editor", "viewer"]), &Value::Null)
    );
    let through: Vec<_> = one[0]["access"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| (one["group"]["name"].as_str(), one["role"].as_str()))
        .collect();
    assert_eq!(through.len(), 2);
    assert!(through.contains(&(Some("staff"), Some("editor"))));
    assert!(through.contains(&(None, Some("viewer"))));
    assert_eq!(who("opens=true").await.len(), 3);
    assert_eq!(who("opens=false").await, [Value::Null; 0]);
    let left = who("opens=false&ended=true").await;
    assert_eq!(left[0]["reason"]["code"], "membership_ended");
    assert_eq!(left[0]["access"], json!([]));

    // One role goes, with the access that was given with it, and the other stays.
    let gone = api.delete(&format!("{roles}/viewer"), &agent).await.good();
    assert_eq!(
        (&gone["name"], &gone["grants"]),
        (&json!("viewer"), &json!(1))
    );
    let one = who("search=member").await;
    assert_eq!(one[0]["roles"], json!(["editor"]));

    api.post(APPS, wiki2(), &agent).await.good();
    let what = async |query: &str| {
        let path = format!("{HERE}/people/{}/apps?{query}", a.member.membership);
        api.get(&path, &agent).await.good()["items"]
            .as_array()
            .unwrap()
            .clone()
    };
    let reason = async |app: &str| {
        let all = what("").await;
        let one = all.iter().find(|one| one["app"]["name"] == app).unwrap();
        one["reason"]["code"].clone()
    };
    assert_eq!(reason("wiki").await, Value::Null);
    assert_eq!(reason("notes").await, "no_access");
    assert_eq!(what("opens=true").await.len(), 1);
    api.patch(&format!("{APPS}/wiki"), json!({ "enabled": false }), &agent)
        .await
        .good();
    assert_eq!(reason("wiki").await, "app_off");
    api.patch(&format!("{APPS}/wiki"), json!({ "enabled": true }), &agent)
        .await
        .good();
    api.break_rules(a, r#"{"methods": []}"#).await;
    let refused = what("search=wiki").await;
    let fix = refused[0]["reason"]["fix"].as_str().unwrap();
    assert!(fix.contains("/organizations/org-a/rules"), "{fix}");
}

/// From the offer to the end, with what each side sees of the other.
#[tokio::test]
async fn an_app_is_opened_to_another_organization_by_an_offer_and_a_yes() {
    const THERE: &str = "/api/v1/organizations/org-b";
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let (ours, theirs) = (api.admin(a).await, api.admin(b).await);
    api.post(APPS, wiki2(), &ours).await.good();
    let offers = format!("{APPS}/notes/offers");
    let served = format!("{APPS}/notes/organizations");
    let to = json!({ "to": b.organization });
    let nobody = json!({ "to": GroupId::new() });
    let said = api.post(&offers, nobody, &ours).await;
    assert_eq!(
        (said.status, said.problem().as_str(), &said.json()["field"]),
        (422, "nobody_to_offer", &json!("to"))
    );
    let list = async |path: &str, by: &As| {
        api.get(path, by).await.good()["items"]
            .as_array()
            .unwrap()
            .clone()
    };
    let offer = api.post(&offers, to.clone(), &ours).await;
    assert_eq!(offer.status, 201);
    let offer = offer.good();
    // Nothing of the other side is told before it answers but what was sent.
    assert!(!offer.to_string().contains("Organization b"), "{offer}");
    let known = list(&served, &ours).await;
    let known = known.iter().find(|one| one["open"] == false).unwrap();
    assert_eq!(
        (&known["name"], &known["title"]),
        (&Value::Null, &Value::Null)
    );
    let again = api.post(&offers, to.clone(), &ours).await;
    assert_eq!(again.problem(), "already_offered");
    // Not theirs yet.
    let give = json!({ "app": offer["app"]["id"], "group": "staff" });
    let access = format!("{THERE}/access");
    let early = api.post(&access, give.clone(), &theirs).await;
    assert_eq!(early.problem(), "app_not_found");

    let seen = list(&format!("{THERE}/offers"), &theirs).await;
    assert!(seen.contains(&offer), "{seen:?}");
    let answer = format!("{THERE}/offers/{}", offer["id"].as_str().unwrap());
    // Whoever made it cannot accept it for them.
    let own = format!("{HERE}/offers/{}/accept", offer["id"].as_str().unwrap());
    let said = api.post(&own, json!({}), &ours).await;
    assert_eq!(said.problem(), "offer_not_found");
    let opened = api
        .post(&format!("{answer}/accept"), json!({}), &theirs)
        .await;
    let opened = opened.good();
    assert_eq!(
        (&opened["name"], &opened["from"]),
        (&json!("notes"), &json!("Organization a"))
    );
    let known = list(&served, &ours).await;
    assert!(known.iter().any(|one| one["name"] == "org-b"), "{known:?}");
    let again = api.post(&offers, to.clone(), &ours).await;
    assert_eq!(again.problem(), "already_open");

    // They give their own people access, and it is no app of theirs to change.
    let mut given = give.clone();
    given["app"] = json!("notes");
    let given = api.post(&access, given, &theirs).await.good();
    assert_eq!(given["app"]["id"], offer["app"]["id"]);
    let own_app = format!("{THERE}/apps/notes");
    for said in [
        api.get(&own_app, &theirs).await,
        api.patch(&own_app, json!({ "title": "x" }), &theirs).await,
        api.delete(&own_app, &theirs).await,
        api.post(&format!("{own_app}/secret"), json!({}), &theirs)
            .await,
    ] {
        assert_eq!(
            (said.status, said.problem().as_str()),
            (404, "app_not_found")
        );
    }
    // Whom they let in is theirs to know.
    let who = api
        .get(&format!("{APPS}/notes/people?opens=true"), &ours)
        .await;
    assert_eq!(who.good()["items"], json!([]));
    let person = b.member.membership;
    let what = format!("{THERE}/people/{person}/apps?opens=true&search=notes");
    assert_eq!(list(&what, &theirs).await.len(), 1);
    // A role that goes takes what they gave with it, so they are told, and not of one that they never
    // gave: otherwise the owner of the app could fill their log.
    let roles = format!("{APPS}/notes/roles");
    for (role, given) in [("writer", true), ("reader", false)] {
        api.post(&roles, json!({ "name": role }), &ours)
            .await
            .good();
        if given {
            let with = json!({ "app": "notes", "person": person, "role": role });
            api.post(&access, with, &theirs).await.good();
        }
        api.delete(&format!("{roles}/{role}"), &ours).await.good();
    }
    // Nobody there can open an app that is turned off. What else was changed is not theirs to know.
    let off = json!({ "enabled": false, "launch_address": "https://notes.example.com/secret" });
    let own = format!("{APPS}/notes");
    api.patch(&own, off, &ours).await.good();
    api.patch(&own, json!({ "enabled": true }), &ours)
        .await
        .good();
    let turned = list(&format!("{THERE}/audit-log?kind=app_changed"), &theirs).await;
    assert_eq!(turned.len(), 2, "{turned:?}");
    for (turned, on_or_off) in turned.iter().zip(["on", "off"]) {
        assert_eq!(
            turned["sentence"],
            format!("The other organization turned {on_or_off} the app notes.")
        );
        let changes = turned["details"]["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 1, "{changes:?}");
    }

    let closed = api
        .delete(&format!("{served}/{}", b.organization), &ours)
        .await
        .good();
    assert_eq!(closed["open"], true);
    assert_eq!(list(&what, &theirs).await.len(), 0);
    assert_eq!(
        list(&format!("{THERE}/apps-from-others"), &theirs)
            .await
            .len(),
        0
    );
    let gone = api
        .delete(
            &format!("{access}/{}", given["id"].as_str().unwrap()),
            &theirs,
        )
        .await;
    assert_eq!(gone.problem(), "access_not_found");
    let again = api
        .delete(&format!("{served}/{}", b.organization), &ours)
        .await;
    assert_eq!(again.problem(), "opening_not_found");

    // The other side can give up what it has, and can say no.
    let second = api.post(&offers, to.clone(), &ours).await.good();
    let accept = format!("{THERE}/offers/{}/accept", second["id"].as_str().unwrap());
    api.post(&accept, json!({}), &theirs).await.good();
    // What it is called from here on is told to nobody: it said yes under its old name.
    let renamed = json!({ "title": "Renamed since" });
    api.patch(THERE, renamed, &theirs).await.good();
    let give_up = format!(
        "{THERE}/apps-from-others/{}",
        offer["app"]["id"].as_str().unwrap()
    );
    api.delete(&give_up, &theirs).await.good();
    assert_eq!(
        api.delete(&give_up, &theirs).await.problem(),
        "app_not_found"
    );
    let third = api.post(&offers, to, &ours).await.good();
    let answer = format!("{THERE}/offers/{}", third["id"].as_str().unwrap());
    api.delete(&answer, &theirs).await.good();
    assert_eq!(
        api.delete(&answer, &theirs).await.problem(),
        "offer_not_found"
    );
    let log = api.get(&format!("{HERE}/audit-log?limit=200"), &ours).await;
    assert!(!log.text.contains("Renamed since"), "{}", log.text);

    // Both logs tell it, and neither who it was on the other side.
    let told = async |here: &str, by: &As| {
        let kinds = [
            "app_offered",
            "app_offer_answered",
            "app_closed_to",
            "app_role_removed",
        ];
        let mut said = Vec::new();
        for kind in kinds {
            for entry in list(&format!("{here}/audit-log?kind={kind}"), by).await {
                said.push(entry["sentence"].as_str().unwrap().to_owned());
            }
        }
        said
    };
    for (here, by, other) in [
        (HERE, &ours, b.organization),
        (THERE, &theirs, a.organization),
    ] {
        let said = told(here, by).await;
        let other_did = said
            .iter()
            .filter(|one| one.starts_with("The other organization "));
        // Three answers and giving up on the one side, and closing and the role on the other.
        let expected = if here == HERE { (10, 4) } else { (6, 2) };
        assert_eq!((said.len(), other_did.count()), expected, "{said:#?}");
        let log = api.get(&format!("{here}/audit-log?limit=200"), by).await;
        let keys = format!(
            "SELECT string_agg(id::text, ' ') FROM agents WHERE organization_id = '{other}'"
        );
        let agents = api.fixture.database.value(&keys).await;
        for agent in agents.split(' ') {
            assert!(!log.text.contains(agent), "{here}");
        }
    }
}

/// Whoever knows only its id does not learn what an organization is called by offering it something
/// (R17). A no is also not asked for again at once.
#[tokio::test]
async fn an_organization_that_refuses_an_offer_is_not_named_to_whoever_made_it() {
    const THERE: &str = "/api/v1/organizations/org-b";
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let (ours, theirs) = (api.admin(a).await, api.admin(b).await);
    api.post(APPS, wiki2(), &ours).await.good();
    let offers = format!("{APPS}/notes/offers");
    let to = json!({ "to": b.organization });
    let offer = api.post(&offers, to.clone(), &ours).await.good();
    let answer = format!("{THERE}/offers/{}", offer["id"].as_str().unwrap());
    api.delete(&answer, &theirs).await.good();

    let id = b.organization.to_string();
    for from in ["audit-log", "audit-log/export"] {
        for kind in ["?kind=app_offer_answered", ""] {
            let log = api.get(&format!("{HERE}/{from}{kind}"), &ours).await.text;
            assert!(log.contains("app_offer_answered") && log.contains(&id));
            for name in ["Organization b", "org-b"] {
                assert!(!log.contains(name), "{name} in {from}{kind}: {log}");
            }
        }
    }
    // Its own log names it, as any other entry there would.
    let own = format!("{THERE}/audit-log?kind=app_offer_answered");
    let own = api.get(&own, &theirs).await;
    assert!(own.text.contains("Organization b"), "{}", own.text);

    let again = api.post(&offers, to, &ours).await;
    assert_eq!(
        (again.status, again.problem().as_str()),
        (409, "offer_refused_lately")
    );
    assert!(!again.text.contains("rganization b"), "{}", again.text);
}

/// The whole of it, however long, in the order of the list, and only the caller's own (R17).
#[tokio::test]
async fn the_log_is_exported_whole_with_an_entry_on_each_line() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let agent = api.admin(a).await;
    let fill = |of: OrganizationId, name: &str| {
        format!(
            "INSERT INTO audit_log (id, organization_id, kind, actor, at, details)
            SELECT gen_random_uuid(), '{of}', 'app_opened', 'operator', now() - n * interval '1 second',
                jsonb_build_object('app', jsonb_build_object('id', gen_random_uuid(), 'name', '{name}', 'title', '{name}-' || n))
            FROM generate_series(1, 2500) n;"
        )
    };
    let entries = [fill(a.organization, "ours"), fill(b.organization, "theirs")];
    api.fixture.database.run(entries.concat()).await;
    let export = format!("{HERE}/audit-log/export");
    let whole = api.get(&format!("{export}?kind=app_opened"), &agent).await;
    assert_eq!(whole.header("content-type"), LINES);
    assert!(whole.text.ends_with('\n') && !whole.text.contains("theirs"));
    let lines = whole.good();
    let lines = lines.as_array().unwrap();
    assert_eq!(lines.len(), 2500);

    let mut listed = Vec::new();
    let mut after = String::new();
    loop {
        let path = format!("{HERE}/audit-log?kind=app_opened&limit=200{after}");
        let page = api.get(&path, &agent).await.good();
        listed.extend(page["items"].as_array().unwrap().clone());
        let Some(next) = page["next"].as_str() else {
            break;
        };
        after = format!("&after={next}");
        assert!(listed.len() < 10_000, "the list never ends");
    }
    assert_eq!(&listed, lines);

    let none = format!("{export}?until=2020-01-01T00:00:00Z");
    let none = api.get(&none, &agent).await;
    assert_eq!((none.status, none.text.as_str()), (200, ""));
    let wrong = api.get(&format!("{export}?kind=nothing"), &agent).await;
    assert_eq!(wrong.problem(), "request_wrong");
}

/// Nobody reads on in the log who may not any more, though the answer had begun (refusal R19).
#[tokio::test]
async fn an_export_is_cut_when_the_caller_may_not_read_on() {
    let api = Api::start().await;
    let (store, database, a) = (&api.fixture.store, &api.fixture.database, &api.fixture.a);
    api.fill_log(a, 60_000).await;
    let export = format!("{HERE}/audit-log/export");
    let operator = Acting::operator(a.organization);
    // Reads the beginning, waits until that is done, and reads on.
    let read = async |by: &As, end: std::pin::Pin<Box<dyn Future<Output = ()> + '_>>| {
        let mut answer = api.request(&Method::GET, &export, by).send().await.unwrap();
        assert_eq!(answer.status(), 200);
        let mut lines = 0;
        let mut count = |chunk: &[u8]| lines += chunk.iter().filter(|one| **one == b'\n').count();
        count(&answer.chunk().await.unwrap().unwrap());
        end.await;
        let ended_well = loop {
            match answer.chunk().await {
                Ok(Some(chunk)) => count(&chunk),
                Ok(None) => break true,
                Err(_) => break false,
            }
        };
        (ended_well, lines)
    };
    let cut = |(ended_well, lines): (bool, usize), what: &str| {
        assert!(!ended_well && lines < 60_000, "{what}: {lines}");
    };

    let (id, key) = api.key(a.organization, Role::Auditor).await;
    let (whole, lines) = read(&key, Box::pin(async {})).await;
    assert!(whole && lines > 60_000, "{lines}");
    let end = Box::pin(async {
        let ended = store.end_key(&operator, id, OffsetDateTime::now_utc());
        ended.await.unwrap();
    });
    cut(read(&key, end).await, "the key ended");

    // Of a person, and of a key that they made.
    let person = api.console(a.admin.person).await;
    let body = json!({ "agent": "reader", "role": "auditor" });
    let made = api
        .post(&format!("{HERE}/keys"), body, &person)
        .await
        .good();
    let made = As::Key(made["secret"].as_str().unwrap().to_owned());
    for by in [&person, &made] {
        let end = Box::pin(async {
            let taken = store.take_role(&operator, a.admin.membership, Role::Admin);
            taken.await.unwrap();
        });
        cut(read(by, end).await, "the role was taken");
        let given = store.give_role(&operator, a.admin.membership, Role::Admin);
        given.await.unwrap();
    }
    let end = Box::pin(async {
        let rules = json!({ "methods": ["password"], "second_step": true });
        let sql = format!(
            "UPDATE organizations SET rules = '{rules}' WHERE id = '{}'",
            a.organization
        );
        database.run(sql).await;
    });
    cut(read(&person, end).await, "the rules ask for more");
    let sql = "UPDATE organizations SET rules = '{}'";
    database.run(sql).await;
    let end = Box::pin(async {
        keys_after_ending(store, &operator, a.admin.membership)
            .await
            .unwrap();
    });
    cut(read(&person, end).await, "the membership ended");
}

/// Refusal R20: an export that nobody reads holds what was sent in memory.
#[tokio::test]
async fn only_so_many_exports_run_at_once() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    api.fill_log(a, 40_000).await;
    let export = format!("{HERE}/audit-log/export");
    let mut unread = Vec::new();
    let begin = async |by: &As| api.request(&Method::GET, &export, by).send().await.unwrap();
    let (_, auditor) = api.key(a.organization, Role::Auditor).await;
    let admin = api.console(a.admin.person).await;
    let (_, owner) = api.key(a.organization, Role::Owner).await;
    for by in [&auditor, &auditor, &admin, &admin] {
        let one = begin(by).await;
        assert_eq!(one.status(), 200);
        unread.push(one);
    }
    // Of one, and of all agents together.
    for by in [&auditor, &admin, &owner] {
        let said = api.get(&export, by).await;
        assert_eq!(
            (said.status, said.problem().as_str()),
            (429, "too_many_exports")
        );
        assert_eq!(said.header("retry-after"), "30");
    }
    // Others are not kept waiting, nor anything else here.
    let (_, other) = api.key(api.fixture.b.organization, Role::Auditor).await;
    let there = export.replace("org-a", "org-b");
    api.get(&there, &other).await.good();
    api.get(APPS, &auditor).await.good();
    // Whoever hangs up makes room.
    unread.remove(0);
    let mut tries = 0;
    while begin(&owner).await.status() != 200 {
        tries += 1;
        assert!(tries < 300, "there is no room");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

/// The link is shown once, when no letter brings it, and is nowhere else.
#[tokio::test]
async fn the_link_of_an_invitation_is_shown_once_and_only_when_it_is_not_sent() {
    let api = Api::start().await;
    let agent = api.admin(&api.fixture.a).await;
    let invitations = format!("{HERE}/invitations");
    let robin = json!({
        "address": "robin@example.com", "name": "Robin Vega", "groups": ["staff"],
        "hand_me_the_link": true,
    });
    let once = |body: &Value| {
        let request = api.request(&Method::POST, &invitations, &agent);
        request.header("idempotency-key", "one").json(body)
    };
    let made = api.send(once(&robin)).await;
    assert_eq!(made.status, 201);
    let made = made.good();
    let link = made["link"].as_str().unwrap().to_owned();
    let start = format!("{ISSUER}/invitation/hk_invite_");
    assert!(link.starts_with(&start), "{link}");
    let token = link.rsplit('/').next().unwrap();
    assert_eq!(made["notes"][0]["code"], "link_shown_once");
    assert_eq!(
        (&made["state"], &made["role"]),
        (&json!("open"), &json!("member"))
    );
    assert_eq!(made["groups"][0]["name"], "staff");
    assert_eq!(made["letter"], Value::Null);

    let before = api.send(once(&robin)).await;
    assert_eq!(before.status, 200);
    let before = before.good();
    assert_eq!(
        (&before["id"], &before["link"]),
        (&made["id"], &Value::Null)
    );
    assert_eq!(before["notes"][0]["code"], "link_not_shown");

    // By a letter it is in no answer.
    let one = format!("{invitations}/{}", made["id"].as_str().unwrap());
    let again = format!("{one}/send-again");
    let sent = api.post(&again, json!({}), &agent).await.good();
    assert_ne!(sent["id"], made["id"]);
    assert_eq!(
        (&sent["link"], &sent["name"]),
        (&Value::Null, &json!("Robin Vega"))
    );
    assert_eq!(sent["letter"]["state"], "waiting");
    assert_eq!(sent["notes"][0]["code"], "link_is_sent");
    assert_eq!(api.get(&one, &agent).await.good()["state"], "ended");
    // Whoever lost the answer finds the new one by what it says.
    let twice = api.post(&again, json!({}), &agent).await;
    assert_eq!(twice.problem(), "already_invited");
    let fix = twice.json()["fix"].as_str().unwrap().to_owned();
    assert!(fix.contains(sent["id"].as_str().unwrap()), "{fix}");

    let open = format!("{invitations}?state=open&address=ROBIN@example.com");
    let open = api.get(&open, &agent).await.good();
    assert_eq!(open["items"].as_array().unwrap().len(), 1);
    assert_eq!(open["items"][0]["id"], sent["id"]);
    for path in ["invitations?limit=200", "audit-log?limit=200"] {
        let said = api.get(&format!("{HERE}/{path}"), &agent).await.text;
        assert!(
            !said.contains(token) && !said.contains("hk_invite"),
            "{path}"
        );
    }
    let clear = "SELECT count(*) FROM jobs WHERE position('robin'::bytea in sealed) + position('hk_'::bytea in sealed) > 0";
    assert_eq!(api.fixture.database.value(clear).await, "0");
}

#[tokio::test]
async fn an_invitation_that_cannot_be_is_told_with_what_to_do() {
    let api = Api::start().await;
    let agent = api.admin(&api.fixture.a).await;
    let invitations = format!("{HERE}/invitations");
    let robin = "robin@example.com";
    for (body, status, code, field) in [
        (json!({}), 422, "request_wrong", "address"),
        (json!({ "email": robin }), 422, "request_wrong", ""),
        (
            json!({ "address": "Robin <robin@example.com>" }),
            422,
            "request_wrong",
            "address",
        ),
        (
            json!({ "address": robin, "role": "boss" }),
            422,
            "request_wrong",
            "role",
        ),
        (
            json!({ "address": robin, "role": "owner" }),
            403,
            "role_above_own",
            "",
        ),
        (
            json!({ "address": robin, "groups": ["sales"] }),
            422,
            "group_not_found",
            "groups",
        ),
        (
            json!({ "address": "member@example.com" }),
            409,
            "already_member",
            "address",
        ),
        (
            json!({ "address": "invited@example.com" }),
            409,
            "already_invited",
            "address",
        ),
    ] {
        let said = api.post(&invitations, body.clone(), &agent).await;
        let shown = said.json()["field"].as_str().unwrap_or_default().to_owned();
        let is = (said.status, said.problem(), shown);
        // What is missing and named in the body is told by its own status.
        let status = if code == "group_not_found" {
            404
        } else {
            status
        };
        assert_eq!(is, (status, code.to_owned(), field.to_owned()), "{body}");
    }
    // An address that somebody has elsewhere is as good as any.
    let elsewhere = json!({ "address": "member-b@example.com", "send": false });
    assert_eq!(api.post(&invitations, elsewhere, &agent).await.status, 201);
}

#[tokio::test]
async fn a_person_is_changed_by_their_version_and_taken_out() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let member = format!("{HERE}/people/{}", a.member.membership);
    let is = api.get(&member, &agent).await;
    assert_eq!(is.header("etag"), "\"1\"");
    let change = json!({ "name": "Robin Vega", "address": "robin@example.com" });
    let changed = api.patch(&member, change.clone(), &agent).await;
    assert_eq!(changed.header("etag"), "\"2\"");
    assert_eq!(changed.good()["name"], "Robin Vega");
    // Whoever looks at them is told whose word the name and the address are.
    let shown = api.get(&member, &agent).await.good();
    assert_eq!(is.json()["changed"], Value::Null);
    assert_eq!(shown["changed"]["by"]["kind"], "agent");
    assert!(shown["changed"]["by"]["name"].is_string() && shown["changed"]["at"].is_string());
    let by_person = api.console(a.admin.person).await;
    api.patch(&member, json!({ "name": "Robin" }), &by_person)
        .await
        .good();
    let shown = api.get(&member, &agent).await.good();
    assert_eq!(shown["changed"]["by"]["id"], a.admin.membership.to_string());
    let old = api.request(&Method::PATCH, &member, &agent);
    let old = old.header("if-match", "\"1\"").json(&change);
    assert_eq!(api.send(old).await.problem(), "version_old");
    let left = api.delete(&member, &agent).await.good();
    assert!(left["at"].is_string() && left["keys"].is_array());
    assert!(api.get(&member, &agent).await.json()["ended_at"].is_string());
    assert_eq!(
        api.delete(&member, &agent).await.problem(),
        "person_not_found"
    );

    let admin = format!("{HERE}/people/{}", a.admin.membership);
    api.make_owner(a, &a.admin.membership).await;
    let (_, owner) = api.key(a.organization, Role::Owner).await;
    assert_eq!(api.delete(&admin, &agent).await.problem(), "role_above_own");
    assert_eq!(api.delete(&admin, &owner).await.problem(), "last_owner");
}

/// All of a list or none of it, and each that is refused is named at its place.
#[tokio::test]
async fn several_leave_at_once_or_none_does() {
    use hallkeep_core::MembershipId;

    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let (_, auditor) = api.key(a.organization, Role::Auditor).await;
    let (departures, leaving) = (format!("{HERE}/departures"), format!("{HERE}/leaving"));
    let [admin, member, shared] =
        [a.admin.membership, a.member.membership, a.shared.membership].map(|one| one.to_string());
    let nobody = MembershipId::new().to_string();

    let none = api.post(&departures, json!({ "people": [] }), &agent).await;
    assert_eq!(none.problem(), "request_wrong");
    let many: Vec<_> = (0..51).map(|_| MembershipId::new().to_string()).collect();
    let many = api
        .post(&departures, json!({ "people": many }), &agent)
        .await;
    assert_eq!(many.problem(), "request_wrong");
    let one = json!({ "people": [member] });
    let refused = api.post(&departures, one, &auditor).await;
    assert_eq!(refused.problem(), "not_permitted");

    // Who is not here is not found, and nobody of the others ends.
    let people = json!({ "people": [member, nobody] });
    let refused = api.post(&departures, people, &agent).await;
    assert_eq!(refused.problem(), "person_not_found");
    assert_eq!(refused.json()["faults"][0]["field"], "people[1]");
    api.make_owner(a, &a.admin.membership).await;
    let people = json!({ "people": [member, admin] });
    let refused = api.post(&departures, people.clone(), &agent).await;
    assert_eq!(refused.problem(), "some_refused");
    let fault = &refused.json()["faults"][0];
    assert_eq!(
        (&fault["field"], &fault["code"]),
        (&json!("people[1]"), &json!("role_above_own"))
    );
    let here = api.get(&format!("{HERE}/people/{member}"), &agent).await;
    assert_eq!(here.good()["ended_at"], Value::Null);

    // A date for a list is the same.
    let in_a_week = (OffsetDateTime::now_utc() + Duration::days(7))
        .format(&Rfc3339)
        .unwrap();
    let dated = json!({ "people": [member, nobody], "at": in_a_week });
    let person = api.console(a.admin.person).await;
    let dated = asked_of(&leaving, dated);
    let refused = api.ask(&Method::PUT, &dated, &person).await;
    assert_eq!(refused.problem(), "person_not_found");
    let dated = json!({ "people": [member, shared], "at": in_a_week });
    let dated = asked_of(&leaving, dated);
    let set = api.ask(&Method::PUT, &dated, &person).await.good();
    let of: Vec<_> = set["items"].as_array().unwrap().iter().collect();
    assert_eq!(
        (&of[0]["person"]["id"], &of[1]["person"]["id"]),
        (&json!(member), &json!(shared))
    );
    assert_eq!(of[0]["date"]["held"], false);

    let people = json!({ "people": [member, shared] });
    let left = api.post(&departures, people, &agent).await.good();
    let of: Vec<_> = left["departures"].as_array().unwrap().iter().collect();
    assert_eq!(
        (&of[0]["person"]["id"], &of[1]["person"]["id"]),
        (&json!(member), &json!(shared))
    );
}

/// What an app says of an account is told in the report to a person who may manage apps, and to no key.
#[tokio::test]
async fn an_agent_reads_nothing_that_an_app_says_in_the_report_on_somebody_who_left() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let (agent, person) = (api.admin(a).await, api.console(a.admin.person).await);
    let account = r#"{ "id": "their-own-id", "user_name": "office@example.com", "addresses": [], "is_open": true }"#;
    api.fixture
        .database
        .run(format!(
            "UPDATE provisioning SET agreed_at = now();
            UPDATE app_accounts SET seen_at = now(), waits_since = now(),
                seen = jsonb_build_object('should', 'have_none', 'wanted', wanted, 'account', '{account}'::jsonb),
                waits = jsonb_build_object('step', jsonb_build_object('close', jsonb_build_object(
                    'account', '{account}'::jsonb, 'by', 'account', 'strange', '[]'::jsonb, 'how', 'deactivate')))
            WHERE membership_id = '{}'",
            a.member.membership
        ))
        .await;
    let member = format!("{HERE}/people/{}", a.member.membership);
    api.send(api.request(&Method::DELETE, &member, &person))
        .await
        .good();
    let after = format!("{member}/departure");
    let of_app = |report: Value| report["apps"][0].clone();
    let told = of_app(api.get(&after, &person).await.good());
    assert_eq!(told["account"], "waits_for_person");
    assert_eq!(told["account_in_app"]["user_name"], "office@example.com");
    let kept_back = api.get(&after, &agent).await;
    assert!(
        !kept_back.text.contains("office@example.com"),
        "{}",
        kept_back.text
    );
    let told = of_app(kept_back.good());
    assert_eq!(told["account"], "waits_for_person");
    assert_eq!(told["account_in_app"], Value::Null);
}

/// For an owner's account an owner answers, and the report says so before and after, and says nothing of it for others.
#[tokio::test]
async fn whose_yes_counts_for_an_account_is_said_by_who_leaves() {
    for is_owner in [false, true] {
        let api = Api::start().await;
        let a = &api.fixture.a;
        let person = api.console(a.admin.person).await;
        let set = format!(
            "UPDATE provisioning SET agreed_at = now(), own_workspace = false, said_by_owner = false;
            UPDATE app_accounts SET waits = NULL, waits_since = NULL, seen_at = now(),
                seen = jsonb_build_object('should', 'have', 'wanted', wanted) WHERE membership_id = '{}'",
            a.member.membership
        );
        api.fixture.database.run(set).await;
        if is_owner {
            let owners = format!(
                "INSERT INTO membership_roles (organization_id, membership_id, role_id)
                VALUES ('{0}', '{1}', '{3}'), ('{0}', '{2}', '{3}')",
                a.organization, a.member.membership, a.admin.membership, a.roles.owner
            );
            api.fixture.database.run(owners).await;
        }
        let member = format!("{HERE}/people/{}", a.member.membership);
        let before = api
            .get(&format!("{member}/departure?before=true"), &person)
            .await;
        let before = before.good();
        let ended = api.request(&Method::DELETE, &member, &person);
        for report in [before, api.send(ended).await.good()] {
            let app = &report["apps"][0];
            assert_eq!(app["account"], "waits_for_person", "{report}");
            let notes = app["account_notes"].as_array().unwrap();
            let note = notes.iter().find(|one| one["code"] == "will_wait_for_yes");
            let said = note.unwrap()["fix"].as_str().unwrap();
            assert_eq!(said.starts_with("An owner says yes"), is_owner, "{said}");
            let detail = note.unwrap()["detail"].as_str().unwrap();
            assert_eq!(detail.contains("owner"), is_owner, "{detail}");
        }
    }
}

/// Whoever may read the log reads the report. What would end is for those who can end it.
#[tokio::test]
async fn somebody_who_leaves_is_reported_on_before_and_after() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let (_, auditor) = api.key(a.organization, Role::Auditor).await;
    let (_, nobody) = api.key(a.organization, Role::Member).await;
    let member = format!("{HERE}/people/{}", a.member.membership);
    let (after, before) = (
        format!("{member}/departure"),
        format!("{member}/departure?before=true"),
    );
    for by in [&agent, &auditor] {
        assert_eq!(api.get(&after, by).await.problem(), "departure_not_found");
    }
    assert_eq!(api.get(&before, &auditor).await.problem(), "not_permitted");
    assert_eq!(api.get(&after, &nobody).await.problem(), "not_permitted");
    let wrong = api
        .get(&format!("{member}/departure?before=soon"), &agent)
        .await;
    assert_eq!(wrong.problem(), "request_wrong");

    // The program has read the log from before.
    let read = "DELETE FROM log_to_read; DELETE FROM told_to_read";
    api.fixture.database.run(read).await;

    // A file names them, as whoever has the address.
    let text = "[groups.readers]\nmembers = [\"member@example.com\"]\n";
    let file = json!({ "file": "readers.toml", "text": text });
    let plans = format!("{HERE}/plans");
    let apply = async |file: &Value| {
        let plan = api.post(&plans, file.clone(), &agent).await.good();
        let id = plan["id"].as_str().unwrap();
        api.post(&format!("{plans}/{id}/apply"), json!({}), &agent)
            .await
            .good();
    };
    apply(&file).await;
    // A login that is on takes a certificate that they added.
    let theirs = format!(
        "DELETE FROM outside_certificates;
        INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at, added_by_membership)
            SELECT organization_id, id, '\\x01', sha256('\\x01'::bytea), now() + interval '900 days', '{}'
            FROM outside_logins WHERE by_saml AND organization_id = '{}';
        UPDATE outside_logins SET disabled_at = NULL WHERE by_saml;
        SET session_replication_role = replica;
        UPDATE outside_logins SET kind = 'open_id', issuer = 'https://login.example.com', title = 'Partner',
            client_id = 'hallkeep', client_set_at = now(), set_up_at = now(), set_up_by_membership = '{0}' WHERE id = '{2}';
        SET session_replication_role = DEFAULT",
        a.member.membership, a.organization, a.outside.id
    );
    api.fixture.database.run(theirs).await;
    let would = api.get(&before, &agent).await.good();
    let login = &would["logins"][0];
    assert_eq!(
        (&login["title"], &login["sign_in_address"], &login["line"]),
        (&json!("Northwind"), &Value::Null, &Value::Null)
    );
    assert_eq!(login["certificates"].as_array().unwrap().len(), 1);
    assert_eq!(login["server"], Value::Null);
    assert_eq!(
        (&would["logins"][1]["title"], &would["logins"][1]["server"]),
        (
            &json!("Partner"),
            &json!({ "issuer": "https://login.example.com", "set_up": "by_them", "client_set": "by_somebody_else" })
        )
    );
    assert_eq!(
        (&would["at"], &would["by"], &would["kept_until"]),
        (&Value::Null, &Value::Null, &Value::Null)
    );
    assert_eq!(would["apps"][0]["sign_ins"]["state"], "open");
    assert_eq!(would["files"], in_effect(&["main", "readers.toml"]));
    let person = &would["person"];
    assert_eq!(
        (&person["is_here"], &person["back_since"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(
        api.get(&member, &agent).await.good()["ended_at"],
        Value::Null
    );

    let left = api.delete(&member, &agent).await.good();
    assert_eq!(left["by"]["name"], "test-admin");
    let wiki = &left["apps"][0];
    assert_eq!(
        (&wiki["name"], &wiki["is_here"]),
        (&json!("wiki"), &json!(true))
    );
    assert_eq!(
        (
            &wiki["access"][0]["group"]["name"],
            &wiki["access"][0]["role"]
        ),
        (&json!("staff"), &json!("editor"))
    );
    assert_eq!(
        (&wiki["sign_ins"]["state"], &wiki["account"]),
        (&json!("ended"), &json!("by_hand"))
    );
    let time = |at: &Value| {
        OffsetDateTime::parse(
            at.as_str().unwrap(),
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap()
    };
    assert_eq!(
        time(&left["tokens_until"]) - time(&left["at"]),
        time::Duration::minutes(5)
    );
    assert_eq!(left["unread"], json!([]));
    assert_eq!(api.get(&after, &auditor).await.good(), left);
    assert_eq!(api.get(&before, &agent).await.problem(), "person_not_found");

    assert_eq!(left["person"]["is_here"], false);

    // The next plan of the file is refused. Once one that names them no more is applied, the report does not say
    // so.
    let refused = api.post(&plans, file, &agent).await;
    assert_eq!(refused.json()["faults"][0]["code"], "person_not_found");
    let without = json!({ "file": "readers.toml", "text": "[groups.readers]\nmembers = []\n" });
    apply(&without).await;
    let later = api.get(&after, &agent).await.good();
    assert_eq!(later["files"][0]["file"], "main");
    assert_eq!(later["files"].as_array().unwrap().len(), 1);
    assert_eq!(later["files"][0]["line"], "file:main");

    // What only a person can see is ticked by whoever may end people, and read by an auditor.
    let ticks = format!("{member}/departure/ticks");
    let line = later["apps"][0]["line"].as_str().unwrap().to_owned();
    assert_eq!(line, format!("app:{}", a.app.as_uuid()));
    let tick = json!({ "line": line });
    let refused = api
        .ask(
            &Method::PUT,
            &Asked {
                path: ticks.clone(),
                body: Some(tick.clone()),
                version: None,
            },
            &auditor,
        )
        .await;
    assert_eq!(refused.problem(), "not_permitted");
    let none = json!({ "line": "app:0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e" });
    let refused = api
        .ask(
            &Method::PUT,
            &Asked {
                path: ticks.clone(),
                body: Some(none),
                version: None,
            },
            &agent,
        )
        .await;
    assert_eq!(refused.problem(), "departure_line_not_found");
    let wrong = json!({ "line": "wiki" });
    let refused = api
        .ask(
            &Method::PUT,
            &Asked {
                path: ticks.clone(),
                body: Some(wrong),
                version: None,
            },
            &agent,
        )
        .await;
    assert_eq!(refused.problem(), "request_wrong");
    let ticked = api
        .ask(
            &Method::PUT,
            &Asked {
                path: ticks.clone(),
                body: Some(tick.clone()),
                version: None,
            },
            &agent,
        )
        .await
        .good();
    assert_eq!(ticked["ticked"]["by"]["kind"], "agent", "{ticked}");
    let report = api.get(&after, &auditor).await.good();
    assert_eq!(report["apps"][0]["ticked"], ticked["ticked"]);
    assert_eq!(report["apps"][0]["account"], "by_hand");
    // So is the login that they put a certificate into, which the log names by its id.
    let login = report["logins"][0]["line"].as_str().unwrap().to_owned();
    assert!(login.starts_with("login:"), "{login}");
    let asked = Asked {
        path: ticks.clone(),
        body: Some(json!({ "line": login })),
        version: None,
    };
    let done = api.ask(&Method::PUT, &asked, &agent).await.good();
    assert_eq!(done["line"], login);
    let log = api.get(&format!("{HERE}/audit-log"), &agent).await.good();
    let entry = &log["items"][0];
    assert_eq!(entry["details"]["line"]["kind"], "login", "{entry}");
    let back = api.delete(&format!("{ticks}?line={login}"), &agent).await;
    assert_eq!(back.good()["ticked"], Value::Null);
    let back = api.delete(&format!("{ticks}?line={line}"), &agent).await;
    assert_eq!(back.good(), json!({ "line": line, "ticked": null }));
    assert_eq!(api.get(&after, &auditor).await.good(), later);
    assert_eq!(
        (&later["files_unknown"], &later["unread"]),
        (&json!([]), &json!([]))
    );
    // A file that sets something, and of which no plan was seen.
    let old = "DELETE FROM known_files WHERE file = 'main'";
    api.fixture.database.run(old).await;
    let later = api.get(&after, &agent).await.good();
    assert_eq!(
        (&later["files_unknown"], &later["unread"]),
        (&json!(["main"]), &json!(["files"]))
    );

    // One that was not written, or that nobody wrote yet. What it says to ask instead has the app that they
    // opened, and what was taken from them.
    let sign_in = format!(
        "INSERT INTO audit_log (id, organization_id, kind, actor, actor_id, details)
            VALUES (gen_random_uuid(), '{org}', 'app_opened', 'person', '{who}',
                '{{\"app\": {{\"id\": \"{app}\", \"name\": \"crm\", \"title\": \"Crm\"}}}}'),
            (gen_random_uuid(), '{org}', 'access_taken', 'operator', NULL,
                '{{\"app\": {{\"id\": \"{app}\", \"name\": \"crm\", \"title\": \"Crm\"}},
                    \"from\": {{\"person\": {{\"id\": \"{who}\", \"name\": \"ended\"}}}}}}')",
        org = a.organization,
        who = a.ended.membership,
        app = a.app,
    );
    api.fixture.database.run(sign_in).await;
    let none = format!(
        "DELETE FROM departures WHERE membership_id = '{}'",
        a.ended.membership
    );
    api.fixture
        .database
        .run(format!("SET session_replication_role = replica; {none}"))
        .await;
    let gone = format!("{HERE}/people/{}/departure", a.ended.membership);
    let said = api.get(&gone, &auditor).await;
    assert_eq!(
        (said.status, said.problem().as_str()),
        (404, "departure_not_written")
    );
    let detail = said.json()["detail"].as_str().unwrap().to_owned();
    assert!(detail.contains("before Hallkeep wrote any"), "{detail}");
    let fix = said.json()["fix"].as_str().unwrap().to_owned();
    let asks: Vec<_> = fix
        .split('"')
        .filter_map(|part| part.strip_prefix("GET "))
        .collect();
    let kinds = ["app_opened", "access_taken"];
    assert_eq!(asks.len(), kinds.len(), "{fix}");
    for (ask, kind) in asks.iter().zip(kinds) {
        let ask = ask
            .replace("{organization}", "org-a")
            .replace("{person}", &a.ended.membership.to_string());
        let log = api.get(&ask, &auditor).await.good();
        let mut items = log["items"].as_array().unwrap().iter();
        assert!(
            items.any(|one| one["kind"] == kind && one["details"]["app"]["name"] == "crm"),
            "{ask}: {log}"
        );
    }
}

/// Files that name somebody by what was applied last.
fn in_effect(files: &[&str]) -> Value {
    let one = |file: &&str| json!({ "file": file, "in_effect": true, "planned_at": null, "line": null, "ticked": null });
    files.iter().map(one).collect()
}

/// Whoever may read can plan, so only what was applied says whom a file names. A text that was only planned is
/// told apart from it.
#[tokio::test]
async fn a_plan_that_nobody_applied_takes_no_name_out_of_a_file() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let (_, auditor) = api.key(a.organization, Role::Auditor).await;
    // Nothing but what this test applies.
    let nothing = "DELETE FROM named_in_plans; DELETE FROM known_files; DELETE FROM managed";
    api.fixture.database.run(nothing).await;
    let departure =
        |who: hallkeep_core::MembershipId| format!("{HERE}/people/{who}/departure?before=true");
    let named = async |who: hallkeep_core::MembershipId| {
        let would = api.get(&departure(who), &agent).await.good();
        (would["files"].clone(), would["files_unknown"].clone())
    };
    let (member, other) = (a.member.membership, a.shared.membership);
    let plans = format!("{HERE}/plans");
    let plan = async |file: &str, text: &str, by: &As| {
        let new = json!({ "file": file, "text": text });
        api.post(&plans, new, by).await.good()
    };
    let apply = async |plan: &Value| {
        let id = plan["id"].as_str().unwrap();
        let apply = format!("{plans}/{id}/apply");
        let done = api.post(&apply, json!({}), &agent).await.good();
        // Once it is done nobody is told to do it.
        let said = done["notes"].to_string();
        assert!(!said.contains("file_names_not_kept"), "{said}");
    };
    // The one that offers to apply a plan that changes nothing.
    let offers = |plan: &Value| -> Option<String> {
        assert_eq!(plan["changes"], json!([]), "{plan}");
        let mut notes = plan["notes"].as_array().unwrap().iter();
        let note = notes.find(|note| note["code"] == "file_names_not_kept")?;
        Some(note["detail"].as_str().unwrap().to_owned())
    };
    let group = |more: &str| format!("[groups.readers]\ntitle = \"Readers\"\n{more}");
    let both = group("members = [\"member@example.com\", \"shared@example.com\"]\n");
    let one = group("members = [\"shared@example.com\"]\n");
    let none = group("");

    let first = plan("main.toml", &both, &agent).await;
    assert_eq!(
        named(member).await,
        (json!([]), json!([])),
        "it sets nothing yet"
    );
    apply(&first).await;
    let applied = (in_effect(&["main.toml"]), json!([]));
    assert_eq!(named(member).await, applied);
    assert_eq!(offers(&plan("main.toml", &both, &agent).await), None);
    // The member stays in the group with each of these, so there is nothing to change.
    for by in [&agent, &auditor] {
        for text in [&one, &none] {
            let offered = offers(&plan("main.toml", text, by).await).unwrap();
            assert!(offered.contains("names other people"), "{offered}");
            assert_eq!(named(member).await, applied);
        }
    }
    // One that names somebody new.
    let more = plan("main.toml", &none, &agent).await;
    let new = [&none, "[roles]\nauditor = [\"admin@example.com\"]\n"].concat();
    let then = OffsetDateTime::now_utc() - time::Duration::minutes(5);
    plan("main.toml", &new, &auditor).await;
    let (files, _) = named(a.admin.membership).await;
    assert_eq!(
        (&files[0]["file"], &files[0]["in_effect"], &files[1]),
        (&json!("main.toml"), &json!(false), &Value::Null)
    );
    let planned_at = files[0]["planned_at"].as_str().unwrap();
    let well_known = &time::format_description::well_known::Rfc3339;
    assert!(OffsetDateTime::parse(planned_at, well_known).unwrap() > then);
    // Another plan takes that out no more than what is in effect. What is applied does both.
    plan("main.toml", &one, &agent).await;
    assert_eq!(named(a.admin.membership).await.0, files);
    apply(&more).await;
    for who in [member, other, a.admin.membership] {
        assert_eq!(named(who).await, (json!([]), json!([])));
    }

    // A file that sets nothing and never was applied leaves nothing behind.
    let elsewhere = both.replace("readers", "others");
    plan("never.toml", &elsewhere, &auditor).await;
    let kept = "SELECT (SELECT count(*) FROM known_files WHERE file = 'never.toml')
        + (SELECT count(*) FROM named_in_plans WHERE file = 'never.toml')";
    assert_eq!(api.fixture.database.value(kept).await, "0");

    // As the update finds it: nobody knows whom it names until it is applied, also when that changes nothing.
    api.fixture.database.run("DELETE FROM known_files").await;
    let same = plan("main.toml", &both, &agent).await;
    let offered = offers(&same).unwrap();
    assert!(offered.contains("does not know yet whom"), "{offered}");
    let (files, unknown) = named(member).await;
    assert_eq!(
        (&files[0]["in_effect"], unknown),
        (&json!(false), json!(["main.toml"]))
    );
    apply(&same).await;
    assert_eq!(named(member).await, applied);
    assert_eq!(offers(&plan("main.toml", &both, &agent).await), None);

    // One that was applied and sets nothing any more. The day is that of the last plan.
    api.fixture.database.run("DELETE FROM managed").await;
    plan("main.toml", &new, &agent).await;
    let (first, _) = named(a.admin.membership).await;
    assert_eq!(first[0]["in_effect"], json!(false));
    plan("main.toml", &new, &auditor).await;
    let (again, _) = named(a.admin.membership).await;
    let day = |files: &Value| {
        let day = files[0]["planned_at"].as_str().unwrap();
        OffsetDateTime::parse(day, well_known).unwrap()
    };
    assert!(day(&again) > day(&first), "{again} {first}");
}

/// The file whose place another has taken names nobody any more.
#[tokio::test]
async fn a_file_that_another_took_over_names_nobody() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let before = format!(
        "{HERE}/people/{}/departure?before=true",
        a.member.membership
    );
    let plans = format!("{HERE}/plans");
    let text = "[groups.readers]\nmembers = [\"member@example.com\"]\n";
    let first = json!({ "file": "first.toml", "text": text });
    let second = json!({ "file": "second.toml", "text": text, "takes_over": "first.toml" });
    let mut named = Vec::new();
    for file in [first, second] {
        let plan = api.post(&plans, file, &agent).await.good();
        named.push(api.get(&before, &agent).await.good()["files"].clone());
        let apply = format!("{plans}/{}/apply", plan["id"].as_str().unwrap());
        api.post(&apply, json!({}), &agent).await.good();
        named.push(api.get(&before, &agent).await.good()["files"].clone());
    }
    // Planned alone, it has not taken anything over yet.
    let one = in_effect(&["first.toml", "main"]);
    assert_eq!(
        named,
        [
            in_effect(&["main"]),
            one.clone(),
            one,
            in_effect(&["main", "second.toml"])
        ]
    );
}

/// An agent that ends whoever made its key ends itself, and somebody can end their own place. Both are told
/// before.
#[tokio::test]
async fn whoever_ends_themselves_is_told_before() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let admin = api.console(a.admin.person).await;
    let new = json!({ "agent": "helper", "role": "admin", "expires_in_days": 1 });
    let made = api.post(&format!("{HERE}/keys"), new, &admin).await.good();
    let secret = made["secret"].as_str().unwrap().to_owned();
    let person = format!("{HERE}/people/{}", a.admin.membership);
    let before = format!("{person}/departure?before=true");
    let says = async |by: &As| {
        let would = api.get(&before, by).await.good();
        assert_eq!(would["keys"][0]["id"], made["id"], "{would}");
        assert_eq!(
            would["stops_your_key"], would["keys"][0]["is_yours"],
            "{would}"
        );
        (
            would["person"]["is_you"].clone(),
            would["keys"][0]["is_yours"].clone(),
        )
    };
    let agent = As::Key(secret);
    assert_eq!(says(&admin).await, (json!(true), json!(false)));
    assert_eq!(says(&agent).await, (json!(false), json!(true)));
    let other = api.admin(a).await;
    assert_eq!(says(&other).await, (json!(false), json!(false)));
    let ended = api.delete(&person, &agent).await.good();
    assert_eq!(ended["stops_your_key"], true);
    assert_eq!(api.get(&before, &agent).await.status, 401);
}

/// That can be the installation's own, which nobody is to give a bad name.
#[tokio::test]
async fn few_letters_try_a_mail_server_without_a_login() {
    let api = Api::start().await;
    let agent = api.admin(&api.fixture.a).await;
    let mail = format!("{HERE}/mail");
    api.delete(&mail, &agent).await.good();
    let own = json!({ "host": "smtp.example.com", "sender": "login@example.com" });
    let own = api.patch(&mail, own, &agent).await.good();
    assert_eq!(own["notes"][0]["code"], "letters_are_counted");
    let test = format!("{mail}/test");
    let try_it = async |to: &str| api.post(&test, json!({ "address": to }), &agent).await;
    for number in 0..5 {
        // One that did not go does not count.
        assert_eq!(try_it("nobody@example.com").await.good()["sent"], false);
        let good = try_it("robin@example.com").await.good();
        assert_eq!(good["sent"], true, "{number}");
    }
    let refused = try_it("robin@example.com").await;
    let wait: u32 = refused.header("retry-after").parse().unwrap();
    assert!((86_000..=86_400).contains(&wait), "{wait}");
    assert!(refused.json()["fix"].as_str().unwrap().contains("login"));
    assert_eq!(refused.problem(), "too_many_letters");
    let login = json!({
        "host": "smtp.example.com", "port": 465, "login": "hallkeep", "password": "correct-horse-battery",
    });
    let with = api.patch(&mail, login, &agent).await.good();
    assert_eq!(with["notes"], json!([]));
    assert_eq!(try_it("robin@example.com").await.good()["sent"], true);
}

/// The password goes in and never comes out, and to no server but the one it was given for.
#[tokio::test]
async fn the_password_of_a_mail_server_is_never_shown_or_sent_elsewhere() {
    let api = Api::start().await;
    let agent = api.admin(&api.fixture.a).await;
    let mail = format!("{HERE}/mail");
    let removed = api.delete(&mail, &agent).await.good();
    assert_eq!(removed["through"], "installation");
    let test = format!("{mail}/test");
    let to = |to: &str| json!({ "address": to });
    let none = api.post(&test, to("robin@example.com"), &agent).await;
    assert_eq!(none.problem(), "no_own_mail_server");

    let secret = "correct-horse-battery";
    let new = json!({
        "host": "smtp.example.com", "login": "hallkeep", "password": secret,
        "sender": "login@example.com",
    });
    let made = api.patch(&mail, new, &agent).await;
    let first = version(&made);
    let mut said = vec![made.text.clone()];
    let made = made.good();
    let server = &made["server"];
    assert_eq!(
        (&server["port"], &server["security"]),
        (&json!(465), &json!("tls"))
    );
    for (body, code, field) in [
        (
            json!({ "host": "evil.example.com" }),
            "password_needed_again",
            "password",
        ),
        (json!({ "port": 587 }), "password_needed_again", "password"),
        (json!({ "port": 5432 }), "request_wrong", "port"),
        (
            json!({ "security": "none" }),
            "password_needed_again",
            "password",
        ),
        (
            json!({
                "host": "smtp.example.com", "port": 465, "security": "none", "login": "a", "password": "b",
            }),
            "request_wrong",
            "security",
        ),
        (json!({ "login": "other" }), "request_wrong", "login"),
        // Whoever answers an agent would read it without the mark, and it would be kept with it.
        (
            json!({ "login": "hall\u{200b}keep", "password": "b" }),
            "request_wrong",
            "login",
        ),
        (
            json!({ "login": null, "password": "b" }),
            "request_wrong",
            "password",
        ),
        (
            json!({ "host": "smtp.example.com:25" }),
            "request_wrong",
            "host",
        ),
        (
            json!({ "password": format!("{secret}\n") }),
            "request_wrong",
            "password",
        ),
    ] {
        let refused = api.patch(&mail, body.clone(), &agent).await;
        assert_eq!(refused.json()["field"], field, "{body}");
        assert_eq!(refused.problem(), code, "{body}");
        said.push(refused.text);
    }
    // Another password for the same login, and another sender.
    let change = json!({
        "host": "smtp.example.com", "port": 465, "password": format!("{secret}-2"), "sender": "other@example.com",
    });
    let changed = api.patch(&mail, change, &agent).await;
    assert_eq!(changed.header("etag"), etag(first + 1));
    said.push(changed.text);
    said.push(api.get(&mail, &agent).await.text);
    said.push(
        api.get(&format!("{HERE}/audit-log?limit=200"), &agent)
            .await
            .text,
    );
    for said in said {
        assert!(!said.contains(secret), "{said}");
    }
    let kept = "SELECT count(*) FROM mail_settings WHERE position('horse'::bytea in password) > 0";
    assert_eq!(api.fixture.database.value(kept).await, "0");

    let good = api
        .post(&test, to("robin@example.com"), &agent)
        .await
        .good();
    assert_eq!(good, json!({ "sent": true, "reason": null }));
    let bad = api
        .post(&test, to("nobody@example.com"), &agent)
        .await
        .good();
    assert_eq!(bad["sent"], false);
    assert_eq!(bad["reason"]["code"], "mail_recipient_refused");
    for _ in 0..18 {
        api.post(&test, to("robin@example.com"), &agent)
            .await
            .good();
    }
    let much = api.post(&test, to("robin@example.com"), &agent).await;
    assert_eq!(much.problem(), "too_many_letters");
    assert!(!much.header("retry-after").is_empty());
}

/// Somebody else can have named another server meanwhile. So a password says which one it is for, by its name
/// or by the version that was read.
#[tokio::test]
async fn a_mail_password_goes_to_no_server_that_whoever_sent_it_did_not_name() {
    let api = Api::start().await;
    let agent = api.admin(&api.fixture.a).await;
    let mail = format!("{HERE}/mail");
    api.delete(&mail, &agent).await.good();
    let set = async |host: &str| {
        let whole = json!({
            "host": host, "port": 465, "login": "hallkeep", "password": "the first one",
            "sender": "login@example.com",
        });
        api.patch(&mail, whole, &agent).await
    };
    let at = async |version: &str, body: Value| {
        let request = api.request(&Method::PATCH, &mail, &agent).json(&body);
        api.send(request.header("if-match", version)).await
    };
    let kept = async || {
        let kept = "SELECT concat_ws(' ', host, login, version, md5(password)) FROM mail_settings
            WHERE host LIKE 'smtp%'";
        api.fixture.database.value(kept).await
    };
    let new = json!({ "login": "hallkeep", "password": "a", "sender": "login@example.com" });
    let new = api.patch(&mail, new, &agent).await;
    assert_eq!(new.json()["field"], "host", "{}", new.text);
    let read = etag(version(&set("smtp.example.com").await));
    set("smtp.elsewhere.example").await.good();
    let before = kept().await;
    let secret = "correct-horse-battery";
    for body in [
        json!({ "password": secret }),
        json!({ "password": secret, "login": "hallkeep" }),
        json!({ "password": secret, "sender": "other@example.com", "port": 465 }),
    ] {
        // Any version will do is no answer to which server it is for.
        for refused in [
            api.patch(&mail, body.clone(), &agent).await,
            at("*", body.clone()).await,
        ] {
            assert_eq!(refused.json()["field"], "host", "{body}");
            assert_eq!(refused.json()["faults"][0]["code"], "field_missing");
            assert_eq!(refused.problem(), "request_wrong", "{body}");
            // It says which one that would have been.
            assert!(refused.text.contains("smtp.elsewhere.example"));
            assert!(!refused.text.contains(secret));
        }
        assert_eq!(at(&read, body).await.problem(), "version_old");
    }
    // One that is wrong is told once.
    let wrong = json!({ "password": secret, "host": "a b" });
    let wrong = api.patch(&mail, wrong, &agent).await.json();
    assert_eq!(wrong["faults"].as_array().unwrap().len(), 1, "{wrong}");
    assert_eq!(kept().await, before);

    // Its name alone says nothing of the port, which can be another one by now too.
    let port =
        json!({ "port": 2525, "login": "hallkeep", "password": "b", "host": "smtp.example.com" });
    api.patch(&mail, port, &agent).await.good();
    let before = kept().await;
    for body in [
        json!({ "password": secret, "host": "smtp.example.com" }),
        json!({ "password": secret, "host": "smtp.example.com", "security": "tls" }),
    ] {
        for refused in [
            api.patch(&mail, body.clone(), &agent).await,
            at("*", body.clone()).await,
        ] {
            assert_eq!(refused.json()["field"], "port", "{}", refused.text);
            assert_eq!(refused.problem(), "request_wrong", "{body}");
            assert!(refused.text.contains("2525") && !refused.text.contains(secret));
        }
    }
    assert_eq!(kept().await, before);

    // By its name and port it goes there, and nowhere else.
    let named = json!({ "password": secret, "host": "smtp.example.com", "port": 465 });
    let named = api.patch(&mail, named, &agent).await;
    let to =
        "SELECT details->'changes'->-1->>'to' FROM audit_log WHERE kind = 'mail_settings_changed'
        ORDER BY id DESC LIMIT 1";
    let to = api.fixture.database.value(to).await;
    assert_eq!(to, "given for smtp.example.com:465");
    let now = etag(version(&named));
    assert_eq!(named.good()["server"]["host"], "smtp.example.com");
    let there = at(&now, json!({ "password": "another one" })).await.good();
    assert_eq!(there["server"]["host"], "smtp.example.com");
    // What has no password in it needs neither.
    let sender = json!({ "sender": "other@example.com" });
    api.patch(&mail, sender, &agent).await.good();
    let none = api.patch(&mail, json!({ "login": null }), &agent).await;
    assert_eq!(none.good()["server"]["login"], Value::Null);
}

/// Whoever is second writes over the first or is told of them, and never that a right name is none.
#[tokio::test]
async fn two_admins_can_name_the_same_mail_server_for_the_first_time() {
    let api = Api::start().await;
    let agent = api.admin(&api.fixture.a).await;
    let mail = format!("{HERE}/mail");
    let first = json!({ "host": "smtp.example.com", "sender": "login@example.com" });
    let with_password = json!({
        "host": "smtp.example.com", "sender": "login@example.com", "login": "hallkeep", "password": "a",
    });
    for (version, body, second) in [
        (None, &first, Some(200)),
        (Some("\"0\""), &first, Some(412)),
        // Its port is the usual one only where there was no server: somebody can have named another meanwhile.
        (None, &with_password, None),
    ] {
        api.delete(&mail, &agent).await.good();
        let name = async || {
            let request = api.request(&Method::PATCH, &mail, &agent).json(body);
            let request = match version {
                Some(version) => request.header("if-match", version),
                None => request,
            };
            api.send(request).await
        };
        let (one, other) = tokio::join!(name(), name());
        let mut both = [one.status, other.status];
        both.sort_unstable();
        assert_eq!(both[0], 200, "{} {}", one.text, other.text);
        match second {
            Some(second) => assert_eq!(both[1], second, "{} {}", one.text, other.text),
            None => assert_ne!(both[1], 200, "{} {}", one.text, other.text),
        }
    }
}

/// Refusal R26. What an app says of an account is read by people. An agent gets who it is about.
#[tokio::test]
async fn an_agent_reads_nothing_that_an_app_says_of_an_account() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    let (person, agent) = (api.console(a.admin.person).await, api.admin(a).await);
    let path = format!("{HERE}/apps/wiki/provisioning");
    let lines = format!("{path}/preview/{}/lines", ids["preview"]);
    let of: Vec<_> = [&a.member, &a.admin]
        .map(|who| json!({ "member": who.membership }))
        .into();
    let strange = json!({ "kind": "asks", "should": "have", "step": { "matched": {
        "account": { "id": "robin", "user_name": "robin@example.com", "addresses": ["office@example.com"], "is_open": true },
        "by": "account", "strange": [{ "address": "office@example.com", "of": of }],
    } } });
    let strange = format!("UPDATE provisioning_steps SET step = '{strange}'");
    api.fixture.database.run(strange).await;
    let read = api.get(&lines, &person).await;
    assert!(read.text.contains("office@example.com"), "{}", read.text);
    let one = &read.good()["items"][0];
    assert_eq!(one["step"]["strange"][0]["address"], "office@example.com");
    assert_eq!(one["step"]["why"]["code"], "strange_address");
    // Whoever it is about is nobody else.
    let others = one["others"].as_array().unwrap();
    assert!(others.len() == 1 && others[0]["id"] != one["person"]["id"]);
    // That it can be somebody else's comes before all other reasons.
    let unsure = "UPDATE provisioning_steps SET step = step || '{ \"used\": \"unsure\" }'";
    api.fixture.database.run(unsure).await;
    let why = api.get(&lines, &person).await.good()["items"][0]["step"]["why"].clone();
    assert_eq!(why["code"], "can_be_anothers");
    let used = "UPDATE provisioning_steps SET step = step || '{ \"used\": \"yes\" }'";
    api.fixture.database.run(used).await;
    let why = api.get(&lines, &person).await.good()["items"][0]["step"]["why"].clone();
    assert_eq!(why["code"], "still_used");
    // That nobody can see whether it is still used comes after them.
    let perhaps = "UPDATE provisioning_steps SET step = step || '{ \"used\": \"perhaps\" }'";
    api.fixture.database.run(perhaps).await;
    let why = api.get(&lines, &person).await.good()["items"][0]["step"]["why"].clone();
    assert_eq!(why["code"], "strange_address");
    let nothing_else =
        "UPDATE provisioning_steps SET step = jsonb_set(step, '{step,matched,strange}', '[]')
        WHERE step #> '{step,matched}' IS NOT NULL";
    api.fixture.database.run(nothing_else).await;
    let why = api.get(&lines, &person).await.good()["items"][0]["step"]["why"].clone();
    assert_eq!(why["code"], "may_still_be_used");
    // That is all that is said: neither that another organization has the app, nor where.
    let said = "Hallkeep cannot see whether this account is still used.";
    assert_eq!(why["detail"], said);
    let is_told = |word: &str| why.to_string().contains(word);
    assert!(
        !["rganization", "ustomer", "elsewhere too"]
            .into_iter()
            .any(is_told),
        "{why}"
    );
    // Nobody is asked without a reason.
    let nothing = "UPDATE provisioning_steps SET step = '{ \"kind\": \"asks\", \"should\": \"have_none\", \"step\": \"nothing\" }'";
    api.fixture.database.run(nothing).await;
    let why = api.get(&lines, &person).await.good()["items"][0]["step"]["why"].clone();
    assert_eq!(why["code"], "may_be_there");
    let told = api.get(&lines, &agent).await;
    assert!(!told.text.contains("still_used"), "{}", told.text);
    assert!(!told.text.contains("can_be_anothers"), "{}", told.text);
    for theirs in ["office@example.com", "robin@example.com", "strange"] {
        assert!(!told.text.contains(theirs), "{}", told.text);
    }
    let told = told.good()["items"][0].clone();
    assert_eq!(
        (&told["person"], &told["step"]),
        (&one["person"], &Value::Null)
    );
    // The list goes on where it stopped.
    let more = format!(
        "INSERT INTO provisioning_steps (organization_id, preview_id, place, membership_id, step)
        SELECT organization_id, id, 999, NULL, '{{ \"kind\": \"of_others\", \"step\": {{ \"account\": {{ \"id\": \"9\",
            \"user_name\": \"kim@example.com\", \"addresses\": [], \"is_open\": true }}, \"of\": [{{ \"member\": \"{}\" }}] }} }}'
        FROM provisioning_previews",
        a.admin.membership,
    );
    api.fixture.database.run(more).await;
    let whole = api.get(&lines, &person).await.good();
    let (mut each, mut next) = (Vec::new(), String::new());
    loop {
        let page = api
            .get(&format!("{lines}?limit=1{next}"), &person)
            .await
            .good();
        each.extend(page["items"].as_array().unwrap().clone());
        let Some(after) = page["next"].as_str() else {
            break;
        };
        next = format!("&after={after}");
    }
    assert!(each.len() > 2);
    assert_eq!(
        (&json!(each), &whole["next"]),
        (&whole["items"], &Value::Null)
    );
    let nobodys = each.last().unwrap();
    assert_eq!(
        (&nobodys["kind"], &nobodys["person"]),
        (&json!("of_others"), &Value::Null)
    );
    assert_eq!(nobodys["step"]["account"]["id"], "9");
    assert_eq!(
        nobodys["others"][0]["id"],
        json!(a.admin.membership.to_string())
    );
    let of_kind = api.get(&format!("{lines}?kind=of_others"), &person).await;
    assert_eq!(of_kind.good()["items"], json!([nobodys]));
    let wrong = api.get(&format!("{lines}?kind=others"), &person).await;
    assert_eq!(wrong.problem(), "request_wrong");
    let look = async || api.get(&format!("{path}/preview"), &person).await.good();
    assert_eq!(look().await["last"]["asked_for"], json!(false));
    let theirs = format!(
        "UPDATE provisioning_previews SET asked_by = '{}'",
        a.admin.membership
    );
    api.fixture.database.run(theirs).await;
    assert_eq!(look().await["last"]["asked_for"], json!(true));
    for after in ["a", "4294967295"] {
        let wrong = api.get(&format!("{lines}?after={after}"), &person).await;
        assert_eq!(wrong.problem(), "request_wrong", "{after}");
    }
}

/// Refusals R26 and R40. Of how many somebody had said that the account is not theirs is counted by the API, and told of
/// whoever waits. Where an agent asks for the yes, the person who allows it reads it on the page, with their names.
#[tokio::test]
async fn what_is_not_theirs_is_counted_and_told_to_whoever_allows_a_yes() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    let (person, agent) = (api.console(a.admin.person).await, api.admin(a).await);
    let path = format!("{HERE}/apps/wiki/provisioning");
    let robin = a.member.membership;
    let account = json!({ "id": "7", "user_name": "robin", "addresses": [], "is_open": true });
    let close =
        json!({ "close": { "account": account, "by": "account", "strange": [], "how": "delete" } });
    let denied = json!([{ "id": "7", "pointed": [] }]);
    let line =
        json!({ "kind": "delete", "should": "have_none", "step": close, "not_theirs": denied });
    let waits = json!({ "step": close });
    api.fixture
        .database
        .run(format!(
            "SET session_replication_role = replica;
            UPDATE provisioning SET own_workspace = true, said_by_owner = true;
            UPDATE provisioning_steps SET step = '{line}' WHERE membership_id = '{robin}';
            UPDATE provisioning_previews SET counts = '{{ \"delete\": 1, \"match\": 2 }}', agreed_at = now(),
                agreed_by = '{}';
            UPDATE app_accounts SET not_theirs = '{denied}', waits = '{waits}', waits_since = now(),
                seen = '{{ \"should\": \"have_none\" }}', seen_at = now() WHERE membership_id = '{robin}'",
            a.admin.membership
        ))
        .await;

    for who in [&person, &agent] {
        let last = api.get(&format!("{path}/preview"), who).await.good()["last"].clone();
        let (counts, not_theirs) = (&last["counts"], &last["said_not_theirs"]);
        assert_eq!(
            (&counts["delete"], &counts["match"]),
            (&json!(1), &json!(2))
        );
        assert_eq!(
            (&not_theirs["delete"], &not_theirs["match"]),
            (&json!(1), &json!(0))
        );
        let one = api.get(&format!("{path}/waiting"), who).await.good()["items"][0].clone();
        assert_eq!(one["person"]["id"], json!(robin.to_string()));
        assert_eq!(one["said_not_theirs"], true);
    }
    let read = api.get(&format!("{path}/waiting"), &agent).await.good()["items"][0]["read"].clone();

    let preview = format!("{path}/preview/{}/yes", ids["preview"]);
    let accounts = json!({ "accounts": [{ "person": robin, "read": read }] });
    for (at, body, words) in [
        (
            preview,
            json!({ "part": "deletions" }),
            "1 is deleted for good. Nothing brings them back. Somebody had said of \\\"member\\\"",
        ),
        (
            format!("{path}/waiting/yes"),
            accounts,
            "Nothing brings it back. Somebody had said that it is not that of \\\"member\\\"",
        ),
    ] {
        let waits = api.post(&at, body, &agent).await;
        assert_eq!(waits.status, 202, "{}", waits.text);
        assert!(waits.text.contains(words), "{}", waits.text);
    }
    let none = format!("UPDATE app_accounts SET not_theirs = '[]' WHERE membership_id = '{robin}'");
    api.fixture.database.run(none).await;
    let one = api.get(&format!("{path}/waiting"), &person).await.good()["items"][0].clone();
    assert_eq!(one["said_not_theirs"], false);
}

/// Refusals R26 and R40. Whoever says whose the workspace at an app is has read how many accounts that closes, and what
/// becomes of others who use it. An agent's word on it waits for a person, who reads the same.
#[tokio::test]
async fn whoever_says_whose_a_workspace_is_has_read_what_it_closes() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let run = async |sql: String| api.fixture.database.run(sql).await;
    let (person, agent) = (api.console(a.admin.person).await, api.admin(a).await);
    let path = format!("{HERE}/apps/wiki/provisioning");
    let say = format!("{path}/workspace");
    let sentence = "Accounts of whoever loses this app here are then turned off or deleted without asking, also if somebody outside this organization uses them.";
    let note = async || {
        let is = api.get(&path, &person).await.good();
        let note = is["notes"].as_array().unwrap().iter();
        let note = note.clone().find(|one| one["code"] == "workspace_not_said");
        (
            is["own_workspace"].clone(),
            is["closed_when_said"].clone(),
            note.cloned(),
        )
    };
    let close = json!({ "step": { "close": {
        "account": { "id": "robin", "user_name": "robin", "addresses": [], "is_open": true },
        "by": "external_id", "strange": [], "how": "deactivate"
    } } });
    run(format!(
        "UPDATE app_accounts SET waits = '{close}', waits_since = now(), seen_at = now(),
            seen = '{{ \"should\": \"have_none\" }}' WHERE membership_id = '{}'",
        a.member.membership
    ))
    .await;
    let (own, closes, not_said) = note().await;
    assert_eq!((own, closes), (json!(false), json!(1)));
    let not_said = not_said.unwrap();
    assert!(
        not_said["detail"]
            .as_str()
            .unwrap()
            .ends_with("One account waits for that."),
        "{not_said}"
    );
    assert!(
        not_said["fix"].as_str().unwrap().contains(sentence),
        "{not_said}"
    );
    assert!(
        not_said["fix"]
            .as_str()
            .unwrap()
            .contains(&format!("POST {say}")),
        "{not_said}"
    );

    for (body, status, says) in [
        (json!({ "own": true }), 422, "closes"),
        (json!({ "own": true, "closes": -1 }), 422, "closes"),
        (
            json!({ "own": true, "closes": 0 }),
            409,
            "up to 1 App account",
        ),
        (json!({ "closes": 1 }), 422, "own"),
    ] {
        let refused = api.post(&say, body.clone(), &person).await;
        assert_eq!(refused.status, status, "{body} {}", refused.text);
        assert!(refused.text.contains(says), "{body} {}", refused.text);
    }
    let body = json!({ "own": true, "closes": 1 });
    let waits = api.post(&say, body.clone(), &agent).await;
    assert_eq!(waits.status, 202, "{}", waits.text);
    assert!(waits.text.contains(sentence), "{}", waits.text);
    assert!(
        waits
            .text
            .contains("1 account that waits for that is turned off by it."),
        "{}",
        waits.text
    );
    assert_eq!(note().await.0, false);

    let said = api.post(&say, body, &person).await.good();
    assert_eq!(
        (&said["own_workspace"], &said["closed_when_said"]),
        (&json!(true), &json!(0))
    );
    assert_eq!(note().await.2, None);
    let back = api
        .post(&say, json!({ "own": false }), &person)
        .await
        .good();
    assert_eq!(back["own_workspace"], false);

    // For an owner's account only an owner says it.
    let owner = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
        a.organization, a.member.membership, a.roles.owner
    );
    run(owner).await;
    let (_, closes, not_said) = note().await;
    assert_eq!(closes, 0);
    let not_said = not_said.unwrap()["detail"].to_string();
    let words = "deletes none. One account of an owner waits for an owner's word.";
    assert!(not_said.contains(words), "{not_said}");
    let said = api.post(&say, json!({ "own": true, "closes": 0 }), &person);
    let said = said.await.good();
    assert_eq!(
        (&said["own_workspace"], &said["waiting_for_owner"]),
        (&json!(true), &json!(1))
    );
    let mut notes = said["notes"].as_array().unwrap().iter();
    let note = notes
        .find(|one| one["code"] == "owners_accounts_wait")
        .unwrap();
    let words = "a person is still asked about each. One waits now.";
    assert!(note["detail"].as_str().unwrap().ends_with(words), "{note}");

    // An owner says it on top, with how many that closes. The same from an admin changes nothing.
    let owner = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{}', '{}')",
        a.organization, a.shared.membership, a.roles.owner
    );
    run(owner).await;
    let owner = api.console(a.shared.person).await;
    let reads = async |by| {
        let is = api.get(&path, by).await.good();
        let is_told = is["notes"].to_string().contains("owners_accounts_wait");
        (is["closed_when_said"].clone(), is_told)
    };
    assert_eq!(reads(&person).await, (json!(0), true));
    assert_eq!(reads(&owner).await, (json!(1), true));
    let says = async |closes: u32, by| {
        let said = api
            .post(&say, json!({ "own": true, "closes": closes }), by)
            .await;
        said.status
    };
    assert_eq!(says(0, &person).await, 200);
    assert_eq!(says(0, &owner).await, 409);
    assert_eq!(reads(&owner).await, (json!(1), true));
    assert_eq!(says(1, &owner).await, 200);
    assert_eq!(reads(&owner).await, (json!(0), false));
}

/// Refusals R26 and R40. Whoever reads who waits is told what a yes would mean, whose word it takes and why somebody has to
/// look, and is offered no yes that is not taken. An agent gets who it is about, and nothing that an app says.
#[tokio::test]
async fn who_waits_is_told_what_a_yes_would_mean() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    let run = async |sql: String| api.fixture.database.run(sql).await;
    let (person, agent) = (api.console(a.admin.person).await, api.admin(a).await);
    let path = format!("{HERE}/apps/wiki/provisioning");
    let (waiting, yes) = (format!("{path}/waiting"), format!("{path}/waiting/yes"));
    let (robin, admin) = (a.member.membership, a.admin.membership);
    let first = async || api.get(&waiting, &person).await.good()["items"][0].clone();

    let read = api.get(&waiting, &person).await;
    let one = &read.good()["items"][0];
    assert_eq!(one["person"]["id"], json!(robin.to_string()));
    assert_eq!(one["step"]["strange"][0]["address"], "office@example.com");
    assert_eq!(one["step"]["why"]["code"], "strange_address");
    assert_eq!(
        (&one["answer"], &one["may_answer"], &one["needs_role"]),
        (&json!("theirs"), &json!(true), &json!("admin"))
    );
    let told = api.get(&waiting, &agent).await;
    for theirs in ["office@example.com", "robin@example.com", "strange"] {
        assert!(!told.text.contains(theirs), "{}", told.text);
    }
    let told = told.good()["items"][0].clone();
    assert_eq!(
        (&told["person"], &told["step"]),
        (&one["person"], &Value::Null)
    );

    // Each reason, and whether it offers a yes.
    let account = json!({ "id": "robin", "user_name": "robin", "addresses": [], "is_open": true });
    let close = json!({ "close": { "account": account, "by": "account", "strange": [], "how": "deactivate" } });
    let deletes = json!({ "step": { "close": { "account": account, "by": "account", "strange": [], "how": "delete" } } });
    let another = json!({ "unclear": { "another_id": account } });
    for (waits, side, answer, why, trouble) in [
        (
            json!({ "step": another }),
            "have",
            json!("take_over"),
            json!("another_id"),
            Value::Null,
        ),
        (
            json!({ "step": another }),
            "have_none",
            Value::Null,
            json!("another_id"),
            Value::Null,
        ),
        (
            json!({ "step": { "unclear": { "several_accounts": ["1", "2"] } } }),
            "have",
            Value::Null,
            json!("several_accounts"),
            Value::Null,
        ),
        (
            json!({ "may_be_there": account }),
            "have_none",
            Value::Null,
            json!("may_be_there"),
            Value::Null,
        ),
        (
            json!({ "step": close }),
            "have_none",
            json!("turn_off"),
            json!("may_still_be_used"),
            Value::Null,
        ),
        // Nothing is deleted before somebody has said whose the workspace is.
        (
            deletes.clone(),
            "have_none",
            Value::Null,
            json!("may_still_be_used"),
            Value::Null,
        ),
        (
            json!({ "refused": { "why": "The app says no.", "step": null } }),
            "have",
            Value::Null,
            Value::Null,
            json!("The app says no."),
        ),
    ] {
        run(format!(
            "UPDATE app_accounts SET waits = '{waits}', seen = '{{ \"should\": \"{side}\" }}', seen_at = now()
            WHERE membership_id = '{robin}'"
        ))
        .await;
        let one = first().await;
        let step = &one["step"];
        assert_eq!(
            (&one["answer"], &step["why"]["code"], &step["trouble"]),
            (&answer, &why, &trouble),
            "{waits}"
        );
        assert_eq!(one["may_answer"], json!(!answer.is_null()), "{waits}");
        if answer.is_null() {
            let fix = step["why"]["fix"].to_string();
            assert!(!fix.to_lowercase().contains("yes"), "{fix}");
        }
    }
    // The account goes to somebody else here, who gets all that is in it.
    let theirs = json!({ "step": { "unclear": { "somebody_elses": { "who": { "member": admin.to_string() }, "account": account } } } });
    let first_look = "Look in the app first whether anybody still works with it";
    for is_said in [false, true] {
        run(format!(
            "UPDATE provisioning SET own_workspace = {is_said}, said_by_owner = {is_said};
            UPDATE app_accounts SET waits = '{theirs}', seen = '{{ \"should\": \"have\" }}' WHERE membership_id = '{robin}'"
        ))
        .await;
        let one = first().await;
        assert_eq!(one["answer"], "hand_over", "{one}");
        let fix = one["step"]["why"]["fix"].as_str().unwrap();
        assert_eq!(fix.contains(first_look), !is_said, "{fix}");
    }
    // Once it is said whose the workspace is, nothing else is to be looked at.
    run("UPDATE provisioning SET own_workspace = true, said_by_owner = true".to_owned()).await;
    run(format!(
        "UPDATE app_accounts SET waits = '{}', seen = '{{ \"should\": \"have_none\" }}' WHERE membership_id = '{robin}'",
        json!({ "step": close })
    ))
    .await;
    let one = first().await;
    assert_eq!(
        (&one["answer"], &one["step"]["why"]),
        (&json!("turn_off"), &Value::Null)
    );
    // Somebody works with the account that is to be deleted, and is asked whether it is theirs.
    run(format!(
        "UPDATE app_accounts SET waits = '{deletes}', seen = '{{ \"should\": \"have_none\" }}' WHERE membership_id = '{robin}'"
    ))
    .await;
    assert_eq!(first().await["answer"], "delete");
    let asked = json!({ "step": another });
    run(format!(
        "INSERT INTO app_accounts (organization_id, app_id, membership_id, waits, waits_since, seen, seen_at)
        SELECT organization_id, app_id, '{admin}', '{asked}', waits_since + interval '1 microsecond',
            '{{ \"should\": \"have\" }}', now() FROM app_accounts WHERE membership_id = '{robin}'"
    ))
    .await;
    let one = first().await;
    assert_eq!(
        (&one["answer"], &one["step"]["why"]["code"]),
        (&Value::Null, &json!("asked_of_another"))
    );

    // The list goes on where it stopped.
    let page = api.get(&format!("{waiting}?limit=1"), &person).await.good();
    let next = page["next"].as_str().unwrap();
    let rest = format!("{waiting}?limit=1&after={next}");
    let page = api.get(&rest, &person).await.good();
    assert_eq!(
        (&page["items"][0]["person"]["id"], &page["next"]),
        (&json!(admin.to_string()), &Value::Null)
    );
    for after in ["a", "MSAx"] {
        let wrong = api.get(&format!("{waiting}?after={after}"), &person).await;
        assert_eq!(wrong.problem(), "request_wrong", "{after}");
    }

    // Whose word it takes is told by the rule that refuses the yes.
    let is_owner = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{}', '{robin}', '{}')",
        a.organization, a.roles.owner
    );
    run(format!(
        "DELETE FROM app_accounts WHERE membership_id = '{admin}'; {is_owner}"
    ))
    .await;
    let one = |read: &Value| json!({ "accounts": [{ "person": robin.to_string(), "read": read }] });
    let theirs = first().await;
    assert_eq!(
        (
            &theirs["answer"],
            &theirs["may_answer"],
            &theirs["needs_role"]
        ),
        (&json!("delete"), &json!(false), &json!("owner"))
    );
    let refused = api.post(&yes, one(&theirs["read"]), &person).await;
    assert_eq!(refused.problem(), "role_above_own");
    run(format!(
        "DELETE FROM membership_roles WHERE membership_id = '{robin}' AND role_id = '{}'",
        a.roles.owner
    ))
    .await;

    // A yes is to the question that was read. An agent's waits for a person, whatever else agents may do here.
    let counts = async || {
        let is = api.get(&path, &person).await.good();
        (is["waiting"].clone(), is["being_done"].clone())
    };
    assert_eq!(counts().await, (json!(1), json!(0)));
    for (body, code) in [
        (json!({ "accounts": [] }), "request_wrong"),
        (one(&json!("a")), "request_wrong"),
        (one(&json!("A".repeat(43))), "question_outdated"),
    ] {
        assert_eq!(api.post(&yes, body, &person).await.problem(), code);
    }
    let read = first().await["read"].clone();
    let asked = api.post(&yes, one(&read), &agent).await;
    assert_eq!(asked.status, 202, "{}", asked.text);
    let done = api.post(&yes, one(&read), &person).await.good();
    assert_eq!(done, json!({ "agreed": 1 }));
    assert_eq!(counts().await, (json!(0), json!(1)));
    assert_eq!(api.get(&waiting, &person).await.good()["items"], json!([]));

    // Nobody can allow a yes to a preview for longer than it is shown.
    let whole = format!("{path}/preview/{}/yes", ids["preview"]);
    let asked = api.post(&whole, json!({ "part": "usual" }), &agent).await;
    assert_eq!(asked.status, 202, "{}", asked.text);
    let fix = asked.json()["fix"].as_str().unwrap().to_owned();
    assert!(fix.contains("within an hour"), "{fix}");
    let wrong = api.post(&whole, json!({ "part": "all" }), &person).await;
    assert_eq!(wrong.problem(), "request_wrong");

    // That it is not theirs is said of the one that was read, and then nobody waits.
    let close = json!({ "step": close });
    run(format!(
        "UPDATE app_accounts SET waits = '{close}', waits_since = now(), seen = '{{ \"should\": \"have_none\" }}'
        WHERE membership_id = '{robin}'"
    ))
    .await;
    let one = first().await;
    assert_eq!(one["may_say_not_theirs"], true, "{one}");
    let no = format!("{path}/waiting/not-theirs");
    let other = json!({ "person": robin.to_string(), "read": "A".repeat(43) });
    assert_eq!(
        api.post(&no, other, &person).await.problem(),
        "question_outdated"
    );
    let wrong = json!({ "person": robin.to_string() });
    assert_eq!(
        api.post(&no, wrong, &person).await.problem(),
        "request_wrong"
    );
    let body = json!({ "person": robin.to_string(), "read": one["read"] });
    assert_eq!(api.post(&no, body.clone(), &agent).await.status, 202);
    let said = api.post(&no, body, &person).await.good();
    assert_eq!(said["waiting"], 0, "{said}");
    assert_eq!(first().await, Value::Null);
}

/// A first and a last name are set and taken away apart from the name, never as empty text, and where an
/// app that needs them is shown or given, whoever here lacks one is named.
#[tokio::test]
async fn whoever_lacks_a_first_or_a_last_name_is_named_where_it_matters() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let agent = api.admin(a).await;
    let member = format!("{HERE}/people/{}", a.member.membership);
    let app = json!({ "name": "crm", "needs_full_name": true,
        "oidc": { "redirect_addresses": ["https://crm.example.com/back"] } });
    let made = api.post(&format!("{HERE}/apps"), app, &agent).await;
    assert_eq!(made.status, 201, "{}", made.text);
    assert_eq!(made.json()["needs_full_name"], true);
    let give = json!({ "app": "crm", "person": a.member.membership });
    let given = api.post(&format!("{HERE}/access"), give, &agent).await;
    assert_eq!(given.status, 201, "{}", given.text);
    let lacks = json!({ "total": 1,
        "people": [{ "id": a.member.membership.to_string(), "name": "member" }] });
    assert_eq!(given.json()["lacking_names"], lacks);
    let app = format!("{HERE}/apps/crm");
    let lacking = async || api.get(&app, &agent).await.good()["lacking_names"].clone();
    assert_eq!(lacking().await, lacks);
    let names = |person: &Value| (person["given_name"].clone(), person["family_name"].clone());
    let is = api.get(&member, &agent).await.good();
    assert_eq!(names(&is), (Value::Null, Value::Null));

    // What is refused of a name is refused of these.
    let long = "x".repeat(201);
    for wrong in [
        json!({ "given_name": long }),
        json!({ "family_name": "a\u{202e}b" }),
        json!({ "family_name": "two\nlines" }),
        json!({ "given_name": "\u{200b}" }),
        json!({ "given_name": 1 }),
    ] {
        let said = api.patch(&member, wrong.clone(), &agent).await;
        assert_eq!(said.status, 422, "{wrong}: {}", said.text);
    }
    let changed = api
        .patch(&member, json!({ "given_name": " Ada " }), &agent)
        .await;
    assert_eq!(changed.header("etag"), "\"2\"");
    assert_eq!(names(&changed.good()), (json!("Ada"), Value::Null));
    // The name that Hallkeep shows stays, and one of the two is not enough.
    assert_eq!(lacking().await, lacks);
    assert_eq!(
        api.newest(&agent).await,
        "test-admin changed first name of member."
    );
    let changed = api
        .patch(&member, json!({ "family_name": "de la Cruz" }), &agent)
        .await
        .good();
    assert_eq!(names(&changed), (json!("Ada"), json!("de la Cruz")));
    assert_eq!(changed["name"], "member");
    assert_eq!(lacking().await, Value::Null);
    // Empty text and null take one away, and neither is kept or told as text.
    for (body, expected) in [
        (
            json!({ "given_name": "" }),
            (Value::Null, json!("de la Cruz")),
        ),
        (json!({ "family_name": null }), (Value::Null, Value::Null)),
    ] {
        let changed = api.patch(&member, body, &agent).await.good();
        assert_eq!(names(&changed), expected);
    }
    assert_eq!(lacking().await, lacks);
    let kept = format!(
        "SELECT (given_name IS NULL AND family_name IS NULL)::text FROM memberships WHERE id = '{}'",
        a.member.membership
    );
    assert_eq!(api.fixture.database.value(kept).await, "true");
    let off = api
        .patch(&app, json!({ "needs_full_name": false }), &agent)
        .await
        .good();
    assert_eq!(
        (&off["needs_full_name"], &off["lacking_names"]),
        (&json!(false), &Value::Null)
    );

    // Where the two cannot be looked up, the answers say that. No list alone would read as nobody.
    api.patch(&app, json!({ "needs_full_name": true }), &agent)
        .await
        .good();
    let looked = |said: &Value| {
        let not = said["lacking_names_not_looked_up"].clone();
        (said["lacking_names"].clone(), not)
    };
    assert_eq!(looked(&api.get(&app, &agent).await.good()).1, false);
    let gone = "ALTER TABLE memberships RENAME COLUMN given_name TO gone";
    api.fixture.database.run(gone).await;
    let failed = (Value::Null, json!(true));
    assert_eq!(looked(&api.get(&app, &agent).await.good()), failed);
    let give = json!({ "app": "crm", "group": a.group.to_string() });
    let given = api.post(&format!("{HERE}/access"), give, &agent).await;
    assert_eq!(given.status, 201, "{}", given.text);
    assert_eq!(looked(&given.json()), failed);
    // An app that needs neither is not looked up, so nothing fails there.
    let off = api
        .patch(&app, json!({ "needs_full_name": false }), &agent)
        .await
        .good();
    assert_eq!(looked(&off), (Value::Null, json!(false)));
}

/// Refusal: whoever says no to an offer of an organization that has ended since hears what they hear about an offer that
/// nobody made, and not that it has ended. So does whoever says yes.
#[tokio::test]
async fn an_answer_to_an_offer_of_one_that_has_ended_does_not_tell_that_it_has() {
    const THERE: &str = "/api/v1/organizations/org-b";
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let (ours, theirs) = (api.admin(a).await, api.admin(b).await);
    api.post(APPS, wiki2(), &ours).await.good();
    let to = json!({ "to": b.organization });
    let offers = format!("{APPS}/notes/offers");
    let offer = api.post(&offers, to, &ours).await.good();
    let operator = hallkeep_core::Acting::operator(a.organization);
    let ended = api.fixture.store.end_organization(&operator, "org-a").await;
    ended.unwrap();

    let nobodys = uuid::Uuid::now_v7().to_string();
    let log = format!("{THERE}/audit-log");
    let logged = api.get(&log, &theirs).await.good();
    let answers = async |offer: &str| {
        let one = format!("{THERE}/offers/{offer}");
        let yes = format!("{one}/accept");
        let yes = api.post(&yes, json!({}), &theirs).await;
        let no = api.delete(&one, &theirs).await;
        [yes, no].map(|said| {
            let code = said.problem();
            let mut text = said.json();
            text.as_object_mut().unwrap().remove("reference");
            (said.status, code, text.to_string().replace(offer, ""))
        })
    };
    let expected = answers(&nobodys).await;
    assert_eq!(expected[1].0, 404);
    let id = offer["id"].as_str().unwrap();
    // Twice: a no that was refused leaves nothing behind that a second one would find gone.
    assert_eq!(answers(id).await, expected);
    assert_eq!(answers(id).await, expected);
    assert_eq!(api.get(&log, &theirs).await.good(), logged);
}

/// Refusal R40. An app is tried before it is connected, and what cannot be is neither sent anywhere nor written down: the
/// address of some has a key in it.
#[tokio::test]
async fn an_app_is_connected_only_when_it_lets_hallkeep_in() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let person = api.console(a.admin.person).await;
    let path = format!("{HERE}/apps/wiki/provisioning");
    let gone = api.delete(&path, &person).await.good();
    assert_eq!(
        (&gone["state"], &gone["known"]),
        (&json!("not_connected"), &json!(1))
    );
    assert_eq!(codes(&gone["notes"]), ["accounts_stay"]);
    let none = api.get(&path, &person).await.good();
    assert_eq!(none["connection"], Value::Null);
    assert_eq!(none["version"], gone["version"]);
    assert_eq!(codes(&none["notes"]), ["app_not_provisioned"]);
    assert_eq!(
        api.delete(&path, &person).await.problem(),
        "app_not_provisioned"
    );

    let (good, token) = ("https://app.example.com/scim/v2", "sesame-opens-this");
    let log = async || {
        let log = api
            .get(&format!("{HERE}/audit-log?limit=200"), &person)
            .await;
        log.text
    };
    let (before, mut said) = (log().await, Vec::new());
    let long = format!("https://app.example.com/{}", "a".repeat(1024));
    // Not one of these is asked for anything.
    for address in [
        "https://app.example.com/scim?key=sesame-opens-this",
        "https://app.example.com/scim#sesame-opens-this",
        "https://robin:sesame-opens-this@app.example.com/scim",
        "http://app.example.com/scim",
        "ftp://app.example.com/scim",
        "app.example.com/scim",
        "https://app.example.com/sc im",
        "https://app.example.com/\u{a0}scim",
        "",
        &long,
    ] {
        let refused = api
            .patch(
                &path,
                json!({ "address": address, "token": token }),
                &person,
            )
            .await;
        assert_eq!(refused.status, 422, "{address}: {}", refused.text);
        assert_eq!(refused.json()["field"], "address", "{address}");
        assert_eq!(refused.problem(), "request_wrong", "{address}");
        said.push(refused.text);
    }
    for wrong in [
        "",
        "sesame opens",
        "sesame\nopens",
        "s\u{e9}same",
        &"a".repeat(4097),
    ] {
        let refused = api
            .patch(&path, json!({ "address": good, "token": wrong }), &person)
            .await;
        assert_eq!(refused.json()["field"], "token", "{wrong}");
        assert_eq!(refused.problem(), "request_wrong", "{wrong}");
    }
    for (body, field) in [
        (json!({}), "address"),
        (json!({ "address": good }), "token"),
        (json!({ "token": token }), "address"),
        (
            json!({ "address": good, "token": token, "closing": "remove" }),
            "closing",
        ),
        (
            json!({ "address": good, "token": token, "ways": { "changes": "post" } }),
            "ways.changes",
        ),
    ] {
        let refused = api.patch(&path, body.clone(), &person).await;
        assert_eq!(refused.status, 422, "{body}");
        assert_eq!(refused.json()["field"], field, "{body}");
    }
    assert_eq!(api.asked.load(Ordering::SeqCst), 0);
    // These are asked, and do not let it in.
    for (address, token, code, field) in [
        (good, "sesame-refused", "request_wrong", json!("token")),
        (good, "sesame-reads", "request_wrong", json!("token")),
        (
            "https://elsewhere.example.com/scim",
            token,
            "request_wrong",
            json!("address"),
        ),
        (
            "https://page.example.com/scim",
            token,
            "request_wrong",
            json!("address"),
        ),
        (
            "https://silent.example.com/scim",
            token,
            "app_does_not_answer",
            Value::Null,
        ),
        (
            "https://busy.example.com/scim",
            token,
            "app_does_not_answer",
            Value::Null,
        ),
        (
            "https://stuck.example.com/scim",
            token,
            "app_does_not_answer",
            Value::Null,
        ),
    ] {
        let refused = api
            .patch(
                &path,
                json!({ "address": address, "token": token }),
                &person,
            )
            .await;
        assert_eq!(refused.json()["field"], field, "{address}");
        assert_eq!(refused.problem(), code, "{address}");
        assert!(
            refused.text.contains("Nothing was saved"),
            "{}",
            refused.text
        );
        said.push(refused.text);
    }
    assert_eq!(api.asked.load(Ordering::SeqCst), 7);
    assert_eq!(log().await, before);
    assert_eq!(api.get(&path, &person).await.good(), none);

    let new = json!({ "address": good, "token": token, "ways": { "changes": "put" } });
    let made = api.patch(&path, new, &person).await;
    said.push(made.text.clone());
    let first = version(&made);
    let made = made.good();
    assert_eq!(made["state"], "setting_up");
    let still = ["provisioning_not_agreed", "workspace_not_said"];
    assert_eq!(codes(&made["notes"]), still);
    let connection = &made["connection"];
    assert_eq!(
        (&connection["address"], &connection["closing"]),
        (&json!(good), &json!("deactivate"))
    );
    assert_eq!(connection["puts_right"], false);
    // What is left out stays, also of the ways.
    let change = json!({ "puts_right": true, "ways": { "keeps_user_name": false } });
    let changed = api.patch(&path, change, &person).await;
    assert_eq!(changed.header("etag"), etag(first + 1));
    let changed = changed.good()["connection"].clone();
    assert_eq!(changed["ways"]["changes"], "put");
    assert_eq!(changed["ways"]["keeps_user_name"], false);
    assert_eq!(changed["address"], good);
    // The token goes to no host but the one that it was given for, and an address is looked at without one too.
    for (address, code) in [
        ("https://evil.example.com/scim", "token_needed_again"),
        (
            "https://app.example.com/scim?key=sesame-opens-this",
            "request_wrong",
        ),
    ] {
        let refused = api
            .patch(&path, json!({ "address": address }), &person)
            .await;
        assert_eq!(refused.problem(), code, "{address}");
        said.push(refused.text);
    }
    assert_eq!(api.asked.load(Ordering::SeqCst), 8);
    said.push(api.get(&path, &person).await.text);
    said.push(log().await);
    for said in said {
        assert!(!said.contains("sesame"), "{said}");
    }
    let kept = "SELECT count(*) FROM provisioning WHERE position('sesame'::bytea in token) > 0";
    assert_eq!(api.fixture.database.value(kept).await, "0");

    // A token that was tried at one address is not saved with another one, which somebody gave it meanwhile.
    let slow = json!({ "address": "https://slow.example.com/scim", "token": token });
    api.patch(&path, slow, &person).await.good();
    let meanwhile = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let other = json!({ "address": good, "token": "sesame-of-another" });
        api.patch(&path, other, &person).await.good()
    };
    let late = json!({ "address": "https://slow.example.com/scim", "token": token });
    let (late, now) = tokio::join!(api.patch(&path, late, &person), meanwhile);
    assert_eq!(late.problem(), "version_old");
    assert_eq!(api.get(&path, &person).await.good(), now);

    // Whoever has read it before a change has nobody asked, and nothing is saved.
    let asked_before = api.asked.load(Ordering::SeqCst);
    let version = now["version"].as_i64().unwrap();
    let with = async |version: i64, change: Value| {
        let sent = api.request(&Method::PATCH, &path, &person);
        let sent = sent.header("if-match", format!("\"{version}\""));
        api.send(sent.json(&change)).await
    };
    let late = with(version - 1, json!({ "token": token })).await;
    assert_eq!(late.problem(), "version_old");
    assert_eq!(api.asked.load(Ordering::SeqCst), asked_before);
    assert_eq!(api.get(&path, &person).await.good(), now);
    // Nor is a token sent alone to an address that whoever sends it may not have read.
    let alone = api.patch(&path, json!({ "token": token }), &person).await;
    assert_eq!(alone.problem(), "request_wrong");
    assert_eq!(alone.json()["field"], "address");
    assert!(
        alone.text.contains(good) && alone.text.contains(&format!("\\\"{version}\\\"")),
        "{}",
        alone.text
    );
    assert_eq!(api.asked.load(Ordering::SeqCst), asked_before);
    assert_eq!(api.get(&path, &person).await.good(), now);
    with(version, json!({ "closing": "delete" })).await.good();

    // Whoever may not change this app has nobody asked, a key that is good for another app alone too.
    let asked_before = api.asked.load(Ordering::SeqCst);
    let robot = api.admin(a).await;
    let give = json!({ "address": "https://elsewhere.example.com/scim", "token": token });
    let told = api.patch(&path, give.clone(), &robot).await;
    // It is told what a person is, in the words that are written here.
    assert_eq!(told.problem(), "request_wrong");
    assert!(!told.text.contains("302"), "{}", told.text);
    assert_eq!(api.asked.load(Ordering::SeqCst), asked_before + 1);
    let another = "INSERT INTO apps (id, organization_id, issuer_id, name, title)
        SELECT gen_random_uuid(), organization_id, issuer_id, 'notes', 'Notes' FROM apps WHERE id = '{app}';
        SET session_replication_role = replica;
        UPDATE keys SET only_named_apps = true WHERE organization_id = '{organization}';
        INSERT INTO key_apps (organization_id, key_id, app_id) SELECT k.organization_id, k.id, a.id
            FROM keys k JOIN apps a ON a.organization_id = k.organization_id AND a.name = 'notes'
            WHERE k.organization_id = '{organization}'";
    let another = another.replace("{app}", &a.app.to_string());
    let another = another.replace("{organization}", &a.organization.to_string());
    api.fixture.database.run(another).await;
    let narrow = api.patch(&path, give, &robot).await;
    assert_eq!(narrow.problem(), "other_apps");
    assert_eq!(api.asked.load(Ordering::SeqCst), asked_before + 1);

    // No more than so many are tried for one organization, and another one has its own.
    let give = json!({ "address": good, "token": token });
    for _ in 0..3 {
        api.patch(&path, give.clone(), &person).await.good();
    }
    let much = api.patch(&path, give.clone(), &person).await;
    assert!(!much.header("retry-after").is_empty());
    assert_eq!(much.problem(), "too_many_requests");
    assert_eq!(api.asked.load(Ordering::SeqCst), 15);
    let other = api.console(api.fixture.b.admin.person).await;
    let theirs = path.replace("org-a", "org-b");
    let theirs = api.patch(&theirs, give, &other).await;
    assert_ne!(theirs.status, 429, "{}", theirs.text);
}

/// Refusal R40. A second app is not connected at the place of another one of the organization, which is named. Nobody is
/// asked anything, and nothing says that somebody else has an app there.
#[tokio::test]
async fn two_apps_are_not_connected_at_one_place() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let sql = "SET session_replication_role = replica; UPDATE provisioning SET address = 'https://wiki.example.com/scim'";
    api.fixture.database.run(sql).await;
    let person = api.console(a.admin.person).await;
    let agent = api.admin(a).await;
    let second = json!({ "name": "second", "title": "Second",
        "oidc": { "redirect_addresses": ["https://second.example.com/callback"] } });
    api.post(&format!("{HERE}/apps"), second, &person)
        .await
        .good();
    let path = format!("{HERE}/apps/second/provisioning");
    let to = |address: &str| json!({ "address": address, "token": "sesame" });
    // Where the wiki is, however the address is written.
    for by in [&person, &agent] {
        for address in [
            "https://wiki.example.com/scim",
            "https://WIKI.example.com:443/scim/",
        ] {
            let refused = api.patch(&path, to(address), by).await;
            assert_eq!(
                (refused.status, refused.problem()),
                (409, "address_connected".into()),
                "{address}"
            );
            assert!(refused.text.contains("\\\"wiki\\\""), "{}", refused.text);
        }
    }
    assert_eq!(api.asked.load(Ordering::SeqCst), 0);
    // Without a token no app is asked, and it is refused all the same.
    api.patch(&path, to("https://wiki.example.com/other"), &person)
        .await
        .good();
    let moved = json!({ "address": "https://wiki.example.com/scim" });
    assert_eq!(
        api.patch(&path, moved, &person).await.problem(),
        "address_connected"
    );
    // The other organization has its app at the same place, which nobody here is told.
    api.delete(&format!("{HERE}/apps/wiki/provisioning"), &person)
        .await
        .good();
    let made = api
        .patch(&path, to("https://wiki.example.com/scim"), &person)
        .await;
    assert_eq!(made.good()["state"], "setting_up");
}

#[tokio::test]
async fn the_people_of_one_role_are_listed_for_whoever_sees_roles_there() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let owners = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{o}', '{}', '{r}'), ('{o}', '{}', '{r}')",
        a.admin.membership,
        a.member.membership,
        o = a.organization,
        r = a.roles.owner
    );
    api.fixture.database.run(owners).await;
    let people = "/api/v1/organizations/org-a/people";
    let filtered = format!("{people}?role=owner");
    let ids = |said: &Value| -> BTreeSet<String> {
        let items = said["items"].as_array().unwrap().iter();
        items
            .map(|one| one["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let owners = BTreeSet::from([
        a.admin.membership.to_string(),
        a.member.membership.to_string(),
    ]);

    // The filter tells nothing that the list does not: whoever reads it reads everybody's roles. So does an app's key.
    let (_, auditor) = api.key(a.organization, Role::Auditor).await;
    let (_, helper) = api.key(a.organization, Role::Helper).await;
    let session = api.console(a.admin.person).await;
    let secret = RandomToken::new(TokenKind::Key).unwrap();
    let key = NewKey {
        agent: "app".to_owned(),
        role: Some(Role::Admin),
        read_only: false,
        apps: Some(vec![Ref::Id(a.app)]),
        expires_at: OffsetDateTime::now_utc() + Duration::HOUR,
        may_end_sooner: false,
        hash: *secret.hash().as_bytes(),
    };
    let by = Acting::operator(a.organization);
    let now = OffsetDateTime::now_utc();
    api.fixture
        .store
        .add_key(&by, &key, None, now)
        .await
        .unwrap();
    let app = As::Key(secret.expose().to_owned());
    for by in [&auditor, &helper, &session, &app] {
        let all = api.get(people, by).await.good();
        for one in all["items"].as_array().unwrap() {
            assert!(one["roles"].is_array(), "{one}");
        }
        let said = api.get(&filtered, by).await.good();
        assert_eq!(
            (ids(&said), said["total"].as_u64()),
            (owners.clone(), Some(2))
        );
    }

    // It goes on where it stopped.
    let first = api
        .get(&format!("{filtered}&limit=1"), &auditor)
        .await
        .good();
    let next = first["next"].as_str().unwrap();
    let second = format!("{filtered}&limit=1&after={next}");
    let second = api.get(&second, &auditor).await.good();
    assert_eq!(second["next"], Value::Null);
    assert_eq!(&ids(&first) | &ids(&second), owners);

    // Whoever does not read the list does not read it so either.
    let (_, member) = api.key(a.organization, Role::Member).await;
    for by in [&member, &As::Nobody] {
        let (without, with) = (api.get(people, by).await, api.get(&filtered, by).await);
        assert_eq!(
            (with.status, with.problem()),
            (without.status, without.problem())
        );
        assert_ne!(with.status, 200);
    }

    // Said as every wrong parameter is.
    for wrong in ["boss", "Owner", "owner,admin", "member", ""] {
        let said = api.get(&format!("{people}?role={wrong}"), &auditor).await;
        assert_eq!(
            (said.status, said.problem().as_str()),
            (422, "request_wrong"),
            "{wrong}"
        );
        let fault = &said.json()["faults"][0];
        assert_eq!(fault["field"], "role", "{}", said.text);
        for role in Role::ALL {
            let is_named = fault["fix"].as_str().unwrap().contains(role.as_str());
            assert_eq!(is_named, role != Role::Member, "{}", said.text);
        }
    }
}
