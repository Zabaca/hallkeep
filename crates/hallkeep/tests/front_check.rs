//! The front check against the running program. The tests are the proxy: they ask as each kind does,
//! and pass on what a visitor sends. The real proxies are in `scripts/test-containers`.

#![cfg(test)]
#![allow(clippy::string_slice, reason = "a test may panic")]

mod support;

use std::sync::Arc;

use hallkeep_keys::{
    Change, KeyRing, KeySet, Keys, KnownKeys, NoKeys, READ_AGAIN_WITHIN, RandomToken, TokenKind,
};
use hallkeep_store::testing::without_tokens;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, Url};
use serde_json::{Value, json};
use support::{Browser, ISSUER, Page, SESSION, Server, command, run};
use time::OffsetDateTime;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use uuid::Uuid;

const FRONT: &str = "__Host-hk_front";
/// What a browser sends that opens a page.
const OPENS: (&str, &str) = ("accept", "text/html,application/xhtml+xml,*/*;q=0.8");
const JSON: (&str, &str) = ("accept", "application/json");
const TOLD: [&str; 8] = [
    "hallkeep-person",
    "hallkeep-name",
    "hallkeep-email",
    "hallkeep-groups",
    "hallkeep-roles",
    "hallkeep-organization",
    "hallkeep-organization-name",
    "hallkeep-token",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Nginx,
    Caddy,
    Traefik,
    Envoy,
}

const WAYS: [Way; 4] = [Way::Nginx, Way::Caddy, Way::Traefik, Way::Envoy];

/// Sends exactly these headers, however wrong or often, and exactly this path.
async fn send(server: &Server, method: &str, path: &str, headers: &[(&str, &str)]) -> Page {
    send_to(&server.base, method, path, headers).await
}

async fn send_to(base: &str, method: &str, path: &str, headers: &[(&str, &str)]) -> Page {
    let at = base.strip_prefix("http://").unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nconnection: close\r\n");
    if !headers.iter().any(|(name, _)| *name == "host") {
        request += "host: hallkeep:8080\r\n";
    }
    for (name, value) in headers {
        request += &format!("{name}: {value}\r\n");
    }
    let mut connection = TcpStream::connect(at).await.unwrap();
    connection.write_all(request.as_bytes()).await.unwrap();
    connection.write_all(b"\r\n").await.unwrap();
    let mut said = Vec::new();
    connection.read_to_end(&mut said).await.unwrap();
    let said = String::from_utf8(said).unwrap();
    let (head, body) = said.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let status = lines.next().unwrap().split(' ').nth(1).unwrap();
    let mut answered = HeaderMap::new();
    for line in lines {
        let (name, value) = line.split_once(": ").unwrap();
        answered.append(
            HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_bytes(value.as_bytes()).unwrap(),
        );
    }
    Page {
        status: status.parse().unwrap(),
        headers: answered,
        body: body.to_owned(),
    }
}

/// An app behind a front check, with a proxy that has its key.
struct Guarded {
    name: String,
    host: String,
    client_id: String,
    key: String,
}

/// The owner's key and the server: what someone sets this up with.
struct Api<'a> {
    server: &'a Server,
    organization: &'static str,
    key: String,
}

impl<'a> Api<'a> {
    fn of(server: &'a Server) -> Self {
        Self::of_organization(server, "northwind-dental")
    }

    fn of_organization(server: &'a Server, organization: &'static str) -> Self {
        let create = ["key", "create", "--owner", "--organization", organization];
        let mut made = command(&server.database, &create);
        let said = String::from_utf8(made.output().unwrap().stdout).unwrap();
        let mut lines = said.lines().map(str::trim);
        let key = lines.find(|line| line.starts_with("hk_key_")).unwrap();
        Self {
            server,
            organization,
            key: key.to_owned(),
        }
    }

    async fn ask(&self, method: Method, path: &str, body: Value) -> Value {
        let address = format!(
            "{}/api/v1/organizations/{}{path}",
            self.server.base, self.organization
        );
        let request = self.server.http.request(method, address);
        let mut request = request.bearer_auth(&self.key);
        if !body.is_null() {
            request = request.json(&body);
        }
        let answer = request.send().await.unwrap();
        let status = answer.status();
        let said = answer.text().await.unwrap();
        assert!(status.is_success(), "{path}: {said}");
        serde_json::from_str(&said).unwrap()
    }

    /// Everything someone does to close an app with one, and access to it for everyone.
    async fn guard(&self, name: &str) -> Guarded {
        self.guard_at(name, &format!("{name}.example.com")).await
    }

    async fn guard_at(&self, name: &str, host: &str) -> Guarded {
        // Whether a front check waits for a person's word is a test of approvals.
        let alone = "UPDATE organizations SET agents_need_approval = false";
        self.server.database.run(alone).await;
        let app = json!({ "name": name, "oidc": { "public": true } });
        let app = self.ask(Method::POST, "/apps", app).await;
        self.let_in(name).await;
        let path = format!("/apps/{name}/front-check");
        let made = self.ask(Method::POST, &path, json!({ "host": host })).await;
        let mut browser = self.server.browser();
        // The first signing key is made a moment after setup.
        for _ in 0..1000 {
            if browser.get("/oauth/keys").await.status == 200 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        Guarded {
            name: name.to_owned(),
            host: host.to_owned(),
            client_id: app["id"].as_str().unwrap().to_owned(),
            key: made["proxy_key"].as_str().unwrap().to_owned(),
        }
    }

    async fn let_in(&self, name: &str) -> String {
        let people = self.ask(Method::GET, "/people", Value::Null).await;
        let access = json!({ "app": name, "person": people["items"][0]["id"] });
        let made = self.ask(Method::POST, "/access", access).await;
        made["id"].as_str().unwrap().to_owned()
    }
}

/// What a proxy sends of its own when someone asks for `target`.
fn question(way: Way, method: &str, host: &str, target: &str) -> (String, Vec<(String, String)>) {
    let url = format!("https://{host}{target}");
    let (path, headers) = match way {
        Way::Nginx => (
            "/front-check/nginx".to_owned(),
            vec![
                ("x-original-url", url.as_str()),
                ("x-original-method", method),
            ],
        ),
        Way::Caddy | Way::Traefik => (
            match way {
                Way::Caddy => "/front-check/caddy".to_owned(),
                _ => "/front-check/traefik".to_owned(),
            },
            vec![
                ("x-forwarded-method", method),
                ("x-forwarded-proto", "https"),
                ("x-forwarded-host", host),
                ("x-forwarded-uri", target),
            ],
        ),
        Way::Envoy => (
            format!("/front-check/envoy{target}"),
            vec![("host", host), ("x-forwarded-proto", "https")],
        ),
    };
    let headers = headers.into_iter();
    let headers = headers.map(|(name, value)| (name.to_owned(), value.to_owned()));
    (path, headers.collect())
}

impl Guarded {
    /// Asks about a request for `target` that has the headers `sent`.
    async fn asked(&self, server: &Server, way: Way, target: &str, sent: &[(&str, &str)]) -> Page {
        self.asked_with(server, way, target, &self.key, sent).await
    }

    async fn asked_with(
        &self,
        server: &Server,
        way: Way,
        target: &str,
        key: &str,
        sent: &[(&str, &str)],
    ) -> Page {
        let (path, own) = question(way, "GET", &self.host, target);
        let own = own
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()));
        let mut headers: Vec<_> = own.collect();
        if !key.is_empty() {
            headers.push(("hallkeep-proxy-key", key));
        }
        headers.extend(sent);
        let page = send(server, "GET", &path, &headers).await;
        assert_eq!(page.header("cache-control"), "no-store");
        // Nothing is said of anyone who is not let through.
        if page.status != 200 {
            for name in TOLD {
                assert!(!page.headers.contains_key(name), "{name}");
            }
        }
        page
    }

    /// Someone's browser on the app's host, as the proxy sends it on to our own pages.
    fn browser(&self, server: &Server) -> Browser {
        server
            .browser()
            .with("x-forwarded-host", &self.host)
            .with("x-forwarded-proto", "https")
            .with("hallkeep-proxy-key", &self.key)
            .with(OPENS.0, OPENS.1)
    }

    /// The path on the app's host to which `page` sends someone.
    fn onward(&self, page: &Page) -> String {
        assert_eq!(page.status, 303, "{}", page.body);
        let to = page.header("location");
        let path = to.strip_prefix(&format!("https://{}", self.host));
        path.unwrap_or_else(|| panic!("{to}")).to_owned()
    }

    /// The way of someone who opens the app at `target`, up to the address at which they come back to
    /// it. `here` is their browser at Hallkeep, where they are signed in.
    async fn begun(
        &self,
        server: &Server,
        here: &mut Browser,
        there: &mut Browser,
        target: &str,
    ) -> String {
        let asked = self.asked(server, Way::Caddy, target, &[OPENS]).await;
        let sign_in = self.onward(&asked);
        let asks = there.get(&sign_in).await.onward();
        assert!(asks.starts_with("/oauth/authorize?"), "{asks}");
        self.onward(&here.get(&asks).await)
    }

    /// Signs in to the app and gives the cookie, as it is sent.
    async fn signed_in(&self, server: &Server, here: &mut Browser) -> String {
        let mut there = self.browser(server);
        let back = self.begun(server, here, &mut there, "/a?b=c").await;
        let done = there.get(&back).await;
        assert_eq!(self.onward(&done), "/a?b=c");
        assert_eq!(there.cookies.len(), 1, "{:?}", there.cookies);
        format!("{FRONT}={}", there.cookies[FRONT])
    }

    /// By its own proxy, and never by the one that has `key`, whichever kind that is.
    async fn is_opened_only_by(&self, server: &Server, cookie: &str, key: &str) {
        let sent = [JSON, ("cookie", cookie)];
        for way in WAYS {
            let good = self.asked(server, way, "/", &sent).await;
            assert_eq!(good.status, 200, "{way:?}: {}", good.body);
            for key in [key, ""] {
                let page = self.asked_with(server, way, "/", key, &sent).await;
                let answer = (page.status, page.code());
                assert_eq!(answer, (403, "proxy_unknown".to_owned()), "{way:?}");
            }
        }
        for path in ["/_hallkeep/sign-in", "/_hallkeep/back"] {
            let mut there = self.browser(server).with("hallkeep-proxy-key", key);
            assert_eq!(there.get(path).await.status, 403);
        }
    }

    async fn status(&self, server: &Server, cookie: &str) -> u16 {
        self.status_at(&server.base, cookie).await
    }

    /// The same of one of several copies of the program.
    async fn status_at(&self, base: &str, cookie: &str) -> u16 {
        let (path, own) = question(Way::Caddy, "GET", &self.host, "/");
        let own = own.iter();
        let own = own.map(|(name, value)| (name.as_str(), value.as_str()));
        let mut sent = vec![JSON, ("cookie", cookie), ("hallkeep-proxy-key", &self.key)];
        sent.extend(own);
        send_to(base, "GET", &path, &sent).await.status
    }
}

