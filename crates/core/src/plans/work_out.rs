//! From what a file asks for and what is there to what has to be done.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write;

use time::OffsetDateTime;

use super::effort::Effort;
use super::opens::openings;
use super::{
    About, AppMade, AppThere, At, Does, Effect, Elsewhere, FrontCheckThere, GrantThere, GroupThere,
    KeyThere, Kind, MOST_NAMED, MOST_WAYS, Mark, Misfit, Misfits, Outlasting, OwnApp, People,
    PlanEntry, PlanFailure, PlanFault, Planned, SamlPlanned, SamlSaid, Setup, Spot, Step, Tells,
    TemplateLeft, There, ToTake, Wanted, WantedAccess, WantedApp, WantedAppRole, WantedFrontCheck,
    WantedGroup, WantedLook, WantedOpenedApp, WantedOrganization, WantedPerson, WantedProvisioning,
    WantedRole, WantedRules, WantedSaml, WantedSignUp, Who,
};
use crate::manage::Setter;
use crate::{
    AccessId, App, AppChange, AppConnection, AppId, AppRole, AppRoleChange, AppRow, Change,
    ForGood, FrontCheck, FrontCheckChange, Group, GroupChange, GroupId, Holder, KeyLowered,
    MOST_APP_ROLES, MemberChange, MembershipId, Mention, NewApp, NewAppRole, NewFrontCheck,
    NewGroup, NewPicture, NewSamlApp, OidcConnection, OrganizationFailure, OrganizationId,
    PictureOf, Role, RoleId, RolesToTake, RulesFault, SIGN_UP_OPEN, SamlChange, SamlConnection,
    SamlDoes, Settings, SettingsChange, SignUpRulesChange, SignUpThere, back_address, highest,
    saml, within_makers,
};

fn said(is: &Option<At<bool>>) -> Option<bool> {
    is.as_ref().map(|is| is.is)
}

fn mention_of(role: &AppRole) -> Mention<RoleId> {
    Mention {
        id: role.id,
        name: role.name.clone(),
        title: role.title.clone(),
    }
}

fn roles_of(there: &AppThere) -> RolesToTake {
    RolesToTake::of(there.roles.values().map(mention_of).collect())
}

/// How many names a fault gives to choose from.
const NAMES_TOLD: usize = 200;
/// How many faults are kept. The others are counted: a file can have one for every few letters.
const FAULTS_KEPT: usize = 100;
/// How many bytes a plan says and keeps at most of what it does. One that sets up 200 apps for 5000
/// people says a third of this.
const MOST_SAID: usize = 4 * 1024 * 1024;
/// How many bytes of it are for the people who gain or lose an app. Beyond that only the first few of
/// each app are named.
const ROOM_FOR_PEOPLE: usize = 1024 * 1024;

/// What would make the organization as the file wants it. Everything is judged by how it is in the
/// end, so a file can name an owner in the place of another. What the database alone knows is judged
/// there: whether an owner has the means to come in, and whether another organization has a host.
///
/// `now` is when it is worked out. Whoever may read may ask for this with any file, so no step of it
/// takes more than about the size of the file and of the organization, but for one: who can open each
/// app takes as much as there are people in all that has access to it. `effort` is what ends that.
pub fn work_out(
    was: &Setup,
    wanted: &Wanted,
    now: OffsetDateTime,
    effort: &mut Effort,
) -> Result<Planned, PlanFailure> {
    let mut by_address: HashMap<String, Vec<MembershipId>> = HashMap::new();
    for (id, person) in &was.people {
        let address = person.address.to_ascii_lowercase();
        by_address.entry(address).or_default().push(*id);
    }
    let groups = was.groups.iter();
    let own = was.apps.iter().filter(|(_, there)| there.own.is_some());
    let mut work = Work {
        was,
        wanted,
        now,
        by_address,
        groups_there: groups
            .map(|(id, there)| (&*there.group.name, *id))
            .collect(),
        apps_there: own
            .map(|(id, there)| (&*there.row.name.name, *id))
            .collect(),
        groups_now: HashMap::new(),
        is: was.clone(),
        steps: Vec::new(),
        tells: Tells::default(),
        made: Vec::new(),
        marks: BTreeSet::new(),
        kept: Vec::new(),
        said_of: BTreeSet::new(),
        named: BTreeSet::new(),
        seen: BTreeMap::new(),
        looked: BTreeSet::new(),
        answered_at: Vec::new(),
        faults: Misfits::default(),
        room: Room(Some(MOST_SAID)),
        effort,
    };
    if let Some(organization) = &wanted.organization {
        work.organization(organization);
    }
    if let Some(rules) = &wanted.rules {
        work.rules(rules);
    }
    let groups: Vec<_> = wanted
        .groups
        .iter()
        .map(|one| work.find_group(one))
        .collect();
    let apps: Vec<_> = wanted.apps.iter().map(|one| work.find_app(one)).collect();
    // Nothing rests on these, and what is not named any more is known only once they are taken.
    for one in &wanted.people {
        work.names_of(one);
    }
    // First what goes, so that nothing else of the file can rest on it.
    work.not_named_any_more();
    for (group, id) in wanted.groups.iter().zip(groups) {
        if let Some(id) = id {
            work.group(group, id);
        }
    }
    work.outside_ids();
    let groups = work.is.groups.values().map(|there| &there.group);
    work.groups_now = groups.map(|group| (group.name.clone(), group.id)).collect();
    for (app, id) in wanted.apps.iter().zip(apps) {
        if let Some(id) = id {
            work.app(app, id);
        }
    }
    work.hosts();
    work.answer_addresses();
    work.same_ids();
    for app in &wanted.opened_apps {
        work.opened_app(app);
    }
    for role in &wanted.roles {
        work.role(role);
    }
    work.owners();
    work.keys();
    work.effects();
    work.done()
}

/// What there is already of something that a file names.
#[derive(Clone, Copy)]
enum Found<I> {
    There(I),
    New(I),
}

struct Work<'a> {
    was: &'a Setup,
    wanted: &'a Wanted,
    now: OffsetDateTime,
    by_address: HashMap<String, Vec<MembershipId>>,
    /// The groups and the organization's own apps by their names, as they are there...
    groups_there: HashMap<&'a str, GroupId>,
    apps_there: HashMap<&'a str, AppId>,
    /// ...and the groups by the names that they have in the end.
    groups_now: HashMap<String, GroupId>,
    /// As it becomes.
    is: Setup,
    steps: Vec<Step>,
    tells: Tells,
    made: Vec<AppMade>,
    /// What a change for once names and a file sets, by its place.
    kept: Vec<(String, Spot, String)>,
    marks: BTreeSet<Mark>,
    /// Whose first and last names were said already.
    said_of: BTreeSet<MembershipId>,
    named: BTreeSet<MembershipId>,
    seen: BTreeMap<String, String>,
    /// The groups and the apps that were looked at already.
    looked: BTreeSet<Mark>,
    /// The apps with SAML that get another id or address, and where the file says so.
    answered_at: Vec<(AppId, Spot, String)>,
    faults: Misfits,
    /// What is left of what the plan can say.
    room: Room,
    effort: &'a mut Effort,
}

/// How many bytes a plan can still say, and none once there was too little.
struct Room(Option<usize>);

impl Room {
    /// Takes so many, and says whether they were there.
    fn take(&mut self, bytes: usize) -> bool {
        self.0 = self.0.and_then(|left| left.checked_sub(bytes));
        !self.is_over()
    }

    fn is_over(&self) -> bool {
        self.0.is_none()
    }
}

/// An entry about something with a short name and a title.
fn entry(does: Does, kind: Kind, at: String, name: &str, title: &str) -> PlanEntry {
    PlanEntry {
        does,
        kind,
        at,
        name: name.to_owned(),
        title: title.to_owned(),
        of: None,
        role: None,
        changes: Vec::new(),
        who: Vec::new(),
        for_good: ForGood::default(),
        by_saml: false,
    }
}

/// What stands around each text when it is kept or said.
const AROUND: usize = 20;

/// About how many bytes these take.
fn bytes<'a>(texts: impl IntoIterator<Item = &'a String>) -> usize {
    texts.into_iter().map(|text| AROUND + text.len()).sum()
}

fn texts_of(about: &About) -> [&String; 2] {
    match about {
        About::Group {
            title: one,
            name: other,
        }
        | About::Person {
            name: one,
            address: other,
        } => [one, other],
    }
}

fn size(entry: &PlanEntry) -> usize {
    let changes = entry.changes.iter();
    let changes = changes.flat_map(|one| [&one.field, &one.from, &one.to]);
    let own = [&entry.at, &entry.name, &entry.title];
    bytes(
        own.into_iter()
            .chain(changes)
            .chain(entry.who.iter().flat_map(texts_of)),
    )
}

/// An address or an outside id as a file has it, where empty text takes it away.
fn or_none(text: &str) -> Option<String> {
    Some(text.to_owned()).filter(|text| !text.is_empty())
}

/// The names of settings as they are in a file, which has no part for OpenID Connect.
fn as_in_file(changes: Vec<Change>) -> Vec<Change> {
    let named = changes.into_iter().map(|change| {
        let field = match change.field.as_str() {
            saml::field::NUMBERS => "saml.addresses.number".to_owned(),
            saml::field::ATTRIBUTE => "saml.attributes".to_owned(),
            field => match field.strip_prefix("saml.name_") {
                Some(name) => format!("saml.naming.{name}"),
                None => field.trim_start_matches("oidc.").to_owned(),
            },
        };
        Change { field, ..change }
    });
    named.collect()
}

/// The name of the template that an app of the file is made from.
fn template_of(wanted: &WantedApp) -> Option<String> {
    wanted.of_template.as_ref()?.template.clone()
}

/// That it is another account, as a setting of its own: no connection holds it.
fn another_account(is_said: bool) -> Option<Change> {
    is_said.then(|| Change {
        field: "saml.another_account".to_owned(),
        from: String::new(),
        to: "true".to_owned(),
    })
}

/// Whether an app that takes answers as `was` takes them has to be changed too, or tells its people apart by
/// something else, or is told less of them.
fn stops_with_saml(was: &SamlConnection, is: &SamlConnection) -> bool {
    was.id != is.id
        || was.signed != is.signed
        || was.naming != is.naming
        || (!was.checks_requests && is.checks_requests)
        || (was.answers_anyway && !is.answers_anyway)
        || !was.addresses.iter().all(|one| is.has_address(&one.address))
        || !was
            .certificates
            .iter()
            .all(|one| is.certificates.contains(one))
        || !was.attributes.iter().all(|one| is.attributes.contains(one))
}

fn place_of_group(name: &str) -> String {
    format!("groups.{name}")
}

fn place_of_app(name: &str) -> String {
    format!("apps.{name}")
}

fn place_of_opened(id: AppId) -> String {
    format!("opened_apps.{id}")
}

