//! From what a file asks for and what is there to what has to be done.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use time::OffsetDateTime;

use super::opens::openers;
use super::{
    About, AppThere, At, Does, Effect, Elsewhere, FrontCheckThere, GrantThere, GroupThere, Kind,
    MOST_NAMED, Mark, Misfit, OwnApp, People, PlanEntry, PlanFault, Planned, Setup, Spot, Step,
    Tells, Wanted, WantedAccess, WantedApp, WantedAppRole, WantedFrontCheck, WantedGroup,
    WantedOpenedApp, WantedOrganization, WantedRole, WantedRules, Who,
};
use crate::{
    AccessId, App, AppChange, AppId, AppRole, AppRoleChange, AppRow, Change, FrontCheck,
    FrontCheckChange, Group, GroupChange, GroupId, Holder, MembershipId, Mention, NewApp,
    NewAppRole, NewFrontCheck, NewGroup, OidcConnection, OrganizationFailure, OrganizationId, Role,
    RoleId, RulesFault, SettingsChange, back_address,
};

/// How many names a fault gives to choose from.
const NAMES_TOLD: usize = 200;

/// What would make the organization as the file wants it. Everything is judged by how it is in the
/// end, so a file can name an owner in the place of another. What the database alone knows is judged
/// there: whether an owner has the means to come in, and whether another organization has a host.
///
/// `now` is when it is worked out.
pub fn work_out(
    was: &Setup,
    wanted: &Wanted,
    now: OffsetDateTime,
) -> Result<Planned, Vec<PlanFault>> {
    let mut by_address: HashMap<String, Vec<MembershipId>> = HashMap::new();
    for (id, person) in &was.people {
        let address = person.address.to_ascii_lowercase();
        by_address.entry(address).or_default().push(*id);
    }
    let mut work = Work {
        was,
        wanted,
        now,
        by_address,
        is: was.clone(),
        steps: Vec::new(),
        tells: Tells::default(),
        marks: BTreeSet::new(),
        seen: BTreeMap::new(),
        faults: Vec::new(),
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
    // First what goes, so that nothing else of the file can rest on it.
    work.not_named_any_more();
    for (group, id) in wanted.groups.iter().zip(groups) {
        if let Some(id) = id {
            work.group(group, id);
        }
    }
    work.outside_ids();
    for (app, id) in wanted.apps.iter().zip(apps) {
        if let Some(id) = id {
            work.app(app, id);
        }
    }
    work.hosts();
    for app in &wanted.opened_apps {
        work.opened_app(app);
    }
    for role in &wanted.roles {
        work.role(role);
    }
    work.owners();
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
    /// As it becomes.
    is: Setup,
    steps: Vec<Step>,
    tells: Tells,
    marks: BTreeSet<Mark>,
    seen: BTreeMap<String, String>,
    faults: Vec<PlanFault>,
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
    }
}

/// An address or an outside id as a file has it, where empty text takes it away.
fn or_none(text: &str) -> Option<String> {
    Some(text.to_owned()).filter(|text| !text.is_empty())
}

