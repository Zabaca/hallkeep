//! The organization's settings and rules, an app's roles, and opening an app to another (ticket
//! 14). Its commands stand beside the others: `Command` in `commands` flattens this one.

use clap::{Args, Subcommand};
use serde_json::{Map, Value, json};

use crate::commands::Once;
use crate::place::Place;
use crate::problem::Problem;
use crate::run::{ALL, Done, Said, named, notes};
use crate::server::{Ask, Server};
use crate::shown::{flag, items, joined, pairs, table, text, time};

/// `M` is what making another organization needs at the machine itself.
#[derive(Subcommand)]
pub enum Organization<M: Args> {
    /// The organization itself and its settings.
    #[command(name = "organization")]
    Settings {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: SettingsCommand<M>,
    },
    /// The sign-in rules: what people have to prove before they are let in.
    Rules {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: RulesCommand,
    },
    /// The roles that an app knows, which access can be given with. They mean nothing in Hallkeep.
    AppRole {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: AppRoleCommand,
    },
    /// Apps that one organization offers to open to another.
    Offer {
        #[command(flatten)]
        place: Place,
        #[command(subcommand)]
        command: OfferCommand,
    },
}

/// Another organization, with the invitation of its first owner.
#[derive(Args)]
pub struct OrganizationToCreate<M: Args> {
    /// What people read, such as "Northwind Dental"
    pub title: String,
    /// The email address of its first owner. The link that is printed makes whoever has it that owner
    #[arg(long, value_name = "ADDRESS")]
    pub owner: String,
    /// Its short name, for addresses, commands and files. Without it, one is made of the title
    #[arg(long)]
    pub name: Option<String>,
    #[command(flatten, next_help_heading = "At the machine itself")]
    pub machine: M,
}

#[derive(Subcommand)]
pub enum SettingsCommand<M: Args> {
    /// Make another organization in this Hallkeep, at the machine it runs on and without a key. Prints
    /// the link for its first owner, once. It works in the database, and not over --server.
    Create(OrganizationToCreate<M>),
    /// Show it, with the id that another organization needs to offer an app to it.
    Show,
    /// Change what is given, and leave the rest as it is.
    Change {
        /// Another short name. Addresses, commands and files that use the old one no longer find it
        #[arg(long)]
        name: Option<String>,
        #[arg(long, help = "What people read, on the sign-in page too")]
        title: Option<String>,
        /// How many days the audit log is kept, from 30 to 3660. What is older goes, and does not
        /// come back
        #[arg(long, value_name = "DAYS")]
        audit_kept_days: Option<u16>,
        #[command(flatten)]
        version: ItsVersion,
    },
}

#[derive(Subcommand)]
pub enum RulesCommand {
    /// Show them.
    Show,
    /// Change what is given, and leave the rest as it is. They count at once, also for those who are
    /// signed in. Agents and their keys go on, however whoever made them had signed in.
    Change {
        /// A way to sign in that counts: passkey, password, email_code, outside_login or
        /// outside_login_of_app. Repeat it for more. These take the place of all that are there
        #[arg(long = "method", value_name = "WAY")]
        methods: Vec<String>,
        /// Whether a second step is asked for. A passkey is one by itself
        #[arg(long, value_name = "true|false")]
        second_step: Option<bool>,
        /// After how many minutes without a sign of them people have to sign in again. A page behind a
        /// front check that asks by itself in an open tab is such a sign, and only --longest-hours ends
        /// that
        #[arg(long, value_name = "MINUTES")]
        idle_minutes: Option<u16>,
        /// After how many hours they have to in any case
        #[arg(long, value_name = "HOURS")]
        longest_hours: Option<u16>,
        #[command(flatten)]
        version: ItsVersion,
    },
}

#[derive(Subcommand)]
pub enum AppRoleCommand {
    /// List the roles of an app.
    List {
        /// The app's short name or its id
        app: String,
    },
    /// Add a role to an app.
    Add {
        /// The app's short name or its id
        app: String,
        /// The role's short name, as the app knows it, such as editor
        name: String,
        /// What people read. Without it, the name
        #[arg(long)]
        title: Option<String>,
        #[command(flatten)]
        once: Once,
    },
    /// Change what is given of a role, and leave the rest as it is.
    Change {
        /// The app's short name or its id
        app: String,
        /// The role's short name or its id
        role: String,
        /// Another short name, which the app is told from the next sign-in on
        #[arg(long)]
        name: Option<String>,
        #[arg(long, help = "What people read")]
        title: Option<String>,
        #[command(flatten)]
        version: ItsVersion,
    },
    /// Remove a role, and all access that was given with it.
    Remove {
        /// The app's short name or its id
        app: String,
        /// The role's short name or its id
        role: String,
        #[command(flatten)]
        version: ItsVersion,
    },
}

