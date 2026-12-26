//! The front check: a proxy asks here about every request to an app that knows nothing of sign-in
//! (ticket 15). It exports its routes for `hallkeep` to mount. It depends on `core`, and on `keys`
//! for tokens; never on `store`, `oidc` or `signin`.
//!
//! An app behind a front check has a connection as any other, and the front check is what signs in
//! to it: its redirect address is on the app's own host. So signing in goes the one way there is
//! (`/oauth/authorize`), and the code that comes back is taken here with
//! [`Connections::take_code`].
//!
//! # From a request to the app and back
//!
//! 1. The proxy asks at the address for its kind, such as [`ASKED_BY_NGINX`]. Whoever has a cookie on
//!    the app's host that is still good, and may open the app, is let through, with headers that say
//!    who they are.
//! 2. Someone who opens a page and is not signed in is sent to `/_hallkeep/sign-in` on the app's own
//!    host, which the proxy sends here too. That page gives their browser a cookie for this one try
//!    and sends them on to `/oauth/authorize`.
//! 3. They come back to `/_hallkeep/back` with a code. It counts only with the cookie of the same try,
//!    so nobody can be signed in as someone else by a link. Then they get the cookie of 1 and go
//!    where they were going.
//!
//! **Everything else refuses.** No path is let through because of what it is called, and whatever
//! goes wrong is a no. The decision is asked anew for each request and is the last thing that is read
//! before the answer.
//!
//! **Being there.** What is let through counts as a sign of the person, noted about once a minute
//! after the answer is certain. What is refused does not.
//!
//! **What a proxy says counts only once it is known to be one of the app's.** Until then it could be
//! anybody who says it. See [`proxy`] and [`question`].

use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::extract::State;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use hallkeep_core::{
    ASKED_BY_CADDY, ASKED_BY_ENVOY, ASKED_BY_NGINX, ASKED_BY_TRAEFIK, AccessStorage, Attempt,
    CameFrom, ConnectedFrom, Connections, FrontChecks, FrontSession, Granted, Guarded, MayTry,
    OWN_PATH, Outage, Reason, Sessions, SignIns, There, Tries, Try, decide_while_there, origin_of,
};
use hallkeep_keys::{Binding, Cookies, Keys, KeysNow, TokenKind, TokenType};
use serde_json::{Map, Value, json};
use time::{Duration, OffsetDateTime};
use url::Url;

mod answer;
mod own_pages;
mod proxy;
mod question;

use answer::{Refusal, protect};
use question::{Question, Way, has_sent_ours, key_shown};

/// How long the signed token is good for. The app gets another with each request.
const TOKEN_LASTS: Duration = Duration::MINUTE;

/// What the app is told, in headers that the proxy hands on.
const PERSON: &str = "hallkeep-person";
const NAME: &str = "hallkeep-name";
const EMAIL: &str = "hallkeep-email";
const GROUPS: &str = "hallkeep-groups";
const ROLES: &str = "hallkeep-roles";
const ORGANIZATION: &str = "hallkeep-organization";
const ORGANIZATION_NAME: &str = "hallkeep-organization-name";
const TOKEN: &str = "hallkeep-token";

/// What it needs of the database.
pub trait Storage:
    FrontChecks + Connections + SignIns + Sessions + AccessStorage + Tries + Clone + 'static
{
}

impl<S> Storage for S where
    S: FrontChecks + Connections + SignIns + Sessions + AccessStorage + Tries + Clone + 'static
{
}

/// The page that a person can see on the way, which is drawn elsewhere so that all of Hallkeep's look
/// the same. `asked` is the headers of whoever is to read it.
pub trait Pages: Clone + Send + Sync + 'static {
    /// A sign-in was finished before, is too old, or was begun in another browser.
    fn over(&self, asked: &HeaderMap) -> Response;
}

#[derive(Clone)]
struct App<S, P> {
    storage: S,
    keys: KeysNow,
    pages: P,
    /// Read once: it never changes after setup.
    issuer: Arc<OnceLock<Arc<str>>>,
}

