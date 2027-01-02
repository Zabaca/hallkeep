//! What a rule would not take if it were new, and what is there already. A rule can be younger than what is
//! stored, and a file that was written from what is there has to be taken as it is. So what equals it is no
//! change, and only what is new is held against the rule, by whoever can look.

use std::collections::{BTreeMap, HashMap, HashSet};

use hallkeep_core::{AppId, At, Effort, Look, Setup, Spot, Wanted, WantedLook, Who, as_seen};

use super::{Fault, File};

/// A value that is taken only where it is there already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doubt {
    /// Where the table begins that it is in, and its setting there.
    pub(super) of: (Spot, &'static str),
    pub(super) is: String,
    /// What is wrong with it where it is not.
    pub fault: Fault,
}

/// What an outside login is called, as the setting of a [`Doubt`]. It is there when any of them has that title.
pub(super) const CALLED: &str = "called";

/// What a file says that is taken only where it is there already, and of what it says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doubted {
    pub(super) wanted: Wanted,
    pub doubts: Vec<Doubt>,
}

impl File {
    /// None where nothing is in doubt.
    pub fn doubted(&self) -> Option<Doubted> {
        (!self.doubts.is_empty()).then(|| Doubted {
            wanted: self.wanted.clone(),
            doubts: self.doubts.clone(),
        })
    }
}

impl Doubted {
    /// What is wrong with the file when this is there. It is worth nothing once the effort is over.
    pub fn new_faults(&self, setup: &Setup, effort: &mut Effort) -> Vec<Fault> {
        let there = there(&self.wanted, setup, effort);
        let titles = setup.outside_logins.values();
        let titles = titles.take_while(|_| effort.spend(1));
        let titles: HashSet<_> = titles.map(|is| as_seen(&is.title)).collect();
        let is_there = |doubt: &&Doubt| match doubt.of {
            (_, CALLED) => titles.contains(&doubt.is),
            of => there
                .get(&of)
                .is_some_and(|stored| as_seen(stored) == doubt.is),
        };
        let new = self.doubts.iter().filter(|doubt| !is_there(doubt));
        new.map(|doubt| doubt.fault.clone()).collect()
    }
}

type There<'a> = BTreeMap<(Spot, &'static str), &'a str>;

/// What is stored in place of each title, name and line that the file can say, by where it stands in it. All
/// that is stored is gone through once, and not for each thing in the file.
fn there<'a>(wanted: &Wanted, setup: &'a Setup, effort: &mut Effort) -> There<'a> {
    let mut there = There::new();
    if let Some(organization) = &wanted.organization {
        there.insert(
            (organization.spot, "title"),
            &setup.settings.organization.title,
        );
        line(&mut there, organization.look.as_deref(), &setup.look);
    }

    let groups = setup.groups.values().take_while(|_| effort.spend(1));
    let groups: HashMap<&str, _> = groups.map(|is| (&*is.group.name, &is.group)).collect();
    for one in wanted.groups.iter().take_while(|_| effort.spend(1)) {
        let Some(is) = before_or_now(one.renamed_from.as_ref(), &one.name, |name| {
            groups.get(name)
        }) else {
            continue;
        };
        there.insert((one.spot, "title"), &is.title);
        let id = is.external_id.as_deref();
        there.extend(id.map(|id| ((one.spot, "external_id"), id)));
    }

    let mut apps = HashMap::new();
    let mut roles: HashMap<(AppId, &str), &str> = HashMap::new();
    for (id, is) in &setup.apps {
        let Some(own) = &is.own else { continue };
        if !effort.spend(1 + is.roles.len()) {
            break;
        }
        apps.insert(&*own.app.name, (*id, own));
        let titles = is.roles.values();
        roles.extend(titles.map(|role| ((*id, &*role.name), &*role.title)));
    }
    for one in wanted.apps.iter().take_while(|_| effort.spend(1)) {
        let Some((id, own)) =
            before_or_now(one.renamed_from.as_ref(), &one.name, |name| apps.get(name))
        else {
            continue;
        };
        there.insert((one.spot, "title"), &own.app.title);
        line(&mut there, one.look.as_deref(), &own.look);
        for role in one.roles.iter().flatten() {
            let is = before_or_now(role.renamed_from.as_ref(), &role.name, |name| {
                roles.get(&(*id, name)).copied()
            });
            there.extend(is.map(|is| ((role.spot, "title"), is)));
        }
    }

    let people = setup.people.values().take_while(|_| effort.spend(1));
    let by_address: HashMap<_, _> = people
        .map(|is| (is.address.to_ascii_lowercase(), is))
        .collect();
    for one in wanted.people.iter().take_while(|_| effort.spend(1)) {
        let is = match &one.who {
            Who::Id(id) => setup.people.get(id),
            Who::Address(address) => by_address.get(&address.to_ascii_lowercase()).copied(),
        };
        let Some(is) = is else { continue };
        for (name, is) in [
            ("given_name", &is.given_name),
            ("family_name", &is.family_name),
        ] {
            there.extend(is.as_deref().map(|is| ((one.spot, name), is)));
        }
    }
    there
}

/// What has the name that it had before, or else the one that the file gives it.
fn before_or_now<T>(
    before: Option<&At<String>>,
    now: &str,
    called: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    before
        .and_then(|name| called(&name.is))
        .or_else(|| called(now))
}

fn line<'a>(there: &mut There<'a>, wanted: Option<&WantedLook>, is: &'a Look) {
    if let Some((wanted, line)) = wanted.zip(is.line.as_deref()) {
        there.insert((wanted.spot, "line"), line);
    }
}
