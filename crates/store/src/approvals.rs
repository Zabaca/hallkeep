//! What waits for a person's word, and the end of an agent (ticket 17).
//!
//! Every change in an organization is weighed here when all of it is done and nothing is saved yet
//! ([`Tx::weigh`]), by what it wrote in the log and by whom it left without access. So there is no way to
//! ask for a change, and no line in a plan, that comes past this.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::provisioning::AccountShown;
use hallkeep_core::{
    APPROVAL_LASTS, Acting, Actor, Agent, AgentFilter, AgentId, AgentListed, Answered, AppId,
    Approval, ApprovalFailure, ApprovalFilter, ApprovalId, ApprovalState, Approvals, Asked, Before,
    ByName, Came, CanAnswer, Did, EntryActor, Event, Failure, InvitedBy, Key, KeyId, KeysOf, Known,
    KnownKind, LEADS, Listed, MOST_NAMED, MOST_WAIT, MOST_WAIT_OF_AGENT, MayAllow, MembershipId,
    NAMES_TOLD, Named, NotAllowed, OrganizationId, Over, OwnKey, Page, Permission, PersonId,
    PlanId, Reach, Ref, Risk, Role, SaidNo, SessionId, Sorted, Thing, Through, ToAsk, Yes,
    judge_key, origins_in, signed_in_lately, title_shown,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::audit::stored;
use crate::called::{Called, if_name_in, written};
use crate::error::{Error, Result};
use crate::manage::{TakingAway, each, id_and_name, listed, missing, role_in, rows_of};
use crate::plans::WORKS_LONGEST;
use crate::scope::{AsPerson, InOrganization, Tx};
use crate::tokens::{Ended, Gives};

impl From<ApprovalFailure> for Error {
    fn from(failure: ApprovalFailure) -> Self {
        Failure::Approval(failure).into()
    }
}

/// Whom a change is weighed for. Whoever is at the machine itself is asked nothing.
#[derive(Clone, Debug)]
enum Who {
    Person {
        member: MembershipId,
        person: PersonId,
        session: SessionId,
    },
    Agent {
        /// Whether the organization wants to be asked.
        asks: bool,
        /// The only apps that its key is good for.
        apps: Option<BTreeSet<AppId>>,
    },
}

/// What a change did so far.
#[derive(Default)]
pub(crate) struct Watched {
    /// None before anyone was judged, and for whom nobody watches.
    who: Option<Who>,
    did: Did,
    /// An app and a member who had a way into it that is taken with this.
    could: BTreeSet<(Uuid, Uuid)>,
    /// Who had an address that they had said to be theirs until this change gave them another.
    pub(crate) had_said_theirs: BTreeSet<Uuid>,
    allowed: Option<Allowed>,
}

/// What someone does not have any more.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Lost {
    who: MembershipId,
    /// None for a role of the organization, or for all with the membership.
    app: Option<Uuid>,
    role: Option<Role>,
}

/// A person has said yes to this change.
struct Allowed {
    approval: ApprovalId,
    by: Actor,
    through: Through,
    /// The role that they have now.
    role: Role,
    seen: String,
    /// What they said yes to, for the entry that says so. Apart, since every transaction carries this.
    of: Box<Answered>,
}

impl Watched {
    /// Whether a person said yes to this, and is told what became of it.
    pub(crate) fn is_allowed(&self) -> bool {
        self.allowed.is_some()
    }

    /// Who said yes.
    pub(crate) fn allowed_by(&self) -> Option<Actor> {
        self.allowed.as_ref().map(|allowed| allowed.by)
    }

    /// Where they were signed in who said yes.
    pub(crate) fn allowed_through(&self) -> Option<Through> {
        self.allowed.as_ref().map(|allowed| allowed.through)
    }

    pub(crate) fn saw(&mut self, event: &Event) {
        if self.who.is_some() {
            self.did.events.push(event.clone());
        }
    }

    /// The name that somebody is invited with.
    pub(crate) fn saw_named(&mut self, name: &str) {
        if self.who.is_some() {
            self.did.names_given.push(name.to_owned());
        }
    }

    /// The account in an app that a yes is about.
    pub(crate) fn saw_account(&mut self, account: AccountShown) {
        if self.who.is_some() {
            self.did.accounts.push(account);
        }
    }

    /// Whoever says yes to it needs this role, whatever the log says of the change.
    pub(crate) fn saw_that_it_takes(&mut self, role: Role) {
        if self.who.is_some() {
            self.did.takes = self.did.takes.max(Some(role));
        }
    }

    pub(crate) fn saw_elsewhere(&mut self, what: &[(OrganizationId, Event)], gain: bool) {
        if self.who.is_some() {
            let what = what.iter().cloned();
            let what = what.map(|(there, event)| (there, event, gain));
            self.did.elsewhere.extend(what);
        }
    }

    /// What a role comes to when the change is made on the word of whoever allowed it.
    pub(crate) fn within(&self, role: Role) -> Role {
        let allowed = self.allowed.as_ref();
        allowed.map_or(role, |allowed| role.min(allowed.role))
    }
}

/// How many things it is said of what they are, and how many names of each that it had before.
const MOST_KNOWN: usize = 200;
const MOST_NAMES_BEFORE: usize = 3;

/// How many other names of one thing are looked at.
const MOST_RENAMED: usize = 1000;

/// An app with how many have it, whether others do and somebody ever did, and its three addresses.
type ReachRow = (Uuid, i64, bool, bool, String, String, String, String);

type CameRow = (
    Uuid,
    Uuid,
    String,
    bool,
    OffsetDateTime,
    Option<String>,
    Option<Called>,
    Option<bool>,
    Vec<String>,
    Vec<Option<OffsetDateTime>>,
    bool,
    Option<Called>,
);

/// What there is to say of all that a change names.
#[derive(Default)]
struct AllKnown {
    known: Vec<Known>,
    /// What was left out and had no other name lately.
    unchanged: usize,
    /// What was left out and had.
    not_known: usize,
}

/// Somebody with their name and address, and when they left. Of a name that was taken out the address is none.
type PersonRow = (Uuid, Called, Option<String>, Option<OffsetDateTime>);

macro_rules! select_people {
    () => {
        "SELECT id, name::text AS name,
            CASE WHEN ended_at IS NULL OR name_removed_at IS NULL OR name_removed_at < last_ended_at
                THEN address::text END AS address,
            ended_at AS left_at
        FROM memberships WHERE organization_id = $1 AND id = ANY ($2)"
    };
}

type RenamedRow = (
    Uuid,
    bool,
    String,
    Called,
    Called,
    OffsetDateTime,
    String,
    Option<Called>,
);

/// Something got another name or address.
struct Renamed {
    /// A role in the app that it stands with.
    of_role: bool,
    field: String,
    to: String,
    before: Before,
}

/// What gets another name in this very change.
fn with_this_change(did: &Did) -> HashMap<Uuid, Vec<Renamed>> {
    let mut renamed: HashMap<Uuid, Vec<Renamed>> = HashMap::new();
    for event in did.events.iter().rev() {
        let (id, of_role, changes) = match event {
            Event::AppChanged { app, changes } => (app.id.as_uuid(), false, changes),
            Event::AppRoleChanged { app, changes, .. } => (app.id.as_uuid(), true, changes),
            Event::GroupChanged { group, changes } => (group.id.as_uuid(), false, changes),
            Event::MemberChanged { member, changes } => (member.id.as_uuid(), false, changes),
            _ => continue,
        };
        let changes = changes.iter().map(|change| Renamed {
            of_role,
            field: change.field.clone(),
            to: change.to.clone(),
            before: Before {
                was: change.from.clone(),
                until: None,
                by: None,
                by_agent: true,
            },
        });
        renamed.entry(id).or_default().extend(changes);
    }
    renamed
}

