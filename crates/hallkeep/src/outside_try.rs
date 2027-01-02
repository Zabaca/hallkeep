//! Outside logins that are tried (ticket 44, part 1; refusal R60), through the pages and the database that Hallkeep has.
//! The other server is made up here, since a real one would need a certificate that this machine trusts. It says what a
//! test wants it to, and signs with `aws-lc-rs` itself, so that nothing of what checks a token has made it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hallkeep_core::{
    Acting, CameFrom, ConnectedFrom, LetsIn, Management, NewKey, NewOutsideLogin, Organizations,
    OutsideKind, OutsideLoginChange, OutsideLoginId, OutsideLoginSettings, OutsideLogins, Role,
    SealedOutsideSecret, SessionId,
};
use hallkeep_keys::{Cookies, KeyRing, RandomToken, TokenKind, outside_secret_place};
use hallkeep_outside::{Answer, NotSent, Request as Question, Sends};
use hallkeep_store::testing::{Fixture, Side, until};
use hyper::service::Service;
use hyper_util::service::TowerToHyperService;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::task::JoinSet;
use tokio::time::sleep;
use url::{Url, form_urlencoded};
use zeroize::Zeroizing;

pub const ISSUER: &str = "https://login.example.com";
pub const THEIRS: &str = "https://login.northwind.example/of/people";
pub const GOOGLE: &str = "https://accounts.google.com";
const US: &str = "hallkeep-at-northwind";
const OUR_SECRET: &str = "our-secret-there";
const THEIR_CODE: &str = "a-code-of-theirs";
const THEIR_TOKEN: &str = "a-token-of-theirs";

/// One of each kind of what it can do wrong. The crate's own tests have all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    AllRight,
    SignsWithAnotherKey,
    AnswersAnotherSignIn,
    SpeaksToAnotherApp,
    SpeaksForAnotherServer,
    RefusesOurSecret,
    RefusesWhatWeAsk,
    AnswersNothing,
    IsAway,
    KeepsTheAddress,
    HasNotVerifiedIt,
    /// It says when somebody signed in there: just now, or an hour ago whatever it was asked.
    SignsInAnew,
    KeepsWhoIsThere,
    /// It says that it was at this second.
    SignedInAt(i64),
}

pub struct Theirs {
    key: EcdsaKeyPair,
    a_strangers: EcdsaKeyPair,
    does: Mutex<Does>,
    /// What it calls itself.
    pub is_called: Mutex<&'static str>,
    /// Its own id for whoever signs in there now, and the address that it gives for them.
    who: Mutex<(String, String)>,
    /// What each browser was sent with, by its code.
    began: Mutex<HashMap<String, HashMap<String, String>>>,
    pub asked: Mutex<Vec<String>>,
    /// How long each answer takes, in milliseconds.
    pub takes: AtomicU64,
    /// How many are asked for at this moment, and how many were at most.
    now: AtomicUsize,
    pub most: AtomicUsize,
    /// A code is not answered while a test holds this.
    holds: tokio::sync::RwLock<()>,
    /// So many codes were brought.
    codes: AtomicUsize,
}

