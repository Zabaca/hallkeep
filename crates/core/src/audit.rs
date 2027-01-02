//! What the audit log can say.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::provisioning::{Kind, Part, YesTo};
use crate::{
    AgentId, AppId, ApprovalId, AskedAt, EntryId, ForGood, GroupId, HadBy, Holder, InvitationId,
    KeyId, Maker, MembershipId, Mention, MoveId, OrganizationId, OutsideBefore, OutsideLetIn,
    OutsideLoginId, OutsideLoginNoted, PlanId, PreviewId, Proven, Reason, ReportLine, Role,
    SamlAppBefore, SamlFault, SamlGiven, SamlIdHolder, SamlKeyId, SamlNameHeld, SamlSetUp,
    SignInRefusal, SignedInBy,
};

/// Who did something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    /// A person, as a member of the organization the entry is for.
    Person(MembershipId),
    Agent(AgentId),
    /// Whoever runs the installation, at the machine itself.
    Operator,
    /// Hallkeep on its own, such as when a time has come.
    System,
}

/// A person or an agent with what they were called at the time, because the entry can outlive them.
/// What has a short name and a title is a [`Mention`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named<I> {
    pub id: I,
    pub name: String,
}

/// A date of leaving as it was, and whoever had set it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateBefore {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    #[serde(with = "Tagged")]
    pub by: Maker,
}

/// Which line of a report on somebody who left was ticked, by its id alone. The entry can outlast the taking
/// out of a name, so it keeps nothing that the report says beside the id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TickedLine {
    App { app: AppId },
    Key { key: KeyId },
    Invitation { invitation: InvitationId },
    Login { login: OutsideLoginId },
    File { file: String },
}

impl From<&ReportLine> for TickedLine {
    fn from(line: &ReportLine) -> Self {
        match line {
            ReportLine::App(app) => Self::App { app: *app },
            ReportLine::Key(key) => Self::Key { key: *key },
            ReportLine::Invitation(invitation) => Self::Invitation {
                invitation: *invitation,
            },
            ReportLine::Login(login) => Self::Login { login: *login },
            ReportLine::File(file) => Self::File { file: file.clone() },
        }
    }
}

/// Whoever did something, written as the API says who did: `kind`, and for a person or an agent `id` and `name`.
#[derive(Serialize, Deserialize)]
#[serde(remote = "Maker", tag = "kind", rename_all = "snake_case")]
enum Tagged {
    Person(Named<MembershipId>),
    Agent(Named<AgentId>),
    Operator,
}

/// A setting that was changed, as text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub field: String,
    pub from: String,
    pub to: String,
}

/// An entry of the audit log as an organization reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: EntryId,
    pub at: OffsetDateTime,
    /// One of [`Event::KINDS`].
    pub kind: String,
    pub actor: EntryActor,
    /// What the person was shown to quote.
    pub reference: Option<String>,
    /// The rest of the [`Event`], as JSON.
    pub details: String,
    pub word: Word,
    /// Whom the agent's key goes back to.
    pub on_word_of: Option<Named<MembershipId>>,
    /// Who gave the approval, with the name they had then.
    pub allowed_by: Option<Named<MembershipId>>,
}

/// On what word a change was made, besides that of whoever made it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Word {
    /// The key that the agent used, which leads to who made that.
    pub key: Option<KeyId>,
    /// The plan that was applied.
    pub plan: Option<PlanId>,
    /// The approval that a person gave.
    pub approval: Option<ApprovalId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryActor {
    /// `person`, `agent`, `operator` or `system`.
    pub kind: String,
    /// A membership or an agent.
    pub id: Option<Uuid>,
    /// What they were called at the time.
    pub name: Option<String>,
}

/// Which entries to read. What is None leaves nothing out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryFilter {
    pub kind: Option<String>,
    /// The id of the membership or the agent that did it.
    pub actor: Option<Uuid>,
    /// The id of anything that the entry names, such as an app.
    pub about: Option<Uuid>,
    /// The id of something else that it names too, such as who was let into that app.
    pub also_about: Option<Uuid>,
    /// What a person was shown to quote.
    pub reference: Option<String>,
    pub from: Option<OffsetDateTime>,
    /// Not itself in it.
    pub until: Option<OffsetDateTime>,
}

