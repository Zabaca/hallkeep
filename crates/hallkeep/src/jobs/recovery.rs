//! Making a recovery link and sending it (ticket 12).

use hallkeep_core::Job;
use hallkeep_store::Store;

use crate::jobs::NotDone;
use crate::mail::Mailer;

pub async fn send(_: &Store, _: &Mailer, _: &Job) -> Result<(), NotDone> {
    Err(NotDone(
        "Hallkeep cannot send a recovery link yet.".to_owned(),
    ))
}
