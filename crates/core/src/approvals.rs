//! What waits for a person's word before an agent's change is made (ticket 17).

use crate::Storage;

/// What the API needs of the database for it, and for ending an agent.
pub trait Approvals: Storage {}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalFailure {}
