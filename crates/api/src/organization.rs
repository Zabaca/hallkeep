//! The organization's settings and rules, its apps' roles, and opening an app to another (ticket
//! 14).

use hallkeep_core::OrganizationFailure;

use crate::problem::Problem;
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

impl From<OrganizationFailure> for Problem {
    fn from(why: OrganizationFailure) -> Self {
        match why {}
    }
}
