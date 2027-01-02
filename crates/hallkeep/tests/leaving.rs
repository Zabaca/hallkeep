//! Somebody leaves who is in five apps, and one of them does not answer (ticket 34, "Done when"). Each app is looked
//! into itself, and what it holds is held against the report.
//!
//! The apps stand in this file. One keeps a session as Grafana does, with tokens that it renews and a way to be told
//! that a sign-in ended. One takes SAML. One is behind a proxy that asks Hallkeep about each request. Two have accounts
//! that Hallkeep looks after, and the second of them goes down before the person leaves.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

#[path = "command_parts/scim.rs"]
mod scim;
mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use reqwest::Url;
use scim::{ScimApp, TOKEN};
use serde_json::{Value, json};
use support::{Browser, ISSUER, Page, Passkey, Server, text};

const HERE: &str = "/api/v1/organizations/northwind-dental";
/// Whoever leaves. The owner who sets all of this up stays.
const SAM: &str = "sam@example.com";
const STAYS: &str = "robin@example.com";
const CALLBACK: &str = "https://grafana.example.com/login/generic_oauth";
const FRONT_HOST: &str = "notes.example.com";
const VERIFIER: &str = "a-verifier-that-is-long-enough-for-a-code-challenge-1234";
/// How often something is looked at again, 100 ms apart, before the test gives up on it.
const LOOKS: u32 = 600;

/// Where an app is told that a sign-in to it ended.
struct Listens {
    address: String,
    told: Arc<Mutex<Vec<String>>>,
    is_down: Arc<AtomicBool>,
}

impl Listens {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/signed-out", listener.local_addr().unwrap());
        let told = Arc::<Mutex<Vec<String>>>::default();
        let is_down = Arc::<AtomicBool>::default();
        let (heard, down) = (told.clone(), is_down.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut from = BufReader::new(&stream);
                let mut long = 0;
                loop {
                    let mut line = String::new();
                    if from.read_line(&mut line).unwrap_or_default() == 0 || line.trim().is_empty()
                    {
                        break;
                    }
                    let line = line.to_ascii_lowercase();
                    if let Some(value) = line.strip_prefix("content-length:") {
                        long = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; long];
                from.read_exact(&mut body).unwrap();
                let status = if down.load(Ordering::SeqCst) {
                    503
                } else {
                    heard.lock().unwrap().push(String::from_utf8(body).unwrap());
                    200
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
        });
        Self {
            address,
            told,
            is_down,
        }
    }

    /// The sign-ins that it was told have ended.
    fn ended(&self) -> Vec<String> {
        let told = self.told.lock().unwrap();
        let tokens = told
            .iter()
            .map(|body| body.strip_prefix("logout_token=").unwrap());
        tokens.map(|token| claim(token, "sid")).collect()
    }
}

/// What a signed token says, as far as the app reads it. That it is signed is held elsewhere.
fn claim(token: &str, name: &str) -> String {
    let body = token.split('.').nth(1).unwrap();
    let body: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).unwrap()).unwrap();
    body[name].as_str().unwrap().to_owned()
}

/// What the app that keeps a session has of one.
struct Session {
    client_id: String,
    secret: String,
    access: String,
    refresh: String,
    sign_in: String,
}

impl Session {
    async fn renewed(&self, server: &Server) -> Page {
        let fields = [
            ("grant_type", "refresh_token"),
            ("refresh_token", &*self.refresh),
            ("client_id", &self.client_id),
            ("client_secret", &self.secret),
        ];
        server.browser().send_form("/oauth/token", &fields).await
    }

    async fn asks_who(&self, server: &Server) -> u16 {
        let bearer = format!("Bearer {}", self.access);
        let mut app = server.browser().with("authorization", &bearer);
        app.get("/oauth/userinfo").await.status
    }
}

async fn made(owner: &mut Browser, path: &str, body: Value) -> Value {
    let made = owner.post(&format!("{HERE}{path}"), &body).await;
    assert!(made.status < 300, "{path}: {}", made.body);
    made.json()
}

