//! Work that waits to be done (ticket 11): queued by whoever needs it, and taken by one copy of the
//! program at a time.

use std::collections::BTreeSet;

use hallkeep_core::{
    Actor, AppId, Event, GIVEN_UP_AFTER, Job, JobId, Jobs, Line, NewJob, NotDoneYet,
    OrganizationId, PersonId, SessionId, ToldAt, WaitingLine, Whose, Work, pause_after, share_out,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{System, Tx};

/// How long a job that was taken is nobody else's. A copy of the program that stops in the middle
/// holds it up for no longer. Whoever does it takes less, or it is done twice.
const TAKEN_FOR: Duration = Duration::minutes(2);

/// How many sign-ins are ended, or jobs given up, in one transaction. Nothing waits for long behind so
/// many.
const PORTION: i32 = 500;

/// The names of [`Work`]. What a later version queued is left to it.
const KINDS: [&str; 5] = [
    "tell_signed_out",
    "end_sign_ins_to_app",
    "end_sign_ins_of_session",
    "send_recovery",
    "send_mail",
];

impl<S> Tx<S> {
    /// Queues work with the change that it follows from. The same work, by its key, waits only
    /// once: what waits already stays as it is.
    pub async fn queue(&mut self, job: &NewJob) -> Result<()> {
        let (organization, person) = match job.whose {
            Whose::Organization(id) => (Some(id.as_uuid()), None),
            Whose::Person(id) => (None, Some(id.as_uuid())),
            Whose::Nobody => (None, None),
        };
        let Ok(Value::Object(mut data)) = serde_json::to_value(&job.work) else {
            return Err(Error::Refused {
                state: "encode".to_owned(),
            });
        };
        let kind = data.remove("kind");
        sqlx::query(
            "INSERT INTO jobs (id, organization_id, person_id, kind, app_id, data, key, sealed)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT DO NOTHING",
        )
        .bind(job.id.as_uuid())
        .bind(organization)
        .bind(person)
        .bind(kind.as_ref().and_then(Value::as_str))
        .bind(job.app.map(AppId::as_uuid))
        .bind(Value::Object(data))
        .bind(&job.key)
        .bind(&job.sealed)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

impl Store {
    /// Writes down the end of every sign-in of an organization to an app that is over because access
    /// to it was lost, and queues telling the app. See `Work::EndSignInsToApp`.
    pub async fn end_sign_ins_to_app(
        &self,
        organization: OrganizationId,
        app: AppId,
        told: Option<&ToldAt>,
    ) -> Result<()> {
        let mut after = Some(Uuid::nil());
        while let Some(last) = after {
            after = self
                .in_organization(organization, |mut tx| async move {
                    let last = sqlx::query_scalar("SELECT end_sign_ins_to_app($1, $2, $3, $4)")
                        .bind(app.as_uuid())
                        .bind(told.map(Json))
                        .bind(last)
                        .bind(PORTION)
                        .fetch_one(tx.connection())
                        .await?;
                    Ok((tx, last))
                })
                .await?;
        }
        Ok(())
    }

    /// The same for the sign-ins that were begun with a session that was signed out. See
    /// `Work::EndSignInsOfSession`.
    pub async fn end_sign_ins_of_session(
        &self,
        person: PersonId,
        session: SessionId,
    ) -> Result<()> {
        let mut is_more = true;
        while is_more {
            is_more = self
                .as_person(person, |mut tx| async move {
                    let is_more = sqlx::query_scalar("SELECT end_sign_ins_of_session($1, $2)")
                        .bind(session.as_uuid())
                        .bind(PORTION)
                        .fetch_one(tx.connection())
                        .await?;
                    Ok((tx, is_more))
                })
                .await?;
        }
        Ok(())
    }
}

impl Jobs for Store {
    async fn take_jobs(&self, doing: &[&Line], now: OffsetDateTime) -> Result<Vec<Job>> {
        self.system(System::Jobs, |mut tx| async move {
            let waiting = tx.waiting_lines(now).await?;
            let mut lines = share_out(&waiting, doing);
            let failing = lines.iter().filter(|(line, _)| line.is_failing);
            let failing: Vec<_> = failing.map(|(line, _)| line.name.as_str()).collect();
            let turns = tx.take_turns(&failing, now).await?;
            lines.retain(|(line, _)| !line.is_failing || turns.contains(&line.name));
            let rows = tx.take_from(&lines, now).await?;

            let mut jobs = Vec::with_capacity(rows.len());
            for row in &rows {
                let id = JobId::from_uuid(row.try_get("id")?);
                let name: String = row.try_get("line")?;
                let line = lines.iter().find(|(line, _)| line.name == name);
                if let (Some(work), Some((line, _))) = (work(row)?, line) {
                    jobs.push(job(row, id, work, (*line).clone())?);
                    continue;
                }
                let unreadable = "What there is to do cannot be read.";
                tracing::error!(
                    code = "job_unreadable",
                    job = %id.as_uuid(),
                    "Work that waited cannot be read, so it is given up. Run the version of Hallkeep that queued it, or a later one."
                );
                tx.not_done(id, row.try_get("attempts")?, unreadable, None, now)
                    .await?;
            }
            Ok((tx, jobs))
        })
        .await
    }

    async fn job_done(&self, job: &Job, now: OffsetDateTime) -> Result<()> {
        self.system(System::Jobs, |mut tx| async move {
            sqlx::query(
                "UPDATE jobs SET done_at = $3, last_error = NULL
                WHERE id = $1 AND attempts = $2 AND done_at IS NULL",
            )
            .bind(job.id.as_uuid())
            .bind(attempts(job))
            .bind(now)
            .execute(tx.connection())
            .await?;
            // Something got there, whoever sent it.
            sqlx::query("DELETE FROM silent_lines WHERE line = $1")
                .bind(&job.line.name)
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn job_failed(
        &self,
        job: &Job,
        why: &str,
        now: OffsetDateTime,
    ) -> Result<Option<NotDoneYet>> {
        self.system(System::Jobs, |mut tx| async move {
            let again_at = job.again_at(now);
            let is_own = tx.not_done(job.id, attempts(job), why, again_at, now);
            if !is_own.await? {
                return Ok((tx, None));
            }
            let (since, failures) = tx.note_silence(&job.line, now).await?;
            let mut lost = BTreeSet::new();
            if let (None, Whose::Organization(own)) = (again_at, job.whose) {
                lost.insert(own);
            }
            if job.work.can_be_given_up() {
                lost.extend(tx.give_up_old(&job.line, why, now).await?);
            }
            if let Work::TellSignedOut(end) = &job.work {
                let given_up = !lost.is_empty();
                // The second failure in a row is the first that is no accident.
                if given_up || failures == Some(2) {
                    lost.insert(end.told.owner);
                }
                for organization in lost {
                    let event = Event::SignOutNotTold {
                        app: end.told.app.clone(),
                        why: why.to_owned(),
                        since,
                        given_up,
                    };
                    let mut there = tx.in_organization(organization).await?;
                    there.record(Actor::System, &event).await?;
                    tx = there.enter(System::Jobs).await?;
                }
            }
            Ok((tx, Some(NotDoneYet { again_at, since })))
        })
        .await
    }
}

/// By this it is seen whether another copy has taken it since.
fn attempts(job: &Job) -> i32 {
    i32::try_from(job.attempts).unwrap_or(i32::MAX)
}

impl Tx<System> {
    /// The lines in which something can be done now. It goes from each line to the next, and reads one
    /// job of each, however many wait.
    async fn waiting_lines(&mut self, now: OffsetDateTime) -> Result<Vec<WaitingLine>> {
        let rows = sqlx::query(
            "WITH RECURSIVE lines AS (
                (SELECT line FROM jobs WHERE done_at IS NULL ORDER BY line LIMIT 1)
                UNION ALL
                SELECT (SELECT j.line FROM jobs j WHERE j.done_at IS NULL AND j.line > lines.line
                    ORDER BY j.line LIMIT 1)
                FROM lines WHERE lines.line IS NOT NULL)
            SELECT lines.line, first.kind, first.share, first.next_at, s.line IS NOT NULL AS failing
            FROM lines
            CROSS JOIN LATERAL (SELECT kind, share, next_at FROM jobs j
                WHERE j.done_at IS NULL AND j.line = lines.line AND j.next_at <= $1
                ORDER BY j.next_at, j.id LIMIT 1) first
            LEFT JOIN silent_lines s ON s.line = lines.line
            WHERE first.kind = ANY($2) AND (s.line IS NULL OR s.next_at <= $1)",
        )
        .bind(now)
        .bind(KINDS.as_slice())
        .fetch_all(self.connection())
        .await?;
        let waiting = |row: &PgRow| {
            Ok(WaitingLine {
                line: Line {
                    name: row.try_get("line")?,
                    kind: row.try_get("kind")?,
                    share: row.try_get("share")?,
                    is_failing: row.try_get("failing")?,
                },
                since: row.try_get("next_at")?,
            })
        };
        rows.iter().map(waiting).collect()
    }

    /// Which of these lines, that failed the last time, are this copy's to try. Nobody else does until
    /// it has said what came of it, or for as long as a job can be taken.
    async fn take_turns(&mut self, lines: &[&str], now: OffsetDateTime) -> Result<Vec<String>> {
        let turns = sqlx::query_scalar(
            "UPDATE silent_lines SET next_at = $2 + $3, trying = true WHERE line IN (
                SELECT line FROM silent_lines WHERE line = ANY($1) AND next_at <= $2
                ORDER BY line FOR UPDATE SKIP LOCKED)
            RETURNING line",
        )
        .bind(lines)
        .bind(now)
        .bind(TAKEN_FOR)
        .fetch_all(self.connection())
        .await?;
        Ok(turns)
    }

    /// Takes as many jobs from each line as is said beside it. One that another copy takes at this
    /// moment is passed over, so nobody waits, and one gets it.
    async fn take_from(
        &mut self,
        lines: &[(&Line, usize)],
        now: OffsetDateTime,
    ) -> Result<Vec<PgRow>> {
        let names: Vec<_> = lines.iter().map(|(line, _)| line.name.as_str()).collect();
        let places = lines.iter().map(|(_, places)| i64::try_from(*places));
        let places: Vec<_> = places.map(|places| places.unwrap_or(i64::MAX)).collect();
        // Postgres cannot tell how many rows a policy lets through and takes it for one, and so would
        // rather read all of a line and sort it than follow the index, which has the order. For the
        // same reason there is an array here and no join.
        sqlx::query("SELECT set_config('enable_sort', 'off', true)")
            .execute(self.connection())
            .await?;
        let rows = sqlx::query(
            "UPDATE jobs SET attempts = attempts + 1, next_at = $1 + $4 WHERE id = ANY (ARRAY(
                SELECT due.id FROM unnest($2::text[], $3::bigint[]) AS own (line, places)
                CROSS JOIN LATERAL (SELECT j.id FROM jobs j
                    WHERE j.done_at IS NULL AND j.line = own.line AND j.next_at <= $1
                    ORDER BY j.next_at, j.id LIMIT own.places
                    FOR NO KEY UPDATE SKIP LOCKED) due))
            RETURNING id, organization_id, person_id, kind, app_id, data, sealed, attempts,
                created_at, line",
        )
        .bind(now)
        .bind(names)
        .bind(places)
        .bind(TAKEN_FOR)
        .fetch_all(self.connection())
        .await?;
        Ok(rows)
    }

    /// Without a time to try it again, it is given up. False when another copy of the program has taken
    /// it since.
    async fn not_done(
        &mut self,
        id: JobId,
        attempts: i32,
        why: &str,
        again_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE jobs SET next_at = coalesce($3, next_at), last_error = $4,
                done_at = CASE WHEN $3 IS NULL THEN $5 END
            WHERE id = $1 AND attempts = $2 AND done_at IS NULL",
        )
        .bind(id.as_uuid())
        .bind(attempts)
        .bind(again_at)
        .bind(why)
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Has the whole line wait, and says since when nothing gets there and how often in a row that was
    /// found. None for that when it is not counted: of several that were under way at once, only one
    /// is.
    async fn note_silence(
        &mut self,
        line: &Line,
        now: OffsetDateTime,
    ) -> Result<(OffsetDateTime, Option<u32>)> {
        let first = sqlx::query(
            "INSERT INTO silent_lines (line, since, next_at) VALUES ($1, $2, $3)
            ON CONFLICT DO NOTHING",
        )
        .bind(&line.name)
        .bind(now)
        .bind(now + pause_after(1))
        .execute(self.connection())
        .await?;
        if first.rows_affected() == 1 {
            return Ok((now, Some(1)));
        }
        let row: Option<(OffsetDateTime, i32, bool)> = sqlx::query_as(
            "SELECT since, failures, trying FROM silent_lines WHERE line = $1 FOR UPDATE",
        )
        .bind(&line.name)
        .fetch_optional(self.connection())
        .await?;
        // Something may have got there since.
        let Some((since, failures, trying)) = row else {
            return Ok((now, None));
        };
        if !trying {
            return Ok((since, None));
        }
        let failures = failures.saturating_add(1);
        sqlx::query(
            "UPDATE silent_lines SET failures = $2, next_at = $3, trying = false WHERE line = $1",
        )
        .bind(&line.name)
        .bind(failures)
        .bind(now + pause_after(failures.unsigned_abs()))
        .execute(self.connection())
        .await?;
        Ok((since, Some(failures.unsigned_abs())))
    }

    /// Gives up what waits in a line where nothing gets through, and is too old: each would only find
    /// that out by itself, one after another. Says whose that was.
    async fn give_up_old(
        &mut self,
        line: &Line,
        why: &str,
        now: OffsetDateTime,
    ) -> Result<BTreeSet<OrganizationId>> {
        let whose: Vec<Option<Uuid>> = sqlx::query_scalar(
            "UPDATE jobs SET done_at = $2, last_error = $3 WHERE id IN (
                SELECT id FROM jobs WHERE line = $1 AND done_at IS NULL AND created_at < $4
                ORDER BY next_at, id LIMIT $5 FOR NO KEY UPDATE SKIP LOCKED)
            RETURNING organization_id",
        )
        .bind(&line.name)
        .bind(now)
        .bind(why)
        .bind(now - GIVEN_UP_AFTER)
        .bind(PORTION)
        .fetch_all(self.connection())
        .await?;
        let whose = whose.into_iter().flatten();
        Ok(whose.map(OrganizationId::from_uuid).collect())
    }
}

/// None when this version cannot read it.
fn work(row: &PgRow) -> Result<Option<Work>, sqlx::Error> {
    let mut data: Value = row.try_get("data")?;
    let kind: String = row.try_get("kind")?;
    if let Value::Object(data) = &mut data {
        data.insert("kind".to_owned(), kind.into());
    }
    Ok(serde_json::from_value(data).ok())
}

fn job(row: &PgRow, id: JobId, work: Work, line: Line) -> Result<Job, sqlx::Error> {
    let attempts: i32 = row.try_get("attempts")?;
    let whose = match (row.try_get("organization_id")?, row.try_get("person_id")?) {
        (Some(id), _) => Whose::Organization(OrganizationId::from_uuid(id)),
        (None, Some(id)) => Whose::Person(PersonId::from_uuid(id)),
        (None, None) => Whose::Nobody,
    };
    Ok(Job {
        id,
        whose,
        app: row.try_get::<Option<_>, _>("app_id")?.map(AppId::from_uuid),
        work,
        sealed: row.try_get("sealed")?,
        attempts: attempts.unsigned_abs(),
        created_at: row.try_get("created_at")?,
        line,
    })
}

#[cfg(test)]
mod tests {

    use hallkeep_core::{Mention, SignedOut};

    use super::*;
    use crate::scope::InOrganization;
    use crate::testing::Fixture;

    /// Work waits from when the database says it was queued, and its clock can be a little ahead.
    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc() + Duration::seconds(5)
    }

    fn told_at(app: AppId, owner: OrganizationId) -> ToldAt {
        ToldAt {
            app: Mention {
                id: app,
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            owner,
            address: "https://wiki.example.com/ended".to_owned(),
            client_id: "wiki-1".to_owned(),
        }
    }

    fn tell(app: AppId, owner: OrganizationId) -> Work {
        Work::TellSignedOut(SignedOut {
            told: told_at(app, owner),
            subject: Uuid::from_u128(7),
            sign_in: Uuid::from_u128(8),
        })
    }

    async fn queue(fixture: &Fixture, own: OrganizationId, job: &NewJob) -> Result<()> {
        let mut tx = fixture.store.begin(InOrganization::from(own)).await?;
        tx.queue(job).await?;
        tx.commit().await
    }

    fn new(whose: OrganizationId, app: Option<AppId>, key: &str, work: Work) -> NewJob {
        NewJob {
            id: JobId::new(),
            whose: Whose::Organization(whose),
            app,
            key: key.to_owned(),
            work,
            sealed: None,
        }
    }

    /// Queues telling an app of the end of a sign-in of someone in `whose`.
    async fn queue_telling(
        fixture: &Fixture,
        whose: OrganizationId,
        (app, owner): (AppId, OrganizationId),
        key: &str,
    ) -> JobId {
        let job = new(whose, Some(app), key, tell(app, owner));
        queue(fixture, whose, &job).await.unwrap();
        job.id
    }

    /// As many apps of `owner` as `apps`, each with as many ends that it has to be told of as `each`.
    async fn queue_many(fixture: &Fixture, owner: OrganizationId, apps: usize, each: usize) {
        let data = serde_json::to_value(tell(AppId::new(), owner)).unwrap();
        fixture
            .database
            .run(format!(
                "INSERT INTO jobs (id, organization_id, kind, app_id, data, key)
                SELECT gen_random_uuid(), '{}', 'tell_signed_out', app, '{data}'::jsonb - 'kind',
                    app || ' ' || number
                FROM (SELECT gen_random_uuid() AS app FROM generate_series(1, {apps})) apps,
                    generate_series(1, {each}) AS number",
                owner.as_uuid()
            ))
            .await;
    }

    #[tokio::test]
    async fn the_same_work_waits_once_and_never_for_another_organization() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let work = tell(a.app, a.organization);
        let told = || new(a.organization, Some(a.app), "told", work.clone());
        assert_eq!(queue(&fixture, a.organization, &told()).await, Ok(()));
        assert_eq!(queue(&fixture, a.organization, &told()).await, Ok(()));
        let other = queue(&fixture, b.organization, &told()).await;
        assert!(matches!(other, Err(Error::Refused { .. })), "{other:?}");
        // It is all there after the app has gone.
        let removed = format!("DELETE FROM apps WHERE id = '{}'", a.app);
        fixture.database.run(removed).await;
        let jobs = fixture.store.take_jobs(&[], now()).await.unwrap();
        let jobs: Vec<_> = jobs.iter().filter(|job| job.work == work).collect();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].app, Some(a.app));
        assert_eq!(jobs[0].whose, Whose::Organization(a.organization));
        assert_eq!((jobs[0].attempts, &jobs[0].sealed), (1, &None));
    }

    #[tokio::test]
    async fn of_several_copies_at_once_one_gets_each_job() {
        let fixture = Fixture::create().await;
        queue_many(&fixture, fixture.a.organization, 1, 40).await;
        queue_many(&fixture, fixture.b.organization, 1, 1).await;
        let mut taken = BTreeSet::new();
        let mut count = 0;
        loop {
            let take = || fixture.store.take_jobs(&[], now());
            let (one, two, three, four) = tokio::join!(take(), take(), take(), take());
            let round: Vec<_> = [one, two, three, four]
                .into_iter()
                .flat_map(Result::unwrap)
                .collect();
            if round.is_empty() {
                break;
            }
            count += round.len();
            taken.extend(round.iter().map(|job| job.id.as_uuid()));
        }
        // What this version does not know, the fixture's, is left alone.
        assert_eq!((count, taken.len()), (41, 41));
    }

    #[tokio::test]
    async fn silent_apps_of_one_organization_hold_up_no_other_and_no_other_work() {
        for (apps, each) in [(40, 8), (100, 20)] {
            let fixture = Fixture::create().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            queue_many(&fixture, a.organization, apps, each).await;
            // None of these ever answers.
            let silent = store.take_jobs(&[], now()).await.unwrap();
            assert_eq!(silent.len(), 8);
            let mut doing: Vec<_> = silent.iter().map(|job| &job.line).collect();
            assert!(store.take_jobs(&doing, now()).await.unwrap().is_empty());

            let mine =
                queue_telling(&fixture, b.organization, (b.app, b.organization), "one").await;
            let letter = new(a.organization, None, "letter", Work::SendMail);
            queue(&fixture, a.organization, &letter).await.unwrap();
            let next = store.take_jobs(&doing, now()).await.unwrap();
            let next: BTreeSet<_> = next.iter().map(|job| job.id.as_uuid()).collect();
            assert_eq!(next, BTreeSet::from([mine.as_uuid(), letter.id.as_uuid()]));

            // Also when they have failed, and their turn comes again.
            for job in &silent {
                store.job_failed(job, "It is silent.", now()).await.unwrap();
            }
            doing.clear();
            let later = now() + pause_after(1);
            let mine =
                queue_telling(&fixture, b.organization, (b.app, b.organization), "two").await;
            let next = store.take_jobs(&doing, later).await.unwrap();
            assert!(next.iter().any(|job| job.id == mine), "{apps} apps");
        }
    }

    #[tokio::test]
    async fn each_place_is_a_line_of_its_own() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        for side in [&fixture.a, &fixture.b] {
            for number in 0..6 {
                let job = new(
                    side.organization,
                    None,
                    &format!("mail {number}"),
                    Work::SendMail,
                );
                queue(&fixture, side.organization, &job).await.unwrap();
                let told = (side.app, side.organization);
                queue_telling(&fixture, side.organization, told, &format!("told {number}")).await;
            }
        }
        let taken = store.take_jobs(&[], now()).await.unwrap();
        assert_eq!(taken.len(), 16);
        for side in [&fixture.a, &fixture.b] {
            let of = Whose::Organization(side.organization);
            for app in [None, Some(side.app)] {
                let own: Vec<_> = taken
                    .iter()
                    .filter(|job| (job.whose, job.app) == (of, app))
                    .collect();
                assert_eq!(own.len(), 4);
                assert!(own.iter().all(|job| job.line == own[0].line));
            }
        }
    }

    #[tokio::test]
    async fn to_ask_for_work_does_not_take_longer_the_more_waits() {
        let fixture = Fixture::create().await;
        let (store, database) = (&fixture.store, &fixture.database);
        queue_many(&fixture, fixture.a.organization, 100, 1000).await;
        database.run("ANALYZE jobs").await;
        for _ in 0..10 {
            let taken = store.take_jobs(&[], now()).await.unwrap();
            assert_eq!(taken.len(), 8);
        }
        // Counted, since time says more of the machine. A connection has said what it read once it is
        // gone.
        for pool in [&store.pool, &store.changing.pool, database.pool()] {
            pool.close().await;
        }
        let others = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()
            AND backend_type = 'client backend' AND pid <> pg_backend_pid()";
        while database.value(others).await != "0" {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let read = "SELECT seq_tup_read + idx_tup_fetch FROM pg_stat_user_tables
            WHERE relname = 'jobs'";
        let read: usize = database.value(read).await.parse().unwrap();
        // To take one line's place is to read a thousand, when all of it is read.
        assert!((80..5000).contains(&read), "{read}");
    }

    #[tokio::test]
    async fn a_place_that_fails_is_tried_by_one_job_at_a_time_until_something_gets_there() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        for number in 0..9 {
            let told = (a.app, a.organization);
            queue_telling(&fixture, a.organization, told, &format!("told {number}")).await;
        }
        let start = now();
        let take = async |after| store.take_jobs(&[], start + after).await.unwrap();
        let first = take(Duration::ZERO).await;
        assert_eq!(first.len(), 4);
        for job in &first {
            // Four that were under way at once count as one failure.
            let failed = store.job_failed(job, "It is silent.", start).await.unwrap();
            let failed = failed.unwrap();
            assert_eq!(failed.again_at, Some(start + pause_after(1)));
            assert!((failed.since - start).abs() < Duration::MILLISECOND);
        }
        let mut at = pause_after(1);
        for failures in 2..5 {
            assert!(take(at - Duration::SECOND).await.is_empty(), "{failures}");
            let (one, two) = tokio::join!(take(at), take(at));
            let taken = [one, two].concat_jobs();
            assert_eq!(taken.len(), 1, "{failures}");
            assert!(take(at + TAKEN_FOR - Duration::SECOND).await.is_empty());
            let failed = store.job_failed(&taken[0], "It is silent.", start + at);
            let failed = failed.await.unwrap().unwrap();
            assert!((failed.since - start).abs() < Duration::MILLISECOND);
            at += pause_after(failures);
        }
        let one = take(at).await;
        assert_eq!(one.len(), 1);
        store.job_done(&one[0], start + at).await.unwrap();
        assert_eq!(take(at).await.len(), 4);
        let silent = "SELECT count(*) FROM silent_lines WHERE line LIKE 'tell_signed_out%'";
        assert_eq!(fixture.database.value(silent).await, "0");
    }

    /// Those whose time has not come take no place from one whose time has.
    #[tokio::test]
    async fn places_that_wait_after_a_failure_are_passed_over() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        queue_many(&fixture, a.organization, 9, 1).await;
        let own = (a.app, a.organization);
        let last = queue_telling(&fixture, a.organization, own, "last").await;
        let sql = format!(
            "INSERT INTO silent_lines (line, since, next_at)
                SELECT line, now(), CASE WHEN id = '{0}' THEN now() ELSE now() + interval '1 hour' END
                FROM jobs WHERE kind = 'tell_signed_out';
            UPDATE jobs SET next_at = now() - interval '1 hour' WHERE id <> '{0}'",
            last.as_uuid()
        );
        fixture.database.run(sql).await;
        let taken = store.take_jobs(&[], now()).await.unwrap();
        let taken: Vec<_> = taken.iter().map(|job| job.id).collect();
        assert_eq!(taken, [last]);
    }

    /// Two answers in one, which is all that a test needs of them.
    trait Both {
        fn concat_jobs(self) -> Vec<Job>;
    }

    impl Both for [Vec<Job>; 2] {
        fn concat_jobs(self) -> Vec<Job> {
            self.into_iter().flatten().collect()
        }
    }

    #[tokio::test]
    async fn work_that_nobody_finished_is_taken_again_and_only_the_last_says_what_came_of_it() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let id = queue_telling(&fixture, a.organization, (a.app, a.organization), "told").await;
        let state = async || {
            let state = format!(
                "SELECT concat_ws(' ', done_at IS NOT NULL, attempts, last_error, data = '{{}}')
                FROM jobs WHERE id = '{}'",
                id.as_uuid()
            );
            fixture.database.value(state).await
        };
        let start = now();
        let take = async |after| store.take_jobs(&[], start + after).await.unwrap();
        // This copy of the program stops in the middle.
        let first = take(Duration::ZERO).await.remove(0);
        assert!(take(TAKEN_FOR - Duration::SECOND).await.is_empty());
        let second = take(TAKEN_FOR).await.remove(0);
        assert_eq!((second.id, second.attempts), (first.id, 2));
        // It was only slow, and says so when another has begun.
        store.job_done(&first, start).await.unwrap();
        assert_eq!(store.job_failed(&first, "late", start).await, Ok(None));
        let day = Duration::DAY;
        assert_eq!(
            store.job_failed(&first, "late", start + day).await,
            Ok(None)
        );
        assert_eq!(state().await, "f 2 f");
        assert!(take(TAKEN_FOR).await.is_empty());

        let failed = store.job_failed(&second, "busy", start).await.unwrap();
        assert_eq!(failed.unwrap().again_at, Some(start + pause_after(2)));
        assert_eq!(state().await, "f 2 busy f");
        assert!(take(pause_after(2) - Duration::SECOND).await.is_empty());
        let third = take(pause_after(2)).await.remove(0);
        store.job_done(&third, start).await.unwrap();
        assert_eq!(state().await, "t 3 t");
        assert!(take(Duration::DAY).await.is_empty());
        let not_told = "SELECT count(*) FROM audit_log WHERE kind = 'sign_out_not_told'";
        assert_eq!(fixture.database.value(not_told).await, "0");
    }

    /// The entries of an organization about apps that were not told.
    async fn not_told(fixture: &Fixture, organization: OrganizationId) -> String {
        let log = format!(
            "SELECT coalesce(string_agg(concat_ws(' ', actor, details #>> '{{app,title}}',
                details ->> 'why', details -> 'given_up'), ', ' ORDER BY at, id), '')
            FROM audit_log WHERE kind = 'sign_out_not_told' AND organization_id = '{}'",
            organization.as_uuid()
        );
        fixture.database.value(log).await
    }

    #[tokio::test]
    async fn an_app_that_cannot_be_told_is_in_the_log_of_its_organization_and_when_given_up_in_theirs()
     {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        // An app of A's, where people of B's came in too.
        for (whose, key) in [(a, "one"), (b, "two"), (b, "three")] {
            queue_telling(&fixture, whose.organization, (a.app, a.organization), key).await;
        }
        let start = now();
        let taken = store.take_jobs(&[], start).await.unwrap();
        assert_eq!(taken.len(), 3);
        for job in &taken {
            store.job_failed(job, "It is silent.", start).await.unwrap();
        }
        assert_eq!(not_told(&fixture, a.organization).await, "");
        let mut at = start + pause_after(1);
        for failures in 2..4 {
            let taken = store.take_jobs(&[], at).await.unwrap().remove(0);
            store.job_failed(&taken, "It is silent.", at).await.unwrap();
            // Once, and not at each failure after it.
            assert_eq!(
                not_told(&fixture, a.organization).await,
                "system Wiki It is silent. false"
            );
            at += pause_after(failures);
        }
        assert_eq!(not_told(&fixture, b.organization).await, "");

        let late = start + GIVEN_UP_AFTER + Duration::MINUTE;
        let taken = store.take_jobs(&[], late).await.unwrap();
        assert_eq!(taken.len(), 1);
        let failed = store.job_failed(&taken[0], "It is silent.", late).await;
        assert_eq!(failed.unwrap().unwrap().again_at, None);
        // With it all the others that are as old, and each organization reads of it once.
        assert_eq!(
            not_told(&fixture, a.organization).await,
            "system Wiki It is silent. false, system Wiki It is silent. true"
        );
        assert_eq!(
            not_told(&fixture, b.organization).await,
            "system Wiki It is silent. true"
        );
        let given_up = "SELECT count(*) FROM jobs WHERE kind = 'tell_signed_out'
            AND done_at IS NOT NULL AND last_error = 'It is silent.'";
        assert_eq!(fixture.database.value(given_up).await, "3");
    }

    #[tokio::test]
    async fn work_that_cannot_be_read_is_given_up_and_holds_up_nothing() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        for key in ["one", "two"] {
            queue_telling(&fixture, a.organization, (a.app, a.organization), key).await;
        }
        let spoil = "UPDATE jobs SET data = '{}' WHERE key = 'one'";
        fixture.database.run(spoil).await;
        assert_eq!(store.take_jobs(&[], now()).await.unwrap().len(), 1);
        let given_up = "SELECT concat_ws(' ', key, last_error) FROM jobs WHERE done_at IS NOT NULL";
        assert_eq!(
            fixture.database.value(given_up).await,
            "one What there is to do cannot be read."
        );
    }

    #[test]
    fn every_kind_of_work_is_known() {
        let (app, session) = (AppId::new(), SessionId::new().as_uuid());
        for work in [
            tell(app, OrganizationId::new()),
            Work::EndSignInsToApp { app, told: None },
            Work::EndSignInsOfSession { session },
            Work::SendRecovery,
            Work::SendMail,
        ] {
            // So that a new one is added here as well.
            match work {
                Work::TellSignedOut(_)
                | Work::EndSignInsToApp { .. }
                | Work::EndSignInsOfSession { .. }
                | Work::SendRecovery
                | Work::SendMail => {}
            }
            let stored = serde_json::to_value(&work).unwrap();
            assert!(KINDS.contains(&stored["kind"].as_str().unwrap()));
        }
    }
}
