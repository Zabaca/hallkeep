//! Apps with SAML, what they know the organization's login by, and its keys (ticket 32). `Command` in `commands`
//! flattens it. What every app has is under `app`.

use std::collections::HashSet;
use std::io::Read;

use clap::{Args, Subcommand};
use serde_json::{Map, Value, json};

use crate::commands::{Once, Version};
use crate::place::Place;
use crate::problem::Problem;
use crate::run::{ALL, Done, Said, app_shown, by_saml, named, notes, person_among, person_id};
use crate::server::{Ask, Server};
use crate::shown::{SHELLS, clean, flag, in_quotes, items, pairs, quoted, table, text};

/// Bytes of a file that are read. The server takes no more of an app's metadata.
const LONGEST_FILE: u64 = 256 * 1024;

#[derive(Subcommand)]
pub enum Saml {
    /// Connect apps that use SAML, and see to what they are told and to the keys that sign it.
    Saml {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: SamlCommand,
    },
}

#[derive(Subcommand)]
pub enum SamlCommand {
    /// Show its id, its addresses and its certificates, as an app's own settings page asks for them.
    Show,
    /// Make the first key, which signs at once, or the next one beside it. That one signs nothing until
    /// "hallkeep saml sign-with" says so.
    NewKey,
    /// Go over to another key: for every app at once, or first for new apps and then for one after the other.
    /// Each app has to have its certificate before that, or it lets nobody in.
    SignWith {
        /// The key's id, from "hallkeep saml show"
        #[arg(value_name = "KEY")]
        saml_key: String,
        /// Begin with it: it signs for apps that are added from now on, and each one that is there stays with
        /// the key that it has. Nobody notices
        #[arg(long, conflicts_with = "app")]
        apps_stay: bool,
        /// Only for this app, which has the certificate now. With the key from before it is the way back
        #[arg(long)]
        app: Option<String>,
    },
    /// End the key that does not sign, for good. No app may stay with it.
    EndKey {
        /// The key's id, from "hallkeep saml show"
        #[arg(value_name = "KEY")]
        saml_key: String,
    },
    /// Say what an app's metadata has in it, with the command that adds the app. It changes nothing.
    Read {
        /// A file with the metadata, or - for standard input
        #[arg(long, required_unless_present = "address", conflicts_with = "address")]
        file: Option<String>,
        /// Where the app has it. The server reads it there
        #[arg(long)]
        address: Option<String>,
    },
    /// Add an app that uses SAML. Prints what its own settings page asks for.
    Add {
        /// Its short name, for commands and files, such as notes-prod
        name: String,
        /// What people read, such as "Notes". Without it, the name
        #[arg(long)]
        title: Option<String>,
        /// Where the page with a person's apps leads. Without it, they come from there to where the app
        /// takes answers
        #[arg(long = "launch", value_name = "ADDRESS")]
        launch_address: Option<String>,
        /// Say that the app needs a first and a last name of each person, so that whoever lacks one is
        /// named
        #[arg(long)]
        needs_full_name: bool,
        #[command(flatten)]
        connection: Box<Connection>,
        #[command(flatten)]
        once: Once,
    },
    /// Change how an app uses SAML, and leave the rest as it is. "hallkeep app change" has what every app
    /// has.
    Change {
        /// Its short name or its id
        app: String,
        #[command(flatten)]
        connection: Box<Connection>,
        /// Change nothing, and say how it would be then and what that would do
        #[arg(long, conflicts_with = "if_version")]
        look: bool,
        #[command(flatten)]
        version: Version,
    },
    /// List who was given an id of their own at an app.
    People {
        /// The app's short name or id
        app: String,
    },
    /// Give somebody the id by which an app knows them already. Whoever has it opens there what belongs to
    /// it.
    GiveId {
        /// The app's short name or id
        app: String,
        /// Their email address or id here
        #[arg(long)]
        person: String,
        /// What the app calls them, exactly as it stands there
        #[arg(long, value_name = "ID")]
        id_there: String,
        /// Somebody who had this id before, by their id or email address here. Repeat it for each
        #[arg(long, value_name = "PERSON")]
        was: Vec<String>,
        /// What becomes of the id where somebody else has it at another account of the service: kept, and both have
        /// it, each at their own, or given_up, and it is theirs no more. Without it the answer says who has it there
        #[arg(long, value_name = "WHAT", value_parser = ["kept", "given_up"])]
        at_other_accounts: Option<String>,
    },
    /// Take somebody's own id at an app away. The app can take them for somebody new then.
    TakeId {
        /// The app's short name or id
        app: String,
        /// Their email address or id here
        #[arg(long)]
        person: String,
    },
}

