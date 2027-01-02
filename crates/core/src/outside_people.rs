//! People who come in by an organization's outside login (ticket 44, part 2a).
//!
//! **An account at another server is known by that server's issuer and its own id there, and by nothing else.** Whoever
//! comes with one that is not connected is nobody here, whatever address came along. Only the person themselves
//! connects one, having shown just now by means of their own who they are.

use std::fmt;

use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::id::made_at;
use crate::{
    AppId, BegunTry, CameFrom, FullySignedIn, KnownServer, MeansVersion, MembershipId, Named,
    OrganizationId, OutsideLogin, OutsideLoginId, OutsideLoginToTry, PersonId, Place, Storage,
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
    /// The title of the organization that it belongs to. Another one can have the same.
    pub place: String,
    /// The host of the server that it leads to. Many organizations can share one. None for Google and GitHub: no other login
    /// is called that.
    pub host: Option<String>,
    /// Which one it is where it is open to the customers that the page is for. They bring an account of their own, and
    /// what the login is called at its organization is not told.
    pub for_customers: Option<KnownServer>,
}

impl OutsideButton {
    /// Whether that server can say that somebody signed in there just now. Google and GitHub do not.
    pub fn says_when(&self) -> bool {
        self.host.is_some()
    }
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
    /// Which server it is at the customers of this app, if it is open to them.
    pub fn for_customers_of(&self, app: AppId) -> Option<KnownServer> {
        let settings = &self.login.settings;
        let is_open = settings.customers_of.iter().any(|one| one.id == app);
        KnownServer::from_kind(settings.kind.as_str()).filter(|_| is_open)
    }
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

impl BegunSignIn {
    /// When they set off, to the millisecond. What is sealed has whole seconds, and could be before the request that
    /// they set off for.
    pub fn set_off_at(&self) -> OffsetDateTime {
        made_at(self.id)
    }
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

/// Who somebody is at another server. All of it is compared letter for letter.
#[derive(Clone, PartialEq, Eq)]
pub struct OutsideAccount {
    pub issuer: String,
    pub subject: String,
    /// A server that speaks both ways can call two people the same, one in each.
    pub by_saml: bool,
    /// The fingerprint of the certificate by which that server said so this time, where it speaks SAML. It is for the
    /// log, and nobody is found by it.
    pub signed_by: Option<[u8; 32]>,
}

impl fmt::Debug for OutsideAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OutsideAccount at {}", self.issuer)
    }
}

/// An account at another server that gets somebody in as a person, for that person alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedAccount {
    pub id: Uuid,
    pub organization: OrganizationId,
    /// Theirs there, also when it has ended.
    pub membership: MembershipId,
    pub login: Named<OutsideLoginId>,
    /// The title of the organization.
    pub place: String,
    /// What the other server said when it was connected, which is not known to be theirs.
    pub address: Option<String>,
    /// Its id there.
    pub subject: String,
    pub connected_at: OffsetDateTime,
    pub last_used_at: Option<OffsetDateTime>,
    /// Not where the login is turned off, or they do not belong any more. Either can change without them.
    pub lets_in: bool,
}

impl ConnectedAccount {
    pub fn place(&self) -> Place {
        Place {
            organization: self.organization,
            membership: self.membership,
        }
    }

    /// By what they tell it from another of theirs.
    pub fn called(&self) -> &str {
        // Nobody has looked at an id that is not written in plain letters.
        let is_plain = self.subject.bytes().all(|byte| byte.is_ascii_graphic());
        let id = if is_plain {
            &self.subject
        } else {
            "An account"
        };
        self.address.as_deref().unwrap_or(id)
    }
}

/// What stands before the name of a fault by SAML, since the two crates call some of theirs the same.
pub const FAULT_BY_SAML: &str = "saml_";

/// Why nobody came in by an outside login, for its admins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NobodyCame {
    /// The name of the fault in the crate for outside logins. One of the crate for SAML has [`FAULT_BY_SAML`] before it.
    pub fault: String,
    /// The browser says so, and not the other server to us.
    pub brought_by_browser: bool,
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

    /// Whom an account was connected to by this login, also when they do not belong to its organization any more. It
    /// notes that it was used.
    fn person_of_account(
        &self,
        login: OutsideLogin,
        account: &OutsideAccount,
        now: OffsetDateTime,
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

    /// Takes one out, and says whether it was there: of two at once, one has it.
    fn take_unknown_account(
        &self,
        unknown: &UnknownAccount,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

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

    /// Every account that gets somebody in as this person, or would if its login were turned on, oldest first. An
    /// organization that has ended is left out.
    fn own_accounts(
        &self,
        person: PersonId,
    ) -> impl Future<Output = Result<Vec<ConnectedAccount>, Self::Error>> + Send;

    /// Writes down for the login's organization that somebody signed in by it, and by which certificate.
    fn outside_login_used(
        &self,
        login: OutsideLogin,
        person: PersonId,
        certificate: [u8; 32],
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Writes down for the login's organization that somebody who belongs there no more came by it. `reference` is
    /// what they were shown.
    fn outside_login_refused(
        &self,
        login: OutsideLogin,
        person: PersonId,
        reference: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Writes down for the login's organization that nobody could come in by it, and why. `reference` is what they
    /// were shown.
    fn outside_login_failed(
        &self,
        login: OutsideLogin,
        why: &NobodyCame,
        reference: &str,
        from: Option<CameFrom>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