impl Work<'_> {
    fn fault(&mut self, spot: Spot, at: &str, why: Misfit) {
        self.faults.count += 1;
        if self.faults.first.len() < FAULTS_KEPT {
            self.faults.first.push(PlanFault {
                spot,
                at: at.to_owned(),
                why,
            });
        }
    }

    fn tell(&mut self, step: Step, entry: PlanEntry) {
        self.steps.push(step);
        self.tell_of(entry);
    }

    fn tell_of(&mut self, entry: PlanEntry) {
        if self.is_room_for(&entry) {
            self.tells.changes.push(entry);
        }
    }

    fn stays(&mut self, entry: PlanEntry) {
        if self.is_room_for(&entry) {
            self.tells.left.push(entry);
        }
    }

    /// What there is no room for is left out, and in the end the plan is refused. What is wrong with the
    /// file is found and told all the same.
    fn is_room_for(&mut self, entry: &PlanEntry) -> bool {
        self.room.take(size(entry))
    }

    /// Whether to go on, after so many steps more.
    fn goes_on(&mut self, steps: usize) -> bool {
        self.effort.spend(steps)
    }

    /// Takes something for this file. Refused when another has it.
    fn mark(&mut self, mark: Mark, spot: Spot, at: &str) {
        if self.wanted.once {
            if let Some(file) = self.was.marks.get(&mark) {
                self.kept.push((at.to_owned(), spot, file.clone()));
            }
            return;
        }
        match self.was.marks.get(&mark) {
            Some(file) if !self.is_ours(file) => {
                let file = file.clone();
                self.fault(spot, at, Misfit::SetByFile(file));
            }
            Some(file) if *file == self.wanted.file => {}
            Some(file) => {
                let from = (file.clone(), 0);
                self.tells.takes_from.get_or_insert(from).1 += 1;
            }
            None => self.tells.takes_up += 1,
        }
        self.marks.insert(mark);
    }

    /// Whether what this file sets is what the plan is about: its own, or that of the one it follows.
    fn is_ours(&self, file: &str) -> bool {
        !self.wanted.once
            && (file == self.wanted.file || self.wanted.takes_over.as_deref() == Some(file))
    }

    /// Notes something that the plan rests on, as it is.
    fn looked_at(&mut self, at: String, what: Option<String>, mark: Option<Mark>) {
        let file = mark.and_then(|mark| self.was.marks.get(&mark));
        let what = format!("{what:?} {file:?}");
        self.effort.keep(bytes([&at, &what]));
        self.seen.insert(at, what);
    }

    fn look_at_group(&mut self, id: GroupId) {
        if self.looked.insert(Mark::Group(id))
            && let Some(there) = self.was.groups.get(&id)
        {
            // There can be very many, so each is as short as it can be.
            let mut is = format!("{:?} ", there.group);
            for member in &there.members {
                let _ = write!(is, "{:x}", member.as_uuid().as_simple());
            }
            self.looked_at(
                place_of_group(&there.group.name),
                Some(is),
                Some(Mark::Group(id)),
            );
        }
    }

    fn look_at_app(&mut self, id: AppId) {
        if self.looked.insert(Mark::App(id))
            && let Some(there) = self.was.apps.get(&id)
        {
            let name = &there.row.name.name;
            let (at, mark) = if there.own.is_some() {
                (place_of_app(name), Mark::App(id))
            } else {
                (place_of_opened(id), Mark::OpenedApp(id))
            };
            let front_check = self.was.marks.get(&Mark::FrontCheck(id));
            let there = format!("{there:?} {front_check:?}");
            self.looked_at(at, Some(there), Some(mark));
        }
    }

    fn about_person(&self, id: MembershipId) -> About {
        let (name, address) = self.was.people.get(&id).map_or_else(
            || (id.to_string(), String::new()),
            |person| (person.name.clone(), person.address.clone()),
        );
        About::Person { name, address }
    }

    fn about(&self, to: &Holder<MembershipId, GroupId>) -> About {
        match to {
            Holder::Person(person) => self.about_person(*person),
            Holder::Group(id) => {
                let group = self.is.groups.get(id).or_else(|| self.was.groups.get(id));
                let (title, name) = group.map_or_else(
                    || (id.to_string(), id.to_string()),
                    |there| (there.group.title.clone(), there.group.name.clone()),
                );
                About::Group { title, name }
            }
        }
    }

    /// The person whom a file names.
    fn person(&mut self, who: &At<Who>, at: &str) -> Option<MembershipId> {
        self.goes_on(1);
        let one;
        let found = match &who.is {
            Who::Id(id) => {
                one = [*id];
                self.was.people.contains_key(id).then_some(&one[..])
            }
            Who::Address(address) => {
                let found = self.by_address.get(&address.to_ascii_lowercase());
                // Two are too many already.
                found.map(|found| found.get(..2).unwrap_or(found))
            }
        };
        let found = found.map(<[_]>::to_vec);
        let key = match &who.is {
            Who::Id(id) => format!("people.{id}"),
            Who::Address(address) => format!("people.{}", address.to_ascii_lowercase()),
        };
        self.looked_at(key, found.as_ref().map(|found| format!("{found:?}")), None);
        let named = || match &who.is {
            Who::Id(id) => id.to_string(),
            Who::Address(address) => address.clone(),
        };
        match found.as_deref() {
            Some([only]) => {
                self.named.insert(*only);
                Some(*only)
            }
            Some([_, ..]) => {
                self.fault(who.spot, at, Misfit::SeveralHere(named()));
                None
            }
            _ => {
                self.fault(who.spot, at, Misfit::NobodyHere(named()));
                None
            }
        }
    }

    /// Somebody's first and last name, which is all that a file says of a person.
    fn names_of(&mut self, wanted: &WantedPerson) {
        let (at, named) = match &wanted.who {
            Who::Id(id) => (format!("people.{id}"), id.to_string()),
            Who::Address(address) => {
                let at = format!("people.{}", address.to_ascii_lowercase());
                (at, address.clone())
            }
        };
        let who = At {
            spot: wanted.spot,
            is: wanted.who.clone(),
        };
        let Some(id) = self.person(&who, &at) else {
            return;
        };
        // By the address and by the id, or in other capitals.
        if !self.said_of.insert(id) {
            self.fault(wanted.spot, &at, Misfit::PersonTwice(named));
            return;
        }
        self.mark(Mark::Person(id), wanted.spot, &at);
        let Some(there) = self.was.people.get(&id) else {
            return;
        };
        let is = format!("{:?}", (&there.given_name, &there.family_name));
        self.looked_at(format!("{at}.names"), Some(is), Some(Mark::Person(id)));
        let change = MemberChange {
            given_name: wanted.given_name.as_deref().map(or_none),
            family_name: wanted.family_name.as_deref().map(or_none),
            ..MemberChange::default()
        };
        let mut becomes = there.clone();
        let mut changes = Vec::new();
        let mut set = Setter(&mut changes);
        set.maybe("given_name", &mut becomes.given_name, &change.given_name);
        set.maybe("family_name", &mut becomes.family_name, &change.family_name);
        if changes.is_empty() {
            return;
        }
        // What an owner is called is also what whoever runs the machine finds them by.
        self.tells.needs_owner |= there.roles.contains(&Role::Owner);
        let entry = PlanEntry {
            changes,
            ..entry(Does::Change, Kind::Person, at, &there.address, &there.name)
        };
        if let Some(person) = self.is.people.get_mut(&id) {
            *person = becomes;
        }
        self.tell(Step::ChangePerson(id, change), entry);
    }

    /// All of the people whom a file names, once each.
    fn people(&mut self, who: &[At<Who>], at: &str) -> BTreeSet<MembershipId> {
        who.iter().filter_map(|one| self.person(one, at)).collect()
    }

    fn organization(&mut self, wanted: &WantedOrganization) {
        let at = "organization";
        let was = &self.was.settings;
        // Every file can say which organization it is for, and sets nothing with that.
        if wanted.title.is_some() || wanted.audit_kept_days.is_some() || wanted.look.is_some() {
            self.mark(Mark::Organization, wanted.spot, at);
            let look = wanted.look.as_ref().map(|_| &self.was.look);
            let is = Some(format!("{was:?} {look:?}"));
            self.looked_at(at.to_owned(), is, Some(Mark::Organization));
        } else {
            let is = Some(was.organization.name.clone());
            self.looked_at(format!("{at}.name"), is, None);
        }
        if let Some(name) = &wanted.name
            && name.is != was.organization.name
        {
            let is = was.organization.name.clone();
            self.fault(
                name.spot,
                "organization.name",
                Misfit::OtherOrganization(is),
            );
            return;
        }
        if let Some(look) = &wanted.look {
            let of = &self.was.settings.organization;
            let entry = entry(
                Does::Change,
                Kind::Organization,
                format!("{at}.look"),
                &of.name,
                &of.title,
            );
            self.look(None, look, entry);
        }
        let about = |changes, is: &Settings| PlanEntry {
            changes,
            ..entry(
                Does::Change,
                Kind::Organization,
                at.to_owned(),
                &is.organization.name,
                &is.organization.title,
            )
        };
        let days = wanted.audit_kept_days;
        let shorter = days.filter(|days| *days < was.audit_kept_days);
        let change = SettingsChange {
            name: None,
            title: wanted.title.clone(),
            audit_kept_days: days.filter(|_| shorter.is_none()),
            // For people alone, so no file says it.
            agents_need_approval: None,
        };
        let (becomes, changes) = was.changed(&change);
        self.is.settings = becomes.clone();
        if !changes.is_empty() {
            self.tell(Step::ChangeSettings(change), about(changes, &becomes));
        }
        // What is older goes, so that is a thing of its own.
        if let Some(days) = shorter {
            let (is, changes) = becomes.changed(&SettingsChange {
                audit_kept_days: Some(days),
                ..SettingsChange::default()
            });
            self.goes(Step::ShortenLog(days), about(changes, &is));
            if self.wanted.allow_remove {
                self.tells.needs_owner = true;
                self.is.settings = is;
            }
        }
    }

    fn rules(&mut self, wanted: &WantedRules) {
        let at = "rules";
        self.mark(Mark::Rules, wanted.spot, at);
        let was = &self.was.rules;
        self.looked_at(at.to_owned(), Some(format!("{was:?}")), Some(Mark::Rules));
        match was.changed(&wanted.change) {
            Ok((_, changes)) if changes.is_empty() => {}
            Ok((becomes, changes)) => {
                let called = &self.was.settings.organization;
                let entry = PlanEntry {
                    changes,
                    ..entry(
                        Does::Change,
                        Kind::SignInRules,
                        at.to_owned(),
                        &called.name,
                        &called.title,
                    )
                };
                self.is.rules = becomes;
                self.tell(Step::ChangeRules(wanted.change.clone()), entry);
            }
            Err(why) => {
                let why = match why {
                    OrganizationFailure::RulesNobodyMeets(fault) => Misfit::RulesNobodyMeets(fault),
                    OrganizationFailure::RulesUnread => Misfit::RulesUnread,
                    // Nothing else comes of it.
                    _ => Misfit::RulesNobodyMeets(RulesFault::NoMethod),
                };
                self.fault(wanted.spot, at, why);
            }
        }
    }

    /// What there is by one of two names. That no two of a file have one name before, and none the name
    /// of another, was seen to when the file was read.
    fn found<I: Copy>(
        &mut self,
        at: &str,
        renamed_from: Option<&At<String>>,
        (is, was): (Option<I>, Option<I>),
        new: fn() -> I,
    ) -> Option<Found<I>> {
        let Some(before) = renamed_from else {
            return Some(is.map_or_else(|| Found::New(new()), Found::There));
        };
        let at = format!("{at}.renamed_from");
        match (is, was) {
            (Some(_), Some(_)) => {
                self.fault(before.spot, &at, Misfit::BothNamesThere);
                None
            }
            (None, None) => {
                self.fault(before.spot, &at, Misfit::NothingToRename);
                None
            }
            // It was renamed before.
            (Some(is), None) => Some(Found::There(is)),
            (None, Some(was)) => Some(Found::There(was)),
        }
    }

    fn find_group(&mut self, wanted: &WantedGroup) -> Option<Found<GroupId>> {
        if !self.goes_on(1) {
            return None;
        }
        let at = place_of_group(&wanted.name);
        let named = |name: &str| self.groups_there.get(name).copied();
        let before = wanted.renamed_from.as_ref();
        let both = (named(&wanted.name), before.and_then(|name| named(&name.is)));
        self.looked_at(at.clone(), None, None);
        let found = self.found(&at, before, both, GroupId::new)?;
        let (Found::There(id) | Found::New(id)) = found;
        self.look_at_group(id);
        self.mark(Mark::Group(id), wanted.spot, &at);
        Some(found)
    }

    fn find_app(&mut self, wanted: &WantedApp) -> Option<Found<AppId>> {
        if !self.goes_on(1) {
            return None;
        }
        let at = place_of_app(&wanted.name);
        let named = |name: &str| self.apps_there.get(name).copied();
        let before = wanted.renamed_from.as_ref();
        let both = (named(&wanted.name), before.and_then(|name| named(&name.is)));
        self.looked_at(at.clone(), None, None);
        let found = self.found(&at, before, both, AppId::new)?;
        let (Found::There(id) | Found::New(id)) = found;
        self.look_at_app(id);
        self.mark(Mark::App(id), wanted.spot, &at);
        if let Some(front_check) = &wanted.front_check {
            let at = format!("{at}.front_check");
            self.mark(Mark::FrontCheck(id), front_check.spot, &at);
        }
        Some(found)
    }

    /// What this file set before and does not name now.
    fn not_named_any_more(&mut self) {
        let marks = &self.was.marks;
        let gone: Vec<Mark> = marks
            .iter()
            .filter(|(mark, file)| self.is_ours(file) && !self.marks.contains(mark))
            .map(|(mark, _)| *mark)
            .collect();
        let opened: BTreeSet<AppId> = self.wanted.opened_apps.iter().map(|one| one.app).collect();
        // Their front checks go or stay with them.
        let apps: BTreeSet<Mark> = gone.iter().copied().collect();
        for mark in gone {
            if !self.goes_on(1) {
                return;
            }
            match mark {
                Mark::Group(id) => self.group_goes(id),
                Mark::App(id) => self.app_goes(id),
                Mark::FrontCheck(id) => self.front_check_goes(id, apps.contains(&Mark::App(id))),
                // There is always one of these, so there is nothing to remove.
                Mark::Organization | Mark::Rules => self.let_go(mark, mark_place(mark)),
                // The file names them further on.
                Mark::Role(role) if self.wanted.roles.iter().any(|one| one.role == role) => {}
                Mark::OpenedApp(id) if opened.contains(&id) => {}
                // A line that is left out empties nobody's name: "" does.
                Mark::Role(_) | Mark::OpenedApp(_) | Mark::Person(_) => {
                    self.let_go(mark, mark_place(mark));
                }
            }
        }
        // What those had goes with them.
        let groups = &self.is.groups;
        for app in self.is.apps.values_mut() {
            app.grants.retain(|_, grant| match grant.to {
                Holder::Group(id) => groups.contains_key(&id),
                Holder::Person(_) => true,
            });
        }
    }

    /// No file sets it from then on, and nothing else about it changes.
    fn let_go(&mut self, mark: Mark, at: String) {
        self.looked_at(format!("set by a file: {at}"), None, Some(mark));
        self.tells.lets_go.push(at);
    }

    /// What the file set before and does not name. Whether it is removed: otherwise it stays, and the file
    /// goes on setting it until it is removed or let go of.
    fn is_removed(&mut self, mark: Mark, step: Step, entry: PlanEntry) -> bool {
        let removed = self.wanted.allow_remove;
        if !removed && self.wanted.let_go {
            self.let_go(mark, entry.at);
        } else {
            self.goes(step, entry);
            if !removed {
                self.marks.insert(mark);
            }
        }
        removed
    }

    fn goes(&mut self, step: Step, entry: PlanEntry) {
        if self.wanted.allow_remove {
            self.tell(step, entry);
        } else {
            self.stays(entry);
        }
    }

    fn group_goes(&mut self, id: GroupId) {
        self.look_at_group(id);
        let Some(there) = self.was.groups.get(&id) else {
            return;
        };
        let (name, title) = (&there.group.name, &there.group.title);
        let at = place_of_group(name);
        let entry = entry(Does::Remove, Kind::Group, at, name, title);
        if self.is_removed(Mark::Group(id), Step::RemoveGroup(id), entry) {
            self.is.groups.remove(&id);
        }
    }

    fn app_goes(&mut self, id: AppId) {
        self.look_at_app(id);
        let Some(there) = self.was.apps.get(&id) else {
            return;
        };
        let (name, title) = (&there.row.name.name, &there.row.name.title);
        let at = place_of_app(name);
        let for_good = self.was.for_good.get(&id).copied().unwrap_or_default();
        // Whoever gets an id there changes nothing for a plan that keeps the app.
        if self.wanted.allow_remove {
            let goes = Some(format!("{:?}", for_good.kinds()));
            self.looked_at(format!("what goes with {at}"), goes, None);
        }
        let own = there.own.as_ref();
        let entry = PlanEntry {
            for_good,
            by_saml: own.is_some_and(|own| own.app.oidc().is_none()),
            ..entry(Does::Remove, Kind::App, at, name, title)
        };
        if self.is_removed(Mark::App(id), Step::RemoveApp(id), entry) {
            self.is.apps.remove(&id);
        }
    }

    fn front_check_goes(&mut self, id: AppId, with_app: bool) {
        self.look_at_app(id);
        if with_app {
            if self.marks.contains(&Mark::App(id)) {
                self.marks.insert(Mark::FrontCheck(id));
            }
            return;
        }
        let Some(there) = self.was.apps.get(&id) else {
            return;
        };
        let has_one = there
            .own
            .as_ref()
            .is_some_and(|own| own.front_check.is_some());
        if !has_one {
            return;
        }
        let (name, title) = (&there.row.name.name, &there.row.name.title);
        let at = format!("{}.front_check", place_of_app(name));
        let entry = entry(Does::Remove, Kind::FrontCheck, at, name, title);
        let ended = self.is_removed(Mark::FrontCheck(id), Step::EndFrontCheck(id), entry);
        if ended && let Some(own) = self.own(id) {
            own.front_check = None;
            if let Some(oidc) = own.app.oidc_mut() {
                oidc.front_check_address = None;
            }
        }
    }

    /// Says what all of it means for the people of the others that an app is open to.
    fn elsewhere(&mut self) {
        let mut changes = Vec::new();
        for step in &self.steps {
            let Some((id, what)) = self.means_elsewhere(step) else {
                continue;
            };
            let Some(there) = self.was.apps.get(&id) else {
                continue;
            };
            let open_to = there.own.as_ref().map_or(&[][..], |own| &own.open_to);
            if open_to.is_empty() {
                continue;
            }
            let first = open_to.iter().take(MOST_NAMED);
            let one = Elsewhere {
                name: there.row.name.name.clone(),
                title: there.row.name.title.clone(),
                what,
                count: open_to.len(),
                first: first.map(|one| one.title.clone()).collect(),
            };
            let says = bytes([&one.name, &one.title].into_iter().chain(&one.first));
            if !self.room.take(says) {
                return;
            }
            if one.what == There::SignInChanges {
                changes.push(one);
            } else {
                self.tells.elsewhere.push(one);
            }
        }
        // Once for each app, and not beside what says more.
        let whole = |one: &Elsewhere| matches!(one.what, There::Lose | There::Gain);
        let whole = self.tells.elsewhere.iter().filter(|one| whole(one));
        let mut said: BTreeSet<_> = whole.map(|one| one.name.clone()).collect();
        changes.retain(|one| said.insert(one.name.clone()));
        self.tells.elsewhere.extend(changes);
    }

    /// Whether an app or its proxy cannot do any more what it could before. A single change that does this
    /// goes in turn with the others, so [`Step::takes_away`] does not count it.
    fn stops_something(&self, step: &Step) -> bool {
        let (Step::ChangeApp(id, _) | Step::ChangeSaml(id, _) | Step::ChangeFrontCheck(id, _)) =
            step
        else {
            return false;
        };
        let (was, is) = (self.was.apps.get(id), self.is.apps.get(id));
        let own = (
            was.and_then(|app| app.own.as_ref()),
            is.and_then(|app| app.own.as_ref()),
        );
        let (Some(was), Some(is)) = own else {
            return false;
        };
        if let Step::ChangeFrontCheck(..) = step {
            // Another host and other networks count by themselves, so this is what has changed.
            let check = is.front_check.as_ref();
            return check.is_some_and(|there| there.check.refuse_sent_headers);
        }
        if let Step::ChangeSaml(..) = step {
            let both = was.app.saml().zip(is.app.saml());
            return both.is_some_and(|(was, is)| stops_with_saml(was, is));
        }
        let (Some(was), Some(is)) = (was.app.oidc(), is.app.oidc()) else {
            return false;
        };
        let goes = |was: &[String], is: &[String]| {
            let is: BTreeSet<_> = is.iter().collect();
            was.iter().any(|address| !is.contains(address))
        };
        goes(&was.redirect_addresses, &is.redirect_addresses)
            || goes(&was.logout_addresses, &is.logout_addresses)
            || (was.offline_access && !is.offline_access)
            || (was.groups_in_id_token && !is.groups_in_id_token)
            || (was.profile_in_id_token && !is.profile_in_id_token)
            || (was.tell_sign_out_address.is_some() && is.tell_sign_out_address.is_none())
            || (!was.pkce_required && is.pkce_required)
    }

    /// Which apps begin or cease to outlast signing out. Without refresh tokens there is nothing that
    /// could, whatever the other setting says.
    fn outlasting(&mut self) {
        let refreshes = |app: &App| app.oidc().is_some_and(|oidc| oidc.offline_access);
        let both = |app: &App| {
            let oidc = app.oidc();
            oidc.is_some_and(|oidc| oidc.offline_access && oidc.outlasts_sign_out)
        };
        for step in &self.steps {
            let (name, title, from_now_on) = match step {
                Step::AddApp(_, new) if new.offline_access && new.outlasts_sign_out => {
                    (&new.name, &new.title, true)
                }
                Step::ChangeApp(id, _) => {
                    let (was, is) = (self.was.apps.get(id), self.is.apps.get(id));
                    let (was, is) = (
                        was.and_then(|app| app.own.as_ref()),
                        is.and_then(|app| app.own.as_ref()),
                    );
                    let (Some(was), Some(is)) = (was, is) else {
                        continue;
                    };
                    // Without refresh tokens those from before stop too, which is said by itself.
                    if both(&was.app) == both(&is.app) || !refreshes(&is.app) {
                        continue;
                    }
                    (&is.app.name, &is.app.title, both(&is.app))
                }
                _ => continue,
            };
            self.room.take(bytes([name, title]));
            self.tells.outlasting.push(Outlasting {
                name: name.clone(),
                title: title.clone(),
                from_now_on,
            });
        }
    }

    /// Whoever adds a step says here what it gives or takes in the other organizations that have the app.
    fn means_elsewhere(&self, step: &Step) -> Option<(AppId, There)> {
        match step {
            Step::RemoveApp(id) => Some((*id, There::Lose)),
            Step::ChangeApp(id, change) => match change.enabled {
                Some(false) => Some((*id, There::Lose)),
                Some(true) => Some((*id, There::Gain)),
                None => {
                    let was = self.was.apps.get(id)?.own.as_ref()?;
                    let is = self.is.apps.get(id)?.own.as_ref()?;
                    (was.app.connection != is.app.connection)
                        .then_some((*id, There::SignInChanges))
                }
            },
            Step::ChangeSaml(id, _) => Some((*id, There::SignInChanges)),
            Step::RemoveAppRole(id, role) => {
                let role = self.was.apps.get(id)?.roles.get(role)?;
                Some((*id, There::LoseRole(role.name.clone())))
            }
            Step::EndFrontCheck(id)
            | Step::NewSecret(id, _)
            | Step::ChangeFrontCheck(id, _)
            | Step::AddFrontCheck(id, _)
            | Step::NewProxyKey(id, _) => Some((*id, There::SignInChanges)),
            // One that is new is open to nobody else yet. A role that is new was given to nobody, and
            // whoever has one that gets another name keeps it.
            Step::AddApp(..)
            | Step::ChangeLook(..)
            // Only the accounts of its own people are looked after.
            | Step::ChangeProvisioning(..)
            | Step::ChangeSignUp(..)
            | Step::StopSignUp(_)
            | Step::AddSamlApp(..)
            | Step::AddAppRole(..)
            | Step::ChangeAppRole(..)
            // Each organization gives access to its own people and groups alone, and has rules, roles and
            // a log of its own.
            | Step::ChangeSettings(_)
            | Step::ShortenLog(_)
            | Step::FreeOutsideIds(_)
            | Step::AddGroup(..)
            | Step::ChangeGroup(..)
            | Step::AddMembers(..)
            | Step::GiveAccess(..)
            | Step::GiveRole(..)
            | Step::TakeAccess(..)
            | Step::TakeMembers(..)
            | Step::RemoveGroup(_)
            | Step::ChangeRules(_)
            | Step::TakeRole(..)
            | Step::ChangePerson(..) => None,
        }
    }

    fn own(&mut self, id: AppId) -> Option<&mut OwnApp> {
        self.is.apps.get_mut(&id)?.own.as_mut()
    }

    fn group(&mut self, wanted: &WantedGroup, found: Found<GroupId>) {
        let at = place_of_group(&wanted.name);
        let external_id = wanted.external_id.as_ref().map(|id| or_none(&id.is));
        let title = wanted.title.clone();
        let id = match found {
            Found::New(id) => {
                let new = NewGroup {
                    name: wanted.name.clone(),
                    title: title.unwrap_or_else(|| wanted.name.clone()),
                    external_id: external_id.flatten(),
                };
                let changes = new.external_id.iter().map(|id| Change {
                    field: "external_id".to_owned(),
                    from: String::new(),
                    to: id.clone(),
                });
                let entry = PlanEntry {
                    changes: changes.collect(),
                    ..entry(Does::Add, Kind::Group, at.clone(), &new.name, &new.title)
                };
                let group = Group {
                    id,
                    name: new.name.clone(),
                    title: new.title.clone(),
                    external_id: new.external_id.clone(),
                    version: 1,
                    created_at: self.now,
                };
                let members = BTreeSet::new();
                self.is.groups.insert(id, GroupThere { group, members });
                self.tell(Step::AddGroup(id, new), entry);
                id
            }
            Found::There(id) => {
                let change = GroupChange {
                    name: Some(wanted.name.clone()),
                    title,
                    external_id,
                };
                let Some(there) = self.is.groups.get_mut(&id) else {
                    return;
                };
                let (becomes, changes) = there.group.changed(&change);
                there.group = becomes.clone();
                if !changes.is_empty() {
                    let entry = PlanEntry {
                        changes,
                        ..entry(
                            Does::Change,
                            Kind::Group,
                            at.clone(),
                            &becomes.name,
                            &becomes.title,
                        )
                    };
                    self.tell(Step::ChangeGroup(id, change), entry);
                }
                id
            }
        };
        if let Some(members) = &wanted.members {
            let at = format!("{at}.members");
            let wanted = self.people(members, &at);
            self.members(id, &wanted, at);
        }
    }

    fn members(&mut self, id: GroupId, wanted: &BTreeSet<MembershipId>, at: String) {
        let Some(there) = self.is.groups.get(&id) else {
            return;
        };
        let new: Vec<_> = wanted.difference(&there.members).copied().collect();
        let others: Vec<_> = there.members.difference(wanted).copied().collect();
        let (name, title) = (there.group.name.clone(), there.group.title.clone());
        let entry = |does, who: &[MembershipId]| PlanEntry {
            who: who.iter().map(|one| self.about_person(*one)).collect(),
            ..entry(does, Kind::GroupMembers, at.clone(), &name, &title)
        };
        let (adds, takes) = (entry(Does::Add, &new), entry(Does::Remove, &others));
        if !new.is_empty() {
            self.tell(Step::AddMembers(id, new.clone()), adds);
        }
        if !others.is_empty() {
            self.goes(Step::TakeMembers(id, others.clone()), takes);
        }
        let allowed = self.wanted.allow_remove;
        if let Some(there) = self.is.groups.get_mut(&id) {
            there.members.extend(new);
            if allowed {
                there.members.retain(|one| wanted.contains(one));
            }
        }
    }

    /// No two groups have one outside id in the end. One that goes from one group to another is taken
    /// from the first before the second gets it.
    fn outside_ids(&mut self) {
        let mut holders: HashMap<&str, Vec<GroupId>> = HashMap::new();
        for (id, there) in &self.is.groups {
            if let Some(outside) = &there.group.external_id {
                holders.entry(outside).or_default().push(*id);
            }
        }
        let freed = self.was.groups.iter().filter(|(id, there)| {
            let outside = there.group.external_id.as_deref();
            let holds = outside.and_then(|outside| holders.get(outside));
            holds.is_some_and(|groups| !groups.contains(id))
        });
        let freed: Vec<GroupId> = freed.map(|(id, _)| *id).collect();
        let mut taken = Vec::new();
        for group in &self.wanted.groups {
            let Some(outside) = &group.external_id else {
                continue;
            };
            let holders = holders.get(&*outside.is).into_iter().flatten();
            let mut names = holders.filter_map(|id| Some(&self.is.groups.get(id)?.group.name));
            if let Some(other) = names.find(|name| **name != group.name) {
                taken.push((outside.spot, &group.name, other.clone()));
            }
        }
        for (spot, name, other) in taken {
            let at = format!("{}.external_id", place_of_group(name));
            self.fault(spot, &at, Misfit::OutsideIdTaken(other));
        }
        if !freed.is_empty() {
            self.steps.push(Step::FreeOutsideIds(freed));
        }
    }

    fn app(&mut self, wanted: &WantedApp, found: Found<AppId>) {
        let at = place_of_app(&wanted.name);
        let id = match found {
            Found::New(id) => {
                let made = wanted.when_made();
                match &made.saml {
                    Some(saml) => self.new_saml_app(&made, saml, id, &at),
                    None => self.new_app(&made, id, &at),
                }
                id
            }
            Found::There(id) => {
                self.change_app(wanted, id, &at);
                id
            }
        };
        if let Some(roles) = &wanted.roles {
            self.app_roles(id, roles, &format!("{at}.roles"));
        }
        if let Some(front_check) = &wanted.front_check {
            self.front_check(id, front_check, &format!("{at}.front_check"));
        }
        if let Some(provisioning) = &wanted.provisioning {
            self.provisioning(id, provisioning, &format!("{at}.provisioning"));
        }
        if let Some(access) = &wanted.access {
            self.access(id, access, &format!("{at}.access"));
        }
        if let Some(look) = &wanted.look
            && let Some(there) = self.is.apps.get(&id)
        {
            let row = &there.row.name;
            let at = format!("{at}.look");
            let entry = entry(Does::Change, Kind::App, at, &row.name, &row.title);
            self.look(Some(id), look, entry);
        }
        if let Some(sign_up) = &wanted.sign_up {
            self.sign_up(id, sign_up, &format!("{at}.sign_up"));
        }
    }

    /// Who can sign up to an app. What is said of it holds also while nobody can, and does once they can again.
    fn sign_up(&mut self, id: AppId, wanted: &WantedSignUp, at: &str) {
        let Some(there) = self.is.apps.get(&id) else {
            return;
        };
        let (name, title) = (there.row.name.name.clone(), there.row.name.title.clone());
        let Some(own) = self.own(id) else { return };
        let was = own.sign_up.clone();
        let differs = |is: bool| move |to: &bool| *to != is;
        let change = SignUpRulesChange {
            domains: wanted
                .domains
                .clone()
                .filter(|domains| *domains != was.rules.domains),
            waits: said(&wanted.waits).filter(differs(was.rules.waits)),
            own: said(&wanted.own).filter(differs(was.rules.own)),
            keeps_apart: said(&wanted.keeps_apart),
            ..SignUpRulesChange::default()
        };
        let is_on = said(&wanted.open).unwrap_or(was.is_on);
        let begins = is_on && !was.is_on;
        let rules = change.rules(&was.rules);
        if let Some((spot, part, why)) = self.no_sign_up(id, wanted, &was, &change, is_on) {
            self.fault(spot, &format!("{at}.{part}"), why);
            return;
        }
        let mut changes = was.rules.changes(&rules);
        if begins || !changes.is_empty() {
            self.steps.push(Step::ChangeSignUp(id, change, begins));
        }
        if is_on != was.is_on {
            let open = Change {
                field: SIGN_UP_OPEN.to_owned(),
                from: was.is_on.to_string(),
                to: is_on.to_string(),
            };
            changes.insert(0, open);
        }
        if was.is_on && !is_on {
            self.steps.push(Step::StopSignUp(id));
        }
        if changes.is_empty() {
            return;
        }
        if let Some(own) = self.own(id) {
            own.sign_up = SignUpThere {
                is_on,
                rules,
                ..was
            };
        }
        let at = at.to_owned();
        let entry = entry(Does::Change, Kind::App, at, &name, &title);
        self.tell_of(PlanEntry { changes, ..entry });
    }

    /// What of it cannot be as a file says it, and where that stands.
    fn no_sign_up(
        &self,
        id: AppId,
        wanted: &WantedSignUp,
        was: &SignUpThere,
        change: &SignUpRulesChange,
        is_on: bool,
    ) -> Option<(Spot, &'static str, Misfit)> {
        let rules = change.rules(&was.rules);
        let waits = wanted.waits.as_ref().filter(|waits| waits.is);
        if let Some(waits) = waits
            && rules.own
            && (change.waits.is_some() || change.own.is_some())
        {
            return Some((waits.spot, "waits", Misfit::NobodySaysYes));
        }
        let changed = wanted.own.as_ref().filter(|_| change.own.is_some());
        let changed = changed.map(|own| (own.spot, "own"));
        let by = changed.or(wanted.open.as_ref().map(|open| (open.spot, "open")));
        let there = self.is.apps.get(&id)?;
        if change.own == Some(true) && self.was.made_by_signing_up {
            return by.map(|(spot, part)| (spot, part, Misfit::MadeBySigningUp));
        }
        if change.lacks_word(&was.rules, was.is_on, is_on) {
            let of = (there.row.name.title.clone(), roles_of(there).told());
            let why = Misfit::HasToKeepApart(Box::new(of));
            return by.map(|(spot, part)| (spot, part, why));
        }
        if let Some(apart) = wanted.keeps_apart.as_ref().filter(|apart| !apart.is)
            && rules.own
            && is_on
        {
            return Some((apart.spot, "keeps_apart", Misfit::DoesNotKeepApart));
        }
        if is_on && !rules.own && !was.has_organization {
            let why = Misfit::SignUpBegunByHand(there.row.name.name.clone());
            return by.map(|(spot, part)| (spot, part, why));
        }
        None
    }

    /// Which roles whoever signs up can give themselves by it. The page of a yes says so of itself, and whoever applies
    /// a plan by their own word reads it here.
    fn tell_roles_to_take(&mut self) {
        let own = |there: &AppThere| {
            let sign_up = there.own.as_ref().map(|own| &own.sign_up);
            sign_up.is_some_and(|sign_up| sign_up.is_on && sign_up.rules.own)
        };
        for (id, is) in self.is.apps.iter().filter(|(_, is)| own(is)) {
            let was = self.was.apps.get(id).filter(|was| own(was));
            let named = |role: &AppRole| {
                let before = was.and_then(|was| was.roles.get(&role.id));
                before.is_some_and(|before| {
                    (&before.name, &before.title) == (&role.name, &role.title)
                })
            };
            let new = is.roles.values().filter(|role| !named(role));
            let roles = RolesToTake::of(new.map(mention_of).collect()).told();
            if was.is_some() && roles.titles.is_empty() {
                continue;
            }
            let app = is.row.name.title.clone();
            self.room.take(bytes(roles.titles.iter().chain([&app])));
            self.tells.to_take.push(ToTake {
                app,
                begins: was.is_none(),
                roles,
            });
        }
    }

    /// What a file says of how Hallkeep looks after the accounts in an app. Connecting it and moving it take a token,
    /// which is tried first, so whoever has that does both by themselves.
    fn provisioning(&mut self, id: AppId, wanted: &WantedProvisioning, at: &str) {
        let Some(there) = self.is.apps.get(&id) else {
            return;
        };
        let called = there.row.name.clone();
        let own = there.own.as_ref();
        let Some(was) = own.and_then(|own| own.provisioning.as_ref()) else {
            self.fault(wanted.spot, at, Misfit::NotProvisioned);
            return;
        };
        if let Some(address) = &wanted.address
            && address.is != was.address
        {
            let is = Misfit::ProvisionedElsewhere(was.address.clone());
            self.fault(address.spot, &format!("{at}.address"), is);
            return;
        }
        let change = wanted.change(was);
        // Without an address and a token there is nothing in it that could be refused.
        let Ok((_, changes)) = change.apply(Some(was)) else {
            return;
        };
        if changes.is_empty() {
            return;
        }
        let entry = PlanEntry {
            changes,
            ..entry(
                Does::Change,
                Kind::App,
                at.to_owned(),
                &called.name,
                &called.title,
            )
        };
        self.tell(Step::ChangeProvisioning(id, Box::new(change)), entry);
    }

    /// What a file says of the organization's look or of an app's, as far as it differs from what is
    /// there. `entry` is what tells of it.
    fn look(&mut self, app: Option<AppId>, wanted: &WantedLook, entry: PlanEntry) {
        let change = wanted.change();
        let organization = self.was.settings.organization.id;
        let there = match app {
            None => &mut self.is.look,
            Some(id) => {
                let own = self.is.apps.get_mut(&id).and_then(|app| app.own.as_mut());
                let Some(own) = own else {
                    return;
                };
                &mut own.look
            }
        };
        // A file holds no pictures, so none is ever kept here.
        let kept = |picture: &NewPicture| PictureOf {
            organization,
            hash: String::new(),
            width: picture.width,
            height: picture.height,
        };
        let (becomes, changes) = there.changed(&change, kept);
        if changes.is_empty() {
            return;
        }
        **there = becomes;
        let entry = PlanEntry { changes, ..entry };
        self.tell(Step::ChangeLook(app, Box::new(change)), entry);
    }

    /// One that cannot be added as it is goes on all the same, so that what else is wrong with it is told
    /// with that.
    fn new_app(&mut self, wanted: &WantedApp, id: AppId, at: &str) {
        let public = wanted.public.as_ref().is_some_and(|public| public.is);
        let pkce_required = wanted.pkce_required.as_ref().is_none_or(|pkce| pkce.is);
        self.may_be_public(wanted, public, pkce_required, at);
        let host = wanted
            .front_check
            .as_ref()
            .and_then(|check| check.host.as_ref());
        let redirect = wanted.redirect_addresses.as_ref();
        let redirect = redirect.map(|list| list.is.clone()).unwrap_or_default();
        if redirect.is_empty() && host.is_none() {
            let at = format!("{at}.redirect_addresses");
            self.fault(wanted.spot, &at, Misfit::NoAddress);
        }
        let secret = wanted
            .secret
            .as_ref()
            .map_or(wanted.unknown_secret, |one| one.is);
        let new = NewApp {
            name: wanted.name.clone(),
            title: wanted.title.clone().unwrap_or_else(|| wanted.name.clone()),
            secret: (!public).then_some(secret),
            pkce_required,
            redirect_addresses: redirect,
            logout_addresses: wanted.logout_addresses.clone().unwrap_or_default(),
            groups_in_id_token: wanted.groups_in_id_token.unwrap_or(false),
            profile_in_id_token: wanted.profile_in_id_token.unwrap_or(false),
            launch_address: wanted.launch_address.as_deref().and_then(or_none),
            offline_access: wanted.offline_access.unwrap_or(false),
            outlasts_sign_out: wanted.outlasts_sign_out.unwrap_or(false),
            tell_sign_out_address: wanted.tell_sign_out_address.as_deref().and_then(or_none),
            needs_full_name: wanted.needs_full_name.unwrap_or(false),
            template: template_of(wanted),
        };
        let organization = self.was.settings.organization.id;
        let there = added(id, &new, organization, self.now);
        let mut changes = Vec::new();
        if public {
            changes.push(Change {
                field: "public".to_owned(),
                from: "false".to_owned(),
                to: "true".to_owned(),
            });
        }
        let (_, others) = usual(id, &new, self.now).changed(&AppChange {
            enabled: wanted.enabled,
            pkce_required: Some(new.pkce_required),
            redirect_addresses: Some(new.redirect_addresses.clone()),
            logout_addresses: Some(new.logout_addresses.clone()),
            groups_in_id_token: Some(new.groups_in_id_token),
            profile_in_id_token: Some(new.profile_in_id_token),
            launch_address: Some(new.launch_address.clone()),
            offline_access: Some(new.offline_access),
            outlasts_sign_out: Some(new.outlasts_sign_out),
            tell_sign_out_address: Some(new.tell_sign_out_address.clone()),
            needs_full_name: Some(new.needs_full_name),
            ..AppChange::default()
        });
        changes.extend(as_in_file(others));
        let entry = PlanEntry {
            changes,
            ..entry(Does::Add, Kind::App, at.to_owned(), &new.name, &new.title)
        };
        // One that has only a front check never shows a secret.
        let own = wanted.redirect_addresses.as_ref();
        let signs_in = own.is_some_and(|own| !own.is.is_empty());
        if signs_in {
            self.made.push(AppMade {
                name: new.name.clone(),
                client_id: id.to_string(),
            });
        }
        if !public && signs_in {
            let tells = &mut self.tells;
            let names = match wanted.secret {
                Some(_) => &mut tells.with_secret,
                None => &mut tells.without_secret,
            };
            names.push(new.name.clone());
        }
        self.is.apps.insert(id, there);
        self.tell(Step::AddApp(id, new), entry);
        if wanted.enabled == Some(false) {
            let off = AppChange {
                enabled: Some(false),
                ..AppChange::default()
            };
            self.steps.push(Step::ChangeApp(id, off));
            self.turned_off(id, true);
        }
    }

    /// One that uses SAML. As with any other, what is wrong is told together.
    fn new_saml_app(&mut self, wanted: &WantedApp, saml: &WantedSaml, id: AppId, at: &str) {
        let at_saml = format!("{at}.saml");
        for (name, is_said) in [
            ("id", saml.id.is_some()),
            ("addresses", saml.addresses.is_some()),
        ] {
            if !is_said {
                self.fault(
                    saml.spot,
                    &format!("{at_saml}.{name}"),
                    Misfit::NeededForSaml,
                );
            }
        }
        let unsaid = SamlConnection::unsaid();
        let (connection, others) = unsaid.changed(&saml.change(&unsaid));
        self.saml_fits(id, saml, None, &connection, &at_saml);
        let new = NewSamlApp {
            name: wanted.name.clone(),
            title: wanted.title.clone().unwrap_or_else(|| wanted.name.clone()),
            launch_address: wanted.launch_address.as_deref().and_then(or_none),
            needs_full_name: wanted.needs_full_name.unwrap_or(false),
            connection,
            another_account: saml.another_account,
            template: template_of(wanted),
        };
        let usual = App {
            id,
            name: new.name.clone(),
            title: new.title.clone(),
            enabled: true,
            version: 1,
            grants: 0,
            created_at: self.now,
            launch_address: None,
            needs_full_name: false,
            template: new.template.clone(),
            connection: AppConnection::Saml(Box::new(new.connection.clone())),
        };
        let (app, mut changes) = usual.changed(&AppChange {
            enabled: wanted.enabled,
            launch_address: Some(new.launch_address.clone()),
            needs_full_name: Some(new.needs_full_name),
            ..AppChange::default()
        });
        let mut numbers = new.connection.addresses.iter();
        let is_numbered = numbers.any(|one| one.number.is_some());
        let others = others.into_iter();
        changes.extend(others.filter(|one| is_numbered || one.field != saml::field::NUMBERS));
        changes.extend(another_account(saml.another_account));
        // Where a file takes another kind of name than the template says, that is told, also when it is the
        // usual one.
        let of_template = wanted.of_template.as_deref();
        let said_there = of_template
            .and_then(|of| of.saml.as_deref())
            .and_then(|saml| saml.naming.as_ref()?.is.format);
        let format = new.connection.naming.format;
        if let Some(there) = said_there.filter(|there| *there != format)
            && !changes
                .iter()
                .any(|one| one.field == saml::field::NAME_FORMAT)
        {
            changes.push(Change {
                field: saml::field::NAME_FORMAT.to_owned(),
                from: there.as_str().to_owned(),
                to: format.as_str().to_owned(),
            });
        }
        let entry = PlanEntry {
            changes: as_in_file(changes),
            by_saml: true,
            ..entry(Does::Add, Kind::App, at.to_owned(), &new.name, &new.title)
        };
        self.tells.saml.push(SamlPlanned {
            app: None,
            name: new.name.clone(),
            title: new.title.clone(),
            template: template_of(wanted),
            does: SamlDoes::default(),
        });
        let organization = self.was.settings.organization.id;
        self.is.apps.insert(id, there(app, None, organization));
        self.tell(Step::AddSamlApp(id, Box::new(new)), entry);
        if wanted.enabled == Some(false) {
            let off = AppChange {
                enabled: Some(false),
                ..AppChange::default()
            };
            self.steps.push(Step::ChangeApp(id, off));
            self.turned_off(id, true);
        }
    }

    /// Whether an app can be connected like this beside what else is there. Each setting by itself was looked
    /// at before, by what reads certificates and addresses.
    fn saml_fits(
        &mut self,
        id: AppId,
        saml: &WantedSaml,
        was: Option<&SamlConnection>,
        is: &SamlConnection,
        at: &str,
    ) {
        if is.checks_requests && is.certificates.is_empty() {
            let said = saml.checks_requests.as_ref().map(|one| one.spot);
            let said = said.or(saml.certificates.as_ref().map(|one| one.spot));
            let spot = said.unwrap_or(saml.spot);
            self.fault(
                spot,
                &format!("{at}.certificates"),
                Misfit::NoSamlCertificate,
            );
        }
        let is_new_id = was.is_none_or(|was| was.id != is.id);
        let own = self.was.apps.get(&id).and_then(|there| there.own.as_ref());
        let said = own.map_or(SamlSaid::default(), |own| own.said);
        if let Some(new) = saml.id.as_ref()
            && is_new_id
            && (said.has_own_ids || said.another_account)
        {
            self.fault(new.spot, &format!("{at}.id"), Misfit::SamlIdFixed);
        }
        let is_at = was.is_some_and(|was| was.addresses == is.addresses);
        if !is_new_id && is_at {
            return;
        }
        let spot = saml.addresses.as_ref().map(|one| one.spot);
        let spot = spot.or(saml.id.as_ref().map(|one| one.spot));
        let spot = spot.unwrap_or(saml.spot);
        self.answered_at.push((id, spot, format!("{at}.addresses")));
    }

    /// Two apps with one id have no address in common. Each step is done by itself, so what another app gives up
    /// in the same plan, or goes with, is still taken.
    fn answer_addresses(&mut self) {
        let mut held: HashMap<(&str, &str), Vec<(AppId, &str)>> = HashMap::new();
        for apps in [&self.is.apps, &self.was.apps] {
            for (id, there) in apps {
                let own = there.own.as_ref();
                let Some(saml) = own.and_then(|own| own.app.saml()) else {
                    continue;
                };
                self.effort.spend(1 + saml.addresses.len());
                for one in &saml.addresses {
                    let who = held.entry((&saml.id, &one.address)).or_default();
                    who.push((*id, &there.row.name.name));
                }
            }
        }
        let mut taken = Vec::new();
        for (id, spot, at) in std::mem::take(&mut self.answered_at) {
            let own = self.is.apps.get(&id).and_then(|there| there.own.as_ref());
            let Some(saml) = own.and_then(|own| own.app.saml()) else {
                continue;
            };
            let mut addresses = saml.addresses.iter();
            let by = addresses.find_map(|one| {
                let mut who = held.get(&(&*saml.id, &*one.address))?.iter();
                who.find(|(other, _)| *other != id)
            });
            taken.extend(by.map(|(_, name)| (spot, at, (*name).to_owned())));
        }
        for (spot, at, by) in taken {
            self.fault(spot, &at, Misfit::SamlAddressTaken(by));
        }
    }

    /// Says of each app that gets an id which other apps have it in the end, and count as the same one. Two are
    /// two accounts when either says so.
    fn same_ids(&mut self) {
        self.effort.spend(self.is.apps.len());
        let mut by_id: HashMap<&str, Vec<(AppId, &str)>> = HashMap::new();
        for (id, there) in &self.is.apps {
            let own = there.own.as_ref();
            if let Some(saml) = own.and_then(|own| own.app.saml()) {
                let apps = by_id.entry(&saml.id).or_default();
                apps.push((*id, &there.row.name.title));
            }
        }
        let apart: HashSet<AppId> = self
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::AddSamlApp(id, new) if new.another_account => Some(*id),
                Step::ChangeSaml(id, change) if change.another_account => Some(*id),
                _ => None,
            })
            .collect();
        let mut told: HashMap<&str, Vec<String>> = HashMap::new();
        for step in &self.steps {
            let (id, saml_id) = match step {
                Step::AddSamlApp(id, new) if !apart.contains(id) => (id, &new.connection.id),
                Step::ChangeSaml(id, change) if !apart.contains(id) => match &change.id {
                    Some(saml_id) => (id, saml_id),
                    None => continue,
                },
                _ => continue,
            };
            let others = by_id.get(saml_id.as_str()).into_iter().flatten();
            let others = others.filter(|(other, _)| other != id && !apart.contains(other));
            let size = others.clone().map(|(_, title)| AROUND + title.len()).sum();
            // Each of many apps with one id would name all the others.
            if !self.room.take(size) {
                return;
            }
            let titles = others.map(|(_, title)| (*title).to_owned()).collect();
            let app = self.is.apps.get(id);
            told.extend(app.map(|there| (&*there.row.name.name, titles)));
        }
        for one in &mut self.tells.saml {
            one.does.same_id = told.remove(&*one.name).unwrap_or_default();
        }
    }

    fn turned_off(&mut self, id: AppId, off: bool) {
        let now = self.now;
        if let Some(there) = self.is.apps.get_mut(&id) {
            there.row.disabled_at = off.then_some(now);
        }
    }

    fn may_be_public(&mut self, wanted: &WantedApp, public: bool, pkce: bool, at: &str) {
        if !public {
            return;
        }
        if let Some(secret) = &wanted.secret {
            let at = format!("{at}.secret");
            self.fault(secret.spot, &at, Misfit::PublicHasNoSecret);
        }
        if let Some(required) = wanted.pkce_required.as_ref().filter(|_| !pkce) {
            let at = format!("{at}.pkce_required");
            self.fault(required.spot, &at, Misfit::PublicNeedsPkce);
        }
    }

    /// Whether the file sets something of OpenID Connect for an app that uses SAML, each of which is told.
    fn is_of_oidc(&mut self, wanted: &WantedApp, at: &str) -> bool {
        let spot = |there: bool| there.then_some(wanted.spot);
        let of_oidc = [
            ("public", wanted.public.as_ref().map(|one| one.spot)),
            (
                "redirect_addresses",
                wanted.redirect_addresses.as_ref().map(|one| one.spot),
            ),
            ("logout_addresses", spot(wanted.logout_addresses.is_some())),
            (
                "pkce_required",
                wanted.pkce_required.as_ref().map(|one| one.spot),
            ),
            (
                "groups_in_id_token",
                spot(wanted.groups_in_id_token.is_some()),
            ),
            (
                "profile_in_id_token",
                spot(wanted.profile_in_id_token.is_some()),
            ),
            ("offline_access", spot(wanted.offline_access.is_some())),
            (
                "outlasts_sign_out",
                spot(wanted.outlasts_sign_out.is_some()),
            ),
            (
                "tell_sign_out_address",
                spot(wanted.tell_sign_out_address.is_some()),
            ),
            ("secret", wanted.secret.as_ref().map(|one| one.spot)),
            (
                "front_check",
                wanted.front_check.as_ref().map(|one| one.spot),
            ),
        ];
        let mut is = false;
        for (name, spot) in of_oidc {
            if let Some(spot) = spot {
                self.fault(spot, &format!("{at}.{name}"), Misfit::UsesSaml);
                is = true;
            }
        }
        is
    }

    fn change_app(&mut self, wanted: &WantedApp, id: AppId, at: &str) {
        let Some(own) = self.own(id) else { return };
        let (app, secret) = (own.app.clone(), own.secret);
        let oidc = app.oidc();
        if oidc.is_none() && self.is_of_oidc(wanted, at) {
            return;
        }
        if let Some(saml) = wanted.saml.as_ref().filter(|_| oidc.is_some()) {
            self.fault(saml.spot, &format!("{at}.saml"), Misfit::UsesOidc);
            return;
        }
        let public = oidc.is_some_and(|oidc| oidc.public);
        if let Some(of) = &wanted.of_template {
            // One with SAML has no addresses that a file could change.
            let there = oidc.map(|oidc| &oidc.redirect_addresses);
            let made = of.redirect_addresses.as_ref().map(|list| &list.is);
            let elsewhere = made.zip(there).filter(|(made, there)| {
                wanted.redirect_addresses.is_none() && !made.iter().any(|one| there.contains(one))
            });
            self.tells.templates_left.push(TemplateLeft {
                name: wanted.name.clone(),
                title: app.title.clone(),
                elsewhere: elsewhere.map(|(made, _)| made.clone()),
            });
        }
        if let Some(asked) = wanted.public.as_ref().filter(|asked| asked.is != public) {
            let at = format!("{at}.public");
            self.fault(asked.spot, &at, Misfit::PublicNeverChanges);
            return;
        }
        let pkce = wanted.pkce_required.as_ref().map(|pkce| pkce.is);
        self.may_be_public(wanted, public, pkce.unwrap_or(true), at);
        let own = self.own(id).is_some_and(|own| own.front_check.is_some());
        let has_front_check = own || wanted.front_check.is_some();
        let redirect = wanted.redirect_addresses.as_ref().map(|list| &list.is);
        let left = redirect.or(oidc.map(|oidc| &oidc.redirect_addresses));
        if left.is_some_and(Vec::is_empty) && !has_front_check {
            let spot = wanted.redirect_addresses.as_ref();
            let spot = spot.map_or(wanted.spot, |list| list.spot);
            let at = format!("{at}.redirect_addresses");
            self.fault(spot, &at, Misfit::NoAddress);
            return;
        }
        let change = AppChange {
            name: Some(wanted.name.clone()),
            title: wanted.title.clone(),
            enabled: wanted.enabled,
            pkce_required: pkce,
            redirect_addresses: redirect.cloned(),
            logout_addresses: wanted.logout_addresses.clone(),
            groups_in_id_token: wanted.groups_in_id_token,
            profile_in_id_token: wanted.profile_in_id_token,
            launch_address: wanted.launch_address.as_deref().map(or_none),
            offline_access: wanted.offline_access,
            outlasts_sign_out: wanted.outlasts_sign_out,
            tell_sign_out_address: wanted.tell_sign_out_address.as_deref().map(or_none),
            needs_full_name: wanted.needs_full_name,
        };
        let (mut becomes, mut changes) = app.changed(&change);
        let (name, title) = (becomes.name.clone(), becomes.title.clone());
        let is_changed = !changes.is_empty();
        let connects = wanted.saml.as_ref().zip(app.saml());
        let connects = connects.map(|(saml, was)| (saml, was, saml.change(was)));
        let connects = connects.filter(|(.., change)| *change != SamlChange::default());
        let mut connected = None;
        if let Some((saml, was, change)) = connects {
            let (is, others) = was.changed(&change);
            self.saml_fits(id, saml, Some(was), &is, &format!("{at}.saml"));
            changes.extend(others);
            changes.extend(another_account(change.another_account));
            self.tells.saml.push(SamlPlanned {
                app: Some(id),
                name: name.clone(),
                title: title.clone(),
                template: None,
                does: SamlDoes::default(),
            });
            becomes.connection = AppConnection::Saml(Box::new(is));
            connected = Some(change);
        }
        if !changes.is_empty() {
            // What is as it is says nothing, or turning an app off that is off would take something.
            let change = AppChange {
                enabled: change.enabled.filter(|enabled| *enabled != app.enabled),
                ..change
            };
            let entry = PlanEntry {
                changes: as_in_file(changes),
                by_saml: oidc.is_none(),
                ..entry(Does::Change, Kind::App, at.to_owned(), &name, &title)
            };
            if becomes.enabled != app.enabled {
                self.turned_off(id, !becomes.enabled);
            }
            if let Some(there) = self.is.apps.get_mut(&id) {
                there.row.name.name.clone_from(&name);
                there.row.name.title.clone_from(&title);
                if let Some(own) = &mut there.own {
                    own.app = becomes;
                }
            }
            if is_changed {
                self.steps.push(Step::ChangeApp(id, change));
            }
            if let Some(connected) = connected {
                self.steps.push(Step::ChangeSaml(id, Box::new(connected)));
            }
            self.tell_of(entry);
        }
        if let Some(new) = wanted.secret.as_ref().filter(|new| Some(new.is) != secret)
            && !public
        {
            let at = format!("{at}.secret");
            let entry = entry(Does::Change, Kind::AppSecret, at, &name, &title);
            self.tell(Step::NewSecret(id, new.is), entry);
        }
    }

    fn app_roles(&mut self, id: AppId, wanted: &[WantedAppRole], at: &str) {
        let Some(there) = self.is.apps.get(&id) else {
            return;
        };
        let app = there.row.name.title.clone();
        let roles = there.roles.clone();
        let by_name: HashMap<&str, &AppRole> =
            roles.values().map(|role| (&*role.name, role)).collect();
        let named = |name: &str| by_name.get(name).copied();
        let mut kept = BTreeSet::new();
        for role in wanted {
            if !self.goes_on(1) {
                return;
            }
            let at = format!("{at}.{}", role.name);
            let before = role.renamed_from.as_ref();
            let both = (named(&role.name), before.and_then(|name| named(&name.is)));
            let both = (both.0.map(|role| role.id), both.1.map(|role| role.id));
            let found = self.found(&at, before, both, RoleId::new);
            let Some(found) = found else {
                // What is wrong with one is not said of the other as well.
                kept.extend([both.0, both.1].into_iter().flatten());
                continue;
            };
            let about = |does, changes| PlanEntry {
                of: Some(app.clone()),
                changes,
                ..entry(does, Kind::AppRole, at.clone(), &role.name, &role.title)
            };
            let (Found::There(own) | Found::New(own)) = found;
            kept.insert(own);
            let Some(was) = roles.get(&own) else {
                let new = NewAppRole {
                    name: role.name.clone(),
                    title: role.title.clone(),
                };
                let is = AppRole {
                    id: own,
                    name: new.name.clone(),
                    title: new.title.clone(),
                    version: 1,
                    grants: 0,
                    created_at: self.now,
                };
                self.tell(Step::AddAppRole(id, is.id, new), about(Does::Add, vec![]));
                self.keep_role(id, is);
                continue;
            };
            let change = AppRoleChange {
                name: Some(role.name.clone()),
                title: Some(role.title.clone()),
            };
            let (becomes, changes) = was.changed(&change);
            if !changes.is_empty() {
                let step = Step::ChangeAppRole(id, was.id, change);
                self.tell(step, about(Does::Change, changes));
                self.keep_role(id, becomes);
            }
        }
        let mut gone = BTreeSet::new();
        for was in roles.values().filter(|was| !kept.contains(&was.id)) {
            let at = format!("{at}.{}", was.name);
            let entry = PlanEntry {
                of: Some(app.clone()),
                ..entry(Does::Remove, Kind::AppRole, at, &was.name, &was.title)
            };
            self.goes(Step::RemoveAppRole(id, was.id), entry);
            if self.wanted.allow_remove {
                gone.insert(was.id);
            }
        }
        let mut count = 0;
        if let Some(there) = self.is.apps.get_mut(&id) {
            there.roles.retain(|id, _| !gone.contains(id));
            let goes = |grant: &GrantThere| grant.role.is_some_and(|role| gone.contains(&role));
            there.grants.retain(|_, grant| !goes(grant));
            count = there.roles.len();
        }
        // An app that has more already keeps them.
        if count > MOST_APP_ROLES.max(roles.len()) {
            let spot = wanted.first().map(|role| role.spot).unwrap_or_default();
            self.fault(spot, at, Misfit::TooManyAppRoles(count));
        }
    }

    fn keep_role(&mut self, app: AppId, role: AppRole) {
        if let Some(there) = self.is.apps.get_mut(&app) {
            there.roles.insert(role.id, role);
        }
    }

    fn front_check(&mut self, id: AppId, wanted: &WantedFrontCheck, at: &str) {
        let Some(there) = self.is.apps.get(&id) else {
            return;
        };
        let called = there.row.name.clone();
        let was = there.own.as_ref().and_then(|own| own.front_check.clone());
        let host = wanted.host.as_ref().map(|host| host.is.clone());
        let about = |does, kind, at: String, changes| PlanEntry {
            changes,
            ..entry(does, kind, at, &called.name, &called.title)
        };
        let Some(was) = was else {
            let Some(host) = host else {
                self.fault(wanted.spot, &format!("{at}.host"), Misfit::NoHost);
                return;
            };
            let key = wanted.proxy_key.as_ref();
            let new = NewFrontCheck {
                host: host.clone(),
                proxy_key: key.map_or(wanted.unknown_key, |key| key.is),
                proxy_networks: wanted.proxy_networks.clone().unwrap_or_default(),
                refuse_sent_headers: wanted.refuse_sent_headers.unwrap_or(true),
            };
            if key.is_none() {
                self.tells.without_proxy_key.push(called.name.clone());
            }
            let usual = FrontCheck {
                app: called.clone(),
                host: String::new(),
                proxy_networks: Vec::new(),
                refuse_sent_headers: true,
                version: 1,
                created_at: self.now,
            };
            let (check, changes) = usual.changed(&FrontCheckChange {
                host: Some(new.host.clone()),
                proxy_networks: Some(new.proxy_networks.clone()),
                refuse_sent_headers: Some(new.refuse_sent_headers),
            });
            let entry = about(Does::Add, Kind::FrontCheck, at.to_owned(), changes);
            self.keep_front_check(id, check, new.proxy_key);
            self.tell(Step::AddFrontCheck(id, new), entry);
            return;
        };
        // Only what differs, since a host that is named counts as taking the one before away.
        let change = FrontCheckChange {
            host: host.filter(|host| *host != was.check.host),
            proxy_networks: wanted
                .proxy_networks
                .clone()
                .filter(|networks| *networks != was.check.proxy_networks),
            refuse_sent_headers: wanted.refuse_sent_headers,
        };
        let (becomes, changes) = was.check.changed(&change);
        if !changes.is_empty() {
            let entry = about(Does::Change, Kind::FrontCheck, at.to_owned(), changes);
            self.keep_front_check(id, becomes, was.proxy_key);
            self.tell(Step::ChangeFrontCheck(id, change), entry);
        }
        if let Some(key) = &wanted.proxy_key
            && key.is != was.proxy_key
        {
            let at = format!("{at}.proxy_key");
            let entry = about(Does::Change, Kind::ProxyKey, at, vec![]);
            self.tell(Step::NewProxyKey(id, key.is), entry);
        }
    }

    fn keep_front_check(&mut self, id: AppId, check: FrontCheck, proxy_key: [u8; 32]) {
        if let Some(own) = self.own(id) {
            if let Some(oidc) = own.app.oidc_mut() {
                oidc.front_check_address = Some(back_address(&check.host));
            }
            own.front_check = Some(FrontCheckThere { check, proxy_key });
        }
    }

    /// No two apps have a front check at one host in the end. That another organization has the host is
    /// for the database to say, when it is applied.
    fn hosts(&mut self) {
        self.effort
            .spend(self.is.apps.len() + self.wanted.apps.len());
        let mut by_host: HashMap<&str, Vec<&str>> = HashMap::new();
        for there in self.is.apps.values() {
            let own = there.own.as_ref();
            if let Some(front_check) = own.and_then(|own| own.front_check.as_ref()) {
                let apps = by_host.entry(&front_check.check.host).or_default();
                apps.push(&there.row.name.name);
            }
        }
        let mut taken = Vec::new();
        for wanted in &self.wanted.apps {
            let check = wanted.front_check.as_ref();
            let Some(host) = check.and_then(|check| check.host.as_ref()) else {
                continue;
            };
            // Of any two, one is another than this.
            let mut others = by_host.get(&*host.is).into_iter().flatten();
            if let Some(other) = others.find(|name| **name != wanted.name) {
                taken.push((&wanted.name, host.spot, (*other).to_owned()));
            }
        }
        for (name, spot, other) in taken {
            self.host_taken(name, spot, other);
        }
        self.hosts_in_turn();
    }

    fn host_taken(&mut self, app: &str, spot: Spot, other: String) {
        let at = format!("{}.front_check.host", place_of_app(app));
        self.fault(spot, &at, Misfit::HostTaken(other));
    }

    /// Puts the changes of hosts in an order in which each host is free when an app takes it. Two apps
    /// that change places have none.
    fn hosts_in_turn(&mut self) {
        let mut moves = Vec::new();
        self.steps.retain(|step| match step {
            Step::ChangeFrontCheck(id, change) => {
                moves.push((*id, change.clone()));
                false
            }
            _ => true,
        });
        // Who has each host before, of those that change something.
        let mut held: HashMap<&str, usize> = HashMap::new();
        for (number, (id, _)) in moves.iter().enumerate() {
            let own = self.was.apps.get(id).and_then(|there| there.own.as_ref());
            if let Some(there) = own.and_then(|own| own.front_check.as_ref()) {
                held.insert(&there.check.host, number);
            }
        }
        // Whom each waits for, and who waits for each.
        let waits_for = |change: &FrontCheckChange| held.get(change.host.as_deref()?).copied();
        let waits: Vec<_> = moves.iter().map(|(_, change)| waits_for(change)).collect();
        let mut waiting: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut free = VecDeque::new();
        for (number, by) in waits.iter().enumerate() {
            match by {
                Some(by) => waiting.entry(*by).or_default().push(number),
                None => free.push_back(number),
            }
        }
        let mut done = BTreeSet::new();
        while let Some(number) = free.pop_front() {
            self.effort.spend(1);
            done.insert(number);
            free.extend(waiting.remove(&number).into_iter().flatten());
            if let Some((id, change)) = moves.get(number) {
                self.steps.push(Step::ChangeFrontCheck(*id, change.clone()));
            }
        }
        let Some(left) = (0..moves.len()).find(|number| !done.contains(number)) else {
            return;
        };
        let name = |number: usize| {
            let there = self.is.apps.get(&moves.get(number)?.0)?;
            Some(there.row.name.name.clone())
        };
        let other = waits.get(left).copied().flatten().and_then(name);
        let name = name(left);
        let mut apps = self.wanted.apps.iter();
        let wanted = apps.find(|one| Some(&one.name) == name.as_ref());
        let spot = wanted.map_or(Spot::default(), |one| one.spot);
        self.host_taken(&name.unwrap_or_default(), spot, other.unwrap_or_default());
    }

    fn opened_app(&mut self, wanted: &WantedOpenedApp) {
        let at = place_of_opened(wanted.app);
        let there = self.was.apps.get(&wanted.app);
        if there.is_none_or(|there| there.own.is_some()) {
            self.looked_at(at.clone(), None, None);
            self.fault(wanted.spot, &at, Misfit::NoOpenedApp);
            return;
        }
        self.look_at_app(wanted.app);
        self.mark(Mark::OpenedApp(wanted.app), wanted.spot, &at);
        if let Some(access) = &wanted.access {
            self.access(wanted.app, access, &format!("{at}.access"));
        }
    }

    fn access(&mut self, id: AppId, wanted: &[WantedAccess], at: &str) {
        let Some(there) = self.is.apps.get(&id) else {
            return;
        };
        let roles = there.roles.values();
        let roles: HashMap<_, _> = roles.map(|role| (role.name.clone(), role.id)).collect();
        // In the order of the file, and once each.
        let (mut asked, mut in_turn) = (BTreeSet::new(), Vec::new());
        for access in wanted {
            if let Some(grant) = self.one_access(&roles, access, at)
                && asked.insert(grant.clone())
            {
                in_turn.push(grant);
            }
        }
        let Some(there) = self.is.apps.get(&id) else {
            return;
        };
        let closed = there.row.serves.is_empty();
        let has: BTreeSet<_> = there.grants.values().collect();
        in_turn.retain(|grant| !has.contains(grant));
        let new = in_turn;
        let others: Vec<(AccessId, GrantThere)> = there
            .grants
            .iter()
            .filter(|(_, grant)| !asked.contains(grant))
            .map(|(id, grant)| (*id, grant.clone()))
            .collect();
        if closed && !new.is_empty() {
            let spot = wanted.first().map_or(Spot::default(), |first| first.spot);
            self.fault(spot, at, Misfit::NotOpenHere);
            return;
        }
        if !new.is_empty() {
            for entry in self.access_entries(id, Does::Add, &new, at) {
                self.tell_of(entry);
            }
            let new: Vec<_> = new.into_iter().map(|one| (AccessId::new(), one)).collect();
            if let Some(there) = self.is.apps.get_mut(&id) {
                there.grants.extend(new.iter().cloned());
            }
            self.steps.push(Step::GiveAccess(id, new));
        }
        if !others.is_empty() {
            let grants: Vec<_> = others.iter().map(|(_, grant)| grant.clone()).collect();
            let entries = self.access_entries(id, Does::Remove, &grants, at);
            let ids: Vec<_> = others.iter().map(|(id, _)| *id).collect();
            if self.wanted.allow_remove {
                entries.into_iter().for_each(|entry| self.tell_of(entry));
                if let Some(there) = self.is.apps.get_mut(&id) {
                    there.grants.retain(|_, grant| asked.contains(grant));
                }
                self.steps.push(Step::TakeAccess(id, ids));
            } else {
                entries.into_iter().for_each(|entry| self.stays(entry));
            }
        }
    }

    /// `roles` are those of the app, by their names.
    fn one_access(
        &mut self,
        roles: &HashMap<String, RoleId>,
        wanted: &WantedAccess,
        at: &str,
    ) -> Option<GrantThere> {
        if !self.goes_on(1) {
            return None;
        }
        let to = match &wanted.to {
            Holder::Person(who) => {
                let who = At {
                    spot: wanted.spot,
                    is: who.clone(),
                };
                self.person(&who, at).map(Holder::Person)
            }
            Holder::Group(name) => match self.groups_now.get(name).copied() {
                Some(id) => {
                    self.look_at_group(id);
                    Some(Holder::Group(id))
                }
                None => {
                    self.looked_at(place_of_group(name), None, None);
                    let was = self.groups_there.get(&**name);
                    let goes = was.is_some_and(|id| !self.is.groups.contains_key(id));
                    let why = if goes {
                        Misfit::GroupGoes
                    } else {
                        let groups = self.is.groups.values();
                        {
                            let there = self.told(groups.map(|there| &there.group.name));
                            Misfit::NoGroup(name.clone(), there)
                        }
                    };
                    self.fault(wanted.spot, at, why);
                    None
                }
            },
        };
        let role = match &wanted.role {
            None => None,
            Some(name) => {
                let Some(role) = roles.get(name) else {
                    let names = self.told(roles.keys());
                    self.fault(wanted.spot, at, Misfit::NoAppRole(name.clone(), names));
                    return None;
                };
                Some(*role)
            }
        };
        Some(GrantThere { to: to?, role })
    }

    /// The first names to choose from, for a fault that is kept.
    fn told<'b>(&self, names: impl Iterator<Item = &'b String>) -> Vec<String> {
        if self.faults.first.len() >= FAULTS_KEPT {
            return Vec::new();
        }
        let all: BTreeSet<_> = names.collect();
        all.into_iter().take(NAMES_TOLD).cloned().collect()
    }

    /// One entry for each role that the access comes with.
    fn access_entries(
        &self,
        id: AppId,
        does: Does,
        grants: &[GrantThere],
        at: &str,
    ) -> Vec<PlanEntry> {
        let apps = [self.is.apps.get(&id), self.was.apps.get(&id)];
        let name = |role: RoleId| {
            let mut roles = apps.iter().flatten().filter_map(|app| app.roles.get(&role));
            roles.next().map(|role| role.name.clone())
        };
        let mut by_role: BTreeMap<Option<String>, Vec<About>> = BTreeMap::new();
        for grant in grants {
            let who = by_role.entry(grant.role.and_then(name)).or_default();
            who.push(self.about(&grant.to));
        }
        let called = apps.iter().flatten().next().map(|app| app.row.name.clone());
        let Some(called) = called else {
            return Vec::new();
        };
        let entries = by_role.into_iter().map(|(role, mut who)| {
            who.sort();
            PlanEntry {
                role,
                who,
                ..entry(
                    does,
                    Kind::Access,
                    at.to_owned(),
                    &called.name,
                    &called.title,
                )
            }
        });
        entries.collect()
    }

    fn role(&mut self, wanted: &WantedRole) {
        let role = wanted.role;
        let at = format!("roles.{}", role.as_str());
        self.mark(Mark::Role(role), wanted.spot, &at);
        let has: BTreeSet<MembershipId> = holders(self.was, role).collect();
        self.looked_at(at.clone(), Some(format!("{has:?}")), Some(Mark::Role(role)));
        let asked = self.people(&wanted.people, &at);
        let new: Vec<_> = asked.difference(&has).copied().collect();
        let others: Vec<_> = has.difference(&asked).copied().collect();
        if role == Role::Owner {
            self.new_owners(&wanted.people, &has, &at);
        }
        let entry = |does, who: &[MembershipId]| PlanEntry {
            who: who.iter().map(|one| self.about_person(*one)).collect(),
            ..entry(does, Kind::Role, at.clone(), role.as_str(), role.as_str())
        };
        let (gives, takes) = (entry(Does::Add, &new), entry(Does::Remove, &others));
        let above_admin = |who: &[MembershipId]| {
            let owns = |id| {
                let person = self.was.people.get(id);
                person.is_some_and(|person| person.roles.contains(&Role::Owner))
            };
            !who.is_empty() && (role == Role::Owner || who.iter().any(owns))
        };
        let (gives_above, takes_above) = (above_admin(&new), above_admin(&others));
        if !new.is_empty() {
            self.tells.needs_owner |= gives_above;
            self.tell_of(gives);
            for person in new {
                self.steps.push(Step::GiveRole(person, role));
                if let Some(person) = self.is.people.get_mut(&person) {
                    person.roles.insert(role);
                }
            }
        }
        if others.is_empty() {
            return;
        }
        if !self.wanted.allow_remove {
            self.stays(takes);
            return;
        }
        self.tells.needs_owner |= takes_above;
        self.tell_of(takes);
        for person in others {
            self.steps.push(Step::TakeRole(person, role));
            if let Some(person) = self.is.people.get_mut(&person) {
                person.roles.remove(&role);
            }
        }
    }

    /// Who can be made an owner by a file. An admin may not make one, and the file is applied by an owner,
    /// or by nobody who looks. So it takes nothing that an admin decides:
    ///
    /// - An address. An admin can give it to somebody else once whoever had it is gone. The address of
    ///   somebody who is an owner already is out of an admin's reach.
    /// - The id of whoever left. An admin can invite them back, and whoever comes back begins with nothing.
    fn new_owners(&mut self, wanted: &[At<Who>], has: &BTreeSet<MembershipId>, at: &str) {
        for who in wanted {
            let id = match &who.is {
                Who::Id(id) => Some(*id),
                Who::Address(address) => {
                    match self
                        .by_address
                        .get(&address.to_ascii_lowercase())
                        .map(Vec::as_slice)
                    {
                        Some([only]) => Some(*only),
                        _ => None,
                    }
                }
            };
            let Some(id) = id.filter(|id| !has.contains(id)) else {
                continue;
            };
            // Nobody and several are told already.
            let Some(person) = self.was.people.get(&id) else {
                continue;
            };
            if let Some(left) = person.came_back {
                let why = Misfit::OwnerCameBack(id, person.name.clone(), left);
                self.fault(who.spot, at, why);
            } else if let Who::Address(address) = &who.is {
                let why = Misfit::OwnerByAddress(id, address.clone());
                self.fault(who.spot, at, why);
            }
        }
    }

    /// Whether anyone is an owner in the end. Whether one of them can come in is for the database to
    /// say.
    fn owners(&mut self) {
        let was = holders(self.was, Role::Owner).next().is_some();
        let is = holders(&self.is, Role::Owner).next().is_some();
        let list = self.wanted.roles.iter().find(|one| one.role == Role::Owner);
        if let Some(list) = list.filter(|_| was && !is) {
            self.fault(list.spot, "roles.owner", Misfit::NoOwnerLeft);
        }
    }

    /// Which keys do less in the end, because the one they go back to does.
    fn keys(&mut self) {
        self.effort.spend(self.was.keys.len());
        let mut of: BTreeMap<MembershipId, Vec<&KeyThere>> = BTreeMap::new();
        for key in &self.was.keys {
            of.entry(key.goes_back_to).or_default().push(key);
        }
        for (person, keys) in of {
            let role = |setup: &Setup| setup.people.get(&person).map(|there| highest(&there.roles));
            let (was, is) = (role(self.was), role(&self.is));
            if was == is {
                continue;
            }
            let About::Person { address, .. } = self.about_person(person) else {
                continue;
            };
            self.looked_at(
                format!("people.{address}.keys"),
                Some(format!("{keys:?}")),
                None,
            );
            for key in keys {
                let role = within_makers(key.role, &[is]);
                if role < within_makers(key.role, &[was]) {
                    self.tells.keys.push(KeyLowered {
                        id: key.id,
                        agent: key.agent.clone(),
                        role,
                    });
                }
            }
        }
    }

    /// Who gains and who loses an app, all of it taken together: someone who is taken out of a group
    /// and is in another that has the app loses nothing.
    fn effects(&mut self) {
        if self.faults.count > 0 || self.room.is_over() || !self.goes_on(0) {
            return;
        }
        let rules_open = self.was.rules.fault().is_some() != self.is.rules.fault().is_some();
        let changed: BTreeSet<GroupId> = self
            .is
            .groups
            .iter()
            .filter(|(id, is)| {
                let was = self.was.groups.get(id);
                was.is_none_or(|was| was.members != is.members)
            })
            .map(|(id, _)| *id)
            .collect();
        let rests_on = |app: &AppThere| {
            let mut to = app.grants.values().map(|grant| &grant.to);
            to.any(|to| matches!(to, Holder::Group(id) if changed.contains(id)))
        };
        // By their names, because one that is new has another id each time this is worked out, and it
        // has to come out the same.
        let all = self.was.apps.iter().chain(&self.is.apps);
        let ids: BTreeSet<_> = all.map(|(id, _)| *id).collect();
        let called = |id: AppId| {
            let there = self.is.apps.get(&id).or_else(|| self.was.apps.get(&id));
            let name = there.map(|there| there.row.name.name.clone());
            (name.unwrap_or_default(), id)
        };
        let mut apps: Vec<_> = ids.into_iter().map(called).collect();
        apps.sort();
        let touched = |(_, id): &(String, AppId)| {
            let (Some(was), Some(is)) = (self.was.apps.get(id), self.is.apps.get(id)) else {
                return true;
            };
            rules_open
                || was.grants != is.grants
                || was.row.disabled_at.is_some() != is.row.disabled_at.is_some()
                // Of the same groups as before, since the grants are the same.
                || rests_on(is)
        };
        apps.retain(touched);
        let mut room = ROOM_FOR_PEOPLE;
        for (_, id) in apps {
            if !self.goes_on(1) {
                return;
            }
            self.effect(id, &mut room);
        }
    }

    /// The same for one app. `room` is how many bytes are left to name people in.
    fn effect(&mut self, id: AppId, room: &mut usize) {
        let (was, is) = (self.was.apps.get(&id), self.is.apps.get(&id));
        let (before, after) = (
            was.map(|app| (self.was, app)),
            is.map(|app| (&self.is, app)),
        );
        let comes = openings(before, after, self.now, self.effort);
        let name = is.or(was).map(|app| app.row.name.clone());
        if let (None, Some(new)) = (was, is)
            && !comes.any
            && new.row.disabled_at.is_none()
        {
            self.tells.without_access.push(new.row.name.name.clone());
        }
        let who = [comes.gain, comes.lose, comes.other_roles];
        let [gain, lose, other_roles] = who.map(|who| self.some(&who, room));
        // What was read to know this counts as well.
        let grants = was
            .into_iter()
            .chain(is)
            .flat_map(|app| app.grants.values());
        let groups = grants.filter_map(|grant| match grant.to {
            Holder::Group(id) => Some(id),
            Holder::Person(_) => None,
        });
        let groups: BTreeSet<GroupId> = groups.collect();
        for group in groups {
            self.look_at_group(group);
        }
        self.look_at_app(id);
        if let Some(name) = name
            && gain.count + lose.count + other_roles.count > 0
        {
            self.tells.effects.push(Effect {
                name: name.name,
                title: name.title,
                gain,
                lose,
                other_roles,
            });
        }
    }

    /// All of them by name when there is room, and otherwise the first few.
    fn some(&self, who: &[MembershipId], room: &mut usize) -> People {
        let mut left = *room;
        let mut fits = |about: About| {
            left = left.checked_sub(bytes(texts_of(&about)))?;
            Some(about)
        };
        // It ends with the first that there is no room for.
        let all = who.iter().map(|id| fits(self.about_person(*id))).collect();
        let named: Vec<_> = if let Some(all) = all {
            *room = left;
            all
        } else {
            let first = who.iter().take(MOST_NAMED);
            let first: Vec<_> = first.map(|id| self.about_person(*id)).collect();
            *room = room.saturating_sub(bytes(first.iter().flat_map(texts_of)));
            first
        };
        People {
            count: who.len(),
            who: named,
        }
    }

    /// What a file sets can be named in a change for once, as long as it stays as it is.
    fn leave_to_files(&mut self) {
        for (at, spot, file) in std::mem::take(&mut self.kept) {
            let within = format!("{at}.");
            let mut entries = self.tells.changes.iter();
            if entries.any(|entry| entry.at == at || entry.at.starts_with(&within)) {
                self.fault(spot, &at, Misfit::KeptByFile(file));
            }
        }
    }

    fn done(mut self) -> Result<Planned, PlanFailure> {
        self.leave_to_files();
        if self.effort.is_over() {
            return Err(PlanFailure::TooMuch);
        }
        if self.faults.count > 0 {
            self.faults.first.sort_by_key(|fault| fault.spot);
            return Err(PlanFailure::Misfits(self.faults));
        }
        let ways = self.steps.iter().map(Step::ways).sum();
        if ways > MOST_WAYS {
            return Err(PlanFailure::TakesTooMuch(ways));
        }
        self.elsewhere();
        self.outlasting();
        let get_secrets = self.get_secrets();
        self.tell_roles_to_take();
        if self.effort.is_over() || self.room.is_over() {
            return Err(PlanFailure::TooMuch);
        }
        self.steps.sort_by_key(Step::place);
        let takes_away = |step: &Step| step.takes_away() || self.stops_something(step);
        self.tells.takes_away = self.steps.iter().any(takes_away);
        Ok(Planned {
            steps: self.steps,
            tells: self.tells,
            made: self.made,
            marks: self.marks,
            named: self.named,
            seen: self.seen,
            get_secrets,
        })
    }

    fn get_secrets(&mut self) -> BTreeMap<AppId, Vec<MembershipId>> {
        let mut all = BTreeMap::new();
        for step in &self.steps {
            if let Step::NewSecret(id, _) = step {
                // One that is off can be turned on again, and has its secret by then.
                let mut app = self.is.apps.get(id).cloned();
                if let Some(app) = &mut app {
                    app.row.disabled_at = None;
                }
                let after = app.as_ref().map(|app| (&self.is, app));
                all.insert(*id, openings(None, after, self.now, self.effort).gain);
            }
        }
        all
    }
}

