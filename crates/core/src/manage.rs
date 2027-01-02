//! What the API reads and changes in an organization, and why it is refused.
//!
//! Everything takes an [`Acting`], which is where the organization comes from: there is no way to name
//! another one. A change is judged again by who acts at that moment, in its own transaction, and is
//! written in the audit log with it.

use std::collections::BTreeSet;
use std::future::Future;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::approvals::{OUTLASTS, PKCE, TOLD_OF_SIGN_OUT};
use crate::{
    AccessId, Acting, AgentId, AppId, ApprovalFailure, AskingFailure, Change, DomainFailure, Entry,
    EntryFilter, EntryId, ExplainFailure, ForGood, FrontCheckFailure, GroupId, HadBy, IdsMissing,
    InvitationFailure, KeyId, LeaveDate, MailFailure, MembershipId, Method, Named, NewGroup,
    NotAllowed, OrganizationFailure, OrganizationId, OutsideLoginFailure, PlanFailure, Role,
    RoleId, SamlConnection, SamlFailure, SamlKeyFailure, Session, SignUpFailure, Storage,
    provisioning::ProvisioningFailure,
};

/// How something is pointed at: by its id, or by the short name it has in its organization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ref<I> {
    Id(I),
    Name(String),
}

/// What somebody types to find something. It is found when every word is somewhere in what it is
/// called, in capitals or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words(pub Vec<String>);

/// Part of a list. What comes after `after`, and no more than `limit` of it.
#[derive(Clone, Copy, Debug)]
pub struct Page<I> {
    pub after: Option<I>,
    pub limit: u16,
}

/// Where a list that is sorted by name goes on: after the one with these. It holds what they were sorted by,
/// so the list goes on in the same place when that one is called something else since, or is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByName {
    pub name: String,
    pub address: String,
    pub id: Uuid,
}

/// Part of a list that is sorted by name and then by address, without regard to capitals or to marks on
/// letters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sorted<T> {
    pub items: Vec<T>,
    /// Where it goes on. None when there are no others after these.
    pub next: Option<ByName>,
    /// How many there are in all, on every page.
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed<T> {
    pub items: Vec<T>,
    /// Whether there are others after these.
    pub more: bool,
}

/// Something with a short name and a title, as others mention it. In the audit log it is what it was
/// called at the time.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Mention<I> {
    pub id: I,
    /// For addresses, files and commands.
    pub name: String,
    /// For people to read.
    pub title: String,
}

/// Whoever acts, as the organization calls them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whoami {
    pub organization: Mention<OrganizationId>,
    /// The name of the agent or of the membership.
    pub name: String,
    /// The only apps that the key changes something of, when it is for named ones.
    pub apps: Option<Vec<Mention<AppId>>>,
    /// Whether the address that the organization shows of them is a verified one, which is when apps are
    /// told it. None for whoever is no person.
    pub address_is_verified: Option<bool>,
}

/// A person as their organization knows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: MembershipId,
    pub name: String,
    /// For apps that ask for a first and a last name apart. Nobody splits them off the name.
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    pub address: String,
    pub external_id: Option<String>,
    /// Counts the changes of the names and the address.
    pub version: i64,
    /// Inside Hallkeep.
    pub roles: BTreeSet<Role>,
    pub groups: Vec<Mention<GroupId>>,
    pub created_at: OffsetDateTime,
    pub ended_at: Option<OffsetDateTime>,
    /// The date on which they are to leave. None for almost everybody.
    pub leaving: Option<LeaveDate>,
    /// When their name and address were taken out, if they left and have not come back since.
    pub name_removed_at: Option<OffsetDateTime>,
    /// None while the name and the address are as they were when the person first joined. For whoever left
    /// and came back it is the invitation, and whoever made it.
    pub changed: Option<MemberChanged>,
}

/// What is known of a person who belongs here beside what their organization wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberKnown {
    /// The recovery that was started here last, while its link can still work, for whoever may start one.
    pub recovery: Option<RecoveryUnderWay>,
}

/// A recovery that somebody of the organization started. Whether the link was sent or used is not in it: the
/// person can have shown an address to be theirs somewhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryUnderWay {
    pub started_at: OffsetDateTime,
    pub by: Maker,
    /// When its link stops working, if the letter went out at once.
    pub until: OffsetDateTime,
}

