//! Setting up front checks (ticket 15).

use hallkeep_core::FrontCheckFailure;

use crate::problem::Problem;
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

impl From<FrontCheckFailure> for Problem {
    fn from(why: FrontCheckFailure) -> Self {
        match why {}
    }
}
