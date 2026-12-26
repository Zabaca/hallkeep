//! What waits for a person's word before an agent's change is made (ticket 17).
//!
//! What counts as risky is said here and nowhere else, by what a change writes in the audit log. So
//! it is the same for each way that a change can be asked for, and for each line of a plan.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{
    Acting, AgentId, AppId, ApprovalId, Event, Key, KeyId, Listed, Management, MembershipId, Named,
    OrganizationId, Page, PlanId, Ref, Role, Rules, SessionRow,
};

/// How long a change waits for a person's word.
pub const APPROVAL_LASTS: Duration = Duration::DAY;
/// How long after signing in a person may say yes, and make a risky change themselves.
pub const SIGNED_IN_LATELY: Duration = Duration::minutes(15);
/// So many people can lose their access within a day before a person is asked. It counts whomever the
/// agents of an organization took it from together, or ten changes with one person each would pass.
pub const MOST_LOSE_ACCESS: usize = 10;
/// How many changes wait at once, for one agent and for all of an organization. Nobody reads more, and
/// among a thousand the one that matters is not seen.
pub const MOST_WAIT_OF_AGENT: u32 = 20;
pub const MOST_WAIT: u32 = 100;

/// Why a change by an agent waits for a person, and takes a sign-in from the last minutes when a person
/// makes it. No setting changes this list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Someone becomes an owner.
    MakesOwner,
    /// Someone becomes an admin.
    MakesAdmin,
    /// Another agent, or the same one, gets a key that changes what an admin can change.
    MakesKey,
    ChangesSignInRules,
    /// An app of the organization is opened to another one, or is on again there.
    OpensToOthers,
    /// An app of another organization is opened to the people of this one. Its owner learns who they are.
    TakesInApp,
    /// The entries of the audit log that are older go for good.
    ShortensLog,
    /// More than [`MOST_LOSE_ACCESS`] people cannot open an app any more, counting whom agents took it
    /// from within a day.
    TakesFromMany,
    /// People of another organization cannot open an app any more. How many is not known here.
    TakesFromOthers,
    /// Letters go out by another server, which reads the links in them.
    ChangesMail,
    /// Agents need no approval any more, or need it again. It is never an agent's to change.
    ChangesApproval,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MakesOwner => "makes_owner",
            Self::MakesAdmin => "makes_admin",
            Self::MakesKey => "makes_key",
            Self::ChangesSignInRules => "changes_sign_in_rules",
            Self::OpensToOthers => "opens_to_others",
            Self::TakesInApp => "takes_in_app",
            Self::ShortensLog => "shortens_log",
            Self::TakesFromMany => "takes_from_many",
            Self::TakesFromOthers => "takes_from_others",
            Self::ChangesMail => "changes_mail",
            Self::ChangesApproval => "changes_approval",
        }
    }
}

/// The setting of an organization that says whether what its agents do waits.
pub const NEED_APPROVAL: &str = "agents_need_approval";