/// How an app is connected.
#[derive(Args)]
pub struct Connection {
    /// What the app calls itself. Its documentation calls it entity id, or audience
    #[arg(long)]
    id: Option<String>,
    /// Where the app takes answers, exactly as it has it: people are sent there with who they are. Its
    /// documentation calls it assertion consumer service or ACS URL. Repeat it for more, with the usual one
    /// first. The number that its metadata has for one, if any, goes before it:
    /// 3=https://notes.example.com/saml. In a change these take the place of all that are there
    #[arg(long = "address", value_name = "ADDRESS")]
    addresses: Vec<String>,
    /// A file with a certificate that the app signs its requests with, or the fingerprint of one that it
    /// has here already. Repeat it for more. In a change these take the place of all that are there, and
    /// empty text leaves none
    #[arg(long = "certificate", value_name = "FILE")]
    certificates: Vec<String>,
    /// Whether each request has to be signed with one of them. Only for an app that sends its requests by
    /// redirect: of one that posts them, nobody would get in
    #[arg(long, value_name = "true|false")]
    checks_requests: Option<bool>,
    /// What people are called there: address or permanent_id. Whoever is called something else is somebody
    /// else to the app. A new app without it gets their address
    #[arg(long, value_name = "WHAT")]
    name_from: Option<String>,
    /// How that is written: unspecified, email or persistent. With --name-from alone, as goes with that
    #[arg(long, value_name = "FORMAT")]
    name_format: Option<String>,
    /// Within what the names are unique (NameQualifier). Few apps ask for it. Empty text for nothing
    #[arg(long, value_name = "TEXT")]
    name_within: Option<String>,
    /// For whom the names are (SPNameQualifier). Few apps ask for it. Empty text for nothing
    #[arg(long, value_name = "TEXT")]
    name_for: Option<String>,
    /// What else the app is told of a person, as it calls that, such as email=address. After the = comes
    /// permanent_id, address, name, given_name, family_name, groups or roles. Repeat it for more. In a change
    /// these take the place of all that are there, and empty text leaves none. A new app without it is told
    /// nothing more than who it is, and some take no such answer: python3-saml does not, unless its setting
    /// wantAttributeStatement is false
    #[arg(long = "attribute", value_name = "NAME=WHAT")]
    attributes: Vec<String>,
    /// Which parts of an answer are signed: both, answer or assertion. A new app without it gets both
    #[arg(long, value_name = "WHICH")]
    signed: Option<String>,
    /// With true, let people in also where the app asks for a second step, for another way to sign in or for
    /// another kind of name than they have. For an app that cannot be told to ask for less. Whom your own rules
    /// let in stays the same
    #[arg(long, value_name = "true|false")]
    answers_anyway: Option<bool>,
    /// Say that this is another account at the service than that of the other app with the same id, with
    /// people of its own. It cannot be taken back
    #[arg(long)]
    another_account: bool,
}

impl Saml {
    pub(crate) fn place(&self) -> &Place {
        let Self::Saml { place, .. } = self;
        place
    }
}