#[derive(Subcommand)]
pub enum OfferCommand {
    /// Offer to open an app to another organization. Nothing comes of it until that one accepts.
    Make {
        /// The app's short name or its id
        app: String,
        /// The other organization's id. "hallkeep organization show" tells it to someone there
        #[arg(long, value_name = "ID")]
        to: String,
        #[command(flatten)]
        once: Once,
    },
    /// List what others offer to this organization.
    List,
    /// Accept an offer, which opens the app to this organization.
    Accept {
        /// Its id, from "hallkeep offer list"
        id: String,
    },
    /// Say no to an offer. The other offers of that organization are refused with it, and it can make
    /// none for a day, so accept first what you want of it.
    Refuse {
        /// Its id, from "hallkeep offer list"
        id: String,
    },
}

#[derive(Args)]
pub struct ItsVersion {
    /// Do it only when it is still at this version
    #[arg(long, value_name = "NUMBER")]
    pub if_version: Option<i64>,
}

impl<M: Args> Organization<M> {
    pub(crate) fn place(&self) -> &Place {
        match self {
            Self::Settings { place, .. }
            | Self::Rules { place, .. }
            | Self::AppRole { place, .. }
            | Self::Offer { place, .. } => place,
        }
    }
}

pub async fn run<M: Args>(server: &Server, command: &Organization<M>) -> Done {
    match command {
        Organization::Settings { command, .. } => settings(server, command).await,
        Organization::Rules { command, .. } => rules(server, command).await,
        Organization::AppRole { command, .. } => app_role(server, command).await,
        Organization::Offer { command, .. } => offer(server, command).await,
    }
}

/// What was given, as the body of a change. Nothing at all is a mistake, and is told as one.
pub(crate) fn some_of<const N: usize>(
    given: [(&str, Option<Value>); N],
    such_as: &str,
) -> Result<Value, Problem> {
    let given = given.into_iter();
    let body: Map<_, _> = given
        .filter_map(|(name, value)| Some((name.to_owned(), value?)))
        .collect();
    if body.is_empty() {
        return Err(Problem::usage(
            "nothing_to_change",
            "Nothing was said to change.",
            format!(
                "Give at least one, such as {such_as}. The same command with --help lists them."
            ),
        ));
    }
    Ok(Value::Object(body))
}

pub(crate) fn given(text: &Option<String>) -> Option<Value> {
    text.as_ref().map(|text| json!(text))
}

async fn settings<M: Args>(server: &Server, command: &SettingsCommand<M>) -> Done {
    let ask = match command {
        // The program makes one before it asks any server, so for this one there is only what it shows.
        SettingsCommand::Create(_) | SettingsCommand::Show => Ask::get(&[]),
        SettingsCommand::Change {
            name,
            title,
            audit_kept_days,
            version,
        } => {
            let days = audit_kept_days.map(|days| json!(days));
            let body = [
                ("name", given(name)),
                ("title", given(title)),
                ("audit_kept_days", days),
            ];
            Ask::patch(&[], some_of(body, "--title")?).if_version(version.if_version)
        }
    };
    Ok(Said::new(server.ask(ask).await?, |organization| {
        let about = pairs(&[
            ("Name", text(organization, "/name")),
            ("Id", text(organization, "/id")),
            ("Version", text(organization, "/version")),
            (
                "Audit log kept",
                format!("{} days", text(organization, "/audit_kept_days")),
            ),
            (
                "Agents ask first",
                if flag(organization, "/agents_need_approval") {
                    "yes, for what is risky"
                } else {
                    "no"
                }
                .to_owned(),
            ),
        ]);
        format!("{}\n{about}", text(organization, "/title"))
    }))
}