/// Something that happened. The list is closed: what is not here is not written down, and each kind
/// says what is told of it. None can hold a secret, and none a [`crate::PersonId`], which would show
/// that two organizations share someone.
///
/// The kind and its details are stored, so a name here never changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    // A person's session is their own and not an organization's business: it would show when they
    // are busy elsewhere. An organization sees its apps and its console being opened.
    SessionStarted {
        by: SignedInBy,
    },
    SessionSteppedUp {
        with: Proven,
    },
    SessionEnded,
    SignInRefused {
        why: SignInRefusal,
    },
    /// To the person's own sign-in methods.
    PasskeyAdded,

    /// A sign-in to an app was allowed and issued. Whether the app took it, nobody tells us.
    AppOpened {
        app: Mention<AppId>,
        /// What the app asked to be told, of what there is.
        scopes: Vec<String>,
        /// What the app was told of their address, when it asked for that. An older entry has none and says in
        /// `without` whether it was told: that is read by nobody any more, see [`EmailTold::NotSaid`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        email: Option<EmailTold>,
        /// As in [`Event::AppRequestRefused`]. What went wrong later is found by it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sign_in: Option<Uuid>,
        /// What the person had proven, as far as it counts for the organization, which is what the app
        /// is told of it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        with: Vec<Proven>,
        /// The outside login of the organization that is in `with`, as it was called then.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        login: Option<Named<OutsideLoginId>>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        not_kept: Vec<NotKept>,
    },
    /// The decision said no, in the logs of the organizations that it is about. An app that is turned
    /// off, or closed to whoever came, is its owner's business as well, who is not told who it was.
    AppRefused {
        app: Mention<AppId>,
        reason: Reason,
        /// As in [`Event::AppRequestRefused`], when the app had been opened before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sign_in: Option<Uuid>,
    },
    /// An app asked for a sign-in, or for what came of one, in a way that is wrong or that cannot be
    /// met. `app` is None when it is not known.
    AppRequestRefused {
        app: Option<Mention<AppId>>,
        why: RequestFault,
        /// The sign-in that it was about, as the app knows it (`sid` in its tokens).
        sign_in: Option<Uuid>,
        /// What was wrong, cut and cleaned. Never a secret, a code or a verifier.
        sent: Option<String>,
        /// What would have been right, when that is a list.
        allowed: Vec<String>,
        /// None in what was written down before this was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        asked_at: Option<AskedAt>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        told_app: Option<ToldApp>,
        /// Which refusal it was, of a request by SAML. None in what was written down before this was, and in
        /// the log of an organization that the app does not belong to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        saml: Option<SamlFault>,
    },

    OrganizationMade {
        organization: Mention<OrganizationId>,
        /// The app that it was made for, as a customer. Written in the log of whoever owns the app as well.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        for_app: Option<Mention<AppId>>,
        /// Whoever made it by signing up belonged to another customer of the app before and no longer does. Only in
        /// the log of whoever owns the app, and it does not say which one that was.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        had_app: bool,
        /// What the app calls it, when that was said with it. Only in the log of whoever owns the app.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        their_id: Option<String>,
        /// Another customer that the app called so before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        had_by: Option<HadBy>,
    },
    /// Nobody gets into it from here on. It stands in the log of the organization itself, for when it is brought back.
    OrganizationEnded {
        organization: Mention<OrganizationId>,
    },
    /// Whoever runs Hallkeep took its end back.
    OrganizationBroughtBack {
        organization: Mention<OrganizationId>,
    },
    /// Whoever runs Hallkeep said that the database was restored from a copy (53). What the log said after that copy is
    /// lost. The numbers are of what ended with it in this organization, and none tells of another.
    DatabaseRestored {
        /// The newest thing that the copy knew of, in the whole installation. None when it knew of nothing.
        #[serde(
            default,
            with = "time::serde::rfc3339::option",
            skip_serializing_if = "Option::is_none"
        )]
        known_until: Option<OffsetDateTime>,
        sign_ins: u64,
        keys: u64,
        invitations: u64,
        approvals: u64,
    },
    /// An owner said that all was looked at which came back with the backup.
    RestoreLookedThrough,
    /// Somebody signed up to an app, and belongs here since.
    SignedUp {
        member: Named<MembershipId>,
        app: Mention<AppId>,
        /// Where the organization let them in by the domain of their address (42g).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        domain: Option<String>,
    },
    /// Somebody whom nobody had invited came by an outside login that lets in everybody, and belongs here since.
    JoinedByOutsideLogin {
        member: Named<MembershipId>,
        login: Named<OutsideLoginId>,
    },
    /// Anybody can sign up to the app from then on, and belongs to this organization by it.
    SignUpTurnedOn {
        app: Mention<AppId>,
        /// None where each makes an organization of their own, and whoever turned it on said that the app keeps its
        /// customers apart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<Mention<OrganizationId>>,
        /// What holds from then on. No domains means all of them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        domains: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        waits: bool,
    },
    SignUpTurnedOff {
        app: Mention<AppId>,
    },
    /// From then on a key that names the app makes a customer of it without asking anybody.
    CustomerMakingTurnedOn {
        app: Mention<AppId>,
    },
    /// The app's own key asks a person again before it makes a customer of the app.
    CustomerMakingTurnedOff {
        app: Mention<AppId>,
    },
    /// Who can sign up is another one, or whether they wait, while it is on.
    SignUpChanged {
        app: Mention<AppId>,
        changes: Vec<Change>,
    },
    /// Whoever manages an app wrote down its own id for a customer of it, or took it off.
    CustomerChanged {
        app: Mention<AppId>,
        customer: Mention<OrganizationId>,
        /// None when it has none any more.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        their_id: Option<String>,
        /// The one that it had before. None when it had none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        was: Option<String>,
        /// Another customer that the app called by the new one before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        had_by: Option<HadBy>,
    },
    /// In the log of the app's organization: its key invited somebody to a customer. Whom is in the customer's log
    /// alone, and the letters of a day are counted by these (ticket 42).
    CustomerInvited {
        app: Mention<AppId>,
        customer: Mention<OrganizationId>,
    },
    /// Someone at the machine itself made a link with which this owner can add a passkey.
    RecoveryLinkMade {
        owner: Named<MembershipId>,
    },
    RoleGiven {
        to: Named<MembershipId>,
        role: Role,
    },
    RoleTaken {
        from: Named<MembershipId>,
        role: Role,
    },
    /// `roles` are those the member had, which went with it.
    MembershipEnded {
        member: Named<MembershipId>,
        roles: BTreeSet<Role>,
        /// The date on which they were to leave, when the program ended it by that.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "time::serde::rfc3339::option"
        )]
        on_date: Option<OffsetDateTime>,
    },
    /// Somebody is to leave on this date. Nothing of theirs has changed. `roles` are those the member has.
    LeaveDateSet {
        member: Named<MembershipId>,
        roles: BTreeSet<Role>,
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
        /// The date that this takes the place of, where there was one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instead_of: Option<DateBefore>,
    },
    LeaveDateTakenBack {
        member: Named<MembershipId>,
        roles: BTreeSet<Role>,
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
        /// Whoever had set it.
        #[serde(with = "Tagged")]
        set_by: Maker,
    },
    /// The date came and they were the only owner, so nothing was done.
    LeaveDateHeld {
        member: Named<MembershipId>,
        #[serde(with = "time::serde::rfc3339")]
        at: OffsetDateTime,
    },
    /// A domain that the organization means to show is its own.
    DomainAdded {
        domain: String,
    },
    /// Its record was seen, the first time or again after it had stopped counting.
    DomainProven {
        domain: String,
    },
    /// Its record has not been seen for so long that it counts no more.
    DomainLost {
        domain: String,
    },
    DomainRemoved {
        domain: String,
    },
    /// Whether people with an address there can join without being invited.
    DomainJoinsChanged {
        domain: String,
        joins: bool,
    },
    /// The name and the address of somebody who had left were taken out of what the organization keeps.
    NameRemoved {
        member: Named<MembershipId>,
        /// What apps call them stayed. Which names those are is not said.
        stays: bool,
    },
    /// Somebody ticked a line of the report on `member`, who left. It changes nothing but the report.
    DepartureTicked {
        member: Named<MembershipId>,
        line: TickedLine,
    },
    /// The tick of a line was taken back.
    DepartureUnticked {
        member: Named<MembershipId>,
        line: TickedLine,
    },

    GroupAdded {
        group: Mention<GroupId>,
    },
    /// The access that was given to it went with it.
    GroupRemoved {
        group: Mention<GroupId>,
    },
    GroupMemberAdded {
        group: Mention<GroupId>,
        member: Named<MembershipId>,
    },
    GroupMemberRemoved {
        group: Mention<GroupId>,
        member: Named<MembershipId>,
    },

    AppAdded {
        app: Mention<AppId>,
    },
    AppChanged {
        app: Mention<AppId>,
        changes: Vec<Change>,
    },
    /// All access to it went with it.
    AppRemoved {
        app: Mention<AppId>,
        /// What went for good. Nothing in an entry of a version that did not look.
        #[serde(default, skip_serializing_if = "ForGood::is_nothing")]
        for_good: ForGood,
    },
    /// The one before stopped working.
    AppSecretMade {
        app: Mention<AppId>,
        /// Whoever asked said that it is right without the ids of another login server, of which none was kept.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        without_ids: bool,
    },
    AccessGiven {
        app: Mention<AppId>,
        to: Holder<Named<MembershipId>, Mention<GroupId>>,
        /// The role in the app that came with it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<String>,
        /// The app whose key did it, at a customer of it (ticket 42).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_app: Option<Mention<AppId>>,
    },
    AccessTaken {
        app: Mention<AppId>,
        from: Holder<Named<MembershipId>, Mention<GroupId>>,
        /// The role in the app that came with it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<String>,
        /// The app whose key did it, at a customer of it (ticket 42).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_app: Option<Mention<AppId>>,
    },

    AgentAdded {
        agent: Named<AgentId>,
        role: Role,
        /// The address by which the program is known that a person let in. None for an agent with a key.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
    },
    KeyMade {
        agent: Named<AgentId>,
        key: KeyId,
        #[serde(with = "time::serde::rfc3339")]
        expires_at: OffsetDateTime,
        /// The agent's. None in an entry from before it was written down.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<Role>,
        /// It changes nothing, whatever the role of the agent.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        read_only: bool,
        /// The only apps that it changes something of, when it is for named ones.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        apps: Option<Vec<Mention<AppId>>>,
        /// See [`Event::AgentAdded`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
    },
    KeyEnded {
        agent: Named<AgentId>,
        key: KeyId,
    },

    /// The database was used with a ring key for the first time.
    RingKeyAdded,
    /// What was sealed with these ring keys was taken out, since whoever runs Hallkeep has them no more. `lost` has
    /// how many of each kind there were, such as `mail_password`. In the log of an organization they are its own.
    RingKeyLost {
        ring_keys: Vec<String>,
        lost: BTreeMap<String, u32>,
    },
    SigningKeyAdded {
        key: Uuid,
    },
    SigningKeyActivated {
        key: Uuid,
    },
    SigningKeyRetired {
        key: Uuid,
    },
    SigningKeyRemoved {
        key: Uuid,
    },

    // Below, each ticket of stage 2 has the kinds that it writes, and only it changes them. What can
    // be ended has a kind for its end, or one that says so in a field: see `takes_away`.

    // 10b
    /// Tries that were not looked at any more, counted into one entry. `app` is the one that they were
    /// about, in the log of its organization.
    TriesRefused {
        what: String,
        count: u32,
        app: Option<Mention<AppId>>,
    },

    // 11
    /// The sign-in to the app ended, and what the app was given for it.
    AppSignedOut {
        app: Mention<AppId>,
        /// As in [`Event::AppRequestRefused`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sign_in: Option<Uuid>,
    },
    /// A refresh token was used again after it was replaced, so it may be stolen. The sign-in to
    /// the app ended.
    RefreshReplayed {
        app: Mention<AppId>,
        /// As in [`Event::AppRequestRefused`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sign_in: Option<Uuid>,
    },
    /// The app cannot be told that sign-ins to it have ended.
    SignOutNotTold {
        app: Mention<AppId>,
        /// In plain words, for whoever looks after the app. No secret, and nothing about the network
        /// that Hallkeep stands in.
        why: String,
        #[serde(with = "time::serde::rfc3339")]
        since: OffsetDateTime,
        /// How many ends that it was to be told of are not tried again, all in one hour. None yet when it
        /// is 0. The entry's reference is then what the program's own log has for the first of them.
        given_up: u32,
    },

    // 12
    PasskeyRemoved,
    /// One that there was before stopped working.
    PasswordSet,
    PasswordRemoved,
    /// The six digits of an app. One that it takes the place of has its own
    /// [`Event::SecondStepRemoved`].
    SecondStepSet,
    SecondStepRemoved,
    /// The ones before stopped working.
    RecoveryCodesMade,
    /// Those that were left stopped working, and no others took their place.
    RecoveryCodesRemoved {
        why: CodesGone,
    },
    /// They joined another organization, so every session of theirs ended but the one they did it in.
    SignedOutElsewhere,
    /// Whoever started it does not see the link.
    RecoveryStarted {
        member: Named<MembershipId>,
    },
    /// What was started here before goes no further. Whether there was a link is not in it.
    RecoveryStopped {
        member: Named<MembershipId>,
    },
    /// Someone came back by a recovery link or a recovery code.
    Recovered,

    // 13
    InvitationMade {
        invitation: InvitationId,
        address: String,
        role: Role,
        groups: Vec<Mention<GroupId>>,
        /// The app that they can open once they join, when the invitation itself gives one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<Mention<AppId>>,
        /// What it makes them in that app.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app_role: Option<String>,
        /// No letter brings the link. A person who invites has it, to pass it on.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_hand: bool,
        /// The agent that invited was handed the link.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        handed: bool,
        /// The app whose key did it, at a customer of it (ticket 42).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_app: Option<Mention<AppId>>,
    },
    /// Also when it is sent again, because that makes another.
    InvitationEnded {
        invitation: InvitationId,
        address: String,
    },
    InvitationAccepted {
        invitation: InvitationId,
        member: Named<MembershipId>,
    },
    /// What the organization shows of a person.
    MemberChanged {
        member: Named<MembershipId>,
        changes: Vec<Change>,
    },
    /// Whoever runs the machine said that the address is theirs.
    AddressVouched {
        member: Named<MembershipId>,
    },
    /// The address does not count as theirs any more. Whoever runs the machine said so.
    AddressTakenBack {
        member: Named<MembershipId>,
    },
    /// They said when they joined another organization that it is not theirs. Only an organization that shows
    /// it of them is told, and not why they said so.
    AddressGivenUp {
        address: String,
    },
    MailSettingsChanged {
        changes: Vec<Change>,
    },
    /// New letters go through the installation's own server again, if there is one.
    MailSettingsRemoved,

    // 14
    /// Its settings, but for its sign-in rules.
    OrganizationChanged {
        changes: Vec<Change>,
    },
    /// Which can end sessions and ways to sign in, and counts as that whichever way they changed.
    SignInRulesChanged {
        changes: Vec<Change>,
    },
    GroupChanged {
        group: Mention<GroupId>,
        changes: Vec<Change>,
    },
    /// A role in an app is the app's own and is no [`Role`].
    AppRoleAdded {
        app: Mention<AppId>,
        role: String,
    },
    AppRoleChanged {
        app: Mention<AppId>,
        role: String,
        changes: Vec<Change>,
    },
    AppRoleRemoved {
        app: Mention<AppId>,
        role: String,
    },
    /// To another organization, which has not answered.
    AppOffered {
        app: Mention<AppId>,
        to: Mention<OrganizationId>,
    },
    AppOfferAnswered {
        app: Mention<AppId>,
        by: Mention<OrganizationId>,
        accepted: bool,
        /// Whose app it is, in the log of whoever answered.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        belongs_to: Option<Mention<OrganizationId>>,
    },
    /// The app is no longer open to the other organization, or no longer offered.
    AppClosedTo {
        app: Mention<AppId>,
        organization: Mention<OrganizationId>,
    },

    // 15
    FrontCheckAdded {
        app: Mention<AppId>,
        /// Empty in an entry from before it was written down.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        host: String,
        /// It lets through a request that brings one of Hallkeep's own headers.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        takes_sent_headers: bool,
    },
    /// The field `proxy_networks` is where a proxy may ask from. One that is not among them any more
    /// is believed no longer.
    FrontCheckChanged {
        app: Mention<AppId>,
        changes: Vec<Change>,
    },
    /// The one before stopped working.
    ProxyKeyMade {
        app: Mention<AppId>,
    },
    FrontCheckEnded {
        app: Mention<AppId>,
        /// From where its proxy had to ask, where it had to. One that is put there again starts without this.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        proxy_networks: Vec<String>,
    },
    /// Whoever runs the installation took the host from the app, so that another organization can have
    /// it, and the front check ended with that.
    HostFreed {
        app: Mention<AppId>,
        host: String,
    },

    // 16
    /// Each thing that it changed has an entry of its own.
    PlanApplied {
        plan: PlanId,
        /// Empty for a change for once, which is no file's.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        file: String,
    },

    // 17
    /// An agent asked for something that a person has to allow.
    ApprovalAsked {
        approval: ApprovalId,
        /// The gravest reason why somebody is asked, as [`crate::Risk::as_str`] has it.
        what: String,
        /// Whom or what that part of it is about, and what they get. None of it is in an entry from before it
        /// was written down.
        #[serde(default, flatten)]
        about: Gravest,
    },
    ApprovalAnswered {
        approval: ApprovalId,
        approved: bool,
        /// Apart, or every event would be as large as this one.
        #[serde(default, flatten)]
        of: Box<Answered>,
    },
    /// Its keys ended with it.
    AgentEnded {
        agent: Named<AgentId>,
    },

    // 25b
    /// They asked for it on the page that turned them away. A yes is [`Self::AccessGiven`]. Neither what they
    /// wrote nor what they were told stands in the log, which is kept for longer than either is of use.
    AccessAsked {
        member: Named<MembershipId>,
        app: Mention<AppId>,
    },
    /// Somebody said no to that.
    AccessDeclined {
        member: Named<MembershipId>,
        app: Mention<AppId>,
    },

    // 32b
    /// The first signs at once, and every other one waits beside the one that does.
    SamlKeyAdded {
        key: SamlKeyId,
    },
    /// From then on it signed every answer, and the one before did no more.
    ///
    /// It says which certificate, since a yes is for that one alone: there can be another next key by the time
    /// somebody answers, and the one that was next can be the one before.
    SamlKeyActivated {
        key: SamlKeyId,
        /// SHA-256 over the certificate, as most programs show it.
        fingerprint: String,
        /// The last second that the certificate counts.
        #[serde(with = "time::serde::rfc3339")]
        expires_at: OffsetDateTime,
        /// It signed before, so this is the way back.
        back: bool,
        /// Until then it stood beside the one that signed, since this moment.
        #[serde(with = "time::serde::rfc3339")]
        since: OffsetDateTime,
        /// The apps that were there stay with the key that they were answered with, so it begins with those
        /// that are added later.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        apps_stay: bool,
        /// The apps that let nobody in without its certificate. None in an entry from before it was looked up.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        given: Option<SamlGiven>,
    },
    /// From then on this one app was answered with this key, and no other app was.
    SamlAppKeyChanged {
        app: Mention<AppId>,
        key: SamlKeyId,
        /// SHA-256 over the certificate, as most programs show it.
        fingerprint: String,
        /// The last second that the certificate counts.
        #[serde(with = "time::serde::rfc3339")]
        expires_at: OffsetDateTime,
        /// It is the key from before.
        back: bool,
    },
    SamlKeyEnded {
        key: SamlKeyId,
    },

    // 32c
    /// What the person is called at an app that uses SAML, where it is not what everybody is called. Its one
    /// change has nothing where it is that.
    SamlPersonIdChanged {
        app: Mention<AppId>,
        member: Named<MembershipId>,
        /// Who was called so there before, the last one last: the member opens what was theirs from then on.
        /// The member is among them when they get back what they were called.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        was: Vec<SamlIdHolder>,
        /// Who of them had it at another account of the service.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        there: Vec<SamlNameHeld>,
        /// Those have it there still.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        kept: bool,
        changes: Vec<Change>,
    },

    // 31
    /// An owner said yes to all that comes from another login server.
    MoveAgreed {
        #[serde(rename = "move")]
        id: MoveId,
    },
    /// Somebody came with it. Each time that a run brings them, since it can bring a newer password.
    MemberBrought {
        member: Named<MembershipId>,
        /// They were a member before, and keep all that they had.
        was_here: bool,
        /// The password that they had there opens their place here.
        with_password: bool,
    },
    /// Nobody used the password that came with them in its time, so it opens nothing any more.
    BroughtPasswordEnded {
        member: Named<MembershipId>,
    },
    /// An app that is told what they sign in as is told another name than the one with which they came. No app was
    /// told that one.
    BroughtNameChanged {
        member: Named<MembershipId>,
    },
    /// The app knows them by the id that they had there before it came here.
    AppPersonIdKept {
        app: Mention<AppId>,
        member: Named<MembershipId>,
    },
    // 32d
    /// Somebody could not open an app that uses SAML, because it knows somebody else by what they would be
    /// called there. In the log of the organization that they came through.
    SamlNameRefused {
        app: Mention<AppId>,
        /// Whose it was. Of an app of another organization, whoever reads this is not told.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        was: Vec<SamlIdHolder>,
        /// It was somebody's of another organization too, whom nobody here can see.
        elsewhere: bool,
    },
    /// Somebody could not open an app that uses SAML, because it would be told more of them than an app takes.
    /// Only their groups and roles can be so many. In the same log.
    SamlAnswerTooLong {
        app: Mention<AppId>,
    },
    /// An app was added or changed that can be taken for others: see [`SamlAppBefore`]. It says how it is set up
    /// now, since an entry that an app was added does not.
    SamlIdShared {
        app: Mention<AppId>,
        saml_id: String,
        /// Where people are sent after signing in.
        answers_to: Vec<String>,
        /// Each as `name=source`.
        attributes: Vec<String>,
        others: Vec<SamlAppBefore>,
        /// Of an app that was added, all else that it was set up as.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        set_up: Option<Box<SamlSetUp>>,
    },
    // 43
    /// What the pages of the way in show of an app, or of the organization itself, was set anew.
    LookChanged {
        /// None when it is the organization's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<Mention<AppId>>,
        changes: Vec<Change>,
    },

    // 33
    /// Somebody said yes to what would be done with the accounts in an app, as they were shown it.
    AccountsAgreed {
        app: Mention<AppId>,
        preview: PreviewId,
        part: Part,
        /// How many there were of each kind that the yes covers.
        counts: BTreeMap<Kind, u32>,
        /// Of whom among them somebody had said that the account is not theirs.
        #[serde(default, skip_serializing_if = "SaidNotTheirs::is_nobody")]
        not_theirs: SaidNotTheirs,
    },
    /// Somebody read whose an account in an app seems to be, and said that it is this person's.
    AccountAnswered {
        app: Mention<AppId>,
        member: Named<MembershipId>,
        answer: YesTo,
        /// Whose it was here until then, or who has left and whose id was in it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        had_by: Option<Named<MembershipId>>,
        /// Others here who have one of the addresses that were in it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        beside: Vec<Named<MembershipId>>,
        /// Somebody had said that it is not this person's, and this is a yes to it all the same.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        was_not_theirs: bool,
    },
    /// An app is told to delete the account of somebody who should have none. It is written down right before, since what
    /// was asked for may be done though no answer came.
    AccountDeletionSent {
        app: Mention<AppId>,
        member: Named<MembershipId>,
        /// SHA-256 over the app's own id for it. An agent reads this log too, and gets no text of an app that nobody here
        /// wrote.
        account: String,
        /// Whether a person said yes to deleting this one, and not only to how the app is looked after.
        agreed: bool,
    },
    /// An app is asked to make, change or turn off somebody's account. It is written down right before, since what was asked
    /// for may be done though no answer came, or nobody was left here to hear it. What is asked again is there once a day.
    AccountWriteSent {
        app: Mention<AppId>,
        member: Named<MembershipId>,
        did: AccountDid,
    },
    /// The app has taken what Hallkeep sent about somebody's account.
    AccountWritten {
        app: Mention<AppId>,
        member: Named<MembershipId>,
        did: AccountDid,
    },
    /// Somebody should have no account in an app any more, and theirs is left as it is, since they still have the app
    /// without this organization. It says no more than that.
    AccountStays {
        app: Mention<AppId>,
        member: Named<MembershipId>,
    },

    // 44
    /// It is turned off, and brings in nobody.
    OutsideLoginAdded {
        login: Named<OutsideLoginId>,
        set_up: OutsideLoginNoted,
    },
    OutsideLoginChanged {
        login: Named<OutsideLoginId>,
        changes: Vec<Change>,
        /// As it is with them.
        set_up: OutsideLoginNoted,
    },
    /// Whoever did this went there and came back, with the login as it is set up now. It signed nobody in.
    OutsideLoginTried {
        login: Named<OutsideLoginId>,
    },
    OutsideLoginRemoved {
        login: Named<OutsideLoginId>,
        set_up: OutsideLoginNoted,
        /// As in [`Event::OutsideLoginTurnedOff`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        let_in: Option<OutsideLetIn>,
    },
    /// Whoever did this took an account off somebody else, because it was not theirs. It belongs to nobody now.
    OutsideAccountRemoved {
        member: Named<MembershipId>,
        /// None where they had taken it off, or the login was gone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        login: Option<Named<OutsideLoginId>>,
    },
    /// Whoever is connected to it comes in by it from then on, and whoever runs the other server as any of them.
    OutsideLoginTurnedOn {
        login: Named<OutsideLoginId>,
        set_up: OutsideLoginNoted,
        /// The fingerprints of the certificates that did not sign the last try, and stay by the word of whoever turned it
        /// on.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kept: Vec<String>,
        /// Whoever turned it on was told that the server calls people by their email address, and said that it may.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        names_are_addresses: bool,
        /// For whoever says yes to an agent, and in no entry of the log.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<Box<OutsideBefore>>,
    },
    /// Nobody comes in by it from then on, and what it proved counts for nothing.
    OutsideLoginTurnedOff {
        login: Named<OutsideLoginId>,
        set_up: OutsideLoginNoted,
        /// Counted for whoever says yes to an agent, and in no entry of the log. Whoever turns one off themselves
        /// does not wait for it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        let_in: Option<OutsideLetIn>,
    },
    /// The customers of this app can take it from then on, each by its own rules.
    OutsideLoginOpened {
        login: Named<OutsideLoginId>,
        app: Mention<AppId>,
    },
    /// They cannot any more, and what it proved to them counts for nothing.
    OutsideLoginClosed {
        login: Named<OutsideLoginId>,
        app: Mention<AppId>,
    },
    /// Whoever did this signs in by it from now on, with the account there that they came with.
    OutsideLoginConnected {
        login: Named<OutsideLoginId>,
        /// Which account, by the address that the login's server gave for it. The organization set that server up, and
        /// the page said that its admins read this. The account's id there is told to nobody.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        /// Where the login speaks SAML, the fingerprint of the certificate that signed for it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        certificate: Option<String>,
    },
    /// Whoever did this signed in by it, and the certificate with this fingerprint signed for them. Whoever has its key
    /// can sign for anybody, so when one is taken away the log says who came by it.
    OutsideLoginUsed {
        login: Named<OutsideLoginId>,
        certificate: String,
    },
    /// An account there does not sign this person in any more: they took it off, came back by a recovery, or joined
    /// another organization and did not say that it is theirs.
    OutsideLoginDisconnected {
        login: Named<OutsideLoginId>,
        /// As in [`Event::OutsideLoginConnected`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<String>,
    },
    /// Whoever did this came by it with their account, and was not let in: they belong to the organization no more.
    OutsideLoginRefused {
        login: Named<OutsideLoginId>,
    },
    /// Somebody wanted to come in by it, and something is wrong with how it is set up or with the other server.
    OutsideLoginFailed {
        login: Named<OutsideLoginId>,
        /// As [`NobodyCame::fault`](crate::NobodyCame) has it.
        why: String,
        /// A browser brought it in the address, where anybody can write it. The other server did not tell Hallkeep.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        brought_by_browser: bool,
    },
}