fn holders(setup: &Setup, role: Role) -> impl Iterator<Item = MembershipId> {
    let people = setup.people.iter();
    people
        .filter(move |(_, person)| person.roles.contains(&role))
        .map(|(id, _)| *id)
}

fn mark_place(mark: Mark) -> String {
    match mark {
        Mark::Organization => "organization".to_owned(),
        Mark::Rules => "rules".to_owned(),
        Mark::Role(role) => format!("roles.{}", role.as_str()),
        Mark::OpenedApp(id) => place_of_opened(id),
        Mark::Person(id) => format!("people.{id}"),
        Mark::Group(id) => place_of_group(&id.to_string()),
        Mark::App(id) | Mark::FrontCheck(id) => place_of_app(&id.to_string()),
    }
}

/// A new app with nothing about it said.
fn usual(id: AppId, new: &NewApp, now: OffsetDateTime) -> App {
    App {
        id,
        name: new.name.clone(),
        title: new.title.clone(),
        enabled: true,
        version: 1,
        grants: 0,
        created_at: now,
        launch_address: None,
        needs_full_name: false,
        template: new.template.clone(),
        connection: AppConnection::Oidc(OidcConnection {
            client_id: id.to_string(),
            public: new.secret.is_none(),
            pkce_required: true,
            redirect_addresses: Vec::new(),
            logout_addresses: Vec::new(),
            groups_in_id_token: false,
            profile_in_id_token: false,
            offline_access: false,
            outlasts_sign_out: false,
            tell_sign_out_address: None,
            front_check_address: None,
        }),
    }
}

