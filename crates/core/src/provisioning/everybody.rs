//! Whom an account in an app can belong to besides the one that is asked about.
//!
//! An account is one person's only when it is nobody else's, so whatever says whose one is has to be given all the
//! others. A list with somebody missing would still say something, and nobody would see that it is wrong. So this
//! is a type of its own, which only the store can fill.

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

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
    /// has left for as long as an account in it is known as theirs. All of it is from one moment.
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
    /// The app's id of the account that is known as theirs.
    pub account: Option<String>,
    pub known_as: Vec<String>,
    pub other_id: Option<String>,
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
    by_account: HashMap<String, Vec<usize>>,
    by_id: HashMap<Uuid, Vec<usize>>,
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
        let all = storage.everybody_rows(owner, app).await?;
        let by_address = places(&all, |one| compared(one.address.as_ref()?));
        let by_account = places(&all, |one| one.account.clone());
        let by_id = places(&all, |one| match one.who {
            Who::Member(id) => Some(id.as_uuid()),
            Who::Invited(_) => None,
        });
        Ok(Self {
            all,
            by_address,
            by_account,
            by_id,
        })
    }

    /// Whoever has this address, which is in the form of [`compared`].
    pub fn with_address(&self, address: &str) -> impl Iterator<Item = &Somebody> {
        self.at(self.by_address.get(address))
    }

    /// Whose account this was the last time that anything was kept of it.
    pub fn with_account(&self, id: &str) -> impl Iterator<Item = &Somebody> {
        self.at(self.by_account.get(id))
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

fn places<K: Eq + Hash>(
    all: &[Somebody],
    key: impl Fn(&Somebody) -> Option<K>,
) -> HashMap<K, Vec<usize>> {
    let mut places: HashMap<K, Vec<usize>> = HashMap::new();
    for (at, one) in all.iter().enumerate() {
        if let Some(key) = key(one) {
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