/// The last change of what somebody is called or shown with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberChanged {
    pub at: OffsetDateTime,
    pub by: Maker,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberFilter {
    pub search: Option<Words>,
    /// The whole of their name, in any mix of capitals. Several people can have it.
    pub called: Option<String>,
    /// The address the organization wrote, in any mix of capitals.
    pub address: Option<String>,
    /// Only the members of this group.
    pub group: Option<GroupId>,
    /// Only who has this role. The API does not ask for [`Role::Member`], which not everybody has written down.
    pub role: Option<Role>,
    /// Also those whose membership has ended.
    pub ended: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub id: AppId,
    pub name: String,
    pub title: String,
    pub enabled: bool,
    /// Counts the changes to the app and its connection.
    pub version: i64,
    /// How many times access to it was given, to a person or a group.
    pub grants: i64,
    pub created_at: OffsetDateTime,
    /// Where the page with a person's apps leads. Without one the app is not on it.
    pub launch_address: Option<String>,
    /// Whether it cannot do without a first and a last name. Nobody is kept out by it: see [`Lacking`].
    pub needs_full_name: bool,
    /// The name of the template that it was made from. It is told and never decides anything.
    pub template: Option<String>,
    pub connection: AppConnection,
}

/// How an app signs people in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppConnection {
    /// With OpenID Connect, or behind a front check, which signs people in by it.
    Oidc(OidcConnection),
    Saml(Box<SamlConnection>),
}

/// Those of one organization who have access to an app that needs a first and a last name, and lack one of
/// them or both. Those of other organizations that the app is open to are theirs to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lacking {
    pub total: u64,
    /// The first of them by name, at most [`MOST_LACKING_NAMED`].
    pub first: Vec<Named<MembershipId>>,
}

/// How many of those who lack a name are named.
pub const MOST_LACKING_NAMED: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OidcConnection {
    pub client_id: String,
    /// Whether the app cannot keep a secret, and so has none.
    pub public: bool,
    pub pkce_required: bool,
    pub redirect_addresses: Vec<String>,
    /// Where the app's front check takes people back, which is allowed beside the list for as long as
    /// there is one. Nobody sets it by itself.
    pub front_check_address: Option<String>,
    pub logout_addresses: Vec<String>,
    pub groups_in_id_token: bool,
    pub profile_in_id_token: bool,
    /// Whether it gets a refresh token when it asks for one.
    pub offline_access: bool,
    /// Whether that token goes on working when the person signs out of Hallkeep.
    pub outlasts_sign_out: bool,
    /// Where it is told that someone signed out.
    pub tell_sign_out_address: Option<String>,
}

/// An app to add, with its connection.
#[derive(Clone, Debug)]
pub struct NewApp {
    pub name: String,
    pub title: String,
    /// The hash of its secret. None for an app that cannot keep one.
    pub secret: Option<[u8; 32]>,
    pub pkce_required: bool,
    pub redirect_addresses: Vec<String>,
    pub logout_addresses: Vec<String>,
    pub groups_in_id_token: bool,
    pub profile_in_id_token: bool,
    pub launch_address: Option<String>,
    pub offline_access: bool,
    pub outlasts_sign_out: bool,
    pub tell_sign_out_address: Option<String>,
    pub needs_full_name: bool,
    /// The name of the template that it was made from. It is told and never decides anything.
    pub template: Option<String>,
}

/// What to change of an app. What is None stays as it is, and `Some(None)` takes an address away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppChange {
    pub name: Option<String>,
    pub title: Option<String>,
    pub enabled: Option<bool>,
    pub pkce_required: Option<bool>,
    pub redirect_addresses: Option<Vec<String>>,
    pub logout_addresses: Option<Vec<String>>,
    pub groups_in_id_token: Option<bool>,
    pub profile_in_id_token: Option<bool>,
    pub launch_address: Option<Option<String>>,
    pub offline_access: Option<bool>,
    pub outlasts_sign_out: Option<bool>,
    pub tell_sign_out_address: Option<Option<String>>,
    pub needs_full_name: Option<bool>,
}

