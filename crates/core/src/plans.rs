//! Changes from configuration files: planned first, then applied as planned (ticket 16).

use crate::Storage;

/// What the API needs of the database for them.
pub trait Plans: Storage {}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanFailure {}
