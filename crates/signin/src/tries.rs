//! Asking whether a try may be looked at, before anything about it is.

use hallkeep_core::{Attempt, MayTry, Tries, Try};
use time::OffsetDateTime;

use crate::App;
use crate::problem::Problem;
use crate::site::Here;

impl Here {
    /// A try of this browser. `about` is whom or what it is about, as it was sent.
    pub fn attempt<'a>(&self, what: Try, about: Option<&'a [u8]>) -> Attempt<'a> {
        Attempt {
            what,
            about,
            from: self.from,
            session: self.session_shown(),
        }
    }
}

impl<S: Tries> App<S> {
    pub async fn may_try(&self, attempt: Attempt<'_>) -> Result<(), Problem> {
        let asked = self.storage.may_try(attempt, OffsetDateTime::now_utc());
        match asked.await.map_err(Problem::stored::<S>)? {
            MayTry::Now => Ok(()),
            MayTry::After(wait) => Err(Problem::TooManyTries { wait }),
        }
    }

    pub async fn it_worked(&self, attempt: Attempt<'_>) -> Result<(), Problem> {
        let said = self.storage.it_worked(attempt, OffsetDateTime::now_utc());
        said.await.map_err(Problem::stored::<S>)
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Arc;

    use hallkeep_core::{Outage, Storage};
    use hallkeep_keys::KeyRing;
    use time::Duration;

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
            storage: Full,
            address: Arc::new("https://login.example.com".parse().unwrap()),
            set_up: Arc::default(),
            ring: Arc::new(KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap()),
        };
        let attempt = Attempt {
            what: Try::Link,
            about: None,
            from: None,
            session: None,
        };
        let refused = app.may_try(attempt).await.unwrap_err();
        assert!(matches!(refused, Problem::TooManyTries { wait } if wait == WAIT));
        let failed = app.it_worked(attempt).await.unwrap_err();
        assert!(matches!(
            failed,
            Problem::Outage {
                outage: Outage::Away,
                ..
            }
        ));
    }
}
