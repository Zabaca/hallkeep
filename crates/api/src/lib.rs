//! The one API for changing an organization, used alike by the console, the command and agents
//! (ADR 0005), with its OpenAPI description. It exports its routes for `hallkeep` to mount. It
//! depends on `core`, and on `keys` for the keys callers show; never on `store`, `oidc` or
//! `signin`. What it reads and writes goes through traits in `core`.
//!
//! A route is one [`Route`] in the list of its module. There it says the permission it needs, what it
//! takes and what it answers, and nothing else has to be done for it to be checked, served and
//! described. After a change to one, `docs/api/openapi.json` is written again:
//!
//! ```text
//! HALLKEEP_WRITE=1 cargo test -p hallkeep --test api description
//! ```

use std::any::Any;
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodFilter, MethodRouter, any, get, on};
use hallkeep_core::provisioning::{AppSetup, AsksPeople, Previews, Provisioning};
use hallkeep_core::{
    AccessStorage, AfterRestore, Answers, Approvals, Arrivals, Asking, CustomerLogins, Customers,
    Departures, Domains, DrawsPreview, Explains, FrontChecks, Installation, Invitations,
    KeyStorage, LeaveDates, Looks, Mailing, Management, Means, Organizations, OutsideLogins, Plans,
    Postbox, ReadsRecords, SamlApps, SamlLogins, SamlSetup, Sessions, SignIns, SignUps, Tries,
};
use hallkeep_keys::KeyRing;
use tower_http::catch_panic::CatchPanicLayer;

mod access;
mod approvals;
mod apps;
mod asking;
mod at_customer;
mod caller;
mod customers;
mod departures;
mod description;
mod domains;
mod explain;
mod fields;
mod front_check;
mod groups;
mod invitations;
mod json;
mod keys;
mod known_again;
mod leave_dates;
mod limits;
mod log;
mod looks;
mod mail;
mod me;
mod not_come;
mod organization;
mod outside_accounts;
mod outside_logins;
mod people;
mod plans;
mod problem;
mod provisioning;
mod recovery;
mod restored;
mod route;
mod rules;
mod saml;
mod saml_keys;
mod secrets;
mod settings;
mod shown;
mod sign_ups;
mod templates;

pub use approvals::Approver;
pub use description::description;
pub use problem::{Code, Fault, Problem};
pub use route::Route;

/// What the API needs of the database.
pub trait Storage:
    Management
    + KeyStorage
    + AccessStorage
    + Sessions
    + SignIns
    + Tries
    + Asking
    + Means
    + Invitations
    + Departures
    + LeaveDates
    + Mailing
    + Organizations
    + SignUps
    + Customers
    + CustomerLogins
    + Domains
    + FrontChecks
    + Looks
    + Plans
    + Approvals
    + Arrivals
    + AfterRestore
    + Explains
    + Answers
    + SamlApps
    + SamlLogins
    + OutsideLogins
    + Provisioning
    + Previews
    + AsksPeople
    + Clone
    + 'static
{
}

impl<S> Storage for S where
    S: Management
        + KeyStorage
        + AccessStorage
        + Sessions
        + SignIns
        + Tries
        + Asking
        + Means
        + Invitations
        + Departures
        + LeaveDates
        + Mailing
        + Organizations
        + SignUps
        + Customers
        + CustomerLogins
        + Domains
        + FrontChecks
        + Looks
        + Plans
        + Approvals
        + Arrivals
        + AfterRestore
        + Explains
        + Answers
        + SamlApps
        + SamlLogins
        + OutsideLogins
        + Provisioning
        + Previews
        + AsksPeople
        + Clone
        + 'static
{
}

/// What every request has.
struct App<S> {
    storage: S,
    /// For what is kept sealed.
    ring: Arc<KeyRing>,
    post: Arc<dyn Postbox>,
    /// What knows SAML, and reaches the metadata of apps.
    saml: Arc<dyn SamlSetup>,
    draws: Arc<dyn DrawsPreview>,
    /// What knows SCIM, and reaches apps.
    provisioning: Arc<dyn AppSetup>,
    /// What asks DNS about an organization's domain.
    records: Arc<dyn ReadsRecords>,
    tests: Arc<mail::Tests>,
    /// Read once: it never changes after setup.
    issuer: OnceLock<Arc<str>>,
    callers: limits::Callers,
    exports: Arc<log::Exports>,
    desks: Arc<plans::Desks>,
}

impl<S: Storage> App<S> {
    async fn issuer(&self) -> Result<Arc<str>, Problem> {
        if let Some(issuer) = self.issuer.get() {
            return Ok(issuer.clone());
        }
        let installation = self.storage.installation().await.map_err(caller::failed)?;
        let Installation { issuer, .. } = installation.ok_or_else(|| {
            Problem::new(
                Code::NotSetUp,
                "This Hallkeep has no organization and no owner yet, so there is nothing to call.",
                "Open the link that it printed when it started, or print another with \"hallkeep setup-link\" on its machine.",
            )
        })?;
        Ok(self.issuer.get_or_init(|| issuer.into()).clone())
    }
}