impl AppChange {
    /// Whether it sets how an app uses OpenID Connect. One that uses SAML has nothing of this.
    pub fn is_of_oidc(&self) -> bool {
        let of_any_app = Self {
            name: self.name.clone(),
            title: self.title.clone(),
            enabled: self.enabled,
            launch_address: self.launch_address.clone(),
            needs_full_name: self.needs_full_name,
            ..Self::default()
        };
        *self != of_any_app
    }
}

impl App {
    pub fn oidc(&self) -> Option<&OidcConnection> {
        match &self.connection {
            AppConnection::Oidc(oidc) => Some(oidc),
            AppConnection::Saml(_) => None,
        }
    }

    pub fn saml(&self) -> Option<&SamlConnection> {
        match &self.connection {
            AppConnection::Oidc(_) => None,
            AppConnection::Saml(saml) => Some(saml),
        }
    }

    pub fn oidc_mut(&mut self) -> Option<&mut OidcConnection> {
        match &mut self.connection {
            AppConnection::Oidc(oidc) => Some(oidc),
            AppConnection::Saml(_) => None,
        }
    }

    /// The app as it becomes, and each setting that differs from what it is now. Of one that uses SAML
    /// nothing changes here that is of OpenID Connect: see [`AppChange::is_of_oidc`].
    pub fn changed(&self, change: &AppChange) -> (Self, Vec<Change>) {
        let mut becomes = self.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.text("name", &mut becomes.name, &change.name);
        set.text("title", &mut becomes.title, &change.title);
        set.switch("enabled", &mut becomes.enabled, change.enabled);
        let needs = &mut becomes.needs_full_name;
        set.switch("needs_full_name", needs, change.needs_full_name);
        let address = &mut becomes.launch_address;
        set.maybe("launch_address", address, &change.launch_address);
        let Some(oidc) = becomes.oidc_mut() else {
            return (becomes, changes);
        };
        let pkce = &mut oidc.pkce_required;
        set.switch(PKCE, pkce, change.pkce_required);
        let addresses = &mut oidc.redirect_addresses;
        set.list(
            "oidc.redirect_addresses",
            addresses,
            &change.redirect_addresses,
        );
        let addresses = &mut oidc.logout_addresses;
        set.list("oidc.logout_addresses", addresses, &change.logout_addresses);
        let groups = &mut oidc.groups_in_id_token;
        set.switch("oidc.groups_in_id_token", groups, change.groups_in_id_token);
        let profile = &mut oidc.profile_in_id_token;
        set.switch(
            "oidc.profile_in_id_token",
            profile,
            change.profile_in_id_token,
        );
        let offline = &mut oidc.offline_access;
        let refreshed = *offline;
        set.switch("oidc.offline_access", offline, change.offline_access);
        let refreshes = *offline;
        let outlasts = &mut oidc.outlasts_sign_out;
        let was_set = *outlasts;
        set.switch(OUTLASTS, outlasts, change.outlasts_sign_out);
        // Without refresh tokens nothing outlasts a sign-out, whatever is set. With them it begins to, which is a
        // change of its own although the setting stays.
        let begins = !refreshed && refreshes && was_set && *outlasts;
        let address = &mut oidc.tell_sign_out_address;
        set.maybe(TOLD_OF_SIGN_OUT, address, &change.tell_sign_out_address);
        if begins {
            changes.push(Change {
                field: OUTLASTS.to_owned(),
                from: false.to_string(),
                to: true.to_string(),
            });
        }
        (becomes, changes)
    }
}

/// Sets what was given, and notes it where that made a difference.
pub(crate) struct Setter<'a>(pub &'a mut Vec<Change>);

