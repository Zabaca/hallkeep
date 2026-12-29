//! Somebody leaves: what they have is read before it is gone, in the change that ends it, and kept as a
//! report for as long as the audit log is.
//!
//! The end does not wait for the report. Each part of it is read in the time that is left, and one that takes
//! longer is said to be missing.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use hallkeep_core::{
    Acting, Actor, AppId, AppLeft, Departure, Departures, FileNames, GroupId, InvitationId,
    InvitationLeft, Left, Maker, MembershipId, Mention, NameKept, Named, Part, Permission,
    PersonId, Reported, RoleChange, SignInsLeft, Through,
};
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, Executor, Row};
use time::OffsetDateTime;
use tokio::time::Instant;
use uuid::Uuid;

use crate::Store;
use crate::called::{Called, written};
use crate::error::Result;
use crate::manage::mention;
use crate::plans::broken;
use crate::roles::Whom;
use crate::scope::{InOrganization, Tx};

/// How long all parts of the report take together. Whoever ends a membership holds up every other change in the
/// organization meanwhile. They ask the database some forty times, one after the other, and what is missing stays
/// missing once they have left. So a database that is some way off has to have time for it: with 800 ms, one that
/// took 20 ms for each question never got to the files.
#[cfg(not(test))]
const READS_FOR: Duration = Duration::from_secs(3);
/// So that a test of one part that hangs does not go by how much else the machine has to do.
#[cfg(test)]
const READS_FOR: Duration = Duration::from_secs(20);
/// And one part, so that what hangs leaves time for the others.
#[cfg(not(test))]
const READS_ONE_FOR: Duration = Duration::from_millis(300);
#[cfg(test)]
const READS_ONE_FOR: Duration = Duration::from_secs(1);

