//! Whose account is whose, and what is different about it. Nothing is sent here.

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::MembershipId;
use hallkeep_core::provisioning::{Everybody, Somebody, Who, compared, points_to};

use crate::ExternalIds;
use crate::reading::shown;
use crate::{
    AccountId, AppAccount, By, Closing, Difference, Field, Person, Profile, Should, Step,
    StrangeAddress, Unclear, Ways,
};

/// Our id for somebody, as an app has it.
pub fn is_ours(id: &str, person: &Person) -> bool {
    // Some apps write it in capitals.
    id.eq_ignore_ascii_case(&person.id.as_uuid().to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Theirs(By),
    /// Something leads to it from this person, and it has an id from somewhere else.
    HasAnotherId,
    /// It was theirs before. By now nothing in it is, and they should have none.
    NoLongerFits,
    /// Nothing leads to it from this person.
    NotTheirs,
}

/// Whether what somebody has said still goes for this account: that it is not this person's. None where nobody has.
fn is_denied(person: &Person, account: &AppAccount) -> Option<bool> {
    let mut said = person.not_theirs.iter();
    let said = said.find(|one| one.id == account.id.as_str())?;
    let own = person.known_as.iter().chain(told(person));
    let own = own.chain(called(person)).map(String::as_str);
    let there = account.addresses.iter().chain([&account.user_name]);
    let id = account.external_id.as_deref();
    let points = points_to(person.id, own, id, there.map(String::as_str));
    Some(said.is_said_of(&points))
}

/// Whether an account has the address or the name of somebody who should have one, and is not theirs, as somebody has said.
pub fn is_in_the_way(person: &Person, account: &AppAccount, ways: &Ways) -> bool {
    is_denied(person, account) == Some(true)
        && (has_their_address(person, account, ways) || has_their_name(person, account, ways))
}

/// Whether an account is this person's. What somebody has said counts before anything in the account. When something new in
/// it points to them, also our id, nothing says by itself that it is theirs, and a person is asked.
pub fn whose(person: &Person, account: &AppAccount, ways: &Ways) -> Whose {
    match (
        is_denied(person, account),
        whose_by_itself(person, account, ways),
    ) {
        (Some(true), _) => Whose::NotTheirs,
        (Some(false), Whose::Theirs(_)) => Whose::Theirs(By::Address),
        (_, whose) => whose,
    }
}

/// Whether an account is this person's, from what it says itself. It is asked right before anything is
/// written, whatever was found before. That it was theirs once is no more than where to look, wherever the
/// app takes our id. Where it does not, that counts for as long as the account still fits them.
fn whose_by_itself(person: &Person, account: &AppAccount, ways: &Ways) -> Whose {
    let was_theirs = person.account.as_ref() == Some(&account.id);
    let is_led_to = was_theirs
        || has_their_address(person, account, ways)
        || has_their_name(person, account, ways);
    let says = account.external_id.as_ref();
    // Somebody read an id that stays in there for good, or that ours has not replaced yet when they leave, and said that
    // the account is theirs all the same.
    let stays = ways.external_ids == ExternalIds::KeptAsMade || person.should == Should::HaveNone;
    let is_agreed = stays && was_theirs;
    let is_known = |id: &String| is_agreed && person.other_id.as_ref() == Some(id);
    let says = says.filter(|id| ways.external_ids != ExternalIds::NotKept && !is_known(id));
    match says {
        Some(id) if is_ours(id, person) => Whose::Theirs(By::ExternalId),
        _ if !is_led_to => Whose::NotTheirs,
        Some(_) => Whose::HasAnotherId,
        None if !was_theirs || ways.external_ids == ExternalIds::Kept => Whose::Theirs(By::Address),
        None if fits(person, account) => Whose::Theirs(By::Account),
        // A person can still say yes to it for somebody who should have one.
        None if person.should != Should::HaveNone => Whose::Theirs(By::Address),
        None => Whose::NoLongerFits,
    }
}

/// The address that the app is to have for them.
fn told(person: &Person) -> Option<&String> {
    match &person.should {
        Should::Have(profile) => Some(&profile.address),
        Should::HaveNone => None,
    }
}

/// The name that the app hears at sign-in, where it is another one than the address.
fn called(person: &Person) -> Option<&String> {
    match &person.should {
        Should::Have(profile) => profile.user_name.as_ref(),
        Should::HaveNone => None,
    }
}

/// The form in which two ways to write one thing are the same, also where it does not read as an address.
pub fn form(address: &str) -> String {
    compared(address).unwrap_or_else(|| shown(address).to_lowercase())
}

/// Whether anything in an account reads or is meant as an address.
fn says_address(account: &AppAccount) -> bool {
    !account.addresses.is_empty() || compared(&account.user_name).is_some()
}

/// What an account says of whose it is: its addresses, and its user name where that is one. Where it has no
/// address at all, its user name stands for one, or else its name.
fn says(account: &AppAccount) -> Vec<&String> {
    let name = Some(&account.user_name);
    if says_address(account) {
        let name = name.filter(|name| compared(name).is_some());
        return account.addresses.iter().chain(name).collect();
    }
    let mut names = name.into_iter().chain(&account.name);
    names.find(|name| !name.is_empty()).into_iter().collect()
}

/// The addresses in an account that are not known as this person's, each once and as the app has it. One that
/// was theirs and that somebody else shows here by now is not, unless it is the one that they are to have. The name by
/// which the app finds somebody else at sign-in is as strange as an address of theirs.
pub fn strange(
    person: &Person,
    account: &AppAccount,
    is_anothers: impl Fn(&str) -> bool,
) -> Vec<String> {
    let is_named = match &person.should {
        Should::Have(profile) => account.name.as_deref() == Some(shown(&profile.name).as_str()),
        Should::HaveNone => false,
    };
    let name = Some(&account.user_name).filter(|name| !name.is_empty() && is_anothers(&form(name)));
    if !says_address(account) && is_named && name.is_none() {
        return Vec::new();
    }
    let told = told(person).map(|one| form(one));
    let known = person.known_as.iter().chain(called(person));
    let known: BTreeSet<_> = known.map(|one| form(one)).collect();
    let mut met = BTreeSet::new();
    let all = says(account).into_iter().chain(name).filter(|one| {
        let one = form(one);
        let is_theirs = told.as_ref() == Some(&one) || known.contains(&one) && !is_anothers(&one);
        !is_theirs && met.insert(one)
    });
    all.cloned().collect()
}

/// Whether an address came into an account since it was seen, other than the one that they are to have. It
/// does not matter whether it is known as theirs, since somebody else can show it by now. An account that
/// says nothing any more has changed as well.
pub fn has_new_address(person: &Person, seen: &AppAccount, now: &AppAccount) -> bool {
    let (before, after) = (says(seen), says(now));
    let names = [
        Some(&seen.user_name),
        seen.name.as_ref(),
        told(person),
        called(person),
    ];
    let old = before.iter().copied().chain(names.into_iter().flatten());
    let old: BTreeSet<_> = old.map(|one| form(one)).collect();
    let is_silent = after.is_empty() && !before.is_empty();
    is_silent || after.iter().any(|one| !old.contains(&form(one)))
}

/// Whether an account still has an address or the user name of who had it.
fn fits(person: &Person, account: &AppAccount) -> bool {
    let there = account.leads_from();
    let own = told(person).into_iter().chain(called(person));
    let mut known = person.known_as.iter().chain(own);
    known.any(|one| {
        let is_name = !one.is_empty() && shown(one).eq_ignore_ascii_case(&account.user_name);
        is_name || compared(one).is_some_and(|one| there.contains(&one))
    })
}

/// Whether an account is still the one that was seen, as far as it says whose it is without an id of ours:
/// the same addresses lead to it, and it has the same user name. Another name alone is no other person, but
/// where it says neither.
pub fn is_same_persons(seen: &AppAccount, now: &AppAccount) -> bool {
    let of = |account: &AppAccount| (account.leads_from(), account.user_name.to_lowercase());
    let (before, after) = (of(seen), of(now));
    let says_nothing = before.0.is_empty() && before.1.is_empty();
    before == after && (!says_nothing || seen.name == now.name)
}

/// Whether the account holds the address of somebody who should have one.
pub fn has_their_address(person: &Person, account: &AppAccount, ways: &Ways) -> bool {
    let Should::Have(profile) = &person.should else {
        return false;
    };
    // The address of a closed one is free where the app frees it.
    let holds = account.is_open || ways.closed_holds_address;
    holds && compared(&profile.address).is_some_and(|own| account.leads_from().contains(&own))
}

/// Whether the app finds this account when somebody who should have one signs in with a name that is not their address.
pub fn has_their_name(person: &Person, account: &AppAccount, ways: &Ways) -> bool {
    let holds = account.is_open || ways.closed_holds_address;
    let is_kept = ways.keeps_user_name && !account.user_name.is_empty();
    holds && is_kept && called(person).is_some_and(|own| form(own) == form(&account.user_name))
}

/// The place of each account in a list, by all that can lead to it.
#[derive(Default)]
pub struct Places {
    by_id: HashMap<String, usize>,
    by_external_id: HashMap<String, Vec<usize>>,
    by_address: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<usize>>,
}

impl Places {
    pub fn of(all: &[AppAccount]) -> Self {
        let mut places = Self::default();
        for (at, account) in all.iter().enumerate() {
            places.by_id.insert(account.id.as_str().to_owned(), at);
            if let Some(id) = &account.external_id {
                let id = id.to_ascii_lowercase();
                places.by_external_id.entry(id).or_default().push(at);
            }
            let name = form(&account.user_name);
            places.by_name.entry(name).or_default().push(at);
            for address in account.leads_from() {
                places.by_address.entry(address).or_default().push(at);
            }
        }
        places
    }

    /// Each that has our id of this person in it.
    fn with_id_of(&self, person: &Person) -> &[usize] {
        let ours = self.by_external_id.get(&person.id.as_uuid().to_string());
        ours.map_or(&[], Vec::as_slice)
    }

    /// Each that something may lead to from this person, in the order of the list.
    pub fn led_to(&self, person: &Person) -> BTreeSet<usize> {
        let kept = person.account.as_ref();
        let kept = kept.and_then(|id| self.by_id.get(id.as_str()));
        let ours = self.with_id_of(person).iter();
        let address = told(person).and_then(|own| self.by_address.get(&compared(own)?));
        let name = called(person).and_then(|own| self.by_name.get(&form(own)));
        let lists = [address, name].into_iter().flatten().flatten();
        kept.into_iter().chain(ours).chain(lists).copied().collect()
    }
}

/// The accounts by their place in the list.
struct Accounts<'a> {
    all: &'a [AppAccount],
    places: Places,
}

