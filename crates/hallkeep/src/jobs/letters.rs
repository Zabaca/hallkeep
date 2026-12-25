//! Sending the letter that is sealed with a job (ticket 13).

use hallkeep_core::Job;

use crate::jobs::{NotDone, With};

pub async fn send(_: &With, _: &Job) -> Result<(), NotDone> {
    Err(NotDone("Hallkeep cannot send a letter yet.".to_owned()))
}
