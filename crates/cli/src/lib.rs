//! The commands that talk to a running Hallkeep over its API, as any other program would: adding an
//! app, giving access, reading the audit log. The `hallkeep` program offers them beside the
//! commands that run on the server's own machine. Of our crates it uses `authentik`, `config` and
//! `mcp`, and never `store`, so it can do nothing the API does not allow.

mod approvals;
mod asking;
mod commands;
mod config_files;
mod customers;
mod departures;
mod explain;
mod front_check;
mod import;
mod look;
mod mcp;
mod organization;
mod outside;
mod people;
mod place;
mod problem;
mod profiles;
mod provisioning;
mod run;
mod saml;
mod server;
mod shown;
mod sign_up;
mod templates;

pub use commands::{Command, KeyToCreate};
pub use import::{PeopleToBring, Source, no_file, write_the_rest};
pub use organization::OrganizationToCreate;
pub use problem::{EXIT_CODES, Exit, Problem};
pub use run::run;
pub use shown::{SHELLS, one_word};