impl<'a> Accounts<'a> {
    fn of(all: &'a [AppAccount]) -> Self {
        Self {
            all,
            places: Places::of(all),
        }
    }

    /// The first that is in the way of making one for this person.
    fn in_the_way(&self, person: &Person, ways: &Ways) -> Option<(usize, &'a AppAccount)> {
        if person.not_theirs.is_empty() {
            return None;
        }
        let led_to = self.places.led_to(person).into_iter();
        let mut there = led_to.filter_map(|at| Some((at, self.all.get(at)?)));
        there.find(|(_, account)| is_in_the_way(person, account, ways))
    }

    /// All that something leads to from this person, and whose each is.
    fn of_person(&self, person: &Person, ways: &Ways) -> Vec<Found<'a>> {
        let found = self.places.led_to(person).into_iter().filter_map(|at| {
            let account = self.all.get(at)?;
            let whose = whose(person, account, ways);
            let is_owner = match whose {
                Whose::Theirs(By::ExternalId | By::Account) => true,
                Whose::Theirs(By::Address) => person.account.as_ref() == Some(&account.id),
                Whose::HasAnotherId | Whose::NoLongerFits | Whose::NotTheirs => false,
            };
            (whose != Whose::NotTheirs).then_some(Found {
                at,
                account,
                whose,
                is_owner,
            })
        });
        found.collect()
    }
}

