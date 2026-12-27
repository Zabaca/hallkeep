//! Moving in from another login server (ticket 36). It only looks: nothing is changed there, and nothing
//! in Hallkeep. What it writes are configuration files, which are planned like any other.

mod check;
mod look;

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use hallkeep_authentik::{Authentik, NotRead, Secret, seen};
use serde_json::Value;

use crate::config_files::write_new;
use crate::place::Place;
use crate::problem::{Exit, Problem};
use crate::profiles::{Profiles, make_folder};
use crate::run::Done;
use crate::server::Server;
use crate::shown::clean;

/// Never a flag, which others on this machine can see.
const TOKEN: &str = "AUTHENTIK_TOKEN";

#[derive(Subcommand)]
pub enum Import {
    /// Move in from another login server, one app after the other.
    Import {
        #[command(subcommand)]
        from: From,
    },
}

#[derive(Subcommand)]
pub enum From {
    /// From an authentik 2026.11, or 2026.8 from 2026.8.7 on.
    Authentik {
        #[command(subcommand)]
        command: FromAuthentik,
    },
}

#[derive(Subcommand)]
pub enum FromAuthentik {
    /// Say what is in an authentik, what of it can come and what cannot, and write it as configuration
    /// files.
    ///
    /// It takes the token of a superuser there, in the variable AUTHENTIK_TOKEN. Nothing is changed there,
    /// and it needs no Hallkeep.
    #[command(after_help = "\
Examples:
  hallkeep import authentik look https://authentik.example.com
  hallkeep import authentik look https://authentik.example.com --into from-authentik --organization northwind")]
    Look {
        #[command(flatten)]
        place: Place,
        #[command(flatten)]
        look: ToLookAt,
    },
    /// Say who can open an app in one of the two and not in the other, and whose groups differ.
    ///
    /// It takes the token in AUTHENTIK_TOKEN, and a key for Hallkeep. Do it right before you move an app.
    #[command(after_help = "\
Examples:
  hallkeep import authentik check https://authentik.example.com wiki
  hallkeep import authentik check https://authentik.example.com")]
    Check {
        #[command(flatten)]
        place: Place,
        /// Where the authentik is, such as https://authentik.example.com
        address: String,
        /// Only these apps, by their short name here or there. Without one, all of them
        #[arg(value_name = "APP")]
        apps: Vec<String>,
    },
}

#[derive(Args)]
pub struct ToLookAt {
    /// Where the authentik is, such as https://authentik.example.com
    address: String,
    /// A new folder to write the files into: one with the groups, and one for each app
    #[arg(long, value_name = "FOLDER", requires = "organization")]
    into: Option<PathBuf>,
    /// The short name of the organization here that the files are for
    #[arg(long, value_name = "NAME", requires = "into")]
    organization: Option<String>,
    /// A flow there that can turn people away, and that everybody may pass here. You have looked at it: the
    /// apps behind it are then open to all whom they were given to. Repeat it for more
    #[arg(long, value_name = "FLOW")]
    let_past: Vec<String>,
}

impl Import {
    pub(crate) fn place(&self) -> &Place {
        let Self::Import {
            from: From::Authentik { command },
        } = self;
        match command {
            FromAuthentik::Look { place, .. } | FromAuthentik::Check { place, .. } => place,
        }
    }
}

pub async fn run(
    command: &Import,
    variable: &dyn Fn(&str) -> Option<String>,
    profiles: &Profiles,
) -> Done {
    let Import::Import {
        from: From::Authentik { command },
    } = command;
    match command {
        FromAuthentik::Look { place, look } => {
            let authentik = authentik(&look.address, place, variable)?;
            look::look(&authentik, look).await
        }
        FromAuthentik::Check {
            place,
            address,
            apps,
        } => {
            let authentik = authentik(address, place, variable)?;
            let server = Server::meet(&place.find(variable, profiles)?).await?;
            check::check(&authentik, &server, apps).await
        }
    }
}

fn authentik(
    address: &str,
    place: &Place,
    variable: &dyn Fn(&str) -> Option<String>,
) -> Result<Authentik, Problem> {
    let token = variable(TOKEN).map(|token| token.trim().to_owned());
    let token = token.filter(|token| !token.is_empty()).ok_or_else(|| {
        Problem::usage(
            "authentik_token_not_given",
            format!("There is no token for that authentik: {TOKEN} is not set."),
            format!("{} Put it into {TOKEN}.", NotRead::NeedsSuperuser.fix()),
        )
    })?;
    Authentik::at(address, Secret::new(token), place.allow_http).map_err(not_read)
}

fn not_read(why: NotRead) -> Problem {
    let exit = match &why {
        NotRead::NoAddress | NotRead::NotHttps => Exit::Usage,
        NotRead::TokenRefused | NotRead::NeedsSuperuser => Exit::Key,
        NotRead::NoSuchGate(_) => Exit::NotFound,
        NotRead::Changed => Exit::Later,
        _ => Exit::Failed,
    };
    let fix = match &why {
        NotRead::NotHttps => {
            "Give the address that begins with https://. If the network is yours alone, allow it with --allow-http."
        }
        why => why.fix(),
    };
    Problem::new(exit, why.code(), why.to_string(), fix)
}

/// Into a folder that only its owner can open, since the files say who works there.
fn write_all<'a>(
    folder: &Path,
    files: impl Iterator<Item = (&'a str, &'a str)>,
) -> Result<(), Problem> {
    let shown = clean(&folder.display().to_string());
    if folder.exists() {
        return Err(Problem::new(
            Exit::Refused,
            "folder_there",
            format!("{shown} is there already. Nothing was written."),
            "Name a folder that is not there yet. What you changed in the files of before would be lost otherwise.",
        ));
    }
    make_folder(folder).map_err(|error| {
        Problem::new(
            Exit::Refused,
            "file_not_made",
            format!("{shown} could not be made: {error}."),
            "Name a folder in one that you can write to, on a disk with room.",
        )
    })?;
    for (name, text) in files {
        write_new(&folder.join(name), text)?;
    }
    Ok(())
}

/// What whoever moves an app now has to know before.
const IDS: (&str, &str) = (
    "An app that is moved now takes everybody who comes from Hallkeep for somebody new: the ids by which it knows them from authentik do not come yet.",
    "Move one now only if it keeps nothing for each person, or if you can join the two in the app by hand.",
);

/// An answer with more in it.
fn with(mut answer: Value, more: Value) -> Value {
    if let (Value::Object(answer), Value::Object(more)) = (&mut answer, more) {
        answer.extend(more);
    }
    answer
}

/// Some of many names, and how many more there are.
fn some(names: &[String]) -> String {
    const NAMED: usize = 8;
    let some: Vec<_> = names.iter().take(NAMED).map(|name| seen(name)).collect();
    match names.len().saturating_sub(NAMED) {
        0 => some.join(", "),
        more => format!("{} and {more} more", some.join(", ")),
    }
}

/// One, or how many.
fn many(count: usize, one: &str, more: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {more}")
    }
}
