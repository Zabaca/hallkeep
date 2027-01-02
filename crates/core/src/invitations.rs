//! Bringing people into an organization, what it shows of them, and their leaving (ticket 13).

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::OfApp;
use crate::manage::Setter;
use crate::means::{Has, KeptPasskey, NewMeans};
use crate::{
    Acting, AppId, ByName, Change, ConnectedAccount, FullySignedIn, GroupId, InvitationId, JobId,
    Listed, Made, Maker, Member, MembershipId, Mention, Method, Named, NewJob, NewPasskey,
    NotAllowed, Once, OrganizationId, Page, Permission, PersonId, ProofRow, Proven, Ref, Role,
    Rules, RulesRow, SecondStep, SignedInBy, Sorted, Storage,
};

/// How long the link of an invitation is good for.
pub const INVITATION_LASTS: Duration = Duration::days(7);

/// How many invitations of one organization can be open at once.
pub const OPEN_INVITATIONS: i64 = 500;

/// How many letters one organization sends in a day through the mail server of whoever runs the
/// installation, unless they say otherwise. Everybody's codes go through that one, so nobody is to give it a
/// bad name. A mail server of its own that asks for no login can be that same one under any name, so letters
/// through it count as well.
pub const LETTERS_IN_A_DAY: i64 = 200;

/// The most that whoever runs the installation can make of that.
pub const MOST_LETTERS_IN_A_DAY: i64 = 100_000;

/// The same to one address, which may belong to somebody who wants nothing of it.
pub const LETTERS_TO_ONE_IN_A_DAY: i64 = 5;

/// An invitation as its organization sees it. The link itself nobody can read again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitation {
    pub id: InvitationId,
    pub address: String,
    /// What to call them until they say it themselves.
    pub name: Option<String>,
    pub role: Role,
    pub groups: Vec<Mention<GroupId>>,
    /// The app that they can open once they join, when the invitation itself gives one.
    pub app: Option<Mention<AppId>>,
    pub made_by: Maker,
    /// The key of that app made it, and nobody of the organization. Then `made_by` says nothing.
    pub is_by_app: bool,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub state: InvitationState,
    pub sending: Sending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationState {
    /// Its link works.
    Open,
    /// Its link does not work, because whoever invited may not give this any more. If they may again, it
    /// works again.
    Suspended,
    Accepted(OffsetDateTime),
    /// Ended, or sent again, which made another.
    Ended(OffsetDateTime),
    Expired,
}

impl InvitationState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Suspended => "suspended",
            Self::Accepted(_) => "accepted",
            Self::Ended(_) => "ended",
            Self::Expired => "expired",
        }
    }
}

/// What came of the letter with the link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sending {
    /// There is none: the link was shown once, to be passed on.
    ByHand,
    /// It waits. `why` says what went wrong the last time, if something did.
    Waiting { why: Option<NotSentWhy> },
    /// The mail server took it.
    Sent(OffsetDateTime),
    /// It was given up.
    NotSent { why: Option<NotSentWhy> },
}

/// Why a letter did not go out, as far as it is the organization's to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotSentWhy {
    /// In the words of what the organization's own mail server answered, or what Hallkeep itself found.
    Said(String),
    /// Something is wrong with the installation's mail server, which is whoever runs it's to know.
    Installation,
    /// The installation's mail server did not take this letter. What it answered is not told either.
    InstallationRefused,
    /// It was given this letter, and did not say whether it took it.
    InstallationUnsure,
}

/// A letter with the link of an invitation that did not go out the last time it was tried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedLetter {
    pub id: JobId,
    pub invitation: InvitationId,
    pub address: String,
    pub name: Option<String>,
    pub written_at: OffsetDateTime,
    pub sending: Sending,
    /// None for one that was given up, and for one that waits until its mail server answers at all.
    pub again_at: Option<OffsetDateTime>,
    pub given_up_at: Option<OffsetDateTime>,
}

/// Which invitations to list. What is None leaves nothing out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InvitationFilter {
    pub state: Option<InvitationKind>,
    /// In any mix of capitals.
    pub address: Option<String>,
}

/// What is asked for by a state. An open one can be suspended, which its own state says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvitationKind {
    Open,
    Accepted,
    Ended,
    Expired,
}

impl InvitationKind {
    pub const ALL: [Self; 4] = [Self::Open, Self::Accepted, Self::Ended, Self::Expired];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Accepted => "accepted",
            Self::Ended => "ended",
            Self::Expired => "expired",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == name)
    }
}

