//! Hallkeep for agents that speak the Model Context Protocol, over HTTP and as `hallkeep mcp`
//! (ticket 17). It exports its routes for `hallkeep` to mount. It depends on `core`, and on `keys`
//! for tokens; never on `store`.
//!
//! A tool asks the API, over [`Asks`], and has no other way to anything.
//!
//! Over HTTP an agent shows a token, which it gets when a person lets it in ([`LettingIn`]), or the key
//! that it was given. The tokens are made here, for this address, by an authorization server of its own
//! beside the one for apps: so none of an app works here, and none of these with an app or the API.

use axum::Router;
use hallkeep_core::{AgentSignIns, Asking, KeyStorage, Tries};

mod asks;
mod data;
mod http;
mod letting_in;
mod own;
mod program;
mod requests;
mod server;
mod token;
mod tools;
mod within;

pub use asks::{Answer, Ask, Asks, Method, NotDone};
pub use hallkeep_core::marks::KEEPS_MARKS;
pub use letting_in::LettingIn;
pub use program::ReadsAddresses;
pub use server::over_stdio;

/// Where agents come to, which is also what their tokens are for.
fn resource(issuer: &str) -> String {
    format!("{issuer}/mcp")
}

/// The authorization server that makes those tokens, as it calls itself.
fn authorizes_as(issuer: &str) -> String {
    format!("{issuer}/mcp")
}

/// What it needs of the database.
pub trait Storage: KeyStorage + AgentSignIns + Tries + Asking + Clone + 'static {}

impl<S> Storage for S where S: KeyStorage + AgentSignIns + Tries + Asking + Clone + 'static {}

/// The part of the page at `/connect` that is the protocol's.
pub fn letting_in<S: Storage, R: ReadsAddresses>(storage: S, reads: R) -> LettingIn<S, R> {
    LettingIn {
        storage,
        reads,
        asked: letting_in::Asked::default(),
    }
}

/// What an agent's program calls. `issuer` is the address that people reach Hallkeep at, and `api` the
/// API that the tools ask.
pub fn routes<S: Storage>(storage: S, issuer: &str, api: Router) -> Router {
    http::routes(storage, issuer, api)
}