/// Of how many people in a yes somebody had said that the account is not theirs, and the first of them by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaidNotTheirs {
    pub many: u32,
    pub first: Vec<Named<MembershipId>>,
}

impl SaidNotTheirs {
    /// So many are named, and the others are counted.
    pub const NAMED: u32 = 10;

    pub fn is_nobody(&self) -> bool {
        self.many == 0
    }
}

/// What was done with an account in an app, or is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountDid {
    Made,
    /// Also one that has become somebody's, or is open again.
    Changed,
    TurnedOff,
    Deleted,
}

/// What an app that uses SAML asked for, and Hallkeep leaves out, as the standard lets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotKept {
    /// On how long the answer counts, or for whom (`Conditions`). It has our own.
    Limits,
    /// Which of the sets of attributes that its metadata has. It gets those that are set up here.
    AttributeSet,
    /// How they sign in, such as with a second step. Only of an app that is answered anyway, and so with the next.
    Way,
    /// Which kind of name they have. It gets the one that it is set up to get.
    Name,
}

/// What an app was told of somebody's address, as far as the log says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmailTold {
    Told,
    /// None, since they have not shown that the address which the organization has for them is theirs.
    NotShown,
    /// None, since they have not said here that the address which the organization has for them is theirs. If it
    /// said whether they have shown it, an admin could write one after the other and learn which they have
    /// elsewhere (ADR 0002). Entries from before there was this say it too, whatever the app was told.
    NotSaid,
}

/// Why somebody's recovery codes stopped working.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodesGone {
    /// They removed the second step that the codes stand in for.
    StepRemoved,
    /// They came back by a recovery, and who else has the codes is not known.
    Recovered,
    /// They joined another organization and did not say that the codes are theirs.
    Joined,
}

/// What an app was answered whose request was wrong. Only its own log has it otherwise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldApp {
    /// The standard's name for it.
    pub error: String,
    /// A sentence of ours, in which nothing is that the app sent.
    pub detail: String,
}

/// What is wrong with what an app sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestFault {
    /// No app has this client id.
    AppUnknown,
    /// It did not prove that it is the app: its secret is missing or wrong, or it has none.
    AppNotProven,
    /// To send the person back to, and not one of the app's.
    RedirectAddress,
    /// Something is missing, there twice, too long, or cannot be read.
    Unreadable,
    /// A part of the standard that Hallkeep does not do.
    NotSupported,
    /// Without the scope `openid`.
    Scope,
    /// The app has to use PKCE and did not.
    PkceMissing,
    /// PKCE that is not S256.
    PkceMethod,
    /// The app named whom it means, and someone else signed in.
    SomeoneElse,
    /// The app insists on a way of signing in that is not the one the person used.
    WayOfSignIn,
    CodeUnknown,
    CodeOfAnotherApp,
    CodeExpired,
    /// For the second time. What came of the first has ended.
    CodeUsed,
    /// The sign-in that the code was for had ended.
    CodeOver,
    /// Another one than the code was sent to.
    CodeRedirectAddress,
    /// PKCE's verifier is missing, or does not belong to what was sent at the start.
    VerifierWrong,
    /// PKCE's verifier came although nothing was sent for it at the start.
    VerifierNotExpected,
    /// The app is not set to have refresh tokens, or is not any more.
    RefreshNotAllowed,
    RefreshUnknown,
    RefreshOfAnotherApp,
    RefreshExpired,
    /// The sign-in that the refresh token was for had ended.
    RefreshOver,
    /// More than the app was given.
    RefreshScope,
    /// An app wanted to revoke a token that another one was given.
    TokenOfAnotherApp,
    /// To send the person to once they have signed out, and not one of the app's.
    SignOutAddress,
    /// The ID token that says who signs out is not one of ours, or another app's.
    SignOutHint,
}

