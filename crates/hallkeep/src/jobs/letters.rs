//! Sending the letter that is sealed with a job (ticket 13).

use hallkeep_core::Job;
use hallkeep_keys::open_letter;

use crate::jobs::{NotDone, With};

pub async fn send(with: &With, job: &Job) -> Result<(), NotDone> {
    // It opens again with the right key ring, or it never does and is given up with the rest.
    let mail = open_letter(&with.ring, job).map_err(NotDone::silence)?;
    Ok(with.mailer.send(&mail).await?)
}
