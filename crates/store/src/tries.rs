//! Limits on tries (ticket 10b).

use hallkeep_core::{Attempt, MayTry, Tries};
use time::OffsetDateTime;

use crate::Store;
use crate::error::Result;

/// LETS EVERYTHING THROUGH until ticket 10b counts tries in the table `tries`. Every place that
/// needs a limit asks here already.
impl Tries for Store {
    async fn may_try(&self, _: Attempt<'_>, _: OffsetDateTime) -> Result<MayTry> {
        Ok(MayTry::Now)
    }

    async fn it_worked(&self, _: Attempt<'_>, _: OffsetDateTime) -> Result<()> {
        Ok(())
    }
}
