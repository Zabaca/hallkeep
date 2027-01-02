//! What a rule would not take if it were new, and what is there already. A rule can be younger than what is
//! stored, and a file that was written from what is there has to be taken as it is. So what equals it is no
//! change, and only what is new is held against the rule, by whoever can look.

use std::collections::BTreeMap;

use hallkeep_core::{LoginCalled, Look, Setup, Spot, Wanted, WantedLook, Who, as_seen};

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

impl File {
    /// What is wrong with the file when this is there.
    pub fn new_faults(&self, setup: &Setup) -> Vec<Fault> {
        if self.doubts.is_empty() {
            return Vec::new();
        }
        let there = there(&self.wanted, setup);
        let is_there = |doubt: &&Doubt| {
            let stored = there.get(&doubt.of);
            stored.is_some_and(|stored| as_seen(stored) == doubt.is)
        };
        let new = self.doubts.iter().filter(|doubt| !is_there(doubt));
        new.map(|doubt| doubt.fault.clone()).collect()
    }
}

type There<'a> = BTreeMap<(Spot, &'static str), &'a str>;

/// What is stored in place of each title, name and line that the file can say, by where it stands in it.
fn there<'a>(wanted: &Wanted, setup: &'a Setup) -> There<'a> {
    let mut there = There::new();
    if let Some(organization) = &wanted.organization {
        there.insert(
            (organization.spot, "title"),
            &setup.settings.organization.title,
        );
        line(&mut there, organization.look.as_deref(), &setup.look);
    }
    for one in &wanted.groups {
        let called = |name: &str| setup.groups.values().find(|is| is.group.name == name);
        let before = one.renamed_from.as_ref();
        if let Some(is) = before
            .and_then(|name| called(&name.is))
            .or_else(|| called(&one.name))
        {
            there.insert((one.spot, "title"), &is.group.title);
            there.extend(
                is.group
                    .external_id
                    .as_deref()
                    .map(|id| ((one.spot, "external_id"), id)),
            );
        }
    }
    for one in &wanted.apps {
        let called = |name: &str| {
            let mut own = setup
                .apps
                .values()
                .filter_map(|is| Some((is, is.own.as_ref()?)));
            own.find(|(_, own)| own.app.name == name)
        };
        let before = one.renamed_from.as_ref();
        let Some((is, own)) = before
            .and_then(|name| called(&name.is))
            .or_else(|| called(&one.name))
        else {
            continue;
        };
        there.insert((one.spot, "title"), &own.app.title);
        line(&mut there, one.look.as_deref(), &own.look);
        for role in one.roles.iter().flatten() {
            let called = |name: &str| is.roles.values().find(|is| is.name == name);
            let before = role.renamed_from.as_ref();
            let is = before
                .and_then(|name| called(&name.is))
                .or_else(|| called(&role.name));
            there.extend(is.map(|is| ((role.spot, "title"), is.title.as_str())));
        }
    }
    for one in &wanted.people {
        let is = match &one.who {
            Who::Id(id) => setup.people.get(id),
            Who::Address(address) => {
                let mut people = setup.people.values();
                people.find(|is| is.address.eq_ignore_ascii_case(address))
            }
        };
        if let Some(is) = is {
            let parts = [
                ("given_name", &is.given_name),
                ("family_name", &is.family_name),
            ];
            let parts = parts
                .into_iter()
                .filter_map(|(name, is)| Some((name, is.as_deref()?)));
            there.extend(parts.map(|(name, is)| ((one.spot, name), is)));
        }
    }
    // One is named by its title, so it is there when one has that.
    for one in &wanted.outside_logins {
        let before = one
            .renamed_from
            .as_ref()
            .map(|before| (before.spot, &before.is));
        for (spot, called) in [Some((one.spot, &one.called)), before]
            .into_iter()
            .flatten()
        {
            let LoginCalled::Title(title) = called else {
                continue;
            };
            let mut logins = setup.outside_logins.values();
            let is = logins.find(|is| as_seen(&is.title) == *title);
            there.extend(is.map(|is| ((spot, "title"), is.title.as_str())));
        }
    }
    there
}

fn line<'a>(there: &mut There<'a>, wanted: Option<&WantedLook>, is: &'a Look) {
    if let Some((wanted, line)) = wanted.zip(is.line.as_deref()) {
        there.insert((wanted.spot, "line"), line);
    }
}
