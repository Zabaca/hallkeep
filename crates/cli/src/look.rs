//! What the pages of the way in show of an organization and of its apps (ticket 43). Its commands stand
//! beside the others: `Command` in `commands` flattens this one.

use std::io::Read;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use clap::{Subcommand, ValueEnum};
use serde_json::{Map, Value, json};

use crate::commands::Version;
use crate::place::Place;
use crate::problem::Problem;
use crate::run::{Done, Said, named, notes};

/// The largest file that a server takes. A longer one is not read.
const MOST: u64 = 512 * 1024;
use crate::server::{Ask, Server};
use crate::shown::{pairs, text};

#[derive(Subcommand)]
pub enum Look {
    /// What the sign-in pages show of the organization and of its apps: a picture, a colour, a line of
    /// text, and links to help, terms and privacy.
    Look {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: LookCommand,
    },
}

#[derive(Subcommand)]
pub enum LookCommand {
    /// Show the organization's look, or an app's.
    Show {
        /// The app whose look, by its short name or its id. Without it, the organization's
        #[arg(long, value_name = "APP")]
        app: Option<String>,
    },
    /// Set what is given of a look, and leave the rest as it is.
    Set {
        /// The app whose look, by its short name or its id. Without it, the organization's
        #[arg(long, value_name = "APP")]
        app: Option<String>,
        /// The one colour, such as "#1a7f64". It fills the side of the page where people answer; what
        /// stands on it, buttons too, is drawn so that it can be read
        #[arg(long)]
        colour: Option<String>,
        /// One line of your own words, shown under your organization's name. What looks like a
        /// link, an email address or a number to call is refused
        #[arg(long)]
        line: Option<String>,
        /// Where somebody who cannot get in asks for help, beginning with https://
        #[arg(long = "help-address", value_name = "ADDRESS")]
        help_address: Option<String>,
        /// Where the terms of use stand
        #[arg(long = "terms-address", value_name = "ADDRESS")]
        terms_address: Option<String>,
        /// Where it says what is done with what is known of somebody
        #[arg(long = "privacy-address", value_name = "ADDRESS")]
        privacy_address: Option<String>,
        #[command(flatten)]
        version: Version,
    },
    /// Set a picture from a file: a still PNG, JPEG or WebP of at most 512 KB and 1024 pixels a side.
    /// It is drawn anew, so that nothing of it but the dots is kept.
    Picture {
        /// The file
        file: PathBuf,
        /// It is the one for dark screens
        #[arg(long)]
        dark: bool,
        /// The app whose look, by its short name or its id. Without it, the organization's
        #[arg(long, value_name = "APP")]
        app: Option<String>,
        #[command(flatten)]
        version: Version,
    },
    /// Take a picture away.
    RemovePicture {
        /// It is the one for dark screens
        #[arg(long)]
        dark: bool,
        /// The app whose look, by its short name or its id. Without it, the organization's
        #[arg(long, value_name = "APP")]
        app: Option<String>,
        #[command(flatten)]
        version: Version,
    },
    /// Take away parts of a look.
    Clear {
        /// The app whose look, by its short name or its id. Without it, the organization's
        #[arg(long, value_name = "APP")]
        app: Option<String>,
        /// What to take away
        #[arg(required = true)]
        parts: Vec<Part>,
        #[command(flatten)]
        version: Version,
    },
}

/// A part of a look, as it is named on the command line.
#[derive(Clone, Copy, ValueEnum)]
pub enum Part {
    Colour,
    Line,
    HelpAddress,
    TermsAddress,
    PrivacyAddress,
}

impl Part {
    fn field(self) -> &'static str {
        match self {
            Self::Colour => "colour",
            Self::Line => "line",
            Self::HelpAddress => "help_address",
            Self::TermsAddress => "terms_address",
            Self::PrivacyAddress => "privacy_address",
        }
    }
}

impl Look {
    pub(crate) fn place(&self) -> &Place {
        let Self::Look { place, .. } = self;
        place
    }
}

fn path<'a>(app: &'a Option<String>, last: &'a [&'a str]) -> Result<Vec<&'a str>, Problem> {
    let mut path = match app {
        Some(app) => vec!["apps", named(app)?, "look"],
        None => vec!["look"],
    };
    path.extend_from_slice(last);
    Ok(path)
}

fn picture(dark: bool) -> &'static [&'static str] {
    if dark {
        &["picture-dark"]
    } else {
        &["picture"]
    }
}

