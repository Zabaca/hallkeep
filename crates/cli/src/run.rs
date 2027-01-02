//! What each command asks of the server, and what it says of the answer.

use std::io::Write;
use std::path::Path;

use clap::Args;
use serde_json::{Map, Value, json};

use crate::approvals::Approvals;
use crate::commands::{
    AccessCommand, AccessToRemove, AppCommand, AppToChange, AuditFilter, Command, GroupCommand,
    KeyCommand, KeyToCreate, PersonCommand, ProfileCommand,
};
use crate::place::Place;
use crate::problem::{Exit, Problem, with_commands};
use crate::profiles::{Profile, Profiles};
use crate::server::{Ask, Server};
use crate::shown::{called, clean, flag, items, joined, pairs, quoted, table, text, time};
use crate::templates::in_the_app as in_the_app_of;
use crate::{
    approvals, asking, config_files, customers, explain, front_check, import, look, mcp,
    organization, outside, people, provisioning, saml, sign_up,
};

pub(crate) const ALL: usize = usize::MAX;

/// What a command says when it went well: the answer for programs, and the words for people.
pub struct Said {
    answer: Value,
    words: String,
}

impl Said {
    pub fn new(answer: Value, words: impl FnOnce(&Value) -> String) -> Self {
        Self {
            words: words(&answer),
            answer,
        }
    }
}

pub type Done = Result<Said, Problem>;

/// Does what was typed, and gives what to print. `variable` reads the environment.
pub async fn run<M: Args>(
    command: &Command<M>,
    variable: &dyn Fn(&str) -> Option<String>,
) -> Result<String, Problem> {
    let place = command.place();
    let profiles = Profiles::of(variable);
    let said = if let Command::Profile { command, .. } = command {
        profile(place, command, variable, &profiles).await?
    } else if let Command::ConfigFiles(command) = command {
        config_files::run(command, variable, &profiles).await?
    } else if let Command::Import(command) = command {
        import::run(command, variable, &profiles).await?
    } else if let Command::Approvals(Approvals::Mcp { .. }) = command {
        let server = Server::meet(&place.find(variable, &profiles)?).await?;
        return mcp::run(server).await.map(|()| String::new());
    } else {
        let server = Server::meet(&place.find(variable, &profiles)?).await?;
        let mut said = ask(&server, command).await;
        if let Some(warning) = server.warning() {
            match &mut said {
                Ok(Said {
                    answer: Value::Object(answer),
                    ..
                }) if place.json => {
                    answer.insert("warning".to_owned(), warning.into());
                }
                // For a program there is one object in either place, and the problem has it already.
                Err(_) if place.json => {}
                _ => {
                    let _ = writeln!(std::io::stderr(), "hallkeep: {warning}");
                }
            }
        }
        said?
    };
    Ok(if place.json {
        format!("{:#}", said.answer)
    } else {
        said.words
    })
}

async fn ask<M: Args>(server: &Server, command: &Command<M>) -> Done {
    match command {
        // The last three are handled by `run`, and may have no server to ask.
        Command::Whoami { .. }
        | Command::Profile { .. }
        | Command::ConfigFiles(_)
        | Command::Import(_) => Ok(Said::new(server.me.clone(), whoami)),
        Command::App { command, .. } => app(server, command).await,
        Command::Access { command, .. } => access(server, command).await,
        Command::Group { command, .. } => group(server, command).await,
        Command::Person { command, .. } => person(server, command).await,
        Command::Key { command, .. } => key(server, command).await,
        Command::Audit { filter, .. } => audit(server, filter).await,
        Command::People(command) => people::run(server, command).await,
        Command::Organization(command) => organization::run(server, command).await,
        Command::FrontCheck(command) => front_check::run(server, command).await,
        Command::Look(command) => look::run(server, command).await,
        Command::Saml(command) => saml::run(server, command).await,
        Command::Outside(command) => outside::run(server, command).await,
        Command::Provisioning(command) => provisioning::run(server, command).await,
        Command::Approvals(command) => approvals::run(server, command).await,
        Command::Asking(command) => asking::run(server, command).await,
        Command::Explain(command) => explain::run(server, command).await,
    }
}

/// A part of an address. Whatever is no id and no short name is told so here, for in an address it
/// could mean another one.
pub(crate) fn named(sent: &str) -> Result<&str, Problem> {
    let sent = sent.trim();
    let whole = !sent.is_empty()
        && sent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if whole {
        return Ok(sent);
    }
    let fix = if sent.starts_with("hk_") {
        // Not repeated: it is a secret.
        "This is a secret, and what is asked for is an id. \"hallkeep key list\" shows the ids of keys."
    } else {
        "Give one of the two, as the list of them shows it. A title is not a name."
    };
    Err(Problem::new(
        Exit::Refused,
        "value_wrong",
        "What was given is neither an id nor a short name.",
        fix,
    ))
}

fn whoami(me: &Value) -> String {
    let mut said = format!(
        "{} is an agent of {} with the role {}.\nIt may: {}.\nThe organization's id is {}.",
        text(me, "/caller_name"),
        text(me, "/title"),
        text(me, "/role"),
        joined(me, "/permissions", "nothing"),
        text(me, "/id"),
    );
    said.push_str(&notes(me));
    said
}

fn takes_known(login: &str, fingerprint: &str) -> String {
    format!(
        "Take it away with \"hallkeep outside-login remove-certificate {login} {fingerprint} --because key-may-be-known\"."
    )
}

/// What the server adds to an answer. For some there are better words here, where commands are what
/// someone types.
pub(crate) fn notes(answer: &Value) -> String {
    let name = text(answer, "/name");
    let mut said = String::new();
    for note in items(answer, "/notes") {
        let fix = match text(note, "/code").as_str() {
            "nobody_has_access" => format!(
                "Let a group in with \"hallkeep access grant --app {name} --group GROUP\", or one person with \"--person ADDRESS\"."
            ),
            "secret_not_shown" if answer.get("oidc").is_some() => format!(
                "If it is lost, make another with \"hallkeep app new-secret {name}\". The one before then stops working."
            ),
            "not_tried" if answer.get("try_address").is_some() => format!(
                "An owner or an admin opens {} in their browser, and goes there and back with an account of their own. An agent cannot.",
                text(answer, "/try_address")
            ),
            "no_redirect_address" => format!(
                "Put a front check before it with \"hallkeep front-check add {name} --host HOST\". If the app signs people in by itself, give where it takes them back with \"hallkeep app change {name} --redirect ADDRESS\"."
            ),
            "app_is_off" => {
                format!("Turn it on again with \"hallkeep app change {name} --enabled true\".")
            }
            "server_missing" => format!(
                "Give them with \"hallkeep outside-login set {0} --metadata-file FILE\", or --issuer and --sign-in-address with \"set\" and the certificate with \"hallkeep outside-login add-certificate {0} FILE\".",
                text(answer, "/id")
            ),
            "certificate_not_used" => format!(
                "Compare it with what the other server shows. Once \"hallkeep outside-login show {0}\" says that somebody came in by it, take the one from before away with \"hallkeep outside-login remove-certificate {0} FINGERPRINT --because replaced\".",
                text(answer, "/id")
            ),
            "certificate_ends" => format!(
                "Get the new one from whoever looks after that server, and add it with \"hallkeep outside-login add-certificate {} FILE\".",
                text(answer, "/id")
            ),
            "same_key" => format!(
                "That is usual when a server makes its certificate anew. When somebody else may have the key, \"hallkeep outside-login remove-certificate {} FINGERPRINT --because key-may-be-known\" takes both.",
                text(answer, "/id")
            ),
            "key_at_others" if answer.get("key_still_at").is_some() => {
                let there = items(answer, "/key_still_at").iter();
                let there = there.map(|one| takes_known(&text(one, "/id"), &text(one, "/certificates/0")));
                there.collect::<Vec<_>>().join(" ")
            }
            "known_key_here" => {
                let all = items(answer, "/saml/certificates").iter();
                let known: Vec<_> = all.filter(|one| one["key_may_be_known"] == true).collect();
                // One of each key is enough, since the others with it go too.
                let goes_before = |at: usize, one: &Value| {
                    let same = items(one, "/same_key_as");
                    known.iter().take(at).any(|other| same.contains(&other["fingerprint"]))
                };
                let each = known.iter().enumerate().filter(|(at, one)| !goes_before(*at, one));
                let each = each.map(|(_, one)| takes_known(&text(answer, "/id"), &text(one, "/fingerprint")));
                format!("{} Where no other one stays and the login is on, add the server's new one first, or turn the login off.", each.collect::<Vec<_>>().join(" "))
            }
            "key_was_known" => format!(
                "Look at whom it let in with \"hallkeep outside-login let-in {}\". Whoever had the key may have come in as any of them, so end their sessions in the apps themselves.",
                text(answer, "/id")
            ),
            "link_not_shown" => format!(
                "If it is lost, make a new one with \"hallkeep invitation send-again {}\".",
                text(answer, "/id")
            ),
            "link_not_handed" => format!(
                "Ask for the link with \"hallkeep invitation send-again {} --hand-me-the-link\", which waits until a person allows it, and pass it on then. With a mail server it goes out by itself.",
                text(answer, "/id")
            ),
            "app_provisioning_stopped" => format!(
                "{} \"hallkeep provisioning change {} --new-token --address ADDRESS\" gives it another token, at the address that is kept or at another one.",
                with_commands(&text(note, "/fix")),
                text(answer, "/app/name")
            ),
            "link_is_sent" => format!(
                "\"hallkeep invitation show {}\" says whether the mail server took it.",
                text(answer, "/id")
            ),
            "not_audited" => {
                "If that server can do OpenID Connect, use \"hallkeep outside-login add open-id\" instead."
                    .to_owned()
            }
            "is_off" if text(answer, "/kind") == "saml" && answer.get("version").is_some() => {
                format!(
                    "An owner tries it, reads above who set each certificate and the address where people sign in, and turns it on with \"hallkeep outside-login turn-on {} --if-version {}\".",
                    text(answer, "/id"),
                    answer["version"]
                )
            }
            // Turning one on is tied to what was read, so the command says the version of this answer.
            "is_off" if answer.get("version").is_some() => format!(
                "Once somebody has tried it, an owner turns it on with \"hallkeep outside-login turn-on {} --if-version {}\".",
                text(answer, "/id"),
                answer["version"]
            ),
            _ => with_commands(&text(note, "/fix")),
        };
        said.push_str(&format!("\n\n{}\n  {fix}", text(note, "/detail")));
    }
    said
}