struct Found<'a> {
    at: usize,
    account: &'a AppAccount,
    whose: Whose,
    /// More than an address leads to it.
    is_owner: bool,
}

/// Somebody whom an account can belong to as well. They get no step.
pub struct Other {
    who: Who,
    person: Person,
    /// What was known as theirs when the app was connected before.
    had: Vec<String>,
}

impl Other {
    pub fn who(&self) -> Who {
        self.who
    }

    /// Whether they work here or are invited, and have not left.
    pub fn is_here(&self) -> bool {
        self.person.should != Should::HaveNone
    }
}

impl From<&Somebody> for Other {
    fn from(one: &Somebody) -> Self {
        let id = match one.who {
            Who::Member(id) => id,
            // Nothing in an app has it.
            Who::Invited(id) => MembershipId::from_uuid(id.as_uuid()),
        };
        // Of what they are told, only the address and the name at sign-in say whose an account is.
        let profile = |address: &String| Profile {
            address: address.clone(),
            user_name: one.called.clone(),
            name: String::new(),
            given_name: None,
            family_name: None,
        };
        let should = one.address.as_ref().map(profile);
        let account = one.account.clone();
        Self {
            who: one.who,
            had: one.had.clone(),
            person: Person {
                id,
                account: account.and_then(|id| AccountId::try_from(id).ok()),
                known_as: one.known_as.clone(),
                other_id: one.other_id.clone(),
                turned_off: None,
                not_theirs: one.not_theirs.clone(),
                should: should.map_or(Should::HaveNone, Should::Have),
            },
        }
    }
}

