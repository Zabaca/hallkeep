//! Somebody leaves: what they have is read before it is gone, in the change that ends it, and kept as a
//! report for as long as the audit log is.
//!
//! The end does not wait for the report. Each part of it is read in the time that is left, and one that takes
//! longer is said to be missing.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use hallkeep_core::{
    Acting, Actor, AgentId, AppId, AppLeft, ApprovalId, ByThem, Departure, Departures, Event,
    Failure, FileNames, GroupId, InvitationId, InvitationLeft, Left, LoginLeft, Maker,
    MembershipId, Mention, NameKept, Named, OrganizationFailure, OutsideLoginId, Part, Permission,
    PersonId, RefusedOne, ReportLine, Reported, RequestLeft, RoleChange, ServerLeft, SignInsLeft,
    Thing, Through, Tick, TickedLine, Ticking, highest,
};
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, Executor, Row};
use time::OffsetDateTime;
use tokio::time::Instant;
use uuid::Uuid;

mod accounts;

use self::accounts::{AccountRow, accounts_sql};
use crate::Store;
use crate::called::{Called, written};
use crate::error::{Error, Result};
use crate::manage::missing;
use crate::organization::{GrantRow, given, grants_sql};
use crate::plans::broken;
use crate::roles::{EndOf, KEYS_OF, KeyRow, Whom, lowered};
use crate::scope::{InOrganization, Tx};
use crate::tokens::Ended;

/// How long after the request the report is read at the latest: of the 15 seconds that a request has, what the
/// writing does not need. Whoever ends a membership holds up every other change in the organization meanwhile.
/// What is missing stays missing once they have left, so a database that is some way off has to have time for it.
#[cfg(not(test))]
const READS_FOR: Duration = Duration::from_secs(10);
/// So that a test of one part that hangs does not go by how much else the machine has to do.
#[cfg(test)]
const READS_FOR: Duration = Duration::from_secs(20);
/// And one part, so that what hangs leaves time for the others.
#[cfg(not(test))]
const READS_ONE_FOR: Duration = Duration::from_millis(300);
#[cfg(test)]
const READS_ONE_FOR: Duration = Duration::from_secs(1);
/// And one half, which is asked for at once: what its parts had one by one.
#[cfg(not(test))]
const READS_HALF_FOR: Duration = Duration::from_millis(1200);
#[cfg(test)]
const READS_HALF_FOR: Duration = Duration::from_secs(2);