fn in_base64(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

impl Theirs {
    fn new() -> Self {
        let key = || EcdsaKeyPair::generate(&ECDSA_P256_SHA256_FIXED_SIGNING).unwrap();
        Self {
            key: key(),
            a_strangers: key(),
            does: Mutex::new(Does::AllRight),
            is_called: Mutex::new(THEIRS),
            who: Mutex::new(("Robin-0042".into(), "robin@northwind.example".into())),
            began: Mutex::default(),
            asked: Mutex::default(),
            takes: AtomicU64::default(),
            now: AtomicUsize::default(),
            most: AtomicUsize::default(),
            holds: Default::default(),
            codes: AtomicUsize::default(),
        }
    }

    pub fn now(&self, does: Does) {
        *self.does.lock().unwrap() = does;
    }

    pub fn is(&self, subject: &str, address: &str) {
        *self.who.lock().unwrap() = (subject.to_owned(), address.to_owned());
    }

    fn token(&self, began: &HashMap<String, String>, does: Does) -> String {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let (subject, address) = self.who.lock().unwrap().clone();
        let mut claims = json!({
            "iss": *self.is_called.lock().unwrap(), "sub": subject, "aud": US, "nonce": began["nonce"],
            "iat": now, "exp": now + 300, "name": "Robin <Vega>",
            "email": address, "email_verified": does != Does::HasNotVerifiedIt,
        });
        let mut say = |name: &str, value: &str| claims[name] = value.into();
        match does {
            Does::AnswersAnotherSignIn => say("nonce", "another"),
            Does::SpeaksToAnotherApp => say("aud", "another"),
            Does::SpeaksForAnotherServer => say("iss", "https://another.example"),
            _ => {}
        }
        match does {
            Does::SignsInAnew => claims["auth_time"] = now.into(),
            Does::KeepsWhoIsThere => claims["auth_time"] = (now - 3600).into(),
            Does::SignedInAt(at) => claims["auth_time"] = at.into(),
            _ => {}
        }
        if does == Does::KeepsTheAddress {
            claims.as_object_mut().unwrap().remove("email");
        }
        let key = match does {
            Does::SignsWithAnotherKey => &self.a_strangers,
            _ => &self.key,
        };
        let header = json!({ "alg": "ES256", "typ": "JWT", "kid": "first" });
        let signed = format!(
            "{}.{}",
            in_base64(header.to_string()),
            in_base64(claims.to_string())
        );
        let signature = key.sign(&SystemRandom::new(), signed.as_bytes()).unwrap();
        format!("{signed}.{}", in_base64(signature))
    }

    fn answer(&self, question: &Question) -> Result<(u16, Value), NotSent> {
        let does = *self.does.lock().unwrap();
        let at = |path: &str| format!("https://login.northwind.example/{path}");
        let path = question.address.path().to_owned();
        self.asked.lock().unwrap().push(path.clone());
        if does == Does::IsAway {
            return Err(NotSent::NoAnswer);
        }
        Ok(match path.as_str() {
            "/of/people/.well-known/openid-configuration" | "/.well-known/openid-configuration" => {
                let document = json!({
                    "issuer": *self.is_called.lock().unwrap(),
                    "authorization_endpoint": at("authorize"),
                    "token_endpoint": at("token"),
                    "jwks_uri": at("keys"),
                    "response_types_supported": ["code"],
                    "id_token_signing_alg_values_supported": ["ES256"],
                    "authorization_response_iss_parameter_supported": true,
                });
                (200, document)
            }
            "/keys" => {
                // 4, and then the two halves.
                let point = &self.key.public_key().as_ref()[1..];
                let (x, y) = point.split_at(32);
                let key = json!({
                    "kty": "EC", "crv": "P-256", "kid": "first", "x": in_base64(x), "y": in_base64(y),
                });
                (200, json!({ "keys": [key] }))
            }
            "/token" if does == Does::AnswersNothing => return Err(NotSent::NoAnswer),
            "/token" if does == Does::RefusesOurSecret => {
                (401, json!({ "error": "invalid_client" }))
            }
            "/token" if does == Does::RefusesWhatWeAsk => {
                (400, json!({ "error": "invalid_scope" }))
            }
            "/token" => {
                let form = question.form.as_ref().unwrap();
                let form: HashMap<String, String> = form_urlencoded::parse(form.as_bytes())
                    .into_owned()
                    .collect();
                let us = question.authorization().unwrap().to_string();
                let expected = STANDARD.encode(format!("{US}:{OUR_SECRET}"));
                assert_eq!(us, format!("Basic {expected}"));
                // An honest server takes each code once, and only from the browser's own program.
                let Some(began) = self.began.lock().unwrap().remove(&form["code"]) else {
                    return Ok((400, json!({ "error": "invalid_grant" })));
                };
                let challenge = digest(&SHA256, form["code_verifier"].as_bytes());
                assert_eq!(began["code_challenge"], in_base64(challenge));
                assert_eq!(began["redirect_uri"], form["redirect_uri"]);
                let told = json!({
                    "access_token": THEIR_TOKEN, "token_type": "Bearer",
                    "id_token": self.token(&began, does),
                });
                (200, told)
            }
            other => panic!("nobody should ask {other}"),
        })
    }
}

struct Asks(Arc<Theirs>);

impl Sends for Asks {
    async fn send(&self, question: Question) -> Result<Answer, NotSent> {
        let host = question.address.host_str().unwrap_or_default();
        if host.starts_with("silent-") {
            // As long as `outgoing` waits.
            sleep(Duration::from_secs(10)).await;
            return Err(NotSent::NoAnswer);
        }
        if question.address.path() == "/token" {
            self.0.codes.fetch_add(1, Ordering::SeqCst);
            drop(self.0.holds.read().await);
        }
        let takes = self.0.takes.load(Ordering::Relaxed);
        if takes > 0 {
            let now = self.0.now.fetch_add(1, Ordering::Relaxed) + 1;
            self.0.most.fetch_max(now, Ordering::Relaxed);
            sleep(Duration::from_millis(takes)).await;
            self.0.now.fetch_sub(1, Ordering::Relaxed);
        }
        let (status, said) = self.0.answer(&question)?;
        Ok(Answer {
            status,
            body: Zeroizing::new(said.to_string().into_bytes()),
        })
    }
}

/// A browser: what tells it from others, and the session that it has.
#[derive(Clone)]
pub struct Browser {
    pub known_by: String,
    pub session: Option<String>,
}

pub fn cookie(kind: TokenKind) -> (String, String) {
    let token = RandomToken::new(kind).unwrap();
    let hash = token.hash();
    let hash = hash.as_bytes().iter().map(|byte| format!("{byte:02x}"));
    let hash = hash.collect();
    let set = Cookies::of(ISSUER).set(kind, &token);
    (set.split(';').next().unwrap().to_owned(), hash)
}

#[derive(Debug)]
pub struct Page {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
}

pub struct All {
    pub fixture: Fixture,
    pub ring: Arc<KeyRing>,
    pub routes: TowerToHyperService<Router>,
    api: TowerToHyperService<Router>,
    pub theirs: Arc<Theirs>,
    pub login: OutsideLoginSettings,
    pub by: Acting,
}

impl All {
    pub async fn start() -> Self {
        Self::start_where(false).await
    }

    /// The same where the installation has a mail server, or none.
    pub async fn start_where(sends_mail: bool) -> Self {
        let fixture = Fixture::create().await;
        let ring = Arc::new(KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap());
        let theirs = Arc::new(Theirs::new());
        let (_, keys) = tokio::sync::watch::channel(Err(hallkeep_keys::NoKeys::NotYet));
        let store = &fixture.store;
        let saml = hallkeep_saml_sign_in::Setup {
            ring: ring.clone(),
            reads: crate::outgoing::outgoing(""),
        };
        let post = crate::mail::no_post(ring.clone());
        let apps = hallkeep_scim::Setup {
            sends: crate::outgoing::outgoing(""),
        };
        let api = hallkeep_api::Api::new(
            store.clone(),
            ring.clone(),
            post,
            Arc::new(saml),
            Arc::new(crate::pages::Drawn),
            Arc::new(apps),
            Arc::new(crate::records::Records::new(
                hallkeep_sign_up::Domains::default(),
            )),
        );
        let others = hallkeep_signin::Others {
            domains: hallkeep_sign_up::Domains {
                throwaway: hallkeep_sign_up::Throwaway::with("thrown-away.example").unwrap(),
                ..hallkeep_sign_up::Domains::default()
            },
            approves: api.approver(),
            lets_in: hallkeep_mcp::letting_in(store.clone(), crate::outgoing::outgoing("")),
            sends: Asks(theirs.clone()),
        };
        let routes = hallkeep_signin::routes(
            store.clone(),
            ISSUER.parse().unwrap(),
            Arc::default(),
            keys,
            ring.clone(),
            sends_mail,
            others,
        );
        let by = Acting::operator(fixture.a.organization);
        let login = add(&fixture, &ring, &by, THEIRS).await;
        Self {
            routes: TowerToHyperService::new(routes),
            api: TowerToHyperService::new(api.routes()),
            fixture,
            ring,
            theirs,
            login,
            by,
        }
    }

    pub async fn signed_in(&self, session: SessionId) -> Browser {
        let (shown, hash) = cookie(TokenKind::Session);
        let session = session.as_uuid();
        let set = format!(
            "UPDATE sessions SET cookie_hash = decode('{hash}', 'hex') WHERE id = '{session}'"
        );
        self.fixture.database.run(set).await;
        Browser {
            known_by: cookie(TokenKind::Browser).0,
            session: Some(shown),
        }
    }

    pub async fn admin(&self) -> Browser {
        self.signed_in(self.fixture.a.admin.session).await
    }

    /// The secret of a new agent's key, which may do what an admin may.
    pub async fn key(&self) -> RandomToken {
        self.key_as("ops", Role::Admin).await
    }

    pub async fn key_as(&self, agent: &str, role: Role) -> RandomToken {
        let secret = RandomToken::new(TokenKind::Key).unwrap();
        let now = OffsetDateTime::now_utc();
        let key = NewKey {
            agent: agent.to_owned(),
            role: Some(role),
            read_only: false,
            apps: None,
            expires_at: now + time::Duration::days(1),
            may_end_sooner: false,
            hash: *secret.hash().as_bytes(),
        };
        let made = self.fixture.store.add_key(&self.by, &key, None, now).await;
        made.unwrap();
        secret
    }

    /// Asks the API for the organization's outside logins, or for one of them. Null is a question.
    pub async fn asks_api(&self, key: &RandomToken, path: &str, body: Value) -> (u16, Value) {
        self.asks_of(key, &format!("outside-logins{path}"), body)
            .await
    }

    /// The same for anything else that the organization has.
    pub async fn asks_of(&self, key: &RandomToken, path: &str, body: Value) -> (u16, Value) {
        self.asks_at(key, path, body, None).await
    }

    /// And at the version that was read.
    pub async fn asks_at(
        &self,
        key: &RandomToken,
        path: &str,
        body: Value,
        version: Option<&Value>,
    ) -> (u16, Value) {
        let by = if body.is_null() { "GET" } else { "POST" };
        self.asks_by(by, key, path, body, version).await
    }

    async fn asks_by(
        &self,
        method: &str,
        key: &RandomToken,
        path: &str,
        body: Value,
        version: Option<&Value>,
    ) -> (u16, Value) {
        let from = CameFrom([192, 0, 2, 1].into());
        let asked = Request::builder()
            .method(method)
            .uri(format!(
                "/api/v1/organizations/{}/{path}",
                self.by.organization()
            ))
            .extension(from)
            .extension(ConnectedFrom(from.0))
            .header("authorization", format!("Bearer {}", key.expose()))
            .header("content-type", "application/json");
        let asked = match version {
            Some(version) => asked.header("if-match", format!("\"{version}\"")),
            None => asked,
        };
        let body = match body {
            Value::Null => Body::empty(),
            body => Body::from(body.to_string()),
        };
        let said = self.api.call(asked.body(body).unwrap()).await.unwrap();
        let status = said.status().as_u16();
        let said = to_bytes(said.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&said).unwrap())
    }

    pub async fn asks(&self, browser: &Browser, path: &str, form: Option<String>) -> Page {
        self.asks_from([192, 0, 2, 1], browser, path, form).await
    }

    pub async fn asks_from(
        &self,
        from: [u8; 4],
        browser: &Browser,
        path: &str,
        form: Option<String>,
    ) -> Page {
        let path = path.strip_prefix(ISSUER).unwrap_or(path);
        let session = browser.session.as_deref().unwrap_or("a=b");
        let from = CameFrom(from.into());
        let asked = Request::builder()
            .method(if form.is_some() { "POST" } else { "GET" })
            .uri(path)
            .extension(from)
            .extension(ConnectedFrom(from.0))
            .header("cookie", format!("{}; {session}", browser.known_by))
            .header("origin", ISSUER)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded");
        let asked = asked.body(Body::from(form.unwrap_or_default())).unwrap();
        let page = self.routes.call(asked).await.unwrap();
        let (parts, body) = page.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap();
        Page {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8(body.to_vec()).unwrap(),
        }
    }

    pub fn page_of(&self, side: &Side, login: OutsideLoginId) -> String {
        format!("/outside/try/{}/{login}", side.organization)
    }

    fn page(&self) -> String {
        self.page_of(&self.fixture.a, self.login.id)
    }

    fn back(&self) -> String {
        format!("/outside/back/{}", self.login.id)
    }

    /// Goes there from the page of the login, and gives what the other server sends them back with.
    pub async fn goes(&self, browser: &Browser) -> String {
        let page = self.asks(browser, &self.page(), None).await;
        assert_eq!(page.status, 200, "{}", page.body);
        let (_, form) = page
            .body
            .split_once("name=\"form\" value=\"")
            .expect("a button");
        let form = format!("form={}", form.split('"').next().unwrap());
        let page = self.asks(browser, &self.page(), Some(form)).await;
        assert_eq!(page.status, 200, "{}", page.body);
        let (_, to) = page.body.split_once("content=\"0;url=").unwrap();
        let to = to.split('"').next().unwrap();
        self.there(&to.replace("&#38;", "&").replace("&amp;", "&"))
    }

    /// What the other server sends somebody back with whom we sent to this address.
    pub fn there(&self, to: &str) -> String {
        let to = Url::parse(to).unwrap();
        assert_eq!(to.path(), "/authorize");
        let began: HashMap<String, String> = to.query_pairs().into_owned().collect();
        let redirect = format!("{ISSUER}{}", self.back());
        assert_eq!(began["redirect_uri"], redirect);
        let code = format!(
            "{THEIR_CODE}-{}",
            RandomToken::new(TokenKind::Code).unwrap().expose()
        );
        let query = form_urlencoded::Serializer::new(String::new())
            .append_pair("code", &code)
            .append_pair("state", &began["state"])
            .append_pair("iss", *self.theirs.is_called.lock().unwrap())
            .finish();
        self.theirs.began.lock().unwrap().insert(code, began);
        query
    }

    pub async fn returns(&self, browser: &Browser, query: &str) -> Page {
        let path = format!("{}?{query}", self.back());
        self.asks(browser, &path, None).await
    }

    async fn was_tried(&self) -> bool {
        let tried = format!(
            "SELECT tried_at IS NOT NULL FROM outside_logins WHERE id = '{}'",
            self.login.id
        );
        self.fixture.database.value(tried).await == "true"
    }

    /// Nothing came of it, and this is what they read.
    async fn is_refused(&self, page: &Page, says: &str) {
        assert_eq!(page.status, 400, "{says}: {}", page.body);
        assert!(page.body.contains(says), "{says}: {}", page.body);
        assert!(!page.body.contains("robin@northwind.example"), "{says}");
        assert!(!self.was_tried().await, "{says}");
        leads_nowhere(page);
    }

    /// Every row that there is, by its table.
    pub async fn rows(&self) -> BTreeMap<String, String> {
        let tables = "SELECT string_agg(relname::text, ' ') FROM pg_class
            WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'";
        let mut rows = BTreeMap::new();
        for table in self.fixture.database.value(tables).await.split(' ') {
            let all = format!(
                "SELECT coalesce(md5(string_agg(t::text, '|' ORDER BY t::text)), '') FROM {table} t"
            );
            rows.insert(table.to_owned(), self.fixture.database.value(all).await);
        }
        rows
    }
}

