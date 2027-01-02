//! Whether somebody still is as an owner read them, when they are brought (ticket 36d-2). What was read then and
//! what is read now are made by the same code. Whoever is not the same is left out, and named.

use std::collections::BTreeMap;

use crate::{
    AppComes, ComesIn, IdAtApp, IdsOf, MoveList, PersonComes, WhyNoId, WhyNoIds, WhyStays,
};

/// What of somebody is another than an owner read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherNow {
    Name,
    Login,
    Address,
    /// What an app can know them by.
    Ids,
}

impl OtherNow {
    fn says(self) -> &'static str {
        match self {
            Self::Name => "their name",
            Self::Login => "what they sign in as",
            Self::Address => "their address",
            Self::Ids => "an id by which an app can know them",
        }
    }
}

/// Why somebody is not brought, though an owner said yes to them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotAsRead {
    /// They are not among those who can sign in there.
    Gone,
    Stays(WhyStays),
    Differs(Vec<OtherNow>),
}

impl NotAsRead {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Gone => "gone_there",
            Self::Stays(_) => "stays_behind",
            Self::Differs(_) => "changed_there",
        }
    }

    /// What is so, to stand after a name.
    pub fn says(&self) -> String {
        match self {
            Self::Gone => {
                "They were disabled or removed there since the owner read the list.".to_owned()
            }
            Self::Stays(why) => why.says().to_owned(),
            Self::Differs(what) => {
                let what: Vec<_> = what.iter().map(|one| one.says()).collect();
                let what = match &what[..] {
                    [first @ .., last] if !first.is_empty() => {
                        format!("{} and {last}", first.join(", "))
                    }
                    all => all.concat(),
                };
                format!("Not as the owner read it any more: {what}.")
            }
        }
    }

    pub fn fix(&self) -> &'static str {
        match self {
            Self::Gone => {
                "Nothing, if they left. Otherwise turn them on there, and give the same command again."
            }
            Self::Stays(why) => why.fix(),
            Self::Differs(_) => {
                "See who changed it there. If it is right, ask an owner anew, with the same command without --move."
            }
        }
    }
}

/// Whether somebody who is as they were comes with their password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordHeld {
    /// It is the one that was there when the owner read the list, with just what was asked for beside it.
    Same,
    /// None was to come.
    None,
    /// It is another one, or something else is asked for beside it. Who set it since nobody has looked at.
    Another,
}

impl MoveList {
    /// This is the list that an owner said yes to, and `now` is read when they are brought. Who is here already is
    /// passed over: whoever came a moment ago is here.
    pub fn held(&self, now: &Self, person: &str) -> Result<PasswordHeld, NotAsRead> {
        let read = self.people.get(person).ok_or(NotAsRead::Gone)?;
        let Some(now) = now.people.get(person) else {
            let mut stay = now.stay.iter();
            let stays = stay.find(|one| one.person.as_deref() == Some(person));
            return Err(stays.map_or(NotAsRead::Gone, |one| NotAsRead::Stays(one.why)));
        };
        let differs = read.differs(now);
        if !differs.is_empty() {
            return Err(NotAsRead::Differs(differs));
        }
        Ok(match (read.comes_in, now.comes_in) {
            (ComesIn::Letter(_), _) => PasswordHeld::None,
            (read, now) if read == now => PasswordHeld::Same,
            _ => PasswordHeld::Another,
        })
    }
}

/// Why an app keeps no id of anybody by this yes, though the owner read that it would.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppNotAsRead {
    Gone,
    /// It has another short name here by now, as when an app with its name was added there.
    NamedOtherwise,
    /// authentik tells it something else of people than it did.
    ToldOtherwise,
    /// None can be kept for it any more.
    None(WhyNoIds),
    /// It knows people by what they are called, and of so many that is another by now.
    SomeDiffer(usize),
}