#[derive(Clone)]
pub struct NewInvitation {
    pub address: String,
    pub name: Option<String>,
    pub role: Role,
    pub groups: Vec<Ref<GroupId>>,
    pub link: NewLink,
}

/// The link of an invitation, before it is anywhere.
#[derive(Clone)]
pub struct NewLink {
    pub hash: [u8; 32],
    /// The letter that brings it. Without one it is passed on by hand.
    pub letter: Option<Letter>,
    /// The agent that invites is handed it. That takes a person's word, or the agent could join itself.
    pub handed: bool,
}

/// A letter to queue with an invitation.
#[derive(Clone)]
pub struct Letter {
    pub job: NewJob,
    pub through: MailRoute,
}

/// Whose mail server a letter goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailRoute {
    /// That of whoever runs the installation. A link sent by it was seen by nobody but whoever reads
    /// what comes to the address.
    Installation,
    /// The organization's own. An admin chose it and may read what goes through it, so a link sent by it
    /// says no more about the address than one passed on by hand.
    Organization,
}

/// Whether an invitation still counts. `by` is the role that whoever made it has at this moment, and
/// None when they may do nothing here any more.
pub fn still_invites(by: Option<Role>, role: Role) -> bool {
    by.is_some_and(|by| may_invite(by, role).is_ok())
}

/// Whether someone with the role `by` may invite somebody as `role`, into any groups: whoever manages
/// people manages those too. The same is asked when they do it and when it is accepted.
pub fn may_invite(by: Role, role: Role) -> Result<(), NotAllowed> {
    if !by.may(Permission::ManagePeople) {
        return Err(NotAllowed::Permission);
    }
    if !by.reaches(role) {
        return Err(NotAllowed::AboveOwnRole);
    }
    Ok(())
}

/// What there is at a link that leads somewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfLink {
    /// What the invitation says that it is the link of.
    Says(Box<Invited>),
    /// Nothing yet: an agent asked for the invitation, and nobody has said yes to it.
    Waits,
}

/// What a link that works says to whoever has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invited {
    pub organization: OrganizationId,
    /// The organization's title.
    pub to: String,
    pub address: String,
    pub name: Option<String>,
    /// Whether somebody signs in with this address already. It is said only when the link was sent to the
    /// address by the installation, so whoever has it can know. Otherwise it is false.
    pub is_known: bool,
    /// Whether they are somebody who belongs to no organization any more, which is said in the same way.
    /// The mailbox can be somebody else's by now. So whoever has the link is asked which of the two they
    /// are, and a new person takes the address over. `is_known` is false then.
    pub has_left: bool,
    /// Whether somebody with this address belonged to this organization and has left. It knows that by
    /// itself.
    pub was_here: bool,
    /// Whether the link itself shows that the address belongs to whoever has it: it went there in a letter
    /// from the installation's own mail server, and to nobody else.
    pub by_mail: bool,
    /// How the organization lets people in.
    pub takes: BTreeSet<Method>,
    /// How its pages look, and whose words a line of that look is: the organization's, or where it brings an
    /// app, that app's and its owner's.
    pub shown: OfApp,
    pub expires_at: OffsetDateTime,
    /// The app that they have by joining, when the invitation brings one. They read who then sees that they
    /// use it, before they join.
    pub app: Option<BroughtApp>,
    /// The titles of the others that its groups open and that are on.
    pub opens: Vec<String>,
    /// The app that the organization was made for, when it is a customer of one. A customer can call itself like
    /// any other organization, so whoever is invited reads whose it is.
    pub customer_of: Option<InvitedTo>,
}

/// The app that an invitation brings, as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroughtApp {
    pub of: InvitedTo,
    /// The title of the role that they have in it, when the invitation brings one.
    pub role: Option<String>,
    pub is_on: bool,
}

/// Somebody who belonged here and has left, with an address that leads to the mailbox that was asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HadMailbox {
    pub who: Named<MembershipId>,
    /// The one that they had, at the end or before.
    pub address: String,
}

/// An app, and whose it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitedTo {
    pub title: String,
    /// The organization that the app belongs to.
    pub owner_title: String,
}

impl Invited {
    pub fn takes_passkey(&self) -> bool {
        self.takes.contains(&Method::Passkey)
    }

    /// Whether somebody new can join with a password: the organization lets people in with one, and the link
    /// itself shows that the address is theirs, without which nobody signs in with a password.
    pub fn takes_password(&self) -> bool {
        self.by_mail && self.wants_password()
    }