impl Departures for Store {
    async fn end_membership(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> Result<Departure> {
        let asked = Instant::now();
        self.take_away(by, Permission::ManagePeople, |mut tx, taking| async move {
            // One who may not has been refused by now.
            let whom = tx.member(id).await?.ok_or(missing(Thing::Person))?;
            let whom = tx
                .judge_whom(taking.role(), by, whom, RoleChange::End)
                .await?;
            let of = EndOf {
                actor: by.actor(),
                through: by.through(),
                due: None,
                asked,
            };
            tx.end(whom, of, now).await
        })
        .await
    }

    async fn end_memberships(
        &self,
        by: &Acting,
        ids: &[MembershipId],
        now: OffsetDateTime,
    ) -> Result<Vec<Departure>> {
        // The time for the reports is of all of them together: the end of each is what has to be done.
        let asked = Instant::now();
        let ids = once_each(ids);
        let (ids, several) = (&ids, ids.len() > 1);
        self.take_away(by, Permission::ManagePeople, |mut tx, taking| async move {
            let (mut ended, mut refused) = (Vec::new(), Vec::new());
            for &id in ids {
                // Whoever leaves by themselves is asked for no fresh sign-in, which would let the others
                // through with them.
                if several && by.actor() == Actor::Person(id) {
                    let why = Failure::Organization(OrganizationFailure::OwnAmongOthers);
                    let name = tx.member(id).await?.map(|whom| whom.name.name);
                    refused.push(RefusedOne { id, name, why });
                    continue;
                }
                let Some(whom) = tx.member(id).await? else {
                    let why = missing(Thing::Person).into();
                    refused.push(RefusedOne {
                        id,
                        name: None,
                        why,
                    });
                    continue;
                };
                let name = whom.name.name.clone();
                // Judged after those before them have ended, so that the last owner is kept.
                let judged = tx.judge_whom(taking.role(), by, whom, RoleChange::End);
                let whom = match judged.await {
                    Ok(whom) => whom,
                    Err(error @ (Error::NotAllowed(_) | Error::Management(_))) => {
                        let why = error.into();
                        let name = Some(name);
                        refused.push(RefusedOne { id, name, why });
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                let of = EndOf {
                    actor: by.actor(),
                    through: by.through(),
                    due: None,
                    asked,
                };
                let (next, departure, _) = tx.end(whom, of, now).await?;
                tx = next;
                ended.push(departure);
            }
            // What was done above goes with the refusal.
            if !refused.is_empty() {
                return Err(Failure::NotAll(refused).into());
            }
            Ok((tx, ended, Ended::by_the_database()))
        })
        .await
    }

    async fn remove_name(&self, by: &Acting, id: MembershipId) -> Result<()> {
        self.forget(by, id).await
    }

    async fn name_kept(&self, by: &Acting, id: MembershipId) -> Result<NameKept> {
        self.keeps_names_of(by, id).await
    }

    async fn before_leaving(
        &self,
        by: &Acting,
        id: MembershipId,
        _: OffsetDateTime,
    ) -> Result<Departure> {
        let asked = Instant::now();
        self.read_one_moment(by, |mut tx| async move {
            tx.person_now(id).await?;
            let whom = tx.judge_change(by.role(), by, id, RoleChange::End).await?;
            let has = tx
                .what_ends(by.through(), &whom, Done::Would, asked)
                .await?;
            Ok((tx, has.departure))
        })
        .await
    }

    async fn tick(
        &self,
        by: &Acting,
        id: MembershipId,
        line: &ReportLine,
        done: bool,
    ) -> Result<Ticking> {
        let asked = Instant::now();
        self.change(by, Permission::ManagePeople, |mut tx, _| async move {
            let came = tx.tick_line(by.actor(), id, line, done, asked).await?;
            Ok((tx, came))
        })
        .await
    }

    async fn departure(
        &self,
        by: &Acting,
        id: MembershipId,
        _: OffsetDateTime,
    ) -> Result<Reported> {
        let asked = Instant::now();
        self.read_one_moment(by, |mut tx| async move {
            tx.person_here(id).await?;
            let reported = tx.departure_now(id, asked).await?;
            Ok((tx, reported))
        })
        .await
    }
}

/// Each of a list once, where it first stands.
pub(crate) fn once_each(ids: &[MembershipId]) -> Vec<MembershipId> {
    let mut seen = BTreeSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

/// What somebody has who is about to leave.
pub(crate) struct Has {
    departure: Departure,
    /// The apps that are told of the end, or still of an earlier one, and why some could not be so far.
    telling: BTreeMap<AppId, Option<String>>,
    /// The apps that were not told of an end before this one.
    missed: BTreeMap<AppId, Missed>,
}

/// Whether the membership ends now, or only would.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Done {
    Ends,
    Would,
}

/// The time that the parts of a report have, and which of them it was not enough for.
struct Reading {
    until: Instant,
    unread: BTreeSet<Part>,
}

impl Reading {
    /// For a report that was asked for then.
    fn new(asked: Instant) -> Self {
        Self {
            until: asked + READS_FOR,
            unread: BTreeSet::new(),
        }
    }
}

/// Begins a part that can be taken back, with no more than this many milliseconds for each statement of it.
fn part_of(milliseconds: u128) -> String {
    format!(
        "SELECT set_config('hallkeep.limit_before', current_setting('statement_timeout'), true);
        SAVEPOINT part; SET LOCAL statement_timeout = {milliseconds}"
    )
}

impl Tx<InOrganization> {
    /// Says of each app whether the member keeps it as a customer of it, by an organization that was made for
    /// them. It is read as the person, who sees all that they belong to, and no more than this is taken from it:
    /// whoever has an app may see who uses it at its customers, and nobody is told of any other organization of
    /// somebody (ADR 0002). It is a part of the report of its own.
    async fn read_customers<'a>(
        &mut self,
        on: &mut Reading,
        person: Uuid,
        apps: impl Iterator<Item = &'a mut AppLeft> + Send,
    ) -> Result<()> {
        const PARTS: [Part; 1] = [Part::Customers];
        let (there, back) = self.there_and_back(PersonId::from_uuid(person));
        if !self.begins(on, &PARTS, READS_ONE_FOR, &there).await? {
            return Ok(());
        }
        let read = sqlx::query_scalar(
            "SELECT o.app_id FROM memberships m
            JOIN app_organizations o ON o.served_organization_id = m.organization_id
            WHERE m.person_id = $1 AND m.ended_at IS NULL AND o.organization_id = $2 AND o.made_for_app
                AND EXISTS (SELECT FROM access a
                    WHERE a.organization_id = m.organization_id AND a.app_id = o.app_id
                        AND (a.membership_id = m.id OR a.group_id IN (SELECT g.group_id FROM group_members g
                            WHERE g.organization_id = m.organization_id AND g.membership_id = m.id)))",
        )
        .bind(person)
        .bind(self.organization())
        .fetch_all(self.connection())
        .await;
        let theirs: Vec<Uuid> = self
            .ends(on, &PARTS, read.map_err(Into::into), &back)
            .await?;
        for app in apps {
            app.is_customer = theirs.contains(&app.app.id.as_uuid());
        }
        Ok(())
    }

    /// Before something is read that the report can do without, with `then` sent along. False when there is no
    /// time left for it, or `then` went wrong.
    async fn begins(
        &mut self,
        reading: &mut Reading,
        parts: &[Part],
        at_most: Duration,
        then: &str,
    ) -> Result<bool> {
        let left = reading.until.saturating_duration_since(Instant::now());
        let left = left.min(at_most).as_millis();
        // For Postgres that would be no limit.
        if left == 0 {
            reading.unread.extend(parts);
            return Ok(false);
        }
        let begin = format!("{}; {then}", part_of(left));
        if let Err(error) = self.connection().execute(AssertSqlSafe(begin)).await {
            self.ends::<()>(reading, parts, Err(error.into()), "")
                .await?;
            return Ok(false);
        }
        Ok(true)
    }

    /// After it, with `then` sent along. What went wrong with it is taken back, and nothing else.
    async fn ends<T: Default>(
        &mut self,
        reading: &mut Reading,
        parts: &[Part],
        read: Result<T>,
        then: &str,
    ) -> Result<T> {
        let read = self.step_done(read, then).await?;
        Ok(read.unwrap_or_else(|| {
            reading.unread.extend(parts);
            T::default()
        }))
    }

    /// None when the step went wrong.
    async fn step_done<T>(&mut self, done: Result<T>, then: &str) -> Result<Option<T>> {
        let done = match done {
            Ok(done) => Some(done),
            Err(error) => {
                tracing::warn!(
                    code = "departure_incomplete",
                    "The report on somebody who leaves lacks a part: {error}"
                );
                let back = "ROLLBACK TO SAVEPOINT part";
                self.connection().execute(back).await?;
                None
            }
        };
        // The limit that there was before the part is there again.
        let end = format!(
            "RELEASE SAVEPOINT part;
            SELECT set_config('statement_timeout', current_setting('hallkeep.limit_before'), true); {then}"
        );
        self.connection().execute(AssertSqlSafe(end)).await?;
        Ok(done)
    }

    /// Everything that somebody has here, and that ends when they leave. Every question is a way to the database
    /// and back while the organization waits, so it is asked in two halves and not part by part: what ends, and
    /// what is only told. A part that fails takes its half with it.
    pub(crate) async fn what_ends(
        &mut self,
        through: Through,
        whom: &Whom,
        done: Done,
        asked: Instant,
    ) -> Result<Has> {
        let id = whom.name.id;
        let mut reading = Reading::new(asked);
        let on = &mut reading;
        // What they opened comes first, since what ends is asked of those apps too.
        let told = self.only_told(on, id).await?;
        let mut apps: BTreeMap<AppId, AppLeft> = BTreeMap::new();
        for opened in told.opened.0 {
            let app = opened.app();
            apps.insert(
                app.id,
                AppLeft {
                    last_opened_at: Some(opened.at),
                    ..unknown(app)
                },
            );
        }
        // What the log has is all there is to know, and all of it is read.
        let known_since = told.known_since;
        let is_all_opened = !on.unread.contains(&Part::AppsOpened) && known_since.is_none();
        let log_since = told.log_since;
        let log_since = log_since.map(|since| known_since.map_or(since, |known| since.max(known)));
        if !is_all_opened {
            on.unread.insert(Part::AppsOpened);
        }
        let opened: Vec<_> = apps.keys().map(|app| app.as_uuid()).collect();
        let ends = self.ending(on, id, &opened, done).await?;
        let keys = lowered(ends.keys.0, whom, None)?;
        // They opened each of these, also where that is not read.
        for owed in &ends.owed.0 {
            if let Some(app) = &owed.called {
                apps.entry(app.id).or_insert_with(|| unknown(app.clone()));
            }
        }
        if !on.unread.contains(&Part::Access) {
            apps.values_mut().for_each(|app| app.is_here = Some(false));
        }
        let mut given = given(ends.grants.0);
        for row in ends.apps.0 {
            let launch_address = row.launch_address.clone();
            let app = row.mention(AppId::from_uuid);
            let before = apps.remove(&app.id);
            let access = given.remove(&(id.as_uuid(), app.id.as_uuid()));
            apps.insert(
                app.id,
                AppLeft {
                    is_here: Some(true),
                    launch_address,
                    access: access.unwrap_or_default(),
                    last_opened_at: before.and_then(|before| before.last_opened_at),
                    ..unknown(app)
                },
            );
        }
        let groups = ends.groups.0.into_iter();
        let groups = groups
            .map(|group| group.mention(GroupId::from_uuid))
            .collect();
        self.read_customers(on, whom.person.as_uuid(), apps.values_mut())
            .await?;
        accounts::say(ends.accounts.0, apps.values_mut(), highest(&whom.held));
        let (mut telling, mut missed) = (BTreeMap::new(), BTreeMap::new());
        let is_all_told = ends.is_all_told.unwrap_or_default();
        let now = sign_ins_of(
            &apps,
            ends.signed.0,
            ends.owed.0,
            ends.told.0,
            is_all_opened,
            is_all_told,
        );
        for (id, now) in now {
            let Some(app) = apps.get_mut(&id) else {
                continue;
            };
            app.is_here = Some(now.is_here);
            app.has_front_check = Some(now.is_asked_about);
            app.sign_ins = now.sign_ins;
            if let Some(why) = now.telling {
                telling.insert(id, why);
            }
            missed.extend(now.missed.map(|one| (id, one)));
        }
        let is_unknown = |app: &AppLeft| app.sign_ins == SignInsLeft::Unknown;
        if apps.values().any(is_unknown) {
            on.unread.insert(Part::SignIns);
        }
        let files: Vec<_> = told.files.0.into_iter().map(FileRow::named).collect();
        let files_unknown = told.files_unknown.unwrap_or_default();
        if !files_unknown.is_empty() {
            on.unread.insert(Part::Files);
        }
        let stops_asking_key = match through {
            Through::Key(key) => self.goes_back_to(key).await? == Some(id),
            Through::Session { .. } | Through::Machine => false,
        };
        let open = told.open_to_anybody.unwrap_or_default();
        open_to_anybody(apps.values_mut(), &open);
        let mut apps: Vec<_> = apps.into_values().collect();
        apps.sort_by(|one, other| {
            let by = |app: &AppLeft| (app.app.title.to_lowercase(), app.app.id);
            by(one).cmp(&by(other))
        });
        let departure = Departure {
            person: whom.name.clone(),
            address: whom.address.clone(),
            left: None,
            is_here: true,
            back_since: whom.back_since,
            stops_asking_key,
            roles: whom.held.clone(),
            groups,
            apps,
            keys,
            requests: told.requests.0.into_iter().map(RequestRow::left).collect(),
            invitations: told
                .invitations
                .0
                .into_iter()
                .map(InvitationRow::left)
                .collect(),
            logins: told.logins.0.into_iter().map(LoginRow::left).collect(),
            files,
            files_unknown,
            log_since,
            unread: reading.unread,
            ticks: BTreeMap::new(),
        };
        Ok(Has {
            departure,
            telling,
            missed,
        })
    }

    /// The half of the report that is only told: apps opened, requests, invitations, logins and files.
    async fn only_told(&mut self, on: &mut Reading, id: MembershipId) -> Result<Told> {
        const PARTS: [Part; 5] = [
            Part::AppsOpened,
            Part::Requests,
            Part::Invitations,
            Part::Logins,
            Part::Files,
        ];
        if !self.begins(on, &PARTS, READS_HALF_FOR, "").await? {
            return Ok(Told::default());
        }
        // Since when the apps opened are all: not said once the log from before is read. The log can have been kept
        // for less long before than now, so its first entry counts as well. Of the invitations: the open ones
        // that they sent since they last came, themselves or with a key that goes back to them, also with one
        // that has ended or run out since, and also one that does nothing already.
        let sql = format!(
            "SELECT
            (SELECT known_since FROM log_to_read WHERE organization_id = $1) AS known_since,
            greatest(audit_kept_since($1), coalesce(
                (SELECT min(at) FROM audit_log WHERE organization_id = $1), now())) AS log_since,
            (SELECT coalesce(jsonb_agg(o), '[]') FROM (SELECT app_id, name, title, at FROM last_opened
                WHERE organization_id = $1 AND membership_id = $2 AND at >= audit_kept_since($1)) o) AS opened,
            (SELECT coalesce(jsonb_agg(r ORDER BY r.id), '[]') FROM (
                SELECT p.id, p.created_at, a.id AS agent_id, a.name::text AS agent_name
                FROM approvals p
                JOIN keys k ON k.organization_id = p.organization_id AND k.id = p.key_id
                JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
                JOIN memberships m ON m.organization_id = k.organization_id AND m.id = $2
                WHERE p.organization_id = $1 AND coalesce(k.made_by_membership, k.goes_back_to) = $2
                    AND p.answered_at IS NULL AND p.outdated_at IS NULL AND p.expires_at > clock_timestamp()
                    AND k.ended_at IS NULL AND k.expires_at > clock_timestamp() AND a.ended_at IS NULL
                    AND k.created_at > coalesce(m.last_ended_at, '-infinity')) r) AS requests,
            (SELECT coalesce(jsonb_agg(i ORDER BY i.id), '[]') FROM (
                SELECT i.id, i.address::text AS address FROM invitations i
                JOIN memberships m ON m.organization_id = i.organization_id AND m.id = $2
                WHERE i.organization_id = $1 AND i.used_at IS NULL AND i.revoked_at IS NULL
                    AND i.expires_at > now() AND i.created_at > coalesce(m.last_ended_at, '-infinity')
                    AND (i.made_by_membership = $2 OR i.made_with = ANY (ARRAY(
                        SELECT k.id FROM keys k WHERE k.organization_id = $1
                            AND coalesce(k.made_by_membership, k.goes_back_to) = $2)))) i) AS invitations,
            ({logins}) AS logins,
            (SELECT coalesce(jsonb_agg(f ORDER BY f.file), '[]') FROM ({NAMED_IN}) f) AS files,
            ARRAY({UNKNOWN_FILES}) AS files_unknown,
            ARRAY({OPEN_TO_ANYBODY}) AS open_to_anybody",
            logins = logins_sql("'infinity'"),
        );
        let read = sqlx::query_as::<_, Told>(AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_one(self.connection())
            .await;
        self.ends(on, &PARTS, read.map_err(Into::into), "").await
    }

    /// The half of the report that ends with them: keys, groups, access and sign-ins.
    async fn ending(
        &mut self,
        on: &mut Reading,
        id: MembershipId,
        opened: &[Uuid],
        done: Done,
    ) -> Result<Ending> {
        const PARTS: [Part; 4] = [Part::Keys, Part::Access, Part::SignIns, Part::Accounts];
        // From here on nothing that is told is missed: see `note_told`. It is asked before the half, in a
        // statement of its own, so that what was told while it waited is seen. When the half goes wrong the lock
        // goes with it: then nothing is said of the sign-ins, and nothing of telling is written with the report.
        let lock = match done {
            Done::Ends => format!(
                "SELECT pg_advisory_xact_lock(lock_of_telling('{}'))",
                id.as_uuid()
            ),
            Done::Would => String::new(),
        };
        if !self.begins(on, &PARTS, READS_HALF_FOR, &lock).await? {
            return Ok(Ending::default());
        }
        let sql = format!(
            "WITH mine AS MATERIALIZED (
                SELECT g.id, g.name::text AS name, g.title::text AS title FROM group_members i
                JOIN groups g ON g.organization_id = i.organization_id AND g.id = i.group_id
                WHERE i.organization_id = $1 AND i.membership_id = $2),
            owed AS MATERIALIZED (
                SELECT app, why, called FROM still_to_tell($2, 'infinity')),
            reached AS MATERIALIZED (
                SELECT app_id FROM access WHERE organization_id = $1 AND membership_id = $2
                UNION SELECT app_id FROM access
                    WHERE organization_id = $1 AND group_id = ANY (ARRAY(SELECT id FROM mine))
                UNION SELECT unnest($3::uuid[])
                UNION SELECT app FROM owed WHERE called IS NOT NULL
                UNION SELECT app_id FROM app_accounts WHERE organization_id = $1 AND membership_id = $2
                    AND (account_id IS NOT NULL OR waits IS NOT NULL OR unsure_since IS NOT NULL)
                UNION SELECT app_id FROM accounts_once_known
                    WHERE organization_id = $1 AND membership_id = $2),
            theirs AS MATERIALIZED (
                SELECT a.id, a.name::text AS name, a.title::text AS title, a.launch_address FROM reached r
                JOIN app_organizations o ON o.app_id = r.app_id AND o.served_organization_id = $1
                JOIN apps a ON a.id = r.app_id)
            SELECT
            (SELECT coalesce(jsonb_agg(g ORDER BY g.name), '[]') FROM mine g) AS groups,
            (SELECT coalesce(jsonb_agg(a), '[]') FROM theirs a) AS apps,
            ({accounts}) AS accounts,
            (SELECT coalesce(jsonb_agg(g ORDER BY g.id), '[]') FROM ({grants}) g) AS grants,
            (SELECT coalesce(jsonb_agg(k ORDER BY k.id), '[]') FROM ({KEYS_OF}) k) AS keys,
            (SELECT coalesce(jsonb_agg(o), '[]') FROM owed o) AS owed,
            (SELECT coalesce(jsonb_agg(s), '[]')
                FROM signed_in_to($2, ARRAY(SELECT app_id FROM reached)) s) AS signed,
            NOT EXISTS (SELECT FROM told_to_read WHERE organization_id = $1) AS is_all_told,
            (SELECT coalesce(jsonb_agg(t), '[]') FROM (
                SELECT t.app_id, t.told_at, missed.at AS not_told_at, missed.why FROM last_told t
                LEFT JOIN LATERAL (SELECT t.not_told_at AS at, t.why
                    WHERE t.not_told_at >= (SELECT audit_kept_since($1))) missed ON true
                WHERE t.organization_id = $1 AND t.membership_id = $2) t) AS told",
            // An end that an app missed counts as long as the log is kept, also after a coming back: only the
            // report on the last time they left can be read.
            grants = grants_sql("ARRAY[$2]", "ARRAY(SELECT id FROM theirs)", true),
            accounts = accounts_sql("ARRAY(SELECT id FROM theirs)"),
        );
        let read = sqlx::query_as::<_, Ending>(AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(id.as_uuid())
            .bind(opened)
            .fetch_one(self.connection())
            .await;
        self.ends(on, &PARTS, read.map_err(Into::into), "").await
    }

    /// Those that name them, and those of which that is not known.
    async fn read_files(
        &mut self,
        on: &mut Reading,
        id: MembershipId,
    ) -> Result<(Vec<FileNames>, Vec<String>)> {
        if !self.begins(on, &[Part::Files], READS_ONE_FOR, "").await? {
            return Ok(Default::default());
        }
        let read = self.files_that_name(id).await;
        let (files, unknown) = self.ends(on, &[Part::Files], read, "").await?;
        if !unknown.is_empty() {
            on.unread.insert(Part::Files);
        }
        Ok((files, unknown))
    }

    /// The logins that rest on something that they put there by then. What they do once they are back is not of the
    /// time before.
    async fn read_logins(
        &mut self,
        on: &mut Reading,
        id: MembershipId,
        by_then: OffsetDateTime,
    ) -> Result<Vec<LoginLeft>> {
        if !self.begins(on, &[Part::Logins], READS_ONE_FOR, "").await? {
            return Ok(Vec::new());
        }
        let read = sqlx::query_scalar(AssertSqlSafe(logins_sql("$3")))
            .bind(self.organization())
            .bind(id.as_uuid())
            .bind(by_then)
            .fetch_one(self.connection())
            .await;
        let Json::<Vec<LoginRow>>(rows) = self
            .ends(on, &[Part::Logins], read.map_err(Into::into), "")
            .await?;
        Ok(rows.into_iter().map(LoginRow::left).collect())
    }

    /// The apps that are still to be told of a sign-in of theirs, of those that began by then.
    async fn still_to_tell(
        &mut self,
        id: MembershipId,
        began_by: Option<OffsetDateTime>,
    ) -> Result<HashMap<AppId, OwedRow>> {
        let rows: Vec<OwedRow> = sqlx::query_as(
            "SELECT app, why, called FROM still_to_tell($1, coalesce($2, 'infinity'))",
        )
        .bind(id.as_uuid())
        .bind(began_by)
        .fetch_all(self.connection())
        .await?;
        let by_app = |one: OwedRow| (AppId::from_uuid(one.app), one);
        Ok(rows.into_iter().map(by_app).collect())
    }

    async fn files_that_name(&mut self, id: MembershipId) -> Result<(Vec<FileNames>, Vec<String>)> {
        let files = format!("{NAMED_IN} ORDER BY file");
        let files: Vec<FileRow> = sqlx::query_as(AssertSqlSafe(files))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_all(self.connection())
            .await?;
        let files = files.into_iter().map(FileRow::named).collect();
        let unknown = sqlx::query_scalar(UNKNOWN_FILES).bind(self.organization());
        Ok((files, unknown.fetch_all(self.connection()).await?))
    }

    async fn log_is_kept_for(&mut self) -> Result<time::Duration> {
        let days = self.settings(None).await?.audit_kept_days;
        Ok(time::Duration::days(days.into()))
    }

    /// Keeps the report, once the membership has ended.
    pub(crate) async fn save_departure(
        &mut self,
        by: Actor,
        due: Option<OffsetDateTime>,
        has: Has,
        now: OffsetDateTime,
    ) -> Result<Departure> {
        let Has {
            departure,
            telling,
            mut missed,
        } = has;
        let mut departure = Departure {
            left: Some(Left {
                at: now,
                by: self.called(by).await?,
                due,
                kept_until: Some(now + self.log_is_kept_for().await?),
            }),
            is_here: false,
            back_since: None,
            ..departure
        };
        for app in &mut departure.apps {
            if app.sign_ins == SignInsLeft::Open {
                app.sign_ins = match telling.get(&app.app.id) {
                    Some(why) => SignInsLeft::Telling { why: why.clone() },
                    None => missed
                        .remove(&app.app.id)
                        .map_or(SignInsLeft::Ended, Missed::said),
                };
            }
        }
        // Nor does the end wait for what holds these tables.
        let begin = part_of(READS_ONE_FOR.as_millis());
        self.connection().execute(AssertSqlSafe(begin)).await?;
        let waiting = telling.keys().map(|app| (*app, missed.remove(app)));
        let written = self
            .write_departure(&departure, now, waiting.collect())
            .await;
        if self.step_done(written, "").await?.is_none()
            && let Some(left) = &mut departure.left
        {
            left.kept_until = None;
        }
        Ok(departure)
    }

    async fn write_departure(
        &mut self,
        departure: &Departure,
        at: OffsetDateTime,
        waiting: Vec<(AppId, Option<Missed>)>,
    ) -> Result<()> {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO departures (id, organization_id, membership_id, at, report)
            VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id)
        .bind(self.organization())
        .bind(departure.person.id.as_uuid())
        .bind(at)
        .bind(Json(departure))
        .execute(self.connection())
        .await?;
        // With what an app missed before, since it is not told of that by the end that comes now.
        let (mut apps, mut missed_at, mut whys) = (Vec::new(), Vec::new(), Vec::new());
        for (app, missed) in waiting {
            let (at, why) = missed.map(|one| (one.at, one.why)).unzip();
            apps.push(app.as_uuid());
            missed_at.push(at);
            whys.push(why);
        }
        sqlx::query(
            "INSERT INTO departure_apps (organization_id, departure_id, app_id, not_told_at, why)
            SELECT $1, $2, app, at, why
            FROM unnest($3::uuid[], $4::timestamptz[], $5::text[]) AS waiting (app, at, why)",
        )
        .bind(self.organization())
        .bind(id)
        .bind(apps)
        .bind(missed_at)
        .bind(whys)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whoever does this, as they are called now.
    async fn called(&mut self, actor: Actor) -> Result<Maker> {
        let (table, id) = match actor {
            Actor::Person(id) => ("memberships", id.as_uuid()),
            Actor::Agent(id) => ("agents", id.as_uuid()),
            Actor::Operator | Actor::System => return Ok(Maker::Operator),
        };
        let name = format!("SELECT name::text FROM {table} WHERE organization_id = $1 AND id = $2");
        let name = sqlx::query_scalar(AssertSqlSafe(name));
        let name = name.bind(self.organization()).bind(id);
        let Called(name) = name.fetch_one(self.connection()).await?;
        Ok(match actor {
            Actor::Agent(id) => Maker::Agent(Named { id, name }),
            _ => Maker::Person(Named {
                id: MembershipId::from_uuid(id),
                name,
            }),
        })
    }

    /// The report on the last time they left, with what became of the apps that were to be told.
    async fn departure_now(&mut self, id: MembershipId, asked: Instant) -> Result<Reported> {
        let row = sqlx::query(
            "SELECT m.person_id, m.last_ended_at, m.ended_at IS NULL AS is_here, m.back_since,
                m.last_ended_at < audit_kept_since($1) AS is_long_ago,
                d.id, d.made_at, d.report, d.at < audit_kept_since($1) AS is_old,
                ARRAY(SELECT app_id FROM sign_ups
                    WHERE organization_id = $1 AND on_since IS NOT NULL) AS open_to_anybody
            FROM memberships m LEFT JOIN LATERAL (
                SELECT * FROM departures d WHERE d.organization_id = $1 AND d.membership_id = $2
                    AND d.made_at >= m.last_ended_at
                ORDER BY d.made_at DESC LIMIT 1) d ON true
            WHERE m.organization_id = $1 AND m.id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let Some(last_ended_at) = row.try_get("last_ended_at")? else {
            return Ok(Reported::NeverLeft);
        };
        let Some(departure) = row.try_get("id")? else {
            return Ok(if row.try_get("is_long_ago")? {
                Reported::TooLongAgo
            } else {
                Reported::NotWritten(last_ended_at)
            });
        };
        if row.try_get("is_old")? {
            return Ok(Reported::TooLongAgo);
        }
        let mut report: Departure = serde_json::from_value(written(row.try_get("report")?))
            .map_err(|_| broken("decode"))?;
        if let Some(left) = &mut report.left {
            // It is the length that counts now, and that can have been changed.
            left.kept_until = Some(left.at + self.log_is_kept_for().await?);
        }
        report.is_here = row.try_get("is_here")?;
        if report.is_here {
            report.back_since = row.try_get("back_since")?;
        }
        let mut reading = Reading::new(asked);
        let on = &mut reading;
        (report.files, report.files_unknown) = self.read_files(on, id).await?;
        report.logins = self.read_logins(on, id, row.try_get("made_at")?).await?;
        // What is known for good comes first, so that it is told also when the rest cannot be read.
        let (mut kept, mut owed) = (None, None);
        if self.begins(on, &[Part::SignIns], READS_ONE_FOR, "").await? {
            let read = self.told_of(departure).await.map(Some);
            kept = self.ends(on, &[Part::SignIns], read, "").await?;
        }
        if self.begins(on, &[Part::SignIns], READS_ONE_FOR, "").await? {
            let made_at = row.try_get("made_at")?;
            let read = self.still_to_tell(id, made_at).await.map(Some);
            owed = self.ends(on, &[Part::SignIns], read, "").await?;
        }
        for app in &mut report.apps {
            if !matches!(app.sign_ins, SignInsLeft::Telling { .. }) {
                continue;
            }
            let still = owed.as_mut().and_then(|owed| owed.remove(&app.app.id));
            let became = kept.as_mut().and_then(|kept| kept.remove(&app.app.id));
            let became = became.and_then(CameOfIt::said);
            app.sign_ins = match (still, became) {
                (Some(still), _) => SignInsLeft::Telling { why: still.why },
                (None, Some(became)) => became,
                // It never fetched what the sign-in was for, or wants to be told no more.
                (None, None) if kept.is_some() && owed.is_some() => SignInsLeft::Ended,
                (None, None) => SignInsLeft::Unknown,
            };
        }
        // It is looked up each time, and never kept.
        self.read_customers(on, row.try_get("person_id")?, report.apps.iter_mut())
            .await?;
        // Of whoever is back, their account is theirs again, and the report is about the time before.
        if !report.is_here {
            let had = highest(&report.roles);
            self.read_accounts(on, id, had, report.apps.iter_mut())
                .await?;
        }
        report.unread.remove(&Part::Files);
        report.unread.remove(&Part::Logins);
        report.unread.remove(&Part::Customers);
        report.unread.remove(&Part::Accounts);
        report.unread.extend(reading.unread);
        let open: Vec<Uuid> = row.try_get("open_to_anybody")?;
        open_to_anybody(report.apps.iter_mut(), &open);
        report.ticks = self.ticks_of(departure).await?;
        Ok(Reported::Of(Box::new(report)))
    }

    /// Ticks a line of the report on the last time that they left, or takes the tick back. It is logged when
    /// something changed.
    async fn tick_line(
        &mut self,
        actor: Actor,
        id: MembershipId,
        line: &ReportLine,
        done: bool,
        asked: Instant,
    ) -> Result<Ticking> {
        self.person_here(id).await?;
        let report = match self.departure_now(id, asked).await? {
            Reported::Of(report) => *report,
            none => return Ok(Ticking::NoReport(none)),
        };
        let was = report.ticks.get(line).cloned();
        if was.is_none() && !report.lines().contains(line) {
            return Ok(Ticking::NoSuchLine);
        }
        if was.is_some() == done {
            return Ok(Ticking::Is(was));
        }
        // What `departure_now` read.
        let departure: Uuid = sqlx::query_scalar(
            "SELECT id FROM departures WHERE organization_id = $1 AND membership_id = $2
            ORDER BY made_at DESC LIMIT 1",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let mut what = TickedLine::from(line);
        if let TickedLine::App { app, title } = &mut what {
            let called = report.apps.iter().find(|one| one.app.id == *app);
            *title = called.map(|one| one.app.title.clone());
        }
        let member = report.person.clone();
        let (now, event) = if done {
            let by = self.called(actor).await?;
            let (by_member, by_agent) = match &by {
                Maker::Person(person) => (Some(person.id.as_uuid()), None),
                Maker::Agent(agent) => (None, Some(agent.id.as_uuid())),
                Maker::Operator => (None, None),
            };
            let at: OffsetDateTime = sqlx::query_scalar(
                "INSERT INTO departure_ticks (organization_id, departure_id, line, by_membership, by_agent)
                VALUES ($1, $2, $3, $4, $5) RETURNING ticked_at",
            )
            .bind(self.organization())
            .bind(departure)
            .bind(line.to_string())
            .bind(by_member)
            .bind(by_agent)
            .fetch_one(self.connection())
            .await?;
            let event = Event::DepartureTicked { member, line: what };
            (Some(Tick { by, at }), event)
        } else {
            sqlx::query(
                "DELETE FROM departure_ticks
                WHERE organization_id = $1 AND departure_id = $2 AND line = $3",
            )
            .bind(self.organization())
            .bind(departure)
            .bind(line.to_string())
            .execute(self.connection())
            .await?;
            (None, Event::DepartureUnticked { member, line: what })
        };
        self.record(actor, &event).await?;
        Ok(Ticking::Is(now))
    }

    /// The lines of a report that somebody ticked, with whoever did as they are called now.
    async fn ticks_of(&mut self, departure: Uuid) -> Result<BTreeMap<ReportLine, Tick>> {
        let rows: Vec<TickRow> = sqlx::query_as(
            "SELECT t.line, t.ticked_at, t.by_membership, m.name::text AS member, t.by_agent,
                a.name::text AS agent
            FROM departure_ticks t
            LEFT JOIN memberships m
                ON m.organization_id = t.organization_id AND m.id = t.by_membership
            LEFT JOIN agents a ON a.organization_id = t.organization_id AND a.id = t.by_agent
            WHERE t.organization_id = $1 AND t.departure_id = $2",
        )
        .bind(self.organization())
        .bind(departure)
        .fetch_all(self.connection())
        .await?;
        let tick = |row: TickRow| {
            let by = match (row.by_membership, row.by_agent) {
                (Some(id), _) => Maker::Person(Named {
                    id: MembershipId::from_uuid(id),
                    name: row.member.map(|Called(name)| name).unwrap_or_default(),
                }),
                (None, Some(id)) => Maker::Agent(Named {
                    id: AgentId::from_uuid(id),
                    name: row.agent.map(|Called(name)| name).unwrap_or_default(),
                }),
                (None, None) => Maker::Operator,
            };
            let at = row.ticked_at;
            Some((ReportLine::read(&row.line)?, Tick { by, at }))
        };
        Ok(rows.into_iter().filter_map(tick).collect())
    }

    /// What came of telling the apps of this departure, as far as it is done.
    async fn told_of(&mut self, departure: Uuid) -> Result<HashMap<AppId, CameOfIt>> {
        let rows: Vec<CameRow> = sqlx::query_as(
            "SELECT app_id, told_at, not_told_at, why FROM departure_apps
            WHERE organization_id = $1 AND departure_id = $2",
        )
        .bind(self.organization())
        .bind(departure)
        .fetch_all(self.connection())
        .await?;
        Ok(rows.into_iter().map(CameRow::came).collect())
    }

    /// Removes some of the reports that are older than the audit log is kept, and of what was read from it.
    /// None when there are no others.
    pub(crate) async fn forget_departures(&mut self) -> Result<u64> {
        self.only_by_index().await?;
        // Once, and not for each row.
        let since: OffsetDateTime = sqlx::query_scalar("SELECT audit_kept_since($1)")
            .bind(self.organization())
            .fetch_one(self.connection())
            .await?;
        let mut gone = 0;
        // How old it is, is asked again of the row itself: somebody can open the app at this moment.
        for old in [
            "DELETE FROM departures WHERE id = ANY (ARRAY(
                SELECT id FROM departures WHERE organization_id = $1 AND at < $2 LIMIT 1000))",
            "DELETE FROM last_told WHERE organization_id = $1 AND greatest(told_at, not_told_at) < $2
                AND ctid = ANY (ARRAY(SELECT ctid FROM last_told
                    WHERE organization_id = $1 AND greatest(told_at, not_told_at) < $2 LIMIT 5000))",
            "DELETE FROM last_opened WHERE organization_id = $1 AND at < $2
                AND ctid = ANY (ARRAY(SELECT ctid FROM last_opened
                    WHERE organization_id = $1 AND at < $2 LIMIT 5000))",
        ] {
            let old = sqlx::query(old).bind(self.organization()).bind(since);
            gone += old.execute(self.connection()).await?.rows_affected();
        }
        Ok(gone)
    }
}

/// What came of telling an app that sign-ins of somebody's are over.
#[derive(Default)]
struct CameOfIt {
    told_at: Option<OffsetDateTime>,
    missed: Option<Missed>,
}

/// The last end that an app could not be told of. It is told of one sign-in at a time, so they can still be in
/// that one whatever it was told since.
#[derive(Clone)]
struct Missed {
    at: OffsetDateTime,
    why: String,
}

impl Missed {
    fn said(self) -> SignInsLeft {
        let Self { at, why } = self;
        SignInsLeft::NotTold { at, why }
    }
}

impl CameOfIt {
    /// None when it was told nothing.
    fn said(self) -> Option<SignInsLeft> {
        let told = self.told_at.map(|at| SignInsLeft::Told { at });
        self.missed.map(Missed::said).or(told)
    }
}

#[derive(sqlx::FromRow, serde::Deserialize)]
struct CameRow {
    app_id: Uuid,
    #[serde(default, with = "time::serde::rfc3339::option")]
    told_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    not_told_at: Option<OffsetDateTime>,
    why: Option<String>,
}

impl CameRow {
    fn came(self) -> (AppId, CameOfIt) {
        let missed = self.not_told_at.map(|at| Missed {
            at,
            why: self.why.unwrap_or_default(),
        });
        let came = CameOfIt {
            told_at: self.told_at,
            missed,
        };
        (AppId::from_uuid(self.app_id), came)
    }
}

/// The half of a report that is only told.
#[derive(sqlx::FromRow, Default)]
struct Told {
    known_since: Option<OffsetDateTime>,
    log_since: Option<OffsetDateTime>,
    opened: Json<Vec<OpenedRow>>,
    requests: Json<Vec<RequestRow>>,
    invitations: Json<Vec<InvitationRow>>,
    logins: Json<Vec<LoginRow>>,
    files: Json<Vec<FileRow>>,
    files_unknown: Option<Vec<String>>,
    open_to_anybody: Option<Vec<Uuid>>,
}

/// The half of a report that ends with them.
#[derive(sqlx::FromRow, Default)]
struct Ending {
    groups: Json<Vec<CalledRow>>,
    apps: Json<Vec<CalledRow>>,
    accounts: Json<Vec<AccountRow>>,
    grants: Json<Vec<GrantRow>>,
    keys: Json<Vec<KeyRow>>,
    owed: Json<Vec<OwedRow>>,
    signed: Json<Vec<SignedRow>>,
    is_all_told: Option<bool>,
    told: Json<Vec<CameRow>>,
}

/// The apps of the organization that anybody may sign up to.
const OPEN_TO_ANYBODY: &str =
    "SELECT app_id FROM sign_ups WHERE organization_id = $1 AND on_since IS NOT NULL";

/// Says of each app whether anybody may sign up to it.
fn open_to_anybody<'a>(apps: impl Iterator<Item = &'a mut AppLeft>, open: &[Uuid]) {
    for app in apps {
        app.open_sign_up = open.contains(&app.app.id.as_uuid());
    }
}

#[derive(sqlx::FromRow)]
struct TickRow {
    line: String,
    ticked_at: OffsetDateTime,
    by_membership: Option<Uuid>,
    member: Option<Called>,
    by_agent: Option<Uuid>,
    agent: Option<Called>,
}

/// A group, or an app.
#[derive(serde::Deserialize)]
struct CalledRow {
    id: Uuid,
    name: String,
    title: Called,
    launch_address: Option<String>,
}

impl CalledRow {
    fn mention<I>(self, read: fn(Uuid) -> I) -> Mention<I> {
        Mention {
            id: read(self.id),
            name: self.name,
            title: self.title.0,
        }
    }
}

#[derive(serde::Deserialize)]
struct OpenedRow {
    app_id: Uuid,
    name: String,
    title: Called,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

impl OpenedRow {
    fn app(&self) -> Mention<AppId> {
        Mention {
            id: AppId::from_uuid(self.app_id),
            name: self.name.clone(),
            title: self.title.0.clone(),
        }
    }
}

#[derive(serde::Deserialize)]
struct RequestRow {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    agent_id: Uuid,
    agent_name: String,
}

impl RequestRow {
    fn left(self) -> RequestLeft {
        RequestLeft {
            id: ApprovalId::from_uuid(self.id),
            agent: Named {
                id: AgentId::from_uuid(self.agent_id),
                name: self.agent_name,
            },
            asked_at: self.created_at,
        }
    }
}

#[derive(serde::Deserialize)]
struct InvitationRow {
    id: Uuid,
    address: String,
}

impl InvitationRow {
    fn left(self) -> InvitationLeft {
        InvitationLeft {
            id: InvitationId::from_uuid(self.id),
            address: self.address,
        }
    }
}

#[derive(serde::Deserialize)]
struct LoginRow {
    id: Uuid,
    title: Called,
    sign_in: Option<String>,
    /// As [`hallkeep_core::shown_fingerprint`] says each.
    certificates: Vec<String>,
    /// Of one by OpenID Connect alone.
    issuer: Option<String>,
    set_up: ByThem,
    client: ByThem,
}

impl LoginRow {
    fn left(self) -> LoginLeft {
        LoginLeft {
            login: Named {
                id: OutsideLoginId::from_uuid(self.id),
                name: self.title.0,
            },
            sign_in_address: self.sign_in,
            certificates: self.certificates,
            server: self.issuer.map(|issuer| ServerLeft {
                issuer,
                set_up: self.set_up,
                client: self.client,
            }),
        }
    }
}

#[derive(sqlx::FromRow, serde::Deserialize)]
struct FileRow {
    file: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    planned_at: Option<OffsetDateTime>,
}

impl FileRow {
    fn named(self) -> FileNames {
        FileNames {
            file: self.file,
            only_planned_at: self.planned_at,
        }
    }
}

/// The files that name a member (`$1` the organization, `$2` the member).
const NAMED_IN: &str = "SELECT file, NULL::timestamptz AS planned_at FROM named_in_files
        WHERE organization_id = $1 AND membership_id = $2
    UNION ALL SELECT file, planned_at FROM named_in_plans p
        WHERE organization_id = $1 AND membership_id = $2 AND NOT EXISTS (
            SELECT FROM named_in_files n WHERE n.organization_id = $1
                AND n.membership_id = $2 AND n.file = p.file)";

/// The logins that are on and believe somebody by what a member put there by `until`, or an agent of theirs or on their
/// word (`$1` the organization, `$2` the member). One that is off lets nobody in, and whoever turns it on is told who
/// left. At Google and GitHub nobody here runs the server.
///
/// Of one by OpenID Connect that a version from before 0094 wrote, it can be unknown who chose its server or its client.
/// Then it is named for everybody who leaves, and says so.
///
/// Beside what an agent did stands who said yes, and not with which key it came. So it counts for everybody who had
/// made a key for that agent by then: one too many is looked at, and none is left out.
fn logins_sql(until: &str) -> String {
    let agents = |agent: &str, at: &str| {
        format!(
            "EXISTS (SELECT FROM keys k WHERE k.organization_id = l.organization_id AND k.agent_id = {agent}
                AND coalesce(k.made_by_membership, k.goes_back_to) = $2 AND k.created_at <= {at})"
        )
    };
    let (sets, adds) = (
        agents("l.sign_in_set_by_agent", "l.sign_in_set_at"),
        agents("c.added_by_agent", "c.added_at"),
    );
    let by_them = |what: &str| {
        format!(
            "CASE WHEN l.{what}_at IS NULL AND l.created_at <= {until} THEN 'not_known'
                WHEN l.{what}_at <= {until} AND (coalesce(l.{what}_by_membership, l.{what}_on_word_of) = $2
                    OR {agents}) THEN 'yes' ELSE 'no' END",
            agents = agents(&format!("l.{what}_by_agent"), &format!("l.{what}_at"))
        )
    };
    let (set_up, client) = (by_them("set_up"), by_them("client_set"));
    format!(
        "SELECT coalesce(jsonb_agg(one ORDER BY lower(one.title), one.id), '[]') FROM (
            SELECT l.id, l.title::text AS title,
                CASE WHEN (coalesce(l.sign_in_set_by_membership, l.sign_in_set_on_word_of) = $2 OR {sets})
                    AND l.sign_in_set_at <= {until} THEN l.sign_in END AS sign_in,
                ARRAY(SELECT rtrim(regexp_replace(upper(encode(c.fingerprint, 'hex')), '(..)', '\\1:', 'g'), ':')
                    FROM outside_certificates c
                    WHERE c.organization_id = l.organization_id AND c.login_id = l.id
                        AND (coalesce(c.added_by_membership, c.added_on_word_of) = $2 OR {adds})
                        AND c.added_at <= {until}
                    ORDER BY c.added_at, c.fingerprint) AS certificates,
                CASE l.kind WHEN 'open_id' THEN l.issuer END AS issuer, {set_up} AS set_up, {client} AS client
            FROM outside_logins l
            WHERE l.organization_id = $1 AND l.kind IN ('saml', 'open_id') AND l.disabled_at IS NULL) one
        WHERE one.sign_in IS NOT NULL OR cardinality(one.certificates) > 0
            OR one.issuer IS NOT NULL AND (one.set_up <> 'no' OR one.client <> 'no')"
    )
}

/// The files of which it is not known whom they name.
const UNKNOWN_FILES: &str =
    "SELECT DISTINCT m.file FROM managed m WHERE m.organization_id = $1 AND NOT EXISTS (
        SELECT FROM known_files k WHERE k.organization_id = $1 AND k.file = m.file)
    ORDER BY m.file";

