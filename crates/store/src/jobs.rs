//! Work that waits to be done (ticket 11): queued by whoever needs it, and taken by one copy of the
//! program at a time.

use hallkeep_core::{
    Actor, AppId, Event, Job, JobId, Jobs, NewJob, OrganizationId, PersonId, Whose, Work,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::{Duration, OffsetDateTime};

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{System, Tx};

/// How long a job that was taken is nobody else's. A copy of the program that stops in the middle
/// holds it up for no longer. Whoever does it takes less, or it is done twice.
const TAKEN_FOR: Duration = Duration::minutes(2);

/// How many are taken at once of what goes to the same place, so that one that does not answer
/// leaves room for the others.
const EACH_LINE: i64 = 4;

/// The names of [`Work`]. What a later version queued is left to it.
const KINDS: [&str; 3] = ["tell_signed_out", "send_recovery", "send_mail"];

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

impl Jobs for Store {
    async fn take_jobs(
        &self,
        up_to: u32,
        busy: &[String],
        now: OffsetDateTime,
    ) -> Result<Vec<Job>> {
        self.system(System::Jobs, |mut tx| async move {
            // A row that another copy takes at this moment is passed over, and one that it took just
            // before is looked at again when it is locked. So nobody waits, and one gets it.
            let rows = sqlx::query(
                "WITH due AS (
                    SELECT id, line FROM (
                        SELECT id, next_at, line,
                            row_number() OVER (PARTITION BY line ORDER BY next_at, id) AS place
                        FROM (
                            SELECT id, next_at, coalesce(app_id::text,
                                concat_ws(' ', kind, organization_id)) AS line
                            FROM jobs
                            WHERE done_at IS NULL AND next_at <= $1 AND kind = ANY($2)) waiting
                        WHERE line <> ALL($3)) ranked
                    WHERE place <= $4 ORDER BY next_at, id LIMIT $5),
                free AS (
                    SELECT j.id, due.line FROM jobs j JOIN due ON due.id = j.id
                    WHERE j.done_at IS NULL AND j.next_at <= $1
                    FOR NO KEY UPDATE OF j SKIP LOCKED)
                UPDATE jobs SET attempts = attempts + 1, next_at = $1 + $6 FROM free
                WHERE jobs.id = free.id
                RETURNING jobs.id, organization_id, person_id, kind, app_id, data, sealed, attempts,
                    created_at, free.line",
            )
            .bind(now)
            .bind(KINDS.as_slice())
            .bind(busy)
            .bind(EACH_LINE)
            .bind(i64::from(up_to))
            .bind(TAKEN_FOR)
            .fetch_all(tx.connection())
            .await?;
            let mut jobs = Vec::with_capacity(rows.len());
            for row in &rows {
                let id = JobId::from_uuid(row.try_get("id")?);
                if let Some(work) = work(row)? {
                    jobs.push(job(row, id, work)?);
                    continue;
                }
                let unreadable = "What there is to do cannot be read.";
                tracing::error!(
                    code = "job_unreadable",
                    job = %id.as_uuid(),
                    "Work that waited cannot be read, so it is given up. Run the version of Hallkeep that queued it, or a later one."
                );
                tx.give_up(id, row.try_get("attempts")?, unreadable, now)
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
            Ok((tx, ()))
        })
        .await
    }

    async fn job_failed(
        &self,
        job: &Job,
        why: &str,
        again_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.system(System::Jobs, |mut tx| async move {
            let Some(again_at) = again_at else {
                let given_up = tx.give_up(job.id, attempts(job), why, now).await?;
                return match (&job.work, job.whose) {
                    (Work::TellSignedOut(end), Whose::Organization(id)) if given_up => {
                        let mut tx = tx.in_organization(id).await?;
                        let app = end.app.clone();
                        let event = Event::SignOutNotTold { app };
                        tx.record(Actor::System, &event).await?;
                        Ok((tx.enter(System::Jobs).await?, ()))
                    }
                    _ => Ok((tx, ())),
                };
            };
            sqlx::query(
                "UPDATE jobs SET next_at = $3, last_error = $4
                WHERE id = $1 AND attempts = $2 AND done_at IS NULL",
            )
            .bind(job.id.as_uuid())
            .bind(attempts(job))
            .bind(again_at)
            .bind(why)
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }
}

/// By this it is seen whether another copy has taken it since.
fn attempts(job: &Job) -> i32 {
    i32::try_from(job.attempts).unwrap_or(i32::MAX)
}

impl Tx<System> {
    /// False when another copy of the program has taken it since.
    async fn give_up(
        &mut self,
        id: JobId,
        attempts: i32,
        why: &str,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE jobs SET done_at = $3, last_error = $4
            WHERE id = $1 AND attempts = $2 AND done_at IS NULL",
        )
        .bind(id.as_uuid())
        .bind(attempts)
        .bind(now)
        .bind(why)
        .execute(self.connection())
        .await?;
        Ok(done.rows_affected() == 1)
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

fn job(row: &PgRow, id: JobId, work: Work) -> Result<Job, sqlx::Error> {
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
        line: row.try_get("line")?,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use hallkeep_core::{Mention, SignedOut};
    use uuid::Uuid;

    use super::*;
    use crate::scope::InOrganization;
    use crate::testing::Fixture;

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn tell(app: AppId) -> Work {
        Work::TellSignedOut(SignedOut {
            app: Mention {
                id: app,
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            address: "https://wiki.example.com/ended".to_owned(),
            client_id: "wiki-1".to_owned(),
            subject: Uuid::from_u128(7),
            sign_in: Uuid::from_u128(8),
        })
    }

    async fn queue(fixture: &Fixture, own: OrganizationId, job: &NewJob) -> Result<()> {
        let mut tx = fixture.store.begin(InOrganization::from(own)).await?;
        tx.queue(job).await?;
        tx.commit().await
    }

    fn new(whose: OrganizationId, app: Option<AppId>, key: String, work: Work) -> NewJob {
        NewJob {
            id: JobId::new(),
            whose: Whose::Organization(whose),
            app,
            key,
            work,
            sealed: None,
        }
    }

    #[tokio::test]
    async fn the_same_work_waits_once_and_never_for_another_organization() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let work = tell(a.app);
        let told = || new(a.organization, Some(a.app), "told".to_owned(), work.clone());
        assert_eq!(queue(&fixture, a.organization, &told()).await, Ok(()));
        assert_eq!(queue(&fixture, a.organization, &told()).await, Ok(()));
        let other = queue(&fixture, b.organization, &told()).await;
        assert!(matches!(other, Err(Error::Refused { .. })), "{other:?}");
        // It is all there after the app has gone.
        let removed = format!("DELETE FROM apps WHERE id = '{}'", a.app);
        fixture.database.run(removed).await;
        let jobs = fixture.store.take_jobs(100, &[], now()).await.unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!((&jobs[0].work, jobs[0].app), (&work, Some(a.app)));
        assert_eq!(jobs[0].whose, Whose::Organization(a.organization));
        assert_eq!((jobs[0].attempts, &jobs[0].sealed), (1, &None));
    }

    /// 40 jobs for one app, and one for another that is queued last.
    async fn many() -> (Fixture, JobId) {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        for number in 0..40 {
            let key = format!("told {number}");
            let job = new(a.organization, Some(a.app), key, tell(a.app));
            queue(&fixture, a.organization, &job).await.unwrap();
        }
        let last = new(b.organization, Some(b.app), "told".to_owned(), tell(b.app));
        queue(&fixture, b.organization, &last).await.unwrap();
        (fixture, last.id)
    }

    #[tokio::test]
    async fn of_several_copies_at_once_one_gets_each_job() {
        let (fixture, _) = many().await;
        let mut taken = BTreeSet::new();
        let mut count = 0;
        loop {
            let take = || fixture.store.take_jobs(100, &[], now());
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
    async fn an_app_that_does_not_answer_leaves_room_for_the_others() {
        let (fixture, last) = many().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let taken = store.take_jobs(100, &[], now()).await.unwrap();
        assert_eq!(taken.len(), 5);
        assert!(taken.iter().any(|job| job.id == last));
        let line = &taken
            .iter()
            .find(|job| job.app == Some(a.app))
            .unwrap()
            .line;
        let busy = std::slice::from_ref(line);
        assert!(store.take_jobs(100, busy, now()).await.unwrap().is_empty());
        assert_eq!(store.take_jobs(3, &[], now()).await.unwrap().len(), 3);
        assert!(store.take_jobs(0, &[], now()).await.unwrap().is_empty());
        // Mail for one organization is one line, and mail for another another.
        for side in [&fixture.a, &fixture.b] {
            for number in 0..6 {
                let key = format!("mail {number}");
                let job = new(side.organization, None, key, Work::SendMail);
                queue(&fixture, side.organization, &job).await.unwrap();
            }
        }
        let mail = store.take_jobs(100, busy, now()).await.unwrap();
        assert_eq!(mail.len(), 8);
        assert!(mail.iter().all(|job| job.work == Work::SendMail));
    }

    #[tokio::test]
    async fn work_that_nobody_finished_is_taken_again_and_only_the_last_says_what_came_of_it() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let job = new(a.organization, Some(a.app), "told".to_owned(), tell(a.app));
        queue(&fixture, a.organization, &job).await.unwrap();
        let state = async || {
            let state = format!(
                "SELECT concat_ws(' ', done_at IS NOT NULL, attempts, last_error, data = '{{}}')
                FROM jobs WHERE id = '{}'",
                job.id.as_uuid()
            );
            fixture.database.value(state).await
        };
        let start = now();
        let take = async |after| store.take_jobs(9, &[], start + after).await.unwrap();
        // This copy of the program stops in the middle.
        let first = take(Duration::ZERO).await.remove(0);
        assert!(take(TAKEN_FOR - Duration::SECOND).await.is_empty());
        let second = take(TAKEN_FOR).await.remove(0);
        assert_eq!((second.id, second.attempts), (first.id, 2));
        // It was only slow, and says so when another has begun.
        store.job_done(&first, start).await.unwrap();
        store.job_failed(&first, "late", None, start).await.unwrap();
        let again = Some(start);
        store
            .job_failed(&first, "late", again, start)
            .await
            .unwrap();
        assert_eq!(state().await, "f 2 f");
        assert!(take(TAKEN_FOR).await.is_empty());

        let again = Some(start + Duration::HOUR);
        store
            .job_failed(&second, "busy", again, start)
            .await
            .unwrap();
        assert_eq!(state().await, "f 2 busy f");
        assert!(take(Duration::HOUR - Duration::SECOND).await.is_empty());
        let third = take(Duration::HOUR).await.remove(0);
        store.job_done(&third, start).await.unwrap();
        assert_eq!(state().await, "t 3 t");
        assert!(take(Duration::DAY).await.is_empty());
        let not_told = "SELECT count(*) FROM audit_log WHERE kind = 'sign_out_not_told'";
        assert_eq!(fixture.database.value(not_told).await, "0");
    }

    #[tokio::test]
    async fn an_app_that_was_never_told_is_in_the_log_of_the_persons_organization() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let job = new(a.organization, Some(a.app), "told".to_owned(), tell(a.app));
        queue(&fixture, a.organization, &job).await.unwrap();
        let taken = store.take_jobs(9, &[], now()).await.unwrap().remove(0);
        for _ in 0..2 {
            let failed = store.job_failed(&taken, "It does not answer.", None, now());
            failed.await.unwrap();
        }
        let log = format!(
            "SELECT string_agg(concat_ws(' ', actor, details #>> '{{app,title}}'), ', ')
            FROM audit_log WHERE kind = 'sign_out_not_told' AND organization_id = '{}'",
            a.organization
        );
        assert_eq!(fixture.database.value(log).await, "system Wiki");
        let why = format!(
            "SELECT last_error FROM jobs WHERE done_at IS NOT NULL AND id = '{}'",
            job.id.as_uuid()
        );
        assert_eq!(fixture.database.value(why).await, "It does not answer.");
    }

    #[tokio::test]
    async fn work_that_cannot_be_read_is_given_up_and_holds_up_nothing() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        for key in ["one", "two"] {
            let job = new(a.organization, Some(a.app), key.to_owned(), tell(a.app));
            queue(&fixture, a.organization, &job).await.unwrap();
        }
        let spoil = "UPDATE jobs SET data = '{}' WHERE key = 'one'";
        fixture.database.run(spoil).await;
        assert_eq!(store.take_jobs(9, &[], now()).await.unwrap().len(), 1);
        let given_up = "SELECT concat_ws(' ', key, last_error) FROM jobs WHERE done_at IS NOT NULL";
        assert_eq!(
            fixture.database.value(given_up).await,
            "one What there is to do cannot be read."
        );
    }

    #[test]
    fn every_kind_of_work_is_known() {
        for work in [tell(AppId::new()), Work::SendRecovery, Work::SendMail] {
            // So that a new one is added here as well.
            match work {
                Work::TellSignedOut(_) | Work::SendRecovery | Work::SendMail => {}
            }
            let stored = serde_json::to_value(&work).unwrap();
            assert!(KINDS.contains(&stored["kind"].as_str().unwrap()));
        }
    }
}