impl AppNotAsRead {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Gone => "app_gone_there",
            Self::NamedOtherwise => "app_named_otherwise",
            Self::ToldOtherwise => "app_told_otherwise",
            Self::None(_) => "app_keeps_no_ids",
            Self::SomeDiffer(_) => "ids_changed_there",
        }
    }

    pub fn says(&self) -> String {
        match self {
            Self::Gone => "It was removed there since the owner read the list.".to_owned(),
            Self::NamedOtherwise => {
                "It would have another short name here by now, so this can be another app."
                    .to_owned()
            }
            Self::ToldOtherwise => {
                "authentik tells it something else of people than when the owner read the list."
                    .to_owned()
            }
            Self::None(why) => why
                .says()
                .map_or("Nobody can open it there any more.", |(says, _)| says)
                .to_owned(),
            Self::SomeDiffer(count) => format!(
                "It knows people by what they are called there, and that was changed for {count} of them since the owner read the list. Two of them can have been changed for each other."
            ),
        }
    }

    pub fn fix(&self) -> &'static str {
        const ANEW: &str = "Look at it in authentik. If it is right as it is, ask an owner anew, with the same command without --move.";
        match self {
            Self::None(why) => why.says().map_or(ANEW, |(_, fix)| fix),
            _ => ANEW,
        }
    }
}

/// Why no id is kept of somebody whom the owner read of with one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdNotAsRead {
    /// They are not among those who come any more.
    Person(NotAsRead),
    /// authentik does not say as whom the app knows them, since they cannot open it there any more.
    NotTold,
    Another,
    /// What they sign in as there is another, and the app is told it.
    AnotherLogin,
    /// They may have written it themselves, and the owner did not read that.
    InDoubt,
    /// Somebody else there has the same by now, or one that differs only in capitals.
    Alike,
}

impl IdNotAsRead {
    /// A name for programs, which never changes.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Person(why) => why.code(),
            Self::NotTold => "id_not_told",
            Self::Another => "id_changed_there",
            Self::AnotherLogin => "login_changed_there",
            Self::InDoubt => "id_in_doubt",
            Self::Alike => "id_alike_there",
        }
    }

    pub fn says(&self) -> String {
        match self {
            Self::Person(why) => why.says(),
            Self::NotTold => {
                "They cannot open it there any more, so authentik does not say as whom it knows them.".to_owned()
            }
            Self::Another => "authentik tells it another id of them than when the owner read the list.".to_owned(),
            Self::AnotherLogin => {
                "What they sign in as there is another than when the owner read the list, and the app is told it.".to_owned()
            }
            Self::InDoubt => "They may have written what it knows them by themselves, since the owner read the list.".to_owned(),
            Self::Alike => "Somebody else there has the same id by now, or one that differs only in capitals.".to_owned(),
        }
    }

    pub fn fix(&self) -> &'static str {
        match self {
            Self::Person(why) => why.fix(),
            Self::NotTold => {
                "Nothing, if they are not to have it. Otherwise give it to them there, and give the same command again."
            }
            Self::Another | Self::AnotherLogin | Self::InDoubt | Self::Alike => {
                "See who changed it there. If it is right, ask an owner anew, with the same command without --move."
            }
        }
    }
}

/// Whose id at an app still is as an owner read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdsHeld {
    pub keep: BTreeMap<String, IdAtApp>,
    pub not: BTreeMap<String, IdNotAsRead>,
}