/// An app that signs in by OpenID Connect, and that Sam has access to.
async fn app(owner: &mut Browser, person: &str, name: &str, oidc: Value) -> Value {
    let body = json!({ "name": name, "title": name, "oidc": oidc });
    let app = made(owner, "/apps", body).await;
    let access = json!({ "app": name, "person": person });
    made(owner, "/access", access).await;
    app["settings"].clone()
}

/// Signs in to the app in a browser that is signed in, and gives what the app keeps of it.
async fn opens(
    server: &Server,
    browser: &mut Browser,
    settings: &Value,
    callback: &str,
) -> Session {
    let of = |name: &str| settings[name].as_str().unwrap().to_owned();
    let (client_id, secret) = (of("client_id"), of("client_secret"));
    let challenge = text(digest(&SHA256, VERIFIER.as_bytes()).as_ref());
    let mut url = Url::parse(ISSUER).unwrap();
    url.query_pairs_mut().extend_pairs([
        ("client_id", &*client_id),
        ("redirect_uri", callback),
        ("response_type", "code"),
        ("scope", "openid profile email offline_access"),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ]);
    let asks = format!("/oauth/authorize?{}", url.query().unwrap());
    let mut answer = browser.get(&asks).await;
    // Whoever is asked about their address on the way goes on without it.
    let to = answer.header("location").to_owned();
    if let Some(on) = to.strip_prefix(&format!("{ISSUER}/address?")) {
        let form = browser.get(&format!("/address?{on}")).await.form_token();
        let not_now = browser
            .send_in(&format!("/address/not-now?{on}"), &form, &[])
            .await;
        answer = browser.get(&not_now.onward()).await;
    }
    let back = Url::parse(answer.header("location")).unwrap();
    let code = back.query_pairs().find(|(name, _)| name == "code");
    let code = code.unwrap_or_else(|| panic!("{back}")).1.into_owned();
    let fields = [
        ("grant_type", "authorization_code"),
        ("code", &*code),
        ("redirect_uri", callback),
        ("client_id", &client_id),
        ("client_secret", &secret),
        ("code_verifier", VERIFIER),
    ];
    let tokens = server.browser().send_form("/oauth/token", &fields).await;
    assert_eq!(tokens.status, 200, "{}", tokens.body);
    let tokens = tokens.json();
    let of = |name: &str| tokens[name].as_str().unwrap().to_owned();
    Session {
        client_id,
        secret,
        access: of("access_token"),
        refresh: of("refresh_token"),
        sign_in: claim(&of("id_token"), "sid"),
    }
}

/// What the app with SAML sends a browser with: a request of its own, packed as that binding has it.
fn saml_asks(organization: &str, id: &str) -> String {
    let now = time::OffsetDateTime::now_utc();
    let now = now
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let request = format!(
        r#"<p:AuthnRequest xmlns:p="urn:oasis:names:tc:SAML:2.0:protocol" xmlns:a="urn:oasis:names:tc:SAML:2.0:assertion" ID="{id}" Version="2.0" IssueInstant="{now}"><a:Issuer>https://chat.example.com/metadata</a:Issuer></p:AuthnRequest>"#
    );
    let length = u16::try_from(request.len()).unwrap();
    let (first, second) = (length.to_le_bytes(), (!length).to_le_bytes());
    let packed = [&[1], &first[..], &second, request.as_bytes()].concat();
    let mut url = Url::parse(ISSUER).unwrap();
    url.query_pairs_mut()
        .append_pair("SAMLRequest", &STANDARD.encode(packed));
    format!("/saml/{organization}/sign-in?{}", url.query().unwrap())
}

/// Whether the page brings the app somebody: an answer of ours with a person in it.
fn lets_in(page: &Page) -> bool {
    let Some((_, after)) = page.body.split_once("name=\"SAMLResponse\" value=\"") else {
        return false;
    };
    let said = after.split_once('"').unwrap().0;
    let said = said.replace("&#43;", "+").replace("&#61;", "=");
    let said = String::from_utf8(STANDARD.decode(said).unwrap()).unwrap();
    said.contains("<saml2:Assertion")
}

