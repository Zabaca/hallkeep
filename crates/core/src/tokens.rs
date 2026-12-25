//! Refresh tokens, and the ends of sign-ins to apps (ticket 11).

use crate::Storage;

/// What `oidc` needs of the database for them.
pub trait Tokens: Storage {}
