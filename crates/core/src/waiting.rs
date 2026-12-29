//! What is kept for someone who has not signed in yet, which anybody can have done.
//!
//! So there is only so much room, and nobody is turned away for want of it: each network has a share,
//! in which its oldest goes for its newest, and when there is no room at all, that of whoever has the
//! most goes. With the limits on [`Try::SignInBegun`] and [`Try::PasskeyAsked`], what is kept stays for
//! more than six minutes, whatever others at the same address do, and for all of its time otherwise.
//!
//! [`Try::SignInBegun`]: crate::Try::SignInBegun
//! [`Try::PasskeyAsked`]: crate::Try::PasskeyAsked
//!
//! What a browser holds is a random token in a cookie, of which only the hash is stored. A passkey
//! step and a pending request are found only together with it, so neither goes on in another browser.

use std::future::Future;
use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use crate::{
    AppId, CameFrom, Look, Mention, OfApp, OrganizationId, PersonId, RequestId, StepId, Storage,
};

/// How long a passkey may take, from asking for it to using it.
pub const STEP_LASTS: Duration = Duration::minutes(5);
/// How long someone has to finish signing in to what they came for.
pub const REQUEST_LASTS: Duration = Duration::hours(1);
/// How many requests wait for one browser, which is more than the tabs it opens at once. The oldest
/// goes when there is another.
pub const REQUESTS_OF_A_BROWSER: usize = 10;
/// How many requests wait for one network, and how many passkey steps.
pub const WAITING_OF_A_NETWORK: u32 = 3_000;
/// How many wait for one person who is signed in. They have a share of their own.
pub const WAITING_OF_A_PERSON: u32 = 100;
/// How many of either wait in all. Anyone can begin one, and they are not to fill the disk.
pub const WAITING_IN_ALL: u32 = 20_000;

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

/// Whom a request is kept for, as far as that is known.
#[derive(Clone, Copy)]
pub struct Visitor<'a> {
    pub browser: [u8; 32],
    /// What else the browser is known by.
    pub also: &'a [[u8; 32]],
    pub from: Option<CameFrom>,
    /// Who is signed in there already, and is asked for more.
    pub person: Option<PersonId>,
}

pub trait Waiting: Storage {
    /// Keeps what is needed to check a passkey's answer, for [`STEP_LASTS`]. A network has at most
    /// [`WAITING_OF_A_NETWORK`].
    fn keep_step(
        &self,
        browser: [u8; 32],
        from: Option<CameFrom>,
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

    /// Keeps a request while the person signs in, for [`REQUEST_LASTS`]. All that wait for one browser
    /// are at most [`REQUESTS_OF_A_BROWSER`], for one network [`WAITING_OF_A_NETWORK`], and for a person
    /// who is signed in [`WAITING_OF_A_PERSON`].
    fn keep_request(
        &self,
        visitor: Visitor<'_>,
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

    /// What a page of the way in shows of an app: the organization that it belongs to, which the page
    /// names, and the app's look over that organization's. None when there is no such app.
    fn of_app(&self, app: AppId)
    -> impl Future<Output = Result<Option<OfApp>, Self::Error>> + Send;

    /// The title and the look of the only organization there is, which a sign-in for no app shows. With
    /// several, both are empty.
    fn only_look(&self) -> impl Future<Output = Result<(String, Look), Self::Error>> + Send;

    /// The bytes of a picture that a look of the organization names, for anybody who knows both. None
    /// when there is no such picture, which is also said where there is no such organization.
    fn picture(
        &self,
        organization: OrganizationId,
        hash: &str,
    ) -> impl Future<Output = Result<Option<Arc<[u8]>>, Self::Error>> + Send;

    /// Takes a request out, so that of any number of answers one is given. Whether this is the one.
    fn take_request(
        &self,
        id: RequestId,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}
