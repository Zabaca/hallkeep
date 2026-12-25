//! Who can open an app before and after a plan, for all of an organization at once.

use std::collections::{BTreeMap, HashMap};

use time::OffsetDateTime;

use super::effort::Effort;
use super::{AppThere, Setup};
use crate::{GroupId, Holder, MembershipId, MembershipRow, OrganizationRow, RoleId, judge_opening};

/// What a plan means for the people who can open an app, or could.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Openings {
    pub gain: Vec<MembershipId>,
    pub lose: Vec<MembershipId>,
    /// They can open it before and after, with other roles in it.
    pub other_roles: Vec<MembershipId>,
    /// Whether anyone can in the end.
    pub any: bool,
}

/// An app in its organization, before or after.
type There<'a> = Option<(&'a Setup, &'a AppThere)>;

/// The names of the roles as numbers. What someone has is a bit for each.
type Numbers<'a> = HashMap<&'a str, usize>;

/// What the access of one group or one person opens: the roles in the app, or None for nothing.
type Opens = Option<Vec<u64>>;

/// Everyone who was given access, with the places of what opens it for them, before and after. So a
/// person is kept once for each group that they are in, and not for each role: all can have thousands
/// of those.
type People = BTreeMap<MembershipId, [Vec<u32>; 2]>;

const BITS: usize = u64::BITS as usize;
/// About what a person takes in [`People`] beside what opens the app for them.
const PERSON: usize = 96;

/// What it takes is as much as there are people in each group that has access, together, and never as
/// much as they have roles.
pub(super) fn openings(
    before: There,
    after: There,
    now: OffsetDateTime,
    effort: &mut Effort,
) -> Openings {
    let mut numbers = Numbers::new();
    for (_, app) in before.into_iter().chain(after) {
        for role in app.roles.values() {
            let next = numbers.len();
            numbers.entry(&role.name).or_insert(next);
        }
    }
    let had = effort.kept();
    let mut people = People::new();
    let mut opens = [Vec::new(), Vec::new()];
    for (side, there) in [before, after].into_iter().enumerate() {
        if let (Some((setup, app)), Some(opens)) = (there, opens.get_mut(side)) {
            *opens = ways(setup, app, &numbers, side, &mut people, now, effort);
        }
    }
    let openings = compared(&people, &opens, numbers.len(), effort);
    effort.keep_only(had);
    if effort.is_over() {
        return Openings::default();
    }
    openings
}

/// What each group and each person that was given access can open, and who that is.
///
/// [`judge_opening`] says it, as it does for a single person. It is asked once for all who were given
/// the same, because nothing else tells the people of one organization apart there. Whoever has access
/// in several ways has what each of them opens, together.
fn ways(
    setup: &Setup,
    app: &AppThere,
    numbers: &Numbers,
    side: usize,
    people: &mut People,
    now: OffsetDateTime,
    effort: &mut Effort,
) -> Vec<Opens> {
    let mut given: BTreeMap<&Holder<MembershipId, GroupId>, Vec<Option<RoleId>>> = BTreeMap::new();
    for grant in app.grants.values() {
        if !effort.spend(1) {
            return Vec::new();
        }
        given.entry(&grant.to).or_default().push(grant.role);
    }
    let mut known: HashMap<Vec<Option<RoleId>>, u32> = HashMap::new();
    let mut opens = Vec::new();
    for (to, roles) in given {
        let way = known.get(&roles).copied().unwrap_or_else(|| {
            effort.spend(roles.len());
            let way = opened(setup, app, &roles, numbers, now);
            effort.keep(way.iter().map(|bits| size_of_val(&**bits)).sum());
            opens.push(way);
            let number = u32::try_from(opens.len() - 1).unwrap_or(u32::MAX);
            known.insert(roles, number);
            number
        });
        let mut is_given = |person: &MembershipId| {
            if setup.people.contains_key(person) {
                let ways = people.entry(*person).or_insert_with(|| {
                    effort.keep(PERSON);
                    Default::default()
                });
                if let Some(ways) = ways.get_mut(side) {
                    ways.push(way);
                    effort.keep(size_of::<u32>());
                }
            }
            effort.spend(1)
        };
        let goes_on = match to {
            Holder::Person(person) => is_given(person),
            Holder::Group(group) => {
                let mut members = setup.groups.get(group).into_iter();
                members.all(|group| group.members.iter().all(&mut is_given))
            }
        };
        if !goes_on {
            return Vec::new();
        }
    }
    opens
}

fn opened(
    setup: &Setup,
    app: &AppThere,
    given: &[Option<RoleId>],
    numbers: &Numbers,
    now: OffsetDateTime,
) -> Opens {
    let name = |role: &Option<RoleId>| {
        let role = role.and_then(|role| app.roles.get(&role));
        role.map(|role| role.name.clone())
    };
    let organization = &setup.settings.organization;
    let member = MembershipRow {
        id: MembershipId::from_uuid(uuid::Uuid::nil()),
        organization: organization.id,
        ended_at: None,
        shown: Some(OrganizationRow {
            name: organization.name.clone(),
            title: organization.title.clone(),
            rules: setup.rules.clone(),
        }),
        inside: Vec::new(),
        groups: Default::default(),
        access: given.iter().map(name).collect(),
    };
    let roles = judge_opening(app.row.clone(), member, now).ok()?;
    let mut bits = vec![0; numbers.len().div_ceil(BITS)];
    for number in roles.iter().filter_map(|role| numbers.get(&**role)) {
        if let Some(some) = bits.get_mut(number / BITS) {
            *some |= 1 << (number % BITS);
        }
    }
    Some(bits)
}

/// What it comes to for someone.
#[derive(Clone, Copy)]
enum Comes {
    Gain,
    Lose,
    OtherRoles,
    Same,
    Nothing,
}

fn compared(
    people: &People,
    opens: &[Vec<Opens>; 2],
    roles: usize,
    effort: &mut Effort,
) -> Openings {
    let words = roles.div_ceil(BITS);
    // Written over for each, so that only what it comes to is kept.
    let mut has = [vec![0_u64; words], vec![0_u64; words]];
    let mut known: HashMap<&[Vec<u32>; 2], Comes> = HashMap::new();
    let mut openings = Openings::default();
    for (person, ways) in people {
        if !effort.spend(1) {
            break;
        }
        let comes = known.get(ways).copied().unwrap_or_else(|| {
            let mut can = [false; 2];
            for (((has, can), ways), opens) in has.iter_mut().zip(&mut can).zip(ways).zip(opens) {
                has.fill(0);
                effort.spend(ways.len().saturating_mul(words));
                let ways = ways.iter().filter_map(|way| opens.get(*way as usize));
                for opens in ways.flatten() {
                    *can = true;
                    has.iter_mut()
                        .zip(opens)
                        .for_each(|(has, more)| *has |= more);
                }
            }
            let [before, after] = &has;
            let comes = match can {
                [false, true] => Comes::Gain,
                [true, false] => Comes::Lose,
                [true, true] if before != after => Comes::OtherRoles,
                [true, true] => Comes::Same,
                [false, false] => Comes::Nothing,
            };
            known.insert(ways, comes);
            comes
        });
        openings.any |= !matches!(comes, Comes::Lose | Comes::Nothing);
        match comes {
            Comes::Gain => openings.gain.push(*person),
            Comes::Lose => openings.lose.push(*person),
            Comes::OtherRoles => openings.other_roles.push(*person),
            Comes::Same | Comes::Nothing => {}
        }
    }
    openings
}