pub async fn run(server: &Server, command: &Saml) -> Done {
    let Saml::Saml { command, .. } = command;
    let (ask, begins) = match command {
        SamlCommand::Show => (
            Ask::get(&["saml"]),
            "What an app's own settings page asks for:",
        ),
        SamlCommand::NewKey => (
            Ask::post(&["saml", "keys"], json!({})),
            "There is a new key. If there was one before, that one goes on signing. Most apps have room for one certificate, so go over app by app: \"hallkeep saml sign-with KEY --apps-stay\" begins with the new one, where KEY is its id. Then give each app the certificate, and at once say so of it: \"hallkeep saml sign-with KEY --app APP\".",
        ),
        SamlCommand::SignWith {
            saml_key,
            apps_stay: true,
            ..
        } => (
            Ask::post(
                &["saml", "keys", named(saml_key)?, "sign"],
                json!({ "apps_stay": true }),
            ),
            "Apps that are added from now on are answered with this key, and nothing changed for the others. For each of them: put the certificate into the app, and at once \"hallkeep saml sign-with KEY --app APP\".",
        ),
        SamlCommand::SignWith {
            saml_key,
            app: Some(app),
            ..
        } => (
            Ask::post(
                &["saml", "keys", named(saml_key)?, "sign"],
                json!({ "app": app }),
            ),
            "The app is answered with this key now, and no other app changed. Open it, and see that it lets you in. The way back is the same command with the other key.",
        ),
        SamlCommand::SignWith { saml_key, .. } => (
            Ask::post(&["saml", "keys", named(saml_key)?, "sign"], json!({})),
            "Every answer is signed with this key now. An app that does not have its certificate lets nobody in. The way back is the same command with the other key.",
        ),
        SamlCommand::EndKey { saml_key } => (
            Ask::delete(&["saml", "keys", named(saml_key)?]),
            "The key has ended, and apps are not told of its certificate any more. If somebody else may have it, take that certificate out of every app.",
        ),
        SamlCommand::Read { file, address } => {
            let from = match file {
                Some(file) => json!({ "text": in_file(file, "--file")? }),
                None => json!({ "address": address }),
            };
            let said = server.ask(Ask::post(&["saml", "metadata"], from)).await;
            let said = said.map_err(Problem::by_flags)?;
            let here = at_the_same_address(server, &said).await;
            return Ok(Said::new(said, |said| metadata(said, here.as_deref())));
        }
        SamlCommand::Add {
            name,
            title,
            launch_address,
            needs_full_name,
            connection,
            once,
        } => {
            if connection.id.is_none() || connection.addresses.is_empty() {
                return Err(Problem::usage(
                    "app_incomplete",
                    "An app with SAML needs --id and --address: what it calls itself, and where it takes answers.",
                    "The app's own settings page or its metadata has both. \"hallkeep saml read\" finds them in its metadata.",
                ));
            }
            let mut body = json!({ "name": name, "saml": connection.body()? });
            for (field, given) in [("title", title), ("launch_address", launch_address)] {
                if let Some(given) = given {
                    put(&mut body, field, json!(given));
                }
            }
            if *needs_full_name {
                put(&mut body, "needs_full_name", json!(true));
            }
            let ask = Ask::post(&["apps"], body).once(once.idempotency_key.as_deref());
            return Ok(Said::new(server.ask(ask).await?, |app| {
                let (title, name) = (text(app, "/title"), text(app, "/name"));
                format!("The app {title} is there, as {name}.\n\n{}", app_shown(app))
            }));
        }
        SamlCommand::Change {
            app,
            connection,
            look,
            version,
        } => {
            let connection = connection.body()?;
            if connection.is_empty() {
                return Err(Problem::usage(
                    "nothing_to_change",
                    "Nothing was said to change.",
                    "Give at least one, such as --address. The same command with --help lists them.",
                ));
            }
            let body = json!({ "saml": connection });
            if *look {
                let ask = Ask::post(&["apps", named(app)?, "saml", "check"], body);
                return Ok(Said::new(server.ask(ask).await?, |would| {
                    let about = pairs(&by_saml(would));
                    format!(
                        "Nothing was changed. This is how it would be:\n\n{about}{}",
                        notes(would)
                    )
                }));
            }
            let ask = Ask::patch(&["apps", named(app)?], body).if_version(version.if_version);
            return Ok(Said::new(server.ask(ask).await?, app_shown));
        }
        SamlCommand::People { app } => {
            let app = named(app)?;
            let people = server.list(|| Ask::get(&["apps", app, "saml", "people"]), ALL);
            let people = people.await?;
            let left = if items(&people, "/items").is_empty() {
                Some(HashSet::new())
            } else {
                who_left(server).await
            };
            return Ok(Said::new(people, |people| {
                people_shown(people, left.as_ref())
            }));
        }
        SamlCommand::GiveId {
            app,
            person,
            id_there,
            was,
            at_other_accounts,
        } => {
            let app = named(app)?;
            let person = person_id(server, person).await?;
            let mut had = Vec::new();
            for one in was {
                had.push(person_among(server, one, true).await?);
            }
            let mut body = json!({ "person": person, "id_there": id_there, "was": had });
            if let Some(what) = at_other_accounts {
                put(&mut body, "at_other_accounts", json!(what));
            }
            let given = server.ask(Ask::post(&["apps", app, "saml", "people"], body));
            return Ok(Said::new(given.await?, |given| {
                format!(
                    "{} is {} at the app from now on, and opens there what belongs to that.",
                    quoted(given, "/person/name"),
                    text(given, "/id_there")
                )
            }));
        }
        SamlCommand::TakeId { app, person } => {
            let app = named(app)?;
            // It can be of somebody who has left, which frees it for others.
            let person = person_among(server, person, true).await?;
            let ask = Ask::delete(&["apps", app, "saml", "people", &person]);
            return Ok(Said::new(server.ask(ask).await?, |who| {
                format!(
                    "{} has no id of their own at the app any more. They are called there what everybody is, and the app can take them for somebody new.",
                    quoted(who, "/name")
                )
            }));
        }
    };
    Ok(Said::new(server.ask(ask).await?, |login| {
        shown(login, begins)
    }))
}

