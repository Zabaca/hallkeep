//! OpenID Connect, the connection most apps use: discovery, the published keys, and the routes that
//! turn a sign-in into a code and a code into tokens. It exports its routes for `hallkeep` to
//! mount. It depends on `core`, and on `keys` to sign; never on `store`, `signin` or `api`. What it
//! reads and writes goes through traits in `core`.
//!
//! # From an app and back
//!
//! 1. The app sends the person to `authorize`. Someone who is signed in and may open the app goes back
//!    with a code at once. For anyone else what was understood of the request is kept, and they go to
//!    the sign-in pages, or to the page that says why the app does not open, with nothing in the
//!    address but its id.
//! 2. They come back to [`CONTINUE`], where the kept request is held against the app again, as it is
//!    set by then. It is answered once.
//! 3. The app exchanges the code at `token`, and asks at `userinfo`. One that keeps people signed in
//!    exchanges a refresh token there each time its tokens expire.
//! 4. The person signs out at the app, which sends them to `sign_out`.
//!
//! Someone who looks after an app can try all of it up to the code, at `trial`. That makes nothing.
//!
//! Someone is sent to an app's address only by [`redirect::Back`], which is made only for an address
//! that the app has registered. Everything else that goes wrong ends on a page of our own.
//!
//! **The decision comes last.** Wherever an app gets tokens or is told of someone, whether the person
//! may still open the app is the last thing that is read before the answer. So nobody gets a token or an answer once it was said
//! elsewhere that their access is gone: whatever is asked after that is not decided by what was
//! read before it.

use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::extract::{DefaultBodyLimit, Request};
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::Response;
use axum::routing::get;
use axum::{Router, routing::post};
use hallkeep_core::{
    AccessStorage, AskedAt, CameFrom, ConnectedApp, Connections, Explains, OidcAddresses, Sessions,
    SignIns, Tokens, Tries, Waiting,
};
use hallkeep_keys::{Keys, KeysNow, new_reference};
use time::{Duration, OffsetDateTime};

mod authorize;
mod claims;
mod cors;
mod discovery;
#[cfg(any(test, feature = "fuzz"))]
pub mod fuzz;
mod held;
mod parameters;
mod problem;
mod redirect;
mod refresh;
mod sign_out;
mod token;
mod trial;
mod tries;
mod userinfo;
mod wanted;

pub use authorize::{Choose, Choosing};
pub use problem::PageProblem;
pub use sign_out::SignedOut;
pub use trial::{Trial, TrialFault};

use authorize::no_head;
use problem::{Failed, Wrong};

/// Where a person comes back to from the sign-in pages.
pub const CONTINUE: &str = "/oauth/continue";

/// Where an admin tries an app: "/oauth/try?client_id=...", or with all that the app sends.
const TRY: &str = "/oauth/try";

/// Where they come back to when they had to sign in first.
const TRIED: &str = "/oauth/tried";

/// Where a person comes back to from the page that asks whether to sign out.
const SIGNED_OUT: &str = "/oauth/signed-out";

/// How long an ID token and an access token are good for (ADR 0007).
const TOKEN_LASTS: Duration = Duration::minutes(5);
/// How long an app has to exchange a code.
const CODE_LASTS: Duration = Duration::seconds(60);

/// What this needs of the database.
pub trait Storage:
    Connections
    + SignIns
    + Waiting
    + Sessions
    + AccessStorage
    + Tries
    + Tokens
    + Explains
    + Clone
    + 'static
{
}

impl<S> Storage for S where
    S: Connections
        + SignIns
        + Waiting
        + Sessions
        + AccessStorage
        + Tries
        + Tokens
        + Explains
        + Clone
        + 'static
{
}

/// The pages that a person can see on the way, which are drawn elsewhere so that all of Hallkeep's
/// look the same. `asked` is the headers of whoever is to read it.
pub trait Pages: Clone + Send + Sync + 'static {
    fn problem(&self, problem: PageProblem, asked: &HeaderMap) -> Response;

    /// Asks through which of their organizations someone opens an app.
    fn choose(&self, choosing: Choosing) -> Response;

    /// Says that they are signed out, with the way back to the app if there is one.
    fn signed_out(&self, signed_out: SignedOut) -> Response;

    /// Shows an admin what came of trying an app.
    fn tried(&self, trial: Trial) -> Response;
}

#[derive(Clone)]
struct App<S, P> {
    storage: S,
    pages: P,
    keys: KeysNow,
    /// Read once: it never changes after setup.
    issuer: Arc<OnceLock<Arc<str>>>,
    /// Where the app came with what is being answered, for what is written down of it.
    asked_at: AskedAt,
    /// Where that came from, because there is an end to what is written down for one network.
    from: Option<CameFrom>,
}

