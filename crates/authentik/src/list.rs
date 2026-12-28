//! From all that was read to the list that an owner says yes to (ticket 36d). Whoever changes a line here changes
//! whose address an owner vouches for, and as whom an app takes somebody.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{
    AppComes, AskedAbout, ChangedOwn, ChangedThere, ComesIn, HereAlready, IdsOf, LetPast,
    LoginThere, Meets, MoveList, PasswordThere, PersonComes, Stays, WhyLetter, WhyNoId, WhyNoIds,
    WhyStays,
};

use hallkeep_keys::can_check;

use crate::{
    About, App, Authentik, Connection, Database, Digits, Form, KnownBy, Moving, NotOpened, NotRead,
    OwnChanges, Person, Proofs, Said, SecondStep, SignsIn, TheirApp, TheirPerson, Told, ToldTo,
    Why, seen,
};

/// All that was read there, at one time.
#[derive(Debug)]
pub struct Reading {
    pub moving: Moving,
    pub said: Said,
    pub told: ToldTo,
    pub steps: BTreeMap<TheirPerson, BTreeSet<SecondStep>>,
    pub changed: OwnChanges,
    /// What only the database has. None when it was not named.
    pub proofs: Option<Proofs>,
}

impl Reading {
    /// All but what the database has.
    pub async fn of(authentik: &Authentik, let_past: &[String]) -> Result<Self, NotRead> {
        let moving = authentik.read(let_past).await?;
        let said = authentik.says(&moving).await?;
        let told = authentik.told(&moving, &said).await?;
        let steps = authentik.second_steps(&moving).await?;
        let changed = authentik.changed_own(&moving).await?;
        Ok(Self {
            moving,
            said,
            told,
            steps,
            changed,
            proofs: None,
        })
    }

    pub async fn with_proofs(mut self, database: &Database) -> Result<Self, NotOpened> {
        self.proofs = Some(database.read(&self.moving).await?);
        Ok(self)
    }

    /// Why somebody stays there, whatever is here.
    fn stays(&self, id: TheirPerson, person: &Person) -> Option<WhyStays> {
        let locked = self.proofs.as_ref().map(|proofs| &proofs.locked);
        if person.changes_address {
            Some(WhyStays::WritesAddress)
        } else if person.locked || locked.is_some_and(|locked| locked.contains(&id)) {
            Some(WhyStays::Locked)
        } else if person.address.is_none() {
            Some(WhyStays::NoAddress)
        } else if seen(&person.known_as.login) != person.known_as.login {
            Some(WhyStays::UnseenLetters)
        } else {
            None
        }
    }

    /// Those who come unless something here is against it.
    pub fn asks_about(&self) -> Vec<AskedAbout> {
        let people = self.moving.people.iter();
        let people = people.filter(|(id, person)| self.stays(**id, person).is_none());
        let people = people.filter_map(|(_, person)| {
            Some(AskedAbout {
                id_there: person.known_as.uuid.to_string(),
                login: person.known_as.login.clone(),
                address: person.address.clone()?,
            })
        });
        people.collect()
    }

