//! What is in an authentik, for whoever thinks of moving. What has to be settled there comes first, then
//! the apps, then the flows, then the people.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_authentik::{
    About, Access, App, Authentik, Connection, Gate, Left, Moving, Said as TheySay, SecondStep,
    SignsIn, TheirApp, TheirPerson, Told, ToldTo, Why,
};
use serde_json::{Value, json};

use super::{IDS, ToLookAt, many, no_file, not_read, some, with, write_all};
use crate::run::{Done, Said};
use crate::shown::{clean, one_word, table};
use crate::templates::{self, Oidc, Stands, Template, Which};

/// All that was asked there.
pub struct Seen {
    pub moving: Moving,
    pub said: TheySay,
    pub told: ToldTo,
    pub steps: BTreeMap<TheirPerson, BTreeSet<SecondStep>>,
}

pub async fn look(authentik: &Authentik, look: &ToLookAt) -> Done {
    let moving = authentik.read(&look.let_past).await.map_err(not_read)?;
    let said = authentik.says(&moving).await.map_err(not_read)?;
    let told = authentik.told(&moving, &said).await.map_err(not_read)?;
    let steps = authentik.second_steps(&moving).await.map_err(not_read)?;
    let seen = Seen {
        moving,
        said,
        told,
        steps,
    };
    let mut report = report(&seen);
    if let (Some(into), Some(organization)) = (&look.into, &look.organization) {
        let files = seen
            .moving
            .files(organization, &seen.said, seen.moving.reached());
        let files = files.map_err(|why| {
            no_file(&why).and("Without --into the report is printed all the same.")
        })?;
        let texts = files.all.iter();
        write_all(into, texts.map(|file| (&*file.name, &*file.text)))?;
        let names: Vec<_> = files.all.iter().map(|file| file.name.clone()).collect();
        let folder = clean(&into.display().to_string());
        report = with(report, json!({ "folder": folder, "files": names }));
    }
    Ok(Said::new(report, |report| words(&seen, report)))
}

/// Something that has to be looked at, for all that it is the same of.
#[derive(Debug, PartialEq, Eq)]
struct Item {
    kind: &'static str,
    called: Vec<String>,
    detail: String,
    fix: String,
}

fn kind_of(about: &About) -> &'static str {
    match about {
        About::App(_) => "app",
        About::Person(_) => "person",
        About::Group(_) => "group",
        About::Installation => "installation",
    }
}

fn stops(left: &Left) -> bool {
    matches!(left.why, Why::SameAddress(_) | Why::SameName(_))
}

/// Those that say the same are one, and the apps come first.
fn items(all: impl Iterator<Item = Item>) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    let mut at: BTreeMap<(&str, String), usize> = BTreeMap::new();
    for one in all {
        let place = *at
            .entry((one.kind, one.detail.clone()))
            .or_insert(items.len());
        match items.get_mut(place) {
            Some(same) => same.called.extend(one.called),
            None => items.push(one),
        }
    }
    let order = ["app", "group", "person", "installation"];
    items.sort_by_key(|item| order.iter().position(|kind| *kind == item.kind));
    items
}

fn left(seen: &Seen, that_stop: bool) -> Vec<Item> {
    let left = seen.moving.left.iter();
    let left = left.filter(|left| stops(left) == that_stop);
    let left = left.map(|left| Item {
        kind: kind_of(&left.about),
        called: vec![match (&left.about, &left.why) {
            // Its title is what somebody made up. The short name is in its address.
            (About::App(app), _) => app.0.clone(),
            (_, Why::NewName { here, .. }) => format!("{} (here {here})", left.called),
            _ => left.called.clone(),
        }],
        detail: match &left.why {
            // Nearly every group, for its capital letters, so it is said once for all of them.
            Why::NewName { taken_by: None, .. } => {
                "It has another name here. An app may give rights by a group's name.".to_owned()
            }
            why => why.to_string(),
        },
        fix: left.why.fix().to_owned(),
    });
    let told = (!that_stop).then(|| {
        let told = seen.told.iter();
        told.flat_map(|(app, told)| told_of(&seen.moving, app, told.as_ref()))
    });
    items(left.chain(told.into_iter().flatten()))
}

