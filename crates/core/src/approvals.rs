//! What waits for a person's word before an agent's change is made (ticket 17).

use time::OffsetDateTime;

use crate::{Acting, KeyId, MembershipId, Storage};

/// Whose keys end in one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysOf {
    /// All there are, also the one that this is asked with.
    Organization,
    /// Those that a member made, and those made with one of them, and so on: whoever has stolen one can
    /// have made others. It goes by the agent that made a key, so what someone else's key for the
    /// same agent made ends as well.
    Person(MembershipId),
}

/// What the API needs of the database for it, and for ending an agent.
pub trait Approvals: Storage {
    /// Ends every key that works, and says which. No new one slips past: one that is being made is
    /// there before and ends too, or whoever makes it is refused after. Nothing ends when one of them
    /// has a higher role than whoever asks. An owner has the highest.
    fn end_keys(
        &self,
        by: &Acting,
        whose: KeysOf,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<KeyId>, Self::Error>> + Send;
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalFailure {}
