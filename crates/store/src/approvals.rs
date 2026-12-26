//! What waits for a person's word, and the end of an agent (ticket 17).
//!
//! Every change in an organization is weighed here when all of it is done and nothing is saved yet
//! ([`Tx::weigh`]), by what it wrote in the log and by whom it left without access. So there is no way to
//! ask for a change, and no line in a plan, that comes past this.

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::{
    APPROVAL_LASTS, Acting, Actor, Agent, AgentId, AppId, Approval, ApprovalFailure,
    ApprovalFilter, ApprovalId, ApprovalState, Approvals, Asked, Did, Event, Failure, KeyId,
    KeysOf, Listed, MOST_NAMED, MOST_WAIT, MOST_WAIT_OF_AGENT, MembershipId, Named, NotAllowed,
    OrganizationId, Page, Permission, PersonId, Ref, Risk, Role, SIGNED_IN_LATELY, SessionId,
    Thing, Through, ToAsk, Yes, judge_key, signed_in_since,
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
        if waits.asked.seen != yes.seen {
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
        let (Actor::Person(own), Through::Session { person, session }) = (by.actor(), by.through())
        else {
            return Err(ApprovalFailure::ForPeople.into());
        };
        let now = OffsetDateTime::now_utc();
        let waits = self.approval_that_waits(id, now).await?;
        if !role.reaches(waits.asked.needs) {
            return Err(NotAllowed::AboveOwnRole.into());
        }
        // Otherwise a second person would be asked and the first could answer. Where there is no second
        // who could, the only owner is neither stuck nor asked by nobody: it is their word all the same,
        // with a sign-in from now, and the log says so.
        let is_own = waits.on_word_of.as_ref().is_some_and(|word| word.id == own);
        if is_own && self.has_another(own, waits.asked.needs).await? {
            return Err(ApprovalFailure::OwnAgent.into());
        }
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
        let since = found.and_then(|row| signed_in_since(&row, organization, &rules, now));
        Ok(since.is_some_and(|since| now - since < SIGNED_IN_LATELY))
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
    async fn who_lost(&mut self) -> Result<BTreeSet<MembershipId>> {
        let mut off = Vec::new();
        let mut lost = BTreeSet::new();
        for event in &self.watched.did.events {
            match event {
                Event::RoleTaken { from, .. } => drop(lost.insert(from.id)),
                Event::MembershipEnded { member, .. } => drop(lost.insert(member.id)),
                Event::AppChanged { app, .. } if event.takes_away() => off.push(app.id.as_uuid()),
                _ => {}
            }
        }
        let could = std::mem::take(&mut self.watched.could);
        if could.is_empty() {
            return Ok(lost);
        }
        let (apps, members): (Vec<Uuid>, Vec<Uuid>) = could.into_iter().unzip();
        let gone: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT c.member FROM unnest($2::uuid[], $3::uuid[]) AS c (app, member)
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
        lost.extend(gone.into_iter().map(MembershipId::from_uuid));
        Ok(lost)
    }

    /// From how many others something was taken within a day, by agents or by this person.
    async fn lost_lately(
        &mut self,
        by: Option<MembershipId>,
        but: &BTreeSet<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<usize> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT membership_id) FROM access_lost
            WHERE organization_id = $1 AND by_membership IS NOT DISTINCT FROM $2 AND expires_at > $3
                AND membership_id <> ALL($4)",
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
        lost: &BTreeSet<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO access_lost (organization_id, membership_id, by_membership, expires_at)
            SELECT $1, member, $3, $4 FROM unnest($2::uuid[]) AS member",
        )
        .bind(self.organization())
        .bind(ids(lost))
        .bind(by.map(MembershipId::as_uuid))
        .bind(now + REMEMBERED)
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
            did.lately = self.lost_lately(by, &lost, now).await?;
        }
        did.lose = lost;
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
                self.remember_lost(by, &did.lose, now).await?;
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
        let text = as_text(did)?;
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
        let plan = self.word.plan;
        let shown = did
            .events
            .iter()
            .filter(|event| plan.is_none() || event.risk().is_some());
        let mut elsewhere: Vec<Event> = Vec::new();
        for (_, event, _) in &did.elsewhere {
            if elsewhere.last() != Some(event) {
                elsewhere.push(event.clone());
            }
        }
        Ok(Asked {
            risks,
            plan,
            events: shown.cloned().collect(),
            elsewhere,
            lose: did.lose.len(),
            losers: losers.into_iter().map(|Json(loser)| loser).collect(),
            lately: did.lately,
            needs: did.needs(),
            seen: row.try_get("seen")?,
        })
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

/// All that a change does as text, which is the same when the same is done again. What it makes gets
/// another id each time, so here those are counted.
fn as_text(did: &Did) -> Result<String> {
    const LONG: usize = 36;
    let text = serde_json::to_string(&(&did.events, &did.elsewhere, &did.lose));
    let text = text.map_err(|_| Error::Refused {
        state: "encode".to_owned(),
    })?;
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
                p.expires_at <= $2 AS expired,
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
    let Json(asked) = row.try_get("change")?;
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

    /// The change that this key asked for in the same words, and that waits still.
    async fn same_that_waits(
        &mut self,
        key: KeyId,
        hash: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<ApprovalId>> {
        let found: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM approvals WHERE organization_id = $1 AND key_id = $2
                AND request_hash = $3 AND answered_at IS NULL AND expires_at > $4
            ORDER BY id DESC LIMIT 1",
        )
        .bind(self.organization())
        .bind(key.as_uuid())
        .bind(hash.as_slice())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        Ok(found.map(ApprovalId::from_uuid))
    }

    async fn too_many_wait(&mut self, agent: AgentId, now: OffsetDateTime) -> Result<bool> {
        let (all, of_agent): (i64, i64) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE agent_id = $2) FROM approvals
            WHERE organization_id = $1 AND answered_at IS NULL AND expires_at > $3",
        )
        .bind(self.organization())
        .bind(agent.as_uuid())
        .bind(now)
        .fetch_one(self.connection())
        .await?;
        Ok(of_agent >= i64::from(MOST_WAIT_OF_AGENT) || all >= i64::from(MOST_WAIT))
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

    async fn ask(&self, by: &Acting, new: &ToAsk, now: OffsetDateTime) -> Result<Approval> {
        let (agent, key) = agent_of(by)?;
        let now = now.truncate_to_microsecond();
        self.change(by, Permission::Read, |mut tx, _| async move {
            if let Some(id) = tx.same_that_waits(key, &new.request_hash, now).await? {
                tx.show(id, &new.asked).await?;
                let approval = tx.approval(id, now).await?;
                return Ok((tx, approval));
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
            if let Some(plan) = new.asked.plan {
                sqlx::query(
                    "UPDATE plans SET waits_until = $3 WHERE organization_id = $1 AND id = $2",
                )
                .bind(tx.organization())
                .bind(plan.as_uuid())
                .bind(expires_at)
                .execute(tx.connection())
                .await?;
            }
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
                AND (NOT $4 OR (p.answered_at IS NULL AND p.expires_at > $2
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
