//! Accounts in an app that wait for a person by name, and the yes to them (ticket 33).

use std::fmt;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::StillUsed;
use crate::saml::words;
use crate::{EntryId, MembershipId, Named};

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

/// What took an app from somebody, as the log has it: one group that was removed can be behind many who wait at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub entry: EntryId,
    pub at: OffsetDateTime,
    /// One of [`Event::KINDS`](crate::Event::KINDS).
    pub kind: String,
    /// The group that led them to the app, where it was by one.
    pub group: Option<String>,
    /// Who did it, by the name they had then.
    pub by: Option<String>,
}

/// Somebody whose account waits for a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub member: Named<MembershipId>,
    pub since: OffsetDateTime,
    /// What a yes would mean. None where nobody can say it here: something has to be put right in the app first.
    pub answer: Option<YesTo>,
    /// Whether it names somebody else here. Then it is answered by itself, by whoever has read both names.
    pub is_alone: bool,
    /// Of somebody who should have none. None where the log does not say.
    pub lost: Option<Lost>,
    /// Whose the account was here until now, whom a yes takes it from, or whose id is in it and who has left.
    pub had_by: Option<Named<MembershipId>>,
    /// Others here who have one of the addresses in it.
    pub beside: Vec<Named<MembershipId>>,
    /// Whether somebody still uses the account without this organization: whose it is or was, or whose address is in it. Who
    /// it is, and whether they belong here, is not said beyond the names above. None where the question names no single
    /// account and nothing is known: that nobody uses them is not said then.
    pub used: Option<StillUsed>,
    pub read: Read,
    /// JSON of the crate `scim`'s `Waits`. None for an agent, which gets no address out of an app that nobody here
    /// wrote.
    pub waits: Option<String>,
}

impl Waiting {
    /// Whether no yes counts ([`ProvisioningFailure::StillUsed`](super::ProvisioningFailure::StillUsed)).
    pub fn takes_no_yes(&self) -> bool {
        self.used.is_some_and(|used| used.takes_no(self.answer))
    }
}

/// Which account it is that somebody is asked about, as the app shows it, for whoever says yes to what an agent asks for.
/// The log does not have it, and no agent is told it: nobody here wrote it. `Debug` shows whose it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountShown {
    pub member: MembershipId,
    /// The app's own id of it.
    pub id: String,
    pub name: Option<String>,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub addresses: Vec<String>,
}

impl fmt::Debug for AccountShown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AccountShown({:?})", self.member)
    }
}