/// Checked by a library that knows nothing of ours, as the app can do it.
async fn claims(server: &Server, client_id: &str, token: &str) -> Value {
    let keys = server.browser().get("/oauth/keys").await;
    let keys: JwkSet = serde_json::from_str(&keys.body).unwrap();
    let header = decode_header(token).unwrap();
    assert_eq!(header.typ.as_deref(), Some("front-check+jwt"));
    let key = keys.find(header.kid.as_deref().unwrap()).unwrap();
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_audience(&[client_id]);
    validation.set_issuer(&[ISSUER]);
    let key = DecodingKey::from_jwk(key).unwrap();
    decode::<Value>(token, &key, &validation).unwrap().claims
}

#[tokio::test]
async fn whoever_may_open_the_app_is_let_through_and_the_app_is_told_who_it_is() {
    let server = Server::start().await;
    let (_, mut passkey) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let group = json!({ "name": "staff", "title": "Staff" });
    api.ask(Method::POST, "/groups", group).await;
    let people = api.ask(Method::GET, "/people", Value::Null).await;
    let member = json!({ "person": people["items"][0]["id"] });
    api.ask(Method::POST, "/groups/staff/members", member).await;
    server
        .database
        .run("UPDATE memberships SET name = 'Zoë Müller 日本'")
        .await;

    // Not signed in anywhere yet, on a page that is worth coming back to.
    let target = "/pages/a%2Fb?next=//evil.example.com&c=%C3%A4#not-sent";
    let target = target.split('#').next().unwrap();
    let asked = wiki.asked(&server, Way::Caddy, target, &[OPENS]).await;
    let mut there = wiki.browser(&server);
    let mut here = server.browser();
    let asks = there.get(&wiki.onward(&asked)).await.onward();
    let sign_in = here.get(&asks).await.onward();
    let goes_on = here.sign_in(&sign_in, &mut passkey).await.onward();
    let back = wiki.onward(&here.get(&goes_on).await);
    let done = there.get(&back).await;
    assert_eq!(wiki.onward(&done), target);
    let set: Vec<_> = done.headers.get_all("set-cookie").iter().collect();
    let set: Vec<_> = set.iter().map(|one| one.to_str().unwrap()).collect();
    let made = set.iter().find(|one| one.contains("=hk_front_")).unwrap();
    // The browser keeps it to this one host, and scripts of the app cannot read it.
    for part in ["__Host-", "; Path=/;", "HttpOnly", "Secure", "SameSite=Lax"] {
        assert!(made.contains(part), "{made}");
    }
    assert!(!made.contains("Domain"));

    let cookie = format!("{FRONT}={}", there.cookies[FRONT]);
    // An app's own cookie, with letters in it that ours never have.
    let cookies = format!("theme=dürk; {cookie}; other=1");
    // An address that they have not shown to be theirs says nothing of who they are.
    let sent = [("cookie", cookies.as_str())];
    let page = wiki.asked(&server, Way::Caddy, "/", &sent).await;
    assert_eq!(page.status, 200);
    assert!(!page.headers.contains_key("hallkeep-email"));
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    for way in WAYS {
        for target in [
            "/",
            "/a%2Fb/..;/c//d?e=f",
            &format!("/{}", "a".repeat(9000)),
        ] {
            let page = wiki
                .asked(&server, way, target, &[("cookie", &cookies)])
                .await;
            assert_eq!(page.status, 200, "{way:?} {target}: {}", page.body);
            assert_eq!(page.body, "");
            let told = |name: &str| {
                let value = page.headers.get(name).unwrap().as_bytes();
                String::from_utf8(value.to_vec()).unwrap()
            };
            assert_eq!(told("hallkeep-name"), "Zoë Müller 日本");
            assert_eq!(told("hallkeep-email"), "robin@example.com");
            assert_eq!(told("hallkeep-groups"), "staff");
            let claims = claims(&server, &wiki.client_id, &told("hallkeep-token")).await;
            assert_eq!(claims["sub"], told("hallkeep-person"));
            assert_eq!(claims["name"], "Zoë Müller 日本");
            assert_eq!(claims["email"], "robin@example.com");
            assert_eq!(claims["groups"], json!(["staff"]));
            assert_eq!(claims["host"], wiki.host);
            let number = |name: &str| claims[name].as_i64().unwrap();
            assert_eq!(number("exp") - number("iat"), 60);
        }
    }
    // Refusal R43. An admin takes it away and writes it again: nobody said since that it is theirs.
    for address in ["kim@example.com", "robin@example.com"] {
        let write = format!("UPDATE memberships SET address = '{address}'");
        server.database.run(&write).await;
        let page = wiki.asked(&server, Way::Caddy, "/", &sent).await;
        assert_eq!(page.status, 200);
        assert!(!page.headers.contains_key("hallkeep-email"));
        let token = page.headers["hallkeep-token"].to_str().unwrap();
        let claims = claims(&server, &wiki.client_id, token).await;
        assert_eq!(claims.get("email"), None, "{claims}");
    }
}

/// An app is told through which organization someone came, and never of the groups of one that does not
/// own it (refusal R21): another could make a group of the same name.
#[tokio::test]
async fn an_app_is_told_through_which_organization_someone_came() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    belongs_to_another_too(&server).await;
    let both = "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
        SELECT a.organization_id, a.id, o.id FROM apps a, organizations o
        WHERE o.name = 'southwind';
        INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), m.organization_id, a.id, m.id
        FROM apps a, memberships m JOIN organizations o ON o.id = m.organization_id
        WHERE o.name = 'southwind' AND m.name = 'Robin Vega';
        INSERT INTO groups (id, organization_id, name, title)
        SELECT gen_random_uuid(), id, 'staff', 'Staff' FROM organizations;
        INSERT INTO group_members (organization_id, group_id, membership_id)
        SELECT g.organization_id, g.id, m.id FROM groups g
        JOIN memberships m ON m.organization_id = g.organization_id AND m.name = 'Robin Vega'";
    server.database.run(both).await;

    for (name, groups) in [("northwind-dental", Some("staff")), ("southwind", None)] {
        let is = async |what: &str| {
            let is = format!("SELECT {what} FROM organizations WHERE name = '{name}'");
            server.database.value(is).await
        };
        let (id, title) = (is("id").await, is("title").await);
        let asked = wiki.asked(&server, Way::Caddy, "/", &[OPENS]).await;
        let mut there = wiki.browser(&server);
        let asks = there.get(&wiki.onward(&asked)).await.onward();
        let choose = here.get(&asks).await.onward();
        let chosen = here.get(&format!("{choose}&through={id}")).await;
        there.get(&wiki.onward(&chosen)).await;
        let cookie = format!("{FRONT}={}", there.cookies[FRONT]);
        for way in WAYS {
            let page = wiki.asked(&server, way, "/", &[("cookie", &cookie)]).await;
            assert_eq!(page.status, 200, "{}", page.body);
            assert_eq!(page.header("hallkeep-organization"), id, "{name}");
            assert_eq!(page.header("hallkeep-organization-name"), name);
            let told = page.headers.get("hallkeep-groups");
            assert_eq!(told.map(|told| told.to_str().unwrap()), groups, "{name}");
            let token = page.header("hallkeep-token");
            let claims = claims(&server, &wiki.client_id, token).await;
            assert_eq!(
                claims["organization"],
                json!({ "id": id, "name": name, "title": title })
            );
            let told = claims.get("groups").map(Value::to_string);
            assert_eq!(told, groups.map(|group| json!([group]).to_string()));
        }
    }
}

/// Another site can send their browser on its way to the app without end. It costs them nothing.
#[tokio::test]
async fn whoever_works_behind_a_proxy_is_not_signed_out_by_sign_ins_that_nobody_finished() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    for _ in 0..52 {
        let mut there = wiki.browser(&server);
        wiki.begun(&server, &mut here, &mut there, "/").await;
    }
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    let ended = "SELECT count(*) FROM app_sessions WHERE ended_at IS NOT NULL";
    assert_eq!(server.database.value(ended).await, "2");
}

