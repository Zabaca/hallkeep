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
    /// Accounts that the app has in its list and that do not read, such as one without an id.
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unclear {
    /// Several accounts have their address, or our id for them.
    SeveralAccounts(Vec<AccountId>),
    /// The one account is just as much that of others here, who are named.
    SeveralPeople(Vec<MembershipId>),
    /// The account with their address has an id from us that is another person's here.
    SomebodyElses(MembershipId),
}
