//! What comes across, as a configuration file (ticket 16), whose plan is looked at like any other.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use hallkeep_config::values;
use hallkeep_config::write::{list, quoted, variable};
use hallkeep_core::Holder;

use crate::{Access, App, Connection, Moving, Secret, TheirApp, TheirGroup, TheirPerson, Why};

/// A file and what it does not say itself.
#[derive(Debug)]
pub struct File {
    /// It holds no secret.
    pub text: String,
    /// The secrets that it refers to, each by the name of the variable that it is to be in.
    pub secrets: BTreeMap<String, Secret>,
    /// The apps that no file can set as they are. The text names them too.
    pub without: Vec<TheirApp>,
}

/// Short names that are given out once each.
#[derive(Default)]
struct Names {
    taken: BTreeSet<String>,
    /// How often each was asked for, so that a thousand of one name are not tried one by one.
    asked: HashMap<String, usize>,
}

impl Names {
    fn take(&mut self, title: &str, else_: &str) -> String {
        let name = values::as_name(title).unwrap_or_else(|| else_.to_owned());
        let asked = self.asked.entry(name.clone()).or_default();
        loop {
            *asked += 1;
            let made = if *asked == 1 {
                name.clone()
            } else {
                // A name has 63 characters at most, all of them plain.
                let short: String = name.chars().take(50).collect();
                format!("{}-{asked}", short.trim_end_matches('-'))
            };
            if self.taken.insert(made.clone()) {
                return made;
            }
        }
    }
}

fn line(file: &mut String, name: &str, value: impl std::fmt::Display) {
    let _ = writeln!(file, "{name} = {value}");
}

fn texts(all: &[String]) -> String {
    list(&all.iter().map(|one| quoted(one)).collect::<Vec<_>>())
}

/// What people read. One that Hallkeep does not take is left out, and the short name stands for it.
fn title(file: &mut String, title: &str) {
    if let Ok(title) = values::title(title) {
        line(file, "title", quoted(&title));
    }
}

struct Writer<'a> {
    moving: &'a Moving,
    /// Whom an address stands for, and nobody else.
    people: BTreeMap<TheirPerson, &'a str>,
    groups: BTreeMap<TheirGroup, String>,
    /// The groups that are made for an app.
    made: BTreeMap<&'a TheirApp, String>,
}

impl Moving {
    /// For the organization of this short name. The people have to be members of it before, by the addresses
    /// that they have here: a file makes nobody. Whoever has no address of their own is not in it.
    pub fn file(&self, organization: &str) -> File {
        let shared: BTreeSet<_> = self
            .left
            .iter()
            .filter_map(|left| match &left.why {
                Why::SameAddress(who) => Some(who),
                _ => None,
            })
            .flatten()
            .collect();
        let people = self.people.iter().filter(|(id, _)| !shared.contains(id));
        let people = people.filter_map(|(id, one)| Some((*id, one.address.as_deref()?)));
        let mut names = Names::default();
        let groups = self.groups.iter();
        let groups = groups.map(|(id, group)| (*id, names.take(&group.title, "group")));
        let groups = groups.collect();
        let made = self.apps.iter().filter_map(|(id, app)| {
            let is_made = matches!(app.access, Access::Made { .. });
            is_made.then(|| (id, names.take(&format!("{}-people", id.0), "people")))
        });
        let made = made.collect();
        let writer = Writer {
            moving: self,
            people: people.collect(),
            groups,
            made,
        };
        writer.file(organization)
    }
}

