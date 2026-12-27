//! An authentik held against a Hallkeep, right before an app is moved: who gets in here and not there comes
//! first, since that must not be.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_authentik::{
    Access, Authentik, Moving, Said as TheySay, TheirApp, TheirPerson, Why, seen,
};
use serde_json::{Value, json};

use super::{IDS, many, not_read, some, with};
use crate::problem::{Exit, Problem};
use crate::run::{ALL, Done, Said};
use crate::server::{Ask, Server};
use crate::shown::{flag, items, joined, text};

/// What Hallkeep has. People are named by their addresses in small letters, as they are compared.
#[derive(Default)]
struct Here {
    /// By id.
    people: BTreeMap<String, String>,
    groups: Vec<GroupHere>,
    /// Who can open each app, by its short name.
    apps: BTreeMap<String, BTreeSet<String>>,
}

struct GroupHere {
    name: String,
    external_id: String,
    members: BTreeSet<String>,
}

pub async fn check(authentik: &Authentik, server: &Server, only: &[String]) -> Done {
    let mut moving = authentik.read(&[]).await.map_err(not_read)?;
    // Before any of them goes, since a name can hang on the others.
    let mut named = moving.app_names();
    if !only.is_empty() {
        let is_meant = |id: &TheirApp, one: &String| {
            id.0 == one.trim() || named.get(id).is_some_and(|name| name == one.trim())
        };
        for one in only {
            if !moving.apps.keys().any(|id| is_meant(id, one)) {
                return Err(Problem::new(
                    Exit::NotFound,
                    "app_not_found",
                    format!(
                        "That authentik has no app with the short name {}.",
                        seen(one)
                    ),
                    "Give the short name that it has in its address there. \"hallkeep import authentik look\" lists them.",
                ));
            }
        }
        moving
            .apps
            .retain(|id, _| only.iter().any(|one| is_meant(id, one)));
        named.retain(|id, _| moving.apps.contains_key(id));
    }
    let said = authentik.says(&moving).await.map_err(not_read)?;
    let here = ask(server, &named).await?;
    let answer = compared(&moving, &named, &said, &here, only.is_empty());
    let organization = json!({ "organization": text(&server.me, "/title") });
    Ok(Said::new(with(answer, organization), words))
}

async fn ask(server: &Server, named: &BTreeMap<TheirApp, String>) -> Result<Here, Problem> {
    let people = server.list(|| Ask::get(&["people"]), ALL).await?;
    let groups = server.list(|| Ask::get(&["groups"]), ALL).await?;
    let apps = server.list(|| Ask::get(&["apps"]), ALL).await?;
    let mut here = Here::default();
    let mut members: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for person in items(&people, "/items") {
        let address = text(person, "/address").to_lowercase();
        for group in items(person, "/groups") {
            let members = members.entry(text(group, "/id")).or_default();
            members.insert(address.clone());
        }
        here.people.insert(text(person, "/id"), address);
    }
    let groups = items(&groups, "/items").iter().map(|group| GroupHere {
        name: text(group, "/name"),
        external_id: text(group, "/external_id"),
        members: members.remove(&text(group, "/id")).unwrap_or_default(),
    });
    here.groups = groups.collect();
    for app in items(&apps, "/items") {
        let name = text(app, "/name");
        if !named.values().any(|wanted| *wanted == name) {
            continue;
        }
        let path = ["apps", &name, "people"];
        let ask = || Ask::get(&path).with("opens", Some("true"));
        let opens = server.list(ask, ALL).await?;
        let opens = items(&opens, "/items").iter();
        let opens = opens.filter_map(|one| here.people.get(&text(one, "/person/id")).cloned());
        let opens = opens.collect();
        here.apps.insert(name, opens);
    }
    Ok(here)
}

/// What an address is there.
struct There {
    /// Those who come and have it for themselves.
    people: BTreeMap<TheirPerson, String>,
    addresses: BTreeSet<String>,
    disabled: BTreeSet<String>,
    shared: BTreeSet<String>,
}

impl There {
    fn of(moving: &Moving) -> Self {
        let people = moving.reached().into_iter();
        let people: BTreeMap<_, _> = people
            .map(|(id, address)| (id, address.to_lowercase()))
            .collect();
        let shared = moving
            .left
            .iter()
            .filter(|left| matches!(left.why, Why::SameAddress(_)));
        Self {
            addresses: people.values().cloned().collect(),
            people,
            disabled: moving.disabled.values().map(|a| a.to_lowercase()).collect(),
            shared: shared.map(|left| left.called.to_lowercase()).collect(),
        }
    }

