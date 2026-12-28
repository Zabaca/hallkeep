//! Accounts in an app that wait for a person by name, and the yes to them (ticket 33).

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::saml::words;
use crate::{MembershipId, Named};

/// For how many somebody can say yes at once, when it is the same for all of them.
pub const ANSWERED_AT_ONCE: usize = 100;

words!(
    /// What a yes to somebody's account means.
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    YesTo {
        /// It is theirs, with all addresses that are in it, and is kept as it should be from now on.
        Theirs = "theirs",
        /// The same for one that another system looks after, or that was somebody's who has left: our id takes the place of
        /// the one in it, where the app lets it.
        TakeOver = "take_over",
        /// The same for one that is known as somebody else's here, who has it no more after that.
        HandOver = "hand_over",
        /// It is theirs, and is closed.
        TurnOff = "turn_off",
        /// It is theirs, and is deleted for good.
        Delete = "delete",
    }
);

/// Which question somebody has read, as SHA-256 of what is kept of it. With anything in it changed it is another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read(pub [u8; 32]);

/// Somebody whose account waits for a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub member: Named<MembershipId>,
    pub since: OffsetDateTime,
    /// What a yes would mean. None where nobody can say it here: something has to be put right in the app first.
    pub answer: Option<YesTo>,
    /// Whether it names somebody else here. Then it is answered by itself, by whoever has read both names.
    pub is_alone: bool,
    pub read: Read,
    /// JSON of the crate `scim`'s `Waits`. None for an agent, which gets no address out of an app that nobody here
    /// wrote.
    pub waits: Option<String>,
}
