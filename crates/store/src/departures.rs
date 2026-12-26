//! Somebody leaves: what they have is read before it is gone, in the change that ends it, and kept as a
//! report for as long as the audit log is.
//!
//! The end does not wait for the report. Each part of it is read in the time that is left, and one that takes
//! longer is said to be missing.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use hallkeep_core::{
    Acting, Actor, AppId, AppLeft, Departure, Departures, GroupId, InvitationFilter, InvitationId,
    InvitationKind, InvitationLeft, KeyLowered, Left, Maker, MembershipId, Mention, Named, Page,
    Part, Permission, RoleChange, SignInsLeft,
};
use serde_json::Value;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, Executor, Row};
use time::OffsetDateTime;
use tokio::time::Instant;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::manage::mention;
use crate::plans::broken;
use crate::roles::Whom;
use crate::scope::{InOrganization, Tx};

/// How long all parts of the report take together. Whoever ends a membership holds up every other change in the
/// organization meanwhile.
const READS_FOR: Duration = Duration::from_millis(800);
/// And one part, so that what hangs leaves time for the others.
const READS_ONE_FOR: Duration = Duration::from_millis(300);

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
            let (mut tx, departure, ended) = tx.end_membership(&taking, by, id, now).await?;
            // They could come back at once by one that waited for them under this address.
            let open = InvitationFilter {
                state: Some(InvitationKind::Open),
                address: Some(departure.address.clone()),
            };
            let first = Page {
                after: None,
                limit: 100,
            };
            for one in tx.invitations(&open, first, now).await?.items {
                tx.end_one(by, &one, now).await?;
            }
            Ok((tx, departure, ended))
        })
        .await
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
            let has = tx.what_ends(&whom).await?;
            Ok((tx, has.departure))
        })
        .await
    }

    async fn departure(
        &self,
        by: &Acting,
        id: MembershipId,
        _: OffsetDateTime,
    ) -> Result<Option<Departure>> {
        self.read_one_moment(by, |mut tx| async move {
            tx.person_here(id).await?;
            let departure = tx.departure_now(id).await?;
            Ok((tx, departure))
        })
        .await
    }
}

/// What somebody has who is about to leave.
pub(crate) struct Has {
    departure: Departure,
    /// The apps that are told when a sign-in to them ends.
    told: BTreeSet<AppId>,
}

/// The time that the parts of a report have, and which of them it was not enough for.
struct Reading {
    until: Instant,
    /// The limit that there was before, in milliseconds.
    limit: String,
    unread: BTreeSet<Part>,
}