/// `keys` sign what the app is told.
pub fn routes<S: Storage, P: Pages>(storage: S, keys: KeysNow, pages: P) -> Router {
    let app = App {
        storage,
        keys,
        pages,
        issuer: Arc::default(),
    };
    let ask = |way| {
        any(
            move |State(app): State<App<S, P>>, request: Parts| async move {
                app.check(way, &request).await
            },
        )
    };
    Router::new()
        .route(ASKED_BY_NGINX, ask(Way::Nginx))
        .route(ASKED_BY_CADDY, ask(Way::Forwarded))
        .route(ASKED_BY_TRAEFIK, ask(Way::Forwarded))
        .route(&format!("{ASKED_BY_ENVOY}/"), ask(Way::Envoy))
        .route(&format!("{ASKED_BY_ENVOY}/{{*path}}"), ask(Way::Envoy))
        .route(own_pages::OVER, get(own_pages::over::<S, P>))
        .route(
            &format!("{OWN_PATH}sign-in"),
            any(own_pages::sign_in::<S, P>),
        )
        .route(&format!("{OWN_PATH}back"), any(own_pages::back::<S, P>))
        .with_state(app)
}

/// The values of `Cookie`. An app can have cookies with other letters in them than ours, and with those
/// beside it ours still has to be found.
fn cookies_sent(headers: &HeaderMap) -> Vec<String> {
    let sent = headers.get_all(header::COOKIE).into_iter();
    sent.map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
        .collect()
}

/// Where someone signs in who was on the way to `target`.
fn sign_in_at(host: &str, target: &str) -> Option<String> {
    let mut to = Url::parse(&origin_of(host)).ok()?;
    to.set_path(&format!("{OWN_PATH}sign-in"));
    if own_pages::can_go_back_to(target) {
        to.query_pairs_mut().append_pair("to", target);
    }
    Some(to.into())
}

impl<S: Storage, P: Pages> App<S, P> {
    async fn check(&self, way: Way, request: &Parts) -> Response {
        let (method, uri, headers) = (&request.method, &request.uri, &request.headers);
        let question = match Question::read(way, method, uri, headers, ASKED_BY_ENVOY) {
            Ok(question) => question,
            Err(unclear) => {
                tracing::info!(
                    code = "question_unclear",
                    missing = unclear.0,
                    "a proxy asked about a request without saying clearly for what: what is missing is not there, is there twice or cannot be read"
                );
                return Refusal::Unclear.answer(false, false);
            }
        };
        match self.judge(&question, &Asks::of(request)).await {
            Ok(response) => response,
            Err(refusal) => refusal.answer(question.opens_a_page, way != Way::Nginx),
        }
    }

