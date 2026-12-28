//! Whether somebody still is as an owner read them, when they are brought (ticket 36d-2). What was read then and
//! what is read now are made by the same code. Whoever is not the same is left out, and named.

use crate::{ComesIn, MoveList, PersonComes, WhyStays};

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
}