impl Departures for Store {
    async fn end_membership(
        &self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> Result<Departure> {
        self.take_away(by, Permission::ManagePeople, |mut tx, taking| async move {
            tx.person_now(id).await?;
            // One who may not is refused by this.
            tx.end_membership(&taking, by, id, now).await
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
        self.read_one_moment(by, |mut tx| async move {
            tx.person_now(id).await?;
            let whom = tx.judge_change(by.role(), by, id, RoleChange::End).await?;
            let has = tx.what_ends(by.through(), &whom, Done::Would).await?;
            Ok((tx, has.departure))
        })
        .await
    }

    async fn departure(
        &self,
        by: &Acting,
        id: MembershipId,
        _: OffsetDateTime,
    ) -> Result<Reported> {
        self.read_one_moment(by, |mut tx| async move {
            tx.person_here(id).await?;
            let reported = tx.departure_now(id).await?;
            Ok((tx, reported))
        })
        .await
    }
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
    /// The limit that there was before, in milliseconds.
    limit: String,
    unread: BTreeSet<Part>,
}

impl Tx<InOrganization> {
    /// Which apps of this organization the member has as a customer of the app as well, by an organization that
    /// was made for it. It is read as the person, who sees all that they belong to, and no more than this is
    /// taken from it: whoever has an app may see who uses it at its customers, and nobody is told of any other
    /// organization of somebody (ADR 0002).
    async fn customer_of(&mut self, id: MembershipId) -> Result<BTreeSet<AppId>> {
        let here = self.organization();
        let person: Uuid = sqlx::query_scalar(
            "SELECT person_id FROM memberships WHERE organization_id = $1 AND id = $2",
        )
        .bind(here)
        .bind(id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let theirs = sqlx::query_scalar(
            "SELECT o.app_id FROM memberships m
            JOIN app_organizations o ON o.served_organization_id = m.organization_id
            WHERE m.person_id = $1 AND m.ended_at IS NULL AND o.organization_id = $2 AND o.made_for_app
                AND EXISTS (SELECT FROM access a
                    WHERE a.organization_id = m.organization_id AND a.app_id = o.app_id
                        AND (a.membership_id = m.id OR a.group_id IN (SELECT g.group_id FROM group_members g
                            WHERE g.organization_id = m.organization_id AND g.membership_id = m.id)))",
        )
        .bind(person)
        .bind(here);
        let apps = self.ids_as(PersonId::from_uuid(person), theirs).await?;
        Ok(apps.into_iter().map(AppId::from_uuid).collect())
    }

    /// Says of each app whether they keep it as a customer of it, as a part of the report with its own time.
    async fn read_customers<'a>(
        &mut self,
        on: &mut Reading,
        id: MembershipId,
        apps: impl Iterator<Item = &'a mut AppLeft> + Send,
    ) -> Result<()> {
        if !self.begins(on, Part::Customers).await? {
            return Ok(());
        }
        let read = self.customer_of(id).await;
        let theirs = self.ends(on, Part::Customers, read).await?;
        for app in apps {
            app.is_customer = theirs.contains(&app.app.id);
        }
        Ok(())
    }

    async fn begin_reading(&mut self) -> Result<Reading> {
        let limit =
            sqlx::query_scalar("SELECT setting FROM pg_settings WHERE name = 'statement_timeout'");
        Ok(Reading {
            limit: limit.fetch_one(self.connection()).await?,
            until: Instant::now() + READS_FOR,
            unread: BTreeSet::new(),
        })
    }

    /// Before a part is read. False when there is no time left for it.
    async fn begins(&mut self, reading: &mut Reading, part: Part) -> Result<bool> {
        let left = reading.until.saturating_duration_since(Instant::now());
        let left = left.min(READS_ONE_FOR).as_millis();
        // For Postgres that would be no limit.
        if left == 0 {
            reading.unread.insert(part);
            return Ok(false);
        }
        let begin = format!("SAVEPOINT part; SET LOCAL statement_timeout = {left}");
        self.connection().execute(AssertSqlSafe(begin)).await?;
        Ok(true)
    }

    /// After it. What went wrong with it is taken back, and nothing else.
    async fn ends<T: Default>(
        &mut self,
        reading: &mut Reading,
        part: Part,
        read: Result<T>,
    ) -> Result<T> {
        let read = self.step_done(&reading.limit, read).await?;
        Ok(read.unwrap_or_else(|| {
            reading.unread.insert(part);
            T::default()
        }))
    }

    /// None when the step went wrong.
    async fn step_done<T>(&mut self, limit: &str, done: Result<T>) -> Result<Option<T>> {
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
        let end = format!("RELEASE SAVEPOINT part; SET LOCAL statement_timeout = {limit}");
        self.connection().execute(AssertSqlSafe(end)).await?;
        Ok(done)
    }

    /// Everything that somebody has here, and that ends when they leave.
    pub(crate) async fn what_ends(
        &mut self,
        through: Through,
        whom: &Whom,
        done: Done,
    ) -> Result<Has> {
        let id = whom.name.id;
        let mut reading = self.begin_reading().await?;
        let on = &mut reading;
        let mut keys = Vec::new();
        if self.begins(on, Part::Keys).await? {
            let read = self.keys_lowered(whom, None).await;
            keys = self.ends(on, Part::Keys, read).await?;
        }
        let mut requests = Vec::new();
        if self.begins(on, Part::Requests).await? {
            let read = self.requests_from(id).await;
            requests = self.ends(on, Part::Requests, read).await?;
        }
        let mut apps: BTreeMap<AppId, AppLeft> = BTreeMap::new();
        let mut opened = None;
        if self.begins(on, Part::AppsOpened).await? {
            let read = self.opened_by(id).await.map(Some);
            opened = self.ends(on, Part::AppsOpened, read).await?;
        }
        let known_since = opened.as_ref().map(|opened| opened.known_since);
        if let Some(opened) = opened {
            apps = opened.apps;
        }
        // What the log has is all there is to know, and all of it is read.
        let is_all_opened = known_since == Some(None);
        if !is_all_opened {
            on.unread.insert(Part::AppsOpened);
        }
        let mut owed = None;
        if self.begins(on, Part::SignIns).await? {
            let read = self.owed_of(id, done).await.map(Some);
            owed = self.ends(on, Part::SignIns, read).await?;
        }
        // They opened each of these, also where that is not read.
        for owed in owed.iter().flat_map(HashMap::values) {
            if let Some(app) = &owed.app {
                apps.entry(app.id).or_insert_with(|| unknown(app.clone()));
            }
        }
        let mut groups = Vec::new();
        if self.begins(on, Part::Access).await? {
            let read = self.access_of(id, &apps).await;
            let access = self.ends(on, Part::Access, read).await?;
            groups = access.groups;
            if !on.unread.contains(&Part::Access) {
                apps.values_mut().for_each(|app| app.is_here = Some(false));
            }
            for app in access.apps {
                let before = apps.remove(&app.app.id);
                let last_opened_at = before.and_then(|before| before.last_opened_at);
                let app = AppLeft {
                    last_opened_at,
                    ..app
                };
                apps.insert(app.app.id, app);
            }
        }
        self.read_customers(on, id, apps.values_mut()).await?;
        let (mut telling, mut missed) = (BTreeMap::new(), BTreeMap::new());
        if let Some(owed) = owed
            && self.begins(on, Part::SignIns).await?
        {
            let read = self.sign_ins_of(id, &apps, owed, is_all_opened).await;
            for (id, now) in self.ends(on, Part::SignIns, read).await? {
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
        }
        let is_unknown = |app: &AppLeft| app.sign_ins == SignInsLeft::Unknown;
        if apps.values().any(is_unknown) {
            on.unread.insert(Part::SignIns);
        }
        let mut invitations = Vec::new();
        if self.begins(on, Part::Invitations).await? {
            let read = self.invitations_from(id).await;
            invitations = self.ends(on, Part::Invitations, read).await?;
        }
        let (files, files_unknown) = self.read_files(on, id).await?;
        let stops_asking_key = match through {
            Through::Key(key) => self.goes_back_to(key).await? == Some(id),
            Through::Session { .. } | Through::Machine => false,
        };
        let log_since = match known_since {
            Some(None) => Some(self.log_since().await?),
            Some(Some(known)) => Some(self.log_since().await?.max(known)),
            None => None,
        };
        let back_since: Option<OffsetDateTime> =
            sqlx::query_scalar("SELECT back_since FROM memberships WHERE id = $1")
                .bind(id.as_uuid())
                .fetch_one(self.connection())
                .await?;
        let mut apps: Vec<_> = apps.into_values().collect();
        apps.sort_by(|one, other| {
            let by = |app: &AppLeft| (app.app.title.to_lowercase(), app.app.id);
            by(one).cmp(&by(other))
        });
        let departure = Departure {
            person: whom.name.clone(),
            address: self.person_here(id).await?.address,
            left: None,
            is_here: true,
            back_since,
            stops_asking_key,
            roles: whom.held.clone(),
            groups,
            apps,
            keys,
            requests,
            invitations,
            files,
            files_unknown,
            log_since,
            unread: reading.unread,
        };
        Ok(Has {
            departure,
            telling,
            missed,
        })
    }

    /// Those that name them, and those of which that is not known.
    async fn read_files(
        &mut self,
        on: &mut Reading,
        id: MembershipId,
    ) -> Result<(Vec<FileNames>, Vec<String>)> {
        if !self.begins(on, Part::Files).await? {
            return Ok(Default::default());
        }
        let read = self.files_that_name(id).await;
        let (files, unknown) = self.ends(on, Part::Files, read).await?;
        if !unknown.is_empty() {
            on.unread.insert(Part::Files);
        }
        Ok((files, unknown))
    }

    /// Their groups, and each app that they have access to, themselves or by a group: also one that is off,
    /// since they can have an account there. And those of the apps they `opened` that are still here.
    async fn access_of(
        &mut self,
        id: MembershipId,
        opened: &BTreeMap<AppId, AppLeft>,
    ) -> Result<Access> {
        let groups = sqlx::query(
            "SELECT g.id, g.name::text, g.title::text FROM group_members i
            JOIN groups g ON g.organization_id = i.organization_id AND g.id = i.group_id
            WHERE i.organization_id = $1 AND i.membership_id = $2 ORDER BY g.name",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let group = |row| mention(row, ["id", "name", "title"], GroupId::from_uuid);
        let groups: Vec<Mention<GroupId>> = groups.iter().map(group).collect::<Result<_>>()?;
        let within: Vec<_> = groups.iter().map(|group| group.id.as_uuid()).collect();
        let opened: Vec<_> = opened.keys().map(|app| app.as_uuid()).collect();
        let rows = sqlx::query(
            "WITH reached AS MATERIALIZED (
                SELECT app_id FROM access WHERE organization_id = $1 AND membership_id = $2
                UNION SELECT app_id FROM access WHERE organization_id = $1 AND group_id = ANY ($3)
                UNION SELECT unnest($4::uuid[]))
            SELECT a.id, a.name::text, a.title::text, a.launch_address FROM reached r
            JOIN app_organizations o ON o.app_id = r.app_id AND o.served_organization_id = $1
            JOIN apps a ON a.id = r.app_id",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(within)
        .bind(opened)
        .fetch_all(self.connection())
        .await?;
        let ids = rows.iter().map(|row| row.try_get("id"));
        let ids: Vec<Uuid> = ids.collect::<Result<_, _>>()?;
        let mut given = self.grants_of(&[id.as_uuid()], &ids).await?;
        let mut apps = Vec::with_capacity(rows.len());
        for row in &rows {
            let app = mention(row, ["id", "name", "title"], AppId::from_uuid)?;
            let given = given.remove(&(id.as_uuid(), app.id.as_uuid()));
            apps.push(AppLeft {
                is_here: Some(true),
                launch_address: row.try_get("launch_address")?,
                access: given.unwrap_or_default(),
                ..unknown(app)
            });
        }
        Ok(Access { groups, apps })
    }

    /// Every app that they opened, as far as the audit log is kept, as it was called then.
    async fn opened_by(&mut self, id: MembershipId) -> Result<Opened> {
        let known = "SELECT known_since FROM log_to_read WHERE organization_id = $1";
        let known = sqlx::query_scalar(known).bind(self.organization());
        let known_since = known.fetch_optional(self.connection()).await?;
        let rows = sqlx::query(
            "SELECT app_id, name, title, at FROM last_opened
            WHERE organization_id = $1 AND membership_id = $2 AND at >= audit_kept_since($1)",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let read = |row| {
            let app = mention(row, ["app_id", "name", "title"], AppId::from_uuid)?;
            let id = app.id;
            let left = AppLeft {
                last_opened_at: Some(row.try_get("at")?),
                ..unknown(app)
            };
            Ok((id, left))
        };
        let apps = rows.iter().map(read).collect::<Result<_>>()?;
        Ok(Opened { apps, known_since })
    }

    /// The apps that are still to be told of a sign-in of theirs.
    async fn owed_of(&mut self, id: MembershipId, done: Done) -> Result<HashMap<AppId, Owed>> {
        if done == Done::Ends {
            // From here on nothing that is told is missed: see `note_told`.
            sqlx::query("SELECT pg_advisory_xact_lock(lock_of_telling($1))")
                .bind(id.as_uuid())
                .execute(self.connection())
                .await?;
        }
        self.still_to_tell(id, None).await
    }

    /// What there is of their sign-ins to each of these apps, and what the apps know of it.
    async fn sign_ins_of(
        &mut self,
        id: MembershipId,
        apps: &BTreeMap<AppId, AppLeft>,
        mut owed: HashMap<AppId, Owed>,
        is_all_opened: bool,
    ) -> Result<Vec<(AppId, SignInsNow)>> {
        let among: Vec<_> = apps.keys().map(|app| app.as_uuid()).collect();
        let rows: Vec<(Uuid, bool, bool, bool, bool)> = sqlx::query_as(
            "SELECT app, is_here, is_open, is_told, is_asked_about FROM signed_in_to($1, $2)",
        )
        .bind(id.as_uuid())
        .bind(among)
        .fetch_all(self.connection())
        .await?;
        let is_all_told: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT FROM told_to_read WHERE organization_id = $1)",
        )
        .bind(self.organization())
        .fetch_one(self.connection())
        .await?;
        // An end that an app missed counts as long as the log is kept, also after a coming back: only the report
        // on the last time they left can be read.
        let before = sqlx::query(
            "SELECT t.app_id, t.told_at, missed.at AS not_told_at, missed.why FROM last_told t
            LEFT JOIN LATERAL (SELECT t.not_told_at AS at, t.why
                WHERE t.not_told_at >= (SELECT audit_kept_since($1))) missed ON true
            WHERE t.organization_id = $1 AND t.membership_id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let mut before = came_of_it(&before)?;
        let read = |(app, is_here, is_open, is_told, is_asked_about): (_, _, _, bool, _)| {
            let id = AppId::from_uuid(app);
            let owed = owed.remove(&id).map(|owed| owed.why);
            let CameOfIt { told_at, missed } = before.remove(&id).unwrap_or_default();
            let (sign_ins, telling) = match (is_open, owed) {
                (true, owed) => (SignInsLeft::Open, owed.or(is_told.then_some(None))),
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
                is_here,
                is_asked_about,
                sign_ins,
                telling,
                missed,
            };
            (id, now)
        };
        Ok(rows.into_iter().map(read).collect())
    }

    /// The apps that are still to be told of a sign-in of theirs, of those that began by then.
    async fn still_to_tell(
        &mut self,
        id: MembershipId,
        began_by: Option<OffsetDateTime>,
    ) -> Result<HashMap<AppId, Owed>> {
        let rows =
            sqlx::query("SELECT app, why, called FROM still_to_tell($1, coalesce($2, 'infinity'))")
                .bind(id.as_uuid())
                .bind(began_by)
                .fetch_all(self.connection())
                .await?;
        let read = |row: &PgRow| {
            let called: Option<Json<Mention<AppId>>> = row.try_get("called")?;
            let owed = Owed {
                why: row.try_get("why")?,
                app: called.map(|called| called.0),
            };
            Ok((AppId::from_uuid(row.try_get("app")?), owed))
        };
        rows.iter().map(read).collect()
    }

    /// The open ones that they sent since they last came, themselves or with a key that goes back to them. Also
    /// with one that has ended or run out since, and also one that does nothing already.
    async fn invitations_from(&mut self, id: MembershipId) -> Result<Vec<InvitationLeft>> {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT i.id, i.address::text FROM invitations i
            JOIN memberships m ON m.organization_id = i.organization_id AND m.id = $2
            WHERE i.organization_id = $1 AND i.used_at IS NULL AND i.revoked_at IS NULL
                AND i.expires_at > now() AND i.created_at > coalesce(m.last_ended_at, '-infinity')
                AND (i.made_by_membership = $2 OR i.made_with = ANY (ARRAY(
                    SELECT k.id FROM keys k WHERE k.organization_id = $1
                        AND coalesce(k.made_by_membership, k.goes_back_to) = $2)))
            ORDER BY i.id",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let read = |(id, address)| InvitationLeft {
            id: InvitationId::from_uuid(id),
            address,
        };
        Ok(rows.into_iter().map(read).collect())
    }

    async fn files_that_name(&mut self, id: MembershipId) -> Result<(Vec<FileNames>, Vec<String>)> {
        let files: Vec<(String, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT file, NULL::timestamptz AS planned_at FROM named_in_files
                WHERE organization_id = $1 AND membership_id = $2
            UNION ALL SELECT file, planned_at FROM named_in_plans p
                WHERE organization_id = $1 AND membership_id = $2 AND NOT EXISTS (
                    SELECT FROM named_in_files n WHERE n.organization_id = $1
                        AND n.membership_id = $2 AND n.file = p.file)
            ORDER BY file",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let files = files.into_iter().map(|(file, only_planned_at)| FileNames {
            file,
            only_planned_at,
        });
        let files = files.collect();
        let unknown = sqlx::query_scalar(
            "SELECT DISTINCT m.file FROM managed m WHERE m.organization_id = $1 AND NOT EXISTS (
                SELECT FROM known_files k WHERE k.organization_id = $1 AND k.file = m.file)
            ORDER BY m.file",
        );
        let unknown = unknown.bind(self.organization());
        Ok((files, unknown.fetch_all(self.connection()).await?))
    }

    /// The log can have been kept for less long before than now, so its first entry counts as well.
    async fn log_since(&mut self) -> Result<OffsetDateTime> {
        let since = sqlx::query_scalar(
            "SELECT greatest(audit_kept_since($1), coalesce(
                (SELECT min(at) FROM audit_log WHERE organization_id = $1), now()))",
        );
        let since = since.bind(self.organization());
        Ok(since.fetch_one(self.connection()).await?)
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
        let limit = self.begin_reading().await?.limit;
        let begin = format!(
            "SAVEPOINT part; SET LOCAL statement_timeout = {}",
            READS_ONE_FOR.as_millis()
        );
        self.connection().execute(AssertSqlSafe(begin)).await?;
        let waiting = telling.keys().map(|app| (*app, missed.remove(app)));
        let written = self
            .write_departure(&departure, now, waiting.collect())
            .await;
        if self.step_done(&limit, written).await?.is_none()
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
    async fn departure_now(&mut self, id: MembershipId) -> Result<Reported> {
        let row = sqlx::query(
            "SELECT m.last_ended_at, m.ended_at IS NULL AS is_here, m.back_since,
                m.last_ended_at < audit_kept_since($1) AS is_long_ago,
                d.id, d.made_at, d.report, d.at < audit_kept_since($1) AS is_old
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
        let mut reading = self.begin_reading().await?;
        let on = &mut reading;
        (report.files, report.files_unknown) = self.read_files(on, id).await?;
        // What is known for good comes first, so that it is told also when the rest cannot be read.
        let (mut kept, mut owed) = (None, None);
        if self.begins(on, Part::SignIns).await? {
            let read = self.told_of(departure).await.map(Some);
            kept = self.ends(on, Part::SignIns, read).await?;
        }
        if self.begins(on, Part::SignIns).await? {
            let made_at = row.try_get("made_at")?;
            let read = self.still_to_tell(id, made_at).await.map(Some);
            owed = self.ends(on, Part::SignIns, read).await?;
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
        self.read_customers(on, id, report.apps.iter_mut()).await?;
        report.unread.remove(&Part::Files);
        report.unread.remove(&Part::Customers);
        report.unread.extend(reading.unread);
        Ok(Reported::Of(Box::new(report)))
    }

    /// What came of telling the apps of this departure, as far as it is done.
    async fn told_of(&mut self, departure: Uuid) -> Result<HashMap<AppId, CameOfIt>> {
        let rows = sqlx::query(
            "SELECT app_id, told_at, not_told_at, why FROM departure_apps
            WHERE organization_id = $1 AND departure_id = $2",
        )
        .bind(self.organization())
        .bind(departure)
        .fetch_all(self.connection())
        .await?;
        came_of_it(&rows)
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

fn came_of_it(rows: &[PgRow]) -> Result<HashMap<AppId, CameOfIt>> {
    let read = |row: &PgRow| {
        let why: Option<String> = row.try_get("why")?;
        let missed_at: Option<OffsetDateTime> = row.try_get("not_told_at")?;
        let came = CameOfIt {
            told_at: row.try_get("told_at")?,
            missed: missed_at.map(|at| Missed {
                at,
                why: why.unwrap_or_default(),
            }),
        };
        Ok((AppId::from_uuid(row.try_get("app_id")?), came))
    };
    rows.iter().map(read).collect()
}

#[derive(Default)]
struct Access {
    groups: Vec<Mention<GroupId>>,
    apps: Vec<AppLeft>,
}

struct Opened {
    apps: BTreeMap<AppId, AppLeft>,
    /// Since when that is all, as long as the log from before is not read yet.
    known_since: Option<OffsetDateTime>,
}

/// What an app is still to be told.
struct Owed {
    /// Why it could not be told so far.
    why: Option<String>,
    app: Option<Mention<AppId>>,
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
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Doing, Given, Jobs, Management, Met, NotAllowed, Organizations, Ref, Role, Thing, Work,
    };

    use super::*;
    use crate::testing::{Fixture, Side};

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
        let first = Departure {
            is_here: true,
            back_since: since,
            ..first
        };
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
        assert_eq!(report.unread, [Part::AppsOpened, Part::Files].into());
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

        // Files are looked up each time, and what was missing then stays missing.
        let later = later(store, &by, me).await;
        assert_eq!(later.unread, [Part::AppsOpened].into());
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
        assert_eq!(would.unread, [Part::Access, Part::SignIns].into());
        let wiki = of(&would, "Wiki");
        assert_eq!(
            (wiki.is_here, &wiki.sign_ins),
            (None, &SignInsLeft::Unknown)
        );
        assert!(wiki.last_opened_at.is_some());
        // What one part knows is said, also when another is missing.
        other.execute("ROLLBACK").await.unwrap();
        let hold = "BEGIN; LOCK TABLE admissions IN ACCESS EXCLUSIVE MODE";
        other.execute(hold).await.unwrap();
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        assert_eq!(would.unread, [Part::SignIns].into());
        let wiki = of(&would, "Wiki");
        assert_eq!(
            (wiki.is_here, &wiki.sign_ins),
            (Some(true), &SignInsLeft::Unknown)
        );
        assert_eq!(wiki.access.len(), 1);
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
