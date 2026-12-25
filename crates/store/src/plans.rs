//! Plans, and which file sets what (ticket 16).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use hallkeep_core::{
    AccessId, Acting, Actor, AppId, AppRole, AppThere, Applied, Event, FrontCheck, FrontCheckThere,
    GrantThere, Group, GroupId, GroupThere, Holder, KeyId, KeyLowered, MOST_PLANS, Mark,
    MembershipId, Mention, Named, NotAllowed, OrganizationId, OwnApp, PLAN_LASTS, Permission,
    PersonThere, Plan, PlanFailure, PlanId, Plans, Pointed, Ref, RoleId, Setup, Step, Tells, Thing,
    Through, Wanted, work_out,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::error::{Error, Result};
use crate::manage::{ByPlan, app_named, group_named, id_and_name, missing};
use crate::organization::known_by_id;
use crate::scope::{InOrganization, Tx};

impl Plans for Store {
    async fn setup(&self, by: &Acting) -> Result<Setup> {
        self.read_one_moment(by, |mut tx| async move {
            let setup = tx.setup().await?;
            Ok((tx, setup))
        })
        .await
    }

    async fn make_plan(&self, by: &Acting, wanted: &Wanted, now: OffsetDateTime) -> Result<Plan> {
        // As Postgres keeps it, so that the plan says the same whenever it is asked for.
        let now = now.truncate_to_microsecond();
        // Nothing is held while this is worked out, so nobody waits for a plan that is only made.
        let was = self.setup(by).await?;
        let planned = work_out(&was, wanted, now).map_err(PlanFailure::Misfits)?;
        let plan = Plan {
            id: PlanId::new(),
            file: wanted.file.clone(),
            tells: planned.tells,
            created_at: now,
            expires_at: now + PLAN_LASTS,
            applied_at: None,
        };
        let (plan_ref, seen) = (&plan, &planned.seen);
        self.read(by, |mut tx| async move {
            tx.save_plan(by, plan_ref, wanted, seen).await?;
            Ok((tx, ()))
        })
        .await?;
        Ok(plan)
    }

    async fn plan(&self, by: &Acting, plan: PlanId, now: OffsetDateTime) -> Result<Plan> {
        self.read(by, |mut tx| async move {
            let plan = tx.plan(plan, now).await?;
            Ok((tx, plan))
        })
        .await
    }

    async fn apply_plan(&self, by: &Acting, id: PlanId, now: OffsetDateTime) -> Result<Applied> {
        let now = now.truncate_to_microsecond();
        let plan = self.plan(by, id, now).await?;
        let permission = Permission::ChangeOrganization;
        let takes_away = plan.tells.takes_away;
        let keys = self.do_plan(by, permission, takes_away, |mut tx, judged| async move {
            let (wanted, seen, tells) = tx.plan_to_apply(id, now).await?;
            let was = tx.setup().await?;
            let planned = match work_out(&was, &wanted, now) {
                Ok(planned) => planned,
                Err(faults) => {
                    let places: BTreeSet<_> = faults.into_iter().map(|fault| fault.at).collect();
                    return Err(PlanFailure::Changed(places.into_iter().collect()).into());
                }
            };
            let is = tx.digests(&planned.seen).await?;
            let differs = |at: &&String| seen.get(*at) != is.get(*at);
            let names: BTreeSet<_> = seen.keys().chain(is.keys()).filter(differs).collect();
            if !names.is_empty() || planned.tells != tells {
                let names = names.into_iter().cloned().collect();
                return Err(PlanFailure::Changed(names).into());
            }
            tx.word.plan = Some(id);
            tx.expects_many_rows().await?;
            let marks = planned.marks;
            let mut work = Work::new(by, &judged, &was, now);
            for step in tx.own_role_last(by, planned.steps).await? {
                tx = work.step(tx, step).await?;
            }
            tx.save_marks(&wanted, &marks).await?;
            let event = Event::PlanApplied {
                plan: id,
                file: wanted.file,
            };
            tx.record(by.actor(), &event).await?;
            tx.plan_applied(id, now).await?;
            Ok((tx, work.keys))
        });
        let keys = keys.await?;
        let plan = Plan {
            applied_at: Some(now),
            ..plan
        };
        Ok(Applied { plan, keys })
    }

