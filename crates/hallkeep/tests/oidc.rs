//! Apps that sign people in, against the running program. An app here knows nothing but its client
//! id, its secret and the issuer, and does what the standard says.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod ended;
mod explained;
mod outside;
mod support;
#[path = "../src/mail/test_server.rs"]
mod test_server;

use std::collections::BTreeMap;

use aws_lc_rs::digest::{SHA256, digest};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{AppId, PersonId, Sessions, SignedInBy};
use hallkeep_keys::{RandomToken, TokenHash, TokenKind};
use hallkeep_store::testing::until;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::Url;
use serde_json::{Value, json};
use support::{BROWSER, Browser, ISSUER, Page, Passkey, SESSION, Server, text};
use test_server::{Answers, Security, TestServer};
use time::OffsetDateTime;

const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const ALL_SCOPES: &str = "openid profile email groups roles";

struct App {
    id: AppId,
    client_id: String,
    secret: Option<String>,
    redirect: String,
}

/// An app that everyone who is here now has access to.
async fn connect(server: &Server, name: &str, secret: bool) -> App {
    let id = AppId::new();
    let secret = secret.then(|| RandomToken::new(TokenKind::AppSecret).unwrap());
    let hash = secret.as_ref().map_or("NULL".to_owned(), |secret| {
        let hash = secret.hash();
        let hex: String = hash.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
        format!("decode('{hex}', 'hex')")
    });
    let short = name.to_lowercase();
    let redirect = format!("https://{short}.example.com/callback");
    server
        .database
        .run(format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT '{id}', o.id, i.id, '{short}', '{name}' FROM organizations o, issuers i;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT id, '{id}', id FROM organizations;
            INSERT INTO oidc_connections (organization_id, app_id, client_id, client_secret_hash,
                redirect_addresses)
            SELECT id, '{id}', '{id}', {hash}, '{{{redirect}}}' FROM organizations;
            INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{id}', id FROM memberships"
        ))
        .await;
    // Setup is told before the first signing key is made, which takes a moment.
    let mut browser = server.browser();
    for _ in 0..1000 {
        if browser.get("/oauth/keys").await.status == 200 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    App {
        id,
        client_id: id.to_string(),
        secret: secret.map(|secret| secret.expose().to_owned()),
        redirect,
    }
}

fn challenge() -> String {
    text(digest(&SHA256, VERIFIER.as_bytes()).as_ref())
}

/// `fields` with each of `changes` in its place. One that is empty is left out.
fn changed(fields: Vec<(&str, String)>, changes: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut fields: BTreeMap<_, _> = fields
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    for (name, value) in changes {
        fields.insert((*name).to_owned(), (*value).to_owned());
    }
    fields.retain(|_, value| !value.is_empty());
    fields.into_iter().collect()
}

impl App {
    fn asks(&self, changes: &[(&str, &str)]) -> Vec<(String, String)> {
        let fields = vec![
            ("client_id", self.client_id.clone()),
            ("redirect_uri", self.redirect.clone()),
            ("response_type", "code".to_owned()),
            ("scope", ALL_SCOPES.to_owned()),
            ("state", "the app's state & more".to_owned()),
            ("nonce", "the app's nonce".to_owned()),
            ("code_challenge", challenge()),
            ("code_challenge_method", "S256".to_owned()),
        ];
        changed(fields, changes)
    }

    /// Where the app sends someone.
    fn asking(&self, changes: &[(&str, &str)]) -> String {
        let mut url = Url::parse(ISSUER).unwrap();
        url.query_pairs_mut().extend_pairs(self.asks(changes));
        format!("/oauth/authorize?{}", url.query().unwrap())
    }

    /// What came back to the app. The page has to have sent the browser to it.
    fn answer(&self, page: &Page) -> BTreeMap<String, String> {
        assert_eq!(page.status, 303, "{}", page.body);
        let to = page.header("location");
        assert!(to.starts_with(&format!("{}?", self.redirect)), "{to}");
        let there = Url::parse(to).unwrap();
        let answer: BTreeMap<_, _> = there.query_pairs().into_owned().collect();
        // Refusal R6, for every answer in these tests.
        assert_eq!(answer.get("iss").map(String::as_str), Some(ISSUER), "{to}");
        assert_eq!(answer["state"], "the app's state & more");
        assert_eq!(page.header("cache-control"), "no-store");
        answer
    }

    fn error(&self, page: &Page) -> String {
        let answer = self.answer(page);
        assert!(!answer.contains_key("code"));
        let detail = &answer["error_description"];
        // What the standard allows in it.
        let fits = |letter: char| matches!(letter, ' '..='~') && !matches!(letter, '"' | '\\');
        assert!(!detail.is_empty() && detail.chars().all(fits), "{detail}");
        answer["error"].clone()
    }

    fn code(&self, page: &Page) -> String {
        self.answer(page)["code"].clone()
    }

    /// The app with the secret in the header, as most do it.
    fn caller(&self, server: &Server) -> Browser {
        let caller = server.browser();
        match &self.secret {
            Some(secret) => caller.with("authorization", &basic(&self.client_id, secret)),
            None => caller,
        }
    }

    fn exchanges(&self, code: &str, changes: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut fields = vec![
            ("grant_type", "authorization_code".to_owned()),
            ("code", code.to_owned()),
            ("redirect_uri", self.redirect.clone()),
            ("code_verifier", VERIFIER.to_owned()),
        ];
        if self.secret.is_none() {
            fields.push(("client_id", self.client_id.clone()));
        }
        changed(fields, changes)
    }

    async fn exchange(&self, server: &Server, code: &str, changes: &[(&str, &str)]) -> Page {
        let fields = self.exchanges(code, changes);
        send(&mut self.caller(server), "/oauth/token", &fields).await
    }

    async fn tokens(&self, server: &Server, code: &str) -> Value {
        let page = answered(|| self.exchange(server, code, &[])).await;
        assert_eq!(page.status, 200, "{}", page.body);
        page.json()
    }
}

fn basic(client_id: &str, secret: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{client_id}:{secret}")))
}

async fn send(browser: &mut Browser, path: &str, fields: &[(String, String)]) -> Page {
    let fields: Vec<_> = fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    browser.send_form(path, &fields).await
}

/// The first answer to what was asked. A slow server may say that it has none at the moment, and whoever
/// reads that asks again.
async fn answered<F: Future<Output = Page>>(ask: impl Fn() -> F) -> Page {
    for _ in 0..100 {
        let page = ask().await;
        if page.status != 503 {
            return page;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the server has had no answer for a hundred times");
}

/// The same for a page that somebody opens.
async fn shown(browser: &mut Browser, path: &str) -> Page {
    for _ in 0..100 {
        let page = browser.get(path).await;
        if page.status != 503 {
            return page;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the server has had no page for a hundred times");
}

fn bearer(server: &Server, token: &Value) -> Browser {
    let token = token.as_str().unwrap();
    server
        .browser()
        .with("authorization", &format!("Bearer {token}"))
}

async fn userinfo(server: &Server, token: &Value) -> Page {
    bearer(server, token).get("/oauth/userinfo").await
}

/// The error of an answer to an app's own request, after a look at whether it is whole.
fn refused(page: &Page) -> (u16, String) {
    assert_eq!(page.header("content-type"), "application/json");
    assert_eq!(page.header("cache-control"), "no-store");
    let said = page.json();
    let text = |name: &str| said[name].as_str().unwrap_or_default().to_owned();
    assert!(!text("error_description").is_empty(), "{said}");
    assert!(!page.body.contains("hk_"), "{said}");
    (page.status, text("error"))
}

/// The claims of a token, checked by a library that knows nothing of ours.
async fn claims(server: &Server, app: &App, token: &Value, typ: &str) -> Value {
    let token = token.as_str().unwrap();
    let keys = server.browser().get("/oauth/keys").await;
    let keys: JwkSet = serde_json::from_str(&keys.body).unwrap();
    let header = decode_header(token).unwrap();
    assert_eq!(header.typ.as_deref(), Some(typ));
    assert_eq!(header.alg, Algorithm::RS256);
    let key = keys.find(header.kid.as_deref().unwrap()).unwrap();
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[&app.client_id]);
    validation.set_issuer(&[ISSUER]);
    validation.set_required_spec_claims(&["iss", "sub", "aud", "exp"]);
    let key = DecodingKey::from_jwk(key).unwrap();
    decode::<Value>(token, &key, &validation).unwrap().claims
}

/// What the audit log says under the number that is on the page.
async fn logged(server: &Server, page: &Page) -> Value {
    let (_, number) = page.body.split_once("give them this number: ").unwrap();
    entry(server, &number[..9]).await
}

/// In an organization's log, when it is in one.
async fn entry(server: &Server, reference: &str) -> Value {
    let entry = server.database.value(format!(
        "SELECT details || jsonb_build_object('kind', kind, 'told', organization_id IS NOT NULL,
            'by', actor_name)
        FROM audit_log l WHERE reference = '{reference}' AND (organization_id IS NOT NULL OR
            NOT EXISTS (SELECT FROM audit_log WHERE reference = l.reference AND organization_id IS NOT NULL))"
    ));
    serde_json::from_str(&entry.await).unwrap()
}

/// The same for what was told to the app, which has the number at the end of what is wrong.
async fn told(server: &Server, app: &App, page: &Page) -> Value {
    let detail = app.answer(page)["error_description"].clone();
    let (_, number) = detail.split_once(" Reference ").unwrap();
    entry(server, &number[..9]).await
}

/// And in an answer to the app itself.
async fn noted(server: &Server, page: &Page) -> Value {
    entry(server, page.json()["reference"].as_str().unwrap()).await
}

async fn count(server: &Server, table: &str) -> String {
    let count = format!("SELECT count(*) FROM {table}");
    server.database.value(count).await
}

/// Sends someone without a session through the sign-in page and back.
async fn through_sign_in(browser: &mut Browser, passkey: &mut Passkey, path: &str) -> Page {
    let sign_in = browser.get(path).await.onward();
    assert!(sign_in.starts_with("/sign-in?request="), "{sign_in}");
    let done = browser.sign_in(&sign_in, passkey).await.onward();
    assert!(done.starts_with("/oauth/continue?request="), "{done}");
    browser.get(&done).await
}

#[tokio::test]
async fn an_app_signs_someone_in_knowing_only_the_issuer() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;

    let found = server
        .browser()
        .get("/.well-known/openid-configuration")
        .await;
    let found = found.json();
    assert_eq!(found["issuer"], ISSUER);
    let path = |name: &str| {
        let address = found[name].as_str().unwrap();
        address.strip_prefix(ISSUER).unwrap().to_owned()
    };
    assert_eq!(path("authorization_endpoint"), "/oauth/authorize");
    assert_eq!(path("jwks_uri"), "/oauth/keys");
    let listed = |name: &str, one: &str| found[name].as_array().unwrap().contains(&json!(one));
    assert!(listed("id_token_signing_alg_values_supported", "RS256"));
    assert!(listed("token_endpoint_auth_methods_supported", "none"));
    assert_eq!(found["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(found["response_types_supported"], json!(["code"]));

    let began = OffsetDateTime::now_utc().unix_timestamp();
    let mut browser = server.browser();
    let page = through_sign_in(&mut browser, &mut passkey, &app.asking(&[])).await;
    let code = app.code(&page);
    let answer = app.exchange(&server, &code, &[]).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(answer.header("cache-control"), "no-store");
    let tokens = answer.json();
    assert_eq!(tokens["token_type"], "Bearer");
    assert_eq!(tokens["expires_in"], 300);
    assert_eq!(tokens["scope"], ALL_SCOPES);

    let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
    let number = |claims: &Value, name: &str| claims[name].as_i64().unwrap();
    assert_eq!(id["aud"], app.client_id.as_str());
    assert_eq!(id["nonce"], "the app's nonce");
    assert_eq!(number(&id, "exp") - number(&id, "iat"), 300);
    assert!((began - 1..=number(&id, "iat")).contains(&number(&id, "auth_time")));
    assert_eq!(
        (&id["acr"], &id["amr"]),
        (&json!("phr"), &json!(["mfa", "pop"]))
    );
    let access = tokens["access_token"].as_str().unwrap();
    let hash = digest(&SHA256, access.as_bytes());
    assert_eq!(id["at_hash"], text(&hash.as_ref()[..16]));
    // What was asked for with a scope is at userinfo, and nothing here says more than it has to.
    let names: Vec<_> = id.as_object().unwrap().keys().cloned().collect();
    let expected = [
        "acr",
        "amr",
        "at_hash",
        "aud",
        "auth_time",
        "exp",
        "iat",
        "iss",
        "nonce",
        "organization",
        "sid",
        "sub",
    ];
    assert_eq!(names, expected);
    for name in names {
        assert!(listed("claims_supported", &name), "{name}");
    }
    let through = "SELECT json_build_object('id', id, 'name', name, 'title', title)
        FROM organizations";
    let through = server.database.value(through).await;
    let through: Value = serde_json::from_str(&through).unwrap();
    assert_eq!(id["organization"], through);

    let access = claims(&server, &app, &tokens["access_token"], "at+jwt").await;
    assert_eq!((&access["sub"], &access["sid"]), (&id["sub"], &id["sid"]));
    assert_eq!(number(&access, "exp") - number(&access, "iat"), 300);
    assert_eq!(access["client_id"], app.client_id.as_str());
    // For an API that asks nobody: which organization, and nothing of it that can change.
    assert_eq!(access["organization"], json!({ "id": through["id"] }));
    assert!(access.get("roles").is_none() && access.get("groups").is_none());

    let told = userinfo(&server, &tokens["access_token"]).await;
    assert_eq!(told.status, 200, "{}", told.body);
    // Setup did not check the address, so there is none to tell.
    let expected = json!({
        "sub": id["sub"], "name": "Robin Vega", "groups": [], "roles": [], "organization": through,
    });
    assert_eq!(told.json(), expected);
    let token = tokens["access_token"].as_str().unwrap();
    let form = [("access_token", token)];
    let posted = server.browser().send_form("/oauth/userinfo", &form).await;
    assert_eq!(posted.json(), expected);

    // The same person, and only when the app asks for them.
    let page = browser.get(&app.asking(&[("scope", "openid")])).await;
    let again = app.tokens(&server, &app.code(&page)).await;
    let second = claims(&server, &app, &again["id_token"], "JWT").await;
    assert_eq!(second["sub"], id["sub"]);
    assert_ne!(second["sid"], id["sid"]);
    let told = userinfo(&server, &again["access_token"]).await.json();
    assert_eq!(told, json!({ "sub": id["sub"], "organization": through }));
    // It is not Hallkeep's own id, which an organization could compare with another's.
    let own = server.database.value("SELECT id FROM people").await;
    assert_ne!(id["sub"], own.as_str());

    let log = "SELECT string_agg(actor || ' ' || (details -> 'scopes'), ', ' ORDER BY id)
        FROM audit_log WHERE kind = 'app_opened' AND organization_id IS NOT NULL";
    assert_eq!(
        server.database.value(log).await,
        r#"person ["openid", "profile", "email", "groups", "roles"], person ["openid"]"#
    );
}

/// The address that an organization wrote down for its member is never told, and theirs once it is
/// known to be theirs.
#[tokio::test]
async fn an_address_is_told_only_when_the_person_showed_it_to_be_theirs() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let claimed = r#"{"id_token": {"email": null, "email_verified": {"essential": true}}}"#;
    let path = app.asking(&[("claims", claimed)]);
    for (sql, expected) in [
        ("UPDATE person_emails SET verified_at = NULL", None),
        (
            "UPDATE person_emails SET verified_at = now()",
            Some("robin@example.com"),
        ),
    ] {
        server.database.run(sql).await;
        let page = browser.get(&path).await;
        let tokens = app.tokens(&server, &app.code(&page)).await;
        let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
        let told = userinfo(&server, &tokens["access_token"]).await.json();
        for claims in [id, told] {
            assert_eq!(claims.get("email").and_then(Value::as_str), expected);
            let verified = claims.get("email_verified").and_then(Value::as_bool);
            assert_eq!(verified, expected.map(|_| true));
        }
        // Whoever wonders why the app has no address finds it in the log.
        let logged = "SELECT details ->> 'email' FROM audit_log WHERE kind = 'app_opened'
            ORDER BY id DESC LIMIT 1";
        let says = expected.map_or("not_shown", |_| "told");
        assert_eq!(server.database.value(logged).await, says);
    }
    // Who did not ask for it misses nothing.
    let none = "UPDATE person_emails SET verified_at = NULL";
    server.database.run(none).await;
    app.code(&browser.get(&app.asking(&[("scope", "openid")])).await);
    let logged = "SELECT count(*) FROM audit_log WHERE details ? 'email'";
    assert_eq!(server.database.value(logged).await, "2");
}

/// The addresses of these that it is written down of that the wiki was told them.
async fn kept_as_told(server: &Server) -> String {
    let kept = "SELECT coalesce(string_agg(one, ' ' ORDER BY one), '')
        FROM unnest('{robin@example.com,later@example.com,old@example.com}'::text[]) one
        WHERE EXISTS (SELECT FROM told_addresses t JOIN apps a ON a.id = t.app_id
            WHERE a.name = 'wiki' AND t.address = told_address(a.id, one))";
    server.database.value(kept).await
}

/// Refusal R40. Whether an account in an app can be somebody's is told by the addresses that the app was told of them, so
/// each is written down where it is told, and none that was not.
#[tokio::test]
async fn an_address_is_kept_as_told_where_an_app_is_told_it() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    server
        .database
        .run("UPDATE person_emails SET verified_at = now(); UPDATE oidc_connections SET offline_access = true")
        .await;
    let forgets = "DELETE FROM told_addresses";
    let opens = async |browser: &mut Browser, scope: &str| {
        let page = browser.get(&app.asking(&[("scope", scope)])).await;
        app.tokens(&server, &app.code(&page)).await
    };

    // An app that does not ask is not told, neither here nor there.
    let tokens = opens(&mut browser, "openid profile").await;
    userinfo(&server, &tokens["access_token"]).await;
    assert_eq!(kept_as_told(&server).await, "");
    // By default only userinfo has it, so the code alone tells nothing.
    let tokens = opens(&mut browser, "openid email offline_access").await;
    assert_eq!(kept_as_told(&server).await, "");
    for _ in 0..2 {
        let told = userinfo(&server, &tokens["access_token"]).await.json();
        assert_eq!(told["email"], "robin@example.com");
        assert_eq!(kept_as_told(&server).await, "robin@example.com");
        assert_eq!(count(&server, "told_addresses").await, "1");
    }

    server.database.run(forgets).await;
    let in_id_token = "UPDATE oidc_connections SET profile_in_id_token = true";
    server.database.run(in_id_token).await;
    let tokens = opens(&mut browser, "openid email offline_access").await;
    assert_eq!(kept_as_told(&server).await, "robin@example.com");

    // They show another one since. The app hears of it with the next refresh, and goes on knowing the first.
    let later = "UPDATE person_emails SET address = 'Later@example.com';
        UPDATE memberships SET address = 'Later@example.com', address_said = true";
    let later = format!("SET session_replication_role = replica; {later}");
    server.database.run(&later).await;
    let id = app.id.to_string();
    let fields = [
        ("grant_type", "refresh_token"),
        ("refresh_token", tokens["refresh_token"].as_str().unwrap()),
        ("client_id", &id),
        ("client_secret", app.secret.as_ref().unwrap()),
    ];
    // The second time the same token is answered again, as to an app that did not get the first answer.
    for _ in 0..2 {
        let new = server.browser().send_form("/oauth/token", &fields).await;
        assert_eq!(new.status, 200, "{}", new.body);
        let said = claims(&server, &app, &new.json()["id_token"], "JWT").await;
        assert_eq!(said["email"], "Later@example.com");
        let kept = kept_as_told(&server).await;
        assert!(kept.contains("later@example.com"), "{kept}");
        server.database.run("DELETE FROM told_addresses WHERE address = told_address(app_id, 'later@example.com')").await;
    }
    assert_eq!(kept_as_told(&server).await, "robin@example.com");

    // An app that knew them by an address before is told that one as their id, whatever it asks for.
    server.database.run(forgets).await;
    let kept = "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
        SELECT organization_id, id, (SELECT id FROM people), 'Old@example.com' FROM apps WHERE name = 'wiki'";
    server.database.run(kept).await;
    opens(&mut browser, "openid").await;
    assert_eq!(kept_as_told(&server).await, "old@example.com");
}

/// Nobody is kept out of an app because it cannot be written down which address it is told.
#[tokio::test]
async fn an_app_is_told_an_address_also_where_it_cannot_be_written_down() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    let page = browser.get(&app.asking(&[("scope", ALL_SCOPES)])).await;
    let tokens = app.tokens(&server, &app.code(&page)).await;
    server.only_reads(true).await;
    let page = userinfo(&server, &tokens["access_token"]).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert_eq!(page.json()["email"], "robin@example.com");
    let logged = server.logged().await;
    assert!(logged.contains("address_told_not_noted"), "{logged}");
    server.only_reads(false).await;
    assert_eq!(kept_as_told(&server).await, "");
    // It is written down as soon as it can be.
    userinfo(&server, &tokens["access_token"]).await;
    assert_eq!(kept_as_told(&server).await, "robin@example.com");
}

