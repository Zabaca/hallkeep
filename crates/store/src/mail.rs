//! How an organization sends its mail (ticket 13).

use hallkeep_core::Mailing;

use crate::Store;

impl Mailing for Store {}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(_walk: &mut crate::changes::Walk<'_>) {}
