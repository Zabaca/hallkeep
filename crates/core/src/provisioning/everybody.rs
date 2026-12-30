//! Whom an account in an app can belong to besides the one that is asked about.
//!
//! An account is one person's only when it is nobody else's, so whatever says whose one is has to be given all the
//! others. A list with somebody missing would still say something, and nobody would see that it is wrong. So this
//! is a type of its own, which only the store can fill.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::Hash;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::NotTheirs;
use crate::{AppId, InvitationId, MembershipId, OrganizationId, Storage, mail_address};

/// Somebody here, as an organization knows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Member(MembershipId),
    /// Nobody yet. The address in the invitation is said to be theirs.
    Invited(InvitationId),
}

impl From<MembershipId> for Who {
    fn from(id: MembershipId) -> Self {
        Self::Member(id)
    }
}

/// Where [`Everybody`] is read. Only the `store` crate implements this.
pub trait EverybodyStorage: Storage {
    /// Each member of the organization and each open invitation, whether or not they have the app, and whoever
    /// has left for as long as an account in it is known as theirs, or was when it was connected before. All of it
    /// is from one moment.
    fn everybody_rows(
        &self,
        owner: OrganizationId,
        app: AppId,
    ) -> impl Future<Output = Result<Vec<Somebody>, Self::Error>> + Send;
}

/// One of them. `Debug` shows none of their addresses.
#[derive(Clone, PartialEq, Eq)]
pub struct Somebody {
    pub who: Who,
    /// The one that the organization shows of them, or that it wrote in the invitation. Whether they have shown
    /// it to be theirs is not asked, so nothing here tells an organization more than it wrote itself. None for
    /// somebody who has left, whom an address leads to nothing any more.
    pub address: Option<String>,
    /// What this app hears as their name when they sign in, where that is not their address. None for somebody who has
    /// left, as with the address.
    pub called: Option<String>,
    /// The app's id of the account that is known as theirs.
    pub account: Option<String>,
    pub known_as: Vec<String>,
    pub other_id: Option<String>,
    /// Accounts of which somebody has said that they are not theirs.
    pub not_theirs: Vec<NotTheirs>,
    /// The app's ids of the accounts that were known as theirs when the app was connected before.
    pub had: Vec<String>,
    /// Whose account is to become theirs, by a yes that counts and that nobody has carried out yet.
    pub gets_from: Option<MembershipId>,
}

impl fmt::Debug for Somebody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Somebody({:?})", self.who)
    }
}

/// Everybody of one organization at one moment, for one of its apps. `Debug` shows how many they are.
pub struct Everybody {
    all: Vec<Somebody>,
    by_address: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<usize>>,
    by_account: HashMap<String, Vec<usize>>,
    by_had: HashMap<String, Vec<usize>>,
    by_id: HashMap<Uuid, Vec<usize>>,
    give_away: HashSet<MembershipId>,
}

impl fmt::Debug for Everybody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Everybody({})", self.all.len())
    }
}

impl Everybody {
    /// It is good for the moment that it was read at. Before something is done in an app it is read again.
    pub async fn read<S: EverybodyStorage>(
        storage: &S,
        owner: OrganizationId,
        app: AppId,
    ) -> Result<Self, S::Error> {
        Ok(Self::of(storage.everybody_rows(owner, app).await?))
    }

    fn of(all: Vec<Somebody>) -> Self {
        let by_address = places(&all, |one| compared(one.address.as_ref()?));
        let by_name = places(&all, |one| {
            let name = one.called.as_ref()?;
            Some(compared(name).unwrap_or_else(|| name.to_lowercase()))
        });
        let by_account = places(&all, |one| one.account.clone());
        let by_had = places(&all, |one| one.had.clone());
        let by_id = places(&all, |one| match one.who {
            Who::Member(id) => Some(id.as_uuid()),
            Who::Invited(_) => None,
        });
        let give_away = all.iter().filter_map(|one| one.gets_from).collect();
        Self {
            give_away,
            all,
            by_address,
            by_name,
            by_account,
            by_had,
            by_id,
        }
    }

    /// The same without this one of them, for an account that somebody has said is theirs no more.
    pub fn without(&self, who: Who) -> Self {
        let all = self.all.iter().filter(|one| one.who != who).cloned();
        Self::of(all.collect())
    }

    /// Whether somebody has said that the account of this person is another one's now. It is left as it is until then.
    pub fn gives_away(&self, id: MembershipId) -> bool {
        self.give_away.contains(&id)
    }

    /// Whether the organization shows both with one address. Then no account can tell them apart.
    pub fn have_one_address(&self, one: Who, other: Who) -> bool {
        let address = |who| {
            let it = self.all.iter().find(|one| one.who == who);
            it.and_then(|one| compared(one.address.as_ref()?))
        };
        address(one).is_some() && address(one) == address(other)
    }

    /// Whoever has this address, which is in the form of [`compared`].
    pub fn with_address(&self, address: &str) -> impl Iterator<Item = &Somebody> {
        self.at(self.by_address.get(address))
    }

    /// Whom the app takes for this one at sign-in. A name that is no address is in small letters.
    pub fn with_name(&self, name: &str) -> impl Iterator<Item = &Somebody> {
        self.at(self.by_name.get(name))
    }

    /// Whose account this was the last time that anything was kept of it.
    pub fn with_account(&self, id: &str) -> impl Iterator<Item = &Somebody> {
        self.at(self.by_account.get(id))
    }

    /// Whose account this was when the app was connected before.
    pub fn who_had(&self, id: &str) -> impl Iterator<Item = &Somebody> {
        self.at(self.by_had.get(id))
    }

    /// Whose id of ours this is, as an app writes it.
    pub fn with_id(&self, id: &str) -> impl Iterator<Item = &Somebody> {
        self.at(Uuid::try_parse(id).ok().and_then(|id| self.by_id.get(&id)))
    }

    fn at(&self, places: Option<&Vec<usize>>) -> impl Iterator<Item = &Somebody> {
        let places = places.into_iter().flatten();
        places.filter_map(|at| self.all.get(*at))
    }
}

fn places<K: Eq + Hash, I: IntoIterator<Item = K>>(
    all: &[Somebody],
    keys: impl Fn(&Somebody) -> I,
) -> HashMap<K, Vec<usize>> {
    let mut places: HashMap<K, Vec<usize>> = HashMap::new();
    for (at, one) in all.iter().enumerate() {
        for key in keys(one) {
            places.entry(key).or_default().push(at);
        }
    }
    places
}

/// The form in which two ways to write one address are the same. None for what is no address.
pub fn compared(address: &str) -> Option<String> {
    let plain = mail_address(address).ok()?;
    Some(plain.to_ascii_lowercase())
}