/// What there is to say on how an app knows people.
fn told_of(moving: &Moving, app: &TheirApp, told: Option<&Told>) -> Vec<Item> {
    let item = |detail: String, fix: &str| Item {
        kind: "app",
        called: vec![app.0.clone()],
        detail,
        fix: fix.to_owned(),
    };
    let Some(told) = told else {
        return vec![item(
            "authentik fails when it is asked what this app is told of people.".to_owned(),
            "Look at its own log and at the app's property mappings, and mend that before you move this app.",
        )];
    };
    let mut items = Vec::new();
    if !told.otherwise.is_empty() {
        items.push(item(
            format!(
                "It knows {} by an id that somebody's code makes there, and not by the one its settings name.",
                many(told.otherwise.len(), "person", "people")
            ),
            "Move it last, and try it with one person first.",
        ));
    }
    for alike in &told.alike {
        let login = |id: &TheirPerson| moving.people.get(id).map(|one| one.known_as.login.clone());
        let names: Vec<_> = alike.iter().filter_map(login).collect();
        items.push(item(
            format!("It takes these for one person: {}.", some(&names)),
            "Here each of them is somebody else to it. Decide who is to have what is in it now.",
        ));
    }
    match told.login {
        Some(true) => items.push(item(
            "It is told what people are called there (preferred_username). Hallkeep tells it that only of those whom \"hallkeep import authentik people\" brings, and has no such name for anybody else."
                .to_owned(),
            "See in the app's own settings whether it knows people by that.",
        )),
        Some(false) => {}
        None => items.push(item(
            "authentik does not say here whether it is told what people are called there (preferred_username), so Hallkeep would not tell it either."
                .to_owned(),
            "See in the app's own settings whether it knows people by that.",
        )),
    }
    items
}

fn as_json(items: &[Item]) -> Value {
    let items = items.iter().map(|item| {
        json!({ "about": item.kind, "called": item.called, "detail": item.detail, "fix": item.fix })
    });
    items.collect()
}

/// Those who come, by what they can sign in with at most.
fn signing_in(seen: &Seen) -> [usize; 3] {
    let count = |how: SignsIn| {
        let steps = seen.moving.people.keys().map(|id| seen.steps.get(id));
        let none = BTreeSet::new();
        steps
            .filter(|steps| SignsIn::with(steps.unwrap_or(&none)) == how)
            .count()
    };
    [
        SignsIn::Password,
        SignsIn::PasswordAndDigits,
        SignsIn::ByLetter,
    ]
    .map(count)
}

fn report(seen: &Seen) -> Value {
    let moving = &seen.moving;
    let named = moving.app_names();
    let opens = open_here(moving);
    let templates = templates::all();
    let apps = moving.apps.iter().map(|(id, app)| {
        let said = seen.said.opens.get(id).map_or(0, BTreeSet::len);
        json!({
            "app": id.0,
            "name": named.get(id),
            "title": app.title,
            "open_here": opens.get(id),
            "open_there": said,
            "for_nobody": matches!(app.access, Access::Nobody { .. }),
            "in_the_app": template_of(&templates, id, app).map(|(of, oidc)| in_the_app(of, oidc)),
        })
    });
    let gates = moving.gates.iter().map(|gate| {
        json!({
            "flow": gate.flow,
            "called": gate.called,
            "turns_away": gate.turns_away.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "apps": gate.apps.iter().map(|app| app.0.as_str()).collect::<Vec<_>>(),
            "let_past": gate.let_past,
        })
    });
    let [password, digits, letter] = signing_in(seen);
    let changes = moving.people.values().filter(|one| one.changes_address);
    json!({
        "version": moving.version,
        "to_settle": as_json(&left(seen, true)),
        "apps": apps.collect::<Vec<_>>(),
        "flows": gates.collect::<Vec<_>>(),
        "groups": moving.groups.len(),
        "people": {
            "count": moving.people.len(),
            "reached": moving.reached().len(),
            "with_a_password_at_most": password,
            "with_a_password_and_digits_at_most": digits,
            "by_letter": letter,
            "can_change_their_address": changes.count(),
        },
        "to_look_at": as_json(&left(seen, false)),
        "notes": [{ "code": "ids_are_not_kept", "detail": IDS.0, "fix": IDS.1 }],
        "folder": null,
        "files": [],
    })
}

fn listed(items: &[Item]) -> String {
    let items = items.iter().map(|item| {
        // What each of them has in it says so itself, and can be long.
        format!(
            "  {}\n    {}\n    {}",
            some(&item.called),
            clean(&item.detail),
            clean(&item.fix)
        )
    });
    items.collect::<Vec<_>>().join("\n")
}

fn gate(gate: &Gate) -> String {
    let apps: Vec<_> = gate.apps.iter().map(|app| app.0.clone()).collect();
    let mut said = format!(
        "  {} (\"{}\"), before {}",
        gate.flow,
        clean(&gate.called),
        some(&apps)
    );
    for turns in &gate.turns_away {
        said.push_str(&format!("\n    {}", clean(&turns.to_string())));
    }
    said.push_str(&if gate.let_past {
        "\n    You said that everybody may pass it here.".to_owned()
    } else {
        format!(
            "\n    So these apps are for nobody here. If everybody they are given to may open them, look again with --let-past {}.",
            gate.flow
        )
    });
    said
}

