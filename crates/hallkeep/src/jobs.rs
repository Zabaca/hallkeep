//! Does the work that waits (ticket 11 writes how it is taken and when it is tried again).

use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::{Job, Jobs, Work};
use hallkeep_keys::{KeyRing, KeysNow};
use hallkeep_store::Store;
use time::OffsetDateTime;
use tokio::time::sleep;

use crate::mail::Mailer;
use crate::outgoing::Outgoing;

mod letters;
mod recovery;
mod sign_out;

/// How soon work begins that is queued while there is nothing else to do.
const LOOKS_EVERY: Duration = Duration::from_secs(5);

/// Why work could not be done, for the operator. It holds no secret and names nobody.
pub struct NotDone(pub String);

/// What there is to do it with.
#[allow(dead_code, reason = "tickets 11, 12 and 13 use the rest")]
pub struct With {
    pub store: Store,
    pub ring: Arc<KeyRing>,
    pub keys: KeysNow,
    pub mailer: Mailer,
    pub outgoing: Outgoing,
}

pub async fn keep_doing(with: &With) {
    loop {
        match with.store.take_jobs(OffsetDateTime::now_utc()).await {
            Ok(jobs) => {
                for job in jobs {
                    done(with, &job).await;
                }
            }
            Err(error) => tracing::error!(code = error.code(), "{error}"),
        }
        sleep(LOOKS_EVERY).await;
    }
}

/// Does one, and says what came of it.
async fn done(with: &With, job: &Job) {
    let done = match &job.work {
        Work::TellSignedOut { app_session } => sign_out::tell(with, job, *app_session).await,
        Work::SendRecovery => recovery::send(with, job).await,
        Work::SendMail => letters::send(with, job).await,
    };
    let now = OffsetDateTime::now_utc();
    let said = match done {
        Ok(()) => with.store.job_done(job.id, now).await,
        // Ticket 11 says when it is tried again. Until then it is given up.
        Err(NotDone(why)) => with.store.job_failed(job.id, &why, None, now).await,
    };
    if let Err(error) = said {
        tracing::error!(code = error.code(), "{error}");
    }
}