/// A request to the app behind a proxy, as the proxy asks about it.
async fn proxy_asks(server: &Server, key: &str, cookie: &str) -> u16 {
    let mut proxy = server
        .browser()
        .with("x-forwarded-method", "GET")
        .with("x-forwarded-proto", "https")
        .with("x-forwarded-host", FRONT_HOST)
        .with("x-forwarded-uri", "/")
        .with("hallkeep-proxy-key", key)
        .with("accept", "application/json")
        .with("cookie", cookie);
    proxy.get("/front-check/caddy").await.status
}

/// Signs in to the app behind the proxy, and gives the cookie that the browser then has for it.
async fn through_the_proxy(server: &Server, key: &str, here: &mut Browser) -> String {
    let there = || {
        server
            .browser()
            .with("x-forwarded-host", FRONT_HOST)
            .with("x-forwarded-proto", "https")
            .with("hallkeep-proxy-key", key)
            .with("accept", "text/html")
    };
    let onward = |page: &Page| {
        let to = page.header("location");
        let path = to.strip_prefix(&format!("https://{FRONT_HOST}"));
        path.unwrap_or_else(|| panic!("{to}: {}", page.body))
            .to_owned()
    };
    let mut proxy = there()
        .with("x-forwarded-method", "GET")
        .with("x-forwarded-uri", "/");
    let sign_in = onward(&proxy.get("/front-check/caddy").await);
    let mut there = there();
    let asks = there.get(&sign_in).await.onward();
    let back = onward(&here.get(&asks).await);
    let done = there.get(&back).await;
    assert_eq!(onward(&done), "/");
    let (name, value) = there.cookies.iter().next().unwrap();
    format!("{name}={value}")
}

