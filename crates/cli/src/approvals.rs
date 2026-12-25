//! Approvals and agents, and what a program that speaks MCP starts (ticket 17). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use clap::Subcommand;

use crate::place::Place;
use crate::run::Done;
use crate::server::Server;

#[derive(Subcommand)]
pub enum Approvals {}

impl Approvals {
    pub(crate) fn place(&self) -> &Place {
        match *self {}
    }
}

pub async fn run(_: &Server, command: &Approvals) -> Done {
    match *command {}
}