/// A script cannot sign in, and is told so in a way that it can read.
#[tokio::test]
async fn whoever_is_not_signed_in_is_sent_to_sign_in_or_told_so() {
    let server = Server::start().await;
    server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    let sign_in = "https://wiki.example.com/_hallkeep/sign-in?to=%2Fa%3Fb%3Dc";
    for way in WAYS {
        let page = wiki.asked(&server, way, "/a?b=c", &[OPENS]).await;
        // nginx passes on no redirect of ours. It makes one of the address.
        let status = if way == Way::Nginx { 401 } else { 303 };
        assert_eq!(page.status, status, "{way:?}");
        assert_eq!(page.header("location"), sign_in);

        for sent in [
            &[JSON][..],
            &[],
            &[OPENS, ("sec-fetch-mode", "cors")],
            &[OPENS, ("x-requested-with", "XMLHttpRequest")],
            &[OPENS, ("upgrade", "websocket")],
        ] {
            let page = wiki.asked(&server, way, "/a?b=c", sent).await;
            assert_eq!(page.status, 401, "{way:?} {sent:?}");
            assert_eq!(page.header("location"), "");
            assert_eq!(page.code(), "sign_in_missing");
        }
    }
    // Nothing is exempt because of what it is called.
    for target in [
        "/healthz",
        "/favicon.ico",
        "/robots.txt",
        "/.well-known/acme-challenge/a",
        "/public/../a",
        "/api/webhook",
    ] {
        let page = wiki.asked(&server, Way::Envoy, target, &[JSON]).await;
        assert_eq!(page.status, 401, "{target}");
    }
    // A path that is too long to come back to is left out, and the way in is there still.
    let long = format!("/{}", "a".repeat(20_000));
    let page = wiki.asked(&server, Way::Nginx, &long, &[OPENS]).await;
    let plain = "https://wiki.example.com/_hallkeep/sign-in";
    assert_eq!((page.status, page.header("location")), (401, plain));
}

/// Refusal R15.
#[tokio::test]
async fn nothing_that_a_visitor_sends_opens_an_app() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let notes = api.guard("notes").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    let good = ("cookie", cookie.as_str());
    let refused = async |way, target: &str, sent: &[(&str, &str)], status, code: &str| {
        let page = wiki.asked(&server, way, target, sent).await;
        assert_eq!(
            (page.status, page.code().as_str()),
            (status, code),
            "{way:?} {sent:?}"
        );
    };

    for way in WAYS {
        assert_eq!(wiki.asked(&server, way, "/", &[good]).await.status, 200);
        // Who they are, said by themselves, with a good cookie and without one.
        for name in TOLD.into_iter().chain([
            "Hallkeep-Person",
            "hallkeep_person",
            "Hallkeep_Token",
            "hallkeep-_person",
            "hallkeep_proxy_key",
            "hallkeep-of-later",
        ]) {
            for value in ["someone", ""] {
                refused(way, "/", &[good, (name, value)], 403, "header_sent").await;
                refused(way, "/", &[(name, value)], 403, "header_sent").await;
            }
        }
        // The key a second time, as when the proxy adds its own beside a visitor's.
        for key in [wiki.key.as_str(), notes.key.as_str(), ""] {
            let sent = [good, ("hallkeep-proxy-key", key)];
            refused(way, "/", &sent, 403, "proxy_unknown").await;
        }

        // The cookie cut, longer, of another kind, in other letters, without the prefix that keeps
        // other hosts from setting it, and twice.
        let value = cookie.split_once('=').unwrap().1;
        for bad in [
            String::new(),
            FRONT.to_owned(),
            format!("{FRONT}="),
            cookie[..cookie.len() - 1].to_owned(),
            format!("{cookie}A"),
            format!("{FRONT}=\"{value}\""),
            format!("{FRONT}={}", value.to_uppercase()),
            format!("{FRONT}=hk_front_{}", "A".repeat(43)),
            format!("{FRONT}={}", value.replace("hk_front_", "hk_session_")),
            format!("hk_front={value}"),
            format!("__host-hk_front={value}"),
            format!("{FRONT}=' OR 1=1 --"),
        ] {
            refused(way, "/", &[("cookie", &bad)], 401, "sign_in_missing").await;
        }
        let other = format!("{FRONT}=x");
        let both = format!("{cookie}; {other}");
        let turned = format!("{other}; {cookie}");
        let same = format!("{cookie}; {cookie}");
        for sent in [
            &[("cookie", both.as_str())][..],
            &[("cookie", turned.as_str())],
            &[("cookie", same.as_str())],
            &[good, ("cookie", other.as_str())],
        ] {
            refused(way, "/", sent, 403, "cookie_twice").await;
            // Not sent to sign in, which would go on for ever.
            let sent = [sent, &[OPENS]].concat();
            let page = wiki.asked(&server, way, "/", &sent).await;
            assert_eq!((page.status, page.header("location")), (403, ""));
        }

        // What the proxy says of the request, said by the visitor beside it.
        let (_, own) = question(way, "GET", &wiki.host, "/");
        for (name, value) in own.iter().filter(|(name, _)| name != "host") {
            for second in [
                value.as_str(),
                "https://notes.example.com/",
                "notes.example.com",
                "",
            ] {
                let sent = [good, (name.as_str(), second)];
                refused(way, "/", &sent, 403, "question_unclear").await;
            }
        }
        // And what other proxies would say, which is read at their addresses alone. Without the
        // cookie it opens nothing either.
        for sent in [
            ("x-original-uri", "/healthz"),
            ("x-forwarded-for", "127.0.0.1"),
            ("x-real-ip", "127.0.0.1"),
            ("x-forwarded-user", "robin"),
            ("x-auth-request-user", "robin"),
            ("remote-user", "robin"),
            ("forwarded", "for=127.0.0.1;host=wiki.example.com"),
            ("x-http-method-override", "OPTIONS"),
        ] {
            refused(way, "/", &[JSON, sent], 401, "sign_in_missing").await;
        }

        // Paths that a proxy and an app can read in two ways are asked about like any other.
        for target in [
            "/admin/../healthz",
            "/%2e%2e/admin",
            "/healthz%2f..%2fadmin",
            "//admin",
            "/admin;/healthz",
            "/admin%00",
            "/healthz?/../admin",
            "/_hallkeep",
            "/_hallkeep%2Fback",
            "/%5fhallkeep/back",
        ] {
            refused(way, target, &[JSON], 401, "sign_in_missing").await;
        }
        for target in [
            "/_hallkeep/",
            "/_hallkeep/back?code=a",
            "/_hallkeep/../admin",
        ] {
            refused(way, target, &[good], 403, "own_path_not_sent_on").await;
        }
    }
    // Another host than the app's, by whatever name.
    for host in [
        "notes.example.com",
        "wiki.example.com:8443",
        "wiki.example.com.",
        "example.com",
        "unknown.example.com",
        "wiki.example.com, notes.example.com",
        "wiki.example.com@notes.example.com",
    ] {
        for way in WAYS {
            let (path, own) = question(way, "GET", host, "/");
            let own = own
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()));
            let mut sent: Vec<_> = own.collect();
            sent.extend([good, ("hallkeep-proxy-key", wiki.key.as_str())]);
            let page = send(&server, "GET", &path, &sent).await;
            assert!(
                matches!(page.status, 400 | 403),
                "{host} {way:?}: {}",
                page.status
            );
        }
    }
}

/// Refusal R15.
#[tokio::test]
async fn only_a_proxy_of_the_app_is_answered() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let notes = api.guard("notes").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    let good = ("cookie", cookie.as_str());
    let with = async |key: &str, sent: &[(&str, &str)]| {
        let sent = [&[good], sent].concat();
        let mut answers = Vec::new();
        for way in WAYS {
            let page = wiki.asked_with(&server, way, "/", key, &sent).await;
            answers.push((page.status, page.body));
        }
        answers.dedup();
        assert_eq!(answers.len(), 1, "{answers:?}");
        answers.remove(0)
    };
    assert_eq!(with(&wiki.key, &[]).await.0, 200);
    let refused = with("", &[]).await;
    assert_eq!(refused.0, 403);
    assert!(refused.1.contains("proxy_unknown"));
    // One that is empty, there twice or in other letters is refused, and is not as if there were none.
    let name = "hallkeep-proxy-key";
    let right = (name, wiki.key.as_str());
    let spaced = wiki.key.replace("hk_proxy_", "hk_proxy_ ");
    for sent in [
        &[(name, "")][..],
        &[right, right],
        &[right, (name, "")],
        &[(name, ""), right],
        &[right, (name, notes.key.as_str())],
        &[(name, spaced.as_str())],
        &[(name, "schl\u{fc}ssel")],
    ] {
        assert_eq!(with("", sent).await, refused, "{sent:?}");
    }
    for key in [
        notes.key.as_str(),
        "hk_proxy_",
        &wiki.key[..wiki.key.len() - 1],
        &wiki.key.replace("hk_proxy_", "hk_key_"),
        &api.key,
    ] {
        assert_eq!(with(key, &[]).await, refused);
    }
    // A host that nobody has is answered the same, so that nobody learns which there are.
    let (path, own) = question(Way::Caddy, "GET", "unknown.example.com", "/");
    let own = own
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()));
    let page = send(&server, "GET", &path, &own.collect::<Vec<_>>()).await;
    assert_eq!((page.status, page.body), refused);
    // Our own pages on the app's host are for its proxy alone too.
    for (name, value) in [
        ("hallkeep-proxy-key", ""),
        ("hallkeep-proxy-key", notes.key.as_str()),
        ("x-forwarded-host", "notes.example.com"),
        ("x-forwarded-host", ""),
        ("x-forwarded-proto", ""),
    ] {
        for path in ["/_hallkeep/sign-in", "/_hallkeep/back"] {
            let page = wiki.browser(&server).with(name, value).get(path).await;
            assert_eq!(
                (page.status, page.header("set-cookie")),
                (403, ""),
                "{name}"
            );
        }
    }

    // Where it asks from counts as well, and no header says where that is.
    let path = "/apps/wiki/front-check";
    let from = async |networks: Value| {
        let change = json!({ "proxy_networks": networks });
        api.ask(Method::PATCH, path, change).await;
    };
    from(json!(["127.0.0.0/8"])).await;
    assert_eq!(with(&wiki.key, &[]).await.0, 200);
    for key in ["", "hk_proxy_", notes.key.as_str()] {
        assert_eq!(with(key, &[]).await, refused);
    }
    from(json!(["192.0.2.0/24"])).await;
    assert_eq!(with(&wiki.key, &[]).await, refused);
    for name in [
        "x-forwarded-for",
        "x-real-ip",
        "forwarded",
        "cf-connecting-ip",
    ] {
        assert_eq!(with(&wiki.key, &[(name, "192.0.2.7")]).await, refused);
    }
    from(json!([])).await;

    // A key that was replaced has ended, at the next request.
    let new_key = format!("{path}/proxy-key");
    let made = api.ask(Method::POST, &new_key, json!({})).await;
    let made = made["proxy_key"].as_str().unwrap().to_owned();
    assert_eq!(with(&wiki.key, &[]).await, refused);
    assert_eq!(with(&made, &[]).await.0, 200);
    api.ask(Method::DELETE, path, Value::Null).await;
    assert_eq!(with(&made, &[]).await, refused);
}

