//! What waits for a person's word, and the end of an agent (ticket 17).
//!
//! Every change in an organization is weighed here when all of it is done and nothing is saved yet
//! ([`Tx::weigh`]), by what it wrote in the log and by whom it left without access. So there is no way to
//! ask for a change, and no line in a plan, that comes past this.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::{
    APPROVAL_LASTS, Acting, Actor, Agent, AgentId, AppId, Approval, ApprovalFailure,
    ApprovalFilter, ApprovalId, ApprovalState, Approvals, Asked, Before, Did, Event, Failure,
    KeyId, KeysOf, Known, KnownKind, Listed, MOST_NAMED, MOST_WAIT, MOST_WAIT_OF_AGENT,
    MembershipId, NAMES_TOLD, Named, NotAllowed, OrganizationId, Page, Permission, PersonId,
    PlanId, Reach, Ref, Risk, Role, SessionId, Thing, Through, ToAsk, Yes, judge_key,
    signed_in_lately,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::{each, id_and_name, listed, missing, role_in, rows_of};
use crate::scope::{InOrganization, Tx};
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
    /// The role that they have now.
    role: Role,
    seen: String,
}

impl Watched {
    pub(crate) fn saw(&mut self, event: &Event) {
        if self.who.is_some() {
            self.did.events.push(event.clone());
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
const MOST_KNOWN: usize = 50;
const MOST_NAMES_BEFORE: usize = 3;

/// How many other names of one thing are looked at.
const MOST_RENAMED: usize = 1000;

type RenamedRow = (
    Uuid,
    bool,
    String,
    String,
    String,
    OffsetDateTime,
    String,
    Option<String>,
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

/// Where an app led and which address a person had before this change, which is told by itself.
fn as_before(did: &Did, kind: KnownKind, id: Uuid, at: &mut BTreeSet<String>) {
    for event in did.events.iter().rev() {
        match event {
            Event::AppChanged { app, changes } | Event::FrontCheckChanged { app, changes }
                if kind == KnownKind::App && app.id.as_uuid() == id =>
            {
                for new in event.new_hosts() {
                    at.remove(host_of(new));
                }
                let fields = ["oidc.redirect_addresses", "host"];
                let changed = changes.iter().filter(|one| fields.contains(&&*one.field));
                let had = changed.flat_map(|one| one.from.split(' '));
                let had = had.filter(|address| !address.is_empty());
                at.extend(had.map(|address| host_of(address).to_owned()));
            }
            Event::FrontCheckAdded { app, host, .. }
                if kind == KnownKind::App
                    && app.id.as_uuid() == id
                    && !event.new_hosts().is_empty() =>
            {
                at.remove(host);
            }
            Event::MemberChanged { member, changes }
                if kind == KnownKind::Person && member.id.as_uuid() == id =>
            {
                for one in changes.iter().filter(|one| one.field == "address") {
                    *at = BTreeSet::from([one.from.clone()]);
                }
            }
            _ => {}
        }
    }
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
        if by.through() != Through::Key(waits.key) || by.actor() != Actor::Agent(waits.agent.id) {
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
            role,
            seen: yes.seen.clone(),
        });
        Ok(())
    }

    /// The change that waits, when someone with this role is the one to answer it now.
    async fn may_answer(&mut self, by: &Acting, role: Role, id: ApprovalId) -> Result<Approval> {
        let (Actor::Person(_), Through::Session { person, session }) = (by.actor(), by.through())
        else {
            return Err(ApprovalFailure::ForPeople.into());
        };
        let now = OffsetDateTime::now_utc();
        let waits = self.approval_that_waits(id, now).await?;
        if !role.reaches(waits.asked.needs) {
            return Err(NotAllowed::AboveOwnRole.into());
        }
        // Also whoever the agent works for: they could make the change themselves, so it is their word all
        // the same, with a sign-in from now, and the log says whose it was.
        if !self.signed_in_lately(person, session, now).await? {
            return Err(ApprovalFailure::SignInAgain.into());
        }
        Ok(waits)
    }

    /// Whether they signed in within the last minutes, with all that the organization asks for.
    async fn signed_in_lately(
        &mut self,
        person: PersonId,
        session: SessionId,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let rules = self.rules(None).await?.rules;
        let found = self.last_session_row(person, session).await?;
        let organization = OrganizationId::from_uuid(self.organization());
        Ok(found.is_some_and(|row| signed_in_lately(&row, organization, &rules, now)))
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
        did.reach = self.reach(&about.filter_map(Event::app).collect()).await?;
        let risks = did.risks();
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
            let asked = self.asked(&did, risks).await?;
            if asked.seen != allowed.seen {
                return Err(ApprovalFailure::Changed(Box::new(asked)).into());
            }
            return self.mark_approved(&allowed, now).await;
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
            Who::Agent { asks: false, .. } => Ok(()),
            Who::Agent { .. } => {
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
                if did.events.iter().any(leaves)
                    || self.signed_in_lately(person, session, now).await?
                {
                    return Ok(());
                }
                Err(ApprovalFailure::SignInAgain.into())
            }
        }
    }

    /// What is shown to whoever is asked, with the hash of all of it.
    async fn asked(&mut self, did: &Did, risks: BTreeSet<Risk>) -> Result<Asked> {
        let plan = self.word.plan;
        let shown = did.events.iter();
        let shown = shown.filter(|event| plan.is_none() || did.risk_of(event).is_some());
        let shown: Vec<&Event> = shown.collect();
        let (known, not_known) = self.known(&shown, did).await?;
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
        let text = as_text(did)? + &names.map_err(|_| encoding())?;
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
        let file = did.events.iter().find_map(|event| match event {
            Event::PlanApplied { file, .. } => Some(file.clone()),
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
            all: did.events.len() - usize::from(file.is_some()),
            file,
            events: shown.into_iter().cloned().collect(),
            elsewhere,
            lose: did.lose.len(),
            losers: losers.into_iter().map(|Json(loser)| loser).collect(),
            lately: did.lately,
            needs: did.needs(),
            known,
            not_known,
            seen: row.try_get("seen")?,
        })
    }

    /// Who has each of these apps.
    async fn reach(&mut self, apps: &BTreeSet<AppId>) -> Result<BTreeMap<AppId, Reach>> {
        if apps.is_empty() {
            return Ok(BTreeMap::new());
        }
        let apps: Vec<Uuid> = apps.iter().map(|app| app.as_uuid()).collect();
        let rows: Vec<(Uuid, i64, bool, bool)> = sqlx::query_as(
            "SELECT one.app,
                (SELECT count(*) FROM (
                    SELECT a.membership_id FROM access a
                    WHERE a.organization_id = $1 AND a.app_id = one.app AND a.membership_id IS NOT NULL
                    UNION SELECT m.membership_id FROM access a
                    JOIN group_members m ON m.organization_id = $1 AND m.group_id = a.group_id
                    WHERE a.organization_id = $1 AND a.app_id = one.app) AS who),
                EXISTS (SELECT FROM app_organizations o
                    WHERE o.app_id = one.app AND o.served_organization_id <> $1),
                EXISTS (SELECT FROM access a WHERE a.organization_id = $1 AND a.app_id = one.app)
                    OR EXISTS (SELECT FROM audit_log l
                        WHERE l.organization_id = $1 AND l.kind IN ('access_given', 'access_taken')
                            AND l.details #>> '{app,id}' = one.app::text)
            FROM unnest($2::uuid[]) AS one (app)",
        )
        .bind(self.organization())
        .bind(apps)
        .fetch_all(self.connection())
        .await?;
        let reach = rows.into_iter().map(|(app, people, others, was_given)| {
            let people = usize::try_from(people).unwrap_or(usize::MAX);
            let reach = Reach {
                people,
                others,
                was_given,
            };
            (AppId::from_uuid(app), reach)
        });
        Ok(reach.collect())
    }

    /// What stands behind the names in what a change does, and of how many it is not said.
    async fn known(&mut self, shown: &[&Event], did: &Did) -> Result<(Vec<Known>, usize)> {
        let made: BTreeSet<Uuid> = did.events.iter().filter_map(Event::made).collect();
        let mut names: Vec<_> = shown.iter().flat_map(|event| event.names()).collect();
        names.retain(|(_, id, _)| !made.contains(id));
        names.sort_unstable();
        names.dedup_by(|(kind, id, called), (other, of, before)| {
            *kind == *other && *id == *of && (*kind != KnownKind::AppRole || called == before)
        });
        let cut = names.len().saturating_sub(MOST_KNOWN);
        names.truncate(MOST_KNOWN);
        if names.is_empty() {
            return Ok((Vec::new(), 0));
        }
        let ids: Vec<Uuid> = names.iter().map(|(_, id, _)| *id).collect();
        let rows: Vec<(Uuid, String, Vec<String>)> = sqlx::query_as(
            "SELECT a.id, a.title::text, coalesce(c.redirect_addresses, '{}')
                || array_remove(ARRAY[f.host::text], NULL)
            FROM apps a
            LEFT JOIN oidc_connections c ON c.organization_id = $1 AND c.app_id = a.id
            LEFT JOIN front_checks f ON f.organization_id = $1 AND f.app_id = a.id
            WHERE a.organization_id = $1 AND a.id = ANY($2)
            UNION ALL SELECT id, title::text, '{}' FROM groups
            WHERE organization_id = $1 AND id = ANY($2)
            UNION ALL SELECT id, name::text, ARRAY[address::text] FROM memberships
            WHERE organization_id = $1 AND id = ANY($2)",
        )
        .bind(self.organization())
        .bind(&ids)
        .fetch_all(self.connection())
        .await?;
        let rows = rows.into_iter().map(|(id, name, at)| (id, (name, at)));
        let now: HashMap<Uuid, (String, Vec<String>)> = rows.collect();
        let apps = names.iter().filter(|(kind, ..)| *kind == KnownKind::App);
        let reach = self
            .reach(&apps.map(|(_, id, _)| AppId::from_uuid(*id)).collect())
            .await?;
        let mut renamed = with_this_change(did);
        let mut not_known = cut;
        for (id, more) in self.renamed_lately(&ids).await? {
            // Nobody gives so many names but to hide one.
            not_known += usize::from(more.len() >= MOST_RENAMED);
            renamed.entry(id).or_default().extend(more);
        }
        let known = names.into_iter().map(|(kind, id, called)| {
            // What this very change removes is not there, and neither is what belongs to another
            // organization. A role goes by the name that it has in the change.
            let there = now.get(&id).filter(|_| kind != KnownKind::AppRole);
            let name = there.map_or(called, |(name, _)| name).to_owned();
            let at = there.map(|(_, at)| at.as_slice()).unwrap_or_default();
            let hosts = |address: &String| match kind {
                KnownKind::App => host_of(address).to_owned(),
                _ => address.clone(),
            };
            let mut at: BTreeSet<String> = at.iter().map(hosts).collect();
            as_before(did, kind, id, &mut at);
            let at: Vec<String> = at.into_iter().collect();
            let renamed = renamed.get(&id).map(Vec::as_slice).unwrap_or_default();
            let field = match kind {
                KnownKind::App | KnownKind::Group => "title",
                KnownKind::AppRole | KnownKind::Person => "name",
            };
            let was_at = match (kind, at.first()) {
                (KnownKind::Person, Some(address)) => before(kind, renamed, "address", address),
                _ => Vec::new(),
            };
            Known {
                kind,
                before: before(kind, renamed, field, &name),
                was_at,
                people: match kind {
                    KnownKind::App => reach.get(&AppId::from_uuid(id)).map(|reach| reach.people),
                    _ => None,
                },
                name,
                at,
            }
        });
        Ok((known.collect(), not_known))
    }

    /// The names and addresses that each of these had, the last first. Those of the roles in an app are
    /// with the app.
    async fn renamed_lately(&mut self, ids: &[Uuid]) -> Result<HashMap<Uuid, Vec<Renamed>>> {
        let rows: Vec<RenamedRow> = sqlx::query_as(
            "SELECT one.id, n.* FROM unnest($2::uuid[]) AS one (id), LATERAL (
                SELECT l.kind = 'app_role_changed', c ->> 'field', c ->> 'from', c ->> 'to', l.at,
                    l.actor, l.actor_name
                FROM audit_log l, jsonb_array_elements(l.details -> 'changes') AS c
                WHERE l.organization_id = $1 AND l.at > now() - make_interval(secs => $3)
                    AND ((l.kind = 'app_changed' AND l.details #>> '{app,id}' = one.id::text
                            AND c ->> 'field' = 'title')
                        OR (l.kind = 'app_role_changed' AND l.details #>> '{app,id}' = one.id::text
                            AND c ->> 'field' = 'name')
                        OR (l.kind = 'group_changed' AND l.details #>> '{group,id}' = one.id::text
                            AND c ->> 'field' = 'title')
                        OR (l.kind = 'member_changed' AND l.details #>> '{member,id}' = one.id::text
                            AND c ->> 'field' IN ('name', 'address')))
                ORDER BY l.at DESC, l.id DESC LIMIT $4) AS n",
        )
        .bind(self.organization())
        .bind(
            ids.iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .bind(NAMES_TOLD.as_seconds_f64())
        .bind(i64::try_from(MOST_RENAMED).unwrap_or(i64::MAX))
        .fetch_all(self.connection())
        .await?;
        let mut renamed: HashMap<Uuid, Vec<Renamed>> = HashMap::new();
        for (id, of_role, field, from, to, at, actor, by) in rows {
            renamed.entry(id).or_default().push(Renamed {
                of_role,
                field,
                to,
                before: Before {
                    was: from,
                    until: Some(at),
                    by,
                    by_agent: actor == "agent",
                },
            });
        }
        Ok(renamed)
    }

    async fn mark_approved(&mut self, allowed: &Allowed, now: OffsetDateTime) -> Result<()> {
        self.mark_answered(allowed.approval, allowed.by, true, now)
            .await?;
        let event = Event::ApprovalAnswered {
            approval: allowed.approval,
            approved: true,
        };
        self.record_answer(allowed.by, allowed.approval, &event)
            .await
    }

    async fn mark_answered(
        &mut self,
        id: ApprovalId,
        by: Actor,
        approved: bool,
        now: OffsetDateTime,
    ) -> Result<()> {
        let Actor::Person(by) = by else {
            return Err(ApprovalFailure::ForPeople.into());
        };
        let marked = sqlx::query(
            "UPDATE approvals SET answered_at = $3, answered_by = $4, approved = $5, request = NULL,
                done_at = CASE WHEN $5 THEN $3 END
            WHERE organization_id = $1 AND id = $2 AND answered_at IS NULL AND expires_at > $3",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .bind(by.as_uuid())
        .bind(approved)
        .execute(self.connection())
        .await?;
        if marked.rows_affected() == 0 {
            return Err(ApprovalFailure::NoLongerWaits(ApprovalState::Expired).into());
        }
        Ok(())
    }
}

fn encoding() -> Error {
    Error::Refused {
        state: "encode".to_owned(),
    }
}

/// All that a change does as text, which is the same when the same is done again. What it makes gets
/// another id each time, so here those are counted.
fn as_text(did: &Did) -> Result<String> {
    const LONG: usize = 36;
    let text = serde_json::to_string(&(&did.events, &did.elsewhere, &did.lose));
    let text = text.map_err(|_| encoding())?;
    let made = did.events.iter().filter_map(Event::made);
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
                p.expires_at, p.answered_at, p.approved, w.id AS answered_by,
                w.name::text AS answered_name, m.id AS word_of, m.name::text AS word_name,
                p.expires_at <= $2 AS expired, p.outdated_at IS NOT NULL AS outdated,
                k.ended_at IS NOT NULL OR a.ended_at IS NOT NULL OR k.expires_at <= $2
                    OR m.ended_at IS NOT NULL OR k.created_at <= m.last_ended_at AS gone
            FROM approvals p
            JOIN agents a ON a.organization_id = p.organization_id AND a.id = p.agent_id
            JOIN keys k ON k.organization_id = p.organization_id AND k.id = p.key_id
            LEFT JOIN memberships m ON m.organization_id = p.organization_id
                AND m.id = coalesce(k.made_by_membership, k.goes_back_to)
            LEFT JOIN memberships w ON w.organization_id = p.organization_id AND w.id = p.answered_by
            WHERE p.organization_id = $1 ",
            $rest
        )
    };
}

fn read_approval(row: &PgRow) -> Result<Approval> {
    let approved: Option<bool> = row.try_get("approved")?;
    let (expired, gone): (bool, Option<bool>) = (row.try_get("expired")?, row.try_get("gone")?);
    let state = match approved {
        Some(true) => ApprovalState::Approved,
        Some(false) => ApprovalState::Refused,
        None if row.try_get("outdated")? => ApprovalState::Outdated,
        None if expired => ApprovalState::Expired,
        None if gone == Some(true) => ApprovalState::AgentGone,
        None => ApprovalState::Waits,
    };
    let member = |id: &str, name: &str| -> Result<_> {
        let id: Option<Uuid> = row.try_get(id)?;
        let name: Option<String> = row.try_get(name)?;
        let id = id.map(MembershipId::from_uuid);
        Ok(id.zip(name).map(|(id, name)| Named { id, name }))
    };
    // One that cannot be read keeps nobody from reading and answering the others.
    let Json(asked) = row.try_get::<Json<serde_json::Value>, _>("change")?;
    let asked = serde_json::from_value(asked).unwrap_or_else(|error| {
        tracing::warn!("what waits for approval was written by another version: {error}");
        Asked::unreadable()
    });
    Ok(Approval {
        id: ApprovalId::from_uuid(row.try_get("id")?),
        agent: Named {
            id: AgentId::from_uuid(row.try_get("agent_id")?),
            name: row.try_get("agent_name")?,
        },
        key: KeyId::from_uuid(row.try_get("key_id")?),
        on_word_of: member("word_of", "word_name")?,
        asked,
        state,
        created_at: row.try_get("created_at")?,
        expires_at: row.try_get("expires_at")?,
        answered_at: row.try_get("answered_at")?,
        answered_by: member("answered_by", "answered_name")?,
    })
}

impl Tx<InOrganization> {
    async fn approval(&mut self, id: ApprovalId, now: OffsetDateTime) -> Result<Approval> {
        let row = sqlx::query(select_approvals!("AND p.id = $3"))
            .bind(self.organization())
            .bind(now)
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        read_approval(&row.ok_or(missing(Thing::Approval))?)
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
            "UPDATE approvals SET request = $3, key_id = $4
            WHERE organization_id = $1 AND id = $2 AND answered_at IS NULL",
        )
        .bind(self.organization())
        .bind(new.id.as_uuid())
        .bind(&new.request)
        .bind(key.as_uuid())
        .execute(self.connection())
        .await?;
        sqlx::query("UPDATE plans SET waits_until = NULL WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(before)
            .execute(self.connection())
            .await?;
        self.keep_plan(&new.asked, until).await
    }