    pub fn wants_password(&self) -> bool {
        self.takes.contains(&Method::Password)
    }

    pub fn wants_code(&self) -> bool {
        self.takes.contains(&Method::EmailCode)
    }
}

/// What it is for someone who is signed in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvitedAs {
    /// They belong there already, and the invitation stays as it is.
    MemberAlready,
    CanJoin(ToJoin),
}

/// All that lets somebody in as a person.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaysIn {
    pub passkeys: Vec<KeptPasskey>,
    /// When their password was set.
    pub password_since: Option<OffsetDateTime>,
    /// When an app that shows digits was first seen to show the right ones.
    pub step_since: Option<OffsetDateTime>,
    /// When the recovery codes were made of which some are left.
    pub codes_made_at: Option<OffsetDateTime>,
    /// Each address that counts as theirs.
    pub addresses: Vec<(Uuid, String)>,
    /// Each account at another server that they are connected to.
    pub accounts: Vec<ConnectedAccount>,
}

/// One thing that lets somebody in as a person, and that whoever joins did not show in this sign-in. Whoever
/// got in as them before can have made it, and the other organization knows nothing of that. How it came
/// about cannot be told apart, so they are asked, whatever it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    Passkey(KeptPasskey),
    Password {
        since: OffsetDateTime,
    },
    /// An app that shows digits, and the recovery codes that go with it. It opens nothing alone, but it does
    /// beside a password or a letter.
    SecondStep {
        since: OffsetDateTime,
        codes_made_at: Option<OffsetDateTime>,
    },
    /// Recovery codes that were made another time than the app whose digits they typed.
    RecoveryCodes {
        made_at: OffsetDateTime,
    },
    Address {
        id: Uuid,
        address: String,
    },
    Account(ConnectedAccount),
}

/// What a page showed to somebody who joins, and what of it they said is theirs. Each by its [`Opens::key`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keeps {
    pub shown: BTreeSet<String>,
    pub mine: BTreeSet<String>,
}

impl WaysIn {
    /// What lets somebody in besides what was shown in this sign-in, and besides the address that they are
    /// invited with, which they say is theirs by accepting.
    ///
    /// A passkey was shown when the proof names it. Where it does not, each is asked about, also an only
    /// one: theirs can have been removed. A code by mail does not say to which address it went, and an outside
    /// login not which account came.
    pub fn besides(self, shown: &[ProofRow], invited: &str) -> Vec<Opens> {
        let shows = |is: &dyn Fn(&ProofRow) -> bool| shown.iter().any(is);
        let passkeys = self.passkeys.into_iter();
        let passkeys = passkeys.filter(|one| !shows(&|proof| proof.passkey == Some(one.id)));
        let password = |since| {
            shows(&|proof| {
                proof.proven == Proven::SignIn(SignedInBy::Password) && proof.at >= since
            })
        };
        let password = self.password_since.filter(|since| !password(*since));
        let step = |step, since: Option<OffsetDateTime>| {
            let proven = Proven::SecondStep(step);
            since.is_some_and(|since| shows(&|proof| proof.proven == proven && proof.at >= since))
        };
        let (digits, code) = (
            step(SecondStep::Totp, self.step_since),
            step(SecondStep::RecoveryCode, self.codes_made_at),
        );
        // The codes are shown to whoever sets the app up. New ones are shown to whoever asks for them.
        let is_one = self.step_since == self.codes_made_at;
        let step_since = self.step_since.filter(|_| !(digits || code && is_one));
        let codes_made_at = self.codes_made_at.filter(|_| !(code || digits && is_one));
        let second = match (step_since, codes_made_at) {
            (Some(since), codes_made_at) => Some(Opens::SecondStep {
                since,
                codes_made_at,
            }),
            (None, Some(made_at)) => Some(Opens::RecoveryCodes { made_at }),
            (None, None) => None,
        };
        let addresses = self.addresses.into_iter();
        let addresses = addresses.filter(|(_, address)| !address.eq_ignore_ascii_case(invited));
        passkeys
            .map(Opens::Passkey)
            .chain(password.map(|since| Opens::Password { since }))
            .chain(second)
            .chain(addresses.map(|(id, address)| Opens::Address { id, address }))
            .chain(self.accounts.into_iter().map(Opens::Account))
            .collect()
    }
}

