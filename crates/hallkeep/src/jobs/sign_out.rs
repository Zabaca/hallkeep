//! Telling an app that someone signed out (ticket 11).

use hallkeep_core::{AppSessionId, Job};

use crate::jobs::{NotDone, With};

pub async fn tell(_: &With, _: &Job, _: AppSessionId) -> Result<(), NotDone> {
    Err(NotDone("Hallkeep cannot tell an app yet.".to_owned()))
}
