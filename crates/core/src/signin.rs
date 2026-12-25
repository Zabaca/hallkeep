//! What the sign-in pages read and keep. They judge, and the store does what it is told.
//!
//! What a browser holds is a random token in a cookie, of which only the hash is stored. A passkey
//! step and a pending request are found only together with it, so neither goes on in another browser.

use std::future::Future;

use time::{Duration, OffsetDateTime};

use crate::{AppId, FullySignedIn, Mention, PersonId, RequestId, Role, Session, StepId, Storage};

/// How long a passkey may take, from asking for it to using it.
pub const STEP_LASTS: Duration = Duration::minutes(5);
/// How long someone has to finish signing in to what they came for.
pub const REQUEST_LASTS: Duration = Duration::hours(1);
/// How many requests wait for one browser, which is more than the tabs it opens at once. The oldest
/// goes when there is another.
pub const REQUESTS_OF_A_BROWSER: usize = 10;
/// How many wait in all. Anyone can begin one, and they are not to fill the disk.
pub const REQUESTS_IN_ALL: u32 = 20_000;
/// How long a link from the machine itself is good for.
pub const LINK_LASTS: Duration = Duration::hours(1);

/// What setup made. The first two never change (ADR 0007).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
    /// The issuer: scheme, host and port, without a slash at the end.
    pub issuer: String,
    pub passkey_domain: String,
    /// The title of the organization, when there is only one.
    pub organization: Option<String>,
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

/// What someone was on their way to when they were asked to sign in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRequest {
    /// None when it is a page of Hallkeep's own.
    pub app: Option<Mention<AppId>>,
    /// Where on this server it goes on once they are signed in: a path, to which `?request=` and
    /// the id are added.
    pub continue_at: String,
    /// JSON for whoever goes on with it. Nothing else reads it.
    pub data: String,
}

/// What a person sees of themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    pub name: String,
    pub places: Vec<HomePlace>,
    /// The titles of the apps they were given access to. Whether one opens is decided when it is
    /// opened: its organization can still ask for another proof.
    pub apps: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomePlace {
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
    PersonDisabled,
    /// They came through the outside login of an organization that they are no member of, or not any
    /// more.
    NotAMember,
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

    /// The owner that a recovery link is for, with their name. None when it does not work any more,
    /// or they are not an owner now.
    fn recovering(
        &self,
        link: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<(PersonId, String)>, Self::Error>> + Send;

    /// Uses the link up and adds the passkey to its owner. False as [`SignIns::recovering`] is None.
    fn recover(
        &self,
        link: [u8; 32],
        person: PersonId,
        passkey: &NewPasskey,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// What the library knows of a person's passkey. None when it is not theirs.
    fn passkey(
        &self,
        person: PersonId,
        domain: &str,
        credential_id: &[u8],
    ) -> impl Future<Output = Result<Option<String>, Self::Error>> + Send;

    /// The credential ids of all of a person's passkeys.
    fn passkey_ids(
        &self,
        person: PersonId,
        domain: &str,
    ) -> impl Future<Output = Result<Vec<Vec<u8>>, Self::Error>> + Send;

    /// Adds a passkey for someone who has shown all that it takes to be them. False when their session
    /// has ended since, or they were disabled.
    fn add_passkey(
        &self,
        by: &FullySignedIn,
        domain: &str,
        passkey: &NewPasskey,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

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

    /// Keeps what is needed to check a passkey's answer, for [`STEP_LASTS`].
    fn keep_step(
        &self,
        browser: [u8; 32],
        data: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<StepId, Self::Error>> + Send;

    /// Takes it out, so that of any number of answers one is looked at. None when it was taken, is
    /// too old, or belongs to another browser.
    fn take_step(
        &self,
        id: StepId,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<String>, Self::Error>> + Send;

    /// Keeps a request while the person signs in, for [`REQUEST_LASTS`]. `also` is what else the
    /// browser is known by: all its requests together are at most [`REQUESTS_OF_A_BROWSER`].
    /// Fails, as when the database is busy, while there are [`REQUESTS_IN_ALL`].
    fn keep_request(
        &self,
        browser: [u8; 32],
        also: &[[u8; 32]],
        request: &PendingRequest,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<RequestId, Self::Error>> + Send;

    /// None when it is too old or belongs to another browser.
    fn request(
        &self,
        id: RequestId,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<PendingRequest>, Self::Error>> + Send;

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
    /// where it is about none, in no organization's.
    fn app_refused(
        &self,
        person: PersonId,
        app: &Mention<AppId>,
        refused: &crate::Refused,
        reference: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