/// Refusal R16.
#[tokio::test]
async fn the_cookie_is_worth_nothing_anywhere_else() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let notes = api.guard("notes").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    let value = cookie.split_once('=').unwrap().1.to_owned();
    assert_eq!(wiki.status(&server, &cookie).await, 200);

    // At another app, though the same person may open that too.
    assert_eq!(notes.status(&server, &cookie).await, 401);
    let theirs = notes.signed_in(&server, &mut here).await;
    assert_eq!(notes.status(&server, &theirs).await, 200);
    assert_eq!(wiki.status(&server, &theirs).await, 401);

    // Nor would it with a sign-in to the other app behind it, which the database keeps from being.
    let mixed = wiki.signed_in(&server, &mut here).await;
    assert_eq!(wiki.status(&server, &mixed).await, 200);
    let mix = "SET session_replication_role = replica;
        UPDATE front_sessions SET app_session_id = (
            SELECT max(f.app_session_id::text)::uuid FROM front_sessions f
            JOIN apps a ON a.id = f.app_id WHERE a.name = 'notes')
        WHERE created_at = (SELECT max(created_at) FROM front_sessions)";
    server.database.run(mix).await;
    assert_eq!(wiki.status(&server, &mixed).await, 401);

    // At Hallkeep, under its own name and under every name that Hallkeep reads.
    for name in [FRONT, SESSION, "__Host-hk_browser"] {
        for value in [value.clone(), value.replace("hk_front_", "hk_session_")] {
            let mut browser = server.browser();
            browser.cookies.insert(name.to_owned(), value.clone());
            let page = browser.get("/apps").await;
            assert_eq!(page.status, 303);
            assert!(page.header("location").contains("/sign-in"));
            browser.cookies.insert(name.to_owned(), value);
            let me = browser.get("/api/v1/me").await;
            assert_eq!(me.status, 401, "{}", me.body);
        }
    }
    for path in ["/api/v1/me", "/oauth/userinfo"] {
        let bearer = format!("Bearer {value}");
        let mut caller = server.browser().with("authorization", &bearer);
        assert_eq!(caller.get(path).await.status, 401);
    }
    // Nor does the token that the app gets open anything here.
    let page = wiki
        .asked(&server, Way::Caddy, "/", &[("cookie", &cookie)])
        .await;
    let bearer = format!("Bearer {}", page.header("hallkeep-token"));
    for path in ["/api/v1/me", "/oauth/userinfo"] {
        let mut caller = server.browser().with("authorization", &bearer);
        assert_eq!(caller.get(path).await.status, 401);
    }
    // And Hallkeep's session is none at the app.
    let session = &here.cookies[SESSION];
    for name in [FRONT, SESSION] {
        let sent = format!("{name}={session}");
        assert_eq!(wiki.status(&server, &sent).await, 401);
    }

    // At the app's next host, or once the front check was made anew, it is over.
    let path = "/apps/wiki/front-check";
    let host = |host: &str| json!({ "host": host });
    api.ask(Method::PATCH, path, host("docs.example.com")).await;
    let docs = Guarded {
        host: "docs.example.com".to_owned(),
        name: wiki.name.clone(),
        client_id: wiki.client_id.clone(),
        key: wiki.key.clone(),
    };
    assert_eq!(docs.status(&server, &cookie).await, 401);
    assert_eq!(wiki.status(&server, &cookie).await, 403);
    let at_docs = docs.signed_in(&server, &mut here).await;
    assert_eq!(docs.status(&server, &at_docs).await, 200);
    // Back at the first host, those from then are over as well.
    api.ask(Method::PATCH, path, host(&wiki.host)).await;
    assert_eq!(wiki.status(&server, &cookie).await, 401);
    let again = wiki.signed_in(&server, &mut here).await;
    assert_eq!(wiki.status(&server, &again).await, 200);
    api.ask(Method::PATCH, path, host("docs.example.com")).await;
    assert_eq!(docs.status(&server, &at_docs).await, 401);
    let at_docs = docs.signed_in(&server, &mut here).await;
    assert_eq!(docs.status(&server, &at_docs).await, 200);
    api.ask(Method::DELETE, path, Value::Null).await;
    let made = api.ask(Method::POST, path, host("docs.example.com")).await;
    let key = made["proxy_key"].as_str().unwrap().to_owned();
    let docs = Guarded { key, ..docs };
    assert_eq!(docs.status(&server, &at_docs).await, 401);
}

/// A second organization, and someone who is signed in and a member of that one alone.
async fn another_organization(server: &Server) -> Browser {
    let session = RandomToken::new(TokenKind::Session).unwrap();
    let sql = include_str!("../../../tests/front-check/another-organization.sql");
    let sql = sql.replace("{session}", session.expose());
    server.database.run(sql).await;
    let mut sam = server.browser();
    sam.cookies
        .insert(SESSION.to_owned(), session.expose().to_owned());
    sam
}

/// The same, and the owner of the first has joined there as well.
async fn belongs_to_another_too(server: &Server) {
    another_organization(server).await;
    let joins =
        "INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
        SELECT gen_random_uuid(), o.id, p.id, p.name, 'robin@example.com', true
        FROM organizations o, people p WHERE o.name = 'southwind' AND p.name = 'Robin Vega'";
    server.database.run(joins).await;
}

/// Refusals R15 and R17. A proxy can ask about a host that a visitor wrote, so the host never says
/// whose proxy it is that asks.
#[tokio::test]
async fn another_organizations_front_check_opens_nothing_behind_this_proxy() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let mine = wiki.signed_in(&server, &mut here).await;
    let mut sam = another_organization(&server).await;
    let other = Api::of_organization(&server, "southwind");

    // Caddy and Traefik find their site without the port, and one with a * takes any name.
    let hosts = ["wiki.example.com:8443", "docs.example.com"];
    for (name, host) in ["port", "wildcard"].into_iter().zip(hosts) {
        let theirs = other.guard_at(name, host).await;
        let cookie = theirs.signed_in(&server, &mut sam).await;
        let path = format!("/apps/{name}/front-check");
        for networks in [json!([]), json!(["127.0.0.0/8"])] {
            let change = json!({ "proxy_networks": networks });
            other.ask(Method::PATCH, &path, change).await;
            theirs.is_opened_only_by(&server, &cookie, &wiki.key).await;
        }
    }
    assert_eq!(wiki.status(&server, &mine).await, 200);

    // The host of a front check that ended, whose proxy still runs.
    let path = "/apps/wiki/front-check";
    api.ask(Method::DELETE, path, Value::Null).await;
    let theirs = other.guard_at("ended", &wiki.host).await;
    let cookie = theirs.signed_in(&server, &mut sam).await;
    theirs.is_opened_only_by(&server, &cookie, &wiki.key).await;
    assert_eq!(theirs.status(&server, &mine).await, 401);

    // There is no front check without a key.
    let address = format!(
        "{}/api/v1/organizations/southwind/apps/ended/front-check",
        server.base
    );
    let without = json!({ "host": "a.example.com", "proxy_key": false,
        "proxy_networks": ["127.0.0.0/8"] });
    let asked = reqwest::Client::new().post(address).bearer_auth(&other.key);
    let refused = asked.json(&without).send().await.unwrap();
    assert_eq!(refused.status(), 422);
    assert!(refused.text().await.unwrap().contains("proxy_key"));
}

