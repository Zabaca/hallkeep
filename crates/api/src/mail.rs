//! How the organization sends its mail (ticket 13).

use hallkeep_core::MailFailure;

use crate::problem::Problem;
use crate::{Route, Storage};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    Vec::new()
}

impl From<MailFailure> for Problem {
    fn from(why: MailFailure) -> Self {
        match why {}
    }
}
