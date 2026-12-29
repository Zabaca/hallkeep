//! Signing in to apps by SAML (ticket 32). `saml` reads and signs, `keys` opens what is sealed, `core`
//! judges, and here they come together. It knows no database: what is stored is an argument, or is asked for
//! through traits in `core`.
//!
//! An app sends somebody with a request, or they come from the page of their apps. [`routes`] has the way
//! from there to an answer that a page of ours posts:
//!
//! 1. The request is held against the app that it names, which has to be the organization's (refusal R49).
//! 2. Whoever has to sign in is sent to the pages of `signin`, with the request kept for their browser alone.
//! 3. [`decide_access`](hallkeep_core::decide_access) says whether they may open the app.
//! 4. The store writes down that they do and says what the app is told, all from one moment.
//! 5. The answer is signed, and names the way to sign in that the app asked for, or there is none (R48).

use std::sync::Arc;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Extension};
use axum::http::HeaderMap;
use axum::middleware::from_fn;
use axum::response::Response;
use axum::routing::get;
use hallkeep_core::{
    AccessStorage, CameFrom, Connections, OfApp, SamlApps, SamlLogins, Sessions, SignIns, Tries,
    Waiting,
};
use hallkeep_keys::KeyRing;
use hallkeep_visits::{Choosing, Issuer, Visits, no_head, protect};

mod answer;
mod app;
mod kept;
mod keys;
mod problem;
mod setup;
mod signing;
mod trial;
mod visit;
mod ways;

pub use app::{NoApp, Unfit, app, certificate, fits, from_which};
/// Whether an app can be told that somebody is called this.
pub use hallkeep_saml::is_name as is_person_id;
pub use kept::{KeptRequest, LONGEST_KEPT};
pub use keys::{Certificates, KeyError, certificates, metadata, new_key, open};
pub use problem::PageProblem;
pub use setup::{ReadsMetadata, Setup};
pub use trial::{KeptOut, Trial, TrialFault, WouldBeTold};

/// Where a person comes back to from the sign-in pages.
pub const CONTINUE: &str = "/saml/continue";
/// And whoever tries an app.
const TRIED: &str = "/saml/tried";

/// Bytes of a form with a request in it. The longest request that is read has 88 KB as a form writes it, and
/// real ones have a few thousand.
const LONGEST_FORM: usize = 96 * 1024;

/// What this needs of the database.
pub trait Storage:
    SamlApps
    + SamlLogins
    + Connections
    + SignIns
    + Waiting
    + Sessions
    + AccessStorage
    + Tries
    + Clone
    + 'static
{
}

impl<S> Storage for S where
    S: SamlApps
        + SamlLogins
        + Connections
        + SignIns
        + Waiting
        + Sessions
        + AccessStorage
        + Tries
        + Clone
        + 'static
{
}

/// An answer on its way to an app. Whoever posts it is signed in there, so it goes into no log.
pub struct Posting {
    /// This server's address.
    pub issuer: String,
    /// The app's title.
    pub app: String,
    /// Whose the app is, and how it looks.
    pub of: Option<OfApp>,
    /// The one address of the app's that this answer is for.
    pub address: String,
    /// The field `SAMLResponse`.
    pub answer: String,
    /// The app's own, given back as it came.
    pub relay_state: Option<String>,
}

/// The pages that a person can see on the way, which are drawn elsewhere so that all of Hallkeep's look the
/// same. `asked` is the headers of whoever is to read it.
pub trait Pages: Clone + Send + Sync + 'static {
    fn problem(&self, problem: PageProblem, asked: &HeaderMap) -> Response;

    /// Asks through which of their organizations someone opens an app.
    fn choose(&self, choosing: Choosing) -> Response;

    /// Sends the browser on to the app with the answer.
    fn post(&self, posting: Posting) -> Response;

    /// What came of a test sign-in. Only whoever looks after the app sees it.
    fn tried(&self, trial: Trial) -> Response;
}

#[derive(Clone)]
struct Visiting<S, P> {
    storage: S,
    pages: P,
    ring: Arc<KeyRing>,
    signing: signing::Signing,
    /// Read once: it never changes after setup.
    issuer: Issuer,
    /// Where it came from, because there is an end to what is written down for one network.
    from: Option<CameFrom>,
}

pub fn routes<S: Storage, P: Pages>(storage: S, pages: P, ring: Arc<KeyRing>) -> Router {
    let visiting = Visiting {
        storage,
        pages,
        ring,
        signing: signing::Signing::new(),
        issuer: Arc::default(),
        from: None,
    };
    Router::new()
        .route("/saml/{organization}", get(visit::describe::<S, P>))
        .route("/outside/saml/{login}", get(visit::describe_us::<S, P>))
        .route(
            "/saml/{organization}/sign-in",
            get(visit::by_redirect::<S, P>)
                .post(visit::by_post::<S, P>)
                .head(async || no_head("GET, POST")),
        )
        .route(
            "/saml/{organization}/open/{app}",
            get(visit::begin_here::<S, P>).head(async || no_head("GET")),
        )
        .route(
            "/saml/{organization}/try/{app}",
            get(trial::begin::<S, P>).head(async || no_head("GET")),
        )
        .route(
            TRIED,
            get(trial::go_on::<S, P>).head(async || no_head("GET")),
        )
        .route(
            CONTINUE,
            get(visit::go_on::<S, P>).head(async || no_head("GET")),
        )
        .layer(DefaultBodyLimit::max(LONGEST_FORM))
        .layer(from_fn(protect))
        .with_state(visiting)
}

impl<S: Storage, P: Pages> Visiting<S, P> {
    fn from(self, from: Option<Extension<CameFrom>>) -> Self {
        let from = from.map(|Extension(from)| from);
        Self { from, ..self }
    }

    fn visits(&self) -> Visits<'_, S> {
        Visits {
            storage: &self.storage,
            issuer: &self.issuer,
        }
    }
}