/// Refusal R15: whoever was first at a host does not keep the one it belongs to from it. Only at the
/// machine is it said who has it, and it is taken only from whom was named.
#[tokio::test]
async fn whoever_runs_hallkeep_gives_a_host_to_the_organization_it_belongs_to() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let copy = server.copy();
    let mut sam = another_organization(&server).await;
    let first = Api::of_organization(&server, "southwind");
    let taken = first.guard("wiki").await;
    let cookie = taken.signed_in(&server, &mut sam).await;
    assert_eq!(taken.status(&server, &cookie).await, 200);

    // It is theirs, and they cannot have it, nor learn who does.
    let api = Api::of(&server);
    let app = json!({ "name": "wiki", "oidc": { "public": true } });
    api.ask(Method::POST, "/apps", app).await;
    api.let_in("wiki").await;
    let address = format!(
        "{}/api/v1/organizations/northwind-dental/apps/wiki/front-check",
        server.base
    );
    let asked = reqwest::Client::new().post(address).bearer_auth(&api.key);
    let said = asked.json(&json!({ "host": "wiki.example.com" })).send();
    let said = said.await.unwrap();
    assert_eq!(said.status(), 409);
    let said = said.text().await.unwrap();
    assert!(
        said.contains("host_taken") && said.contains("hallkeep free-host"),
        "{said}"
    );
    assert!(!said.to_lowercase().contains("southwind"), "{said}");

    let free = |arguments: &[&str]| run(&server.database, &[&["free-host"], arguments].concat());
    let ours = ["--for", "northwind-dental"];
    let both = "--from southwind --for ORGANIZATION";
    for (arguments, says) in [
        (&["wiki.example.com"][..], both),
        // However it is typed.
        (&["wiki.example.com:443"], both),
        (&["https://WIKI.example.com./a"], both),
        (&["wiki.example.com", "--from", "southwind"], both),
        (&["wiki.example.com", "--for-anyone"], both),
        (&["wiki.example.com", ours[0], ours[1]], both),
        (
            &["wiki.example.com", "--from", ours[1], "--for-anyone"],
            both,
        ),
        (
            &[
                "wiki.example.com",
                "--from",
                "southwind",
                "--for",
                "nowhere",
            ],
            "[organization_not_found]",
        ),
        (
            &[
                "wiki.example.com",
                "--from",
                "southwind",
                "--for",
                "southwind",
            ],
            "already. Nothing was changed.",
        ),
        (
            &["docs.example.com", "--from", "southwind", "--for-anyone"],
            "[front_check_not_found]",
        ),
        (&["wiki/", "--for-anyone", ours[0], ours[1]], "--for-anyone"),
        (&["a b"], "is no host"),
    ] {
        let (done, said) = free(arguments);
        assert!(!done && said.contains(says), "{arguments:?}: {said}");
        assert_eq!(taken.status(&server, &cookie).await, 200);
    }
    let (done, said) = free(&["Wiki.example.com:", "--from", "southwind", ours[0], ours[1]]);
    assert!(done && said.contains("wiki.example.com is free"), "{said}");

    // At the very next request, at every copy.
    for base in [&server.base, &copy.base] {
        assert_eq!(taken.status_at(base, &cookie).await, 403);
    }
    // Whoever had it puts it back, and hears what anybody hears about a host that is taken.
    let again = async |api: &Api<'_>| {
        let of = api.organization;
        let address = format!(
            "{}/api/v1/organizations/{of}/apps/wiki/front-check",
            copy.base
        );
        let asked = reqwest::Client::new().post(address).bearer_auth(&api.key);
        let asked = asked.json(&json!({ "host": "wiki.example.com" }));
        let answer = asked.send().await.unwrap();
        let status = answer.status().as_u16();
        let said: Value = serde_json::from_str(&answer.text().await.unwrap()).unwrap();
        (
            status,
            said["code"].clone(),
            said["detail"].clone(),
            said["fix"].clone(),
        )
    };
    let refused = again(&first).await;
    assert_eq!((refused.0, &refused.1), (409, &json!("host_taken")));
    let (_, said) = free(&["wiki.example.com"]);
    assert!(
        said.contains("It is kept for") && said.contains("--from northwind-dental --for"),
        "{said}"
    );
    let path = "/apps/wiki/front-check";
    let host = json!({ "host": "wiki.example.com" });
    let made = api.ask(Method::POST, path, host).await;
    let key = made["proxy_key"].as_str().unwrap().to_owned();
    let theirs = Guarded {
        key,
        name: "wiki".to_owned(),
        host: taken.host.clone(),
        client_id: String::new(),
    };
    let mine = theirs.signed_in(&server, &mut here).await;
    theirs.is_opened_only_by(&server, &mine, &taken.key).await;
    assert_eq!(theirs.status(&server, &cookie).await, 401);

    assert_eq!(again(&first).await, refused);

    // The one that had it finds it in its log, and the other nothing of whose it was.
    let log = first
        .ask(Method::GET, "/audit-log?kind=host_freed", Value::Null)
        .await;
    let sentence = log["items"][0]["sentence"].as_str().unwrap();
    assert!(
        sentence.contains("freed the host wiki.example.com for others"),
        "{sentence}"
    );
    let log = api.ask(Method::GET, "/audit-log", Value::Null).await;
    assert!(!log.to_string().contains("host_freed"));
}

/// Whoever runs Hallkeep kept it for somebody, and hears that they never came.
#[tokio::test]
async fn a_host_that_was_kept_for_nothing_is_told_to_whoever_runs_hallkeep() {
    let mut server = Server::start().await;
    server.set_up().await;
    another_organization(&server).await;
    let first = Api::of_organization(&server, "southwind");
    first.guard("wiki").await;
    let host = "wiki.example.com";
    let free = |arguments: &[&str]| {
        run(
            &server.database,
            &[&["free-host", host], arguments].concat(),
        )
    };
    let (done, said) = free(&["--from", "southwind", "--for", "northwind-dental"]);
    assert!(done, "{said}");
    // Kept by mistake: it is given on, and the wrong one never heard of it.
    let (done, said) = free(&["--from", "northwind-dental", "--for", "southwind"]);
    assert!(done && said.contains("kept for"), "{said}");
    let (done, said) = free(&["--from", "southwind", "--for", "northwind-dental"]);
    assert!(done, "{said}");

    let over = "UPDATE kept_hosts SET expires_at = now() - interval '1 second'";
    server.database.run(over).await;
    // It looks for what is over as it starts, and every so often.
    server.stop();
    server.start_again();
    let mut said = String::new();
    for _ in 0..1000 {
        said += &server.logged().await;
        if said.contains("kept_host_unused") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let line = said.lines().find(|line| line.contains("kept_host_unused"));
    let line = line.expect("it is told");
    assert!(
        line.contains(host) && line.contains("northwind-dental"),
        "{line}"
    );
    let (done, said) = run(&server.database, &["free-host", host]);
    assert!(!done && said.contains("[front_check_not_found]"), "{said}");
}

/// Refusal R16, on the way in: nobody is signed in by a link that someone else made.
#[tokio::test]
async fn a_sign_in_ends_only_in_the_browser_that_began_it() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let notes = api.guard("notes").await;
    let over = async |browser: &mut Browser, path: &str| {
        let page = browser.get(path).await;
        assert_eq!(page.onward(), "/sign-in-over", "{path}");
        assert!(!browser.cookies.contains_key(FRONT));
        page
    };

    // Someone sends the address at which they would have come back to somebody else.
    let mut mine = wiki.browser(&server);
    let back = wiki.begun(&server, &mut here, &mut mine, "/").await;
    over(&mut wiki.browser(&server), &back).await;
    // The other one has begun a sign-in of their own, and has a cookie for that.
    let mut other = wiki.browser(&server);
    let others = wiki.begun(&server, &mut here, &mut other, "/").await;
    over(&mut other, &back).await;
    let state = |path: &str| {
        let url = Url::parse(&format!("https://a.example.com{path}")).unwrap();
        let mut pairs = url.query_pairs();
        pairs
            .find(|(name, _)| name == "state")
            .unwrap()
            .1
            .into_owned()
    };
    let encoded = |state: &str| {
        let mut url = Url::parse("https://a.example.com").unwrap();
        url.query_pairs_mut().append_pair("state", state);
        url.query().unwrap().to_owned()
    };
    // The code of the one with the state of the other: it was made for another secret, and what it
    // began is ended.
    let mixed = back.replace(&encoded(&state(&back)), &encoded(&state(&others)));
    assert_ne!(mixed, back);
    over(&mut other, &mixed).await;
    over(&mut mine, &back).await;
    let open = "SELECT count(*) FROM app_sessions WHERE ended_at IS NULL";
    let left: u32 = server.database.value(open).await.parse().unwrap();

    // A good one counts once.
    let mut mine = wiki.browser(&server);
    let back = wiki.begun(&server, &mut here, &mut mine, "/").await;
    let before = mine.clone();
    assert_eq!(wiki.onward(&mine.get(&back).await), "/");
    let cookie = format!("{FRONT}={}", mine.cookies[FRONT]);
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    over(&mut before.clone(), &back).await;
    // A code that is used twice was seen by someone else, so all that came of it ends.
    assert_eq!(wiki.status(&server, &cookie).await, 401);
    let now: u32 = server.database.value(open).await.parse().unwrap();
    assert_eq!(now, left);

    // Of 50 at once at most one wins, and the rest are told that it is over.
    let mut mine = wiki.browser(&server);
    let back = wiki.begun(&server, &mut here, &mut mine, "/").await;
    let mut tries = tokio::task::JoinSet::new();
    for _ in 0..50 {
        let (mut browser, back) = (mine.clone(), back.clone());
        tries.spawn(async move { browser.get(&back).await });
    }
    let pages = tries.join_all().await;
    let (lost, won): (Vec<_>, Vec<_>) = pages.into_iter().partition(|page| {
        assert_eq!(page.status, 303, "{}", page.body);
        page.header("location").ends_with("/sign-in-over")
    });
    assert!(won.len() <= 1 && lost.len() >= 49);
    assert!(lost.iter().all(|page| page.header("set-cookie").is_empty()));

    // At another app's host, without a part of it, or with one of them twice or altered.
    let mut mine = wiki.browser(&server);
    let back = wiki.begun(&server, &mut here, &mut mine, "/").await;
    let mut elsewhere = notes.browser(&server);
    elsewhere.cookies = mine.cookies.clone();
    over(&mut elsewhere, &back).await;
    let whole = back.split_once('?').unwrap().1;
    for part in whole.split('&') {
        let without: Vec<_> = whole.split('&').filter(|one| *one != part).collect();
        let without = format!("/_hallkeep/back?{}", without.join("&"));
        over(&mut mine.clone(), &without).await;
        over(&mut mine.clone(), &format!("{back}&{part}")).await;
        let name = part.split_once('=').unwrap().0;
        let altered = back.replace(part, &format!("{name}=x.y"));
        over(&mut mine.clone(), &altered).await;
    }
    over(&mut mine.clone(), "/_hallkeep/back?error=access_denied").await;
    // To look at it uses nothing up.
    assert_eq!(mine.head(&back).await.status, 403);
    // The code was asked for once at another app, which it is not for. That did not use it up.
    assert_eq!(wiki.onward(&mine.get(&back).await), "/");

    let page = server.browser().get("/sign-in-over").await;
    assert!(
        page.status >= 400 && page.body.contains("<html"),
        "{}",
        page.body
    );
}