impl Opens {
    /// What a page calls it. It is another one once it was replaced.
    pub fn key(&self) -> String {
        let at = OffsetDateTime::unix_timestamp_nanos;
        match self {
            Self::Passkey(passkey) => format!("passkey-{}", passkey.id),
            Self::Password { since } => format!("password-{}", at(*since)),
            Self::SecondStep {
                since,
                codes_made_at,
            } => {
                let codes = codes_made_at.map(at).unwrap_or_default();
                format!("step-{}-{codes}", at(*since))
            }
            Self::RecoveryCodes { made_at } => format!("codes-{}", at(*made_at)),
            Self::Address { id, .. } => format!("address-{id}"),
            Self::Account(account) => {
                format!("account-{}-{}", account.id, at(account.connected_at))
            }
        }
    }
}

/// What joining does to someone who signs in here already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToJoin {
    /// What they are asked about.
    pub opens: Vec<Opens>,
    /// They have shown that the address that was invited is theirs.
    pub is_theirs: bool,
    pub has: Has,
    /// Those of the organization that they join.
    pub rules: Rules,
    pub belongs_to: Vec<RulesRow>,
    /// Another session of theirs is open, which ends when they join.
    pub signed_in_elsewhere: bool,
    /// They signed in with a passkey of theirs, which is not asked about.
    pub used_passkey: bool,
}

impl ToJoin {
    /// Whether a code by mail is all it takes to get in there as them. It is sent only to an address that has
    /// been shown to be theirs, and the page where they show it says so by itself.
    pub fn code_is_enough(&self) -> bool {
        self.is_theirs && !self.rules.second_step && self.rules.methods.contains(&Method::EmailCode)
    }

    /// Whether there is something that the page did not show them.
    pub fn is_unseen(&self, keeps: &Keeps) -> bool {
        let mut opens = self.opens.iter();
        opens.any(|one| !keeps.shown.contains(&one.key()))
    }

    /// What stops working, because they did not say that it is theirs.
    pub fn lost(&self, keeps: &Keeps) -> Vec<&Opens> {
        let opens = self.opens.iter();
        opens
            .filter(|one| !keeps.mine.contains(&one.key()))
            .collect()
    }

    /// Whether they have to make a passkey to join: they would lose their last way in, or could not get in by
    /// the organization's rules and a passkey is all it takes. Once they belong there, they could not add
    /// one any more.
    pub fn needs_passkey(&self, keeps: &Keeps) -> bool {
        let lost = self.lost(keeps);
        let mut left = self.has;
        for one in &lost {
            match one {
                Opens::Passkey(_) => left.passkeys = left.passkeys.saturating_sub(1),
                Opens::Password { .. } => left.password_since = None,
                Opens::SecondStep { .. } => {
                    left.second_step = false;
                    left.recovery_codes = 0;
                }
                Opens::RecoveryCodes { .. } => left.recovery_codes = 0,
                // It was no way in that counts here: they come back by means of their own.
                Opens::Address { .. } | Opens::Account(_) => {}
            }
        }
        let is_address = |one: &&Opens| matches!(one, Opens::Address { .. });
        let addresses = self.opens.iter().filter(is_address).count();
        let lost_addresses = lost.iter().copied().filter(is_address).count();
        left.address = self.is_theirs || lost_addresses < addresses;
        left.gets_codes &= left.address;
        let is_last_way_in = !lost.is_empty() && !left.lets_them_in(&self.belongs_to);
        let takes_passkey = self.rules.methods.contains(&Method::Passkey);
        is_last_way_in || (takes_passkey && !left.can_meet(&self.rules))
    }
}

/// What somebody who joins says their first and last name are. None where they left it empty. Nothing of
/// it is taken from their name, or from what another organization calls them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameParts {
    pub given_name: Option<String>,
    pub family_name: Option<String>,
}

/// Somebody who signs in here for the first time.
#[derive(Clone)]
pub struct NewPerson {
    /// Made when their passkey was asked for, because the passkey holds it.
    pub id: PersonId,
    pub name: String,
    pub parts: NameParts,
    pub means: NewMeans,
}

/// What came of accepting an invitation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accepted {
    Joined,
    /// The link does not work any more, or never did. Nothing was changed, nor by any of the others.
    LinkOver,
    /// Somebody signs in with the address already, and has shown that it is theirs.
    IsKnown,
    MemberAlready,
    /// They have to make a passkey with it. Nor does anybody new join with a password by a link that shows no
    /// address to be theirs.
    NeedsPasskey,
    /// There is something that lets somebody in as them, and that they were not asked about.
    Unseen,
    /// Their session has ended since, or they were disabled.
    SignedOut,
}