impl Connection {
    /// What was given of it, as the API has it. What was not is not in it.
    fn body(&self) -> Result<Map<String, Value>, Problem> {
        let list = |given: &[String], each: fn(&str) -> Result<Value, Problem>| match given {
            [] => Ok(None),
            // Nothing at all is how a flag says that there is to be none.
            [one] if one.trim().is_empty() => Ok(Some(json!([]))),
            all => {
                let all: Result<Vec<_>, _> = all.iter().map(|one| each(one)).collect();
                all.map(|all| Some(all.into()))
            }
        };
        let or_none = |given: &Option<String>| {
            let given = given.as_deref().map(str::trim);
            given.map(|given| json!((!given.is_empty()).then_some(given)))
        };
        let some = |given: &Option<String>| given.as_ref().map(|given| json!(given));
        let of = |all: Vec<(&str, Option<Value>)>| -> Map<String, Value> {
            let all = all.into_iter();
            all.filter_map(|(name, value)| Some((name.to_owned(), value?)))
                .collect()
        };
        let naming = of(vec![
            ("from", some(&self.name_from)),
            ("format", some(&self.name_format)),
            ("within", or_none(&self.name_within)),
            ("meant_for", or_none(&self.name_for)),
        ]);
        Ok(of(vec![
            ("id", some(&self.id)),
            ("addresses", list(&self.addresses, address)?),
            ("certificates", list(&self.certificates, its_certificate)?),
            ("checks_requests", self.checks_requests.map(Value::Bool)),
            ("naming", (!naming.is_empty()).then(|| naming.into())),
            ("attributes", list(&self.attributes, attribute)?),
            ("signed", some(&self.signed)),
            ("answers_anyway", self.answers_anyway.map(Value::Bool)),
            (
                "another_account",
                self.another_account.then_some(Value::Bool(true)),
            ),
        ]))
    }
}

/// An address, with the number that the app has for it before it when there is one.
fn address(given: &str) -> Result<Value, Problem> {
    let numbered = given.split_once('=').and_then(|(number, address)| {
        let number: u64 = number.trim().parse().ok()?;
        Some(json!({ "address": address, "number": number }))
    });
    Ok(numbered.unwrap_or_else(|| json!({ "address": given })))
}

fn attribute(given: &str) -> Result<Value, Problem> {
    // What the app calls it can be an address of its own, with a = in it.
    let Some((name, from)) = given.rsplit_once('=') else {
        return Err(Problem::usage(
            "attribute_without_what",
            "One --attribute does not say what the app is told by that name.",
            "Give both, such as --attribute email=address.",
        ));
    };
    Ok(json!({ "name": name, "from": from }))
}

/// The text of a certificate, or the fingerprint of one that the app has.
fn its_certificate(given: &str) -> Result<Value, Problem> {
    let is_one = given.contains(':')
        && given
            .split(':')
            .all(|two| two.len() == 2 && two.bytes().all(|byte| byte.is_ascii_hexdigit()));
    if is_one {
        return Ok(given.into());
    }
    Ok(in_file(given, "--certificate")?.into())
}