    async fn judge(&self, question: &Question, asks: &Asks<'_>) -> Result<Response, Refusal> {
        let cookies = Cookies::of(&origin_of(&question.host));
        let sent = cookies_sent(asks.headers);
        let sent = || sent.iter().map(String::as_str);
        let cookie = cookies.read(sent(), TokenKind::Front);
        let cookie = cookie.map(|cookie| *cookie.hash().as_bytes());
        let (guarded, session) = self.of_a_proxy(&question.host, cookie, asks).await?;
        if guarded.refuse_sent_headers && has_sent_ours(asks.headers) {
            tracing::warn!(
                code = "header_sent",
                app = %guarded.app,
                "a request came with a header that only Hallkeep may send: a visitor tried it, or the proxy adds one"
            );
            return Err(Refusal::SentHeaders);
        }
        if question.is_for_us() {
            tracing::warn!(
                code = "own_path_not_sent_on",
                app = %guarded.app,
                "the proxy asks about addresses under /_hallkeep/ and has to send them to Hallkeep"
            );
            return Err(Refusal::OwnPath);
        }
        // To send them to sign in would send them round and round: the other cookie stays.
        if cookies.is_doubled(sent(), TokenKind::Front) {
            return Err(Refusal::CookieTwice);
        }
        let sign_in = || {
            let opens = question.opens_a_page;
            let at = opens.then(|| sign_in_at(&question.host, &question.target));
            Refusal::SignIn {
                sign_in_at: at.flatten(),
            }
        };
        let session = session.filter(|one| one.is_for(&guarded, OffsetDateTime::now_utc()));
        let session = session.ok_or_else(sign_in)?;
        let issuer = self.issuer().await?;
        let keys = self.keys()?;

        // From here on nothing is read: see the crate's documentation.
        let now = OffsetDateTime::now_utc();
        let (person, app_session) = (session.person, session.app_session);
        let decided = decide_while_there(&self.storage, person, app_session, now).await;
        match decided.map_err(Refusal::stored::<S>)? {
            Ok(There { granted, last_seen }) if granted.app().id == guarded.app => {
                let told = tell(&keys, &issuer, &guarded, &session, &granted, now)?;
                if let Some(last_seen) = last_seen {
                    self.note_there(&granted, last_seen, now).await;
                }
                Ok(told)
            }
            Ok(_) => Err(sign_in()),
            Err(refused) => {
                // Not in the audit log: it is asked for every picture of a page.
                tracing::info!(code = refused.reason.code(), app = %guarded.app, "someone was not let through");
                match refused.reason {
                    // Hallkeep's own page says there why it is, and whom to ask.
                    Reason::ProofMissing(_) => Err(sign_in()),
                    _ if question.opens_a_page => Err(sign_in()),
                    _ => Err(Refusal::NoAccess),
                }
            }
        }
    }

    /// Only for someone who is let through. When it fails they seem to have been away for longer than
    /// they were, never for less, so it closes the app to nobody.
    async fn note_there(&self, granted: &Granted, last_seen: OffsetDateTime, now: OffsetDateTime) {
        if let Err(error) = self.storage.note_there(granted, last_seen, now).await {
            tracing::warn!(
                code = "presence_not_noted",
                %error,
                "it could not be noted that someone is at work in an app: they may have to sign in again too early"
            );
        }
    }

    /// The app at this host, for a proxy that is one of its own.
    async fn of_a_proxy(
        &self,
        host: &str,
        cookie: Option<[u8; 32]>,
        asks: &Asks<'_>,
    ) -> Result<(Guarded, Option<FrontSession>), Refusal> {
        let found = self.storage.guarded(host, cookie).await;
        let found = found.map_err(Refusal::stored::<S>)?;
        let key = key_shown(asks.headers);
        match found {
            Some((guarded, session)) if proxy::is_of(&guarded, key, asks.connected_from) => {
                Ok((guarded, session))
            }
            other => {
                let at = other.map(|(guarded, _)| (guarded.owner, guarded.app));
                let app = at.map(|(_, app)| app.to_string());
                tracing::info!(
                    code = "proxy_unknown",
                    app,
                    host,
                    shows_a_key = key.is_some(),
                    from = asks.connected_from.map(|from| from.0.to_string()),
                    "someone asked who is no proxy of an app at this host: compare its key, its address and the host with \"hallkeep front-check show\""
                );
                // A right key is never held back by this, or a stranger could close the app.
                if let Some(key) = key {
                    let attempt = Attempt {
                        what: Try::ProxyKey,
                        about: Some(key.as_bytes()),
                        from: asks.came_from,
                        at,
                        session: None,
                    };
                    let now = OffsetDateTime::now_utc();
                    let may_try = self.storage.may_try(attempt, now).await;
                    if let MayTry::After(wait) = may_try.map_err(Refusal::stored::<S>)? {
                        return Err(Refusal::TooManyTries(wait));
                    }
                }
                Err(Refusal::ProxyUnknown)
            }
        }
    }