/// Of everybody, those who have the address or the name of one of these people, or whom something in one of these accounts
/// leads to. Nobody else changes what [`steps`] says of them.
pub fn others(everybody: &Everybody, people: &[Person], accounts: &[AppAccount]) -> Vec<Other> {
    let own = |person| told(person).into_iter().chain(called(person));
    let mut addresses: BTreeSet<_> = people.iter().flat_map(own).map(|one| form(one)).collect();
    let mut found = Vec::new();
    for account in accounts {
        addresses.extend(account.leads_from());
        // A name can stand for an address that is not there.
        let name = says(account).into_iter().chain([&account.user_name]);
        addresses.extend(name.map(|one| form(one)));
        found.extend(everybody.with_account(account.id.as_str()));
        found.extend(everybody.who_had(account.id.as_str()));
        let id = account.external_id.as_ref();
        found.extend(id.into_iter().flat_map(|id| everybody.with_id(id)));
    }
    found.extend(addresses.iter().flat_map(|one| {
        let address = everybody.with_address(one);
        address.chain(everybody.with_name(one))
    }));
    let mut met = BTreeSet::new();
    let each = found.into_iter().filter(|one| met.insert(one.who));
    each.map(Other::from).collect()
}

/// One step for each of the people, and the accounts that lead to none of them.
///
/// Whoever is among the others and the people is one, and what either says of them counts.
pub fn steps(
    people: &[Person],
    others: &[Other],
    all: &[AppAccount],
    ways: &Ways,
    closing: Closing,
) -> (Vec<(MembershipId, Step)>, Vec<AppAccount>) {
    let accounts = Accounts::of(all);
    let address = |person: &Person| match &person.should {
        Should::Have(profile) => compared(&profile.address),
        Should::HaveNone => None,
    };
    let mut with_address: HashMap<String, Vec<Who>> = HashMap::new();
    let mut owners: HashMap<usize, Vec<Who>> = HashMap::new();
    // Whom somebody has given an account that another id stays in for good. It says nothing more of whoever's it is.
    let mut given: HashMap<usize, Who> = HashMap::new();
    // Those who had it and whom nothing in it leads to any more. It is not theirs, and still known as theirs. Our id of
    // somebody says the same in an app that is said to keep none, which is no more than what somebody has set, and so does
    // what was known when the app was connected before.
    let mut had: HashMap<usize, Vec<Who>> = HashMap::new();
    // Those whom nothing but an address leads to it.
    let mut others_there: HashMap<usize, Vec<Who>> = HashMap::new();
    let mut look = |who: Who, person: &Person, before: &[String]| {
        let address = address(person);
        let found = accounts.of_person(person, ways);
        for one in &found {
            let has_the_other = person.other_id.is_some()
                && person.other_id == one.account.external_id
                && ways.external_ids == ExternalIds::KeptAsMade;
            if one.is_owner && has_the_other {
                given.insert(one.at, who);
            }
            let all = match one.whose {
                _ if one.is_owner => &mut owners,
                Whose::NoLongerFits => &mut had,
                _ => &mut others_there,
            };
            all.entry(one.at).or_default().push(who);
        }
        let places = &accounts.places;
        let with_id = places.with_id_of(person).iter();
        let with_id = with_id.filter(|_| ways.external_ids == ExternalIds::NotKept);
        let before = before.iter().filter_map(|id| places.by_id.get(id));
        for at in with_id.chain(before).copied() {
            if found.iter().all(|one| one.at != at) {
                had.entry(at).or_default().push(who);
            }
        }
        // Whom the app takes for them by a name is shown by it just as by an address.
        let name = called(person).map(|name| form(name));
        let shown: BTreeSet<_> = address.iter().cloned().chain(name).collect();
        for one in shown {
            with_address.entry(one).or_default().push(who);
        }
        (address, found)
    };
    let mut somebodys = BTreeSet::new();
    let mut asked = Vec::with_capacity(people.len());
    for person in people {
        let (address, mut found) = look(person.id.into(), person, &[]);
        // What is said does not hang on the order in which the app sent them.
        found.sort_by(|one, other| one.account.id.cmp(&other.account.id));
        somebodys.extend(found.iter().map(|one| one.at));
        if found.is_empty() {
            somebodys.extend(accounts.in_the_way(person, ways).map(|(at, _)| at));
        }
        asked.push((person, address, found));
    }
    for other in others {
        look(other.who, &other.person, &other.had);
    }

    // Each once, in an order of their own.
    let others = |all: Option<&Vec<Who>>, person: &Person| -> Vec<Who> {
        let all = all.into_iter().flatten().copied();
        let all: BTreeSet<_> = all.filter(|other| *other != person.id.into()).collect();
        all.into_iter().collect()
    };
    let steps = asked.into_iter().map(|(person, address, mut found)| {
        // For somebody who should have none, one that is closed already asks for nothing unless it is still to be deleted,
        // nor does one that somebody has said is another's.
        let is_anothers = |at: &usize| given.get(at).is_some_and(|who| *who != person.id.into());
        found.retain(|one| {
            let is_left =
                one.account.is_open || person.turned_off.as_ref() == Some(&one.account.id);
            person.should != Should::HaveNone || is_left && !is_anothers(&one.at)
        });
        let same = address.and_then(|own| with_address.get(&own));
        let mut same = others(same, person);
        let mut somebody_elses = None;
        let has_ours = found
            .iter()
            .any(|one| one.whose == Whose::Theirs(By::ExternalId));
        // Where an account says that it is theirs, one that was theirs before is of no interest.
        let is_of_interest = |one: &&Found<'_>| {
            let is_another = one.whose == Whose::HasAnotherId;
            !is_another
                || !has_ours
                || has_their_address(person, one.account, ways)
                || has_their_name(person, one.account, ways)
        };
        for one in found.iter().filter(is_of_interest) {
            let owners = others(owners.get(&one.at), person);
            if one.is_owner
                && let Some(who) = given.get(&one.at)
            {
                if *who != person.id.into() {
                    somebody_elses = somebody_elses.or(Some((*who, one.account)));
                }
            } else if one.is_owner {
                same.extend(owners);
            } else if let Some(owner) = owners.first() {
                somebody_elses = somebody_elses.or(Some((*owner, one.account)));
            } else if one.whose == Whose::NoLongerFits {
                // They had it themselves.
            } else if let Some(who) = others(had.get(&one.at), person).first() {
                somebody_elses = somebody_elses.or(Some((*who, one.account)));
            } else {
                // One address of it is this person's, and another one somebody else's.
                same.extend(others(others_there.get(&one.at), person));
            }
        }
        same.sort_unstable();
        same.dedup();
        let mut in_the_way = found.iter().filter(is_of_interest);
        let another = in_the_way.find(|one| one.whose == Whose::HasAnotherId);
        let theirs = found.iter().filter_map(|one| match one.whose {
            Whose::Theirs(by) => Some((one, by)),
            Whose::HasAnotherId | Whose::NoLongerFits | Whose::NotTheirs => None,
        });
        let changed_hands = found.iter().find(|one| one.whose == Whose::NoLongerFits);
        let theirs: Vec<_> = theirs.collect();
        let step = if !same.is_empty() {
            let mut there = found.iter().filter(is_of_interest);
            let account = match (there.next(), there.next()) {
                (Some(only), None) => Some(only.account.clone()),
                _ => None,
            };
            Step::Unclear(Unclear::SeveralPeople { who: same, account })
        } else if let Some((who, account)) = somebody_elses {
            let account = account.clone();
            Step::Unclear(Unclear::SomebodyElses { who, account })
        } else if let Some(another) = another {
            // Whoever has one with our id already gets no second one by taking this over.
            let ours = found
                .iter()
                .filter(|one| one.whose == Whose::Theirs(By::ExternalId));
            let mut ids: Vec<_> = ours.map(|one| one.account.id.clone()).collect();
            if ids.is_empty() {
                Step::Unclear(Unclear::AnotherId(another.account.clone()))
            } else {
                ids.push(another.account.id.clone());
                ids.sort_unstable();
                Step::Unclear(Unclear::SeveralAccounts(ids))
            }
        } else if let (Some(one), []) = (changed_hands, theirs.as_slice()) {
            Step::Unclear(Unclear::NoLongerFits(one.account.clone()))
        } else {
            match theirs.as_slice() {
                [] => match &person.should {
                    Should::Have(profile) => match accounts.in_the_way(person, ways) {
                        Some((_, account)) => Step::NotTheirs(account.clone()),
                        None => Step::Make(profile.clone()),
                    },
                    Should::HaveNone => Step::Nothing,
                },
                [(one, by)] => {
                    let shown_by = |own: &str| others(with_address.get(own), person);
                    let strange = strange(person, one.account, |own| !shown_by(own).is_empty());
                    let strange = strange.into_iter().map(|address| {
                        let of = shown_by(&form(&address));
                        StrangeAddress { address, of }
                    });
                    step(person, one.account, *by, strange.collect(), ways, closing)
                }
                several => {
                    let ids = several.iter().map(|(one, _)| one.account.id.clone());
                    Step::Unclear(Unclear::SeveralAccounts(ids.collect()))
                }
            }
        };
        (person.id, step)
    });
    let steps = steps.collect();
    let not_known = all.iter().enumerate();
    let not_known = not_known.filter(|(at, _)| !somebodys.contains(at));
    (steps, not_known.map(|(_, one)| one.clone()).collect())
}

