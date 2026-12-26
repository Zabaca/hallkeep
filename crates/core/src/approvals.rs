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
            Self::MailSettingsChanged { .. } => Some(Risk::ChangesMail),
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
            _ => None,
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

/// Since when a session has had all that an organization asks for. None when it has not.
pub fn signed_in_since(
    session: &SessionRow,
    organization: OrganizationId,
    rules: &Rules,
    now: OffsetDateTime,
) -> Option<OffsetDateTime> {
    let counted = session.proofs_for(organization, rules, now);
    counted.ok().map(|counted| counted.since)
}
