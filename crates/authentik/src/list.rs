//! From all that was read to the list that an owner says yes to (ticket 36d). Whoever changes a line here changes
//! whose address an owner vouches for, and as whom an app takes somebody.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{
    AppComes, AskedAbout, ChangedOwn, ChangedThere, ComesIn, HereAlready, IdsOf, LetPast,
    LoginThere, Meets, MoveList, PasswordThere, PersonComes, Stays, WhyLetter, WhyNoId, WhyNoIds,
    WhyShut, WhyStays,
};

use hallkeep_keys::can_check;
use time::OffsetDateTime;

use crate::{
    About, Access, App, Authentik, ByLog, Condition, Connection, Database, Digits, DigitsKey,
    Files, Form, KnownBy, Moving, NoFile, NotOpened, NotRead, OwnChanges, Password, Person, Proofs,
    Said, SecondStep, SignsIn, TheirApp, TheirPerson, Told, ToldTo, Why, Wrote, seen,
};

/// So many who cannot open an app are named beside it.
const NAMED: usize = 3;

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
                writes_login: person.changes_login,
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
            let (why, here, address_here, login_here) =
                match (self.stays(*id, person), meets.get(&id_there)) {
                    (Some(why), _) => (Some(why), HereAlready::No, None, None),
                    (None, Some(Meets::Stays(why))) => (Some(*why), HereAlready::No, None, None),
                    (
                        None,
                        Some(Meets::Here {
                            already,
                            address,
                            login,
                        }),
                    ) => (None, *already, Some(address), login.as_ref()),
                    (None, None) => (None, HereAlready::No, None, None),
                };
            match (why, &person.address) {
                (None, Some(address)) => {
                    let ids = kinds.iter().copied();
                    let ids = ids.map(|by| (by.name().to_owned(), person.known_as.by(by)));
                    let comes = PersonComes {
                        name: person.name.clone(),
                        address: address.clone(),
                        address_here: address_here
                            .filter(|here| !here.eq_ignore_ascii_case(address))
                            .cloned(),
                        login: person.known_as.login.clone(),
                        login_here: login_here.cloned(),
                        ids: ids.collect(),
                        comes_in: self.comes_in(*id),
                        here,
                    };
                    people.insert(id_there, comes);
                }
                (why, address) => stay.push(Stays {
                    person: Some(id_there),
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
                person: None,
                name: left.called.clone(),
                login: left.called.clone(),
                address: self.moving.disabled.get(id).cloned(),
                why: WhyStays::Disabled,
            }),
            _ => None,
        }));
        stay.sort_by(|a, b| (a.why, &a.name, &a.login).cmp(&(b.why, &b.name, &b.login)));
        let mut list = MoveList {
            page: MoveList::PAGE,
            from: from.to_owned(),
            release: self.moving.version.clone(),
            // Hallkeep's own database has them.
            owners_wait: Vec::new(),
            came_before: Vec::new(),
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

    /// What each who comes with a password can show, by their ids there: the password, and the key of the app that
    /// shows digits when that was asked for beside it.
    pub fn passwords(&self) -> BTreeMap<String, (&Password, Option<&DigitsKey>)> {
        let mut passwords = BTreeMap::new();
        let Some(proofs) = &self.proofs else {
            return passwords;
        };
        for (id, person) in &self.moving.people {
            let digits = match self.comes_in(*id) {
                ComesIn::Letter(_) => continue,
                ComesIn::Password(_) => None,
                ComesIn::PasswordAndDigits { .. } => match proofs.digits.get(id).map(Vec::as_slice)
                {
                    Some([Digits::Come { key, .. }]) => Some(key),
                    _ => continue,
                },
            };
            if let Some(password) = proofs.passwords.get(id) {
                passwords.insert(person.known_as.uuid.to_string(), (password, digits));
            }
        }
        passwords
    }

    /// The configuration files, with those people alone who are members here, each by the address that they have
    /// here. The people are named by their ids there.
    pub fn files(
        &self,
        organization: &str,
        members: &BTreeMap<String, String>,
    ) -> Result<Files, NoFile> {
        let people = self.moving.people.iter();
        let people = people.filter_map(|(id, person)| {
            let address = members.get(&person.known_as.uuid.to_string())?;
            Some((*id, address.as_str()))
        });
        self.moving
            .files(organization, &self.said, people.collect())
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
            (SignsIn::PasswordAndDigits, [Digits::Come { app, .. }]) => {
                ComesIn::PasswordAndDigits {
                    password: there,
                    app: *app,
                }
            }
            (SignsIn::ByLetter, []) => ComesIn::Letter(WhyLetter::Beside),
            (_, [Digits::Differ]) => ComesIn::Letter(WhyLetter::DigitsDiffer),
            (_, [_, _, ..]) => ComesIn::Letter(WhyLetter::SeveralDigits),
            // The two do not say the same.
            _ => ComesIn::Letter(WhyLetter::Changed),
        }
    }

    fn changed_there(&self, people: &BTreeMap<String, PersonComes>) -> ChangedThere {
        let comes = |id: &TheirPerson| {
            let person = self.moving.people.get(id)?.known_as.uuid.to_string();
            people.contains_key(&person).then_some(person)
        };
        let newest = |of: &BTreeMap<TheirPerson, OffsetDateTime>| {
            let all = of.iter();
            let all = all.filter_map(|(id, at)| Some((comes(id)?, *at)));
            let mut all: Vec<_> = all.map(|(person, at)| ChangedOwn { person, at }).collect();
            all.sort_by(|a, b| (b.at, &a.person).cmp(&(a.at, &b.person)));
            all
        };
        let before = self.moving.people.iter();
        let before = before.filter(|(id, person)| self.was_before(**id, person));
        let logins = self.moving.people.iter();
        let logins = logins.filter(|(id, person)| self.wrote_login(**id, person));
        let logins = logins.map(|(id, _)| id);
        let wrote_logins = self.moving.people.keys();
        let wrote_logins = wrote_logins.filter(|id| self.is_known_to_have_written(**id));
        ChangedThere {
            since: self.changed.since,
            logins: logins.filter_map(comes).collect(),
            wrote_logins: wrote_logins.filter_map(comes).collect(),
            people: newest(&self.changed.last),
            signed_up: newest(&self.changed.signed_up),
            before: before.filter_map(|(id, _)| comes(id)).collect(),
        }
    }

    /// Whether they were made there before anything is known, so that nobody can tell what they wrote themselves.
    fn was_before(&self, id: TheirPerson, person: &Person) -> bool {
        let since = self.changed.since;
        !self.changed.signed_up.contains_key(&id)
            && since.is_none_or(|since| person.made_at < since)
    }

    fn wrote(&self, id: TheirPerson) -> Wrote {
        self.changed.wrote.get(&id).copied().unwrap_or_default()
    }

    /// Whether the log says that they wrote what they sign in as.
    fn is_known_to_have_written(&self, id: TheirPerson) -> bool {
        self.wrote(id).has_login_they_wrote
    }

    /// Or may have, for all that the log tells.
    fn wrote_login(&self, id: TheirPerson, person: &Person) -> bool {
        self.changed.signed_up.contains_key(&id)
            || self.wrote(id).login != ByLog::Same
            || self.was_before(id, person)
    }

    /// Whether the id that an app has of them can be one that they chose. It counts who can write what it is made
    /// of, and also who did: to turn that off takes nothing back that was written before.
    fn chose(&self, app: &App, told: Option<&Told>, id: TheirPerson, person: &Person) -> Chose {
        let signed_up = self.changed.signed_up.contains_key(&id);
        let wrote = self.wrote(id);
        let by_code = told.is_some_and(|told| !told.otherwise.is_empty());
        // Whoever signed themselves up wrote what was on that page, and the log has it.
        let (can, by_log) = if by_code {
            // The code can read all of it. Whoever can write their address now does not come.
            let can = person.changes_login || person.changes_name || self.moving.writes_attributes;
            (can || signed_up, wrote.any)
        } else {
            match app.known_by {
                // Whoever has none is known by an id that nobody writes.
                Some(KnownBy::Upn) if person.known_as.upn.is_some() => {
                    (self.moving.writes_upn, wrote.upn)
                }
                // Whether somebody can write it now is asked for the whole app: `ids`.
                Some(KnownBy::Login) => (signed_up, wrote.login),
                // That it is theirs is what an owner says of each address. So it is kept, and whoever wrote it is
                // named at the app too.
                Some(KnownBy::Address) if signed_up || wrote.address != ByLog::Same => {
                    return Chose::NobodyKnows;
                }
                _ => return Chose::No,
            }
        };
        if can || by_log == ByLog::Changed {
            Chose::Yes
        } else if by_log == ByLog::NobodyKnows || self.was_before(id, person) {
            Chose::NobodyKnows
        } else {
            Chose::No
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
        let here = app.access.who(&self.moving.groups);
        let because = match &app.access {
            Access::Nobody { because, .. } => &because[..],
            _ => &[],
        };
        let shut = because.iter().map(|why| match why {
            Condition::Flow { flow } => WhyShut::Flow(flow.clone()),
            other => WhyShut::Other(other.to_string()),
        });
        let closed_to = self.moving.people.keys();
        let closed_to = closed_to.filter(|person| !here.contains(person));
        let closed_to: Vec<_> = closed_to.filter_map(come).collect();
        let mut comes = AppComes {
            app: id.0.clone(),
            name,
            title: app.title.clone(),
            open_there: opens.into_iter().flatten().filter_map(come).count(),
            open_here: here.iter().filter_map(come).count(),
            only_there: opens
                .into_iter()
                .flatten()
                .filter(|person| !here.contains(person))
                .filter_map(come)
                .collect(),
            closed_to: if closed_to.len() > NAMED {
                Vec::new()
            } else {
                closed_to
            },
            shut: shut.collect(),
            ids,
            tells_login,
            without: BTreeMap::new(),
            lose_nothing: BTreeSet::new(),
            kept_otherwise: Vec::new(),
            nobody_knows: Vec::new(),
            no_ids_until: None,
            open_to_others: false,
            lack_ids: 0,
            perhaps_another: None,
            called_here: None,
        };
        let ids = list.ids_of(&comes);
        let mut without = without(&ids);
        let mut nobody_knows = Vec::new();
        for (id, person) in &self.moving.people {
            let named = person.known_as.uuid.to_string();
            if !ids.contains_key(named.as_str()) {
                continue;
            }
            let came_as_another = list
                .people
                .get(&named)
                .and_then(|one| one.login_here.as_ref())
                .is_some_and(|here| here.stays.is_some());
            if comes.tells_login && came_as_another {
                without
                    .entry(named)
                    .or_insert(WhyNoId::CameWithAnotherLogin);
                continue;
            }
            match self.chose(app, told, *id, person) {
                Chose::Yes => {
                    without.insert(named, WhyNoId::Written);
                }
                Chose::NobodyKnows if !without.contains_key(&named) => nobody_knows.push(named),
                Chose::NobodyKnows | Chose::No => {}
            }
        }
        let opens_it = |id: &TheirPerson| opens.is_some_and(|opens| opens.contains(id));
        let others = self.moving.people.keys().filter(|id| !opens_it(id));
        let others = others.filter_map(come);
        comes.lose_nothing = others.filter(|one| without.contains_key(one)).collect();
        comes.without = without;
        comes.nobody_knows = nobody_knows;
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

/// Whether somebody wrote themselves what an app knows them by.
enum Chose {
    Yes,
    NobodyKnows,
    No,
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
