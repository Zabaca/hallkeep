//! Which outside login proved something, and for whom that counts (ADR 0007).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{OrganizationId, OutsideLoginId};

/// An outside login through which somebody came, as it was set up at that moment.
///
/// What it proved counts only while the login is still there, turned on, and set up as it was. The store
/// leaves out of a session whatever was proven by one that is not, so whoever has a proof by it at hand need
/// not ask again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideLogin {
    pub id: OutsideLoginId,
    /// Another one after every change of the login, and never one that was there before.
    pub edition: Uuid,
    counts_for: CountsFor,
}

/// For whom an outside login says who somebody is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CountsFor {
    /// The organization that set it up, and nobody else: whoever runs the server that it leads to could come
    /// as anybody.
    Organization(OrganizationId),
    Taken(Taken),
}

/// A login that another organization set up for the customers of its app, and that one of those took. What it
/// proves counts for that customer.
///
/// That is only for a server whose address stands in the program. Of a login with an address that somebody
/// typed there is none, because it has no [`KnownServer`]:
///
/// ```compile_fail,E0618
/// let typed = hallkeep_core::KnownServer::Google("https://login.example.com");
/// ```
///
/// Nobody can take a login yet, so there is no value of this type at all:
///
/// ```compile_fail,E0451
/// # use hallkeep_core::{KnownServer, OrganizationId, Taken};
/// let taken = Taken { server: KnownServer::Google, by: OrganizationId::new(), nobody_yet: todo!() };
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub server: KnownServer,
    pub by: OrganizationId,
    nobody_yet: NobodyYet,
}

/// A server whose address stands in the program, and that nobody who sets up a login can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnownServer {
    Google,
    GitHub,
}

/// Goes when there is a way to take a login, together with whatever checks that it was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum NobodyYet {}

impl OutsideLogin {
    /// The login of an organization's own.
    pub fn of(organization: OrganizationId, id: OutsideLoginId, edition: Uuid) -> Self {
        Self {
            id,
            edition,
            counts_for: CountsFor::Organization(organization),
        }
    }

    /// The one organization that what it proves says anything to.
    pub fn organization(&self) -> OrganizationId {
        match &self.counts_for {
            CountsFor::Organization(organization) => *organization,
            CountsFor::Taken(taken) => match taken.nobody_yet {},
        }
    }
}

#[cfg(test)]
impl OutsideLogin {
    /// The one that this organization has in a test.
    pub(crate) fn only(organization: OrganizationId) -> Self {
        let id = OutsideLoginId::from_uuid(organization.as_uuid());
        Self::of(organization, id, Uuid::nil())
    }
}
