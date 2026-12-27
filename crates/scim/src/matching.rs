//! Whose account is whose, and what is different about it. Nothing is sent here.

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::{MembershipId, mail_address};

use crate::reading::shown;
use crate::ways::ExternalIds;
use crate::{AppAccount, By, Difference, Field, Person, Profile, Should, Step, Unclear, Ways};

/// The form in which two ways to write one address are the same. None for what is no address.
pub fn compared(address: &str) -> Option<String> {
    let plain = mail_address(address).ok()?;
    Some(plain.to_ascii_lowercase())
}

/// Every address that leads to this account.
pub fn addresses(account: &AppAccount) -> BTreeSet<String> {
    let all = account.addresses.iter().chain([&account.user_name]);
    all.filter_map(|address| compared(address)).collect()
}

/// The accounts by their place in the list.
struct Accounts<'a> {
    all: &'a [AppAccount],
    by_id: HashMap<&'a str, usize>,
    by_external_id: HashMap<&'a str, Vec<usize>>,
    by_address: HashMap<String, Vec<usize>>,
}

impl<'a> Accounts<'a> {
    fn of(all: &'a [AppAccount], ways: &Ways) -> Self {
        let mut accounts = Self {
            all,
            by_id: HashMap::new(),
            by_external_id: HashMap::new(),
            by_address: HashMap::new(),
        };
        for (at, account) in all.iter().enumerate() {
            accounts.by_id.insert(account.id.as_str(), at);
            if let Some(id) = &account.external_id
                && ways.external_ids != ExternalIds::NotKept
            {
                accounts.by_external_id.entry(id).or_default().push(at);
            }
            // The address of a closed one is free where the app frees it.
            if account.is_open || ways.closed_holds_address {
                for address in addresses(account) {
                    accounts.by_address.entry(address).or_default().push(at);
                }
            }
        }
        accounts
    }

    /// Those that an id says are this person's.
    fn known(&self, person: &Person) -> BTreeSet<usize> {
        let kept = person.account.as_ref();
        let kept = kept.and_then(|id| self.by_id.get(id.as_str()));
        let id = person.id.as_uuid().to_string();
        let ours = self.by_external_id.get(id.as_str());
        let all = kept.into_iter().chain(ours.into_iter().flatten());
        all.copied().collect()
    }

    fn is_open(&self, at: usize) -> bool {
        self.all.get(at).is_some_and(|account| account.is_open)
    }

    fn ids(&self, at: &BTreeSet<usize>) -> Vec<crate::AccountId> {
        let accounts = at.iter().filter_map(|at| self.all.get(*at));
        accounts.map(|account| account.id.clone()).collect()
    }
}

/// One step for each of the people, and the accounts that lead to none of them.
pub fn steps(
    people: &[Person],
    all: &[AppAccount],
    ways: &Ways,
) -> (Vec<(MembershipId, Step)>, Vec<AppAccount>) {
    let accounts = Accounts::of(all, ways);
    let known: Vec<_> = people.iter().map(|person| accounts.known(person)).collect();
    let address = |person: &Person| match &person.should {
        Should::Have(profile) => compared(&profile.address),
        Should::HaveNone => None,
    };
    let addresses: Vec<_> = people.iter().map(address).collect();
    let mut owners: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut with_address: HashMap<&str, Vec<usize>> = HashMap::new();
    for (who, (known, address)) in known.iter().zip(&addresses).enumerate() {
        for at in known {
            owners.entry(*at).or_default().push(who);
        }
        if let Some(address) = address {
            with_address.entry(address).or_default().push(who);
        }
    }

    let mut somebodys = BTreeSet::new();
    let mut steps = Vec::with_capacity(people.len());
    let id_of = |who: &usize| people.get(*who).map(|person| person.id);
    for (who, ((person, known), address)) in people.iter().zip(&known).zip(&addresses).enumerate() {
        let others = |all: Option<&Vec<usize>>| -> Vec<MembershipId> {
            let all = all.into_iter().flatten().filter(|other| **other != who);
            all.filter_map(id_of).collect()
        };
        let mut same = others(address.as_deref().and_then(|own| with_address.get(own)));
        for at in known {
            same.extend(others(owners.get(at)));
        }
        // For somebody who should have none, one that is closed already asks for nothing.
        let asks = |at: &&usize| person.should != Should::HaveNone || accounts.is_open(**at);
        let mut theirs: BTreeSet<usize> = known.iter().filter(asks).copied().collect();
        let mut taken = None;
        let there = address
            .as_ref()
            .and_then(|own| accounts.by_address.get(own));
        for at in there.into_iter().flatten() {
            match others(owners.get(at)).first() {
                Some(other) => taken = taken.or(Some(*other)),
                None => _ = theirs.insert(*at),
            }
        }
        somebodys.extend(theirs.iter().copied());
        let only = theirs.first().and_then(|at| all.get(*at));
        let step = if !same.is_empty() {
            same.sort_unstable();
            same.dedup();
            Step::Unclear(Unclear::SeveralPeople(same))
        } else if let Some(other) = taken {
            Step::Unclear(Unclear::SomebodyElses(other))
        } else if theirs.len() > 1 {
            Step::Unclear(Unclear::SeveralAccounts(accounts.ids(&theirs)))
        } else {
            step(person, only, ways)
        };
        steps.push((person.id, step));
    }
    let not_known = all.iter().enumerate();
    let not_known = not_known.filter(|(at, _)| !somebodys.contains(at) && !owners.contains_key(at));
    (steps, not_known.map(|(_, one)| one.clone()).collect())
}

/// What is to be done for somebody whose one account this is.
fn step(person: &Person, account: Option<&AppAccount>, ways: &Ways) -> Step {
    let Some(account) = account else {
        return match &person.should {
            Should::Have(profile) => Step::Make(profile.clone()),
            Should::HaveNone => Step::Nothing,
        };
    };
    let account = account.clone();
    let id = person.id.as_uuid().to_string();
    let has_our_id = account.external_id.as_deref() == Some(&id);
    let by = if person.account.as_ref() == Some(&account.id) {
        By::Account
    } else if has_our_id && ways.external_ids != ExternalIds::NotKept {
        By::ExternalId
    } else {
        By::Address
    };
    let Should::Have(profile) = &person.should else {
        return Step::Close { account, by };
    };
    let differences = differences(&id, profile, &account, ways);
    if differences.is_empty() {
        return Step::Matched { account, by };
    }
    Step::Change {
        account,
        by,
        differences,
    }
}

fn differences(id: &str, profile: &Profile, account: &AppAccount, ways: &Ways) -> Vec<Difference> {
    let same_address = |one: &str| {
        let own = compared(&profile.address);
        own.is_some() && compared(one) == own
    };
    let same_name = |one: Option<&str>, own: &str| one == Some(shown(own).as_str());
    let (given, family) = profile.in_two(ways.names);
    let part = |field, there: &Option<String>, own: Option<&str>| {
        let own = own.filter(|own| !own.is_empty())?;
        let is_same = same_name(there.as_deref(), own);
        (!is_same).then(|| (field, there.clone(), own.to_owned()))
    };
    let user_name = Some(&account.user_name).filter(|name| !name.is_empty());
    let main = account.addresses.first();
    let keeps_ours = ways.external_ids == ExternalIds::Kept;
    let found = [
        (keeps_ours && account.external_id.as_deref() != Some(id)).then(|| {
            (
                Field::ExternalId,
                account.external_id.clone(),
                id.to_owned(),
            )
        }),
        (ways.keeps_user_name && !same_address(&account.user_name))
            .then(|| (Field::UserName, user_name.cloned(), profile.address.clone())),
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