async fn rules(server: &Server, command: &RulesCommand) -> Done {
    let ask = match command {
        RulesCommand::Show => Ask::get(&["rules"]),
        RulesCommand::Change {
            methods,
            second_step,
            idle_minutes,
            longest_hours,
            version,
        } => {
            let body = [
                ("methods", (!methods.is_empty()).then(|| json!(methods))),
                ("second_step", second_step.map(|step| json!(step))),
                ("idle_minutes", idle_minutes.map(|time| json!(time))),
                ("longest_hours", longest_hours.map(|time| json!(time))),
            ];
            Ask::patch(&["rules"], some_of(body, "--method passkey")?)
                .if_version(version.if_version)
        }
    };
    Ok(Said::new(server.ask(ask).await?, |rules| {
        let step = if flag(rules, "/second_step") {
            "yes, and a passkey is one by itself"
        } else {
            "no"
        };
        let about = pairs(&[
            ("Sign in with", joined(rules, "/methods", "nothing")),
            ("Second step", step.to_owned()),
            (
                "Again when idle for",
                format!("{} minutes", text(rules, "/idle_minutes")),
            ),
            (
                "Again after",
                format!("{} hours", text(rules, "/longest_hours")),
            ),
            ("Version", text(rules, "/version")),
        ]);
        format!("The sign-in rules:\n{about}{}", notes(rules))
    }))
}

async fn app_role(server: &Server, command: &AppRoleCommand) -> Done {
    match command {
        AppRoleCommand::List { app } => {
            let app = named(app)?;
            let roles = || Ask::get(&["apps", app, "roles"]);
            Ok(Said::new(server.list(roles, ALL).await?, |roles| {
                let rows: Vec<_> = items(roles, "/items")
                    .iter()
                    .map(|role| ["/name", "/title", "/grants", "/id"].map(|at| text(role, at)))
                    .collect();
                if rows.is_empty() {
                    return format!(
                        "The app has no roles here. Add one with \"hallkeep app-role add {app} NAME\"."
                    );
                }
                table(["NAME", "TITLE", "ACCESS GIVEN", "ID"], rows)
            }))
        }
        AppRoleCommand::Add {
            app,
            name,
            title,
            once,
        } => {
            let app = named(app)?;
            let body = some_of([("name", Some(json!(name))), ("title", given(title))], "")?;
            let ask = Ask::post(&["apps", app, "roles"], body);
            let ask = ask.once(once.idempotency_key.as_deref());
            Ok(Said::new(server.ask(ask).await?, |role| {
                let name = text(role, "/name");
                format!(
                    "The role {name} is there. Give access with it: \"hallkeep access grant --app {app} --role {name} --group GROUP\".{}",
                    notes(role)
                )
            }))
        }
        AppRoleCommand::Change {
            app,
            role,
            name,
            title,
            version,
        } => {
            let body = some_of([("name", given(name)), ("title", given(title))], "--title")?;
            let path = ["apps", named(app)?, "roles", named(role)?];
            let ask = Ask::patch(&path, body).if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, |role| {
                let about = ["/name", "/title", "/version"].map(|at| text(role, at));
                let [name, title, version] = about;
                format!(
                    "The role is {name} now, with the title {title}, at version {version}.{}",
                    notes(role)
                )
            }))
        }
        AppRoleCommand::Remove { app, role, version } => {
            let path = ["apps", named(app)?, "roles", named(role)?];
            let ask = Ask::delete(&path).if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, |role| {
                format!(
                    "The role {} was removed, and the access that was given with it: {} given here. Whoever had the app through that alone has lost it.",
                    text(role, "/name"),
                    text(role, "/grants")
                )
            }))
        }
    }
}

async fn offer(server: &Server, command: &OfferCommand) -> Done {
    match command {
        OfferCommand::Make { app, to, once } => {
            let ask = Ask::post(&["apps", named(app)?, "offers"], json!({ "to": to }));
            let ask = ask.once(once.idempotency_key.as_deref());
            Ok(Said::new(server.ask(ask).await?, |offer| {
                format!(
                    "{} is offered. It is open to them once an admin there runs \"hallkeep offer accept {}\".",
                    text(offer, "/app/title"),
                    text(offer, "/id")
                )
            }))
        }
        OfferCommand::List => {
            let offers = server.list(|| Ask::get(&["offers"]), ALL).await?;
            Ok(Said::new(offers, |offers| {
                let rows: Vec<_> = items(offers, "/items")
                    .iter()
                    .map(|offer| {
                        [
                            text(offer, "/app/title"),
                            text(offer, "/from"),
                            time(offer, "/created_at"),
                            text(offer, "/id"),
                        ]
                    })
                    .collect();
                if rows.is_empty() {
                    return "Nothing is offered to this organization.".to_owned();
                }
                table(["APP", "FROM", "SINCE", "ID"], rows)
            }))
        }
        OfferCommand::Accept { id } => {
            let ask = Ask::post(&["offers", named(id)?, "accept"], json!({}));
            Ok(Said::new(server.ask(ask).await?, |app| {
                format!(
                    "{} is open to this organization now, as {name}. Nobody can open it yet: let a group in with \"hallkeep access grant --app {name} --group GROUP\".",
                    text(app, "/title"),
                    name = text(app, "/name")
                )
            }))
        }
        OfferCommand::Refuse { id } => {
            let ask = Ask::delete(&["offers", named(id)?]);
            Ok(Said::new(server.ask(ask).await?, |offer| {
                format!("The offer of {} was refused.", text(offer, "/app/title"))
            }))
        }
    }
}