/// Changes the owner's address, as an admin would.
async fn write(browser: &mut Browser, server: &Server, address: &str) {
    let member = "SELECT m.id FROM memberships m JOIN organizations o ON o.id = m.organization_id
        WHERE o.name = 'northwind-dental' AND m.name LIKE 'Robin%'";
    let member = server.database.value(member).await;
    let here = format!("/api/v1/organizations/northwind-dental/people/{member}");
    let changed = browser.patch(&here, &json!({ "address": address })).await;
    assert_eq!(changed.status, 200, "{}", changed.body);
}

/// What an app is told of the address, with a code.
async fn address_told(server: &Server, app: &App, page: &Page) -> Value {
    let tokens = app.tokens(server, &app.code(page)).await;
    let told = userinfo(server, &tokens["access_token"]).await.json();
    let logged =
        "SELECT coalesce(details ->> 'email', 'not asked') FROM audit_log WHERE kind = 'app_opened'
        ORDER BY id DESC LIMIT 1";
    let logged = server.database.value(logged).await;
    assert_eq!(logged == "told", told.get("email").is_some(), "{logged}");
    told["email"].clone()
}

/// The page that asks, on the way into an app.
async fn asked_first(browser: &mut Browser, app: &App) -> (String, Page) {
    let path = app.asking(&[("scope", "openid email")]);
    let to = browser.get(&path).await.onward();
    assert!(to.starts_with("/address?request="), "{to}");
    let page = browser.get(&to).await;
    assert_eq!(page.status, 200, "{}", page.body);
    (to, page)
}

/// A request can name another organization than the app's. The button for that one's login says whose it is.
#[tokio::test]
async fn a_button_for_an_outside_login_says_whose_it_is() {
    let server = Server::start().await;
    server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let other = hallkeep_core::OrganizationId::new();
    let made = format!(
        "INSERT INTO organizations (id, name, title) VALUES ('{other}', 'other', 'The Other Company')"
    );
    server.database.run(made).await;
    server.database.outside_login(other).await;
    let button = "<small>The login of The Other Company</small>";
    for (names, is_there) in [
        (vec![("organization", other.to_string())], true),
        (vec![], false),
    ] {
        let names: Vec<_> = names
            .iter()
            .map(|(name, is)| (*name, is.as_str()))
            .collect();
        let mut stranger = server.browser();
        let to = stranger.get(&app.asking(&names)).await.onward();
        let page = stranger.get(&to).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert_eq!(page.body.contains(button), is_there, "{}", page.body);
        assert_eq!(page.body.contains("/outside/go/"), is_there);
    }
}

/// Where an organization takes the login that the app's maker has for its customers, and nothing of the person's own
/// would do, the page that turns them away offers that login.
#[tokio::test]
async fn whoever_has_nothing_that_would_do_is_offered_the_login_of_the_apps_maker() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let own = "SELECT id FROM organizations";
    let own: hallkeep_core::OrganizationId = server.database.value(own).await.parse().unwrap();
    second_organization(&server, &app).await;
    server.database.outside_login(own).await;
    server
        .database
        .run(format!(
            r#"INSERT INTO customer_logins (organization_id, app_id, login_id, kind)
                SELECT organization_id, '{}', id, kind FROM outside_logins;
            SET session_replication_role = replica;
            UPDATE app_organizations SET made_for_app = true WHERE served_organization_id <> '{own}';
            SET session_replication_role = origin;
            UPDATE memberships SET ended_at = now() WHERE organization_id = '{own}';
            UPDATE organizations SET rules = '{{"methods": ["outside_login_of_app"], "second_step": false}}'
                WHERE name = 'southwind'"#,
            app.id
        ))
        .await;
    let to = browser.get(&app.asking(&[])).await.onward();
    assert!(to.starts_with("/no-access?"), "{to}");
    let page = browser.get(&to).await;
    assert!(page.body.contains("Go on with Google"), "{}", page.body);
}

/// An app that outlasts signing out, and that was opened by an account at another server, is given nothing more once
/// that account is taken off. Whoever took it off stays signed in to Hallkeep.
#[tokio::test]
async fn taking_an_account_off_ends_the_apps_that_it_opened() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let own = "SELECT person_id || ' ' || organization_id FROM memberships";
    let own = server.database.value(own).await;
    let (person, organization) = own.split_once(' ').unwrap();
    let login = server
        .database
        .outside_login(organization.parse().unwrap())
        .await;
    server
        .database
        .run(format!(
            r#"UPDATE organizations SET rules = '{{"methods":["outside_login","passkey"]}}';
            UPDATE oidc_connections SET offline_access = true, outlasts_sign_out = true;
            INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, connected_at)
            VALUES (gen_random_uuid(), '{organization}', '{person}', '{}', 'https://accounts.google.com', 'theirs', now())"#,
            login.id
        ))
        .await;

    let token = RandomToken::new(TokenKind::Session).unwrap();
    let person = PersonId::from_uuid(person.parse().unwrap());
    let started = server.store.start_session(
        person,
        SignedInBy::OutsideLogin(login),
        *token.hash().as_bytes(),
        OffsetDateTime::now_utc(),
    );
    started.await.unwrap().unwrap();
    let mut by_it = server.browser();
    by_it
        .cookies
        .insert(SESSION.to_owned(), token.expose().to_owned());
    let path = app.asking(&[("scope", "openid offline_access")]);
    let code = app.code(&by_it.get(&path).await);
    let tokens = app.tokens(&server, &code).await;
    let id = app.id.to_string();
    let refresh = async |with: &Value| {
        let fields = [
            ("grant_type", "refresh_token"),
            ("refresh_token", with.as_str().unwrap()),
            ("client_id", &id),
            ("client_secret", app.secret.as_ref().unwrap()),
        ];
        server.browser().send_form("/oauth/token", &fields).await
    };
    let new = refresh(&tokens["refresh_token"]).await;
    assert_eq!(new.status, 200, "{}", new.body);
    let last = new.json()["refresh_token"].clone();

    let page = browser.get("/ways-in").await;
    let says = "your sign-ins to the apps of Northwind Dental end";
    assert!(page.body.contains(says), "{}", page.body);
    let at = page.body.split_once("/ways-in/accounts/").unwrap().1;
    let at = format!("/ways-in/accounts/{}", at.split('"').next().unwrap());
    let done = browser.send_in(&at, &page.form_token(), &[]).await;
    assert_eq!(done.status, 303, "{}", done.body);

    let refused = refresh(&last).await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert_eq!(refused.json()["error"], "invalid_grant");
    assert_eq!(browser.get("/ways-in").await.status, 200);
}

/// They press "Not now", or "Go on without it", and the app is told nothing.
async fn go_on_without(browser: &mut Browser, server: &Server, app: &App, to: &str, page: &Page) {
    let (_, on) = to.split_once('?').unwrap();
    let not_now = format!("/address/not-now?{on}");
    let gone_on = browser.send_in(&not_now, &page.form_token(), &[]).await;
    assert_eq!(gone_on.onward(), format!("/oauth/continue?{on}"));
    let page = browser.get(&gone_on.onward()).await;
    assert_eq!(address_told(server, app, &page).await, Value::Null);
}

/// The six digits in the first letter to this address.
async fn digits_sent(mail: &TestServer, to: &str) -> String {
    let letter = || {
        let mut letters = mail.letters().into_iter();
        letters
            .find(|letter| letter.to == to)
            .map(|letter| letter.text)
    };
    until("the letter with the code", async || letter().is_some()).await;
    let letter = letter().unwrap();
    let mut lines = letter.lines().map(str::trim);
    let is_code = |line: &&str| line.len() == 6 && line.bytes().all(|b| b.is_ascii_digit());
    lines.find(is_code).unwrap().to_owned()
}

const YES: &str = "Yes, it is mine";
const SEND: &str = "Send a code to it";

/// Refusal R43, from the person's side: a changed address costs them a press, and turns nobody away.
#[tokio::test]
async fn whoever_opens_an_app_is_asked_whether_a_changed_address_is_theirs() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let asking = app.asking(&[("scope", "openid email")]);
    // An app that does not ask for the address has nobody asked.
    write(&mut browser, &server, "kim@example.com").await;
    let page = browser.get(&app.asking(&[("scope", "openid")])).await;
    assert_eq!(address_told(&server, &app, &page).await, Value::Null);

    // Nothing has shown it to be theirs. They can go on without it.
    let (to, page) = asked_first(&mut browser, &app).await;
    assert!(
        page.body.contains("Northwind Dental shows it"),
        "{}",
        page.body
    );
    assert!(page.body.contains("kim@example.com") && page.body.contains("Wiki asks for"));
    assert!(page.body.contains(SEND) && !page.body.contains(YES));
    assert!(
        page.body.contains(">Not now</button>") && !page.body.contains("without it</button>"),
        "{}",
        page.body
    );
    // Another site cannot say it for them, by an address or by a form that it made.
    let (_, on) = to.split_once('?').unwrap();
    let by_address = format!("/oauth/continue?{on}&without=address");
    assert_eq!(browser.get(&by_address).await.onward(), to);
    let made_up = browser.submit("/address/not-now", format!("form=x&{on}"));
    assert_eq!(made_up.await.status, 403);
    assert_eq!(browser.get(&asking).await.status, 303);
    let (to, page) = asked_first(&mut browser, &app).await;
    go_on_without(&mut browser, &server, &app, &to, &page).await;
    // Nor are they asked at each opening. The page of their apps goes on saying it, and at another device they
    // are asked, as in another app.
    let page = browser.get(&asking).await;
    assert_eq!(address_told(&server, &app, &page).await, Value::Null);
    let apps = browser.get("/apps").await.body;
    assert!(apps.contains("Is it yours?"), "{apps}");
    let another = connect(&server, "Notes", true).await;
    asked_first(&mut browser, &another).await;
    let forgotten = "UPDATE sessions SET address_left_out = '{}'";
    server.database.run(forgotten).await;

    // Or show it, and are where they were going, with it.
    let (to, page) = asked_first(&mut browser, &app).await;
    let (path, on) = to.split_once('?').unwrap();
    let theirs = |address: &str, on: &str| format!("address={address}&{on}");
    let form = format!("form={}&", page.form_token());
    let sent = browser
        .submit(path, form.clone() + &theirs("kim@example.com", on))
        .await;
    let code = sent.onward();
    assert!(code.starts_with("/ways-in/codes/"), "{code}");
    let digits = digits_sent(&mail, "kim@example.com").await;
    let done = browser.fill_in(&code, &[("code", &digits)]).await;
    assert_eq!(done.onward(), format!("/oauth/continue?{on}"));
    let page = browser.get(&done.onward()).await;
    assert_eq!(address_told(&server, &app, &page).await, "kim@example.com");
    // Nobody is asked twice.
    let page = browser.get(&asking).await;
    assert_eq!(address_told(&server, &app, &page).await, "kim@example.com");

    // One that they have shown before takes a press, and not one for another that was written meanwhile.
    write(&mut browser, &server, "robin@example.com").await;
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    let (to, page) = asked_first(&mut browser, &app).await;
    assert!(
        page.body.contains(YES) && !page.body.contains(SEND),
        "{}",
        page.body
    );
    let apps = browser.get("/apps").await.body;
    assert!(apps.contains("Is it yours?"), "{apps}");
    let (_, on) = to.split_once('?').unwrap();
    let form = format!("form={}&", page.form_token());
    let another = browser
        .submit(path, form.clone() + &theirs("kim@example.com", on))
        .await;
    assert_eq!(another.onward(), to);
    // An open browser is not enough to say so, and does not tell whether it is shown.
    let long_ago = "UPDATE session_proofs SET proven_at = now() - interval '16 minutes'";
    server.database.run(long_ago).await;
    let page = browser.get(&to).await.body;
    assert!(
        page.contains("Sign in again") && page.contains("Not now"),
        "{page}"
    );
    assert!(!page.contains(YES) && !page.contains(SEND), "{page}");
    assert!(
        page.replace("&#38;", "&")
            .contains(&format!("/sign-in?{on}&then=address")),
        "{page}"
    );
    let press = form + &theirs("robin@example.com", on);
    assert_eq!(browser.submit(path, press.clone()).await.onward(), to);
    let said = "SELECT address_said::text FROM memberships";
    assert_eq!(server.database.value(said).await, "false");
    let now = "UPDATE session_proofs SET proven_at = now()";
    server.database.run(now).await;
    let done = browser.submit(path, press).await;
    assert_eq!(done.onward(), format!("/oauth/continue?{on}"));
    let page = browser.get(&done.onward()).await;
    assert_eq!(
        address_told(&server, &app, &page).await,
        "robin@example.com"
    );
}

/// An organization runs its outside login and could come in by it as anyone it has. Its admins write an address,
/// and would read on the page whether it is shown to be theirs.
#[tokio::test]
async fn an_outside_login_does_not_tell_whether_an_address_that_was_written_is_theirs() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    write(&mut browser, &server, "kim@example.com").await;
    let own = "SELECT person_id || ' ' || organization_id FROM memberships";
    let own = server.database.value(own).await;
    let (person, organization) = own.split_once(' ').unwrap();
    let rules = r#"UPDATE organizations SET rules = '{"methods":["outside_login","passkey"]}'"#;
    server.database.run(rules).await;
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let login = server
        .database
        .outside_login(organization.parse().unwrap())
        .await;
    let by = SignedInBy::OutsideLogin(login);
    let person = PersonId::from_uuid(person.parse().unwrap());
    let started = server.store.start_session(
        person,
        by,
        *token.hash().as_bytes(),
        OffsetDateTime::now_utc(),
    );
    started.await.unwrap().unwrap();
    let mut outside = server.browser();
    outside
        .cookies
        .insert(SESSION.to_owned(), token.expose().to_owned());
    let through = format!("/address?through={organization}");
    let mut all = Vec::new();
    for shown in [
        "SELECT 1",
        "INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), id, 'kim@example.com', now() FROM people",
    ] {
        server.database.run(shown).await;
        let page = outside.get(&app.asking(&[("scope", "openid email")])).await;
        assert_eq!(address_told(&server, &app, &page).await, Value::Null);
        assert_eq!(
            outside.get(&through).await.onward(),
            format!("/sign-in?through={organization}&then=address")
        );
        let page = outside.get("/apps").await.body;
        let (_, page) = page.split_once("<main").unwrap();
        assert!(page.contains("until you say that it is yours"), "{page}");
        let me = "/api/v1/me";
        all.push((page.to_owned(), outside.get(me).await.body));
    }
    assert_eq!(all[0], all[1]);
}

/// Whoever looks after an app sees before anybody opens it what it would be told, and why not.
#[tokio::test]
async fn trying_a_connection_says_which_address_the_app_would_be_told() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    let trial = app
        .asking(&[("scope", "openid email")])
        .replace("/oauth/authorize", "/oauth/try");
    let page = browser.get(&trial).await.body;
    assert!(
        page.contains("<dt>email</dt><dd><code>robin@example.com</code>"),
        "{page}"
    );
    assert!(!page.contains("gets none"), "{page}");
    write(&mut browser, &server, "kim@example.com").await;
    let page = browser.get(&trial).await.body;
    assert!(
        page.contains("gets none") && !page.contains("<dt>email</dt>"),
        "{page}"
    );
}

/// Whoever may write addresses writes one after the other, and has an app of their own. One opening is enough
/// for them to ask again after each, without the person doing anything.
#[tokio::test]
async fn an_app_does_not_tell_whether_an_address_that_was_written_is_theirs() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let theirs = "INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), id, 'elsewhere@example.com', now() FROM people;
        UPDATE person_emails SET verified_at = now();
        UPDATE oidc_connections SET profile_in_id_token = true, offline_access = true";
    server.database.run(theirs).await;
    let path = app.asking(&[("scope", "openid email offline_access")]);
    let tokens = app
        .tokens(&server, &app.code(&browser.get(&path).await))
        .await;
    let told = userinfo(&server, &tokens["access_token"]).await.json();
    assert_eq!(told["email"], "robin@example.com");
    let refresh = async |with: &Value| {
        let id = app.id.to_string();
        let fields = [
            ("grant_type", "refresh_token"),
            ("refresh_token", with.as_str().unwrap()),
            ("client_id", &id),
            ("client_secret", app.secret.as_ref().unwrap()),
        ];
        let new = server.browser().send_form("/oauth/token", &fields).await;
        assert_eq!(new.status, 200, "{}", new.body);
        new.json()
    };
    let mut last = tokens["refresh_token"].clone();
    let member = server.database.value("SELECT id FROM memberships").await;
    let here = format!("/api/v1/organizations/northwind-dental/people/{member}");
    // The last is the one that they joined with. It counts for as little once somebody else wrote it.
    for address in [
        "nobody@example.com",
        "elsewhere@example.com",
        "other@example.com",
        "robin@example.com",
    ] {
        let changed = browser.patch(&here, &json!({ "address": address })).await;
        assert_eq!(changed.status, 200, "{}", changed.body);
        let told = userinfo(&server, &tokens["access_token"]).await.json();
        let new = refresh(&last).await;
        last = new["refresh_token"].clone();
        let id_token = claims(&server, &app, &new["id_token"], "JWT").await;
        // Without a page there is nobody to ask, so an app that looks quietly is told as much.
        let quietly = app.asking(&[("scope", "openid email"), ("prompt", "none")]);
        let code = app.code(&browser.get(&quietly).await);
        let quietly = app.tokens(&server, &code).await;
        let quietly = claims(&server, &app, &quietly["id_token"], "JWT").await;
        for told in [told, id_token, quietly] {
            for claim in ["email", "email_verified"] {
                assert_eq!(told.get(claim), None, "{address}: {told}");
            }
        }
        let logged = "SELECT details ->> 'email' FROM audit_log WHERE kind = 'app_opened'
            ORDER BY id DESC LIMIT 1";
        assert_eq!(server.database.value(logged).await, "not_said");
    }
}

