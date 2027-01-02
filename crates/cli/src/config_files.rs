//! Exporting, planning and applying configuration files (ticket 16). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use std::collections::BTreeSet;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use hallkeep_config::{
    Doubt, EXAMPLE, Fault, Faults, File, Kept, LONGEST, SecretKind, SecretRef, schema,
};
use hallkeep_core::plain_or;
use serde_json::{Map, Value, json};

use crate::place::Place;
use crate::problem::{Exit, Problem};
use crate::profiles::Profiles;
use crate::run::{ALL, Done, Said, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{clean, flag, items, text, time};

/// More than any secret has. What is longer is another file.
const LONGEST_SECRET: u64 = 4096;

#[derive(Subcommand)]
pub enum ConfigFiles {
    /// Write the whole organization as a configuration file: rules, roles, groups, apps, access.
    ///
    /// The file has every setting as it is now and no secret. Begin with it for an organization that
    /// is there, and with "hallkeep check --example" for a new one.
    Export {
        #[command(flatten)]
        place: Place,
        /// A new file to write. Without it, the file is printed
        file: Option<PathBuf>,
    },
    /// Say what a configuration file would change, and for whom. Nothing is changed.
    ///
    /// The plan is saved for an hour, and "hallkeep apply" does just what it says. What the file does
    /// not say stays as it is.
    Plan {
        #[command(flatten)]
        place: Place,
        #[command(flatten)]
        plan: PlanToMake,
    },
    /// Do all that a plan says, or nothing.
    ///
    /// It is refused when anything that the plan rests on was changed since, or when your role does not
    /// allow one of the changes.
    Apply {
        #[command(flatten)]
        place: Place,
        /// The id of the plan, which "hallkeep plan" prints
        plan: String,
    },
    /// Find what is wrong in a configuration file, without a server.
    ///
    /// Whether people, groups and apps are there is only known to the server: "hallkeep plan" says that.
    Check {
        #[command(flatten)]
        place: Place,
        /// The file
        #[arg(required_unless_present_any = ["example", "schema"])]
        file: Option<PathBuf>,
        /// Print a file with every setting in it, and what each is for
        #[arg(long, conflicts_with_all = ["file", "schema"])]
        example: bool,
        /// Print the JSON Schema of the file, for editors
        #[arg(long, conflicts_with = "file")]
        schema: bool,
    },
}

#[derive(Args)]
pub struct PlanToMake {
    /// The file
    file: PathBuf,
    /// Remove what this file set before and does not name any more, and whatever is in a list there
    /// and not in the file's. Without this the plan says what that would be, each time
    #[arg(long)]
    allow_remove: bool,
    /// Let go of what this file set before and does not name any more: it stays as it is, and another
    /// file can set it from then on. Without this it stays this file's until it is removed
    #[arg(long, conflicts_with = "allow_remove")]
    let_go: bool,
    /// Give an app that is here the secret in the file though it would know nobody again who came from another login
    /// server: it never was there, or is to take everybody for somebody new
    #[arg(long)]
    without_ids: bool,
    /// What the file is called in Hallkeep, when that is not its own name. Give the same each time:
    /// what a file sets is kept under its name
    #[arg(long, value_name = "NAME")]
    name: Option<String>,
    /// The file whose place this one takes, such as the name it had before
    #[arg(long, value_name = "NAME")]
    takes_over: Option<String>,
}

impl ConfigFiles {
    pub(crate) fn place(&self) -> &Place {
        match self {
            Self::Export { place, .. }
            | Self::Plan { place, .. }
            | Self::Apply { place, .. }
            | Self::Check { place, .. } => place,
        }
    }
}

/// `variable` reads the environment, where the secrets can be that a file refers to.
pub async fn run(
    command: &ConfigFiles,
    variable: &dyn Fn(&str) -> Option<String>,
    profiles: &Profiles,
) -> Done {
    let server = async || Server::meet(&command.place().find(variable, profiles)?).await;
    match command {
        ConfigFiles::Check {
            place,
            file,
            example,
            ..
        } => match file {
            Some(file) => check(file, place.server.as_deref()),
            None if *example => Ok(Said::new(json!({ "text": EXAMPLE }), |_| {
                EXAMPLE.trim_end().to_owned()
            })),
            None => Ok(Said::new(schema(), |schema| format!("{schema:#}"))),
        },
        ConfigFiles::Plan { plan, .. } => {
            // Whatever is wrong with the file is said without asking anyone.
            let body = plan.body(variable)?;
            let answer = server().await?.ask(Ask::post(&["plans"], body)).await;
            let answer = answer.map_err(|problem| problem.in_file(&shown(&plan.file)))?;
            Ok(Said::new(answer, planned))
        }
        ConfigFiles::Apply { plan, .. } => {
            let path = ["plans", named(plan)?, "apply"];
            let ask = Ask::post(&path, json!({})).again(
                "Send the same again. A plan is applied once, so this either does it now or says that it was done.",
            );
            let server = server().await?;
            let mut done = server.ask(ask).await?;
            made_from(&server, &mut done).await;
            Ok(Said::new(done, applied))
        }
        ConfigFiles::Export { file, .. } => {
            let answer = server().await?.ask(Ask::get(&["export"])).await?;
            // Not cleaned: a line break belongs to it, and the server writes nothing in it that a
            // terminal obeys. What is no Hallkeep could.
            let whole = answer.get("text").and_then(Value::as_str);
            let whole = whole.map(printable).unwrap_or_default();
            let Some(file) = file else {
                return Ok(Said::new(answer, |_| whole.trim_end().to_owned()));
            };
            write_new(file, &whole)?;
            let shown = shown(file);
            let answer = json!({ "file": shown, "files": answer.get("files") });
            let own = name_of(file);
            Ok(Said::new(answer, |answer| {
                let others = items(answer, "/files").iter().map(|one| text(one, ""));
                let others: Vec<_> = others.filter(|other| *other != own).collect();
                wrote(&shown, whole.len() > LONGEST, &others)
            }))
        }
    }
}

/// What is said of an export that was written, `others` being the files that set something of it already.
fn wrote(shown: &str, is_too_long: bool, others: &[String]) -> String {
    let mut said = format!("Wrote the organization to {shown}.");
    if is_too_long {
        said += &format!(
            " It is longer than the {} MiB that a plan takes, so it cannot be planned as it is. Its first lines say how to split it.",
            LONGEST / 1024 / 1024
        );
    }
    said += &match others {
        [] if is_too_long => String::new(),
        [] => {
            let word = plain_or(shown, "FILE");
            format!(" Planned as it is, it changes nothing: \"hallkeep plan {word}\".")
        }
        [other] if !is_too_long => {
            let word = plain_or(other, "NAME");
            format!(
                " The file {other} sets some of it already, and only one file can. If this one is to take its place, plan it with --takes-over {word}."
            )
        }
        others => format!(
            " These files set parts of it already, and only one file can set a thing: {}. Take out of this one what they have.",
            others.join(", ")
        ),
    };
    said
}

/// How the path of a file is printed.
fn shown(file: &Path) -> String {
    clean(&file.display().to_string())
}

/// Text of several lines without anything else that a terminal obeys.
fn printable(text: &str) -> String {
    let lines: Vec<_> = text.split('\n').map(clean).collect();
    lines.join("\n")
}

/// Never over a file that is there: it can have changes in it that nobody saved.
pub(crate) fn write_new(file: &Path, text: &str) -> Result<(), Problem> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    let made = options.open(file);
    let written = made.and_then(|mut to| to.write_all(text.as_bytes()));
    written.map_err(|error| {
        let fix = if error.kind() == ErrorKind::AlreadyExists {
            "Name a file that is not there yet, or leave the name out and the file is printed. Nothing was written."
        } else {
            "Name a file in a folder that you can write to, on a disk with room."
        };
        let detail = format!("{} could not be made: {error}.", shown(file));
        Problem::new(Exit::Refused, "file_not_made", detail, fix)
    })
}

