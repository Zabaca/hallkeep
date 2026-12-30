//! The two sides that are held against each other: who should have an account, and what the app has.

use std::collections::BTreeSet;
use std::fmt;

use hallkeep_core::provisioning::{NotTheirs, compared};
use hallkeep_core::{MembershipId, is_unseen};
use serde::{Deserialize, Serialize};

use crate::matching;

/// The app's own id for an account. It is the app that chose it, so there is one only when it is short and
/// plain, and it is never put into an address as it is. In some apps it is an address, so `Debug` does not
/// show it.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AccountId(String);

/// What the app calls an account can be no id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("This cannot be the id of an account in an app.")]
pub struct UnfitId;

const LONGEST_ID: usize = 255;

impl TryFrom<String> for AccountId {
    type Error = UnfitId;

    fn try_from(id: String) -> Result<Self, UnfitId> {
        // Either would lead to another address.
        let leads_away = matches!(id.as_str(), "" | "." | "..");
        let is_plain = |letter: char| !letter.is_control() && !is_unseen(letter);
        if leads_away || id.len() > LONGEST_ID || !id.chars().all(is_plain) {
            return Err(UnfitId);
        }
        Ok(Self(id))
    }
}

impl From<AccountId> for String {
    fn from(id: AccountId) -> Self {
        id.0
    }
}

impl fmt::Debug for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccountId")
    }
}

impl AccountId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Somebody here, as far as this app goes. `Debug` shows none of their addresses.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// Our id for them in the app, `externalId`. It is their membership's, so two organizations that use
    /// the same app do not show it that they share the person (ADR 0002).
    pub id: MembershipId,
    /// The account that was made or matched for them before. It says where to look, and whose the account
    /// there is by now is asked each time.
    pub account: Option<AccountId>,
    /// What is known as theirs in this app: every address that the app was told for them, and every address
    /// and user name that stood in an account when a person said yes to it for them. Nothing else, least of
    /// all what [`App::take`](crate::App::take) happens to give back, where somebody else's may stand by
    /// then. An address that is not among them is a [`StrangeAddress`](crate::StrangeAddress), and one yes
    /// settles it, until somebody else shows that address here. An app that does not say whose an account is
    /// can give its id to somebody else, and then none of these fits it any more. Nothing of it is sent.
    #[serde(default)]
    pub known_as: Vec<String>,
    /// The id from somewhere else that this account has, where a person said yes to it and the app never takes
    /// ours in its place ([`ExternalIds::KeptAsMade`](crate::ExternalIds::KeptAsMade)). With that id the
    /// account counts as one without any. With another one it does not.
    #[serde(default)]
    pub other_id: Option<String>,
    /// An account of theirs that was turned off, and that a person is still to say yes to before it is deleted. Any other
    /// one that is closed asks for nothing when they should have none.
    #[serde(default)]
    pub turned_off: Option<AccountId>,
    /// Accounts of which somebody has said that they are not this person's.
    #[serde(default)]
    pub not_theirs: Vec<NotTheirs>,
    pub should: Should,
}

impl Person {
    /// The person as they are to be kept once somebody has said yes to this account for them, as they read it
    /// then: its id, its addresses and its user name, and the id from somewhere else that is in it.
    pub fn after_a_yes_to(&self, account: &AppAccount) -> Self {
        let mut person = self.clone();
        let names = account.addresses.iter().chain([&account.user_name]);
        for name in names.filter(|name| !name.is_empty()) {
            if !person.known_as.contains(name) {
                person.known_as.push(name.clone());
            }
        }
        person.account = Some(account.id.clone());
        let is_ours = |id: &&String| matching::is_ours(id, self);
        person.other_id = account.external_id.clone().filter(|id| !is_ours(&id));
        person
    }
}

impl fmt::Debug for Person {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut person = f.debug_struct("Person");
        person.field("id", &self.id).field("account", &self.account);
        person.field("should", &self.should).finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Should {
    /// Have an account, with this in it.
    Have(Profile),
    /// Have none that is open. Their address is not asked for, because none is closed by address.
    HaveNone,
}

/// What an app is told of a person. `Debug` shows none of it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Theirs and verified, or the one that the organization shows. It becomes the main one in `emails`, and
    /// `userName` where the app is told no other.
    pub address: String,
    /// What the app hears as their name when they sign in, where that is not the address: what they signed in with at the
    /// login server that the app had before. Then it is `userName`, since the app finds them by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_name: Option<String>,
    pub name: String,
    /// The first and the last name, where the organization has said them. What is there is told as it is, and
    /// nothing is told in the place of what is not. Whoever lacks one gets no account in an app that cannot do
    /// without ([`Unclear::NoFullName`](crate::Unclear::NoFullName)).
    #[serde(default)]
    pub given_name: Option<String>,
    #[serde(default)]
    pub family_name: Option<String>,
}

impl fmt::Debug for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Profile")
    }
}

impl Profile {
    /// What stands in `userName`.
    pub(crate) fn called(&self) -> &str {
        self.user_name.as_deref().unwrap_or(&self.address)
    }

    /// The first and the last name, as the app is told them.
    pub(crate) fn in_two(&self) -> (Option<&str>, Option<&str>) {
        let is_said = |part: &&str| !part.trim().is_empty();
        let given = self.given_name.as_deref().filter(is_said);
        (given, self.family_name.as_deref().filter(is_said))
    }
}

/// An account as the app says it is. Nothing of it is longer than a line, and a letter that nobody sees is
/// written as U+FFFD. `Debug` shows whether it is open.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppAccount {
    pub id: AccountId,
    pub external_id: Option<String>,
    /// Empty where the app does not say.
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

impl AppAccount {
    /// Every address that leads to it, in the form in which two ways to write one are the same: the domain
    /// as `xn--`, and all in small letters.
    pub fn leads_from(&self) -> BTreeSet<String> {
        let all = self.addresses.iter().chain([&self.user_name]);
        all.filter_map(|address| compared(address)).collect()
    }

    /// The addresses in it that are not known as this person's, as the app has them. A [`Step`](crate::Step)
    /// has them already. This is for an account that a person is asked about otherwise, as in
    /// [`Unclear::AnotherId`](crate::Unclear::AnotherId). Who else is here is not known to it.
    pub fn strange_to(&self, person: &Person) -> Vec<String> {
        matching::strange(person, self, |_| false)
    }
}

impl fmt::Debug for AppAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = if self.is_open { "open" } else { "closed" };
        write!(f, "AppAccount({state})")
    }
}
