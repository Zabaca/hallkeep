//! What comes across, as configuration files (ticket 16), whose plans are looked at like any other.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use hallkeep_config::write::{list, quoted};
use hallkeep_config::{LONGEST, values};
use hallkeep_core::Holder;

use crate::{
    Access, App, Connection, Difference, Differs, Frozen, Group, Moving, Said, TheirApp,
    TheirGroup, TheirPerson, Why,
};

/// What comes across, as far as files can set it: the groups first, then each app by itself, so that one
/// app can move after another. None of them holds a secret or refers to one.
#[derive(Debug)]
pub struct Files {
    /// In the order in which they are applied.
    pub all: Vec<File>,
    /// The apps that no file can set as they are.
    pub without: Vec<TheirApp>,
}

#[derive(Debug)]
pub struct File {
    /// Such as `app-wiki.toml`, by which Hallkeep keeps what it sets.
    pub name: String,
    pub text: String,
    /// The app that it is for, and what that is called in it. None for one with groups.
    pub app: Option<(TheirApp, String)>,
}

/// Why there is no file.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoFile {
    /// It must never be, and is a fault of Hallkeep or a change there in between.
    #[error("Somebody could open an app here and not there: {} in all, the first of them in {}.", .0.len(), .0.first().map(|one| one.app.0.as_str()).unwrap_or_default())]
    GetsIn(Vec<Difference>),
    #[error("Several groups would have the same name here: {}.", .0.join(", "))]
    SameName(Vec<String>),
    #[error("The file {0} would be {1} bytes long, and a plan reads {LONGEST}.")]
    TooLong(String, usize),
}

impl NoFile {
    pub fn code(&self) -> &'static str {
        match self {
            Self::GetsIn(_) => "authentik_gets_in",
            Self::SameName(_) => "authentik_same_name",
            Self::TooLong(..) => "authentik_file_too_long",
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
            Self::TooLong(..) => {
                "It has a list of very many people. If it is an app's, give the app to one group in authentik first, and it needs no list."
            }
        }
    }
}

/// What the group for the apps that are open to everybody is called, unless one has that name.
const EVERYBODY: &str = "everybody-from-authentik";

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
    /// What every file has at its top.
    begins: String,
    /// Whom an address stands for, and nobody else.
    people: BTreeMap<TheirPerson, &'a str>,
    groups: BTreeMap<TheirGroup, String>,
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

impl Made<'_> {
    /// Whether it is in the file of the groups, and not in that of its app.
    fn is_shared(&self) -> bool {
        self.from == Frozen::OpenToAll
    }
}

fn made<'a>(apps: impl Iterator<Item = (&'a TheirApp, &'a App)>) -> Vec<Made<'a>> {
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
            (EVERYBODY.to_owned(), title)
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
    /// What each app is called here. It is the short name that it has there wherever Hallkeep takes that.
    pub fn app_names(&self) -> BTreeMap<TheirApp, String> {
        let apps = self.apps.keys();
        let names = Names::default().take(apps.map(|app| app.0.as_str()), "app");
        self.apps.keys().cloned().zip(names).collect()
    }

    /// For the organization of this short name. The people have to be members of it before, by the addresses
    /// that they have here: a file makes nobody. `people` are those that are named, such as [`Self::reached`].
    ///
    /// There is none when somebody could open an app here whom authentik itself turns away, so it takes its
    /// answer ([`crate::Authentik::says`]).
    pub fn files<'a>(
        &'a self,
        organization: &str,
        said: &Said,
        people: BTreeMap<TheirPerson, &'a str>,
    ) -> Result<Files, NoFile> {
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
        let mut hosts = BTreeSet::new();
        let mut without = Vec::new();
        let mut apps = Vec::new();
        for (id, app) in &self.apps {
            let can_be_set = match &app.connection {
                Connection::Oidc(oidc) => !oidc.redirect_addresses.is_empty(),
                Connection::FrontCheck { host } => hosts.insert(host),
                Connection::Saml(_) | Connection::None => false,
            };
            if can_be_set {
                apps.push((id, app));
            } else {
                without.push(id.clone());
            }
        }
        let mut names = Names::default();
        let groups = group_names(&mut names, &self.groups);
        let mut made = made(apps.iter().copied());
        let given = names.take(made.iter().map(|made| made.name.as_str()), "people");
        for (made, name) in made.iter_mut().zip(given) {
            made.name = name;
        }
        let writer = Writer {
            moving: self,
            begins: format!(
                "# Read from an authentik {}. See what it would do with \"hallkeep plan\".\n\n[organization]\nname = {}\n",
                self.version,
                quoted(organization)
            ),
            people,
            groups,
            made,
        };
        let mut all = writer.groups();
        let named = self.app_names();
        for (id, app) in apps {
            if let Some(name) = named.get(id) {
                all.push(File {
                    name: format!("app-{name}.toml"),
                    text: writer.app(name, id, app),
                    app: Some((id.clone(), name.clone())),
                });
            }
        }
        if let Some(long) = all.iter().find(|file| file.text.len() > LONGEST) {
            return Err(NoFile::TooLong(long.name.clone(), long.text.len()));
        }
        Ok(Files { all, without })
    }

    /// Whom an address stands for, and nobody else.
    pub fn reached(&self) -> BTreeMap<TheirPerson, &str> {
        let shared = self.left.iter().filter_map(|left| match &left.why {
            Why::SameAddress(who) => Some(who),
            _ => None,
        });
        let shared: BTreeSet<_> = shared.flatten().collect();
        let people = self.people.iter().filter(|(id, _)| !shared.contains(id));
        people
            .filter_map(|(id, one)| Some((*id, one.address.as_deref()?)))
            .collect()
    }
}