fn words(seen: &Seen, report: &Value) -> String {
    let moving = &seen.moving;
    let mut said = vec![format!(
        "An authentik {} with {}, {} and {}. Nothing was changed there.",
        clean(&moving.version),
        many(
            moving.people.len(),
            "person who can sign in",
            "people who can sign in"
        ),
        many(moving.groups.len(), "group", "groups"),
        many(moving.apps.len(), "app", "apps"),
    )];
    let stops = left(seen, true);
    if !stops.is_empty() {
        said.push(format!(
            "Settle this in authentik first, and look again:\n{}",
            listed(&stops)
        ));
    }
    if !moving.apps.is_empty() {
        said.push(apps(seen));
    }
    said.extend(three_settings(moving));
    if !moving.gates.is_empty() {
        let gates: Vec<_> = moving.gates.iter().map(gate).collect();
        said.push(format!(
            "Flows that can turn people away there. Hallkeep has nothing like them:\n{}",
            gates.join("\n")
        ));
    }
    said.push(people(seen));
    let look_at = left(seen, false);
    if !look_at.is_empty() {
        said.push(format!(
            "What does not come, or comes and needs a look. With --json everybody is named:\n{}",
            listed(&look_at)
        ));
    }
    let (detail, fix) = IDS;
    said.push(format!("{detail}\n  {fix}"));
    said.push(what_next(report));
    said.join("\n\n")
}

/// How many can open each app here. Whoever has no address of their own is in no file.
fn open_here(moving: &Moving) -> BTreeMap<&TheirApp, usize> {
    let reached = moving.reached();
    let apps = moving.apps.iter().map(|(id, app)| {
        let who = app.access.who(&moving.groups);
        (
            id,
            who.iter().filter(|one| reached.contains_key(one)).count(),
        )
    });
    apps.collect()
}

fn apps(seen: &Seen) -> String {
    let named = seen.moving.app_names();
    let opens = open_here(&seen.moving);
    let rows = seen.moving.apps.iter().map(|(id, app)| {
        let could = seen.said.opens.get(id).map_or(0, BTreeSet::len);
        let can = opens.get(id).copied().unwrap_or_default();
        [
            id.0.clone(),
            named.get(id).cloned().unwrap_or_default(),
            clean(&app.title),
            could.to_string(),
            if can == 0 {
                "nobody".to_owned()
            } else {
                can.to_string()
            },
        ]
    });
    let headings = [
        "APP",
        "SHORT NAME HERE",
        "TITLE",
        "CAN OPEN IT THERE",
        "AND HERE",
    ];
    format!(
        "{}\n\nWho can open an app there is what authentik itself answers. It does not count the flows and whether anybody can sign in to the app at all.",
        table(headings, rows.collect())
    )
}

/// The template of the product that the app is by its name, if it asks its login server by OpenID Connect.
pub fn template_of<'a>(
    templates: &[&'a Template],
    id: &TheirApp,
    app: &App,
) -> Option<(&'a Template, &'a Oidc)> {
    if !matches!(app.connection, Connection::Oidc(_)) {
        return None;
    }
    // What somebody called it says more than its address.
    let names = [app.title.as_str(), id.0.as_str()];
    let mut found = names
        .iter()
        .filter_map(|called| templates.iter().find(|one| one.is(called)));
    let template = found.next()?;
    Some((template, template.oidc()?))
}

fn in_the_app(template: &Template, oidc: &Oidc) -> Value {
    let settings = templates::stands(oidc).into_iter().map(|one| {
        let which = match one.which {
            Which::Issuer => "issuer",
            Which::ClientId => "client_id",
            Which::Secret => "client_secret",
        };
        json!({ "setting": one.setting, "which": which, "value": one.value, "optional": one.optional })
    });
    json!({
        "template": template.name,
        "title": template.title,
        "tried": template.is_tried(),
        "cannot": oidc.cannot(),
        "where": oidc.place(),
        "without_pkce": oidc.is_without_pkce(),
        "more_than_settings": oidc.moving(),
        "settings": settings.collect::<Vec<_>>(),
    })
}