impl MoveList {
    /// As whom an app of this list knows people, for each of whom authentik says the same today. Whoever differs is
    /// left out alone, but at an app that knows people by what they are called: there it is nobody or all.
    pub fn held_ids(&self, now: &Self, app: &AppComes) -> Result<IdsHeld, AppNotAsRead> {
        let mut apps = now.apps.iter();
        let today = apps.find(|one| one.app == app.app);
        let today = today.ok_or(AppNotAsRead::Gone)?;
        if today.name != app.name {
            return Err(AppNotAsRead::NamedOtherwise);
        }
        if let IdsOf::Nobody(why) = &today.ids {
            return Err(AppNotAsRead::None(*why));
        }
        if !app.ids.is_like(&today.ids) || app.tells_login != today.tells_login {
            return Err(AppNotAsRead::ToldOtherwise);
        }
        let ids = now.ids_of(today);
        let mut held = IdsHeld::default();
        for (person, id) in self.ids_of(app) {
            let read = self.people.get(person);
            let Some((read, is)) = read.zip(now.people.get(person)) else {
                let why = self.held(now, person).err().unwrap_or(NotAsRead::Gone);
                held.not.insert(person.to_owned(), IdNotAsRead::Person(why));
                continue;
            };
            let is_in = |all: &[String]| all.iter().any(|one| one == person);
            let not = if app.tells_login && read.login != is.login {
                Some(IdNotAsRead::AnotherLogin)
            } else if let Some(why) = today.without.get(person) {
                Some(match why {
                    WhyNoId::Alike => IdNotAsRead::Alike,
                    _ => IdNotAsRead::InDoubt,
                })
            } else {
                match ids.get(person) {
                    None => Some(IdNotAsRead::NotTold),
                    Some(today) if *today != id => Some(IdNotAsRead::Another),
                    Some(_) => {
                        let is_new = |then: bool, now: bool| now && !then;
                        let at_id = is_new(is_in(&app.nobody_knows), is_in(&today.nobody_knows));
                        let logins = [self, now].map(|list| list.changed.logins.contains(person));
                        let at_login = app.tells_login && is_new(logins[0], logins[1]);
                        (at_id || at_login).then_some(IdNotAsRead::InDoubt)
                    }
                }
            };
            match not {
                Some(why) => {
                    held.not.insert(person.to_owned(), why);
                }
                None => {
                    let at_app = IdAtApp {
                        called: id.to_owned(),
                        login: app.tells_login.then(|| read.login.clone()),
                    };
                    held.keep.insert(person.to_owned(), at_app);
                }
            }
        }
        let differ = held.not.values().filter(|why| {
            matches!(
                why,
                IdNotAsRead::Another
                    | IdNotAsRead::AnotherLogin
                    | IdNotAsRead::InDoubt
                    | IdNotAsRead::Alike
            )
        });
        let differ = differ.count();
        if differ > 0 && app.ids.is_made_of_names() {
            return Err(AppNotAsRead::SomeDiffer(differ));
        }
        Ok(held)
    }
}

