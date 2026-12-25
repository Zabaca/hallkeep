//! Explaining a sign-in and trying one (ticket 18).

use hallkeep_core::ExplainFailure;

use crate::problem::Problem;
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

impl From<ExplainFailure> for Problem {
    fn from(why: ExplainFailure) -> Self {
        match why {}
    }
}
