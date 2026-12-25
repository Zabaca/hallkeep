//! Inviting people, and changing and ending memberships (ticket 13). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use clap::Subcommand;

use crate::place::Place;
use crate::run::Done;
use crate::server::Server;

#[derive(Subcommand)]
pub enum People {}

impl People {
    pub(crate) fn place(&self) -> &Place {
        match *self {}
    }
}

pub async fn run(_: &Server, command: &People) -> Done {
    match *command {}
}
