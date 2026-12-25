//! The organization's own settings, its apps' roles, and apps opened to others (ticket 14).

use hallkeep_core::Organizations;

use crate::Store;

impl Organizations for Store {}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(_walk: &mut crate::changes::Walk<'_>) {}
