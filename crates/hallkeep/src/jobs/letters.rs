//! Sending the letter that is sealed with a job (ticket 13).

use hallkeep_core::Job;
use hallkeep_store::Store;

use crate::jobs::NotDone;
use crate::mail::Mailer;

pub async fn send(_: &Store, _: &Mailer, _: &Job) -> Result<(), NotDone> {
    Err(NotDone("Hallkeep cannot send a letter yet.".to_owned()))
}
