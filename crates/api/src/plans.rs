//! Exporting, planning and applying configuration files (ticket 16).

use hallkeep_core::PlanFailure;

use crate::problem::Problem;
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

impl From<PlanFailure> for Problem {
    fn from(why: PlanFailure) -> Self {
        match why {}
    }
}
