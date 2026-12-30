//! The pages on which a person proves who they are: setup, passkeys, sign-in, sign-out, and the
//! errors people see on the way. They are plain HTML made on the server (ADR 0008). It exports its
//! routes for `hallkeep` to mount. It depends on `core`, and on `keys` for tokens; never on
//! `store`, `oidc` or `api`. What it reads and writes goes through traits in `core`.
//!
//! Every link and redirect is made from the stored issuer. `Host` and what a proxy says about it are
//! never read, so a visitor cannot choose where a link leads (refusal R14).
//!
//! To send someone here to sign in, keep a [`PendingRequest`](hallkeep_core::PendingRequest) and send
//! them to `/sign-in?request=<id>`. They come back to its `continue_at` with the same id, and what
//! the request holds is never in an address.

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{get, post};
use hallkeep_core::{
    AccessStorage, Approvals, Approves, Asks, CustomerLogins, Customers, Invitations, LetsAgentsIn,
    Means, Moves, OutsideLogins, OutsideNew, OutsidePeople, OutsideSaml, Sessions, SignIns,
    SignUps, Tries, Waiting,
};
use hallkeep_keys::{KeyRing, KeysNow};
use hallkeep_outside::Sends;
use hallkeep_sign_up::Domains;
use tokio::sync::Notify;

mod address;
mod answer_page;
mod approvals;
mod asking;
mod assets;
mod coming;
mod connect;
mod hashing;
mod home;
mod invitations;
mod means;
mod moves;
mod outside;
mod outside_saml;
mod pages;
mod passkeys;
mod picture;
mod problem;
mod recover;
mod setup;
mod sign_in;
mod sign_out;
mod sign_up;
mod site;
mod steps;
mod trial;
mod tries;
mod turns;
mod when;

pub use address::{BadAddress, PublicAddress};
pub use answer_page::AnswerPage;
pub use pages::{ChoosePage, preview};
pub use problem::Problem;
pub use sign_out::SignedOutPage;
pub use trial::{ByRequest, InAnswer, KeptOut, NotAsked, Told as TrialTold, TrialFault, TrialPage};

use hashing::Hashing;
use passkeys::NewPasskeys;

/// More than any of these pages sends (refusal R55): the most is a reason of 500 letters that take twelve
/// signs each in a form, a list of some hundred agents to end, or a new passkey. What is read of a form with
/// very many names in it takes many times its length.
const LONGEST_BODY: usize = 16 * 1024;

/// What the pages need of the database.
pub trait Storage:
    SignIns
    + Waiting
    + Sessions
    + AccessStorage
    + Tries
    + Means
    + Invitations
    + Customers
    + CustomerLogins
    + SignUps
    + Approvals
    + Moves
    + Asks
    + OutsideLogins
    + OutsideNew
    + OutsidePeople
    + OutsideSaml
    + Clone
    + 'static
{
}

impl<S> Storage for S where
    S: SignIns
        + Waiting
        + Sessions
        + AccessStorage
        + Tries
        + Means
        + Invitations
        + Customers
        + CustomerLogins
        + SignUps
        + Approvals
        + Moves
        + Asks
        + OutsideLogins
        + OutsideNew
        + OutsidePeople
        + OutsideSaml
        + Clone
        + 'static
{
}

/// What every handler has.
#[derive(Clone)]
struct App<S> {
    storage: S,
    address: Arc<PublicAddress>,
    set_up: Arc<Notify>,
    keys: KeysNow,
    /// For what is kept sealed, such as the secret of a second step.
    ring: Arc<KeyRing>,
    /// Whether the installation has a mail server. Without one, nothing is offered that needs a letter.
    sends_mail: bool,
    /// What the operator says of the addresses of whoever signs up.
    domains: Arc<Domains>,
    hashing: Hashing,
    new_passkeys: NewPasskeys,
    saml: Arc<outside_saml::Reads>,
}

/// What the rest of the program does for the pages.
pub struct Others<A, L, O> {
    /// What the operator says of the addresses of whoever signs up.
    pub domains: Domains,
    /// Makes the changes of agents that a person allows.
    pub approves: A,
    /// Lets in the programs that they say yes to.
    pub lets_in: L,
    /// Asks the servers of outside logins.
    pub sends: O,
}

/// The pages. `address` counts until setup has stored it, and `set_up` is told when that is done:
/// setup ends when the first of `keys` is there.
pub fn routes<S: Storage>(
    storage: S,
    address: PublicAddress,
    set_up: Arc<Notify>,
    keys: KeysNow,
    ring: Arc<KeyRing>,
    sends_mail: bool,
    others: Others<impl Approves, impl LetsAgentsIn, impl Sends + Send + 'static>,
) -> Router {
    let app = App {
        storage,
        address: Arc::new(address),
        set_up,
        keys,
        ring,
        sends_mail,
        domains: Arc::new(others.domains),
        hashing: Hashing::new(),
        new_passkeys: NewPasskeys::default(),
        saml: Arc::default(),
    };
    Router::new()
        .route("/", get(home::front::<S>))
        .route("/apps", get(home::apps::<S>))
        .route("/no-access", get(home::no_access::<S>))
        .route("/no-access/ask", post(asking::ask::<S>))
        .route("/apps/ask", post(asking::ask_again::<S>))
        .route(
            "/sign-in",
            get(sign_in::page::<S>).post(sign_in::page_again::<S>),
        )
        .route("/sign-in/start", post(sign_in::start::<S>))
        .route("/sign-in/finish", post(sign_in::finish::<S>))
        .route(
            "/sign-out",
            get(sign_out::page::<S>).post(sign_in::out::<S>),
        )
        .route(
            "/passkeys/new",
            get(home::passkey_page::<S>).post(home::passkey_page_again::<S>),
        )
        .route("/passkeys/new/start", post(home::passkey_start::<S>))
        .route("/passkeys/new/finish", post(home::passkey_finish::<S>))
        .route("/recover", get(recover::ask::<S>).post(recover::asked::<S>))
        .route("/recover/asked", get(recover::sent::<S>))
        .route(
            "/recover/{link}",
            get(recover::page::<S>).post(recover::page_again::<S>),
        )
        .route("/recover/{link}/start", post(recover::start::<S>))
        .route("/recover/{link}/finish", post(recover::finish::<S>))
        .route(
            "/recover/{link}/second-step",
            post(recover::second_step::<S>),
        )
        .route(
            "/recover/{link}/password",
            get(recover::password_page::<S>).post(recover::password::<S>),
        )
        .route(
            "/setup/{link}",
            get(setup::page::<S>).post(setup::page_again::<S>),
        )
        .route("/setup/{link}/start", post(setup::start::<S>))
        .route("/setup/{link}/finish", post(setup::finish::<S>))
        .merge(means::routes())
        .merge(invitations::routes())
        .merge(sign_up::routes())
        .merge(approvals::routes(others.approves))
        .merge(moves::routes())
        .merge(connect::routes(others.lets_in))
        .merge(outside::routes(others.sends))
        .merge(coming::routes())
        .merge(outside_saml::routes())
        .method_not_allowed_fallback(async || Problem::Method)
        .route_layer(from_fn_with_state(app.clone(), site::enter::<S>))
        .merge(outside_saml::route_for_strangers())
        .route("/assets/{version}/{folder}/{file}", get(assets::send))
        .route(
            "/look/picture/{organization}/{file}",
            get(picture::send::<S>),
        )
        .fallback(async || Problem::NotFound)
        .layer(DefaultBodyLimit::max(LONGEST_BODY))
        .layer(from_fn(problem::dress))
        .with_state(app)
}