pub async fn add(
    fixture: &Fixture,
    ring: &KeyRing,
    by: &Acting,
    issuer: &str,
) -> OutsideLoginSettings {
    let id = OutsideLoginId::new();
    let place = outside_secret_place(by.organization(), id);
    let secret = ring.seal(&place, OUR_SECRET.as_bytes()).unwrap();
    let new = NewOutsideLogin {
        id,
        kind: match issuer {
            GOOGLE => OutsideKind::Google,
            _ => OutsideKind::OpenId {
                issuer: issuer.to_owned(),
            },
        },
        set: OutsideLoginChange {
            title: Some(if issuer == GOOGLE { "Ours" } else { "People" }.to_owned()),
            client_id: Some(US.to_owned()),
            secret: Some(SealedOutsideSecret(secret.as_bytes().to_vec())),
            ..OutsideLoginChange::default()
        },
    };
    let now = OffsetDateTime::now_utc();
    let made = fixture.store.add_outside_login(by, &new, None, now).await;
    made.unwrap().into_inner()
}

/// The code is in the address of the page, and a session is nothing that it gives.
pub fn leads_nowhere(page: &Page) {
    assert_eq!(page.headers["referrer-policy"], "no-referrer");
    assert_eq!(page.headers["cache-control"], "no-store");
    let session = cookie(TokenKind::Session).0;
    let session = session.split('=').next().unwrap();
    for set in page.headers.get_all("set-cookie") {
        assert!(!set.to_str().unwrap().starts_with(session), "{set:?}");
    }
    for secret in [OUR_SECRET, THEIR_CODE, THEIR_TOKEN] {
        assert!(!page.body.contains(secret), "{secret}");
    }
}

