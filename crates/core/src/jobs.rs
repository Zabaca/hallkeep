//! Work that is done after the answer, and again when it fails (ticket 11).
//!
//! It is queued in the transaction of what it follows from, so there is never one without the
//! other. The same work, by its `key`, does not wait twice. It can be done twice, when a copy of
//! the program stops between doing it and saying so.

use std::future::Future;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{AppId, JobId, Mention, OrganizationId, PersonId, Storage};

/// What there is to do. The name and the fields are stored, and a secret is never among them: it
/// goes in `sealed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Work {
    /// Tells an app that a sign-in to it has ended (11).
    TellSignedOut(SignedOut),
    /// Makes a recovery link and sends it to the person (12). It is made when it is sent, so nobody
    /// else has ever seen it.
    SendRecovery,
    /// Sends the [`crate::Mail`] that is sealed with it (13).
    SendMail,
}

/// All that it takes to tell an app of an end. The app can be removed before it is told, and its
/// connection and its sign-ins with it, so nothing of this is looked up then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedOut {
    pub app: Mention<AppId>,
    /// The app's `tell_sign_out_address`.
    pub address: String,
    pub client_id: String,
    /// What the app knows the person by (`sub`).
    pub subject: Uuid,
    /// What it knows the sign-in by (`sid`).
    pub sign_in: Uuid,
}

/// Whose work it is, which says who loses it when they go. Mail for an organization goes through
/// the organization's own mail server, and any other through the installation's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Organization(OrganizationId),
    Person(PersonId),
    /// Nobody's that is known, such as a letter to an address that no person has.
    Nobody,
}

/// Work to queue.
#[derive(Clone)]
pub struct NewJob {
    /// Made by whoever queues it, because what is sealed is sealed for this id.
    pub id: JobId,
    pub whose: Whose,
    pub app: Option<AppId>,
    /// The same for the same work.
    pub key: String,
    pub work: Work,
    /// Encrypted with the key ring.
    pub sealed: Option<Vec<u8>>,
}

/// Work that was taken to be done.
#[derive(Clone)]
pub struct Job {
    pub id: JobId,
    pub whose: Whose,
    pub app: Option<AppId>,
    pub work: Work,
    pub sealed: Option<Vec<u8>>,
    /// How often it was taken, this time included.
    pub attempts: u32,
}

pub trait Jobs: Storage {
    /// Takes work whose time has come, so that no other copy of the program does it for a while.
    fn take_jobs(
        &self,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Job>, Self::Error>> + Send;

    fn job_done(
        &self,
        id: JobId,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// `why` is for the operator and holds no secret. Without `again_at` it is given up.
    fn job_failed(
        &self,
        id: JobId,
        why: &str,
        again_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