pub fn routes<S: Storage, P: Pages>(storage: S, pages: P, keys: KeysNow) -> Router {
    let app = App {
        storage,
        pages,
        keys,
        issuer: Arc::default(),
        asked_at: AskedAt::SignIn,
        from: None,
    };
    let for_scripts = Router::new()
        .route(
            OidcAddresses::DISCOVERY,
            get(discovery::document::<S, P>).fallback(cors::method),
        )
        .route(
            OidcAddresses::KEYS,
            get(discovery::keys::<S, P>).fallback(cors::method),
        )
        .route(
            OidcAddresses::TOKEN,
            post(token::exchange::<S, P>).fallback(cors::method),
        )
        .route(
            OidcAddresses::REVOCATION,
            post(held::revoke::<S, P>).fallback(cors::method),
        )
        .route(
            OidcAddresses::USERINFO,
            get(userinfo::get::<S, P>)
                .post(userinfo::post::<S, P>)
                .fallback(cors::method),
        )
        .route_layer(from_fn_with_state(app.clone(), cors::allow::<S, P>));
    Router::new()
        .route(
            OidcAddresses::AUTHORIZATION,
            get(authorize::by_get::<S, P>)
                .post(authorize::by_post::<S, P>)
                .head(async || no_head("GET, POST")),
        )
        .route(
            CONTINUE,
            get(authorize::go_on::<S, P>).head(async || no_head("GET")),
        )
        .route(
            OidcAddresses::SIGN_OUT,
            get(sign_out::by_get::<S, P>)
                .post(sign_out::by_post::<S, P>)
                .head(async || no_head("GET, POST")),
        )
        .route(SIGNED_OUT, get(sign_out::done::<S, P>))
        .route(TRY, get(trial::begin::<S, P>).head(async || no_head("GET")))
        .route(
            TRIED,
            get(trial::go_on::<S, P>).head(async || no_head("GET")),
        )
        // Not for a script: it needs the app's secret.
        .route(OidcAddresses::INTROSPECTION, post(held::introspect::<S, P>))
        .merge(for_scripts)
        .layer(DefaultBodyLimit::max(parameters::LONGEST))
        .layer(from_fn(protect))
        .with_state(app)
}

/// None of this is kept, but for what says so itself, and no address is told to where someone goes
/// next: ours can hold what an app sent.
async fn protect(request: Request, next: Next) -> Response {
    const PROTECTION: [(HeaderName, HeaderValue); 3] = [
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ),
    ];
    let mut response = next.run(request).await;
    for (name, value) in PROTECTION {
        response.headers_mut().entry(name).or_insert(value);
    }
    response
}

impl<S: Storage, P: Pages> App<S, P> {
    fn at(self, asked_at: AskedAt) -> Self {
        Self { asked_at, ..self }
    }

    fn from(self, from: Option<Extension<CameFrom>>) -> Self {
        let from = from.map(|Extension(from)| from);
        Self { from, ..self }
    }

    /// The stored one, whatever the request says it was sent to (refusal R14). None before setup.
    async fn issuer(&self) -> Result<Option<Arc<str>>, Failed> {
        if let Some(issuer) = self.issuer.get() {
            return Ok(Some(issuer.clone()));
        }
        let installation = self.storage.installation().await;
        let Some(made) = installation.map_err(Failed::stored::<S>)? else {
            return Ok(None);
        };
        Ok(Some(self.issuer.get_or_init(|| made.issuer.into()).clone()))
    }

    /// The same, for what is asked by an app or with a token of its. With a secret it is the app that asks,
    /// or someone to whom it gave the token, and that waits in a line of the app. Anyone can say that they
    /// are an app without one, so what they ask with a token is that of the person who signed in.
    fn asked_by(&self, app: &ConnectedApp) -> Self {
        let mut asks = self.clone();
        if app.secret.is_some() {
            asks.storage = self.storage.asked_by(app.app.id);
        }
        asks
    }

    /// The keys, when they are fresh enough for what they sign to be checked by others.
    fn keys(&self, now: OffsetDateTime) -> Result<Arc<Keys>, Failed> {
        let keys = self.keys.borrow().clone();
        let fresh = keys.filter(|keys| keys.signer.is_fresh(now));
        fresh.ok_or_else(|| Failed {
            // It passes: they are looked for again every minute.
            outage: Some(hallkeep_core::Outage::Away),
            ..Failed::new("there are no signing keys yet, or they were not read for hours")
        })
    }

    async fn app(&self, client_id: Option<&str>) -> Result<Option<ConnectedApp>, Failed> {
        // Ours are shorter, and the database takes no text with a zero in it.
        let could_be = |id: &&str| id.len() <= 200 && !id.chars().any(char::is_control);
        let Some(client_id) = client_id.filter(could_be) else {
            return Ok(None);
        };
        let app = self.storage.connected_app(client_id).await;
        app.map_err(Failed::stored::<S>)
    }

    /// Writes down what was wrong with a request of an app that the person reads of on a page, and gives
    /// the number it is found by.
    async fn note(&self, app: Option<&ConnectedApp>, wrong: &Wrong) -> Result<String, Failed> {
        self.write_down(app, wrong, false).await
    }

    /// The same for what is said to the app.
    async fn note_told(&self, app: Option<&ConnectedApp>, wrong: &Wrong) -> Result<String, Failed> {
        self.write_down(app, wrong, true).await
    }

    async fn write_down(
        &self,
        app: Option<&ConnectedApp>,
        wrong: &Wrong,
        is_told: bool,
    ) -> Result<String, Failed> {
        let reference = new_reference().map_err(Failed::new)?;
        let event = wrong.event(app.map(|app| app.app.clone()), self.asked_at, is_told);
        let owner = app.map(|app| app.owner);
        let noted = self
            .storage
            .app_request_refused(
                owner,
                wrong.person.as_deref().copied(),
                &event,
                &reference,
                self.from,
            )
            .await;
        Ok(self.noted(noted, reference))
    }

    /// The reference to tell. What is wrong was found out before it is written down, so it is said also
    /// when the database went away in between. The reference then finds the line in the program's own
    /// log.
    fn noted(&self, noted: Result<(), S::Error>, reference: String) -> String {
        match noted {
            Ok(()) => reference,
            Err(error) => Failed::stored::<S>(error).reference.unwrap_or(reference),
        }
    }
}
