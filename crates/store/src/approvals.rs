//! What waits for a person's word, and the end of an agent (ticket 17).

use hallkeep_core::Approvals;

use crate::Store;

impl Approvals for Store {}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(_walk: &mut crate::changes::Walk<'_>) {}