/// What is changed in an app that moves, and where it stands there. No secret comes from authentik, and
/// Hallkeep makes the id.
fn three_settings(moving: &Moving) -> Option<String> {
    let templates = templates::all();
    let named = moving.app_names();
    let mut lines = Vec::new();
    let mut without = Vec::new();
    for (id, app) in &moving.apps {
        let Connection::Oidc(connection) = &app.connection else {
            continue;
        };
        let Some((template, oidc)) = template_of(&templates, id, app) else {
            without.push(id.0.clone());
            continue;
        };
        let begins = format!("  {}: {} by its name.", clean(&id.0), template.title);
        if let Some(why) = oidc.cannot() {
            lines.push(format!("{begins} It cannot move as it is. {why}"));
            continue;
        }
        let checked = if template.is_tried() {
            ""
        } else {
            " This is from its documentation, and nobody tried it."
        };
        let stands = templates::stands(oidc);
        let at = |which| settings(&stands, which);
        // Without PKCE it needs a secret here, also when it has none there.
        let secret = if connection.public && !oidc.is_without_pkce() {
            "none, it uses PKCE".to_owned()
        } else {
            at(Which::Secret)
        };
        // The file has it as every new app: PKCE is needed. That is not loosened by a name alone.
        let pkce = match named.get(id) {
            Some(name) if oidc.is_without_pkce() && connection.public => format!(
                "\n    It has no secret there and cannot use PKCE, and Hallkeep lets no app in without either. Write public = false into app-{name}.toml before you apply it. Once the app is here, and before you switch it, make its secret, and let it do without PKCE: hallkeep app new-secret {name}, and hallkeep app change {name} --pkce false"
            ),
            Some(name) if oidc.is_without_pkce() => format!(
                "\n    It cannot use PKCE, which Hallkeep asks of every new app. Once the app is here, and before you switch it: hallkeep app change {name} --pkce false"
            ),
            _ => String::new(),
        };
        let more = oidc
            .moving()
            .map(|more| format!("\n    These three are not all. {more} docs/moving says how, under \"What each app needs\"."));
        let more = more.unwrap_or_default();
        lines.push(format!(
            "{begins}{checked}\n    Where a new connection is made: {}\n    issuer: {}\n    client id: {}\n    secret: {secret}{pkce}{more}",
            oidc.place(),
            at(Which::Issuer),
            at(Which::ClientId),
        ));
    }
    if !without.is_empty() {
        lines.push(format!(
            "  {}: no template of ours has this name. The app's own documentation says where the three stand.",
            some(&without)
        ));
    }
    (!lines.is_empty()).then(|| {
        format!(
            "Moving an app changes three settings in it, once: the issuer, the client id and the secret. Write the three old ones down first: they are the way back for as long as authentik runs. Then change them in the connection that the app has, and make no second one.\n{}",
            lines.join("\n")
        )
    })
}

/// Each with what goes into it, where its own name does not say that.
fn settings(stands: &[Stands<'_>], which: Which) -> String {
    let stands = stands.iter().filter(|one| one.which == which);
    let named = stands.map(|one| {
        let value = match which {
            Which::Issuer => format!(" ({})", one.value),
            Which::ClientId | Which::Secret => String::new(),
        };
        let set = if one.optional { ", if it is set" } else { "" };
        format!("{}{value}{set}", one.setting)
    });
    let named: Vec<_> = named.collect();
    if named.is_empty() {
        "our template names none".to_owned()
    } else {
        named.join("; ")
    }
}

fn people(seen: &Seen) -> String {
    let [password, digits, letter] = signing_in(seen);
    let mut lines = vec![
        "How people will sign in here, at best. Whether somebody has a password there, and one that can come, is only in authentik's database:".to_owned(),
    ];
    for (count, how) in [
        (password, "with a password, and nothing beside it there"),
        (digits, "with a password and the digits of an app"),
        (
            letter,
            "by a letter to their address: what they have beside a password cannot come, and without it the password does not come either",
        ),
    ] {
        if count > 0 {
            lines.push(format!("  {count} {how}"));
        }
    }
    let changes = seen.moving.people.values();
    let changes = changes.filter(|one| one.changes_address).count();
    if changes > 0 {
        lines.push(format!(
            "{} can write another address there for themselves, so authentik does not vouch for it. Turn that off there before you take its word on whose an address is.",
            many(changes, "of them", "of them")
        ));
    }
    if password > 0 {
        lines.push("With Hallkeep's usual rules, whoever has nothing beside a password sets it up at the first sign-in.".to_owned());
    }
    lines.push("Whoever of them can write their own address there, is locked or has none does not come. The page that \"hallkeep import authentik people\" makes names each of these, if there are any.".to_owned());
    lines.join("\n")
}

fn what_next(report: &Value) -> String {
    let files = crate::shown::items(report, "/files");
    let Some(first) = files.first() else {
        return "With --into FOLDER --organization NAME the groups and the apps are written as configuration files.".to_owned();
    };
    let folder = crate::shown::text(report, "/folder");
    let first = crate::shown::text(first, "");
    format!(
        "Wrote {} into {folder}, which only you can open. They hold no secret.\nThe people have to be members first. Then begin with this, and go on with one app after the other:\n  hallkeep plan {}\nEnd the token in authentik now. To look or check again, make another.",
        many(files.len(), "file", "files"),
        one_word(&format!("{folder}/{first}")).unwrap_or_else(|| "FILE".to_owned())
    )
}

#[cfg(test)]
mod tests;