async fn app(server: &Server, command: &AppCommand) -> Done {
    match command {
        AppCommand::Add {
            name,
            template,
            blanks,
            title,
            redirects,
            logouts,
            public,
            no_pkce,
            groups_in_id_token,
            profile_in_id_token,
            launch_address,
            offline_access,
            outlasts_sign_out,
            tell_sign_out_address,
            needs_full_name,
            once,
        } => {
            // Only what was given is sent, so that a template can stand for the rest.
            let mut oidc = Map::new();
            for (name, on) in [
                ("public", public),
                ("groups_in_id_token", groups_in_id_token),
                ("profile_in_id_token", profile_in_id_token),
                ("offline_access", offline_access),
                ("outlasts_sign_out", outlasts_sign_out),
            ] {
                if *on {
                    oidc.insert(name.to_owned(), json!(true));
                }
            }
            if *no_pkce {
                oidc.insert("pkce_required".to_owned(), json!(false));
            }
            for (name, list) in [
                ("redirect_addresses", redirects),
                ("logout_addresses", logouts),
            ] {
                if !list.is_empty() {
                    oidc.insert(name.to_owned(), json!(list));
                }
            }
            if let Some(address) = tell_sign_out_address {
                oidc.insert("tell_sign_out_address".to_owned(), json!(address));
            }
            // A template says which way the app is connected, so none is named that nothing was given of.
            let mut body = Map::new();
            if template.is_none() || !oidc.is_empty() {
                body.insert("oidc".to_owned(), Value::Object(oidc));
            }
            for (field, given) in [
                ("name", name),
                ("template", template),
                ("title", title),
                ("launch_address", launch_address),
            ] {
                if let Some(given) = given {
                    body.insert(field.to_owned(), json!(given));
                }
            }
            if *needs_full_name {
                body.insert("needs_full_name".to_owned(), json!(true));
            }
            if !blanks.is_empty() {
                body.insert("blanks".to_owned(), filled_in(blanks)?);
            }
            let ask = Ask::post(&["apps"], Value::Object(body));
            let app = server
                .ask(ask.once(once.idempotency_key.as_deref()))
                .await?;
            Ok(Said::new(app, |app| {
                let is_there = format!(
                    "The app {} is there, as {}.",
                    text(app, "/title"),
                    text(app, "/name")
                );
                if app.get("in_the_app").is_some() {
                    return in_the_app(app, &is_there);
                }
                let begins = format!("{is_there} Its own settings page asks for some of these:");
                in_full(app, &begins)
            }))
        }
        AppCommand::Templates { name: None } => {
            let templates = server.ask(Ask::get(&["templates"])).await?;
            Ok(Said::new(templates, templates_shown))
        }
        AppCommand::Templates { name: Some(name) } => {
            let mut template = server.ask(Ask::get(&["templates", named(name)?])).await?;
            if text(&template, "/connects_with") == "oidc"
                && let Some(told) = in_the_app_of(&text(&template, "/name"))
                && let Some(template) = template.as_object_mut()
            {
                template.insert("in_the_app".to_owned(), told);
            }
            Ok(Said::new(template, template_shown))
        }
        AppCommand::List => {
            let apps = server.list(|| Ask::get(&["apps"]), ALL).await?;
            Ok(Said::new(apps, apps_shown))
        }
        AppCommand::Show { app } => {
            let app = server.ask(Ask::get(&["apps", named(app)?])).await?;
            Ok(Said::new(app, app_shown))
        }
        AppCommand::Change(change) => {
            let ask = Ask::patch(&["apps", named(&change.app)?], changes(change)?);
            let ask = ask.if_version(change.version.if_version);
            Ok(Said::new(server.ask(ask).await?, app_shown))
        }
        AppCommand::NewSecret {
            app,
            without_ids,
            version,
        } => {
            let ask = Ask::post(&["apps", named(app)?, "secret"], json!({}));
            let ask = ask.with("without_ids", without_ids.then_some("true"));
            let ask = ask.if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, |app| {
                let begins = format!(
                    "The app {} has a new secret, and the one before has stopped working. Nobody can sign in to it until it has this one:",
                    text(app, "/title")
                );
                in_full(app, &begins)
            }))
        }
        AppCommand::SignUp {
            app,
            owner,
            only,
            all_domains,
            own,
            keeps_apart,
            one_for_all,
            wait,
            no_wait,
            off,
        } => {
            let to = sign_up::To {
                owner: owner.as_deref(),
                domains: (*all_domains || !only.is_empty()).then_some(only),
                waits: (*wait || *no_wait).then_some(*wait),
                own: (*own || *one_for_all).then_some(*own),
                keeps_apart: *keeps_apart,
            };
            sign_up::set(server, app, &to, *off).await
        }
        AppCommand::OpenedTo { app } => organization::opened_to(server, app).await,
        AppCommand::Close { app, to } => organization::close(server, app, to).await,
        AppCommand::Customers { command } => customers::run(server, command).await,
        AppCommand::FromOthers => organization::from_others(server).await,
        AppCommand::GiveUp { id } => organization::give_up(server, id).await,
        AppCommand::Remove {
            app,
            for_good,
            version,
        } => {
            let app = named(app)?;
            // The server stops when something of another kind goes too, also when it came right after this look.
            let was = if *for_good {
                server.ask(Ask::get(&["apps", app])).await?
            } else {
                Value::Null
            };
            let known = kinds(&was);
            let ask = Ask::delete(&["apps", app]).if_version(version.if_version);
            let removed = server.ask(ask.with("for_good", Some(known))).await;
            let removed = removed.map_err(|problem| problem.for_good(*for_good))?;
            // The answer to a removal does not say what went. Nothing of a kind that this look did not see
            // can have gone, or the server would have stopped.
            Ok(Said::new(removed, |app| {
                let by_saml = app.get("saml").is_some_and(|saml| !saml.is_null());
                format!(
                    "The app {} was removed. Nobody can sign in to it any more. All access to it is gone too: {} given.{}{}",
                    text(app, "/title"),
                    text(app, "/grants"),
                    gone_for_good(&was),
                    if by_saml {
                        " It uses SAML, so it is told nothing: whoever is in it stays in until it ends that itself."
                    } else {
                        ""
                    }
                )
            }))
        }
    }
}