impl Event {
    /// Why a change that writes this is risky. How many people lose something with it is counted beside
    /// this.
    pub fn risk(&self) -> Option<Risk> {
        let gives = |role: Role| match role {
            Role::Owner => Some(Risk::MakesOwner),
            Role::Admin => Some(Risk::MakesAdmin),
            Role::Helper | Role::Auditor | Role::Member => None,
        };
        match self {
            Self::RoleGiven { role, .. } | Self::InvitationMade { role, .. } => gives(*role),
            Self::KeyMade {
                role, read_only, ..
            } => {
                // One that was written before it said so is as good as the highest.
                let changes = role.is_none_or(|role| role >= Role::Admin) && !read_only;
                changes.then_some(Risk::MakesKey)
            }
            Self::SignInRulesChanged { .. } => Some(Risk::ChangesSignInRules),
            Self::AppOffered { .. } => Some(Risk::OpensToOthers),
            Self::AppOfferAnswered { accepted: true, .. } => Some(Risk::TakesInApp),
            Self::MailSettingsChanged { .. } | Self::MailSettingsRemoved => Some(Risk::ChangesMail),
            Self::OrganizationChanged { changes } => {
                let shorter = |from: &str, to: &str| match (from.parse(), to.parse::<u32>()) {
                    (Ok(from), Ok(to)) => to < from,
                    _ => true,
                };
                if changes.iter().any(|change| change.field == NEED_APPROVAL) {
                    return Some(Risk::ChangesApproval);
                }
                let shortens = changes.iter().any(|change| {
                    change.field == "audit_kept_days" && shorter(&change.from, &change.to)
                });
                shortens.then_some(Risk::ShortensLog)
            }
            // Each by its name, so that whoever adds a kind has to say whether it waits.
            Self::AppOfferAnswered {
                accepted: false, ..
            }
            | Self::SessionStarted { .. }
            | Self::SessionSteppedUp { .. }
            | Self::SessionEnded
            | Self::SignInRefused { .. }
            | Self::PasskeyAdded
            | Self::AppOpened { .. }
            | Self::AppRefused { .. }
            | Self::AppRequestRefused { .. }
            | Self::OrganizationMade { .. }
            | Self::RecoveryLinkMade { .. }
            | Self::RoleTaken { .. }
            | Self::MembershipEnded { .. }
            | Self::GroupAdded { .. }
            | Self::GroupRemoved { .. }
            | Self::GroupMemberAdded { .. }
            | Self::GroupMemberRemoved { .. }
            | Self::AppAdded { .. }
            | Self::AppChanged { .. }
            | Self::AppRemoved { .. }
            | Self::AppSecretMade { .. }
            | Self::AccessGiven { .. }
            | Self::AccessTaken { .. }
            | Self::AgentAdded { .. }
            | Self::KeyEnded { .. }
            | Self::RingKeyAdded
            | Self::SigningKeyAdded { .. }
            | Self::SigningKeyActivated { .. }
            | Self::SigningKeyRetired { .. }
            | Self::SigningKeyRemoved { .. }
            | Self::TriesRefused { .. }
            | Self::AppSignedOut { .. }
            | Self::RefreshReplayed { .. }
            | Self::SignOutNotTold { .. }
            | Self::PasskeyRemoved
            | Self::PasswordSet
            | Self::PasswordRemoved
            | Self::SecondStepSet
            | Self::SecondStepRemoved
            | Self::RecoveryCodesMade
            | Self::RecoveryStarted { .. }
            | Self::Recovered
            | Self::InvitationEnded { .. }
            | Self::InvitationAccepted { .. }
            | Self::MemberChanged { .. }
            | Self::AddressVouched { .. }
            | Self::GroupChanged { .. }
            | Self::AppRoleAdded { .. }
            | Self::AppRoleChanged { .. }
            | Self::AppRoleRemoved { .. }
            | Self::AppClosedTo { .. }
            | Self::FrontCheckAdded { .. }
            | Self::FrontCheckChanged { .. }
            | Self::ProxyKeyMade { .. }
            | Self::FrontCheckEnded { .. }
            | Self::PlanApplied { .. }
            | Self::ApprovalAsked { .. }
            | Self::ApprovalAnswered { .. }
            | Self::AgentEnded { .. } => None,
        }
    }

    /// The least role that may make this change, of those that may make any.
    fn needs(&self) -> Role {
        let owner = match self {
            Self::RoleGiven { role, .. }
            | Self::RoleTaken { role, .. }
            | Self::InvitationMade { role, .. }
            | Self::AgentAdded { role, .. } => *role == Role::Owner,
            Self::KeyMade { role, .. } => role.is_none_or(|role| role == Role::Owner),
            Self::MembershipEnded { roles, .. } => roles.contains(&Role::Owner),
            Self::OrganizationChanged { .. } => self.risk() == Some(Risk::ShortensLog),
            _ => false,
        };
        if owner { Role::Owner } else { Role::Admin }
    }