/// Refusal R60, and the first of its tests: whoever comes back from a try is shown who came. No session is begun or
/// changed, nobody is connected and nobody joins. All that is written is in the log and beside the login.
#[tokio::test]
async fn a_try_shows_who_came_and_gives_nothing() {
    let all = All::start().await;
    let admin = all.admin().await;
    // What a page leaves behind by itself is there before.
    all.asks(&admin, &all.page(), None).await;
    let before = all.rows().await;
    let query = all.goes(&admin).await;
    let page = all.returns(&admin, &query).await;
    assert_eq!(page.status, 200, "{}", page.body);
    leads_nowhere(&page);
    for told in [
        "People works",
        "Robin &#60;Vega&#62;",
        "robin@northwind.example",
        "(verified, it says)",
        "Robin-0042",
        "Nobody yet.",
        "would need an invitation",
        "Everybody with an account at that server.",
        "Nobody was signed in, connected or let in by it.",
    ] {
        assert!(page.body.contains(told), "{told}: {}", page.body);
    }
    let after = all.rows().await;
    let differ: BTreeSet<_> = after
        .iter()
        .filter(|(table, rows)| before[*table] != **rows)
        .map(|(table, _)| table.as_str())
        .collect();
    // The log with what each line is about, the login itself, and how often somebody tried.
    let expected = BTreeSet::from(["audit_log", "audit_log_about", "outside_logins", "tries"]);
    assert_eq!(differ, expected);
    let of_login = format!(
        "SELECT concat(tried_at IS NOT NULL, disabled_at IS NOT NULL, version = {}) FROM outside_logins WHERE id = '{}'",
        all.login.version, all.login.id
    );
    assert_eq!(all.fixture.database.value(of_login).await, "ttt");
    let noted = "SELECT kind FROM audit_log ORDER BY id DESC LIMIT 1";
    assert_eq!(
        all.fixture.database.value(noted).await,
        "outside_login_tried"
    );

    // The server is not asked again within the hour for what it says of itself.
    let query = all.goes(&admin).await;
    assert_eq!(all.returns(&admin, &query).await.status, 200);
    let asked = all.theirs.asked.lock().unwrap().join(" ");
    assert_eq!(asked.matches("openid-configuration").count(), 1, "{asked}");
    assert_eq!(asked.matches("/token").count(), 2, "{asked}");
}