fn not_read(file: &Path, why: &str) -> Problem {
    Problem::new(
        Exit::Refused,
        "file_not_read",
        format!("{} could not be read: {why}.", shown(file)),
        "Check the name and who may read it. \"hallkeep export FILE\" writes one from what is there, and \"hallkeep check --example\" prints one with every setting.",
    )
}

fn text_of(file: &Path) -> Result<String, Problem> {
    let opened = std::fs::File::open(file).map_err(|error| not_read(file, &error.to_string()))?;
    let mut bytes = Vec::new();
    // One more than is taken, so that what is longer is told so by whoever reads it.
    let most = u64::try_from(LONGEST).unwrap_or(u64::MAX) + 1;
    let read = opened.take(most).read_to_end(&mut bytes);
    read.map_err(|error| not_read(file, &error.to_string()))?;
    let long = bytes.len() > LONGEST;
    match String::from_utf8(bytes) {
        Ok(text) => Ok(text),
        // It may only be cut in the middle of a letter.
        Err(error) if long => Ok(String::from_utf8_lossy(error.as_bytes()).into_owned()),
        Err(_) => Err(not_read(file, "it is not text in UTF-8")),
    }
}

/// What it is called where it is kept beside what it sets: its name without the folders.
fn name_of(file: &Path) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str());
    name.to_string_lossy().into_owned()
}

