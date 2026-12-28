//! People who come in by an organization's outside login (ticket 44, part 2a).
//!
//! **An account at another server is known by that server's issuer and its own id there, and by nothing else.** Whoever
//! comes with one that is not connected is nobody here, whatever address came along. Only the person themselves
//! connects one, having shown just now by means of their own who they are.

use std::fmt;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{
    AppId, BegunTry, CameFrom, FullySignedIn, MeansVersion, OrganizationId, OutsideLogin,
    OutsideLoginId, OutsideLoginToTry, PersonId, Storage,
};

/// How long an account that nobody knows waits for whoever says that it is theirs.
pub const UNKNOWN_LASTS: Duration = Duration::HOUR;

/// Whose outside logins a sign-in page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WhoseLogins {
    Organization(OrganizationId),
    /// The organization's that this app belongs to.
    App(AppId),
    /// The one organization's that there is. With several, none: a stranger would read which there are.
    TheOnlyOne,
}

/// What stands on a button of the sign-in page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideButton {
    pub login: OutsideLoginId,
    pub title: String,
}

/// A login that is turned on, with what it takes to send somebody there and to believe them when they are back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideWay {
    pub organization: OrganizationId,
    /// The organization's title.
    pub place: String,
    /// The login as it is set up now. After every change it is another one.
    pub edition: Uuid,
    pub login: OutsideLoginToTry,
}

impl OutsideWay {
    /// What it proves of whoever comes by it.
    pub fn proves(&self) -> OutsideLogin {
        OutsideLogin::of(self.organization, self.login.settings.id, self.edition)
    }
}

/// Somebody who was sent to an outside login to sign in. Who it is, is not known.
#[derive(Clone, PartialEq, Eq)]
pub struct BegunSignIn {
    /// What the sealed part is sealed for.
    pub id: Uuid,
    /// The SHA-256 of the `state` that comes back.
    pub state: [u8; 32],
    pub login: OutsideLogin,
    pub sealed: Vec<u8>,
}

/// What somebody was sent to an outside login for. The one never becomes the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BegunOutside {
    Try(BegunTry),
    SignIn(BegunSignIn),
}

/// An account that nobody here is known by, for the browser that came with it.
#[derive(Clone, PartialEq, Eq)]
pub struct UnknownAccount {
    /// What the sealed part is sealed for, and what the page about it is found by.
    pub id: Uuid,
    pub browser: [u8; 32],
    pub login: OutsideLogin,
    pub sealed: Vec<u8>,
}

impl fmt::Debug for BegunSignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BegunSignIn by {}", self.login.id)
    }
}

impl fmt::Debug for UnknownAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "UnknownAccount by {}", self.login.id)
    }
}

/// Who somebody is at another server. Both are compared letter for letter.
#[derive(Clone, PartialEq, Eq)]
pub struct OutsideAccount {
    pub issuer: String,
    pub subject: String,
}

impl fmt::Debug for OutsideAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OutsideAccount at {}", self.issuer)
    }
}

/// What came of connecting an account to somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connected {
    Done,
    /// It is not there any more, was used, or the login was changed or turned off meanwhile.
    Over,
    /// The person does not belong to the organization.
    NotAMember,
    /// It signs somebody else in here.
    SomebodyElses,
    /// The session that they showed themselves in has ended.
    SessionOver,
}

pub trait OutsidePeople: Storage {
    /// Those that are turned on, oldest first.
    fn outside_buttons(
        &self,
        of: WhoseLogins,
    ) -> impl Future<Output = Result<Vec<OutsideButton>, Self::Error>> + Send;

    /// None for a login that is off and for one that is not there.
    fn outside_way(
        &self,
        login: OutsideLoginId,
    ) -> impl Future<Output = Result<Option<OutsideWay>, Self::Error>> + Send;

    /// Keeps a sign-in for [`BEGUN_LASTS`](crate::BEGUN_LASTS).
    fn begin_outside_sign_in(
        &self,
        begun: &BegunSignIn,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Takes out what was begun with this state, so that it counts once, whatever comes of it.
    fn take_outside_begun(
        &self,
        state: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<BegunOutside>, Self::Error>> + Send;

    /// Whom an account was connected to by this login, also when they do not belong to its organization any more.
    fn person_of_account(
        &self,
        login: OutsideLogin,
        account: &OutsideAccount,
    ) -> impl Future<Output = Result<Option<(PersonId, MeansVersion)>, Self::Error>> + Send;

    /// Keeps one for [`UNKNOWN_LASTS`], in the place of any other that this browser came with by the login.
    fn keep_unknown_account(
        &self,
        unknown: &UnknownAccount,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    fn unknown_account(
        &self,
        id: Uuid,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<UnknownAccount>, Self::Error>> + Send;

    /// Connects an account to whoever showed just now who they are, and uses up `unknown`. `address` is what the
    /// other server says, for them to tell their accounts apart by.
    fn connect_account(
        &self,
        by: &FullySignedIn,
        unknown: &UnknownAccount,
        account: &OutsideAccount,
        address: Option<&str>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Connected, Self::Error>> + Send;

    /// Writes down for the login's organization that nobody could come in by it, and why. `reference` is what they
    /// were shown.
    fn outside_login_failed(
        &self,
        login: OutsideLogin,
        why: &str,
        reference: &str,
        from: Option<CameFrom>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