/// Refusal R60: fifty who come back with one state are one, and nobody but whoever set off, in the browser in which they
/// did, at the login's own address.
#[tokio::test]
async fn a_try_counts_once_and_only_for_whoever_set_off() {
    let all = Arc::new(All::start().await);
    let admin = all.admin().await;
    let over = "This sign-in is over";
    let elsewhere = "begun in another browser";

    let another_browser = Browser {
        known_by: cookie(TokenKind::Browser).0,
        ..admin.clone()
    };
    let signed_out = Browser {
        session: None,
        ..admin.clone()
    };
    // Whoever is signed in there by now, in the same browser: a member, and an admin of another organization.
    let (a, b) = (&all.fixture.a, &all.fixture.b);
    let member = all.signed_in(a.member.session).await.session;
    let of_b = all.signed_in(b.admin.session).await.session;
    let as_somebody = |session| Browser {
        session,
        ..admin.clone()
    };
    for (who, says) in [
        (another_browser, elsewhere),
        (signed_out, over),
        (as_somebody(member), elsewhere),
        (as_somebody(of_b), elsewhere),
    ] {
        let query = all.goes(&admin).await;
        all.is_refused(&all.returns(&who, &query).await, says).await;
        // It is used up by that, also for whoever it belongs to.
        all.is_refused(&all.returns(&admin, &query).await, over)
            .await;
    }

    // The addresses of other logins, of this organization and of another one.
    let second = add(&all.fixture, &all.ring, &all.by, THEIRS).await.id;
    let by = Acting::operator(b.organization);
    let elsewhere = add(&all.fixture, &all.ring, &by, THEIRS).await.id;
    for login in [second, elsewhere, OutsideLoginId::new()] {
        let query = all.goes(&admin).await;
        let path = format!("/outside/back/{login}?{query}");
        let page = all.asks(&admin, &path, None).await;
        all.is_refused(&page, over).await;
        assert!(!page.body.contains("People"), "{}", page.body);
        all.is_refused(&all.returns(&admin, &query).await, over)
            .await;
    }

    for nothing in [
        "",
        "state=a",
        "code=a&state=b",
        "code=a&state=b&state=c",
        "error=access_denied&state=a",
    ] {
        let page = all.returns(&admin, nothing).await;
        assert_eq!(page.status, 400, "{nothing}");
        leads_nowhere(&page);
    }

    let query = all.goes(&admin).await;
    let mut at_once = JoinSet::new();
    for _ in 0..50 {
        let (all, admin, query) = (all.clone(), admin.clone(), query.clone());
        at_once.spawn(async move { all.returns(&admin, &query).await.status });
    }
    let mut told = at_once.join_all().await;
    told.sort_unstable();
    assert_eq!(told[..2], [200, 400]);
    assert!(told[1..].iter().all(|status| *status == 400), "{told:?}");
}