/// What is in a file, or on standard input, and may be sent.
pub(crate) fn in_file(file: &str, flag: &str) -> Result<String, Problem> {
    let wrong = |why: String| {
        Problem::usage(
            "file_unreadable",
            format!("The file for {flag} {why}. Nothing was sent."),
            format!(
                "Give {flag} a file that is there, or - and what would be in it on standard input."
            ),
        )
    };
    let mut read = String::new();
    let done = if file == "-" {
        std::io::stdin()
            .take(LONGEST_FILE + 1)
            .read_to_string(&mut read)
    } else {
        std::fs::File::open(file)
            .and_then(|opened| opened.take(LONGEST_FILE + 1).read_to_string(&mut read))
    };
    let long = done.map_err(|error| wrong(format!("could not be read ({})", error.kind())))?;
    if u64::try_from(long).unwrap_or(u64::MAX) > LONGEST_FILE {
        return Err(wrong("is longer than any that an app has".to_owned()));
    }
    // Often it lies beside what is wanted, and the server is to know nobody's key.
    if read.contains("PRIVATE KEY") {
        return Err(Problem::usage(
            "private_key_given",
            format!("The file for {flag} has a private key in it. Nothing was sent."),
            "Give a file without it. A certificate alone begins with -----BEGIN CERTIFICATE-----.",
        ));
    }
    Ok(read)
}

fn put(body: &mut Value, name: &str, value: Value) {
    if let Some(body) = body.as_object_mut() {
        body.insert(name.to_owned(), value);
    }
}

/// The app here that has the metadata's id and one of its addresses, if there is one: it is changed, and
/// not added again. What cannot be read counts as none, and then adding it is refused as ever.
async fn at_the_same_address(server: &Server, said: &Value) -> Option<String> {
    let theirs = items(said, "/addresses");
    for one in items(said, "/same_id") {
        let called = one.get("name").and_then(Value::as_str)?;
        let ask = Ask::get(&["apps", named(called).ok()?]);
        let app = server.ask(ask).await.ok()?;
        let is_there = items(&app, "/saml/addresses")
            .iter()
            .any(|has| theirs.iter().any(|one| one["address"] == has["address"]));
        if is_there {
            return Some(called.to_owned());
        }
    }
    None
}

/// What the app says of itself. Somebody else may have written it, so it is for a person to look at.
/// `here` is the app that is at one of these addresses already.
fn metadata(said: &Value, here: Option<&str>) -> String {
    let addresses: Vec<_> = items(said, "/addresses")
        .iter()
        .map(address_shown)
        .collect();
    let signs = if flag(said, "/signs_requests") {
        "yes"
    } else {
        "no"
    };
    let names: Vec<_> = items(said, "/name_formats")
        .iter()
        .map(|one| text(one, ""))
        .collect();
    let names = match names.as_slice() {
        [] => "not said".to_owned(),
        names => names.join(", "),
    };
    let about = pairs(&[
        ("It calls itself", text(said, "/id")),
        ("It takes answers at", addresses.join(", ")),
        ("It signs its requests", signs.to_owned()),
        ("It takes names that are", names),
    ]);
    let mut shown = format!("What the metadata says of the app:\n\n{about}");
    for one in items(said, "/certificates") {
        shown.push_str(&format!("\n\nIt signs with\n{}", certificate(one)));
    }
    let signs_with_something = signs == "yes" || !items(said, "/certificates").is_empty();
    let same = items(said, "/same_id").iter();
    let same: Vec<_> = same
        .map(|one| format!("\n  {} ({})", text(one, "/title"), text(one, "/name")))
        .collect();
    if !same.is_empty() && here.is_none() {
        shown.push_str(&format!(
            "\n\nThis id is here already, and they would count as one app:{}\nIf it is another account at the service, with people of its own, add --another-account.",
            same.concat()
        ));
    }
    // The server's notes are about how to add it.
    if here.is_none() {
        shown.push_str(&notes(said));
    }
    shown.push_str("\n\nNothing shows that this is the app's own. People are sent to these addresses with who they are, so look whether they are the app's.");
    if let Some(app) = here {
        shown.push_str(&format!(
            "\n\nThe app {app} is here already, with this id at one of these addresses, so it is not added again."
        ));
        match changes(app, said) {
            Some(command) => shown.push_str(&format!(
                " This says how it would be with the addresses above in place of all that it has, and changes nothing; without --look it is done.{} {SHELLS}\n\n  {command}",
                if signs_with_something {
                    " The command leaves out what the app signs with. If its requests are checked here and it signs with another certificate now, give that too: add --certificate with a file of each that it has, since these take the place of all that are here."
                } else {
                    ""
                }
            )),
            None => shown.push_str(&format!(
                " What is to be other is changed with \"hallkeep saml change {app}\"."
            )),
        }
        return shown;
    }
    match adds(said) {
        Some(command) => {
            shown.push_str(" Then add it under a short name.");
            if signs_with_something {
                shown.push_str(" The command leaves out what the app signs with, so its requests are not checked. For an app that sends them by redirect, and only for one, that can be had: add --certificate with a file of each certificate, and --checks-requests true.");
            }
            if text(said, NAMED_FROM) == "permanent_id" {
                shown.push_str(" With --name-from permanent_id it gets an id that is made here for each person. An app that already has people from another login server may take each of them for somebody new: add it, and before anybody signs in give them the ids that it knows with \"hallkeep saml give-id\".");
            }
            shown.push_str(&format!(" {SHELLS}\n\n  {command}"));
        }
        None => shown.push_str(" Something in them cannot be seen here, or is not the same to every shell, so there is no command to copy. Type it by hand: \"hallkeep saml add\", a short name, --id with what the app calls itself, and --address with each place where it takes answers. Take both from the app's own settings page, and quote them as your shell wants it."),
    }
    shown
}