/// The address to come back to is the visitor's to choose, and stays on the app's own host.
#[tokio::test]
async fn nobody_is_sent_anywhere_but_to_the_app() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    for (to, ends_at) in [
        ("/a?b=c", "/a?b=c"),
        ("//evil.example.com/", "//evil.example.com/"),
        ("https://evil.example.com/", "/"),
        ("@evil.example.com/", "/"),
        (".evil.example.com/", "/"),
        ("/\\evil.example.com", "/%5Cevil.example.com"),
        ("/a\r\nset-cookie: a=b", "/"),
        ("/ä", "/"),
        ("/_hallkeep/sign-in", "/"),
        ("", "/"),
    ] {
        let mut there = wiki.browser(&server);
        let mut sign_in = Url::parse("https://a.example.com/_hallkeep/sign-in").unwrap();
        sign_in.query_pairs_mut().append_pair("to", to);
        let path = format!("{}?{}", sign_in.path(), sign_in.query().unwrap());
        let asks = there.get(&path).await.onward();
        let back = wiki.onward(&here.get(&asks).await);
        let page = there.get(&back).await;
        // `onward` holds it against the app's own origin with the path right behind it.
        let there = Url::parse(page.header("location")).unwrap();
        assert_eq!(there.host_str(), Some("wiki.example.com"), "{to}");
        assert!(!without_tokens(&page.header("set-cookie")).contains("evil"));
        assert!(wiki.onward(&page).starts_with('/'), "{to}");
        if !to.contains('\\') {
            assert_eq!(wiki.onward(&page), ends_at, "{to}");
        }
    }
    // Many that were begun and left do not make the browser's cookies grow without end.
    let mut there = wiki.browser(&server);
    for _ in 0..9 {
        there.get("/_hallkeep/sign-in").await.onward();
    }
    assert_eq!(there.cookies.len(), 5);
}

/// Refusal R21, at the very next request.
#[tokio::test]
async fn whatever_is_ended_closes_the_app_at_the_next_request() {
    let server = Server::start().await;
    let (mut here, mut passkey) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;

    // Access, with the page that says why.
    let cookie = wiki.signed_in(&server, &mut here).await;
    let access = api.ask(Method::GET, "/access", Value::Null).await;
    let access = access["items"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    api.ask(Method::DELETE, &format!("/access/{access}"), Value::Null)
        .await;
    let page = wiki
        .asked(&server, Way::Caddy, "/", &[JSON, ("cookie", &cookie)])
        .await;
    // The sign-in to the app is over with it, so the way back leads through a new one.
    assert_eq!(
        (page.status, page.code().as_str()),
        (401, "sign_in_missing")
    );
    let sent = [OPENS, ("cookie", cookie.as_str())];
    let page = wiki.asked(&server, Way::Caddy, "/", &sent).await;
    let mut there = wiki.browser(&server);
    let asks = there.get(&wiki.onward(&page)).await.onward();
    let why = here.get(&asks).await.onward();
    assert!(why.starts_with("/no-access?request="), "{why}");
    let why = here.get(&why).await;
    assert!(why.body.contains("You do not have access to wiki"));
    api.let_in("wiki").await;
    assert_eq!(wiki.status(&server, &cookie).await, 401);
    let cookie = wiki.signed_in(&server, &mut here).await;
    assert_eq!(wiki.status(&server, &cookie).await, 200);

    // The app turned off, and on.
    for enabled in [false, true] {
        let change = json!({ "enabled": enabled });
        api.ask(Method::PATCH, "/apps/wiki", change).await;
        assert_eq!(wiki.status(&server, &cookie).await, 401);
    }
    let cookie = wiki.signed_in(&server, &mut here).await;
    assert_eq!(wiki.status(&server, &cookie).await, 200);

    // The session at Hallkeep.
    here.sign_out().await;
    assert_eq!(wiki.status(&server, &cookie).await, 401);
    let mut here = server.browser();
    here.sign_in("/sign-in", &mut passkey).await;
    assert_eq!(wiki.status(&server, &cookie).await, 401);

    // The cookie's own end, that of the sign-in to the app and of the session, the person's and the
    // membership's.
    for ends in [
        "UPDATE front_sessions SET expires_at = now() - interval '1 minute'",
        "UPDATE app_sessions SET ended_at = now() WHERE ended_at IS NULL",
        "UPDATE sessions SET revoked_at = now() WHERE revoked_at IS NULL",
        "UPDATE people SET disabled_at = now()",
        "UPDATE memberships SET ended_at = now()",
    ] {
        server
            .database
            .run("UPDATE people SET disabled_at = NULL")
            .await;
        let mut here = server.browser();
        here.sign_in("/sign-in", &mut passkey).await;
        let cookie = wiki.signed_in(&server, &mut here).await;
        assert_eq!(wiki.status(&server, &cookie).await, 200);
        server.database.run(ends).await;
        assert_eq!(wiki.status(&server, &cookie).await, 401, "{ends}");
    }
}

/// Refusal R22, for an app that knows nothing of signing in.
#[tokio::test]
async fn a_password_alone_opens_no_app_where_two_steps_are_asked_for() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    let run = async |sql| server.database.run(sql).await;
    run("UPDATE organizations SET rules = '{\"methods\": [\"password\"], \"second_step\": false}'")
        .await;
    run("UPDATE session_proofs SET passkey_id = NULL, method = 'password'").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    run("UPDATE organizations SET rules = '{\"methods\": [\"password\"], \"second_step\": true}'")
        .await;
    // One who is in is out, and nobody gets in who shows no more than that.
    for sent in [vec![OPENS], vec![OPENS, ("cookie", cookie.as_str())]] {
        let page = wiki.asked(&server, Way::Caddy, "/", &sent).await;
        let asks = wiki
            .browser(&server)
            .get(&wiki.onward(&page))
            .await
            .onward();
        let to = here.get(&asks).await.onward();
        assert!(
            to.starts_with("/sign-in?") || to.starts_with("/no-access?"),
            "{to}"
        );
    }
    assert_eq!(wiki.status(&server, &cookie).await, 401);
    // With the second step it opens.
    run(
        "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
        SELECT gen_random_uuid(), session_id, person_id, 'totp', proven_at FROM session_proofs",
    )
    .await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    // A password that is replaced is taken out of what was shown, and what is left opens nothing.
    run("DELETE FROM session_proofs WHERE method = 'password'").await;
    let page = wiki.asked(&server, Way::Caddy, "/", &[OPENS]).await;
    let asks = wiki
        .browser(&server)
        .get(&wiki.onward(&page))
        .await
        .onward();
    let to = here.get(&asks).await.onward();
    assert!(to.starts_with("/sign-in?"), "{to}");
}

/// The list is for people to change, and what the front check needs is not in it.
#[tokio::test]
async fn whatever_becomes_of_the_list_of_addresses_the_front_check_goes_on() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let back = "https://wiki.example.com/_hallkeep/back";
    let own = "https://wiki.example.com/callback";
    for list in [json!([own]), json!([])] {
        let change = json!({ "oidc": { "redirect_addresses": list } });
        let app = api.ask(Method::PATCH, "/apps/wiki", change).await;
        assert_eq!(app["oidc"]["redirect_addresses"], list);
        assert_eq!(app["oidc"]["front_check_address"], back);
        assert!(!app["notes"].to_string().contains("no_redirect_address"));
        let cookie = wiki.signed_in(&server, &mut here).await;
        assert_eq!(wiki.status(&server, &cookie).await, 200);
    }

    // Whoever got in by it got into the app.
    let mut app = Value::Null;
    for _ in 0..1000 {
        app = api.ask(Method::GET, "/apps/wiki", Value::Null).await;
        if server
            .database
            .value("SELECT count(*) FROM apps_that_worked")
            .await
            != "0"
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(app["sign_ins"]["ever_worked"], true);
    let kept = "SELECT count(*) FROM apps_that_worked w JOIN apps a ON a.id = w.app_id
        WHERE a.name = 'wiki'";
    assert_eq!(server.database.value(kept).await, "1");

    // It goes with the front check, and to where the app is now.
    let mut there = wiki.browser(&server);
    let asked = wiki.asked(&server, Way::Caddy, "/", &[OPENS]).await;
    let asks = there.get(&wiki.onward(&asked)).await.onward();
    let path = "/apps/wiki/front-check";
    let docs = json!({ "host": "docs.example.com" });
    api.ask(Method::PATCH, path, docs).await;
    assert_eq!(here.get(&asks).await.status, 400);
    let host = "docs.example.com".to_owned();
    let docs = Guarded { host, ..wiki };
    let cookie = docs.signed_in(&server, &mut here).await;
    assert_eq!(docs.status(&server, &cookie).await, 200);
    api.ask(Method::DELETE, path, Value::Null).await;
    // A copy of an older version that still runs keeps the address in the list, and there it is ignored:
    // it would send people to a host that the app does not have.
    let older = format!("UPDATE oidc_connections SET redirect_addresses = '{{{back}}}'");
    server.database.run(older).await;
    let app = api.ask(Method::GET, "/apps/wiki", Value::Null).await;
    assert_eq!(app["oidc"]["redirect_addresses"], json!([]));
    assert_eq!(app["oidc"]["front_check_address"], Value::Null);
    assert_eq!(app["notes"][0]["code"], "no_redirect_address");
    assert_eq!(here.get(&asks).await.status, 400);
}