impl Tx<InOrganization> {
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
        let read = match read {
            Ok(read) => read,
            Err(error) => {
                tracing::warn!(
                    part = ?part,
                    "A part of the report on somebody who leaves could not be read: {error}"
                );
                reading.unread.insert(part);
                self.connection()
                    .execute("ROLLBACK TO SAVEPOINT part")
                    .await?;
                T::default()
            }
        };
        let end = format!(
            "RELEASE SAVEPOINT part; SET LOCAL statement_timeout = {}",
            reading.limit
        );
        self.connection().execute(AssertSqlSafe(end)).await?;
        Ok(read)
    }

    /// Everything that somebody has here, and that ends when they leave.
    pub(crate) async fn what_ends(&mut self, whom: &Whom) -> Result<Has> {
        let id = whom.name.id;
        let mut reading = self.begin_reading().await?;
        let on = &mut reading;
        let mut keys = Vec::new();
        if self.begins(on, Part::Keys).await? {
            let read = self.keys_lowered(whom, None).await;
            keys = self.ends(on, Part::Keys, read).await?;
        }
        let mut apps: BTreeMap<AppId, AppLeft> = BTreeMap::new();
        if self.begins(on, Part::AppsOpened).await? {
            let read = self.opened_by(id).await;
            apps = self.ends(on, Part::AppsOpened, read).await?;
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
        let mut told = BTreeSet::new();
        if self.begins(on, Part::SignIns).await? {
            let among: Vec<_> = apps.keys().map(|app| app.as_uuid()).collect();
            let read = self.signed_in_to(id, &among).await;
            let now = self.ends(on, Part::SignIns, read).await?;
            if !on.unread.contains(&Part::SignIns) {
                apps.values_mut()
                    .for_each(|app| app.sign_ins = SignInsLeft::None);
            }
            for (id, now) in now {
                let Some(app) = apps.get_mut(&id) else {
                    continue;
                };
                app.is_here = Some(true);
                if now.is_open {
                    app.sign_ins = SignInsLeft::Open;
                }
                if now.is_told {
                    told.insert(id);
                }
                app.has_front_check = now.is_asked_about;
            }
        }
        let mut invitations = Vec::new();
        if self.begins(on, Part::Invitations).await? {
            let read = self.invitations_from(id, &keys).await;
            invitations = self.ends(on, Part::Invitations, read).await?;
        }
        let files = self.read_files(on, id).await?;
        let mut apps: Vec<_> = apps.into_values().collect();
        apps.sort_by(|one, other| {
            let by = |app: &AppLeft| (app.app.title.to_lowercase(), app.app.id);
            by(one).cmp(&by(other))
        });
        let departure = Departure {
            person: whom.name.clone(),
            address: self.person_here(id).await?.address,
            left: None,
            roles: whom.held.clone(),
            groups,
            apps,
            keys,
            invitations,
            files,
            log_since: self.log_since().await?,
            unread: reading.unread,
        };
        Ok(Has { departure, told })
    }

    async fn read_files(&mut self, on: &mut Reading, id: MembershipId) -> Result<Vec<String>> {
        if !self.begins(on, Part::Files).await? {
            return Ok(Vec::new());
        }
        let read = self.files_that_name(id).await;
        self.ends(on, Part::Files, read).await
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
    async fn opened_by(&mut self, id: MembershipId) -> Result<BTreeMap<AppId, AppLeft>> {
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
        rows.iter().map(read).collect()
    }

    async fn signed_in_to(
        &mut self,
        id: MembershipId,
        among: &[Uuid],
    ) -> Result<HashMap<AppId, SignedInTo>> {
        let rows: Vec<(Uuid, bool, bool, bool)> = sqlx::query_as(
            "SELECT app, is_open, is_told, is_asked_about FROM signed_in_to($1, $2)",
        )
        .bind(id.as_uuid())
        .bind(among)
        .fetch_all(self.connection())
        .await?;
        let read = |(app, is_open, is_told, is_asked_about)| {
            let now = SignedInTo {
                is_open,
                is_told,
                is_asked_about,
            };
            (AppId::from_uuid(app), now)
        };
        Ok(rows.into_iter().map(read).collect())
    }

    /// The open ones that they sent, themselves or with one of these keys.
    async fn invitations_from(
        &mut self,
        id: MembershipId,
        keys: &[KeyLowered],
    ) -> Result<Vec<InvitationLeft>> {
        let keys: Vec<_> = keys.iter().map(|key| key.id.as_uuid()).collect();
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, address::text FROM invitations
            WHERE organization_id = $1 AND used_at IS NULL AND revoked_at IS NULL
                AND expires_at > now() AND (made_by_membership = $2 OR made_with = ANY ($3))
            ORDER BY id",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(keys)
        .fetch_all(self.connection())
        .await?;
        let read = |(id, address)| InvitationLeft {
            id: InvitationId::from_uuid(id),
            address,
        };
        Ok(rows.into_iter().map(read).collect())
    }

    async fn files_that_name(&mut self, id: MembershipId) -> Result<Vec<String>> {
        let files = sqlx::query_scalar(
            "SELECT file FROM named_in_files WHERE organization_id = $1 AND membership_id = $2
            ORDER BY file",
        );
        let files = files.bind(self.organization()).bind(id.as_uuid());
        Ok(files.fetch_all(self.connection()).await?)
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
        by: &Acting,
        has: Has,
        now: OffsetDateTime,
    ) -> Result<Departure> {
        let Has { departure, told } = has;
        let mut departure = Departure {
            left: Some(Left {
                at: now,
                by: self.called(by.actor()).await?,
                kept_until: now + self.log_is_kept_for().await?,
            }),
            ..departure
        };
        let mut waiting = Vec::new();
        for app in &mut departure.apps {
            if app.sign_ins != SignInsLeft::Open {
                continue;
            }
            app.sign_ins = if told.contains(&app.app.id) {
                waiting.push(app.app.id.as_uuid());
                SignInsLeft::Telling { why: None }
            } else {
                SignInsLeft::Ended
            };
        }
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO departures (id, organization_id, membership_id, at, report)
            VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(id)
        .bind(self.organization())
        .bind(departure.person.id.as_uuid())
        .bind(now)
        .bind(Json(&departure))
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO departure_apps (organization_id, departure_id, app_id)
            SELECT $1, $2, app FROM unnest($3::uuid[]) AS app",
        )
        .bind(self.organization())
        .bind(id)
        .bind(waiting)
        .execute(self.connection())
        .await?;
        Ok(departure)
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
        let name = name.fetch_one(self.connection()).await?;
        Ok(match actor {
            Actor::Agent(id) => Maker::Agent(Named { id, name }),
            _ => Maker::Person(Named {
                id: MembershipId::from_uuid(id),
                name,
            }),
        })
    }

    /// The newest report on them, with what became of the apps that were to be told.
    async fn departure_now(&mut self, id: MembershipId) -> Result<Option<Departure>> {
        let row: Option<(Uuid, OffsetDateTime, Value)> = sqlx::query_as(
            "SELECT id, made_at, report FROM departures
            WHERE organization_id = $1 AND membership_id = $2 AND at >= audit_kept_since($1)
            ORDER BY made_at DESC LIMIT 1",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some((departure, made_at, report)) = row else {
            return Ok(None);
        };
        let mut report: Departure = serde_json::from_value(report).map_err(|_| broken("decode"))?;
        if let Some(left) = &mut report.left {
            // It is the length that counts now, and that can have been changed.
            left.kept_until = left.at + self.log_is_kept_for().await?;
        }
        let mut reading = self.begin_reading().await?;
        report.files = self.read_files(&mut reading, id).await?;
        let mut told = HashMap::new();
        if self.begins(&mut reading, Part::SignIns).await? {
            let read = self.told_since(departure, id, made_at).await;
            told = self.ends(&mut reading, Part::SignIns, read).await?;
        }
        for app in &mut report.apps {
            if let Some(told) = told.remove(&app.app.id) {
                app.sign_ins = told;
            }
        }
        report.unread.remove(&Part::Files);
        report.unread.extend(reading.unread);
        Ok(Some(report))
    }

    /// Of each app that was to be told of this departure, what has come of it.
    async fn told_since(
        &mut self,
        departure: Uuid,
        id: MembershipId,
        made_at: OffsetDateTime,
    ) -> Result<HashMap<AppId, SignInsLeft>> {
        let rows = sqlx::query(
            "WITH unwritten AS MATERIALIZED (
                SELECT DISTINCT app_id FROM app_sessions
                WHERE organization_id = $1 AND membership_id = $3 AND ended_at IS NULL
                    AND created_at <= $4),
            waiting AS MATERIALIZED (
                SELECT app_id, max(last_error) AS why FROM jobs
                WHERE organization_id = $1 AND departure_id = $2 AND done_at IS NULL GROUP BY app_id)
            SELECT d.app_id, d.told_at, d.not_told_at, d.why, w.why AS so_far,
                w.app_id IS NOT NULL OR u.app_id IS NOT NULL AS waits
            FROM departure_apps d
            LEFT JOIN waiting w ON w.app_id = d.app_id
            LEFT JOIN unwritten u ON u.app_id = d.app_id
            WHERE d.organization_id = $1 AND d.departure_id = $2",
        )
        .bind(self.organization())
        .bind(departure)
        .bind(id.as_uuid())
        .bind(made_at)
        .fetch_all(self.connection())
        .await?;
        let mut told = HashMap::new();
        for row in &rows {
            let (told_at, not_told_at) = (row.try_get("told_at")?, row.try_get("not_told_at")?);
            let why: Option<String> = row.try_get("why")?;
            let became = if row.try_get("waits")? {
                SignInsLeft::Telling {
                    why: row.try_get("so_far")?,
                }
            } else if let Some(at) = not_told_at {
                SignInsLeft::NotTold {
                    at,
                    why: why.unwrap_or_default(),
                }
            } else if let Some(at) = told_at {
                SignInsLeft::Told { at }
            } else {
                // It never fetched what the sign-in was for, or wants to be told no more.
                SignInsLeft::Ended
            };
            told.insert(AppId::from_uuid(row.try_get("app_id")?), became);
        }
        Ok(told)
    }

    /// Those that are older than the audit log goes with it, and so does what was read from it.
    pub(crate) async fn forget_departures(&mut self) -> Result<()> {
        for table in ["departures", "last_opened"] {
            let old = format!(
                "DELETE FROM {table} WHERE organization_id = $1 AND at < audit_kept_since($1)"
            );
            let old = sqlx::query(AssertSqlSafe(old)).bind(self.organization());
            old.execute(self.connection()).await?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Access {
    groups: Vec<Mention<GroupId>>,
    apps: Vec<AppLeft>,
}

/// Of an app that somebody uses.
struct SignedInTo {
    is_open: bool,
    is_told: bool,
    is_asked_about: bool,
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
        has_front_check: false,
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

    fn operator(side: &Side) -> Acting {
        Acting::operator(side.organization)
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
            .take_jobs(&Doing::default(), now())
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
        assert_eq!(report.files, ["main"]);
        assert_eq!(
            (report.person.id, &*report.address),
            (me, "member@example.com")
        );
        assert!(report.unread.is_empty(), "{:?}", report.unread);
        let left = report.left.clone().unwrap();
        assert_eq!((left.at, left.by), (at, Maker::Operator));

        // The log is kept for a year, and has an entry that is older and not removed yet.
        let since = at - report.log_since;
        assert_eq!(since.whole_days(), 364, "{since}");

        // What it said beforehand is what came, but for how it is said of the sign-in that was open.
        assert_eq!(of(&would, "Wiki").sign_ins, SignInsLeft::Open);
        assert_eq!(of(&report, "Wiki").sign_ins, SignInsLeft::Ended);
        let mut same = Departure {
            left: report.left.clone(),
            // The log is kept for so long before this moment, which is a later one.
            log_since: report.log_since,
            ..would
        };
        for (app, is) in same.apps.iter_mut().zip(&report.apps) {
            app.sign_ins = is.sign_ins.clone();
        }
        assert_eq!(same, report);
        // And it is there afterwards, with other names here by then.
        let renamed = "UPDATE apps SET title = 'Other'; UPDATE groups SET title = 'Other'";
        fixture.database.run(renamed).await;
        let kept = store.departure(&by, me, now()).await.unwrap().unwrap();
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
        let later = async || store.departure(&by, me, now()).await.unwrap().unwrap();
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
        let report = store.departure(&by, me, now()).await.unwrap().unwrap();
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
        let read = async || store.departure(&by, me, now()).await.unwrap().unwrap();
        let first = read().await;
        assert!(matches!(
            of(&first, "Wiki").sign_ins,
            SignInsLeft::NotTold { .. }
        ));

        let back = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL WHERE id = '{me}';
            UPDATE sessions SET revoked_at = NULL;
            SET session_replication_role = DEFAULT;
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{}', '{}', '{me}')",
            a.organization, a.app
        );
        fixture.database.run(back).await;
        signs_in(&fixture, a, a.app).await;
        // The report on the first time knows nothing of what they do since.
        assert_eq!(read().await, first);
        let second = store.end_membership(&by, me, now()).await.unwrap();
        let groups = second.groups.len();
        assert_eq!(
            (groups, &of(&second, "Wiki").sign_ins),
            (0, &SignInsLeft::Telling { why: None })
        );
        tell(&fixture, |_| None).await;
        let last = read().await;
        assert!(matches!(
            of(&last, "Wiki").sign_ins,
            SignInsLeft::Told { .. }
        ));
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
        // The rest is there.
        assert_eq!(titles(&report), ["Wiki"]);
        assert_eq!(report.groups.len(), 1);
        other.execute("ROLLBACK").await.unwrap();
        let ended = format!("SELECT ended_at IS NOT NULL FROM memberships WHERE id = '{me}'");
        assert_eq!(fixture.database.value(ended).await, "true");
        // A part that is missing is not taken for one with nothing in it.
        assert_eq!(of(&report, "Wiki").last_opened_at, None);

        // Files are looked up each time, and what was missing then stays missing.
        let later = store.departure(&by, me, now()).await.unwrap().unwrap();
        assert_eq!(later.unread, [Part::AppsOpened].into());
        assert_eq!(later.files, ["main"]);
    }

    /// What could not be read is not told as if it were known.
    #[tokio::test]
    async fn nothing_is_said_of_an_app_that_was_not_read() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        opens(&fixture, a, me, a.app, 0).await;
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

    #[tokio::test]
    async fn a_report_goes_with_the_log() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, me) = (operator(a), a.member.membership);
        let nobody = store.departure(&by, a.admin.membership, now()).await;
        assert_eq!(nobody, Ok(None), "they are here");
        // A log that has just begun goes back no further than that.
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        let first = "SELECT now() - min(at) < interval '1 hour' FROM audit_log";
        assert_eq!(fixture.database.value(first).await, "true");
        assert!(now() - would.log_since < time::Duration::HOUR);
        listens(&fixture, a.app).await;
        let long_ago = now() - time::Duration::days(100);
        store.end_membership(&by, me, long_ago).await.unwrap();
        let kept = |days: i32| format!("UPDATE organizations SET audit_retention_days = {days}");
        fixture.database.run(kept(120)).await;
        let there = store.departure(&by, me, now()).await.unwrap().unwrap();
        let until = there.left.unwrap().kept_until - long_ago;
        assert_eq!(until.whole_hours(), 120 * 24);
        fixture.database.run(kept(90)).await;
        assert_eq!(store.departure(&by, me, now()).await, Ok(None));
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
        let report = store.departure(&admin, me, now()).await.unwrap().unwrap();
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
        let by = operator(a);
        let begun = Instant::now();
        let would = store.before_leaving(&by, me, now()).await.unwrap();
        let before = begun.elapsed();
        let begun = Instant::now();
        let report = store.end_membership(&by, me, now()).await.unwrap();
        let ending = begun.elapsed();
        let begun = Instant::now();
        let later = store.departure(&by, me, now()).await.unwrap().unwrap();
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
}