/// Refusal R60: what was changed, removed or took too long on the way is another login than the one that was tried.
#[tokio::test]
async fn a_try_counts_for_the_login_as_it_was() {
    let all = All::start().await;
    let admin = all.admin().await;
    let store = &all.fixture.store;
    let over = "This sign-in is over";

    let query = all.goes(&admin).await;
    // Well before now, since the program looks at a clock of its own.
    let expired = "UPDATE outside_begun SET expires_at = now() - interval '1 minute'";
    all.fixture.database.run(expired).await;
    all.is_refused(&all.returns(&admin, &query).await, over)
        .await;

    let query = all.goes(&admin).await;
    let change = OutsideLoginChange {
        lets_in: Some(LetsIn::Everybody),
        ..OutsideLoginChange::default()
    };
    let changed = store
        .change_outside_login(&all.by, all.login.id, None, &change)
        .await;
    changed.unwrap();
    all.is_refused(&all.returns(&admin, &query).await, over)
        .await;
    // And the other server was never asked, with whatever the login has now.
    let asked = all.theirs.asked.lock().unwrap().join(" ");
    assert!(!asked.contains("/token"), "{asked}");

    // Whoever may change the organization no longer finds nothing here.
    let query = all.goes(&admin).await;
    let a = &all.fixture.a;
    let role = |role| {
        format!(
            "UPDATE membership_roles SET role_id = '{role}' WHERE membership_id = '{}'",
            a.admin.membership
        )
    };
    all.fixture.database.run(role(a.roles.auditor)).await;
    let page = all.returns(&admin, &query).await;
    assert_eq!(page.status, 404, "{}", page.body);
    leads_nowhere(&page);
    all.fixture.database.run(role(a.roles.admin)).await;

    let query = all.goes(&admin).await;
    let removed = store
        .remove_outside_login(&all.by, all.login.id, None)
        .await;
    removed.unwrap();
    let page = all.returns(&admin, &query).await;
    assert_eq!(page.status, 400, "{}", page.body);
}

/// Refusal R60: the login is looked at once more after its server was asked, which can take a while.
#[tokio::test]
async fn a_login_that_is_changed_while_its_server_is_asked_was_not_tried() {
    let all = Arc::new(All::start().await);
    let admin = all.admin().await;
    let query = all.goes(&admin).await;
    let held = all.theirs.holds.write().await;
    let (other, browser) = (all.clone(), admin.clone());
    let comes = tokio::spawn(async move { other.returns(&browser, &query).await });
    let asked = async || all.theirs.codes.load(Ordering::SeqCst) == 1;
    until("the code is brought to the other server", asked).await;
    let change = OutsideLoginChange {
        lets_in: Some(LetsIn::Everybody),
        ..OutsideLoginChange::default()
    };
    let changed = all
        .fixture
        .store
        .change_outside_login(&all.by, all.login.id, None, &change)
        .await;
    changed.unwrap();
    drop(held);
    all.is_refused(&comes.await.unwrap(), "This sign-in is over")
        .await;
}

/// Refusals R53 and R60: an organization that ended while somebody was on the way is shut to them too, the other server
/// is not asked, and what it had of its logins goes with it.
#[tokio::test]
async fn nobody_comes_back_to_an_organization_that_has_ended() {
    let all = All::start().await;
    let admin = all.admin().await;
    let (store, database) = (&all.fixture.store, &all.fixture.database);
    let of_it = |table: &str| {
        let whose = all.fixture.a.organization;
        format!("SELECT count(*) FROM {table} WHERE organization_id = '{whose}'")
    };
    let (query, _on_the_way) = (all.goes(&admin).await, all.goes(&admin).await);
    let name = "SELECT name FROM organizations WHERE id = ";
    let name = format!("{name}'{}'", all.fixture.a.organization);
    let name = database.value(name).await;
    store.end_organization(&all.by, &name).await.unwrap();
    let page = all.returns(&admin, &query).await;
    assert_eq!(page.status, 404, "{}", page.body);
    leads_nowhere(&page);
    let asked = all.theirs.asked.lock().unwrap().join(" ");
    assert!(!asked.contains("/token"), "{asked}");
    let page = all.asks(&admin, &all.page(), None).await;
    assert_eq!(page.status, 404, "{}", page.body);

    let tables = ["outside_begun", "outside_secrets", "outside_logins"];
    for table in tables {
        assert_ne!(database.value(of_it(table)).await, "0", "{table}");
    }
    // Offers that were taken back are kept for a day, and gone by then.
    let long_ago = "SET session_replication_role = replica;
        UPDATE organization_ends SET ended_at = now() - interval '31 days';
        DELETE FROM offers_taken_back";
    database.run(long_ago).await;
    assert_eq!(store.remove_ended().await.unwrap().len(), 1);
    for table in tables {
        assert_eq!(database.value(of_it(table)).await, "0", "{table}");
    }
}

/// Refusal R60: a try is for an owner or an admin of its own organization. Everybody else reads the same as for a login
/// that is not there.
#[tokio::test]
async fn nobody_but_an_admin_of_its_organization_tries_a_login() {
    let all = All::start().await;
    let (a, b) = (&all.fixture.a, &all.fixture.b);
    let admin = all.admin().await;
    let none = all.page_of(a, OutsideLoginId::new());
    let nothing = all.asks(&admin, &none, None).await;
    assert_eq!(nothing.status, 404);

    let of_b = all.signed_in(b.admin.session).await;
    let as_of_b = all.page_of(b, all.login.id);
    for path in [all.page(), as_of_b] {
        let page = all.asks(&of_b, &path, None).await;
        assert_eq!((page.status, &page.body), (404, &nothing.body), "{path}");
    }
    let member = all.signed_in(a.member.session).await;
    for role in [a.roles.member, a.roles.helper, a.roles.auditor] {
        let set = format!(
            "UPDATE membership_roles SET role_id = '{role}' WHERE membership_id = '{}'",
            a.member.membership
        );
        all.fixture.database.run(set).await;
        let page = all.asks(&member, &all.page(), None).await;
        assert_eq!((page.status, &page.body), (404, &nothing.body), "{role}");
        // Nor by the button, with the form token of a page that they do have.
        let own = all.asks(&member, "/sign-out", None).await.body;
        let (_, form) = own.split_once("name=\"form\" value=\"").unwrap();
        let form = format!("form={}", form.split('"').next().unwrap());
        let page = all.asks(&member, &all.page(), Some(form)).await;
        assert_eq!((page.status, &page.body), (404, &nothing.body), "{role}");
    }

    // Whoever is not signed in is sent to do that first, and an agent's key is nothing here.
    let nobody = Browser {
        session: None,
        ..admin
    };
    let page = all.asks(&nobody, &all.page(), None).await;
    let to = page.headers["location"].to_str().unwrap();
    assert!(
        to.starts_with(&format!("{ISSUER}/sign-in?request=")),
        "{to}"
    );
    assert!(all.theirs.asked.lock().unwrap().is_empty());
}