    /// The stored one, whatever the request says it was sent to (refusal R14).
    async fn issuer(&self) -> Result<Arc<str>, Refusal> {
        if let Some(issuer) = self.issuer.get() {
            return Ok(issuer.clone());
        }
        let installation = self.storage.installation().await;
        let installation = installation.map_err(Refusal::stored::<S>)?;
        let made = installation.ok_or(Refusal::NotSetUp)?;
        Ok(self.issuer.get_or_init(|| made.issuer.into()).clone())
    }

    /// The keys, when they are fresh enough for what they sign to be checked by the app.
    fn keys(&self) -> Result<Arc<Keys>, Refusal> {
        let keys = self.keys.borrow().clone();
        let fresh = keys.filter(|keys| keys.signer.is_fresh(OffsetDateTime::now_utc()));
        fresh.ok_or_else(|| {
            let why = "there are no signing keys yet, or they were not read for hours";
            match Refusal::failed(why) {
                // It passes: they are looked for again every minute.
                Refusal::Failed { reference, .. } => Refusal::Failed {
                    outage: Some(Outage::Away),
                    reference,
                },
                other => other,
            }
        })
    }
}

/// Who asks, as far as that is not said by the proxy's headers about the visitor.
struct Asks<'a> {
    headers: &'a HeaderMap,
    /// The proxy, if it is one.
    connected_from: Option<ConnectedFrom>,
    came_from: Option<CameFrom>,
}

impl<'a> Asks<'a> {
    fn of(request: &'a Parts) -> Self {
        let extensions = &request.extensions;
        Self {
            headers: &request.headers,
            connected_from: extensions.get().copied(),
            came_from: extensions.get().copied(),
        }
    }
}

/// Lets someone through, with who they are in headers that the proxy hands to the app, and the same in
/// one signed token.
fn tell(
    keys: &Keys,
    issuer: &str,
    guarded: &Guarded,
    session: &FrontSession,
    granted: &Granted,
    now: OffsetDateTime,
) -> Result<Response, Refusal> {
    let profile = &session.profile;
    let Some(subject) = profile.subject else {
        return Err(Refusal::failed(
            "someone has a cookie and no id for the app",
        ));
    };
    // The one in which it was decided, as an app that signs people in by itself is told of it.
    let through = granted.organization();
    let mut claims = Map::from_iter([
        ("sub".to_owned(), json!(subject)),
        ("name".to_owned(), json!(profile.name)),
        ("host".to_owned(), json!(guarded.host)),
        ("roles".to_owned(), json!(granted.roles())),
        (
            "organization".to_owned(),
            json!({ "id": through.id, "name": through.name }),
        ),
    ]);
    if let Some(address) = &profile.address {
        claims.insert("email".to_owned(), json!(address));
    }
    if let Some(groups) = granted.groups() {
        claims.insert("groups".to_owned(), json!(groups));
    }
    let binding = Binding {
        token_type: TokenType::FrontCheck,
        issuer,
        audience: &guarded.client_id,
    };
    let claims = Value::Object(claims);
    let token = keys.signer.sign(&binding, &claims, now, TOKEN_LASTS);
    let token = token.map_err(Refusal::failed)?;

    // Neither a group's name nor a role has a comma in it.
    let list = |all: &std::collections::BTreeSet<String>| {
        all.iter().map(String::as_str).collect::<Vec<_>>().join(",")
    };
    let mut response = ().into_response();
    let headers = response.headers_mut();
    protect(headers);
    for (name, value) in [
        (PERSON, Some(subject.to_string())),
        (NAME, Some(profile.name.clone())),
        (EMAIL, profile.address.clone()),
        (GROUPS, granted.groups().map(list)),
        (ROLES, Some(list(granted.roles()))),
        (ORGANIZATION, Some(through.id.to_string())),
        (ORGANIZATION_NAME, Some(through.name.clone())),
        (TOKEN, Some(token)),
    ] {
        if let Some(value) = value {
            // As UTF-8, where there are letters beyond ASCII. A line break does not fit in a name.
            let value = HeaderValue::from_bytes(value.as_bytes()).map_err(Refusal::failed)?;
            headers.insert(HeaderName::from_static(name), value);
        }
    }
    Ok(response)
}
