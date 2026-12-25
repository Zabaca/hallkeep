//! The front check: a proxy asks here about every request to an app that knows nothing of sign-in
//! (ticket 15). It exports its routes for `hallkeep` to mount. It depends on `core`, and on `keys`
//! for tokens; never on `store`, `oidc` or `signin`.

use axum::Router;
use hallkeep_core::{AccessStorage, FrontChecks, Sessions, SignIns, Tries};
use hallkeep_keys::KeysNow;

/// What it needs of the database.
pub trait Storage:
    FrontChecks + SignIns + Sessions + AccessStorage + Tries + Clone + 'static
{
}

impl<S> Storage for S where
    S: FrontChecks + SignIns + Sessions + AccessStorage + Tries + Clone + 'static
{
}

/// There is nothing at them yet. `keys` sign what the app is told.
pub fn routes<S: Storage>(_: S, _: KeysNow) -> Router {
    Router::new()
}
