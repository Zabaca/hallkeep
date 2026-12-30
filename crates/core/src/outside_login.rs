//! Which outside login proved something, and for whom that counts (ADR 0007).

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Method, OrganizationId, OutsideLoginId};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Taken {
    server: KnownServer,
    by: OrganizationId,
}

/// A server whose address stands in the program, and that nobody who sets up a login can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnownServer {
    Google,
    #[serde(rename = "github")]
    GitHub,
}

impl KnownServer {
    /// Those of which somebody tried that they hand out nothing for a code with another return address than the one
    /// that it was given out for. **None was tried yet,** and only these are opened to an app's customers: whoever makes
    /// the app can have another site at the same client, and hand in here what one of them brought there. How it is
    /// tried is in ticket 44, "The trial of the return address".
    pub const TRIED: &[Self] = &[];

    /// As its kind is stored, or none for a server whose address somebody typed.
    pub fn from_kind(kind: &str) -> Option<Self> {
        match kind {
            "google" => Some(Self::Google),
            "github" => Some(Self::GitHub),
            _ => None,
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::GitHub => "github",
        }
    }

    /// What it is called where its login was taken. What the organization that set it up calls it is that one's.
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::GitHub => "GitHub",
        }
    }
}

impl OutsideLogin {
    /// The login of an organization's own.
    pub fn of(organization: OrganizationId, id: OutsideLoginId, edition: Uuid) -> Self {
        Self {
            id,
            edition,
            counts_for: CountsFor::Organization(organization),
        }
    }

    /// The same login, as this customer of an app takes it that it was opened to.
    #[must_use]
    pub fn taken(self, server: KnownServer, by: OrganizationId) -> Self {
        Self {
            counts_for: CountsFor::Taken(Taken { server, by }),
            ..self
        }
    }

    /// The one organization that what it proves says anything to.
    pub fn organization(&self) -> OrganizationId {
        match self.counts_for {
            CountsFor::Organization(organization) => organization,
            CountsFor::Taken(taken) => taken.by,
        }
    }

    /// Which server it is, where that organization took it and has not set it up itself.
    pub fn taken_from(&self) -> Option<KnownServer> {
        match self.counts_for {
            CountsFor::Organization(_) => None,
            CountsFor::Taken(taken) => Some(taken.server),
        }
    }

    pub(crate) fn method(&self) -> Method {
        match self.counts_for {
            CountsFor::Organization(_) => Method::OutsideLogin,
            CountsFor::Taken(_) => Method::OutsideLoginOfApp,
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
