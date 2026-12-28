//! How one app differs from another. It is data: no app is named in the code.
//!
//! What can be done the same way for all is not in here. A look-up has one filter, always, since some apps
//! take no more, and what an app sends as `"False"` is read as `false`.

use serde::{Deserialize, Serialize};

/// How an app does what the standard leaves open. What is left out is as most apps have it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ways {
    pub external_ids: ExternalIds,
    /// Whether the app keeps `userName` as it was sent, which is the person's address. Some make a name
    /// of their own out of it. Then it is no difference, and nobody is looked for by it.
    pub keeps_user_name: bool,
    /// Whether the app finds an account by `externalId`, also where it writes our id in capitals. Where it
    /// does not, the whole list is read unless the account that is known has our id.
    pub finds_by_external_id: bool,
    pub finds_by_address: FindsByAddress,
    pub changes: Changes,
    /// Whether a closed account still holds its address. Where it does, a closed account with somebody's
    /// address is opened again, unless it has an id from somewhere else, because the app would refuse a
    /// second one. Where it does not, a closed
    /// account is somebody's only if it is known by an id.
    pub closed_holds_address: bool,
    pub names: Names,
    /// Whether the app has groups that can be filled from here. Nothing uses it yet: 33 does.
    pub groups: bool,
    /// Whether the app wants `application/json` where the standard has `application/scim+json`.
    pub plain_json: bool,
}

impl Default for Ways {
    fn default() -> Self {
        Self {
            external_ids: ExternalIds::Kept,
            keeps_user_name: true,
            finds_by_external_id: true,
            finds_by_address: FindsByAddress::Standard,
            changes: Changes::Patch,
            closed_holds_address: true,
            names: Names::InTwo,
            groups: true,
            plain_json: false,
        }
    }
}

/// How an account is found by one of its addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindsByAddress {
    /// By `emails.value`.
    Standard,
    /// By `email`, a name that the standard does not have.
    Email,
    /// Not at all, or only as the app itself writes it, capitals and all. The whole list is read, so that
    /// no account is made beside one that is there.
    Never,
}

/// What becomes of `externalId`, our id for a person. It is sent with every new account, because some apps
/// refuse one without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalIds {
    /// The app keeps it, and takes another one later.
    Kept,
    /// It stays what it was when the account was made. One that was there before stays
    /// without ours. That is no difference, and nothing in it ever says that it is theirs.
    KeptAsMade,
    /// An account is known by the app's id and by address alone.
    NotKept,
}

/// How an account is changed, and closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Changes {
    /// PATCH, with one operation for each field, which names it.
    Patch,
    /// PATCH, with one operation that has all fields as its value and names none.
    PatchTogether,
    /// PUT, for an app that takes no PATCH. It erases what is left out, so the account is read right
    /// before, and everything that the app said of it goes back with it.
    Put,
}

/// What an app is told of somebody's name. Hallkeep keeps it as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Names {
    /// Whole, and in two as well, since many apps refuse an account without both. Where nobody said which
    /// is which, the last word is taken as the family's. That is wrong for many people, so a preview shows
    /// it like everything else.
    InTwo,
    /// Whole, and in two only where somebody said which is which.
    Whole,
}

/// What is done with an account that somebody should no longer have.
///
/// It is not one of the [`Ways`], which can come with a template: that something is deleted is what a person
/// has said of this one app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Closing {
    /// `active` is set to `false`. The app keeps what is theirs, and it can be opened again.
    #[default]
    Deactivate,
    /// It is deleted, with what the app deletes along with it. When the app refuses that, nothing else is
    /// tried, as nothing else falls back to this.
    Delete,
}