/// What went with an app that nobody can make again, also not by adding the app again, as the app was just
/// before. Something can have come after whoever typed --for-good last looked.
fn gone_for_good(app: &Value) -> String {
    let much = |at: &str| app.pointer(at).and_then(Value::as_u64).unwrap_or(0);
    let mut said = String::new();
    let ids = much("/for_good/ids");
    if ids > 0 {
        let people = if ids == 1 {
            "1 person"
        } else {
            &format!("{ids} people")
        };
        said.push_str(&format!(
            " Gone for good: the ids of their own by which it knew {people}. Added again, it may take them for somebody new."
        ));
    }
    if flag(app, "/for_good/saml") {
        said.push_str(
            " Gone for good: what was set up in it for SAML, its addresses and its certificates.",
        );
    }
    let accounts = much("/for_good/accounts");
    if accounts > 0 {
        let have = match accounts {
            1 => "1 person has".to_owned(),
            many => format!("{many} people have"),
        };
        said.push_str(&format!(
            " Gone for good: what was known of the accounts that {have} or may have in it. Hallkeep closes none of them now."
        ));
    }
    said
}

/// The kinds of what goes for good with an app, as the server names them.
fn kinds(app: &Value) -> String {
    let goes = app.get("for_good").and_then(Value::as_object);
    let goes = goes.into_iter().flatten();
    let goes = goes.filter(|(_, much)| **much != json!(false) && **much != json!(0));
    goes.map(|(kind, _)| kind.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

fn changes(change: &AppToChange) -> Result<Value, Problem> {
    let mut oidc = Map::new();
    let mut body = Map::new();
    // Nothing at all is how a flag says that an address is to go.
    let or_none = |given: &Option<String>| {
        let given = given.as_deref().map(str::trim);
        given.map(|given| (!given.is_empty()).then_some(given).into())
    };
    for (name, value) in [
        ("name", change.name.as_ref().map(|name| json!(name))),
        ("title", change.title.as_ref().map(|title| json!(title))),
        ("enabled", change.enabled.map(|enabled| json!(enabled))),
        ("needs_full_name", change.needs_full_name.map(Value::Bool)),
        ("launch_address", or_none(&change.launch_address)),
    ] {
        body.extend(value.map(|value| (name.to_owned(), value)));
    }
    let some = |addresses: &Vec<String>| (!addresses.is_empty()).then(|| json!(addresses));
    for (name, value) in [
        ("redirect_addresses", some(&change.redirects)),
        ("logout_addresses", some(&change.logouts)),
        ("pkce_required", change.pkce.map(|pkce| json!(pkce))),
        (
            "groups_in_id_token",
            change.groups_in_id_token.map(|groups| json!(groups)),
        ),
        (
            "profile_in_id_token",
            change.profile_in_id_token.map(Value::Bool),
        ),
        ("offline_access", change.offline_access.map(Value::Bool)),
        (
            "outlasts_sign_out",
            change.outlasts_sign_out.map(Value::Bool),
        ),
        (
            "tell_sign_out_address",
            or_none(&change.tell_sign_out_address),
        ),
    ] {
        oidc.extend(value.map(|value| (name.to_owned(), value)));
    }
    if !oidc.is_empty() {
        body.insert("oidc".to_owned(), Value::Object(oidc));
    }
    if body.is_empty() {
        return Err(Problem::usage(
            "nothing_to_change",
            "Nothing was said to change.",
            "Give at least one, such as --title. \"hallkeep app change --help\" lists them.",
        ));
    }
    Ok(Value::Object(body))
}

fn apps_shown(apps: &Value) -> String {
    let rows: Vec<_> = items(apps, "/items")
        .iter()
        .map(|app| {
            let state = if flag(app, "/enabled") { "on" } else { "off" };
            let grants = match text(app, "/grants").as_str() {
                "0" => "nobody".to_owned(),
                grants => format!("{grants} given"),
            };
            [
                text(app, "/name"),
                text(app, "/title"),
                state.to_owned(),
                grants,
                sign_ins(app),
                text(app, "/id"),
            ]
        })
        .collect();
    if rows.is_empty() {
        return "There are no apps yet. Add one with \"hallkeep app add\".".to_owned();
    }
    table(["NAME", "TITLE", "IS", "ACCESS", "SIGNING IN", "ID"], rows)
}

/// Whether an app gets people in, in a few words. An older server does not say.
fn sign_ins(app: &Value) -> String {
    match text(app, "/sign_ins/state").as_str() {
        "never_tried" => "never tried".to_owned(),
        "works" => match time(app, "/sign_ins/last_at") {
            at if at.is_empty() => "works".to_owned(),
            at => format!("works, last {at}"),
        },
        "stopped" if flag(app, "/sign_ins/ever_worked") => {
            format!("stopped, since {}", time(app, "/sign_ins/stopped_since"))
        }
        "stopped" => format!(
            "nobody got in yet, tried since {}",
            time(app, "/sign_ins/stopped_since")
        ),
        "not_known" => match text(app, "/sign_ins/why").as_str() {
            "changed" => format!("not known, changed {}", time(app, "/sign_ins/why_since")),
            "unfinished" => format!(
                "not known, the last {} were not finished",
                text(app, "/sign_ins/unfinished")
            ),
            _ => "not known".to_owned(),
        },
        _ => String::new(),
    }
}

/// The same in whole sentences, with what explains it.
fn signing_in(app: &Value) -> String {
    let since = || time(app, "/sign_ins/why_since");
    let stands = match text(app, "/sign_ins/why").as_str() {
        "changed" => format!(
            "nobody of this organization has got in since it was changed on {}",
            since()
        ),
        "long_ago" => {
            "not known any more, the last sign-in that is known is too long ago".to_owned()
        }
        "unfinished" => format!(
            "it is not known whether it still works: the last {} sign-ins were begun and not finished, since {}",
            text(app, "/sign_ins/unfinished"),
            since()
        ),
        _ => sign_ins(app),
    };
    let reference = text(app, "/sign_ins/reference");
    if reference.is_empty() {
        return stands;
    }
    let explain = format!("hallkeep explain {reference}");
    let is_its_own =
        text(app, "/sign_ins/state") == "stopped" || text(app, "/sign_ins/why") == "unfinished";
    if is_its_own {
        format!("{stands} ({explain})")
    } else {
        format!("{stands}. Something in its name went wrong since ({explain})")
    }
}

pub(crate) fn app_shown(app: &Value) -> String {
    let yes = |at| if flag(app, at) { "yes" } else { "no" }.to_owned();
    let or_not = |at| {
        let text = text(app, at);
        if text.is_empty() {
            "nowhere".to_owned()
        } else {
            text
        }
    };
    let mut about = vec![
        ("Name", text(app, "/name")),
        ("Id", text(app, "/id")),
        ("Version", text(app, "/version")),
        ("Turned on", yes("/enabled")),
        ("Needs first and last name", yes("/needs_full_name")),
        ("Access given", text(app, "/grants")),
    ];
    let template = text(app, "/template");
    if !template.is_empty() {
        about.push(("Made from template", template));
    }
    let opens = or_not("/launch_address");
    if app.get("saml").is_some_and(|saml| !saml.is_null()) {
        // From the page with a person's apps it is opened with an answer that nobody asked for.
        let is_there = !text(app, "/launch_address").is_empty();
        let there = "where it takes answers".to_owned();
        about.push(("Opens at", if is_there { opens } else { there }));
        about.extend(by_saml(app));
        about.extend(from_file(app));
        let title = text(app, "/title");
        let about = pairs(&about);
        return format!(
            "{title}\n{about}{}{}{}",
            saml::of_app(app),
            notes(app),
            lacking_names(app)
        );
    }
    about.extend([
        ("Opens at", opens),
        ("Signing in", signing_in(app)),
        (
            "After sign-in",
            joined(app, "/oidc/redirect_addresses", "nowhere"),
        ),
        (
            "At its front check",
            Some(text(app, "/oidc/front_check_address"))
                .filter(|address| !address.is_empty())
                .unwrap_or_else(|| "it has none".to_owned()),
        ),
        (
            "After sign-out",
            joined(app, "/oidc/logout_addresses", "nowhere"),
        ),
        ("PKCE needed", yes("/oidc/pkce_required")),
        ("Groups in ID token", yes("/oidc/groups_in_id_token")),
        ("Address in ID token", yes("/oidc/profile_in_id_token")),
        ("Refresh tokens", yes("/oidc/offline_access")),
        ("They outlast sign-out", yes("/oidc/outlasts_sign_out")),
        ("Told of sign-out at", or_not("/oidc/tell_sign_out_address")),
    ]);
    about.extend(from_file(app));
    let about = pairs(&about);
    let begins = format!(
        "{}\n{about}\n\nIts own settings page asks for some of these:",
        text(app, "/title")
    );
    format!("{}{}", in_full(app, &begins), lacking_names(app))
}

/// How an app that uses SAML is connected.
pub(crate) fn by_saml(app: &Value) -> Vec<(&'static str, String)> {
    let listed = |at, shown: fn(&Value) -> String, none: &str| {
        let all: Vec<_> = items(app, at).iter().map(shown).collect();
        if all.is_empty() {
            none.to_owned()
        } else {
            all.join(", ")
        }
    };
    let told = |one: &Value| format!("{} ({})", text(one, "/name"), text(one, "/from"));
    let checks = match flag(app, "/saml/checks_requests") {
        true => "yes",
        false => "no",
    };
    let mut about = vec![
        ("Signs in with", "SAML".to_owned()),
        ("Calls itself", text(app, "/saml/id")),
        (
            "Takes answers at",
            listed("/saml/addresses", saml::address_shown, "nowhere"),
        ),
        (
            "Knows people by",
            format!(
                "{} ({})",
                text(app, "/saml/naming/from"),
                text(app, "/saml/naming/format")
            ),
        ),
    ];
    for (called, at) in [
        ("Names are within", "/saml/naming/within"),
        ("Names are meant for", "/saml/naming/meant_for"),
    ] {
        about.extend(Some((called, text(app, at))).filter(|(_, text)| !text.is_empty()));
    }
    if flag(app, "/saml/answers_anyway") {
        about.push(("Lets in", "also who does not sign in as it asks".to_owned()));
    }
    about.extend([
        ("Is told", listed("/saml/attributes", told, "nothing more")),
        ("What is signed", text(app, "/saml/signed")),
        ("Its requests are checked", checks.to_owned()),
        (
            "Its certificates",
            joined(app, "/saml/certificates", "none"),
        ),
    ]);
    about
}

/// Who here lacks a first or a last name that the app needs, with how to write them, or that this could not
/// be looked up.
fn lacking_names(said: &Value) -> String {
    if flag(said, "/lacking_names_not_looked_up") {
        return "\n\nWho lacks a first or a last name that it needs could not be looked up, so this does not say that nobody does.\nLook again with \"hallkeep app show\".".to_owned();
    }
    let total = said.pointer("/lacking_names/total").and_then(Value::as_u64);
    let Some(total) = total else {
        return String::new();
    };
    let named = items(said, "/lacking_names/people");
    let mut who: String = named
        .iter()
        .map(|one| format!("\n  {} ({})", quoted(one, "/name"), text(one, "/id")))
        .collect();
    let more = total.saturating_sub(u64::try_from(named.len()).unwrap_or(u64::MAX));
    if more > 0 {
        who.push_str(&format!("\n  and {more} more"));
    }
    let people = if total == 1 {
        "1 person in this organization who can open it lacks".to_owned()
    } else {
        format!("{total} people in this organization who can open it lack")
    };
    format!(
        "\n\n{people} a first or a last name, which it needs. They are let in all the same.{who}\nWrite them with \"hallkeep person change ID --given-name NAME --family-name NAME\"."
    )
}

/// What "--blank" was given, each by its name.
fn filled_in(blanks: &[String]) -> Result<Value, Problem> {
    let mut filled = Map::new();
    for blank in blanks {
        let Some((name, value)) = blank.split_once('=') else {
            return Err(Problem::usage(
                "value_wrong",
                "--blank was given without a name. Nothing was made.",
                "Give it as --blank NAME=VALUE, such as --blank app_url=https://grafana.example.com. \"hallkeep app templates\" says what each template asks for.",
            ));
        };
        if filled.insert(name.to_owned(), json!(value)).is_some() {
            return Err(Problem::usage(
                "value_wrong",
                "--blank gives one name twice. Nothing was made.",
                "Give each name once.",
            ));
        }
    }
    Ok(Value::Object(filled))
}

/// What to put where in an app that a template makes, in the words of the app.
fn in_the_app(app: &Value, begins: &str) -> String {
    let at = |name: &str| text(app, &format!("/in_the_app/{name}"));
    let mut settings = Vec::new();
    // A certificate has lines of its own, and stands after the others.
    let mut in_lines = Vec::new();
    for one in items(app, "/in_the_app/settings") {
        let field = text(one, "/field");
        let written = one.get("value").and_then(Value::as_str);
        let mut value = match written {
            Some(written) if written.trim_end().contains('\n') => {
                let lines: Vec<_> = written.lines().map(clean).collect();
                in_lines.push(format!("{field}:\n{}", lines.join("\n")));
                "(below)".to_owned()
            }
            _ => text(one, "/value"),
        };
        if value.is_empty() {
            let why = if !flag(one, "/secret") {
                "(not there yet)"
            } else if flag(app, "/oidc/public") {
                "(none: this app has no secret)"
            } else {
                "(the secret is not shown again)"
            };
            why.clone_into(&mut value);
        }
        let optional = if flag(one, "/optional") {
            "  (optional)"
        } else {
            ""
        };
        settings.push((field, format!("{value}{optional}")));
    }
    let pairs_of: Vec<_> = settings
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect();
    let address = at("where/address");
    let address = match address.is_empty() {
        true => address,
        false => format!(" ({address})"),
    };
    let mut said = format!("{begins} Put these into {}.", at("title"));
    let is_there = app.get("saml").is_some_and(|saml| !saml.is_null());
    if is_there {
        // By SAML nobody can open it yet, and an app may try a sign-in to test what it was given.
        let name = text(app, "/name");
        said.push_str(&format!(
            "\n\nGive access to whoever tries it first:\n  hallkeep access grant --app {name} --person ADDRESS"
        ));
    } else if text(app, "/connects_with") == "saml" {
        let title = at("title");
        said.push_str(&format!(
            "\n\nUntil {title} is added here, every sign-in from it is refused: test, confirm or require nothing there before. If it shows its own values only once it has these, save them and add it at once."
        ));
    }
    said.push_str(&before_you_start(app, "/in_the_app/first"));
    said.push_str(&format!(
        "\n\n{}{address}\n\n{}",
        at("where/text"),
        pairs(&pairs_of)
    ));
    for one in in_lines {
        said.push_str(&format!("\n\n{one}"));
    }
    for one in items(app, "/in_the_app/settings") {
        if !text(one, "/note").is_empty() {
            said.push_str(&format!(
                "\n\n{}: {}",
                text(one, "/field"),
                text(one, "/note")
            ));
        }
    }
    for note in items(app, "/in_the_app/notes") {
        said.push_str(&format!("\n\n{}", text(note, "")));
    }
    let then = at("once_added");
    if !then.is_empty() {
        let when = match is_there {
            true => format!("Last, in {}", at("title")),
            false => format!("Once {} is added here", at("title")),
        };
        said.push_str(&format!("\n\n{when}:\n  {then}"));
    }
    let checked = match (flag(app, "/in_the_app/tried"), at("version")) {
        (true, version) if !version.is_empty() => {
            format!("Tried with {} {version}.", at("title"))
        }
        (true, _) => "Tried.".to_owned(),
        (false, _) => "Read in its documentation, and not tried.".to_owned(),
    };
    format!("{said}\n\n{checked}{}", notes(app))
}

/// What costs money in the app, or has to be so there, is read before anything is done there.
fn before_you_start(of: &Value, at: &str) -> String {
    let all: String = items(of, at)
        .iter()
        .map(|one| format!("\n  - {}", text(one, "")))
        .collect();
    match all.is_empty() {
        true => all,
        false => format!("\n\nBefore you start:{all}"),
    }
}

/// One template, with what to do in the app before it is added.
fn template_shown(template: &Value) -> String {
    let title = text(template, "/title");
    let name = text(template, "/name");
    let why = text(template, "/cannot");
    if !why.is_empty() {
        return format!("{title} cannot be connected yet. {why}");
    }
    let mut add = format!("hallkeep app add --template {name}");
    let mut asks = Vec::new();
    for blank in items(template, "/blanks") {
        let blank_name = text(blank, "/name");
        let usual = text(blank, "/usual");
        let usual = match usual.is_empty() {
            true => {
                add.push_str(&format!(" --blank {blank_name}=..."));
                usual
            }
            false => format!(" Without it, {usual}."),
        };
        asks.push(format!(
            "  {blank_name}: {} Such as {}.{usual}",
            text(blank, "/find"),
            text(blank, "/example")
        ));
    }
    let mut said = match template.pointer("/in_the_app").filter(|one| !one.is_null()) {
        // The app can be here already, so nothing is said of that.
        Some(_) => in_the_app(template, &format!("What the template for {title} says.")),
        None => format!(
            "{title} is connected with OpenID Connect.{}{}",
            before_you_start(template, "/first"),
            notes(template)
        ),
    };
    if text(template, "/connects_with") == "oidc" {
        said.push_str(&in_braces(template));
    }
    if !asks.is_empty() {
        said.push_str(&format!("\n\nIt asks for:\n{}", asks.join("\n")));
    }
    format!(
        "{said}\n\nAdd it with \"{add}\", or in a file for \"hallkeep apply\": under [apps.NAME], {}.",
        in_a_file(template)
    )
}

/// Where somebody finds what stands in braces among the settings of an app with OpenID Connect.
fn in_braces(template: &Value) -> String {
    let settings = items(template, "/in_the_app/settings");
    if settings.is_empty() {
        return String::new();
    }
    let mut said = "\n\nIn the place of each name in braces goes what \"hallkeep app show APP\" says once the app is here, and for what it asks for, what you give.".to_owned();
    if settings.iter().any(|one| flag(one, "/secret")) {
        said.push_str(" The client secret is shown only when \"hallkeep app add\" makes the app. An app from a file has the one that the file refers to. Where it refers to none, \"hallkeep app new-secret APP\" makes one and shows it, and the one before stops working.");
    }
    said
}

/// The lines of a configuration file that name a template and what it has to be given.
fn in_a_file(template: &Value) -> String {
    let blanks: Vec<_> = items(template, "/blanks")
        .iter()
        .filter(|blank| text(blank, "/usual").is_empty())
        .map(|blank| format!("{} = \"...\"", text(blank, "/name")))
        .collect();
    let named = format!("template = \"{}\"", text(template, "/name"));
    if blanks.is_empty() {
        named
    } else {
        format!("{named} and blanks = {{ {} }}", blanks.join(", "))
    }
}

fn templates_shown(templates: &Value) -> String {
    let rows = items(templates, "/items").iter().map(|one| {
        let asks: Vec<_> = items(one, "/blanks")
            .iter()
            .map(|blank| text(blank, "/name"))
            .collect();
        let by_saml = match text(one, "/connects_with").as_str() {
            "saml" => "by SAML, ",
            _ => "",
        };
        let asks = match text(one, "/cannot") {
            why if why.is_empty() => format!("{by_saml}asks for {}", asks.join(", ")),
            why => format!("not yet: {why}"),
        };
        [text(one, "/name"), text(one, "/title"), asks]
    });
    format!(
        "{}\n\nAdd one with \"hallkeep app add --template NAME --blank NAME=VALUE\". \"hallkeep app templates NAME\" says what to do in the app first.",
        table(["NAME", "APP", "CONNECTING IT"], rows.collect())
    )
}

/// The names are those that settings pages use.
fn in_full(app: &Value, begins: &str) -> String {
    let at = |name: &str| text(app, &format!("/settings/{name}"));
    let secret = if flag(app, "/oidc/public") {
        "none, it uses PKCE".to_owned()
    } else {
        Some(at("client_secret"))
            .filter(|secret| !secret.is_empty())
            .unwrap_or_else(|| "not shown again".to_owned())
    };
    let settings = pairs(&[
        ("Issuer", at("issuer")),
        ("Client ID", at("client_id")),
        ("Client secret", secret),
        (
            "Client authentication",
            joined(app, "/settings/client_authentication", "none"),
        ),
        (
            "Scopes",
            joined(app, "/settings/scopes", "none").replace(',', ""),
        ),
        ("PKCE method", at("pkce_method")),
        ("Discovery address", at("discovery_address")),
        ("Authorization address", at("authorization_address")),
        ("Token address", at("token_address")),
        ("Userinfo address", at("userinfo_address")),
        ("Keys address", at("keys_address")),
        ("Sign-out address", at("sign_out_address")),
    ]);
    format!("{begins}\n\n{settings}{}", notes(app))
}

/// The id of a person given by id or by email address. Two people can share an address, and then it
/// does not say who is meant.
pub(crate) async fn person_id(server: &Server, sent: &str) -> Result<String, Problem> {
    person_among(server, sent, false).await
}

/// The same, and with `ended` also of someone who has left.
pub(crate) async fn person_among(
    server: &Server,
    sent: &str,
    ended: bool,
) -> Result<String, Problem> {
    let sent = sent.trim();
    if !sent.contains('@') {
        let is_id = sent.len() == 36
            && sent
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-');
        if is_id {
            return Ok(sent.to_owned());
        }
        return Err(Problem::new(
            Exit::Refused,
            "value_wrong",
            "What was given for the person is neither an email address nor an id.",
            "Give one of the two. \"hallkeep person list\" shows them.",
        ));
    }
    let ask = || {
        let ended = ended.then_some("true");
        let ask = Ask::get(&["people"]).with("address", Some(sent));
        ask.with("ended", ended)
    };
    let found = server.list(ask, ALL).await?;
    match items(&found, "/items") {
        [] => Err(Problem::new(
            Exit::NotFound,
            "person_not_found",
            "The organization has nobody with this email address.",
            "\"hallkeep person list\" shows who is there, and with --ended also who has left.",
        )),
        [one] => Ok(text(one, "/id")),
        several => {
            let several: Vec<_> = several
                .iter()
                .map(|one| format!("{} ({})", text(one, "/id"), quoted(one, "/name")))
                .collect();
            Err(Problem::new(
                Exit::Conflict,
                "person_unclear",
                "Several people have this email address, so nothing was done.",
                format!("Give the id of the one you mean: {}.", several.join(", ")),
            ))
        }
    }
}

/// An admin may not make an owner, and can change with which address and name somebody is shown.
fn owner_by_address(address: &str) -> Problem {
    let address = address.trim();
    let address = hallkeep_config::values::mail_address(address)
        .unwrap_or_else(|_| crate::shown::clean(address));
    let word = hallkeep_core::plain_or(&address, "ADDRESS");
    let beside = if word == address {
        String::new()
    } else {
        format!(" with {address} for ADDRESS")
    };
    Problem::new(
        Exit::Refused,
        "owner_by_address",
        "An owner is made by their id, because an admin can change with which address somebody is shown. Nothing was done.",
        format!(
            "Look at \"hallkeep person show {word}\"{beside}: it says who has the address now, and who changed their name or address last. If that is who you mean, give the id from there."
        ),
    )
}

async fn holder(
    server: &Server,
    group: Option<&String>,
    person: Option<&String>,
) -> Result<(Option<String>, Option<String>), Problem> {
    let person = match person {
        Some(person) => Some(person_id(server, person).await?),
        None => None,
    };
    Ok((group.cloned(), person))
}

async fn access(server: &Server, command: &AccessCommand) -> Done {
    match command {
        AccessCommand::Who {
            app,
            search,
            opens,
            ended,
        } => {
            let app = named(app)?;
            let ask = || {
                Ask::get(&["apps", app, "people"])
                    .with("search", search.as_ref())
                    .with("opens", opens.map(|opens| opens.to_string()))
                    .with("ended", ended.then_some("true"))
            };
            Ok(Said::new(server.list(ask, ALL).await?, |list| {
                organization::openings(list, "PERSON", "/person/name")
            }))
        }
        AccessCommand::What { person, opens } => {
            let person = person_id(server, person).await?;
            let ask = || {
                Ask::get(&["people", &person, "apps"])
                    .with("opens", opens.map(|opens| opens.to_string()))
            };
            Ok(Said::new(server.list(ask, ALL).await?, |list| {
                organization::openings(list, "APP", "/app/title")
            }))
        }
        AccessCommand::Grant {
            app,
            to,
            role,
            once,
        } => {
            let (group, person) = holder(server, to.group.as_ref(), to.person.as_ref()).await?;
            let mut body = json!({ "app": app });
            if let Some(body) = body.as_object_mut() {
                body.extend(group.map(|group| ("group".to_owned(), json!(group))));
                body.extend(person.map(|person| ("person".to_owned(), json!(person))));
                body.extend(role.iter().map(|role| ("role".to_owned(), json!(role))));
            }
            let ask = Ask::post(&["access"], body).once(once.idempotency_key.as_deref());
            Ok(Said::new(server.ask(ask).await?, |access| {
                let role = text(access, "/role");
                let with = if role.is_empty() {
                    String::new()
                } else {
                    format!(", with the role {role}")
                };
                format!(
                    "{} can open {} now{with}.{}",
                    whose(access, true),
                    text(access, "/app/title"),
                    lacking_names(access)
                )
            }))
        }
        AccessCommand::List {
            app,
            group,
            person,
            given_to,
        } => {
            let to = (group.as_ref(), person.as_ref());
            let list = grants(server, app.as_ref(), to, given_to.as_ref()).await?;
            Ok(Said::new(list, |list| access_shown(list, app.is_some())))
        }
        AccessCommand::Remove(remove) => {
            let id = access_id(server, remove).await?;
            let access = server.ask(Ask::delete(&["access", named(&id)?])).await?;
            Ok(Said::new(access, |access| {
                format!(
                    "{} lost this access to {}. Whoever also has it in another way keeps that: see \"hallkeep access list --app {}\". If the app uses SAML, whoever is in it stays in until it ends that itself.",
                    whose(access, true),
                    text(access, "/app/title"),
                    text(access, "/app/name")
                )
            }))
        }
    }
}

async fn grants(
    server: &Server,
    app: Option<&String>,
    (group, person): (Option<&String>, Option<&String>),
    given_to: Option<&String>,
) -> Result<Value, Problem> {
    let (group, person) = holder(server, group, person).await?;
    let ask = || {
        Ask::get(&["access"])
            .with("app", app)
            .with("group", group.as_ref())
            .with("person", person.as_ref())
            .with("given_to", given_to)
    };
    server.list(ask, ALL).await
}

async fn access_id(server: &Server, remove: &AccessToRemove) -> Result<String, Problem> {
    if let Some(id) = &remove.id {
        return Ok(id.clone());
    }
    let to = (remove.group.as_ref(), remove.person.as_ref());
    if to == (None, None) {
        return Err(Problem::usage(
            "holder_not_given",
            "Nothing says whose access to take away. Nothing was changed.",
            "Add --group with a group's short name, or --person with an email address. \"hallkeep access list\" with --app shows who has access.",
        ));
    }
    let found = grants(server, remove.app.as_ref(), to, None).await?;
    match items(&found, "/items") {
        [one, ..] => Ok(text(one, "/id")),
        [] => Err(Problem::new(
            Exit::NotFound,
            "access_not_found",
            "They were not given access to this app, so there is nothing to take away.",
            "A person can have it through a group. \"hallkeep access list\" with --app shows all that was given.",
        )),
    }
}

/// Whom access was given to.
fn whose(access: &Value, begins: bool) -> String {
    let person = quoted(access, "/person/name");
    if !person.is_empty() {
        return person;
    }
    let everyone = if begins { "Everyone" } else { "everyone" };
    format!("{everyone} in the group {}", text(access, "/group/title"))
}

fn access_shown(list: &Value, of_one_app: bool) -> String {
    let rows: Vec<_> = items(list, "/items")
        .iter()
        .map(|access| {
            let group = text(access, "/group/name");
            let to = if group.is_empty() {
                format!("person {}", text(access, "/person/name"))
            } else {
                format!("group {group}")
            };
            let is_off = access.pointer("/app_enabled") == Some(&json!(false));
            let off = if is_off { " (turned off)" } else { "" };
            [
                format!("{}{off}", text(access, "/app/name")),
                to,
                text(access, "/role"),
                time(access, "/created_at"),
                text(access, "/id"),
            ]
        })
        .collect();
    if rows.is_empty() {
        let none = "No access was given that fits.";
        return if of_one_app {
            format!("{none} Nobody gets in to an app without it.")
        } else {
            none.to_owned()
        };
    }
    table(["APP", "GIVEN TO", "ROLE", "SINCE", "ID"], rows)
}

async fn group(server: &Server, command: &GroupCommand) -> Done {
    match command {
        GroupCommand::Add {
            name,
            title,
            external_id,
            once,
        } => {
            let given = |text: &Option<String>| text.as_ref().map(|text| json!(text));
            let body = [
                ("name", Some(json!(name))),
                ("title", given(title)),
                ("external_id", given(external_id)),
            ];
            let body = organization::some_of(body, "")?;
            let ask = Ask::post(&["groups"], body).once(once.idempotency_key.as_deref());
            Ok(Said::new(server.ask(ask).await?, |group| {
                let name = text(group, "/name");
                format!(
                    "The group {} is there, as {name}. Put people in it with \"hallkeep group add-member {name} --person ADDRESS\".",
                    text(group, "/title"),
                )
            }))
        }
        GroupCommand::Change {
            group,
            name,
            title,
            external_id,
            version,
        } => {
            // Nothing at all is how a flag says that it is to go.
            let id = external_id.as_deref().map(str::trim);
            let body = [
                ("name", name.as_ref().map(|name| json!(name))),
                ("title", title.as_ref().map(|title| json!(title))),
                (
                    "external_id",
                    id.map(|id| json!((!id.is_empty()).then_some(id))),
                ),
            ];
            let body = organization::some_of(body, "--title")?;
            let ask = Ask::patch(&["groups", named(group)?], body);
            let ask = ask.if_version(version.if_version);
            Ok(Said::new(server.ask(ask).await?, |group| {
                format!("{}\n{}", text(group, "/title"), about_group(group))
            }))
        }
        GroupCommand::List => {
            let groups = server.list(|| Ask::get(&["groups"]), ALL).await?;
            Ok(Said::new(groups, |groups| {
                let rows: Vec<_> = items(groups, "/items")
                    .iter()
                    .map(|group| ["/name", "/title", "/id"].map(|at| text(group, at)))
                    .collect();
                if rows.is_empty() {
                    return "There are no groups yet. Add one with \"hallkeep group add\"."
                        .to_owned();
                }
                table(["NAME", "TITLE", "ID"], rows)
            }))
        }
        GroupCommand::Show { group } => {
            let group = named(group)?;
            let mut shown = server.ask(Ask::get(&["groups", group])).await?;
            let members = || Ask::get(&["groups", group, "members"]);
            let mut members = server.list(members, ALL).await?;
            if let Some(shown) = shown.as_object_mut() {
                let members = members.get_mut("items").map(Value::take);
                shown.insert("members".to_owned(), members.unwrap_or_default());
            }
            Ok(Said::new(shown, |group| {
                let about = about_group(group);
                let members = match items(group, "/members") {
                    [] => "Nobody is in it.".to_owned(),
                    members => people(members),
                };
                format!("{}\n{about}\n\n{members}", text(group, "/title"))
            }))
        }
        GroupCommand::Remove { group } => {
            let group = server.ask(Ask::delete(&["groups", named(group)?])).await?;
            Ok(Said::new(group, |group| {
                format!(
                    "The group {} was removed, and with it the access it had. Whoever had an app through it alone has lost it. An app with SAML is told nothing: whoever is in one stays in until it ends that itself.",
                    text(group, "/title")
                )
            }))
        }
        GroupCommand::AddMember { group, person } => {
            let person = person_id(server, person).await?;
            let path = ["groups", named(group)?, "members"];
            let ask = Ask::post(&path, json!({ "person": person }));
            Ok(Said::new(server.ask(ask).await?, in_groups))
        }
        GroupCommand::RemoveMember { group, person } => {
            let person = person_id(server, person).await?;
            let path = ["groups", named(group)?, "members", &person];
            Ok(Said::new(server.ask(Ask::delete(&path)).await?, |person| {
                format!(
                    "{} An app with SAML is told nothing: if they lost one with the group and are in it, they stay in until it ends that itself.",
                    in_groups(person)
                )
            }))
        }
    }
}

fn about_group(group: &Value) -> String {
    let mut about = vec![
        ("Name", text(group, "/name")),
        ("Id", text(group, "/id")),
        ("Version", text(group, "/version")),
    ];
    let outside = text(group, "/external_id");
    if !outside.is_empty() {
        about.push(("Outside id", outside));
    }
    about.extend(from_file(group));
    pairs(&about)
}

/// The configuration file that sets something, when one does.
fn from_file(of: &Value) -> Option<(&'static str, String)> {
    let file = text(of, "/set_by_file");
    (!file.is_empty()).then_some(("Set by the file", file))
}

pub(crate) fn group_names(person: &Value) -> String {
    let names: Vec<_> = items(person, "/groups")
        .iter()
        .map(|group| text(group, "/name"))
        .collect();
    names.join(", ")
}

fn in_groups(of: &Value) -> String {
    let (who, groups) = (called(of), group_names(of));
    if groups.is_empty() {
        format!("{who} is in no group now.")
    } else {
        format!("{who} is in these groups now: {groups}.")
    }
}

fn people(people: &[Value]) -> String {
    let rows = people
        .iter()
        .map(|person| {
            let mut roles = joined(person, "/roles", "member");
            if !text(person, "/ended_at").is_empty() {
                roles = "has left".to_owned();
            }
            let leaves = time(person, "/leaving/at");
            if !leaves.is_empty() {
                // One that is held passed, and they stayed.
                let verb = if flag(person, "/leaving/held") {
                    "was to leave"
                } else {
                    "leaves"
                };
                roles = format!("{roles}; {verb} {leaves}");
            }
            [
                text(person, "/name"),
                text(person, "/address"),
                roles,
                group_names(person),
                text(person, "/id"),
            ]
        })
        .collect();
    table(["NAME", "ADDRESS", "ROLES", "GROUPS", "ID"], rows)
}

fn with_roles(of: &Value) -> String {
    format!(
        "{} has these roles now: {}.",
        called(of),
        joined(of, "/roles", "member")
    )
}

/// What became of the keys that someone made, when they lost what those rest on.
pub(crate) fn keys_that_do_less(person: &Value) -> String {
    let keys = items(person, "/keys");
    if keys.is_empty() {
        return String::new();
    }
    let rows = keys.iter().map(|key| {
        let now = match text(key, "/role") {
            none if none.is_empty() || none == "member" => "nothing".to_owned(),
            role => role,
        };
        [text(key, "/agent/name"), now, text(key, "/id")]
    });
    format!(
        "\n\nA key does no more than whoever made it may, so these do less now. Where an agent needs more, someone who has that role makes it a new key with \"hallkeep key create\".\n\n{}",
        table(["AGENT", "DOES NOW", "ID"], rows.collect())
    )
}

async fn person(server: &Server, command: &PersonCommand) -> Done {
    match command {
        PersonCommand::List {
            address,
            group,
            ended,
        } => {
            let ask = || {
                Ask::get(&["people"])
                    .with("address", address.as_ref())
                    .with("group", group.as_ref())
                    .with("ended", ended.then_some("true"))
            };
            Ok(Said::new(
                server.list(ask, ALL).await?,
                |list| match items(list, "/items") {
                    [] => "Nobody fits.".to_owned(),
                    some => people(some),
                },
            ))
        }
        PersonCommand::GiveRole { person, role } => {
            if role.trim().eq_ignore_ascii_case("owner") && person.contains('@') {
                return Err(owner_by_address(person));
            }
            let id = person_id(server, person).await?;
            let ask = Ask::post(&["people", &id, "roles"], json!({ "role": role }));
            Ok(Said::new(server.ask(ask).await?, with_roles))
        }
        PersonCommand::TakeRole { person, role } => {
            let id = person_id(server, person).await?;
            let ask = Ask::delete(&["people", &id, "roles", named(role)?]);
            Ok(Said::new(server.ask(ask).await?, |person| {
                format!("{}{}", with_roles(person), keys_that_do_less(person))
            }))
        }
        PersonCommand::Membership(command) => crate::people::membership(server, command).await,
        PersonCommand::Show { person } => {
            let id = person_id(server, person).await?;
            let person = server.ask(Ask::get(&["people", &id])).await?;
            Ok(Said::new(person, |person| {
                let or_none = |at| {
                    let part = text(person, at);
                    if part.is_empty() {
                        "none".to_owned()
                    } else {
                        part
                    }
                };
                let mut about = vec![
                    ("First name", or_none("/given_name")),
                    ("Last name", or_none("/family_name")),
                    ("Address", text(person, "/address")),
                    ("Id", text(person, "/id")),
                    ("Roles", joined(person, "/roles", "member")),
                    ("Groups", group_names(person)),
                    ("Since", time(person, "/joined_at")),
                    ("Version", text(person, "/version")),
                ];
                let left = time(person, "/ended_at");
                if !left.is_empty() {
                    about.push(("Left", left));
                }
                let leaves = time(person, "/leaving/at");
                if !leaves.is_empty() {
                    let by = whoever(person, "/leaving/by");
                    let held = if flag(person, "/leaving/held") {
                        ". That time came and they were the only owner, so nothing was done"
                    } else {
                        ""
                    };
                    let label = if held.is_empty() {
                        "Leaves"
                    } else {
                        "Was to leave"
                    };
                    about.push((label, format!("{leaves}, set {by}{held}")));
                }
                let started = time(person, "/recovery/started_at");
                if !started.is_empty() {
                    let by = whoever(person, "/recovery/by");
                    let until = time(person, "/recovery/until");
                    about.push((
                        "Recovery",
                        format!("started {started}, {by}, its link works until {until}"),
                    ));
                }
                let changed = time(person, "/changed/at");
                if !changed.is_empty() {
                    let by = whoever(person, "/changed/by");
                    about.push(("Last changed", format!("{changed}, {by}")));
                }
                format!("{}\n{}", text(person, "/name"), pairs(&about))
            }))
        }
    }
}

async fn key<M: Args>(server: &Server, command: &KeyCommand<M>) -> Done {
    match command {
        KeyCommand::Create(new) => create_key(server, new).await,
        KeyCommand::List => {
            let keys = server.list(|| Ask::get(&["keys"]), ALL).await?;
            Ok(Said::new(keys, |keys| {
                let rows = items(keys, "/items").iter().map(|key| {
                    let used = Some(time(key, "/last_used_at"));
                    [
                        text(key, "/agent/name"),
                        text(key, "/role"),
                        does(key),
                        text(key, "/state"),
                        time(key, "/created_at"),
                        time(key, "/expires_at"),
                        used.filter(|used| !used.is_empty())
                            .unwrap_or_else(|| "never".to_owned()),
                        maker(key),
                        text(key, "/id"),
                    ]
                });
                let headings = [
                    "AGENT",
                    "ROLE",
                    "DOES",
                    "STATE",
                    "SINCE",
                    "UNTIL",
                    "LAST USED",
                    "MADE BY",
                    "ID",
                ];
                table(headings, rows.collect())
            }))
        }
        KeyCommand::Renew { id, once } => {
            let once = once.idempotency_key.as_deref();
            let ask = Ask::post(&["keys", named(id)?, "renew"], json!({}));
            Ok(Said::new(server.ask(ask.once(once)).await?, new_key))
        }
        KeyCommand::End { id } => {
            let key = server.ask(Ask::delete(&["keys", named(id)?])).await?;
            Ok(Said::new(key, |key| {
                format!(
                    "The key of the agent {} has ended, and opens nothing any more.",
                    text(key, "/agent/name")
                )
            }))
        }
    }
}

/// What a key does now, beside what its agent's role would let it.
pub(crate) fn does(key: &Value) -> String {
    let role = text(key, "/does");
    if role.is_empty() {
        return "nothing".to_owned();
    }
    let apps = items(key, "/apps");
    if key.get("apps").is_some_and(Value::is_array) {
        let names: Vec<_> = apps.iter().map(|app| text(app, "/name")).collect();
        let names = if names.is_empty() {
            "no app".to_owned()
        } else {
            names.join(", ")
        };
        return format!("{role} of {names}");
    }
    if flag(key, "/read_only") {
        return format!("{role}, reads only");
    }
    role
}

/// Who made a key.
pub(crate) fn maker(key: &Value) -> String {
    whoever(key, "/made_by")
}

/// Who did something. Whoever did it at the machine itself has no name.
pub(crate) fn whoever(of: &Value, at: &str) -> String {
    let kind = text(of, &format!("{at}/kind"));
    if kind == "operator" {
        return "at the machine".to_owned();
    }
    let at = format!("{at}/name");
    // An agent's name is no person's.
    let who = if kind == "agent" {
        text(of, &at)
    } else {
        quoted(of, &at)
    };
    format!("{kind} {who}")
}

async fn create_key<M: Args>(server: &Server, new: &KeyToCreate<M>) -> Done {
    let mut body = json!({ "agent": new.agent });
    if let Some(body) = body.as_object_mut() {
        body.extend(new.role.iter().map(|role| ("role".to_owned(), json!(role))));
        let days = new.days.iter();
        body.extend(days.map(|days| ("expires_in_days".to_owned(), json!(days))));
        if new.read_only {
            body.insert("read_only".to_owned(), json!(true));
        }
        if !new.apps.is_empty() {
            body.insert("apps".to_owned(), json!(new.apps));
        }
    }
    let once = new.once.idempotency_key.as_deref();
    let key = server.ask(Ask::post(&["keys"], body).once(once)).await?;
    Ok(Said::new(key, new_key))
}

fn new_key(key: &Value) -> String {
    let secret = text(key, "/secret");
    let key_or_not = if secret.is_empty() {
        String::new()
    } else {
        format!("\n\n  {secret}")
    };
    let narrower = if flag(key, "/read_only") {
        " It only reads.".to_owned()
    } else if key.get("apps").is_some_and(Value::is_array) {
        format!(" It acts as {}.", does(key))
    } else {
        String::new()
    };
    format!(
        "A key for the agent {}, with the role {}.{narrower} It works until {}.{key_or_not}{}",
        text(key, "/agent/name"),
        text(key, "/role"),
        time(key, "/expires_at"),
        notes(key)
    )
}

async fn audit(server: &Server, filter: &AuditFilter) -> Done {
    let asked = |path| {
        let ask = Ask::get(path);
        let about = filter.about.iter();
        about
            .fold(ask, |ask, id| ask.with("about", Some(id)))
            .with("kind", filter.kind.as_ref())
            .with("actor", filter.actor.as_ref())
            .with("reference", filter.reference.as_ref())
            .with("from", filter.from.as_ref())
            .with("until", filter.until.as_ref())
    };
    if let Some(file) = &filter.export {
        return export(server, asked(&["audit-log", "export"]), file).await;
    }
    let ask = || asked(&["audit-log"]);
    let most = usize::try_from(filter.limit).unwrap_or(ALL);
    Ok(Said::new(server.list(ask, most).await?, |list| {
        let lines: Vec<_> = items(list, "/items")
            .iter()
            .map(|entry| {
                let mut line = format!("{}  {}", time(entry, "/at"), text(entry, "/sentence"));
                let reference = text(entry, "/reference");
                if !reference.is_empty() {
                    line.push_str(&format!("  [{reference}]"));
                }
                line
            })
            .collect();
        if lines.is_empty() {
            return "Nothing that fits is in the audit log.".to_owned();
        }
        let mut said = lines.join("\n");
        if !text(list, "/next").is_empty() {
            said.push_str(&format!(
                "\n\nThere are older entries. These are the newest {}: see more with --limit, or earlier ones with --until.",
                lines.len()
            ));
        }
        said
    }))
}

/// Only whoever runs this can read the file, for it says who did what.
async fn export(server: &Server, ask: Ask<'_>, file: &Path) -> Done {
    let shown = file.display().to_string();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut to = options.open(file).map_err(|error| {
        let fix = if error.kind() == std::io::ErrorKind::AlreadyExists {
            "Name a file that is not there yet. Nothing was written."
        } else {
            "Name a file in a folder that you can write to. Nothing was written."
        };
        Problem::new(
            Exit::Refused,
            "file_not_made",
            format!("{shown} could not be made: {error}."),
            fix,
        )
    })?;
    let entries = match server.lines(ask, &mut to).await {
        Ok(entries) => entries,
        Err(problem) => {
            // Half of a log looks like a whole one.
            let _ = std::fs::remove_file(file);
            return Err(problem);
        }
    };
    let answer = json!({ "file": shown, "entries": entries });
    Ok(Said::new(answer, |answer| {
        format!(
            "Wrote {} entries to {}, the newest first, readable only by you.",
            text(answer, "/entries"),
            text(answer, "/file")
        )
    }))
}

async fn profile(
    place: &Place,
    command: &ProfileCommand,
    variable: &dyn Fn(&str) -> Option<String>,
    profiles: &Profiles,
) -> Done {
    match command {
        ProfileCommand::Save { name } => {
            let found = place.find(variable, profiles)?;
            let server = Server::meet(&found).await?;
            let address = found.server.origin().ascii_serialization();
            let profile = Profile {
                server: address.clone(),
                key: found.key,
                allow_http: found.allow_http,
            };
            let file = profiles.save(name, profile)?;
            let answer = json!({
                "name": name,
                "server": address,
                "file": file.display().to_string(),
                "caller": server.me,
            });
            Ok(Said::new(answer, |answer| {
                let used = if name == "default" {
                    "It is used whenever nothing else is said.".to_owned()
                } else {
                    format!("Use it with --profile {name}.")
                };
                format!(
                    "Saved {name} in {}, readable only by you. {used}\n{}",
                    text(answer, "/file"),
                    whoami(&server.me)
                )
            }))
        }
        ProfileCommand::List => {
            let all = profiles.read()?;
            let items_: Vec<_> = all
                .iter()
                .map(|(name, one)| json!({ "name": name, "server": one.server }))
                .collect();
            Ok(Said::new(json!({ "items": items_ }), |list| {
                let rows: Vec<_> = items(list, "/items")
                    .iter()
                    .map(|one| ["/name", "/server"].map(|at| text(one, at)))
                    .collect();
                if rows.is_empty() {
                    return "Nothing is saved.".to_owned();
                }
                table(["NAME", "SERVER"], rows)
            }))
        }
        ProfileCommand::Remove { name } => {
            if !profiles.remove(name)? {
                return Err(Problem::new(
                    Exit::NotFound,
                    "profile_unknown",
                    "No profile is saved with this name.",
                    "\"hallkeep profile list\" shows what is saved.",
                ));
            }
            Ok(Said::new(json!({ "name": name }), |_| {
                format!(
                    "Forgot {name}. Its key still works. If nobody needs it, end it with \"hallkeep key end\"."
                )
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything that the API says of how it is connected, and nothing of OpenID Connect, with which nobody
    /// could connect it.
    #[test]
    fn one_command_is_said_for_each_known_key() {
        let one = |fingerprint: &str, is_known: bool, same: &[&str]| json!({ "fingerprint": fingerprint, "key_may_be_known": is_known, "same_key_as": same });
        let said = notes(&json!({
            "id": "L",
            "saml": { "certificates": [
                one("AA", true, &["BB"]), one("BB", true, &["AA"]), one("CC", false, &[]), one("DD", true, &[]),
            ] },
            "notes": [{ "code": "known_key_here", "detail": "Still there.", "fix": "" }],
        }));
        for (fingerprint, times) in [("AA", 1), ("BB", 0), ("CC", 0), ("DD", 1)] {
            let takes = format!("remove-certificate L {fingerprint} --because key-may-be-known");
            assert_eq!(said.matches(&takes).count(), times, "{said}");
        }
    }

    #[test]
    fn an_app_with_saml_is_shown_as_one() {
        let app = json!({
            "name": "notes", "title": "Notes", "id": "0193", "version": 2, "enabled": true, "grants": 1,
            "launch_address": null, "needs_full_name": false, "oidc": null, "settings": null,
            "sign_ins": null, "lacking_names": null, "set_by_file": null, "notes": [],
            "saml": {
                "id": "https://notes.example.com",
                "addresses": [
                    { "address": "https://notes.example.com/saml", "number": 0 },
                    { "address": "https://notes.example.com/more", "number": null },
                ],
                "certificates": ["AB:CD"], "checks_requests": true,
                "naming": { "format": "email", "from": "address", "within": "T1", "meant_for": null },
                "attributes": [{ "name": "team", "from": "groups" }],
                "signed": "both",
            },
            "saml_settings": {
                "id": "https://login.example.com/saml/7",
                "sign_in_address": "https://login.example.com/saml/7/sign-in",
                "metadata_address": "https://login.example.com/saml/7",
                "certificates": [{ "pem": "-----BEGIN-----\nMIIC\u{1b}[2J\n-----END-----\n",
                    "fingerprint": "EF:01", "ends_at": "2032-01-09T12:00:00Z" }],
            },
        });
        let said = app_shown(&app);
        for (name, value) in [
            ("Opens at", "where it takes answers"),
            ("Signs in with", "SAML"),
            ("Calls itself", "https://notes.example.com"),
            (
                "Takes answers at",
                "https://notes.example.com/saml (number 0), https://notes.example.com/more",
            ),
            ("Knows people by", "address (email)"),
            ("Names are within", "T1"),
            ("Is told", "team (groups)"),
            ("What is signed", "both"),
            ("Its requests are checked", "yes"),
            ("Its certificates", "AB:CD"),
            ("Issuer, or entity id", "https://login.example.com/saml/7"),
            (
                "Sign-in address (SSO URL)",
                "https://login.example.com/saml/7/sign-in",
            ),
            ("Fingerprint", "EF:01"),
        ] {
            let mut lines = said.lines();
            let line = lines.find(|line| line.trim_start().starts_with(name));
            assert!(
                line.is_some_and(|line| line.ends_with(value)),
                "{name}: {said}"
            );
        }
        // To be copied as it stands, and nothing in it writes to the terminal.
        assert!(
            said.contains("\n-----BEGIN-----\nMIIC\u{fffd}\n-----END-----"),
            "{said}"
        );
        for word in [
            "PKCE",
            "Client",
            "\u{1b}",
            "Names are meant for",
            "Signing in",
        ] {
            assert!(!said.contains(word), "{word}: {said}");
        }
    }

    #[test]
    fn whoever_takes_a_role_is_told_which_keys_do_less() {
        let key = |name: &str, role: Value| json!({ "id": format!("id-of-{name}"), "agent": { "name": name }, "role": role });
        let keys = [
            key("deploy", json!("auditor")),
            key("report", json!("member")),
            key("backup", json!(null)),
        ];
        let said = keys_that_do_less(&json!({ "keys": keys }));
        for line in [
            ["deploy", "auditor", "id-of-deploy"],
            ["report", "nothing", "id-of-report"],
            ["backup", "nothing", "id-of-backup"],
        ] {
            let told = said
                .lines()
                .any(|told| told.split_whitespace().eq(line.iter().copied()));
            assert!(told, "{line:?}: {said}");
        }
        assert!(said.contains("hallkeep key create"), "{said}");
        assert_eq!(keys_that_do_less(&json!({ "keys": [] })), "");
    }
}
