//! The mail server that the operator names, and how a letter is sent (ticket 13).
//!
//! NO LETTER IS SENT until then: each is refused as if there were no mail server.

use clap::Args;
use hallkeep_core::Mail;

use crate::config::Faults;

/// How the operator names it.
#[derive(Args)]
pub struct MailSettings {}

/// Sends letters. What it is made with holds a password, so it has no `Debug`.
#[derive(Clone)]
pub struct Mailer {}

/// Why a letter was not sent, for the operator. It says nothing of who it was for.
#[derive(Debug, thiserror::Error)]
pub enum NotSent {
    #[error("Hallkeep has no mail server yet.")]
    NoServer,
}

impl MailSettings {
    pub fn read(&self, _: &mut Faults) -> Option<Mailer> {
        Some(Mailer {})
    }
}

impl Mailer {
    #[expect(dead_code, reason = "tickets 12 and 13 send with it")]
    pub async fn send(&self, _: &Mail) -> Result<(), NotSent> {
        Err(NotSent::NoServer)
    }
}