/// The names of settings as they are in a file, which has no part for the connection.
fn as_in_file(changes: Vec<Change>) -> Vec<Change> {
    let named = changes.into_iter().map(|change| Change {
        field: change.field.trim_start_matches("oidc.").to_owned(),
        ..change
    });
    named.collect()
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
        self.faults.push(PlanFault {
            spot,
            at: at.to_owned(),
            why,
        });
    }

    fn tell(&mut self, step: Step, entry: PlanEntry) {
        self.steps.push(step);
        self.tells.changes.push(entry);
    }

    /// Takes something for this file. Refused when another has it.
    fn mark(&mut self, mark: Mark, spot: Spot, at: &str) {
        match self.was.marks.get(&mark) {
            Some(file) if !self.is_ours(file) => {
                let file = file.clone();
                self.fault(spot, at, Misfit::SetByFile(file));
            }
            Some(file) if *file == self.wanted.file => {}
            _ => self.tells.takes_up += 1,
        }
        self.marks.insert(mark);
    }

    /// Whether what this file sets is what the plan is about: its own, or that of the one it follows.
    fn is_ours(&self, file: &str) -> bool {
        file == self.wanted.file || self.wanted.takes_over.as_deref() == Some(file)
    }

    /// Notes something that the plan rests on, as it is.
    fn looked_at(&mut self, at: String, what: Option<String>, mark: Option<Mark>) {
        let file = mark.and_then(|mark| self.was.marks.get(&mark));
        self.seen.insert(at, format!("{what:?} {file:?}"));
    }

    fn look_at_group(&mut self, id: GroupId) {
        if let Some(there) = self.was.groups.get(&id) {
            let (at, there) = (place_of_group(&there.group.name), format!("{there:?}"));
            self.looked_at(at, Some(there), Some(Mark::Group(id)));
        }
    }

    fn look_at_app(&mut self, id: AppId) {
        if let Some(there) = self.was.apps.get(&id) {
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
        let found = match &who.is {
            Who::Id(id) => self.was.people.contains_key(id).then_some(vec![*id]),
            Who::Address(address) => self.by_address.get(&address.to_ascii_lowercase()).cloned(),
        };
        let key = match &who.is {
            Who::Id(id) => format!("people.{id}"),
            Who::Address(address) => format!("people.{}", address.to_ascii_lowercase()),
        };
        self.looked_at(key, found.as_ref().map(|found| format!("{found:?}")), None);
        match found.as_deref() {
            Some([only]) => Some(*only),
            Some([_, ..]) => {
                self.fault(who.spot, at, Misfit::SeveralHere);
                None
            }
            _ => {
                self.fault(who.spot, at, Misfit::NobodyHere);
                None
            }
        }
    }

    /// All of the people whom a file names, once each.
    fn people(&mut self, who: &[At<Who>], at: &str) -> BTreeSet<MembershipId> {
        who.iter().filter_map(|one| self.person(one, at)).collect()
    }

    fn organization(&mut self, wanted: &WantedOrganization) {
        let at = "organization";
        self.mark(Mark::Organization, wanted.spot, at);
        let was = &self.was.settings;
        self.looked_at(
            at.to_owned(),
            Some(format!("{was:?}")),
            Some(Mark::Organization),
        );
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
        let change = SettingsChange {
            name: None,
            title: wanted.title.clone(),
            audit_kept_days: wanted.audit_kept_days,
        };
        let (becomes, changes) = was.changed(&change);
        if changes.is_empty() {
            return;
        }
        self.tells.needs_owner |= becomes.audit_kept_days < was.audit_kept_days;
        let called = &becomes.organization;
        let entry = PlanEntry {
            changes,
            ..entry(
                Does::Change,
                Kind::Organization,
                at.to_owned(),
                &called.name,
                &called.title,
            )
        };
        self.is.settings = becomes;
        self.tell(Step::ChangeSettings(change), entry);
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
        let at = place_of_group(&wanted.name);
        let named = |name: &str| {
            let mut all = self.was.groups.iter();
            all.find(|(_, there)| there.group.name == name)
                .map(|(id, _)| *id)
        };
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
        let at = place_of_app(&wanted.name);
        let named = |name: &str| {
            let mut all = self.was.apps.iter();
            all.find(|(_, there)| there.own.is_some() && there.row.name.name == name)
                .map(|(id, _)| *id)
        };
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
        for mark in gone {
            match mark {
                Mark::Group(id) => self.group_goes(id),
                Mark::App(id) => self.app_goes(id),
                Mark::FrontCheck(id) => self.front_check_goes(id),
                // There is always one of these, so there is nothing to remove.
                Mark::Organization | Mark::Rules => self.let_go(mark, mark_place(mark)),
                // The file names them further on.
                Mark::Role(role) if self.wanted.roles.iter().any(|one| one.role == role) => {}
                Mark::OpenedApp(id) if self.wanted.opened_apps.iter().any(|one| one.app == id) => {}
                Mark::Role(_) | Mark::OpenedApp(_) => self.let_go(mark, mark_place(mark)),
            }
        }
    }

    /// No file sets it from then on, and nothing else about it changes.
    fn let_go(&mut self, mark: Mark, at: String) {
        self.looked_at(format!("set by a file: {at}"), None, Some(mark));
        self.tells.lets_go.push(at);
    }

    fn goes(&mut self, step: Step, entry: PlanEntry) {
        if self.wanted.allow_remove {
            self.tell(step, entry);
        } else {
            self.tells.left.push(entry);
        }
    }

    fn group_goes(&mut self, id: GroupId) {
        self.look_at_group(id);
        let Some(there) = self.was.groups.get(&id) else {
            return;
        };
        let (name, title) = (&there.group.name, &there.group.title);
        let at = place_of_group(name);
        let entry = entry(Does::Remove, Kind::Group, at.clone(), name, title);
        self.goes(Step::RemoveGroup(id), entry);
        if self.wanted.allow_remove {
            self.is.groups.remove(&id);
            for app in self.is.apps.values_mut() {
                app.grants.retain(|_, grant| grant.to != Holder::Group(id));
            }
        } else {
            self.let_go(Mark::Group(id), at);
        }
    }

    fn app_goes(&mut self, id: AppId) {
        self.look_at_app(id);
        let Some(there) = self.was.apps.get(&id) else {
            return;
        };
        let (name, title) = (&there.row.name.name, &there.row.name.title);
        let at = place_of_app(name);
        let entry = entry(Does::Remove, Kind::App, at.clone(), name, title);
        self.goes(Step::RemoveApp(id), entry);
        if self.wanted.allow_remove {
            self.gone_elsewhere(id, None);
            self.is.apps.remove(&id);
        } else {
            self.let_go(Mark::App(id), at);
        }
    }

    fn front_check_goes(&mut self, id: AppId) {
        // With an app that is not named any more, it goes or stays as well.
        let goes = self.was.marks.get(&Mark::App(id));
        let with_app =
            !self.marks.contains(&Mark::App(id)) && goes.is_some_and(|file| self.is_ours(file));
        self.look_at_app(id);
        let Some(there) = self.was.apps.get(&id) else {
            return;
        };
        let has_one = there
            .own
            .as_ref()
            .is_some_and(|own| own.front_check.is_some());
        if with_app || !has_one {
            return;
        }
        let (name, title) = (&there.row.name.name, &there.row.name.title);
        let at = format!("{}.front_check", place_of_app(name));
        let entry = entry(Does::Remove, Kind::FrontCheck, at.clone(), name, title);
        self.goes(Step::EndFrontCheck(id), entry);
        if self.wanted.allow_remove {
            if let Some(own) = self.own(id)
                && let Some(ended) = own.front_check.take()
            {
                let back = back_address(&ended.check.host);
                own.app.oidc.redirect_addresses.retain(|one| *one != back);
            }
        } else {
            self.let_go(Mark::FrontCheck(id), at);
        }
    }

    /// Says that others lose this app, or this role in it, when it is open to any.
    fn gone_elsewhere(&mut self, id: AppId, role: Option<&str>) {
        let Some(there) = self.was.apps.get(&id) else {
            return;
        };
        let open_to = there.own.as_ref().map_or(&[][..], |own| &own.open_to);
        if open_to.is_empty() {
            return;
        }
        let first = open_to.iter().take(MOST_NAMED);
        self.tells.elsewhere.push(Elsewhere {
            name: there.row.name.name.clone(),
            title: there.row.name.title.clone(),
            role: role.map(str::to_owned),
            count: open_to.len(),
            first: first.map(|one| one.title.clone()).collect(),
        });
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
        let twice: Vec<String> = holders
            .iter()
            .filter(|(_, groups)| groups.len() > 1)
            .map(|(outside, _)| (*outside).to_owned())
            .collect();
        let freed = self.was.groups.iter().filter(|(id, there)| {
            let outside = there.group.external_id.as_deref();
            let holds = outside.and_then(|outside| holders.get(outside));
            holds.is_some_and(|groups| !groups.contains(id))
        });
        let freed: Vec<GroupId> = freed.map(|(id, _)| *id).collect();
        for group in &self.wanted.groups {
            let Some(outside) = group
                .external_id
                .as_ref()
                .filter(|id| twice.contains(&id.is))
            else {
                continue;
            };
            let other = self.is.groups.values().find(|there| {
                there.group.name != group.name
                    && there.group.external_id.as_ref() == Some(&outside.is)
            });
            let other = other.map(|there| there.group.name.clone());
            let at = format!("{}.external_id", place_of_group(&group.name));
            let why = Misfit::OutsideIdTaken(other.unwrap_or_default());
            self.fault(outside.spot, &at, why);
        }
        if !freed.is_empty() {
            self.steps.push(Step::FreeOutsideIds(freed));
        }
    }

    fn app(&mut self, wanted: &WantedApp, found: Found<AppId>) {
        let at = place_of_app(&wanted.name);
        let id = match found {
            Found::New(id) => {
                self.new_app(wanted, id, &at);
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
        if let Some(access) = &wanted.access {
            self.access(id, access, &format!("{at}.access"));
        }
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
        let mut redirect = redirect.map(|list| list.is.clone()).unwrap_or_default();
        // The database wants one from the start, and adding the front check puts its own there anyway.
        if let Some(host) = host {
            let back = back_address(&host.is);
            redirect.retain(|one| *one != back);
            redirect.push(back);
        }
        if redirect.is_empty() {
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
            launch_address: wanted.launch_address.as_deref().and_then(or_none),
            offline_access: wanted.offline_access.unwrap_or(false),
            outlasts_sign_out: wanted.outlasts_sign_out.unwrap_or(false),
            tell_sign_out_address: wanted.tell_sign_out_address.as_deref().and_then(or_none),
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
            launch_address: Some(new.launch_address.clone()),
            offline_access: Some(new.offline_access),
            outlasts_sign_out: Some(new.outlasts_sign_out),
            tell_sign_out_address: Some(new.tell_sign_out_address.clone()),
            ..AppChange::default()
        });
        changes.extend(as_in_file(others));
        let entry = PlanEntry {
            changes: without_own(changes, host.map(|host| host.is.as_str())),
            ..entry(Does::Add, Kind::App, at.to_owned(), &new.name, &new.title)
        };
        // One that has only a front check never shows a secret.
        let own = wanted.redirect_addresses.as_ref();
        let signs_in = own.is_some_and(|own| !own.is.is_empty());
        if !public && signs_in && wanted.secret.is_none() {
            self.tells.without_secret.push(new.name.clone());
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

    fn change_app(&mut self, wanted: &WantedApp, id: AppId, at: &str) {
        let Some(own) = self.own(id) else { return };
        let (app, secret) = (own.app.clone(), own.secret);
        let public = app.oidc.public;
        if let Some(asked) = wanted.public.as_ref().filter(|asked| asked.is != public) {
            let at = format!("{at}.public");
            self.fault(asked.spot, &at, Misfit::PublicNeverChanges);
            return;
        }
        let pkce = wanted.pkce_required.as_ref().map(|pkce| pkce.is);
        self.may_be_public(wanted, public, pkce.unwrap_or(true), at);
        // The address of its front check goes without saying, whatever the file has. That of a host which
        // the file names was left out when it was read.
        let host = self.own(id).and_then(|own| own.front_check.as_ref());
        let host = host.map(|there| there.check.host.clone());
        let back = host.as_deref().map(back_address);
        let listed: Vec<_> = app.oidc.redirect_addresses.clone();
        let is_back = |one: &String| Some(one) == back.as_ref();
        let mut redirect = None;
        if let Some(wanted) = &wanted.redirect_addresses {
            let others = |list: &[String]| -> Vec<String> {
                list.iter().filter(|one| !is_back(one)).cloned().collect()
            };
            if others(&wanted.is) != others(&listed) {
                let mut all = others(&wanted.is);
                all.extend(back.clone());
                redirect = Some(all);
            }
        }
        let left = redirect.as_ref().unwrap_or(&listed);
        if left.is_empty() && wanted.front_check.is_none() {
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
            redirect_addresses: redirect,
            logout_addresses: wanted.logout_addresses.clone(),
            groups_in_id_token: wanted.groups_in_id_token,
            launch_address: wanted.launch_address.as_deref().map(or_none),
            offline_access: wanted.offline_access,
            outlasts_sign_out: wanted.outlasts_sign_out,
            tell_sign_out_address: wanted.tell_sign_out_address.as_deref().map(or_none),
        };
        let (becomes, changes) = app.changed(&change);
        let (name, title) = (becomes.name.clone(), becomes.title.clone());
        if !changes.is_empty() {
            // What is as it is says nothing, or turning an app off that is off would take something.
            let change = AppChange {
                enabled: change.enabled.filter(|enabled| *enabled != app.enabled),
                ..change
            };
            let changes = without_own(as_in_file(changes), host.as_deref());
            let entry = PlanEntry {
                changes,
                ..entry(Does::Change, Kind::App, at.to_owned(), &name, &title)
            };
            if becomes.enabled != app.enabled {
                self.turned_off(id, !becomes.enabled);
                if !becomes.enabled {
                    self.gone_elsewhere(id, None);
                }
            }
            if let Some(there) = self.is.apps.get_mut(&id) {
                there.row.name.name.clone_from(&name);
                there.row.name.title.clone_from(&title);
                if let Some(own) = &mut there.own {
                    own.app = becomes;
                }
            }
            self.tell(Step::ChangeApp(id, change), entry);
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
        let named = |name: &str| roles.values().find(|was| was.name == name);
        let mut kept = BTreeSet::new();
        for role in wanted {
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
        for was in roles.values().filter(|was| !kept.contains(&was.id)) {
            let at = format!("{at}.{}", was.name);
            let entry = PlanEntry {
                of: Some(app.clone()),
                ..entry(Does::Remove, Kind::AppRole, at, &was.name, &was.title)
            };
            self.goes(Step::RemoveAppRole(id, was.id), entry);
            if self.wanted.allow_remove {
                self.gone_elsewhere(id, Some(&was.name));
            }
            if self.wanted.allow_remove
                && let Some(there) = self.is.apps.get_mut(&id)
            {
                there.roles.remove(&was.id);
                there.grants.retain(|_, grant| grant.role != Some(was.id));
            }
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
            own.front_check = Some(FrontCheckThere { check, proxy_key });
        }
    }

    /// No two apps have a front check at one host in the end. That another organization has the host is
    /// for the database to say, when it is applied.
    fn hosts(&mut self) {
        for wanted in &self.wanted.apps {
            let check = wanted.front_check.as_ref();
            let Some(host) = check.and_then(|check| check.host.as_ref()) else {
                continue;
            };
            let at_host = |there: &&AppThere| {
                let own = there.own.as_ref();
                let check = own.and_then(|own| own.front_check.as_ref());
                there.row.name.name != wanted.name
                    && check.is_some_and(|there| there.check.host == host.is)
            };
            let other = self.is.apps.values().find(at_host);
            if let Some(other) = other.map(|there| there.row.name.name.clone()) {
                self.host_taken(&wanted.name, host.spot, other);
            }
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
        let was = |id: &AppId| {
            let own = self.was.apps.get(id)?.own.as_ref()?;
            let host = &own.front_check.as_ref()?.check.host;
            Some((host.clone(), *id))
        };
        let mut held: BTreeMap<String, AppId> =
            moves.iter().filter_map(|(id, _)| was(id)).collect();
        while !moves.is_empty() {
            let by = |change: &FrontCheckChange| {
                let host = change.host.as_ref();
                host.and_then(|host| held.get(host)).copied()
            };
            let free = moves.iter().position(|(_, change)| by(change).is_none());
            let (id, change) = moves.remove(free.unwrap_or(0));
            if free.is_none() {
                let name = |id: AppId| {
                    let there = self.is.apps.get(&id);
                    there.map(|there| there.row.name.name.clone())
                };
                let (name, other) = (name(id), by(&change).and_then(name));
                let mut apps = self.wanted.apps.iter();
                let wanted = apps.find(|one| Some(&one.name) == name.as_ref());
                let spot = wanted.map_or(Spot::default(), |one| one.spot);
                self.host_taken(&name.unwrap_or_default(), spot, other.unwrap_or_default());
                return;
            }
            held.retain(|_, by| *by != id);
            self.steps.push(Step::ChangeFrontCheck(id, change));
        }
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
        let mut asked: Vec<GrantThere> = Vec::new();
        for access in wanted {
            if let Some(grant) = self.one_access(id, access, at)
                && !asked.contains(&grant)
            {
                asked.push(grant);
            }
        }
        let Some(there) = self.is.apps.get(&id) else {
            return;
        };
        let closed = there.row.serves.is_empty();
        let has = |grant: &GrantThere| there.grants.values().any(|one| one == grant);
        let new: Vec<_> = asked.iter().filter(|grant| !has(grant)).cloned().collect();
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
                self.tells.changes.push(entry);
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
                self.tells.changes.extend(entries);
                if let Some(there) = self.is.apps.get_mut(&id) {
                    there.grants.retain(|id, _| !ids.contains(id));
                }
                self.steps.push(Step::TakeAccess(id, ids));
            } else {
                self.tells.left.extend(entries);
            }
        }
    }

    fn one_access(&mut self, app: AppId, wanted: &WantedAccess, at: &str) -> Option<GrantThere> {
        let to = match &wanted.to {
            Holder::Person(who) => {
                let who = At {
                    spot: wanted.spot,
                    is: who.clone(),
                };
                self.person(&who, at).map(Holder::Person)
            }
            Holder::Group(name) => {
                let mut groups = self.is.groups.values();
                let group = groups.find(|there| there.group.name == *name);
                let id = group.map(|there| there.group.id);
                match id {
                    Some(id) => {
                        self.look_at_group(id);
                        Some(Holder::Group(id))
                    }
                    None => {
                        self.looked_at(place_of_group(name), None, None);
                        let mut was = self.was.groups.iter();
                        let goes = was.any(|(id, there)| {
                            there.group.name == *name && !self.is.groups.contains_key(id)
                        });
                        let groups = self.is.groups.values().take(NAMES_TOLD);
                        let names = groups.map(|there| there.group.name.clone()).collect();
                        let why = if goes {
                            Misfit::GroupGoes
                        } else {
                            Misfit::NoGroup(names)
                        };
                        self.fault(wanted.spot, at, why);
                        None
                    }
                }
            }
        };
        let role = match &wanted.role {
            None => None,
            Some(name) => {
                let there = self.is.apps.get(&app)?;
                let role = there.roles.values().find(|role| role.name == *name);
                let Some(role) = role else {
                    let names = there.roles.values().take(NAMES_TOLD);
                    let names = names.map(|role| role.name.clone()).collect();
                    self.fault(wanted.spot, at, Misfit::NoAppRole(names));
                    return None;
                };
                Some(role.id)
            }
        };
        Some(GrantThere { to: to?, role })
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
            self.tells.changes.push(gives);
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
            self.tells.left.push(takes);
            return;
        }
        self.tells.needs_owner |= takes_above;
        self.tells.changes.push(takes);
        for person in others {
            self.steps.push(Step::TakeRole(person, role));
            if let Some(person) = self.is.people.get_mut(&person) {
                person.roles.remove(&role);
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

    /// Who gains and who loses an app, all of it taken together: someone who is taken out of a group
    /// and is in another that has the app loses nothing.
    fn effects(&mut self) {
        if !self.faults.is_empty() {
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
        let ids: BTreeSet<AppId> = self
            .was
            .apps
            .keys()
            .chain(self.is.apps.keys())
            .copied()
            .collect();
        for id in ids {
            let (was, is) = (self.was.apps.get(&id), self.is.apps.get(&id));
            let same = match (was, is) {
                (Some(was), Some(is)) => {
                    was.grants == is.grants
                        && was.row.disabled_at.is_some() == is.row.disabled_at.is_some()
                        && !rests_on(was)
                        && !rests_on(is)
                }
                _ => false,
            };
            if same && !rules_open {
                continue;
            }
            let now = self.now;
            let before = was.map(|app| openers(self.was, &self.was.rules, app, now));
            let after = is.map(|app| openers(&self.is, &self.is.rules, app, now));
            let (before, after) = (before.unwrap_or_default(), after.unwrap_or_default());
            let name = is.or(was).map(|app| app.row.name.clone());
            if let (None, Some(new)) = (was, is)
                && after.is_empty()
                && new.row.disabled_at.is_none()
            {
                self.tells.without_access.push(new.row.name.name.clone());
            }
            // What was read to know this counts as well.
            let groups = was
                .into_iter()
                .chain(is)
                .flat_map(|app| app.grants.values());
            let groups: BTreeSet<GroupId> = groups
                .filter_map(|grant| match grant.to {
                    Holder::Group(id) => Some(id),
                    Holder::Person(_) => None,
                })
                .collect();
            for group in groups {
                self.look_at_group(group);
            }
            self.look_at_app(id);
            let none_in = |other: &BTreeMap<_, _>, id: &MembershipId| !other.contains_key(id);
            let gain = self.some(after.keys().filter(|id| none_in(&before, id)));
            let lose = self.some(before.keys().filter(|id| none_in(&after, id)));
            let other = |(id, roles): &(&MembershipId, &BTreeSet<String>)| {
                before.get(id).is_some_and(|was| was != *roles)
            };
            let other_roles = self.some(after.iter().filter(other).map(|(id, _)| id));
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
        self.tells
            .effects
            .sort_by(|one, other| one.name.cmp(&other.name));
    }

    fn some<'b>(&self, who: impl Iterator<Item = &'b MembershipId>) -> People {
        let mut people = People::default();
        for id in who {
            if people.count < MOST_NAMED {
                people.first.push(self.about_person(*id));
            }
            people.count += 1;
        }
        people
    }

    fn done(mut self) -> Result<Planned, Vec<PlanFault>> {
        if !self.faults.is_empty() {
            self.faults.sort_by_key(|fault| fault.spot);
            return Err(self.faults);
        }
        self.steps.sort_by_key(Step::place);
        self.tells.takes_away = self.steps.iter().any(Step::takes_away);
        Ok(Planned {
            steps: self.steps,
            tells: self.tells,
            marks: self.marks,
            seen: self.seen,
        })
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
        Mark::Group(id) => place_of_group(&id.to_string()),
        Mark::App(id) | Mark::FrontCheck(id) => place_of_app(&id.to_string()),
    }
}

/// Leaves the address of the front check out of what is told of an app: it follows from the host.
fn without_own(changes: Vec<Change>, host: Option<&str>) -> Vec<Change> {
    let Some(back) = host.map(back_address) else {
        return changes;
    };
    let strip = |list: &str| {
        let others = list.split(' ').filter(|one| *one != back);
        others.collect::<Vec<_>>().join(" ")
    };
    let told = changes.into_iter().map(|change| match &*change.field {
        "redirect_addresses" => Change {
            from: strip(&change.from),
            to: strip(&change.to),
            ..change
        },
        _ => change,
    });
    told.filter(|change| change.from != change.to).collect()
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
        oidc: OidcConnection {
            client_id: id.to_string(),
            public: new.secret.is_none(),
            pkce_required: true,
            redirect_addresses: Vec::new(),
            logout_addresses: Vec::new(),
            groups_in_id_token: false,
            offline_access: false,
            outlasts_sign_out: false,
            tell_sign_out_address: None,
        },
    }
}

/// An app as it is once it was added.
fn added(id: AppId, new: &NewApp, here: OrganizationId, now: OffsetDateTime) -> AppThere {
    let mut app = usual(id, new, now);
    app.oidc.pkce_required = new.pkce_required;
    AppThere {
        row: AppRow {
            name: Mention {
                id,
                name: new.name.clone(),
                title: new.title.clone(),
            },
            owner: here,
            disabled_at: None,
            serves: BTreeSet::from([here]),
        },
        own: Some(OwnApp {
            app,
            secret: new.secret,
            front_check: None,
            open_to: Vec::new(),
        }),
        owner_title: None,
        roles: BTreeMap::new(),
        grants: BTreeMap::new(),
    }
}
