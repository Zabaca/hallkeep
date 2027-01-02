//! Moving in from another login server (ticket 36). `look` and `check` only look: nothing is changed there, and
//! nothing in Hallkeep. What they write are configuration files, which are planned like any other. `people` is
//! done at the machine itself, by the program.

mod check;
mod look;

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand, ValueEnum};
use hallkeep_authentik::{
    Authentik, Database, Files, NoFile, NotOpened, NotRead, Reading, Secret, Why, seen,
};
use serde_json::Value;
use tempfile::NamedTempFile;

use crate::config_files::write_new;
use crate::place::Place;
use crate::problem::{Exit, Problem};
use crate::profiles::{Profiles, make_folder};
use crate::run::Done;
use crate::server::Server;
use crate::shown::clean;

/// Never a flag, which others on this machine can see.
const TOKEN: &str = "AUTHENTIK_TOKEN";
const DATABASE_PASSWORD: &str = "AUTHENTIK_DATABASE_PASSWORD";

/// `M` is what bringing people needs at the machine itself.
#[derive(Subcommand)]
pub enum Import<M: Args> {
    /// Move in from another login server, one app after the other.
    Import {
        #[command(subcommand)]
        from: From<M>,
    },
}

#[derive(Subcommand)]
pub enum From<M: Args> {
    /// From an authentik 2026.11, or 2026.8 from 2026.8.7 on.
    Authentik {
        #[command(subcommand)]
        command: FromAuthentik<M>,
    },
}

#[derive(Subcommand)]
pub enum FromAuthentik<M: Args> {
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
    /// Say whether to switch an app, who can open it in one of the two alone, and whose groups differ.
    ///
    /// An app can be switched when Hallkeep would tell it the same id and sign-in name of each person as authentik
    /// does today. Whoever was not looked at is counted and named: a yes is not about them. It ends with 0 when
    /// every app can be switched, and otherwise with 11. An app that is not here yet counts only when it is named.
    /// That is about ids and sign-in names alone. Some apps need more, such as the new name of a group that makes
    /// admins there, and whoever can open the app has to be in the same groups. It names that, and says yes once you
    /// have noted it with --noted.
    ///
    /// It takes the token in AUTHENTIK_TOKEN, and a key for Hallkeep that may manage apps. Do it right before you
    /// move an app.
    #[command(after_help = "\
Examples:
  hallkeep import authentik check https://authentik.example.com wiki
  hallkeep import authentik check https://authentik.example.com wiki --noted groups
  hallkeep import authentik check https://authentik.example.com")]
    Check {
        #[command(flatten)]
        place: Place,
        /// Where the authentik is, such as https://authentik.example.com
        address: String,
        /// Only these apps, by their short name here or there. Without one, all of them
        #[arg(value_name = "APP")]
        apps: Vec<String>,
        /// What you have noted for the day of the switch, since nothing here can see whether it was done. Repeat it
        /// for more
        #[arg(long, value_enum, value_name = "WHAT", requires = "apps")]
        noted: Vec<Noted>,
    },
    /// Bring the people of an authentik, with their passwords, once an owner has said yes to it.
    ///
    /// Without --move it prints the link of a page, which an owner reads and says yes on. Nobody is brought by
    /// that. With --move and the id of the page it brings them: whoever is not as the owner read them any more is
    /// left out, and named. Broken off, the same command brings the rest.
    ///
    /// It works in the database of the machine that Hallkeep runs on, and takes the token of a superuser there, in
    /// the variable AUTHENTIK_TOKEN. The password of authentik's database goes into AUTHENTIK_DATABASE_PASSWORD.
    #[command(after_help = "\
Examples:
  hallkeep import authentik people https://authentik.example.com \\
      --authentik-database postgres://hallkeep_import@db.example.com/authentik
  hallkeep import authentik people https://authentik.example.com
  hallkeep import authentik people https://authentik.example.com --move 019b5e0c-6b1f-7c52-8a43-0d6f1c2b7e90 \\
      --authentik-database postgres://hallkeep_import@db.example.com/authentik --into from-authentik")]
    People {
        #[command(flatten)]
        place: Place,
        #[command(flatten)]
        people: PeopleToBring<M>,
    },
}

