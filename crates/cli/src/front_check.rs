//! Setting up front checks (ticket 15). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use clap::Subcommand;

use crate::place::Place;
use crate::run::Done;
use crate::server::Server;

#[derive(Subcommand)]
pub enum FrontCheck {}

impl FrontCheck {
    pub(crate) fn place(&self) -> &Place {
        match *self {}
    }
}

pub async fn run(_: &Server, command: &FrontCheck) -> Done {
    match *command {}
}
