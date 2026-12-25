//! Accepting an invitation (ticket 13). What can go wrong on these pages is
//! a [`Told`](crate::problem::Told) of this module's own.

use axum::Router;

use crate::{App, Storage};

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
}
