//! Apps that know nothing of sign-ins, and are closed by the proxy before them (ticket 15).

use crate::Storage;

/// What the front check needs of the database, and the API to set one up.
pub trait FrontChecks: Storage {}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrontCheckFailure {}