    async fn set_by(&self, by: &Acting, what: &Pointed) -> Result<Option<String>> {
        // Asked before each change, also before one that keeps somebody out, so no list is waited for.
        self.about_caller(by, |mut tx| async move {
            let file = tx.set_by(what).await?;
            Ok((tx, file))
        })
        .await
    }
}

/// The plan's steps, each done as the same change by itself is, and written down as that.
struct Work<'a> {
    by: &'a Acting,
    judged: &'a ByPlan,
    was: &'a Setup,
    now: OffsetDateTime,
    /// What everything is called by now, for the log.
    apps: HashMap<AppId, Mention<AppId>>,
    groups: HashMap<GroupId, Mention<GroupId>>,
    roles: HashMap<RoleId, String>,
    keys: Vec<KeyLowered>,
}

impl<'a> Work<'a> {
    fn new(by: &'a Acting, judged: &'a ByPlan, was: &'a Setup, now: OffsetDateTime) -> Self {
        let apps = was.apps.iter();
        let groups = was.groups.iter();
        let roles = was.apps.values().flat_map(|there| there.roles.values());
        Self {
            by,
            judged,
            was,
            now,
            apps: apps.map(|(id, one)| (*id, one.row.name.clone())).collect(),
            groups: groups
                .map(|(id, one)| (*id, group_named(&one.group)))
                .collect(),
            roles: roles.map(|role| (role.id, role.name.clone())).collect(),
            keys: Vec::new(),
        }
    }

    fn app(&self, id: AppId) -> Result<Mention<AppId>> {
        self.apps.get(&id).cloned().ok_or(missing(Thing::App))
    }

    fn group(&self, id: GroupId) -> Result<Mention<GroupId>> {
        self.groups.get(&id).cloned().ok_or(missing(Thing::Group))
    }

    fn person(&self, id: MembershipId) -> Result<Named<MembershipId>> {
        let person = self.was.people.get(&id).ok_or(missing(Thing::Person))?;
        let name = person.name.clone();
        Ok(Named { id, name })
    }

    fn holder(
        &self,
        to: &Holder<MembershipId, GroupId>,
    ) -> Result<Holder<Named<MembershipId>, Mention<GroupId>>> {
        Ok(match to {
            Holder::Person(id) => Holder::Person(self.person(*id)?),
            Holder::Group(id) => Holder::Group(self.group(*id)?),
        })
    }

    async fn step(&mut self, tx: Tx<InOrganization>, step: Step) -> Result<Tx<InOrganization>> {
        if !self.judged.role().may(step.needs()) {
            return Err(NotAllowed::Permission.into());
        }
        // A plan that said that it takes nothing away is not in the line of those that do, and whatever
        // takes something away is refused there.
        match self.judged.taking() {
            Some(_) => self.taking(tx, step).await,
            None => self.changing(tx, step).await,
        }
    }