/// Where the server says by what an app is to know people.
const NAMED_FROM: &str = "/naming/from";

/// The command that adds an app as its metadata says. What stands there was written by whoever it is from,
/// so each part is one word to a shell, whatever is in it. None when some of it is not the same to every shell.
fn adds(said: &Value) -> Option<String> {
    let id = said.get("id").and_then(Value::as_str)?;
    let mut command = format!("hallkeep saml add NAME --id={}", in_quotes(id)?);
    command.push_str(&addresses_of(said)?);
    // A new app gets their address without it.
    if text(said, NAMED_FROM) == "permanent_id" {
        command.push_str(" --name-from permanent_id");
    }
    Some(command)
}

/// The command that shows what the metadata's addresses would change of an app that is here.
fn changes(app: &str, said: &Value) -> Option<String> {
    let addresses = addresses_of(said)?;
    Some(format!("hallkeep saml change {app} --look{addresses}"))
}

/// The metadata's addresses as a command takes them. None when one is not the same to every shell.
fn addresses_of(said: &Value) -> Option<String> {
    let mut all = String::new();
    for one in items(said, "/addresses") {
        let mut address = one.get("address").and_then(Value::as_str)?.to_owned();
        if let Some(number) = one.get("number").and_then(Value::as_u64) {
            address = format!("{number}={address}");
        }
        all.push_str(&format!(" --address={}", in_quotes(&address)?));
    }
    Some(all)
}

/// Where an app takes answers, with its number.
pub(crate) fn address_shown(one: &Value) -> String {
    let (address, number) = (text(one, "/address"), text(one, "/number"));
    if number.is_empty() {
        address
    } else {
        format!("{address} (number {number})")
    }
}

/// The ids of the people who have left, and none where that cannot be read.
async fn who_left(server: &Server) -> Option<HashSet<String>> {
    let ask = || Ask::get(&["people"]).with("ended", Some("true"));
    let all = server.list(ask, ALL).await.ok()?;
    let left = items(&all, "/items").iter();
    let left = left.filter(|one| !text(one, "/ended_at").is_empty());
    Some(left.map(|one| text(one, "/id")).collect())
}