/// What an organization shows of a person, to change. What is None stays as it is, and `Some(None)` takes a
/// first or a last name away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberChange {
    pub name: Option<String>,
    pub given_name: Option<Option<String>>,
    pub family_name: Option<Option<String>>,
    pub address: Option<String>,
}

impl Member {
    /// As they become, and each that differs from what it is now.
    pub fn changed(&self, change: &MemberChange) -> (Self, Vec<Change>) {
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("name", &mut becomes.name, &change.name);
        set.maybe("given_name", &mut becomes.given_name, &change.given_name);
        set.maybe("family_name", &mut becomes.family_name, &change.family_name);
        set.text("address", &mut becomes.address, &change.address);
        (becomes, changes)
    }
}

/// What the API and the page behind an invitation need of the database.
pub trait Invitations: Storage {
    fn invitations(
        &self,
        by: &Acting,
        filter: &InvitationFilter,
        page: &Page<ByName>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Sorted<Invitation>, Self::Error>> + Send;

    /// The letters that failed lately, the newest first, whatever became of their invitations since. One that
    /// was sent in the end, or was not needed any more, is not among them.
    ///
    /// A recovery or a code by mail is the person's own affair, so what becomes of those is told to nobody.
    fn failed_letters(
        &self,
        by: &Acting,
        page: Page<JobId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Listed<FailedLetter>, Self::Error>> + Send;

    fn invitation(
        &self,
        by: &Acting,
        id: InvitationId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Invitation, Self::Error>> + Send;

    /// Who belonged to the organization with this address, at the end or before, or with another that leads to the same
    /// mailbox, and has left. Their place begins again when they
    /// accept an invitation as who they were. It says nothing of whom Hallkeep knows from elsewhere.
    fn who_left(
        &self,
        by: &Acting,
        address: &str,
    ) -> impl Future<Output = Result<Option<HadMailbox>, Self::Error>> + Send;

    /// Says nothing of whether the address belongs to someone outside the organization, in no way.
    fn invite(
        &self,
        by: &Acting,
        new: &NewInvitation,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<Invitation>, Self::Error>> + Send;

    /// The same, and they can open `app` once they join. It takes `manage_access` too, and `app` has to be the
    /// one that the organization is a customer of, and open to it.
    fn invite_with_app(
        &self,
        by: &Acting,
        new: &NewInvitation,
        app: &Ref<AppId>,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<Invitation>, Self::Error>> + Send;

    /// Ends an invitation and makes another like it, which is from whoever does this.
    fn invite_again(
        &self,
        by: &Acting,
        id: InvitationId,
        link: &NewLink,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Invitation, Self::Error>> + Send;

    /// Ends an invitation. One that was over already stays as it was.
    fn end_invitation(
        &self,
        by: &Acting,
        id: InvitationId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Invitation, Self::Error>> + Send;

    fn change_person(
        &self,
        by: &Acting,
        id: MembershipId,
        version: Option<i64>,
        change: &MemberChange,
    ) -> impl Future<Output = Result<Member, Self::Error>> + Send;

    /// What a link says. None when it does not work.
    fn invited(
        &self,
        link: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<Invited>, Self::Error>> + Send;

    /// What there is at a link. None when it does not work. One call for both answers: asked one after
    /// the other, a yes that falls between would make a link that is about to work look like one that is
    /// over.
    fn of_link(
        &self,
        link: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<OfLink>, Self::Error>> + Send;

    /// What an invitation is for someone who is signed in. What they have just shown is not asked about, and
    /// without `by` nothing is known of that.
    fn invited_as(
        &self,
        invited: &Invited,
        person: PersonId,
        by: Option<&FullySignedIn>,
    ) -> impl Future<Output = Result<InvitedAs, Self::Error>> + Send;

    /// Uses the link up, and makes a person who belongs to the organization.
    fn join_as_new(
        &self,
        link: [u8; 32],
        new: &NewPerson,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Accepted, Self::Error>> + Send;

    /// Uses the link up for someone who has shown all that it takes to be them. A membership of theirs
    /// that has ended begins again, with nothing of what it had. No address of theirs is verified by it:
    /// whoever has the mailbox could have passed the link on to them, to get into what is theirs later.
    /// For the same reason whatever else lets somebody in as them stops working, unless they said that it is
    /// theirs, and whoever is in with it is out.
    fn join(
        &self,
        link: [u8; 32],
        by: &FullySignedIn,
        keeps: &Keeps,
        passkey: Option<&NewPasskey>,
        parts: &NameParts,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Accepted, Self::Error>> + Send;
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvitationFailure {
    /// Somebody who belongs to the organization has this address in it.
    MemberAlready(MembershipId),
    /// An app is named that the organization is no customer of.
    NotCustomersApp,
    /// There is an open invitation to this address.
    InvitedAlready(InvitationId),
    /// It was accepted, so there is nothing to end or to send.
    AcceptedAlready,
    /// The organization has [`OPEN_INVITATIONS`].
    TooManyOpen,
    /// It has sent as many as it may in a day, which is this many.
    TooManyLetters(i64),
    /// It has sent [`LETTERS_TO_ONE_IN_A_DAY`] to this address.
    TooManyLettersToOne,
    /// The customers of the organization's apps have sent that many to this address between them.
    TooManyLettersToOneForApps,
    /// Somebody made the organization by signing up to an app, and it has sent as many as one of those may in a day,
    /// which is this many.
    TooManyLettersOfOwn(i64),
    /// All organizations together that were made by signing up to that app have. The next one can go after this.
    TooManyLettersOfAll(Duration),
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use time::macros::datetime;

    use super::*;
    use crate::{OutsideLogin, OutsideLoginId};

    const DAY: OffsetDateTime = datetime!(2027-01-10 12:00 UTC);

    fn passkey(number: u128) -> KeptPasskey {
        KeptPasskey {
            id: Uuid::from_u128(number),
            name: "a passkey".to_owned(),
            created_at: DAY,
            last_used_at: None,
        }
    }

    fn account() -> ConnectedAccount {
        ConnectedAccount {
            id: Uuid::nil(),
            organization: OrganizationId::new(),
            membership: MembershipId::new(),
            login: Named {
                id: OutsideLoginId::new(),
                name: "Google".to_owned(),
            },
            place: "Northwind".to_owned(),
            address: None,
            subject: "0042".to_owned(),
            connected_at: DAY,
            last_used_at: None,
            lets_in: true,
        }
    }

    /// What is asked about, by the first word of its key, and of a passkey its number too.
    fn asked(ways: &WaysIn, shown: &[ProofRow]) -> String {
        let word = |one: &Opens| match one {
            Opens::Passkey(passkey) => format!("passkey{}", passkey.id.as_u128()),
            _ => one.key().split('-').next().unwrap().to_owned(),
        };
        let asked = ways.clone().besides(shown, "Work@example.com");
        asked.iter().map(word).collect::<Vec<_>>().join(" ")
    }

    /// Whatever they showed in this sign-in is not asked about, and all else is, each by itself.
    #[test]
    fn all_is_asked_about_that_was_not_just_shown() {
        let all = WaysIn {
            passkeys: vec![passkey(1), passkey(2)],
            password_since: Some(DAY),
            step_since: Some(DAY),
            codes_made_at: Some(DAY),
            addresses: vec![
                (Uuid::nil(), "work@example.com".to_owned()),
                (Uuid::nil(), "home@example.com".to_owned()),
            ],
            accounts: vec![account()],
        };
        let later = DAY + Duration::HOUR;
        let sign_in = |by, at| ProofRow::new(Proven::SignIn(by), at);
        let step = |step, at| ProofRow::new(Proven::SecondStep(step), at);
        let with = |number| ProofRow {
            passkey: Some(Uuid::from_u128(number)),
            ..sign_in(SignedInBy::Passkey, later)
        };
        let before = DAY - Duration::HOUR;
        let other = SignedInBy::OutsideLogin(OutsideLogin::only(OrganizationId::new()));
        for (shown, asks) in [
            (vec![], "passkey1 passkey2 password step address account"),
            (vec![with(1)], "passkey2 password step address account"),
            (
                vec![with(3)],
                "passkey1 passkey2 password step address account",
            ),
            // Which one it was is not known.
            (
                vec![sign_in(SignedInBy::Passkey, later)],
                "passkey1 passkey2 password step address account",
            ),
            (
                vec![sign_in(SignedInBy::EmailCode, later), sign_in(other, later)],
                "passkey1 passkey2 password step address account",
            ),
            (
                vec![
                    sign_in(SignedInBy::Password, DAY),
                    step(SecondStep::Totp, DAY),
                ],
                "passkey1 passkey2 address account",
            ),
            (
                vec![step(SecondStep::RecoveryCode, later)],
                "passkey1 passkey2 password address account",
            ),
            // They were replaced since.
            (
                vec![
                    sign_in(SignedInBy::Password, before),
                    step(SecondStep::Totp, before),
                    step(SecondStep::RecoveryCode, before),
                ],
                "passkey1 passkey2 password step address account",
            ),
        ] {
            assert_eq!(asked(&all, &shown), asks, "{shown:?}");
        }
        // An only passkey is asked about too, unless it is the one that was used.
        let one = WaysIn {
            passkeys: vec![passkey(2)],
            ..WaysIn::default()
        };
        assert_eq!(asked(&one, &[with(2)]), "");
        assert_eq!(asked(&one, &[with(1)]), "passkey2");
        assert_eq!(
            asked(&one, &[sign_in(SignedInBy::Passkey, later)]),
            "passkey2"
        );
        // Codes that were made another time need not be with whoever has the app, nor the other way round.
        let apart = WaysIn {
            step_since: Some(DAY),
            codes_made_at: Some(later),
            ..WaysIn::default()
        };
        let at = later + Duration::HOUR;
        assert_eq!(asked(&apart, &[step(SecondStep::Totp, at)]), "codes");
        assert_eq!(asked(&apart, &[step(SecondStep::RecoveryCode, at)]), "step");
        let both = [
            step(SecondStep::Totp, at),
            step(SecondStep::RecoveryCode, at),
        ];
        assert_eq!(asked(&apart, &both), "");
    }

    /// The page of somebody new says by this what they are asked for later.
    #[test]
    fn an_invitation_says_how_people_get_in_there() {
        use Method::*;
        for method in [Passkey, Password, EmailCode, OutsideLogin] {
            for by_mail in [true, false] {
                let invited = Invited {
                    organization: OrganizationId::new(),
                    to: "Northwind Dental".to_owned(),
                    address: "work@example.com".to_owned(),
                    name: None,
                    is_known: false,
                    has_left: false,
                    was_here: false,
                    app: None,
                    opens: Vec::new(),
                    customer_of: None,
                    by_mail,
                    takes: BTreeSet::from([method]),
                    shown: OfApp::default(),
                    expires_at: DAY,
                };
                let is = |one| method == one;
                assert_eq!(invited.takes_passkey(), is(Passkey));
                assert_eq!(invited.wants_password(), is(Password));
                assert_eq!(invited.takes_password(), is(Password) && by_mail);
                assert_eq!(invited.wants_code(), is(EmailCode));
            }
        }
    }

    /// Whoever is left with nothing makes a passkey, by whatever they do not say is theirs.
    #[test]
    fn a_passkey_is_asked_for_where_nothing_else_is_left() {
        let rules = |methods: &[Method], second_step| Rules {
            methods: methods.iter().copied().collect(),
            second_step,
            ..Rules::default()
        };
        let only_password = rules(&[Method::Password], false);
        let password = Opens::Password { since: DAY };
        let second = Opens::SecondStep {
            since: DAY,
            codes_made_at: None,
        };
        let address = Opens::Address {
            id: Uuid::nil(),
            address: "home@example.com".to_owned(),
        };
        let joins = ToJoin {
            opens: vec![
                Opens::Passkey(passkey(1)),
                password.clone(),
                second.clone(),
                address.clone(),
            ],
            is_theirs: false,
            has: Has {
                passkeys: 1,
                password_since: Some(DAY),
                second_step: true,
                recovery_codes: 0,
                address: true,
                gets_codes: true,
                to_show: false,
            },
            rules: only_password.clone(),
            belongs_to: vec![RulesRow {
                organization: OrganizationId::new(),
                rules: only_password,
            }],
            signed_in_elsewhere: false,
            used_passkey: false,
        };
        let but = |lost: &[&Opens]| {
            let all: BTreeSet<_> = joins.opens.iter().map(Opens::key).collect();
            let mut mine = all.clone();
            mine.retain(|key| !lost.iter().any(|one| one.key() == *key));
            Keeps { shown: all, mine }
        };
        let first = &Opens::Passkey(passkey(1));
        for (lost, needs) in [
            (&[][..], false),
            (&[first][..], false),
            (&[&password], false),
            (&[first, &second], false),
            (&[first, &password], true),
            (&[first, &address], true),
        ] {
            assert_eq!(joins.needs_passkey(&but(lost)), needs, "{lost:?}");
        }
        // With the address that they are invited with there is one left.
        let theirs = ToJoin {
            is_theirs: true,
            ..joins.clone()
        };
        assert!(!theirs.needs_passkey(&but(&[first, &address])));
        // Where no mail is sent a code is no way in that is left, and no address is one either.
        let codes = rules(&[Method::Passkey, Method::EmailCode], false);
        for (sends_mail, is_theirs, needs) in [
            (true, true, false),
            (false, true, true),
            (true, false, true),
        ] {
            let there = ToJoin {
                is_theirs,
                has: Has {
                    gets_codes: sends_mail,
                    ..joins.has
                },
                rules: codes.clone(),
                belongs_to: vec![RulesRow {
                    organization: OrganizationId::new(),
                    rules: codes.clone(),
                }],
                ..joins.clone()
            };
            let lost = but(&[first, &password, &address]);
            assert_eq!(
                there.needs_passkey(&lost),
                needs,
                "{sends_mail} {is_theirs}"
            );
        }
        // One that they join, which asks for more than what is left.
        let strict = ToJoin {
            rules: rules(&[Method::Passkey, Method::Password], true),
            ..joins.clone()
        };
        assert!(!strict.needs_passkey(&but(&[first])));
        assert!(strict.needs_passkey(&but(&[first, &second])));
        // Whoever reads the mail there gets in alone only where a code is enough, and is sent only to an
        // address that counts.
        for (is_theirs, method, second_step, is_enough) in [
            (true, Method::EmailCode, false, true),
            (false, Method::EmailCode, false, false),
            (true, Method::EmailCode, true, false),
            (true, Method::Password, false, false),
        ] {
            let there = ToJoin {
                is_theirs,
                rules: rules(&[Method::Passkey, method], second_step),
                ..joins.clone()
            };
            assert_eq!(
                there.code_is_enough(),
                is_enough,
                "{method:?} {second_step}"
            );
        }
        // What the page did not show is not theirs, nor are they done with it.
        let none = Keeps::default();
        assert!(joins.is_unseen(&none) && !joins.is_unseen(&but(&[first])));
        assert_eq!(joins.lost(&none).len(), 4);
    }

    /// For every pair of roles, so that a new one is thought of here.
    #[test]
    fn nobody_invites_above_their_own_role_nor_has_invited_once_theirs_is_less() {
        for by in Role::ALL {
            for role in Role::ALL {
                let may = by >= Role::Admin && role <= by;
                assert_eq!(may_invite(by, role).is_ok(), may, "{by:?} {role:?}");
                assert_eq!(still_invites(Some(by), role), may);
                assert!(!still_invites(None, role));
            }
            assert_eq!(
                by.may(Permission::ManagePeople),
                by.may(Permission::ManageGroups),
                "an invitation gives groups, so may_invite has to ask about them now"
            );
        }
        let above = Err(NotAllowed::AboveOwnRole);
        assert_eq!(may_invite(Role::Admin, Role::Owner), above);
        let not = Err(NotAllowed::Permission);
        assert_eq!(may_invite(Role::Helper, Role::Member), not);
    }

    #[test]
    fn a_person_says_what_differs() {
        let member = Member {
            id: MembershipId::new(),
            name: "Robin".to_owned(),
            given_name: None,
            family_name: Some("Vega".to_owned()),
            address: "robin@example.com".to_owned(),
            external_id: None,
            version: 1,
            roles: BTreeSet::new(),
            groups: Vec::new(),
            created_at: OffsetDateTime::UNIX_EPOCH,
            ended_at: None,
            leaving: None,
            name_removed_at: None,
            changed: None,
        };
        let same = MemberChange {
            name: Some("Robin".to_owned()),
            given_name: Some(None),
            family_name: Some(Some("Vega".to_owned())),
            address: None,
        };
        assert_eq!(member.changed(&same), (member.clone(), vec![]));
        let (becomes, changes) = member.changed(&MemberChange {
            name: Some("Robin Vega".to_owned()),
            given_name: Some(Some("Robin".to_owned())),
            family_name: Some(None),
            address: Some("vega@example.com".to_owned()),
        });
        assert_eq!(becomes.name, "Robin Vega");
        assert_eq!(becomes.given_name.as_deref(), Some("Robin"));
        assert_eq!(becomes.family_name, None);
        assert_eq!(becomes.address, "vega@example.com");
        let fields: Vec<_> = changes.iter().map(|change| &*change.field).collect();
        assert_eq!(fields, ["name", "given_name", "family_name", "address"]);
    }

    #[test]
    fn a_state_that_can_be_asked_for_has_a_name() {
        for kind in InvitationKind::ALL {
            assert_eq!(InvitationKind::from_name(kind.as_str()), Some(kind));
        }
        assert_eq!(InvitationKind::from_name("suspended"), None);
        assert_eq!(InvitationState::Suspended.as_str(), "suspended");
    }
}