fn read(file: &Path, text: &str, name: &str, issuer: Option<&str>) -> Result<File, Problem> {
    hallkeep_config::read(text, name, issuer).map_err(|faults| wrong(file, &faults))
}

/// In the form in which the server says it.
fn wrong(file: &Path, faults: &Faults) -> Problem {
    let first = faults.first.iter().map(told).collect();
    let doubted = faults.doubted.iter().flat_map(|one| &one.doubts);
    only_if_there(in_file(file, first, faults.count), doubted)
}

/// What is wrong in any case, and beside it what only the server can judge.
fn only_if_there<'a>(problem: Problem, doubts: impl Iterator<Item = &'a Doubt>) -> Problem {
    let doubts: Vec<_> = doubts.map(|one| told(&one.fault)).collect();
    if doubts.is_empty() {
        return problem;
    }
    let words = said_of_doubts(&doubts);
    problem.naming("only_if_there", doubts, words)
}

fn said_of_doubts(doubts: &[Value]) -> String {
    let mut said =
        "This is taken only where it is there already, and refused when it is new:".to_owned();
    for one in doubts {
        said.push_str(&format!(
            "\n  line {}, {}: {} {}",
            text(one, "/line"),
            text(one, "/field"),
            text(one, "/detail"),
            text(one, "/fix")
        ));
    }
    said
}

fn told(fault: &Fault) -> Value {
    json!({
        "field": fault.at,
        "line": fault.spot.line,
        "column": fault.spot.column,
        "code": fault.code.as_str(),
        "detail": fault.detail,
        "fix": fault.fix,
    })
}

fn in_file(file: &Path, faults: Vec<Value>, count: usize) -> Problem {
    let detail = if count == 1 {
        "One thing is wrong with the file. Nothing was sent.".to_owned()
    } else if faults.len() < count {
        format!(
            "{count} things are wrong with the file. Nothing was sent. These are the first {}.",
            faults.len()
        )
    } else {
        format!("{count} things are wrong with the file. Nothing was sent.")
    };
    let fix = "Correct them, then try again. \"hallkeep check --example\" prints a file with every setting.";
    Problem::with_faults(Exit::Refused, "file_wrong", detail, fix, faults).in_file(&shown(file))
}

fn check(file: &Path, issuer: Option<&str>) -> Done {
    let read = read(file, &text_of(file)?, &name_of(file), issuer)?;
    let secrets = read.secrets.iter().map(|one| {
        let (kind, from) = match &one.from {
            Kept::Variable(name) => ("variable", name),
            Kept::File(path) => ("file", path),
        };
        json!({ "at": one.at, kind: from })
    });
    let secrets: Vec<_> = secrets.collect();
    // Only the server knows what is there already.
    let doubts: Vec<_> = read.doubts.iter().map(|one| told(&one.fault)).collect();
    let answer = json!({ "file": shown(file), "secrets": secrets, "only_if_there": doubts });
    Ok(Said::new(answer, |answer| {
        let mut said = format!(
            "Nothing is wrong with {}. What it changes, and whether everyone in it is there, \"hallkeep plan\" says.",
            text(answer, "/file")
        );
        let secrets = items(answer, "/secrets");
        if !secrets.is_empty() {
            said.push_str(
                "\n\nIt refers to these secrets, which have to be there when it is planned:",
            );
        }
        for one in secrets {
            let from = match text(one, "/variable") {
                name if name.is_empty() => format!("the file {}", text(one, "/file")),
                name => format!("the variable {name}"),
            };
            said.push_str(&format!("\n  {}  {from}", text(one, "/at")));
        }
        let doubts = items(answer, "/only_if_there");
        if !doubts.is_empty() {
            said.push_str(&format!("\n\n{}", said_of_doubts(doubts)));
        }
        said
    }))
}

