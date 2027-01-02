//! Plans, and which file sets what (ticket 16).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem::{self, discriminant};
use std::time::Duration;

use hallkeep_core::{
    AccessId, Acting, Actor, AppId, ApprovalFailure, Effort, Event, Failure, GrantThere, GroupId,
    Holder, IdsMissing, KeyId, MOST_PLANS, Mark, MembershipId, Mention, Named, NamesThen,
    NewSamlKey, NotAllowed, OutsideLoginChange, OutsideLoginId, PLAN_LASTS, Permission, Plan,
    PlanFailure, PlanId, Planned, Plans, Pointed, Ref, Role, RoleId, SamlChange, SamlPlanned,
    SettingsChange, Setup, Step, Tells, Thing, Through, Wanted, work_out,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::Row;
use sqlx::types::Json;
use time::OffsetDateTime;
use tokio::task::spawn_blocking;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::{ByPlan, ForSecret, app_named, each, group_named, id_and_name, missing};
use crate::saml::{Becomes, InPlan, SamlShares};
use crate::scope::{InOrganization, ROWS_AT_ONCE, Tx};
use crate::tokens::{Ended, Gives};

mod setup;

/// The outside logins that these turn off. None where they make somebody an owner first, who may be the one that gets
/// in: only applying it can tell.
fn logins_going_off(steps: &[Step]) -> Vec<OutsideLoginId> {
    if steps
        .iter()
        .any(|step| matches!(step, Step::GiveRole(_, Role::Owner)))
    {
        return Vec::new();
    }
    let off = steps.iter().filter_map(|step| match step {
        Step::TurnOffOutsideLogin(id) => Some(*id),
        _ => None,
    });
    off.collect()
}

/// The outside logins that these change, with how.
fn logins_changed(steps: &[Step]) -> Vec<(OutsideLoginId, OutsideLoginChange)> {
    let changed = steps.iter().filter_map(|step| match step {
        Step::ChangeOutsideLogin(id, change) => Some((*id, change.as_ref().clone())),
        _ => None,
    });
    changed.collect()
}

impl Plans for Store {
    async fn setup(&self, by: &Acting) -> Result<Setup> {
        let rows = self.read_one_moment(by, |mut tx| async move {
            let rows = tx.setup_rows().await?;
            Ok((tx, rows))
        });
        let rows = rows.await?;
        apart(move || rows.read()).await
    }

    async fn make_plan(&self, by: &Acting, wanted: &Wanted, now: OffsetDateTime) -> Result<Plan> {
        // As Postgres keeps it, so that the plan says the same whenever it is asked for.
        let now = now.truncate_to_microsecond();
        // Nothing is held while this is worked out, so nobody waits for a plan that is only made.
        let read = self.read_one_moment(by, |mut tx| async move {
            let rows = tx.setup_rows().await?;
            let names = tx.names_in(&wanted.file).await?;
            Ok((tx, (rows, names)))
        });
        let (rows, names) = read.await?;
        let asked = wanted.clone();
        let (mut effort, _waits) = Effort::within(WORKS_LONGEST);
        let made = apart(move || {
            let mut planned = work_out(&rows.read()?, &asked, now, &mut effort)?;
            planned.tells.names = match &names {
                None => NamesThen::New,
                Some(names) if *names == planned.named => NamesThen::Same,
                Some(_) => NamesThen::Others,
            };
            let to_count = (planned.to_count(), planned.say_again());
            let get_secrets = planned.get_secrets;
            let logins = (
                logins_going_off(&planned.steps),
                logins_changed(&planned.steps),
            );
            // Those who are named beside them.
            let mut named = planned.named;
            named.retain(|one| !names.as_ref().is_some_and(|names| names.contains(one)));
            let plan = Plan {
                id: PlanId::new(),
                file: asked.file.clone(),
                once: asked.once,
                tells: planned.tells,
                created_at: now,
                expires_at: now + PLAN_LASTS,
                applied_at: None,
            };
            let (asked, tells) = (json(&asked)?, json(&plan.tells)?);
            Ok((
                (plan, planned.seen, named, asked, tells),
                to_count,
                get_secrets,
                logins,
            ))
        });
        let ((mut plan, seen, named, saved, mut tells), to_count, get_secrets, logins) =
            made.await?;
        // Whoever may turn one off hears it now and not only once it is applied. To others it would tell what an owner
        // has to sign in with.
        let (go_off, changed) = &logins;
        let is_any = !go_off.is_empty() || !changed.is_empty();
        if is_any && by.may(Permission::ChangeOrganization) {
            self.read(by, |mut tx| async move {
                for (login, change) in changed {
                    tx.may_be_changed_by_file(*login, change).await?;
                }
                if !go_off.is_empty() {
                    tx.leaves_an_owner(by, go_off, now).await?;
                }
                Ok((tx, ()))
            })
            .await?;
        }
        let then = &plan.tells;
        let is_new = !then.with_secret.is_empty() || !then.without_secret.is_empty();
        if !to_count.0.is_empty() || !get_secrets.is_empty() || is_new {
            let ((changes, say_again), get_secrets) = (&to_count, &get_secrets);
            let asked = self.read(by, |mut tx| async move {
                let some_came = is_new && tx.some_came().await?;
                let mut ids_missing = Vec::new();
                for (id, after) in get_secrets {
                    let app = tx.app(&Ref::Id(*id)).await?;
                    let asked = ForSecret {
                        without_ids: wanted.without_ids,
                        after: Some(after),
                        now,
                    };
                    let ids = tx.ids_for_a_secret(&app, &asked).await?;
                    ids_missing.extend(ids.map(|ids| (app.name.clone(), ids)));
                }
                let saml = match changes.is_empty() {
                    true => then.saml.clone(),
                    false => {
                        let told = then.saml.clone();
                        tx.count_saml(changes, say_again, told).await?
                    }
                };
                Ok((tx, (saml, some_came, ids_missing)))
            });
            let (saml, some_came, ids_missing) = asked.await?;
            plan.tells = Tells {
                saml,
                some_came,
                ids_missing,
                ..plan.tells
            };
            (plan, tells) = apart(move || {
                let tells = json(&plan.tells)?;
                Ok((plan, tells))
            })
            .await?;
        }
        let (plan, seen, named, saved, tells) = (&plan, &seen, &named, &saved, &tells);
        let is_a_files = !wanted.once;
        self.read(by, |mut tx| async move {
            tx.save_plan(by, plan, saved, tells, seen).await?;
            if is_a_files {
                tx.save_planned(&plan.file, named, now).await?;
            }
            // The file says nothing any more that is not so, and neither does what waits of it.
            if is_a_files && plan.tells.changes.is_empty() && matches!(by.actor(), Actor::Agent(_))
            {
                tx.drop_older_plans(plan.id).await?;
            }
            Ok((tx, ()))
        })
        .await?;
        Ok(plan.clone())
    }

    async fn plan(&self, by: &Acting, plan: PlanId, now: OffsetDateTime) -> Result<Plan> {
        let saved = self.read(by, |mut tx| async move {
            let saved = tx.plan(plan, now).await?;
            Ok((tx, saved))
        });
        let (plan, tells) = saved.await?;
        let mut tells: Tells = apart(move || read_json(&tells)).await?;
        if plan.applied_at.is_some() && !tells.without_proxy_key.is_empty() {
            let known = self.read(by, |mut tx| async move {
                let known = tx.proxy_keys_since(plan.id).await?;
                Ok((tx, known))
            });
            let known = known.await?;
            tells.without_proxy_key.retain(|name| !known.contains(name));
        }
        Ok(Plan { tells, ..plan })
    }

    async fn apply_plan(&self, by: &Acting, id: PlanId, now: OffsetDateTime) -> Result<Plan> {
        self.apply_or_try(by, id, None, now, false).await
    }

    async fn apply_plan_with_key(
        &self,
        by: &Acting,
        id: PlanId,
        key: &NewSamlKey,
        now: OffsetDateTime,
    ) -> Result<Plan> {
        self.apply_or_try(by, id, Some(key), now, false).await
    }

    async fn would_wait(
        &self,
        by: &Acting,
        id: PlanId,
        now: OffsetDateTime,
    ) -> Result<Option<Role>> {
        match self.apply_or_try(by, id, None, now, true).await {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => {
                Ok(Some(asked.needs))
            }
            Err(Error::Refused { state }) if state == UNDONE => Ok(None),
            Err(Error::NotAllowed(_) | Error::Management(_)) => Ok(None),
            Err(error) => Err(error),
            Ok(_) => Ok(None),
        }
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

/// What a plan that is only tried ends with once it was done and judged, so that nothing of it is saved.
const UNDONE: &str = "undone";

impl Store {
    /// Whether nothing of the file is left to do as things are now, whoever did it and whatever was undone since.
    /// It is worked out again, as when it is applied. Not so either when the file fits no more, is not kept,
    /// or has become too much to work out.
    pub(crate) async fn leaves_nothing(
        &self,
        by: &Acting,
        plan: PlanId,
        longest: Duration,
    ) -> Result<bool> {
        let read = self.read_one_moment(by, |mut tx| async move {
            let wanted = tx.wanted(plan).await?;
            let rows = match wanted {
                Some(_) => Some(tx.setup_rows().await?),
                None => None,
            };
            Ok((tx, wanted.zip(rows)))
        });
        let Some(((wanted, then), rows)) = read.await? else {
            return Ok(false);
        };
        let (mut effort, _waits) = Effort::within(longest);
        let work = move || {
            let (was, wanted, then) = (rows.read()?, read_json(&wanted)?, read_json(&then)?);
            let now = OffsetDateTime::now_utc();
            match work_out(&was, &wanted, now, &mut effort) {
                Ok(planned) => is_done(&was, &wanted, &then, &planned.tells, now, &mut effort),
                // Nobody knows, and it can be tried again. What is too much at any time is not.
                Err(PlanFailure::TooMuch) if effort.ran_out_of_time() => {
                    Err(PlanFailure::TooLong.into())
                }
                Err(_) => Ok(false),
            }
        };
        apart(work).await
    }

    async fn apply_or_try(
        &self,
        by: &Acting,
        id: PlanId,
        key: Option<&NewSamlKey>,
        now: OffsetDateTime,
        only_tried: bool,
    ) -> Result<Plan> {
        let now = now.truncate_to_microsecond();
        let plan = self.plan(by, id, now).await?;
        let permission = Permission::ChangeOrganization;
        let takes_away = plan.tells.takes_away;
        let work = |mut tx: Tx<InOrganization>, judged: ByPlan| async move {
            let saved = tx.plan_to_apply(id, now).await?;
            let rows = tx.setup_rows().await?;
            let (mut effort, _waits) = Effort::within(WORKS_LONGEST);
            // The organization is held meanwhile, so this has an end of its own.
            let again = apart(move || {
                let (was, wanted) = (rows.read()?, read_json(&saved.wanted)?);
                let (seen, tells) = (read_json(&saved.seen)?, read_json(&saved.tells)?);
                match work_out(&was, &wanted, now, &mut effort) {
                    Ok(planned) => {
                        let done =
                            is_done(&was, &wanted, &tells, &planned.tells, now, &mut effort)?;
                        Ok((was, wanted, planned, seen, tells, done))
                    }
                    Err(PlanFailure::Misfits(faults)) => {
                        let places = faults.first.into_iter().map(|fault| fault.at);
                        let places: BTreeSet<_> = places.collect();
                        Err(PlanFailure::Changed(places.into_iter().collect()).into())
                    }
                    Err(why) => Err(why.into()),
                }
            });
            let again: (Setup, Wanted, Planned, Seen, Tells, bool) = again.await?;
            let (was, wanted, mut planned, seen, tells, done) = again;
            // Whom the file named before changes nothing of what this does.
            planned.tells.names = tells.names;
            let (to_count, say_again) = (planned.to_count(), planned.say_again());
            planned.tells.counted_as(&tells);
            let is = tx.digests(&planned.seen).await?;
            let differs = |at: &&String| seen.get(*at) != is.get(*at);
            let names: BTreeSet<_> = seen.keys().chain(is.keys()).filter(differs).collect();
            if !names.is_empty()
                || planned.tells.clone().without_counts() != tells.clone().without_counts()
            {
                if tx.is_allowed() && done {
                    return Err(ApprovalFailure::DoneAlready.into());
                }
                let names = names.into_iter().cloned().collect();
                return Err(PlanFailure::Changed(names).into());
            }
            let saml = tx
                .count_saml(&to_count, &say_again, planned.tells.saml)
                .await?;
            // Before anything of these apps is held: whoever is on their way in holds this first.
            tx.hold_connecting(&planned.steps).await?;
            tx.word.plan = Some(id);
            tx.expects_many_rows().await?;
            let (marks, named, made) = (planned.marks, planned.named, planned.made);
            let mut work = Work::new(by, &judged, &was, now);
            work.without_ids = wanted.without_ids;
            work.get_secrets = planned.get_secrets;
            let steps = tx.own_role_last(by, planned.steps).await?;
            let first = steps.iter().position(takes_ways).unwrap_or(steps.len());
            let (before, after) = steps.split_at(first);
            for part in [before, after] {
                if part.first().is_some_and(takes_ways) {
                    tx.hold_ways(part).await?;
                }
                for run in part.chunk_by(|one, next| discriminant(one) == discriminant(next)) {
                    // On the heap, since it is as large as the largest of all steps, and stands on the stack under
                    // each of them.
                    tx = Box::pin(work.run(tx, run)).await?;
                }
            }
            work.tell_shared(&mut tx).await?;
            // Nothing is risked with it, so a plan that is only tried needs none.
            if tells.adds_saml() && !only_tried {
                tx.begin_saml(by, key.ok_or_else(|| broken("no key"))?, now)
                    .await?;
            }
            let file = if wanted.once {
                String::new()
            } else {
                tx.save_marks(&wanted, &marks).await?;
                tx.save_named(&wanted.file, &named).await?;
                if let Some(file) = &wanted.takes_over {
                    tx.forget_file(file).await?;
                }
                wanted.file
            };
            let event = Event::PlanApplied { plan: id, file };
            tx.record(by.actor(), &event).await?;
            if only_tried {
                tx.weigh().await?;
                return Err(broken(UNDONE));
            }
            let tells = Tells {
                made,
                saml,
                ids_missing: work.ids_missing,
                ..tells
            };
            tx.plan_applied(id, &tells, now).await?;
            Ok((tx, tells, Ended::all(work.ended)))
        };
        let mut tells = self.do_plan(by, permission, takes_away, &work).await;
        // The owner of an app can take from it what this one gave, after this one has looked. Whoever looks
        // again can say what is different.
        if matches!(tells, Err(Error::Reference)) {
            tells = self.do_plan(by, permission, takes_away, &work).await;
        }
        // One statement or all of them: unless the database was slow for a moment, another try would take
        // as long, and a part of it does not.
        if tells == Err(Error::TooLong) || tells == Err(PlanFailure::TooLong.into()) {
            return Err(plan.tells.took_too_long().into());
        }
        Ok(Plan {
            tells: tells?,
            applied_at: Some(now),
            ..plan
        })
    }
}

/// Whether nothing is left to do of a file of which a plan said `then`, and which comes to `planned` as
/// things are in `was`.
fn is_done(
    was: &Setup,
    wanted: &Wanted,
    then: &Tells,
    planned: &Tells,
    now: OffsetDateTime,
    effort: &mut Effort,
) -> Result<bool> {
    if !planned.is_nothing() {
        return Ok(false);
    }
    let Some(made) = wanted.as_made(then) else {
        return Ok(true);
    };
    match work_out(was, &made, now, effort) {
        Ok(planned) => Ok(planned.tells.is_nothing()),
        Err(PlanFailure::TooMuch) if effort.ran_out_of_time() => Err(PlanFailure::TooLong.into()),
        Err(_) => Ok(false),
    }
}

/// What a plan looked at, each by its place in the file: as it was, or the hash of that.
type Seen = BTreeMap<String, String>;

/// How long one file is worked on. While it is applied, everyone who changes something in the
/// organization waits for that.
pub(crate) const WORKS_LONGEST: Duration = Duration::from_secs(4);

/// How many ways in to apps one statement takes away. Each can end the sign-ins of someone to every app
/// there is, so a thousand at once ran into the limit on a statement, however often they were tried. What
/// limits them all together is how long a plan may take.
const WAYS_AT_ONCE: usize = 100;

/// How many bytes the plans of one person or agent take while they wait to be applied. The oldest make
/// room.
const ROOM_FOR_PLANS: i64 = 32 * 1024 * 1024;

/// Does something that keeps a processor busy, away from the threads that answer everyone's requests.
/// How many of these go on at once is for whoever calls to see to.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let done = spawn_blocking(work).await;
    done.unwrap_or_else(|_| Err(broken("panic")))
}

pub(crate) fn broken(state: &str) -> Error {
    Error::Refused {
        state: state.to_owned(),
    }
}

fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| broken("encode"))
}

