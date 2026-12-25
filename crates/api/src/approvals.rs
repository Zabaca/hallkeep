//! Approving what an agent asked for, and ending an agent (ticket 17).

use hallkeep_core::ApprovalFailure;

use crate::problem::Problem;
use crate::route::{Answer, Call};
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

/// Asked before every change, by the route's id. An answer here says that the change waits for a
/// person's word, and then it is not made.
///
/// NOTHING WAITS until ticket 17 writes this: an agent does at once whatever its role may.
pub async fn waits<S: Storage>(_: &str, _: &Call<S>) -> Result<Option<Answer>, Problem> {
    Ok(None)
}

impl From<ApprovalFailure> for Problem {
    fn from(why: ApprovalFailure) -> Self {
        match why {}
    }
}