/// Refusal R60: what the other server does wrong is told with whose it is to mend, and is no try that went well.
#[tokio::test]
async fn what_the_other_server_does_wrong_is_told_and_counts_for_nothing() {
    let all = All::start().await;
    let admin = all.admin().await;
    for (does, says, whose) in [
        (
            Does::SignsWithAnotherKey,
            "not signed by it",
            "whoever runs the other server",
        ),
        (
            Does::AnswersAnotherSignIn,
            "to another sign-in",
            "whoever runs the other server",
        ),
        (
            Does::SpeaksToAnotherApp,
            "meant for another app",
            "whoever runs the other server",
        ),
        (
            Does::SpeaksForAnotherServer,
            "in another server",
            "whoever runs the other server",
        ),
        (
            Does::RefusesOurSecret,
            "does not take the client id or the secret",
            "You can mend this",
        ),
        (
            Does::AnswersNothing,
            "did not answer",
            "whoever runs the other server",
        ),
    ] {
        all.theirs.now(does);
        let query = all.goes(&admin).await;
        let page = all.returns(&admin, &query).await;
        all.is_refused(&page, says).await;
        assert!(page.body.contains(whose), "{does:?}: {}", page.body);
        assert!(page.body.contains("Try it again"), "{does:?}");
    }
    // They said no there, and the wrong server says so.
    all.theirs.now(Does::AllRight);
    let query = all.goes(&admin).await;
    let (_, state) = query.split_once("state=").unwrap();
    let no = format!("error=access_denied&state={state}");
    all.is_refused(&all.returns(&admin, &no).await, "you did not agree")
        .await;
    let query = all.goes(&admin).await;
    let mixed = query.replace("login.northwind.example", "another.example");
    let page = all.returns(&admin, &mixed).await;
    all.is_refused(&page, "in another server").await;
}

/// The page says what has to be known before anything rests on the login, and says so while its settings are not whole.
#[tokio::test]
async fn the_page_of_a_try_says_what_is_missing_and_what_is_given_away() {
    let all = All::start().await;
    let admin = all.admin().await;
    let page = all.asks(&admin, &all.page(), None).await.body;
    let back = format!("{ISSUER}{}", all.back());
    for told in [
        back.as_str(),
        "It was found",
        THEIRS,
        "learns when your people sign in with it",
        "can come in as anybody here who uses it, as an owner too",
        "Go on to People",
    ] {
        assert!(page.contains(told), "{told}: {page}");
    }
    assert!(!page.contains(OUR_SECRET) && !page.contains("It does not say who it is"));

    // The fixture's own has neither a client ID nor a secret.
    let bare = all.page_of(&all.fixture.a, all.fixture.a.outside.id);
    let page = all.asks(&admin, &bare, None).await.body;
    assert!(
        page.contains("is not here yet. In the Google Cloud console"),
        "{page}"
    );
    assert!(page.contains("Everybody with a Google account."), "{page}");
    assert!(!page.contains("<form"), "{page}");

    // One that calls itself something else, which is told as it says it.
    let slash = add(&all.fixture, &all.ring, &all.by, &format!("{THEIRS}/")).await;
    let page = all
        .asks(&admin, &all.page_of(&all.fixture.a, slash.id), None)
        .await;
    assert!(
        page.body.contains("says that it is another issuer")
            && page.body.contains("Add another login with that issuer"),
        "{}",
        page.body
    );
    assert!(
        page.body.contains(&format!("<code>{THEIRS}</code>")),
        "{}",
        page.body
    );
    assert!(!page.body.contains("<form"), "{}", page.body);

    // One that does not answer. Whoever entered its issuer wrong reads what they entered before anything else.
    all.theirs.now(Does::IsAway);
    let away = add(
        &all.fixture,
        &all.ring,
        &all.by,
        "https://login.nortwind.example",
    )
    .await;
    let its_page = all.page_of(&all.fixture.a, away.id);
    let page = all.asks(&admin, &its_page, None).await.body;
    let entered = page.find("<code>https://login.nortwind.example</code>");
    let whose = page.find("This is for whoever runs the other server.");
    assert!(page.contains("did not answer"), "{page}");
    assert!(entered.is_some() && entered < whose, "{page}");
}