impl PersonComes {
    fn differs(&self, now: &Self) -> Vec<OtherNow> {
        // An app that was added there since can use another kind of id.
        let same_ids = self
            .ids
            .iter()
            .all(|(kind, id)| now.ids.get(kind) == Some(id));
        let all = [
            (OtherNow::Name, self.name == now.name),
            (OtherNow::Login, self.login == now.login),
            (OtherNow::Address, self.address == now.address),
            (OtherNow::Ids, same_ids),
        ];
        let differs = all.into_iter().filter(|(_, is_same)| !is_same);
        differs.map(|(what, _)| what).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use time::{Duration, OffsetDateTime};

    use super::*;
    use crate::{ChangedThere, HereAlready, PasswordThere, Stays, WhyLetter};

    fn list(person: PersonComes) -> MoveList {
        MoveList {
            page: MoveList::PAGE,
            from: "https://authentik.example.com".to_owned(),
            release: "2026.11.1".to_owned(),
            people: BTreeMap::from([("7".to_owned(), person)]),
            stay: Vec::new(),
            owners_wait: Vec::new(),
            came_before: Vec::new(),
            changed: ChangedThere::default(),
            apps: Vec::new(),
            let_past: Vec::new(),
            unused_days: 90,
            login: None,
        }
    }

    fn person() -> PersonComes {
        PersonComes {
            name: "Robin Lee".to_owned(),
            address: "robin@example.com".to_owned(),
            address_here: None,
            login_here: None,
            login: "robin".to_owned(),
            ids: BTreeMap::from([("hashed_user_id".to_owned(), "a1".to_owned())]),
            comes_in: ComesIn::Password(password(0)),
            here: HereAlready::No,
        }
    }

    fn password(day: i64) -> PasswordThere {
        PasswordThere {
            rounds: 1,
            set_at: OffsetDateTime::UNIX_EPOCH + Duration::days(day),
        }
    }

    /// Refusal: nobody is brought as somebody else than an owner read (R41).
    #[test]
    fn whoever_is_not_as_the_owner_read_them_does_not_come() {
        let read = list(person());
        let with = |change: &dyn Fn(&mut PersonComes)| {
            let mut now = person();
            change(&mut now);
            read.held(&list(now), "7")
        };
        assert_eq!(with(&|_| {}), Ok(PasswordHeld::Same));
        // The first run brought them, and an app that was added since knows people by something else.
        let here = with(&|one| {
            one.here = HereAlready::Waits;
            one.address_here = Some("other@example.com".to_owned());
            one.ids.insert("user_id".to_owned(), "7".to_owned());
        });
        assert_eq!(here, Ok(PasswordHeld::Same));
        for (change, what) in [
            (
                &(|one: &mut PersonComes| one.name = "The Boss".to_owned())
                    as &dyn Fn(&mut PersonComes),
                OtherNow::Name,
            ),
            (&|one| one.login = "boss".to_owned(), OtherNow::Login),
            (
                &|one| one.address = "boss@example.com".to_owned(),
                OtherNow::Address,
            ),
            (&|one| one.ids = BTreeMap::new(), OtherNow::Ids),
            (
                &|one| {
                    one.ids.insert("hashed_user_id".to_owned(), "A1".to_owned());
                },
                OtherNow::Ids,
            ),
        ] {
            assert_eq!(with(change), Err(NotAsRead::Differs(vec![what])));
        }
        let both = NotAsRead::Differs(vec![OtherNow::Name, OtherNow::Login, OtherNow::Address]);
        let says = "Not as the owner read it any more: their name, what they sign in as and their address.";
        assert_eq!(both.says(), says);

        // Somebody who stays now, somebody who is gone, and somebody of whom the owner read nothing.
        let mut now = list(person());
        now.people.clear();
        assert_eq!(read.held(&now, "7"), Err(NotAsRead::Gone));
        now.stay.push(Stays {
            person: Some("7".to_owned()),
            name: "Robin Lee".to_owned(),
            login: "robin".to_owned(),
            address: None,
            why: WhyStays::WritesAddress,
        });
        assert_eq!(
            read.held(&now, "7"),
            Err(NotAsRead::Stays(WhyStays::WritesAddress))
        );
        assert_eq!(now.held(&read, "7"), Err(NotAsRead::Gone));
    }

    /// Refusal: a password that an owner did not read of opens nothing here (R41).
    #[test]
    fn only_the_password_of_the_yes_comes() {
        let letter = ComesIn::Letter(WhyLetter::NoPassword);
        let alone = ComesIn::Password;
        let of = |app, password| ComesIn::PasswordAndDigits { password, app };
        let digits = |password| of(1, password);
        for (read, now, held) in [
            (alone(password(0)), alone(password(0)), PasswordHeld::Same),
            (digits(password(0)), digits(password(0)), PasswordHeld::Same),
            (
                alone(password(0)),
                alone(password(1)),
                PasswordHeld::Another,
            ),
            (alone(password(0)), letter, PasswordHeld::Another),
            // Alone it would open less there than here, and the other way round it is another way in.
            (
                digits(password(0)),
                alone(password(0)),
                PasswordHeld::Another,
            ),
            (
                alone(password(0)),
                digits(password(0)),
                PasswordHeld::Another,
            ),
            // Another app shows the digits by now.
            (
                digits(password(0)),
                of(2, password(0)),
                PasswordHeld::Another,
            ),
            (letter, letter, PasswordHeld::None),
            (letter, alone(password(1)), PasswordHeld::None),
        ] {
            let list = |comes_in| {
                list(PersonComes {
                    comes_in,
                    ..person()
                })
            };
            assert_eq!(
                list(read).held(&list(now), "7"),
                Ok(held),
                "{read:?} {now:?}"
            );
        }
    }

    type Change = fn(&mut MoveList);

    const HASHED: &str = "hashed_user_id";

    /// Three people, and an app that knows them by an id of this kind.
    fn with_app(kind: &str) -> MoveList {
        let mut list = list(person());
        list.people = ["1", "2", "3"]
            .map(|who| {
                let mut one = person();
                one.login = format!("login{who}");
                let ids = [
                    (HASHED, format!("hash-{who}")),
                    (IdsOf::LOGIN, one.login.clone()),
                ];
                one.ids = ids.map(|(kind, id)| (kind.to_owned(), id)).into();
                (who.to_owned(), one)
            })
            .into();
        list.apps = vec![AppComes {
            app: "wiki".to_owned(),
            name: Some("wiki".to_owned()),
            title: "Wiki".to_owned(),
            open_there: 3,
            open_here: 3,
            only_there: Vec::new(),
            closed_to: Vec::new(),
            shut: Vec::new(),
            ids: IdsOf::Kind(kind.to_owned()),
            tells_login: false,
            without: BTreeMap::new(),
            lose_nothing: Default::default(),
            kept_otherwise: Vec::new(),
            nobody_knows: Vec::new(),
            no_ids_until: None,
            open_to_others: false,
            lack_ids: 0,
            perhaps_another: None,
            called_here: None,
        }];
        list
    }

    fn renamed(list: &mut MoveList, who: &str, login: &str) {
        let one = list.people.get_mut(who).unwrap();
        one.login = login.to_owned();
        one.ids.insert(IdsOf::LOGIN.to_owned(), login.to_owned());
    }

    /// Who keeps an id, and of whom another reason is given than that they do.
    fn kept(read: &MoveList, now: &MoveList) -> (String, Vec<(String, &'static str)>) {
        let held = read.held_ids(now, &read.apps[0]).unwrap();
        let not = held.not.iter().map(|(who, why)| (who.clone(), why.code()));
        let keep: Vec<_> = held.keep.keys().cloned().collect();
        for (who, one) in &held.keep {
            let person = &read.people[who];
            assert_eq!(read.ids_of(&read.apps[0])[&**who], one.called);
            let told = read.apps[0].tells_login.then(|| person.login.clone());
            assert_eq!(one.login, told);
        }
        (keep.concat(), not.collect())
    }

    /// Refusal R41: no id is kept that is another than the owner read, or that is somebody else's by now.
    #[test]
    fn an_id_is_kept_of_whoever_has_the_same_one_as_the_owner_read() {
        let read = |tells_login: bool| {
            let mut read = with_app(HASHED);
            read.apps[0].tells_login = tells_login;
            read
        };
        assert_eq!(kept(&read(true), &read(true)), ("123".to_owned(), vec![]));
        let changes: [(&str, bool, Change); 9] = [
            ("gone_there", false, |now| {
                now.people.remove("2");
            }),
            ("id_changed_there", false, |now| {
                let ids = &mut now.people.get_mut("2").unwrap().ids;
                ids.insert(HASHED.to_owned(), "hash-1b".to_owned());
            }),
            ("id_alike_there", false, |now| {
                now.apps[0].without = [("2".to_owned(), WhyNoId::Alike)].into();
            }),
            ("id_in_doubt", false, |now| {
                now.apps[0].without = [("2".to_owned(), WhyNoId::Written)].into();
            }),
            ("id_in_doubt", false, |now| {
                now.apps[0].nobody_knows = vec!["2".to_owned()];
            }),
            ("id_not_told", false, |now| {
                now.people.get_mut("2").unwrap().ids.remove(HASHED);
            }),
            ("login_changed_there", true, |now| renamed(now, "2", "boss")),
            ("id_in_doubt", true, |now| {
                now.changed.logins = ["2".to_owned()].into();
            }),
            ("stays_behind", true, |now| {
                now.people.remove("2");
                now.stay = vec![Stays {
                    person: Some("2".to_owned()),
                    name: String::new(),
                    login: String::new(),
                    address: None,
                    why: WhyStays::Locked,
                }];
            }),
        ];
        for (code, tells_login, change) in changes {
            let read = read(tells_login);
            let mut now = read.clone();
            change(&mut now);
            let expected = ("13".to_owned(), vec![("2".to_owned(), code)]);
            assert_eq!(kept(&read, &now), expected, "{code}");
        }
        // What the owner read already is no news. Nor is a login that the app is told nothing of, or a name.
        let mut in_doubt = read(true);
        in_doubt.apps[0].nobody_knows = vec!["2".to_owned()];
        in_doubt.changed.logins = ["2".to_owned()].into();
        assert_eq!(kept(&in_doubt, &in_doubt).0, "123");
        let mut now = read(false);
        renamed(&mut now, "2", "boss");
        now.people.get_mut("3").unwrap().name = "Another Name".to_owned();
        now.changed.logins = ["2".to_owned()].into();
        assert_eq!(kept(&read(false), &now).0, "123");
        // Whoever keeps none by the page keeps none.
        let mut without = read(false);
        without.apps[0].without = [("1".to_owned(), WhyNoId::Written)].into();
        assert_eq!(kept(&without, &read(false)), ("23".to_owned(), vec![]));
    }

    /// Refusal R41: where an app knows people by what they are called, two can have been changed for each other.
    #[test]
    fn an_app_that_knows_people_by_names_keeps_all_or_none() {
        let by_code = |mut list: MoveList| {
            let ids = list.people.iter();
            let ids = ids.map(|(who, one)| (who.clone(), format!("made of {}", one.login)));
            list.apps[0].ids = IdsOf::Each(ids.collect());
            list
        };
        let as_it_is = |list: MoveList| list;
        for made in [as_it_is as fn(MoveList) -> MoveList, by_code] {
            let read = with_app(IdsOf::LOGIN);
            let mut now = read.clone();
            assert_eq!(kept(&made(read.clone()), &made(now.clone())).0, "123");
            // Whoever is gone was changed for nobody.
            now.people.remove("3");
            assert_eq!(kept(&made(read.clone()), &made(now.clone())).0, "12");
            renamed(&mut now, "1", "login2");
            renamed(&mut now, "2", "login1");
            let (read, now) = (made(read), made(now));
            let held = read.held_ids(&now, &read.apps[0]);
            assert_eq!(held, Err(AppNotAsRead::SomeDiffer(2)));
        }
    }

    /// Refusal R41: no id goes to an app that is another by now, or that is told something else.
    #[test]
    fn an_app_that_is_another_by_now_keeps_no_ids() {
        let read = with_app(HASHED);
        let changes: [(&str, Change); 7] = [
            ("app_gone_there", |now| now.apps.clear()),
            ("app_gone_there", |now| now.apps[0].app = "other".to_owned()),
            ("app_named_otherwise", |now| {
                now.apps[0].name = Some("wiki-2".to_owned());
            }),
            ("app_told_otherwise", |now| now.apps[0].tells_login = true),
            ("app_told_otherwise", |now| {
                now.apps[0].ids = IdsOf::Kind("user_id".to_owned());
            }),
            ("app_told_otherwise", |now| {
                now.apps[0].ids = IdsOf::Each(BTreeMap::new());
            }),
            ("app_keeps_no_ids", |now| {
                now.apps[0].ids = IdsOf::Nobody(WhyNoIds::LoginCanChange);
            }),
        ];
        for (code, change) in changes {
            let mut now = read.clone();
            change(&mut now);
            let why = read.held_ids(&now, &read.apps[0]).unwrap_err();
            assert_eq!(why.code(), code);
        }
    }

    /// Refusal: an id that is kept and is not, or not surely, the one of today is never taken for right (R41).
    #[test]
    fn an_id_that_is_kept_is_held_against_the_one_of_today() {
        const HASHED: &str = "hashed_user_id";
        let kept = |who: Option<&str>, called: &str, is_here| crate::KeptId {
            app: "wiki".to_owned(),
            id_there: who.map(ToOwned::to_owned),
            name: format!("Name {}", who.unwrap_or("of nobody there")),
            address: String::new(),
            called: called.to_owned(),
            is_here,
            told: true,
        };
        let all = |list: &MoveList, kept: &[crate::KeptId]| {
            let mut list = list.clone();
            list.set_ids_here(kept);
            let app = &list.apps[0];
            let otherwise = app.kept_otherwise.iter();
            let otherwise: Vec<_> = otherwise
                .map(|one| {
                    (
                        one.person.clone(),
                        one.id_there.clone(),
                        one.now_of.is_some(),
                    )
                })
                .collect();
            let without: Vec<_> = app.without.clone().into_iter().collect();
            (otherwise, without, app.lose_nothing.len())
        };
        let read = with_app(HASHED);
        let some = |id: &str| Some(id.to_owned());
        let taken = |who: &str| (who.to_owned(), WhyNoId::KeptForAnother);
        // The same as today, and an app of another name.
        let mut of_another = kept(Some("1"), "hash-9", true);
        of_another.app = "notes".to_owned();
        let same = [kept(Some("1"), "hash-1", true), of_another];
        assert_eq!(all(&read, &same), (vec![], vec![], 0));
        // Another one, which is nobody's. And one that is somebody else's, in other letters.
        let other = [
            kept(Some("1"), "hash-9", true),
            kept(Some("2"), "HASH-3", true),
        ];
        let expected = vec![
            ("1".to_owned(), some("hash-1"), false),
            ("2".to_owned(), some("hash-2"), true),
        ];
        assert_eq!(all(&read, &other), (expected, vec![taken("3")], 0));
        // Whoever is there no more is right as they are, until somebody else has theirs.
        let gone = [kept(Some("9"), "hash-9", true)];
        assert_eq!(all(&read, &gone), (vec![], vec![], 0));
        let gone = [kept(Some("9"), "hash-1", true)];
        let expected = vec![("9".to_owned(), None, true)];
        assert_eq!(all(&read, &gone), (expected, vec![taken("1")], 0));
        // Whoever left here, or never came from there, signs in as nobody's by a move. Theirs is taken all the same.
        for who in [kept(Some("9"), "hash-1", false), kept(None, "hash-1", true)] {
            assert_eq!(all(&read, &[who]), (vec![], vec![taken("1")], 0));
        }
        // Whoever stays behind is there, and nobody reads as whom the app knows them.
        let mut stays = read.clone();
        stays.stay = vec![Stays {
            person: Some("9".to_owned()),
            name: "Name 9".to_owned(),
            login: "login9".to_owned(),
            address: None,
            why: WhyStays::WritesAddress,
        }];
        let kept_of_9 = [kept(Some("9"), "hash-9", true)];
        let open = || (vec![("9".to_owned(), None, false)], vec![], 0);
        assert_eq!(all(&stays, &kept_of_9), open());
        // So it is with everybody when nothing can be read of the app.
        let mut unread = read.clone();
        unread.apps[0].ids = IdsOf::Nobody(WhyNoIds::Fails);
        let expected = vec![("1".to_owned(), None, false)];
        let one = [kept(Some("1"), "hash-1", true)];
        assert_eq!(all(&unread, &one), (expected, vec![], 0));
        // Of whom none could be kept anew, but one is there: they do not start from nothing.
        let mut without = read.clone();
        without.apps[0].without = BTreeMap::from([("1".to_owned(), WhyNoId::Written)]);
        let (otherwise, _, lose_nothing) = all(&without, &one);
        assert_eq!((otherwise, lose_nothing), (vec![], 1));

        // What no app was told is put right by the next yes, unless somebody keeps what they would get.
        let right = |list: &MoveList, kept: &[(&str, &str, bool)]| {
            let kept = kept.iter().map(|(who, called, told)| crate::KeptId {
                app: "wiki".to_owned(),
                id_there: Some((*who).to_owned()),
                name: format!("Name {who}"),
                address: String::new(),
                called: (*called).to_owned(),
                is_here: true,
                told: *told,
            });
            let mut list = list.clone();
            list.set_ids_here(&kept.collect::<Vec<_>>());
            let app = &list.apps[0];
            let right = app.kept_otherwise.iter().filter(|one| one.put_right);
            let right: Vec<_> = right.map(|one| one.person.clone()).collect();
            (
                right.concat(),
                app.without.keys().cloned().collect::<String>(),
            )
        };
        let is = |right: &str, without: &str| (right.to_owned(), without.to_owned());
        assert_eq!(right(&read, &[("1", "hash-9", false)]), is("1", ""));
        // Two who have each other's, and somebody new who waits for one that is let go of.
        let swapped = [("1", "hash-2", false), ("2", "hash-1", false)];
        assert_eq!(right(&read, &swapped), is("12", ""));
        let waits = [("1", "hash-2", false)];
        assert_eq!(right(&read, &waits), is("1", ""));
        // 3 waits for 2, who waits for 1, who was told of.
        let told = [("1", "hash-2", true), ("2", "hash-3", false)];
        assert_eq!(right(&read, &told), is("", "3"));
        // Whoever keeps none by this list lets go of none.
        assert_eq!(right(&without, &[("1", "hash-2", false)]), is("", "12"));
    }
}
