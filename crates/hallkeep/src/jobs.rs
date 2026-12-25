//! Does the work that waits, beside whatever else the program does.
//!
//! Several copies of the program can run. The database gives each job to one of them, for two minutes.
//! A copy that stops in the middle has then lost it, and another does it again. So a job is done at
//! least once, and twice only if its copy stopped after doing it and before saying so.
//!
//! What goes to the same place is one line, and the places of this copy are shared out among lines,
//! organizations and kinds of work ([`hallkeep_core::share_out`]). So a place that never answers, or
//! an organization with a hundred of them, holds up nobody else.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::{Doing, Job, Jobs, Met, SessionId, Whose, Work};
use hallkeep_keys::{KeyRing, KeysNow};
use hallkeep_store::Store;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::{sleep, timeout};

use crate::mail::Mailer;
use crate::outgoing::Outgoing;

mod letters;
mod recovery;
mod sign_out;

/// How soon work begins that is queued while there is nothing else to do.
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// Less than the two minutes for which a job is this copy's.
const LONGEST: Duration = Duration::from_secs(60);

/// Why work could not be done, for whoever looks after the place it goes to. It holds no secret and
/// names nobody.
pub struct NotDone {
    met: Met,
    why: String,
}

impl NotDone {
    /// Nothing else that goes there could be done now either, so all of it waits.
    pub fn silence(why: impl Display) -> Self {
        Self {
            met: Met::Silence,
            why: why.to_string(),
        }
    }

    /// The place answered that it does not take this one.
    pub fn refusal(why: impl Display) -> Self {
        Self {
            met: Met::Refusal,
            why: why.to_string(),
        }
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

/// What this copy has begun and not finished.
#[derive(Default)]
struct UnderWay {
    jobs: HashMap<Id, Job>,
    doing: Doing,
}

pub async fn keep_doing(with: Arc<With>) {
    let mut tasks = JoinSet::new();
    let mut under_way = UnderWay::default();
    loop {
        for job in take(&with, &under_way.doing).await {
            let (with, own) = (with.clone(), job.clone());
            let task = tasks.spawn(async move { do_one(&with, &own).await });
            under_way.doing.begins(&job.line);
            under_way.jobs.insert(task.id(), job);
        }
        tokio::select! {
            Some(ended) = tasks.join_next_with_id() => end(&with.store, ended, &mut under_way).await,
            () = sleep(LOOKS_EVERY) => {}
        }
        // Those that ended with it, so that the database is asked once for all of them.
        while let Some(ended) = tasks.try_join_next_with_id() {
            end(&with.store, ended, &mut under_way).await;
        }
    }
}

/// Nothing while this copy has no signing keys, as one that started before setup has none for a minute.
/// It could tell no app anything, and would only use up what another copy can do.
async fn take(with: &With, doing: &Doing) -> Vec<Job> {
    let now = OffsetDateTime::now_utc();
    let is_ready = with
        .keys
        .borrow()
        .as_ref()
        .is_some_and(|keys| keys.signer.is_fresh(now));
    if !is_ready {
        return Vec::new();
    }
    let taken = with.store.take_jobs(doing, now).await;
    taken.unwrap_or_else(|error| {
        tracing::error!(code = error.code(), "{error}");
        Vec::new()
    })
}

async fn do_one(with: &With, job: &Job) -> Result<(), NotDone> {
    let done = async {
        match (&job.work, job.whose) {
            (Work::TellSignedOut(end), _) => sign_out::tell(with, end).await,
            (Work::EndSignInsToApp { app, told }, Whose::Organization(id)) => {
                let ended = with.store.end_sign_ins_to_app(id, *app, told.as_ref());
                ended.await.map_err(NotDone::silence)
            }
            (Work::EndSignInsOfSession { session }, Whose::Person(person)) => {
                let session = SessionId::from_uuid(*session);
                let ended = with.store.end_sign_ins_of_session(person, session);
                ended.await.map_err(NotDone::silence)
            }
            (Work::EndSignInsToApp { .. } | Work::EndSignInsOfSession { .. }, _) => {
                Err(NotDone::silence("It does not say whose sign-ins ended."))
            }
            (Work::SendRecovery, _) => recovery::send(with, job).await,
            (Work::SendMail, _) => letters::send(with, job).await,
        }
    };
    let late = |_| NotDone::silence("It took longer than a minute.");
    timeout(LONGEST, done).await.map_err(late)?
}

/// Says what came of one. When that cannot be said, the job comes back by itself in two minutes.
async fn end(
    store: &Store,
    ended: Result<(Id, Result<(), NotDone>), JoinError>,
    under_way: &mut UnderWay,
) {
    let (id, done) = ended.unwrap_or_else(|error| {
        let why = "Something went wrong in Hallkeep while it did this. Its log says more.";
        (error.id(), Err(NotDone::silence(why)))
    });
    let Some(job) = under_way.jobs.remove(&id) else {
        return;
    };
    under_way.doing.ends(&job.line);
    let now = OffsetDateTime::now_utc();
    let said = match done {
        Ok(()) => store.job_done(&job, now).await,
        Err(NotDone { met, why }) => match store.job_failed(&job, met, &why, now).await {
            Ok(Some(not_done)) => {
                let since = not_done.since.format(&Rfc3339).unwrap_or_default();
                let (what, app) = what(&job.work);
                let (id, kind) = (job.id.to_string(), &job.line.kind);
                if not_done.again_at.is_some() {
                    tracing::warn!(id, kind, app, since, "{what}, and it is tried again. {why}");
                } else {
                    tracing::error!(id, kind, app, since, "{what}, and it was given up. {why}");
                }
                Ok(())
            }
            // Another copy has it, and will say what comes of it.
            Ok(None) => Ok(()),
            Err(error) => Err(error),
        },
    };
    if let Err(error) = said {
        tracing::error!(code = error.code(), "{error}");
    }
}

/// What could not be done, and for which app.
fn what(work: &Work) -> (&'static str, Option<&str>) {
    match work {
        Work::TellSignedOut(end) => (
            "An app could not be told that someone signed out",
            Some(&end.told.app.name),
        ),
        Work::EndSignInsToApp { .. } | Work::EndSignInsOfSession { .. } => (
            "The end of sign-ins, which work no more, could not be written down",
            None,
        ),
        Work::SendRecovery => ("A recovery link could not be sent", None),
        Work::SendMail => ("A letter could not be sent", None),
    }
}