impl Setter<'_> {
    pub fn set<T: PartialEq + Clone>(
        &mut self,
        field: &str,
        now: &mut T,
        becomes: Option<&T>,
        shown: fn(&T) -> String,
    ) {
        if let Some(becomes) = becomes.filter(|becomes| *becomes != now) {
            self.0.push(Change {
                field: field.to_owned(),
                from: shown(now),
                to: shown(becomes),
            });
            *now = becomes.clone();
        }
    }

    pub fn text(&mut self, field: &str, now: &mut String, becomes: &Option<String>) {
        self.set(field, now, becomes.as_ref(), String::clone);
    }

    /// What can be without a value. Then the log says nothing there.
    pub fn maybe(
        &mut self,
        field: &str,
        now: &mut Option<String>,
        becomes: &Option<Option<String>>,
    ) {
        self.set(field, now, becomes.as_ref(), |text| {
            text.clone().unwrap_or_default()
        });
    }

    pub fn switch(&mut self, field: &str, now: &mut bool, becomes: Option<bool>) {
        self.set(field, now, becomes.as_ref(), bool::to_string);
    }

    pub fn number(&mut self, field: &str, now: &mut u16, becomes: Option<u16>) {
        self.set(field, now, becomes.as_ref(), u16::to_string);
    }

    pub fn methods(
        &mut self,
        field: &str,
        now: &mut BTreeSet<Method>,
        becomes: &Option<BTreeSet<Method>>,
    ) {
        self.set(field, now, becomes.as_ref(), |methods| {
            let methods: Vec<_> = methods.iter().map(|method| method.as_str()).collect();
            methods.join(", ")
        });
    }

    /// By their ids, as whoever reads it can look them up. A name would have to be taken out with the person.
    pub fn members(
        &mut self,
        field: &str,
        now: &mut BTreeSet<MembershipId>,
        becomes: &Option<BTreeSet<MembershipId>>,
    ) {
        self.set(field, now, becomes.as_ref(), |members| {
            let members: Vec<_> = members.iter().map(|id| id.as_uuid().to_string()).collect();
            members.join(", ")
        });
    }

    pub fn list(&mut self, field: &str, now: &mut Vec<String>, becomes: &Option<Vec<String>>) {
        self.set(field, now, becomes.as_ref(), |list| list.join(" "));
    }
}

/// Whom access is given to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holder<P, G> {
    Person(P),
    Group(G),
}

/// Access to an app, as it was given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: AccessId,
    pub app: Mention<AppId>,
    /// While an app is turned off, access to it opens nothing.
    pub app_enabled: bool,
    pub to: Holder<Named<MembershipId>, Mention<GroupId>>,
    /// The role in the app that came with it.
    pub role: Option<String>,
    pub created_at: OffsetDateTime,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GrantFilter {
    pub app: Option<AppId>,
    /// What was given to this person directly. What they have through a group is the group's.
    pub person: Option<MembershipId>,
    pub group: Option<GroupId>,
    /// Only what groups were given, whichever they are, or only what people were.
    pub given_to: Option<Holder<(), ()>>,
}

/// An agent's key, without the secret itself, which nobody can read again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub id: KeyId,
    pub agent: Named<AgentId>,
    /// The agent's.
    pub role: Role,
    /// It changes nothing, whatever that role allows.
    pub read_only: bool,
    /// The only apps that it changes something of. None when it is for all that the role allows. Those
    /// that were removed since are not named.
    pub apps: Option<Vec<Mention<AppId>>>,
    /// What it does now, which is less than the agent's role when whoever made it may do less, or when it
    /// only reads. None when it does nothing.
    pub does: Option<Role>,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    /// When the key ended, or its agent.
    pub ended_at: Option<OffsetDateTime>,
    /// To within a few minutes.
    pub last_used_at: Option<OffsetDateTime>,
    pub made_by: Maker,
}

/// A working key that does less from now on, because whoever made it lost a role or left.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeyLowered {
    pub id: KeyId,
    pub agent: Named<AgentId>,
    /// What it still does. None when it does nothing.
    pub role: Option<Role>,
}

/// Who made something, as the organization calls them now.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Maker {
    Person(Named<MembershipId>),
    Agent(Named<AgentId>),
    /// Whoever runs the installation, at the machine itself.
    Operator,
}

/// A key to make, for the agent with this name. An agent that is not there yet is made.
#[derive(Clone, Debug)]
pub struct NewKey {
    pub agent: String,
    /// Needed for a new agent. For one that is there it has to be the role it has.
    pub role: Option<Role>,
    /// Whether it only reads.
    pub read_only: bool,
    /// The only apps that it may change something of. They are the organization's own.
    pub apps: Option<Vec<Ref<AppId>>>,
    /// Not after the end of the key that makes this one, so that the end of a key bounds whoever
    /// holds it.
    pub expires_at: OffsetDateTime,
    /// Whether to let it end with the key that makes it, when that ends sooner. Otherwise
    /// it is refused.
    pub may_end_sooner: bool,
    pub hash: [u8; 32],
}