#[tokio::test]
async fn groups_and_roles_are_told_where_the_app_reads_them() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    server
        .database
        .run(format!(
            "INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), id, 'staff', 'Staff' FROM organizations;
            INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT g.organization_id, g.id, m.id FROM groups g, memberships m;
            INSERT INTO roles (id, organization_id, app_id, key, title)
            SELECT gen_random_uuid(), id, '{0}', 'editor', 'Editor' FROM organizations;
            UPDATE access SET role_id = (SELECT id FROM roles WHERE app_id = '{0}')",
            app.id
        ))
        .await;
    for (set, scope, in_id_token) in [
        (false, ALL_SCOPES, false),
        (true, ALL_SCOPES, true),
        (true, "openid", false),
    ] {
        server
            .database
            .run(format!(
                "UPDATE oidc_connections SET groups_in_id_token = {set}"
            ))
            .await;
        let page = browser.get(&app.asking(&[("scope", scope)])).await;
        let tokens = app.tokens(&server, &app.code(&page)).await;
        let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
        assert_eq!(id.get("groups").is_some(), in_id_token);
        assert_eq!(id.get("roles").is_some(), in_id_token);
        let told = userinfo(&server, &tokens["access_token"]).await.json();
        if scope == ALL_SCOPES {
            assert_eq!(told["groups"], json!(["staff"]));
            assert_eq!(told["roles"], json!(["editor"]));
        }
        if in_id_token {
            assert_eq!(id["groups"], json!(["staff"]));
            assert_eq!(id["roles"], json!(["editor"]));
        }
    }
}

/// An app that takes no more than the ID token gets there what its scopes bring, when it is set to, and what
/// it is told of the address is the same in both places: nothing, until the person showed it to be theirs.
#[tokio::test]
async fn name_and_address_are_told_where_the_app_reads_them() {
    const OF_A_PROFILE: [&str; 3] = ["name", "email", "email_verified"];
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let address = ["email", "email_verified"];
    for (set, scope, is_theirs, expected) in [
        (false, ALL_SCOPES, true, &[][..]),
        (true, ALL_SCOPES, true, &OF_A_PROFILE),
        (true, "openid email", true, &address),
        (true, "openid profile", true, &["name"]),
        (true, "openid groups", true, &[]),
        (true, ALL_SCOPES, false, &["name"]),
        (true, "openid email", false, &[]),
    ] {
        let verified = if is_theirs { "now()" } else { "NULL" };
        server
            .database
            .run(format!(
                "UPDATE oidc_connections SET profile_in_id_token = {set};
                UPDATE person_emails SET verified_at = {verified}"
            ))
            .await;
        let page = browser.get(&app.asking(&[("scope", scope)])).await;
        let tokens = app.tokens(&server, &app.code(&page)).await;
        let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
        let told = userinfo(&server, &tokens["access_token"]).await.json();
        let there = OF_A_PROFILE
            .into_iter()
            .filter(|name| id.get(name).is_some());
        assert_eq!(there.collect::<Vec<_>>(), expected, "{set} {scope}");
        assert!(id.get("groups").is_none() && id.get("roles").is_none());
        for name in OF_A_PROFILE {
            // Never something else than at userinfo, and all of that when the setting is on.
            if set || id.get(name).is_some() {
                assert_eq!(id.get(name), told.get(name), "{name} {scope}");
            }
        }
        if expected.contains(&"email") {
            assert_eq!(id["email"], "robin@example.com");
            assert_eq!(id["email_verified"], true);
        }
    }
}

/// Refusals R1 and R2: whatever else is right or wrong, nobody leaves for an address that the app
/// does not have.
#[tokio::test]
async fn nobody_is_sent_to_an_address_that_is_not_the_apps() {
    let server = Server::start().await;
    let (mut signed_in, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    for address in [
        "",
        "https://other.example.com/callback",
        "https://wiki.example.com@other.example.com/callback",
        "//wiki.example.com/callback",
        "https://wiki.example.com/callback/",
        "https://wiki.example.com/callback?a=hush",
        "https://wiki.example.com:8443/callback",
        "http://wiki.example.com/callback",
        "javascript:alert(1)//",
    ] {
        for also in [
            &[][..],
            &[("prompt", "none")],
            &[("response_type", "token")],
            &[("scope", "")],
            &[("code_challenge", "")],
            &[("request", "a.b.c")],
        ] {
            let changes = [&[("redirect_uri", address)], also].concat();
            let mut stranger = server.browser();
            let page = stranger.get(&app.asking(&changes)).await;
            assert_eq!((page.status, page.header("location")), (400, ""));
            assert_eq!(stranger.cookies.len(), 0);
            let page = signed_in.get(&app.asking(&changes)).await;
            assert_eq!((page.status, page.header("location")), (400, ""));
            assert!(page.body.contains("Nothing is wrong with your sign-in"));
            assert!(page.body.contains("Wiki asked Hallkeep"));
            // Neither what was sent nor what would have been right.
            assert!(!page.body.contains("example.com"), "{}", page.body);
            let said = logged(&server, &page).await;
            assert_eq!(said["why"], "redirect_address");
            // Only what cannot be somebody's password or token.
            let kept = address.replace("a=hush", "...");
            let kept = kept.replace("javascript:alert(1)", "...");
            assert_eq!(said["sent"], kept.replace("wiki.example.com@", "...@"));
            assert_eq!(said["allowed"], json!([app.redirect]));
            assert_eq!(
                (&said["told"], &said["app"]["title"]),
                (&json!(true), &json!("Wiki"))
            );
        }
        let changes = [("redirect_uri", address)];
        let page = send(&mut signed_in, "/oauth/authorize", &app.asks(&changes)).await;
        assert_eq!((page.status, page.header("location")), (400, ""));
    }
    // An app that nobody knows has no addresses.
    for client_id in ["", "none", "a\0b", &"a".repeat(5000)] {
        let page = signed_in
            .get(&app.asking(&[("client_id", client_id)]))
            .await;
        assert_eq!((page.status, page.header("location")), (400, ""));
        assert!(page.body.contains("Hallkeep does not know this app"));
        assert_eq!(page.header("content-security-policy"), support::POLICY);
        let said = logged(&server, &page).await;
        assert_eq!(said["why"], "app_unknown");
        assert_eq!((&said["told"], &said["app"]), (&json!(false), &Value::Null));
        assert!(said["sent"].as_str().unwrap().len() < 520);
    }
}

/// Refusals R1 and R5 for someone who was signing in meanwhile: what counts is how the app is set
/// when they come back.
#[tokio::test]
async fn a_kept_request_is_held_against_the_app_as_it_is_now() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let own = app.redirect.as_str();
    let set = |set: &str| format!("UPDATE oidc_connections SET {set}");
    let login = ("prompt", "login");
    let without = [login, ("code_challenge", ""), ("code_challenge_method", "")];

    let sign_in = browser.get(&app.asking(&[login])).await.onward();
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    let other = "redirect_addresses = '{https://wiki.example.com/other}'";
    server.database.run(set(other)).await;
    let page = browser.get(&done).await;
    assert_eq!((page.status, page.header("location")), (400, ""));
    let said = logged(&server, &page).await;
    assert_eq!(
        (&said["why"], &said["sent"]),
        (&json!("redirect_address"), &json!(own))
    );
    assert_eq!(count(&server, "auth_codes").await, "0");
    // The same one works once the address is back, so it was that and nothing else.
    let back = format!("redirect_addresses = '{{{own}}}', pkce_required = false");
    server.database.run(set(&back)).await;
    app.code(&browser.get(&done).await);

    let sign_in = browser.get(&app.asking(&without)).await.onward();
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    server.database.run(set("pkce_required = true")).await;
    let page = browser.get(&done).await;
    assert_eq!(app.error(&page), "invalid_request");
    assert_eq!(told(&server, &app, &page).await["why"], "pkce_missing");
    assert_eq!(count(&server, "auth_codes").await, "1");
}

/// Refusal R3: whoever only looks gets no code, and nothing is written down or kept for them.
#[tokio::test]
async fn looking_with_head_changes_nothing() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let sign_in = browser.get(&app.asking(&[("prompt", "login")])).await;
    let done = browser.sign_in(&sign_in.onward(), &mut passkey).await;
    let done = done.onward();
    let counts = async || {
        let tables = [
            "auth_codes",
            "app_sessions",
            "pending_requests",
            "audit_log",
        ];
        let mut counts = Vec::new();
        for table in tables {
            counts.push(count(&server, table).await);
        }
        counts
    };
    let before = counts().await;
    let evil = app.asking(&[("redirect_uri", "https://other.example.com")]);
    for (path, allowed) in [
        (app.asking(&[]), "GET, POST"),
        (evil, "GET, POST"),
        (done.clone(), "GET"),
    ] {
        for mut visitor in [browser.clone(), server.browser()] {
            let page = visitor.head(&path).await;
            assert_eq!((page.status, page.header("location")), (405, ""));
            assert_eq!(page.header("allow"), allowed);
            assert_eq!(page.header("set-cookie"), "");
        }
    }
    assert_eq!(counts().await, before);
    app.code(&browser.get(&done).await);
}

/// Someone else's app on this machine can take any port, so only an app without a secret may.
#[tokio::test]
async fn an_app_on_the_persons_own_machine_takes_any_port() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let mut app = connect(&server, "Tool", false).await;
    server
        .database
        .run("UPDATE oidc_connections SET redirect_addresses = '{http://127.0.0.1/callback}'")
        .await;
    let page = browser
        .get(&app.asking(&[("redirect_uri", "http://127.0.0.1:49152/other")]))
        .await;
    assert_eq!(page.status, 400);
    app.redirect = "http://127.0.0.1:49152/callback".to_owned();
    let code = app.code(&browser.get(&app.asking(&[])).await);
    // It has to be the very same address, with its port, at the exchange.
    let other = [("redirect_uri", "http://127.0.0.1:49153/callback")];
    let page = app.exchange(&server, &code, &other).await;
    assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
    let code = app.code(&browser.get(&app.asking(&[])).await);
    app.tokens(&server, &code).await;
}

/// Refusal R6 is in [`App::answer`]: each of these says which issuer it is from.
#[tokio::test]
async fn an_app_is_told_what_is_wrong_with_its_request() {
    let server = Server::start().await;
    let (mut signed_in, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    for (changes, error) in [
        (
            &[("response_type", "token")][..],
            "unsupported_response_type",
        ),
        (&[("response_type", "")], "invalid_request"),
        (&[("response_mode", "fragment")], "invalid_request"),
        (&[("scope", "email")], "invalid_scope"),
        (&[("prompt", "none login")], "invalid_request"),
        (&[("max_age", "soon")], "invalid_request"),
        (&[("claims", "[")], "invalid_request"),
        (&[("nonce", "a\0b")], "invalid_request"),
        (&[("request", "a.b.c")], "request_not_supported"),
        (
            &[("request_uri", "https://a.example.com")],
            "request_uri_not_supported",
        ),
        // Refusal R5.
        (&[("code_challenge_method", "plain")], "invalid_request"),
        (&[("code_challenge_method", "")], "invalid_request"),
        (&[("code_challenge", "")], "invalid_request"),
        (
            &[("code_challenge", ""), ("code_challenge_method", "")],
            "invalid_request",
        ),
    ] {
        let page = signed_in.get(&app.asking(changes)).await;
        assert_eq!(app.error(&page), error, "{changes:?}");
        let mut stranger = server.browser();
        let page = send(&mut stranger, "/oauth/authorize", &app.asks(changes)).await;
        assert_eq!(app.error(&page), error, "{changes:?}");
        let said = told(&server, &app, &page).await;
        assert_eq!(said["kind"], "app_request_refused", "{changes:?}");
    }
    // A state that is no text would come back as another one, which the app would not take. It is
    // told without it.
    let garbled = format!("{}&state=%FF", app.asking(&[("state", "")]));
    let to = signed_in.get(&garbled).await.header("location").to_owned();
    assert!(
        to.contains("error=invalid_request") && !to.contains("state="),
        "{to}"
    );
    let twice = format!("{}&scope=openid", app.asking(&[]));
    let page = signed_in.get(&twice).await;
    assert_eq!(app.error(&page), "invalid_request");
    let codes = server.database.value("SELECT count(*) FROM auth_codes");
    assert_eq!(codes.await, "0");
}

/// Refusal R3. Each code is good but for one thing.
#[tokio::test]
async fn a_code_counts_once_in_time_and_for_its_own_app() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let wiki = connect(&server, "Wiki", true).await;
    let crm = connect(&server, "Crm", true).await;
    let mut code = async || wiki.code(&browser.get(&wiki.asking(&[])).await);
    let grant = (400, "invalid_grant".to_owned());

    // Twice: the tokens from the first time end too.
    let used = code().await;
    let other = code().await;
    let tokens = wiki.tokens(&server, &used).await;
    let kept = wiki.tokens(&server, &other).await;
    assert_eq!(userinfo(&server, &tokens["access_token"]).await.status, 200);
    let sid = async |tokens: &Value| {
        let token = claims(&server, &wiki, &tokens["id_token"], "JWT").await;
        token["sid"].clone()
    };
    let me = json!("Robin Vega");
    for why in ["code_used", "code_over"] {
        let page = wiki.exchange(&server, &used, &[]).await;
        assert_eq!(refused(&page), grant);
        let said = noted(&server, &page).await;
        assert_eq!((&said["why"], &said["by"]), (&json!(why), &me));
        assert_eq!(said["sign_in"], sid(&tokens).await);
        assert_eq!(said["sent"], Value::Null);
    }
    let page = userinfo(&server, &tokens["access_token"]).await;
    assert_eq!(refused(&page), (401, "invalid_token".to_owned()));
    assert_eq!(userinfo(&server, &kept["access_token"]).await.status, 200);

    // Another app's: it says no more than that there is none, and spoils nothing.
    let taken = code().await;
    let fields = [("redirect_uri", wiki.redirect.as_str())];
    let theirs = crm.exchange(&server, &taken, &fields).await;
    assert_eq!(refused(&theirs), grant);
    let none = RandomToken::new(TokenKind::Code).unwrap();
    let none = crm.exchange(&server, none.expose(), &fields).await;
    assert_eq!(
        none.json()["error_description"],
        theirs.json()["error_description"]
    );
    let (said, tokens) = (
        noted(&server, &theirs).await,
        wiki.tokens(&server, &taken).await,
    );
    assert_eq!(
        (&said["why"], &said["by"]),
        (&json!("code_of_another_app"), &me)
    );
    assert_eq!(said["sign_in"], sid(&tokens).await);
    // The app has shown its secret, so whoever looks after it is told. In the name of one without a
    // secret anybody can make one up, and nothing is written of it.
    let said = noted(&server, &none).await;
    assert_eq!(
        (&said["why"], &said["sent"]),
        (&json!("code_unknown"), &Value::Null)
    );
    let phone = connect(&server, "Phone", false).await;
    let made_up = RandomToken::new(TokenKind::Code).unwrap();
    let made_up = phone.exchange(&server, made_up.expose(), &[]).await;
    assert_eq!(refused(&made_up), grant);
    assert_eq!(made_up.json().get("reference"), None);
    let unknown = "SELECT count(*) FROM audit_log WHERE details ->> 'why' LIKE '%unknown'";
    assert_eq!(server.database.value(unknown).await, "1");

    // Late.
    let late = code().await;
    let lasts = "SELECT round(extract(epoch FROM max(expires_at) - now())) <= 60 FROM auth_codes";
    assert_eq!(server.database.value(lasts).await, "true");
    server
        .database
        .run("UPDATE auth_codes SET expires_at = now() - interval '1 second' WHERE used_at IS NULL")
        .await;
    let page = wiki.exchange(&server, &late, &[]).await;
    assert_eq!(refused(&page), grant);
    let said = noted(&server, &page).await;
    assert_eq!((&said["why"], &said["by"]), (&json!("code_expired"), &me));

    // Not whole.
    let short = code().await;
    let page = wiki.exchange(&server, &short[..short.len() - 1], &[]).await;
    assert_eq!(refused(&page), grant);
    wiki.tokens(&server, &short).await;

    // Of a sign-in to another app than its own, which the database does not let happen: that is
    // switched off here, as if it had failed.
    let astray = code().await;
    let change = format!(
        "SET LOCAL session_replication_role = replica;
        UPDATE auth_codes SET app_id = '{}' WHERE used_at IS NULL AND expires_at > now()",
        crm.id
    );
    server.database.run(change).await;
    let page = crm.exchange(&server, &astray, &fields).await;
    assert_eq!(refused(&page), (500, "server_error".to_owned()));
}

/// Refusals R4 and R5. What does not fit ends the code, so that nobody tries until it does.
#[tokio::test]
async fn a_code_is_exchanged_only_with_what_it_was_made_with() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    server
        .database
        .run("UPDATE oidc_connections SET pkce_required = false")
        .await;
    let without = [("code_challenge", ""), ("code_challenge_method", "")];
    let grant = (400, "invalid_grant".to_owned());
    let other = "https://wiki.example.com/other";
    for (asked, sent, why) in [
        (&[][..], ("redirect_uri", other), "code_redirect_address"),
        (&[], ("code_verifier", ""), "verifier_wrong"),
        (&[], ("code_verifier", &challenge()), "verifier_wrong"),
        (
            &without,
            ("code_verifier", VERIFIER),
            "verifier_not_expected",
        ),
    ] {
        let code = app.code(&browser.get(&app.asking(asked)).await);
        let page = app.exchange(&server, &code, &[sent]).await;
        assert_eq!(refused(&page), grant, "{sent:?}");
        let said = noted(&server, &page).await;
        assert_eq!(
            (&said["why"], &said["by"]),
            (&json!(why), &json!("Robin Vega"))
        );
        assert!(said["sign_in"].is_string());
        assert!(!page.body.contains(VERIFIER) && !said.to_string().contains(VERIFIER));
        let open = "SELECT count(*) FROM app_sessions WHERE ended_at IS NULL";
        assert_eq!(server.database.value(open).await, "0", "{sent:?}");
        let page = app.exchange(&server, &code, &[]).await;
        assert_eq!(refused(&page), grant);
    }
    let code = app.code(&browser.get(&app.asking(&without)).await);
    let page = app.exchange(&server, &code, &[("code_verifier", "")]).await;
    assert_eq!(page.status, 200, "{}", page.body);
    // What is missing altogether is said before the code is used up.
    let code = app.code(&browser.get(&app.asking(&[])).await);
    let page = app.exchange(&server, &code, &[("redirect_uri", "")]).await;
    assert_eq!(refused(&page), (400, "invalid_request".to_owned()));
    app.tokens(&server, &code).await;
}

#[tokio::test]
async fn an_app_proves_that_it_is_that_app() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let wiki = connect(&server, "Wiki", true).await;
    let tool = connect(&server, "Tool", false).await;
    let secret = wiki.secret.clone().unwrap();
    let id = wiki.client_id.as_str();
    let code = wiki.code(&browser.get(&wiki.asking(&[])).await);
    let other = RandomToken::new(TokenKind::AppSecret).unwrap();
    let wrong = |header: Option<String>, fields: Vec<(&'static str, String)>| (header, fields);
    let form = |id: &str, secret: &str| {
        let fields = [("client_id", id), ("client_secret", secret)];
        fields
            .map(|(name, value)| (name, value.to_owned()))
            .to_vec()
    };
    let mut said = Vec::new();
    for (header, fields) in [
        wrong(None, vec![]),
        wrong(None, form(id, "")),
        wrong(None, form(id, other.expose())),
        wrong(None, form(id, &secret[..secret.len() - 1])),
        wrong(None, form("none", &secret)),
        wrong(Some(basic(id, other.expose())), vec![]),
        wrong(Some(basic(id, "")), vec![]),
        wrong(Some(basic(&tool.client_id, &secret)), vec![]),
        wrong(Some("Basic nonsense".to_owned()), vec![]),
        // The database takes no such text, and is not to be asked.
        wrong(Some(basic("\0", &secret)), vec![]),
    ] {
        let mut caller = server.browser();
        if let Some(header) = &header {
            caller = caller.with("authorization", header);
        }
        let changes: Vec<_> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let sent = wiki.exchanges(&code, &changes);
        let began = std::time::Instant::now();
        let page = send(&mut caller, "/oauth/token", &sent).await;
        // However soon it was found out, which would tell whether there is such an app.
        assert!(began.elapsed().as_millis() >= 50);
        assert_eq!(refused(&page), (401, "invalid_client".to_owned()));
        assert!(page.header("www-authenticate").starts_with("Basic"));
        said.push(page.json()["error_description"].clone());
    }
    // Whether there is such an app is not told, nor whether it is one without a secret.
    assert_eq!((&said[2], &said[2]), (&said[4], &said[7]));
    // In the form it is as good as in the header, and the code was not spoiled by any of that.
    let sent = [("client_id", id), ("client_secret", secret.as_str())];
    let sent = wiki.exchanges(&code, &sent);
    let page = send(&mut server.browser(), "/oauth/token", &sent).await;
    assert_eq!(page.status, 200, "{}", page.body);

    for (changes, error) in [
        (("grant_type", "password"), "unsupported_grant_type"),
        (("grant_type", ""), "invalid_request"),
        (("code", ""), "invalid_request"),
        (("client_secret", secret.as_str()), "invalid_request"),
        (("client_id", tool.client_id.as_str()), "invalid_request"),
    ] {
        let page = wiki.exchange(&server, &code, &[changes]).await;
        assert_eq!(refused(&page), (400, error.to_owned()), "{changes:?}");
    }
    let mut plain = wiki
        .caller(&server)
        .with("content-type", "application/json");
    let page = send(&mut plain, "/oauth/token", &wiki.exchanges(&code, &[])).await;
    assert_eq!(refused(&page), (400, "invalid_request".to_owned()));
    assert_eq!(server.browser().get("/oauth/token").await.status, 405);
}