fn people_shown(people: &Value, left: Option<&HashSet<String>>) -> String {
    let people = items(people, "/items").iter();
    let rows: Vec<_> = people
        .map(|one| {
            let (name, id) = (text(one, "/person/name"), text(one, "/person/id"));
            let name = match left {
                Some(left) if left.contains(&id) => format!("{name} (has left)"),
                _ => name,
            };
            [name, text(one, "/id_there"), id]
        })
        .collect();
    if rows.is_empty() {
        return "Nobody has an id of their own there. They are called as \"hallkeep app show\" says."
            .to_owned();
    }
    let said = table(["NAME", "IS THERE", "ID"], rows);
    match left {
        Some(_) => said,
        None => format!(
            "{said}\n\nWhether any of them has left could not be looked up, so this does not say that nobody has."
        ),
    }
}

fn shown(login: &Value, begins: &str) -> String {
    let mut said = format!("{begins}\n\n{}", addresses(login, ""));
    for key in items(login, "/keys") {
        let state = match text(key, "/state").as_str() {
            "active" => "signs".to_owned(),
            "next" => "the next one, signs nothing yet".to_owned(),
            "former" => match items(login, "/apps_staying") {
                [] => "signed before".to_owned(),
                stay => {
                    let stay: Vec<_> = stay.iter().map(|app| text(app, "/title")).collect();
                    format!("signed before, and still does for {}", stay.join(", "))
                }
            },
            other => other.to_owned(),
        };
        said.push_str(&format!("\n\nKey {} ({state})", text(key, "/id")));
        if let Some(one) = key.get("certificate").filter(|one| !one.is_null()) {
            said.push_str(&format!("\n{}", certificate(one)));
        }
    }
    said + &notes(login)
}

/// By the names that most settings pages have for them.
fn addresses(login: &Value, at: &str) -> String {
    let at = |name: &str| text(login, &format!("{at}/{name}"));
    pairs(&[
        ("Issuer, or entity id", at("id")),
        ("Sign-in address (SSO URL)", at("sign_in_address")),
        ("Metadata", at("metadata_address")),
    ])
}

fn certificate(one: &Value) -> String {
    let about = pairs(&[
        ("Ends at", text(one, "/ends_at")),
        ("Fingerprint", text(one, "/fingerprint")),
    ]);
    let pem = one.get("pem").and_then(Value::as_str).unwrap_or_default();
    let pem: Vec<_> = pem.lines().map(clean).collect();
    format!("{about}\n{}", pem.join("\n"))
}