impl PlanToMake {
    /// What the server is sent: the file, and the secrets that it refers to.
    fn body(&self, variable: &dyn Fn(&str) -> Option<String>) -> Result<Value, Problem> {
        let text = text_of(&self.file)?;
        let name = self.name.clone().unwrap_or_else(|| name_of(&self.file));
        let read = read(&self.file, &text, &name, None)?;
        let (mut secrets, mut faults) = (Map::new(), Vec::new());
        for one in &read.secrets {
            match self.secret(one, variable) {
                Ok(secret) => {
                    secrets.insert(one.at.clone(), secret.into());
                }
                Err((detail, fix)) => faults.push(json!({
                    "field": one.at,
                    "line": one.spot.line,
                    "column": one.spot.column,
                    "code": "secret_not_there",
                    "detail": detail,
                    "fix": fix,
                })),
            }
        }
        if !faults.is_empty() {
            let count = faults.len();
            let problem = in_file(&self.file, faults, count);
            return Err(only_if_there(problem, read.doubts.iter()));
        }
        let mut body = json!({
            "file": name,
            "text": text,
            "allow_remove": self.allow_remove,
            "let_go": self.let_go,
            "without_ids": self.without_ids,
            "secrets": secrets,
        });
        if let (Some(before), Some(body)) = (&self.takes_over, body.as_object_mut()) {
            body.insert("takes_over".to_owned(), json!(before));
        }
        Ok(body)
    }

    /// The secret itself, or what is wrong and what to do, in which it is never repeated.
    fn secret(
        &self,
        one: &SecretRef,
        variable: &dyn Fn(&str) -> Option<String>,
    ) -> Result<String, (String, &'static str)> {
        let make = match one.kind {
            SecretKind::App => {
                "Put the app's secret there. \"hallkeep new-secret app\" makes one without a server."
            }
            SecretKind::ProxyKey => {
                "Put the proxy's key there. \"hallkeep new-secret proxy\" makes one without a server."
            }
        };
        match &one.from {
            Kept::Variable(name) => {
                let set = variable(name).map(|secret| secret.trim().to_owned());
                set.filter(|secret| !secret.is_empty()).ok_or_else(|| {
                    let detail = format!("The variable {name} is not set where this runs.");
                    (detail, make)
                })
            }
            Kept::File(path) => {
                // From the folder of the file that refers to it, wherever this runs.
                let folder = self.file.parent().unwrap_or(Path::new(""));
                let whole = folder.join(path);
                let fault = |why: &str| (format!("{} {why}.", shown(&whole)), make);
                let opened = std::fs::File::open(&whole);
                let opened =
                    opened.map_err(|error| fault(&format!("could not be read: {error}")))?;
                let mut secret = String::new();
                let read = opened.take(LONGEST_SECRET + 1).read_to_string(&mut secret);
                if read.is_err() || u64::try_from(secret.len()).unwrap_or(u64::MAX) > LONGEST_SECRET
                {
                    return Err(fault("is not a file with a secret in it"));
                }
                match secret.trim() {
                    "" => Err(fault("is empty")),
                    secret => Ok(secret.to_owned()),
                }
            }
        }
    }
}

/// What a plan does, a line for each, and what that means.
fn all_of(plan: &Value) -> String {
    let lines = |at: &str| {
        let lines = items(plan, at).iter().map(|one| {
            let mark = match text(one, "/does").as_str() {
                "add" => "+",
                "remove" => "-",
                _ => "~",
            };
            format!("\n  {mark} {}", text(one, "/says"))
        });
        lines.collect::<String>()
    };
    let mut said = lines("/changes");
    let effects = items(plan, "/effects");
    if !effects.is_empty() {
        said.push_str("\n\nWhat that means for people:");
        for effect in effects {
            said.push_str(&format!("\n  {}", text(effect, "/says")));
        }
    }
    if !items(plan, "/left").is_empty() {
        said.push_str("\n\nNot done without --allow-remove:");
        said.push_str(&lines("/left"));
    }
    said
}