    /// The app that it is about, for a key that is good for named apps alone.
    pub fn app(&self) -> Option<AppId> {
        match self {
            Self::AppChanged { app, .. }
            | Self::AppRemoved { app }
            | Self::AppSecretMade { app }
            | Self::AccessGiven { app, .. }
            | Self::AccessTaken { app, .. }
            | Self::AppRoleAdded { app, .. }
            | Self::AppRoleChanged { app, .. }
            | Self::AppRoleRemoved { app, .. }
            | Self::AppOffered { app, .. }
            | Self::AppClosedTo { app, .. }
            | Self::FrontCheckAdded { app }
            | Self::FrontCheckChanged { app, .. }
            | Self::ProxyKeyMade { app }
            | Self::FrontCheckEnded { app } => Some(app.id),
            _ => None,
        }
    }

    /// Whether it says only that something was asked for or done, and changes nothing by itself.
    fn only_says(&self) -> bool {
        matches!(
            self,
            Self::PlanApplied { .. } | Self::ApprovalAsked { .. } | Self::ApprovalAnswered { .. }
        )
    }

    /// Whether a key that is good for these apps alone may write this.
    pub fn is_within(&self, apps: &BTreeSet<AppId>) -> bool {
        self.only_says() || self.app().is_some_and(|app| apps.contains(&app))
    }

    /// What was made with this, whose id is another one each time that the same is asked for.
    pub fn made(&self) -> Option<Uuid> {
        match self {
            Self::AppAdded { app } => Some(app.id.as_uuid()),
            Self::GroupAdded { group } => Some(group.id.as_uuid()),
            Self::AgentAdded { agent, .. } => Some(agent.id.as_uuid()),
            Self::KeyMade { key, .. } => Some(key.as_uuid()),
            Self::InvitationMade { invitation, .. } => Some(invitation.as_uuid()),
            _ => None,
        }
    }
}

/// What a change did before it was undone, to be shown to whoever is asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Did {
    /// What it wrote in the organization's log.
    pub events: Vec<Event>,
    /// What it did to the people of other organizations, and whether they gain by it.
    pub elsewhere: Vec<(OrganizationId, Event, bool)>,
    /// Who of here cannot open an app any more that they could open before, or lost a role.
    pub lose: BTreeSet<MembershipId>,
    /// From whom else agents took something within a day, without having asked.
    pub lately: usize,
}

impl Did {
    /// Why it is risky. Nothing when it is not.
    pub fn risks(&self) -> BTreeSet<Risk> {
        let mut risks: BTreeSet<_> = self.events.iter().filter_map(Event::risk).collect();
        for (_, _, gain) in &self.elsewhere {
            risks.insert(if *gain {
                Risk::OpensToOthers
            } else {
                Risk::TakesFromOthers
            });
        }
        if !self.lose.is_empty() && self.lose.len() + self.lately > MOST_LOSE_ACCESS {
            risks.insert(Risk::TakesFromMany);
        }
        risks
    }

    /// The least role of whoever may allow it.
    pub fn needs(&self) -> Role {
        let needs = self.events.iter().map(Event::needs).max();
        needs.unwrap_or(Role::Admin)
    }
}

/// What a change would do, as it is kept for whoever is asked to allow it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub risks: BTreeSet<Risk>,
    /// The plan that it applies. What that does is told by the plan.
    pub plan: Option<PlanId>,
    /// What it does, in the words of the audit log. Of a plan, only what is risky.
    pub events: Vec<Event>,
    /// What it does to the people of other organizations.
    pub elsewhere: Vec<Event>,
    /// How many people cannot open an app any more, and the names of the first of them.
    pub lose: usize,
    pub losers: Vec<Named<MembershipId>>,
    /// How many others agents took something from within a day.
    pub lately: usize,
    /// The least role of whoever may allow it.
    pub needs: Role,
    /// The hash of all that it does. When it is another one by the time that someone says yes, they
    /// did not see what would happen.
    pub seen: String,
}