    async fn taking(
        &mut self,
        mut tx: Tx<InOrganization>,
        step: Step,
    ) -> Result<Tx<InOrganization>> {
        let Some(taking) = self.judged.taking() else {
            return Err(PlanFailure::Changed(Vec::new()).into());
        };
        let (by, now) = (self.by, self.now);
        match step {
            Step::RemoveApp(id) => {
                tx.remove_app(taking, by, &Ref::Id(id), None).await?;
            }
            Step::EndFrontCheck(id) => {
                tx.end_front_check(taking, by, &Ref::Id(id), None).await?;
            }
            Step::NewSecret(id, hash) => {
                tx.new_app_secret(taking, by, &Ref::Id(id), None, &hash)
                    .await?;
            }
            Step::NewProxyKey(id, hash) => {
                tx.new_proxy_key(taking, by, &Ref::Id(id), None, &hash)
                    .await?;
            }
            Step::ChangeApp(id, change) => {
                let app = Ref::Id(id);
                let app = tx.change_app(Some(taking), by, &app, None, &change, now);
                self.apps.insert(id, app_named(&app.await?));
            }
            Step::ChangeFrontCheck(id, change) => {
                tx.change_front_check(Some(taking), by, &Ref::Id(id), None, &change)
                    .await?;
            }
            Step::TakeAccess(app, ids) => {
                let there = self.was.apps.get(&app).ok_or(missing(Thing::App))?;
                let app = self.app(app)?;
                let mut events = Vec::with_capacity(ids.len());
                for id in &ids {
                    let grant = there.grants.get(id).ok_or(missing(Thing::Access))?;
                    events.push(Event::AccessTaken {
                        app: app.clone(),
                        from: self.holder(&grant.to)?,
                        role: grant.role.and_then(|role| self.roles.get(&role).cloned()),
                    });
                }
                tx.take_grants(taking, &ids).await?;
                tx.record_all(by.actor(), &events).await?;
            }
            Step::TakeMembers(id, people) => {
                let group = self.group(id)?;
                let mut events = Vec::with_capacity(people.len());
                for person in &people {
                    events.push(Event::GroupMemberRemoved {
                        group: group.clone(),
                        member: self.person(*person)?,
                    });
                }
                tx.take_members(taking, id, &people).await?;
                tx.record_all(by.actor(), &events).await?;
            }
            Step::RemoveAppRole(app, role) => {
                let app = self.app(app)?;
                let role = tx.app_role(app.id, &Ref::Id(role)).await?;
                tx.remove_app_role(taking, by, app, &role).await?;
            }
            Step::RemoveGroup(id) => {
                let group = self.group(id)?;
                if !tx.remove_group(id).await? {
                    return Err(missing(Thing::Group));
                }
                tx.record(by.actor(), &Event::GroupRemoved { group })
                    .await?;
            }
            Step::TakeRole(person, role) => {
                let keys = tx.take_role(taking, by, person, role).await?;
                // A key is told of once, as it is in the end.
                self.keys
                    .retain(|was| keys.iter().all(|key| key.id != was.id));
                self.keys.extend(keys);
            }
            Step::ChangeRules(change) => {
                let (changed, _) = tx.change_rules(taking, by, None, &change, now).await?;
                tx = changed;
            }
            other => tx = self.changing(tx, other).await?,
        }
        Ok(tx)
    }

    async fn changing(
        &mut self,
        mut tx: Tx<InOrganization>,
        step: Step,
    ) -> Result<Tx<InOrganization>> {
        let (by, now) = (self.by, self.now);
        match step {
            Step::ChangeSettings(change) => {
                tx.change_settings(self.judged, by, None, &change).await?;
            }
            // Each of these is changed or removed further on, and the log says it there.
            Step::FreeOutsideIds(groups) => tx.free_outside_ids(&groups).await?,
            Step::AddGroup(id, new) => {
                let group = tx.create_group(id, &new).await?;
                self.groups.insert(id, group_named(&group));
                let group = group_named(&group);
                tx.record(by.actor(), &Event::GroupAdded { group }).await?;
            }
            Step::ChangeGroup(id, change) => {
                // As it was before the plan, or the log would not say which outside id it had.
                let was = self.was.groups.get(&id).ok_or(missing(Thing::Group))?;
                tx.change_group(by, &was.group, &change).await?;
                let (becomes, _) = was.group.changed(&change);
                self.groups.insert(id, group_named(&becomes));
            }
            Step::AddApp(id, new) => {
                let app = tx.add_app(by, id, &new).await?;
                self.apps.insert(id, app_named(&app));
            }
            Step::ChangeApp(id, change) => {
                let app = Ref::Id(id);
                let app = tx.change_app(None, by, &app, None, &change, now);
                self.apps.insert(id, app_named(&app.await?));
            }
            Step::AddAppRole(app, id, new) => {
                tx.add_app_role(by, self.app(app)?, id, &new).await?;
                self.roles.insert(id, new.name);
            }
            Step::ChangeAppRole(app, id, change) => {
                let app = self.app(app)?;
                let was = tx.app_role(app.id, &Ref::Id(id)).await?;
                tx.change_app_role(by, app, &was, &change).await?;
                self.roles.insert(id, was.changed(&change).0.name);
            }
            Step::ChangeFrontCheck(id, change) => {
                tx.change_front_check(None, by, &Ref::Id(id), None, &change)
                    .await?;
            }
            Step::AddFrontCheck(id, new) => {
                tx.add_front_check(by, &Ref::Id(id), None, &new).await?;
            }
            Step::AddMembers(id, people) => {
                let group = self.group(id)?;
                let mut events = Vec::with_capacity(people.len());
                for person in &people {
                    events.push(Event::GroupMemberAdded {
                        group: group.clone(),
                        member: self.person(*person)?,
                    });
                }
                tx.add_members(id, &people).await?;
                tx.record_all(by.actor(), &events).await?;
            }
            Step::GiveAccess(id, grants) => {
                let app = self.app(id)?;
                let mut events = Vec::with_capacity(grants.len());
                for (_, grant) in &grants {
                    events.push(Event::AccessGiven {
                        app: app.clone(),
                        to: self.holder(&grant.to)?,
                        role: grant.role.and_then(|role| self.roles.get(&role).cloned()),
                    });
                }
                tx.give_access(id, &grants).await?;
                tx.record_all(by.actor(), &events).await?;
            }
            Step::GiveRole(person, role) => tx.give_role(self.judged, by, person, role).await?,
            // Those that take something away, which `taking` does.
            Step::RemoveApp(_)
            | Step::EndFrontCheck(_)
            | Step::NewSecret(..)
            | Step::NewProxyKey(..)
            | Step::TakeAccess(..)
            | Step::TakeMembers(..)
            | Step::RemoveAppRole(..)
            | Step::RemoveGroup(_)
            | Step::TakeRole(..)
            | Step::ChangeRules(_) => return Err(PlanFailure::Changed(Vec::new()).into()),
        }
        Ok(tx)
    }
}

