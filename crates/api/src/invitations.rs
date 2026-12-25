//! Inviting people, and changing and ending memberships (ticket 13).

use hallkeep_core::InvitationFailure;

use crate::problem::Problem;
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

impl From<InvitationFailure> for Problem {
    fn from(why: InvitationFailure) -> Self {
        match why {}
    }
}