impl Writer<'_> {
    fn file(&self, organization: &str) -> File {
        let mut text = format!(
            "# Read from an authentik {}. See what it would do with \"hallkeep plan\".\n# Not in it: the people, who have to be members before, and the ids by which the apps know them.\n\n[organization]\nname = {}\n",
            self.moving.version,
            quoted(organization)
        );
        for (id, group) in &self.moving.groups {
            if let Some(name) = self.groups.get(id) {
                let _ = writeln!(text, "\n[groups.{name}]");
                title(&mut text, &group.title);
                line(&mut text, "members", self.members(&group.members));
            }
        }
        for (id, app) in &self.moving.apps {
            if let (Some(name), Access::Made { who, from }) = (self.made.get(id), &app.access) {
                let _ = writeln!(text, "\n# Made for {}. {from}\n[groups.{name}]", id.0);
                title(&mut text, &format!("{}: who could open it", app.title));
                line(&mut text, "members", self.members(who));
            }
        }
        let mut names = Names::default();
        let mut hosts = BTreeSet::new();
        let mut secrets = BTreeMap::new();
        let mut without = Vec::new();
        for (id, app) in &self.moving.apps {
            let can_be_set = match &app.connection {
                Connection::Oidc(oidc) => !oidc.redirect_addresses.is_empty(),
                Connection::FrontCheck { host } => hosts.insert(host),
                Connection::Saml(_) | Connection::None => false,
            };
            if can_be_set {
                let name = names.take(&id.0, "app");
                self.app(&mut text, &mut secrets, &name, id, app);
            } else {
                let _ = writeln!(
                    text,
                    "\n# Not in it, since no file can set it as it is: {}",
                    id.0
                );
                without.push(id.clone());
            }
        }
        File {
            text,
            secrets,
            without,
        }
    }

    fn app(
        &self,
        text: &mut String,
        secrets: &mut BTreeMap<String, Secret>,
        name: &str,
        id: &TheirApp,
        app: &App,
    ) {
        text.push('\n');
        if let Access::Nobody { because, .. } = &app.access {
            for condition in because {
                let _ = writeln!(text, "# For nobody: {condition}.");
            }
        }
        for flow in &app.let_past {
            let _ = writeln!(
                text,
                "# Somebody said yes: the flow {flow} could turn people away before it."
            );
        }
        let _ = writeln!(text, "[apps.{name}]");
        title(text, &app.title);
        if let Some(address) = &app.launch_address {
            line(text, "launch_address", quoted(address));
        }
        if let Connection::Oidc(oidc) = &app.connection {
            line(text, "public", oidc.public);
            line(text, "redirect_addresses", texts(&oidc.redirect_addresses));
            if !oidc.logout_addresses.is_empty() {
                line(text, "logout_addresses", texts(&oidc.logout_addresses));
            }
            if let Some(address) = &oidc.tell_sign_out_address {
                line(text, "tell_sign_out_address", quoted(address));
            }
            line(text, "profile_in_id_token", oidc.told_in_id_token);
            line(text, "groups_in_id_token", oidc.told_in_id_token);
            line(text, "offline_access", oidc.offline_access);
            if let Some(secret) = &oidc.secret {
                let mut variable = variable(name, "SECRET");
                while secrets.contains_key(&variable) {
                    variable.push('_');
                }
                line(
                    text,
                    "secret",
                    format_args!("{{ variable = {} }}", quoted(&variable)),
                );
                secrets.insert(variable, secret.clone());
            }
        }
        line(text, "access", self.access(id, app));
        if let Connection::FrontCheck { host } = &app.connection {
            let _ = writeln!(text, "\n[apps.{name}.front_check]\nhost = {}", quoted(host));
        }
    }

    fn access(&self, id: &TheirApp, app: &App) -> String {
        let mut names: Vec<String> = match &app.access {
            Access::Nobody { .. } => Vec::new(),
            Access::Made { .. } => self.made.get(id).cloned().into_iter().collect(),
            Access::To(to) => to
                .iter()
                .filter_map(|holder| match holder {
                    Holder::Group(group) => self.groups.get(group).cloned(),
                    Holder::Person(person) => self.people.get(person).map(|one| (*one).to_owned()),
                })
                .collect(),
        };
        names.sort();
        texts(&names)
    }

    fn members(&self, who: &BTreeSet<TheirPerson>) -> String {
        let named = who.iter().filter_map(|person| self.people.get(person));
        let mut named: Vec<_> = named.map(|address| (*address).to_owned()).collect();
        named.sort();
        texts(&named)
    }
}

#[cfg(test)]
mod tests;