fn read_json<T: DeserializeOwned>(text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|_| broken("decode"))
}

/// A plan as it was saved.
struct Saved {
    wanted: String,
    seen: String,
    tells: String,
}

/// What each of these steps holds, which are all of one kind.
macro_rules! of_kind {
    ($steps:expr, $kind:pat => $what:expr) => {{
        let mut all = Vec::with_capacity($steps.len());
        for step in $steps {
            if let $kind = step {
                all.push($what);
            }
        }
        all
    }};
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
    /// As [`Planned::get_secrets`] and [`Wanted::without_ids`].
    get_secrets: BTreeMap<AppId, Vec<MembershipId>>,
    without_ids: bool,
    /// As [`Tells::ids_missing`], but as it was when each got its secret.
    ids_missing: Vec<(String, IdsMissing)>,
    /// What each step that takes something away shows for the sign-ins to apps.
    ended: Vec<Ended>,
    /// The apps with SAML of which nobody was told yet who else has their id.
    shares: Vec<SamlShares>,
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
            get_secrets: BTreeMap::new(),
            without_ids: false,
            ids_missing: Vec::new(),
            ended: Vec::new(),
            shares: Vec::new(),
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

    /// Steps of one kind. What is new is made in few statements, and the rest one by one.
    async fn run(
        &mut self,
        mut tx: Tx<InOrganization>,
        steps: &[Step],
    ) -> Result<Tx<InOrganization>> {
        if !steps
            .iter()
            .all(|step| self.judged.role().may(step.needs()))
        {
            return Err(NotAllowed::Permission.into());
        }
        if !steps.first().is_some_and(may_share) {
            self.tell_shared(&mut tx).await?;
        }
        for some in steps.chunks(ROWS_AT_ONCE) {
            if !self.adding(&mut tx, some).await?
                && !self.taking_ways(&mut tx, some).await?
                && !self.removing_apps(&mut tx, some).await?
            {
                for step in some {
                    tx = self.step(tx, step.clone()).await?;
                }
            }
        }
        Ok(tx)
    }

    /// Once all apps have the ids that the plan gives them, whichever of them came first.
    async fn tell_shared(&mut self, tx: &mut Tx<InOrganization>) -> Result<()> {
        tx.tell_shared_ids(self.by, self.judged, mem::take(&mut self.shares))
            .await
    }

    /// False, and nothing is done, when these are of another kind.
    async fn adding(&mut self, tx: &mut Tx<InOrganization>, steps: &[Step]) -> Result<bool> {
        let by = self.by;
        match steps.first() {
            Some(Step::AddGroup(..)) => {
                let new = of_kind!(steps, Step::AddGroup(id, new) => (*id, new));
                tx.create_groups(&new).await?;
                for (id, new) in new {
                    let group = Mention {
                        id,
                        name: new.name.clone(),
                        title: new.title.clone(),
                    };
                    self.groups.insert(id, group.clone());
                    tx.record(by.actor(), &Event::GroupAdded { group }).await?;
                }
            }
            Some(Step::AddApp(..)) => {
                let new = of_kind!(steps, Step::AddApp(id, new) => (*id, new));
                tx.add_apps(by, &new).await?;
                for (id, new) in new {
                    let app = Mention {
                        id,
                        name: new.name.clone(),
                        title: new.title.clone(),
                    };
                    self.apps.insert(id, app);
                }
            }
            Some(Step::AddSamlApp(..)) => {
                for (id, new) in of_kind!(steps, Step::AddSamlApp(id, new) => (*id, new)) {
                    self.shares.push(tx.add_saml(by, id, new).await?);
                    let app = Mention {
                        id,
                        name: new.name.clone(),
                        title: new.title.clone(),
                    };
                    self.apps.insert(id, app);
                }
            }
            Some(Step::AddAppRole(..)) => {
                let new =
                    of_kind!(steps, Step::AddAppRole(app, id, new) => (self.app(*app)?, *id, new));
                tx.add_app_roles(by, &new).await?;
                let names = new.into_iter().map(|(_, id, new)| (id, new.name.clone()));
                self.roles.extend(names);
            }
            Some(Step::AddFrontCheck(..)) => {
                let new = of_kind!(steps, Step::AddFrontCheck(id, new) => (self.app(*id)?, new));
                tx.add_front_checks(by, &new).await?;
            }
            Some(Step::AddMembers(..)) => {
                let new = of_kind!(steps, Step::AddMembers(id, people) => (*id, people));
                let one = |(group, people): (GroupId, &Vec<MembershipId>)| {
                    let people = people.clone();
                    people.into_iter().map(move |person| (group, person))
                };
                let new: Vec<_> = new.into_iter().flat_map(one).collect();
                for some in new.chunks(ROWS_AT_ONCE) {
                    tx.add_members(some).await?;
                }
                for (group, person) in new {
                    let event = Event::GroupMemberAdded {
                        group: self.group(group)?,
                        member: self.person(person)?,
                    };
                    tx.record(by.actor(), &event).await?;
                }
            }
            Some(Step::GiveAccess(..)) => {
                let new = of_kind!(steps, Step::GiveAccess(id, grants) => (*id, grants));
                let one = |(app, grants): (AppId, &Vec<(AccessId, GrantThere)>)| {
                    let grants = grants.clone();
                    grants.into_iter().map(move |(id, grant)| (app, id, grant))
                };
                let new: Vec<_> = new.into_iter().flat_map(one).collect();
                for some in new.chunks(ROWS_AT_ONCE) {
                    tx.give_access(some).await?;
                }
                for (app, _, grant) in new {
                    let event = Event::AccessGiven {
                        app: self.app(app)?,
                        to: self.holder(&grant.to)?,
                        role: grant.role.and_then(|role| self.roles.get(&role).cloned()),
                        by_app: None,
                    };
                    tx.record(by.actor(), &event).await?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// What gives access to apps: grants, places in groups, and groups. False, and nothing is done, when
    /// these are of another kind.
    async fn taking_ways(&mut self, tx: &mut Tx<InOrganization>, steps: &[Step]) -> Result<bool> {
        let (mut ways, mut events) = (Vec::new(), Vec::new());
        for step in steps {
            match step {
                Step::TakeAccess(app, ids) => {
                    let there = self.was.apps.get(app).ok_or(missing(Thing::App))?;
                    for id in ids {
                        let grant = there.grants.get(id).ok_or(missing(Thing::Access))?;
                        ways.push(Gives::Grant(*id));
                        events.push(Event::AccessTaken {
                            app: self.app(*app)?,
                            from: self.holder(&grant.to)?,
                            role: grant.role.and_then(|role| self.roles.get(&role).cloned()),
                            by_app: None,
                        });
                    }
                }
                Step::TakeMembers(id, people) => {
                    for person in people {
                        ways.push(Gives::GroupMember(*id, *person));
                        events.push(Event::GroupMemberRemoved {
                            group: self.group(*id)?,
                            member: self.person(*person)?,
                        });
                    }
                }
                Step::RemoveGroup(id) => {
                    ways.push(Gives::Group(*id));
                    let group = self.group(*id)?;
                    events.push(Event::GroupRemoved { group });
                }
                _ => return Ok(false),
            }
        }
        if self.judged.taking().is_none() {
            return Err(PlanFailure::Changed(Vec::new()).into());
        }
        for some in ways.chunks(WAYS_AT_ONCE) {
            let ended = tx.take_ways(some).await?;
            self.ended.push(ended.ok_or(Error::Reference)?);
        }
        for event in events {
            tx.record(self.by.actor(), &event).await?;
        }
        Ok(true)
    }

    /// Whole apps. False, and nothing is done, when these are of another kind.
    async fn removing_apps(&mut self, tx: &mut Tx<InOrganization>, steps: &[Step]) -> Result<bool> {
        let mut apps = Vec::new();
        for step in steps {
            let Step::RemoveApp(id) = step else {
                return Ok(false);
            };
            apps.push(self.app(*id)?);
        }
        let Some(taking) = self.judged.taking() else {
            return Err(PlanFailure::Changed(Vec::new()).into());
        };
        self.ended
            .push(tx.remove_apps(taking, self.by, &apps, None).await?);
        Ok(true)
    }

    async fn step(&mut self, tx: Tx<InOrganization>, step: Step) -> Result<Tx<InOrganization>> {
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
            Step::ShortenLog(days) => {
                let change = SettingsChange {
                    audit_kept_days: Some(days),
                    ..SettingsChange::default()
                };
                tx.change_settings(self.judged, by, None, &change).await?;
            }
            Step::EndFrontCheck(id) => {
                tx.end_front_check(taking, by, &Ref::Id(id), None).await?;
            }
            Step::NewSecret(id, hash) => {
                let asked = ForSecret {
                    without_ids: self.without_ids,
                    after: self.get_secrets.get(&id).map(Vec::as_slice),
                    now,
                };
                let app = Ref::Id(id);
                let made = tx.new_app_secret(taking, by, &app, None, &hash, &asked);
                let (app, ids) = made.await?;
                self.ids_missing.extend(ids.map(|ids| (app.name, ids)));
            }
            Step::NewProxyKey(id, hash) => {
                tx.new_proxy_key(taking, by, &Ref::Id(id), None, &hash)
                    .await?;
            }
            Step::ChangeApp(id, change) => {
                let app = Ref::Id(id);
                let app = tx.change_app(Some(taking), by, &app, None, &change, now);
                let (app, ended) = app.await?;
                self.ended.push(ended);
                self.apps.insert(id, app_named(&app));
            }
            Step::ChangeFrontCheck(id, change) => {
                tx.change_front_check(Some(taking), by, &Ref::Id(id), None, &change)
                    .await?;
            }
            Step::StopSignUp(app) => tx.stop_sign_up(by, &self.app(app)?).await?,
            Step::RemoveAppRole(app, role) => {
                let app = self.app(app)?;
                let role = tx.app_role(app.id, &Ref::Id(role)).await?;
                self.ended
                    .push(tx.remove_app_role(taking, by, app, &role).await?);
            }
            Step::TurnOffOutsideLogin(id) => {
                let is = tx.outside_login(id).await?;
                // Apart, or what it holds would be on the stack of every step.
                Box::pin(tx.turn_off(by, is, now)).await?;
                self.ended.push(Ended::by_the_database());
            }
            Step::RemoveOutsideLogin(id) => {
                Box::pin(tx.remove_outside_login(by, id, None)).await?;
            }
            Step::TakeRole(person, role) => {
                // Which keys do less by all of the plan is in what it tells.
                tx.take_role(taking, by, person, role).await?;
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
            Step::ChangeLook(app, change) => {
                // Apart, or what it holds would be on the stack of every step.
                let app = app.map(Ref::Id);
                Box::pin(tx.change_look(by, app.as_ref(), None, &change)).await?;
            }
            Step::ChangeSignUp(app, change, opens) => {
                let app = self.app(app)?;
                Box::pin(tx.sign_up_by_file(by, app, &change, opens, now)).await?;
            }
            // Each of these is changed or removed further on, and the log says it there.
            Step::FreeOutsideIds(groups) => tx.free_outside_ids(&groups).await?,
            Step::ChangeGroup(id, change) => {
                // As it was before the plan, or the log would not say which outside id it had.
                let was = self.was.groups.get(&id).ok_or(missing(Thing::Group))?;
                tx.change_group(by, &was.group, &change).await?;
                let (becomes, _) = was.group.changed(&change);
                self.groups.insert(id, group_named(&becomes));
            }
            Step::ChangeApp(id, change) => {
                let app = Ref::Id(id);
                let app = tx.change_app(None, by, &app, None, &change, now);
                let (app, _) = app.await?;
                self.apps.insert(id, app_named(&app));
            }
            Step::ChangeSaml(id, change) => {
                let (_, shares) = tx.change_saml(by, &Ref::Id(id), None, &change).await?;
                self.shares.extend(shares);
            }
            Step::ChangeProvisioning(id, change) => {
                // Apart, as for a look.
                Box::pin(tx.change_connection(by, &Ref::Id(id), None, &change)).await?;
            }
            Step::ChangeAppRole(app, id, change) => {
                let was = self.was.apps.get(&app).and_then(|app| app.roles.get(&id));
                let was = was.ok_or(missing(Thing::Role))?;
                let app = self.app(app)?;
                tx.change_app_role(by, app, was, &change).await?;
                self.roles.insert(id, was.changed(&change).0.name);
            }
            Step::ChangeFrontCheck(id, change) => {
                tx.change_front_check(None, by, &Ref::Id(id), None, &change)
                    .await?;
            }
            Step::ChangeOutsideLogin(id, change) => {
                let role = self.judged.role();
                Box::pin(tx.change_outside_login_by_file(by, role, id, &change)).await?;
            }
            Step::AddOutsideLogin(new) => {
                Box::pin(tx.add_outside_login(by, &new, now)).await?;
            }
            Step::GiveRole(person, role) => tx.give_role(self.judged, by, person, role).await?,
            Step::ChangePerson(person, change) => {
                tx.change_name_parts(self.judged, by, person, &change)
                    .await?;
            }
            // What is new, which `adding` makes, and what takes something away, which `taking` does.
            Step::AddGroup(..)
            | Step::AddApp(..)
            | Step::AddSamlApp(..)
            | Step::AddAppRole(..)
            | Step::AddFrontCheck(..)
            | Step::AddMembers(..)
            | Step::GiveAccess(..)
            | Step::ShortenLog(_)
            | Step::RemoveApp(_)
            | Step::EndFrontCheck(_)
            | Step::StopSignUp(_)
            | Step::NewSecret(..)
            | Step::NewProxyKey(..)
            | Step::TakeAccess(..)
            | Step::TakeMembers(..)
            | Step::RemoveAppRole(..)
            | Step::RemoveGroup(_)
            | Step::TurnOffOutsideLogin(_)
            | Step::RemoveOutsideLogin(_)
            | Step::TakeRole(..)
            | Step::ChangeRules(_) => return Err(PlanFailure::Changed(Vec::new()).into()),
        }
        Ok(tx)
    }
}

impl Tx<InOrganization> {
    /// The sign-ins by SAML that wait for these steps: at the apps that they change, and at those that are one place
    /// with them then.
    async fn hold_connecting(&mut self, steps: &[Step]) -> Result<()> {
        let mut all = Vec::new();
        for step in steps {
            match step {
                Step::AddSamlApp(_, new) => all.push((None, new.connection.clone())),
                Step::ChangeSaml(id, change) => {
                    let was = self.saml_connection(*id).await?;
                    all.push((Some(*id), was.changed(change).0));
                }
                _ => {}
            }
        }
        if all.is_empty() {
            return Ok(());
        }
        let all: Vec<_> = all.iter().map(|(app, is)| (*app, is)).collect();
        self.hold_places(&all).await
    }
}

/// Whether an app can get an id that another has with it, or with a step beside it.
fn may_share(step: &Step) -> bool {
    matches!(
        step,
        Step::AddSamlApp(..) | Step::ChangeApp(..) | Step::ChangeSaml(..)
    )
}

/// Whether it takes a way in to an app, see [`Tx::hold_ways`].
fn takes_ways(step: &Step) -> bool {
    matches!(
        step,
        Step::TakeAccess(..)
            | Step::TakeMembers(..)
            | Step::RemoveGroup(_)
            | Step::RemoveAppRole(..)
    )
}

/// Many rows of what is otherwise done one by one.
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

    /// How many people each of these changes is about, as it is now.
    async fn count_saml(
        &mut self,
        changes: &[(AppId, SamlChange)],
        apart: &[AppId],
        mut told: Vec<SamlPlanned>,
    ) -> Result<Vec<SamlPlanned>> {
        let mut beside = InPlan {
            say_again: apart.to_vec(),
            ..InPlan::default()
        };
        for (id, change) in changes {
            let was = self.saml_app(&Ref::Id(*id)).await?;
            let is = Becomes::of(*id, &was.connection, change);
            beside.become_so.push(is);
        }
        for (id, change) in changes {
            let app = Ref::Id(*id);
            let does = self.saml_change_would(&app, change, &beside).await?;
            for one in told.iter_mut().filter(|one| one.app == Some(*id)) {
                one.does.moves = does.moves.clone();
                one.does.renamed = does.renamed;
            }
        }
        Ok(told)
    }

    /// Holds what these steps take, in one order for the plans of all organizations.
    async fn hold_ways(&mut self, steps: &[Step]) -> Result<()> {
        let (mut grants, mut groups, mut roles) = (Vec::new(), Vec::new(), Vec::new());
        for step in steps {
            match step {
                Step::TakeAccess(_, ids) => grants.extend(ids.iter().map(|id| id.as_uuid())),
                Step::TakeMembers(id, _) | Step::RemoveGroup(id) => groups.push(id.as_uuid()),
                Step::RemoveAppRole(_, id) => roles.push(id.as_uuid()),
                _ => {}
            }
        }
        sqlx::query("SELECT hold_ways($1, $2, $3)")
            .bind(grants)
            .bind(groups)
            .bind(roles)
            .execute(self.connection())
            .await?;
        Ok(())
    }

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

    async fn add_members(&mut self, new: &[(GroupId, MembershipId)]) -> Result<()> {
        sqlx::query(
            "INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT $1, new.* FROM unnest($2::uuid[], $3::uuid[]) AS new",
        )
        .bind(self.organization())
        .bind(each(new, |(group, _)| group.as_uuid()))
        .bind(each(new, |(_, person)| person.as_uuid()))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn give_access(&mut self, new: &[(AppId, AccessId, GrantThere)]) -> Result<()> {
        let to = new.iter().map(|(.., grant)| match grant.to {
            Holder::Person(id) => (Some(id.as_uuid()), None),
            Holder::Group(id) => (None, Some(id.as_uuid())),
        });
        let (people, groups): (Vec<Option<Uuid>>, Vec<Option<Uuid>>) = to.unzip();
        sqlx::query(
            "INSERT INTO access (organization_id, app_id, id, membership_id, group_id, role_id)
            SELECT $1, new.*
            FROM unnest($2::uuid[], $3::uuid[], $4::uuid[], $5::uuid[], $6::uuid[]) AS new",
        )
        .bind(self.organization())
        .bind(each(new, |(app, ..)| app.as_uuid()))
        .bind(each(new, |(_, id, _)| id.as_uuid()))
        .bind(people)
        .bind(groups)
        .bind(each(new, |(.., grant)| grant.role.map(RoleId::as_uuid)))
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// The plans themselves.
impl Tx<InOrganization> {
    /// The hash of each, as they are kept: some of what a plan looked at is the hash of a secret.
    async fn digests(&mut self, seen: &Seen) -> Result<Seen> {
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
        wanted: &str,
        tells: &str,
        seen: &Seen,
    ) -> Result<()> {
        let actor = match by.actor() {
            Actor::Person(id) => id.as_uuid(),
            Actor::Agent(id) => id.as_uuid(),
            Actor::Operator | Actor::System => Uuid::nil(),
        };
        let seen = self.digests(seen).await?;
        sqlx::query(
            "DELETE FROM plans WHERE organization_id = $1 AND actor_id = $2 AND waits_until IS NULL
                AND id <> ALL (ARRAY(
                SELECT id FROM (
                    SELECT id, row_number() OVER newest AS number, sum(size) OVER newest AS size
                    FROM (
                        SELECT id, pg_column_size(seen) + pg_column_size(changes)
                            + coalesce(pg_column_size(wanted), 0) AS size
                        FROM plans WHERE organization_id = $1 AND actor_id = $2
                            AND waits_until IS NULL
                    ) each WINDOW newest AS (ORDER BY id DESC)
                ) kept WHERE number <= $3 AND size <= $4))",
        )
        .bind(self.organization())
        .bind(actor)
        .bind(MOST_PLANS - 1)
        .bind(ROOM_FOR_PLANS)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO plans (organization_id, actor_id, id, file, wanted, seen, changes,
                created_at, expires_at, once)
            VALUES ($1, $2, $3, $4, $5::text::jsonb, $6, $7::text::jsonb, $8, $9, $10)",
        )
        .bind(self.organization())
        .bind(actor)
        .bind(plan.id.as_uuid())
        .bind(&plan.file)
        .bind(wanted)
        .bind(Json(seen))
        .bind(tells)
        .bind(plan.created_at)
        .bind(plan.expires_at)
        .bind(plan.once)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The plan without what it tells, and that as it was saved. Not found when its time is over, or
    /// when it is another organization's.
    async fn plan(&mut self, id: PlanId, now: OffsetDateTime) -> Result<(Plan, String)> {
        let row = sqlx::query(
            "SELECT file, once, changes::text, created_at, used_at,
                greatest(expires_at, waits_until) AS expires_at FROM plans
            WHERE organization_id = $1 AND id = $2 AND greatest(expires_at, waits_until) > $3",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(missing(Thing::Plan))?;
        let plan = Plan {
            id,
            file: row.try_get("file")?,
            once: row.try_get("once")?,
            tells: Tells::default(),
            created_at: row.try_get("created_at")?,
            expires_at: row.try_get("expires_at")?,
            applied_at: row.try_get("used_at")?,
        };
        Ok((plan, row.try_get("changes")?))
    }

    /// The apps to which this plan gave a front check, and whose proxy got another key since or needs none any
    /// more. By the names that they had then, as the plan has them.
    async fn proxy_keys_since(&mut self, plan: PlanId) -> Result<HashSet<String>> {
        let known = sqlx::query_scalar(
            "SELECT a.details->'app'->>'name' FROM audit_log a
            WHERE a.organization_id = $1 AND a.kind = 'front_check_added' AND a.plan_id = $2
                AND EXISTS (SELECT FROM audit_log l WHERE l.organization_id = $1
                    AND l.kind IN ('proxy_key_made', 'front_check_ended', 'app_removed')
                    AND l.at > a.at AND l.details->'app'->>'id' = a.details->'app'->>'id')",
        )
        .bind(self.organization())
        .bind(plan.as_uuid())
        .fetch_all(self.connection());
        Ok(known.await?.into_iter().collect())
    }

    /// What it asks for, what it looked at, and what it says. Whoever comes after another who applied
    /// it sees that, because the changes of an organization are made one at a time.
    async fn plan_to_apply(&mut self, id: PlanId, now: OffsetDateTime) -> Result<Saved> {
        let row = sqlx::query(
            "SELECT wanted::text, seen::text, changes::text, used_at FROM plans
            WHERE organization_id = $1 AND id = $2 AND greatest(expires_at, waits_until) > $3",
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
        let wanted: Option<String> = row.try_get("wanted")?;
        Ok(Saved {
            wanted: wanted.ok_or(missing(Thing::Plan))?,
            seen: row.try_get("seen")?,
            tells: row.try_get("changes")?,
        })
    }

    /// What it asks for and what it said it does, while that is kept.
    async fn wanted(&mut self, plan: PlanId) -> Result<Option<(String, String)>> {
        let wanted = sqlx::query_as(
            "SELECT wanted::text, changes::text FROM plans
            WHERE organization_id = $1 AND id = $2 AND wanted IS NOT NULL",
        );
        let wanted = wanted.bind(self.organization()).bind(plan.as_uuid());
        Ok(wanted.fetch_optional(self.connection()).await?)
    }

    /// What it asked for, once nobody waits for a yes to it any more. Several agents can ask for the same one.
    pub(crate) async fn forget_applied(&mut self, plan: PlanId) -> Result<()> {
        sqlx::query(
            "UPDATE plans SET wanted = NULL
            WHERE organization_id = $1 AND id = $2 AND used_at IS NOT NULL
                AND NOT EXISTS (SELECT FROM approvals a WHERE a.organization_id = $1
                    AND a.change ->> 'plan' = $2::text AND a.answered_at IS NULL AND a.outdated_at IS NULL
                    AND a.expires_at > now())",
        )
        .bind(self.organization())
        .bind(plan.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// What is new in what it tells is what was made, and how many people the change of an app with SAML was
    /// about in the end. What was asked for is kept while somebody may still be
    /// asked for a yes to it, who has to be told whether anything of it is left to do. When a yes applies it,
    /// that yes is marked afterwards and forgets it then, if nobody else waits: see [`Tx::forget_applied`].
    async fn plan_applied(&mut self, id: PlanId, tells: &Tells, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE plans SET used_at = $3, wanted = CASE WHEN waits_until > $3 THEN wanted END,
                changes = changes || jsonb_build_object('made', $4::jsonb, 'saml', $5::jsonb)
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(now)
        .bind(Json(&tells.made))
        .bind(Json(&tells.saml))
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

    pub(crate) async fn goes_back_to(&mut self, key: KeyId) -> Result<Option<MembershipId>> {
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

    /// Whom the plan of this file named that was applied last. None when Hallkeep knows of none.
    async fn names_in(&mut self, file: &str) -> Result<Option<BTreeSet<MembershipId>>> {
        let names: Option<Vec<Uuid>> = sqlx::query_scalar(
            "SELECT ARRAY(SELECT n.membership_id FROM named_in_files n
                WHERE n.organization_id = $1 AND n.file = $2)
            FROM known_files k WHERE k.organization_id = $1 AND k.file = $2",
        )
        .bind(self.organization())
        .bind(file)
        .fetch_optional(self.connection())
        .await?;
        Ok(names.map(|names| names.into_iter().map(MembershipId::from_uuid).collect()))
    }

    /// Whom a text names beside those, that was only planned. A plan takes nobody out, since everyone who can
    /// read can make one, and one of a file that sets nothing leaves nothing behind.
    async fn save_planned(
        &mut self,
        file: &str,
        named: &BTreeSet<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<()> {
        // In one order, when two plans of a file are made at once.
        let named: Vec<Uuid> = named.iter().map(|one| one.as_uuid()).collect();
        sqlx::query(
            "INSERT INTO named_in_plans AS p (organization_id, file, membership_id, planned_at)
            SELECT $1, $2, id, $4 FROM memberships
            WHERE organization_id = $1 AND id = ANY ($3)
                AND (EXISTS (SELECT FROM known_files WHERE organization_id = $1 AND file = $2)
                    OR EXISTS (SELECT FROM managed WHERE organization_id = $1 AND file = $2))
            ORDER BY id
            ON CONFLICT (organization_id, file, membership_id) DO UPDATE
                SET planned_at = greatest(p.planned_at, excluded.planned_at)",
        )
        .bind(self.organization())
        .bind(file)
        .bind(&named)
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// What was planned of a file and not applied counts no more.
    async fn forget_planned(&mut self, file: &str) -> Result<()> {
        sqlx::query(
            "DELETE FROM named_in_plans WHERE organization_id = $1 AND file = $2
                AND membership_id = ANY (ARRAY(
                    SELECT membership_id FROM named_in_plans WHERE organization_id = $1 AND file = $2
                    ORDER BY membership_id FOR UPDATE))",
        )
        .bind(self.organization())
        .bind(file)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whom this file names now that it is applied, and nobody else whom it named before.
    async fn save_named(&mut self, file: &str, named: &BTreeSet<MembershipId>) -> Result<()> {
        self.forget_planned(file).await?;
        // What changes is found here and not by the database, which compares each with each when it has not
        // counted its rows yet.
        let before = self.names_in(file).await?.unwrap_or_default();
        let only = |these: &BTreeSet<MembershipId>, those| -> Vec<Uuid> {
            these.difference(those).map(|one| one.as_uuid()).collect()
        };
        let (gone, new) = (only(&before, named), only(named, &before));
        sqlx::query(
            "INSERT INTO known_files (organization_id, file) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(file)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "DELETE FROM named_in_files WHERE organization_id = $1 AND file = $2
                AND membership_id = ANY ($3)",
        )
        .bind(self.organization())
        .bind(file)
        .bind(&gone)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO named_in_files (organization_id, file, membership_id)
            SELECT $1, $2, id FROM memberships WHERE organization_id = $1 AND id = ANY ($3)
            ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(file)
        .bind(&new)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Another file has taken its place.
    async fn forget_file(&mut self, file: &str) -> Result<()> {
        self.forget_planned(file).await?;
        sqlx::query("DELETE FROM known_files WHERE organization_id = $1 AND file = $2")
            .bind(self.organization())
            .bind(file)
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
            Pointed::Person(person) => (&["person"], Some(person.as_uuid()), None),
            Pointed::OutsideLogin(login) => (&["outside_login"], Some(login.as_uuid()), None),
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

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests;