/// What the settings page of one app asks for. Nothing for an app that uses something else.
pub(crate) fn of_app(app: &Value) -> String {
    const AT: &str = "/saml_settings";
    if app.pointer(AT).is_none_or(Value::is_null) {
        return String::new();
    }
    let mut said = format!(
        "\n\nIts own settings page asks for some of these:\n\n{}",
        addresses(app, AT)
    );
    for one in items(app, "/saml_settings/certificates") {
        said.push_str(&format!("\n\nCertificate\n{}", certificate(one)));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What somebody else wrote into the metadata is one word to a shell, and nothing of it runs.
    #[test]
    fn a_command_to_copy_has_nothing_in_it_that_runs() {
        let of = |id: &str, address: &str| {
            adds(&json!({ "id": id, "addresses": [
                { "address": address, "number": 3 },
                { "address": "https://notes.example.com/2", "number": null },
            ] }))
        };
        for (id, address) in [
            (
                "https://notes.example.com",
                "https://notes.example.com/saml",
            ),
            (
                "a; touch ran; echo ",
                "https://notes.example.com/$(touch ran)",
            ),
            (
                "`touch ran`",
                "https://notes.example.com/?a=1&b=2;touch ran",
            ),
            ("-x", "#~*"),
        ] {
            let command = of(id, address).unwrap();
            let words = command.replacen("hallkeep", "printf '%s\\n'", 1);
            let into = tempfile::tempdir().unwrap();
            let shell = std::process::Command::new("sh")
                .args(["-c", &words])
                .current_dir(into.path())
                .output()
                .unwrap();
            let read = String::from_utf8(shell.stdout).unwrap();
            let expected = [
                "saml".to_owned(),
                "add".to_owned(),
                "NAME".to_owned(),
                format!("--id={id}"),
                format!("--address=3={address}"),
                "--address=https://notes.example.com/2".to_owned(),
            ];
            assert_eq!(read.lines().collect::<Vec<_>>(), expected, "{command}");
            assert_eq!(std::fs::read_dir(into.path()).unwrap().count(), 0);
        }
        // What cannot be shown as it is would be another id when it is copied.
        for hidden in ["a\nb", "a\u{202e}b", "\u{1b}[2Ja", "a\u{200b}"] {
            assert_eq!(of(hidden, "https://notes.example.com"), None);
            assert_eq!(of("notes", hidden), None);
        }
        // Nor is there one to copy with what is not the same to every shell.
        for ends in [
            "a'b",
            "a\\b",
            "a\\';touch ran;\\'",
            "'\\''",
            "a!!b",
            "a\"b",
            "a\u{2018}b",
            "a\u{2019}b",
            "a\u{201a}b",
            "a\u{201b}b",
            "ä",
        ] {
            assert_eq!(of(ends, "https://notes.example.com"), None);
            assert_eq!(of("notes", ends), None);
            let said = json!({ "id": ends, "addresses": [
                { "address": "https://notes.example.com/saml", "number": null },
            ] });
            let said = metadata(&said, None);
            assert!(
                said.contains("Type it by hand") && !said.contains("NAME"),
                "{said}"
            );
        }
    }

    /// What the command does not say of the app is said beside it.
    #[test]
    fn a_command_without_the_certificates_says_so() {
        let of = |signs: bool, certificates: Value| {
            let said = json!({
                "id": "notes", "signs_requests": signs, "certificates": certificates,
                "addresses": [{ "address": "https://notes.example.com/saml", "number": null }],
            });
            metadata(&said, None)
        };
        let left_out = "The command leaves out";
        assert!(!of(false, json!([])).contains(left_out));
        assert!(of(false, json!([])).contains(SHELLS));
        assert!(of(true, json!([])).contains(left_out));
        let one =
            json!([{ "pem": "AAAA", "fingerprint": "AB", "ends_at": "2027-01-10T12:00:00Z" }]);
        assert!(of(false, one.clone()).contains(left_out));
        // So it is for an app that is here, whose certificates stay as they are by it.
        let here = |signs: bool, certificates: Value| {
            let said = json!({
                "id": "notes", "signs_requests": signs, "certificates": certificates,
                "addresses": [{ "address": "https://notes.example.com/saml", "number": null }],
            });
            metadata(&said, Some("notes"))
        };
        assert!(!here(false, json!([])).contains(left_out));
        assert!(here(true, json!([])).contains(left_out));
        let said = here(false, one);
        assert!(
            said.contains(left_out) && said.contains("hallkeep saml change notes --look"),
            "{said}"
        );
    }

    #[test]
    fn an_address_and_an_attribute_are_told_from_what_stands_beside_them() {
        for (given, expected) in [
            (
                "https://a.example.com/saml",
                json!({ "address": "https://a.example.com/saml" }),
            ),
            (
                "https://a.example.com/?x=3",
                json!({ "address": "https://a.example.com/?x=3" }),
            ),
            (
                "0=https://a.example.com/?x=3",
                json!({ "address": "https://a.example.com/?x=3", "number": 0 }),
            ),
        ] {
            assert_eq!(address(given).unwrap(), expected);
        }
        assert_eq!(
            attribute("https://a.example.com/?claim=mail=address").unwrap(),
            json!({ "name": "https://a.example.com/?claim=mail", "from": "address" })
        );
        assert!(attribute("mail").is_err());
        assert_eq!(its_certificate("AB:0c").unwrap(), json!("AB:0c"));
        assert!(its_certificate("no such file").is_err());
    }

    /// Refusal R37.
    #[test]
    fn a_private_key_does_not_leave_the_machine() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("notes.pem");
        let is_sent = |text: &str| {
            std::fs::write(&file, text).unwrap();
            its_certificate(file.to_str().unwrap()).is_ok()
        };
        assert!(is_sent("-----BEGIN CERTIFICATE-----\nAAAA"));
        for key in ["PRIVATE KEY", "RSA PRIVATE KEY", "ENCRYPTED PRIVATE KEY"] {
            let both = format!("-----BEGIN CERTIFICATE-----\nAAAA\n-----BEGIN {key}-----\nAAAA");
            assert!(!is_sent(&both), "{key}");
            assert!(in_file(file.to_str().unwrap(), "--file").is_err(), "{key}");
        }
    }
}
