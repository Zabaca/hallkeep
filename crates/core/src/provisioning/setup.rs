//! What the API is handed to connect an app with (ticket 33e). What knows the protocol and what sends are elsewhere.

use std::pin::Pin;

use super::{Connection, Stopped};

pub trait AppSetup: Send + Sync {
    /// Whether anything is ever sent to the address of this connection. The store does not know that, and what is saved
    /// stands in the log: some addresses have a key in them.
    fn fits(&self, connection: &Connection) -> bool;

    /// Asks an app for one account and keeps nothing, so that it is known before anything is saved whether it lets this
    /// token in. What cannot be an address or a token of an app is sent nowhere.
    fn try_out<'a>(
        &'a self,
        connection: &'a Connection,
        token: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(), Untried>> + Send + 'a>>;
}

/// Why an app cannot be connected like this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Untried {
    /// Nothing is sent to such an address, whoever is there.
    Address,
    /// No app has such a token.
    Token,
    /// What it would stop with at once.
    Stops(Stopped),
    /// It did not answer, or has a fault of its own.
    Silent,
    /// It asks to wait.
    Busy,
}