/// Refusal R21, at each of the three places where an app gets something. What changes between them
/// counts.
#[tokio::test]
async fn an_app_gets_nothing_for_someone_who_may_not_open_it() {
    let server = Server::start().await;
    let (browser, _) = server.set_up().await;
    let colleague = colleague(&server).await;
    let app = connect(&server, "Wiki", true).await;
    let ways = [
        (
            "DELETE FROM access",
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), a.organization_id, a.id, m.id FROM apps a, memberships m",
            "You do not have access to Wiki",
            false,
        ),
        (
            "UPDATE apps SET disabled_at = now()",
            "UPDATE apps SET disabled_at = NULL",
            "Wiki is turned off",
            // This is for good, so that no sign-in comes back with the app.
            true,
        ),
        // Refusal R22: a proof that the organization asks for is missing.
        (
            r#"UPDATE organizations SET rules = '{"methods": ["outside_login"]}'"#,
            "UPDATE organizations SET rules = '{}'",
            "Wiki asks for another way to sign in",
            false,
        ),
    ];
    for (takes, gives, says, is_over) in ways {
        let mut browser = browser.clone();
        let code = app.code(&browser.get(&app.asking(&[])).await);
        let before = app.code(&browser.get(&app.asking(&[])).await);
        let tokens = app.tokens(&server, &before).await;
        server.database.run(takes).await;

        let page = browser.get(&app.asking(&[])).await;
        let path = page.onward();
        assert!(path.starts_with("/no-access?request="), "{path}");
        let page = browser.get(&path).await;
        assert!(page.body.contains(says), "{}", page.body);
        assert!(page.body.contains("You are signed in as <b>Robin Vega</b>"));
        assert!(page.body.contains("Sign in as someone else"));
        assert_eq!(logged(&server, &page).await["kind"], "app_refused");
        // Going on by hand leads back to the same page.
        let by_hand = path.replace("/no-access", "/oauth/continue");
        assert_eq!(browser.get(&by_hand).await.onward(), path);
        let quiet = browser.get(&app.asking(&[("prompt", "none")])).await;
        let error = app.error(&quiet);
        let expected = if says.contains("another way") {
            "interaction_required"
        } else {
            "access_denied"
        };
        assert_eq!(error, expected);
        // Nobody saw a page, so the number that the app has is all there is to find it by.
        assert_eq!(told(&server, &app, &quiet).await["kind"], "app_refused");

        let page = app.exchange(&server, &code, &[]).await;
        assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
        let said = noted(&server, &page).await;
        if is_over {
            assert_eq!(said["why"], "code_over");
        } else {
            assert_eq!(said["kind"], "app_refused");
        }
        let page = userinfo(&server, &tokens["access_token"]).await;
        assert_eq!(refused(&page), (401, "invalid_token".to_owned()));

        server.database.run(gives).await;
        // The one that was asked about is finished once they may.
        let page = browser.get(&path).await.onward();
        app.code(&browser.get(&page).await);
        let expected = if is_over { 401 } else { 200 };
        let page = userinfo(&server, &tokens["access_token"]).await;
        assert_eq!(page.status, expected);
    }

    for (mut browser, ends, error, onward) in [
        (
            browser,
            "UPDATE memberships SET ended_at = now() WHERE name = 'Robin Vega'",
            "access_denied",
            "/no-access?",
        ),
        (
            colleague,
            "UPDATE people SET disabled_at = now() WHERE name = 'Kim Aziz'",
            "login_required",
            "/sign-in?",
        ),
    ] {
        let code = app.code(&browser.get(&app.asking(&[])).await);
        server.database.run(ends).await;
        let page = app.exchange(&server, &code, &[]).await;
        assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
        let page = browser.get(&app.asking(&[("prompt", "none")])).await;
        assert_eq!(app.error(&page), error, "{ends}");
        let page = browser.get(&app.asking(&[])).await.onward();
        assert!(page.starts_with(onward), "{page}");
    }
}

/// Holds a table, so that what an app asks for stops on the way to it, and takes the access away as soon
/// as it does. The one that holds it does both: the app does not wait for longer than three seconds, and
/// on a slow machine that is over before somebody else has looked.
async fn lose_access_meanwhile(server: &Server, asked: impl Future<Output = Page>) -> Page {
    let holds = server.database.run(
        "BEGIN; LOCK TABLE person_emails IN ACCESS EXCLUSIVE MODE; SELECT pg_advisory_xact_lock(12);
        DO $$ BEGIN
            FOR tries IN 1..6000 LOOP
                IF EXISTS (SELECT FROM pg_locks l JOIN pg_database d ON d.oid = l.database
                    WHERE d.datname = current_database() AND NOT l.granted
                        AND l.relation = 'person_emails'::regclass) THEN
                    DELETE FROM access;
                    RETURN;
                END IF;
                PERFORM pg_sleep(0.01);
            END LOOP;
            RAISE EXCEPTION 'nothing waits for the table';
        END $$;
        COMMIT",
    );
    let asks = async {
        let held = "SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid = l.database
            WHERE d.datname = current_database() AND l.locktype = 'advisory'
                AND l.classid = 0 AND l.objid = 12";
        until("the table is held", async || {
            server.database.value(held).await != "0"
        })
        .await;
        asked.await
    };
    let ((), page) = tokio::join!(holds, asks);
    page
}

/// Refusal R21: once it was said that their access is gone, nothing that was read before counts.
#[tokio::test]
async fn access_that_is_lost_while_an_app_asks_is_gone() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let code = app.code(&browser.get(&app.asking(&[])).await);
    let page = lose_access_meanwhile(&server, app.exchange(&server, &code, &[])).await;
    assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));

    let crm = connect(&server, "Crm", true).await;
    let code = crm.code(&browser.get(&crm.asking(&[])).await);
    let tokens = crm.tokens(&server, &code).await;
    let page = lose_access_meanwhile(&server, userinfo(&server, &tokens["access_token"])).await;
    assert_eq!(refused(&page), (401, "invalid_token".to_owned()));
}

/// Between the use of the code and the last look at what it rests on. The app and the log say that it is
/// over, and not that the person may not open the app any more.
#[tokio::test]
async fn a_sign_in_that_ends_while_an_app_asks_is_over() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let code = app.code(&browser.get(&app.asking(&[])).await);
    let ends = "CREATE FUNCTION ends() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS
            $$ BEGIN UPDATE hallkeep.app_sessions SET ended_at = now(); RETURN NULL; END $$;
        CREATE TRIGGER ends AFTER UPDATE ON auth_codes EXECUTE FUNCTION ends()";
    server.database.run(ends).await;
    let page = app.exchange(&server, &code, &[]).await;
    assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
    assert_eq!(noted(&server, &page).await["why"], "code_over");
}

/// Whoever opens an app in the moment that it is closed reads why it does not open.
#[tokio::test]
async fn an_app_that_is_closed_while_someone_opens_it_says_so() {
    let server = Server::start().await;
    let (browser, _) = server.set_up().await;
    for (quietly, name) in [(false, "Wiki"), (true, "Crm")] {
        let app = connect(&server, name, true).await;
        // Whoever is let in waits for their own row before they get a code, and it is closed by then.
        let closes = format!(
            "BEGIN; SELECT FROM people FOR UPDATE; SELECT pg_advisory_xact_lock(11);
            DO $$ BEGIN FOR tries IN 1..1000 LOOP
                PERFORM pg_stat_clear_snapshot();
                EXIT WHEN EXISTS (SELECT FROM pg_stat_activity
                    WHERE datname = current_database() AND wait_event_type = 'Lock');
                PERFORM pg_sleep(0.01);
            END LOOP; END $$;
            DELETE FROM app_organizations WHERE app_id = '{}'; COMMIT",
            app.id
        );
        let mut browser = browser.clone();
        let prompt = if quietly { "none" } else { "" };
        let opens = async {
            let closed = "SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid = l.database
                WHERE d.datname = current_database() AND l.locktype = 'advisory'
                    AND l.classid = 0 AND l.objid = 11";
            until("the way is being closed", async || {
                server.database.value(closed).await != "0"
            })
            .await;
            browser.get(&app.asking(&[("prompt", prompt)])).await
        };
        let ((), page) = tokio::join!(server.database.run(closes), opens);
        if quietly {
            assert_eq!(app.error(&page), "access_denied");
            continue;
        }
        let to = page.onward();
        assert!(to.starts_with("/no-access?request="), "{to}");
        let page = browser.get(&to).await;
        assert!(page.body.contains("You do not have access to Wiki"));
    }
}

/// The code is used up by then, and using one twice ends the sign-in. So the app is not told to try
/// again.
#[tokio::test]
async fn an_app_whose_code_was_lost_with_the_database_begins_again() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let tokens = app
        .tokens(&server, &app.code(&browser.get(&app.asking(&[])).await))
        .await;
    let code = app.code(&browser.get(&app.asking(&[])).await);
    // The database gives up on whoever asks for access, as it does when a question takes too long.
    let stall = "CREATE FUNCTION stalls() RETURNS boolean LANGUAGE plpgsql AS
            $$ BEGIN RAISE EXCEPTION 'too long' USING ERRCODE = '57014'; END $$;
        CREATE POLICY stalls ON access AS RESTRICTIVE FOR SELECT USING (stalls())";
    server.database.run(stall).await;
    let page = app.exchange(&server, &code, &[]).await;
    assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
    let said = page.json();
    let detail = said["error_description"].as_str().unwrap();
    assert!(detail.contains("Begin again"), "{detail}");
    assert!(said["reference"].is_string());
    // Nothing is used up here, and trying again helps.
    let page = userinfo(&server, &tokens["access_token"]).await;
    assert_eq!(refused(&page), (503, "temporarily_unavailable".to_owned()));
    server.database.run("DROP POLICY stalls ON access").await;
    assert_eq!(userinfo(&server, &tokens["access_token"]).await.status, 200);
}

/// What was turned away before it did anything did not use the code up, so it is worth another try, and
/// not another sign-in.
#[tokio::test]
async fn a_code_that_nothing_was_done_with_still_works() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let code = app.code(&browser.get(&app.asking(&[])).await);
    let stall = "CREATE FUNCTION stalls() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN RAISE EXCEPTION 'too long' USING ERRCODE = '57014'; END $$;
        CREATE TRIGGER stalls BEFORE UPDATE ON auth_codes EXECUTE FUNCTION stalls()";
    server.database.run(stall).await;
    let page = app.exchange(&server, &code, &[]).await;
    assert_eq!(refused(&page), (503, "temporarily_unavailable".to_owned()));
    let mends = "DROP TRIGGER stalls ON auth_codes";
    server.database.run(mends).await;
    app.tokens(&server, &code).await;
}

/// Whether the code was used is not known when the database goes away while that is being saved.
#[tokio::test]
async fn an_app_whose_code_may_be_used_up_begins_again() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let code = app.code(&browser.get(&app.asking(&[])).await);
    let goes_away = "CREATE FUNCTION goes_away() RETURNS trigger LANGUAGE plpgsql AS
            $$ BEGIN RAISE EXCEPTION 'gone' USING ERRCODE = '57P01'; END $$;
        CREATE CONSTRAINT TRIGGER goes_away AFTER UPDATE ON auth_codes
            DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION goes_away()";
    server.database.run(goes_away).await;
    let page = app.exchange(&server, &code, &[]).await;
    assert_eq!(refused(&page), (400, "invalid_grant".to_owned()));
}

/// Nothing is seen of these here.
#[derive(Clone)]
struct NoPages;

impl hallkeep_oidc::Pages for NoPages {
    fn problem(&self, _: hallkeep_oidc::PageProblem, _: &HeaderMap) -> Response {
        StatusCode::IM_A_TEAPOT.into_response()
    }

    fn choose(&self, _: hallkeep_visits::Choosing) -> Response {
        StatusCode::IM_A_TEAPOT.into_response()
    }

    fn signed_out(&self, _: hallkeep_oidc::SignedOut) -> Response {
        StatusCode::IM_A_TEAPOT.into_response()
    }

    fn tried(&self, _: hallkeep_oidc::Trial) -> Response {
        StatusCode::IM_A_TEAPOT.into_response()
    }
}

/// Another server over the same database, which has not read the keys yet.
#[tokio::test]
async fn a_code_is_not_used_up_where_there_are_no_keys() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let code = app.code(&browser.get(&app.asking(&[])).await);
    let (_none, keys) = tokio::sync::watch::channel(Err(hallkeep_keys::NoKeys::NotYet));
    let routes = hallkeep_oidc::routes(server.store.clone(), NoPages, keys);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut without_keys = app.caller(&server);
    without_keys.base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    let sent = app.exchanges(&code, &[]);
    let page = send(&mut without_keys, "/oauth/token", &sent).await;
    assert_eq!(refused(&page), (503, "temporarily_unavailable".to_owned()));
    assert!(page.body.contains("still starting"), "{}", page.body);
    app.tokens(&server, &code).await;
}

/// The sign-in pages keep requests for pages of their own too.
#[tokio::test]
async fn a_request_for_another_page_opens_no_app() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    connect(&server, "Wiki", true).await;
    let sign_in = browser.get("/console/_sign-in?to=/console/acme").await;
    let sign_in = sign_in.onward();
    let elsewhere = sign_in.replace("/sign-in", "/oauth/continue");
    assert!(elsewhere.starts_with("/oauth/continue?request="));
    assert_eq!(browser.get(&elsewhere).await.status, 410);
}

#[tokio::test]
async fn an_app_can_ask_for_a_fresh_sign_in_or_for_none() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let quiet = app.asking(&[("prompt", "none")]);
    let mut stranger = server.browser();
    let page = stranger.get(&quiet).await;
    assert_eq!(app.error(&page), "login_required");
    assert_eq!(stranger.cookies.len(), 0);
    let code = app.code(&browser.get(&quiet).await);
    let tokens = app.tokens(&server, &code).await;
    let first = claims(&server, &app, &tokens["id_token"], "JWT").await;
    let an_hour_later = "UPDATE session_proofs SET proven_at = proven_at - interval '1 hour'";

    for (asks, again) in [
        (("prompt", "login"), true),
        (("prompt", "select_account"), true),
        (("max_age", "60"), true),
        (("max_age", "0"), true),
        (("max_age", "86400"), false),
        (("prompt", "consent"), false),
        (("login_hint", "robin@example.com"), false),
        (("acr_values", "phr"), false),
    ] {
        server.database.run(an_hour_later).await;
        let path = app.asking(&[asks]);
        if !again {
            app.code(&browser.get(&path).await);
            continue;
        }
        let began = OffsetDateTime::now_utc().unix_timestamp();
        let sign_in = browser.get(&path).await.onward();
        // Going on without doing it leads back.
        let by_hand = sign_in.replace("/sign-in", "/oauth/continue");
        assert_eq!(browser.get(&by_hand).await.onward(), sign_in, "{asks:?}");
        let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
        let code = app.code(&browser.get(&done).await);
        let tokens = app.tokens(&server, &code).await;
        let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
        assert!(id["auth_time"].as_i64().unwrap() >= began, "{asks:?}");
        assert_eq!(id["sub"], first["sub"]);
    }
    server.database.run(an_hour_later).await;
    let old = [("prompt", "none"), ("max_age", "60")];
    let page = browser.get(&app.asking(&old)).await;
    assert_eq!(app.error(&page), "login_required");
    // A newer password beside the passkey does not make the passkey any newer.
    server
        .database
        .run(
            "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
            SELECT gen_random_uuid(), session_id, person_id, 'password', now()
            FROM session_proofs",
        )
        .await;
    let page = browser.get(&app.asking(&old)).await;
    assert_eq!(app.error(&page), "login_required");
}

/// Refusal R60: coming back from another server shows that a browser was open there. An app that asks for a sign-in
/// from just now does not get that for one, and any other app opens.
#[tokio::test]
async fn an_outside_login_is_no_sign_in_from_just_now() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let old = "UPDATE session_proofs SET proven_at = proven_at - interval '1 hour'";
    server.database.run(old).await;
    server.comes_by_an_outside_login().await;
    app.code(&browser.get(&app.asking(&[])).await);
    let quiet = app.asking(&[("prompt", "none"), ("max_age", "60")]);
    let page = browser.get(&quiet).await;
    assert_eq!(app.error(&page), "login_required");
    let sign_in = browser.get(&app.asking(&[("prompt", "login")])).await;
    let sign_in = sign_in.onward();
    server.comes_by_an_outside_login().await;
    let back = sign_in.replace("/sign-in", "/oauth/continue");
    assert_eq!(browser.get(&back).await.onward(), sign_in);
    assert!(sign_in.ends_with("&again=1"), "{sign_in}");
    // Unless that server was asked for one, and says that there was.
    let anew = "UPDATE session_proofs SET is_anew = true WHERE method = 'outside_login'";
    server.database.run(anew).await;
    app.code(&browser.get(&back).await);
    app.code(&browser.get(&quiet).await);
    // An app that asks after they signed in there asks for another.
    let later = browser.get(&app.asking(&[("prompt", "login")])).await;
    let later = later.onward();
    let back = later.replace("/sign-in", "/oauth/continue");
    assert_eq!(browser.get(&back).await.onward(), later);
    // Whoever runs another organization's server says it for that one alone.
    server.came_by_anothers().await;
    let page = browser.get(&quiet).await;
    assert_eq!(app.error(&page), "login_required");
    app.code(&browser.get(&app.asking(&[])).await);
}