fn planned(plan: &Value) -> String {
    let (id, file) = (text(plan, "/id"), text(plan, "/file"));
    let until = time(plan, "/expires_at");
    let apply = format!("hallkeep apply {id}");
    if items(plan, "/changes").is_empty() {
        let mut said = if !flag(plan, "/empty") {
            format!("The organization is not as {file} says, and this plan changes nothing.")
        } else if items(plan, "/left").is_empty() {
            format!("The organization is as {file} says. There is nothing to change.")
        } else {
            format!("All that {file} asks for is there. This plan changes nothing.")
        };
        said.push_str(&all_of(plan));
        said.push_str(&notes(plan));
        let about_file = |note: &Value| {
            matches!(
                text(note, "/code").as_str(),
                "file_takes_up" | "file_takes_over" | "file_lets_go" | "file_names_not_kept"
            )
        };
        if items(plan, "/notes").iter().any(about_file) {
            said.push_str(&format!(
                "\n\nTo have it kept what the file sets and whom it names, apply it all the same, until {until}:\n  {apply}"
            ));
        }
        return said;
    }
    format!(
        "This is what {file} would change. Nothing was changed yet.\n{}{}\n\nTo do just this, until {until}:\n  {apply}",
        all_of(plan),
        notes(plan)
    )
}

/// Puts beside each new app the template that it was made from, which only the app says. The plan is applied
/// by now, so where this cannot be looked up it is left out, and nothing has failed.
async fn made_from(server: &Server, done: &mut Value) {
    if items(done, "/new_apps").is_empty() {
        return;
    }
    let Ok(all) = server.list(|| Ask::get(&["apps"]), ALL).await else {
        return;
    };
    let new = done.get_mut("new_apps").and_then(Value::as_array_mut);
    for one in new.into_iter().flatten() {
        let app = items(&all, "/items")
            .iter()
            .find(|app| app["name"] == one["app"]);
        if let (Some(app), Some(one)) = (app, one.as_object_mut()) {
            one.insert("template".to_owned(), app["template"].clone());
        }
    }
}

/// Where it is said what to put where in the new apps with OpenID Connect that templates made.
fn by_templates(new: &[Value]) -> String {
    if new.iter().any(|one| one.get("template").is_none()) {
        return "\n\nOf an app that a template made, \"hallkeep app templates NAME\" says what to put where in it, where NAME is that of the template.".to_owned();
    }
    let named = new.iter().map(|one| text(one, "/template"));
    let named: BTreeSet<_> = named.filter(|name| !name.is_empty()).collect();
    if named.is_empty() {
        return String::new();
    }
    let commands = named.iter().map(|name| {
        let word = plain_or(name, "NAME");
        format!("\n  hallkeep app templates {word}")
    });
    format!(
        "\n\nWhat has to be so in the app first, and what to put where in it:{}",
        commands.collect::<String>()
    )
}

fn applied(plan: &Value) -> String {
    let file = text(plan, "/file");
    let mut said = if items(plan, "/changes").is_empty() {
        format!("Applied. Nothing had to change for {file}.")
    } else {
        format!("Applied. This was changed for {file}:\n")
    };
    said.push_str(&all_of(plan));
    let new = items(plan, "/new_apps");
    if let [first, ..] = new {
        said.push_str(&format!(
            "\n\nWhat the settings of each new app ask for next, with the issuer {}:",
            text(first, "/issuer")
        ));
    }
    for app in new {
        let (app, id) = (text(app, "/app"), text(app, "/client_id"));
        said.push_str(&format!("\n  {app}  client id {id}"));
    }
    said.push_str(&by_templates(new));
    said.push_str(&notes(plan));
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nobody is told that an export can be planned when no plan takes it.
    #[test]
    fn an_export_that_is_too_long_is_not_said_to_be_planned() {
        let others = ["groups.toml".to_owned()];
        let (longer, plan) = ("longer than the 1 MiB", "hallkeep plan all.toml");
        for (is_too_long, others) in [
            (false, &[][..]),
            (false, &others),
            (true, &[]),
            (true, &others),
        ] {
            let said = wrote("all.toml", is_too_long, others);
            assert_eq!(said.contains(longer), is_too_long, "{said}");
            assert_eq!(
                said.contains(plan),
                !is_too_long && others.is_empty(),
                "{said}"
            );
            assert_eq!(said.contains("groups.toml"), !others.is_empty(), "{said}");
            assert_eq!(
                said.contains("--takes-over"),
                !is_too_long && !others.is_empty(),
                "{said}"
            );
        }
    }
}