    /// Nobody has to answer for a file any more that its agent has applied since without a word.
    async fn drop_older_plans(&mut self, applied: PlanId) -> Result<()> {
        sqlx::query(
            "UPDATE approvals SET outdated_at = now(), request = NULL
            WHERE organization_id = $1 AND answered_at IS NULL AND outdated_at IS NULL
                AND agent_id = (SELECT actor_id FROM plans WHERE organization_id = $1 AND id = $2)
                AND change ->> 'file' = (SELECT file FROM plans WHERE organization_id = $1 AND id = $2)",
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

impl Tx<InOrganization> {
    /// The agent with this id or, among those that have not ended, with this name.
    async fn agent_here(&mut self, agent: &Ref<AgentId>) -> Result<Agent> {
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
        Ok(Agent {
            agent: Named {
                id: AgentId::from_uuid(row.try_get("id")?),
                name: row.try_get("name")?,
            },
            role: role_in(&row, "role")?,
            ended_at: row.try_get("ended_at")?,
            keys: Vec::new(),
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
                self.person_here(id).await?;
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
            let mut ended = Vec::with_capacity(keys.len());
            for (key, agent, _) in keys {
                if tx.mark_key_ended(key, now).await? {
                    let event = Event::KeyEnded { agent, key };
                    tx.record(by.actor(), &event).await?;
                    ended.push(key);
                }
            }
            Ok((tx, ended, Ended::no_access()))
        })
        .await
    }

    async fn agent(&self, by: &Acting, agent: &Ref<AgentId>, now: OffsetDateTime) -> Result<Agent> {
        self.read(by, |mut tx| async move {
            let agent = tx.agent_here(agent).await?;
            let keys = tx.keys_from(agent.agent.id, now).await?;
            let keys = tx.keys_by_id(&each(&keys, |(id, ..)| *id)).await?;
            Ok((tx, Agent { keys, ..agent }))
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
            let agent = tx.agent_here(agent).await?;
            let keys = tx.keys_from(agent.agent.id, now).await?;
            let above = keys.iter().any(|(_, _, role)| !own.reaches(*role));
            if above || !own.reaches(agent.role) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            // As they are before they end, for whoever wants to know what it was.
            let ids = each(&keys, |(id, ..)| *id);
            let were = tx.keys_by_id(&ids).await?;
            for (key, of, _) in keys {
                tx.mark_key_ended(key, now).await?;
                // The agent's own go without a word of their own.
                if of.id != agent.agent.id {
                    let event = Event::KeyEnded { agent: of, key };
                    tx.record(by.actor(), &event).await?;
                }
            }
            if agent.ended_at.is_none() {
                sqlx::query(
                    "UPDATE agents SET ended_at = $3
                    WHERE organization_id = $1 AND id = $2 AND ended_at IS NULL",
                )
                .bind(tx.organization())
                .bind(agent.agent.id.as_uuid())
                .bind(now)
                .execute(tx.connection())
                .await?;
                let event = Event::AgentEnded {
                    agent: agent.agent.clone(),
                };
                tx.record(by.actor(), &event).await?;
            }
            let ended = Agent {
                ended_at: Some(agent.ended_at.unwrap_or(now)),
                keys: were,
                ..agent
            };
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
                let approval = tx.approval(id, now).await?;
                return Ok((tx, approval));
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
                    request, request_hash, created_at, expires_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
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
            .execute(tx.connection())
            .await?;
            tx.keep_plan(&new.asked, expires_at).await?;
            let event = Event::ApprovalAsked {
                approval: new.id,
                what: kind(&new.asked).to_owned(),
            };
            tx.record(by.actor(), &event).await?;
            let approval = tx.approval(new.id, now).await?;
            Ok((tx, approval))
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
            .bind(rows_of(page))
            .fetch_all(tx.connection())
            .await?;
            let approvals = listed(rows, page.limit, read_approval)?;
            Ok((tx, approvals))
        })
        .await
    }

    async fn approval(&self, by: &Acting, id: ApprovalId, now: OffsetDateTime) -> Result<Approval> {
        self.read(by, |mut tx| async move {
            let approval = tx.approval(id, now).await?;
            Ok((tx, approval))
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

    async fn outdate(&self, by: &Acting, id: ApprovalId) -> Result<()> {
        self.read(by, |mut tx| async move {
            sqlx::query(
                "UPDATE approvals SET outdated_at = now(), request = NULL
                WHERE organization_id = $1 AND id = $2 AND answered_at IS NULL
                    AND outdated_at IS NULL",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn refuse(&self, by: &Acting, id: ApprovalId, now: OffsetDateTime) -> Result<Approval> {
        let now = now.truncate_to_microsecond();
        self.take_away(by, Permission::Read, |mut tx, own| async move {
            let waits = tx.approval_that_waits(id, now).await?;
            // Whoever the key goes back to may always take back what it asked for.
            let is_own = |word: &Named<MembershipId>| by.actor() == Actor::Person(word.id);
            if !own.reaches(waits.asked.needs) && !waits.on_word_of.as_ref().is_some_and(is_own) {
                return Err(NotAllowed::Permission.into());
            }
            tx.mark_answered(id, by.actor(), false, now).await?;
            tx.word.approval = Some(id);
            let event = Event::ApprovalAnswered {
                approval: id,
                approved: false,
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
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests;