/// Refusal R60: an organization takes its outside login alone, and an app asks for a sign-in from just now, which that
/// login is none of. They show their passkey and then come by the login again, in whichever order, and are in. The
/// passkey makes the login's older proof no younger.
#[tokio::test]
async fn an_app_asks_again_where_only_the_outside_login_is_taken() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    server.comes_by_an_outside_login().await;
    let only = r#"UPDATE organizations SET rules = '{"methods": ["outside_login"]}';
        UPDATE session_proofs SET proven_at = now() - interval '5 minutes'"#;
    server.database.run(only).await;
    app.code(&browser.get(&app.asking(&[])).await);
    // Whoever turns the login off later finds whom it let into which app.
    let by = "SELECT count(*)::text FROM audit_log e JOIN outside_logins l
        ON e.details->'login' = jsonb_build_object('id', l.id, 'name', l.title) WHERE e.kind = 'app_opened'";
    assert_eq!(server.database.value(by).await, "1");

    for asks in [("prompt", "login"), ("max_age", "60")] {
        let sign_in = browser.get(&app.asking(&[asks])).await.onward();
        let page = browser.get(&sign_in).await;
        assert!(page.body.contains("Use your passkey"), "{asks:?}");
        assert!(!page.body.contains("/outside/go/"), "{asks:?}");
        let back = browser.sign_in(&sign_in, &mut passkey).await.onward();
        // Five minutes are too long ago for what counts there.
        let sign_in = browser.get(&back).await.onward();
        assert!(sign_in.contains("/sign-in?"), "{asks:?}: {sign_in}");
        let page = browser.get(&sign_in).await;
        assert!(page.body.contains("/outside/go/"), "{asks:?}");
        assert!(page.body.contains("Wiki also asks for the login of"));
        assert!(!page.body.contains("Use your passkey"), "{asks:?}");
        let again = "UPDATE session_proofs SET proven_at = now() WHERE method = 'outside_login'";
        server.database.run(again).await;
        app.code(&browser.get(&back).await);
        let old = "UPDATE session_proofs SET proven_at = now() - interval '5 minutes'";
        server.database.run(old).await;
    }

    // Whoever has nothing but a passkey in this session is led to the login by the page that turns them away.
    let none = "DELETE FROM session_proofs WHERE method = 'outside_login'";
    server.database.run(none).await;
    let turned_away = browser.get(&app.asking(&[])).await.onward();
    let page = browser.get(&turned_away).await;
    assert!(page.body.contains("asks for another way to sign in"));
    assert!(page.body.contains("/outside/go/"), "{}", page.body);
}

/// The other way round: what they have stays on the page wherever it does as well.
#[tokio::test]
async fn what_somebody_has_is_not_hidden_behind_an_outside_login() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    server.comes_by_an_outside_login().await;
    let sign_in = browser.get(&app.asking(&[("prompt", "login")])).await;
    let sign_in = sign_in.onward();
    // They came by a code, which another organization here takes.
    let by_code = r#"SET session_replication_role = replica;
        UPDATE person_emails SET verified_at = now();
        INSERT INTO passwords (person_id, hash) SELECT id, 'none' FROM people;
        UPDATE organizations SET rules =
            '{"methods": ["passkey", "password", "outside_login"], "second_step": false}';
        DELETE FROM session_proofs;
        INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
            SELECT gen_random_uuid(), id, person_id, 'email_code', now() FROM sessions"#;
    server.database.run(by_code).await;
    let away = sign_in.replace("/sign-in?", "/no-access?");
    let away = browser.get(&away).await.body;
    assert!(away.contains("Use your passkey"), "{away}");
    // That button leads here.
    let page = browser.get(&sign_in).await.body;
    assert!(!page.contains("also asks for the login of"), "{page}");
    assert!(page.contains("data-passkey"), "{page}");
}

/// Refusal R60: the button of an outside login stands in place of what somebody has only where that login alone lets
/// them in, and it is then the one of the organization that they come through.
#[tokio::test]
async fn nobody_is_sent_to_a_login_that_does_not_help() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    server.comes_by_an_outside_login().await;
    let no_outside = "DELETE FROM session_proofs WHERE method = 'outside_login'";
    server.database.run(no_outside).await;
    let (instead, has_passkey) = ("Wiki also asks for the login of", "Use your passkey");

    // They showed their passkey, which is enough, and go back in the browser.
    let sign_in = browser.get(&app.asking(&[("prompt", "login")])).await;
    let sign_in = sign_in.onward();
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    let page = browser.get(&sign_in).await;
    assert!(page.body.contains(has_passkey), "{}", page.body);
    assert!(!page.body.contains(instead), "{}", page.body);
    app.code(&browser.get(&done).await);

    // They showed a password first, where a passkey is taken and a password is not.
    let sign_in = browser.get(&app.asking(&[("prompt", "login")])).await;
    let sign_in = sign_in.onward();
    let by_password = "SET session_replication_role = replica;
        INSERT INTO passwords (person_id, hash) SELECT id, 'none' FROM people;
        CREATE TABLE public.by_passkey AS SELECT * FROM session_proofs;
        DELETE FROM session_proofs;
        INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
            SELECT gen_random_uuid(), session_id, person_id, 'password', now() FROM public.by_passkey";
    server.database.run(by_password).await;
    let page = browser.get(&sign_in).await;
    assert!(page.body.contains(has_passkey), "{}", page.body);
    assert!(!page.body.contains(instead), "{}", page.body);

    // They belong to a customer of the app alone, which takes its own login and nothing else.
    let north = server.database.value("SELECT id FROM organizations");
    let north = north.await;
    let south = second_organization(&server, &app).await;
    let theirs = server.database.outside_login(south.parse().unwrap()).await;
    let of_south = format!(
        r#"SET session_replication_role = replica;
        UPDATE organizations SET rules = '{{"methods": ["outside_login"]}}' WHERE id = '{south}';
        DELETE FROM session_proofs;
        INSERT INTO session_proofs SELECT * FROM public.by_passkey;
        UPDATE memberships SET ended_at = now() WHERE organization_id = '{north}'"#
    );
    server.database.run(of_south).await;
    let turned_away = browser.get(&app.asking(&[])).await.onward();
    let page = browser.get(&turned_away).await;
    assert_eq!(
        page.body.matches("/outside/go/").count(),
        1,
        "{}",
        page.body
    );
    let its = format!("/outside/go/{}", theirs.id);
    assert!(page.body.contains(&its), "{}", page.body);
}

/// An app can insist on how someone signed in. It then gets that or an error, and never a sign-in of
/// another kind that it would have to look for.
#[tokio::test]
async fn an_app_can_insist_on_a_way_of_signing_in() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let insists = |ways: &str| format!(r#"{{"id_token":{{"acr":{{"essential":true,{ways}}}}}}}"#);
    let by_passkey = insists(r#""values":["phr","other"]"#);
    let by_two_steps = insists(r#""value":"mfa""#);
    let unmet = "unmet_authentication_requirements";

    app.code(&browser.get(&app.asking(&[("claims", &by_passkey)])).await);
    let page = browser.get(&app.asking(&[("claims", &by_two_steps)])).await;
    assert_eq!(app.error(&page), unmet);
    let said = told(&server, &app, &page).await;
    assert_eq!(
        (&said["why"], &said["sent"]),
        (&json!("way_of_sign_in"), &json!("mfa"))
    );
    assert_eq!(said["allowed"], json!(["phr", "mfa", "sfa"]));
    assert_eq!(said["by"], "Robin Vega");

    // With a password alone they are asked for the passkey, unless the app wants no page.
    let one_step = r#"UPDATE organizations SET rules = '{"second_step": false}'"#;
    server.database.run(one_step).await;
    let password = "UPDATE session_proofs SET passkey_id = NULL, method = 'password'";
    server.database.run(password).await;
    let asks = [("claims", by_passkey.as_str())];
    let quiet = [asks[0], ("prompt", "none")];
    let page = browser.get(&app.asking(&quiet)).await;
    assert_eq!(app.error(&page), unmet);
    let page = through_sign_in(&mut browser, &mut passkey, &app.asking(&asks)).await;
    app.code(&page);
    // Once is enough: it would be the same again.
    server.database.run(password).await;
    let sign_in = browser.get(&app.asking(&asks)).await.onward();
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    server.database.run(password).await;
    assert_eq!(app.error(&browser.get(&done).await), unmet);

    for unclear in [
        r#"{"id_token": {"sub": {"value": 7}}}"#,
        r#"{"id_token": {"sub": {"values": ["a"]}}}"#,
        r#"{"id_token": {"acr": {"essential": true, "value": 7}}}"#,
    ] {
        let page = browser.get(&app.asking(&[("claims", unclear)])).await;
        assert_eq!(app.error(&page), "invalid_request", "{unclear}");
    }
}

/// Anyone can have a request kept, so it is short, and the app is told how short.
#[tokio::test]
async fn a_request_is_taken_up_to_a_length() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    // Signs that are three times as long in an address, there and back: what arrives counts.
    let longest = ":".repeat(2048);
    let path = app.asking(&[("prompt", "login"), ("state", &longest)]);
    let sign_in = browser.get(&path).await.onward();
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    let answer = |page: &Page| -> BTreeMap<_, _> {
        let to = Url::parse(page.header("location")).unwrap();
        to.query_pairs().into_owned().collect()
    };
    let got = answer(&browser.get(&done).await);
    assert!(got["state"] == longest && got.contains_key("code"));

    // The last is more than all of an address may be, and in signs that stay as long in it: a longer one is
    // refused by the server itself, as a head without an end.
    for (length, sign) in [(2049, ":"), (6000, ":"), (17_000, "a")] {
        let path = app.asking(&[("state", &sign.repeat(length))]);
        let got = answer(&server.browser().get(&path).await);
        assert_eq!(got["error"], "invalid_request");
        let detail = &got["error_description"];
        assert!(
            detail.contains("state") && detail.contains("2048"),
            "{detail}"
        );
        assert!(!got.contains_key("state"));
        let (_, number) = detail.split_once(" Reference ").unwrap();
        let said = entry(&server, &number[..9]).await;
        assert_eq!(said["sent"], format!("state of {length} bytes"));
    }
    assert_eq!(count(&server, "pending_requests").await, "0");
    // As a form too, with the longest there is of everything.
    let (hint, most) = ("a".repeat(8192), "a".repeat(2048));
    let sent = app.asks(&[("id_token_hint", &hint), ("state", &most)]);
    let page = send(&mut server.browser(), "/oauth/authorize", &sent).await;
    assert!(page.onward().starts_with("/oauth/continue?request="));

    // What is no form, or longer than is read at all, leads to no app. Loading the page again would
    // not help, and it does not say so.
    let long = app.asks(&[("state", &"a".repeat(17_000))]);
    let mut other = server.browser().with("content-type", "text/plain");
    for page in [
        send(&mut browser, "/oauth/authorize", &long).await,
        send(&mut other, "/oauth/authorize", &app.asks(&[])).await,
    ] {
        assert_eq!((page.status, page.header("location")), (400, ""));
        assert!(page.body.contains("could not read what the app sent"));
        assert!(page.body.contains("16 KiB") && !page.body.contains("again"));
        let said = logged(&server, &page).await;
        assert_eq!(
            (&said["why"], &said["told"]),
            (&json!("unreadable"), &json!(false))
        );
    }
}

/// A browser that is sent here over and over, without anyone signing in, has a cookie and a request
/// for each of the last ten visits.
#[tokio::test]
async fn visits_that_lead_nowhere_do_not_pile_up() {
    let server = Server::start().await;
    let (mut signed_in, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let mut stranger = server.browser();
    let mut visits = Vec::new();
    for _ in 0..80 {
        let page = stranger.get(&app.asking(&[])).await;
        visits.push(page.onward().replace("/sign-in", "/oauth/continue"));
        assert!(stranger.cookies.len() <= 10);
    }
    assert_eq!(stranger.cookies.len(), 10);
    assert_eq!(count(&server, "pending_requests").await, "10");
    assert_eq!(stranger.clone().get(&visits[69]).await.status, 410);
    for visit in [&visits[70], &visits[79]] {
        let page = through_sign_in(&mut stranger.clone(), &mut passkey, visit).await;
        app.code(&page);
    }

    // When there are too many of everyone's, those of whoever has the most make room.
    let fill = "INSERT INTO pending_requests (id, browser_hash, continue_at, data, expires_at)
        SELECT gen_random_uuid(), sha256(n::text::bytea), '/a', '{}', now() + interval '1 hour'
        FROM generate_series(1, 20000) AS n";
    server.database.run(fill).await;
    let mut late = server.browser();
    let visit = late.get(&app.asking(&[])).await.onward();
    let kept = count(&server, "pending_requests").await;
    assert!(kept.parse::<u32>().unwrap() <= 20_000, "{kept}");
    let visit = visit.replace("/sign-in", "/oauth/continue");
    app.code(&through_sign_in(&mut late, &mut passkey, &visit).await);
    app.code(&signed_in.get(&app.asking(&[])).await);

    // Whoever is signed in is not counted with those at the same address who are not.
    let begun = "SELECT count(*) FROM tries WHERE kind = 'sign_in_begun'";
    assert_eq!(server.database.value(begun).await, "1");
    signed_in.get(&app.asking(&[("prompt", "login")])).await;
    assert_eq!(server.database.value(begun).await, "2");
}

/// Another member, who joined with their address, in a browser where they are signed in.
async fn colleague(server: &Server) -> Browser {
    let person = PersonId::new();
    server
        .database
        .run(format!(
            "INSERT INTO people (id, name) VALUES ('{0}', 'Kim Aziz');
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), id, '{0}', 'Kim Aziz', 'kim@example.com', true
            FROM organizations",
            person.as_uuid()
        ))
        .await;
    let token = RandomToken::new(TokenKind::Session).unwrap();
    let (hash, now) = (*token.hash().as_bytes(), OffsetDateTime::now_utc());
    let started = server
        .store
        .start_session(person, SignedInBy::Passkey, hash, now);
    started.await.unwrap().unwrap();
    let mut browser = server.browser();
    let cookie = token.expose().to_owned();
    browser.cookies.insert(SESSION.to_owned(), cookie);
    browser
}

/// An app can say whom it means, with an ID token that may have expired or by the id it has.
#[tokio::test]
async fn someone_else_than_the_app_means_is_not_signed_in() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let mut colleague = colleague(&server).await;
    let app = connect(&server, "Wiki", true).await;
    let crm = connect(&server, "Crm", true).await;
    let tokens = app
        .tokens(&server, &app.code(&browser.get(&app.asking(&[])).await))
        .await;
    let theirs = crm
        .tokens(&server, &crm.code(&browser.get(&crm.asking(&[])).await))
        .await;
    let own = tokens["id_token"].as_str().unwrap();
    let quiet = |hint: &str| app.asking(&[("prompt", "none"), ("id_token_hint", hint)]);
    app.code(&browser.get(&quiet(own)).await);
    for wrong in [
        "nonsense",
        tokens["access_token"].as_str().unwrap(),
        theirs["id_token"].as_str().unwrap(),
        &support::altered(own),
    ] {
        let page = browser.get(&quiet(wrong)).await;
        assert_eq!(app.error(&page), "login_required");
        assert_eq!(told(&server, &app, &page).await["sent"], "id_token_hint");
        // Where the person can see who they are, a hint that says nothing is passed over.
        app.code(&browser.get(&app.asking(&[("id_token_hint", wrong)])).await);
    }
    let named = async |token: &Value| {
        let id = claims(&server, &app, token, "JWT").await;
        let sub = id["sub"].as_str().unwrap();
        format!(r#"{{"id_token": {{"sub": {{"value": "{sub}"}}}}}}"#)
    };
    let me = named(&tokens["id_token"]).await;
    app.code(&browser.get(&app.asking(&[("claims", &me)])).await);

    // Now the app means a colleague.
    let page = colleague.get(&app.asking(&[])).await;
    let tokens = app.tokens(&server, &app.code(&page)).await;
    let hint = tokens["id_token"].as_str().unwrap();
    let them = named(&tokens["id_token"]).await;
    assert_ne!(me, them);
    assert_eq!(
        app.error(&browser.get(&quiet(hint)).await),
        "login_required"
    );
    for asks in [("id_token_hint", hint), ("claims", &them)] {
        let path = app.asking(&[asks]);
        // They are asked to sign in as someone else, and once is enough.
        let page = through_sign_in(&mut browser, &mut passkey, &path).await;
        assert_eq!(app.error(&page), "login_required");
        let said = told(&server, &app, &page).await;
        assert_eq!(
            (&said["why"], &said["by"]),
            (&json!("someone_else"), &json!("Robin Vega"))
        );
        app.code(&colleague.get(&path).await);
    }
}

/// Whoever came from another login server is at the app who they were before, in all that it is told and asks
/// with. No other app hears of it.
#[tokio::test]
async fn an_app_is_told_the_id_that_it_knew_somebody_by_before() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let crm = connect(&server, "Crm", true).await;
    let kept = "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
        SELECT organization_id, id, (SELECT id FROM people), 'Robin|7' FROM apps WHERE name = 'wiki'";
    server.database.run(kept).await;
    let tokens = app
        .tokens(&server, &app.code(&browser.get(&app.asking(&[])).await))
        .await;
    let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
    let access = claims(&server, &app, &tokens["access_token"], "at+jwt").await;
    let told = userinfo(&server, &tokens["access_token"]).await.json();
    for said in [id, access, told] {
        assert_eq!(said["sub"], "Robin|7");
    }
    let hint = tokens["id_token"].as_str().unwrap();
    let named = r#"{"id_token": {"sub": {"value": "Robin|7"}}}"#;
    for asks in [("id_token_hint", hint), ("claims", named)] {
        app.code(&browser.get(&app.asking(&[("prompt", "none"), asks])).await);
    }
    let page = browser.get(&crm.asking(&[])).await;
    let theirs = crm.tokens(&server, &crm.code(&page)).await;
    let theirs = claims(&server, &crm, &theirs["id_token"], "JWT").await;
    assert_ne!(theirs["sub"], "Robin|7");
}

/// Two tabs that a browser without our cookie opens at once, as it does when it restores them. What
/// each is answered crosses with the other.
#[tokio::test]
async fn two_tabs_opened_at_once_each_find_their_own_app() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let wiki = connect(&server, "Wiki", true).await;
    let crm = connect(&server, "Crm", true).await;
    let mut browser = server.browser();
    // Both ask before either has an answer, so neither shows a cookie.
    let (mut one, mut two) = (browser.clone(), browser.clone());
    let to_wiki = one.get(&wiki.asking(&[])).await.onward();
    let to_crm = two.get(&crm.asking(&[])).await.onward();
    browser.cookies.extend(one.cookies);
    browser.cookies.extend(two.cookies);
    assert_eq!(browser.cookies.len(), 2);

    // The pages too are asked for at once.
    let (mut one, mut two) = (browser.clone(), browser.clone());
    let (wiki_form, wiki_asked) = one.start(&to_wiki, support::sign_in_fields(&to_wiki)).await;
    let (crm_form, crm_asked) = two.start(&to_crm, support::sign_in_fields(&to_crm)).await;
    browser.cookies.extend(one.cookies);
    browser.cookies.extend(two.cookies);
    let page = browser.get(&to_wiki).await;
    assert!(page.body.contains("Sign in to open Wiki"));
    let page = browser.get(&to_crm).await;
    assert!(page.body.contains("Sign in to open Crm"));

    for (app, path, form, asked) in [
        (&wiki, &to_wiki, wiki_form, wiki_asked),
        (&crm, &to_crm, crm_form, crm_asked),
    ] {
        let used = passkey.sign(&asked["options"]);
        let done = browser.finish(path, &form, &asked, used).await.onward();
        let code = app.code(&browser.get(&done).await);
        app.tokens(&server, &code).await;
    }
    // Nothing of that is left behind.
    let left: Vec<_> = browser.cookies.keys().map(String::as_str).collect();
    assert_eq!(left, [SESSION]);

    // One tab's cookie is worth nothing for another's request, nor another browser's for either.
    let (mut one, mut two) = (server.browser(), server.browser());
    let first = one.get(&wiki.asking(&[])).await.onward();
    let second = two.get(&crm.asking(&[])).await.onward();
    for (browser, theirs) in [(&mut one, &second), (&mut two, &first)] {
        let page = browser
            .get(&theirs.replace("/sign-in", "/oauth/continue"))
            .await;
        assert_eq!(page.status, 410);
        assert!(page.body.contains("This sign-in is over"));
    }
}

