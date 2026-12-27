//! What comes across, as a configuration file (ticket 16), whose plan is looked at like any other.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use hallkeep_config::write::{list, quoted, variable};
use hallkeep_config::{LONGEST, values};
use hallkeep_core::Holder;

use crate::{
    Access, App, Connection, Difference, Differs, Frozen, Group, Moving, Said, Secret, TheirApp,
    TheirGroup, TheirPerson, Why,
};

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

/// Why there is no file.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoFile {
    /// It must never be, and is a fault of Hallkeep or a change there in between.
    #[error("Somebody could open an app here and not there: {} in all, the first of them in {}.", .0.len(), .0.first().map(|one| one.app.0.as_str()).unwrap_or_default())]
    GetsIn(Vec<Difference>),
    #[error("Several groups would have the same name here: {}.", .0.join(", "))]
    SameName(Vec<String>),
    #[error("The file would be {0} bytes long, and a plan reads {LONGEST}.")]
    TooLong(usize),
}

impl NoFile {
    pub fn code(&self) -> &'static str {
        match self {
            Self::GetsIn(_) => "authentik_gets_in",
            Self::SameName(_) => "authentik_same_name",
            Self::TooLong(_) => "authentik_file_too_long",
        }
    }

    pub fn fix(&self) -> &'static str {
        match self {
            Self::GetsIn(_) => {
                "Read it again when nobody works on authentik. If it stays, tell us what that app's access is."
            }
            Self::SameName(_) => {
                "Give all but one of them another name in authentik, and read it again. The report says which they are."
            }
            Self::TooLong(_) => {
                "Give an app that is open to everybody but some, or to whoever is in several groups, to one group in authentik first. Then the file does not need a list of people for it."
            }
        }
    }
}

/// Short names that are given out once each.
#[derive(Default)]
pub(crate) struct Names {
    taken: BTreeSet<String>,
    /// How often each was asked for, so that a thousand of one name are not tried one by one.
    asked: HashMap<String, usize>,
}

impl Names {
    /// A name for each, in their order. An app that makes `admins` its admins goes by the name alone, so
    /// what is called that already keeps it, then comes what differs by capital letters alone, and nobody
    /// is given a number that is the name of another.
    fn take<'t>(&mut self, titles: impl Iterator<Item = &'t str>, else_: &str) -> Vec<String> {
        let mut wanted: Vec<_> = titles
            .enumerate()
            .map(|(at, title)| {
                let name = values::as_name(title).unwrap_or_else(|| else_.to_owned());
                let far = (name != title, name != title.to_lowercase());
                (far, at, name)
            })
            .collect();
        wanted.sort();
        let mut given = BTreeMap::new();
        wanted.retain(|(_, at, name)| {
            let is_free = self.taken.insert(name.clone());
            if is_free {
                given.insert(*at, name.clone());
            }
            !is_free
        });
        for (_, at, name) in wanted {
            let made = self.numbered(&name);
            given.insert(at, made);
        }
        given.into_values().collect()
    }

    fn numbered(&mut self, name: &str) -> String {
        // A name has 63 characters at most, all of them plain.
        let short: String = name.chars().take(50).collect();
        let asked = self.asked.entry(short.clone()).or_insert(1);
        loop {
            *asked += 1;
            let made = format!("{}-{asked}", short.trim_end_matches('-'));
            if self.taken.insert(made.clone()) {
                return made;
            }
        }
    }
}

/// What each group is called in the file, and so to the apps that ask for somebody's groups.
pub(crate) fn group_names(
    names: &mut Names,
    groups: &BTreeMap<TheirGroup, Group>,
) -> BTreeMap<TheirGroup, String> {
    let titles = groups.values().map(|group| group.title.as_str());
    groups
        .keys()
        .copied()
        .zip(names.take(titles, "group"))
        .collect()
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
    /// The one for each app that has one made.
    made_for: BTreeMap<&'a TheirApp, String>,
    made: Vec<Made<'a>>,
}