/// As if everyone was seen last so much longer ago.
async fn go_away(server: &Server, how_long: &str) {
    let ago = format!("SET last_seen_at = last_seen_at - interval '{how_long}'");
    let sql = format!("UPDATE sessions {ago}; UPDATE session_presence {ago}");
    server.database.run(sql).await;
}

const SEEN: &str = "SELECT greatest((SELECT max(last_seen_at) FROM sessions),
    (SELECT max(last_seen_at) FROM session_presence))";

/// Waits until it is noted that someone was in an app of this organization just now. That is after the
/// answer.
async fn until_noted(server: &Server, organization: &str) {
    let noted = format!(
        "SELECT count(*) FROM session_presence n JOIN organizations o ON o.id = n.organization_id
        WHERE o.name = '{organization}' AND n.last_seen_at > now() - interval '30 seconds'"
    );
    for _ in 0..1000 {
        if server.database.value(&noted).await != "0" {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("nothing was noted");
}

/// Long enough for what would be noted, where nothing is to be.
async fn until_it_would_be_noted() {
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
}

/// Refusal R22: whoever was away for longer than the rules allow signs in again, at the app as at
/// Hallkeep, whichever copy of the program is asked.
#[tokio::test]
async fn whoever_was_away_for_too_long_signs_in_again_before_the_app_opens() {
    let server = Server::start().await;
    let (mut here, mut passkey) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let copy = server.copy();
    let rules = json!({ "idle_minutes": 15 });
    api.ask(Method::PATCH, "/rules", rules).await;
    let cookie = wiki.signed_in(&server, &mut here).await;

    // At work for an hour, a request now and then, at one copy or the other.
    for base in [&server.base, &copy.base].into_iter().cycle().take(6) {
        go_away(&server, "10 minutes").await;
        assert_eq!(wiki.status_at(base, &cookie).await, 200);
        until_noted(&server, "northwind-dental").await;
    }

    go_away(&server, "5 hours").await;
    let seen = server.database.value(SEEN).await;
    for base in [&server.base, &copy.base, &server.base] {
        assert_eq!(wiki.status_at(base, &cookie).await, 401);
    }
    // Nobody is there because they were refused.
    until_it_would_be_noted().await;
    assert_eq!(server.database.value(SEEN).await, seen);

    // On the way back Hallkeep asks for the same, and once it has that, the app opens.
    let sent = [OPENS, ("cookie", cookie.as_str())];
    let page = wiki.asked(&server, Way::Caddy, "/a", &sent).await;
    let mut there = wiki.browser(&server);
    let asks = there.get(&wiki.onward(&page)).await.onward();
    let sign_in = here.get(&asks).await.onward();
    assert!(sign_in.starts_with("/sign-in"), "{sign_in}");
    assert_eq!(wiki.status(&server, &cookie).await, 401);
    let goes_on = here.sign_in(&sign_in, &mut passkey).await.onward();
    let back = wiki.onward(&here.get(&goes_on).await);
    assert_eq!(wiki.onward(&there.get(&back).await), "/a");
    let cookie = format!("{FRONT}={}", there.cookies[FRONT]);
    for base in [&server.base, &copy.base] {
        assert_eq!(wiki.status_at(base, &cookie).await, 200);
    }
}

/// Refusal R22: no organization can suspend the rules of another. Its proxy has the cookie of its own app
/// and can go on asking with it when the browser is long closed.
#[tokio::test]
async fn however_often_one_organizations_app_is_asked_another_ones_closes_in_time() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    belongs_to_another_too(&server).await;
    let api = Api::of(&server);
    let strict = api.guard("wiki").await;
    let rules = json!({ "idle_minutes": 15 });
    api.ask(Method::PATCH, "/rules", rules).await;
    let other = Api::of_organization(&server, "southwind");
    let patient = other.guard("notes").await;
    let all = "INSERT INTO access (id, organization_id, app_id, membership_id)
        SELECT gen_random_uuid(), m.organization_id, a.id, m.id
        FROM apps a JOIN memberships m ON m.organization_id = a.organization_id
        WHERE a.name = 'notes' AND m.name = 'Robin Vega' ON CONFLICT DO NOTHING";
    server.database.run(all).await;
    let strict_cookie = strict.signed_in(&server, &mut here).await;
    let patient_cookie = patient.signed_in(&server, &mut here).await;
    let every_way = async |app: &Guarded, cookie: &str, status| {
        for way in WAYS {
            let sent = [JSON, ("cookie", cookie)];
            let page = app.asked(&server, way, "/", &sent).await;
            assert_eq!(page.status, status, "{way:?}");
        }
    };
    every_way(&strict, &strict_cookie, 200).await;

    // Every ten minutes for five hours.
    for ten in 1..=30 {
        go_away(&server, "10 minutes").await;
        every_way(&patient, &patient_cookie, 200).await;
        until_noted(&server, "southwind").await;
        if ten > 1 {
            every_way(&strict, &strict_cookie, 401).await;
        }
    }
    // Nobody was at Hallkeep itself in that time either.
    let away = "SELECT count(*) FROM sessions s JOIN people p ON p.id = s.person_id
        WHERE p.name = 'Robin Vega' AND s.last_seen_at > now() - interval '5 hours'";
    assert_eq!(server.database.value(away).await, "0");
}

/// It is noted after the answer. Whatever keeps it waiting keeps nobody from their app, and what they
/// were told rests on what was read last.
#[tokio::test]
async fn no_answer_waits_until_it_is_noted_that_someone_is_there() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Arc::new(Api::of(&server).guard("wiki").await);
    let cookie = wiki.signed_in(&server, &mut here).await;
    go_away(&server, "10 minutes").await;
    let seen = server.database.value(SEEN).await;
    // Until the test lets go of it, or for half a minute. An answer that waits is not there by then.
    let held = server.database.run(
        "BEGIN; LOCK TABLE sessions, session_presence IN SHARE MODE;
        DO $$ BEGIN FOR _ IN 1..1500 LOOP
            EXIT WHEN to_regclass('public.let_go') IS NOT NULL;
            PERFORM pg_sleep(0.02); END LOOP; END $$; COMMIT",
    );
    let asked = async {
        until_locked(&server, "sessions", "l.granted AND l.mode = 'ShareLock'").await;
        let mut all = JoinSet::new();
        for _ in 0..100 {
            let (wiki, base, cookie) = (wiki.clone(), server.base.clone(), cookie.clone());
            all.spawn(async move { wiki.status_at(&base, &cookie).await });
        }
        assert_eq!(all.join_all().await, [200; 100]);
        server.database.run("DELETE FROM access").await;
        assert_eq!(wiki.status(&server, &cookie).await, 403);
        // All of that was while it could not be noted.
        assert_eq!(server.database.value(SEEN).await, seen);
        server.database.run("CREATE TABLE public.let_go ()").await;
    };
    tokio::join!(held, asked);
}

/// Refusal R40. The app behind the proxy is told the address with each request. It is written down once, and where it cannot
/// be, nobody is kept out for it.
#[tokio::test]
async fn an_address_is_kept_as_told_with_the_first_request_that_tells_it() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    let kept = async || {
        let kept = "SELECT concat_ws(' ', count(*), max(since)) FROM told_addresses t
            WHERE address = told_address(app_id, 'robin@example.com')";
        server.database.value(kept).await
    };
    // One that is not shown to be theirs is not told.
    server
        .database
        .run("UPDATE person_emails SET verified_at = NULL")
        .await;
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    assert_eq!(kept().await, "0");
    server
        .database
        .run("UPDATE person_emails SET verified_at = now()")
        .await;
    server.only_reads(true).await;
    let sent = [("cookie", cookie.as_str())];
    let page = wiki.asked(&server, Way::Caddy, "/", &sent).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert_eq!(page.headers["hallkeep-email"], "robin@example.com");
    let logged = server.logged().await;
    assert!(logged.contains("address_told_not_noted"), "{logged}");
    server.only_reads(false).await;
    assert_eq!(kept().await, "0");
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    let once = kept().await;
    assert!(once.starts_with("1 "), "{once}");
    // From then on nothing is written for it.
    server.only_reads(true).await;
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    let logged = server.logged().await;
    assert!(!logged.contains("address_told_not_noted"), "{logged}");
    server.only_reads(false).await;
    assert_eq!(kept().await, once);
}

/// They seem to have been away for longer than they were, and get on with their work.
#[tokio::test]
async fn a_note_that_fails_closes_the_app_to_nobody() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    go_away(&server, "10 minutes").await;
    let fails = "CREATE FUNCTION public.no() RETURNS trigger LANGUAGE plpgsql AS
            'BEGIN RAISE EXCEPTION ''no''; END';
        CREATE TRIGGER no BEFORE UPDATE ON sessions FOR EACH ROW EXECUTE FUNCTION public.no();
        CREATE TRIGGER no BEFORE INSERT OR UPDATE ON session_presence
            FOR EACH ROW EXECUTE FUNCTION public.no()";
    server.database.run(fails).await;
    let seen = server.database.value(SEEN).await;
    // The place of one that failed is free again.
    for _ in 0..2 {
        assert_eq!(wiki.status(&server, &cookie).await, 200);
        until_it_would_be_noted().await;
        let logged = server.logged().await;
        assert!(logged.contains("presence_not_noted"), "{logged}");
    }
    assert_eq!(server.database.value(SEEN).await, seen);
}