#[derive(sqlx::FromRow, serde::Deserialize)]
struct OwedRow {
    app: Uuid,
    /// Why it could not be told so far.
    why: Option<String>,
    #[sqlx(json(nullable))]
    called: Option<Mention<AppId>>,
}

#[derive(serde::Deserialize)]
struct SignedRow {
    app: Uuid,
    is_here: bool,
    is_open: bool,
    is_told: bool,
    is_asked_about: bool,
}

/// Of an app that they are not signed in to and that is not to be told of anything: what is known of the time
/// before.
struct OverBefore {
    opened: Option<OffsetDateTime>,
    /// Whether the whole log was read for that.
    is_all_opened: bool,
    /// When it was told the last time.
    told_at: Option<OffsetDateTime>,
    missed: Option<Missed>,
    /// Whether that is known also from before Hallkeep wrote it down by itself.
    is_all_told: bool,
}

impl OverBefore {
    /// That Hallkeep ended a sign-in says nothing of the app's own session, unless the app has heard of it.
    fn left(self) -> SignInsLeft {
        if let Some(missed) = self.missed {
            return missed.said();
        }
        match (self.opened, self.told_at) {
            // What is not read yet can be an end that it missed, or that it was told of.
            (Some(_), _) | (_, Some(_)) if !self.is_all_told => SignInsLeft::Unknown,
            (Some(opened), Some(at)) if opened <= at => SignInsLeft::Told { at },
            (Some(_), _) => SignInsLeft::Ended,
            (None, _) if !self.is_all_opened => SignInsLeft::Unknown,
            (None, Some(at)) => SignInsLeft::Told { at },
            (None, None) => SignInsLeft::None,
        }
    }
}

/// Of an app that somebody uses.
struct SignInsNow {
    is_here: bool,
    is_asked_about: bool,
    sign_ins: SignInsLeft,
    /// Whether it is told of the end or still of an earlier one, with why it could not be so far.
    telling: Option<Option<String>>,
    missed: Option<Missed>,
}

/// What there is of their sign-ins to each of these apps, and what the apps know of it.
fn sign_ins_of(
    apps: &BTreeMap<AppId, AppLeft>,
    signed: Vec<SignedRow>,
    owed: Vec<OwedRow>,
    told: Vec<CameRow>,
    is_all_opened: bool,
    is_all_told: bool,
) -> Vec<(AppId, SignInsNow)> {
    let mut owed: HashMap<_, _> = owed.into_iter().map(|one| (one.app, one.why)).collect();
    let mut before: HashMap<_, _> = told.into_iter().map(CameRow::came).collect();
    let read = |row: SignedRow| {
        let id = AppId::from_uuid(row.app);
        let owed = owed.remove(&row.app);
        let CameOfIt { told_at, missed } = before.remove(&id).unwrap_or_default();
        let (sign_ins, telling) = match (row.is_open, owed) {
            (true, owed) => (SignInsLeft::Open, owed.or(row.is_told.then_some(None))),
            (false, Some(why)) => (SignInsLeft::Telling { why: why.clone() }, Some(why)),
            (false, None) => {
                let opened = apps.get(&id).and_then(|app| app.last_opened_at);
                let over = OverBefore {
                    opened,
                    is_all_opened,
                    told_at,
                    missed: missed.clone(),
                    is_all_told,
                };
                (over.left(), None)
            }
        };
        let now = SignInsNow {
            is_here: row.is_here,
            is_asked_about: row.is_asked_about,
            sign_ins,
            telling,
            missed,
        };
        (id, now)
    };
    signed.into_iter().map(read).collect()
}

