//! What would be done, before anything is.

use std::fmt;

use hallkeep_core::MembershipId;
use serde::{Deserialize, Serialize};

use crate::{AccountId, AppAccount, Profile};

/// All that would be done in an app, and what is left alone. It can be kept, and shown again as it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    /// One for each person who was asked about, in that order.
    pub steps: Vec<(MembershipId, Step)>,
    /// There, and nobody's here. They are only shown: no step is about one of them.
    pub not_known: Vec<AppAccount>,
    /// Accounts that the app counts and that were not read: one without an id, or one that it left out.
    pub unread: usize,
    /// Of the app's address, its ways, what closing is, the people and the accounts.
    pub print: Print,
}

/// What a preview was worked out from, as SHA-256. Whoever says yes says it to this.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Print(pub(crate) [u8; 32]);

impl fmt::Display for Print {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Print {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// What is to be done for one person. It holds the account as it was read, so that taking the step can
/// tell whether it still is so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// The account is as it should be. `by` says how it is known, and the caller keeps its id.
    Matched {
        account: AppAccount,
        by: By,
    },
    /// There is none.
    Make(Profile),
    Change {
        account: AppAccount,
        by: By,
        /// Never empty. That a closed account is opened again is one of them.
        differences: Vec<Difference>,
    },
    Close {
        account: AppAccount,
        by: By,
    },
    /// They should have none, and none that is open is known.
    Nothing,
    /// It cannot be told whose account it is. Only this person is left alone: the others go on.
    Unclear(Unclear),
}

impl Step {
    /// The account that is there, where one is.
    pub fn account(&self) -> Option<&AppAccount> {
        match self {
            Self::Matched { account, .. }
            | Self::Change { account, .. }
            | Self::Close { account, .. } => Some(account),
            Self::Make(_) | Self::Nothing | Self::Unclear(_) => None,
        }
    }

    /// Whether this would take over an account that nothing but an address leads to: somebody made it, and
    /// not from here. After the first preview nobody looks at each step any more, so whoever takes them by
    /// itself lets one like this wait for a person.
    pub fn is_new_to_us(&self) -> bool {
        match self {
            Self::Matched { by, .. } | Self::Change { by, .. } | Self::Close { by, .. } => {
                *by == By::Address
            }
            Self::Make(_) | Self::Nothing | Self::Unclear(_) => false,
        }
    }

    /// The id that the account has from somewhere else, where it has one: another system looks after it,
    /// or did.
    pub fn foreign_id(&self, person: MembershipId) -> Option<&str> {
        let id = self.account()?.external_id.as_deref()?;
        (id != person.as_uuid().to_string()).then_some(id)
    }
}

/// How an account is known to be somebody's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// It was theirs before.
    Account,
    /// It has our id for them.
    ExternalId,
    /// It has their address, and nothing says that it is somebody else's. Only for who should have one.
    Address,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub field: Field,
    /// None where the app says nothing.
    pub from: Option<String>,
    pub to: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    ExternalId,
    UserName,
    /// The main address in `emails`.
    Address,
    Name,
    GivenName,
    FamilyName,
    /// Whether it is open.
    Active,
}

/// Why it cannot be told whose an account is.
///
/// Two addresses are the same as everywhere in Hallkeep: each is brought into the form that `core`'s
/// `mail_address` gives it, where a domain in another alphabet is written as `xn--`, and then capitals do
/// not count. What that takes for no address is nobody's. An account has all the addresses in `emails`, and
/// its `userName` where that is one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unclear {
    /// Several accounts have their address, or our id for them.
    SeveralAccounts(Vec<AccountId>),
    /// Others here have the same address, or the one account is just as much theirs. They are named.
    SeveralPeople(Vec<MembershipId>),
    /// The account with their address is known to be another person's here.
    SomebodyElses(MembershipId),
}