/// Everyone who signs in lands on the first page, which sends them on. Whoever came from an app ends
/// at that app all the same, also when they left the console to sign in at the same time.
#[tokio::test]
async fn a_request_of_an_app_goes_on_beside_one_of_the_console() {
    let server = Server::start().await;
    let (mut owner, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let from_the_console = "/console/_sign-in?to=/console/acme";
    // As new as a browser can be, with both tabs opened at once.
    let mut new = server.browser();
    let (mut one, mut two) = (new.clone(), new.clone());
    let to_wiki = one.get(&app.asking(&[])).await.onward();
    let to_console = two.get(from_the_console).await.onward();
    new.cookies.extend(one.cookies);
    new.cookies.extend(two.cookies);
    let of_new = (new, to_wiki, to_console);
    // And someone who is signed in, and is asked again by both.
    let to_wiki = owner.get(&app.asking(&[("prompt", "login")])).await;
    let to_console = owner.get(from_the_console).await.onward();
    let of_owner = (owner, to_wiki.onward(), to_console);

    for (mut browser, to_wiki, to_console) in [of_new, of_owner] {
        // Neither is gone on with by the other's page.
        for (theirs, own) in [
            (&to_wiki, "/console/_back"),
            (&to_console, "/oauth/continue"),
        ] {
            let page = browser.get(&theirs.replace("/sign-in", own)).await;
            let refused = page.status == 410 || page.header("location") == "/console";
            assert!(refused, "{own}: {}", page.status);
        }
        let done = browser.sign_in(&to_console, &mut passkey).await.onward();
        assert_eq!(browser.get(&done).await.onward(), "/console/acme");
        let done = browser.sign_in(&to_wiki, &mut passkey).await.onward();
        assert!(done.starts_with("/oauth/continue?request="), "{done}");
        app.code(&browser.get(&done).await);
        // With no request there is only the first page.
        let done = browser.clone().sign_out().await.onward();
        assert_eq!(done, "/sign-in?signed-out");
        let done = server.browser().sign_in("/sign-in", &mut passkey).await;
        assert_eq!(done.onward(), "/");
    }
}

/// Refusal R8 on the way to an app. The pages of `oidc` are drawn by `signin`, and each is answered by
/// a path of its own.
#[tokio::test]
async fn the_pages_on_the_way_to_an_app_have_the_policy_of_the_others() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    second_organization(&server, &app).await;
    let choose = browser.get(&app.asking(&[])).await.onward();
    let elsewhere = app.asking(&[("redirect_uri", "https://evil.example/")]);
    let mut seen = Vec::new();
    for (path, status) in [
        (choose.as_str(), 200),
        ("/oauth/authorize", 400),
        (&elsewhere, 400),
        ("/oauth/continue?request=none", 410),
    ] {
        let page = browser.get(path).await;
        assert_eq!(page.status, status, "{path}");
        seen.push(page);
    }
    let long = "a".repeat(20_000);
    let unread = browser.submit("/oauth/authorize", long).await;
    assert_eq!(unread.status, 400);
    seen.push(unread);
    for page in seen {
        assert_eq!(page.header("content-security-policy"), support::POLICY);
        assert_eq!(page.header("x-frame-options"), "DENY");
        assert_eq!(page.header("cache-control"), "no-store");
        for inline in ["<style", "style=", "onclick", "<script>", "javascript:"] {
            assert!(!page.body.contains(inline), "{inline}");
        }
    }
}

/// Refusal R18 for a kept request: of 50 tries at once one gets a code, and of 50 uses of that one
/// gets tokens.
#[tokio::test]
async fn of_50_at_once_one_gets_a_code_and_one_gets_tokens() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let sign_in = browser.get(&app.asking(&[("prompt", "login")])).await;
    let done = browser.sign_in(&sign_in.onward(), &mut passkey).await;
    let done = done.onward();
    let mut tries = tokio::task::JoinSet::new();
    for _ in 0..50 {
        let (browser, done) = (browser.clone(), done.clone());
        tries.spawn(answered(move || {
            let (mut browser, done) = (browser.clone(), done.clone());
            async move { browser.get(&done).await }
        }));
    }
    let pages = tries.join_all().await;
    let (won, lost): (Vec<_>, Vec<_>) = pages.into_iter().partition(|page| page.status == 303);
    assert_eq!(won.len(), 1);
    assert!(lost.iter().all(|page| page.status == 410));

    let code = app.code(&won[0]);
    let mut tries = tokio::task::JoinSet::new();
    for _ in 0..50 {
        let (caller, sent) = (app.caller(&server), app.exchanges(&code, &[]));
        tries.spawn(answered(move || {
            let (mut caller, sent) = (caller.clone(), sent.clone());
            async move { send(&mut caller, "/oauth/token", &sent).await }
        }));
    }
    let pages = tries.join_all().await;
    let got: Vec<_> = pages.iter().filter(|page| page.status == 200).collect();
    // The one that wins can find that the others have ended its sign-in already.
    assert!(got.len() <= 1);
    for page in pages.iter().filter(|page| page.status != 200) {
        assert_eq!(refused(page), (400, "invalid_grant".to_owned()));
    }
    let uses = "SELECT count(*) FROM auth_codes WHERE used_at IS NOT NULL";
    assert_eq!(server.database.value(uses).await, "1");
    let ended = "SELECT count(*) FROM app_sessions WHERE ended_at IS NOT NULL";
    assert_eq!(server.database.value(ended).await, "1");
}

/// A form of another site comes without our cookies, and works all the same.
#[tokio::test]
async fn an_app_can_send_its_request_as_a_form() {
    let server = Server::start().await;
    let (browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    for signed_in in [true, false] {
        // What a browser does with cookies that are `SameSite=Lax`.
        let mut form = server.browser().with("origin", "https://wiki.example.com");
        let page = send(&mut form, "/oauth/authorize", &app.asks(&[])).await;
        let to = page.onward();
        assert!(to.starts_with("/oauth/continue?request="), "{to}");
        assert!(page.header("set-cookie").contains("SameSite=Lax"));
        let mut then = if signed_in {
            browser.clone()
        } else {
            server.browser()
        };
        then.cookies.extend(form.cookies);
        if signed_in {
            app.code(&then.get(&to).await);
        } else {
            let page = through_sign_in(&mut then, &mut passkey, &to).await;
            app.code(&page);
        }
    }
}

/// A second organization that the app is opened to, which everyone has joined with their address. Its id.
/// Somebody's organizations are listed by the id of who they are there, so this one comes after the first.
async fn second_organization(server: &Server, app: &App) -> String {
    server
        .database
        .run(format!(
            "INSERT INTO organizations (id, name, title)
            VALUES (gen_random_uuid(), 'southwind', 'Southwind <Dental>');
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT ('f0000000-0000-7000-8000-' || right(p.id::text, 12))::uuid, o.id, p.id, p.name,
                'robin@example.com', true
            FROM organizations o, people p
            WHERE o.name = 'southwind';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE o.name = 'southwind';
            INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), m.organization_id, '{}', m.id
            FROM memberships m JOIN organizations o ON o.id = m.organization_id
            WHERE o.name = 'southwind'",
            app.id
        ))
        .await;
    let id = "SELECT id FROM organizations WHERE name = 'southwind'";
    server.database.value(id).await
}

/// Somebody who is of the other organization alone, and of none of the app's own: what the app does for them
/// afterwards, and what they see and end themselves, goes by what is open to theirs.
#[tokio::test]
async fn somebody_of_the_other_organization_alone_stays_signed_in_sees_the_app_and_signs_out() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    second_organization(&server, &app).await;
    let leaves = "UPDATE memberships SET ended_at = now()
        WHERE organization_id = (SELECT organization_id FROM apps)";
    server.database.run(leaves).await;
    let offline = "UPDATE oidc_connections SET offline_access = true";
    server.database.run(offline).await;
    let path = app.asking(&[("scope", "openid offline_access")]);
    let code = app.code(&browser.get(&path).await);
    let tokens = app.tokens(&server, &code).await;
    let refreshes = async |with: &Value| {
        let fields = [
            ("grant_type", "refresh_token"),
            ("refresh_token", with.as_str().unwrap()),
        ];
        let fields = fields.map(|(name, value)| (name.to_owned(), value.to_owned()));
        answered(|| async { send(&mut app.caller(&server), "/oauth/token", &fields).await }).await
    };
    let next = refreshes(&tokens["refresh_token"]).await;
    assert_eq!(next.status, 200, "{}", next.body);

    let apps = browser.get("/apps").await.body;
    assert!(apps.contains("Wiki"), "{apps}");
    let own = browser.get("/ways-in").await.body;
    assert!(own.contains("Opened from it: Wiki."), "{own}");

    let form = browser.get("/sign-out").await.form_token();
    let out = browser.submit("/sign-out", format!("form={form}")).await;
    assert_eq!(out.status, 303, "{}", out.body);
    let last = refreshes(&next.json()["refresh_token"]).await;
    assert_eq!(refused(&last), (400, "invalid_grant".to_owned()));
}

#[tokio::test]
async fn someone_in_two_organizations_chooses_through_which() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let quiet = browser.get(&app.asking(&[("prompt", "none")])).await;
    assert_eq!(app.error(&quiet), "interaction_required");
    let to = browser.get(&app.asking(&[])).await.onward();
    let page = browser.get(&to).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body.contains("Where do you want to open Wiki?"));
    let line = "This is the sign-in at <bdi>login.example.com</bdi>. It is for <bdi>Wiki</bdi>, an app \
        of <bdi>Northwind Dental</bdi>.";
    assert!(page.body.contains(line), "{}", page.body);
    assert!(page.body.contains("Northwind Dental"));
    assert!(!page.body.contains("<Dental>"));
    assert!(
        page.header("content-security-policy")
            .contains("frame-ancestors 'none'")
    );
    let (_, link) = page.body.split_once(&format!("href=\"{ISSUER}")).unwrap();
    assert!(link.contains(&south));
    let choice = format!("{to}&through={south}");

    // One that asks for more than they have shown says so, and does not ask them to choose again.
    let rules = |rules: &str| {
        format!("UPDATE organizations SET rules = '{rules}' WHERE name = 'southwind'")
    };
    let strict = r#"{"methods": ["outside_login"]}"#;
    server.database.run(rules(strict)).await;
    let refused = browser.get(&choice).await.onward();
    assert!(refused.starts_with("/no-access?") && refused.contains(&south));
    let page = browser.get(&refused).await;
    assert!(page.body.contains("asks for another way to sign in"));
    server.database.run(rules("{}")).await;
    assert_eq!(browser.get(&refused).await.onward(), choice);

    // One that is not theirs opens nothing.
    let other = format!("{to}&through={}", hallkeep_core::OrganizationId::new());
    let refused = browser.get(&other).await.onward();
    assert!(refused.starts_with("/no-access?"), "{refused}");
    assert_eq!(browser.get(&refused).await.status, 200);

    app.code(&browser.get(&choice).await);
    assert_eq!(browser.get(&choice).await.status, 410);
}

/// An app can name the organization, by the id that the claim `organization` says. Then nobody chooses,
/// also where nothing may be shown, and no other one in the address of a page of ours takes its place.
#[tokio::test]
async fn an_app_names_the_organization_that_it_is_opened_through() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let north = server
        .database
        .value("SELECT organization_id FROM apps")
        .await;
    let named = ("organization", south.as_str());
    let claimed = r#"{"id_token": {"organization": null}}"#;
    for asks in [
        &[named][..],
        &[named, ("prompt", "none")],
        &[named, ("claims", claimed)],
    ] {
        let code = app.code(&browser.get(&app.asking(asks)).await);
        let tokens = app.tokens(&server, &code).await;
        let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
        assert_eq!(id["organization"]["id"], south.as_str(), "{id}");
        assert_eq!(id["organization"]["name"], "southwind", "{id}");
    }

    // As a form it is kept, and goes on by a page of ours.
    let form = app.asks(&[named]);
    let to = send(&mut browser, "/oauth/authorize", &form).await.onward();
    assert!(to.ends_with(&format!("&through={south}&only=1")), "{to}");
    let to = to.replace(&south, &north);
    let code = app.code(&browser.get(&to).await);
    let tokens = app.tokens(&server, &code).await;
    let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
    assert_eq!(id["organization"]["id"], south.as_str(), "{id}");

    // What it asks of whoever comes is asked, and of nobody else's.
    let strict = r#"UPDATE organizations SET rules = '{"methods": ["outside_login"]}'
        WHERE name = 'southwind'"#;
    server.database.run(strict).await;
    let quiet = browser.get(&app.asking(&[named, ("prompt", "none")])).await;
    assert_eq!(app.error(&quiet), "interaction_required");
    let refused = browser.get(&app.asking(&[named])).await.onward();
    assert!(refused.starts_with("/no-access?"), "{refused}");
    assert!(refused.contains(&south), "{refused}");
    let page = browser.get(&refused).await;
    assert!(page.body.contains("asks for another way to sign in"));
}

/// Refusal R21: an app can name any organization. One that the person is no member of, one that there is
/// none of, one that does not have the app and one that they have left all answer alike, and Hallkeep does
/// as much for each, so that how long it takes says no more than the answer.
#[tokio::test]
async fn a_named_organization_that_opens_nothing_says_not_why() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let left = second_organization(&server, &app).await;
    server
        .database
        .run(format!(
            "INSERT INTO organizations (id, name, title)
            VALUES (gen_random_uuid(), 'eastwind', 'Eastwind'),
                (gen_random_uuid(), 'westwind', 'Westwind');
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE o.name = 'eastwind';
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), o.id, p.id, p.name, 'robin@example.com', true
            FROM organizations o, people p WHERE o.name = 'westwind';
            UPDATE memberships SET ended_at = now() WHERE organization_id = '{left}'"
        ))
        .await;
    let id = |name: &str| format!("SELECT id FROM organizations WHERE name = '{name}'");
    let not_theirs = server.database.value(&id("eastwind")).await;
    let without_the_app = server.database.value(&id("westwind")).await;
    let none = hallkeep_core::OrganizationId::new().to_string();
    let all = [&not_theirs, &none, &without_the_app, &left];
    // With nothing named they get in, so that each no is about the one that was named.
    app.code(&browser.get(&app.asking(&[("prompt", "none")])).await);

    let written = |number: String| {
        format!(
            "SELECT coalesce(string_agg(concat_ws(' ', CASE
                WHEN organization_id IS NULL THEN 'nobody'
                WHEN organization_id = (SELECT organization_id FROM apps) THEN 'owner'
                ELSE 'named' END, kind, details ->> 'reason'), ', '
                ORDER BY organization_id NULLS FIRST), '')
            FROM audit_log WHERE reference = '{number}'"
        )
    };
    let mut quiet = Vec::new();
    for organization in all {
        let asks = [("organization", organization.as_str()), ("prompt", "none")];
        let page = browser.get(&app.asking(&asks)).await;
        let error = app.error(&page);
        let detail = app.answer(&page)["error_description"].clone();
        let (words, number) = detail.split_once(" Reference ").unwrap();
        let log = server
            .database
            .value(&written(number[..9].to_owned()))
            .await;
        quiet.push((error, words.to_owned(), log));
    }
    let same = (
        "access_denied".to_owned(),
        "The app does not open for this person.".to_owned(),
        "nobody app_refused not_a_member, owner app_refused not_a_member".to_owned(),
    );
    assert_eq!(quiet, vec![same; all.len()]);

    // The page goes by what they know of themselves: one that is not theirs has no button, whether it exists, has the
    // app or was theirs. One that is theirs has it, and says nothing of whether the app is open to that one.
    let mut shown = Vec::new();
    for (at, organization) in [
        &not_theirs,
        &none,
        &left,
        &without_the_app,
        &without_the_app,
    ]
    .into_iter()
    .enumerate()
    {
        if at == 4 {
            let opened =
                "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
                WHERE o.name = 'westwind'";
            server.database.run(opened).await;
        }
        let asks = [("organization", organization.as_str())];
        let to = browser.get(&app.asking(&asks)).await.onward();
        assert!(to.starts_with("/no-access?request="), "{to}");
        assert!(to.contains(organization.as_str()), "{to}");
        let page = browser.get(&to).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert!(page.body.contains("You do not have access to Wiki"));
        let (_, after) = to.split_once("request=").unwrap();
        let (_, number) = page.body.split_once("give them this number: ").unwrap();
        let body = page.body.replace(organization.as_str(), "THE ORGANIZATION");
        let body = body.replace(&after[..36], "THE REQUEST");
        shown.push(body.replace(&number[..9], "THE NUMBER"));
    }
    assert_eq!(shown[1], shown[0]);
    assert_eq!(shown[2], shown[0]);
    assert_eq!(shown[4], shown[3]);
    let has_button = |page: &String| page.contains("/no-access/ask");
    assert!(!has_button(&shown[0]) && has_button(&shown[3]));
}

/// An app goes on naming the organization. So the page of a yes that another one gave is shown only where
/// its button opens the app.
#[tokio::test]
async fn a_yes_of_another_organization_is_no_way_into_the_one_that_is_named() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    server.database.run("DELETE FROM access").await;
    let to = browser
        .get(&app.asking(&[("organization", &south)]))
        .await
        .onward();
    let page = browser.get(&to).await;
    let (_, asked) = to.split_once('?').unwrap();
    let form = format!("form={}&{asked}", page.form_token());
    browser.submit("/no-access/ask", form).await;
    let give = format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), organization_id, '{}', id FROM memberships
        WHERE organization_id <> '{south}'",
        app.id
    );
    server.database.run(give).await;
    let page = browser.get(&to).await;
    if page.body.contains("Wiki is open to you") {
        let (_, link) = page
            .body
            .split_once(&format!("href=\"{ISSUER}/oauth"))
            .unwrap();
        let link = link.split_once('"').unwrap().0.replace("&#38;", "&");
        app.code(&browser.get(&format!("/oauth{link}")).await);
    }
}

/// What the page says is what would come of the app's own request.
#[tokio::test]
async fn trying_a_connection_says_nothing_false_of_a_named_organization() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let none = hallkeep_core::OrganizationId::new().to_string();
    for (named, opens) in [(&south, true), (&none, false)] {
        let asks = [("organization", named.as_str())];
        let trial = app.asking(&asks).replace("/oauth/authorize", "/oauth/try");
        let page = browser.get(&trial).await.body;
        // The other one that they are in, which the app would not be told.
        assert!(!page.contains("northwind-dental"), "{page}");
        assert!(opens || !page.contains("you get in"), "{page}");
    }
}