/// What an app can need beside the three settings.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Noted {
    /// The groups that it is told have other names here, and it gives rights by one of them
    Groups,
    /// Its own accounts have to be led to the new login
    Accounts,
    /// Somebody who can open it is in a group in one of the two alone, and that is meant
    Members,
    /// It is the same app as the one there, though nothing shows it: people find the same things in both
    SameApp,
}

impl Noted {
    fn as_str(self) -> &'static str {
        match self {
            Self::Groups => "groups",
            Self::Accounts => "accounts",
            Self::Members => "members",
            Self::SameApp => "same-app",
        }
    }
}

#[derive(Args)]
pub struct PeopleToBring<M: Args> {
    /// Where the authentik is, such as https://authentik.example.com
    pub address: String,
    /// Its database, with a login that docs/moving makes and without its password. Without it nobody comes with
    /// a password, and each needs a letter
    #[arg(long, value_name = "ADDRESS")]
    pub authentik_database: Option<String>,
    /// The short name of the organization here that they come to, when there are several
    #[arg(long, value_name = "NAME")]
    pub organization: Option<String>,
    /// A flow there that can turn people away, and that everybody may pass here. You have looked at it, and the
    /// owner says yes to it by its name. Repeat it for more
    #[arg(long, value_name = "FLOW", conflicts_with = "agreed")]
    pub let_past: Vec<String>,
    /// After how many days a password ends that nobody has used here, from 1 to 365
    #[arg(long, value_name = "DAYS", default_value_t = 90, conflicts_with = "agreed", value_parser = clap::value_parser!(u16).range(1..=365))]
    pub unused_days: u16,
    /// Bring those whom an owner said yes to on this page, within its day. What was given with --let-past and
    /// --unused-days then counts again
    #[arg(long = "move", value_name = "ID")]
    pub agreed: Option<String>,
    /// A folder to write the files into with the groups and the apps, and in them whoever is a member by then
    #[arg(long, value_name = "FOLDER", requires = "agreed")]
    pub into: Option<PathBuf>,
    #[command(flatten, next_help_heading = "At the machine itself")]
    pub machine: M,
}

/// Both sides of what is read there, ready to be asked.
pub struct Source {
    authentik: Authentik,
    database: Option<Database>,
    /// It was allowed that nothing on the way is encrypted.
    pub allow_http: bool,
}

impl Source {
    /// Reads it all. Nothing is changed there.
    pub async fn read(&self, let_past: &[String]) -> Result<Reading, Problem> {
        let reading = Reading::of(&self.authentik, let_past).await;
        let reading = reading.map_err(not_read)?;
        let mut stops = reading.moving.stopped_by();
        if let Some(left) = stops.find(|left| matches!(left.why, Why::SameAddress(_))) {
            return Err(Problem::new(
                Exit::Refused,
                "authentik_same_address",
                format!("{}: {}", left.called, left.why),
                left.why.fix(),
            ));
        }
        drop(stops);
        match &self.database {
            Some(database) => reading.with_proofs(database).await.map_err(not_opened),
            None => Ok(reading),
        }
    }

    pub fn has_database(&self) -> bool {
        self.database.is_some()
    }
}

impl<M: Args> PeopleToBring<M> {
    pub(crate) fn source(&self, place: &Place) -> Result<Source, Problem> {
        if let Some(flag) = place.elsewhere() {
            return Err(Problem::usage(
                "machine_and_server_given",
                format!(
                    "People are brought in the database of the machine this runs on, and {flag} is about a server elsewhere. Nothing was done."
                ),
                format!("Leave out {flag}, and run this on the machine that Hallkeep runs on."),
            ));
        }
        let variable = |name: &str| std::env::var(name).ok();
        let database = self.authentik_database.as_deref().map(|address| {
            let password = variable(DATABASE_PASSWORD).filter(|password| !password.is_empty());
            let found = Database::at(address, Secret::new(password.clone().unwrap_or_default()));
            // What is wrong with the address comes first: its password may stand in it.
            let found = found.map_err(not_opened)?;
            password.map(|_| found).ok_or_else(|| {
                Problem::usage(
                    "authentik_database_password_not_given",
                    format!("There is no password for authentik's database: {DATABASE_PASSWORD} is not set."),
                    format!("Put that of the login which docs/moving makes into {DATABASE_PASSWORD}. Never give it as a flag, which others on this machine can see."),
                )
            })
        });
        Ok(Source {
            authentik: authentik(&self.address, place, &variable)?,
            database: database.transpose()?,
            allow_http: place.allow_http,
        })
    }
}

