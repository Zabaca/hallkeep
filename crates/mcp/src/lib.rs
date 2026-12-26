//! Hallkeep for agents that speak the Model Context Protocol, over HTTP and as `hallkeep mcp`
//! (ticket 17). It exports its routes for `hallkeep` to mount. It depends on `core`, and on `keys`
//! for tokens; never on `store`.
//!
//! A tool asks the API, over [`Asks`], and has no other way to anything.

use axum::Router;
use hallkeep_core::{AccessStorage, Approvals, KeyStorage, Management, Sessions, SignIns, Tries};
use hallkeep_keys::KeysNow;

mod asks;
mod data;
mod server;
mod tools;

pub use asks::{Answer, Ask, Asks, Method, NotDone};
pub use server::over_stdio;

/// What it needs of the database.
pub trait Storage:
    Management + KeyStorage + AccessStorage + Sessions + SignIns + Tries + Approvals + Clone + 'static
{
}

impl<S> Storage for S where
    S: Management
        + KeyStorage
        + AccessStorage
        + Sessions
        + SignIns
        + Tries
        + Approvals
        + Clone
        + 'static
{
}

/// There is nothing at them yet. `keys` check the token that a person's program shows.
pub fn routes<S: Storage>(_: S, _: KeysNow) -> Router {
    Router::new()
}