/// What has become of an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalState {
    Waits,
    /// A person said yes, and the change is made.
    Approved,
    Refused,
    /// Nobody said anything in time.
    Expired,
    /// The agent or its key ended, or whoever that goes back to may do nothing here any more.
    AgentGone,
}

impl ApprovalState {
    pub const ALL: [Self; 5] = [
        Self::Waits,
        Self::Approved,
        Self::Refused,
        Self::Expired,
        Self::AgentGone,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waits => "waits",
            Self::Approved => "approved",
            Self::Refused => "refused",
            Self::Expired => "expired",
            Self::AgentGone => "agent_gone",
        }
    }
}

/// A change that an agent asked for and that a person has to allow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub id: ApprovalId,
    pub agent: Named<AgentId>,
    pub key: KeyId,
    /// The person that the key goes back to. None for one that was made at the machine.
    pub on_word_of: Option<Named<MembershipId>>,
    pub asked: Asked,
    pub state: ApprovalState,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
    pub answered_at: Option<OffsetDateTime>,
    pub answered_by: Option<Named<MembershipId>>,
}

/// Which of them to read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApprovalFilter {
    /// Only those that still wait.
    pub waiting: bool,
}

/// A change to keep until a person has answered.
#[derive(Clone, Debug)]
pub struct ToAsk {
    pub id: ApprovalId,
    pub asked: Asked,
    /// The request, sealed for this approval.
    pub request: Vec<u8>,
    /// The same request again finds the one that waits by this.
    pub request_hash: [u8; 32],
}

/// A person's yes to a change that waits. With it the change is made, or nothing is.
#[derive(Clone, Debug)]
pub struct Yes {
    pub approval: ApprovalId,
    pub by: Acting,
    /// [`Asked::seen`] of what they were shown.
    pub seen: String,
}

/// Whose keys end in one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysOf {
    /// All there are, also the one that this is asked with.
    Organization,
    /// Those that a member made, and those made with one of them, and so on: whoever has stolen one can
    /// have made others. It goes by the agent that made a key, so what someone else's key for the
    /// same agent made ends as well.
    Person(MembershipId),
}

/// An agent, with what ends when it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub agent: Named<AgentId>,
    pub role: Role,
    pub ended_at: Option<OffsetDateTime>,
    /// Its own keys that work, and those of other agents that were made with one of its keys, or with
    /// one that was made so, however many lie between.
    pub keys: Vec<Key>,
}

