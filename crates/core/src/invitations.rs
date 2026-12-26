//! Bringing people into an organization, what it shows of them, and their leaving (ticket 13).

use std::collections::BTreeSet;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::manage::Setter;
use crate::means::NewMeans;
use crate::{
    Acting, Change, FullySignedIn, GroupId, InvitationId, KeyLowered, Listed, Made, Maker, Member,
    MembershipId, Mention, Method, Named, NewJob, NewPasskey, NotAllowed, Once, OrganizationId,
    Page, Permission, PersonId, Ref, Role, Storage,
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
    pub made_by: Maker,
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
pub fn still_invites(by: Option<Role>, role: Role, has_groups: bool) -> bool {
    by.is_some_and(|by| may_invite(by, role, has_groups).is_ok())
}

/// Whether someone with the role `by` may invite somebody as `role`, and into groups. The same is asked
/// when they do it and when it is accepted.
pub fn may_invite(by: Role, role: Role, has_groups: bool) -> Result<(), NotAllowed> {
    if !by.may(Permission::ManagePeople) || has_groups && !by.may(Permission::ManageGroups) {
        return Err(NotAllowed::Permission);
    }
    if !by.reaches(role) {
        return Err(NotAllowed::AboveOwnRole);
    }
    Ok(())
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
    pub expires_at: OffsetDateTime,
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
    /// They can join. `needs_passkey` when the organization takes nothing but passkeys and they have none:
    /// once they belong there, they could not add one any more. `needs_passkey_alone` also when nothing
    /// would be left for them to sign in with, once they keep none of the other addresses. `is_theirs` when
    /// they have shown that the address that was invited is theirs, and so the organization's apps would see
    /// it.
    CanJoin {
        needs_passkey: bool,
        needs_passkey_alone: bool,
        is_theirs: bool,
        opens: Opens,
    },
}

/// What lets somebody in as a person besides the address that was invited. An admin of theirs can have brought
/// any of it about, such as by an invitation to a mailbox of their own that they passed on. So whoever joins
/// says what is theirs, before it opens another organization too.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opens {
    /// Each other address that counts as theirs.
    pub addresses: Vec<(Uuid, String)>,
    pub passkeys: usize,
    pub has_password: bool,
    /// When the newest of their passkeys and their password was made. None when nobody could have come in
    /// by one of the addresses to make it, and so there is nothing to ask about them.
    pub made_until: Option<OffsetDateTime>,
}

/// What somebody who joins says is theirs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keeps {
    /// Of [`Opens::addresses`]. Each other one stops counting.
    pub addresses: Vec<Uuid>,
    /// They made their passkeys and their password themselves, up to the newest that they were shown.
    pub made_until: Option<OffsetDateTime>,
}

impl Opens {
    /// Whether they have not said yet that their passkeys and their password are their own.
    pub fn is_unsaid(&self, keeps: &Keeps) -> bool {
        self.made_until > keeps.made_until
    }

    /// The addresses that stop counting.
    pub fn lost(self, keeps: &Keeps) -> Vec<String> {
        let lost = self.addresses.into_iter();
        let lost = lost.filter(|(id, _)| !keeps.addresses.contains(id));
        lost.map(|(_, address)| address).collect()
    }
}

/// Somebody who signs in here for the first time.
#[derive(Clone)]
pub struct NewPerson {
    /// Made when their passkey was asked for, because the passkey holds it.
    pub id: PersonId,
    pub name: String,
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
    /// They have not said that their passkeys and their password are their own, or there is a newer one.
    Unsaid,
    /// Their session has ended since, or they were disabled.
    SignedOut,
}

/// What an organization shows of a person, to change. What is None stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberChange {
    pub name: Option<String>,
    pub address: Option<String>,
}

impl Member {
    /// As they become, and each that differs from what it is now.
    pub fn changed(&self, change: &MemberChange) -> (Self, Vec<Change>) {
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("name", &mut becomes.name, &change.name);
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
        page: Page<InvitationId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Listed<Invitation>, Self::Error>> + Send;

    fn invitation(
        &self,
        by: &Acting,
        id: InvitationId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Invitation, Self::Error>> + Send;

    /// Who belonged to the organization with this address, and has left. Their place begins again when they
    /// accept an invitation as who they were. It says nothing of whom Hallkeep knows from elsewhere.
    fn who_left(
        &self,
        by: &Acting,
        address: &str,
    ) -> impl Future<Output = Result<Option<Named<MembershipId>>, Self::Error>> + Send;

    /// Says nothing of whether the address belongs to someone outside the organization, in no way.
    fn invite(
        &self,
        by: &Acting,
        new: &NewInvitation,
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

    /// Ends someone's membership, and says which of the keys that they made do nothing from then on.
    fn end_membership(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(Member, Vec<KeyLowered>), Self::Error>> + Send;

    /// What a link says. None when it does not work.
    fn invited(
        &self,
        link: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<Invited>, Self::Error>> + Send;

    /// What an invitation is for someone who is signed in.
    fn invited_as(
        &self,
        invited: &Invited,
        person: PersonId,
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
    /// For the same reason every other address stops counting that they do not keep.
    fn join(
        &self,
        link: [u8; 32],
        by: &FullySignedIn,
        keeps: &Keeps,
        passkey: Option<&NewPasskey>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Accepted, Self::Error>> + Send;
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InvitationFailure {
    /// Somebody who belongs to the organization has this address in it.
    MemberAlready(MembershipId),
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
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// For every pair of roles, so that a new one is thought of here.
    #[test]
    fn nobody_invites_above_their_own_role_nor_has_invited_once_theirs_is_less() {
        for by in Role::ALL {
            for role in Role::ALL {
                for has_groups in [false, true] {
                    let may = by >= Role::Admin && role <= by;
                    assert_eq!(
                        may_invite(by, role, has_groups).is_ok(),
                        may,
                        "{by:?} {role:?}"
                    );
                    assert_eq!(still_invites(Some(by), role, has_groups), may);
                }
                assert!(!still_invites(None, role, false));
            }
        }
        let above = Err(NotAllowed::AboveOwnRole);
        assert_eq!(may_invite(Role::Admin, Role::Owner, false), above);
        let not = Err(NotAllowed::Permission);
        assert_eq!(may_invite(Role::Helper, Role::Member, false), not);
    }

    #[test]
    fn a_person_says_what_differs() {
        let member = Member {
            id: MembershipId::new(),
            name: "Robin".to_owned(),
            address: "robin@example.com".to_owned(),
            external_id: None,
            version: 1,
            roles: BTreeSet::new(),
            groups: Vec::new(),
            created_at: OffsetDateTime::UNIX_EPOCH,
            ended_at: None,
        };
        let same = MemberChange {
            name: Some("Robin".to_owned()),
            address: None,
        };
        assert_eq!(member.changed(&same), (member.clone(), vec![]));
        let (becomes, changes) = member.changed(&MemberChange {
            name: Some("Robin Vega".to_owned()),
            address: Some("vega@example.com".to_owned()),
        });
        assert_eq!(becomes.name, "Robin Vega");
        assert_eq!(becomes.address, "vega@example.com");
        let fields: Vec<_> = changes.iter().map(|change| &*change.field).collect();
        assert_eq!(fields, ["name", "address"]);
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
