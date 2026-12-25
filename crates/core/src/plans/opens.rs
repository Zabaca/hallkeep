//! Who can open an app, for all of an organization at once.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use time::OffsetDateTime;

use super::effort::Effort;
use super::{AppThere, Setup};
use crate::{Holder, MembershipId, MembershipRow, OrganizationRow, Rules, judge_opening};

/// Everyone who can open an app, each with the number of the roles in it that they have.
#[derive(Default)]
pub(super) struct Openers {
    who: BTreeMap<MembershipId, usize>,
    roles: Vec<BTreeSet<String>>,
}

impl Openers {
    pub fn who(&self) -> impl Iterator<Item = &MembershipId> {
        self.who.keys()
    }

    pub fn is_empty(&self) -> bool {
        self.who.is_empty()
    }

    /// None for someone who cannot open it.
    pub fn roles(&self, person: &MembershipId) -> Option<&BTreeSet<String>> {
        self.roles.get(*self.who.get(person)?)
    }
}

/// Everyone who can open an app.
///
/// [`judge_opening`] says who can, as it does for a single person. It is asked once for all who were
/// given access by the same entries, because nothing else tells the people of one organization apart
/// there: a group that everyone is in can have access to hundreds of apps. What this takes is as much
/// as there are people in each of those entries, together.
pub(super) fn openers(
    setup: &Setup,
    rules: &Rules,
    app: &AppThere,
    now: OffsetDateTime,
    effort: &mut Effort,
) -> Openers {
    let grants: Vec<_> = app.grants.values().collect();
    // Which of the entries are about each.
    let mut people: BTreeMap<MembershipId, Vec<usize>> = BTreeMap::new();
    for (at, grant) in grants.iter().enumerate() {
        let one;
        let members = match grant.to {
            Holder::Person(person) => {
                one = BTreeSet::from([person]);
                Some(&one)
            }
            Holder::Group(group) => setup.groups.get(&group).map(|group| &group.members),
        };
        for person in members.into_iter().flatten() {
            if !effort.spend(1) {
                return Openers::default();
            }
            if setup.people.contains_key(person) {
                people.entry(*person).or_default().push(at);
            }
        }
    }
    let mut by_entries: HashMap<Vec<usize>, Option<usize>> = HashMap::new();
    let mut openers = Openers::default();
    for (person, entries) in people {
        let known = by_entries.get(&entries).copied();
        let number = known.unwrap_or_else(|| {
            effort.spend(entries.len());
            let access = entries.iter().filter_map(|at| {
                let role = grants.get(*at)?.role;
                let role = role.and_then(|role| app.roles.get(&role));
                Some(role.map(|role| role.name.clone()))
            });
            let member = MembershipRow {
                id: MembershipId::from_uuid(uuid::Uuid::nil()),
                organization: setup.settings.organization.id,
                ended_at: None,
                shown: Some(OrganizationRow {
                    name: setup.settings.organization.name.clone(),
                    title: setup.settings.organization.title.clone(),
                    rules: rules.clone(),
                }),
                inside: Vec::new(),
                groups: BTreeSet::new(),
                access: access.collect(),
            };
            let roles = judge_opening(app.row.clone(), member, now).ok();
            let number = roles.map(|roles| {
                openers.roles.push(roles);
                openers.roles.len() - 1
            });
            by_entries.insert(entries, number);
            number
        });
        if let Some(number) = number {
            openers.who.insert(person, number);
        }
    }
    openers
}
