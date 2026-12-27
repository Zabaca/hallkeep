//! The two sides that are held against each other: who should have an account, and what the app has.

use hallkeep_core::MembershipId;
use serde::{Deserialize, Serialize};

/// The app's own id for an account. It is the app that chose it, so it is kept only when it is short and
/// plain, and it is never put into an address as it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(pub(crate) String);

impl AccountId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Somebody here, as far as this app goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// Our id for them in the app, `externalId`. It is their membership's, so two organizations that use
    /// the same app do not show it that they share the person (ADR 0002).
    pub id: MembershipId,
    /// The account that is known to be theirs, since it was made or matched before.
    pub account: Option<AccountId>,
    pub should: Should,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Should {
    /// Have an account, with this in it.
    Have(Profile),
    /// Have none that is open. Their address is not asked for, because none is closed by address.
    HaveNone,
}

/// What an app is told of a person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Theirs and verified, or the one that the organization shows. It becomes `userName` and the one
    /// address in `emails`.
    pub address: String,
    pub name: String,
}

/// An account as the app says it is. What people read of it is cut and cleaned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppAccount {
    pub id: AccountId,
    pub external_id: Option<String>,
    pub user_name: String,
    /// All of `emails`, the main one first.
    pub addresses: Vec<String>,
    /// `displayName`, or else the one in `name`.
    pub name: Option<String>,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    /// An app that does not say is taken to mean that it is open.
    pub is_open: bool,
}
