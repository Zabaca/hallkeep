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

use hallkeep_core::{Job, Jobs, Line, SessionId, Whose, Work};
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

pub async fn keep_doing(with: Arc<With>) {
    let mut doing = JoinSet::new();
    let mut jobs: HashMap<Id, Job> = HashMap::new();
    loop {
        for job in take(&with, &jobs).await {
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
async fn take(with: &With, doing: &HashMap<Id, Job>) -> Vec<Job> {
    let now = OffsetDateTime::now_utc();
    let is_ready = with
        .keys
        .borrow()
        .as_ref()
        .is_some_and(|keys| keys.signer.is_fresh(now));
    if !is_ready {
        return Vec::new();
    }
    let lines: Vec<&Line> = doing.values().map(|job| &job.line).collect();
    let taken = with.store.take_jobs(&lines, now).await;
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
                ended.await.map_err(NotDone::because)
            }
            (Work::EndSignInsOfSession { session }, Whose::Person(person)) => {
                let session = SessionId::from_uuid(*session);
                let ended = with.store.end_sign_ins_of_session(person, session);
                ended.await.map_err(NotDone::because)
            }
            (Work::EndSignInsToApp { .. } | Work::EndSignInsOfSession { .. }, _) => {
                Err(NotDone("It does not say whose sign-ins ended.".to_owned()))
            }
            (Work::SendRecovery, _) => recovery::send(with, job).await,
            (Work::SendMail, _) => letters::send(with, job).await,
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
        Err(NotDone(why)) => match store.job_failed(&job, &why, now).await {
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
