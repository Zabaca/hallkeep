//! What the API is handed to connect an app with, and to tell what is kept of the accounts in it (ticket 33e). What knows
//! the protocol and what sends are elsewhere.

use std::pin::Pin;

use super::{Connection, Stopped};
use crate::MembershipId;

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

    /// A line of a preview, from the JSON that is kept. None for what another version wrote.
    fn step(&self, kept: &str) -> Option<StepTold>;

    /// What somebody's account waits with, in the same way.
    fn waits(&self, kept: &str) -> Option<StepTold>;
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

/// An account as the app shows it. Nobody here wrote any of it.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountTold {
    pub id: String,
    pub external_id: Option<String>,
    pub name: Option<String>,
    pub user_name: String,
    pub addresses: Vec<String>,
    pub is_open: bool,
}

/// What would be done for somebody, or what is asked about them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct StepTold {
    pub account: Option<AccountTold>,
    pub changes: Vec<Differs>,
    /// The addresses in the account that are not known as theirs.
    pub strange: Vec<StrangeTold>,
    /// Why somebody has to look, where the kind does not say it.
    pub why: Option<Puzzle>,
    /// What went wrong the last time, in a sentence of ours.
    pub trouble: Option<String>,
}

/// An address that is not known as theirs.
#[derive(Clone, PartialEq, Eq)]
pub struct StrangeTold {
    pub address: String,
    /// Others here whom the organization shows with it.
    pub of: Vec<MembershipId>,
    /// Whether somebody is invited by it.
    pub is_invited: bool,
}

/// What the app would have in another way than now.
#[derive(Clone, PartialEq, Eq)]
pub struct Differs {
    pub field: &'static str,
    /// None where the app says nothing, and for an account that is only made.
    pub from: Option<String>,
    pub to: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Puzzle {
    /// So many accounts are theirs by an address or an id.
    SeveralAccounts(usize),
    SeveralPeople,
    SomebodyElses,
    AnotherId,
    NoLongerFits,
    LeftOut,
    NoFullName,
    /// Whether one was made for them before they were to have none, nobody knows.
    MayBeThere,
    /// Nothing but an address says that it is theirs.
    ByAddress,
    /// It has an address that is not known as theirs.
    Strange,
    /// It has their address, and somebody has said that it is not theirs. So none is made beside it.
    NotTheirs,
    /// They have not shown here that their address is theirs, so the app may not be told of them.
    NotTold,
}
