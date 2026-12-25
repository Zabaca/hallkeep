//! Making a recovery link and sending it (ticket 12).

use hallkeep_core::Job;

use crate::jobs::{NotDone, With};

pub async fn send(_: &With, _: &Job) -> Result<(), NotDone> {
    Err(NotDone(
        "Hallkeep cannot send a recovery link yet.".to_owned(),
    ))
}
