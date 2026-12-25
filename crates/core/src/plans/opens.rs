//! Who can open an app, for all of an organization at once.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use time::OffsetDateTime;

use super::{AppThere, Setup};
use crate::{Holder, MembershipId, MembershipRow, OrganizationRow, Rules, judge_opening};

/// Which of the roles that access comes with someone has: none stands for access without one.
type Ways = BTreeSet<Option<String>>;

/// Everyone who can open an app, with their roles in it.
///
/// [`judge_opening`] says who can, as it does for a single person. It is asked once for all who were
/// given access in the same ways, because nothing else tells the people of one organization apart
/// there: a group that everyone is in can have access to hundreds of apps.
pub(super) fn openers(
    setup: &Setup,
    rules: &Rules,
    app: &AppThere,
    now: OffsetDateTime,
) -> BTreeMap<MembershipId, BTreeSet<String>> {
    // The first is nobody's: whoever is not in `people` has no access at all.
    let mut kinds: Vec<Ways> = vec![Ways::new()];
    let mut known: HashMap<Ways, usize> = HashMap::from([(Ways::new(), 0)]);
    let mut steps: HashMap<(usize, usize), usize> = HashMap::new();
    let mut people: BTreeMap<MembershipId, usize> = BTreeMap::new();
    for (at, grant) in app.grants.values().enumerate() {
        let role = grant.role.and_then(|role| app.roles.get(&role));
        let role = role.map(|role| role.name.clone());
        let mut give = |person: MembershipId| {
            let was = people.entry(person).or_default();
            *was = *steps.entry((*was, at)).or_insert_with(|| {
                let mut ways = kinds.get(*was).cloned().unwrap_or_default();
                ways.insert(role.clone());
                let next = kinds.len();
                *known.entry(ways.clone()).or_insert_with(|| {
                    kinds.push(ways);
                    next
                })
            });
        };
        match grant.to {
            Holder::Person(person) => give(person),
            Holder::Group(group) => {
                let members = setup.groups.get(&group).map(|group| &group.members);
                members.into_iter().flatten().copied().for_each(give);
            }
        }
    }
    let judge = |ways: &Ways| {
        let member = MembershipRow {
            id: MembershipId::from_uuid(uuid::Uuid::nil()),
            organization: setup.settings.organization.id,
            ended_at: None,
            shown: Some(OrganizationRow {
                title: setup.settings.organization.title.clone(),
                rules: rules.clone(),
            }),
            inside: Vec::new(),
            groups: BTreeSet::new(),
            access: ways.iter().cloned().collect(),
        };
        judge_opening(app.row.clone(), member, now).ok()
    };
    let answers: Vec<_> = kinds.iter().map(judge).collect();
    let with_answer = people.into_iter().filter_map(|(person, kind)| {
        let roles = answers.get(kind).cloned().flatten()?;
        setup
            .people
            .contains_key(&person)
            .then_some((person, roles))
    });
    with_answer.collect()
}
