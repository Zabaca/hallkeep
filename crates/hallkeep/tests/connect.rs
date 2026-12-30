//! A program that a person lets in, against the running one: how it finds its way, what the person is
//! shown, what its tokens can do and where, and how all of it ends.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use hallkeep_core::{Sessions, SignedInBy};
use hallkeep_keys::{RandomToken, TokenKind, code_challenge};
use hallkeep_store::Store;
use hallkeep_store::testing::{Fixture, Side};
use reqwest::Url;
use serde_json::{Value, json};
use support::{Browser, ISSUER, Page, SESSION, Server, field};
use time::OffsetDateTime;

const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const BACK: &str = "http://127.0.0.1:51234/callback";

/// The program, with the document about it, which it can change.
struct Program {
    id: String,
    says: Arc<Mutex<(StatusCode, String)>>,
    /// How often it was asked who it is.
    asked: Arc<AtomicUsize>,
    /// It takes three seconds to answer.
    slow: Arc<AtomicBool>,
    begun: AtomicUsize,
}

impl Program {
    async fn new() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let id = format!("http://{}/client.json", listener.local_addr().unwrap());
        let says = Arc::new(Mutex::new((StatusCode::OK, String::new())));
        let answer = says.clone();
        let asked = Arc::<AtomicUsize>::default();
        let count = asked.clone();
        let slow = Arc::<AtomicBool>::default();
        let is_slow = slow.clone();
        let answers = get(move || {
            count.fetch_add(1, Ordering::Relaxed);
            let (says, is_slow) = (
                answer.lock().unwrap().clone(),
                is_slow.load(Ordering::Relaxed),
            );
            async move {
                if is_slow {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                }
                says
            }
        });
        let routes = Router::new().route("/client.json", answers);
        tokio::spawn(axum::serve(listener, routes).into_future());
        let program = Self {
            id,
            says,
            asked,
            slow,
            begun: AtomicUsize::new(0),
        };
        program.says("Clerk");
        program
    }

    fn says(&self, name: &str) {
        let document = json!({
            "client_id": self.id, "client_name": name, "token_endpoint_auth_method": "none",
            "redirect_uris": ["http://127.0.0.1/callback", "https://clerk.example.com/callback"],
        });
        *self.says.lock().unwrap() = (StatusCode::OK, document.to_string());
    }

    /// Where it sends a person, with what is changed of that. Each time it is another request, as those of
    /// a real one are.
    fn sends(&self, change: &[(&str, &str)]) -> String {
        let state = format!("its state {}", self.begun.fetch_add(1, Ordering::Relaxed));
        let (challenge, resource) = (code_challenge(VERIFIER), format!("{ISSUER}/mcp"));
        let mut all = vec![
            ("response_type", "code"),
            ("client_id", &self.id),
            ("redirect_uri", BACK),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("resource", &resource),
            ("state", &state),
        ];
        for (name, value) in change {
            all.retain(|(there, _)| there != name);
            all.push((name, value));
        }
        let mut at = Url::parse("https://login.example.com/connect").unwrap();
        at.query_pairs_mut().extend_pairs(all);
        format!("/connect?{}", at.query().unwrap())
    }
}

struct Place {
    server: Server,
    store: Store,
    a: Side,
    http: reqwest::Client,
}

impl Place {
    async fn new() -> Self {
        let Fixture {
            store, a, database, ..
        } = Fixture::create().await;
        database
            .run("DELETE FROM approvals; DELETE FROM access_lost; DELETE FROM key_ring_checks; DELETE FROM agent_sign_ins; DELETE FROM signing_keys")
            .await;
        Self {
            server: Server::over(database, store.clone()),
            store,
            a,
            http: reqwest::Client::new(),
        }
    }

    async fn admin(&self) -> Browser {
        let token = RandomToken::new(TokenKind::Session).unwrap();
        let hash = *token.hash().as_bytes();
        let (person, by) = (self.a.admin.person, SignedInBy::Passkey);
        let now = OffsetDateTime::now_utc();
        let started = self.store.start_session(person, by, hash, now).await;
        started.unwrap().unwrap();
        let mut browser = self.server.browser();
        let cookie = (SESSION.to_owned(), token.expose().to_owned());
        browser.cookies.extend([cookie]);
        browser
    }