/// An app as it is once it was added.
fn added(id: AppId, new: &NewApp, here: OrganizationId, now: OffsetDateTime) -> AppThere {
    let mut app = usual(id, new, now);
    if let Some(oidc) = app.oidc_mut() {
        oidc.pkce_required = new.pkce_required;
    }
    there(app, new.secret, here)
}

fn there(app: App, secret: Option<[u8; 32]>, here: OrganizationId) -> AppThere {
    AppThere {
        row: AppRow {
            name: Mention {
                id: app.id,
                name: app.name.clone(),
                title: app.title.clone(),
            },
            owner: here,
            disabled_at: None,
            serves: BTreeSet::from([here]),
        },
        own: Some(OwnApp {
            look: Box::default(),
            sign_up: SignUpThere::default(),
            app,
            secret,
            front_check: None,
            said: SamlSaid::default(),
            provisioning: None,
            open_to: Vec::new(),
        }),
        owner_title: None,
        roles: BTreeMap::new(),
        grants: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_or_said_is_counted_in_bytes() {
        let texts = ["", "four", "seven77"].map(str::to_owned);
        assert_eq!(bytes(&texts), 3 * AROUND + 11);
        let entry = PlanEntry {
            who: vec![About::Person {
                name: "Bo".to_owned(),
                address: "bo@b.example".to_owned(),
            }],
            changes: vec![Change {
                field: "title".to_owned(),
                from: "Old".to_owned(),
                to: "New".to_owned(),
            }],
            ..entry(Does::Change, Kind::Group, "groups.a".to_owned(), "a", "New")
        };
        assert_eq!(size(&entry), 8 * AROUND + 12 + 11 + 14);
        let mut room = Room(Some(3));
        assert!(room.take(2) && room.take(1) && !room.is_over());
        assert!(!room.take(1) && room.is_over() && !room.take(0));
    }
}