/// Where the app names none, it is said of the organization that they have access in, by whose rules they get in.
#[tokio::test]
async fn trying_a_connection_goes_through_the_organization_that_they_have_access_in() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let of = "UPDATE memberships SET name = 'Robin of the South' WHERE organization_id = ";
    server.database.run(format!("{of}'{south}'")).await;
    let trial = |changes: &[(&str, &str)]| {
        app.asking(changes)
            .replace("/oauth/authorize", "/oauth/try")
    };

    // In both: they are asked, and it is said of the app's own.
    let page = browser.get(&trial(&[])).await.body;
    for part in [
        "<h1>Wiki opens for you</h1>",
        "(Northwind Dental, Southwind &#60;Dental&#62;), and are asked each time",
        "is so for Northwind Dental.",
        "northwind-dental",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let quiet = [("prompt", "none")];
    let page = browser.get(&trial(&quiet)).await.body;
    assert!(page.contains("does not open for you yet"), "{page}");
    assert!(page.contains("(interaction_required)"), "{page}");
    let told = browser.get(&app.asking(&quiet)).await;
    assert_eq!(app.error(&told), "interaction_required");

    // In the other one alone.
    let here = format!("DELETE FROM access WHERE organization_id <> '{south}'");
    server.database.run(here).await;
    let page = browser.get(&trial(&quiet)).await.body;
    for part in [
        "<h1>Wiki opens for you</h1>",
        "as somebody of Southwind &#60;Dental&#62;.",
        &south,
        "Robin of the South",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert!(
        !page.contains("northwind-dental") && !page.contains("Robin Vega"),
        "{page}"
    );
    app.code(&browser.get(&app.asking(&quiet)).await);

    // It asks for more than they have shown.
    let strict = r#"UPDATE organizations SET rules = '{"methods": ["outside_login"]}' WHERE name = 'southwind'"#;
    server.database.run(strict).await;
    let page = browser.get(&trial(&[])).await.body;
    assert!(page.contains("does not open for you yet"), "{page}");
    assert!(
        page.contains("Southwind &#60;Dental&#62; asks for another way to sign in"),
        "{page}"
    );
    assert!(!page.contains("would be told of you"), "{page}");
    let to = browser.get(&app.asking(&[])).await.onward();
    assert!(!to.starts_with("https://wiki"), "{to}");
}

/// Refusal R53. A trial knows no more of an organization that has ended than a sign-in does: neither of the one that
/// they came through, nor of the one that the app belongs to.
#[tokio::test]
async fn a_connection_is_not_tried_in_or_through_an_organization_that_has_ended() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let here = format!("DELETE FROM access WHERE organization_id <> '{south}'");
    server.database.run(here).await;
    let trial = |changes: &[(&str, &str)]| {
        app.asking(changes)
            .replace("/oauth/authorize", "/oauth/try")
    };
    let end = |more: &[&str]| {
        let (good, said) = support::run(&server.database, &[&["end-organization"], more].concat());
        assert!(good, "{said}");
    };
    let page = browser.get(&trial(&[])).await.body;
    assert!(page.contains("<h1>Wiki opens for you</h1>"), "{page}");

    end(&["southwind", "--yes"]);
    let page = browser.get(&trial(&[])).await.body;
    for part in [
        "does not open for you yet",
        "you were not given access",
        "somebody of Northwind Dental.",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    assert!(!page.contains("outhwind"), "{page}");
    let named = browser.get(&trial(&[("organization", &south)])).await.body;
    assert!(
        !named.contains("outhwind") && !named.contains("you get in"),
        "{named}"
    );
    end(&["southwind", "--take-back"]);

    // As an app that never was.
    let id = hallkeep_core::AppId::new().to_string();
    let never = browser.get(&trial(&[("client_id", &id)])).await;
    assert_eq!(never.status, 404);
    end(&["northwind-dental", "--yes"]);
    let page = browser.get(&trial(&[])).await;
    assert_eq!((page.status, page.body), (404, never.body));
}

/// Asking for access where the app named an organization asks for it in that one: that the app opens through
/// another is no yes to it, and the asking reaches somebody.
#[tokio::test]
async fn access_is_asked_for_in_the_organization_that_the_app_names() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let taken = format!("DELETE FROM access WHERE organization_id = '{south}'");
    server.database.run(taken).await;
    let asks = app.asking(&[("organization", &south)]);
    let to = browser.get(&asks).await.onward();
    let page = browser.get(&to).await;
    assert!(page.body.contains("You do not have access to Wiki"));
    assert!(page.body.contains("Ask for access"), "{}", page.body);
    let (_, asked) = to.split_once('?').unwrap();
    let form = format!("form={}&{asked}", page.form_token());
    browser.submit("/no-access/ask", form).await;
    let page = browser.get(&to).await;
    assert!(
        page.body.contains("You asked for <b>Wiki</b>"),
        "{}",
        page.body
    );
    let waits = format!("SELECT count(*) FROM access_requests WHERE organization_id = '{south}'");
    until("the asking is passed on there", async || {
        server.database.value(&waits).await == "1"
    })
    .await;
    let everywhere = "SELECT count(*) FROM access_requests";
    assert_eq!(server.database.value(everywhere).await, "1");

    // Given in the other one again, it is no yes to what they asked for.
    server
        .database
        .run(format!(
            "DELETE FROM access; INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{}', id FROM memberships
            WHERE organization_id <> '{south}'",
            app.id
        ))
        .await;
    let page = browser.get(&to).await;
    assert!(!page.body.contains("the answer is yes"), "{}", page.body);
    assert!(
        page.body.contains("You asked for <b>Wiki</b>"),
        "{}",
        page.body
    );

    server
        .database
        .run(format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{}', id FROM memberships
            WHERE organization_id = '{south}'",
            app.id
        ))
        .await;
    let page = browser.get(&to).await;
    assert!(page.body.contains("Wiki is open to you"), "{}", page.body);
    let (_, link) = page
        .body
        .split_once(&format!("href=\"{ISSUER}/oauth"))
        .unwrap();
    let link = link.split_once('"').unwrap().0.replace("&#38;", "&");
    app.code(&browser.get(&format!("/oauth{link}")).await);
}

/// Where the app names an organization that is not theirs, asking reaches nobody. So there is no button for it, nor is one
/// promised for later. Nothing is said of whether there is such an organization.
#[tokio::test]
async fn nobody_is_offered_to_ask_where_it_reaches_nobody() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    server.database.run("DELETE FROM access").await;
    let asks_at = async |browser: &mut Browser, organization: &str| {
        let asks = app.asking(&[("organization", organization)]);
        let to = browser.get(&asks).await.onward();
        (browser.get(&to).await, to)
    };
    // One is asked while it is theirs, and then they leave it.
    let (page, to) = asks_at(&mut browser, &south).await;
    assert!(page.body.contains("Ask for access"), "{}", page.body);
    let (_, asked) = to.split_once('?').unwrap();
    let form = format!("form={}&{asked}", page.form_token());
    browser.submit("/no-access/ask", form).await;
    let later = "After 30 days without one you can ask again.";
    for at in [&*to, "/apps"] {
        let page = browser.get(at).await.body;
        assert!(page.contains(later), "{at}: {page}");
    }
    let apps = browser.get("/apps").await.body;
    let named = "You asked for <b>Wiki</b> at <b>Southwind &#60;Dental&#62;</b> on ";
    assert!(apps.contains(named), "{apps}");
    server
        .database
        .run(format!(
            "UPDATE memberships SET ended_at = now() WHERE organization_id = '{south}'"
        ))
        .await;
    for at in [&*to, "/apps"] {
        let page = browser.get(at).await.body;
        assert!(
            page.contains("You asked for <b>Wiki</b> on "),
            "{at}: {page}"
        );
        assert!(
            !page.contains("ask again") && !page.contains("Southwind"),
            "{at}: {page}"
        );
    }
    let old = "SET session_replication_role = replica;
        UPDATE asked_access SET created_at = now() - interval '31 days'";
    server.database.run(old).await;
    let apps = browser.get("/apps").await.body;
    assert!(apps.contains("nobody has answered in 30 days"), "{apps}");
    assert!(!apps.contains("/apps/ask"), "{apps}");

    server.database.run("DELETE FROM asked_access").await;
    let none = hallkeep_core::OrganizationId::new().to_string();
    let mut told = Vec::new();
    for organization in [&south, &none] {
        let (page, _) = asks_at(&mut browser, organization).await;
        assert!(!page.body.contains("/no-access/ask"), "{}", page.body);
        let says = "Wiki names an organization that you do not belong to, so nobody can be asked from here.";
        assert!(page.body.contains(says), "{}", page.body);
        told.push(page.body.matches('<').count());
    }
    assert_eq!(told[0], told[1]);
}

/// "You asked" stands where the one that the app names was asked, and at another they can ask.
#[tokio::test]
async fn what_was_asked_of_others_is_not_waited_for_in_a_named_organization() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let north = "SELECT id FROM organizations WHERE name <> 'southwind'";
    let north = server.database.value(north).await;
    server.database.run("DELETE FROM access").await;
    let waits = |organization: &str| {
        format!(
            "SELECT coalesce(string_agg(id::text, ','), '') FROM access_requests
            WHERE organization_id = '{organization}'"
        )
    };
    // Where asking led them, after they asked there.
    let ask = async |browser: &mut Browser, organization: &str| {
        let asks = app.asking(&[("organization", organization)]);
        let to = browser.get(&asks).await.onward();
        let page = browser.get(&to).await;
        assert!(page.body.contains("Ask for access"), "{}", page.body);
        let (_, asked) = to.split_once('?').unwrap();
        let form = format!("form={}&{asked}", page.form_token());
        browser.submit("/no-access/ask", form).await;
        to
    };
    let at_south = ask(&mut browser, &south).await;
    until("south is asked", async || {
        !server.database.value(&waits(&south)).await.is_empty()
    })
    .await;
    let first = server.database.value(&waits(&south)).await;
    assert_eq!(server.database.value(&waits(&north)).await, "");

    let at_north = ask(&mut browser, &north).await;
    until("north is asked", async || {
        !server.database.value(&waits(&north)).await.is_empty()
    })
    .await;
    // South is not asked a second time, and both are waited for.
    assert_eq!(server.database.value(&waits(&south)).await, first);
    for to in [&at_south, &at_north] {
        let page = browser.get(to).await;
        assert!(
            page.body.contains("You asked for <b>Wiki</b>"),
            "{}",
            page.body
        );
    }

    // A no is of the one that said it, and holds there, whatever is asked in between.
    server
        .database
        .run(format!(
            "DELETE FROM access_requests WHERE organization_id = '{south}';
            UPDATE asked_access SET answered_at = now(), reason = 'Not this month'
            WHERE named = '{south}'"
        ))
        .await;
    let page = browser.get(&at_south).await;
    assert!(page.body.contains("Not this month"), "{}", page.body);
    assert!(!page.body.contains("Ask for access"), "{}", page.body);
    let page = browser.get(&at_north).await;
    assert!(!page.body.contains("Not this month"), "{}", page.body);
    assert!(
        page.body.contains("You asked for <b>Wiki</b>"),
        "{}",
        page.body
    );
    // Also by whoever sends the form where there is no button for it, of an organization that is not theirs.
    let none = hallkeep_core::OrganizationId::new().to_string();
    let asks = app.asking(&[("organization", &none)]);
    let to = browser.get(&asks).await.onward();
    let form = browser.get(&to).await.form_token();
    let (_, asked) = to.split_once('?').unwrap();
    let form = format!("form={form}&{asked}");
    browser.submit("/no-access/ask", form).await;
    let page = browser.get(&at_south).await;
    assert!(page.body.contains("Not this month"), "{}", page.body);
    assert!(!page.body.contains("Ask for access"), "{}", page.body);

    // Asked without a name, it is asked of each that they are in then, and not of one that they join later.
    server
        .database
        .run("DELETE FROM asked_access; DELETE FROM access_requests")
        .await;
    let chooses = browser.get(&app.asking(&[])).await.onward();
    let page = browser.get(&chooses).await;
    let (_, asked) = chooses.split_once('?').unwrap();
    let form = format!("form={}&{asked}", page.form_token());
    browser.submit("/no-access/ask", form).await;
    until("both are asked", async || {
        let both = "SELECT count(*) FROM access_requests";
        server.database.value(both).await == "2"
    })
    .await;
    server
        .database
        .run(
            "INSERT INTO organizations (id, name, title)
            VALUES (gen_random_uuid(), 'westwind', 'Westwind');
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), o.id, p.id, p.name, 'robin@example.com', true
            FROM organizations o, people p WHERE o.name = 'westwind';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE o.name = 'westwind'",
        )
        .await;
    let page = browser.get(&at_south).await;
    assert!(
        page.body.contains("You asked for <b>Wiki</b>"),
        "{}",
        page.body
    );
    let west = "SELECT id FROM organizations WHERE name = 'westwind'";
    let west = server.database.value(west).await;
    ask(&mut browser, &west).await;
    until("west is asked", async || {
        !server.database.value(&waits(&west)).await.is_empty()
    })
    .await;
}

/// A no holds for a week where it was said, with its reason, whatever they ask of another meanwhile: whoever
/// said it was told so.
#[tokio::test]
async fn a_no_holds_for_a_week_whatever_is_asked_of_another_organization() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let north = "SELECT id FROM organizations WHERE name <> 'southwind'";
    let north = server.database.value(north).await;
    let mut browser = colleague(&server).await;
    let waits = |organization: &str| {
        format!("SELECT count(*) FROM access_requests WHERE organization_id = '{organization}'")
    };
    let mut ask = async |organization: &str| {
        let asks = app.asking(&[("organization", organization)]);
        let to = browser.get(&asks).await.onward();
        let page = browser.get(&to).await;
        let (_, asked) = to.split_once('?').unwrap();
        let form = format!("form={}&{asked}", page.form_token());
        browser.submit("/no-access/ask", form).await;
        browser.get(&to).await.body
    };
    ask(&north).await;
    until("north is asked", async || {
        server.database.value(waits(&north)).await == "1"
    })
    .await;
    let requests = "/api/v1/organizations/northwind-dental/access-requests";
    let all = owner.get(requests).await.json();
    let id = all["items"][0]["id"].as_str().unwrap();
    let no = json!({ "reason": "The licences are used up" });
    let declined = owner.post(&format!("{requests}/{id}/decline"), &no).await;
    assert_eq!(declined.status, 200, "{}", declined.body);
    assert!(ask(&north).await.contains("The licences are used up"));

    ask(&south).await;
    until("south is asked", async || {
        server.database.value(waits(&south)).await == "1"
    })
    .await;
    let page = ask(&north).await;
    assert!(page.contains("The licences are used up"), "{page}");
    assert_eq!(server.database.value(waits(&north)).await, "0");
}

/// "They see that you ask" stands only as long as they do.
#[tokio::test]
async fn nobody_waits_where_what_they_asked_is_over() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let north = "SELECT id FROM organizations WHERE name <> 'southwind'";
    let north = server.database.value(north).await;
    server.database.run("DELETE FROM access").await;
    let mut look = async |organization: &str, asks_too: bool| {
        let asks = app.asking(&[("organization", organization)]);
        let to = browser.get(&asks).await.onward();
        let page = browser.get(&to).await;
        if asks_too {
            let (_, asked) = to.split_once('?').unwrap();
            let form = format!("form={}&{asked}", page.form_token());
            browser.submit("/no-access/ask", form).await;
        }
        page.body
    };
    // The page and the list of the admins say the same of south, on each of these days.
    let waits = format!(
        "SELECT count(*) FROM access_requests WHERE organization_id = '{south}' AND expires_at > now()"
    );
    let later = |days: u32| {
        let back = format!(
            "created_at = created_at - interval '{days} days',
            expires_at = expires_at - interval '{days} days'"
        );
        format!(
            "SET session_replication_role = replica;
            UPDATE asked_access SET {back}; UPDATE access_requests SET {back}"
        )
    };
    look(&south, true).await;
    until("south is asked", async || {
        server.database.value(&waits).await == "1"
    })
    .await;
    server.database.run(later(29)).await;
    look(&north, true).await;
    let all = "SELECT count(*) FROM access_requests";
    until("north is asked", async || {
        server.database.value(all).await == "2"
    })
    .await;
    assert!(look(&south, false).await.contains("they see that you ask"));
    server.database.run(later(2)).await;
    assert_eq!(server.database.value(&waits).await, "0");
    let page = look(&south, false).await;
    assert!(!page.contains("they see that you ask"), "{page}");
}

/// A yes of one organization says nothing where another is named, and opening the app through the one leaves
/// what was asked of the other. Whoever joins an organization that they asked before can ask it.
#[tokio::test]
async fn what_one_organization_answers_leaves_what_was_asked_of_another() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    let north = "SELECT id FROM organizations WHERE name <> 'southwind'";
    let north = server.database.value(north).await;
    server.database.run("DELETE FROM access").await;
    let west = hallkeep_core::OrganizationId::new().to_string();
    let ask = async |browser: &mut Browser, organization: &str| {
        let asks = app.asking(&[("organization", organization)]);
        let to = browser.get(&asks).await.onward();
        let page = browser.get(&to).await;
        // Nothing offers it for west, which is not theirs yet.
        assert!(
            page.body.contains("Ask for access") || organization == west,
            "{}",
            page.body
        );
        let (_, asked) = to.split_once('?').unwrap();
        let form = format!("form={}&{asked}", page.form_token());
        browser.submit("/no-access/ask", form).await;
        to
    };
    let at_north = ask(&mut browser, &north).await;
    let at_south = ask(&mut browser, &south).await;
    let at_west = ask(&mut browser, &west).await;
    let passed = "SELECT count(*) FROM asked_access WHERE passed_on_at IS NOT NULL";
    until("all are passed on", async || {
        server.database.value(passed).await == "3"
    })
    .await;

    server
        .database
        .run(format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            SELECT gen_random_uuid(), organization_id, '{}', id FROM memberships
            WHERE organization_id = '{north}'",
            app.id
        ))
        .await;
    let page = browser.get(&at_south).await;
    assert!(!page.body.contains("open to you"), "{}", page.body);
    assert!(!page.body.contains("the answer is yes"), "{}", page.body);
    assert!(
        page.body.contains("You asked for <b>Wiki</b>"),
        "{}",
        page.body
    );

    assert!(
        browser
            .get(&at_north)
            .await
            .body
            .contains("Wiki is open to you")
    );
    app.code(&browser.get(&app.asking(&[("organization", &north)])).await);
    let page = browser.get(&at_south).await;
    assert!(
        page.body.contains("You asked for <b>Wiki</b>"),
        "{}",
        page.body
    );

    // West was none when it was asked, so nobody there has it.
    assert!(
        browser
            .get(&at_west)
            .await
            .body
            .contains("You asked for <b>Wiki</b>")
    );
    server
        .database
        .run(format!(
            "INSERT INTO organizations (id, name, title)
            VALUES ('{west}', 'westwind', 'Westwind');
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
            SELECT gen_random_uuid(), o.id, p.id, p.name, 'robin@example.com', true
            FROM organizations o, people p WHERE o.name = 'westwind';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
            WHERE o.name = 'westwind'"
        ))
        .await;
    ask(&mut browser, &west).await;
    let waits = format!("SELECT count(*) FROM access_requests WHERE organization_id = '{west}'");
    until("west is asked", async || {
        server.database.value(&waits).await == "1"
    })
    .await;

    // Left and back again: what they asked went when they left, so they can ask anew.
    let of_west = format!("organization_id = '{west}'");
    server
        .database
        .run(format!(
            "UPDATE memberships SET ended_at = now() WHERE {of_west}"
        ))
        .await;
    let page = browser.get(&at_west).await;
    assert!(page.body.contains("You asked for <b>Wiki</b>"));
    // As joining again does it, which notes when they came back.
    server
        .database
        .run(format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL, came_back_at = now() WHERE {of_west}"
        ))
        .await;
    assert!(browser.get(&at_west).await.body.contains("Ask for access"));
}

/// What they last came through is first where they are asked, for them alone. They are asked all the same.
#[tokio::test]
async fn what_someone_last_came_through_is_offered_first() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let mut colleague = colleague(&server).await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;

    async fn offered(browser: &mut Browser, app: &App) -> (String, Vec<String>) {
        let to = browser.get(&app.asking(&[])).await.onward();
        let page = browser.get(&to).await;
        assert_eq!(page.status, 200, "{}", page.body);
        assert!(page.body.contains("Where do you want to open Wiki?"));
        let links = page.body.split("through=").skip(1);
        (to, links.map(|link| link[..36].to_owned()).collect())
    }
    let (_, theirs) = offered(&mut colleague, &app).await;
    let (to, at_first) = offered(&mut browser, &app).await;
    assert_eq!(at_first.len(), 2);
    let [one, other] = [at_first[0].clone(), at_first[1].clone()];
    app.code(&browser.get(&format!("{to}&through={other}")).await);
    let (to, then) = offered(&mut browser, &app).await;
    assert_eq!(then, [other.clone(), one.clone()]);
    app.code(&browser.get(&format!("{to}&through={one}")).await);
    let (_, then) = offered(&mut browser, &app).await;
    assert_eq!(then, [one.clone(), other.clone()]);
    // Somebody else's choice is theirs: what Robin takes puts nothing first for Kim.
    let (to, _) = offered(&mut browser, &app).await;
    app.code(&browser.get(&format!("{to}&through={}", theirs[1])).await);
    assert_eq!(offered(&mut browser, &app).await.1[0], theirs[1]);
    assert_eq!(offered(&mut colleague, &app).await.1, theirs);

    // One that the app named counts as well.
    let named = [("organization", other.as_str())];
    app.code(&browser.get(&app.asking(&named)).await);
    let (_, then) = offered(&mut browser, &app).await;
    assert_eq!(then, [other.clone(), one.clone()]);
    // It is never taken without a word.
    let quiet = browser.get(&app.asking(&[("prompt", "none")])).await;
    assert_eq!(app.error(&quiet), "interaction_required");
    assert!([one, other].contains(&south));
}