/// What the API needs of the database for it, and for ending an agent.
pub trait Approvals: Management {
    /// Ends every key that works, and says which. No new one slips past: one that is being made is
    /// there before and ends too, or whoever makes it is refused after. Nothing ends when one of them
    /// has a higher role than whoever asks. An owner has the highest.
    fn end_keys(
        &self,
        by: &Acting,
        whose: KeysOf,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<KeyId>, Self::Error>> + Send;

    fn agent(
        &self,
        by: &Acting,
        agent: &Ref<AgentId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Agent, Self::Error>> + Send;

    /// Ends an agent for good, with all that [`Agent::keys`] names. It gives what ended.
    fn end_agent(
        &self,
        by: &Acting,
        agent: &Ref<AgentId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Agent, Self::Error>> + Send;

    /// Keeps a change until a person has answered. The same one that waits already is given back.
    fn ask(
        &self,
        by: &Acting,
        new: &ToAsk,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Approval, Self::Error>> + Send;

    fn approvals(
        &self,
        by: &Acting,
        filter: ApprovalFilter,
        page: Page<ApprovalId>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Listed<Approval>, Self::Error>> + Send;

    fn approval(
        &self,
        by: &Acting,
        id: ApprovalId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Approval, Self::Error>> + Send;

    /// Whether this person could say yes to it as things are, or why not. It is judged again when they
    /// do.
    fn may_allow(
        &self,
        by: &Acting,
        id: ApprovalId,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// The request that waits, sealed as it was given, and the agent that it is made for.
    fn request_that_waits(
        &self,
        by: &Acting,
        id: ApprovalId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(Vec<u8>, Acting), Self::Error>> + Send;

    /// This database for one change that a person allows. It is judged there whether they may, and that
    /// it is what they were shown.
    fn with_yes(&self, yes: Yes) -> Self
    where
        Self: Sized;

    /// What the change would do now is not what was shown. It is shown from here on.
    fn show_anew(
        &self,
        by: &Acting,
        id: ApprovalId,
        asked: &Asked,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// A person says no.
    fn refuse(
        &self,
        by: &Acting,
        id: ApprovalId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Approval, Self::Error>> + Send;
}

/// What an approval is about, in sentences. What others wrote stands in quotes in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// The whole in a few words.
    pub title: String,
    /// What it does that is risky, and to whom.
    pub says: Vec<String>,
    /// All that a plan does, of which most is harmless. Empty for a change alone.
    pub plan: Vec<String>,
    /// What else there is to know.
    pub notes: Vec<String>,
}

/// Why a person's yes came to nothing, for them to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotDone {
    /// None when the change itself could not be made.
    pub why: Option<ApprovalFailure>,
    pub detail: String,
    pub fix: String,
}

/// What a page needs to ask a person. What waits is a request to the API, so the API says what it is and
/// makes the change.
pub trait Approves: Clone + Send + Sync + 'static {
    fn told(
        &self,
        by: &Acting,
        approval: &Approval,
    ) -> impl Future<Output = Result<Told, NotDone>> + Send;

    /// The person allows it, and it is made at once. `seen` is [`Asked::seen`] of what they were shown.
    fn allow(
        &self,
        by: &Acting,
        id: ApprovalId,
        seen: String,
    ) -> impl Future<Output = Result<(), NotDone>> + Send;
}

/// Why something of it was not done. Its words are in `api`'s module of the same name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalFailure {
    /// The change is made when a person allows it. Nothing was done yet.
    Waits(Box<Asked>),
    /// So many wait already.
    TooManyWait,
    /// It was answered, or its time is over.
    NoLongerWaits(ApprovalState),
    /// It would do something else by now than what was shown.
    Changed(Box<Asked>),
    /// The key of the agent goes back to whoever wants to allow it, and someone else could.
    OwnAgent,
    /// The person signed in too long ago for this.
    SignInAgain,
    /// Whether agents need approval, and what is allowed, is for people.
    ForPeople,
    /// The key is good for named apps alone, and this is about something else.
    OtherApps,
}

/// Whether a session has had all that an organization asks for since a few minutes ago at most.
pub fn signed_in_lately(
    session: &SessionRow,
    organization: OrganizationId,
    rules: &Rules,
    now: OffsetDateTime,
) -> bool {
    let counted = session.proofs_for(organization, rules, now);
    counted.is_ok_and(|counted| now - counted.since < SIGNED_IN_LATELY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Change, GroupId, InvitationId, Mention, ProofRow, Proven, SignedInBy};

    fn at<I>(id: I) -> Mention<I> {
        Mention {
            id,
            name: "it".to_owned(),
            title: "It".to_owned(),
        }
    }

    fn who<I>(id: I) -> Named<I> {
        Named {
            id,
            name: "Robin Vega".to_owned(),
        }
    }

    fn key(role: Option<Role>, read_only: bool) -> Event {
        Event::KeyMade {
            agent: who(AgentId::new()),
            key: KeyId::new(),
            expires_at: OffsetDateTime::UNIX_EPOCH,
            role,
            read_only,
            apps: None,
        }
    }

    fn invited(role: Role) -> Event {
        Event::InvitationMade {
            invitation: InvitationId::new(),
            address: "robin@example.com".to_owned(),
            role,
            groups: Vec::new(),
        }
    }

    fn setting(field: &str, from: &str, to: &str) -> Event {
        Event::OrganizationChanged {
            changes: vec![Change {
                field: field.to_owned(),
                from: from.to_owned(),
                to: to.to_owned(),
            }],
        }
    }

    #[test]
    fn what_is_risky_and_whose_word_it_takes() {
        let member = || who(MembershipId::new());
        let other = || at(OrganizationId::new());
        let app = || at(AppId::new());
        let given = |role| Event::RoleGiven { to: member(), role };
        let taken = |role| Event::RoleTaken {
            from: member(),
            role,
        };
        let left = |roles: &[Role]| Event::MembershipEnded {
            member: member(),
            roles: roles.iter().copied().collect(),
        };
        let agent = |role| Event::AgentAdded {
            agent: who(AgentId::new()),
            role,
        };
        let answered = |accepted| Event::AppOfferAnswered {
            app: app(),
            by: other(),
            accepted,
        };
        let offered = Event::AppOffered {
            app: app(),
            to: other(),
        };
        let rules = Event::SignInRulesChanged {
            changes: Vec::new(),
        };
        let mail = Event::MailSettingsChanged {
            changes: Vec::new(),
        };
        let kept = "audit_kept_days";
        let (owner, admin) = (Role::Owner, Role::Admin);
        for (event, risk, needs) in [
            (given(owner), Some(Risk::MakesOwner), owner),
            (given(admin), Some(Risk::MakesAdmin), admin),
            (given(Role::Helper), None, admin),
            (invited(owner), Some(Risk::MakesOwner), owner),
            (invited(admin), Some(Risk::MakesAdmin), admin),
            (invited(Role::Member), None, admin),
            (taken(owner), None, owner),
            (taken(admin), None, admin),
            (left(&[owner]), None, owner),
            (left(&[admin]), None, admin),
            (agent(owner), None, owner),
            (agent(admin), None, admin),
            (key(None, false), Some(Risk::MakesKey), owner),
            (key(Some(owner), false), Some(Risk::MakesKey), owner),
            (key(Some(admin), false), Some(Risk::MakesKey), admin),
            (key(Some(Role::Auditor), false), None, admin),
            (key(Some(admin), true), None, admin),
            (key(Some(Role::Auditor), true), None, admin),
            (rules, Some(Risk::ChangesSignInRules), admin),
            (offered, Some(Risk::OpensToOthers), admin),
            (answered(true), Some(Risk::TakesInApp), admin),
            (answered(false), None, admin),
            (mail, Some(Risk::ChangesMail), admin),
            (Event::MailSettingsRemoved, Some(Risk::ChangesMail), admin),
            (setting(kept, "90", "89"), Some(Risk::ShortensLog), owner),
            (setting(kept, "90", "90"), None, admin),
            (setting(kept, "90", "91"), None, admin),
            // What cannot be read is taken for the worse.
            (setting(kept, "90", "?"), Some(Risk::ShortensLog), owner),
            (setting("title", "9", "8"), None, admin),
            (
                setting(NEED_APPROVAL, "true", "false"),
                Some(Risk::ChangesApproval),
                admin,
            ),
        ] {
            assert_eq!((event.risk(), event.needs()), (risk, needs), "{event:?}");
        }
    }

    #[test]
    fn ten_people_may_lose_something_and_eleven_not() {
        let lose = |now: usize, lately| Did {
            lose: (0..now).map(|_| MembershipId::new()).collect(),
            lately,
            ..Did::default()
        };
        let none = BTreeSet::new();
        let many = BTreeSet::from([Risk::TakesFromMany]);
        for (now, lately, risks) in [
            (0, 0, &none),
            (10, 0, &none),
            (11, 0, &many),
            (1, 9, &none),
            (1, 10, &many),
            // Whoever takes nothing from anyone is not asked for what was taken before.
            (0, 40, &none),
        ] {
            assert_eq!(&lose(now, lately).risks(), risks, "{now} and {lately}");
        }
        let there = |gain| Did {
            elsewhere: vec![(OrganizationId::new(), Event::SessionEnded, gain)],
            ..Did::default()
        };
        assert_eq!(there(true).risks(), BTreeSet::from([Risk::OpensToOthers]));
        assert_eq!(
            there(false).risks(),
            BTreeSet::from([Risk::TakesFromOthers])
        );

        // One line of many decides.
        let mut did = Did {
            events: vec![invited(Role::Member), invited(Role::Owner)],
            ..Did::default()
        };
        did.events.push(invited(Role::Member));
        assert_eq!(did.risks(), BTreeSet::from([Risk::MakesOwner]));
        assert_eq!(did.needs(), Role::Owner);
        assert_eq!(Did::default().needs(), Role::Admin);
    }

    #[test]
    fn a_key_for_named_apps_writes_of_nothing_else() {
        let (mine, other) = (at(AppId::new()), at(AppId::new()));
        let apps = BTreeSet::from([mine.id]);
        let secret = |app: &Mention<AppId>| Event::AppSecretMade { app: app.clone() };
        assert!(secret(&mine).is_within(&apps));
        assert!(!secret(&other).is_within(&apps));
        assert!(!secret(&mine).is_within(&BTreeSet::new()));
        let plan = Event::PlanApplied {
            plan: PlanId::new(),
            file: "main".to_owned(),
        };
        assert!(plan.is_within(&apps));
        // Not even one that it would make itself.
        assert!(!Event::AppAdded { app: mine.clone() }.is_within(&apps));
        let group = at(GroupId::new());
        assert!(!Event::GroupAdded { group }.is_within(&apps));
        assert!(!key(Some(Role::Auditor), true).is_within(&apps));
    }

    #[test]
    fn what_was_made_is_found_by_its_id() {
        let (app, group) = (at(AppId::new()), at(GroupId::new()));
        let (agent, invitation) = (who(AgentId::new()), InvitationId::new());
        let new = key(None, false);
        let Event::KeyMade { key, .. } = &new else {
            panic!("{new:?}")
        };
        let ids = [
            app.id.as_uuid(),
            group.id.as_uuid(),
            agent.id.as_uuid(),
            key.as_uuid(),
            invitation.as_uuid(),
        ];
        let made = [
            Event::AppAdded { app: app.clone() },
            Event::GroupAdded { group },
            Event::AgentAdded {
                agent,
                role: Role::Admin,
            },
            new,
            Event::InvitationMade {
                invitation,
                address: "robin@example.com".to_owned(),
                role: Role::Member,
                groups: Vec::new(),
            },
        ];
        assert_eq!(made.map(|event| event.made()), ids.map(Some));
        assert_eq!(Event::AppRemoved { app }.made(), None);
    }

    #[test]
    fn a_sign_in_is_fresh_for_less_than_fifteen_minutes() {
        let now = OffsetDateTime::UNIX_EPOCH + Duration::days(365);
        let ago = |ago: Duration| {
            let passkey = Proven::SignIn(SignedInBy::Passkey);
            let session = SessionRow {
                person_disabled_at: None,
                revoked_at: None,
                expires_at: now + Duration::HOUR,
                last_seen_at: now,
                idle: Duration::ZERO,
                proofs: vec![ProofRow::new(passkey, now - ago)],
            };
            signed_in_lately(&session, OrganizationId::new(), &Rules::default(), now)
        };
        assert!(ago(Duration::ZERO));
        assert!(ago(Duration::minutes(15) - Duration::SECOND));
        assert!(!ago(Duration::minutes(15)));
        assert!(!ago(Duration::HOUR));
    }
}
