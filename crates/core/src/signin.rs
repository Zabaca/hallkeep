//! What the sign-in pages read and keep. They judge, and the store does what it is told.

use std::future::Future;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Look;
use crate::{
    AppId, FullySignedIn, MeansVersion, Mention, OrganizationId, PersonId, RequestId, Role,
    Session, Storage, Takes,
};

/// How long a link from the machine itself is good for.
pub const LINK_LASTS: Duration = Duration::hours(1);
/// The same of the first letter to somebody whom a move from another login server brought, and who was never
/// here. It comes when nobody waits for it, as an invitation does. Whoever has anything to say inside Hallkeep
/// gets none: an admin does not come by a letter alone.
pub const FIRST_LINK_LASTS: Duration = Duration::days(7);

/// What setup made. The first two never change (ADR 0007).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
    /// The issuer: scheme, host and port, without a slash at the end.
    pub issuer: String,
    pub passkey_domain: String,
    /// The title of the organization, when there is only one.
    pub organization: Option<String>,
    /// What any organization here lets people sign in with besides a passkey.
    pub takes: Takes,
}

impl Installation {
    /// What the pages call the place: the organization, or the address when there are several.
    pub fn place(&self) -> &str {
        self.organization.as_deref().unwrap_or(&self.passkey_domain)
    }
}

/// A passkey to keep. What the library knows of it is JSON that only the library reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPasskey {
    pub credential_id: Vec<u8>,
    pub credential: String,
    /// What the person tells it from their others by.
    pub name: String,
}

/// The first organization with its owner.
#[derive(Clone, Debug)]
pub struct NewInstallation {
    pub issuer: String,
    pub passkey_domain: String,
    /// The organization's title.
    pub organization: String,
    /// Made when their passkey was asked for, because the passkey holds it.
    pub person: PersonId,
    pub name: String,
    pub address: String,
    pub passkey: NewPasskey,
}

/// What a person sees of themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    pub name: String,
    pub places: Vec<HomePlace>,
    /// The apps they were given access to. Whether one opens is decided when it is
    /// opened: its organization can still ask for another proof.
    pub apps: Vec<HomeApp>,
    /// When they last came back by a recovery. If that was not them, they are to see it.
    pub recovered_at: Option<OffsetDateTime>,
    /// The addresses that apps are not told yet.
    pub to_show: Vec<ToShow>,
    /// How the page looks: as their organization's do, when they are in one.
    pub look: Look,
}

/// An address that an organization shows of somebody, and that nothing has shown to be theirs, or that they
/// have not said there to be theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToShow {
    /// As in [`crate::OwnAddress`].
    pub id: Uuid,
    pub address: String,
    pub organization: OrganizationId,
    /// The title of that organization.
    pub shown_by: String,
    /// Whether they said there that it is theirs. When they did not, nothing here says whether it is shown to
    /// be: whoever runs an outside login could sign in as them and read it.
    pub is_said: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeApp {
    pub id: AppId,
    pub title: String,
    /// Where it is opened: its own address, or one of ours for an app with SAML that has none.
    pub launch_address: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomePlace {
    pub id: OrganizationId,
    /// Its title.
    pub organization: String,
    /// The highest they hold there.
    pub role: Role,
}

/// Why a sign-in was refused. The person is told less: that a passkey is not known says whether
/// someone exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInRefusal {
    /// Nobody has this passkey, or not the person it names.
    PasskeyUnknown,
    /// Its answer was wrong: the signature, the address it was given for, or no finger or PIN.
    PasskeyFailed,
    /// It is not theirs, or they have none. Without a person, nobody has the address.
    PasswordWrong,
    /// The digits of a code by mail were wrong, or it had run out. Without a person, nobody has the
    /// address, or it is not known which it was.
    EmailCodeWrong,
    /// Of an app, or a recovery code. Their password or their code by mail was right.
    SecondStepWrong,
    PersonDisabled,
    /// They came through the outside login of an organization that they are no member of, or not
    /// any more.
    NotAMember,
    /// The outside login that they came through was removed, turned off or changed meanwhile.
    OutsideLoginChanged,
}

pub trait SignIns: Storage {
    /// None until setup has been done.
    fn installation(
        &self,
    ) -> impl Future<Output = Result<Option<Installation>, Self::Error>> + Send;

    /// Whether this link can still set Hallkeep up.
    fn setup_link_works(
        &self,
        link: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Uses the link up and makes everything at once. False when the link does not work any more or
    /// setup was done meanwhile, and then nothing is made.
    fn set_up(
        &self,
        link: [u8; 32],
        new: &NewInstallation,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// What the library knows of a person's passkey. None when it is not theirs.
    fn passkey(
        &self,
        person: PersonId,
        domain: &str,
        credential_id: &[u8],
    ) -> impl Future<Output = Result<Option<(String, MeansVersion)>, Self::Error>> + Send;

    /// The credential ids of all of a person's passkeys.
    fn passkey_ids(
        &self,
        person: PersonId,
        domain: &str,
    ) -> impl Future<Output = Result<Vec<Vec<u8>>, Self::Error>> + Send;

    /// Adds a passkey for someone who has shown all that it takes to be them. None when their session
    /// has ended since, or they were disabled.
    fn add_passkey(
        &self,
        by: &FullySignedIn,
        domain: &str,
        passkey: &NewPasskey,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<MeansVersion>, Self::Error>> + Send;

    /// Notes that a passkey was used, and what the library now knows of it. False when that is not
    /// `was` any more: then it was used elsewhere in the same moment, and its counter has moved on.
    fn passkey_used(
        &self,
        person: PersonId,
        credential_id: &[u8],
        was: &str,
        becomes: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// What this session may show of its person: see [`Session::tells_of`].
    fn home(&self, session: &Session) -> impl Future<Output = Result<Home, Self::Error>> + Send;

    /// Writes a refused sign-in in the audit log, under the reference that the person is shown.
    /// `person` is None unless the passkey is known to be theirs.
    fn sign_in_refused(
        &self,
        person: Option<PersonId>,
        why: SignInRefusal,
        reference: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Writes that someone may not open an app, in the log of each place the refusal is about, or
    /// where it is about none, in no organization's. Where it is the app's owner that can mend it, it
    /// is in the owner's log too, without who it was. `sign_in` is the one that the app had, as it
    /// knows it. When someone was refused too often, it is only counted.
    ///
    /// `visit` is the request that was turned away, where a page says so that can be loaded again. What is
    /// the same as the last that was written of it is not written again.
    fn app_refused(
        &self,
        person: PersonId,
        app: &Mention<AppId>,
        refused: &crate::Refused,
        sign_in: Option<uuid::Uuid>,
        visit: Option<RequestId>,
        reference: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The app of this visit opens now. If it is turned away once more, that is written again.
    fn app_opens(&self, visit: RequestId) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