    /// `meets` is of [`Self::asks_about`], and whoever is not in it is new here.
    pub fn list(&self, from: &str, meets: &BTreeMap<String, Meets>, unused_days: u16) -> MoveList {
        let kinds: BTreeSet<_> = self
            .moving
            .apps
            .values()
            .filter_map(|a| a.known_by)
            .collect();
        let mut people = BTreeMap::new();
        let mut stay = Vec::new();
        for (id, person) in &self.moving.people {
            let id_there = person.known_as.uuid.to_string();
            let meets = meets.get(&id_there).copied();
            let (why, here) = match (self.stays(*id, person), meets) {
                (Some(why), _) | (None, Some(Meets::Stays(why))) => (Some(why), HereAlready::No),
                (None, Some(Meets::Here(here))) => (None, here),
                (None, None) => (None, HereAlready::No),
            };
            match (why, &person.address) {
                (None, Some(address)) => {
                    let ids = kinds.iter().copied();
                    let ids = ids.map(|by| (by.name().to_owned(), person.known_as.by(by)));
                    let comes = PersonComes {
                        name: person.name.clone(),
                        address: address.clone(),
                        login: person.known_as.login.clone(),
                        ids: ids.collect(),
                        comes_in: self.comes_in(*id),
                        here,
                    };
                    people.insert(id_there, comes);
                }
                (why, address) => stay.push(Stays {
                    name: person.name.clone(),
                    login: seen(&person.known_as.login),
                    address: address.clone(),
                    why: why.unwrap_or(WhyStays::NoAddress),
                }),
            }
        }
        let disabled = self.moving.left.iter();
        stay.extend(disabled.filter_map(|left| match (&left.why, &left.about) {
            (Why::Disabled, About::Person(id)) => Some(Stays {
                name: left.called.clone(),
                login: left.called.clone(),
                address: self.moving.disabled.get(id).cloned(),
                why: WhyStays::Disabled,
            }),
            _ => None,
        }));
        stay.sort_by(|a, b| (a.why, &a.name, &a.login).cmp(&(b.why, &b.name, &b.login)));
        let mut list = MoveList {
            from: from.to_owned(),
            release: self.moving.version.clone(),
            // Hallkeep's own database has them.
            owners_wait: Vec::new(),
            changed: self.changed_there(&people),
            people,
            stay,
            apps: Vec::new(),
            let_past: self.let_past(),
            unused_days,
            login: self.proofs.as_ref().map(|proofs| LoginThere {
                everybody_may: proofs.everybody_may.clone(),
                has_no_end: proofs.has_no_end,
            }),
        };
        let names = self.moving.app_names();
        let apps = self.moving.apps.iter();
        let apps = apps.map(|(id, app)| self.app(id, app, names.get(id).cloned(), &list));
        list.apps = apps.collect();
        list
    }

    fn comes_in(&self, id: TheirPerson) -> ComesIn {
        let Some(proofs) = &self.proofs else {
            return ComesIn::Letter(WhyLetter::DatabaseNotRead);
        };
        if proofs.changed.contains(&id) {
            return ComesIn::Letter(WhyLetter::Changed);
        }
        let Some(password) = proofs.passwords.get(&id) else {
            return ComesIn::Letter(WhyLetter::NoPassword);
        };
        let rounds = match password.form {
            Form::Pbkdf2Sha256 { rounds } if can_check(password.hash.show()) => rounds,
            _ => return ComesIn::Letter(WhyLetter::HashNotKnown),
        };
        let there = PasswordThere {
            rounds,
            set_at: password.set_at,
        };
        let digits = proofs.digits.get(&id).map_or(&[][..], Vec::as_slice);
        let none = BTreeSet::new();
        let steps = self.steps.get(&id).unwrap_or(&none);
        match (SignsIn::with(steps), digits) {
            (SignsIn::Password, []) => ComesIn::Password(there),
            (SignsIn::PasswordAndDigits, [Digits::Come(_)]) => ComesIn::PasswordAndDigits(there),
            (SignsIn::ByLetter, []) => ComesIn::Letter(WhyLetter::Beside),
            (_, [Digits::Differ]) => ComesIn::Letter(WhyLetter::DigitsDiffer),
            (_, [_, _, ..]) => ComesIn::Letter(WhyLetter::SeveralDigits),
            // The two do not say the same.
            _ => ComesIn::Letter(WhyLetter::Changed),
        }
    }

    fn changed_there(&self, people: &BTreeMap<String, PersonComes>) -> ChangedThere {
        let last = self.changed.last.iter().filter_map(|(id, at)| {
            let person = self.moving.people.get(id)?.known_as.uuid.to_string();
            people
                .contains_key(&person)
                .then_some(ChangedOwn { person, at: *at })
        });
        let mut last: Vec<_> = last.collect();
        last.sort_by(|a, b| (b.at, &a.person).cmp(&(a.at, &b.person)));
        ChangedThere {
            kept_for: self.moving.log_kept.clone(),
            back_to: self.changed.back_to,
            people: last,
        }
    }

