//! The organization's settings and rules, an app's roles, and opening an app to another (ticket 14). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use clap::Subcommand;

use crate::place::Place;
use crate::run::Done;
use crate::server::Server;

#[derive(Subcommand)]
pub enum Organization {}

impl Organization {
    pub(crate) fn place(&self) -> &Place {
        match *self {}
    }
}

pub async fn run(_: &Server, command: &Organization) -> Done {
    match *command {}
}