/// Has Hallkeep look after the accounts in the app, and says yes to what it shows.
async fn looked_after(owner: &mut Browser, name: &str, app: &ScimApp) {
    let at = format!("{HERE}/apps/{name}/provisioning");
    let connect = json!({ "address": app.address, "token": TOKEN });
    let done = owner.patch(&at, &connect).await;
    assert_eq!(done.status, 200, "{}", done.body);
    let done = owner.post(&format!("{at}/preview"), &json!({})).await;
    assert!(done.status < 300, "{}", done.body);
    let mut look = Value::Null;
    for _ in 0..LOOKS {
        look = owner.get(&format!("{at}/preview")).await.json();
        if look["under_way"].is_null() && !look["last"].is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let id = look["last"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{look}"));
    let yes = owner
        .post(
            &format!("{at}/preview/{id}/yes"),
            &json!({ "part": "usual" }),
        )
        .await;
    assert!(yes.status < 300, "{}", yes.body);
    let is = owner.get(&at).await.json();
    let own = json!({ "own": true, "closes": is["closed_when_said"] });
    let said = owner.post(&format!("{at}/workspace"), &own).await;
    assert_eq!(said.status, 200, "{}", said.body);
    for _ in 0..LOOKS {
        let is = owner.get(&at).await.json();
        if is["known"] == 2 && is["being_done"] == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{name}: {}", owner.get(&at).await.body);
}

fn is_open(app: &ScimApp, address: &str) -> bool {
    let accounts = app.accounts();
    let theirs = accounts.iter().find(|one| {
        let emails = one["emails"].as_array().unwrap();
        emails.iter().any(|one| one["value"] == address)
    });
    theirs.unwrap_or_else(|| panic!("{accounts:?}"))["active"] != false
}

/// The line of the report on this app.
fn of<'a>(report: &'a Value, name: &str) -> &'a Value {
    let apps = report["apps"].as_array().unwrap();
    let app = apps.iter().find(|one| one["name"] == name);
    app.unwrap_or_else(|| panic!("{name}: {report}"))
}

#[tokio::test]
async fn whoever_leaves_is_out_everywhere_that_the_report_says_so_and_no_further() {
    let server = Server::start().await;
    let (mut owner, _) = server.set_up().await;

    // Sam joins, with a passkey of their own.
    let invitation = json!({ "address": SAM, "name": "Sam Ito", "send": false });
    let invited = made(&mut owner, "/invitations", invitation).await;
    let link = invited["link"]
        .as_str()
        .unwrap()
        .strip_prefix(ISSUER)
        .unwrap();
    let (mut sam, mut passkey) = (server.browser(), Passkey::new());
    let joined = sam
        .make(link, json!({ "name": "Sam Ito" }), &mut passkey)
        .await;
    assert_eq!(joined.onward(), "/", "{}", joined.body);
    let people = owner.get(&format!("{HERE}/people")).await.json();
    let people = people["items"].as_array().unwrap();
    let id = people.iter().find(|one| one["name"] == "Sam Ito").unwrap();
    let id = id["id"].as_str().unwrap().to_owned();
    // Both addresses are theirs, as far as Hallkeep goes: an account is made only for an address that is proven.
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    let stays = people.iter().find(|one| one["id"] != id.as_str()).unwrap();
    let stays = stays["id"].as_str().unwrap().to_owned();

    // The apps. Grafana keeps a session, and is told when it ends.
    let grafana_hears = Listens::start();
    let grafana = json!({
        "redirect_addresses": [CALLBACK], "offline_access": true,
        "tell_sign_out_address": grafana_hears.address,
    });
    let grafana = app(&mut owner, &id, "grafana", grafana).await;
    let body = json!({
        "name": "chat", "title": "chat",
        "saml": {
            "id": "https://chat.example.com/metadata",
            "addresses": [{ "address": "https://chat.example.com/acs" }],
        },
    });
    made(&mut owner, "/apps", body).await;
    made(
        &mut owner,
        "/access",
        json!({ "app": "chat", "person": id }),
    )
    .await;
    app(&mut owner, &id, "notes", json!({ "public": true })).await;
    let guard = json!({ "host": FRONT_HOST });
    let guard = made(&mut owner, "/apps/notes/front-check", guard).await;
    let proxy_key = guard["proxy_key"].as_str().unwrap().to_owned();

    // Two with accounts. The second has a sign-in as well, and is the one that goes down.
    let tickets = ScimApp::start();
    app(&mut owner, &id, "tickets", json!({ "public": true })).await;
    let crm = ScimApp::start();
    let crm_hears = Listens::start();
    let crm_callback = "https://crm.example.com/callback";
    let settings = json!({
        "redirect_addresses": [crm_callback], "offline_access": true,
        "tell_sign_out_address": crm_hears.address,
    });
    let crm_settings = app(&mut owner, &id, "crm", settings).await;
    // The owner has both too, and keeps them.
    for name in ["tickets", "crm"] {
        let access = json!({ "app": name, "person": stays });
        made(&mut owner, "/access", access).await;
    }
    looked_after(&mut owner, "tickets", &tickets).await;
    looked_after(&mut owner, "crm", &crm).await;

    // Sam is in all of them.
    let session = opens(&server, &mut sam, &grafana, CALLBACK).await;
    assert_eq!(session.asks_who(&server).await, 200);
    let renewed = session.renewed(&server).await;
    assert_eq!(renewed.status, 200, "{}", renewed.body);
    let of_renewed = |name: &str| renewed.json()[name].as_str().unwrap().to_owned();
    let session = Session {
        access: of_renewed("access_token"),
        refresh: of_renewed("refresh_token"),
        ..session
    };
    let organization = "SELECT id FROM organizations";
    let organization = server.database.value(organization).await;
    let chat = sam.get(&saml_asks(&organization, "_before")).await;
    assert!(lets_in(&chat), "{} {}", chat.status, chat.body);
    let cookie = through_the_proxy(&server, &proxy_key, &mut sam).await;
    assert_eq!(proxy_asks(&server, &proxy_key, &cookie).await, 200);
    let in_crm = opens(&server, &mut sam, &crm_settings, crm_callback).await;
    assert!(is_open(&tickets, SAM) && is_open(&crm, SAM));

    // One app goes down, and Sam leaves.
    crm.goes_down();
    crm_hears.is_down.store(true, Ordering::SeqCst);
    let gone = owner.delete(&format!("{HERE}/people/{id}")).await;
    assert_eq!(gone.status, 200, "{}", gone.body);

    // What Hallkeep asks for itself is so at once.
    assert_eq!(session.asks_who(&server).await, 401);
    let refused = session.renewed(&server).await;
    assert_eq!(refused.json()["error"], "invalid_grant", "{}", refused.body);
    assert_eq!(in_crm.asks_who(&server).await, 401);
    assert_eq!(proxy_asks(&server, &proxy_key, &cookie).await, 401);
    let chat = sam.get(&saml_asks(&organization, "_after")).await;
    assert!(!lets_in(&chat), "{}", chat.body);

    // The rest is done as the jobs end.
    let report_at = format!("{HERE}/people/{id}/departure");
    let mut report = Value::Null;
    for _ in 0..LOOKS {
        report = owner.get(&report_at).await.json();
        let is_told = of(&report, "grafana")["sign_ins"]["state"] == "told";
        let is_closed = of(&report, "tickets")["account"] == "closed";
        // Both ways to the app that is down were tried.
        let has_failed = !of(&report, "crm")["sign_ins"]["why"].is_null() && crm.turned_away() > 0;
        if is_told && is_closed && has_failed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // Grafana was told of this very sign-in, and the report says so.
    assert_eq!(
        of(&report, "grafana")["sign_ins"]["state"],
        "told",
        "{report}"
    );
    assert_eq!(
        grafana_hears.ended(),
        std::slice::from_ref(&session.sign_in)
    );
    // The app with SAML is told nothing, so the report claims no more than that Hallkeep's own part is over.
    assert_eq!(
        of(&report, "chat")["sign_ins"]["state"],
        "ended",
        "{report}"
    );
    assert_eq!(of(&report, "chat")["account"], "by_hand", "{report}");
    // Behind the proxy the next request is turned away, as was seen above.
    assert_eq!(of(&report, "notes")["front_check"], true, "{report}");
    // The account is closed in the app, and only then does the report say so.
    let tickets_line = of(&report, "tickets");
    assert_eq!(tickets_line["account"], "closed", "{report}");
    assert!(!tickets_line["account_closed_at"].is_null(), "{report}");
    assert!(!is_open(&tickets, SAM));
    // The app that is down: it was asked, nothing is said to be done that was not, and the account there is open.
    assert!(crm.turned_away() > 0);
    let down = of(&report, "crm");
    assert_eq!(down["sign_ins"]["state"], "telling", "{report}");
    assert!(!down["sign_ins"]["why"].is_null(), "{report}");
    assert_eq!(down["account"], "being_closed", "{report}");
    assert!(down["account_closed_at"].is_null(), "{report}");
    assert!(is_open(&crm, SAM));
    assert_eq!(crm_hears.ended(), Vec::<String>::new());
    // Nothing is left out.
    assert_eq!(report["unread"], json!([]), "{report}");

    // The token of that app opens no more, so nobody is closed out of it. The report says so, and what to do.
    let lost = "SET session_replication_role = replica; DELETE FROM silent_lines;
        UPDATE provisioning SET token = '\\x01' WHERE app_id = (SELECT id FROM apps WHERE name = 'crm');
        UPDATE jobs SET next_at = now() WHERE done_at IS NULL AND kind = 'close_account'";
    server.database.run(lost).await;
    for _ in 0..LOOKS {
        report = owner.get(&report_at).await.json();
        if of(&report, "crm")["account"] != "being_closed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let lost = of(&report, "crm");
    assert_eq!(lost["account"], "not_sure", "{report}");
    let notes = lost["account_notes"].as_array().unwrap();
    let note = notes
        .iter()
        .find(|note| note["code"] == "app_provisioning_stopped");
    let note = note.unwrap_or_else(|| panic!("{report}"));
    let (detail, fix) = (note["detail"].to_string(), note["fix"].to_string());
    assert!(detail.contains("cannot open the app's token"), "{detail}");
    assert!(detail.contains("account there is still open"), "{detail}");
    assert!(fix.contains("Give the token again"), "{fix}");
    assert!(is_open(&crm, SAM));
    let home = owner.get(&format!("{HERE}/provisioning")).await;
    assert!(home.body.contains("Give the token again"), "{}", home.body);

    // Nobody else lost anything.
    for app in [&tickets, &crm] {
        assert!(is_open(app, STAYS));
    }
}