    /// Why somebody who gets in here does not there.
    fn why(&self, address: &str) -> &'static str {
        if self.disabled.contains(address) {
            "disabled_there"
        } else if self.shared.contains(address) {
            "several_have_the_address"
        } else if self.addresses.contains(address) {
            "not_open_there"
        } else {
            "unknown_there"
        }
    }

    fn named(&self, who: &BTreeSet<TheirPerson>) -> BTreeSet<String> {
        who.iter()
            .filter_map(|id| self.people.get(id).cloned())
            .collect()
    }
}

fn compared(
    moving: &Moving,
    named: &BTreeMap<TheirApp, String>,
    said: &TheySay,
    here: &Here,
    all: bool,
) -> Value {
    let there = There::of(moving);
    let members: BTreeSet<_> = here.people.values().cloned().collect();
    let mut same = true;
    let mut apps = Vec::new();
    for (id, app) in &moving.apps {
        let Some(name) = named.get(id) else { continue };
        let could = said.opens.get(id).cloned().unwrap_or_default();
        let could = there.named(&could);
        // authentik's own answer says nothing of these.
        let not_counted: Vec<_> = match &app.access {
            Access::Nobody { because, .. } => because
                .iter()
                .filter(|one| !one.is_answered())
                .map(ToString::to_string)
                .collect(),
            _ => Vec::new(),
        };
        let Some(can) = here.apps.get(name) else {
            same = false;
            apps.push(json!({
                "app": id.0, "name": name, "is_here": false, "both": 0, "only_here": [],
                "only_there": [], "not_members_yet": [], "not_counted": not_counted,
            }));
            continue;
        };
        let only_here = can.difference(&could);
        let only_here: Vec<_> = only_here
            .map(|address| json!({ "address": address, "why": there.why(address) }))
            .collect();
        let (only_there, not_yet): (Vec<_>, Vec<_>) = could
            .difference(can)
            .partition(|address| members.contains(*address));
        same &= only_here.is_empty() && only_there.is_empty() && not_yet.is_empty();
        apps.push(json!({
            "app": id.0,
            "name": name,
            "is_here": true,
            "both": can.intersection(&could).count(),
            "only_here": only_here,
            "only_there": only_there,
            "not_members_yet": not_yet,
            "not_counted": not_counted,
        }));
    }
    // Whatever was asked about: they left, and are still here.
    let disabled: Vec<_> = members.intersection(&there.disabled).collect();
    same &= disabled.is_empty();
    let mut answer = json!({
        "version": moving.version,
        "apps": apps,
        "disabled_there": disabled,
    });
    if all {
        let not_yet: Vec<_> = there.addresses.difference(&members).collect();
        let known = |address: &&String| {
            there.addresses.contains(*address)
                || there.disabled.contains(*address)
                || there.shared.contains(*address)
        };
        // Whoever joined here meanwhile. It is no difference to mend.
        let only_here: Vec<_> = members.iter().filter(|one| !known(one)).collect();
        let groups = groups(moving, &there, here, &members);
        same &= not_yet.is_empty() && groups.is_empty();
        let rest = json!({
            "not_members_yet": not_yet,
            "unknown_there": only_here,
            "groups": groups,
            "without_an_address_of_their_own": moving.people.len() - there.people.len(),
        });
        answer = with(answer, rest);
    }
    let (detail, fix) = IDS;
    let notes = json!([{ "code": "ids_do_not_come", "detail": detail, "fix": fix }]);
    with(answer, json!({ "same": same, "notes": notes }))
}

/// The groups that are not the same, among those who are members here.
fn groups(moving: &Moving, there: &There, here: &Here, members: &BTreeSet<String>) -> Vec<Value> {
    let mut groups = Vec::new();
    for (id, group) in &moving.groups {
        let id = id.0.to_string();
        let in_it = there.named(&group.members);
        let in_it: BTreeSet<_> = in_it.intersection(members).cloned().collect();
        let Some(ours) = here.groups.iter().find(|one| one.external_id == id) else {
            groups.push(
                json!({ "group": group.title, "name": null, "only_here": [], "only_there": in_it }),
            );
            continue;
        };
        let only_here: Vec<_> = ours.members.difference(&in_it).collect();
        let only_there: Vec<_> = in_it.difference(&ours.members).collect();
        if !only_here.is_empty() || !only_there.is_empty() {
            groups.push(json!({
                "group": group.title, "name": ours.name, "only_here": only_here, "only_there": only_there,
            }));
        }
    }
    groups
}

fn names(value: &Value, at: &str) -> Vec<String> {
    items(value, at).iter().map(|one| text(one, "")).collect()
}

