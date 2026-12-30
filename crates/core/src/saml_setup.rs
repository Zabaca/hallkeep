//! What it takes to set an app up with SAML, beside what is kept of it: whatever reads and makes the documents,
//! opens what is sealed and reaches others (ticket 32e-2). The API knows none of these. `saml-sign-in` does
//! this, and `hallkeep` hands it on.

use std::collections::BTreeSet;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::{
    NewSamlKey, OrganizationId, SamlAddress, SamlApp, SamlCertificate, SamlConnection, SamlKeyId,
    SamlKeys, SamlNameAsked, TheirCertificate, TheirSaml, TheirSamlChange,
};

pub trait SamlSetup: Send + Sync {
    /// A new key for this organization, sealed. It can take a second on a slow machine. What went wrong is for
    /// the log.
    fn new_key(
        &self,
        organization: OrganizationId,
        now: OffsetDateTime,
    ) -> Result<NewSamlKey, String>;

    /// The certificates of an organization that somebody may be shown, the one that signs first. One whose
    /// private half does not open or is not its own is left out, and is in the log.
    fn told(&self, keys: &SamlKeys) -> Vec<(SamlKeyId, SamlCertificateText)>;

    /// An app's certificate, as its settings give it.
    fn certificate(&self, text: &str) -> Result<SamlCertificate, String>;

    /// Whether an app can be saved like this, which the store does not look at.
    fn fits(&self, connection: &SamlConnection) -> Result<(), SamlUnfit>;

    /// Whether an app can be told that somebody is called this.
    fn is_person_id(&self, id: &str) -> bool;

    /// Whether an app would be told more than it takes, of somebody with these groups and roles in it. It is
    /// measured as when they sign in, and nothing of it is left. What went wrong is for the log.
    fn is_too_much(
        &self,
        keys: &SamlKeys,
        app: &SamlApp,
        groups: &BTreeSet<String>,
        roles: &BTreeSet<String>,
    ) -> Result<bool, String>;

    /// What the metadata of an app says, or why it says nothing that can be used.
    fn read(&self, metadata: &str) -> Result<SamlMetadata, String>;

    /// A certificate that an organization's own login server signs with.
    fn their_certificate(&self, text: &str) -> Result<TheirCertificate, String>;

    /// Whether one that was kept says that it may sign others. Many servers say so of their own.
    fn is_authority(&self, der: &[u8]) -> bool;

    /// One that was kept, as people copy it.
    fn certificate_text(&self, der: &[u8]) -> Result<SamlCertificateText, String>;

    /// What of this no login at such a server could be used with. What is not said is no fault, since most of it is
    /// known only later.
    fn unfit_of_theirs(&self, sent: &TheirSamlChange) -> Vec<SamlUnfit>;

    /// What the metadata of an organization's own login server says, or why it says nothing that can be used.
    fn read_theirs(&self, metadata: &str) -> Result<TheirSaml, String>;

    /// The metadata that is at an address, or why there is none.
    fn fetch<'a>(
        &'a self,
        address: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;
}

/// A certificate as somebody copies it from one program into another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlCertificateText {
    pub pem: String,
    pub fingerprint: [u8; 32],
    pub ends_at: OffsetDateTime,
}

/// Why an app cannot be set up like this, and which of its settings it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlUnfit {
    /// As in [`SamlConnection`], or as the log names what changes of an outside login.
    pub field: &'static str,
    pub detail: String,
}

/// What an app's metadata says. Nothing shows that it is the app's, so a person reads it before it is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamlMetadata {
    pub id: String,
    pub addresses: Vec<SamlAddress>,
    pub certificates: Vec<SamlCertificateText>,
    /// Whether the app says that it signs its requests.
    pub signs: bool,
    /// The kinds of name that it takes, the one that it asks for first. Often it says none.
    pub names: Vec<SamlNameAsked>,
}

/// What becomes of those whom two apps know that come to be one place, by an id or an address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlMove {
    /// Of so many apps it was said that they are another account than this one, and no longer is.
    pub apps: u32,
    /// So many people have a name that somebody else has at another app of the same place, and wait until somebody
    /// says whose it is, also where it is said again that the two are two accounts.
    pub people: u32,
    /// One of them is open to another organization, or people came from one to both. What somebody is called
    /// there is not known here, so none of that is counted, and there can be some.
    pub of_others: bool,
    /// The first few of those who wait, by their names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub who: Vec<String>,
    /// The other apps where the name is somebody's, by their titles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub at: Vec<String>,
    /// One of those has an address of this one. There a name is one person's, whatever is said of the two.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub one_address: bool,
}

/// What a change of how an app is connected brings with it, for whoever changes it to read before and after.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SamlDoes {
    pub moves: SamlMove,
    /// The other apps that have the id which this one gets, by their titles. They count as one app then.
    pub same_id: Vec<String>,
    /// So many people the app knows by what they are called there now, and they are called something else.
    pub renamed: u32,
}