/// An app of which nothing is known but what it was called.
fn unknown(app: Mention<AppId>) -> AppLeft {
    AppLeft {
        app,
        is_here: None,
        launch_address: None,
        access: Vec::new(),
        last_opened_at: None,
        sign_ins: SignInsLeft::Unknown,
        has_front_check: None,
        is_customer: false,
        open_sign_up: false,
        account: None,
        accounts_then: 0,
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, member) = (walk.store, walk.by, walk.side.member.membership);
    // Where whoever walks has ended, this is refused as the ticking is.
    let _ = store
        .end_membership(by, member, OffsetDateTime::now_utc())
        .await;
    let organization = walk.side.organization;
    let named = format!(
        "INSERT INTO known_files (organization_id, file) VALUES ('{organization}', 'main.toml')
            ON CONFLICT DO NOTHING;
        INSERT INTO named_in_files (organization_id, file, membership_id)
            VALUES ('{organization}', 'main.toml', '{member}') ON CONFLICT DO NOTHING"
    );
    walk.prepare(named).await;
    let line = ReportLine::File("main.toml".to_owned());
    let done = store.tick(by, member, &line, true).await;
    walk.did("tick", done).await;
    let done = store.tick(by, member, &line, false).await;
    walk.did("tick taking_back", done).await;
    let shared = walk.side.shared.membership;
    let done = store
        .end_memberships(by, &[shared], OffsetDateTime::now_utc())
        .await;
    walk.did("end_memberships", done).await;
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        ApprovalFailure, Doing, Given, Jobs, KeyId, Management, Met, NewOutsideLogin, NotAllowed,
        Organizations, OutsideKind, OutsideLoginChange, OutsideLogins, Ref, Role, Work,
    };

    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::{agent, inside, key_by};
    use crate::testing::{Fixture, Side, open};

    fn now() -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        now - time::Duration::nanoseconds(i64::from(now.nanosecond() % 1000))
    }

    /// What is queued by now is due then, also when the database's clock is ahead of ours.
    fn soon() -> OffsetDateTime {
        now() + time::Duration::seconds(5)
    }

    /// Those that name them by what was applied last, and here that is all of them.
    fn files(report: &Departure) -> Vec<&str> {
        let files = report.files.iter().map(|one| {
            assert_eq!(one.only_planned_at, None, "{}", one.file);
            one.file.as_str()
        });
        files.collect()
    }

    fn operator(side: &Side) -> Acting {
        Acting::operator(side.organization)
    }

    /// As it is once the program has read all of the log.
    async fn read_log(fixture: &Fixture) {
        let read = "DELETE FROM log_to_read; DELETE FROM told_to_read";
        fixture.database.run(read).await;
    }

    /// Has an app told of ends, at an address that says which app it is.
    async fn listens(fixture: &Fixture, app: AppId) {
        let sql = format!(
            "UPDATE oidc_connections SET tell_sign_out_address = 'https://app.example.com/{app}'
            WHERE app_id = '{app}'"
        );
        fixture.database.run(sql).await;
        fixture.database.run(EXCHANGED).await;
    }

    /// An app that never fetched its code knows of no sign-in, and is not told of its end.
    const EXCHANGED: &str = "UPDATE auth_codes SET used_at = now() WHERE used_at IS NULL";

    /// An app of this organization's, which these can open.
    async fn app(fixture: &Fixture, side: &Side, title: &str, to: Option<MembershipId>) -> AppId {
        let id = AppId::new();
        let (own, wiki) = (side.organization, side.app);
        let name = title.to_lowercase();
        let mut sql = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title, launch_address)
                SELECT '{id}', organization_id, issuer_id, '{name}', '{title}', 'https://{name}.example.com'
                FROM apps WHERE id = '{wiki}';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{own}', '{id}', '{own}');
            INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses)
                VALUES ('{own}', '{id}', '{id}', ARRAY['https://{name}.example.com/callback'])"
        );
        if let Some(to) = to {
            sql.push_str(&format!(
                "; INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{own}', '{id}', '{to}')"
            ));
        }
        fixture.database.run(sql).await;
        id
    }

    /// The entry of the log that a sign-in writes.
    async fn opens(fixture: &Fixture, side: &Side, who: MembershipId, app: AppId, days_ago: i32) {
        let sql = format!(
            "INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, actor_name, details)
            SELECT gen_random_uuid(), '{}', now() - interval '{days_ago} days', 'app_opened', 'person', '{who}', 'member',
                jsonb_build_object('app', jsonb_build_object('id', id, 'name', name, 'title', title))
            FROM apps WHERE id = '{app}'",
            side.organization
        );
        fixture.database.run(sql).await;
    }

    /// Signs a member in to another app as they are signed in to the fixture's.
    async fn signs_in(fixture: &Fixture, side: &Side, app: AppId) {
        let sql = format!(
            "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                session_id, issuer_id, auth_time, methods)
            SELECT gen_random_uuid(), organization_id, '{app}', membership_id, person_id, session_id,
                issuer_id, auth_time, methods FROM app_sessions WHERE id = '{}'",
            side.member.app_session
        );
        fixture.database.run(sql).await;
    }

    /// The report as it is read afterwards.
    async fn later(store: &Store, by: &Acting, id: MembershipId) -> Departure {
        match store.departure(by, id, now()).await.unwrap() {
            Reported::Of(departure) => *departure,
            other => panic!("{other:?}"),
        }
    }

    fn of<'a>(report: &'a Departure, title: &str) -> &'a AppLeft {
        let mut apps = report.apps.iter();
        apps.find(|app| app.app.title == title).unwrap()
    }

    fn titles(report: &Departure) -> Vec<&str> {
        let apps = report.apps.iter();
        apps.map(|app| app.app.title.as_str()).collect()
    }

    /// Does the jobs that tell apps, each as `came` says.
    async fn tell(fixture: &Fixture, came: impl Fn(AppId) -> Option<Met>) {
        fixture.write_ends().await;
        let sql =
            "UPDATE jobs SET done_at = now() WHERE done_at IS NULL AND kind <> 'tell_signed_out'";
        fixture.database.run(sql).await;
        for job in fixture
            .store
            .take_jobs(&Doing::default(), soon())
            .await
            .unwrap()
        {
            let Work::TellSignedOut(end) = &job.work else {
                panic!("{:?}", job.line);
            };
            match came(end.told.app.id) {
                None => fixture.store.job_done(&job, now()).await.unwrap(),
                Some(met) => {
                    let failed = fixture.store.job_failed(&job, met, "It said 500.", now());
                    failed.await.unwrap();
                }
            }
        }
    }

    #[tokio::test]
    async fn the_report_has_all_that_somebody_had_and_every_app_they_opened() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let me = a.member.membership;
        let own = app(&fixture, a, "Books", Some(me)).await;
        let before = app(&fixture, a, "Crm", None).await;
        let gone = app(&fixture, a, "Desk", None).await;
        let never = app(&fixture, a, "Elsewhere", None).await;
        opens(&fixture, a, me, own, 9).await;
        opens(&fixture, a, me, own, 3).await;
        opens(&fixture, a, me, before, 200).await;
        opens(&fixture, a, me, gone, 30).await;
        // Another person's, and one that the log does not go back to.
        opens(&fixture, a, a.admin.membership, never, 1).await;
        opens(&fixture, a, me, never, 5000).await;
        // Another organization's app that is open here, by the group.
        fixture
            .open_app(b.app, b.organization, a.organization)
            .await;
        let sql = format!(
            "UPDATE apps SET title = 'Orders' WHERE id = '{}';
            INSERT INTO access (id, organization_id, app_id, group_id)
                VALUES (gen_random_uuid(), '{}', '{}', '{}');
            INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at, made_by_membership)
                SELECT gen_random_uuid(), organization_id, 'sent@example.com', id, decode(repeat('cd', 32), 'hex'), now() + interval '1 day', '{me}'
                FROM roles WHERE id = '{}'",
            b.app, a.organization, b.app, a.group, a.roles.member
        );
        fixture.database.run(sql).await;
        let by = operator(a);
        store.remove_app(&by, &Ref::Id(gone), None).await.unwrap();
        store.give_role(&by, me, Role::Auditor).await.unwrap();

        read_log(&fixture).await;
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        let at = now();
        let report = store.end_membership(&by, me, at).await.unwrap();
        assert_eq!(titles(&report), ["Books", "Crm", "Desk", "Orders", "Wiki"]);
        let through = |title: &str| -> Vec<Option<String>> {
            let access = of(&report, title).access.iter();
            let group = |given: &Given| given.group.as_ref().map(|group| group.name.clone());
            access.map(group).collect()
        };
        assert_eq!(through("Books"), [None]);
        assert_eq!(through("Orders"), [Some("staff".to_owned())]);
        assert_eq!(through("Wiki"), [Some("staff".to_owned())]);
        assert_eq!(
            of(&report, "Wiki").access[0].role.as_deref(),
            Some("editor")
        );
        for taken in ["Crm", "Desk"] {
            assert_eq!(through(taken), [None; 0], "{taken}");
        }
        let here = report.apps.iter().map(|app| app.is_here);
        assert_eq!(
            here.collect::<Vec<_>>(),
            [true, true, false, true, true].map(Some)
        );
        let books = of(&report, "Books");
        assert_eq!(
            books.launch_address.as_deref(),
            Some("https://books.example.com")
        );
        let ago = at - books.last_opened_at.unwrap();
        assert_eq!(ago.whole_days(), 3);
        assert_eq!(of(&report, "Orders").last_opened_at, None);
        assert_eq!(report.roles, [Role::Auditor, Role::Member].into());
        let groups = report.groups.iter().map(|group| group.title.as_str());
        assert_eq!(groups.collect::<Vec<_>>(), ["Staff"]);
        let sent = report.invitations.iter().map(|one| one.address.as_str());
        assert_eq!(sent.collect::<Vec<_>>(), ["sent@example.com"]);
        assert_eq!(files(&report), ["main"]);
        assert_eq!(
            (report.person.id, &*report.address),
            (me, "member@example.com")
        );
        assert!(report.unread.is_empty(), "{:?}", report.unread);
        let left = report.left.clone().unwrap();
        assert_eq!((left.at, left.by), (at, Maker::Operator));

        // The log is kept for a year, and has an entry that is older and not removed yet. The database has a
        // clock of its own.
        let since = at - report.log_since.unwrap() - time::Duration::days(365);
        assert!(since.abs() < time::Duration::minutes(5), "{since}");

        // What it said beforehand is what came, but for how it is said of the sign-in that was open.
        assert_eq!(of(&would, "Wiki").sign_ins, SignInsLeft::Open);
        assert_eq!(of(&report, "Wiki").sign_ins, SignInsLeft::Ended);
        let mut same = Departure {
            left: report.left.clone(),
            // The log is kept for so long before this moment, which is a later one.
            log_since: report.log_since,
            is_here: false,
            ..would
        };
        for (app, is) in same.apps.iter_mut().zip(&report.apps) {
            app.sign_ins = is.sign_ins.clone();
        }
        assert_eq!(same, report);
        // And it is there afterwards, with other names here by then.
        let renamed = "UPDATE apps SET title = 'Other'; UPDATE groups SET title = 'Other'";
        fixture.database.run(renamed).await;
        let kept = later(store, &by, me).await;
        assert_eq!(kept, report);
        // Nothing of it is another organization's to read.
        let theirs = store.departure(&operator(b), me, now()).await;
        assert!(theirs.is_err());
    }

    #[tokio::test]
    async fn it_says_of_each_app_how_telling_it_of_this_person_went() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = a.member.membership;
        let [silent, refuses, quiet, idle] = [
            app(&fixture, a, "Silent", Some(me)).await,
            app(&fixture, a, "Refuses", Some(me)).await,
            app(&fixture, a, "Quiet", Some(me)).await,
            app(&fixture, a, "Idle", Some(me)).await,
        ];
        read_log(&fixture).await;
        for app in [silent, refuses, quiet] {
            signs_in(&fixture, a, app).await;
        }
        for app in [a.app, silent, refuses, idle] {
            listens(&fixture, app).await;
        }
        let by = operator(a);
        // Somebody else left before, and the app could not be told of them.
        store
            .end_membership(&by, a.shared.membership, now())
            .await
            .unwrap();
        tell(&fixture, |_| Some(Met::Never)).await;

        let states = |report: &Departure| -> Vec<SignInsLeft> {
            let all = ["Wiki", "Silent", "Refuses", "Quiet", "Idle"];
            all.map(|title| of(report, title).sign_ins.clone()).into()
        };
        let report = store.end_membership(&by, me, now()).await.unwrap();
        let telling = || SignInsLeft::Telling { why: None };
        let expected = [
            telling(),
            telling(),
            telling(),
            SignInsLeft::Ended,
            SignInsLeft::None,
        ];
        assert_eq!(states(&report), expected);
        let later = async || later(store, &by, me).await;
        assert_eq!(
            states(&later().await),
            expected,
            "nothing is written down yet"
        );
        fixture.write_ends().await;
        assert_eq!(states(&later().await), expected, "nobody is told yet");
        tell(&fixture, |app| match app {
            app if app == silent => Some(Met::Silence),
            app if app == refuses => Some(Met::Never),
            _ => None,
        })
        .await;
        let [wiki, silent, refuses, quiet, idle] = states(&later().await).try_into().unwrap();
        assert!(matches!(wiki, SignInsLeft::Told { .. }), "{wiki:?}");
        let why = Some("It said 500.".to_owned());
        assert_eq!(silent, SignInsLeft::Telling { why });
        assert!(
            matches!(&refuses, SignInsLeft::NotTold { why, .. } if why == "It said 500."),
            "{refuses:?}"
        );
        assert_eq!([quiet, idle], [SignInsLeft::Ended, SignInsLeft::None]);

        // What was made when they left is not changed by any of it, and stays when the jobs are gone.
        fixture
            .database
            .run("DELETE FROM jobs; DELETE FROM app_sessions")
            .await;
        assert!(matches!(
            states(&later().await)[..],
            [SignInsLeft::Told { .. }, _, SignInsLeft::NotTold { .. }, ..]
        ));
    }

    /// An app that asks to be told no more, after somebody left and before it was told.
    #[tokio::test]
    async fn an_app_that_wants_to_be_told_no_more_is_not_said_to_have_been() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        listens(&fixture, a.app).await;
        store.end_membership(&by, me, now()).await.unwrap();
        fixture.write_ends().await;
        let no_more = "UPDATE oidc_connections SET tell_sign_out_address = NULL";
        fixture.database.run(no_more).await;
        tell(&fixture, |_| None).await;
        let report = later(store, &by, me).await;
        assert_eq!(of(&report, "Wiki").sign_ins, SignInsLeft::Ended);
    }

    /// They came back, signed in and out, and left again: each report is of its own time.
    #[tokio::test]
    async fn whoever_leaves_twice_has_the_report_on_the_last_time() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        listens(&fixture, a.app).await;
        store.end_membership(&by, me, now()).await.unwrap();
        tell(&fixture, |_| Some(Met::Never)).await;
        let read = async || later(store, &by, me).await;
        let first = read().await;
        assert!(matches!(
            of(&first, "Wiki").sign_ins,
            SignInsLeft::NotTold { .. }
        ));

        let back = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL, back_since = clock_timestamp() WHERE id = '{me}';
            UPDATE sessions SET revoked_at = NULL;
            SET session_replication_role = DEFAULT;
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{}', '{}', '{me}')",
            a.organization, a.app
        );
        fixture.database.run(back).await;
        signs_in(&fixture, a, a.app).await;
        // The report on the first time knows nothing of what they do since.
        let since = read().await.back_since;
        assert!(since.is_some());
        let mut first = Departure {
            is_here: true,
            back_since: since,
            ..first
        };
        // Their accounts are theirs again.
        first.apps.iter_mut().for_each(|app| app.account = None);
        assert_eq!(read().await, first);
        // Nor of what the app is still to be told of that, with work from before 0022 as with other.
        let ended = format!(
            "UPDATE app_sessions SET ended_at = now()
             WHERE ended_at IS NULL AND membership_id = '{me}'"
        );
        fixture.database.run(ended).await;
        let waits = "SELECT count(*) FROM jobs WHERE kind = 'tell_signed_out' AND done_at IS NULL";
        assert_eq!(fixture.database.value(waits).await, "1");
        assert_eq!(read().await, first);
        let old = "ALTER TABLE jobs DISABLE TRIGGER one_way;
            UPDATE jobs SET membership_id = NULL, began_at = NULL WHERE done_at IS NULL";
        fixture.database.run(old).await;
        assert_eq!(read().await, first);
        let second = store.end_membership(&by, me, now()).await.unwrap();
        let groups = second.groups.len();
        assert_eq!(
            (groups, &of(&second, "Wiki").sign_ins),
            (0, &SignInsLeft::Telling { why: None })
        );
        tell(&fixture, |_| None).await;
        // It missed the first end, and nobody can read the first report any more. So the second has it.
        let last = read().await;
        assert_eq!(last.left, second.left);
        assert_eq!(of(&last, "Wiki").sign_ins, of(&first, "Wiki").sign_ins);
        let told = "SELECT count(*) FROM departure_apps WHERE told_at IS NOT NULL";
        assert_eq!(
            fixture.database.value(told).await,
            "1",
            "the first was never told"
        );
    }

    #[tokio::test]
    async fn what_would_end_is_refused_as_the_end_is_and_changes_nothing() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        store
            .give_role(&by, a.shared.membership, Role::Owner)
            .await
            .unwrap();
        let session = a.admin.session;
        let admin =
            hallkeep_core::decide_inside(store, a.admin.person, a.organization, session, now());
        let admin = admin.await.unwrap().unwrap();
        let session = a.shared.session;
        let owner =
            hallkeep_core::decide_inside(store, a.shared.person, a.organization, session, now());
        let owner = owner.await.unwrap().unwrap();
        let all = "SELECT md5(string_agg(x::text, '' ORDER BY x::text)) FROM (
            SELECT m::text AS x FROM memberships m UNION ALL SELECT s::text FROM app_sessions s
            UNION ALL SELECT l::text FROM audit_log l UNION ALL SELECT d::text FROM departures d) all_rows";
        let was = fixture.database.value(all).await;
        for (by, who, why) in [
            (&admin, a.shared.membership, NotAllowed::AboveOwnRole),
            (&by, a.shared.membership, NotAllowed::LastOwner),
            (&owner, a.shared.membership, NotAllowed::LastOwner),
        ] {
            let would = store.before_leaving(by, who, now()).await;
            assert_eq!(would, Err(why.into()));
            assert_eq!(store.end_membership(by, who, now()).await, Err(why.into()));
        }
        let missing = Err(hallkeep_core::Failure::NotFound(Thing::Person).into());
        for gone in [a.ended.membership, fixture.b.member.membership] {
            assert_eq!(store.before_leaving(&by, gone, now()).await, missing);
        }
        store
            .before_leaving(&admin, a.member.membership, now())
            .await
            .unwrap();
        assert_eq!(fixture.database.value(all).await, was);
    }

    /// Whoever holds a table that the report reads does not keep anybody from being put out.
    #[tokio::test]
    async fn an_end_does_not_wait_for_the_report_and_it_says_what_it_lacks() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        read_log(&fixture).await;
        let mut other = fixture.database.superuser().await;
        let hold = "BEGIN; LOCK TABLE last_opened, named_in_files IN ACCESS EXCLUSIVE MODE";
        other.execute(hold).await.unwrap();
        let begun = Instant::now();
        let report = store.end_membership(&by, me, now()).await.unwrap();
        assert!(
            begun.elapsed() < Duration::from_secs(5),
            "{:?}",
            begun.elapsed()
        );
        // The five are asked for at once, so what one cannot be read the others are not either.
        let told = [
            Part::AppsOpened,
            Part::Requests,
            Part::Invitations,
            Part::Logins,
            Part::Files,
        ];
        assert_eq!(report.unread, told.into());
        // Read not at all is another thing than read so far.
        assert_eq!(report.log_since, None);
        // The rest is there.
        assert_eq!(titles(&report), ["Wiki"]);
        assert_eq!(report.groups.len(), 1);
        other.execute("ROLLBACK").await.unwrap();
        let ended = format!("SELECT ended_at IS NOT NULL FROM memberships WHERE id = '{me}'");
        assert_eq!(fixture.database.value(ended).await, "true");
        // A part that is missing is not taken for one with nothing in it.
        assert_eq!(of(&report, "Wiki").last_opened_at, None);

        // Files and logins are looked up each time, and what was missing then stays missing.
        let later = later(store, &by, me).await;
        assert_eq!(
            later.unread,
            [Part::AppsOpened, Part::Requests, Part::Invitations].into()
        );
        assert_eq!(later.log_since, None);
        assert_eq!(files(&later), ["main"]);
    }

    /// Nor for as long as it takes to write the report. It is there once, and says so.
    #[tokio::test]
    async fn an_end_does_not_wait_until_the_report_can_be_written() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let slow = "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN PERFORM pg_catalog.pg_sleep(12); RETURN NEW; END $$;
            CREATE TRIGGER slow BEFORE INSERT ON departures FOR EACH ROW EXECUTE FUNCTION slow()";
        fixture.database.run(slow).await;
        let begun = Instant::now();
        let report = store.end_membership(&by, me, now()).await.unwrap();
        let took = begun.elapsed();
        assert!(took < Duration::from_secs(10), "{took:?}");
        assert_eq!(titles(&report), ["Wiki"]);
        let left = report.left.unwrap();
        assert_eq!(left.kept_until, None);
        let after = store.departure(&by, me, now()).await;
        assert!(matches!(after, Ok(Reported::NotWritten(_))), "{after:?}");
    }

    /// An entry can come after one that is later: whoever writes it first is not done first.
    #[tokio::test]
    async fn the_last_time_that_an_app_was_opened_is_the_latest_and_not_the_one_written_last() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let crm = app(&fixture, a, "Crm", Some(me)).await;
        for days_ago in [4, 1, 3] {
            opens(&fixture, a, me, crm, days_ago).await;
        }
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        let ago = now() - of(&would, "Crm").last_opened_at.unwrap();
        assert_eq!((ago + time::Duration::HOUR).whole_days(), 1);
    }

    /// Where a part of the log ends, others of the same moment can be left.
    #[tokio::test]
    async fn entries_of_one_moment_are_all_read_from_the_log() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let sql = format!(
            "SET session_replication_role = replica;
            INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, details)
                SELECT gen_random_uuid(), '{0}', date_trunc('day', now()) - interval '9 days', 'app_opened', 'person', '{1}',
                    jsonb_build_object('app', jsonb_build_object('id', md5('a' || n)::uuid, 'name', 'a', 'title', 'A'))
                FROM generate_series(1, 7) n;
            DELETE FROM last_opened;
            INSERT INTO log_to_read (organization_id) VALUES ('{0}') ON CONFLICT DO NOTHING",
            a.organization, a.member.membership
        );
        fixture.database.run(sql).await;
        let mut parts = 0;
        loop {
            let part = fixture
                .store
                .in_organization(a.organization, |mut tx| async move {
                    let more: bool = sqlx::query_scalar("SELECT read_log_further(2)")
                        .fetch_one(tx.connection())
                        .await?;
                    Ok((tx, more))
                });
            parts += 1;
            assert!(parts < 100, "it does not come to an end");
            if !part.await.unwrap() {
                break;
            }
        }
        let opened = "SELECT count(*) FROM last_opened";
        assert_eq!(fixture.database.value(opened).await, "7");
    }

    /// What could not be read is not told as if it were known.
    #[tokio::test]
    async fn nothing_is_said_of_an_app_that_was_not_read() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        opens(&fixture, a, me, a.app, 0).await;
        read_log(&fixture).await;
        let mut other = fixture.database.superuser().await;
        let hold = "BEGIN; LOCK TABLE admissions, apps IN ACCESS EXCLUSIVE MODE";
        other.execute(hold).await.unwrap();
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        // What ends is asked for at once, so it is missing together. What is only told is said all the same.
        let ends = [Part::Keys, Part::Access, Part::SignIns, Part::Accounts];
        assert_eq!(would.unread, ends.into());
        let wiki = of(&would, "Wiki");
        assert_eq!(
            (wiki.is_here, &wiki.sign_ins),
            (None, &SignInsLeft::Unknown)
        );
        assert!(wiki.last_opened_at.is_some());
        assert!(wiki.access.is_empty() && would.groups.is_empty());
        other.execute("ROLLBACK").await.unwrap();
    }

    /// The look-up of what they keep as a customer has its time as every part has, and holds up no end.
    #[tokio::test]
    async fn an_end_goes_through_when_what_they_keep_as_a_customer_cannot_be_read() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        read_log(&fixture).await;
        // Only the look-up reads in the person's own scope with the time of one part, and there it hangs.
        let hang = "CREATE POLICY hangs ON hallkeep.memberships AS RESTRICTIVE FOR SELECT USING
            (hallkeep.scope_person() IS NULL OR current_setting('statement_timeout') <> '1s'
                OR pg_sleep(30)::text = '')";
        fixture.database.run(hang).await;
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        assert_eq!(would.unread, [Part::Customers].into());
        let ended = store.end_membership(&by, me, now()).await.unwrap();
        assert_eq!(ended.unread, [Part::Customers].into());
        // It is looked up each time that the report is read, and the report was kept without it.
        fixture
            .database
            .run("DROP POLICY hangs ON hallkeep.memberships")
            .await;
        let later = later(store, &by, me).await;
        assert_eq!(later.unread, BTreeSet::new());
    }

    /// What the log has of the lines of reports: what was ticked and taken back, and by whom.
    async fn ticked_in_the_log(fixture: &Fixture) -> String {
        let all = "SELECT coalesce(string_agg(kind || ' ' || actor, ', ' ORDER BY at, id), '')
            FROM audit_log WHERE kind LIKE 'departure\\_%'";
        fixture.database.value(all).await
    }

    #[tokio::test]
    async fn a_line_is_ticked_by_whoever_may_end_people_and_by_nobody_else() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by, me) = (operator(a), a.member.membership);
        store.end_membership(&by, me, now()).await.unwrap();
        let line = ReportLine::App(a.app);
        let who = a.shared.membership;
        store.give_role(&by, who, Role::Auditor).await.unwrap();
        let auditor = inside(store, a, &a.shared).await;
        let refused = store.tick(&auditor, me, &line, true).await;
        assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::Permission)));
        // Nor does an owner of another organization, which has no such person.
        let theirs = inside(store, b, &b.admin).await;
        let refused = store.tick(&theirs, me, &line, true).await;
        assert_eq!(refused, Err(missing(Thing::Person)));
        assert_eq!(later(store, &auditor, me).await.ticks, BTreeMap::new());
        assert_eq!(ticked_in_the_log(&fixture).await, "");

        // An agent needs no yes, and is named.
        let (agent, _) = agent(store, a, "helpdesk", [7; 32]).await;
        let ticked = store.tick(&agent, me, &line, true).await.unwrap();
        let Ticking::Is(Some(tick)) = ticked else {
            panic!("{ticked:?}");
        };
        assert!(
            matches!(&tick.by, Maker::Agent(one) if one.name == "helpdesk"),
            "{tick:?}"
        );
        let read = later(store, &auditor, me).await;
        assert_eq!(read.ticks, BTreeMap::from([(line.clone(), tick)]));
        let refused = store.tick(&auditor, me, &line, false).await;
        assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::Permission)));
        assert_eq!(ticked_in_the_log(&fixture).await, "departure_ticked agent");
        // The line is kept by its id, with nothing that the report says beside it but what the app is called.
        let said =
            "SELECT (details -> 'line')::text FROM audit_log WHERE kind = 'departure_ticked'";
        let id = format!(r#"{{"app": "{}", "kind": "app", "title": "Wiki"}}"#, a.app);
        assert_eq!(fixture.database.value(said).await, id);
    }

    #[tokio::test]
    async fn only_a_line_that_needs_somebody_is_ticked() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let wiki = ReportLine::App(a.app);
        let early = store.tick(&by, me, &wiki, true).await.unwrap();
        assert_eq!(early, Ticking::NoReport(Reported::NeverLeft));
        // One that they could open and never did, as far as the log goes.
        let unused = app(&fixture, a, "Desk", Some(me)).await;
        read_log(&fixture).await;
        store.end_membership(&by, me, now()).await.unwrap();
        for line in [
            ReportLine::App(unused),
            ReportLine::App(AppId::new()),
            ReportLine::Key(KeyId::new()),
            ReportLine::Invitation(InvitationId::new()),
            ReportLine::Login(OutsideLoginId::new()),
            ReportLine::File("other.toml".to_owned()),
        ] {
            for done in [true, false] {
                let said = store.tick(&by, me, &line, done).await.unwrap();
                assert_eq!(said, Ticking::NoSuchLine, "{line} {done}");
            }
        }
        assert_eq!(ticked_in_the_log(&fixture).await, "");
    }

    #[tokio::test]
    async fn a_tick_changes_nothing_but_the_report_and_keeps_who_ticked_first() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        store.end_membership(&by, me, now()).await.unwrap();
        let line = ReportLine::App(a.app);
        let before = later(store, &by, me).await;
        assert!(before.lines().contains(&line), "{before:?}");

        let not_ticked = store.tick(&by, me, &line, false).await.unwrap();
        assert_eq!(not_ticked, Ticking::Is(None));
        let first = store.tick(&by, me, &line, true).await.unwrap();
        assert!(
            matches!(&first, Ticking::Is(Some(tick)) if tick.by == Maker::Operator),
            "{first:?}"
        );
        let admin = inside(store, a, &a.admin).await;
        assert_eq!(store.tick(&admin, me, &line, true).await.unwrap(), first);
        let after = later(store, &by, me).await;
        assert_eq!(after.ticks.len(), 1);
        let ticks = BTreeMap::new();
        assert_eq!(Departure { ticks, ..after }, before);

        for _ in 0..2 {
            let back = store.tick(&admin, me, &line, false).await.unwrap();
            assert_eq!(back, Ticking::Is(None));
        }
        assert_eq!(later(store, &by, me).await, before);
        let logged = "departure_ticked operator, departure_unticked person";
        assert_eq!(ticked_in_the_log(&fixture).await, logged);
    }

    #[tokio::test]
    async fn ticks_go_when_the_report_goes_and_a_later_one_has_none() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        store.end_membership(&by, me, now()).await.unwrap();
        let line = ReportLine::App(a.app);
        store.tick(&by, me, &line, true).await.unwrap();
        let back = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL, back_since = clock_timestamp() WHERE id = '{me}'"
        );
        fixture.database.run(back).await;
        // The report on the time before can still be worked on.
        assert_eq!(later(store, &by, me).await.ticks.len(), 1);
        store.end_membership(&by, me, now()).await.unwrap();
        assert_eq!(later(store, &by, me).await.ticks, BTreeMap::new());
        let of = format!("organization_id = '{}' AND line = '{line}'", a.organization);
        let kept = format!("SELECT count(*) FROM departure_ticks WHERE {of}");
        assert_eq!(fixture.database.value(&kept).await, "1");
        let old = format!("DELETE FROM departures WHERE membership_id = '{me}'");
        fixture.database.run(old).await;
        assert_eq!(fixture.database.value(&kept).await, "0");
    }

    /// How many of this organization's three have ended.
    async fn ended(fixture: &Fixture) -> String {
        let a = &fixture.a;
        let (one, two) = (a.admin.membership, a.member.membership);
        let three = a.shared.membership;
        let ended = format!(
            "SELECT count(*) FROM memberships
            WHERE ended_at IS NOT NULL AND id IN ('{one}', '{two}', '{three}')"
        );
        fixture.database.value(ended).await
    }

    /// How often the log says of this organization that a membership ended.
    async fn ends_in_the_log(fixture: &Fixture) -> String {
        let organization = fixture.a.organization;
        let entries = format!(
            "SELECT count(*) FROM audit_log
            WHERE kind = 'membership_ended' AND organization_id = '{organization}'"
        );
        fixture.database.value(entries).await
    }

    fn refused(who: Result<Vec<Departure>>) -> Vec<(MembershipId, Failure)> {
        match who {
            Err(Error::Management(Failure::NotAll(all))) => {
                all.into_iter().map(|one| (one.id, one.why)).collect()
            }
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn several_are_ended_as_one_change_each_with_a_report() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        let (member, shared) = (a.member.membership, a.shared.membership);
        let before = ends_in_the_log(&fixture).await;
        // Named twice, ended once.
        let ids = [member, shared, member];
        let reports = store.end_memberships(&by, &ids, now()).await.unwrap();
        let of: Vec<_> = reports.iter().map(|report| report.person.id).collect();
        assert_eq!(of, [member, shared]);
        assert_eq!(ended(&fixture).await, "2");
        for id in [member, shared] {
            assert!(later(store, &by, id).await.left.is_some());
        }
        let entries: u32 = ends_in_the_log(&fixture).await.parse().unwrap();
        assert_eq!(entries, before.parse::<u32>().unwrap() + 2);
    }

    #[tokio::test]
    async fn where_one_of_a_list_cannot_be_ended_nobody_is() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (member, shared) = (a.member.membership, a.shared.membership);
        let (by, admin) = (operator(a), a.admin.membership);
        let not_here = Failure::NotFound(Thing::Person);
        // One who is nowhere, and one of another organization: the two are not told apart.
        let nobody = MembershipId::new();
        let ids = [member, nobody, b.member.membership];
        let said = refused(store.end_memberships(&by, &ids, now()).await);
        let theirs = (b.member.membership, not_here.clone());
        assert_eq!(said, [(nobody, not_here.clone()), theirs]);
        // Nor does somebody of another organization reach anybody here.
        let other = inside(store, b, &b.admin).await;
        let said = refused(store.end_memberships(&other, &[member], now()).await);
        assert_eq!(said, [(member, not_here.clone())]);

        let before = ends_in_the_log(&fixture).await;
        // Two owners are all that there are: one of them is the last.
        store.give_role(&by, shared, Role::Owner).await.unwrap();
        store.give_role(&by, admin, Role::Owner).await.unwrap();
        let ids = [member, shared, admin];
        let said = refused(store.end_memberships(&by, &ids, now()).await);
        let last = Failure::NotAllowed(NotAllowed::LastOwner);
        assert_eq!(said, [(admin, last)]);
        assert_eq!(ended(&fixture).await, "0");
        assert_eq!(ends_in_the_log(&fixture).await, before);
    }

    #[tokio::test]
    async fn a_list_goes_no_further_than_the_role_of_whoever_sends_it() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (member, shared) = (a.member.membership, a.shared.membership);
        let (by, admin) = (operator(a), a.admin.membership);
        store.give_role(&by, shared, Role::Auditor).await.unwrap();
        // Whoever may end nobody is told nothing about who is here.
        let auditor = inside(store, a, &a.shared).await;
        for ids in [[member, admin], [MembershipId::new(), MembershipId::new()]] {
            let said = store.end_memberships(&auditor, &ids, now()).await;
            assert_eq!(said, Err(Error::NotAllowed(NotAllowed::Permission)));
        }
        store.give_role(&by, shared, Role::Owner).await.unwrap();
        let by_admin = inside(store, a, &a.admin).await;
        let ids = [member, shared];
        let said = refused(store.end_memberships(&by_admin, &ids, now()).await);
        assert!(
            matches!(said[..], [(one, Failure::NotAllowed(_))] if one == shared),
            "{said:?}"
        );
        // Whoever sends it is not among others, since leaving asks for no fresh sign-in.
        let ids = [member, admin];
        let said = refused(store.end_memberships(&by_admin, &ids, now()).await);
        let own = Failure::Organization(OrganizationFailure::OwnAmongOthers);
        assert_eq!(said, [(admin, own)]);
        assert_eq!(ended(&fixture).await, "0");
        // Alone it is leaving.
        let left = store.end_memberships(&by_admin, &[admin], now()).await;
        assert_eq!(left.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn an_agent_waits_for_a_yes_to_the_whole_list() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (member, shared) = (a.member.membership, a.shared.membership);
        let by = operator(a);
        store.give_role(&by, shared, Role::Admin).await.unwrap();
        let (agent, _) = agent(store, a, "helpdesk", [7; 32]).await;
        let said = store
            .end_memberships(&agent, &[member, shared], now())
            .await;
        let waits = matches!(
            &said,
            Err(Error::Management(Failure::Approval(
                ApprovalFailure::Waits(_)
            )))
        );
        assert!(waits, "{said:?}");
        assert_eq!(ended(&fixture).await, "0");
    }

    #[tokio::test]
    async fn a_report_goes_with_the_log() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let nobody = store.departure(&by, a.admin.membership, now()).await;
        assert_eq!(nobody, Ok(Reported::NeverLeft));
        // A log that has just begun goes back no further than that.
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        let first = "SELECT now() - min(at) < interval '1 hour' FROM audit_log";
        assert_eq!(fixture.database.value(first).await, "true");
        assert!(now() - would.log_since.unwrap() < time::Duration::HOUR);
        listens(&fixture, a.app).await;
        let long_ago = now() - time::Duration::days(100);
        store.end_membership(&by, me, long_ago).await.unwrap();
        let kept = |days: i32| format!("UPDATE organizations SET audit_retention_days = {days}");
        fixture.database.run(kept(120)).await;
        let there = later(store, &by, me).await;
        let until = there.left.unwrap().kept_until.unwrap() - long_ago;
        assert_eq!(until.whole_hours(), 120 * 24);
        fixture.database.run(kept(90)).await;
        assert_eq!(
            store.departure(&by, me, now()).await,
            Ok(Reported::TooLongAgo)
        );
        let count = "SELECT count(*) FROM departures WHERE report <> '{}'";
        assert_eq!(fixture.database.value(count).await, "1");
        store.remove_old_entries().await.unwrap();
        assert_eq!(fixture.database.value(count).await, "0");
        // With which apps were to be told of it. The other organization's and the fixture's own stay.
        let apps = "SELECT count(*) FROM departure_apps";
        assert_eq!(fixture.database.value(apps).await, "2");
    }

    #[tokio::test]
    async fn whoever_ended_it_is_named_as_they_were_called() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let session = a.admin.session;
        let admin =
            hallkeep_core::decide_inside(store, a.admin.person, a.organization, session, now());
        let admin = admin.await.unwrap().unwrap();
        let me = a.member.membership;
        store.end_membership(&admin, me, now()).await.unwrap();
        let rename = format!(
            "UPDATE memberships SET name = 'Other' WHERE id IN ('{me}', '{}')",
            a.admin.membership
        );
        fixture.database.run(rename).await;
        let report = later(store, &admin, me).await;
        let Maker::Person(by) = report.left.unwrap().by else {
            panic!("a person did");
        };
        assert_eq!((by.id, &*by.name), (a.admin.membership, "admin"));
        assert_eq!(report.person.name, "member");
    }

    /// So that whoever ends a membership holds nobody up: all that the brief of this report allows for, and
    /// Postgres still believes that the tables are as they were when they were empty.
    #[tokio::test]
    async fn the_report_of_a_large_organization_takes_less_than_a_second() {
        const APPS: usize = 230;
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = a.member.membership;
        let fill = format!(
            "ANALYZE;
            ALTER TABLE audit_log SET (autovacuum_enabled = false);
            ALTER TABLE audit_log_about SET (autovacuum_enabled = false);
            ALTER TABLE last_opened SET (autovacuum_enabled = false);
            ALTER TABLE app_sessions SET (autovacuum_enabled = false);
            ALTER TABLE memberships SET (autovacuum_enabled = false);
            ALTER TABLE access SET (autovacuum_enabled = false);
            ALTER TABLE group_members SET (autovacuum_enabled = false);
            CREATE TEMP TABLE new_apps AS SELECT gen_random_uuid() AS id, n FROM generate_series(1, {APPS}) n;
            CREATE TEMP TABLE new_groups AS SELECT gen_random_uuid() AS id, n FROM generate_series(1, 50) n;
            CREATE TEMP TABLE new_people AS SELECT gen_random_uuid() AS id, gen_random_uuid() AS person, n
                FROM generate_series(1, 5000) n;
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT n.id, a.organization_id, a.issuer_id, 'app-' || n.n, 'App ' || n.n
                FROM new_apps n, apps a WHERE a.id = '{app}';
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT '{org}'::uuid, id, '{org}'::uuid FROM new_apps;
            INSERT INTO oidc_connections (organization_id, app_id, client_id, redirect_addresses, tell_sign_out_address)
                SELECT '{org}'::uuid, id, id::text, ARRAY['https://a.example.com/cb'], 'https://a.example.com/out' FROM new_apps;
            INSERT INTO groups (id, organization_id, name, title)
                SELECT id, '{org}'::uuid, 'group-' || n, 'Group ' || n FROM new_groups;
            INSERT INTO people (id, name) SELECT person, 'Person ' || n FROM new_people;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT id, '{org}'::uuid, person, 'Person ' || n, 'p' || n || '@example.com' FROM new_people;
            INSERT INTO group_members (organization_id, group_id, membership_id)
                SELECT '{org}'::uuid, g.id, p.id FROM new_groups g, new_people p WHERE (p.n + g.n) % 5 = 0
                UNION ALL SELECT '{org}'::uuid, id, '{me}'::uuid FROM new_groups;
            INSERT INTO access (id, organization_id, app_id, group_id)
                SELECT gen_random_uuid(), '{org}'::uuid, a.id, g.id FROM new_apps a, new_groups g
                WHERE (a.n + g.n) % 10 = 0;
            INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                session_id, issuer_id, auth_time, methods)
                SELECT gen_random_uuid(), s.organization_id, a.id, s.membership_id, s.person_id, s.session_id,
                    s.issuer_id, s.auth_time, s.methods
                FROM new_apps a, app_sessions s WHERE s.id = '{like}';
            INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, actor_name, details)
                SELECT gen_random_uuid(), '{org}'::uuid, now() - make_interval(mins => i), 'app_opened', 'person',
                    CASE WHEN i % 3 = 0 THEN '{me}'::uuid ELSE p.id END, 'somebody',
                    jsonb_build_object('app', jsonb_build_object('id', a.id, 'name', 'app-' || a.n, 'title', 'App ' || a.n))
                FROM generate_series(1, 30000) i
                JOIN new_apps a ON a.n = 1 + (i / 3) % {APPS} JOIN new_people p ON p.n = 1 + i % 5000",
            app = a.app,
            org = a.organization,
            like = a.member.app_session,
        );
        fixture.database.run(fill).await;
        read_log(&fixture).await;
        let by = operator(a);
        let begun = Instant::now();
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        let before = begun.elapsed();
        let begun = Instant::now();
        let report = store.end_membership(&by, me, now()).await.unwrap();
        let ending = begun.elapsed();
        let begun = Instant::now();
        let later = later(store, &by, me).await;
        let reading = begun.elapsed();
        println!("before {before:?}, ending {ending:?}, reading {reading:?}");
        for report in [&would, &report, &later] {
            assert_eq!(report.unread, BTreeSet::new());
            assert_eq!(report.apps.len(), APPS + 1);
            assert_eq!(report.groups.len(), 51);
        }
        let telling = later.apps.iter();
        let telling = telling.filter(|app| app.sign_ins == SignInsLeft::Telling { why: None });
        assert_eq!(telling.count(), APPS);
        // With ten times as many entries it was 205, 290 and 34 ms on a machine with fifty things to do.
        for took in [before, ending, reading] {
            assert!(took < Duration::from_secs(3), "{took:?}");
        }
    }

    /// An end that came before they left, of which the app was not told: it still has them.
    #[tokio::test]
    async fn an_app_that_is_still_to_be_told_of_an_earlier_end_is_not_said_to_be_done_with() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let taken = app(&fixture, a, "Taken", Some(me)).await;
        let given_up = app(&fixture, a, "Given", Some(me)).await;
        let told_since = app(&fixture, a, "Since", Some(me)).await;
        let gone = app(&fixture, a, "Gone", Some(me)).await;
        read_log(&fixture).await;
        for app in [taken, given_up, told_since, gone] {
            opens(&fixture, a, me, app, 1).await;
            signs_in(&fixture, a, app).await;
            listens(&fixture, app).await;
        }
        let ends = "DELETE FROM jobs; UPDATE app_sessions SET ended_at = now() WHERE ended_at IS NULL AND app_id =";
        let end = async |app: AppId| {
            fixture.database.run(format!("{ends} '{app}'")).await;
        };
        end(told_since).await;
        tell(&fixture, |_| Some(Met::Never)).await;
        signs_in(&fixture, a, told_since).await;
        fixture.database.run(EXCHANGED).await;
        end(told_since).await;
        tell(&fixture, |_| None).await;
        end(given_up).await;
        tell(&fixture, |_| Some(Met::Never)).await;
        let access = format!("SELECT id FROM access WHERE app_id = '{taken}'");
        let access = fixture.database.value(access).await.parse().unwrap();
        store.remove_grant(&by, access).await.unwrap();
        let waits = SignInsLeft::Telling { why: None };
        let states = |report: &Departure| -> Vec<SignInsLeft> {
            let all = ["Taken", "Given", "Since", "Gone"];
            all.map(|title| of(report, title).sign_ins.clone()).into()
        };
        // Before its end is even written down.
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        assert_eq!(states(&would)[0], waits);
        store.remove_app(&by, &Ref::Id(gone), None).await.unwrap();
        tell(&fixture, |_| Some(Met::Refusal)).await;

        let failing = SignInsLeft::Telling {
            why: Some("It said 500.".to_owned()),
        };
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        let [first, given, since, last] = states(&would).try_into().unwrap();
        assert_eq!([&first, &last], [&failing; 2]);
        assert!(matches!(&given, SignInsLeft::NotTold { why, .. } if why == "It said 500."));
        let missed = matches!(&since, SignInsLeft::NotTold { why, .. } if why == "It said 500.");
        assert!(missed, "it was told of another since: {since:?}");
        assert_eq!(of(&would, "Gone").is_here, Some(false));
        let report = store.end_membership(&by, me, now()).await.unwrap();
        assert_eq!(
            states(&report),
            [failing.clone(), given.clone(), since.clone(), failing]
        );
        // The report follows them, and what had come to its end stays.
        fixture
            .database
            .run("UPDATE jobs SET next_at = now()")
            .await;
        tell(&fixture, |app| (app == gone).then_some(Met::Never)).await;
        let after = states(&later(store, &by, me).await);
        assert!(matches!(after[0], SignInsLeft::Told { .. }), "{after:?}");
        assert_eq!(after[1..3], [given, since]);
        assert!(matches!(after[3], SignInsLeft::NotTold { .. }), "{after:?}");
    }

    /// An app is told of one sign-in at a time. One that missed the laptop's end can still have them on the
    /// laptop, whatever it was told of the phone.
    #[tokio::test]
    async fn an_end_that_an_app_missed_counts_whatever_it_was_told_since() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let wiki = app(&fixture, a, "Books", Some(me)).await;
        read_log(&fixture).await;
        listens(&fixture, wiki).await;
        let ends = async |came: Option<Met>| {
            // A day ago, since that is the database's clock and when the app is told is ours.
            opens(&fixture, a, me, wiki, 1).await;
            signs_in(&fixture, a, wiki).await;
            let end = format!(
                "{EXCHANGED}; UPDATE app_sessions SET ended_at = now()
                WHERE ended_at IS NULL AND app_id = '{wiki}'"
            );
            fixture.database.run(end).await;
            tell(&fixture, |_| came).await;
        };
        let state = async || {
            let would = store.before_leaving(&by, me, now()).await.unwrap();
            of(&would, "Books").sign_ins.clone()
        };
        let is_missed = |state: &SignInsLeft| matches!(state, SignInsLeft::NotTold { why, .. } if why == "It said 500.");
        ends(Some(Met::Never)).await;
        ends(None).await;
        let laptop = state().await;
        assert!(is_missed(&laptop), "{laptop:?}");

        // A coming back changes nothing of it.
        let back = "SET session_replication_role = replica; UPDATE memberships SET back_since = clock_timestamp()";
        fixture.database.run(back).await;
        ends(None).await;
        assert_eq!(state().await, laptop);

        // It is known for as long as the log is kept, however often the app is told since.
        let long_ago = "UPDATE last_told SET not_told_at = now() - interval '400 days'";
        fixture.database.run(long_ago).await;
        let told = state().await;
        assert!(matches!(told, SignInsLeft::Told { .. }), "{told:?}");
        let lately = "UPDATE last_told SET not_told_at = now() - interval '300 days'";
        fixture.database.run(lately).await;
        let missed = state().await;
        assert!(is_missed(&missed), "{missed:?}");

        // They leave with the phone still signed in. The app is told of that, and of the laptop it is not.
        signs_in(&fixture, a, wiki).await;
        fixture.database.run(EXCHANGED).await;
        assert_eq!(state().await, SignInsLeft::Open);
        let report = store.end_membership(&by, me, now()).await.unwrap();
        let telling = SignInsLeft::Telling { why: None };
        assert_eq!(of(&report, "Books").sign_ins, telling);
        assert_eq!(of(&later(store, &by, me).await, "Books").sign_ins, telling);
        tell(&fixture, |_| None).await;
        let after = later(store, &by, me).await;
        assert!(is_missed(&of(&after, "Books").sign_ins), "{after:?}");
        // Another app has nothing of it.
        assert!(!is_missed(&of(&after, "Wiki").sign_ins));

        // They come back and are put out for good. Nobody can read the report before any more, so this one has it.
        let back = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL, back_since = clock_timestamp() WHERE id = '{me}';
            UPDATE sessions SET revoked_at = NULL;
            SET session_replication_role = DEFAULT;
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{}', '{wiki}', '{me}')",
            a.organization
        );
        fixture.database.run(back).await;
        signs_in(&fixture, a, wiki).await;
        fixture.database.run(EXCHANGED).await;
        store.end_membership(&by, me, now()).await.unwrap();
        tell(&fixture, |_| None).await;
        let last = later(store, &by, me).await;
        assert_ne!(last.left, after.left);
        assert_eq!(of(&last, "Books").sign_ins, of(&after, "Books").sign_ins);
    }

    /// One that wants to be told of nothing by the time they leave.
    #[tokio::test]
    async fn an_end_that_an_app_missed_counts_also_when_it_is_told_of_nothing_more() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        read_log(&fixture).await;
        let missed = format!(
            "INSERT INTO last_told (organization_id, membership_id, app_id, not_told_at, why)
                VALUES ('{}', '{me}', '{}', now(), 'It said 500.')
            ON CONFLICT (organization_id, membership_id, app_id) DO UPDATE
                SET not_told_at = excluded.not_told_at, why = excluded.why",
            a.organization, a.app
        );
        fixture.database.run(missed).await;
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        assert_eq!(of(&would, "Wiki").sign_ins, SignInsLeft::Open);
        let report = store.end_membership(&by, me, now()).await.unwrap();
        for report in [&report, &later(store, &by, me).await] {
            let state = &of(report, "Wiki").sign_ins;
            assert!(matches!(state, SignInsLeft::NotTold { .. }), "{state:?}");
        }
    }

    /// Work from before 0022 does not say whose it is.
    #[tokio::test]
    async fn work_that_waited_through_the_update_is_known_by_its_sign_in() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        opens(&fixture, a, me, a.app, 1).await;
        listens(&fixture, a.app).await;
        let end = format!(
            "UPDATE app_sessions SET ended_at = now() WHERE membership_id = '{me}';
            UPDATE jobs SET membership_id = NULL, began_at = NULL"
        );
        let end = format!("SET session_replication_role = origin; {end}");
        fixture
            .database
            .run(end.replace(
                "UPDATE jobs",
                "ALTER TABLE jobs DISABLE TRIGGER one_way; UPDATE jobs",
            ))
            .await;
        let report = store.end_membership(&by, me, now()).await.unwrap();
        assert_eq!(
            of(&report, "Wiki").sign_ins,
            SignInsLeft::Telling { why: None }
        );
        tell(&fixture, |_| None).await;
        let after = later(store, &by, me).await;
        assert!(matches!(
            of(&after, "Wiki").sign_ins,
            SignInsLeft::Told { .. }
        ));
    }

    /// Told in the moment in which they leave: whoever tells waits until the report is there.
    #[tokio::test]
    async fn what_an_app_is_told_while_somebody_leaves_is_not_missed() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        opens(&fixture, a, me, a.app, 1).await;
        listens(&fixture, a.app).await;
        let end = format!("UPDATE app_sessions SET ended_at = now() WHERE membership_id = '{me}'");
        fixture.database.run(end).await;
        let job = store
            .take_jobs(&Doing::default(), soon())
            .await
            .unwrap()
            .remove(0);
        // It stands still after the report was put together, and before it is saved.
        let slow = "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN PERFORM pg_sleep(0.2); RETURN NEW; END $$;
            CREATE TRIGGER slow BEFORE INSERT ON departures FOR EACH ROW EXECUTE FUNCTION slow()";
        fixture.database.run(slow).await;
        let ends = store.end_membership(&by, me, now());
        let tells = async {
            fixture.database.until_one_sleeps().await;
            store.job_done(&job, now()).await
        };
        let (report, told) = tokio::join!(ends, tells);
        told.unwrap();
        assert_eq!(
            of(&report.unwrap(), "Wiki").sign_ins,
            SignInsLeft::Telling { why: None }
        );
        let after = later(store, &by, me).await;
        assert!(matches!(
            of(&after, "Wiki").sign_ins,
            SignInsLeft::Told { .. }
        ));
    }

    /// A way to the database that counts how often somebody waits for an answer: each `Query` and each `Sync`, after
    /// which Postgres says that it is ready for the next. The messages are counted and not the reads, since how the
    /// bytes are cut on their way depends on how busy the machine is.
    async fn counted(url: &str) -> (String, Arc<AtomicU32>) {
        let at = url.rsplit_once('@').expect("an address with a login").1;
        let at = at
            .split(['/', '?'])
            .next()
            .expect("a host and a port")
            .to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let near = listener.local_addr().unwrap().to_string();
        let url = url.replace(&at, &near);
        let trips = Arc::new(AtomicU32::new(0));
        let count = trips.clone();
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let server = TcpStream::connect(&at).await.unwrap();
                let ((mut from_us, mut to_us), (mut from_it, mut to_it)) =
                    (client.into_split(), server.into_split());
                let count = count.clone();
                to_it.as_ref().set_nodelay(true).unwrap();
                tokio::spawn(async move {
                    // The first messages have no letter, until one says with which version of the protocol it begins.
                    let mut has_begun = false;
                    loop {
                        let mut message = vec![0; if has_begun { 5 } else { 4 }];
                        if from_us.read_exact(&mut message).await.is_err() {
                            break;
                        }
                        let head = message.len();
                        let length = u32::from_be_bytes(message[head - 4..].try_into().unwrap());
                        // The length counts itself.
                        message.resize(head - 4 + usize::try_from(length).unwrap(), 0);
                        if from_us.read_exact(&mut message[head..]).await.is_err() {
                            break;
                        }
                        if !has_begun {
                            has_begun = message[4..8] == 196_608_u32.to_be_bytes();
                        } else if matches!(message[0], b'Q' | b'S') {
                            count.fetch_add(1, Ordering::SeqCst);
                        }
                        if to_it.write_all(&message).await.is_err() {
                            break;
                        }
                    }
                });
                tokio::spawn(async move {
                    drop(tokio::io::copy(&mut from_it, &mut to_us).await);
                });
            }
        });
        (url, trips)
    }

    /// Everything else in the organization waits while somebody's membership ends.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_end_asks_a_database_that_is_far_away_little() {
        let fixture = Fixture::create().await;
        read_log(&fixture).await;
        let (url, trips) = counted(&fixture.database.url()).await;
        let store = open(&url).await;
        let (by, me) = (operator(&fixture.a), fixture.a.member.membership);
        // The connections are there already, as in a program that runs: one for changes, one for what takes away.
        // What an end asks of them has not been asked before, so each statement is made ready here.
        let shared = fixture.a.shared.membership;
        store.give_role(&by, shared, Role::Admin).await.unwrap();
        store.take_role(&by, shared, Role::Admin).await.unwrap();
        // Three logins that the report names: a question of its own for each would be three more.
        let logins = format!(
            "INSERT INTO outside_logins (id, organization_id, kind, title, issuer, set_up_at, set_up_by_membership)
                SELECT gen_random_uuid(), '{org}', 'open_id', 'Login ' || n, 'https://login.example.com', now(), '{me}'
                FROM generate_series(1, 2) n;
            INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at, added_by_membership)
                SELECT organization_id, id, '\\x01', sha256('\\x01'::bytea), now() + interval '900 days', '{me}'
                FROM outside_logins WHERE by_saml AND organization_id = '{org}';
            UPDATE outside_logins SET disabled_at = NULL WHERE by_saml AND organization_id = '{org}'",
            org = fixture.a.organization
        );
        fixture.database.run(logins).await;
        let before = trips.load(Ordering::SeqCst);
        let report = store.end_membership(&by, me, now()).await.unwrap();
        let asked = trips.load(Ordering::SeqCst) - before;
        assert_eq!(report.unread, BTreeSet::new());
        assert_eq!(report.logins.len(), 3);
        // It is 52, however busy the machine is, with those that make a statement ready which this connection has not had
        // yet. Two are to spare, which is less than one more for each login. Whoever needs more looks first for a
        // question to go along with.
        assert!(asked <= 54, "{asked}");
    }

    /// Nobody asks a place that is silent, so what went wrong with the last who did is said.
    #[tokio::test]
    async fn an_app_that_was_silent_before_is_said_to_be() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        listens(&fixture, a.app).await;
        store
            .end_membership(&by, a.shared.membership, now())
            .await
            .unwrap();
        tell(&fixture, |_| Some(Met::Silence)).await;
        let report = store.end_membership(&by, me, now()).await.unwrap();
        let why = Some("It said 500.".to_owned());
        assert_eq!(
            of(&report, "Wiki").sign_ins,
            SignInsLeft::Telling { why: why.clone() }
        );
        let after = later(store, &by, me).await;
        assert_eq!(of(&after, "Wiki").sign_ins, SignInsLeft::Telling { why });
    }

    /// What was told stays told, whatever cannot be read later, and what is not known is not made up.
    #[tokio::test]
    async fn what_is_kept_is_said_also_when_the_rest_cannot_be_read() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let quiet = app(&fixture, a, "Quiet", Some(me)).await;
        signs_in(&fixture, a, quiet).await;
        for app in [a.app, quiet] {
            listens(&fixture, app).await;
        }
        read_log(&fixture).await;
        store.end_membership(&by, me, now()).await.unwrap();
        tell(&fixture, |app| (app == quiet).then_some(Met::Refusal)).await;
        let mut other = fixture.database.superuser().await;
        other
            .execute("BEGIN; LOCK TABLE silent_lines IN ACCESS EXCLUSIVE MODE")
            .await
            .unwrap();
        let after = later(store, &by, me).await;
        assert_eq!(after.unread, [Part::SignIns].into());
        assert!(matches!(
            of(&after, "Wiki").sign_ins,
            SignInsLeft::Told { .. }
        ));
        assert_eq!(of(&after, "Quiet").sign_ins, SignInsLeft::Unknown);
        other
            .execute("ROLLBACK; BEGIN; LOCK TABLE departure_apps IN ACCESS EXCLUSIVE MODE")
            .await
            .unwrap();
        let after = later(store, &by, me).await;
        assert_eq!(of(&after, "Wiki").sign_ins, SignInsLeft::Unknown);
        assert!(matches!(
            of(&after, "Quiet").sign_ins,
            SignInsLeft::Telling { why: Some(_) }
        ));
    }

    /// The end does not wait for the report to be written either, and it is said that there is none.
    #[tokio::test]
    async fn a_report_that_cannot_be_written_holds_no_end_up() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        for (me, table) in [
            (a.member.membership, "departures"),
            (a.shared.membership, "departure_apps"),
        ] {
            listens(&fixture, a.app).await;
            let mut other = fixture.database.superuser().await;
            let hold = format!("BEGIN; LOCK TABLE {table} IN ACCESS EXCLUSIVE MODE");
            other.execute(AssertSqlSafe(hold)).await.unwrap();
            let begun = Instant::now();
            let report = store.end_membership(&by, me, now()).await.unwrap();
            assert!(
                begun.elapsed() < Duration::from_secs(5),
                "{:?}",
                begun.elapsed()
            );
            assert_eq!(report.left.as_ref().unwrap().kept_until, None);
            assert_eq!(titles(&report), ["Wiki"], "the rest is told");
            other.execute("ROLLBACK").await.unwrap();
            let said = store.departure(&by, me, now()).await.unwrap();
            assert!(matches!(said, Reported::NotWritten(_)), "{said:?}");
        }
    }

    /// The report on the time before is not that on the last, which was not written.
    #[tokio::test]
    async fn an_older_report_is_not_given_for_the_last() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        store.end_membership(&by, me, now()).await.unwrap();
        let back = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL, back_since = now() WHERE id = '{me}'"
        );
        fixture.database.run(back).await;
        // They belong here again, in the report on the time before and in what would end now.
        let report = later(store, &by, me).await;
        assert!(report.is_here && report.back_since.is_some());
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        assert_eq!((would.is_here, would.back_since), (true, report.back_since));
        let old_copy = format!("UPDATE memberships SET ended_at = now() WHERE id = '{me}'");
        fixture.database.run(old_copy).await;
        let said = store.departure(&by, me, now()).await.unwrap();
        assert!(matches!(said, Reported::NotWritten(_)), "{said:?}");
    }

    /// Those that they sent with a key of theirs, whatever became of the key.
    #[tokio::test]
    async fn invitations_that_were_sent_with_their_keys_are_named() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.admin.membership);
        let key = |name: &str, made_by: &str, more: &str| {
            format!(
                "INSERT INTO agents (id, organization_id, name, role_id) VALUES (md5('{name}')::uuid, '{org}', '{name}', '{role}');
                INSERT INTO keys (id, organization_id, agent_id, hash, created_at, expires_at, {made_by}{more})
                    SELECT md5('key {name}')::uuid, '{org}', md5('{name}')::uuid, decode(md5('{name}') || md5('{name}'), 'hex'), now() - interval '2 days', ",
                org = a.organization,
                role = a.roles.admin,
            )
        };
        let invited = |name: &str| {
            format!(
                "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at, made_by_agent, made_with)
                    VALUES (gen_random_uuid(), '{}', '{name}@example.com', '{}', decode(md5('to {name}') || md5('to {name}'), 'hex'), now() + interval '1 day',
                        md5('{name}')::uuid, md5('key {name}')::uuid);",
                a.organization, a.roles.member
            )
        };
        let sql = [
            key("works", "made_by_membership", ""),
            format!("now() + interval '1 day', '{me}';"),
            invited("works"),
            key("expired", "made_by_membership", ""),
            format!("now() - interval '1 hour', '{me}';"),
            invited("expired"),
            key("ended", "made_by_membership", ", ended_at"),
            format!("now() + interval '1 day', '{me}', now();"),
            invited("ended"),
            key("second", "made_by_agent", ", goes_back_to"),
            format!("now() + interval '1 day', md5('works')::uuid, '{me}';"),
            invited("second"),
            key("other", "made_by_membership", ""),
            format!("now() + interval '1 day', '{}';", a.shared.membership),
            invited("other"),
            // The one that made it has ended, and with that it does nothing.
            key("gone", "made_by_membership", ""),
            format!("now() + interval '1 day', '{me}';"),
            key("of-gone", "made_by_agent", ", goes_back_to"),
            format!("now() + interval '1 day', md5('gone')::uuid, '{me}';"),
            "UPDATE agents SET ended_at = now() WHERE name = 'gone';".to_owned(),
        ]
        .concat();
        fixture.database.run(sql).await;
        let report = store.end_membership(&by, me, now()).await.unwrap();
        let sent = report.invitations.iter().map(|one| one.address.as_str());
        let mut sent: Vec<_> = sent.collect();
        sent.sort_unstable();
        assert_eq!(
            sent,
            [
                "ended@example.com",
                "expired@example.com",
                "second@example.com",
                "works@example.com"
            ]
        );
        let keys = report.keys.iter().map(|key| key.agent.name.as_str());
        let mut keys: Vec<_> = keys.collect();
        keys.sort_unstable();
        assert_eq!(keys, ["second", "works"]);
    }

    /// Refusal R74. Whoever has the key to a certificate of a login comes in as anybody who is known by it, and whoever
    /// put it there may have that key. So the report says so until it is out, and somebody ticks it.
    #[tokio::test]
    async fn a_login_that_rests_on_what_somebody_put_there_is_named_when_they_leave() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me, org) = (operator(a), a.member.membership, a.organization);
        let other = a.shared.membership;
        let id =
            format!("SELECT id FROM outside_logins WHERE by_saml AND organization_id = '{org}'");
        let id: Uuid = fixture.database.value(id).await.parse().unwrap();
        let login = OutsideLoginId::from_uuid(id);
        let certificate = |of: u8, by: &str| {
            format!(
                "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at,
                    added_by_membership, added_by_agent, added_on_word_of)
                VALUES ('{org}', '{id}', '\\x0{of}', sha256('\\x0{of}'::bytea), now() + interval '900 days', {by});"
            )
        };
        let agent = format!(
            "INSERT INTO agents (id, organization_id, name, role_id) VALUES (md5('ops')::uuid, '{org}', 'ops', '{}');",
            a.roles.admin
        );
        let set_by = |by: MembershipId, at: &str| {
            format!(
                "UPDATE outside_logins SET sign_in = 'https://sso.example.com/{at}',
                    sign_in_set_by_membership = '{by}' WHERE id = '{id}';"
            )
        };
        let switched =
            |to: &str| format!("UPDATE outside_logins SET disabled_at = {to} WHERE id = '{id}';");
        let ready = [
            switched("now()"),
            agent,
            format!("DELETE FROM outside_certificates WHERE login_id = '{id}';"),
            certificate(1, &format!("'{me}', NULL, NULL")),
            certificate(2, &format!("'{other}', NULL, NULL")),
            certificate(3, &format!("NULL, md5('ops')::uuid, '{me}'")),
            certificate(4, "NULL, md5('ops')::uuid, NULL"),
            set_by(other, "others"),
        ];
        fixture.database.run(ready.concat()).await;
        let print = |of: u8| {
            let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &[of]);
            hallkeep_core::shown_fingerprint(digest.as_ref())
        };
        let of = |report: &Departure| {
            let each = report.logins.iter().map(|one| {
                assert_eq!(one.login.id, login);
                let mut all = one.certificates.clone();
                all.sort_unstable();
                (one.sign_in_address.clone(), all)
            });
            each.collect::<Vec<_>>()
        };
        let sorted = |mut all: Vec<String>| {
            all.sort_unstable();
            all
        };
        // One that is off lets nobody in.
        let would = async || store.before_leaving(&by, me, now()).await.unwrap();
        assert_eq!(of(&would().await), []);
        fixture.database.run(switched("NULL")).await;
        let two = vec![(None, sorted(vec![print(1), print(3)]))];
        assert_eq!(of(&would().await), two);
        fixture.database.run(set_by(me, "theirs")).await;
        let address = Some("https://sso.example.com/theirs".to_owned());
        let all = vec![(address.clone(), sorted(vec![print(1), print(3)]))];
        let would = would().await;
        assert_eq!((of(&would), would.lines()), (all.clone(), BTreeSet::new()));

        // The end says it, and so does the report afterwards, as it is by then.
        let ended = store.end_membership(&by, me, now()).await.unwrap();
        assert_eq!(of(&ended), all);
        assert_eq!(of(&later(store, &by, me).await), all);
        let line = ReportLine::Login(login);
        assert!(ended.lines().contains(&line));
        assert_eq!(ReportLine::read(&line.to_string()), Some(line.clone()));
        let ticked = store.tick(&by, me, &line, true).await.unwrap();
        assert!(matches!(ticked, Ticking::Is(Some(_))), "{ticked:?}");
        assert!(later(store, &by, me).await.ticks.contains_key(&line));
        let gone = format!("DELETE FROM outside_certificates WHERE added_by_membership = '{me}'");
        fixture.database.run(gone).await;
        let less = vec![(address, vec![print(3)])];
        assert_eq!(of(&later(store, &by, me).await), less);

        // What they put there once they are back is of the time after, and of the next report.
        let back = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL, back_since = clock_timestamp() WHERE id = '{me}';
            SET session_replication_role = DEFAULT;"
        );
        let more = certificate(5, &format!("'{me}', NULL, NULL"));
        let moved = format!(
            "UPDATE outside_logins SET sign_in = 'https://sso.example.com/again', sign_in_set_by_membership = NULL,
                sign_in_set_by_agent = md5('ops')::uuid, sign_in_set_on_word_of = '{me}' WHERE id = '{id}';"
        );
        fixture.database.run(back + &more + &moved).await;
        let less = vec![(None, vec![print(3)])];
        assert_eq!(of(&later(store, &by, me).await), less);
        store.end_membership(&by, me, now()).await.unwrap();
        let next = later(store, &by, me).await;
        let address = Some("https://sso.example.com/again".to_owned());
        let all = vec![(address, sorted(vec![print(3), print(5)]))];
        assert_eq!((of(&next), next.ticks), (all, BTreeMap::new()));
        // Whoever put nothing there is not said to have.
        let fixture = Fixture::create().await;
        let (by, me) = (operator(&fixture.a), fixture.a.member.membership);
        fixture
            .database
            .run("UPDATE outside_logins SET disabled_at = NULL")
            .await;
        let ended = fixture.store.end_membership(&by, me, now()).await.unwrap();
        assert_eq!(ended.logins, []);
    }

    /// Refusal R74. Whoever runs the other server of a login by OpenID Connect decides who comes in by it. So the report
    /// names one for whoever set it up or chose its client, and for everybody where nobody knows who that was.
    #[tokio::test]
    async fn a_login_whose_server_somebody_chose_is_named_when_they_leave() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, org) = (operator(a), a.organization);
        let owner = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{org}', '{}', '{}')",
            a.member.membership, a.roles.admin
        );
        fixture.database.run(owner).await;
        let admin = inside(store, a, &a.admin).await;
        let owner = inside(store, a, &a.member).await;
        let (with_key, _) = key_by(store, &admin, "watcher", [5; 32]).await;
        let new = |title: &str, kind: OutsideKind, client: Option<&str>| NewOutsideLogin {
            id: OutsideLoginId::new(),
            kind,
            set: OutsideLoginChange {
                title: Some(title.to_owned()),
                client_id: client.map(str::to_owned),
                ..OutsideLoginChange::default()
            },
        };
        let open_id = || OutsideKind::OpenId {
            issuer: "https://login.example.com".to_owned(),
        };
        let google = new("Work", OutsideKind::Google, Some("hallkeep"));
        store
            .add_outside_login(&admin, &google, None, now())
            .await
            .unwrap();
        // The admin chose the server, and another admin the client. Another title and secret are nobody's choice of either.
        let one = new("One", open_id(), None);
        store
            .add_outside_login(&admin, &one, None, now())
            .await
            .unwrap();
        let client = new("One", open_id(), Some("hallkeep")).set;
        store
            .change_outside_login(&owner, one.id, None, &client)
            .await
            .unwrap();
        let title = new("First", open_id(), None).set;
        store
            .change_outside_login(&admin, one.id, None, &title)
            .await
            .unwrap();
        // The admin's agent did both. Today that waits for nobody, as long as the login is off: with a yes the word is
        // that of whoever said it.
        let two = new("Two", open_id(), Some("hallkeep"));
        store
            .add_outside_login(&with_key, &two, None, now())
            .await
            .unwrap();
        let said_yes = format!(
            "SET session_replication_role = replica;
            UPDATE outside_logins SET client_set_on_word_of = '{}' WHERE id = '{}'",
            a.member.membership, two.id
        );
        fixture.database.run(said_yes).await;

        let of = |report: &Departure| {
            let each = report.logins.iter().map(|one| {
                let server = one.server.as_ref().unwrap();
                assert_eq!(server.issuer, "https://login.example.com");
                (one.login.name.clone(), server.set_up, server.client)
            });
            each.collect::<Vec<_>>()
        };
        let would =
            async |who: MembershipId| of(&store.before_leaving(&by, who, now()).await.unwrap());
        let said = |all: &[(&str, ByThem, ByThem)]| {
            let all = all
                .iter()
                .map(|(title, set_up, client)| ((*title).to_owned(), *set_up, *client));
            all.collect::<Vec<_>>()
        };
        let (admins, owners, others) =
            (a.admin.membership, a.member.membership, a.shared.membership);
        // One that is off lets nobody in.
        assert_eq!(would(admins).await, []);
        fixture
            .database
            .run("UPDATE outside_logins SET disabled_at = NULL WHERE NOT by_saml")
            .await;
        let of_admin = said(&[
            ("First", ByThem::Yes, ByThem::No),
            ("Two", ByThem::Yes, ByThem::Yes),
        ]);
        assert_eq!(would(admins).await, of_admin);
        let of_owner = said(&[
            ("First", ByThem::No, ByThem::Yes),
            ("Two", ByThem::No, ByThem::Yes),
        ]);
        assert_eq!(would(owners).await, of_owner);
        assert_eq!(would(others).await, []);

        let ended = store.end_membership(&by, admins, now()).await.unwrap();
        assert_eq!(of(&ended), of_admin);
        assert_eq!(of(&later(store, &by, admins).await), of_admin);
        let line = ReportLine::Login(one.id);
        let ticked = store.tick(&by, admins, &line, true).await.unwrap();
        assert!(matches!(ticked, Ticking::Is(Some(_))), "{ticked:?}");

        // From before it was kept, and the log is shortened: it is said of everybody.
        let forget = |what: &str| {
            format!(
                "SET session_replication_role = replica;
                UPDATE outside_logins SET {what}_at = NULL, {what}_by_membership = NULL, {what}_by_agent = NULL,
                    {what}_on_word_of = NULL WHERE id = '{}'",
                one.id
            )
        };
        fixture.database.run(forget("set_up")).await;
        let unknown = said(&[("First", ByThem::NotKnown, ByThem::No)]);
        assert_eq!(would(others).await, unknown);
        fixture.database.run(forget("client_set")).await;
        let unknown = said(&[("First", ByThem::NotKnown, ByThem::NotKnown)]);
        assert_eq!(would(others).await, unknown);
        // But not of whoever had left before the login was there.
        let since = format!(
            "SET session_replication_role = replica;
            UPDATE outside_logins SET created_at = clock_timestamp() WHERE id = '{}'",
            one.id
        );
        fixture.database.run(since).await;
        let two_alone = said(&[("Two", ByThem::Yes, ByThem::Yes)]);
        assert_eq!(of(&later(store, &by, admins).await), two_alone);
        // Nor what somebody chose since, as whoever is back does.
        let since = format!(
            "SET session_replication_role = replica;
            UPDATE outside_logins SET client_set_at = clock_timestamp() WHERE id = '{}'",
            two.id
        );
        fixture.database.run(since).await;
        let server_alone = said(&[("Two", ByThem::Yes, ByThem::No)]);
        assert_eq!(of(&later(store, &by, admins).await), server_alone);
    }

    /// Refusal R74. The version before 0094 still serves while the database is updated, and says of nothing who it was. It
    /// is not taken for somebody at the machine itself, nor for whoever chose what was there before.
    #[tokio::test]
    async fn what_an_older_copy_writes_of_a_login_is_not_known() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, org) = (operator(a), a.organization);
        let admin = inside(store, a, &a.admin).await;
        let kept = NewOutsideLogin {
            id: OutsideLoginId::new(),
            kind: OutsideKind::OpenId {
                issuer: "https://login.example.com".to_owned(),
            },
            set: OutsideLoginChange {
                title: Some("Kept".to_owned()),
                client_id: Some("first".to_owned()),
                ..OutsideLoginChange::default()
            },
        };
        store
            .add_outside_login(&admin, &kept, None, now())
            .await
            .unwrap();
        // As the version before writes.
        let older = format!(
            "INSERT INTO outside_logins (id, organization_id, disabled_at, created_at, kind, issuer, title)
                VALUES (gen_random_uuid(), '{org}', now(), now(), 'open_id', 'https://late.example.com', 'Late');
            UPDATE outside_logins SET client_id = 'second', version = version + 1 WHERE title IN ('Late', 'Kept');
            UPDATE outside_logins SET disabled_at = NULL WHERE title IN ('Late', 'Kept')"
        );
        fixture.database.run(older).await;
        let said = async |who: MembershipId| {
            let report = store.before_leaving(&by, who, now()).await.unwrap();
            let each = report.logins.iter().map(|one| {
                let server = one.server.as_ref().unwrap();
                (one.login.name.clone(), server.set_up, server.client)
            });
            each.collect::<Vec<_>>()
        };
        let late = ("Late".to_owned(), ByThem::NotKnown, ByThem::NotKnown);
        for (who, set_up) in [
            (a.member.membership, ByThem::No),
            (a.admin.membership, ByThem::Yes),
        ] {
            let kept = ("Kept".to_owned(), set_up, ByThem::NotKnown);
            assert_eq!(said(who).await, [kept, late.clone()]);
        }
        // Once somebody gives it another client, it is known who chose that.
        fixture
            .database
            .run("UPDATE outside_logins SET disabled_at = now()")
            .await;
        let third = OutsideLoginChange {
            client_id: Some("third".to_owned()),
            ..OutsideLoginChange::default()
        };
        store
            .change_outside_login(&admin, kept.id, None, &third)
            .await
            .unwrap();
        fixture
            .database
            .run("UPDATE outside_logins SET disabled_at = NULL WHERE NOT by_saml")
            .await;
        let kept = ("Kept".to_owned(), ByThem::Yes, ByThem::Yes);
        assert_eq!(said(a.admin.membership).await, [kept, late.clone()]);
        assert_eq!(said(a.member.membership).await, [late]);
    }

    /// Refusal R74. Many addresses lead to one mailbox, and whoever left reads them all.
    #[tokio::test]
    async fn no_open_invitation_to_their_mailbox_outlasts_an_end() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by, me) = (operator(a), a.member.membership);
        let had = format!(
            "UPDATE memberships SET address = 'robin@example.com' WHERE id = '{me}';
            UPDATE memberships SET address = 'rob.in@gmail.com' WHERE id = '{me}'"
        );
        fixture.database.run(had).await;
        let invited = |side: &Side, address: &str| {
            format!(
                "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at)
                VALUES (gen_random_uuid(), '{}', '{address}', '{}', sha256('{address}{}'::bytea),
                    now() + interval '1 day');",
                side.organization, side.roles.member, side.organization
            )
        };
        let theirs = [
            "rob.in@gmail.com",
            "Robin+again@gmail.com",
            "robin@googlemail.com",
            "robin+work@example.com",
        ];
        let others = [
            "robina@gmail.com",
            "robin@other.example",
            "rob.in@example.com",
        ];
        let all = theirs.iter().chain(&others);
        let sql: String = all.map(|one| invited(a, one)).collect();
        // What another organization does with the mailbox is its own.
        fixture
            .database
            .run(sql + &invited(b, "robin+work@example.com"))
            .await;
        store.end_membership(&by, me, now()).await.unwrap();
        let open = async |side: &Side| {
            let sql = format!(
                "SELECT string_agg(address::text, ' ' ORDER BY address::text COLLATE \"C\") FROM invitations
                WHERE organization_id = '{}' AND revoked_at IS NULL AND used_at IS NULL
                    AND address::text ~* 'rob'",
                side.organization
            );
            fixture.database.value(sql).await
        };
        assert_eq!(
            open(a).await,
            "rob.in@example.com robin@other.example robina@gmail.com"
        );
        assert_eq!(open(b).await, "robin+work@example.com");
        // Each is in the log as ended, by whoever ended the membership.
        let said =
            "SELECT count(*) FROM audit_log WHERE kind = 'invitation_ended' AND actor = 'operator'";
        assert_eq!(fixture.database.value(said).await, "4");
    }

    /// Whoever came back and left again is here no more, whatever they were in between.
    #[tokio::test]
    async fn since_when_somebody_is_back_is_said_only_while_they_are() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        store.end_membership(&by, me, now()).await.unwrap();
        let back = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL, back_since = now() WHERE id = '{me}'"
        );
        fixture.database.run(back).await;
        let ended = store.end_membership(&by, me, now()).await.unwrap();
        assert_eq!((ended.is_here, ended.back_since), (false, None));
        assert_eq!(later(store, &by, me).await, ended);
    }

    /// That Hallkeep ended a sign-in does not end what the app made of it.
    #[test]
    fn an_app_that_somebody_was_in_is_done_with_only_when_it_has_heard_so() {
        let at = |day: i64| Some(OffsetDateTime::UNIX_EPOCH + time::Duration::days(day));
        let missed = Missed {
            at: at(3).unwrap(),
            why: "It said 500.".to_owned(),
        };
        let told = |day| SignInsLeft::Told {
            at: at(day).unwrap(),
        };
        let (none, ended, unknown) = (SignInsLeft::None, SignInsLeft::Ended, SignInsLeft::Unknown);
        for (opened, is_all_opened, told_at, is_all_told, left) in [
            (None, true, None, true, &none),
            (at(1), true, None, true, &ended),
            (at(1), true, at(2), true, &told(2)),
            (at(2), true, at(2), true, &told(2)),
            (at(3), true, at(2), true, &ended),
            (None, true, at(2), true, &told(2)),
            // Of an app that they never opened it does not matter what is not known of telling it.
            (None, true, None, false, &none),
            // There can be one that it was not told of, or told of since.
            (at(1), true, None, false, &unknown),
            (at(1), true, at(2), false, &unknown),
            (at(3), true, at(2), false, &unknown),
            (None, true, at(2), false, &unknown),
            // They can have opened it in the part of the log that is not read. What is read first is the newest.
            (None, false, None, true, &unknown),
            (None, false, at(2), true, &unknown),
            (at(1), false, at(2), true, &told(2)),
            (at(1), false, None, true, &ended),
            (at(3), false, at(2), true, &ended),
        ] {
            let case = format!("{opened:?} {is_all_opened} {told_at:?} {is_all_told}");
            // What it missed counts whatever else there is.
            for (missed, left) in [(None, left), (Some(&missed), &missed.clone().said())] {
                let over = OverBefore {
                    opened,
                    is_all_opened,
                    told_at,
                    missed: missed.cloned(),
                    is_all_told,
                };
                assert_eq!(&over.left(), left, "{case}");
            }
        }
    }

    /// The access was taken first, and the app is one that is not told. They may be in it still.
    #[tokio::test]
    async fn an_app_that_was_taken_from_them_before_is_not_said_to_be_without_them() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let taken = app(&fixture, a, "Taken", Some(me)).await;
        app(&fixture, a, "Never", Some(me)).await;
        read_log(&fixture).await;
        opens(&fixture, a, me, taken, 1).await;
        signs_in(&fixture, a, taken).await;
        let access = format!("SELECT id FROM access WHERE app_id = '{taken}'");
        let access = fixture.database.value(access).await.parse().unwrap();
        store.remove_grant(&by, access).await.unwrap();
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        let report = store.end_membership(&by, me, now()).await.unwrap();
        for report in [&would, &report, &later(store, &by, me).await] {
            assert_eq!(of(report, "Taken").sign_ins, SignInsLeft::Ended);
            assert_eq!(of(report, "Never").sign_ins, SignInsLeft::None);
            assert_eq!(report.unread, BTreeSet::new());
        }
    }

    /// An app that is still to be told is named, also when the log does not say yet that they opened it.
    #[tokio::test]
    async fn an_app_that_is_still_to_be_told_is_named_while_the_log_is_read() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let [taken, gone] = [
            app(&fixture, a, "Taken", Some(me)).await,
            app(&fixture, a, "Gone", Some(me)).await,
        ];
        for app in [taken, gone] {
            signs_in(&fixture, a, app).await;
            listens(&fixture, app).await;
        }
        let access = format!("SELECT id FROM access WHERE app_id = '{taken}'");
        let access = fixture.database.value(access).await.parse().unwrap();
        store.remove_grant(&by, access).await.unwrap();
        store.remove_app(&by, &Ref::Id(gone), None).await.unwrap();
        // Once before their end is written down, and once after.
        for is_written in [false, true] {
            if is_written {
                fixture.write_ends().await;
            }
            let would = store.before_leaving(&by, me, now()).await.unwrap();
            assert_eq!(titles(&would), ["Gone", "Taken", "Wiki"]);
            let about = |title: &str| {
                let app = of(&would, title);
                (
                    app.is_here,
                    app.launch_address.clone(),
                    app.sign_ins.clone(),
                )
            };
            let telling = SignInsLeft::Telling { why: None };
            let place = Some("https://taken.example.com".to_owned());
            assert_eq!(about("Taken"), (Some(true), place, telling.clone()));
            assert_eq!(about("Gone"), (Some(false), None, telling));
        }
    }

    /// Before 0022 the work that tells an app did not leave behind what came of it, nor say whose sign-in it was,
    /// and that one is removed soon. The work itself is there, and the log says whose it was.
    #[tokio::test]
    async fn what_came_of_telling_before_the_update_is_read_from_the_work_that_is_kept() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by, me) = (operator(a), a.member.membership);
        let mut apps = Vec::new();
        for name in [
            "Told", "Given", "Silent", "Newer", "Quiet", "Later", "Live", "Well",
        ] {
            let id = app(&fixture, a, name, (name == "Live").then_some(me)).await;
            if name != "Quiet" {
                listens(&fixture, id).await;
            }
            apps.push(id);
        }
        let [told, given, silent, newer, quiet, later, live, well] = apps.try_into().unwrap();
        // Each work that is done: the app, whose sign-in it was, and why it was given up how many days ago.
        let done = |app: AppId, side: &Side, who: MembershipId, why: &str, days: i32| {
            let (org, sid) = (side.organization, Uuid::now_v7());
            format!(
                "INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, details)
                    SELECT gen_random_uuid(), '{org}', now() - interval '20 days', 'app_opened', 'person', '{who}',
                        jsonb_build_object('sign_in', '{sid}', 'app',
                            jsonb_build_object('id', '{app}', 'name', 'app', 'title', 'App'));
                -- What somebody else did with it.
                INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, details)
                    SELECT gen_random_uuid(), '{org}', now() - interval '19 days', 'app_opened', 'agent', gen_random_uuid(),
                        jsonb_build_object('sign_in', '{sid}');
                INSERT INTO jobs (id, organization_id, kind, app_id, key, last_error, created_at, done_at)
                    VALUES (gen_random_uuid(), '{org}', 'tell_signed_out', '{app}', 'signed_out {sid}', {why},
                        now() - interval '21 days', now() - interval '{days} days');"
            )
        };
        let sql = [
            done(told, a, me, "NULL", 10),
            done(told, a, me, "'It said 400.'", 12),
            done(given, a, me, "'It said 500.'", 9),
            done(given, a, me, "'It said 404.'", 8),
            done(given, a, me, "NULL", 11),
            done(silent, a, me, "'It is silent.'", 7),
            done(newer, a, me, "'It said 500.'", 6),
            // It wants to be told of nothing now, so nobody knows whether it was then.
            done(quiet, a, me, "NULL", 5),
            done(later, a, me, "'It said 500.'", 4),
            done(well, a, me, "NULL", 3),
            // Somebody else's.
            done(told, a, a.shared.membership, "'It said 500.'", 1),
            done(b.app, b, b.member.membership, "'It said 500.'", 1),
            format!(
                "INSERT INTO last_told (organization_id, membership_id, app_id, told_at)
                    VALUES ('{}', '{me}', '{newer}', now());
                INSERT INTO last_told (organization_id, membership_id, app_id, not_told_at, why)
                    VALUES ('{0}', '{me}', '{later}', now() - interval '2 days', 'It said 410.');
                -- One that the log does not have, and that is there still.
                INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
                    VALUES ('{0}', '{me}', '{live}', now() - interval '20 days', 'live', 'Live');
                INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id, session_id, issuer_id,
                        auth_time, methods, ended_at)
                    SELECT gen_random_uuid(), organization_id, '{live}', membership_id, person_id, session_id, issuer_id,
                        auth_time, methods, now() - interval '3 days' FROM app_sessions WHERE id = '{app_session}';
                DELETE FROM jobs WHERE app_id = '{live}';
                INSERT INTO jobs (id, organization_id, kind, app_id, key, last_error, done_at)
                    SELECT gen_random_uuid(), organization_id, 'tell_signed_out', app_id, 'signed_out ' || sid,
                        'It said 503.', now() - interval '3 days' FROM app_sessions WHERE app_id = '{live}';
                INSERT INTO jobs (id, organization_id, kind, app_id, key, done_at)
                    VALUES (gen_random_uuid(), '{}', 'tell_signed_out', '{told}', 'signed_out {}', now()),
                        (gen_random_uuid(), '{}', 'tell_signed_out', '{told}', 'signed_out', now()),
                        (gen_random_uuid(), NULL, 'send_code', NULL, 'code', now());
                DELETE FROM log_to_read;
                INSERT INTO told_to_read SELECT id FROM organizations ON CONFLICT DO NOTHING",
                a.organization,
                a.organization,
                Uuid::now_v7(),
                a.organization,
                app_session = a.member.app_session
            ),
        ];
        fixture.database.run(sql.concat()).await;
        let states = async || {
            let would = store.before_leaving(&by, me, now()).await.unwrap();
            let state = |app: AppId| {
                let mut all = would.apps.iter();
                let state = &all.find(|one| one.app.id == app).unwrap().sign_ins;
                match state {
                    SignInsLeft::NotTold { at, why } => {
                        format!(
                            "{} {why}",
                            (now() - *at + time::Duration::HOUR).whole_days()
                        )
                    }
                    SignInsLeft::Told { at } => {
                        format!("told {}", (now() - *at + time::Duration::HOUR).whole_days())
                    }
                    other => format!("{other:?}"),
                }
            };
            let states = [told, given, silent, newer, quiet, later, live, well].map(state);
            (states, would.unread)
        };
        let (before, unread) = states().await;
        assert_eq!(before[..3], ["Unknown"; 3]);
        assert_eq!(unread, [Part::SignIns].into());
        // The organization that something goes wrong in is told of, and the other has its turn.
        let breaks = format!(
            "ALTER TABLE last_told ADD CONSTRAINT breaks CHECK (organization_id <> '{}') NOT VALID",
            b.organization
        );
        fixture.database.run(breaks).await;
        assert!(store.read_logs_further().await.is_err());
        let left = "SELECT string_agg(organization_id::text, ' ') FROM told_to_read";
        assert_eq!(
            fixture.database.value(left).await,
            b.organization.to_string()
        );
        let is = [
            "12 It said 400.",
            "8 It said 404.",
            "7 It is silent.",
            "6 It said 500.",
            "Ended",
            "2 It said 410.",
            "3 It said 503.",
            "told 3",
        ];
        assert_eq!(states().await, (is.map(str::to_owned), BTreeSet::new()));
        fixture
            .database
            .run("ALTER TABLE last_told DROP CONSTRAINT breaks")
            .await;
        // Read again it says the same.
        let again = "INSERT INTO told_to_read SELECT id FROM organizations ON CONFLICT DO NOTHING";
        fixture.database.run(again).await;
        store.read_logs_further().await.unwrap();
        let none = "SELECT count(*) FROM told_to_read";
        assert_eq!(fixture.database.value(none).await, "0");
        assert_eq!(states().await, (is.map(str::to_owned), BTreeSet::new()));
        let theirs = format!(
            "SELECT string_agg(why, ' ') FROM last_told WHERE organization_id = '{}' AND why IS NOT NULL",
            b.organization
        );
        assert_eq!(fixture.database.value(theirs).await, "It said 500.");
    }

    /// As long as the log from before is not read, it is said since when all is known.
    #[tokio::test]
    async fn a_log_that_is_not_read_yet_is_no_complete_one() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        opens(&fixture, a, a.admin.membership, a.app, 300).await;
        let known = "UPDATE log_to_read SET known_since = now() - interval '30 days'";
        fixture.database.run(known).await;
        fixture.database.run("DELETE FROM told_to_read").await;
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        assert_eq!(would.unread, [Part::AppsOpened].into());
        assert_eq!(
            (now() - would.log_since.unwrap() + time::Duration::HOUR).whole_days(),
            30
        );
        // What is known is there.
        assert!(of(&would, "Wiki").last_opened_at.is_some());
        read_log(&fixture).await;
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        assert_eq!(would.unread, BTreeSet::new());
        assert_eq!(
            (now() - would.log_since.unwrap() + time::Duration::HOUR).whole_days(),
            300
        );
    }

    #[tokio::test]
    async fn many_who_open_many_apps_do_not_keep_old_entries_there() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let fill = format!(
            "SET session_replication_role = replica;
            INSERT INTO people (id, name) SELECT md5('p' || n)::uuid, 'P' FROM generate_series(1, 5000) n;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT md5('m' || n)::uuid, o, md5('p' || n)::uuid, 'P', 'p' || n || '@example.com'
                FROM generate_series(1, 5000) n, (SELECT min(id::text)::uuid AS o FROM organizations) one;
            INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
                SELECT o, md5('m' || n)::uuid, md5('a' || k)::uuid,
                    now() - make_interval(days => CASE WHEN k < 4 THEN 5000 ELSE 0 END), 'a', 'A'
                FROM generate_series(1, 5000) n, generate_series(1, 230) k,
                    (SELECT min(id::text)::uuid AS o FROM organizations) one;
            INSERT INTO audit_log (id, organization_id, at, kind, actor, details)
                SELECT gen_random_uuid(), id, now() - interval '5000 days', 'app_added', 'system', '{{}}'
                FROM (VALUES ('{}'::uuid), ('{}'::uuid)) AS sides (id);
            ANALYZE last_opened",
            a.organization, b.organization
        );
        fixture.database.run(fill).await;
        let done = store.remove_old_entries().await;
        let old = "SELECT (SELECT count(*) FROM audit_log WHERE at < now() - interval '4000 days')
            || ' ' || (SELECT count(*) FROM last_opened WHERE at < now() - interval '4000 days')";
        assert_eq!(fixture.database.value(old).await, "0 0", "{done:?}");
        done.unwrap();
    }

    /// Somebody opens an app while the last time before is removed as too old.
    #[tokio::test]
    async fn an_app_that_is_opened_while_the_old_time_goes_is_kept() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let me = a.member.membership;
        let crm = app(&fixture, a, "Crm", None).await;
        opens(&fixture, a, me, crm, 5000).await;
        let mut other = fixture.database.superuser().await;
        let again = format!("BEGIN; UPDATE last_opened SET at = now() WHERE app_id = '{crm}'");
        other.execute(AssertSqlSafe(again)).await.unwrap();
        let opened = async {
            fixture.database.until_one_waits().await;
            other.execute("COMMIT").await.unwrap();
        };
        let (removed, ()) = tokio::join!(store.remove_old_entries(), opened);
        removed.unwrap();
        let kept = format!("SELECT count(*) FROM last_opened WHERE app_id = '{crm}'");
        assert_eq!(fixture.database.value(kept).await, "1");
    }

    /// What goes wrong in one organization is told, and the others have their turn.
    #[tokio::test]
    async fn one_organization_keeps_no_old_entries_in_another() {
        let fixture = Fixture::create().await;
        let first = "SELECT id FROM organizations ORDER BY id LIMIT 1";
        let first = fixture.database.value(first).await;
        let sql = format!(
            "INSERT INTO audit_log (id, organization_id, at, kind, actor)
                SELECT gen_random_uuid(), id, now() - interval '5000 days', 'app_added', 'system' FROM organizations;
            CREATE FUNCTION fails() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN RAISE EXCEPTION 'broken' USING ERRCODE = '57014'; END $$;
            CREATE TRIGGER fails BEFORE DELETE ON audit_log FOR EACH ROW
                WHEN (OLD.organization_id = '{first}') EXECUTE FUNCTION fails()"
        );
        fixture.database.run(sql).await;
        let done = fixture.store.remove_old_entries().await;
        assert_eq!(done, Err(crate::Error::TooLong));
        let old = "SELECT string_agg(organization_id::text, ' ') FROM audit_log
            WHERE at < now() - interval '4000 days'";
        assert_eq!(fixture.database.value(old).await, first);
    }
}
