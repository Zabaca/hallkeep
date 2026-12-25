//! Invitations, and what is done with a membership (ticket 13).

use hallkeep_core::Invitations;

use crate::Store;

impl Invitations for Store {}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(_walk: &mut crate::changes::Walk<'_>) {}
