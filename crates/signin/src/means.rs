//! The other ways to sign in, the second step, recovery codes, and a person's page about their own
//! (ticket 12). What can go wrong on these pages is
//! a [`Told`](crate::problem::Told) of this module's own.

use axum::Router;

use crate::{App, Storage};

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
}