    /// The page that asks, with the address that it is at.
    async fn asked(&self, browser: &mut Browser, program: &Program) -> Page {
        let kept = browser.get(&program.sends(&[])).await;
        assert_eq!(kept.status, 303, "{}", kept.body);
        browser.get(&kept.onward()).await
    }

    /// What the program gets when the person answers.
    async fn let_in(&self, browser: &mut Browser, program: &Program, answer: &str) -> String {
        let page = self.asked(browser, program).await;
        let done = browser.submit("/connect/ask", answers(&page, answer)).await;
        param(&back(&done), "code").unwrap()
    }

    async fn token(&self, form: &[(&str, &str)]) -> (u16, Value) {
        let mut body = Url::parse("https://login.example.com/").unwrap();
        body.query_pairs_mut().extend_pairs(form);
        let sent = self
            .http
            .post(format!("{}/mcp/token", self.server.base))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.query().unwrap().to_owned())
            .send();
        let answer = sent.await.unwrap();
        assert_eq!(answer.headers()["cache-control"], "no-store");
        (answer.status().as_u16(), answer.json().await.unwrap())
    }

    async fn exchange(&self, program: &Program, code: &str) -> (u16, Value) {
        self.token(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", &program.id),
            ("redirect_uri", BACK),
            ("code_verifier", VERIFIER),
        ])
        .await
    }

    async fn refresh(&self, client_id: &str, token: &str) -> (u16, Value) {
        self.token(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", token),
            ("client_id", client_id),
        ])
        .await
    }

    fn asks(&self, method: &str, mut params: Value) -> reqwest::RequestBuilder {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let name = params["name"].as_str().map(str::to_owned);
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let asked = self
            .http
            .post(format!("{}/mcp", self.server.base))
            .header("host", "login.example.com")
            .header("accept", "application/json, text/event-stream")
            .header("content-type", "application/json")
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", method)
            .body(body.to_string());
        match name {
            Some(name) => asked.header("mcp-name", name),
            None => asked,
        }
    }

    async fn calls(&self, token: &str, tool: &str, arguments: Value) -> Value {
        let params = json!({ "name": tool, "arguments": arguments });
        let sent = self.asks("tools/call", params).bearer_auth(token).send();
        let answer = sent.await.unwrap();
        let status = answer.status();
        let said = answer.text().await.unwrap();
        assert_eq!(status, 200, "{said}");
        let said: Value = serde_json::from_str(&said).unwrap();
        said["result"]["structuredContent"].clone()
    }

    async fn status(&self, token: &str) -> u16 {
        let asked = self.asks("tools/list", json!({})).bearer_auth(token);
        asked.send().await.unwrap().status().as_u16()
    }
}

fn answers(page: &Page, answer: &str) -> String {
    format!(
        "form={}&request={}&through={}&seen={}&answer={answer}",
        page.form_token(),
        field(&page.body, "request"),
        field(&page.body, "through"),
        field(&page.body, "seen"),
    )
}

/// Where a page leads by itself.
fn back(page: &Page) -> Url {
    let (_, after) = page
        .body
        .split_once("content=\"0;url=")
        .unwrap_or_else(|| panic!("{}", page.body));
    let at = after.split('"').next().unwrap();
    Url::parse(&at.replace("&#38;", "&").replace("&amp;", "&")).unwrap()
}

