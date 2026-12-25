//! Front checks and the sessions behind them (ticket 15).

use hallkeep_core::FrontChecks;

use crate::Store;

impl FrontChecks for Store {}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(_walk: &mut crate::changes::Walk<'_>) {}