/// What a yes or no was to, as [`Event::ApprovalAsked`] says it, since the request itself is removed with
/// time, and what was said with a no. An entry of an older version has none of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<Named<AgentId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    #[serde(default, flatten)]
    pub about: Gravest,
    /// Why they said no, in their own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The gravest part of what an agent asked for. Which of these are there depends on what it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gravest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<Named<MembershipId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<Mention<AppId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Named<AgentId>>,
    /// Whom an invitation is for, or the one that a person would get.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The one that they would get or lose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    /// The key for SAML that every app would have to know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saml_key: Option<SamlKeyId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside_login: Option<Named<OutsideLoginId>>,
    /// Whom that login believes, where this changes it: `certificates` or `sign_in_address`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside_field: Option<String>,
    /// The kind of the entry that it writes once it is done, where why somebody is asked does not say what for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind_asked: Option<String>,
    /// How many people would lose something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// How many more things it would do that a person is asked for, or in all when it is a plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<usize>,
}

impl Event {
    /// Whether it ends or narrows what someone or something could do. A change that writes one of
    /// these goes before every other in its organization, or whoever is to be kept out could keep
    /// it waiting (05b). A test in `store` makes every change there is, and holds it to this.
    pub fn takes_away(&self) -> bool {
        match self {
            Self::AppChanged { changes, .. } => changes
                .iter()
                .any(|change| change.field == "enabled" && change.to == "false"),
            Self::FrontCheckChanged { changes, .. } => {
                changes
                .iter()
                .any(|change| ["host", "proxy_networks"].contains(&change.field.as_str()))
            }
            Self::AppOfferAnswered { accepted, .. } => !accepted,
            Self::DomainJoinsChanged { joins, .. } => !joins,
            Self::ApprovalAnswered { approved, .. } => !approved,
            // A certificate that somebody else may sign with.
            Self::OutsideLoginChanged { changes, .. } => crate::takes_a_certificate(changes),
            Self::SessionEnded
            | Self::RoleTaken { .. }
            | Self::MembershipEnded { .. }
            // 34c. It ends them later, and goes before what only changes something as an end does.
            | Self::LeaveDateSet { .. }
            | Self::GroupRemoved { .. }
            | Self::GroupMemberRemoved { .. }
            | Self::AppRemoved { .. }
            | Self::AppSecretMade { .. }
            | Self::AccessTaken { .. }
            | Self::KeyEnded { .. }
            // 11
            | Self::AppSignedOut { .. }
            | Self::RefreshReplayed { .. }
            // 12
            | Self::PasskeyRemoved
            | Self::PasswordSet
            | Self::PasswordRemoved
            | Self::SecondStepRemoved
            | Self::RecoveryCodesMade
            | Self::RecoveryCodesRemoved { .. }
            | Self::SignedOutElsewhere
            // 13
            | Self::InvitationEnded { .. }
            | Self::AddressTakenBack { .. }
            | Self::AddressGivenUp { .. }
            | Self::MailSettingsRemoved
            // 14
            | Self::SignInRulesChanged { .. }
            | Self::AppRoleRemoved { .. }
            | Self::AppClosedTo { .. }
            // 15
            | Self::ProxyKeyMade { .. }
            | Self::FrontCheckEnded { .. }
            | Self::HostFreed { .. }
            // 17
            | Self::AgentEnded { .. }
            // 32b. The one before signs no more.
            | Self::SamlKeyActivated { .. }
            | Self::SamlAppKeyChanged { .. }
            | Self::SamlKeyEnded { .. }
            // 40
            | Self::OrganizationEnded { .. }
            // 44
            | Self::OutsideLoginRemoved { .. }
            | Self::OutsideLoginTurnedOff { .. }
            | Self::OutsideLoginClosed { .. }
            | Self::OutsideAccountRemoved { .. }
            // 12
            | Self::RecoveryStopped { .. }
            // 41
            | Self::SignUpTurnedOff { .. }
            // 42e
            | Self::CustomerMakingTurnedOff { .. }
            // 42g
            | Self::DomainRemoved { .. } => true,

            // It takes no way in: they left long ago.
            Self::NameRemoved { .. }
            | Self::DepartureTicked { .. }
            | Self::DepartureUnticked { .. }
            | Self::SessionStarted { .. }
            | Self::SessionSteppedUp { .. }
            | Self::SignInRefused { .. }
            | Self::PasskeyAdded
            | Self::AppOpened { .. }
            | Self::AppRefused { .. }
            | Self::AppRequestRefused { .. }
            | Self::OrganizationMade { .. }
            | Self::OrganizationBroughtBack { .. }
            // It takes nearly all away, while nothing else runs that it could go before.
            | Self::DatabaseRestored { .. }
            | Self::RestoreLookedThrough
            | Self::SignedUp { .. }
            | Self::JoinedByOutsideLogin { .. }
            | Self::LookChanged { .. }
            | Self::SignUpTurnedOn { .. }
            | Self::CustomerMakingTurnedOn { .. }
            | Self::SignUpChanged { .. }
            | Self::CustomerChanged { .. }
            | Self::CustomerInvited { .. }
            | Self::RecoveryLinkMade { .. }
            | Self::RoleGiven { .. }
            | Self::GroupAdded { .. }
            | Self::GroupMemberAdded { .. }
            | Self::AppAdded { .. }
            | Self::AccessGiven { .. }
            | Self::AgentAdded { .. }
            | Self::KeyMade { .. }
            | Self::RingKeyAdded
            | Self::RingKeyLost { .. }
            | Self::SigningKeyAdded { .. }
            | Self::SigningKeyActivated { .. }
            | Self::SigningKeyRetired { .. }
            | Self::SigningKeyRemoved { .. }
            // 42g
            | Self::DomainAdded { .. }
            | Self::DomainProven { .. }
            | Self::DomainLost { .. }
            // 34c. Taking a date back takes nothing from anybody, and a held one is only said.
            | Self::LeaveDateTakenBack { .. }
            | Self::LeaveDateHeld { .. }
            // 10b
            | Self::TriesRefused { .. }
            // 11
            | Self::SignOutNotTold { .. }
            // 12
            | Self::SecondStepSet
            | Self::RecoveryStarted { .. }
            | Self::Recovered
            // 13
            | Self::InvitationMade { .. }
            | Self::InvitationAccepted { .. }
            | Self::MemberChanged { .. }
            | Self::AddressVouched { .. }
            | Self::MailSettingsChanged { .. }
            // 14
            | Self::OrganizationChanged { .. }
            | Self::GroupChanged { .. }
            | Self::AppRoleAdded { .. }
            | Self::AppRoleChanged { .. }
            | Self::AppOffered { .. }
            // 15
            | Self::FrontCheckAdded { .. }
            // 16. What it takes away has an entry of its own.
            | Self::PlanApplied { .. }
            // 17
            | Self::ApprovalAsked { .. }
            // 25b. Nobody had anything yet.
            | Self::AccessAsked { .. }
            | Self::AccessDeclined { .. }
            // 32b
            | Self::SamlKeyAdded { .. }
            // 32c. They can open the app as before.
            | Self::SamlPersonIdChanged { .. }
            // 31
            | Self::MoveAgreed { .. }
            | Self::MemberBrought { .. }
            | Self::BroughtPasswordEnded { .. }
            | Self::BroughtNameChanged { .. }
            | Self::AppPersonIdKept { .. }
            // 32d
            | Self::SamlNameRefused { .. }
            | Self::SamlAnswerTooLong { .. }
            | Self::SamlIdShared { .. }
            // 33. They can open the app as before.
            | Self::AccountsAgreed { .. }
            | Self::AccountAnswered { .. }
            | Self::AccountDeletionSent { .. }
            | Self::AccountStays { .. }
            | Self::AccountWriteSent { .. }
            | Self::AccountWritten { .. }
            // 44. A change takes the login's edition away, and what it proved goes with that.
            | Self::OutsideLoginAdded { .. }
            | Self::OutsideLoginTried { .. }
            | Self::OutsideLoginTurnedOn { .. }
            | Self::OutsideLoginConnected { .. }
            | Self::OutsideLoginUsed { .. }
            | Self::OutsideLoginRefused { .. }
            | Self::OutsideLoginDisconnected { .. }
            | Self::OutsideLoginFailed { .. }
            | Self::OutsideLoginOpened { .. } => false,
        }
    }

    /// The name of every kind there is.
    pub const KINDS: &[&str] = &[
        "session_started",
        "session_stepped_up",
        "session_ended",
        "sign_in_refused",
        "passkey_added",
        "organization_made",
        "recovery_link_made",
        "app_opened",
        "app_refused",
        "app_request_refused",
        "role_given",
        "role_taken",
        "membership_ended",
        "leave_date_set",
        "leave_date_taken_back",
        "leave_date_held",
        "domain_added",
        "domain_proven",
        "domain_lost",
        "domain_removed",
        "domain_joins_changed",
        "name_removed",
        "departure_ticked",
        "departure_unticked",
        "group_added",
        "group_removed",
        "group_member_added",
        "group_member_removed",
        "app_added",
        "app_changed",
        "app_removed",
        "app_secret_made",
        "access_given",
        "access_taken",
        "agent_added",
        "key_made",
        "key_ended",
        "ring_key_added",
        "ring_key_lost",
        "signing_key_added",
        "signing_key_activated",
        "signing_key_retired",
        "signing_key_removed",
        // 10b
        "tries_refused",
        // 11
        "app_signed_out",
        "refresh_replayed",
        "sign_out_not_told",
        // 12
        "passkey_removed",
        "password_set",
        "password_removed",
        "second_step_set",
        "second_step_removed",
        "recovery_codes_made",
        "recovery_codes_removed",
        "signed_out_elsewhere",
        "recovery_started",
        "recovery_stopped",
        "recovered",
        // 13
        "invitation_made",
        "invitation_ended",
        "invitation_accepted",
        "member_changed",
        "address_vouched",
        "address_taken_back",
        "address_given_up",
        "mail_settings_changed",
        "mail_settings_removed",
        // 14
        "organization_changed",
        "sign_in_rules_changed",
        "group_changed",
        "app_role_added",
        "app_role_changed",
        "app_role_removed",
        "app_offered",
        "app_offer_answered",
        "app_closed_to",
        // 15
        "front_check_added",
        "front_check_changed",
        "proxy_key_made",
        "front_check_ended",
        "host_freed",
        // 16
        "plan_applied",
        // 17
        "approval_asked",
        "approval_answered",
        "agent_ended",
        // 25b
        "access_asked",
        "access_declined",
        // 32b
        "saml_key_added",
        "saml_key_activated",
        "saml_app_key_changed",
        "saml_key_ended",
        // 32c
        "saml_person_id_changed",
        // 31
        "move_agreed",
        "member_brought",
        "brought_password_ended",
        "brought_name_changed",
        "app_person_id_kept",
        "saml_name_refused",
        "saml_answer_too_long",
        "saml_id_shared",
        "accounts_agreed",
        "account_answered",
        "account_deletion_sent",
        "account_stays",
        "account_write_sent",
        "account_written",
        // 40
        "signed_up",
        "joined_by_outside_login",
        // 43
        "look_changed",
        "organization_ended",
        "organization_brought_back",
        "database_restored",
        "restore_looked_through",
        // 44
        "outside_login_added",
        "outside_login_changed",
        "outside_login_tried",
        "outside_login_removed",
        "outside_login_opened",
        "outside_login_closed",
        "outside_account_removed",
        "outside_login_turned_on",
        "outside_login_turned_off",
        "outside_login_connected",
        "outside_login_used",
        "outside_login_disconnected",
        "outside_login_refused",
        "outside_login_failed",
        // 41
        "sign_up_turned_on",
        "sign_up_changed",
        "sign_up_turned_off",
        // 42
        "customer_changed",
        "customer_invited",
        "customer_making_turned_on",
        "customer_making_turned_off",
    ];
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use serde_json::{Value, json};

    use super::*;
    use crate::OutsideLogin;
    use crate::{KnownKind, Missing, SecondStep};

