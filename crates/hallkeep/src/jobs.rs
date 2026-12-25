//! Does the work that waits, beside whatever else the program does.
//!
//! Several copies of the program can run. The database gives each job to one of them, for two minutes.
//! A copy that stops in the middle has then lost it, and another does it again. So a job is done at
//! least once, and twice only if its copy stopped after doing it and before saying so.
//!
//! What goes to the same place is one line. While a copy is busy with a line it takes no more of it,
//! so a place that never answers holds up what else goes there and nothing beside it.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::{Job, Jobs, Work};
use hallkeep_keys::{KeyRing, KeysNow};
use hallkeep_store::Store;
use time::OffsetDateTime;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::{sleep, timeout};

use crate::mail::Mailer;
use crate::outgoing::Outgoing;

mod letters;
mod recovery;
mod sign_out;

/// How soon work begins that is queued while there is nothing else to do.
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// How much one copy does at once.
const AT_ONCE: usize = 32;
/// Less than the two minutes for which a job is this copy's.
const LONGEST: Duration = Duration::from_secs(60);

/// How long after the first failure it is tried again. Each pause is three times the one before.
const FIRST_PAUSE: time::Duration = time::Duration::seconds(10);
const LONGEST_PAUSE: time::Duration = time::Duration::hours(3);
/// How old work can get. An app that was away for a day has forgotten its sign-ins, or never comes
/// back.
const GIVEN_UP_AFTER: time::Duration = time::Duration::days(1);

/// Why work could not be done, for the operator. It holds no secret and names nobody.
pub struct NotDone(pub String);

impl NotDone {
    fn because(error: impl Display) -> Self {
        Self(error.to_string())
    }
}

/// What there is to do it with.
#[allow(dead_code, reason = "tickets 12 and 13 use the rest")]
pub struct With {
    pub store: Store,
    pub ring: Arc<KeyRing>,
    pub keys: KeysNow,
    pub mailer: Mailer,
    pub outgoing: Outgoing,
}

/// When to try again what has failed `attempts` times. None when that would be too late.
fn again_at(job: &Job, now: OffsetDateTime) -> Option<OffsetDateTime> {
    let times = 3_i32.checked_pow(job.attempts.saturating_sub(1));
    let pause = times.map_or(LONGEST_PAUSE, |times| FIRST_PAUSE * times);
    let at = now + pause.min(LONGEST_PAUSE);
    (at <= job.created_at + GIVEN_UP_AFTER).then_some(at)
}

pub async fn keep_doing(with: Arc<With>) {
    let mut doing = JoinSet::new();
    let mut jobs: HashMap<Id, Job> = HashMap::new();
    loop {
        let free = AT_ONCE.saturating_sub(jobs.len());
        for job in take(&with, free, &jobs).await {
            let (with, own) = (with.clone(), job.clone());
            let task = doing.spawn(async move { do_one(&with, &own).await });
            jobs.insert(task.id(), job);
        }
        tokio::select! {
            Some(ended) = doing.join_next_with_id() => end(&with.store, ended, &mut jobs).await,
            () = sleep(LOOKS_EVERY) => {}
        }
        // Those that ended with it, so that the database is asked once for all of them.
        while let Some(ended) = doing.try_join_next_with_id() {
            end(&with.store, ended, &mut jobs).await;
        }
    }
}

/// Nothing while this copy has no signing keys, as one that started before setup has none for a minute.
/// It could tell no app anything, and would only use up what another copy can do.
async fn take(with: &With, free: usize, doing: &HashMap<Id, Job>) -> Vec<Job> {
    let now = OffsetDateTime::now_utc();
    let ready = with
        .keys
        .borrow()
        .as_ref()
        .is_some_and(|keys| keys.signer.is_fresh(now));
    let Some(free) = u32::try_from(free).ok().filter(|free| ready && *free > 0) else {
        return Vec::new();
    };
    let busy: Vec<String> = doing.values().map(|job| job.line.clone()).collect();
    let taken = with.store.take_jobs(free, &busy, now).await;
    taken.unwrap_or_else(|error| {
        tracing::error!(code = error.code(), "{error}");
        Vec::new()
    })
}

async fn do_one(with: &With, job: &Job) -> Result<(), NotDone> {
    let done = async {
        match &job.work {
            Work::TellSignedOut(end) => sign_out::tell(with, end).await,
            Work::SendRecovery => recovery::send(with, job).await,
            Work::SendMail => letters::send(with, job).await,
        }
    };
    let late = |_| NotDone("It took longer than a minute.".to_owned());
    timeout(LONGEST, done).await.map_err(late)?
}

/// Says what came of one. When that cannot be said, the job comes back by itself in two minutes.
async fn end(
    store: &Store,
    ended: Result<(Id, Result<(), NotDone>), JoinError>,
    jobs: &mut HashMap<Id, Job>,
) {
    let (id, done) = ended.unwrap_or_else(|error| {
        let why = "Something went wrong in Hallkeep while it did this. Its log says more.";
        (error.id(), Err(NotDone(why.to_owned())))
    });
    let Some(job) = jobs.remove(&id) else {
        return;
    };
    let now = OffsetDateTime::now_utc();
    let said = match done {
        Ok(()) => store.job_done(&job, now).await,
        Err(NotDone(why)) => {
            let again_at = again_at(&job, now);
            let (id, attempts) = (job.id.to_string(), job.attempts);
            match again_at {
                Some(_) => tracing::warn!(id, attempts, "Work has to be done again later. {why}"),
                None => tracing::error!(id, attempts, "Work was given up. {why}"),
            }
            store.job_failed(&job, &why, again_at, now).await
        }
    };
    if let Err(error) = said {
        tracing::error!(code = error.code(), "{error}");
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{JobId, Whose};

    use super::*;

    #[test]
    fn pauses_grow_until_a_day_has_passed() {
        let created_at = OffsetDateTime::UNIX_EPOCH;
        let mut job = Job {
            id: JobId::new(),
            whose: Whose::Nobody,
            app: None,
            work: Work::SendMail,
            sealed: None,
            attempts: 0,
            created_at,
            line: String::new(),
        };
        let (mut now, mut pauses) = (created_at, Vec::new());
        loop {
            job.attempts += 1;
            let Some(at) = again_at(&job, now) else {
                break;
            };
            pauses.push((at - now).whole_seconds());
            now = at;
        }
        let hours_3 = 3 * 60 * 60;
        assert_eq!(pauses[..7], [10, 30, 90, 270, 810, 2430, 7290]);
        assert!(pauses[7..].iter().all(|pause| *pause == hours_3));
        let day = time::Duration::days(1);
        assert!(now <= created_at + day && now > created_at + day - LONGEST_PAUSE);
        // However often it was taken by copies that stopped.
        job.attempts = u32::MAX;
        assert_eq!(again_at(&job, created_at), Some(created_at + LONGEST_PAUSE));
        assert_eq!(again_at(&job, created_at + day), None);
    }
}
