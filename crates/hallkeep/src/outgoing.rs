//! What Hallkeep asks of apps by itself, without anybody's browser, and which addresses it may ask
//! at all (ticket 11).
//!
//! NOTHING IS ASKED until then.

use clap::Args;

use crate::config::Faults;

/// What the operator allows, such as an app in a private network.
#[derive(Args)]
pub struct OutgoingSettings {}

#[derive(Clone)]
pub struct Outgoing {}

impl OutgoingSettings {
    pub fn read(&self, _: &mut Faults) -> Option<Outgoing> {
        Some(Outgoing {})
    }
}
