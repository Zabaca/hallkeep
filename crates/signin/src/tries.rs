//! Asking whether a try may be looked at, before anything about it is.

use hallkeep_core::{Attempt, MayTry, Try};
use time::OffsetDateTime;

use crate::problem::Problem;
use crate::site::Here;
use crate::{App, Storage};

impl Here {
    /// A try of this browser. `about` is whom or what it is about, as it was sent.
    pub fn attempt<'a>(&self, what: Try, about: Option<&'a [u8]>) -> Attempt<'a> {
        Attempt {
            what,
            about,
            from: self.from,
        }
    }
}

impl<S: Storage> App<S> {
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
