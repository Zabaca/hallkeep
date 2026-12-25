//! Refresh tokens, and the ends of sign-ins to apps (ticket 11).

use hallkeep_core::Tokens;

use crate::Store;
use crate::error::Result;
use crate::scope::{InOrganization, Tx};

impl Tokens for Store {}

impl Tx<InOrganization> {
    /// The last step of every change that takes something away ([`Store::take_away`]), so that what
    /// ends access need not know that apps are told.
    ///
    /// NO APP IS TOLD until ticket 11 queues a job here for each sign-in to an app that ended.
    pub(crate) async fn tell_apps_of_ends(&mut self) -> Result<()> {
        // The walk through the changes looks whether each of them came here.
        #[cfg(test)]
        sqlx::query("SELECT set_config('hallkeep.told', 'true', true)")
            .execute(self.connection())
            .await?;
        Ok(())
    }
}