fn not_opened(why: NotOpened) -> Problem {
    let exit = match &why {
        NotOpened::NoAddress
        | NotOpened::PasswordInAddress
        | NotOpened::CertificateUnreadable
        | NotOpened::HalfACertificate
        | NotOpened::LedElsewhere(_) => Exit::Usage,
        NotOpened::LoginRefused | NotOpened::CanDoMore(_) | NotOpened::MayNotRead { .. } => {
            Exit::Key
        }
        NotOpened::InUse(_) | NotOpened::TooLong => Exit::Later,
        _ => Exit::Failed,
    };
    Problem::new(exit, why.code(), why.to_string(), why.fix())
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

impl<M: Args> Import<M> {
    pub(crate) fn place(&self) -> &Place {
        let Self::Import {
            from: From::Authentik { command },
        } = self;
        match command {
            FromAuthentik::Look { place, .. }
            | FromAuthentik::Check { place, .. }
            | FromAuthentik::People { place, .. } => place,
        }
    }

    pub(crate) fn people(&self) -> Option<&PeopleToBring<M>> {
        let Self::Import {
            from: From::Authentik { command },
        } = self;
        match command {
            FromAuthentik::People { people, .. } => Some(people),
            _ => None,
        }
    }
}

pub async fn run<M: Args>(
    command: &Import<M>,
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
            noted,
        } => {
            let authentik = authentik(address, place, variable)?;
            let server = Server::meet(&place.find(variable, profiles)?).await?;
            check::check(&authentik, &server, apps, noted).await
        }
        // The program does it, since nothing here opens a database of ours.
        FromAuthentik::People { .. } => Err(Problem::usage(
            "not_at_the_machine",
            "People are brought at the machine that Hallkeep runs on.",
            "Run this there.",
        )),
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

/// The files of those who were brought, in a folder that only its owner can open. The same command can be given
/// again: what is there and the same stays, and so does what somebody changed. Those are named in the answer.
pub fn write_the_rest(folder: &Path, files: &Files) -> Result<Vec<String>, Problem> {
    let not_made = |error: std::io::Error, what: &Path| {
        Problem::new(
            Exit::Refused,
            "file_not_made",
            format!(
                "{} could not be made: {error}.",
                clean(&what.display().to_string())
            ),
            "Name a folder that you can write to, on a disk with room.",
        )
    };
    make_folder(folder).map_err(|error| not_made(error, folder))?;
    let mut others = Vec::new();
    for file in &files.all {
        let at = folder.join(&file.name);
        match std::fs::read(&at) {
            Ok(there) if there == file.text.as_bytes() => continue,
            Ok(_) => {
                others.push(file.name.clone());
                continue;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(not_made(error, &at)),
        }
        // All of it or nothing, since half a file would be taken for one that somebody changed.
        let whole = NamedTempFile::new_in(folder).and_then(|mut whole| {
            whole.write_all(file.text.as_bytes())?;
            whole.persist_noclobber(&at)?;
            Ok(())
        });
        whole.map_err(|error| not_made(error, &at))?;
    }
    Ok(others)
}

pub fn no_file(why: &NoFile) -> Problem {
    Problem::new(Exit::Refused, why.code(), why.to_string(), why.fix())
}

/// Of so many people the server says at once whether an app would know them again.
pub const AT_ONCE: usize = 100;

/// What whoever moves an app now has to know before.
const IDS: (&str, &str) = (
    "An app takes whoever comes from Hallkeep for somebody new, unless the id by which it knows them from authentik was kept for them.",
    "\"hallkeep import authentik people\" keeps them, once the app is here and before anybody opens it from here. Move one without them only if it keeps nothing for each person, or if you can join the two in the app by hand.",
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