fn words(answer: &Value) -> String {
    let apps = items(answer, "/apps");
    let mut said = vec![format!(
        "{} beside an authentik {}, for {}. Nothing was changed.",
        text(answer, "/organization"),
        text(answer, "/version"),
        many(apps.len(), "app", "apps"),
    )];
    let disabled = names(answer, "/disabled_there");
    if let Some(first) = disabled.first() {
        said.push(format!(
            "Disabled there, and still a member here:\n  {}\n    If they left: hallkeep person end {first}",
            some(&disabled)
        ));
    }
    let (here, missing): (Vec<_>, Vec<_>) = apps.iter().partition(|app| flag(app, "/is_here"));
    said.extend(here.into_iter().map(app));
    if !missing.is_empty() {
        let missing: Vec<_> = missing.iter().map(|app| text(app, "/app")).collect();
        said.push(format!(
            "Not here yet, or under another short name: {}.",
            some(&missing)
        ));
    }
    let groups = items(answer, "/groups").iter();
    let (missing, groups): (Vec<_>, Vec<_>) =
        groups.partition(|group| text(group, "/name").is_empty());
    if !missing.is_empty() {
        let missing: Vec<_> = missing.iter().map(|one| text(one, "/group")).collect();
        said.push(format!(
            "Groups that are not here: {}.\n  A group is found by its external id, which the files of \"hallkeep import authentik look\" set.",
            some(&missing)
        ));
    }
    if !groups.is_empty() {
        let groups: Vec<_> = groups.into_iter().map(group).collect();
        said.push(format!(
            "Groups that are not the same:\n{}",
            groups.join("\n")
        ));
    }
    let not_yet = names(answer, "/not_members_yet");
    if let Some(first) = not_yet.first() {
        said.push(format!(
            "{} there and not {} here yet:\n  {}\n    hallkeep person invite {first}",
            many(not_yet.len(), "person is", "people are"),
            if not_yet.len() == 1 {
                "a member"
            } else {
                "members"
            },
            some(&not_yet)
        ));
    }
    let without = text(answer, "/without_an_address_of_their_own");
    if !matches!(without.as_str(), "" | "0") {
        said.push(format!(
            "{without} there have no address of their own, so nobody can say who they are here. \"hallkeep import authentik look\" names them."
        ));
    }
    let unknown = names(answer, "/unknown_there");
    if !unknown.is_empty() {
        said.push(format!(
            "Members here whom that authentik does not know, which is right if they joined meanwhile:\n  {}",
            some(&unknown)
        ));
    }
    if flag(answer, "/same") {
        said.push("There is no difference.".to_owned());
    }
    let (detail, fix) = IDS;
    said.push(format!("{detail}\n  {fix}"));
    said.join("\n\n")
}

fn app(app: &Value) -> String {
    let name = text(app, "/name");
    let both = text(app, "/both");
    let people = if both == "1" { "person" } else { "people" };
    let mut said = format!("{name}: {both} {people} can open it in both.");
    let only_here = items(app, "/only_here");
    for (why, told) in [
        ("disabled_there", "Here, and disabled there"),
        ("not_open_there", "Here, and authentik says no to them"),
        ("unknown_there", "Here, and not known there"),
        (
            "several_have_the_address",
            "Here, and several there have the address",
        ),
    ] {
        let who = only_here.iter().filter(|one| text(one, "/why") == why);
        let who: Vec<_> = who.map(|one| text(one, "/address")).collect();
        if !who.is_empty() {
            said.push_str(&format!("\n  {told}: {}", some(&who)));
        }
    }
    if !only_here.is_empty() {
        said.push_str(&format!(
            "\n    By which access they can: hallkeep access who {name} --opens true"
        ));
    }
    let only_there = names(app, "/only_there");
    if let Some(first) = only_there.first() {
        said.push_str(&format!(
            "\n  There, and not here: {}\n    Why not: hallkeep explain --person {first} --app {name}",
            some(&only_there)
        ));
    }
    let not_yet = names(app, "/not_members_yet");
    if let Some(first) = not_yet.first() {
        said.push_str(&format!(
            "\n  There, and not a member here yet: {}\n    hallkeep person invite {first}",
            some(&not_yet)
        ));
    }
    if !items(app, "/not_counted").is_empty() {
        said.push_str(&format!(
            "\n  authentik's answer on who can open it does not count this: {}.",
            joined(app, "/not_counted", "")
        ));
    }
    said
}

fn group(group: &Value) -> String {
    let name = text(group, "/name");
    let mut said = format!("  {name}");
    let (only_here, only_there) = (names(group, "/only_here"), names(group, "/only_there"));
    if let Some(first) = only_here.first() {
        said.push_str(&format!(
            "\n    In it here, and not there: {}\n      hallkeep group remove-member {name} --person {first}",
            some(&only_here)
        ));
    }
    if let Some(first) = only_there.first() {
        said.push_str(&format!(
            "\n    In it there, and not here: {}\n      hallkeep group add-member {name} --person {first}",
            some(&only_there)
        ));
    }
    said
}

#[cfg(test)]
mod tests;
