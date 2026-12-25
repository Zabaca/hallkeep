//! Asking whether a try may be looked at, before anything about it is.

use hallkeep_core::{Attempt, MayTry, Tries};
use time::{Duration, OffsetDateTime};

use crate::App;
use crate::problem::Failed;

impl<S: Tries, P> App<S, P> {
    /// How long to wait before this try is looked at, if it has to.
    pub async fn has_to_wait(&self, attempt: Attempt<'_>) -> Result<Option<Duration>, Failed> {
        let asked = self.storage.may_try(attempt, OffsetDateTime::now_utc());
        Ok(match asked.await.map_err(Failed::stored::<S>)? {
            MayTry::Now => None,
            MayTry::After(wait) => Some(wait),
        })
    }

    pub async fn it_worked(&self, attempt: Attempt<'_>) -> Result<(), Failed> {
        let said = self.storage.it_worked(attempt, OffsetDateTime::now_utc());
        said.await.map_err(Failed::stored::<S>)
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Arc;

    use hallkeep_core::{Outage, Storage, Try};

    use super::*;

    const WAIT: Duration = Duration::seconds(90);

    /// Lets nothing through, and cannot write down what worked.
    struct Full;

    impl Storage for Full {
        type Error = io::Error;

        fn outage(_: &io::Error) -> Option<Outage> {
            Some(Outage::Away)
        }
    }

    impl Tries for Full {
        async fn may_try(&self, _: Attempt<'_>, _: OffsetDateTime) -> io::Result<MayTry> {
            Ok(MayTry::After(WAIT))
        }

        async fn it_worked(&self, _: Attempt<'_>, _: OffsetDateTime) -> io::Result<()> {
            Err(io::Error::other("away"))
        }
    }

    #[tokio::test]
    async fn a_try_waits_as_long_as_the_store_says() {
        let app = App {
            asked_at: hallkeep_core::AskedAt::Token,
            storage: Full,
            pages: (),
            keys: tokio::sync::watch::channel(None).1,
            issuer: Arc::default(),
        };
        let attempt = Attempt {
            what: Try::AppSecret,
            about: None,
            from: None,
        };
        assert_eq!(app.has_to_wait(attempt).await, Ok(Some(WAIT)));
        let failed = app.it_worked(attempt).await.unwrap_err();
        assert_eq!(failed.outage, Some(Outage::Away));
    }
}
