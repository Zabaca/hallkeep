//! Approving what an agent asked for, and ending an agent (ticket 17).

use hallkeep_core::ApprovalFailure;

use crate::problem::Problem;
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

impl From<ApprovalFailure> for Problem {
    fn from(why: ApprovalFailure) -> Self {
        match why {}
    }
}