/// What the caller sends with something to create, so that sending it twice creates it once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Once {
    pub key: String,
    /// All that was asked for. The same key with anything else in here is a mistake.
    pub request: String,
}

/// How long the same [`Once`] is recognized.
pub const ONCE_LASTS: time::Duration = time::Duration::hours(24);

/// What came of creating something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made<T> {
    Now(T),
    /// The same request made it before, and nothing was done this time.
    Before(T),
}

impl<T> Made<T> {
    pub fn into_inner(self) -> T {
        match self {
            Self::Now(made) | Self::Before(made) => made,
        }
    }
}

/// The kinds of thing that can be missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    Person,
    Group,
    App,
    Access,
    Key,

    // 13
    Invitation,

    // 14
    /// A role in an app.
    Role,
    /// An app that was offered to another organization.
    Offer,

    // 16
    Plan,

    // 17
    Agent,
    Approval,

    // 18
    SignIn,

    // 25b
    /// Somebody who waits for access to an app.
    AccessRequest,
    // 24
    /// An entry of the audit log.
    Entry,

    // 42
    /// A customer of an app.
    Customer,

    // 42g
    /// A domain that the organization shows to be its own.
    Domain,
}

/// How many keys of one organization work at once. Each can ask for as much as any other, so whoever
/// makes keys without end would have more and more of what Hallkeep can do.
pub const MOST_KEYS: u32 = 200;
/// How many keys of one agent work at once. It needs two while it changes from one to the next.
pub const MOST_KEYS_OF_AGENT: u32 = 10;

/// One of a list that is refused, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedOne {
    pub id: MembershipId,
    /// None where nobody here has this id.
    pub name: Option<String>,
    pub why: Failure,
}

/// Why something was not done, or not answered. Unless it says so, nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Some of a list are refused, so nothing was done with any.
    NotAll(Vec<RefusedOne>),
    /// Not there, or another organization's. The two are not told apart.
    NotFound(Thing),
    NotAllowed(NotAllowed),
    /// The short name is in use.
    NameTaken,
    /// Another customer of the app has this `their_id`.
    TheirIdTaken,
    /// An app's key does not let in somebody who left, from whom an admin took the app, or who waits for a yes there
    /// or had a no. Nor does it invite anybody new where new people wait for a yes.
    TheirAdminDecides,
    /// An app's key takes what was given by name, and nothing that comes through a group.
    AccessThroughGroup,
    /// The customer's `their_id` is not the one that the change says it takes the place of.
    TheirIdIsAnother,
    /// Another customer had this `their_id`, and the change does not say that it knows which.
    TheirIdWasAnothers(HadBy),
    /// The app is turned off, so nobody could open what would be made for it, or its key was at work.
    CustomerAppOff,
    AlreadyInGroup,
    AlreadyHasAccess,
    NotInGroup,
    /// Something that it names was removed a moment ago.
    Gone,
    /// The change was meant for an earlier version than this one.
    VersionOld(i64),
    /// So much goes for good with an app that is to be removed, and not all of it is of a kind that whoever removes
    /// it knew of.
    GoesForGood(ForGood),
    /// The app would get a secret, and know nobody again who came from another login server.
    IdsNotKept(Mention<AppId>, IdsMissing),
    /// The app cannot keep a secret.
    AppIsPublic,
    /// An app without a secret has to use PKCE.
    PublicNeedsPkce,
    /// It is something of OpenID Connect, and the app uses SAML.
    AppUsesSaml,
    /// There is no agent with this name, so it needs a role.
    AgentNeedsRole,
    /// There is an agent with this name, and it has this role.
    AgentHasRole(Role),
    /// The key that makes this one ends then, which is sooner.
    OutlivesOwnKey(OffsetDateTime),
    /// The organization has [`MOST_KEYS`] that work.
    TooManyKeys,
    /// The agent has [`MOST_KEYS_OF_AGENT`] that work.
    AgentHasTooManyKeys,
    /// They were sent [`crate::LETTERS_TO_ONE_IN_A_DAY`] letters within a day, or were to be, invitations and
    /// recoveries together.
    TooManyRecoveries,
    /// It would take too long to find what was asked for.
    TooMuchToRead,
    /// The [`Once`] key was sent before, with another request.
    OnceReused,
    /// The same request was done before, and what it made has been removed since.
    OnceGone,
    /// The database does not take a value, by the rule with this name.
    Invalid(String),
    Unavailable,
    Busy,
    /// It may have been done.
    Interrupted,
    /// A fault in Hallkeep. The log says which.
    Fault,

    // What only one part of the API can run into is listed with that part.
    Invitation(InvitationFailure),
    Mail(MailFailure),
    Organization(OrganizationFailure),
    FrontCheck(FrontCheckFailure),
    Plan(PlanFailure),
    Approval(ApprovalFailure),
    Explain(ExplainFailure),
    Asking(AskingFailure),
    SamlKey(SamlKeyFailure),
    Saml(SamlFailure),
    Provisioning(ProvisioningFailure),
    OutsideLogin(OutsideLoginFailure),
    SignUp(SignUpFailure),
    Domain(DomainFailure),
}

