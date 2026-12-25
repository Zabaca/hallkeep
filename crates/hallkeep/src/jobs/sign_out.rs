//! Telling an app that someone signed out (ticket 11).

use hallkeep_core::{AppSessionId, Job};
use hallkeep_store::Store;

use crate::jobs::NotDone;

pub async fn tell(_: &Store, _: &Job, _: AppSessionId) -> Result<(), NotDone> {
    Err(NotDone("Hallkeep cannot tell an app yet.".to_owned()))
}