fn base64_of(file: &Path) -> Result<String, Problem> {
    let refused = |detail: String| {
        let fix = "Give a still PNG, JPEG or WebP picture of at most 512 KB.";
        Problem::usage("file_not_read", detail, fix)
    };
    let mut bytes = Vec::new();
    let read =
        std::fs::File::open(file).and_then(|opened| opened.take(MOST + 1).read_to_end(&mut bytes));
    let name = file.display();
    read.map_err(|error| refused(format!("{name} could not be read: {error}.")))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MOST {
        return Err(refused(format!("{name} is larger than 512 KB.")));
    }
    Ok(STANDARD.encode(bytes))
}

pub async fn run(server: &Server, command: &Look) -> Done {
    let Look::Look { command, .. } = command;
    let (app, sent) = match command {
        LookCommand::Picture {
            file,
            dark,
            app,
            version,
        } => {
            let body = json!({ "picture": base64_of(file)? });
            let path = path(app, picture(*dark))?;
            let ask = Ask::put(&path, body).if_version(version.if_version);
            return Ok(Said::new(server.ask(ask).await?, shown));
        }
        LookCommand::RemovePicture { dark, app, version } => {
            let path = path(app, picture(*dark))?;
            let ask = Ask::delete(&path).if_version(version.if_version);
            return Ok(Said::new(server.ask(ask).await?, shown));
        }
        LookCommand::Show { app } => (app, None),
        LookCommand::Set {
            app,
            colour,
            line,
            help_address,
            terms_address,
            privacy_address,
            version,
        } => {
            let given = [
                (Part::Colour, colour),
                (Part::Line, line),
                (Part::HelpAddress, help_address),
                (Part::TermsAddress, terms_address),
                (Part::PrivacyAddress, privacy_address),
            ];
            let body: Map<String, Value> = given
                .into_iter()
                .filter_map(|(part, value)| {
                    let value = value.as_ref()?;
                    Some((part.field().to_owned(), json!(value)))
                })
                .collect();
            if body.is_empty() {
                return Err(Problem::usage(
                    "nothing_to_change",
                    "Nothing was said to set.",
                    "Give at least one, such as --colour. \"hallkeep look set --help\" lists them.",
                ));
            }
            (app, Some((body, version)))
        }
        LookCommand::Clear {
            app,
            parts,
            version,
        } => {
            let taken = parts
                .iter()
                .map(|part| (part.field().to_owned(), Value::Null));
            (app, Some((taken.collect(), version)))
        }
    };
    let path = path(app, &[])?;
    let ask = match sent {
        Some((body, version)) => {
            Ask::patch(&path, Value::Object(body)).if_version(version.if_version)
        }
        None => Ask::get(&path),
    };
    Ok(Said::new(server.ask(ask).await?, shown))
}

/// What is set here, and for an app what its pages show.
fn shown(said: &Value) -> String {
    let app = text(said, "/app/title");
    let begins = if app.is_empty() {
        "The sign-in pages of the organization.".to_owned()
    } else {
        format!("The sign-in pages of the app {app}.")
    };
    let part = |label, field| {
        let set = text(said, &format!("/set/{field}"));
        let shown = text(said, &format!("/shown/{field}"));
        let value = match (set.is_empty(), shown.is_empty()) {
            (false, _) => set,
            (true, false) => format!("{shown} (the organization's)"),
            (true, true) => "not set".to_owned(),
        };
        (label, value)
    };
    let pictured = |label, field| {
        let is = |of: &str| {
            let width = text(said, &format!("/{of}/{field}/width"));
            let height = text(said, &format!("/{of}/{field}/height"));
            (!width.is_empty()).then(|| format!("{width} by {height}"))
        };
        let value = match (is("set"), is("shown")) {
            (Some(set), _) => set,
            (None, Some(shown)) => format!("{shown} (the organization's)"),
            (None, None) => "none".to_owned(),
        };
        (label, value)
    };
    let about = pairs(&[
        pictured("Picture", "picture"),
        pictured("Picture for dark", "picture_dark"),
        part("Colour", "colour"),
        part("Line", "line"),
        part("Help", "help_address"),
        part("Terms", "terms_address"),
        part("Privacy", "privacy_address"),
        ("Version", text(said, "/version")),
    ]);
    format!("{begins}\n\n{about}{}", notes(said))
}