impl Writer<'_> {
    /// One file, or as many as it takes. Which group is in which does not matter to Hallkeep.
    fn groups(&self) -> Vec<File> {
        let mut parts = Vec::new();
        for (id, group) in &self.moving.groups {
            if let Some(name) = self.groups.get(id) {
                let mut part = format!("\n[groups.{name}]\n");
                title(&mut part, &group.title);
                line(&mut part, "external_id", quoted(&id.0.to_string()));
                line(&mut part, "members", self.members(&group.members));
                parts.push(part);
            }
        }
        let shared = self.made.iter().filter(|made| made.is_shared());
        parts.extend(shared.map(|made| self.made(made)));
        let mut texts: Vec<String> = Vec::new();
        for part in parts {
            match texts.last_mut() {
                Some(text) if text.len() + part.len() <= LONGEST => text.push_str(&part),
                _ => texts.push(format!("{}{part}", self.begins)),
            }
        }
        let texts = texts.into_iter().enumerate();
        let files = texts.map(|(at, text)| File {
            name: if at == 0 {
                "groups.toml".to_owned()
            } else {
                format!("groups-{}.toml", at + 1)
            },
            text,
            app: None,
        });
        files.collect()
    }

    fn made(&self, made: &Made) -> String {
        let apps: Vec<_> = made.apps.iter().map(|app| app.0.as_str()).collect();
        let apps = apps.join(", ");
        let mut text = format!(
            "\n# Made for {apps}. {}\n[groups.{}]\n",
            made.from, made.name
        );
        title(&mut text, &made.title);
        line(&mut text, "members", self.members(made.who));
        text
    }

    fn app(&self, name: &str, id: &TheirApp, app: &App) -> String {
        let mut text = self.begins.clone();
        let own = self.made.iter().filter(|made| !made.is_shared());
        for made in own.filter(|made| made.apps.contains(&id)) {
            text.push_str(&self.made(made));
        }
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
        title(&mut text, &app.title);
        if let Some(address) = &app.launch_address {
            line(&mut text, "launch_address", quoted(address));
        }
        if let Connection::Oidc(oidc) = &app.connection {
            line(&mut text, "public", oidc.public);
            line(
                &mut text,
                "redirect_addresses",
                texts(&oidc.redirect_addresses),
            );
            if !oidc.logout_addresses.is_empty() {
                line(&mut text, "logout_addresses", texts(&oidc.logout_addresses));
            }
            if let Some(address) = &oidc.tell_sign_out_address {
                line(&mut text, "tell_sign_out_address", quoted(address));
            }
            line(&mut text, "profile_in_id_token", oidc.told_in_id_token);
            line(&mut text, "groups_in_id_token", oidc.told_in_id_token);
            line(&mut text, "offline_access", oidc.offline_access);
            if !oidc.public {
                let _ = writeln!(
                    text,
                    "# The secret that it has there does not come. \"hallkeep app new-secret {name}\" makes one."
                );
            }
        }
        line(&mut text, "access", self.access(id, app));
        if let Connection::FrontCheck { host } = &app.connection {
            let _ = writeln!(text, "\n[apps.{name}.front_check]\nhost = {}", quoted(host));
        }
        text
    }

    fn access(&self, id: &TheirApp, app: &App) -> String {
        let mut names: Vec<String> = match &app.access {
            Access::Nobody { .. } => Vec::new(),
            Access::Made { .. } => {
                let made = self.made.iter().filter(|made| made.apps.contains(&id));
                made.map(|made| made.name.clone()).collect()
            }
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