    /// These names are in every audit log there is.
    #[test]
    fn a_kind_and_its_details_are_stored_like_this() {
        let id = Uuid::from_u128(7);
        let member = Named {
            id: MembershipId::from_uuid(id),
            name: "Robin".to_owned(),
        };
        let app = Mention {
            id: AppId::from_uuid(id),
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let saml = SamlKeyId::from_uuid(id);
        let google = Named {
            id: OutsideLoginId::from_uuid(id),
            name: "Google".to_owned(),
        };
        let named_google = json!({ "id": id, "name": "Google" });
        let bare = OutsideLoginNoted {
            key_may_be_known: Vec::new(),
            kind: "google".to_owned(),
            issuer: None,
            client_id: None,
            only: None,
            lets_in: "here_or_invited".to_owned(),
            sign_in_address: None,
            certificates: Vec::new(),
            on: false,
            connected: false,
            none_signed: false,
            customers_of: Vec::new(),
        };
        let whole = OutsideLoginNoted {
            key_may_be_known: Vec::new(),
            kind: "open_id".to_owned(),
            issuer: Some("https://login.example.com".to_owned()),
            client_id: Some("hallkeep".to_owned()),
            only: Some("department: sales".to_owned()),
            lets_in: "everybody".to_owned(),
            sign_in_address: Some("https://sso.example.com/in".to_owned()),
            certificates: vec!["AB:CD".to_owned()],
            on: true,
            connected: false,
            none_signed: false,
            customers_of: Vec::new(),
        };
        let told_whole = json!({
            "kind": "open_id", "issuer": "https://login.example.com", "client_id": "hallkeep",
            "only": "department: sales", "lets_in": "everybody",
            "sign_in_address": "https://sso.example.com/in", "certificates": ["AB:CD"], "on": true,
        });
        let robin = json!({ "id": id, "name": "Robin" });
        let called = vec![Change {
            field: "saml.person_id".to_owned(),
            from: String::new(),
            to: "robin-7".to_owned(),
        }];
        let wiki = json!({ "id": id, "name": "wiki", "title": "Wiki" });
        let refused = |reason| Event::AppRefused {
            app: app.clone(),
            reason,
            sign_in: None,
        };
        let outside = SignedInBy::OutsideLogin(OutsideLogin::only(OrganizationId::from_uuid(id)));
        let totp = Proven::SecondStep(SecondStep::Totp);
        let group = Mention {
            id: GroupId::from_uuid(id),
            name: "staff".to_owned(),
            title: "Staff".to_owned(),
        };
        let agent = Named {
            id: AgentId::from_uuid(id),
            name: "ops".to_owned(),
        };
        let key = KeyId::from_uuid(id);
        let staff = json!({ "id": id, "name": "staff", "title": "Staff" });
        let ops = json!({ "id": id, "name": "ops" });
        let (invitation, approval) = (InvitationId::from_uuid(id), ApprovalId::from_uuid(id));
        let organization = || Mention {
            id: OrganizationId::from_uuid(id),
            name: "northwind".to_owned(),
            title: "Northwind".to_owned(),
        };
        let northwind = json!({ "id": id, "name": "northwind", "title": "Northwind" });
        let changes = || {
            vec![Change {
                field: "enabled".to_owned(),
                from: "true".to_owned(),
                to: "false".to_owned(),
            }]
        };
        let changed = json!([{ "field": "enabled", "from": "true", "to": "false" }]);
        let mut kinds = Vec::new();
        let kim = || SamlIdHolder {
            id: member.id,
            name: "Kim Park".to_owned(),
            left_at: Some(datetime!(2027-01-10 12:00 UTC)),
            at: None,
        };
        for (event, stored) in [
            (
                Event::SessionStarted {
                    by: SignedInBy::Passkey,
                },
                json!({ "kind": "session_started", "by": "passkey" }),
            ),
            (
                Event::SessionStarted { by: outside },
                json!({ "kind": "session_started", "by": { "outside_login": {
                    "id": id, "edition": Uuid::nil(), "counts_for": { "organization": id },
                } } }),
            ),
            (
                Event::SessionSteppedUp { with: totp },
                json!({ "kind": "session_stepped_up", "with": { "second_step": "totp" } }),
            ),
            (Event::SessionEnded, json!({ "kind": "session_ended" })),
            (
                Event::SignInRefused {
                    why: SignInRefusal::PasskeyUnknown,
                },
                json!({ "kind": "sign_in_refused", "why": "passkey_unknown" }),
            ),
            (
                Event::SignInRefused {
                    why: SignInRefusal::PasskeyFailed,
                },
                json!({ "kind": "sign_in_refused", "why": "passkey_failed" }),
            ),
            (
                Event::SignInRefused {
                    why: SignInRefusal::PasswordWrong,
                },
                json!({ "kind": "sign_in_refused", "why": "password_wrong" }),
            ),
            (
                Event::SignInRefused {
                    why: SignInRefusal::EmailCodeWrong,
                },
                json!({ "kind": "sign_in_refused", "why": "email_code_wrong" }),
            ),
            (
                Event::SignInRefused {
                    why: SignInRefusal::SecondStepWrong,
                },
                json!({ "kind": "sign_in_refused", "why": "second_step_wrong" }),
            ),
            (
                Event::SignInRefused {
                    why: SignInRefusal::PersonDisabled,
                },
                json!({ "kind": "sign_in_refused", "why": "person_disabled" }),
            ),
            (
                Event::SignInRefused {
                    why: SignInRefusal::NotAMember,
                },
                json!({ "kind": "sign_in_refused", "why": "not_a_member" }),
            ),
            (Event::PasskeyAdded, json!({ "kind": "passkey_added" })),
            (
                Event::OrganizationMade {
                    organization: organization(),
                    for_app: None,
                    had_app: false,
                    their_id: None,
                    had_by: None,
                },
                json!({ "kind": "organization_made", "organization": northwind }),
            ),
            (
                Event::OrganizationMade {
                    organization: organization(),
                    for_app: Some(app.clone()),
                    had_app: false,
                    their_id: Some("shop-7".to_owned()),
                    had_by: None,
                },
                json!({
                    "kind": "organization_made", "organization": northwind, "for_app": wiki,
                    "their_id": "shop-7",
                }),
            ),
            (
                Event::OrganizationMade {
                    organization: organization(),
                    for_app: Some(app.clone()),
                    had_app: true,
                    their_id: None,
                    had_by: None,
                },
                json!({ "kind": "organization_made", "organization": northwind, "for_app": wiki, "had_app": true }),
            ),
            (
                Event::RecoveryLinkMade {
                    owner: member.clone(),
                },
                json!({ "kind": "recovery_link_made", "owner": robin }),
            ),
            (
                Event::AppOpened {
                    app: app.clone(),
                    scopes: vec!["openid".to_owned()],
                    email: Some(EmailTold::NotShown),
                    sign_in: None,
                    with: Vec::new(),
                    login: None,
                    not_kept: Vec::new(),
                },
                json!({ "kind": "app_opened", "app": wiki, "scopes": ["openid"],
                    "email": "not_shown" }),
            ),
            (
                Event::AppOpened {
                    app: app.clone(),
                    scopes: Vec::new(),
                    email: None,
                    sign_in: Some(id),
                    with: vec![totp],
                    login: Some(google.clone()),
                    not_kept: vec![NotKept::Limits, NotKept::AttributeSet],
                },
                json!({ "kind": "app_opened", "app": wiki, "scopes": [],
                    "sign_in": id, "with": [{ "second_step": "totp" }], "login": named_google,
                    "not_kept": ["limits", "attribute_set"] }),
            ),
            (
                Event::AppRefused {
                    app: app.clone(),
                    reason: Reason::Ended,
                    sign_in: Some(id),
                },
                json!({ "kind": "app_refused", "app": wiki, "reason": "ended", "sign_in": id }),
            ),
            (
                refused(Reason::NoAccess),
                json!({ "kind": "app_refused", "app": wiki, "reason": "no_access" }),
            ),
            (
                refused(Missing::SecondStep.into()),
                json!({ "kind": "app_refused", "app": wiki, "reason": { "proof_missing": "second_step" } }),
            ),
            (
                Event::AppRequestRefused {
                    app: Some(app.clone()),
                    why: RequestFault::RedirectAddress,
                    sign_in: Some(id),
                    sent: Some("https://other.example.com".to_owned()),
                    allowed: vec!["https://wiki.example.com".to_owned()],
                    asked_at: Some(AskedAt::SignIn),
                    told_app: Some(ToldApp {
                        error: "invalid_request".to_owned(),
                        detail: "Not one.".to_owned(),
                    }),
                    saml: Some(SamlFault::Address),
                },
                json!({
                    "kind": "app_request_refused",
                    "saml": "address",
                    "app": wiki,
                    "why": "redirect_address",
                    "sign_in": id,
                    "sent": "https://other.example.com",
                    "allowed": ["https://wiki.example.com"],
                    "asked_at": "sign_in",
                    "told_app": { "error": "invalid_request", "detail": "Not one." },
                }),
            ),
            (
                Event::AppRequestRefused {
                    app: None,
                    why: RequestFault::AppUnknown,
                    sign_in: None,
                    sent: None,
                    allowed: Vec::new(),
                    asked_at: None,
                    told_app: None,
                    saml: None,
                },
                json!({
                    "kind": "app_request_refused",
                    "app": null,
                    "why": "app_unknown",
                    "sign_in": null,
                    "sent": null,
                    "allowed": [],
                }),
            ),
            (
                Event::RoleGiven {
                    to: member.clone(),
                    role: Role::Admin,
                },
                json!({ "kind": "role_given", "to": robin, "role": "admin" }),
            ),
            (
                Event::RoleTaken {
                    from: member.clone(),
                    role: Role::Admin,
                },
                json!({ "kind": "role_taken", "from": robin, "role": "admin" }),
            ),
            (
                Event::MembershipEnded {
                    member: member.clone(),
                    roles: BTreeSet::from([Role::Member]),
                    on_date: None,
                },
                json!({ "kind": "membership_ended", "member": robin, "roles": ["member"] }),
            ),
            (
                Event::LeaveDateSet {
                    member: member.clone(),
                    roles: BTreeSet::new(),
                    at: OffsetDateTime::UNIX_EPOCH,
                    instead_of: None,
                },
                json!({ "kind": "leave_date_set", "member": robin, "roles": [], "at": "1970-01-01T00:00:00Z" }),
            ),
            (
                Event::LeaveDateTakenBack {
                    member: member.clone(),
                    roles: BTreeSet::new(),
                    at: OffsetDateTime::UNIX_EPOCH,
                    set_by: Maker::Operator,
                },
                json!({ "kind": "leave_date_taken_back", "member": robin, "roles": [], "at": "1970-01-01T00:00:00Z", "set_by": { "kind": "operator" } }),
            ),
            (
                Event::LeaveDateHeld {
                    member: member.clone(),
                    at: OffsetDateTime::UNIX_EPOCH,
                },
                json!({ "kind": "leave_date_held", "member": robin, "at": "1970-01-01T00:00:00Z" }),
            ),
            (
                Event::DomainAdded {
                    domain: "northwind.example".to_owned(),
                },
                json!({ "kind": "domain_added", "domain": "northwind.example" }),
            ),
            (
                Event::DomainProven {
                    domain: "northwind.example".to_owned(),
                },
                json!({ "kind": "domain_proven", "domain": "northwind.example" }),
            ),
            (
                Event::DomainLost {
                    domain: "northwind.example".to_owned(),
                },
                json!({ "kind": "domain_lost", "domain": "northwind.example" }),
            ),
            (
                Event::DomainRemoved {
                    domain: "northwind.example".to_owned(),
                },
                json!({ "kind": "domain_removed", "domain": "northwind.example" }),
            ),
            (
                Event::DomainJoinsChanged {
                    domain: "northwind.example".to_owned(),
                    joins: true,
                },
                json!({ "kind": "domain_joins_changed", "domain": "northwind.example", "joins": true }),
            ),
            (
                Event::NameRemoved {
                    member: member.clone(),
                    stays: true,
                },
                json!({ "kind": "name_removed", "member": robin, "stays": true }),
            ),
            (
                Event::DepartureTicked {
                    member: member.clone(),
                    line: TickedLine::File {
                        file: "main.toml".to_owned(),
                    },
                },
                json!({ "kind": "departure_ticked", "member": robin, "line": { "kind": "file", "file": "main.toml" } }),
            ),
            (
                Event::DepartureUnticked {
                    member: member.clone(),
                    line: TickedLine::File {
                        file: "main.toml".to_owned(),
                    },
                },
                json!({ "kind": "departure_unticked", "member": robin, "line": { "kind": "file", "file": "main.toml" } }),
            ),
            (
                Event::GroupAdded {
                    group: group.clone(),
                },
                json!({ "kind": "group_added", "group": staff }),
            ),
            (
                Event::GroupRemoved {
                    group: group.clone(),
                },
                json!({ "kind": "group_removed", "group": staff }),
            ),
            (
                Event::GroupMemberAdded {
                    group: group.clone(),
                    member: member.clone(),
                },
                json!({ "kind": "group_member_added", "group": staff, "member": robin }),
            ),
            (
                Event::GroupMemberRemoved {
                    group: group.clone(),
                    member: member.clone(),
                },
                json!({ "kind": "group_member_removed", "group": staff, "member": robin }),
            ),
            (
                Event::AppAdded { app: app.clone() },
                json!({ "kind": "app_added", "app": wiki }),
            ),
            (
                Event::AppChanged {
                    app: app.clone(),
                    changes: changes(),
                },
                json!({ "kind": "app_changed", "app": wiki, "changes": changed }),
            ),
            (
                Event::AppRemoved {
                    app: app.clone(),
                    for_good: ForGood::default(),
                },
                json!({ "kind": "app_removed", "app": wiki }),
            ),
            (
                Event::AppRemoved {
                    app: app.clone(),
                    for_good: ForGood {
                        ids: 37,
                        saml: true,
                        accounts: 3,
                        accounts_known: true,
                    },
                },
                json!({ "kind": "app_removed", "app": wiki, "for_good": { "ids": 37, "saml": true, "accounts": 3, "accounts_known": true } }),
            ),
            (
                Event::AppSecretMade {
                    app: app.clone(),
                    without_ids: false,
                },
                json!({ "kind": "app_secret_made", "app": wiki }),
            ),
            (
                Event::AppSecretMade {
                    app: app.clone(),
                    without_ids: true,
                },
                json!({ "kind": "app_secret_made", "app": wiki, "without_ids": true }),
            ),
            (
                Event::AccessGiven {
                    app: app.clone(),
                    to: Holder::Group(group.clone()),
                    role: None,
                    by_app: None,
                },
                json!({ "kind": "access_given", "app": wiki, "to": { "group": staff } }),
            ),
            (
                Event::AccessGiven {
                    app: app.clone(),
                    to: Holder::Group(group.clone()),
                    role: Some("editor".to_owned()),
                    by_app: None,
                },
                json!({ "kind": "access_given", "app": wiki, "to": { "group": staff }, "role": "editor" }),
            ),
            (
                Event::AccessTaken {
                    app: app.clone(),
                    from: Holder::Person(member.clone()),
                    role: None,
                    by_app: None,
                },
                json!({ "kind": "access_taken", "app": wiki, "from": { "person": robin } }),
            ),
            (
                Event::AgentAdded {
                    agent: agent.clone(),
                    role: Role::Admin,
                    client_id: Some("https://agent.example.com/a".to_owned()),
                },
                json!({ "kind": "agent_added", "agent": ops, "role": "admin",
                    "client_id": "https://agent.example.com/a" }),
            ),
            (
                Event::KeyMade {
                    agent: agent.clone(),
                    key,
                    expires_at: datetime!(2027-01-10 12:00 UTC),
                    role: Some(Role::Admin),
                    read_only: true,
                    apps: Some(vec![app.clone()]),
                    client_id: None,
                },
                json!({ "kind": "key_made", "agent": ops, "key": id,
                    "expires_at": "2027-01-10T12:00:00Z", "role": "admin", "read_only": true,
                    "apps": [wiki] }),
            ),
            (
                Event::KeyEnded {
                    agent: agent.clone(),
                    key,
                },
                json!({ "kind": "key_ended", "agent": ops, "key": id }),
            ),
            (Event::RingKeyAdded, json!({ "kind": "ring_key_added" })),
            (
                Event::RingKeyLost {
                    ring_keys: vec!["0123456789abcdef".to_owned()],
                    lost: [("app_token".to_owned(), 2)].into(),
                },
                json!({ "kind": "ring_key_lost", "ring_keys": ["0123456789abcdef"],
                    "lost": { "app_token": 2 } }),
            ),
            (
                Event::SigningKeyAdded { key: id },
                json!({ "kind": "signing_key_added", "key": id }),
            ),
            (
                Event::SigningKeyActivated { key: id },
                json!({ "kind": "signing_key_activated", "key": id }),
            ),
            (
                Event::SigningKeyRetired { key: id },
                json!({ "kind": "signing_key_retired", "key": id }),
            ),
            (
                Event::SigningKeyRemoved { key: id },
                json!({ "kind": "signing_key_removed", "key": id }),
            ),
            // 10b
            (
                Event::TriesRefused {
                    what: "app_secret".to_owned(),
                    count: 40,
                    app: Some(app.clone()),
                },
                json!({ "kind": "tries_refused", "what": "app_secret", "count": 40, "app": wiki }),
            ),
            // 11
            (
                Event::AppSignedOut {
                    app: app.clone(),
                    sign_in: None,
                },
                json!({ "kind": "app_signed_out", "app": wiki }),
            ),
            (
                Event::RefreshReplayed {
                    app: app.clone(),
                    sign_in: None,
                },
                json!({ "kind": "refresh_replayed", "app": wiki }),
            ),
            (
                Event::SignOutNotTold {
                    app: app.clone(),
                    why: "The app answered with 500.".to_owned(),
                    since: OffsetDateTime::UNIX_EPOCH,
                    given_up: 3,
                },
                json!({
                    "kind": "sign_out_not_told",
                    "app": wiki,
                    "why": "The app answered with 500.",
                    "since": "1970-01-01T00:00:00Z",
                    "given_up": 3,
                }),
            ),
            // 12
            (Event::PasskeyRemoved, json!({ "kind": "passkey_removed" })),
            (Event::PasswordSet, json!({ "kind": "password_set" })),
            (
                Event::PasswordRemoved,
                json!({ "kind": "password_removed" }),
            ),
            (Event::SecondStepSet, json!({ "kind": "second_step_set" })),
            (
                Event::SecondStepRemoved,
                json!({ "kind": "second_step_removed" }),
            ),
            (
                Event::RecoveryCodesMade,
                json!({ "kind": "recovery_codes_made" }),
            ),
            (
                Event::RecoveryCodesRemoved {
                    why: CodesGone::Joined,
                },
                json!({ "kind": "recovery_codes_removed", "why": "joined" }),
            ),
            (
                Event::SignedOutElsewhere,
                json!({ "kind": "signed_out_elsewhere" }),
            ),
            (
                Event::RecoveryStarted {
                    member: member.clone(),
                },
                json!({ "kind": "recovery_started", "member": robin }),
            ),
            (
                Event::RecoveryStopped {
                    member: member.clone(),
                },
                json!({ "kind": "recovery_stopped", "member": robin }),
            ),
            (Event::Recovered, json!({ "kind": "recovered" })),
            // 13
            (
                Event::InvitationMade {
                    invitation,
                    address: "robin@example.com".to_owned(),
                    role: Role::Member,
                    groups: vec![group.clone()],
                    app: None,
                    app_role: None,
                    by_hand: true,
                    handed: true,
                    by_app: None,
                },
                json!({ "kind": "invitation_made", "invitation": id, "address": "robin@example.com",
"role": "member", "groups": [staff], "by_hand": true, "handed": true }),
            ),
            (
                Event::InvitationEnded {
                    invitation,
                    address: "robin@example.com".to_owned(),
                },
                json!({ "kind": "invitation_ended", "invitation": id,
"address": "robin@example.com" }),
            ),
            (
                Event::InvitationAccepted {
                    invitation,
                    member: member.clone(),
                },
                json!({ "kind": "invitation_accepted", "invitation": id, "member": robin }),
            ),
            (
                Event::MemberChanged {
                    member: member.clone(),
                    changes: changes(),
                },
                json!({ "kind": "member_changed", "member": robin,
"changes": changed }),
            ),
            (
                Event::AddressVouched {
                    member: member.clone(),
                },
                json!({ "kind": "address_vouched", "member": robin }),
            ),
            (
                Event::AddressTakenBack {
                    member: member.clone(),
                },
                json!({ "kind": "address_taken_back", "member": robin }),
            ),
            (
                Event::AddressGivenUp {
                    address: "robin@example.com".to_owned(),
                },
                json!({ "kind": "address_given_up", "address": "robin@example.com" }),
            ),
            (
                Event::MailSettingsChanged { changes: changes() },
                json!({ "kind": "mail_settings_changed", "changes": changed }),
            ),
            (
                Event::MailSettingsRemoved,
                json!({ "kind": "mail_settings_removed" }),
            ),
            // 14
            (
                Event::OrganizationChanged { changes: changes() },
                json!({ "kind": "organization_changed", "changes": changed }),
            ),
            (
                Event::SignInRulesChanged { changes: changes() },
                json!({ "kind": "sign_in_rules_changed", "changes": changed }),
            ),
            (
                Event::GroupChanged {
                    group: group.clone(),
                    changes: changes(),
                },
                json!({ "kind": "group_changed", "group": staff,
"changes": changed }),
            ),
            (
                Event::AppRoleAdded {
                    app: app.clone(),
                    role: "editor".to_owned(),
                },
                json!({ "kind": "app_role_added", "app": wiki, "role": "editor" }),
            ),
            (
                Event::AppRoleChanged {
                    app: app.clone(),
                    role: "editor".to_owned(),
                    changes: changes(),
                },
                json!({ "kind": "app_role_changed", "app": wiki, "role": "editor",
"changes": changed }),
            ),
            (
                Event::AppRoleRemoved {
                    app: app.clone(),
                    role: "editor".to_owned(),
                },
                json!({ "kind": "app_role_removed", "app": wiki, "role": "editor" }),
            ),
            (
                Event::AppOffered {
                    app: app.clone(),
                    to: organization(),
                },
                json!({ "kind": "app_offered", "app": wiki, "to": northwind }),
            ),
            (
                Event::AppOfferAnswered {
                    app: app.clone(),
                    by: organization(),
                    accepted: true,
                    belongs_to: Some(organization()),
                },
                json!({ "kind": "app_offer_answered", "app": wiki,
"by": northwind, "accepted": true, "belongs_to": northwind }),
            ),
            (
                Event::AppClosedTo {
                    app: app.clone(),
                    organization: organization(),
                },
                json!({ "kind": "app_closed_to", "app": wiki,
"organization": northwind }),
            ),
            // 15
            (
                Event::FrontCheckAdded {
                    app: app.clone(),
                    host: "wiki.example.com".to_owned(),
                    takes_sent_headers: false,
                },
                json!({ "kind": "front_check_added", "app": wiki,
"host": "wiki.example.com" }),
            ),
            (
                Event::FrontCheckChanged {
                    app: app.clone(),
                    changes: changes(),
                },
                json!({ "kind": "front_check_changed", "app": wiki,
"changes": changed }),
            ),
            (
                Event::ProxyKeyMade { app: app.clone() },
                json!({ "kind": "proxy_key_made", "app": wiki }),
            ),
            (
                Event::FrontCheckEnded {
                    app: app.clone(),
                    proxy_networks: Vec::new(),
                },
                json!({ "kind": "front_check_ended", "app": wiki }),
            ),
            (
                Event::HostFreed {
                    app: app.clone(),
                    host: "wiki.example.com".to_owned(),
                },
                json!({ "kind": "host_freed", "app": wiki, "host": "wiki.example.com" }),
            ),
            // 16
            (
                Event::PlanApplied {
                    plan: PlanId::from_uuid(id),
                    file: "logins.toml".to_owned(),
                },
                json!({ "kind": "plan_applied", "plan": id,
"file": "logins.toml" }),
            ),
            // 17
            (
                Event::ApprovalAsked {
                    approval,
                    what: "makes_admin".to_owned(),
                    about: Gravest {
                        member: Some(member.clone()),
                        role: Some(Role::Admin),
                        ..Gravest::default()
                    },
                },
                json!({ "kind": "approval_asked", "approval": id, "what": "makes_admin",
"member": robin, "role": "admin" }),
            ),
            (
                Event::ApprovalAnswered {
                    approval,
                    approved: false,
                    of: Box::default(),
                },
                json!({ "kind": "approval_answered", "approval": id,
"approved": false }),
            ),
            (
                Event::ApprovalAnswered {
                    approval,
                    approved: false,
                    of: Box::new(Answered {
                        asked_by: Some(agent.clone()),
                        what: Some("makes_admin".to_owned()),
                        about: Gravest {
                            member: Some(member.clone()),
                            role: Some(Role::Admin),
                            ..Gravest::default()
                        },
                        reason: Some("Not before May.".to_owned()),
                    }),
                },
                json!({ "kind": "approval_answered", "approval": id, "approved": false,
"asked_by": ops, "what": "makes_admin", "member": robin, "role": "admin",
"reason": "Not before May." }),
            ),
            (
                Event::AgentEnded {
                    agent: agent.clone(),
                },
                json!({ "kind": "agent_ended", "agent": ops }),
            ),
            // 25b
            (
                Event::AccessAsked {
                    member: member.clone(),
                    app: app.clone(),
                },
                json!({ "kind": "access_asked", "member": robin, "app": wiki }),
            ),
            (
                Event::AccessDeclined {
                    member: member.clone(),
                    app: app.clone(),
                },
                json!({ "kind": "access_declined", "member": robin, "app": wiki }),
            ),
            // 32b
            (
                Event::SamlKeyAdded { key: saml },
                json!({ "kind": "saml_key_added", "key": id }),
            ),
            (
                Event::SamlKeyActivated {
                    key: saml,
                    fingerprint: "AB:CD".to_owned(),
                    expires_at: datetime!(2032-01-09 12:00 UTC),
                    back: true,
                    since: datetime!(2027-01-10 12:00 UTC),
                    apps_stay: false,
                    given: Some(SamlGiven {
                        apps: vec![app.clone()],
                        more: 2,
                    }),
                },
                json!({
                    "kind": "saml_key_activated", "key": id, "fingerprint": "AB:CD",
                    "expires_at": "2032-01-09T12:00:00Z", "back": true,
                    "since": "2027-01-10T12:00:00Z", "given": { "apps": [wiki], "more": 2 },
                }),
            ),
            (
                Event::SamlKeyActivated {
                    key: saml,
                    fingerprint: "AB:CD".to_owned(),
                    expires_at: datetime!(2032-01-09 12:00 UTC),
                    back: false,
                    since: datetime!(2027-01-10 12:00 UTC),
                    apps_stay: true,
                    given: Some(SamlGiven::default()),
                },
                json!({
                    "kind": "saml_key_activated", "key": id, "fingerprint": "AB:CD",
                    "expires_at": "2032-01-09T12:00:00Z", "back": false,
                    "since": "2027-01-10T12:00:00Z", "apps_stay": true,
                    "given": { "apps": [], "more": 0 },
                }),
            ),
            (
                Event::SamlAppKeyChanged {
                    app: app.clone(),
                    key: saml,
                    fingerprint: "AB:CD".to_owned(),
                    expires_at: datetime!(2032-01-09 12:00 UTC),
                    back: false,
                },
                json!({
                    "kind": "saml_app_key_changed", "app": wiki, "key": id, "fingerprint": "AB:CD",
                    "expires_at": "2032-01-09T12:00:00Z", "back": false,
                }),
            ),
            (
                Event::SamlKeyEnded { key: saml },
                json!({ "kind": "saml_key_ended", "key": id }),
            ),
            // 32c
            (
                Event::SamlPersonIdChanged {
                    app: app.clone(),
                    member: member.clone(),
                    was: Vec::new(),
                    there: Vec::new(),
                    kept: false,
                    changes: called.clone(),
                },
                json!({
                    "kind": "saml_person_id_changed", "app": wiki, "member": robin,
                    "changes": [{ "field": "saml.person_id", "from": "", "to": "robin-7" }],
                }),
            ),
            (
                Event::SamlPersonIdChanged {
                    app: app.clone(),
                    member: member.clone(),
                    was: vec![kim()],
                    there: vec![SamlNameHeld {
                        app: app.clone(),
                        person: member.clone(),
                    }],
                    kept: true,
                    changes: called,
                },
                json!({
                    "kind": "saml_person_id_changed", "app": wiki, "member": robin,
                    "was": [{ "id": id, "name": "Kim Park", "left_at": "2027-01-10T12:00:00Z" }],
                    "there": [{ "app": wiki, "person": robin }], "kept": true,
                    "changes": [{ "field": "saml.person_id", "from": "", "to": "robin-7" }],
                }),
            ),
            // 31
            (
                Event::MoveAgreed {
                    id: MoveId::from_uuid(id),
                },
                json!({ "kind": "move_agreed", "move": id }),
            ),
            (
                Event::MemberBrought {
                    member: member.clone(),
                    was_here: false,
                    with_password: true,
                },
                json!({ "kind": "member_brought", "member": robin, "was_here": false, "with_password": true }),
            ),
            (
                Event::BroughtPasswordEnded {
                    member: member.clone(),
                },
                json!({ "kind": "brought_password_ended", "member": robin }),
            ),
            (
                Event::BroughtNameChanged {
                    member: member.clone(),
                },
                json!({ "kind": "brought_name_changed", "member": robin }),
            ),
            (
                Event::AppPersonIdKept {
                    app: app.clone(),
                    member: member.clone(),
                },
                json!({ "kind": "app_person_id_kept", "app": wiki, "member": robin }),
            ),
            // 32d
            (
                Event::SamlNameRefused {
                    app: app.clone(),
                    was: vec![kim()],
                    elsewhere: false,
                },
                json!({
                    "kind": "saml_name_refused", "app": wiki, "elsewhere": false,
                    "was": [{ "id": id, "name": "Kim Park", "left_at": "2027-01-10T12:00:00Z" }],
                }),
            ),
            (
                Event::SamlNameRefused {
                    app: app.clone(),
                    was: Vec::new(),
                    elsewhere: true,
                },
                json!({ "kind": "saml_name_refused", "app": wiki, "elsewhere": true }),
            ),
            (
                Event::SamlAnswerTooLong { app: app.clone() },
                json!({ "kind": "saml_answer_too_long", "app": wiki }),
            ),
            (
                Event::SamlIdShared {
                    app: app.clone(),
                    saml_id: "https://wiki.example.com".to_owned(),
                    answers_to: vec!["https://wiki.example.com/saml".to_owned()],
                    attributes: vec!["role=name".to_owned()],
                    set_up: None,
                    others: vec![SamlAppBefore {
                        app: app.clone(),
                        now: crate::SamlAppNow::AnotherId,
                        people: 2,
                        attributes: Vec::new(),
                        saml_id: "https://wiki.example.com".to_owned(),
                        addresses: Vec::new(),
                        account: crate::SamlAccount::Same,
                    }],
                },
                json!({
                    "kind": "saml_id_shared", "app": wiki, "saml_id": "https://wiki.example.com",
                    "answers_to": ["https://wiki.example.com/saml"], "attributes": ["role=name"],
                    "others": [{
                        "id": wiki["id"], "name": wiki["name"], "title": wiki["title"],
                        "now": "another_id", "people": 2, "attributes": [], "addresses": [], "account": "same",
                        "saml_id": "https://wiki.example.com",
                    }],
                }),
            ),
            // 33
            (
                Event::AccountsAgreed {
                    app: app.clone(),
                    preview: PreviewId::from_uuid(id),
                    part: Part::Usual,
                    counts: [(Kind::Make, 40), (Kind::TurnOff, 2)].into(),
                    not_theirs: SaidNotTheirs::default(),
                },
                json!({
                    "kind": "accounts_agreed", "app": wiki, "preview": id, "part": "usual",
                    "counts": { "make": 40, "turn_off": 2 },
                }),
            ),
            (
                Event::AccountsAgreed {
                    app: app.clone(),
                    preview: PreviewId::from_uuid(id),
                    part: Part::Deletions,
                    counts: [(Kind::Delete, 2)].into(),
                    not_theirs: SaidNotTheirs {
                        many: 1,
                        first: vec![member.clone()],
                    },
                },
                json!({
                    "kind": "accounts_agreed", "app": wiki, "preview": id, "part": "deletions",
                    "counts": { "delete": 2 }, "not_theirs": { "many": 1, "first": [robin] },
                }),
            ),
            (
                Event::AccountAnswered {
                    app: app.clone(),
                    member: member.clone(),
                    answer: YesTo::TakeOver,
                    had_by: None,
                    beside: Vec::new(),
                    was_not_theirs: false,
                },
                json!({
                    "kind": "account_answered", "app": wiki, "member": robin, "answer": "take_over",
                }),
            ),
            (
                Event::AccountAnswered {
                    app: app.clone(),
                    member: member.clone(),
                    answer: YesTo::HandOver,
                    had_by: Some(member.clone()),
                    beside: vec![member.clone()],
                    was_not_theirs: true,
                },
                json!({
                    "kind": "account_answered", "app": wiki, "member": robin, "answer": "hand_over",
                    "had_by": robin, "beside": [robin], "was_not_theirs": true,
                }),
            ),
            (
                Event::AccountDeletionSent {
                    app: app.clone(),
                    member: member.clone(),
                    account: "7902699b".to_owned(),
                    agreed: false,
                },
                json!({
                    "kind": "account_deletion_sent", "app": wiki, "member": robin, "account": "7902699b",
                    "agreed": false,
                }),
            ),
            (
                Event::AccountStays {
                    app: app.clone(),
                    member: member.clone(),
                },
                json!({ "kind": "account_stays", "app": wiki, "member": robin }),
            ),
            (
                Event::AccountWriteSent {
                    app: app.clone(),
                    member: member.clone(),
                    did: AccountDid::Made,
                },
                json!({ "kind": "account_write_sent", "app": wiki, "member": robin, "did": "made" }),
            ),
            (
                Event::AccountWritten {
                    app: app.clone(),
                    member: member.clone(),
                    did: AccountDid::TurnedOff,
                },
                json!({ "kind": "account_written", "app": wiki, "member": robin, "did": "turned_off" }),
            ),
            // 40
            (
                Event::SignedUp {
                    member: member.clone(),
                    app: app.clone(),
                    domain: None,
                },
                json!({ "kind": "signed_up", "member": robin, "app": wiki }),
            ),
            (
                Event::JoinedByOutsideLogin {
                    member: member.clone(),
                    login: google.clone(),
                },
                json!({ "kind": "joined_by_outside_login", "member": robin, "login": named_google }),
            ),
            // 44
            (
                Event::LookChanged {
                    app: Some(app.clone()),
                    changes: changes(),
                },
                json!({ "kind": "look_changed", "app": wiki, "changes": changed }),
            ),
            (
                Event::OrganizationEnded {
                    organization: organization(),
                },
                json!({ "kind": "organization_ended", "organization": northwind }),
            ),
            (
                Event::OrganizationBroughtBack {
                    organization: organization(),
                },
                json!({ "kind": "organization_brought_back", "organization": northwind }),
            ),
            (
                Event::DatabaseRestored {
                    known_until: Some(OffsetDateTime::UNIX_EPOCH),
                    sign_ins: 4,
                    keys: 3,
                    invitations: 2,
                    approvals: 1,
                },
                json!({ "kind": "database_restored", "known_until": "1970-01-01T00:00:00Z", "sign_ins": 4,
                    "keys": 3, "invitations": 2, "approvals": 1 }),
            ),
            (
                Event::RestoreLookedThrough,
                json!({ "kind": "restore_looked_through" }),
            ),
            (
                Event::OutsideLoginAdded {
                    login: google.clone(),
                    set_up: bare,
                },
                json!({
                    "kind": "outside_login_added", "login": named_google,
                    "set_up": { "kind": "google", "lets_in": "here_or_invited" },
                }),
            ),
            (
                Event::OutsideLoginChanged {
                    login: google.clone(),
                    changes: vec![Change {
                        field: "client_secret".to_owned(),
                        from: String::new(),
                        to: "given".to_owned(),
                    }],
                    set_up: whole.clone(),
                },
                json!({
                    "kind": "outside_login_changed", "login": named_google,
                    "changes": [{ "field": "client_secret", "from": "", "to": "given" }],
                    "set_up": told_whole,
                }),
            ),
            (
                Event::OutsideLoginTried {
                    login: google.clone(),
                },
                json!({ "kind": "outside_login_tried", "login": named_google }),
            ),
            (
                Event::OutsideLoginRemoved {
                    login: google.clone(),
                    set_up: whole.clone(),
                    let_in: None,
                },
                json!({ "kind": "outside_login_removed", "login": named_google, "set_up": told_whole }),
            ),
            (
                Event::OutsideLoginOpened {
                    login: google.clone(),
                    app: app.clone(),
                },
                json!({ "kind": "outside_login_opened", "login": named_google, "app": wiki }),
            ),
            (
                Event::OutsideLoginClosed {
                    login: google.clone(),
                    app: app.clone(),
                },
                json!({ "kind": "outside_login_closed", "login": named_google, "app": wiki }),
            ),
            (
                Event::OutsideAccountRemoved {
                    member: member.clone(),
                    login: Some(google.clone()),
                },
                json!({
                    "kind": "outside_account_removed", "member": { "id": id, "name": "Robin" },
                    "login": named_google,
                }),
            ),
            (
                Event::OutsideLoginTurnedOn {
                    kept: Vec::new(),
                    names_are_addresses: false,
                    login: google.clone(),
                    set_up: whole.clone(),
                    before: Some(Box::new(OutsideBefore {
                        set_up_by: None,
                        tried_by: Some(Maker::Operator),
                        tried_at: OffsetDateTime::UNIX_EPOCH,
                        owners: None,
                        believes: None,
                        reader: None,
                    })),
                },
                json!({
                    "kind": "outside_login_turned_on", "login": named_google, "set_up": told_whole,
                    "before": { "tried_by": "Operator", "tried_at": "1970-01-01T00:00:00Z" },
                }),
            ),
            (
                Event::OutsideLoginTurnedOff {
                    login: google.clone(),
                    set_up: whole,
                    let_in: Some(OutsideLetIn {
                        people: 3,
                        no_way: 1,
                        ..OutsideLetIn::default()
                    }),
                },
                json!({
                    "kind": "outside_login_turned_off", "login": named_google, "set_up": told_whole,
                    "let_in": { "people": 3, "joined_lately": 0, "address_not_said": 0, "sets_up": 0,
                        "no_way": 1, "agents": 0 },
                }),
            ),
            (
                Event::OutsideLoginConnected {
                    login: google.clone(),
                    address: Some("robin@example.com".to_owned()),
                    certificate: None,
                },
                json!({
                    "kind": "outside_login_connected", "login": named_google, "address": "robin@example.com",
                }),
            ),
            (
                Event::OutsideLoginUsed {
                    login: google.clone(),
                    certificate: "AB:CD".to_owned(),
                },
                json!({
                    "kind": "outside_login_used", "login": named_google, "certificate": "AB:CD",
                }),
            ),
            (
                Event::OutsideLoginDisconnected {
                    login: google.clone(),
                    address: None,
                },
                json!({ "kind": "outside_login_disconnected", "login": named_google }),
            ),
            (
                Event::OutsideLoginRefused {
                    login: google.clone(),
                },
                json!({ "kind": "outside_login_refused", "login": named_google }),
            ),
            (
                Event::OutsideLoginFailed {
                    login: google.clone(),
                    why: "client_refused".to_owned(),
                    brought_by_browser: false,
                },
                json!({
                    "kind": "outside_login_failed", "login": named_google, "why": "client_refused",
                }),
            ),
            (
                Event::OutsideLoginFailed {
                    login: google,
                    why: "client_refused".to_owned(),
                    brought_by_browser: true,
                },
                json!({
                    "kind": "outside_login_failed", "login": named_google, "why": "client_refused",
                    "brought_by_browser": true,
                }),
            ),
            (
                Event::SignUpTurnedOn {
                    app: app.clone(),
                    into: Some(organization()),
                    domains: Vec::new(),
                    waits: false,
                },
                json!({ "kind": "sign_up_turned_on", "app": wiki, "into": northwind }),
            ),
            (
                Event::SignUpChanged {
                    app: app.clone(),
                    changes: vec![Change {
                        field: "sign_up.waits".to_owned(),
                        from: "false".to_owned(),
                        to: "true".to_owned(),
                    }],
                },
                json!({ "kind": "sign_up_changed", "app": wiki, "changes": [
                    { "field": "sign_up.waits", "from": "false", "to": "true" },
                ] }),
            ),
            (
                Event::SignUpTurnedOff { app: app.clone() },
                json!({ "kind": "sign_up_turned_off", "app": wiki }),
            ),
            // 42
            (
                Event::CustomerChanged {
                    app: app.clone(),
                    customer: organization(),
                    their_id: Some("shop-7".to_owned()),
                    was: Some("shop-3".to_owned()),
                    had_by: None,
                },
                json!({
                    "kind": "customer_changed", "app": wiki, "customer": northwind, "their_id": "shop-7",
                    "was": "shop-3",
                }),
            ),
            (
                Event::CustomerInvited {
                    app: app.clone(),
                    customer: organization(),
                },
                json!({ "kind": "customer_invited", "app": wiki, "customer": northwind }),
            ),
            (
                Event::CustomerMakingTurnedOn { app: app.clone() },
                json!({ "kind": "customer_making_turned_on", "app": wiki }),
            ),
            (
                Event::CustomerMakingTurnedOff { app: app.clone() },
                json!({ "kind": "customer_making_turned_off", "app": wiki }),
            ),
        ] {
            assert_eq!(serde_json::to_value(&event).unwrap(), stored);
            kinds.push(stored["kind"].as_str().unwrap().to_owned());
            assert_eq!(
                serde_json::from_value::<Event>(stored.clone()).unwrap(),
                event
            );
            // Nobody asks for one of these: they happen when people sign in.
            let happens = [
                "app_opened",
                "app_refused",
                "app_request_refused",
                "tries_refused",
                "app_signed_out",
                "refresh_replayed",
                "sign_out_not_told",
                "saml_answer_too_long",
                "saml_name_refused",
            ];
            if stored["kind"]
                .as_str()
                .is_some_and(|kind| happens.contains(&kind))
            {
                continue;
            }
            // An agent can call each of these something else, and ask about it then.
            let named: BTreeSet<_> = event.names().into_iter().map(|(kind, ..)| kind).collect();
            let has = |field: &str| !stored[field].is_null();
            let is_mention = |one: &Value| one["title"].is_string();
            let holder = [&stored["to"], &stored["from"]];
            let holds = |kind: &str| holder.iter().any(|one| !one[kind].is_null());
            let person = |one: &Value| one["name"].is_string() && !is_mention(one);
            let is_person = has("member")
                || person(&stored["owner"])
                || holder.iter().any(|one| person(one))
                || has("not_theirs");
            for (kind, expected) in [
                (KnownKind::App, has("app") || has("apps") || has("for_app")),
                (KnownKind::AppRole, has("app") && has("role")),
                (
                    KnownKind::Group,
                    has("group") || has("groups") || holds("group"),
                ),
                (KnownKind::Person, is_person || holds("person")),
            ] {
                assert_eq!(named.contains(&kind), expected, "{kind:?} of {stored}");
            }
        }
        kinds.dedup();
        assert_eq!(kinds, Event::KINDS);
        assert!(serde_json::from_value::<Event>(Value::Null).is_err());
    }

    /// Whatever can be ended, by any ticket, so that none finds itself without a way past a full line.
    #[test]
    fn each_end_there_is_counts_as_taking_away() {
        let id = Uuid::from_u128(7);
        let named = json!({ "id": id, "name": "robin" });
        let mention = json!({ "id": id, "name": "wiki", "title": "Wiki" });
        let changed =
            |field: &str, to: &str| json!([{ "field": field, "from": "before", "to": to }]);
        let ends = |kind: &str, mut told: Value| {
            told["kind"] = kind.into();
            serde_json::from_value::<Event>(told).unwrap().takes_away()
        };
        let app = json!({ "app": mention });
        for (kind, told) in [
            (
                "domain_joins_changed",
                json!({ "domain": "lakeside.example", "joins": false }),
            ),
            ("session_ended", json!({})),
            ("domain_removed", json!({ "domain": "example.com" })),
            ("role_taken", json!({ "from": named, "role": "admin" })),
            ("membership_ended", json!({ "member": named, "roles": [] })),
            (
                "leave_date_set",
                json!({ "member": named, "roles": [], "at": "2027-01-31T17:00:00Z" }),
            ),
            ("group_removed", json!({ "group": mention })),
            (
                "group_member_removed",
                json!({ "group": mention, "member": named }),
            ),
            (
                "app_changed",
                json!({ "app": mention, "changes": changed("enabled", "false") }),
            ),
            ("app_removed", app.clone()),
            ("app_secret_made", app.clone()),
            (
                "access_taken",
                json!({ "app": mention, "from": { "group": mention } }),
            ),
            ("key_ended", json!({ "agent": named, "key": id })),
            ("app_signed_out", app.clone()),
            ("refresh_replayed", app.clone()),
            ("passkey_removed", json!({})),
            ("password_set", json!({})),
            ("password_removed", json!({})),
            ("second_step_removed", json!({})),
            ("recovery_codes_made", json!({})),
            ("recovery_codes_removed", json!({ "why": "recovered" })),
            ("signed_out_elsewhere", json!({})),
            ("address_given_up", json!({ "address": "a@example.com" })),
            (
                "invitation_ended",
                json!({ "invitation": id, "address": "a@example.com" }),
            ),
            ("mail_settings_removed", json!({})),
            (
                "sign_in_rules_changed",
                json!({ "changes": changed("methods", "passkey") }),
            ),
            (
                "app_role_removed",
                json!({ "app": mention, "role": "editor" }),
            ),
            (
                "app_offer_answered",
                json!({ "app": mention, "by": mention, "accepted": false }),
            ),
            (
                "app_closed_to",
                json!({ "app": mention, "organization": mention }),
            ),
            (
                "front_check_changed",
                json!({ "app": mention,
                "changes": changed("proxy_networks", "192.0.2.0/24") }),
            ),
            (
                "front_check_changed",
                json!({ "app": mention, "changes": changed("host", "b.example.com") }),
            ),
            ("proxy_key_made", app.clone()),
            ("front_check_ended", app.clone()),
            (
                "host_freed",
                json!({ "app": mention, "host": "a.example.com" }),
            ),
            (
                "approval_answered",
                json!({ "approval": id, "approved": false }),
            ),
            ("agent_ended", json!({ "agent": named })),
            (
                "saml_key_activated",
                json!({ "key": id, "fingerprint": "AB:CD", "expires_at": "2032-01-09T12:00:00Z",
                    "back": false, "since": "2027-01-10T12:00:00Z" }),
            ),
            (
                "saml_app_key_changed",
                json!({ "app": mention, "key": id, "fingerprint": "AB:CD",
                    "expires_at": "2032-01-09T12:00:00Z", "back": false }),
            ),
            ("saml_key_ended", json!({ "key": id })),
            ("outside_account_removed", json!({ "member": named })),
            (
                "outside_login_removed",
                json!({ "login": named, "set_up": { "kind": "google", "lets_in": "everybody" } }),
            ),
            (
                "outside_login_turned_off",
                json!({ "login": named, "set_up": { "kind": "google", "lets_in": "everybody" } }),
            ),
            (
                "outside_login_closed",
                json!({ "login": named, "app": mention }),
            ),
        ] {
            assert!(ends(kind, told), "{kind}");
        }
        for (kind, told) in [
            (
                "app_changed",
                json!({ "app": mention, "changes": changed("enabled", "true") }),
            ),
            (
                "app_changed",
                json!({ "app": mention, "changes": changed("title", "false") }),
            ),
            (
                "app_offer_answered",
                json!({ "app": mention, "by": mention, "accepted": true }),
            ),
            ("front_check_added", app.clone()),
            (
                "front_check_changed",
                json!({ "app": mention, "changes": changed("refuse_sent_headers", "true") }),
            ),
            (
                "approval_answered",
                json!({ "approval": id, "approved": true }),
            ),
            // What it takes away has an entry of its own.
            ("plan_applied", json!({ "plan": id, "file": "logins.toml" })),
        ] {
            assert!(!ends(kind, told), "{kind}");
        }
    }
}