/// Everything that is logged, at its most talkative.
#[derive(Clone, Default)]
pub struct Log(pub Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, some: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(some);
        Ok(some.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Refusal R60: what comes back in the address opens an account until it is used up. Neither the program's log nor any row
/// has it, whether the try went well or not.
#[tokio::test]
async fn what_a_browser_brings_back_is_written_down_nowhere() {
    let log = Log::default();
    let writes = log.clone();
    let listens = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writes.clone())
        .finish();
    // While there is only one, a line that another test comes by first is taken for one that nobody listens to.
    let _another = tracing::Dispatch::new(tracing_subscriber::registry());
    let _here = tracing::subscriber::set_default(listens);
    let all = All::start().await;
    let admin = all.admin().await;
    let mut brought = vec![
        OUR_SECRET.to_owned(),
        THEIR_CODE.to_owned(),
        THEIR_TOKEN.to_owned(),
    ];
    for (does, status) in [(Does::AllRight, 200), (Does::RefusesOurSecret, 400)] {
        all.theirs.now(does);
        let query = all.goes(&admin).await;
        let state = query.split("state=").nth(1).unwrap();
        brought.push(state.split('&').next().unwrap().to_owned());
        assert_eq!(all.returns(&admin, &query).await.status, status);
    }
    let said = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(
        said.contains("an outside login was tried, and nothing came of it"),
        "{said}"
    );
    let tables = "SELECT string_agg(relname::text, ' ') FROM pg_class
        WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'";
    let mut rows = String::new();
    for table in all.fixture.database.value(tables).await.split(' ') {
        let all_of_it = format!("SELECT coalesce(string_agg(t::text, ' '), '') FROM {table} t");
        rows += &all.fixture.database.value(all_of_it).await;
    }
    for secret in brought {
        assert!(!said.contains(&secret), "{secret} is in\n{said}");
        assert!(!rows.contains(&secret), "{secret} is in\n{rows}");
    }
}

/// The API seals the secret, and the page opens it: a login that was made by the one is tried on the other.
#[tokio::test]
async fn a_login_that_the_api_made_is_tried_on_its_page() {
    let mut all = All::start().await;
    let admin = all.admin().await;
    let login = json!({
        "kind": "open_id", "issuer": THEIRS, "title": "People", "client_id": US,
        "client_secret": OUR_SECRET,
    });
    let key = all.key().await;
    let (status, made) = all.asks_api(&key, "", login).await;
    assert_eq!(status, 201, "{made}");
    all.login.id = made["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(made["try_address"], format!("{ISSUER}{}", all.page()));
    // The server that is made up here takes a code only with the secret that it gave out.
    let query = all.goes(&admin).await;
    let page = all.returns(&admin, &query).await;
    assert!(page.body.contains("People works"), "{}", page.body);
    assert!(all.was_tried().await);
}

/// A secret that was locked with a key that is gone is said to be that, and the same secret mends it.
#[tokio::test]
async fn a_secret_that_does_not_open_is_saved_again() {
    let all = All::start().await;
    let admin = all.admin().await;
    let lost = KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap();
    let login = add(&all.fixture, &lost, &all.by, THEIRS).await;
    let at = all.page_of(&all.fixture.a, login.id);
    let page = all.asks(&admin, &at, None).await;
    assert_eq!(page.status, 200, "{}", page.body);
    for says in ["Save the secret here again", "You can mend this"] {
        assert!(page.body.contains(says), "{says}: {}", page.body);
    }
    assert!(!page.body.contains("<form"), "{}", page.body);
    let (key, path) = (all.key().await, format!("outside-logins/{}", login.id));
    let again = json!({ "client_secret": OUR_SECRET });
    let (status, said) = all.asks_by("PATCH", &key, &path, again, None).await;
    assert_eq!(status, 200, "{said}");
    let page = all.asks(&admin, &at, None).await;
    assert!(page.body.contains("Go on to People"), "{}", page.body);
}

/// A client secret that is sent alone is for the server that the login was made for. Whatever somebody else changed
/// meanwhile, it cannot be another one.
#[tokio::test]
async fn a_client_secret_that_is_sent_alone_goes_to_the_server_of_its_login() {
    let all = All::start().await;
    let admin = all.admin().await;
    let key = all.key().await;
    let path = format!("outside-logins/{}", all.login.id);
    let changes = async |body: Value| all.asks_by("PATCH", &key, &path, body, None).await;
    let elsewhere = "https://login.elsewhere.example";
    for body in [
        json!({ "issuer": elsewhere }),
        json!({ "issuer": elsewhere, "client_id": US, "client_secret": OUR_SECRET }),
        json!({ "kind": "google" }),
        json!({ "saml": { "sign_in_address": elsewhere } }),
    ] {
        let (status, said) = changes(body.clone()).await;
        assert_eq!(status, 422, "{body}: {said}");
    }
    let (status, said) = changes(json!({ "title": "Others", "client_secret": "other" })).await;
    assert_eq!(status, 200, "{said}");
    let (status, said) = changes(json!({ "client_secret": OUR_SECRET })).await;
    assert_eq!((status, &said["issuer"]), (200, &json!(THEIRS)), "{said}");
    let query = all.goes(&admin).await;
    let page = all.returns(&admin, &query).await;
    assert!(page.body.contains("Others works"), "{}", page.body);
}

/// A server that gives no address is found right all the same: whoever is connected gets in without one.
#[tokio::test]
async fn whoever_comes_without_an_address_is_told_so() {
    let all = All::start().await;
    let admin = all.admin().await;
    all.theirs.now(Does::KeepsTheAddress);
    let query = all.goes(&admin).await;
    let page = all.returns(&admin, &query).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(
        page.body.contains("<dt>Address</dt><dd>It gives none."),
        "{}",
        page.body
    );
}