/// A group that is made for those who could open an app.
struct Made<'a> {
    name: String,
    title: String,
    who: &'a BTreeSet<TheirPerson>,
    from: Frozen,
    /// More than one when they are open to everybody: 5,000 people in the group of each of ten apps would be
    /// more than a file may be.
    apps: Vec<&'a TheirApp>,
}

fn made(apps: &BTreeMap<TheirApp, App>) -> Vec<Made<'_>> {
    let mut to_all: Vec<Made> = Vec::new();
    let mut others = Vec::new();
    for (id, app) in apps {
        let Access::Made { who, from } = &app.access else {
            continue;
        };
        let is_to_all = *from == Frozen::OpenToAll;
        if is_to_all && let Some(made) = to_all.iter_mut().find(|made| made.who == who) {
            made.apps.push(id);
            continue;
        }
        let (name, title) = if is_to_all {
            let title = "Everybody from authentik".to_owned();
            ("everybody-from-authentik".to_owned(), title)
        } else {
            let title = format!("{}: who could open it", app.title);
            (format!("{}-people", id.0), title)
        };
        let made = Made {
            name,
            title,
            who,
            from: *from,
            apps: vec![id],
        };
        if is_to_all {
            to_all.push(made);
        } else {
            others.push(made);
        }
    }
    to_all.append(&mut others);
    to_all
}

impl Moving {
    /// For the organization of this short name. The people have to be members of it before, by the addresses
    /// that they have here: a file makes nobody. Whoever has no address of their own is not in it.
    ///
    /// There is none when somebody could open an app here whom authentik itself turns away, so it takes its
    /// answer ([`crate::Authentik::says`]).
    pub fn file(&self, organization: &str, said: &Said) -> Result<File, NoFile> {
        let gets_in = self.against(said).into_iter();
        let gets_in: Vec<_> = gets_in.filter(|one| one.is == Differs::GetsIn).collect();
        if !gets_in.is_empty() {
            return Err(NoFile::GetsIn(gets_in));
        }
        let alike = self
            .left
            .iter()
            .filter(|left| matches!(left.why, Why::SameName(_)));
        let alike: Vec<_> = alike.map(|left| left.called.clone()).take(5).collect();
        if !alike.is_empty() {
            return Err(NoFile::SameName(alike));
        }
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
        let groups = group_names(&mut names, &self.groups);
        let mut made = made(&self.apps);
        let given = names.take(made.iter().map(|made| made.name.as_str()), "people");
        for (made, name) in made.iter_mut().zip(given) {
            made.name = name;
        }
        let writer = Writer {
            moving: self,
            people: people.collect(),
            groups,
            made_for: made
                .iter()
                .flat_map(|made| made.apps.iter().map(|app| (*app, made.name.clone())))
                .collect(),
            made,
        };
        let file = writer.file(organization);
        if file.text.len() > LONGEST {
            return Err(NoFile::TooLong(file.text.len()));
        }
        Ok(file)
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
        for made in &self.made {
            let apps: Vec<_> = made.apps.iter().map(|app| app.0.as_str()).collect();
            let apps = apps.join(", ");
            let _ = writeln!(
                text,
                "\n# Made for {apps}. {}\n[groups.{}]",
                made.from, made.name
            );
            title(&mut text, &made.title);
            line(&mut text, "members", self.members(made.who));
        }
        let apps = self.moving.apps.keys();
        let names = Names::default().take(apps.map(|app| app.0.as_str()), "app");
        let mut hosts = BTreeSet::new();
        let mut secrets = BTreeMap::new();
        let mut without = Vec::new();
        for ((id, app), name) in self.moving.apps.iter().zip(names) {
            let can_be_set = match &app.connection {
                Connection::Oidc(oidc) => !oidc.redirect_addresses.is_empty(),
                Connection::FrontCheck { host } => hosts.insert(host),
                Connection::Saml(_) | Connection::None => false,
            };
            if can_be_set {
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
            Access::Made { .. } => self.made_for.get(id).cloned().into_iter().collect(),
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
