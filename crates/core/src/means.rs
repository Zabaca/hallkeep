//! A person's means to sign in besides passkeys, and their way back when they lost them (ticket
//! 12).

use crate::Storage;

/// What `signin` needs of the database for them.
pub trait Means: Storage {}