/// Every route there is.
pub fn table<S: Storage>() -> Vec<Route<S>> {
    [
        me::routes(),
        people::routes(),
        groups::routes(),
        apps::routes(),
        templates::routes(),
        access::routes(),
        keys::routes(),
        log::routes(),
        invitations::routes(),
        departures::routes(),
        leave_dates::routes(),
        mail::routes(),
        organization::routes(),
        known_again::routes(),
        sign_ups::routes(),
        customers::routes(),
        at_customer::routes(),
        front_check::routes(),
        looks::routes(),
        plans::routes(),
        approvals::routes(),
        explain::routes(),
        not_come::routes(),
        restored::routes(),
        recovery::routes(),
        asking::routes(),
        saml_keys::routes(),
        saml::routes(),
        outside_logins::routes(),
        outside_accounts::routes(),
        provisioning::routes(),
        domains::routes(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// What the names in the paths of these stand for.
fn names() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    [
        invitations::NAMES,
        mail::NAMES,
        organization::NAMES,
        front_check::NAMES,
        looks::NAMES,
        plans::NAMES,
        templates::NAMES,
        approvals::NAMES,
        explain::NAMES,
        asking::NAMES,
        log::NAMES,
        saml_keys::NAMES,
        customers::NAMES,
        outside_logins::NAMES,
        outside_accounts::NAMES,
        provisioning::NAMES,
        domains::NAMES,
    ]
    .into_iter()
    .flatten()
}

/// The API. Its routes and whoever makes what a person allowed share what they hold.
pub struct Api<S> {
    app: Arc<App<S>>,
    table: Vec<Arc<Route<S>>>,
}

impl<S: Storage> Api<S> {
    pub fn new(
        storage: S,
        ring: Arc<KeyRing>,
        post: Arc<dyn Postbox>,
        saml: Arc<dyn SamlSetup>,
        draws: Arc<dyn DrawsPreview>,
        provisioning: Arc<dyn AppSetup>,
        records: Arc<dyn ReadsRecords>,
    ) -> Self {
        Self {
            app: Arc::new(App {
                storage,
                ring,
                post,
                saml,
                draws,
                provisioning,
                records,
                tests: Arc::default(),
                issuer: OnceLock::new(),
                callers: limits::Callers::default(),
                exports: Arc::default(),
                desks: Arc::default(),
            }),
            table: table().into_iter().map(Arc::new).collect(),
        }
    }

    pub fn approver(&self) -> Approver<S> {
        Approver::new(self.app.clone(), &self.table)
    }

    /// Everything under `/api`.
    pub fn routes(&self) -> Router {
        mounted(&self.app, &self.table)
    }
}

fn mounted<S: Storage>(app: &Arc<App<S>>, table: &[Arc<Route<S>>]) -> Router {
    let description: Arc<str> = description::description::<S>().to_string().into();
    let mut router = Router::new().route(
        "/openapi.json",
        get(async move || {
            (
                [(header::CONTENT_TYPE, "application/json")],
                description.to_string(),
            )
        }),
    );
    for route in table {
        let path = route.whole_path();
        let path = path.trim_start_matches("/api");
        router = router.route(path, serve(route.clone(), app.clone()));
    }
    let router = router
        .method_not_allowed_fallback(async || {
            Problem::new(
                Code::MethodNotAllowed,
                "There is something at this address, and it does not take this method.",
                "The header \"Allow\" of this answer names those it takes. To change something, use PATCH and not PUT.",
            )
        })
        .fallback(async || route::no_route())
        .layer(CatchPanicLayer::custom(panicked));
    Router::new()
        .nest("/api", router)
        // The one address under it that nesting leaves out.
        .route("/api/", any(async || route::no_route()))
        .layer(from_fn(dress))
}

fn serve<S: Storage>(route: Arc<Route<S>>, app: Arc<App<S>>) -> MethodRouter {
    // Every method that is used here has a filter, and `every_route_is_served` calls them all.
    let method = MethodFilter::try_from(route.method.clone()).unwrap_or(MethodFilter::GET);
    on(method, move |request: Request| {
        route.clone().answer(app.clone(), request)
    })
}

/// The panic itself has been written to the log by then.
fn panicked(_: Box<dyn Any + Send>) -> Response {
    Problem::failed("a request made the API panic").into_response()
}

/// An answer can hold a secret or names, so it is kept nowhere, and is never taken for a page.
async fn dress(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let mut say = |name, value| headers.insert(name, HeaderValue::from_static(value));
    say(header::CACHE_CONTROL, "no-store");
    say(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    say(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; frame-ancestors 'none'",
    );
    response
}
