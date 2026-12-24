//! Everything Hallkeep keeps in Postgres: the migrations, all the SQL, and the walls that keep one
//! organization's rows from another. It depends on `core`, whose traits it implements, and on no
//! other crate of ours. No other crate writes SQL.

use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::Duration;

use hallkeep_core::Outage;
use sqlx::PgPool;

mod access;
mod apps;
mod audit;
mod codes;
mod error;
mod grants;
mod groups;
mod keys;
mod manage;
mod oidc;
mod people;
mod roles;
mod scope;
mod sessions;
mod setup;
mod signin;
mod signing;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod walls;

pub use error::{Error, Result, Taken};
pub use scope::{AsPerson, InOrganization, Joining, System, Tx};
pub use setup::{SetupError, migrate};
pub use signin::{Owner, Recovery};
pub use signing::{SigningKeyChange, SigningKeyRow};

/// The database, ready for use. It is cheap to clone, and the clones share their connections.
///
/// There is no way to its connections but a transaction for a scope: see [`Store::in_organization`].
#[derive(Clone)]
pub struct Store {
    pool: PgPool,
    role: setup::Role,
    /// How long a lost database is waited for.
    patience: Duration,
    /// How many transactions are open, to tell a database that is busy from one that is away.
    open: Arc<AtomicU32>,
}

impl hallkeep_core::Storage for Store {
    type Error = Error;

    fn outage(error: &Error) -> Option<Outage> {
        match error {
            Error::Unavailable | Error::Interrupted => Some(Outage::Away),
            Error::Busy | Error::TooManyWaiting => Some(Outage::Busy),
            _ => None,
        }
    }
}

impl Store {
    /// The same database, for whoever waits less long for it when it is lost.
    pub fn with_patience(&self, patience: Duration) -> Self {
        Self {
            patience,
            ..self.clone()
        }
    }
}
