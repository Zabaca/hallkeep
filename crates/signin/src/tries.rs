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
            at: None,
            session: self.session_shown(),
        }
    }

    /// The same for what counts alike whoever is signed in there.
    pub fn attempt_of_nobody<'a>(&self, what: Try, about: Option<&'a [u8]>) -> Attempt<'a> {
        Attempt {
            session: None,
            ..self.attempt(what, about)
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
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Arc;

    use hallkeep_core::{Outage, Storage};
    use hallkeep_keys::KeyRing;
    use time::Duration;

    use super::*;
    use crate::hashing::Hashing;
    use crate::passkeys::NewPasskeys;

    const WAIT: Duration = Duration::seconds(90);

    /// Lets nothing through.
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

        async fn may_try_all(
            &self,
            _: &[Attempt<'_>],
            _: OffsetDateTime,
        ) -> io::Result<Result<(), (usize, Duration)>> {
            Ok(Err((0, WAIT)))
        }

        async fn it_worked(&self, _: Attempt<'_>) {}
    }

    #[tokio::test]
    async fn a_try_waits_as_long_as_the_store_says() {
        let app = App {
            storage: Full,
            address: Arc::new("https://login.example.com".parse().unwrap()),
            set_up: Arc::default(),
            keys: tokio::sync::watch::channel(Err(hallkeep_keys::NoKeys::NotYet)).1,
            ring: Arc::new(KeyRing::parse(&KeyRing::new_line().unwrap()).unwrap()),
            sends_mail: false,
            domains: Arc::default(),
            hashing: Hashing::new(),
            new_passkeys: NewPasskeys::default(),
            saml: Arc::default(),
        };
        let attempt = Attempt {
            what: Try::Link,
            about: None,
            from: None,
            at: None,
            session: None,
        };
        let refused = app.may_try(attempt).await.unwrap_err();
        assert!(matches!(refused, Problem::TooManyTries { wait } if wait == WAIT));
    }
}