/// What the API needs of the database.
pub trait Management: Storage<Error: Into<Failure>> {
    /// The organizations that whoever signed in belongs to now, of which this session may show them.
    /// See [`Session::tells_of`].
    fn organizations_of(
        &self,
        session: &Session,
    ) -> impl Future<Output = Result<Vec<Mention<OrganizationId>>, Self::Error>> + Send;

    fn whoami(&self, by: &Acting) -> impl Future<Output = Result<Whoami, Self::Error>> + Send;

    /// Notes that a key was used.
    fn key_used(
        &self,
        by: &Acting,
        hash: [u8; 32],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    fn people(
        &self,
        by: &Acting,
        filter: &MemberFilter,
        page: &Page<ByName>,
    ) -> impl Future<Output = Result<Sorted<Member>, Self::Error>> + Send;

    fn person(
        &self,
        by: &Acting,
        id: MembershipId,
    ) -> impl Future<Output = Result<Member, Self::Error>> + Send;

    /// Those of the organization who have access to an app of its own, or to one that is open to it, and
    /// lack a first or a last name that the app needs. None when it needs none, or nobody lacks one.
    fn lacking_names(
        &self,
        by: &Acting,
        app: AppId,
    ) -> impl Future<Output = Result<Option<Lacking>, Self::Error>> + Send;

    /// What is known of a person beside that, as far as whoever asks may do something about it.
    fn person_known(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<MemberKnown, Self::Error>> + Send;

    fn groups(
        &self,
        by: &Acting,
        search: Option<&Words>,
        page: Page<GroupId>,
    ) -> impl Future<Output = Result<Listed<crate::Group>, Self::Error>> + Send;

    fn group(
        &self,
        by: &Acting,
        group: &Ref<GroupId>,
    ) -> impl Future<Output = Result<crate::Group, Self::Error>> + Send;

    fn add_group(
        &self,
        by: &Acting,
        new: &NewGroup,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<crate::Group>, Self::Error>> + Send;

    /// Removes the group with the access given to it. Gives it as it was.
    fn remove_group(
        &self,
        by: &Acting,
        group: &Ref<GroupId>,
    ) -> impl Future<Output = Result<crate::Group, Self::Error>> + Send;

    fn add_to_group(
        &self,
        by: &Acting,
        group: &Ref<GroupId>,
        person: MembershipId,
    ) -> impl Future<Output = Result<Member, Self::Error>> + Send;

    fn remove_from_group(
        &self,
        by: &Acting,
        group: &Ref<GroupId>,
        person: MembershipId,
    ) -> impl Future<Output = Result<Member, Self::Error>> + Send;

    /// The apps that belong to the organization, or those of them that call themselves this with SAML.
    fn apps(
        &self,
        by: &Acting,
        search: Option<&Words>,
        saml_id: Option<&str>,
        page: Page<AppId>,
    ) -> impl Future<Output = Result<Listed<App>, Self::Error>> + Send;

    fn app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
    ) -> impl Future<Output = Result<App, Self::Error>> + Send;

    /// What goes with this app when it is removed and cannot be made again.
    fn lost_with_app(
        &self,
        by: &Acting,
        app: AppId,
    ) -> impl Future<Output = Result<ForGood, Self::Error>> + Send;

    /// Adds an app that is open to the organization's own members, none of whom has access yet.
    fn add_app(
        &self,
        by: &Acting,
        new: &NewApp,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<App>, Self::Error>> + Send;

    /// `version` is the one that the change was made for. Without it, any will do.
    fn change_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &AppChange,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<App, Self::Error>> + Send;

    /// Removes the app with the access to it. Gives it as it was.
    fn remove_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
    ) -> impl Future<Output = Result<App, Self::Error>> + Send {
        self.remove_app_knowing(by, app, version, None)
    }

    /// The same for whoever knows what goes for good with it. When something of another kind goes too, nothing is
    /// removed, and it is [`Failure::GoesForGood`]. An agent that has to ask asks for all of it.
    fn remove_app_knowing(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        known: Option<&ForGood>,
    ) -> impl Future<Output = Result<App, Self::Error>> + Send;

    /// Puts another secret in the place of the app's, which stops working. With it an app that comes from another login
    /// server is switched, so where it would know nobody again it is [`Failure::IdsNotKept`], unless whoever asks says
    /// that it is right `without_ids`.
    fn new_app_secret(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        secret: [u8; 32],
        without_ids: bool,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(App, Option<IdsMissing>), Self::Error>> + Send;

    /// None unless [`Self::new_app_secret`] would refuse the app a secret as it is, for the ids that it lacks.
    fn app_lacks_ids(
        &self,
        by: &Acting,
        app: AppId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<IdsMissing>, Self::Error>> + Send;

    fn grants(
        &self,
        by: &Acting,
        filter: &GrantFilter,
        page: Page<AccessId>,
    ) -> impl Future<Output = Result<Listed<Grant>, Self::Error>> + Send;

    /// The app can be another organization's that is open to this one. `role` is one of the app's.
    fn grant(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        to: &Holder<MembershipId, Ref<GroupId>>,
        role: Option<&Ref<RoleId>>,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<Grant>, Self::Error>> + Send;

    fn remove_grant(
        &self,
        by: &Acting,
        id: AccessId,
    ) -> impl Future<Output = Result<Grant, Self::Error>> + Send;

    fn keys(
        &self,
        by: &Acting,
        page: Page<KeyId>,
    ) -> impl Future<Output = Result<Listed<Key>, Self::Error>> + Send;

    fn key(&self, by: &Acting, id: KeyId) -> impl Future<Output = Result<Key, Self::Error>> + Send;

    fn add_key(
        &self,
        by: &Acting,
        new: &NewKey,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Made<Key>, Self::Error>> + Send;

    /// Ends a key. One that ended before stays as it was.
    fn end_key(
        &self,
        by: &Acting,
        id: KeyId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Key, Self::Error>> + Send;

    /// What the caller's key does at this moment, for an answer that goes on after it began. None when it
    /// does nothing any more, and for whoever has no key.
    fn key_role(
        &self,
        by: &Acting,
    ) -> impl Future<Output = Result<Option<Role>, Self::Error>> + Send;

    /// The audit log, the newest first.
    fn entries(
        &self,
        by: &Acting,
        filter: &EntryFilter,
        page: Page<EntryId>,
    ) -> impl Future<Output = Result<Listed<Entry>, Self::Error>> + Send;

    fn entry(
        &self,
        by: &Acting,
        id: EntryId,
    ) -> impl Future<Output = Result<Entry, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App {
            id: AppId::new(),
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
            enabled: true,
            version: 3,
            grants: 0,
            created_at: OffsetDateTime::UNIX_EPOCH,
            launch_address: None,
            needs_full_name: false,
            template: None,
            connection: AppConnection::Oidc(OidcConnection {
                client_id: "wiki".to_owned(),
                public: false,
                pkce_required: true,
                redirect_addresses: vec!["https://a.example.com".to_owned()],
                front_check_address: None,
                logout_addresses: vec![],
                groups_in_id_token: false,
                profile_in_id_token: false,
                offline_access: false,
                outlasts_sign_out: false,
                tell_sign_out_address: Some("https://a.example.com/out".to_owned()),
            }),
        }
    }

    /// Refusal R75. Refresh tokens that are turned on where access is set to outlast a sign-out make it begin to, which
    /// is written down and judged as any change of that setting is.
    #[test]
    fn refresh_tokens_that_bring_back_outlasting_are_said_to() {
        let mut app = app();
        app.oidc_mut().unwrap().outlasts_sign_out = true;
        let turned = |on| AppChange {
            offline_access: Some(on),
            ..AppChange::default()
        };
        let fields = |changes: Vec<Change>| -> Vec<String> {
            changes.into_iter().map(|one| one.field).collect()
        };
        let (with, changes) = app.changed(&turned(true));
        let both = ["oidc.offline_access", "oidc.outlasts_sign_out"];
        assert_eq!(fields(changes), both);
        assert_eq!(
            fields(with.changed(&turned(false)).1),
            ["oidc.offline_access"]
        );
        app.oidc_mut().unwrap().outlasts_sign_out = false;
        assert_eq!(
            fields(app.changed(&turned(true)).1),
            ["oidc.offline_access"]
        );
    }

    #[test]
    fn a_change_touches_what_it_names_and_says_what_differs() {
        let app = app();
        let oidc = app.oidc().unwrap().clone();
        assert_eq!(app.changed(&AppChange::default()), (app.clone(), vec![]));
        let same = AppChange {
            name: Some("wiki".to_owned()),
            title: Some("Wiki".to_owned()),
            enabled: Some(true),
            pkce_required: Some(true),
            redirect_addresses: Some(oidc.redirect_addresses.clone()),
            logout_addresses: Some(vec![]),
            groups_in_id_token: Some(false),
            profile_in_id_token: Some(false),
            launch_address: Some(None),
            offline_access: Some(false),
            outlasts_sign_out: Some(false),
            tell_sign_out_address: Some(oidc.tell_sign_out_address.clone()),
            needs_full_name: Some(false),
        };
        assert_eq!(app.changed(&same), (app.clone(), vec![]));

        let two = ["https://b.example.com", "https://c.example.com"].map(str::to_owned);
        let (becomes, changes) = app.changed(&AppChange {
            name: Some("notes".to_owned()),
            title: Some("Notes".to_owned()),
            enabled: Some(false),
            pkce_required: Some(false),
            redirect_addresses: Some(two.to_vec()),
            logout_addresses: Some(two.to_vec()),
            groups_in_id_token: Some(true),
            profile_in_id_token: Some(true),
            launch_address: Some(Some("https://b.example.com/".to_owned())),
            offline_access: Some(true),
            outlasts_sign_out: Some(true),
            tell_sign_out_address: Some(None),
            needs_full_name: Some(true),
        });
        let expected = App {
            name: "notes".to_owned(),
            title: "Notes".to_owned(),
            enabled: false,
            needs_full_name: true,
            launch_address: Some("https://b.example.com/".to_owned()),
            connection: AppConnection::Oidc(OidcConnection {
                pkce_required: false,
                redirect_addresses: two.to_vec(),
                logout_addresses: two.to_vec(),
                groups_in_id_token: true,
                profile_in_id_token: true,
                offline_access: true,
                outlasts_sign_out: true,
                tell_sign_out_address: None,
                ..oidc
            }),
            ..app
        };
        assert_eq!(becomes, expected);
        let said: Vec<_> = changes
            .iter()
            .map(|change| format!("{}: {} -> {}", change.field, change.from, change.to))
            .collect();
        assert_eq!(
            said,
            [
                "name: wiki -> notes",
                "title: Wiki -> Notes",
                "enabled: true -> false",
                "needs_full_name: false -> true",
                "launch_address:  -> https://b.example.com/",
                "oidc.pkce_required: true -> false",
                "oidc.redirect_addresses: https://a.example.com -> https://b.example.com https://c.example.com",
                "oidc.logout_addresses:  -> https://b.example.com https://c.example.com",
                "oidc.groups_in_id_token: false -> true",
                "oidc.profile_in_id_token: false -> true",
                "oidc.offline_access: false -> true",
                "oidc.outlasts_sign_out: false -> true",
                "oidc.tell_sign_out_address: https://a.example.com/out -> ",
            ]
        );
    }
}
