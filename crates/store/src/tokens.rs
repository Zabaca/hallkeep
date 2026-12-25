//! Refresh tokens, and the ends of sign-ins to apps (ticket 11).

use hallkeep_core::{AppId, OrganizationId, Tokens};

use crate::Store;
use crate::error::Result;
use crate::scope::{InOrganization, Tx};

impl Tokens for Store {}

impl Tx<InOrganization> {
    /// The last step of every change that takes something away ([`Store::take_away`]), so that what
    /// ends access need not know that apps are told. The sign-ins that it ended are still there: those
    /// that have an end now, and those of people who may not open the app any more.
    ///
    /// NO APP IS TOLD until ticket 11 queues a job here for each sign-in to an app that ended.
    pub(crate) async fn tell_apps_of_ends(&mut self) -> Result<()> {
        self.told().await
    }

    /// The same for what removes the sign-ins themselves, which comes here before it does: every
    /// sign-in to the app ends, or with `at` those of one organization that it was open to.
    ///
    /// NO APP IS TOLD until ticket 11 queues the jobs. This transaction does not see the sign-ins of
    /// other organizations, so finding those takes a function of the database.
    pub(crate) async fn tell_before_removal(
        &mut self,
        _: AppId,
        _at: Option<OrganizationId>,
    ) -> Result<()> {
        self.told().await
    }

    /// The walk through the changes looks whether each of them told, and before anything was gone.
    #[cfg_attr(
        not(test),
        allow(clippy::unused_async, reason = "tests ask the database")
    )]
    async fn told(&mut self) -> Result<()> {
        #[cfg(test)]
        sqlx::query("SELECT set_config('hallkeep.told', 'true', true)")
            .execute(self.connection())
            .await?;
        Ok(())
    }
}