/// What is to be done for somebody whose one account this is.
fn step(
    person: &Person,
    account: &AppAccount,
    by: By,
    strange: Vec<StrangeAddress>,
    ways: &Ways,
    closing: Closing,
) -> Step {
    let account = account.clone();
    let Should::Have(profile) = &person.should else {
        return Step::Close {
            account,
            by,
            strange,
            how: closing,
        };
    };
    let differences = differences(person, profile, &account, ways);
    if differences.is_empty() {
        return Step::Matched {
            account,
            by,
            strange,
        };
    }
    Step::Change {
        account,
        by,
        differences,
        strange,
    }
}

pub fn differences(
    person: &Person,
    profile: &Profile,
    account: &AppAccount,
    ways: &Ways,
) -> Vec<Difference> {
    let same_address = |one: &str| {
        let own = compared(&profile.address);
        own.is_some() && compared(one) == own
    };
    let same_name = |one: Option<&str>, own: &str| one == Some(shown(own).as_str());
    let (given, family) = profile.in_two();
    let part = |field, there: &Option<String>, own: Option<&str>| {
        let own = own.filter(|own| !own.is_empty())?;
        let is_same = same_name(there.as_deref(), own);
        (!is_same).then(|| (field, there.clone(), own.to_owned()))
    };
    let user_name = Some(&account.user_name).filter(|name| !name.is_empty());
    let same_user_name = match &profile.user_name {
        Some(own) => form(own) == form(&account.user_name),
        None => same_address(&account.user_name),
    };
    let main = account.addresses.first();
    let id = account.external_id.as_deref();
    let lacks_ours = !id.is_some_and(|id| is_ours(id, person));
    let found = [
        (ways.external_ids == ExternalIds::Kept && lacks_ours).then(|| {
            (
                Field::ExternalId,
                account.external_id.clone(),
                person.id.as_uuid().to_string(),
            )
        }),
        (ways.keeps_user_name && !same_user_name).then(|| {
            (
                Field::UserName,
                user_name.cloned(),
                profile.called().to_owned(),
            )
        }),
        (!main.is_some_and(|main| same_address(main)))
            .then(|| (Field::Address, main.cloned(), profile.address.clone())),
        part(Field::Name, &account.name, Some(&profile.name)),
        part(Field::GivenName, &account.given_name, given),
        part(Field::FamilyName, &account.family_name, family),
        (!account.is_open).then(|| (Field::Active, Some("false".to_owned()), "true".to_owned())),
    ];
    let found = found.into_iter().flatten();
    found
        .map(|(field, from, to)| Difference { field, from, to })
        .collect()
}
