//! An authentik held against a Hallkeep, right before an app is moved: who gets in here and not there comes
//! first, since that must not be.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_authentik::{
    Access, Authentik, Connection, Moving, Said as TheySay, TheirApp, TheirPerson, Why, seen,
};
use hallkeep_core::plain_or;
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
    /// Of those, whom it knows by an id that was kept for them.
    known: BTreeMap<String, BTreeSet<String>>,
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
        let opens = items(&opens, "/items");
        let address = |one: &Value| here.people.get(&text(one, "/person/id")).cloned();
        let known = opens.iter().filter(|one| flag(one, "/known_before"));
        let known = known.filter_map(address).collect();
        let opens = opens.iter().filter_map(address).collect();
        here.known.insert(name.clone(), known);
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
    /// Those who come and cannot be found here: what they are called there, and why.
    not_found: BTreeMap<TheirPerson, (String, &'static str)>,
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
        let not_found = moving.people.iter();
        let not_found = not_found.filter(|(id, _)| !people.contains_key(id));
        let not_found = not_found.map(|(id, one)| {
            let why = match one.address {
                Some(_) => "several_there_have_the_address",
                None => "no_address_there",
            };
            (*id, (seen(&one.known_as.login), why))
        });
        Self {
            not_found: not_found.collect(),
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

    /// Whom of these nobody can say anything about here.
    fn not_compared(&self, who: &BTreeSet<TheirPerson>) -> Vec<Value> {
        let not_found = who.iter().filter_map(|id| self.not_found.get(id));
        not_found
            .map(|(called, why)| json!({ "called": called, "why": why }))
            .collect()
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
    let mut members = BTreeSet::new();
    let mut shared_here = BTreeSet::new();
    for address in here.people.values() {
        if !members.insert(address.clone()) {
            shared_here.insert(address.clone());
        }
    }
    let shared_among = |who: &BTreeSet<String>| {
        let shared = who.intersection(&shared_here);
        let shared =
            shared.map(|one| json!({ "called": one, "why": "several_here_have_the_address" }));
        shared.collect::<Vec<_>>()
    };
    let mut same = true;
    let mut apps = Vec::new();
    for (id, app) in &moving.apps {
        let Some(name) = named.get(id) else { continue };
        let could = said.opens.get(id).cloned().unwrap_or_default();
        let mut not_compared = there.not_compared(&could);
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
                "only_there": [], "not_members_yet": [], "not_compared": not_compared,
                "not_counted": not_counted, "ids_kept": 0, "new_to_it": [],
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
        not_compared.extend(shared_among(&can.union(&could).cloned().collect()));
        same &= only_here.is_empty() && only_there.is_empty() && not_yet.is_empty();
        let both: BTreeSet<_> = can.intersection(&could).collect();
        // One that is only a link is told of nobody.
        let is_told = !matches!(app.connection, Connection::None);
        let known = here.known.get(name);
        let is_known = |one: &&String| known.is_some_and(|known| known.contains(*one));
        let (known, new_to_it): (Vec<&String>, Vec<&String>) =
            both.iter().copied().filter(|_| is_told).partition(is_known);
        // What nobody can tell is not said to be the same.
        same &= not_compared.is_empty() && not_counted.is_empty() && known.is_empty();
        apps.push(json!({
            "app": id.0,
            "name": name,
            "is_here": true,
            "both": both.len(),
            "ids_kept": known.len(),
            "new_to_it": new_to_it,
            "only_here": only_here,
            "only_there": only_there,
            "not_members_yet": not_yet,
            "not_compared": not_compared,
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
        let mut not_compared = there.not_compared(&moving.people.keys().copied().collect());
        not_compared.extend(shared_among(&members));
        same &= not_yet.is_empty() && groups.is_empty() && not_compared.is_empty();
        let rest = json!({
            "not_members_yet": not_yet,
            "unknown_there": only_here,
            "groups": groups,
            "not_compared": not_compared,
        });
        answer = with(answer, rest);
    }
    let notes = if lacks_ids(&answer) {
        let (detail, fix) = IDS;
        json!([{ "code": "ids_are_not_kept", "detail": detail, "fix": fix }])
    } else {
        json!([])
    };
    with(answer, json!({ "same": same, "notes": notes }))
}

/// Whether some app here would take somebody for somebody new.
fn lacks_ids(answer: &Value) -> bool {
    let mut apps = items(answer, "/apps").iter();
    apps.any(|app| !flag(app, "/is_here") || !items(app, "/new_to_it").is_empty())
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

/// Whom nobody can hold against each other, by why.
fn not_compared(value: &Value) -> Vec<String> {
    let all = items(value, "/not_compared");
    let whys = [
        (
            "no_address_there",
            "They have no address there, so nobody can say who they are here",
        ),
        (
            "several_there_have_the_address",
            "Several there have one address, so nobody can say who of them is meant here",
        ),
        (
            "several_here_have_the_address",
            "Several members here have the address, so nobody can say who of them is meant",
        ),
    ];
    let told = whys.into_iter().filter_map(|(why, told)| {
        let who = all.iter().filter(|one| text(one, "/why") == why);
        let who: Vec<_> = who.map(|one| text(one, "/called")).collect();
        (!who.is_empty()).then(|| format!("{told}: {}", some(&who)))
    });
    told.collect()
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
            "Disabled there, and still a member here:\n  {}\n    If they left: hallkeep person end {}",
            some(&disabled),
            plain_or(first, "ADDRESS")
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
            "{} there and not {} here yet:\n  {}\n    hallkeep person invite {}",
            many(not_yet.len(), "person is", "people are"),
            if not_yet.len() == 1 {
                "a member"
            } else {
                "members"
            },
            some(&not_yet),
            plain_or(first, "ADDRESS")
        ));
    }
    let not_known = not_compared(answer);
    if !not_known.is_empty() {
        said.push(format!(
            "Not compared:\n  {}\n    Give each an address of their own, and check again.",
            not_known.join("\n  ")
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
    } else if is_open(answer) {
        said.push(
            "No difference was found, but not all could be compared: what is said above can hide one."
                .to_owned(),
        );
    }
    if lacks_ids(answer) {
        let (detail, fix) = IDS;
        said.push(format!("{detail}\n  {fix}"));
    }
    said.join("\n\n")
}

/// Whether all that keeps the two from being the same is what could not be compared.
fn is_open(answer: &Value) -> bool {
    let none = |value: &Value, at: &[&str]| at.iter().all(|at| items(value, at).is_empty());
    none(answer, &["/disabled_there", "/not_members_yet", "/groups"])
        && items(answer, "/apps").iter().all(|app| {
            flag(app, "/is_here") && none(app, &["/only_here", "/only_there", "/not_members_yet"])
        })
}

fn app(app: &Value) -> String {
    let name = text(app, "/name");
    let both = text(app, "/both");
    let people = if both == "1" { "person" } else { "people" };
    let mut said = format!("{name}: {both} {people} can open it in both.");
    let new_to_it = names(app, "/new_to_it");
    let kept = text(app, "/ids_kept");
    if !new_to_it.is_empty() {
        said.push_str(&format!(
            "\n  Of {kept} of them an id is kept. These would start from nothing in it: {}",
            some(&new_to_it)
        ));
    } else if kept != "0" {
        said.push_str("\n  An id is kept of all of them.");
    }
    if kept != "0" {
        said.push_str("\n  Not compared. Whether an id that is kept is still the one that authentik tells the app. \"hallkeep import authentik people\" compares them, and the page that it makes names whoever has another by now.");
    }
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
            "\n    By which access they can: hallkeep access who {} --opens true",
            plain_or(&name, "NAME")
        ));
    }
    let only_there = names(app, "/only_there");
    if let Some(first) = only_there.first() {
        said.push_str(&format!(
            "\n  There, and not here: {}\n    Why not: hallkeep explain --person {} --app {}",
            some(&only_there),
            plain_or(first, "ADDRESS"),
            plain_or(&name, "NAME")
        ));
    }
    let not_yet = names(app, "/not_members_yet");
    if let Some(first) = not_yet.first() {
        said.push_str(&format!(
            "\n  There, and not a member here yet: {}\n    hallkeep person invite {}",
            some(&not_yet),
            plain_or(first, "ADDRESS")
        ));
    }
    for not_known in not_compared(app) {
        said.push_str(&format!("\n  Not compared. {not_known}"));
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
            "\n    In it here, and not there: {}\n      hallkeep group remove-member {} --person {}",
            some(&only_here),
            plain_or(&name, "NAME"),
            plain_or(first, "ADDRESS")
        ));
    }
    if let Some(first) = only_there.first() {
        said.push_str(&format!(
            "\n    In it there, and not here: {}\n      hallkeep group add-member {} --person {}",
            some(&only_there),
            plain_or(&name, "NAME"),
            plain_or(first, "ADDRESS")
        ));
    }
    said
}

#[cfg(test)]
mod tests;