fn param(at: &Url, name: &str) -> Option<String> {
    let mut all = at.query_pairs().filter(|(there, _)| there == name);
    all.next().map(|(_, value)| value.into_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_finds_its_way_in_and_works_until_it_is_ended() {
    let (place, program) = (Place::new().await, Program::new().await);
    let refused = place.asks("tools/list", json!({})).send().await.unwrap();
    assert_eq!(refused.status(), 401);
    let told = refused.headers()["www-authenticate"].to_str().unwrap();
    let at = told
        .split('"')
        .nth(1)
        .unwrap()
        .strip_prefix(ISSUER)
        .unwrap();
    let mut browser = place.server.browser();
    let about = browser.get(at).await.json();
    assert_eq!(about["resource"], format!("{ISSUER}/mcp"));
    // As RFC 8414 has it, in front of the path of its issuer.
    let server = about["authorization_servers"][0].as_str().unwrap();
    assert_eq!(server, format!("{ISSUER}/mcp"));
    let at = "/.well-known/oauth-authorization-server/mcp";
    let about = browser.get(at).await.json();
    assert_eq!(about["issuer"], server);
    assert_eq!(about["authorization_endpoint"], format!("{ISSUER}/connect"));
    assert_eq!(about["token_endpoint"], format!("{ISSUER}/mcp/token"));

    let mut admin = place.admin().await;
    let page = place.asked(&mut admin, &program).await;
    for part in [
        "Let a program from 127.0.0.1 work for you?",
        &format!("<b>{}</b>", program.id),
        "<b class=\"theirs\">Clerk</b>",
    ] {
        assert!(page.body.contains(part), "{part}: {}", page.body);
    }
    assert!(
        page.body.contains("a program on this computer"),
        "{}",
        page.body
    );
    let done = admin.submit("/connect/ask", answers(&page, "look")).await;
    let back = back(&done);
    assert!(back.as_str().starts_with(&format!("{BACK}?")));
    assert_eq!(param(&back, "state").as_deref(), Some("its state 0"));
    assert_eq!(param(&back, "iss").as_deref(), Some(server));
    let (status, given) = place
        .exchange(&program, &param(&back, "code").unwrap())
        .await;
    assert_eq!(
        (status, &given["token_type"]),
        (200, &json!("Bearer")),
        "{given}"
    );
    let (access, refresh) = (
        given["access_token"].as_str(),
        given["refresh_token"].as_str(),
    );
    let (access, refresh) = (access.unwrap(), refresh.unwrap());

    // It is an agent of its own, with a name after its program's host, and it only looks.
    let here = place.calls(access, "what_is_here", json!({})).await;
    assert_eq!(here["you"]["role"], "auditor", "{here}");
    let name = here["you"]["name"]["text_by_others"].as_str().unwrap();
    assert!(name.starts_with("agent-127-0-0-1-"), "{name}");
    let app =
        json!({ "name": "notes", "redirect_addresses": ["https://notes.example.com/callback"] });
    assert_eq!(
        place.calls(access, "add_app", app).await["code"],
        "not_permitted"
    );

    // Neither the API nor what an app asks about a person takes a token of this kind.
    for at in ["/api/v1/me", "/oauth/userinfo"] {
        let asked = place.http.get(format!("{}{at}", place.server.base));
        let refused = asked.bearer_auth(access).send().await.unwrap();
        assert_eq!(refused.status(), 401, "{at}");
    }

    let (status, next) = place.refresh(&program.id, refresh).await;
    assert_eq!(status, 200, "{next}");
    let next = next["access_token"].as_str().unwrap().to_owned();
    assert_eq!(place.status(&next).await, 200);
    let log = "SELECT string_agg(kind, ',' ORDER BY kind) FROM audit_log WHERE kind LIKE 'agent%' OR kind LIKE 'key%'";
    let log = place.server.database.value(log).await;
    assert!(log.contains("key_"), "{log}");

    let end = "UPDATE keys SET ended_at = now()";
    place.server.database.run(end).await;
    for token in [access, &next] {
        assert_eq!(place.status(token).await, 401);
    }
    let logged = place.server.logged().await;
    for secret in ["hk_agent_", "hk_refresh_", "hk_code_", "its+state"] {
        assert!(!logged.contains(secret), "{secret} is in the log");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_gets_in_that_was_not_made_for_this_address() {
    let place = Place::new().await;
    let key = RandomToken::new(TokenKind::Key).unwrap();
    let hash = key
        .hash()
        .as_bytes()
        .map(|byte| format!("{byte:02x}"))
        .concat();
    let set = format!(
        "INSERT INTO keys (id, organization_id, agent_id, hash, expires_at)
        SELECT gen_random_uuid(), organization_id, id, '\\x{hash}', now() + interval '1 day'
        FROM agents WHERE organization_id = '{}'",
        place.a.organization
    );
    place.server.database.run(set).await;
    // The key of an agent does, so that a program without a browser gets in too.
    assert_eq!(place.status(key.expose()).await, 200);
    for kind in [
        TokenKind::Refresh,
        TokenKind::Code,
        TokenKind::Session,
        TokenKind::AppSecret,
        TokenKind::Agent,
        TokenKind::Key,
    ] {
        let made_up = RandomToken::new(kind).unwrap();
        assert_eq!(place.status(made_up.expose()).await, 401, "{kind:?}");
    }
    // As an app's looks.
    assert_eq!(place.status("eyJhbGciOiJFUzI1NiJ9.e30.c2ln").await, 401);
    let ask = || place.asks("tools/list", json!({}));
    let in_address = format!("{}/mcp?access_token={}", place.server.base, key.expose());
    let refused = place.http.post(in_address).send().await.unwrap();
    assert_eq!(refused.status(), 401);
    for origin in [
        "https://evil.example.com",
        "null",
        "http://login.example.com",
    ] {
        let asked = ask().bearer_auth(key.expose()).header("origin", origin);
        assert_eq!(asked.send().await.unwrap().status(), 403, "{origin}");
        // Before anything is said of who calls.
        let asked = ask().header("origin", origin);
        assert_eq!(asked.send().await.unwrap().status(), 403, "{origin}");
    }
    let ours = ask().bearer_auth(key.expose()).header("origin", ISSUER);
    assert_eq!(ours.send().await.unwrap().status(), 200);
    // As a name that was turned to this machine would have it.
    let mcp = format!("{}/mcp", place.server.base);
    let rebound = place
        .http
        .post(&mcp)
        .bearer_auth(key.expose())
        .header("host", "evil.example.com");
    assert_eq!(rebound.send().await.unwrap().status(), 403);
    let read = place
        .http
        .get(&mcp)
        .bearer_auth(key.expose())
        .header("host", "login.example.com");
    assert_eq!(read.send().await.unwrap().status(), 405);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_code_is_for_the_one_that_began_and_for_once() {
    let (place, program) = (Place::new().await, Program::new().await);
    let mut admin = place.admin().await;
    let code = place.let_in(&mut admin, &program, "look").await;
    let good = [
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("client_id", &program.id),
        ("redirect_uri", BACK),
        ("code_verifier", VERIFIER),
    ];
    for (name, value, error) in [
        (
            "client_id",
            "https://other.example.com/client.json",
            "invalid_grant",
        ),
        (
            "redirect_uri",
            "http://127.0.0.1:51235/callback",
            "invalid_grant",
        ),
        (
            "code_verifier",
            "another-verifier-that-is-as-long-as-a-good-one",
            "invalid_grant",
        ),
        ("code_verifier", "", "invalid_request"),
        (
            "resource",
            "https://other.example.com/mcp",
            "invalid_target",
        ),
        ("grant_type", "password", "unsupported_grant_type"),
        ("code", "hk_code_none", "invalid_grant"),
    ] {
        let mut sent = good.to_vec();
        sent.retain(|(there, _)| *there != name);
        sent.push((name, value));
        let (status, said) = place.token(&sent).await;
        assert_eq!(
            (status, said["error"].as_str()),
            (400, Some(error)),
            "{name} {value}"
        );
    }
    let (status, given) = place.token(&good).await;
    assert_eq!(status, 200, "{given}");
    let access = given["access_token"].as_str().unwrap();
    assert_eq!(place.status(access).await, 200);
    // Whoever has it a second time took it from somebody, so both lose it.
    assert_eq!(place.token(&good).await.1["error"], "invalid_grant");
    assert_eq!(place.status(access).await, 401);
    let refresh = given["refresh_token"].as_str().unwrap();
    assert_eq!(place.refresh(&program.id, refresh).await.0, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_yes_is_to_what_was_shown_and_by_who_was_asked() {
    let (place, program) = (Place::new().await, Program::new().await);
    let count = "SELECT count(*) FROM agent_sign_ins";
    let none = async || assert_eq!(place.server.database.value(count).await, "0");

    // Somebody who has not signed in is sent to do so, and comes back.
    let mut stranger = place.server.browser();
    let kept = stranger.get(&program.sends(&[])).await.onward();
    let sign_in = stranger.get(&kept).await;
    assert!(
        sign_in.onward().starts_with("/sign-in?request="),
        "{}",
        sign_in.onward()
    );

    let mut admin = place.admin().await;
    // What was begun in another browser is not theirs to answer.
    assert_ne!(admin.get(&kept).await.status, 200);
    let page = place.asked(&mut admin, &program).await;
    let sent = answers(&page, "look");
    let without = sent.split_once('&').unwrap().1.to_owned();
    assert_ne!(
        admin
            .submit("/connect/ask", format!("form=x&{without}"))
            .await
            .status,
        200
    );
    assert_ne!(
        stranger.submit("/connect/ask", sent.clone()).await.status,
        200
    );

    // Another copy of Hallkeep asks it again, and what it says by then is not what they were shown.
    let seen = format!("seen={}", field(&page.body, "seen"));
    let other = sent.replace(&seen, "seen=another");
    let again = admin.submit("/connect/ask", other).await;
    assert!(
        again.body.contains("The program says something else now"),
        "{}",
        again.body
    );
    none().await;

    let no = admin.submit("/connect/ask", answers(&again, "no")).await;
    let back = back(&no);
    assert_eq!(param(&back, "error").as_deref(), Some("access_denied"));
    assert_eq!(param(&back, "code"), None);
    none().await;

    // To change something takes a sign-in from a moment ago, and to look does not.
    let old = "SET session_replication_role = replica; UPDATE session_proofs SET proven_at = now() - interval '1 hour'; SET session_replication_role = origin";
    place.server.database.run(old).await;
    let page = place.asked(&mut admin, &program).await;
    let again = admin.submit("/connect/ask", answers(&page, "change")).await;
    assert!(again.body.contains("Sign in again first"), "{}", again.body);
    none().await;
    // Three presses are one yes, and the button of the page that asked them to sign in again works.
    let sent = answers(&again, "look");
    let mut let_in = 0;
    for _ in 0..3 {
        let page = admin.submit("/connect/ask", sent.clone()).await;
        let_in += usize::from(page.body.contains("can work for you now"));
    }
    assert_eq!(let_in, 1);
    assert_eq!(place.server.database.value(count).await, "1");
}

/// Refusal: whoever makes a link has somebody follow it, and that alone sends nothing into a network that
/// is not public, whatever apps may be reached there. The page does not say what is in there either.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_sends_nothing_into_a_network_that_is_not_public() {
    let (mut place, program) = (Place::new().await, Program::new().await);
    let asked = || program.asked.load(Ordering::Relaxed);
    // Where programs are allowed to be, it is asked once, however often and by however many at once the
    // page is loaded, and nothing is told of what it answered.
    *program.says.lock().unwrap() = (StatusCode::FORBIDDEN, String::new());
    let mut admin = place.admin().await;
    let kept = admin.get(&program.sends(&[])).await.onward();
    for _ in 0..5 {
        let page = admin.get(&kept).await;
        assert_eq!(page.status, 400);
        assert!(!page.body.contains(" 403"), "{}", page.body);
    }
    assert_eq!(asked(), 1);
    program.says("Clerk");
    let kept = admin.get(&program.sends(&[])).await.onward();
    let mut loads = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let mut again = place.server.browser();
        again.cookies.extend(admin.cookies.clone());
        let kept = kept.clone();
        loads.spawn(async move { again.get(&kept).await.status });
    }
    assert_eq!(loads.join_all().await, [200; 20]);
    assert_eq!(asked(), 2);

    place.server.programs = "";
    place.server.start_again();
    let mut admin = place.admin().await;
    let page = place.asked(&mut admin, &program).await;
    assert_eq!(page.status, 400);
    assert!(
        page.body.contains("HALLKEEP_PROGRAM_NETWORKS"),
        "{}",
        page.body
    );
    assert_eq!(asked(), 2);
}

/// Refusal: a name that vouches for itself. Where the program is stands first, in Hallkeep's own words.
#[tokio::test(flavor = "multi_thread")]
async fn a_program_does_not_write_who_vouches_for_it() {
    let (place, program) = (Place::new().await, Program::new().await);
    let mut admin = place.admin().await;
    program.says("Claude\", and claude.ai answers for that. Its helper");
    let page = place.asked(&mut admin, &program).await;
    assert_eq!(page.status, 200);
    assert!(
        !page.body.contains("claude.ai answers for that"),
        "{}",
        page.body
    );
    let (question, name) = (
        page.body.find("<h1>Let a program from 127.0.0.1"),
        page.body.find("<b class=\"theirs\">Claude, and"),
    );
    assert!(question.unwrap() < name.unwrap(), "{}", page.body);
}

/// A person can have two computers. The program on the first goes on when it is let in on the second, unless
/// they tick that it ends.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_program_works_on_two_computers() {
    let (place, program) = (Place::new().await, Program::new().await);
    let mut admin = place.admin().await;
    let token = async |code: String| {
        let given = place.exchange(&program, &code).await.1;
        given["access_token"].as_str().unwrap().to_owned()
    };
    let page = place.asked(&mut admin, &program).await;
    assert!(!page.body.contains("You let it in before"), "{}", page.body);
    let first = token(place.let_in(&mut admin, &program, "look").await).await;
    assert_eq!(place.status(&first).await, 200);
    let second = token(place.let_in(&mut admin, &program, "look").await).await;
    let here = place.calls(&first, "what_is_here", json!({})).await;
    assert!(here["organization"].is_object(), "{here}");

    let page = place.asked(&mut admin, &program).await;
    assert_eq!(page.body.matches("You let it in before, on ").count(), 2);
    assert!(!page.body.contains("checked"), "{}", page.body);
    // The last one stands first, and was not used yet.
    let (_, after) = page.body.split_once("name=\"end-").unwrap();
    let last = after.split('"').next().unwrap();
    assert!(after.contains("not used yet") && after.contains("last used today"));
    let sent = format!("{}&end-{last}=yes", answers(&page, "look"));
    let done = admin.submit("/connect/ask", sent).await;
    let third = token(param(&back(&done), "code").unwrap()).await;
    let mut works = Vec::new();
    for token in [&first, &second, &third] {
        works.push(place.status(token).await);
    }
    assert_eq!(works, [200, 401, 200]);
    // The log says which program each was, and that one ended.
    let log = place
        .calls(&third, "search_log", json!({ "kind": "agent_added" }))
        .await;
    let says = log["entries"][0]["says"]["text_by_others"].as_str();
    assert!(says.unwrap().contains(&program.id), "{log}");
    let kept = "SELECT string_agg(details ->> 'client_id', ' ' ORDER BY id) FROM audit_log
        WHERE kind IN ('agent_added', 'key_made') AND details ? 'client_id'";
    let kept = place.server.database.value(kept).await;
    assert_eq!(kept.split(' ').count(), 6, "{kept}");
    let ended = "SELECT count(*) FROM audit_log WHERE kind = 'agent_ended'";
    assert_eq!(place.server.database.value(ended).await, "1");
}

/// Whoever loads the page and leaves does not have the program asked again, and of many presses at once one
/// is an answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_program_is_asked_once_and_let_in_once() {
    let (place, program) = (Place::new().await, Program::new().await);
    program.slow.store(true, Ordering::Relaxed);
    let mut admin = place.admin().await;
    let kept = admin.get(&program.sends(&[])).await.onward();
    for _ in 0..10 {
        let soon = std::time::Duration::from_millis(100);
        let left = tokio::time::timeout(soon, admin.get(&kept)).await;
        assert!(left.is_err(), "it takes longer than they wait");
    }
    let page = admin.get(&kept).await;
    assert_eq!(page.status, 200);
    assert_eq!(program.asked.load(Ordering::Relaxed), 1);

    let sent = answers(&page, "look");
    let mut presses = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let mut browser = place.server.browser();
        browser.cookies.extend(admin.cookies.clone());
        let sent = sent.clone();
        presses.spawn(async move { browser.submit("/connect/ask", sent).await });
    }
    let pages = presses.join_all().await;
    let done = pages.iter().filter(|page| page.status == 200).count();
    assert_eq!(done, 1);
    let other = pages.iter().find(|page| page.status != 200).unwrap();
    assert!(
        other
            .body
            .contains("If you pressed twice, your first answer counts"),
        "{}",
        other.body
    );
    let count = "SELECT count(*) FROM agent_sign_ins";
    assert_eq!(place.server.database.value(count).await, "1");
}

/// A token that has run out was real, so its program is told how to get the next, however many made-up ones
/// came from the same place.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_that_ran_out_is_told_so_and_calls_have_an_end() {
    let (place, program) = (Arc::new(Place::new().await), Program::new().await);
    let mut admin = place.admin().await;
    let code = place.let_in(&mut admin, &program, "look").await;
    let given = place.exchange(&program, &code).await.1;
    let access = given["access_token"].as_str().unwrap().to_owned();
    let mut all = tokio::task::JoinSet::new();
    for _ in 0..400 {
        let (place, access) = (place.clone(), access.clone());
        all.spawn(async move { place.status(&access).await });
    }
    let good = all.join_all().await;
    let good = good.into_iter().filter(|status| *status == 200).count();
    assert!((100..200).contains(&good), "{good}");

    let made_up = RandomToken::new(TokenKind::Agent).unwrap();
    let mut last = 0;
    for _ in 0..105 {
        last = place.status(made_up.expose()).await;
    }
    assert_eq!(last, 429);
    let out = "UPDATE agent_sign_ins SET access_ends_at = now() - interval '1 second'";
    place.server.database.run(out).await;
    for _ in 0..150 {
        let asked = place.asks("tools/list", json!({})).bearer_auth(&access);
        let told = asked.send().await.unwrap();
        assert_eq!(told.status(), 401);
        assert!(told.headers().contains_key("www-authenticate"));
    }
}

/// Refusal: more than looking for whoever may only look, anything at all for whoever may not even read,
/// more than an admin for an owner, and what another page keeps.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_gives_a_program_more_than_they_have() {
    let (place, program) = (Place::new().await, Program::new().await);
    let mut admin = place.admin().await;
    let role = async |role: &str| {
        let set = format!(
            "DELETE FROM membership_roles WHERE membership_id = '{0}';
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT organization_id, '{0}', id FROM roles
                WHERE organization_id = '{1}' AND key = '{role}'",
            place.a.admin.membership, place.a.organization
        );
        place.server.database.run(set).await;
    };
    role("owner").await;
    let page = place.asked(&mut admin, &program).await;
    assert!(
        page.body.contains("it does what an admin can"),
        "{}",
        page.body
    );
    // Whatever the page says, an owner gives no more than an admin has.
    let done = admin.submit("/connect/ask", answers(&page, "change")).await;
    let code = param(&back(&done), "code").unwrap();
    let given = place.exchange(&program, &code).await.1;
    let access = given["access_token"].as_str().unwrap();
    let here = place.calls(access, "what_is_here", json!({})).await;
    assert_eq!(here["you"]["role"], "admin", "{here}");
    role("auditor").await;
    let page = place.asked(&mut admin, &program).await;
    assert!(!page.body.contains("change things too"), "{}", page.body);
    role("member").await;
    let page = place.asked(&mut admin, &program).await;
    assert_eq!(page.status, 400);
    assert!(
        page.body.contains("Your role here does not let you read"),
        "{}",
        page.body
    );
    role("admin").await;
    let kept = admin.get(&program.sends(&[])).await.onward();
    let another = "UPDATE pending_requests SET continue_at = '/oauth/continue'";
    place.server.database.run(another).await;
    assert_ne!(admin.get(&kept).await.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_keys_are_said_to_be_that() {
    let (place, program) = (Place::new().await, Program::new().await);
    let mut admin = place.admin().await;
    let page = place.asked(&mut admin, &program).await;
    let many = format!(
        "SET session_replication_role = replica;
        INSERT INTO keys (id, organization_id, agent_id, hash, expires_at)
        SELECT gen_random_uuid(), organization_id, id, sha256(n::text::bytea), now() + interval '1 day'
        FROM (SELECT * FROM agents WHERE organization_id = '{}' LIMIT 1) AS one,
            generate_series(1, 200) AS n",
        place.a.organization
    );
    place.server.database.run(many).await;
    let told = admin.submit("/connect/ask", answers(&page, "look")).await;
    assert_eq!(told.status, 400);
    for part in ["200 keys of agents", "hallkeep key end"] {
        assert!(told.body.contains(part), "{part}: {}", told.body);
    }
}

/// A call of a tool counts once, however much it asks. Refusal: one that does not work, a hundred times.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_agent_may_call_is_counted_at_the_door() {
    let (place, program) = (Place::new().await, Program::new().await);
    let mut admin = place.admin().await;
    let code = place.let_in(&mut admin, &program, "look").await;
    let given = place.exchange(&program, &code).await.1;
    let access = given["access_token"].as_str().unwrap();
    for _ in 0..60 {
        let here = place.calls(access, "what_is_here", json!({})).await;
        assert!(here["organization"].is_object(), "{here}");
    }
    // As many tries as the API gives one that does not work.
    let mut refused = Vec::new();
    for kind in [TokenKind::Key, TokenKind::Agent] {
        let made_up = RandomToken::new(kind).unwrap();
        for _ in 0..105 {
            refused.push(place.status(made_up.expose()).await);
        }
        assert_eq!(refused.last(), Some(&429), "{refused:?}");
    }
    assert_eq!(refused[0], 401);
    assert_eq!(place.status(access).await, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_is_not_what_it_says_is_sent_nobody() {
    let (place, program) = (Place::new().await, Program::new().await);
    let mut admin = place.admin().await;
    // What is wrong with the request itself is said here, and never where the request points.
    for change in [
        ("redirect_uri", "https://evil.example.com/callback#a"),
        ("redirect_uri", "http://evil.example.com/callback"),
        ("client_id", "clerk"),
        ("resource", "https://evil.example.com/mcp"),
        ("code_challenge_method", "plain"),
    ] {
        let page = admin.get(&program.sends(&[change])).await;
        assert_eq!(
            (page.status, page.header("location")),
            (400, ""),
            "{change:?}"
        );
        assert!(!page.body.contains("evil"), "{}", page.body);
    }
    let elsewhere = program.sends(&[("redirect_uri", "https://evil.example.com/callback")]);
    let kept = admin.get(&elsewhere).await.onward();
    let page = admin.get(&kept).await;
    assert_eq!(page.status, 400);
    assert!(page.body.contains("not its own"), "{}", page.body);

    let good = program.says.lock().unwrap().clone();
    for (status, says) in [
        (StatusCode::NOT_FOUND, good.1.clone()),
        (StatusCode::FOUND, good.1.clone()),
        (StatusCode::OK, "<html>".to_owned()),
        (StatusCode::OK, good.1.replace("client.json", "other.json")),
        (StatusCode::OK, format!("{}{}", good.1, " ".repeat(40_000))),
    ] {
        *program.says.lock().unwrap() = (status, says);
        let page = place.asked(&mut admin, &program).await;
        assert_eq!(page.status, 400, "{}", page.body);
    }
    // Its words stay words.
    program.says("<script>alert(1)</script>\u{202e}");
    let page = place.asked(&mut admin, &program).await;
    assert_eq!(page.status, 200);
    assert!(!page.body.contains("<script>") && !page.body.contains('\u{202e}'));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_risky_waits_for_a_person_here_too() {
    let (place, program) = (Place::new().await, Program::new().await);
    let mut admin = place.admin().await;
    let code = place.let_in(&mut admin, &program, "change").await;
    let given = place.exchange(&program, &code).await.1;
    let access = given["access_token"].as_str().unwrap();
    let here = place.calls(access, "what_is_here", json!({})).await;
    assert_eq!(here["you"]["role"], "admin", "{here}");
    let file = format!(
        "[roles]\nadmin = [\"{}\", \"{}\"]\n",
        place.a.member.membership, place.a.admin.membership
    );
    let plan = place
        .calls(access, "plan_changes", json!({ "text": file }))
        .await;
    let apply = json!({ "plan": plan["plan"] });
    let waits = place.calls(access, "apply_plan", apply).await;
    assert_eq!(waits["waits"], true, "{waits}");
    let path = waits["page"]
        .as_str()
        .unwrap()
        .strip_prefix(ISSUER)
        .unwrap();
    let page = admin.get(path).await;
    // It is theirs, so they could say yes to it only because there is nobody else.
    assert!(
        page.body.contains("This agent works for you"),
        "{}",
        page.body
    );
    // When they are an admin no more, it is none either.
    let less = format!(
        "DELETE FROM membership_roles WHERE membership_id = '{}'",
        place.a.admin.membership
    );
    place.server.database.run(less).await;
    let app =
        json!({ "name": "notes", "redirect_addresses": ["https://notes.example.com/callback"] });
    let refused = place
        .http
        .post(format!("{}/mcp", place.server.base))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 401);
    let params = json!({ "name": "add_app", "arguments": app });
    let sent = place
        .asks("tools/call", params)
        .bearer_auth(access)
        .send()
        .await
        .unwrap();
    let said = sent.text().await.unwrap();
    assert!(!said.contains("client_secret"), "{said}");
}
