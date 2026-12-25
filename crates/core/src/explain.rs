//! What happened on the way to an app, told step by step (ticket 18).

use crate::Storage;

/// What `oidc` needs of the database to write it down, and the API to tell it.
pub trait Explains: Storage {}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExplainFailure {}
