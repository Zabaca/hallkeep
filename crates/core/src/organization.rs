//! An organization's own settings and rules, its apps' roles, and which other organizations an app is
//! open to (ticket 14).

use crate::Storage;

/// What the API needs of the database for them.
pub trait Organizations: Storage {}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrganizationFailure {}