/// The organizations that an app is open to.
pub(crate) async fn opened_to(server: &Server, app: &str) -> Done {
    let app = named(app)?;
    let served = || Ask::get(&["apps", app, "organizations"]);
    Ok(Said::new(server.list(served, ALL).await?, |served| {
        let rows: Vec<_> = items(served, "/items")
            .iter()
            .map(|one| {
                let state = if flag(one, "/open") {
                    "open"
                } else {
                    "offered"
                };
                let title = Some(text(one, "/title")).filter(|title| !title.is_empty());
                [
                    title.unwrap_or_else(|| "not told before it accepts".to_owned()),
                    state.to_owned(),
                    time(one, "/since"),
                    text(one, "/id"),
                ]
            })
            .collect();
        if rows.is_empty() {
            return "The app is open to no organization, not even its own.".to_owned();
        }
        table(["ORGANIZATION", "IS", "SINCE", "ID"], rows)
    }))
}

pub(crate) async fn close(server: &Server, app: &str, to: &str) -> Done {
    let ask = Ask::delete(&["apps", named(app)?, "organizations", named(to)?]);
    Ok(Said::new(server.ask(ask).await?, |served| {
        if flag(served, "/open") {
            format!(
                "The app is closed to {}. The access that was given there is gone.",
                text(served, "/title")
            )
        } else {
            "The offer was taken back.".to_owned()
        }
    }))
}

pub(crate) async fn from_others(server: &Server) -> Done {
    let apps = server.list(|| Ask::get(&["apps-from-others"]), ALL).await?;
    Ok(Said::new(apps, |apps| {
        let rows: Vec<_> = items(apps, "/items")
            .iter()
            .map(|app| {
                let state = if flag(app, "/enabled") { "on" } else { "off" };
                [
                    text(app, "/name"),
                    text(app, "/title"),
                    text(app, "/from"),
                    state.to_owned(),
                    text(app, "/id"),
                ]
            })
            .collect();
        if rows.is_empty() {
            return "No app of another organization is open to this one.".to_owned();
        }
        table(["NAME", "TITLE", "FROM", "IS", "ID"], rows)
    }))
}

pub(crate) async fn give_up(server: &Server, id: &str) -> Done {
    let ask = Ask::delete(&["apps-from-others", named(id)?]);
    Ok(Said::new(server.ask(ask).await?, |app| {
        format!(
            "{} is closed to this organization. The access that was given to it here is gone.",
            text(app, "/title")
        )
    }))
}

/// What the decision says of each person for an app, or of each app for a person: `of` is where its
/// name is.
pub(crate) fn openings(list: &Value, heading: &'static str, of: &str) -> String {
    let rows: Vec<_> = items(list, "/items")
        .iter()
        .map(|one| {
            let opens = flag(one, "/opens");
            // Access is given once for each role, and the roles have a column of their own.
            let mut through: Vec<String> = Vec::new();
            for access in items(one, "/access") {
                let group = text(access, "/group/name");
                let by = if group.is_empty() {
                    "given to them".to_owned()
                } else {
                    format!("group {group}")
                };
                if !through.contains(&by) {
                    through.push(by);
                }
            }
            [
                text(one, of),
                if opens { "yes" } else { "no" }.to_owned(),
                joined(one, "/roles", ""),
                through.join(", "),
                text(one, "/reason/detail"),
            ]
        })
        .collect();
    if rows.is_empty() {
        return "Nothing fits.".to_owned();
    }
    table([heading, "OPENS", "ROLES", "THROUGH", "WHY NOT"], rows)
}