/// Refusal R21: an app takes a group's name for what it is in the organization that owns it. Another
/// that the app is opened to could make one of the same name.
#[tokio::test]
async fn groups_of_an_organization_that_does_not_own_the_app_are_not_told() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    server
        .database
        .run(format!(
            "UPDATE oidc_connections SET groups_in_id_token = true;
            INSERT INTO groups (id, organization_id, name, title)
            SELECT gen_random_uuid(), id, 'admins', 'Admins' FROM organizations;
            INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT g.organization_id, g.id, m.id FROM groups g
            JOIN memberships m ON m.organization_id = g.organization_id;
            INSERT INTO roles (id, organization_id, app_id, key, title)
            SELECT gen_random_uuid(), organization_id, id, 'editor', 'Editor' FROM apps;
            UPDATE access SET role_id = (SELECT id FROM roles WHERE app_id = '{}')",
            app.id
        ))
        .await;
    let own = "SELECT organization_id FROM apps";
    let own = server.database.value(own).await;
    let claimed = r#"{"id_token": {"groups": {"essential": true}}, "userinfo": {"groups": null}}"#;
    for asks in [("scope", ALL_SCOPES), ("claims", claimed)] {
        for (through, groups) in [(&own, Some(json!(["admins"]))), (&south, None)] {
            let to = browser.get(&app.asking(&[asks])).await.onward();
            let page = browser.get(&format!("{to}&through={through}")).await;
            let tokens = app.tokens(&server, &app.code(&page)).await;
            let id = claims(&server, &app, &tokens["id_token"], "JWT").await;
            let told = userinfo(&server, &tokens["access_token"]).await.json();
            for claims in [id, told] {
                assert_eq!(claims.get("groups"), groups.as_ref(), "{claims}");
                // The app's own, which nobody but its owner makes.
                assert_eq!(claims["roles"], json!(["editor"]));
                assert_eq!(claims["organization"]["id"], **through);
            }
        }
    }
}

/// One of the two asks for a sign-in of the last hour. Who picked it has picked it, also after that.
#[tokio::test]
async fn a_choice_is_kept_while_someone_signs_in_for_it() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    server
        .database
        .run(format!(
            "UPDATE organizations SET rules = '{{\"longest_hours\": 1}}' WHERE id = '{south}';
            UPDATE session_proofs SET proven_at = proven_at - interval '2 hours'"
        ))
        .await;
    let to = browser.get(&app.asking(&[])).await.onward();
    let choice = format!("{to}&through={south}");
    let sign_in = browser.get(&choice).await.onward();
    assert!(sign_in.starts_with("/sign-in?request="), "{sign_in}");
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    assert_eq!(done, choice);
    app.code(&browser.get(&done).await);
    let through = "SELECT organization_id FROM app_sessions";
    assert_eq!(server.database.value(through).await, south);
}

/// Refusal R14: what a visitor says of the address changes nothing.
#[tokio::test]
async fn no_header_changes_where_an_app_is_sent() {
    let server = Server::start().await;
    server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let evil = "evil.example";
    let mut plain = server.browser();
    let document = "/.well-known/openid-configuration";
    let expected = plain.get(document).await.body;
    for name in ["host", "x-forwarded-host", "x-forwarded-proto", "forwarded"] {
        let mut visitor = server.browser().with(name, evil);
        assert_eq!(visitor.get(document).await.body, expected);
        let page = visitor.get(&app.asking(&[])).await;
        assert!(page.onward().starts_with("/sign-in?request="));
        let page = visitor.get(&app.asking(&[("prompt", "none")])).await;
        assert_eq!(app.error(&page), "login_required");
    }
}

#[tokio::test]
async fn a_page_of_an_app_may_read_what_is_for_apps_and_nothing_else() {
    let server = Server::start().await;
    let (_, _) = server.set_up().await;
    let app = connect(&server, "Wiki", false).await;
    let own = "https://wiki.example.com";
    let allowed = |page: &Page| page.header("access-control-allow-origin").to_owned();
    let for_apps = [
        "/.well-known/openid-configuration",
        "/oauth/keys",
        "/oauth/token",
        "/oauth/revoke",
        "/oauth/userinfo",
    ];
    for path in for_apps {
        for (origin, expected) in [
            (own, own),
            ("https://other.example.com", ""),
            ("https://wiki.example.com.evil.example", ""),
            ("https://wiki.example.co", ""),
            ("http://wiki.example.com", ""),
            ("https://wiki.example.com/callback", ""),
            ("null", ""),
        ] {
            let mut page = server.browser().with("origin", origin);
            let got = page.get(path).await;
            assert_eq!(allowed(&got), expected, "{path} {origin}");
            assert!(got.header("vary").contains("Origin"));
            assert_eq!(got.header("access-control-allow-credentials"), "");
            let before = page.ask_before(path).await;
            assert_eq!((before.status, allowed(&before).as_str()), (204, expected));
            let headers = before.header("access-control-allow-headers");
            assert_eq!(headers.contains("authorization"), !expected.is_empty());
        }
    }
    // A refusal can be read too, or the app could not say what is wrong.
    let mut page = server.browser().with("origin", own);
    let sent = app.exchanges("nonsense", &[]);
    let answer = send(&mut page, "/oauth/token", &sent).await;
    assert_eq!((answer.status, allowed(&answer).as_str()), (400, own));
    for path in [
        "/oauth/authorize",
        "/oauth/continue",
        "/oauth/sign-out",
        "/oauth/introspect",
        "/sign-in",
        "/apps",
        "/console",
        "/console/_sign-in",
    ] {
        assert_eq!(allowed(&page.get(path).await), "", "{path}");
        assert_eq!(allowed(&page.ask_before(path).await), "", "{path}");
    }
    // An app that is turned off has no pages to call from.
    server
        .database
        .run("UPDATE apps SET disabled_at = now()")
        .await;
    assert_eq!(allowed(&page.get("/oauth/keys").await), "");
}

#[tokio::test]
async fn only_an_access_token_of_ours_is_told_anything() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let code = app.code(&browser.get(&app.asking(&[])).await);
    let tokens = app.tokens(&server, &code).await;
    let access = tokens["access_token"].as_str().unwrap();
    let wrong = (401, "invalid_token".to_owned());
    for token in [
        "nonsense",
        tokens["id_token"].as_str().unwrap(),
        &support::altered(access),
        &code,
    ] {
        let page = userinfo(&server, &json!(token)).await;
        assert_eq!(refused(&page), wrong);
        let header = page.header("www-authenticate");
        assert!(header.contains("error=\"invalid_token\""), "{header}");
    }
    let none = server.browser().get("/oauth/userinfo").await;
    assert_eq!(refused(&none), wrong);
    assert_eq!(none.header("www-authenticate"), "Bearer realm=\"Hallkeep\"");
    let in_address = format!("/oauth/userinfo?access_token={access}");
    assert_eq!(server.browser().get(&in_address).await.status, 401);
    let twice = [("access_token", access)];
    let page = bearer(&server, &tokens["access_token"])
        .send_form("/oauth/userinfo", &twice)
        .await;
    assert_eq!(refused(&page), (400, "invalid_request".to_owned()));
    // The token of an app that is gone, also when another has its client id now.
    let crm = connect(&server, "Crm", true).await;
    for change in [
        format!("DELETE FROM oidc_connections WHERE app_id = '{}'", app.id),
        format!(
            "UPDATE oidc_connections SET client_id = '{}'",
            app.client_id
        ),
    ] {
        server.database.run(change).await;
        let page = userinfo(&server, &tokens["access_token"]).await;
        assert_eq!(refused(&page), wrong);
    }
    let taken = App {
        client_id: app.client_id,
        ..crm
    };
    let code = taken.code(&browser.get(&taken.asking(&[])).await);
    let tokens = taken.tokens(&server, &code).await;
    let page = userinfo(&server, &tokens["access_token"]).await;
    assert_eq!(page.status, 200, "{}", page.body);
    // The app would take the answer for the person that the token names. The database does not let
    // that id change, which is switched off here.
    let other = "SET LOCAL session_replication_role = replica;
        UPDATE subjects SET subject = gen_random_uuid()";
    server.database.run(other).await;
    let page = userinfo(&server, &tokens["access_token"]).await;
    assert_eq!(refused(&page), wrong);
}

#[tokio::test]
async fn nothing_secret_is_logged_or_stored() {
    let server = Server::start().await;
    let (mut browser, mut passkey) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let path = app.asking(&[("prompt", "login"), ("state", "state-of-the-app")]);
    let sign_in = browser.get(&path).await.onward();
    let done = browser.sign_in(&sign_in, &mut passkey).await.onward();
    let to = browser.get(&done).await.header("location").to_owned();
    let there = Url::parse(&to).unwrap();
    let mut pairs = there.query_pairs();
    let code = pairs.find(|(name, _)| name == "code").unwrap().1;
    let tokens = app.tokens(&server, &code).await;
    app.exchange(&server, &code, &[]).await;
    let mut wrong = server.browser().with(
        "authorization",
        &basic(app.secret.as_ref().unwrap(), &app.client_id),
    );
    send(&mut wrong, "/oauth/token", &app.exchanges(&code, &[])).await;
    let token = tokens["access_token"].as_str().unwrap();
    userinfo(&server, &tokens["id_token"]).await;

    let log = server.logged().await;
    let audit = "SELECT string_agg(concat_ws(' ', kind, details, reference), ' ') FROM audit_log";
    let audit = server.database.value(audit).await;
    assert!(log.contains("route=\"/oauth/token\""), "{log}");
    let request = sign_in.split_once('=').unwrap().1;
    for secret in [
        &code,
        app.secret.as_deref().unwrap(),
        token,
        VERIFIER,
        "state-of-the-app",
        request,
        &browser.cookies[SESSION],
        &browser.cookies[BROWSER],
    ] {
        assert!(!log.contains(secret), "{log}");
        assert!(!audit.contains(secret), "{audit}");
    }
    let hash = TokenHash::of_presented(TokenKind::Code, &code).unwrap();
    let hex: String = hash.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    let stored = "SELECT encode(hash, 'hex') FROM auth_codes";
    assert_eq!(server.database.value(stored).await, hex);
}

/// Whoever looks after an app finds in their own log that somebody tries its secret, and how often. What
/// was counted last is written down when the program stops.
#[tokio::test]
async fn an_attack_on_an_app_is_in_its_organizations_log_when_the_program_stops() {
    let mut server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let mut send = async |secret: &str| {
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", "made up"),
            ("redirect_uri", app.redirect.as_str()),
            ("client_id", app.client_id.as_str()),
            ("client_secret", secret),
        ];
        let answer = browser.send_form("/oauth/token", &fields).await;
        (
            answer.status,
            answer.json()["error"].as_str().unwrap().to_owned(),
        )
    };
    let mut held = 0;
    for _ in 0..130 {
        let made_up = RandomToken::new(TokenKind::AppSecret).unwrap();
        held += u32::from(send(made_up.expose()).await.0 == 429);
    }
    assert!((20..=30).contains(&held), "{held}");
    // The app itself is not held back by it.
    let right = app.secret.clone().unwrap();
    assert_eq!(send(&right).await, (400, "invalid_grant".to_owned()));

    let written = "SELECT count(*) FROM audit_log WHERE kind = 'tries_refused'";
    assert_eq!(server.database.value(written).await, "0");
    assert!(server.stop().trim().ends_with("Hallkeep has stopped."));
    let written =
        "SELECT string_agg(concat_ws(' ', o.name, l.details->>'what', l.details->>'count',
            l.details->'app'->>'title'), ', ')
        FROM audit_log l JOIN organizations o ON o.id = l.organization_id
        WHERE l.kind = 'tries_refused' AND l.details->>'what' = 'app_secret'";
    let written = server.database.value(written).await;
    assert_eq!(written, format!("northwind-dental app_secret {held} Wiki"));
}

/// Refusal R43, where no mail is sent. The app asks in a frame that nobody sees, after each address that is written.
#[tokio::test]
async fn without_mail_the_way_into_an_app_does_not_tell_whose_an_address_is() {
    let server = Server::start().await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let theirs = "INSERT INTO person_emails (id, person_id, address, verified_at)
            SELECT gen_random_uuid(), id, 'elsewhere@example.com', now() FROM people";
    server.database.run(theirs).await;
    let mut all = Vec::new();
    for address in ["nobody@example.com", "elsewhere@example.com"] {
        write(&mut browser, &server, address).await;
        let page = browser.get(&app.asking(&[("scope", "openid email")])).await;
        let to = page.header("location");
        all.push(to.split_once('?').unwrap().0.to_owned());
    }
    assert_eq!(all[0], all[1]);
}

/// The same once they went on without it: the app comes back each time, whatever address there is by then, and
/// the page before that says no more than they know themselves.
#[tokio::test]
async fn whoever_goes_on_without_an_address_is_asked_no_more_whatever_is_written() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    for port in [None, Some(mail.port)] {
        let server = Server::start_with(port).await;
        let (mut browser, _) = server.set_up().await;
        let app = connect(&server, "Wiki", true).await;
        let theirs = "INSERT INTO person_emails (id, person_id, address, verified_at)
                SELECT gen_random_uuid(), id, 'elsewhere@example.com', now() FROM people";
        server.database.run(theirs).await;
        write(&mut browser, &server, "nobody@example.com").await;
        let (to, page) = asked_first(&mut browser, &app).await;
        if port.is_none() {
            for said in ["Ask whoever runs it to vouch", ">Go on without it</button>"] {
                assert!(page.body.contains(said), "{said}: {}", page.body);
            }
            assert!(!page.body.contains(YES) && !page.body.contains(SEND));
        }
        go_on_without(&mut browser, &server, &app, &to, &page).await;
        for address in ["elsewhere@example.com", "third@example.com"] {
            write(&mut browser, &server, address).await;
            let page = browser.get(&app.asking(&[("scope", "openid email")])).await;
            assert_eq!(address_told(&server, &app, &page).await, Value::Null);
        }
    }
}

/// Refusal R43. A code that is asked for on the page of how they sign in says it to each organization that the
/// page named, and not to one that wrote the address while the page was open.
#[tokio::test]
async fn a_code_says_that_an_address_is_theirs_only_where_the_page_named_it() {
    let mail = TestServer::start(Security::None, Answers::default()).await;
    let server = Server::start_with(Some(mail.port)).await;
    let (mut browser, _) = server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let south = second_organization(&server, &app).await;
    write(&mut browser, &server, "kim@example.com").await;
    let page = browser.get("/ways-in").await;
    let (_, form) = page.body.split_once(">kim@example.com<").unwrap();
    let (_, form) = form.split_once("/ways-in/addresses/").unwrap();
    let (id, form) = form.split_once('"').unwrap();
    let named = support::field(form.split_once("</form>").unwrap().0, "named");
    let there = "UPDATE memberships SET address = 'kim@example.com' WHERE organization_id =";
    server.database.run(format!("{there} '{south}'")).await;
    let path = format!("/ways-in/addresses/{id}");
    let sent = [("named", named.as_str())];
    let code = browser.send_in(&path, &page.form_token(), &sent).await;
    let digits = digits_sent(&mail, "kim@example.com").await;
    let code = code.onward();
    // However many there are, the address of the next page is as long: some proxies refuse a long one.
    assert_eq!(code.len(), "/ways-in/codes/".len() + 36, "{code}");
    // Wrong digits lose nothing of it, and nothing that is sent with the digits adds to it.
    let elsewhere = format!("{code}?through={south}&named={south}");
    let page = browser.fill_in(&elsewhere, &[("code", "")]).await;
    assert!(
        page.body.contains("These digits do not work"),
        "{}",
        page.body
    );
    let sent = [("code", digits.as_str()), ("named", south.as_str())];
    let done = browser.send_in(&elsewhere, &page.form_token(), &sent).await;
    assert!(
        done.onward().contains("said=address-shown"),
        "{}",
        done.body
    );
    let said = "SELECT string_agg(o.name, ' ') FROM memberships m
        JOIN organizations o ON o.id = m.organization_id WHERE m.address_said";
    assert_eq!(server.database.value(said).await, "northwind-dental");

    // A link can lead through one that does not show it. That is not named on the page, and is told nothing
    // when it writes the address after.
    let away = "UPDATE memberships SET address = 'robin@example.com' WHERE organization_id =";
    server.database.run(format!("{away} '{south}'")).await;
    write(&mut browser, &server, "ann@example.com").await;
    let through = format!("?through={south}");
    let page = browser.get(&format!("/ways-in{through}")).await;
    let (_, form) = page.body.split_once(">ann@example.com<").unwrap();
    let (_, form) = form.split_once("/ways-in/addresses/").unwrap();
    let (id, form) = form.split_once('"').unwrap();
    let named = support::field(form.split_once("</form>").unwrap().0, "named");
    assert_eq!(named.split(',').count(), 1, "{named}");
    let path = format!("/ways-in/addresses/{id}{through}");
    let sent = [("named", named.as_str())];
    let code = browser.send_in(&path, &page.form_token(), &sent).await;
    let digits = digits_sent(&mail, "ann@example.com").await;
    let there = "UPDATE memberships SET address = 'ann@example.com' WHERE organization_id =";
    server.database.run(format!("{there} '{south}'")).await;
    let done = browser.fill_in(&code.onward(), &[("code", &digits)]).await;
    assert!(
        done.onward().contains("said=address-shown"),
        "{}",
        done.body
    );
    assert_eq!(server.database.value(said).await, "northwind-dental");

    // On the way through one of them they say it to that one, though the page names both.
    let both = "UPDATE memberships SET address = 'lee@example.com'";
    server.database.run(both).await;
    let page = browser.get(&format!("/ways-in{through}")).await;
    let (_, form) = page.body.split_once(">lee@example.com<").unwrap();
    let (_, form) = form.split_once("/ways-in/addresses/").unwrap();
    let (id, form) = form.split_once('"').unwrap();
    let named = support::field(form.split_once("</form>").unwrap().0, "named");
    assert_eq!(named.split(',').count(), 2, "{named}");
    let path = format!("/ways-in/addresses/{id}{through}");
    let sent = [("named", named.as_str())];
    let code = browser.send_in(&path, &page.form_token(), &sent).await;
    let digits = digits_sent(&mail, "lee@example.com").await;
    let done = browser.fill_in(&code.onward(), &[("code", &digits)]).await;
    assert!(
        done.onward().contains("said=address-shown"),
        "{}",
        done.body
    );
    assert_eq!(server.database.value(said).await, "southwind");
}

/// Nobody was asked by what was asked of an organization that is not theirs, so it holds back nothing else.
#[tokio::test]
async fn what_nobody_was_asked_holds_nothing_back() {
    let server = Server::start().await;
    server.set_up().await;
    let app = connect(&server, "Wiki", true).await;
    let mut browser = colleague(&server).await;
    let ask = async |browser: &mut Browser, named: &[(&str, &str)]| {
        let to = browser.get(&app.asking(named)).await.onward();
        let page = browser.get(&to).await;
        let (_, asked) = to.split_once('?').unwrap();
        let form = format!("form={}&{asked}", page.form_token());
        browser.submit("/no-access/ask", form).await;
        page.body
    };
    let elsewhere = hallkeep_core::OrganizationId::new().to_string();
    ask(&mut browser, &[("organization", &elsewhere)]).await;
    let passed = "SELECT count(*) FROM asked_access WHERE passed_on_at IS NOT NULL";
    until("it is passed on", async || {
        server.database.value(passed).await == "1"
    })
    .await;
    let page = ask(&mut browser, &[]).await;
    assert!(!page.contains("they see that you ask"), "{page}");
    let waits = "SELECT count(*) FROM access_requests";
    until("their own organization is asked", async || {
        server.database.value(waits).await == "1"
    })
    .await;
}
