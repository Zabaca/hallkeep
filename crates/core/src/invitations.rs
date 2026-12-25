//! Bringing people into an organization (ticket 13).

use crate::Storage;

/// What the API and the page behind an invitation need of the database.
pub trait Invitations: Storage {}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvitationFailure {}