/// Where an app sent people before this change: each setting as it is now, or as the change found it.
fn hosts_before(did: &Did, app: AppId, now: [(&'static str, String); 4]) -> BTreeSet<String> {
    let mut before: HashMap<&str, String> = now.into();
    for event in did.events.iter().rev() {
        match event {
            Event::AppChanged { app: of, changes }
            | Event::FrontCheckChanged { app: of, changes }
                if of.id == app =>
            {
                for change in changes {
                    if let Some(value) = before.get_mut(change.field.as_str()) {
                        value.clone_from(&change.from);
                    }
                }
            }
            Event::FrontCheckAdded { app: of, .. } if of.id == app => {
                before.insert("host", String::new());
            }
            _ => {}
        }
    }
    let origins = before.iter().map(|(field, value)| origins_in(field, value));
    origins.flatten().collect()
}

/// The address that somebody had before this change, which is told by itself.
fn address_before(did: &Did, id: Uuid, now: &str) -> String {
    let mut address = now;
    for event in did.events.iter().rev() {
        if let Event::MemberChanged { member, changes } = event
            && member.id.as_uuid() == id
        {
            let changed = changes.iter().find(|one| one.field == "address");
            address = changed.map_or(address, |one| &one.from);
        }
    }
    address.to_owned()
}

/// What something had in this field that has `now`: what it had last, and always what it had at first.
fn before(kind: KnownKind, renamed: &[Renamed], field: &str, now: &str) -> Vec<Before> {
    let is_role = kind == KnownKind::AppRole;
    let mut all: Vec<&Before> = Vec::new();
    let mut had = now;
    for one in renamed {
        // The roles of an app stand together, so each is followed from name to name.
        if one.of_role != is_role || one.field != field || (is_role && one.to != had) {
            continue;
        }
        had = &one.before.was;
        all.push(&one.before);
    }
    let first = all.last().copied();
    let mut some: Vec<Before> = Vec::new();
    let new = |some: &[Before], one: &Before| {
        one.was != now && !one.was.is_empty() && some.iter().all(|had| had.was != one.was)
    };
    for one in all {
        if some.len() + 1 < MOST_NAMES_BEFORE && new(&some, one) {
            some.push(one.clone());
        }
    }
    if let Some(first) = first.filter(|first| new(&some, first)) {
        some.push(first.clone());
    }
    some
}

/// The host in an address, or the whole of one that has none.
fn host_of(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next();
    host.filter(|host| !host.is_empty()).unwrap_or(address)
}

/// How long it is remembered from whom something was taken without anybody being asked.
const REMEMBERED: Duration = Duration::DAY;

impl Tx<InOrganization> {
    /// Judges whoever makes a change, and before them whoever allowed it. From here on it is watched what
    /// the change does.
    pub(crate) async fn may_with(
        &mut self,
        yes: Option<&Yes>,
        by: &Acting,
        permission: Permission,
    ) -> Result<Role> {
        if let Some(yes) = yes {
            self.allow(yes, by).await?;
        }
        let role = self.still_may(by, permission).await?;
        self.watched.who = match (by.actor(), by.through()) {
            (Actor::Person(member), Through::Session { person, session }) => Some(Who::Person {
                member,
                person,
                session,
            }),
            (Actor::Agent(_), Through::Key(key)) => Some(self.agent_with(key).await?),
            _ => None,
        };
        Ok(role)
    }

    /// For what is asked of one app and changes nothing here. Nothing of it is written down, so it is judged at once.
    pub(crate) async fn may_about(
        &mut self,
        by: &Acting,
        permission: Permission,
        app: AppId,
    ) -> Result<()> {
        self.still_may(by, permission).await?;
        self.key_is_for(by, app).await
    }

    /// Refuses a key that is good for other apps alone. It holds nothing, so it does for what only reads too.
    pub(crate) async fn key_is_for(&mut self, by: &Acting, app: AppId) -> Result<()> {
        if let (Actor::Agent(_), Through::Key(key)) = (by.actor(), by.through())
            && let Who::Agent { apps, .. } = self.agent_with(key).await?
            && apps.is_some_and(|apps| !apps.contains(&app))
        {
            return Err(ApprovalFailure::OtherApps.into());
        }
        Ok(())
    }

    /// What is asked of an agent is read before its change, which can take an app away that its key names.
    async fn agent_with(&mut self, key: KeyId) -> Result<Who> {
        let row = sqlx::query(
            "SELECT o.agents_need_approval, k.only_named_apps, ARRAY(
                SELECT app_id FROM key_apps WHERE organization_id = $1 AND key_id = $2) AS apps
            FROM keys k JOIN organizations o ON o.id = k.organization_id
            WHERE k.organization_id = $1 AND k.id = $2",
        )
        .bind(self.organization())
        .bind(key.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let named: bool = row.try_get("only_named_apps")?;
        let apps: Vec<Uuid> = row.try_get("apps")?;
        Ok(Who::Agent {
            asks: row.try_get("agents_need_approval")?,
            apps: named.then(|| apps.into_iter().map(AppId::from_uuid).collect()),
        })
    }

    /// Whether this person may say yes to this change now. It is still to be seen that the change is what
    /// they were shown: see [`Tx::weigh`].
    async fn allow(&mut self, yes: &Yes, by: &Acting) -> Result<()> {
        // It holds the organization, so nobody else answers meanwhile.
        let role = self.still_may(&yes.by, Permission::Read).await?;
        let waits = self.may_answer(&yes.by, role, yes.approval).await?;
        if by.through() != Through::Key(waits.key) {
            return Err(NotAllowed::Permission.into());
        }
        // Whoever cannot be shown what it is can only say no.
        if !waits.asked.is_readable() {
            return Err(ApprovalFailure::Changed(Box::new(waits.asked)).into());
        }
        self.was_allowed();
        self.word.approval = Some(yes.approval);
        self.watched.allowed = Some(Allowed {
            approval: yes.approval,
            by: yes.by.actor(),
            through: yes.by.through(),
            role,
            seen: yes.seen.clone(),
            of: Box::new(Answered {
                asked_by: Some(waits.agent),
                what: Some(kind(&waits.asked).to_owned()),
                about: waits.asked.asked_for(),
                reason: None,
            }),
        });
        Ok(())
    }

    /// The change that waits, when someone with this role is the one to answer it now.
    async fn may_answer(&mut self, by: &Acting, role: Role, id: ApprovalId) -> Result<Approval> {
        let now = OffsetDateTime::now_utc();
        let waits = self.approval_that_waits(id, now).await?;
        self.may_answer_this(by, role, &waits, &mut None, now)
            .await?;
        Ok(waits)
    }

    /// `lately` is whether they signed in within the last minutes, once it was looked up.
    async fn may_answer_this(
        &mut self,
        by: &Acting,
        role: Role,
        waits: &Approval,
        lately: &mut Option<Result<(), ApprovalFailure>>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let (Actor::Person(member), Through::Session { person, session }) =
            (by.actor(), by.through())
        else {
            return Err(ApprovalFailure::ForPeople.into());
        };
        if !role.reaches(waits.asked.needs) {
            return Err(NotAllowed::AboveOwnRole.into());
        }
        self.answered_by_others(waits, by).await?;
        // Nobody else can answer it then, and still nobody says who they are themselves.
        if waits.asked.recovers(member) {
            return Err(NotAllowed::OwnRecovery.into());
        }
        // Also whoever the agent works for: they could make the change themselves, so it is their word all
        // the same, with a sign-in from now, and the log says whose it was.
        if lately.is_none() {
            *lately = Some(self.signed_in_lately(person, session, now).await?);
        }
        Ok(lately.clone().unwrap_or(Ok(()))?)
    }

    /// What whoever reads these can do about each.
    async fn tell_who_can(
        &mut self,
        by: &Acting,
        all: &mut [Approval],
        now: OffsetDateTime,
    ) -> Result<()> {
        let mut lately = None;
        for one in all {
            if one.state != ApprovalState::Waits {
                continue;
            }
            let may = self.may_answer_this(by, by.role(), one, &mut lately, now);
            let may = may.await;
            let is_own = |word: &Named<MembershipId>| by.actor() == Actor::Person(word.id);
            one.can = match may {
                Ok(())
                | Err(Error::Management(Failure::Approval(
                    ApprovalFailure::SignInAgain | ApprovalFailure::SignInByOwnMeans,
                ))) if !one.asked.is_readable() => CanAnswer::Unreadable,
                Ok(()) => CanAnswer::Yes,
                Err(Error::Management(Failure::Approval(why))) => match why {
                    ApprovalFailure::SignInAgain => CanAnswer::SignInAgain,
                    ApprovalFailure::SignInByOwnMeans => CanAnswer::SignInByOwnMeans,
                    ApprovalFailure::AboutThemselves => CanAnswer::IsAboutThem,
                    _ => CanAnswer::Look,
                },
                Err(Error::NotAllowed(NotAllowed::OwnRecovery)) => CanAnswer::OwnRecovery,
                // Who may take it back has to be another one as well.
                Err(Error::NotAllowed(_)) if one.on_word_of.as_ref().is_some_and(is_own) => {
                    match self.answered_by_others(one, by).await {
                        Ok(()) => CanAnswer::OnlyRefuse,
                        Err(Error::Management(Failure::Approval(_))) => CanAnswer::IsAboutThem,
                        Err(error) => return Err(error),
                    }
                }
                Err(Error::NotAllowed(_)) => CanAnswer::Look,
                Err(error) => return Err(error),
            };
        }
        Ok(())
    }

    /// Refuses whoever the change is about, as long as somebody else is there who can answer it. Otherwise
    /// they may as they could by hand, such as the only owner about their own address.
    async fn answered_by_others(&mut self, waits: &Approval, by: &Acting) -> Result<()> {
        let about = waits.asked.about();
        if !matches!(by.actor(), Actor::Person(member) if about.contains(&member)) {
            return Ok(());
        }
        let roles = Role::ALL.into_iter();
        let roles: Vec<_> = roles
            .filter(|role| role.reaches(waits.asked.needs))
            .map(Role::as_str)
            .collect();
        let others: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT m.person_id FROM memberships m
            JOIN membership_roles h ON h.organization_id = m.organization_id AND h.membership_id = m.id
            JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
            WHERE m.organization_id = $1 AND m.ended_at IS NULL AND m.id <> ALL($2) AND r.key = ANY($3)",
        )
        .bind(self.organization())
        .bind(ids(&about))
        .bind(&roles)
        .fetch_all(self.connection())
        .await?;
        let others = others.into_iter().map(PersonId::from_uuid).collect();
        if self.enabled(&others).await?.is_empty() {
            Ok(())
        } else {
            Err(ApprovalFailure::AboutThemselves.into())
        }
    }

    /// Whether they signed in within the last minutes, with all that the organization asks for.
    pub(crate) async fn signed_in_lately(
        &mut self,
        person: PersonId,
        session: SessionId,
        now: OffsetDateTime,
    ) -> Result<Result<(), ApprovalFailure>> {
        let rules = self.rules(None).await?.rules;
        let rules = self.rules_of(&rules, person).await?;
        let found = self.last_session_row(person, session).await?;
        let organization = OrganizationId::from_uuid(self.organization());
        Ok(match found {
            Some(row) => signed_in_lately(&row, organization, &rules, now),
            None => Err(ApprovalFailure::SignInAgain),
        })
    }

    /// Before ways into apps are taken: who has them now.
    pub(crate) async fn watch_ways(&mut self, ways: &[Gives]) -> Result<()> {
        if self.watched.who.is_none() {
            return Ok(());
        }
        let (mut grants, mut groups, mut roles) = (Vec::new(), Vec::new(), Vec::new());
        let (mut of, mut members) = (Vec::new(), Vec::new());
        for way in ways {
            match way {
                Gives::Grant(id) => grants.push(id.as_uuid()),
                Gives::Group(id) => groups.push(id.as_uuid()),
                Gives::Role(id) => roles.push(id.as_uuid()),
                Gives::GroupMember(group, member) => {
                    of.push(group.as_uuid());
                    members.push(member.as_uuid());
                }
            }
        }
        let could: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "WITH ways AS (
                SELECT app_id, membership_id, group_id FROM access
                WHERE organization_id = $1 AND id = ANY($2)
                UNION ALL SELECT app_id, membership_id, group_id FROM access
                WHERE organization_id = $1 AND group_id = ANY($3)
                UNION ALL SELECT app_id, membership_id, group_id FROM access
                WHERE organization_id = $1 AND role_id = ANY($4))
            SELECT app_id, membership_id FROM ways WHERE membership_id IS NOT NULL
            UNION SELECT w.app_id, m.membership_id FROM ways w
                JOIN group_members m ON m.organization_id = $1 AND m.group_id = w.group_id
            UNION SELECT a.app_id, g.member FROM unnest($5::uuid[], $6::uuid[]) AS g (id, member)
                JOIN group_members m ON m.organization_id = $1 AND m.group_id = g.id
                    AND m.membership_id = g.member
                JOIN access a ON a.organization_id = $1 AND a.group_id = g.id",
        )
        .bind(self.organization())
        .bind(grants)
        .bind(groups)
        .bind(roles)
        .bind(of)
        .bind(members)
        .fetch_all(self.connection())
        .await?;
        self.watched.could.extend(could);
        Ok(())
    }

    /// The same before apps are turned off, removed or given up.
    pub(crate) async fn watch_apps(&mut self, apps: &[AppId]) -> Result<()> {
        if self.watched.who.is_none() {
            return Ok(());
        }
        let grants: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM access WHERE organization_id = $1 AND app_id = ANY($2)",
        )
        .bind(self.organization())
        .bind(each(apps, |app| app.as_uuid()))
        .fetch_all(self.connection())
        .await?;
        let grants = each(&grants, |id| {
            Gives::Grant(hallkeep_core::AccessId::from_uuid(*id))
        });
        self.watch_ways(&grants).await
    }

    /// Who has no way left into an app that they had one into, and who lost a role or their membership.
    async fn who_lost(&mut self) -> Result<BTreeSet<Lost>> {
        let mut off = Vec::new();
        let mut lost = BTreeSet::new();
        for event in &self.watched.did.events {
            match event {
                Event::RoleTaken { from, role } => drop(lost.insert(Lost {
                    who: from.id,
                    app: None,
                    role: Some(*role),
                })),
                Event::MembershipEnded { member, .. } => drop(lost.insert(Lost {
                    who: member.id,
                    app: None,
                    role: None,
                })),
                Event::AppChanged { app, .. } if event.takes_away() => off.push(app.id.as_uuid()),
                _ => {}
            }
        }
        let could = std::mem::take(&mut self.watched.could);
        if could.is_empty() {
            return Ok(lost);
        }
        let (apps, members): (Vec<Uuid>, Vec<Uuid>) = could.into_iter().unzip();
        let gone: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT c.app, c.member FROM unnest($2::uuid[], $3::uuid[]) AS c (app, member)
            WHERE c.app = ANY($4) OR NOT EXISTS (
                SELECT FROM access a WHERE a.organization_id = $1 AND a.app_id = c.app
                    AND a.membership_id = c.member)
            AND NOT EXISTS (
                SELECT FROM group_members m
                JOIN access a ON a.organization_id = $1 AND a.app_id = c.app AND a.group_id = m.group_id
                WHERE m.organization_id = $1 AND m.membership_id = c.member)",
        )
        .bind(self.organization())
        .bind(apps)
        .bind(members)
        .bind(off)
        .fetch_all(self.connection())
        .await?;
        lost.extend(gone.into_iter().map(|(app, member)| Lost {
            who: MembershipId::from_uuid(member),
            app: Some(app),
            role: None,
        }));
        Ok(lost)
    }

    /// From how many others something was taken within a day, by agents or by this person, that they do
    /// not have again.
    async fn lost_lately(
        &mut self,
        by: Option<MembershipId>,
        but: &BTreeSet<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<usize> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT l.membership_id) FROM access_lost l
            WHERE l.organization_id = $1 AND l.by_membership IS NOT DISTINCT FROM $2
                AND l.expires_at > $3 AND l.membership_id <> ALL($4)
                AND NOT EXISTS (SELECT FROM access a JOIN apps p ON p.id = a.app_id
                    WHERE a.organization_id = $1 AND a.app_id = l.app_id AND p.disabled_at IS NULL
                        AND (a.membership_id = l.membership_id OR EXISTS (
                            SELECT FROM group_members m WHERE m.organization_id = $1
                                AND m.group_id = a.group_id AND m.membership_id = l.membership_id)))
                AND NOT EXISTS (SELECT FROM membership_roles h
                    JOIN roles r ON r.organization_id = $1 AND r.id = h.role_id
                    WHERE h.organization_id = $1 AND h.membership_id = l.membership_id
                        AND r.app_id IS NULL AND r.key = l.role)",
        )
        .bind(self.organization())
        .bind(by.map(MembershipId::as_uuid))
        .bind(now)
        .bind(ids(but))
        .fetch_one(self.connection())
        .await?;
        Ok(usize::try_from(count).unwrap_or(usize::MAX))
    }

    async fn remember_lost(
        &mut self,
        by: Option<MembershipId>,
        lost: &BTreeSet<Lost>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let lost: Vec<&Lost> = lost.iter().collect();
        sqlx::query(
            "INSERT INTO access_lost (organization_id, membership_id, app_id, role, by_membership,
                expires_at)
            SELECT $1, member, app, role, $3, $4
            FROM unnest($2::uuid[], $5::uuid[], $6::text[]) AS lost (member, app, role)",
        )
        .bind(self.organization())
        .bind(each(&lost, |lost| lost.who.as_uuid()))
        .bind(by.map(MembershipId::as_uuid))
        .bind(now + REMEMBERED)
        .bind(each(&lost, |lost| lost.app))
        .bind(each(&lost, |lost| lost.role.map(Role::as_str)))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whether a change that is done and not saved may be saved. A risky one by an agent waits for a
    /// person, and is undone here. One by a person takes a sign-in from the last minutes. One that a
    /// person allowed has to be what they were shown.
    pub(crate) async fn weigh(&mut self) -> Result<()> {
        // Both on the heap: they are part of every change.
        let let_in = Box::pin(self.strangers_let_in()).await?;
        self.watched.did.strangers.clone_from(&let_in);
        Box::pin(self.weighs()).await?;
        if let_in.is_empty() {
            return Ok(());
        }
        // Somebody here has let them in now.
        let known = "UPDATE memberships SET is_stranger = false
            WHERE organization_id = $1 AND id = ANY($2)";
        let ids: Vec<Uuid> = let_in.iter().map(|one| one.id.as_uuid()).collect();
        let known = sqlx::query(known).bind(self.organization()).bind(ids);
        known.execute(self.connection()).await?;
        Ok(())
    }

    /// Who came by themselves and waits, and can open an app by this change, whichever way: it is given to them,
    /// or to a group that they are in, or they come into a group that has one.
    async fn strangers_let_in(&mut self) -> Result<Vec<Named<MembershipId>>> {
        if !self.watched.did.events.iter().any(Event::lets_people_in) {
            return Ok(Vec::new());
        }
        let rows: Vec<(Uuid, Called)> = sqlx::query_as(
            "SELECT m.id, m.name::text FROM memberships m
            WHERE m.organization_id = $1 AND m.is_stranger AND EXISTS (SELECT FROM access a
                WHERE a.organization_id = $1 AND (a.membership_id = m.id OR a.group_id IN (
                    SELECT i.group_id FROM group_members i
                    WHERE i.organization_id = $1 AND i.membership_id = m.id)))
            ORDER BY m.id",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        let named = rows.into_iter().map(|(id, Called(name))| Named {
            id: MembershipId::from_uuid(id),
            name,
        });
        Ok(named.collect())
    }

    async fn weighs(&mut self) -> Result<()> {
        let Some(who) = self.watched.who.take() else {
            return Ok(());
        };
        let now = OffsetDateTime::now_utc();
        let lost = self.who_lost().await?;
        let by = match &who {
            Who::Person { member, .. } => Some(*member),
            Who::Agent { .. } => None,
        };
        let mut did = std::mem::take(&mut self.watched.did);
        if !lost.is_empty() {
            let who = lost.iter().map(|lost| lost.who).collect();
            did.lately = self.lost_lately(by, &who, now).await?;
        }
        did.lose = lost.iter().map(|lost| lost.who).collect();
        let about = did.events.iter().filter(|event| event.risk().is_some());
        let about = about.filter_map(Event::app).collect();
        did.reach = self.reach(&about, &did).await?;
        let mut risks = did.risks();
        if let Who::Agent { apps, .. } = &who {
            if risks.contains(&Risk::ChangesApproval) {
                return Err(ApprovalFailure::ForPeople.into());
            }
            let within = |apps| did.events.iter().all(|event| event.is_within(apps));
            if !apps.as_ref().is_none_or(within) {
                return Err(ApprovalFailure::OtherApps.into());
            }
        }
        if let Some(allowed) = self.watched.allowed.take() {
            if did.elsewhere.is_empty() && did.events.iter().all(Event::only_says) {
                return Err(ApprovalFailure::DoneAlready.into());
            }
            let asked = self.asked(&did, risks).await?;
            if asked.seen != allowed.seen {
                return Err(ApprovalFailure::Changed(Box::new(asked)).into());
            }
            return self.mark_approved(&allowed, now).await;
        }
        // Whoever lets them in themselves has looked at who it is.
        if matches!(who, Who::Person { .. }) {
            risks.remove(&Risk::LetsInStranger);
        }
        if risks.is_empty() {
            if !did.lose.is_empty() {
                self.remember_lost(by, &lost, now).await?;
            }
            if let (Who::Agent { .. }, Some(plan)) = (&who, self.word.plan) {
                self.drop_older_plans(plan).await?;
            }
            return Ok(());
        }
        match who {
            Who::Agent { asks, apps } => {
                let switch = self.the_apps_switch(&did, apps.as_ref()).await?;
                // Where the switch says nothing, the organization does.
                if switch.unwrap_or(!asks) && !did.events.iter().any(Event::always_waits) {
                    return Ok(());
                }
                let asked = self.asked(&did, risks).await?;
                Err(ApprovalFailure::Waits(Box::new(asked)).into())
            }
            Who::Person {
                member,
                person,
                session,
            } => {
                // Whoever leaves by themselves may have ended the session that they do it with.
                let leaves = |event: &Event| matches!(event, Event::MembershipEnded { member: who, .. } if who.id == member);
                let is_a_date = risks.iter().all(|risk| *risk == Risk::ChangesLeaving)
                    && !did.events.iter().any(Event::is_date_of_an_admin);
                if did.events.iter().any(leaves) || is_a_date {
                    return Ok(());
                }
                Ok(self.signed_in_lately(person, session, now).await??)
            }
        }
    }

    /// What the switch of an app says, where a key that names the app makes a customer of it: go on, or wait,
    /// whatever its organization says of its agents, since such a key stands on a server that strangers reach.
    /// None for everything else, and for every other agent. It does not speak for an id that another customer
    /// had, which always waits.
    async fn the_apps_switch(
        &mut self,
        did: &Did,
        apps: Option<&BTreeSet<AppId>>,
    ) -> Result<Option<bool>> {
        let Some(named) = apps else {
            return Ok(None);
        };
        let made = did.events.iter().find_map(|event| match event {
            Event::OrganizationMade {
                for_app: Some(app), ..
            } if named.contains(&app.id) => Some(app.id),
            _ => None,
        });
        let Some(app) = made else {
            return Ok(None);
        };
        // Held until this is done, so that turning it off waits for it, or it sees that it is off.
        let on: bool = sqlx::query_scalar(
            "SELECT makes_customers FROM apps WHERE organization_id = $1 AND id = $2 FOR SHARE",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let risky = did.events.iter().filter(|event| event.risk().is_some());
        // On, it lets through the making of one organization and nothing else that is risky.
        Ok(if on && risky.count() > 1 {
            None
        } else {
            Some(on)
        })
    }

    /// Whether a person reads all that this does before it is done, or did.
    pub(crate) fn is_shown_first(&self) -> bool {
        self.is_allowed() || matches!(self.watched.who, Some(Who::Agent { asks: true, .. }))
    }

    /// Whether an agent does this, which a person may read before they say yes, or once more when it is another thing
    /// by then.
    pub(crate) fn is_of_an_agent(&self) -> bool {
        matches!(self.watched.who, Some(Who::Agent { .. }))
    }

    /// Whether a person's yes is being carried out, which finds nothing to do when all is so already.
    pub(crate) fn is_allowed(&self) -> bool {
        self.watched.allowed.is_some()
    }

    /// Whether the audit log has all of this since it was asked for, and the last entry of it when one alone did
    /// it. What it has with more, such as another setting that was changed at once, is the same.
    async fn done_in_log(&mut self, waits: &Approval) -> Result<Option<Option<Uuid>>> {
        let wanted = match waits.asked.plan {
            // Only some of what it does is here, and it can be applied by hand as it is.
            Some(plan) => vec![(
                "plan_applied".to_owned(),
                serde_json::json!({ "plan": plan.as_uuid() }),
            )],
            None => {
                let events = waits.asked.events.iter().map(as_wanted);
                events.collect::<Result<Vec<_>>>()?
            }
        };
        if wanted.is_empty() || wanted.len() > MOST_LOOKED_UP {
            return Ok(None);
        }
        let (kinds, details): (Vec<String>, Vec<serde_json::Value>) = wanted.into_iter().unzip();
        let found: Vec<(Option<Uuid>, Option<String>, Option<Uuid>)> = sqlx::query_as(
            "SELECT e.id, e.actor, e.actor_id FROM unnest($2::text[], $3::jsonb[]) AS w (kind, details)
            LEFT JOIN LATERAL (
                SELECT l.id, l.actor, l.actor_id FROM audit_log l
                WHERE l.organization_id = $1 AND l.kind = w.kind AND l.at >= $4 AND l.details @> w.details
                ORDER BY l.at DESC, l.id DESC LIMIT 1) e ON true",
        )
        .bind(self.organization())
        .bind(kinds)
        .bind(details)
        .bind(waits.created_at)
        .fetch_all(self.connection())
        .await?;
        let Some((_, first, id)) = found.first() else {
            return Ok(None);
        };
        if found.iter().any(|(entry, ..)| entry.is_none()) {
            return Ok(None);
        }
        let one_alone = found.iter().all(|(_, by, who)| (by, who) == (first, id));
        let last = found.iter().filter_map(|(entry, ..)| *entry).max();
        Ok(Some(last.filter(|_| one_alone)))
    }

    /// Whether all of this is so now, whatever was done and undone since it was asked for. It is read from the
    /// rows. Only of a setting the last entry about it says what it was set to. A kind that is not here is
    /// never called done. Of a file only some of what it does is here, so it is worked out again instead:
    /// see [`Store::leaves_nothing`].
    async fn is_so(&mut self, waits: &Approval) -> Result<bool> {
        let events = waits.asked.events.iter().map(stored);
        let (kinds, details): (Vec<String>, Vec<serde_json::Value>) =
            events.collect::<Result<Vec<_>>>()?.into_iter().unzip();
        let is_so = sqlx::query_scalar(
            "SELECT coalesce(bool_and(coalesce(CASE
                WHEN e.kind IN ('role_given', 'role_taken') THEN (e.kind = 'role_given') = EXISTS (
                    SELECT FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = $1 AND h.membership_id = e.member AND r.app_id IS NULL
                        AND r.key = e.role)
                WHEN e.kind = 'membership_ended' THEN NOT EXISTS (SELECT FROM memberships m
                    WHERE m.organization_id = $1 AND m.id = e.member AND m.ended_at IS NULL)
                WHEN e.kind IN ('access_given', 'access_taken') THEN (e.kind = 'access_given') = EXISTS (
                    SELECT FROM access a LEFT JOIN roles r ON r.id = a.role_id
                    WHERE a.organization_id = $1 AND a.app_id = e.app
                        AND (a.membership_id = e.person OR a.group_id = e.holder)
                        -- Whoever lost the app by it has it again with any role.
                        AND (r.key IS NOT DISTINCT FROM e.role OR e.kind = 'access_taken' AND $4))
                WHEN e.kind = 'invitation_made' THEN EXISTS (SELECT FROM invitations i
                    JOIN roles r ON r.organization_id = i.organization_id AND r.id = i.role_id
                    WHERE i.organization_id = $1
                        AND i.address_key = lower((e.details->>'address') COLLATE \"C\")
                        AND i.used_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
                        AND r.key = e.role
                        AND ARRAY(SELECT g.group_id FROM invitation_groups g
                                WHERE g.organization_id = $1 AND g.invitation_id = i.id ORDER BY 1)
                            = ARRAY(SELECT (g->>'id')::uuid
                                FROM jsonb_array_elements(e.details->'groups') g ORDER BY 1))
                WHEN e.kind = 'invitation_ended' THEN NOT EXISTS (SELECT FROM invitations i
                    WHERE i.organization_id = $1 AND i.id = (e.details->>'invitation')::uuid
                        AND i.used_at IS NULL AND i.revoked_at IS NULL)
                WHEN e.kind IN ('app_offered', 'app_closed_to') THEN (e.kind = 'app_offered') = (
                    EXISTS (SELECT FROM app_offers o WHERE o.app_id = e.app AND o.served_organization_id = e.other)
                    OR EXISTS (SELECT FROM app_organizations o
                        WHERE o.app_id = e.app AND o.served_organization_id = e.other))
                WHEN e.kind = 'app_offer_answered' THEN (e.details->>'accepted')::boolean = EXISTS (
                    SELECT FROM app_organizations o WHERE o.app_id = e.app AND o.served_organization_id = $1)
                WHEN e.kind = 'front_check_added' THEN EXISTS (SELECT FROM front_checks f
                    WHERE f.organization_id = $1 AND f.app_id = e.app AND f.host = e.details->>'host')
                WHEN e.kind = 'front_check_ended' THEN NOT EXISTS (SELECT FROM front_checks f
                    WHERE f.organization_id = $1 AND f.app_id = e.app)
                WHEN e.kind = 'app_removed' THEN NOT EXISTS (SELECT FROM apps p WHERE p.id = e.app)
                WHEN e.kind = 'app_role_removed' THEN NOT EXISTS (SELECT FROM roles r
                    WHERE r.organization_id = $1 AND r.app_id = e.app AND r.key = e.role)
                WHEN e.kind = 'group_removed' THEN NOT EXISTS (SELECT FROM groups g
                    WHERE g.organization_id = $1 AND g.id = e.in_group)
                WHEN e.kind = 'group_member_removed' THEN NOT EXISTS (SELECT FROM group_members g
                    WHERE g.organization_id = $1 AND g.group_id = e.in_group AND g.membership_id = e.member)
                WHEN e.kind = 'mail_settings_removed' THEN NOT EXISTS (SELECT FROM mail_settings s
                    WHERE s.organization_id = $1)
                WHEN e.kind = 'key_ended' THEN NOT EXISTS (SELECT FROM keys k
                    WHERE k.organization_id = $1 AND k.id = (e.details->>'key')::uuid AND k.ended_at IS NULL)
                WHEN e.kind = 'agent_ended' THEN NOT EXISTS (SELECT FROM agents a
                    WHERE a.organization_id = $1 AND a.id = (e.details->'agent'->>'id')::uuid
                        AND a.ended_at IS NULL)
                WHEN e.details ? 'changes' THEN (e.app IS NULL OR EXISTS (SELECT FROM apps p WHERE p.id = e.app))
                    AND (e.kind <> 'front_check_changed' OR EXISTS (SELECT FROM front_checks f WHERE f.app_id = e.app))
                    AND NOT EXISTS (SELECT FROM jsonb_array_elements(e.details->'changes') c
                        WHERE c->>'to' IS DISTINCT FROM (SELECT x->>'to' FROM audit_log l,
                                jsonb_array_elements(l.details->'changes') x
                            WHERE l.organization_id = $1 AND l.kind = e.kind
                                AND l.details->'app'->'id' IS NOT DISTINCT FROM e.details->'app'->'id'
                                AND l.details->'member'->'id' IS NOT DISTINCT FROM e.details->'member'->'id'
                                AND l.details->'group'->'id' IS NOT DISTINCT FROM e.details->'group'->'id'
                                AND l.details->'role' IS NOT DISTINCT FROM e.details->'role'
                                AND x->'field' = c->'field'
                            ORDER BY l.at DESC, l.id DESC LIMIT 1))
                -- These are done once, and nothing undoes them.
                WHEN e.kind IN ('app_secret_made', 'proxy_key_made') THEN true
            END, false)), false)
            FROM unnest($2::text[], $3::jsonb[]) AS w (kind, details)
            CROSS JOIN LATERAL (SELECT w.kind, w.details, w.details->>'role' AS role,
                (w.details->'app'->>'id')::uuid AS app, (w.details->'group'->>'id')::uuid AS in_group,
                coalesce(w.details->'member'->>'id', w.details->'to'->>'id', w.details->'from'->>'id')::uuid
                    AS member,
                (coalesce(w.details->'to', w.details->'from')->'person'->>'id')::uuid AS person,
                (coalesce(w.details->'to', w.details->'from')->'group'->>'id')::uuid AS holder,
                coalesce(w.details->'organization'->>'id', w.details->'to'->>'id')::uuid AS other) e",
        )
        .bind(self.organization())
        .bind(kinds)
        .bind(details)
        .bind(waits.asked.lose > 0)
        .fetch_one(self.connection())
        .await?;
        Ok(is_so)
    }

    /// What is shown to whoever is asked, with the hash of all of it.
    async fn asked(&mut self, did: &Did, risks: BTreeSet<Risk>) -> Result<Asked> {
        let plan = self.word.plan;
        // Whoever signs up can take a role that nobody waits for a yes to, so whoever is asked for one hears of it.
        let has_roles = did.events.iter().filter_map(|event| match event {
            Event::SignUpTurnedOn { app, .. }
            | Event::SignUpChanged { app, .. }
            | Event::AppRoleAdded { app, .. }
            | Event::AppRoleChanged { app, .. } => Some(app.id),
            _ => None,
        });
        let has_roles: BTreeSet<_> = has_roles.collect();
        let has_roles: Vec<_> = has_roles.into_iter().collect();
        let to_take = self.whoever_signs_up_can_take(&has_roles).await?;
        let shown = did.events.iter();
        // Whoever gets a role by the same file is not only among all that it does.
        let gives_role = |event: &Event| {
            matches!(
                event,
                Event::RoleGiven { .. } | Event::AccessGiven { role: Some(_), .. }
            )
        };
        let role_to_take = |event: &Event| match event {
            Event::AppRoleAdded { app, .. } | Event::AppRoleChanged { app, .. } => {
                to_take.contains_key(&app.id)
            }
            _ => false,
        };
        let is_shown = |event: &&Event| {
            plan.is_none()
                || did.risk_of(event).is_some()
                || gives_role(event)
                || role_to_take(event)
        };
        let shown = shown.filter(is_shown);
        let shown: Vec<&Event> = shown.collect();
        let AllKnown {
            known,
            unchanged,
            not_known,
        } = self.known(&shown, did).await?;
        let alone_at = self.alone_at(&shown, &known).await?;
        // Without the times and how many people there are, which are others from one hour to the next.
        let names = known.iter().map(|one| {
            let was = |all: &[Before]| each(all, |before| before.was.clone());
            (
                one.kind,
                &one.name,
                was(&one.before),
                &one.at,
                was(&one.was_at),
            )
        });
        let names = serde_json::to_string(&(names.collect::<Vec<_>>(), not_known));
        // Whoever leaves in between was read as somebody who belongs here.
        let left = known.iter().filter(|one| one.left_at.is_some());
        let left: String = left.map(|one| format!("left {}", one.id)).collect();
        let all_to_take = self.names_of_roles(to_take.keys().copied()).await?;
        let text = as_text(did, &all_to_take)? + &names.map_err(|_| encoding())? + &left;
        let first = i64::try_from(MOST_NAMED).unwrap_or(i64::MAX);
        let row = sqlx::query(
            "SELECT encode(sha256(convert_to($2, 'UTF8')), 'hex') AS seen, ARRAY(
                SELECT jsonb_build_object('id', id, 'name', name) FROM memberships
                WHERE organization_id = $1 AND id = ANY($3) ORDER BY name, id LIMIT $4) AS losers",
        )
        .bind(self.organization())
        .bind(text)
        .bind(ids(&did.lose))
        .bind(first)
        .fetch_one(self.connection())
        .await?;
        let losers: Vec<Json<Named<MembershipId>>> = row.try_get("losers")?;
        let losers = losers.into_iter().map(|Json(loser)| Named {
            name: title_shown(&loser.name),
            ..loser
        });
        // Nobody but an owner changes an owner, whatever it is, and the change does not say who is one.
        let changed: Vec<_> = did.events.iter().flat_map(Event::changes_people).collect();
        let is_owners = !changed.is_empty() && self.highest_of(&changed).await? == Role::Owner;
        let needs = if is_owners { Role::Owner } else { did.needs() };
        let file = did.events.iter().find_map(|event| match event {
            Event::PlanApplied { file, .. } if !file.is_empty() => Some(file.clone()),
            _ => None,
        });
        let mut elsewhere: Vec<Event> = Vec::new();
        for (_, event, _) in &did.elsewhere {
            if elsewhere.last() != Some(event) {
                elsewhere.push(event.clone());
            }
        }
        Ok(Asked {
            risks,
            plan,
            all: did.events.len() - usize::from(plan.is_some()),
            file,
            events: shown.into_iter().cloned().collect(),
            elsewhere,
            lose: did.lose.len(),
            losers: losers.collect(),
            lately: did.lately,
            needs,
            known,
            unchanged,
            not_known,
            alone_at,
            about: hallkeep_core::about(&did.events),
            names_given: did.names_given.clone(),
            accounts: did.accounts.clone(),
            to_take,
            seen: row.try_get("seen")?,
        })
    }

    /// Who has each of these apps, and where they sent people before this change.
    async fn reach(&mut self, apps: &BTreeSet<AppId>, did: &Did) -> Result<BTreeMap<AppId, Reach>> {
        if apps.is_empty() {
            return Ok(BTreeMap::new());
        }
        let apps: Vec<Uuid> = apps.iter().map(|app| app.as_uuid()).collect();
        let rows: Vec<ReachRow> = sqlx::query_as(
            "SELECT one.app,
                (SELECT count(*) FROM (
                    SELECT a.membership_id FROM access a
                    WHERE a.organization_id = $1 AND a.app_id = one.app AND a.membership_id IS NOT NULL
                    UNION SELECT m.membership_id FROM access a
                    JOIN group_members m ON m.organization_id = $1 AND m.group_id = a.group_id
                    WHERE a.organization_id = $1 AND a.app_id = one.app) AS who),
                EXISTS (SELECT FROM app_organizations o
                    WHERE o.app_id = one.app AND o.served_organization_id <> $1),
                p.given_at IS NOT NULL, coalesce(array_to_string(c.redirect_addresses, ' '), ''),
                coalesce((SELECT string_agg(s.address, ' ') FROM saml_addresses s
                    WHERE s.organization_id = $1 AND s.app_id = one.app), ''),
                coalesce(p.launch_address, ''), coalesce(f.host, '')
            FROM unnest($2::uuid[]) AS one (app)
            JOIN apps p ON p.organization_id = $1 AND p.id = one.app
            LEFT JOIN oidc_connections c ON c.organization_id = $1 AND c.app_id = one.app
            LEFT JOIN front_checks f ON f.organization_id = $1 AND f.app_id = one.app",
        )
        .bind(self.organization())
        .bind(apps)
        .fetch_all(self.connection())
        .await?;
        let reach = rows.into_iter().map(
            |(app, people, others, was_given, redirects, answers, launch, host)| {
                let app = AppId::from_uuid(app);
                let [a, b, c, d] = LEADS;
                let now = [(a, redirects), (b, answers), (c, launch), (d, host)];
                let reach = Reach {
                    people: usize::try_from(people).unwrap_or(usize::MAX),
                    others,
                    was_given,
                    hosts: hosts_before(did, app, now),
                };
                (app, reach)
            },
        );
        Ok(reach.collect())
    }

    /// What stands behind the names in what a change does.
    async fn known(&mut self, shown: &[&Event], did: &Did) -> Result<AllKnown> {
        let made: BTreeSet<Uuid> = did.events.iter().filter_map(Event::made).collect();
        let mut names: Vec<_> = shown.iter().flat_map(|event| event.names()).collect();
        // A group does not say who is in it.
        let strangers = did.strangers.iter();
        names.extend(strangers.map(|one| (KnownKind::Person, one.id.as_uuid(), one.name.as_str())));
        names.retain(|(_, id, _)| !made.contains(id));
        names.sort_unstable();
        names.dedup_by(|(kind, id, called), (other, of, before)| {
            *kind == *other && *id == *of && (*kind != KnownKind::AppRole || called == before)
        });
        if names.is_empty() {
            return Ok(AllKnown::default());
        }
        let ids: BTreeSet<Uuid> = names.iter().map(|(_, id, _)| *id).collect();
        let ids: Vec<Uuid> = ids.into_iter().collect();
        let mut renamed = with_this_change(did);
        let mut all = AllKnown::default();
        for (id, more) in self.renamed_lately(&ids).await? {
            // Nobody gives so many names but to hide one.
            all.not_known += usize::from(more.len() >= MOST_RENAMED);
            renamed.entry(id).or_default().extend(more);
        }
        let rows: Vec<PersonRow> = sqlx::query_as(concat!(
            select_people!(),
            " UNION ALL SELECT id, title::text, NULL, NULL FROM apps
            WHERE organization_id = $1 AND id = ANY($2)
            UNION ALL SELECT id, title::text, NULL, NULL FROM groups
            WHERE organization_id = $1 AND id = ANY($2)",
        ))
        .bind(self.organization())
        .bind(&ids)
        .fetch_all(self.connection())
        .await?;
        let rows = rows
            .into_iter()
            .map(|(id, Called(name), at, left_at)| (id, (name, at, left_at)));
        let now: HashMap<Uuid, (String, Option<String>, Option<OffsetDateTime>)> = rows.collect();
        // Whoever ends by this very change is still here for whoever reads of it.
        let end_now = did.events.iter().filter_map(|event| match event {
            Event::MembershipEnded { member, .. } => Some(member.id.as_uuid()),
            _ => None,
        });
        let end_now: BTreeSet<Uuid> = end_now.collect();
        let known = names.into_iter().map(|(kind, id, called)| {
            // What this very change removes is not there, and neither is what belongs to another
            // organization. A role goes by the name that it has in the change.
            let there = now.get(&id).filter(|_| kind != KnownKind::AppRole);
            let name = there.map_or(called, |(name, ..)| name).to_owned();
            let left_at = there.and_then(|(.., left_at)| *left_at);
            let left_at = left_at.filter(|_| !end_now.contains(&id));
            let renamed = renamed.get(&id).map(Vec::as_slice).unwrap_or_default();
            let field = match kind {
                KnownKind::App | KnownKind::Group => "title",
                KnownKind::AppRole | KnownKind::Person => "name",
            };
            let address = there.and_then(|(_, address, _)| address.as_deref());
            let address = address.map(|now| address_before(did, id, now));
            Known {
                id,
                kind,
                before: before(kind, renamed, field, &name),
                was_at: address.as_ref().map_or_else(Vec::new, |address| {
                    before(kind, renamed, "address", address)
                }),
                name,
                at: address.into_iter().collect(),
                people: None,
                came: None,
                left_at,
            }
        });
        all.known = known.collect();
        // Whatever had another name comes first, and is the last to be left out.
        all.known
            .sort_by_key(|one| (one.kind != KnownKind::Person, !one.is_told()));
        // Nobody is left out who gets something by this: each person has a line for that as well.
        let people = all.known.iter().filter(|one| one.kind == KnownKind::Person);
        let most = MOST_KNOWN.max(people.count());
        for one in all.known.split_off(all.known.len().min(most)) {
            if one.is_told() {
                all.not_known += 1;
            } else {
                all.unchanged += 1;
            }
        }
        let apps = all.known.iter().filter(|one| one.kind == KnownKind::App);
        let apps = apps.map(|one| AppId::from_uuid(one.id)).collect();
        let reach = self.reach(&apps, did).await?;
        for one in all
            .known
            .iter_mut()
            .filter(|one| one.kind == KnownKind::App)
        {
            if let Some(reach) = reach.get(&AppId::from_uuid(one.id)) {
                one.people = Some(reach.people);
                let hosts: BTreeSet<_> = reach.hosts.iter().map(|at| host_of(at)).collect();
                one.at = hosts.into_iter().map(str::to_owned).collect();
            }
        }
        self.how_they_came(&mut all.known).await?;
        Ok(all)
    }

    /// The ends of the addresses of whoever gets a role or is invited that nobody else here has. One that
    /// looks like the organization's own is found out by that.
    async fn alone_at(&mut self, shown: &[&Event], known: &[Known]) -> Result<Vec<String>> {
        let (mut people, mut addresses) = (Vec::new(), Vec::new());
        for event in shown {
            match event {
                Event::RoleGiven { to, .. } => people.push(to.id.as_uuid()),
                Event::InvitationMade { address, .. } => addresses.push(address.clone()),
                _ => {}
            }
        }
        let theirs = known.iter().filter(|one| people.contains(&one.id));
        addresses.extend(theirs.flat_map(|one| one.at.iter().cloned()));
        if addresses.is_empty() {
            return Ok(Vec::new());
        }
        let found = sqlx::query_scalar(
            "WITH here AS (SELECT DISTINCT lower(split_part(address, '@', 2)) AS at FROM memberships
                WHERE organization_id = $1 AND ended_at IS NULL AND id <> ALL($2))
            SELECT DISTINCT lower(split_part(address, '@', 2)) AS at FROM unnest($3::text[]) AS a (address)
            WHERE lower(split_part(address, '@', 2)) NOT IN (SELECT at FROM here WHERE at IS NOT NULL)
            ORDER BY at",
        )
        .bind(self.organization())
        .bind(&people)
        .bind(&addresses)
        .fetch_all(self.connection())
        .await?;
        Ok(found)
    }

    /// Whether Postgres may join by going through one side again for each row of the other.
    async fn loops(&mut self, may: bool) -> Result<()> {
        sqlx::query("SELECT set_config('enable_nestloop', $1, true)")
            .bind(if may { "on" } else { "off" })
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Fills in for each person how they came to be here.
    async fn how_they_came(&mut self, known: &mut [Known]) -> Result<()> {
        let here = |one: &&Known| one.kind == KnownKind::Person && one.left_at.is_none();
        let people: Vec<Uuid> = known.iter().filter(here).map(|one| one.id).collect();
        if people.is_empty() {
            return Ok(());
        }
        // By an old count it would go through all that it found for each of them.
        self.loops(false).await?;
        let rows: Vec<CameRow> = sqlx::query_as(
            "WITH joined AS (
                SELECT DISTINCT ON (l.details #>> '{member,id}') l.details #>> '{member,id}' AS member,
                    l.details ->> 'invitation' AS invitation
                FROM audit_log l
                WHERE l.organization_id = $1 AND l.kind = 'invitation_accepted'
                    AND l.details #>> '{member,id}' = ANY($2::uuid[]::text[])
                ORDER BY l.details #>> '{member,id}', l.at DESC),
            invited AS (
                SELECT l.details ->> 'invitation' AS invitation, l.actor, l.actor_name,
                    coalesce((l.details ->> 'handed')::boolean, false) AS handed
                FROM audit_log l
                WHERE l.organization_id = $1 AND l.kind = 'invitation_made'
                    AND l.details ->> 'invitation' IN (SELECT invitation FROM joined)),
            by_login AS (
                SELECT DISTINCT ON (l.details #>> '{member,id}') l.details #>> '{member,id}' AS member,
                    l.details #>> '{login,name}' AS title
                FROM audit_log l
                WHERE l.organization_id = $1 AND l.kind = 'joined_by_outside_login'
                    AND l.details #>> '{member,id}' = ANY($2::uuid[]::text[])
                ORDER BY l.details #>> '{member,id}', l.at DESC),
            them AS (
                SELECT id, name_here, address_key
                FROM memberships WHERE organization_id = $1 AND id = ANY($2)),
            others AS (
                SELECT id, name, name_here, address_key, ended_at
                FROM memberships WHERE organization_id = $1
                    AND (ended_at IS NULL OR ended_at > now() - make_interval(secs => $3))),
            alike AS (
                SELECT t.id AS member, o.id, o.name, o.ended_at FROM them t
                    JOIN others o ON o.name_here = t.name_here AND o.id <> t.id
                UNION SELECT t.id, o.id, o.name, o.ended_at FROM them t
                    JOIN others o ON o.address_key = t.address_key AND o.id <> t.id),
            first_alike AS (
                SELECT *, row_number() OVER (PARTITION BY member ORDER BY ended_at DESC, id) AS place
                FROM alike)
            SELECT m.id, m.person_id, m.address::text, m.address_said,
                -- Not by when they left last: that is now, where this very change ends it.
                greatest(m.created_at, m.came_back_at),
                i.actor, i.actor_name, i.handed,
                (SELECT coalesce(array_agg(o.name::text ORDER BY o.place), '{}')
                    FROM first_alike o WHERE o.member = m.id AND o.place <= $4),
                (SELECT coalesce(array_agg(o.ended_at ORDER BY o.place), '{}')
                    FROM first_alike o WHERE o.member = m.id AND o.place <= $4),
                m.is_stranger, b.title
            FROM memberships m
            LEFT JOIN by_login b ON b.member = m.id::text
            LEFT JOIN joined j ON j.member = m.id::text
            LEFT JOIN invited i ON i.invitation = j.invitation
            WHERE m.organization_id = $1 AND m.id = ANY($2)",
        )
        .bind(self.organization())
        .bind(&people)
        .bind(NAMES_TOLD.as_seconds_f64())
        .bind(i64::try_from(MOST_NAMES_BEFORE).unwrap_or(i64::MAX))
        .fetch_all(self.connection())
        .await?;
        self.loops(true).await?;
        let people = rows.iter().map(|row| PersonId::from_uuid(row.1)).collect();
        let shown = self.shown_addresses(&people).await?;
        for (
            id,
            person,
            address,
            is_said,
            since,
            actor,
            by,
            handed,
            names,
            ended,
            is_stranger,
            by_login,
        ) in rows
        {
            let theirs = shown.get(&PersonId::from_uuid(person));
            // The address from before this change, as it stands beside the name. Of one that they have not said
            // here to be theirs it is not told: see `Asker::address_is_verified`.
            let of_them = known.iter().find(|one| one.id == id);
            let address = of_them.and_then(|one| one.at.first()).unwrap_or(&address);
            let is_said = is_said || self.watched.had_said_theirs.contains(&id);
            let shown = is_said
                && theirs
                    .is_some_and(|all| all.iter().any(|one| one.eq_ignore_ascii_case(address)));
            let left = names.into_iter().zip(ended);
            let came = Came {
                since,
                invited: actor.map(|actor| InvitedBy {
                    by: by.map(|Called(by)| by),
                    by_agent: actor == "agent",
                    handed: handed == Some(true),
                }),
                shown,
                is_stranger,
                by_login: by_login.map(|Called(title)| title),
                like_them: left
                    .map(|(was, until)| Before {
                        was: title_shown(&was),
                        until,
                        by: None,
                        by_agent: false,
                    })
                    .collect(),
            };
            for one in known.iter_mut().filter(|one| one.id == id) {
                one.came = Some(came.clone());
            }
        }
        Ok(())
    }

    /// These people as they are called now, with their address, and what both were lately.
    pub(crate) async fn people_known(&mut self, ids: &[Uuid]) -> Result<Vec<Known>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut renamed = self.renamed_lately(ids).await?;
        let rows: Vec<PersonRow> = sqlx::query_as(concat!(select_people!(), " ORDER BY name, id"))
            .bind(self.organization())
            .bind(ids)
            .fetch_all(self.connection())
            .await?;
        let kind = KnownKind::Person;
        let known = rows
            .into_iter()
            .map(|(id, Called(name), address, left_at)| {
                let renamed = renamed.remove(&id).unwrap_or_default();
                Known {
                    id,
                    kind,
                    before: before(kind, &renamed, "name", &name),
                    was_at: address.as_ref().map_or_else(Vec::new, |address| {
                        before(kind, &renamed, "address", address)
                    }),
                    name,
                    at: address.into_iter().collect(),
                    people: None,
                    came: None,
                    left_at,
                }
            });
        Ok(known.collect())
    }

    /// The names and addresses that each of these had, the last first. Those of the roles in an app are
    /// with the app.
    async fn renamed_lately(&mut self, ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<Renamed>>> {
        // By their kinds, of which there are few in a log of what people opened.
        let rows: Vec<RenamedRow> = sqlx::query_as(
            "SELECT about::uuid, of_role, field, was, becomes, at, actor, actor_name FROM (
                SELECT about, l.at, l.actor, l.actor_name, l.kind = 'app_role_changed' AS of_role, c ->> 'field' AS field,
                    c ->> 'from' AS was, c ->> 'to' AS becomes,
                    row_number() OVER (PARTITION BY about ORDER BY l.at DESC, l.id DESC) AS place
                FROM audit_log l
                CROSS JOIN LATERAL (SELECT l.details #>> CASE l.kind WHEN 'group_changed' THEN '{group,id}'
                    WHEN 'member_changed' THEN '{member,id}' ELSE '{app,id}' END::text[] AS about) AS a
                CROSS JOIN LATERAL jsonb_array_elements(l.details -> 'changes') AS c
                WHERE l.organization_id = $1 AND l.at > now() - make_interval(secs => $3)
                    AND l.kind IN ('app_changed', 'app_role_changed', 'group_changed', 'member_changed')
                    AND about = ANY($2::uuid[]::text[])
                    AND c ->> 'field' = ANY(CASE l.kind WHEN 'app_role_changed' THEN '{name}'
                        WHEN 'member_changed' THEN '{name,address}' ELSE '{title}' END::text[])) AS n
            WHERE place <= $4 ORDER BY place",
        )
        .bind(self.organization())
        .bind(ids)
        .bind(NAMES_TOLD.as_seconds_f64())
        .bind(i64::try_from(MOST_RENAMED).unwrap_or(i64::MAX))
        .fetch_all(self.connection())
        .await?;
        let mut renamed: HashMap<Uuid, Vec<Renamed>> = HashMap::new();
        for (id, of_role, field, Called(from), Called(to), at, actor, by) in rows {
            renamed.entry(id).or_default().push(Renamed {
                of_role,
                field,
                to,
                before: Before {
                    was: from,
                    until: Some(at),
                    by: by.map(|Called(by)| by),
                    by_agent: actor == "agent",
                },
            });
        }
        Ok(renamed)
    }

    async fn mark_approved(&mut self, allowed: &Allowed, now: OffsetDateTime) -> Result<()> {
        self.mark_answered(allowed.approval, allowed.by, true, None, now)
            .await?;
        let event = Event::ApprovalAnswered {
            approval: allowed.approval,
            approved: true,
            of: allowed.of.clone(),
        };
        self.record_answer(allowed.by, allowed.approval, &event)
            .await
    }

    async fn mark_answered(
        &mut self,
        id: ApprovalId,
        by: Actor,
        approved: bool,
        no_reason: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let Actor::Person(by) = by else {
            return Err(ApprovalFailure::ForPeople.into());
        };
        let marked: Option<Option<Uuid>> = sqlx::query_scalar(
            "UPDATE approvals SET answered_at = $3, answered_by = $4, approved = $5, request = NULL,
                done_at = CASE WHEN $5 THEN $3 END, no_reason = $6
            WHERE organization_id = $1 AND id = $2 AND answered_at IS NULL AND expires_at > $3
            RETURNING (change ->> 'plan')::uuid",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .bind(by.as_uuid())
        .bind(approved)
        .bind(no_reason)
        .fetch_optional(self.connection())
        .await?;
        match marked {
            None => Err(ApprovalFailure::NoLongerWaits(ApprovalState::Expired).into()),
            Some(None) => Ok(()),
            Some(Some(plan)) => self.forget_applied(PlanId::from_uuid(plan)).await,
        }
    }
}

fn encoding() -> Error {
    Error::Refused {
        state: "encode".to_owned(),
    }
}

/// Of so many changes at once it is looked up in the audit log whether they were made already.
const MOST_LOOKED_UP: usize = 20;

/// What an entry holds that says the same: to whom or what it is done and what is so afterwards, without
/// what was before and what somebody was called.
fn as_wanted(event: &Event) -> Result<(String, serde_json::Value)> {
    fn without_names(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                for name in ["name", "title"] {
                    fields.remove(name);
                }
                fields.values_mut().for_each(without_names);
            }
            serde_json::Value::Array(all) => all.iter_mut().for_each(without_names),
            _ => {}
        }
    }
    let (kind, mut details) = stored(&event.as_logged())?;
    without_names(&mut details);
    if let Some(fields) = details.as_object_mut() {
        // What is made has an id of its own each time, and how its link was given is not what it is. Of an app that
        // is gone, more or less went with it than when it was asked for.
        for other in ["roles", "invitation", "handed", "by_hand", "for_good"] {
            fields.remove(other);
        }
        let changes = fields.get_mut("changes").and_then(|all| all.as_array_mut());
        for change in changes.into_iter().flatten() {
            if let Some(change) = change.as_object_mut() {
                change.remove("from");
            }
        }
    }
    Ok((kind, details))
}

/// Of so many refused ones at most, the newest, it is looked whether they asked for the same.
const MOST_REFUSED_READ: i64 = 200;

/// What a change asks for, as it reads when the same is asked for again: the act, what it is done to and the
/// values. Without what was there before, what things that are there are called by now, and the ids of what
/// would be made, which are others each time. None for one that cannot be read, which is the same as nothing.
///
/// Of a plan only the risky parts are kept in words, and a corrected one can have the same. So a plan is the same
/// only when all that it does is, by the hash that a yes is for.
fn asks_for(approval: &Approval) -> Result<Option<serde_json::Value>> {
    fn as_asked(value: &mut serde_json::Value, made: &HashMap<String, usize>) {
        match value {
            serde_json::Value::Object(fields) => {
                // What is there is known by its id. What would be made is known by what it is to be called.
                let id = fields.get("id").and_then(serde_json::Value::as_str);
                if id.is_some_and(|id| !made.contains_key(id)) {
                    fields.remove("name");
                    fields.remove("title");
                }
                // What was there before is not asked for, nor what would go with an app by now. Who gets a link, and
                // how, is.
                for other in ["roles", "was", "others", "for_good"] {
                    fields.remove(other);
                }
                let changes = fields.get_mut("changes").and_then(|all| all.as_array_mut());
                for change in changes.into_iter().flatten() {
                    if let Some(change) = change.as_object_mut() {
                        change.remove("from");
                    }
                }
                fields.values_mut().for_each(|one| as_asked(one, made));
            }
            serde_json::Value::Array(all) => all.iter_mut().for_each(|one| as_asked(one, made)),
            serde_json::Value::String(text) => {
                if let Some(number) = made.get(text) {
                    *text = format!("new {number}");
                }
            }
            _ => {}
        }
    }
    let asked = &approval.asked;
    // Also one that waits only because many lose something by it, of which there is nothing else to compare.
    if asked.plan.is_some() {
        return Ok(Some(serde_json::json!(["plan", asked.seen])));
    }
    if asked.events.is_empty() {
        return Ok(None);
    }
    let events = || asked.events.iter().chain(&asked.elsewhere);
    let mut made = HashMap::new();
    for id in events().filter_map(Event::made) {
        let next = made.len();
        made.entry(id.to_string()).or_insert(next);
    }
    let mut all = Vec::new();
    for event in events() {
        let (kind, mut details) = stored(event)?;
        // How long a key works is asked for, and the day on which that ends follows from when.
        if let Event::KeyMade { expires_at, .. } = event {
            let lasts: Duration = *expires_at - approval.created_at + Duration::HOUR * 12;
            if let Some(details) = details.as_object_mut() {
                details.insert("expires_at".to_owned(), lasts.whole_days().into());
            }
        }
        // The short name of a customer is made of its id.
        let named = match event {
            Event::OrganizationMade { .. } => "organization",
            Event::SignUpTurnedOn { .. } => "into",
            _ => "",
        };
        if let Some(organization) = details.get_mut(named)
            && let Some(organization) = organization.as_object_mut()
        {
            organization.remove("name");
        }
        as_asked(&mut details, &made);
        all.push(serde_json::json!([kind, details]));
    }
    // One about another account of the same person is another request.
    if !asked.accounts.is_empty() {
        all.push(serde_json::json!(asked.accounts));
    }
    Ok(Some(serde_json::json!(["change", all, asked.names_given])))
}

/// All that a change does as text, which is the same when the same is done again. What it makes gets
/// another id each time, so here those are counted.
fn as_text(did: &Did, to_take: &[(Uuid, String, String)]) -> Result<String> {
    const LONG: usize = 36;
    let events: Vec<_> = did.events.iter().map(Event::without_counts).collect();
    let text = serde_json::to_string(&(&events, &did.elsewhere, &did.lose));
    let mut text = text.map_err(|_| encoding())?;
    // Apart, so that what waits already has the hash that it had.
    if !did.accounts.is_empty() {
        text.push_str(&serde_json::to_string(&did.accounts).map_err(|_| encoding())?);
    }
    // The same. The log does not have it, and whoever says yes reads it.
    if !did.names_given.is_empty() {
        text.push_str(&serde_json::to_string(&did.names_given).map_err(|_| encoding())?);
    }
    // The same. No event has the id of a role that is new, so it would be another one each time.
    if !to_take.is_empty() {
        text.push_str(&serde_json::to_string(to_take).map_err(|_| encoding())?);
    }
    let elsewhere = did.elsewhere.iter().map(|(_, event, _)| event);
    let made = did.events.iter().chain(elsewhere).filter_map(Event::made);
    let made: HashMap<Uuid, usize> = made.zip(0..).collect();
    if made.is_empty() {
        return Ok(text);
    }
    let mut counted = String::with_capacity(text.len());
    let mut rest = text.as_str();
    // An id stands in quotes, and a quote in what people wrote has a stroke before it.
    while let Some((before, after)) = rest.split_once('"') {
        counted.push_str(before);
        counted.push('"');
        rest = after;
        let id = after.get(..LONG).and_then(|id| Uuid::try_parse(id).ok());
        if let (Some(number), Some(after)) = (id.and_then(|id| made.get(&id)), after.get(LONG..)) {
            counted.push_str(&format!("new {number}"));
            rest = after;
        }
    }
    counted.push_str(rest);
    // The short name of a customer is made of its id.
    for event in &did.events {
        if let Event::OrganizationMade { organization, .. } = event {
            counted = counted.replace(&format!("\"{}\"", organization.name), "\"new name\"");
        }
    }
    Ok(counted)
}

fn ids(members: &BTreeSet<MembershipId>) -> Vec<Uuid> {
    members.iter().map(|member| member.as_uuid()).collect()
}

/// $1 is the organization, and $2 is now.
macro_rules! select_approvals {
    ($rest:literal) => {
        concat!(
            "SELECT p.id, p.agent_id, a.name::text AS agent_name, p.key_id, p.change, p.created_at,
                p.expires_at, p.answered_at, p.approved, p.no_reason, w.id AS answered_by,
                w.name::text AS answered_name, m.id AS word_of, m.name::text AS word_name,
                ARRAY(SELECT r.key::text FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = p.organization_id AND h.membership_id = m.id) AS word_roles,
                m.person_id AS word_person,
                p.expires_at <= $2 AS expired, p.outdated_at IS NOT NULL AS outdated,
                p.done_already, d.actor AS done_kind, d.actor_id AS done_id, d.actor_name AS done_name,
                k.ended_at IS NOT NULL OR a.ended_at IS NOT NULL OR k.expires_at <= $2
                    OR m.ended_at IS NOT NULL OR k.created_at <= m.last_ended_at AS gone,
                e.id AS stopped_by, e.name AS stopped_name
            FROM approvals p
            JOIN agents a ON a.organization_id = p.organization_id AND a.id = p.agent_id
            JOIN keys k ON k.organization_id = p.organization_id AND k.id = p.key_id
            CROSS JOIN LATERAL (SELECT coalesce(k.made_by_membership, k.goes_back_to) AS id OFFSET 0) word
            LEFT JOIN LATERAL (SELECT * FROM memberships WHERE id = word.id OFFSET 0) m
                ON m.organization_id = p.organization_id
            LEFT JOIN LATERAL (SELECT * FROM memberships WHERE id = p.answered_by OFFSET 0) w
                ON w.organization_id = p.organization_id
            LEFT JOIN audit_log d ON d.organization_id = p.organization_id AND d.id = p.done_by_entry
            LEFT JOIN LATERAL (
                -- Who ended the agent, its key or whoever it works for, also by an agent of their own.
                SELECT s.id, s.name::text FROM audit_log_about o
                JOIN audit_log l ON l.id = o.entry_id AND l.organization_id = o.organization_id
                LEFT JOIN keys b ON b.organization_id = l.organization_id AND b.id = l.key_id
                JOIN memberships s ON s.organization_id = l.organization_id
                    AND s.id = CASE l.actor WHEN 'person' THEN l.actor_id
                        ELSE coalesce(b.made_by_membership, b.goes_back_to) END
                WHERE p.answered_at IS NULL AND p.outdated_at IS NULL
                    AND coalesce(k.ended_at, a.ended_at, m.ended_at) IS NOT NULL
                    AND o.organization_id = p.organization_id
                    AND o.about = ANY(ARRAY[p.agent_id, p.key_id, m.id])
                    AND o.at >= p.created_at AND o.at < p.expires_at
                    AND (l.kind, o.about) IN (('agent_ended', p.agent_id), ('key_ended', p.key_id),
                        ('membership_ended', m.id))
                ORDER BY o.at LIMIT 1) e ON true
            WHERE p.organization_id = $1 ",
            $rest
        )
    };
}

/// An agent gets nothing out of an app that nobody here wrote, as it gets none of it from a preview.
fn told_to(by: &Acting, mut approval: Approval) -> Approval {
    if matches!(by.actor(), Actor::Agent(_)) {
        approval.asked.accounts.clear();
    }
    approval
}

fn read_approval(row: &PgRow) -> Result<Approval> {
    let approved: Option<bool> = row.try_get("approved")?;
    let (expired, gone): (bool, Option<bool>) = (row.try_get("expired")?, row.try_get("gone")?);
    let member = |id: &str, name: &str| -> Result<_> {
        let id: Option<Uuid> = row.try_get(id)?;
        let name = if_name_in(row, name)?;
        let id = id.map(MembershipId::from_uuid);
        Ok(id.zip(name).map(|(id, name)| Named { id, name }))
    };
    // One that cannot be read keeps nobody from reading and answering the others.
    let Json(asked) = row.try_get::<Json<serde_json::Value>, _>("change")?;
    let asked = serde_json::from_value(written(asked)).unwrap_or_else(|error| {
        tracing::warn!("what waits for approval was written by another version: {error}");
        Asked::unreadable()
    });
    let stopped_by = member("stopped_by", "stopped_name")?;
    let stopped_by = stopped_by.filter(|who| asked.about().contains(&who.id));
    let state = match approved {
        Some(true) => ApprovalState::Approved,
        Some(false) => ApprovalState::Refused,
        None if row.try_get("outdated")? => ApprovalState::Outdated,
        // Also when its day is over since: nobody could answer it any more.
        None if stopped_by.is_some() => ApprovalState::AgentGone,
        None if expired => ApprovalState::Expired,
        None if gone == Some(true) => ApprovalState::AgentGone,
        None => ApprovalState::Waits,
    };
    let done_by: Option<String> = row.try_get("done_kind")?;
    let done_by = match done_by {
        Some(kind) => Some(EntryActor {
            kind,
            id: row.try_get("done_id")?,
            name: row.try_get("done_name")?,
        }),
        None => None,
    };
    let on_word_of = member("word_of", "word_name")?;
    let roles: Vec<String> = row.try_get("word_roles")?;
    let reaches =
        |role: &String| Role::from_name(role).is_some_and(|role| role.reaches(asked.needs));
    let may_allow = match &on_word_of {
        None => MayAllow::Nobody,
        Some(_) if !roles.iter().any(reaches) => MayAllow::AboveOwnRole,
        Some(who) if asked.about().contains(&who.id) => MayAllow::AboutThemselves,
        Some(_) => MayAllow::Yes,
    };
    Ok(Approval {
        id: ApprovalId::from_uuid(row.try_get("id")?),
        agent: Named {
            id: AgentId::from_uuid(row.try_get("agent_id")?),
            name: row.try_get("agent_name")?,
        },
        key: KeyId::from_uuid(row.try_get("key_id")?),
        on_word_of,
        may_allow,
        can: if state == ApprovalState::Waits {
            CanAnswer::Look
        } else {
            CanAnswer::Nothing
        },
        asked,
        state,
        created_at: row.try_get("created_at")?,
        expires_at: row.try_get("expires_at")?,
        answered_at: row.try_get("answered_at")?,
        answered_by: member("answered_by", "answered_name")?,
        no_reason: row.try_get("no_reason")?,
        stopped_by,
        done_already: row.try_get("done_already")?,
        done_by,
        said_no_before: None,
    })
}

impl Tx<InOrganization> {
    pub(crate) async fn approval(
        &mut self,
        id: ApprovalId,
        now: OffsetDateTime,
    ) -> Result<Approval> {
        let row = sqlx::query(select_approvals!("AND p.id = $3"))
            .bind(self.organization())
            .bind(now)
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        let row = row.ok_or(missing(Thing::Approval))?;
        let mut found = [read_approval(&row)?];
        self.end_with_disabled(&[row.try_get("word_person")?], &mut found)
            .await?;
        Box::pin(self.tell_of_a_no(&mut found, now)).await?;
        let [found] = found;
        Ok(found)
    }

    /// Says of each that waits that a person said no to the same before, where one did. Only what the same agent
    /// asked for is looked at: of another agent's it says nothing.
    async fn tell_of_a_no(&mut self, found: &mut [Approval], now: OffsetDateTime) -> Result<()> {
        let waits = found.iter().filter(|one| one.state == ApprovalState::Waits);
        let agents: BTreeSet<Uuid> = waits.map(|one| one.agent.id.as_uuid()).collect();
        if agents.is_empty() {
            return Ok(());
        }
        let rows = sqlx::query(select_approvals!(
            "AND p.approved IS FALSE AND p.agent_id = ANY($3) ORDER BY p.answered_at DESC, p.id DESC LIMIT $4"
        ))
        .bind(self.organization())
        .bind(now)
        .bind(agents.into_iter().collect::<Vec<_>>())
        .bind(MOST_REFUSED_READ)
        .fetch_all(self.connection())
        .await?;
        let or_more = i64::try_from(rows.len()).is_ok_and(|read| read == MOST_REFUSED_READ);
        let mut refused = Vec::with_capacity(rows.len());
        for row in &rows {
            let one = read_approval(row)?;
            if let Some(asked) = asks_for(&one)? {
                refused.push((one, asked));
            }
        }
        for one in found
            .iter_mut()
            .filter(|one| one.state == ApprovalState::Waits)
        {
            let Some(asked) = asks_for(one)? else {
                continue;
            };
            let mut same = refused
                .iter()
                .filter(|(no, this)| no.agent.id == one.agent.id && *this == asked);
            one.said_no_before = same.next().and_then(|(last, _)| {
                Some(Box::new(SaidNo {
                    at: last.answered_at?,
                    by: last.answered_by.clone(),
                    reason: last.no_reason.clone(),
                    times: 1 + same.count(),
                    or_more,
                }))
            });
        }
        Ok(())
    }

    /// A key does nothing while the person is disabled whom it goes back to, so what it asked for cannot be
    /// done either. The organization cannot see that by itself: see [`Tx::enabled`].
    async fn end_with_disabled(
        &mut self,
        words: &[Option<Uuid>],
        found: &mut [Approval],
    ) -> Result<()> {
        let waits = found.iter_mut().zip(words);
        let waits = waits.filter(|(one, _)| one.state == ApprovalState::Waits);
        let waits = waits.filter_map(|(one, word)| Some((one, PersonId::from_uuid((*word)?))));
        let waits: Vec<_> = waits.collect();
        let people = waits.iter().map(|(_, person)| *person).collect();
        let enabled = self.enabled(&people).await?;
        for (one, person) in waits {
            if !enabled.contains(&person) {
                one.state = ApprovalState::AgentGone;
                one.can = CanAnswer::Nothing;
            }
        }
        Ok(())
    }

    /// The same, or why nobody can answer it any more.
    async fn approval_that_waits(
        &mut self,
        id: ApprovalId,
        now: OffsetDateTime,
    ) -> Result<Approval> {
        let found = self.approval(id, now).await?;
        match found.state {
            ApprovalState::Waits => Ok(found),
            over => Err(ApprovalFailure::NoLongerWaits(over).into()),
        }
    }

    /// The change that this agent asked for in the same words, and that waits still. The hash is another
    /// one for each of its keys, but for a file's.
    async fn same_that_waits(
        &mut self,
        agent: AgentId,
        hash: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<ApprovalId>> {
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM approvals WHERE organization_id = $1 AND agent_id = $2
                AND request_hash = $3 AND answered_at IS NULL AND outdated_at IS NULL AND expires_at > $4
            ORDER BY id DESC LIMIT 1",
        )
        .bind(self.organization())
        .bind(agent.as_uuid())
        .bind(hash.as_slice())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        Ok(found.map(ApprovalId::from_uuid))
    }

    async fn too_many_wait(&mut self, agent: AgentId, now: OffsetDateTime) -> Result<bool> {
        let (all, of_agent): (i64, i64) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE agent_id = $2) FROM approvals
            WHERE organization_id = $1 AND answered_at IS NULL AND outdated_at IS NULL AND expires_at > $3",
        )
        .bind(self.organization())
        .bind(agent.as_uuid())
        .bind(now)
        .fetch_one(self.connection())
        .await?;
        Ok(of_agent >= i64::from(MOST_WAIT_OF_AGENT) || all >= i64::from(MOST_WAIT))
    }

    /// The plan that waits is kept for as long as it does.
    async fn keep_plan(&mut self, asked: &Asked, until: OffsetDateTime) -> Result<()> {
        if let Some(plan) = asked.plan {
            sqlx::query("UPDATE plans SET waits_until = $3 WHERE organization_id = $1 AND id = $2")
                .bind(self.organization())
                .bind(plan.as_uuid())
                .bind(until)
                .execute(self.connection())
                .await?;
        }
        Ok(())
    }

    /// A new plan of the same file takes the place of the one that waits, which is no longer kept.
    async fn replace(&mut self, new: &ToAsk, key: KeyId) -> Result<()> {
        let (until, before): (OffsetDateTime, Option<Uuid>) = sqlx::query_as(
            "SELECT expires_at, (change ->> 'plan')::uuid FROM approvals
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(new.id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        self.show(new.id, &new.asked).await?;
        sqlx::query(
            "UPDATE approvals SET request = $3, key_id = $4, link_hash = $5
            WHERE organization_id = $1 AND id = $2 AND answered_at IS NULL",
        )
        .bind(self.organization())
        .bind(new.id.as_uuid())
        .bind(&new.request)
        .bind(key.as_uuid())
        .bind(new.link_hash.as_ref().map(<[u8; 32]>::as_slice))
        .execute(self.connection())
        .await?;
        sqlx::query("UPDATE plans SET waits_until = NULL WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(before)
            .execute(self.connection())
            .await?;
        self.keep_plan(&new.asked, until).await
    }

    /// Nobody has to answer for a file any more that its agent has applied since without a word, or that
    /// it has planned since and that changes nothing.
    pub(crate) async fn drop_older_plans(&mut self, applied: PlanId) -> Result<()> {
        sqlx::query(
            "UPDATE approvals SET outdated_at = now(), request = NULL
            WHERE organization_id = $1 AND answered_at IS NULL AND outdated_at IS NULL
                AND agent_id = (SELECT actor_id FROM plans WHERE organization_id = $1 AND id = $2)
                AND change ->> 'file' = (SELECT file FROM plans WHERE organization_id = $1 AND id = $2
                    AND NOT once)",
        )
        .bind(self.organization())
        .bind(applied.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn show(&mut self, id: ApprovalId, asked: &Asked) -> Result<()> {
        sqlx::query(
            "UPDATE approvals SET change = $3, seen = $4, kind = $5
            WHERE organization_id = $1 AND id = $2 AND answered_at IS NULL",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(Json(asked))
        .bind(&asked.seen)
        .bind(kind(asked))
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// What it is above all.
fn kind(asked: &Asked) -> &'static str {
    let first = asked.risks.first();
    first.map_or("change", |risk| risk.as_str())
}

/// The agent and the key that it acts with. Nobody else asks for approval.
fn agent_of(by: &Acting) -> Result<(AgentId, KeyId)> {
    match (by.actor(), by.through()) {
        (Actor::Agent(agent), Through::Key(key)) => Ok((agent, key)),
        _ => Err(NotAllowed::Permission.into()),
    }
}

/// An agent as it is found, before its keys are looked up.
struct AgentHere {
    agent: Named<AgentId>,
    role: Role,
    ended_at: Option<OffsetDateTime>,
}

impl Tx<InOrganization> {
    async fn with_keys(&mut self, here: AgentHere, keys: Vec<Key>) -> Result<Agent> {
        let key = self.key_of_agent(here.agent.id, &keys).await?;
        Ok(Agent {
            agent: here.agent,
            role: here.role,
            ended_at: here.ended_at,
            keys,
            key,
        })
    }

    /// The agent with this id or, among those that have not ended, with this name.
    async fn agent_here(&mut self, agent: &Ref<AgentId>) -> Result<AgentHere> {
        let (id, name) = id_and_name(agent, AgentId::as_uuid);
        let row = sqlx::query(
            "SELECT a.id, a.name::text, a.ended_at, r.key::text AS role FROM agents a
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE a.organization_id = $1 AND (a.id = $2 OR (a.name = $3 AND a.ended_at IS NULL))",
        )
        .bind(self.organization())
        .bind(id)
        .bind(name)
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(missing(Thing::Agent))?;
        Ok(AgentHere {
            agent: Named {
                id: AgentId::from_uuid(row.try_get("id")?),
                name: row.try_get("name")?,
            },
            role: role_in(&row, "role")?,
            ended_at: row.try_get("ended_at")?,
        })
    }

    /// The keys of an agent that work, and those that one of its keys made, whether that works or not,
    /// and so on.
    async fn keys_from(
        &mut self,
        agent: AgentId,
        now: OffsetDateTime,
    ) -> Result<Vec<(KeyId, Named<AgentId>, Role)>> {
        self.keys_that_come_from(None, Some(agent), now).await
    }

    /// The keys that work, with their agents and the roles of those.
    async fn keys_of(
        &mut self,
        whose: KeysOf,
        now: OffsetDateTime,
    ) -> Result<Vec<(KeyId, Named<AgentId>, Role)>> {
        let person = match whose {
            KeysOf::Organization => None,
            KeysOf::Person(id) => {
                // So that one that is not there is not taken for one without keys. Who has left may
                // have made some.
                self.is_known(id).await?;
                Some(id.as_uuid())
            }
        };
        self.keys_that_come_from(person, None, now).await
    }

    /// From this person, or this agent, or from anyone.
    async fn keys_that_come_from(
        &mut self,
        person: Option<Uuid>,
        agent: Option<AgentId>,
        now: OffsetDateTime,
    ) -> Result<Vec<(KeyId, Named<AgentId>, Role)>> {
        // Each says itself which person it goes back to. What an agent made with a key of somebody else is
        // not theirs. Of an agent, one that has ended still says who made those that came from it.
        let rows = sqlx::query(
            "WITH RECURSIVE theirs AS (
                SELECT id, agent_id FROM keys
                WHERE organization_id = $1
                    AND ($2::uuid IS NULL OR coalesce(made_by_membership, goes_back_to) = $2)
                    AND ($4::uuid IS NULL OR agent_id = $4)
                UNION
                SELECT k.id, k.agent_id FROM keys k JOIN theirs t ON k.made_by_agent = t.agent_id
                WHERE k.organization_id = $1 AND $4::uuid IS NOT NULL)
            SELECT k.id, k.agent_id, a.name::text AS agent_name, r.key::text AS role
            FROM keys k JOIN theirs USING (id)
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE k.organization_id = $1 AND k.ended_at IS NULL AND k.expires_at > $3
                AND ($2::uuid IS NULL OR coalesce(k.made_by_membership, k.goes_back_to) = $2)
            ORDER BY k.id",
        )
        .bind(self.organization())
        .bind(person)
        .bind(now)
        .bind(agent.map(AgentId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        let keys = rows.iter().map(|row| {
            let agent = Named {
                id: AgentId::from_uuid(row.try_get("agent_id")?),
                name: row.try_get("agent_name")?,
            };
            let key = KeyId::from_uuid(row.try_get("id")?);
            Ok((key, agent, role_in(row, "role")?))
        });
        keys.collect()
    }

    /// Ends each of these that has not ended yet, and writes it down.
    async fn end_each(
        &mut self,
        keys: Vec<(KeyId, Named<AgentId>, Role)>,
        by: Actor,
        now: OffsetDateTime,
    ) -> Result<Vec<KeyId>> {
        let mut ended = Vec::with_capacity(keys.len());
        for (key, agent, _) in keys {
            if self.mark_key_ended(key, now).await? {
                self.record(by, &Event::KeyEnded { agent, key }).await?;
                ended.push(key);
            }
        }
        Ok(ended)
    }
}

/// A person's own keys, wherever they belong.
impl Tx<AsPerson> {
    /// Their memberships that have not ended, with the titles of the organizations, in the order in which
    /// these are held.
    pub(crate) async fn own_places(
        &mut self,
    ) -> Result<Vec<(OrganizationId, MembershipId, String)>> {
        let rows: Vec<(Uuid, Uuid, Called)> = sqlx::query_as(
            "SELECT m.organization_id, m.id, o.title::text FROM memberships m
            JOIN organizations o ON o.id = m.organization_id
            WHERE m.person_id = $1 AND m.ended_at IS NULL ORDER BY m.organization_id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let place = |(organization, membership, Called(title))| {
            let organization = OrganizationId::from_uuid(organization);
            (organization, MembershipId::from_uuid(membership), title)
        };
        Ok(rows.into_iter().map(place).collect())
    }

    /// Waits for the change that is being made in each of their organizations, and lets no other begin.
    /// It comes before the person is held, as in every change. So no key is made while theirs are ended.
    pub(crate) async fn hold_places(mut self) -> Result<Self> {
        let person = PersonId::from_uuid(self.person());
        let places = self.own_places().await?;
        let mut tx = self.anywhere();
        for (organization, _, _) in places {
            let mut there = tx.in_organization(organization).await?;
            there.hold().await?;
            tx = there.anywhere();
        }
        tx.as_person(person).await
    }

    /// The keys that go back to them, with the agents and the organizations. With `end` they end here,
    /// and each organization has it in its log.
    pub(crate) async fn own_keys(
        mut self,
        end: bool,
        now: OffsetDateTime,
    ) -> Result<(Self, Vec<OwnKey>)> {
        let person = PersonId::from_uuid(self.person());
        let places = self.own_places().await?;
        let (mut tx, mut found) = (self.anywhere(), Vec::new());
        for (organization, membership, place) in places {
            let mut there = tx.in_organization(organization).await?;
            let keys = there.keys_of(KeysOf::Person(membership), now).await?;
            found.extend(keys.iter().map(|(_, agent, _)| OwnKey {
                agent: agent.name.clone(),
                place: place.clone(),
            }));
            if end {
                let by = Actor::Person(membership);
                there.end_each(keys, by, now).await?;
            }
            tx = there.anywhere();
        }
        Ok((tx.as_person(person).await?, found))
    }
}

impl Tx<InOrganization> {
    pub(crate) async fn agent_with_keys(
        &mut self,
        agent: &Ref<AgentId>,
        now: OffsetDateTime,
    ) -> Result<Agent> {
        let agent = self.agent_here(agent).await?;
        let keys = self.keys_from(agent.agent.id, now).await?;
        let keys = self.keys_by_id(&each(&keys, |(id, ..)| *id)).await?;
        self.with_keys(agent, keys).await
    }

    /// Ends an agent that whoever does it may end, and gives it as it was.
    pub(crate) async fn end_agent(
        &mut self,
        own: &TakingAway,
        by: &Acting,
        agent: &Ref<AgentId>,
        now: OffsetDateTime,
    ) -> Result<Agent> {
        let agent = self.agent_here(agent).await?;
        let keys = self.keys_from(agent.agent.id, now).await?;
        let above = keys.iter().any(|(_, _, role)| !own.reaches(*role));
        if above || !own.reaches(agent.role) {
            return Err(NotAllowed::AboveOwnRole.into());
        }
        // As they are before they end, for whoever wants to know what it was.
        let ids = each(&keys, |(id, ..)| *id);
        let were = self.keys_by_id(&ids).await?;
        let agent = self.with_keys(agent, were).await?;
        self.end_agent_with(by.actor(), &agent.agent, now).await?;
        Ok(Agent {
            ended_at: Some(agent.ended_at.unwrap_or(now)),
            ..agent
        })
    }

    /// Ends an agent with every key that came of it. One that has ended already stays as it was.
    pub(crate) async fn end_agent_with(
        &mut self,
        by: Actor,
        agent: &Named<AgentId>,
        now: OffsetDateTime,
    ) -> Result<()> {
        for (key, of, _) in self.keys_from(agent.id, now).await? {
            self.mark_key_ended(key, now).await?;
            // The agent's own go without a word of their own.
            if of.id != agent.id {
                self.record(by, &Event::KeyEnded { agent: of, key }).await?;
            }
        }
        let ended = sqlx::query(
            "UPDATE agents SET ended_at = $3
            WHERE organization_id = $1 AND id = $2 AND ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(agent.id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        if ended.rows_affected() > 0 {
            let agent = agent.clone();
            self.record(by, &Event::AgentEnded { agent }).await?;
        }
        Ok(())
    }
}

impl Approvals for Store {
    async fn end_keys(
        &self,
        by: &Acting,
        whose: KeysOf,
        now: OffsetDateTime,
    ) -> Result<Vec<KeyId>> {
        self.take_away(by, Permission::ManageAgents, |mut tx, own| async move {
            let keys = tx.keys_of(whose, now).await?;
            if keys.iter().any(|(_, _, role)| !own.reaches(*role)) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            let ended = tx.end_each(keys, by.actor(), now).await?;
            Ok((tx, ended, Ended::no_access()))
        })
        .await
    }

    async fn agents(
        &self,
        by: &Acting,
        filter: &AgentFilter,
        page: &Page<ByName>,
        now: OffsetDateTime,
    ) -> Result<Sorted<AgentListed>> {
        self.read(by, |mut tx| async move {
            let agents = tx.agents(filter, page, now).await?;
            Ok((tx, agents))
        })
        .await
    }

    async fn agent(&self, by: &Acting, agent: &Ref<AgentId>, now: OffsetDateTime) -> Result<Agent> {
        self.read(by, |mut tx| async move {
            let agent = tx.agent_with_keys(agent, now).await?;
            Ok((tx, agent))
        })
        .await
    }

    async fn end_agent(
        &self,
        by: &Acting,
        agent: &Ref<AgentId>,
        now: OffsetDateTime,
    ) -> Result<Agent> {
        self.take_away(by, Permission::ManageAgents, |mut tx, own| async move {
            let ended = tx.end_agent(&own, by, agent, now).await?;
            Ok((tx, ended, Ended::no_access()))
        })
        .await
    }

    async fn waits_already(
        &self,
        by: &Acting,
        request_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<ApprovalId>> {
        let (agent, _) = agent_of(by)?;
        self.read(by, |mut tx| async move {
            let found = tx.same_that_waits(agent, &request_hash, now).await?;
            Ok((tx, found))
        })
        .await
    }

    async fn ask(&self, by: &Acting, new: &ToAsk, now: OffsetDateTime) -> Result<Approval> {
        let (agent, key) = agent_of(by)?;
        let now = now.truncate_to_microsecond();
        self.change(by, Permission::Read, |mut tx, _| async move {
            if let Some(id) = tx.same_that_waits(agent, &new.request_hash, now).await? {
                // Otherwise it stays as it was asked for first, and so does what is shown of it: a yes is
                // to that request, and to no later one.
                if id == new.id {
                    tx.replace(new, key).await?;
                }
                let mut approval = [tx.approval(id, now).await?];
                let tx = Box::pin(tx.names_in_approvals(&mut approval)).await?;
                let [approval] = approval;
                return Ok((tx, told_to(by, approval)));
            }
            // It has been answered since it was found.
            let is_known: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM approvals WHERE organization_id = $1 AND id = $2)",
            )
            .bind(tx.organization())
            .bind(new.id.as_uuid())
            .fetch_one(tx.connection())
            .await?;
            if is_known {
                return Err(ApprovalFailure::NoLongerWaits(ApprovalState::Outdated).into());
            }
            if tx.too_many_wait(agent, now).await? {
                return Err(ApprovalFailure::TooManyWait.into());
            }
            let expires_at = now + APPROVAL_LASTS;
            sqlx::query(
                "INSERT INTO approvals (organization_id, id, agent_id, key_id, kind, change, seen,
                    request, request_hash, created_at, expires_at, link_hash)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
            )
            .bind(tx.organization())
            .bind(new.id.as_uuid())
            .bind(agent.as_uuid())
            .bind(key.as_uuid())
            .bind(kind(&new.asked))
            .bind(Json(&new.asked))
            .bind(&new.asked.seen)
            .bind(&new.request)
            .bind(new.request_hash.as_slice())
            .bind(now)
            .bind(expires_at)
            .bind(new.link_hash.as_ref().map(<[u8; 32]>::as_slice))
            .execute(tx.connection())
            .await?;
            tx.keep_plan(&new.asked, expires_at).await?;
            let event = Event::ApprovalAsked {
                approval: new.id,
                what: kind(&new.asked).to_owned(),
                about: new.asked.asked_for(),
            };
            tx.record(by.actor(), &event).await?;
            let mut approval = [tx.approval(new.id, now).await?];
            let tx = Box::pin(tx.names_in_approvals(&mut approval)).await?;
            let [approval] = approval;
            Ok((tx, told_to(by, approval)))
        })
        .await
    }

    async fn approvals(
        &self,
        by: &Acting,
        filter: ApprovalFilter,
        page: Page<ApprovalId>,
        now: OffsetDateTime,
    ) -> Result<Listed<Approval>> {
        self.read(by, |mut tx| async move {
            let rows = sqlx::query(select_approvals!(
                "AND ($3::uuid IS NULL OR p.id < $3)
                AND (NOT $4 OR (p.answered_at IS NULL AND p.outdated_at IS NULL AND p.expires_at > $2
                    AND k.ended_at IS NULL AND a.ended_at IS NULL AND k.expires_at > $2
                    AND m.ended_at IS NULL
                    AND (m.last_ended_at IS NULL OR k.created_at > m.last_ended_at)))
                ORDER BY p.id DESC LIMIT $5"
            ))
            .bind(tx.organization())
            .bind(now)
            .bind(page.after.map(ApprovalId::as_uuid))
            .bind(filter.waiting)
            .bind(rows_of(&page))
            .fetch_all(tx.connection())
            .await?;
            let words = rows.iter().map(|row| row.try_get("word_person"));
            let words: Vec<Option<Uuid>> = words.collect::<Result<_, _>>()?;
            let mut approvals = listed(rows, page.limit, read_approval)?;
            tx.end_with_disabled(&words, &mut approvals.items).await?;
            tx.tell_who_can(by, &mut approvals.items, now).await?;
            tx.tell_of_a_no(&mut approvals.items, now).await?;
            let tx = Box::pin(tx.names_in_approvals(&mut approvals.items)).await?;
            let items = approvals.items.into_iter();
            let items = items.map(|one| told_to(by, one)).collect();
            Ok((tx, Listed { items, ..approvals }))
        })
        .await
    }

    async fn approval(&self, by: &Acting, id: ApprovalId, now: OffsetDateTime) -> Result<Approval> {
        self.read(by, |mut tx| async move {
            let mut approval = [tx.approval(id, now).await?];
            tx.tell_who_can(by, &mut approval, now).await?;
            let tx = Box::pin(tx.names_in_approvals(&mut approval)).await?;
            let [approval] = approval;
            Ok((tx, told_to(by, approval)))
        })
        .await
    }

    async fn may_allow(&self, by: &Acting, id: ApprovalId) -> Result<()> {
        self.read(by, |mut tx| async move {
            tx.may_answer(by, by.role(), id).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn request_that_waits(
        &self,
        by: &Acting,
        id: ApprovalId,
        now: OffsetDateTime,
    ) -> Result<(Vec<u8>, Acting)> {
        let found = self.read(by, |mut tx| async move {
            let waits = tx.approval_that_waits(id, now).await?;
            let request: Option<Vec<u8>> = sqlx::query_scalar(
                "SELECT request FROM approvals WHERE organization_id = $1 AND id = $2",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .fetch_one(tx.connection())
            .await?;
            let key = tx.key_row_of(waits.key).await?;
            Ok((tx, (request, key)))
        });
        let (request, key) = found.await?;
        let over = || ApprovalFailure::NoLongerWaits(ApprovalState::AgentGone);
        let agent = judge_key(key, now).map_err(|_| over())?;
        Ok((request.ok_or_else(over)?, agent))
    }

    fn with_yes(&self, yes: Yes) -> Self {
        Self {
            yes: Some(yes.into()),
            ..self.clone()
        }
    }

    async fn show_anew(&self, by: &Acting, id: ApprovalId, asked: &Asked) -> Result<()> {
        self.read(by, |mut tx| async move {
            tx.show(id, asked).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn outdate(&self, by: &Acting, id: ApprovalId, over: Over) -> Result<()> {
        let mut over = over;
        if over == Over::DoneIfSo {
            let waits = self.approval(by, id, OffsetDateTime::now_utc()).await?;
            if let Some(plan) = waits.asked.plan {
                let is_done = self.leaves_nothing(by, plan, WORKS_LONGEST).await?;
                over = if is_done {
                    Over::DoneAlready
                } else {
                    Over::Changed
                };
            }
        }
        self.read(by, |mut tx| async move {
            let waits = tx.approval(id, OffsetDateTime::now_utc()).await?;
            let in_log = match over {
                Over::Changed => None,
                Over::DoneIfSo if !tx.is_so(&waits).await? => None,
                Over::DoneAlready | Over::DoneIfSo => tx.done_in_log(&waits).await?,
            };
            sqlx::query(
                "UPDATE approvals SET outdated_at = now(), request = NULL, done_already = $3,
                    done_by_entry = $4
                WHERE organization_id = $1 AND id = $2 AND answered_at IS NULL
                    AND outdated_at IS NULL",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .bind(over == Over::DoneAlready || in_log.is_some())
            .bind(in_log.flatten())
            .execute(tx.connection())
            .await?;
            if let Some(plan) = waits.asked.plan {
                tx.forget_applied(plan).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn refuse(
        &self,
        by: &Acting,
        id: ApprovalId,
        reason: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<Approval> {
        let now = now.truncate_to_microsecond();
        self.take_away(by, Permission::Read, |mut tx, own| async move {
            let waits = tx.approval_that_waits(id, now).await?;
            // Whoever the key goes back to may always take back what it asked for.
            let is_own = |word: &Named<MembershipId>| by.actor() == Actor::Person(word.id);
            if !own.reaches(waits.asked.needs) && !waits.on_word_of.as_ref().is_some_and(is_own) {
                return Err(NotAllowed::Permission.into());
            }
            tx.answered_by_others(&waits, by).await?;
            tx.mark_answered(id, by.actor(), false, reason, now).await?;
            tx.word.approval = Some(id);
            let event = Event::ApprovalAnswered {
                approval: id,
                approved: false,
                of: Box::new(Answered {
                    what: Some(kind(&waits.asked).to_owned()),
                    about: waits.asked.asked_for(),
                    asked_by: Some(waits.agent),
                    reason: reason.map(str::to_owned),
                }),
            };
            tx.record(by.actor(), &event).await?;
            let approval = tx.approval(id, now).await?;
            Ok((tx, approval, Ended::no_access()))
        })
        .await
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) use tests::{asked_for, every_change, to_ask, waits};

#[cfg(test)]
mod tests;
