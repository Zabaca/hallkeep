//! Everything Hallkeep keeps in Postgres: the migrations, all the SQL, and the walls that keep one
//! organization's rows from another. It depends on `core`, whose traits it implements, and on no
//! other crate of ours. No other crate writes SQL.

use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::Duration;

use sqlx::PgPool;

mod codes;
mod error;
mod groups;
mod scope;
mod setup;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod walls;

pub use error::{Error, Result, Taken};
pub use scope::{AsPerson, InOrganization, Joining, System, Tx};
pub use setup::{SetupError, migrate};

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