/// Many rows of what is otherwise done one by one.
impl Tx<InOrganization> {
    async fn free_outside_ids(&mut self, groups: &[GroupId]) -> Result<()> {
        let groups: Vec<_> = groups.iter().map(|id| id.as_uuid()).collect();
        sqlx::query(
            "UPDATE groups SET external_id = NULL WHERE organization_id = $1 AND id = ANY($2)",
        )
        .bind(self.organization())
        .bind(groups)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn add_members(&mut self, group: GroupId, people: &[MembershipId]) -> Result<()> {
        let people: Vec<_> = people.iter().map(|id| id.as_uuid()).collect();
        sqlx::query(
            "INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT $1, $2, unnest($3::uuid[])",
        )
        .bind(self.organization())
        .bind(group.as_uuid())
        .bind(people)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn take_members(
        &mut self,
        _: &crate::manage::TakingAway,
        group: GroupId,
        people: &[MembershipId],
    ) -> Result<()> {
        let people: Vec<_> = people.iter().map(|id| id.as_uuid()).collect();
        sqlx::query(
            "DELETE FROM group_members
            WHERE organization_id = $1 AND group_id = $2 AND membership_id = ANY($3)",
        )
        .bind(self.organization())
        .bind(group.as_uuid())
        .bind(people)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn give_access(&mut self, app: AppId, grants: &[(AccessId, GrantThere)]) -> Result<()> {
        let ids: Vec<_> = grants.iter().map(|(id, _)| id.as_uuid()).collect();
        let to = grants.iter().map(|(_, grant)| match grant.to {
            Holder::Person(id) => (Some(id.as_uuid()), None),
            Holder::Group(id) => (None, Some(id.as_uuid())),
        });
        let (people, groups): (Vec<Option<Uuid>>, Vec<Option<Uuid>>) = to.unzip();
        let roles = grants.iter().map(|(_, grant)| grant.role);
        let roles: Vec<Option<Uuid>> = roles.map(|role| role.map(RoleId::as_uuid)).collect();
        sqlx::query(
            "INSERT INTO access (organization_id, app_id, id, membership_id, group_id, role_id)
            SELECT $1, $2, a.* FROM unnest($3::uuid[], $4::uuid[], $5::uuid[], $6::uuid[]) AS a",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(ids)
        .bind(people)
        .bind(groups)
        .bind(roles)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn take_grants(
        &mut self,
        _: &crate::manage::TakingAway,
        grants: &[AccessId],
    ) -> Result<()> {
        let grants: Vec<_> = grants.iter().map(|id| id.as_uuid()).collect();
        sqlx::query("DELETE FROM access WHERE organization_id = $1 AND id = ANY($2)")
            .bind(self.organization())
            .bind(grants)
            .execute(self.connection())
            .await?;
        Ok(())
    }
}

/// The plans themselves.
impl Tx<InOrganization> {
    /// The hash of each, as they are kept: some of what a plan looked at is the hash of a secret.
    async fn digests(
        &mut self,
        seen: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>> {
        let (at, what): (Vec<&String>, Vec<&String>) = seen.iter().unzip();
        let Json(digests) = sqlx::query_scalar(
            "SELECT coalesce(jsonb_object_agg(at, encode(sha256(convert_to(what, 'UTF8')), 'hex')), '{}')
            FROM unnest($1::text[], $2::text[]) AS seen (at, what)",
        )
        .bind(at)
        .bind(what)
        .fetch_one(self.connection())
        .await?;
        Ok(digests)
    }

    async fn save_plan(
        &mut self,
        by: &Acting,
        plan: &Plan,
        wanted: &Wanted,
        seen: &BTreeMap<String, String>,
    ) -> Result<()> {
        let actor = match by.actor() {
            Actor::Person(id) => id.as_uuid(),
            Actor::Agent(id) => id.as_uuid(),
            Actor::Operator | Actor::System => Uuid::nil(),
        };
        let seen = self.digests(seen).await?;
        sqlx::query(
            "DELETE FROM plans WHERE organization_id = $1 AND actor_id = $2 AND id NOT IN (
                SELECT id FROM plans WHERE organization_id = $1 AND actor_id = $2
                ORDER BY id DESC LIMIT $3)",
        )
        .bind(self.organization())
        .bind(actor)
        .bind(MOST_PLANS - 1)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO plans (organization_id, actor_id, id, file, wanted, seen, changes,
                created_at, expires_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(self.organization())
        .bind(actor)
        .bind(plan.id.as_uuid())
        .bind(&plan.file)
        .bind(Json(wanted))
        .bind(Json(seen))
        .bind(Json(&plan.tells))
        .bind(plan.created_at)
        .bind(plan.expires_at)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Not found when its time is over, or when it is another organization's.
    async fn plan(&mut self, id: PlanId, now: OffsetDateTime) -> Result<Plan> {
        let row = sqlx::query(
            "SELECT file, changes, created_at, expires_at, used_at FROM plans
            WHERE organization_id = $1 AND id = $2 AND expires_at > $3",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(missing(Thing::Plan))?;
        let Json(tells) = row.try_get("changes")?;
        Ok(Plan {
            id,
            file: row.try_get("file")?,
            tells,
            created_at: row.try_get("created_at")?,
            expires_at: row.try_get("expires_at")?,
            applied_at: row.try_get("used_at")?,
        })
    }

    /// What it asks for, what it looked at, and what it says. Whoever comes after another who applied
    /// it sees that, because the changes of an organization are made one at a time.
    async fn plan_to_apply(
        &mut self,
        id: PlanId,
        now: OffsetDateTime,
    ) -> Result<(Wanted, BTreeMap<String, String>, Tells)> {
        let row = sqlx::query(
            "SELECT wanted, seen, changes, used_at FROM plans
            WHERE organization_id = $1 AND id = $2 AND expires_at > $3",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(missing(Thing::Plan))?;
        if let Some(applied) = row.try_get("used_at")? {
            return Err(PlanFailure::AlreadyApplied(applied).into());
        }
        let wanted: Option<Json<Wanted>> = row.try_get("wanted")?;
        let Json(wanted) = wanted.ok_or(missing(Thing::Plan))?;
        let (Json(seen), Json(tells)) = (row.try_get("seen")?, row.try_get("changes")?);
        Ok((wanted, seen, tells))
    }

    async fn plan_applied(&mut self, id: PlanId, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE plans SET used_at = $3, wanted = NULL WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Each time a role is taken it is looked at again who does that. So whoever takes a role from
    /// themselves, or a key from the one it goes back to, does that last.
    async fn own_role_last(&mut self, by: &Acting, steps: Vec<Step>) -> Result<Vec<Step>> {
        let own = match (by.actor(), by.through()) {
            (Actor::Person(id), _) => Some(id),
            (_, Through::Key(key)) => self.goes_back_to(key).await?,
            _ => None,
        };
        let is_own = |step: &Step| matches!(step, Step::TakeRole(from, _) if Some(*from) == own);
        let (last, mut steps): (Vec<_>, Vec<_>) = steps.into_iter().partition(is_own);
        steps.extend(last);
        Ok(steps)
    }

    async fn goes_back_to(&mut self, key: KeyId) -> Result<Option<MembershipId>> {
        let member: Option<Uuid> = sqlx::query_scalar(
            "SELECT coalesce(made_by_membership, goes_back_to) FROM keys
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(key.as_uuid())
        .fetch_optional(self.connection())
        .await?
        .flatten();
        Ok(member.map(MembershipId::from_uuid))
    }

    /// What this file sets from now on, and nothing else of what it set before.
    async fn save_marks(&mut self, wanted: &Wanted, marks: &BTreeSet<Mark>) -> Result<()> {
        let here = hallkeep_core::OrganizationId::from_uuid(self.organization());
        let (kinds, ids): (Vec<String>, Vec<Uuid>) =
            marks.iter().map(|mark| mark.stored(here)).unzip();
        sqlx::query(
            "DELETE FROM managed m WHERE m.organization_id = $1 AND m.file IN ($2, $3)
                AND NOT EXISTS (SELECT FROM unnest($4::text[], $5::uuid[]) AS mark (kind, id)
                    WHERE mark.kind = m.kind AND mark.id = m.object_id AND m.file = $2)",
        )
        .bind(self.organization())
        .bind(&wanted.file)
        .bind(&wanted.takes_over)
        .bind(&kinds)
        .bind(&ids)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO managed (organization_id, kind, object_id, file)
            SELECT $1, kind, id, $2 FROM unnest($3::text[], $4::uuid[]) AS mark (kind, id)
            ON CONFLICT (organization_id, kind, object_id) DO NOTHING",
        )
        .bind(self.organization())
        .bind(&wanted.file)
        .bind(&kinds)
        .bind(&ids)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn set_by(&mut self, what: &Pointed) -> Result<Option<String>> {
        let here = self.organization();
        let role;
        let (kinds, id, name): (&[&str], _, _) = match what {
            Pointed::Organization => (&["organization"], Some(here), None),
            Pointed::Rules => (&["rules"], Some(here), None),
            Pointed::Role(of) => {
                role = format!("role_{}", of.as_str());
                (&[&role], Some(here), None)
            }
            Pointed::Group(group) => {
                let (id, name) = id_and_name(group, GroupId::as_uuid);
                (&["group"], id, name)
            }
            Pointed::App(app) => {
                let (id, name) = id_and_name(app, AppId::as_uuid);
                (&["app", "opened_app"], id, name)
            }
            Pointed::FrontCheck(app) => {
                let (id, name) = id_and_name(app, AppId::as_uuid);
                (&["front_check"], id, name)
            }
            Pointed::AppOfAccess(access) => {
                let app: Option<Uuid> = sqlx::query_scalar(
                    "SELECT app_id FROM access WHERE organization_id = $1 AND id = $2",
                )
                .bind(here)
                .bind(access.as_uuid())
                .fetch_optional(self.connection())
                .await?;
                (&["app", "opened_app"], app, None)
            }
        };
        let kinds: Vec<&str> = kinds.to_vec();
        let found = sqlx::query_scalar(
            "SELECT m.file FROM managed m WHERE m.organization_id = $1 AND m.kind = ANY($2)
                AND m.object_id = coalesce($3,
                    CASE WHEN 'group' = ANY($2)
                        THEN (SELECT id FROM groups WHERE organization_id = $1 AND name = $4)
                        ELSE (SELECT id FROM apps WHERE organization_id = $1 AND name = $4) END)
            LIMIT 1",
        )
        .bind(here)
        .bind(kinds)
        .bind(id)
        .bind(name)
        .fetch_optional(self.connection())
        .await?;
        Ok(found)
    }
}

/// All that a file can set.
impl Tx<InOrganization> {
    /// Postgres checks each new row against the tables it names, in the way it chose when they were
    /// small, and it does not choose again before the end. In a new organization that was reading all of
    /// the log for each entry, and a first plan took longer than any may.
    async fn expects_many_rows(&mut self) -> Result<()> {
        for asks in ["DISCARD PLANS", "SET LOCAL enable_seqscan = off"] {
            sqlx::query(asks).execute(self.connection()).await?;
        }
        Ok(())
    }

    async fn setup(&mut self) -> Result<Setup> {
        Ok(Setup {
            settings: self.settings(None).await?,
            rules: self.rules(None).await?.rules,
            people: self.people_there().await?,
            groups: self.groups_there().await?,
            apps: self.apps_there().await?,
            marks: self.marks().await?,
        })
    }

    async fn people_there(&mut self) -> Result<BTreeMap<MembershipId, PersonThere>> {
        let rows = sqlx::query(
            "SELECT m.id, m.name::text, m.address::text, coalesce(h.roles, '{}') AS roles
            FROM memberships m LEFT JOIN (
                SELECT h.membership_id, array_agg(r.key::text) AS roles
                FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = $1 GROUP BY h.membership_id
            ) h ON h.membership_id = m.id
            WHERE m.organization_id = $1 AND m.ended_at IS NULL",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| {
            let roles: Vec<String> = row.try_get("roles")?;
            let roles = roles.iter().map(|name| role(name));
            let person = PersonThere {
                name: row.try_get("name")?,
                address: row.try_get("address")?,
                roles: roles.collect::<Result<_, _>>()?,
            };
            Ok((MembershipId::from_uuid(row.try_get("id")?), person))
        };
        rows.iter().map(read).collect()
    }

    async fn groups_there(&mut self) -> Result<BTreeMap<GroupId, GroupThere>> {
        let rows = sqlx::query(
            "SELECT g.id, g.name::text, g.title::text, g.external_id, g.version, g.created_at,
                ARRAY(SELECT i.membership_id FROM group_members i
                    WHERE i.organization_id = g.organization_id AND i.group_id = g.id) AS members
            FROM groups g WHERE g.organization_id = $1",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| {
            let id = GroupId::from_uuid(row.try_get("id")?);
            let members: Vec<Uuid> = row.try_get("members")?;
            let group = Group {
                id,
                name: row.try_get("name")?,
                title: row.try_get("title")?,
                external_id: row.try_get("external_id")?,
                version: row.try_get("version")?,
                created_at: row.try_get("created_at")?,
            };
            let members = members.into_iter().map(MembershipId::from_uuid).collect();
            Ok((id, GroupThere { group, members }))
        };
        rows.iter().map(read).collect()
    }

    async fn apps_there(&mut self) -> Result<BTreeMap<AppId, AppThere>> {
        let own = self.every_app().await?.into_iter();
        let mut own: HashMap<_, _> = own.map(|app| (app.id, app)).collect();
        let rows = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text, a.disabled_at, a.organization_id AS owner,
                a.version, s.app_id IS NOT NULL AS open, s.owner_title::text, c.client_secret_hash,
                f.host, f.proxy_key_hash, f.proxy_networks, f.refuse_sent_headers,
                f.created_at AS checked_since
            FROM apps a
            LEFT JOIN app_organizations s ON s.app_id = a.id AND s.served_organization_id = $1
            LEFT JOIN oidc_connections c ON c.organization_id = $1 AND c.app_id = a.id
            LEFT JOIN front_checks f ON f.organization_id = $1 AND f.app_id = a.id
            WHERE a.organization_id = $1 OR s.app_id IS NOT NULL",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        let mut apps = BTreeMap::new();
        for row in &rows {
            let name = self.read_here(row)?;
            let id = name.name.id;
            let app = own.remove(&id);
            let owner_title: Option<String> = row.try_get("owner_title")?;
            let there = AppThere {
                owner_title: owner_title.filter(|_| app.is_none()),
                own: match app {
                    Some(app) => Some(OwnApp {
                        app,
                        secret: hash(row, "client_secret_hash")?,
                        front_check: front_check(row, &name.name)?,
                        open_to: Vec::new(),
                    }),
                    None => None,
                },
                row: name,
                roles: BTreeMap::new(),
                grants: BTreeMap::new(),
            };
            apps.insert(id, there);
        }
        // As the owner knows them, which is what each was called when it said yes.
        let rows = sqlx::query(
            "SELECT app_id, served_organization_id AS id, served_name::text AS name,
                served_title::text AS title
            FROM app_organizations
            WHERE organization_id = $1 AND served_organization_id <> $1
            ORDER BY served_title, served_organization_id",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        for row in &rows {
            let there = apps.get_mut(&AppId::from_uuid(row.try_get("app_id")?));
            let id = OrganizationId::from_uuid(row.try_get("id")?);
            let name: Option<String> = row.try_get("name")?;
            let called = match name.zip(row.try_get("title")?) {
                Some((name, title)) => Mention { id, name, title },
                None => known_by_id(id),
            };
            if let Some(own) = there.and_then(|there| there.own.as_mut()) {
                own.open_to.push(called);
            }
        }
        let ids: Vec<_> = apps.keys().map(|id| id.as_uuid()).collect();
        // A role in an app of another organization is that one's, and is given here with access.
        let rows = sqlx::query(
            "SELECT id, app_id, key::text AS name, title::text, version, created_at
            FROM roles WHERE app_id = ANY($1)",
        )
        .bind(ids)
        .fetch_all(self.connection())
        .await?;
        for row in &rows {
            let role = AppRole {
                id: RoleId::from_uuid(row.try_get("id")?),
                name: row.try_get("name")?,
                title: row.try_get("title")?,
                version: row.try_get("version")?,
                // Nothing is decided by how many have it.
                grants: 0,
                created_at: row.try_get("created_at")?,
            };
            if let Some(there) = apps.get_mut(&AppId::from_uuid(row.try_get("app_id")?)) {
                there.roles.insert(role.id, role);
            }
        }
        let rows = sqlx::query(
            "SELECT id, app_id, membership_id, group_id, role_id FROM access
            WHERE organization_id = $1",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        for row in &rows {
            let person: Option<Uuid> = row.try_get("membership_id")?;
            let group: Option<Uuid> = row.try_get("group_id")?;
            let to = match (person, group) {
                (Some(id), _) => Holder::Person(MembershipId::from_uuid(id)),
                (None, Some(id)) => Holder::Group(GroupId::from_uuid(id)),
                (None, None) => continue,
            };
            let role: Option<Uuid> = row.try_get("role_id")?;
            let grant = GrantThere {
                to,
                role: role.map(RoleId::from_uuid),
            };
            if let Some(there) = apps.get_mut(&AppId::from_uuid(row.try_get("app_id")?)) {
                let id = AccessId::from_uuid(row.try_get("id")?);
                there.grants.insert(id, grant);
            }
        }
        Ok(apps)
    }

    async fn marks(&mut self) -> Result<BTreeMap<Mark, String>> {
        let rows: Vec<(String, Uuid, String)> =
            sqlx::query_as("SELECT kind, object_id, file FROM managed WHERE organization_id = $1")
                .bind(self.organization())
                .fetch_all(self.connection())
                .await?;
        let marks = rows.into_iter();
        let marks = marks.filter_map(|(kind, id, file)| Some((Mark::read(&kind, id)?, file)));
        Ok(marks.collect())
    }
}

fn hash(row: &PgRow, column: &str) -> Result<Option<[u8; 32]>> {
    let hash: Option<Vec<u8>> = row.try_get(column)?;
    let hash = hash.map(<[u8; 32]>::try_from).transpose();
    hash.map_err(|_| Error::Refused {
        state: "decode".to_owned(),
    })
}

fn front_check(row: &PgRow, app: &Mention<AppId>) -> Result<Option<FrontCheckThere>> {
    let host: Option<String> = row.try_get("host")?;
    let Some((host, proxy_key)) = host.zip(hash(row, "proxy_key_hash")?) else {
        return Ok(None);
    };
    let check = FrontCheck {
        app: app.clone(),
        host,
        proxy_networks: row.try_get("proxy_networks")?,
        refuse_sent_headers: row.try_get("refuse_sent_headers")?,
        version: row.try_get("version")?,
        created_at: row.try_get("checked_since")?,
    };
    Ok(Some(FrontCheckThere { check, proxy_key }))
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests;
