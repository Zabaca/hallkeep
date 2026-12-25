//! Exporting, planning and applying configuration files (ticket 16).

use axum::http::HeaderValue;
use hallkeep_core::PlanFailure;

use crate::problem::Problem;
use crate::route::Call;
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

/// Asked before every change, by the route's id: what the header `Hallkeep-Warning` of the answer
/// says when a file sets what is changed here.
///
/// NOBODY IS WARNED until ticket 16 writes this.
pub async fn warning<S: Storage>(_: &str, _: &Call<S>) -> Result<Option<HeaderValue>, Problem> {
    Ok(None)
}

impl From<PlanFailure> for Problem {
    fn from(why: PlanFailure) -> Self {
        match why {}
    }
}