/// What is refused for any other reason keeps nobody signed in either.
#[tokio::test]
async fn a_request_that_is_refused_is_no_sign_of_anyone() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let notes = api.guard("notes").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    go_away(&server, "10 minutes").await;
    let seen = server.database.value(SEEN).await;
    let sent = [JSON, ("cookie", cookie.as_str())];
    for way in WAYS {
        let forged = [sent[0], sent[1], ("hallkeep-person", "someone")];
        let refused = [
            wiki.asked_with(&server, way, "/", &notes.key, &sent).await,
            wiki.asked(&server, way, "/", &forged).await,
            wiki.asked(&server, way, "/_hallkeep/back", &sent).await,
            notes.asked(&server, way, "/", &sent).await,
        ];
        for page in refused {
            assert!([401, 403].contains(&page.status), "{way:?} {}", page.body);
        }
    }
    server
        .database
        .run("ALTER TABLE access RENAME TO away")
        .await;
    assert_eq!(wiki.status(&server, &cookie).await, 500);
    server
        .database
        .run("ALTER TABLE away RENAME TO access")
        .await;
    assert_eq!(server.database.value(SEEN).await, seen);
    server.database.run("DELETE FROM access").await;
    assert_eq!(wiki.status(&server, &cookie).await, 403);
    until_it_would_be_noted().await;
    assert_eq!(server.database.value(SEEN).await, seen);
}

/// A page has many pictures, and the proxy asks about each.
#[tokio::test]
async fn a_thousand_requests_in_a_minute_are_one_write_over_two_copies() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    let copy = server.copy();
    let cookie = wiki.signed_in(&server, &mut here).await;
    go_away(&server, "10 minutes").await;
    // Every table but those of the program's own work.
    let count = "CREATE TABLE public.written (what text);
        CREATE FUNCTION public.count_one() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER AS
            $$ BEGIN
                -- What is over goes now and then, whoever asks for what.
                IF current_setting('hallkeep.system', true) IS DISTINCT FROM 'upkeep' THEN
                    INSERT INTO public.written VALUES (TG_TABLE_NAME);
                END IF;
                RETURN NULL;
            END $$;
        DO $$ DECLARE t text; BEGIN
            FOR t IN SELECT tablename FROM pg_tables WHERE schemaname = 'hallkeep'
                AND tablename NOT IN ('jobs', 'last_turns', 'signing_keys', 'silent_lines')
            LOOP EXECUTE format('CREATE TRIGGER counted AFTER INSERT OR UPDATE OR DELETE
                ON hallkeep.%I FOR EACH ROW EXECUTE FUNCTION public.count_one()', t);
            END LOOP; END $$";
    server.database.run(count).await;
    let written = "SELECT coalesce(string_agg(what, ' '), '') FROM public.written";

    let wiki = Arc::new(wiki);
    for _ in 0..20 {
        let mut asked = JoinSet::new();
        for base in [&server.base, &copy.base].into_iter().cycle().take(50) {
            let (wiki, base, cookie) = (wiki.clone(), base.clone(), cookie.clone());
            asked.spawn(async move { wiki.status_at(&base, &cookie).await });
        }
        assert_eq!(asked.join_all().await, [200; 50]);
    }
    until_noted(&server, "northwind-dental").await;
    until_it_would_be_noted().await;
    assert_eq!(server.database.value(written).await, "session_presence");
}

/// Waits until something has, or waits for, a lock on this table.
async fn until_locked(server: &Server, table: &str, how: &str) {
    let count = format!(
        "SELECT count(*) FROM pg_locks l JOIN pg_class c ON c.oid = l.relation
        JOIN pg_database d ON d.oid = l.database
        WHERE d.datname = current_database() AND c.relname = '{table}' AND {how}"
    );
    for _ in 0..1000 {
        if server.database.value(&count).await != "0" {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("nothing has the table or waits for it");
}

/// Refusal R21: once it was said that their access is gone, nothing that was read before counts.
#[tokio::test]
async fn access_that_is_lost_while_a_proxy_asks_is_gone() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    assert_eq!(wiki.status(&server, &cookie).await, 200);
    let until = |how| until_locked(&server, "person_emails", how);
    // Who they are is read under this lock, before it is asked whether they may.
    let held = server.database.run(
        "BEGIN; LOCK TABLE person_emails IN ACCESS EXCLUSIVE MODE; SELECT pg_sleep(1.5); COMMIT",
    );
    let asked = async {
        until("l.granted AND l.mode = 'AccessExclusiveLock'").await;
        wiki.status(&server, &cookie).await
    };
    let lost = async {
        until("NOT l.granted").await;
        server.database.run("DELETE FROM access").await;
    };
    let ((), status, ()) = tokio::join!(held, asked, lost);
    assert_eq!(status, 403);
}

/// Whatever does not work is a no.
#[tokio::test]
async fn when_something_of_ours_breaks_nobody_is_let_through() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let wiki = Api::of(&server).guard("wiki").await;
    let cookie = wiki.signed_in(&server, &mut here).await;
    for table in ["front_checks", "front_sessions", "access", "app_sessions"] {
        assert_eq!(wiki.status(&server, &cookie).await, 200);
        let away = format!("ALTER TABLE {table} RENAME TO away");
        server.database.run(away).await;
        for way in WAYS {
            let sent = [OPENS, ("cookie", cookie.as_str())];
            let page = wiki.asked(&server, way, "/", &sent).await;
            assert_eq!(page.status, 500, "{table}");
            assert!(page.body.contains("Reference: "), "{}", page.body);
            assert!(!page.body.contains(table) && !page.body.contains("hk_"));
        }
        let back = format!("ALTER TABLE away RENAME TO {table}");
        server.database.run(back).await;
    }

    // Another copy, which has not read the keys yet.
    #[derive(Clone)]
    struct NoPages;
    impl hallkeep_front_check::Pages for NoPages {
        fn over(&self, _: &axum::http::HeaderMap) -> axum::response::Response {
            panic!("no page is asked for")
        }
    }
    let (now, issuer) = (OffsetDateTime::now_utc(), Uuid::from_u128(1));
    // As they were read then.
    let keys_of = |read| {
        let ring = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
        let (id, kind) = (Uuid::from_u128(2), hallkeep_keys::Algorithm::Es256);
        let made = hallkeep_keys::rotate(&ring, issuer, kind, &[], id, read).unwrap();
        let [Change::Add(key)] = made.as_slice() else {
            panic!("{made:?}")
        };
        let (published, _) = KeySet::published(&ring, std::slice::from_ref(key), issuer, read);
        Arc::new(Keys {
            signer: key.open(&ring, read).unwrap(),
            known: KnownKeys::new(&published, &[]),
            published,
        })
    };
    let (keys_now, keys) = tokio::sync::watch::channel(Err(NoKeys::NotYet));
    let routes = hallkeep_front_check::routes(server.store.clone(), keys, NoPages);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut asks = server
        .browser()
        .with("cookie", &cookie)
        .with("hallkeep-proxy-key", &wiki.key)
        .with("x-forwarded-method", "GET")
        .with("x-forwarded-proto", "https")
        .with("x-forwarded-host", &wiki.host)
        .with("x-forwarded-uri", "/");
    asks.base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    for (keys, status, says, again) in [
        (Err(NoKeys::NotYet), 503, "still starting", "3"),
        (Err(NoKeys::Closed), 503, "signing key does not open", ""),
        (
            Ok(keys_of(now - READ_AGAIN_WITHIN)),
            503,
            "cannot say at the moment",
            "",
        ),
        (Ok(keys_of(now)), 200, "", ""),
    ] {
        let _ = keys_now.send_replace(keys);
        let page = asks.get("/front-check/caddy").await;
        assert_eq!(page.status, status, "{says}");
        assert!(page.body.contains(says), "{}", page.body);
        assert_eq!(page.header("retry-after"), again, "{says}");
        assert_eq!(page.header("hallkeep-token").is_empty(), status != 200);
    }
}

#[tokio::test]
async fn nothing_secret_is_logged_or_stored() {
    let server = Server::start().await;
    let (mut here, _) = server.set_up().await;
    let api = Api::of(&server);
    let wiki = api.guard("wiki").await;
    let mut there = wiki.browser(&server);
    let back = wiki
        .begun(&server, &mut here, &mut there, "/secret-page")
        .await;
    let begun: Vec<_> = there.cookies.values().cloned().collect();
    there.get(&back).await;
    let cookie = there.cookies[FRONT].clone();
    let sent = format!("{FRONT}={cookie}");
    let sent = [("cookie", sent.as_str())];
    let page = wiki.asked(&server, Way::Envoy, "/secret-page", &sent).await;
    let token = page.header("hallkeep-token").to_owned();
    assert!(!token.is_empty());
    let altered = support::altered(&wiki.key);
    wiki.asked_with(&server, Way::Nginx, "/", &altered, &[])
        .await;
    there.get(&back).await;

    let log = server.logged().await;
    let audit = "SELECT string_agg(concat_ws(' ', kind, details), ' ') FROM audit_log";
    let audit = server.database.value(audit).await;
    assert!(log.contains("proxy_unknown") && audit.contains("front_check_added"));
    let url = Url::parse(&format!("https://a.example.com{back}")).unwrap();
    let code = url
        .query_pairs()
        .find(|(name, _)| name == "code")
        .unwrap()
        .1;
    let secrets = [&wiki.key, &altered, &cookie, &token, &code.into_owned()];
    for secret in secrets.into_iter().chain(&begun) {
        assert!(!log.contains(secret.as_str()), "{log}");
        assert!(!audit.contains(secret.as_str()), "{audit}");
    }
    assert!(!log.contains("secret-page"), "{log}");
    let kept = "SELECT (SELECT string_agg(f::text, ' ') FROM front_checks f)
        || (SELECT string_agg(s::text, ' ') FROM front_sessions s)";
    let kept = server.database.value(kept).await;
    assert!(!kept.contains("hk_"), "{kept}");
}
