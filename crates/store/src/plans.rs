//! Plans, and which file sets what (ticket 16).

use hallkeep_core::Plans;

use crate::Store;

impl Plans for Store {}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(_walk: &mut crate::changes::Walk<'_>) {}