    fn let_past(&self) -> Vec<LetPast> {
        let title = |app: &TheirApp| self.moving.apps.get(app).map(|app| app.title.clone());
        let gates = self.moving.gates.iter().filter(|gate| gate.let_past);
        let gates = gates.map(|gate| LetPast {
            flow: gate.flow.clone(),
            called: gate.called.clone(),
            turns_away: gate.turns_away.iter().map(ToString::to_string).collect(),
            apps: gate.apps.iter().filter_map(title).collect(),
        });
        gates.collect()
    }

    fn app(&self, id: &TheirApp, app: &App, name: Option<String>, list: &MoveList) -> AppComes {
        let come = |person: &TheirPerson| {
            let person = self.moving.people.get(person)?.known_as.uuid.to_string();
            list.people.contains_key(&person).then_some(person)
        };
        let opens = self.said.opens.get(id);
        let told = self.told.get(id).and_then(Option::as_ref);
        let ids = match &app.connection {
            Connection::None => Err(WhyNoIds::NotConnected),
            Connection::FrontCheck { .. } => Err(WhyNoIds::Proxy),
            Connection::Saml(_) => Err(WhyNoIds::Saml),
            Connection::Oidc(_) if opens.is_none_or(BTreeSet::is_empty) => {
                Err(WhyNoIds::NobodyOpensIt)
            }
            Connection::Oidc(_) => told
                .ok_or(WhyNoIds::Fails)
                .and_then(|told| self.ids(app, told, list)),
        };
        let (ids, tells_login) = match ids {
            Ok((ids, tells_login)) => (ids, tells_login),
            Err(why) => (IdsOf::Nobody(why), false),
        };
        let mut comes = AppComes {
            app: id.0.clone(),
            name,
            title: app.title.clone(),
            open_there: opens.map_or(0, BTreeSet::len),
            open_here: app
                .access
                .who(&self.moving.groups)
                .iter()
                .filter_map(come)
                .count(),
            ids,
            tells_login,
            without: BTreeMap::new(),
        };
        comes.without = without(&list.ids_of(&comes));
        comes
    }

    /// By what an app knows people, and whether it is told what they sign in as there. Both are kept for good, so
    /// one of which something is not clear keeps none.
    fn ids(&self, app: &App, told: &Told, list: &MoveList) -> Result<(IdsOf, bool), WhyNoIds> {
        let tells_login = told.login.ok_or(WhyNoIds::LoginNotTold)?;
        let by_login = tells_login || app.known_by == Some(KnownBy::Login);
        let mut can_write = self.moving.people.values().filter(|one| one.changes_login);
        let comes = |one: &Person| list.people.contains_key(&one.known_as.uuid.to_string());
        if by_login && can_write.any(comes) {
            return Err(WhyNoIds::LoginCanChange);
        }
        let ids = match app.known_by {
            Some(by) if told.otherwise.is_empty() => IdsOf::Kind(by.name().to_owned()),
            _ => {
                let ids = told.ids.iter().filter_map(|(person, id)| {
                    let person = self.moving.people.get(person)?;
                    Some((person.known_as.uuid.to_string(), id.clone()))
                });
                IdsOf::Each(ids.collect())
            }
        };
        Ok((ids, tells_login))
    }
}

/// Whose id cannot be kept. Of two that are alike it is neither: nobody here knows which of them has what is in the
/// app.
fn without(ids: &BTreeMap<&str, &str>) -> BTreeMap<String, WhyNoId> {
    let mut alike: BTreeMap<String, usize> = BTreeMap::new();
    for id in ids.values() {
        *alike.entry(id.to_ascii_lowercase()).or_default() += 1;
    }
    let why = |id: &str| {
        if !hallkeep_core::can_be_called(id) {
            Some(WhyNoId::Invalid)
        } else if alike
            .get(&id.to_ascii_lowercase())
            .is_some_and(|count| *count > 1)
        {
            Some(WhyNoId::Alike)
        } else {
            None
        }
    };
    let without = ids
        .iter()
        .filter_map(|(person, id)| Some(((*person).to_owned(), why(id)?)));
    without.collect()
}

#[cfg(test)]
mod tests;
