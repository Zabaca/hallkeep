//! Exporting, planning and applying configuration files (ticket 16). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use clap::Subcommand;

use crate::place::Place;
use crate::run::Done;
use crate::server::Server;

#[derive(Subcommand)]
pub enum ConfigFiles {}

impl ConfigFiles {
    pub(crate) fn place(&self) -> &Place {
        match *self {}
    }
}

pub async fn run(_: &Server, command: &ConfigFiles) -> Done {
    match *command {}
}
