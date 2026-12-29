use hallkeep_core::{Holder, LoginHere, WhyLoginStays};
use time::OffsetDateTime;
use time::macros::datetime;
use uuid::Uuid;

use super::*;
use crate::database::{DigitsKey, Hash};
use crate::{Access, Gate, KnownAs, Left, Oidc, Password, Turns, Wrote};

const DAY: OffsetDateTime = datetime!(2026-12-01 09:00 UTC);
const GOOD: &str = "pbkdf2_sha256$1000000$salt$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

fn there(number: i64) -> String {
    Uuid::from_u128(number.unsigned_abs().into()).to_string()
}

fn person(number: i64) -> Person {
    Person {
        name: format!("Person {number}"),
        address: Some(format!("person{number}@example.com")),
        changes_address: false,
        changes_login: false,
        locked: false,
        password_set_at: Some(DAY),
        changes_name: false,
        made_at: DAY - time::Duration::DAY,
        known_as: KnownAs {
            hashed: format!("hash-{number}"),
            number: TheirPerson(number),
            uuid: Uuid::from_u128(number.unsigned_abs().into()),
            login: format!("person{number}"),
            address: format!("person{number}@example.com"),
            upn: None,
        },
    }
}

fn app(known_by: KnownBy) -> App {
    App {
        title: "Wiki".to_owned(),
        launch_address: None,
        connection: Connection::Oidc(Oidc {
            number: 1,
            client_id: "its-id".to_owned(),
            public: false,
            redirect_addresses: Vec::new(),
            logout_addresses: Vec::new(),
            tell_sign_out_address: None,
            offline_access: false,
            told_in_id_token: true,
        }),
        known_by: Some(known_by),
        access: Access::To(
            [1, 2, 3]
                .map(|number| Holder::Person(TheirPerson(number)))
                .into(),
        ),
        let_past: Vec::new(),
    }
}

/// With a password each, and one app that the first two could open there.
fn reading(count: i64, known_by: KnownBy) -> Reading {
    let wiki = TheirApp("wiki".to_owned());
    let people: BTreeMap<_, _> = (1..=count).map(|n| (TheirPerson(n), person(n))).collect();
    let opens = BTreeSet::from([TheirPerson(1), TheirPerson(2)]);
    let told = Told {
        login: Some(false),
        ids: opens
            .iter()
            .map(|one| (*one, people[one].known_as.by(known_by)))
            .collect(),
        ..Told::default()
    };
    let passwords = people.keys().map(|one| (*one, password(GOOD)));
    Reading {
        proofs: Some(Proofs {
            passwords: passwords.collect(),
            ..Proofs::default()
        }),
        steps: people.keys().map(|one| (*one, BTreeSet::new())).collect(),
        moving: Moving {
            version: "2026.11.1".to_owned(),
            people,
            disabled: BTreeMap::new(),
            groups: BTreeMap::new(),
            apps: BTreeMap::from([(wiki.clone(), app(known_by))]),
            gates: Vec::new(),
            left: Vec::new(),
            log_kept: "days=365".to_owned(),
            writes_attributes: false,
            writes_upn: false,
        },
        said: Said {
            opens: BTreeMap::from([(wiki.clone(), opens)]),
        },
        told: BTreeMap::from([(wiki, Some(told))]),
        changed: OwnChanges::default(),
    }
}

fn password(hash: &str) -> Password {
    Password {
        hash: Hash(hash.to_owned().into()),
        form: Form::of(hash).unwrap(),
        set_at: DAY,
    }
}

fn member(address: &str) -> Meets {
    Meets::Here {
        already: HereAlready::Member,
        address: address.to_owned(),
        login: None,
    }
}

fn listed(reading: &Reading) -> MoveList {
    reading.list("https://authentik.example.com", &BTreeMap::new(), 90)
}

fn of(reading: &mut Reading, number: i64) -> &mut Person {
    reading.moving.people.get_mut(&TheirPerson(number)).unwrap()
}

/// Refusal: nobody comes by an address that they could have written themselves, nor whoever is shut out there.
#[test]
fn whoever_stays_behind_is_in_no_part_of_what_comes() {
    let mut reading = reading(8, KnownBy::Hashed);
    of(&mut reading, 2).changes_address = true;
    of(&mut reading, 3).locked = true;
    reading
        .proofs
        .as_mut()
        .unwrap()
        .locked
        .insert(TheirPerson(4));
    of(&mut reading, 5).address = None;
    of(&mut reading, 6).known_as.login = "kim\u{202e}".to_owned();
    reading.moving.left.push(Left {
        about: About::Person(TheirPerson(9)),
        called: "gone".to_owned(),
        why: Why::Disabled,
    });
    reading.changed.last = (1..9).map(|n| (TheirPerson(n), DAY)).collect();
    let asked: Vec<_> = reading
        .asks_about()
        .into_iter()
        .map(|one| one.id_there)
        .collect();
    assert_eq!(asked, [there(1), there(7), there(8)]);

    let meets = BTreeMap::from([
        (there(7), Meets::Stays(WhyStays::LeftHere)),
        (there(8), member("Kim@example.com")),
        // Whatever is said here of one who stays for something there.
        (there(2), member("person2@example.com")),
    ]);
    let list = reading.list("https://authentik.example.com", &meets, 90);
    assert!(list.people.keys().eq([&there(1), &there(8)]));
    let eighth = &list.people[&there(8)];
    assert_eq!(eighth.here, HereAlready::Member);
    // What is written there by now is not what stands here.
    assert_eq!(
        (&*eighth.address, eighth.address_here.as_deref()),
        ("person8@example.com", Some("Kim@example.com"))
    );
    let meets = BTreeMap::from([(there(8), member("Person8@example.com"))]);
    let same = reading.list("https://authentik.example.com", &meets, 90);
    assert_eq!(same.people[&there(8)].address_here, None);
    let stay: Vec<_> = list
        .stay
        .iter()
        .map(|one| (one.login.as_str(), one.why))
        .collect();
    assert_eq!(
        stay,
        [
            ("person2", WhyStays::WritesAddress),
            ("person3", WhyStays::Locked),
            ("person4", WhyStays::Locked),
            ("gone", WhyStays::Disabled),
            ("person5", WhyStays::NoAddress),
            ("kim\u{fffd}", WhyStays::UnseenLetters),
            ("person7", WhyStays::LeftHere),
        ]
    );
    let wiki = &list.apps[0];
    assert!(list.ids_of(wiki).keys().eq([&there(1), &there(8)]));
    // Of the two who open it there, one stays behind.
    assert_eq!((wiki.open_there, wiki.open_here), (1, 1));
    let changed: Vec<_> = list.changed.people.iter().map(|one| &one.person).collect();
    assert_eq!(changed, [&there(1), &there(8)]);
}

/// Refusal: nobody stands there as if it were known that an admin wrote their address, when nothing says so.
#[test]
fn whoever_signed_themselves_up_is_told_apart_and_so_is_whoever_nobody_knows_it_of() {
    let mut reading = reading(5, KnownBy::Hashed);
    of(&mut reading, 5).locked = true;
    // The log begins now, and the last two were made later.
    for number in [4, 5] {
        of(&mut reading, number).made_at = DAY + time::Duration::DAY;
    }
    reading.changed.since = Some(DAY);
    reading.changed.signed_up = BTreeMap::from([
        (TheirPerson(1), DAY),
        (TheirPerson(4), DAY + time::Duration::DAY),
        (TheirPerson(5), DAY),
    ]);
    let changed = listed(&reading).changed;
    assert_eq!(changed.since, Some(DAY));
    let signed_up: Vec<_> = changed.signed_up.iter().map(|one| &one.person).collect();
    assert_eq!(signed_up, [&there(4), &there(1)]);
    assert_eq!(changed.before, [there(2), there(3)]);
    // Nobody can say where it begins.
    reading.changed.signed_up.clear();
    reading.changed.since = None;
    assert_eq!(listed(&reading).changed.before.len(), 4);
}

/// Refusal: no password comes alone when something was asked for beside it, nor one that is not checked here.
#[test]
fn a_password_comes_only_with_all_that_stood_beside_it() {
    let mut reading = reading(12, KnownBy::Hashed);
    let give = |reading: &mut Reading, number, steps: &[SecondStep], digits: Vec<Digits>| {
        reading
            .steps
            .insert(TheirPerson(number), steps.iter().cloned().collect());
        let proofs = reading.proofs.as_mut().unwrap();
        proofs.digits.insert(TheirPerson(number), digits);
    };
    let key = || Digits::Come {
        app: 7,
        key: DigitsKey::read(&"ab".repeat(20)).unwrap(),
    };
    let codes = SecondStep::RecoveryCodes;
    give(
        &mut reading,
        2,
        &[SecondStep::Digits, codes.clone()],
        vec![key()],
    );
    give(&mut reading, 3, &[SecondStep::Passkey], vec![]);
    give(&mut reading, 4, &[SecondStep::Digits], vec![Digits::Differ]);
    give(&mut reading, 5, &[SecondStep::Digits], vec![key(), key()]);
    // The API and the database do not say the same.
    give(&mut reading, 6, &[SecondStep::Digits], vec![]);
    give(&mut reading, 7, &[], vec![key()]);
    let proofs = reading.proofs.as_mut().unwrap();
    proofs.changed.insert(TheirPerson(8));
    proofs.passwords.remove(&TheirPerson(9));
    for (number, hash) in [
        (10, GOOD.replace("1000000", "1500001")),
        (11, GOOD.replace("1000000", "0")),
        (12, "argon2$argon2id$v=19$m=1,t=1,p=1$salt$hash".to_owned()),
    ] {
        proofs
            .passwords
            .insert(TheirPerson(number), password(&hash));
    }
    let list = listed(&reading);
    let there_ = PasswordThere {
        rounds: 1_000_000,
        set_at: DAY,
    };
    for (number, comes_in) in [
        (1, ComesIn::Password(there_)),
        (
            2,
            ComesIn::PasswordAndDigits {
                password: there_,
                app: 7,
            },
        ),
        (3, ComesIn::Letter(WhyLetter::Beside)),
        (4, ComesIn::Letter(WhyLetter::DigitsDiffer)),
        (5, ComesIn::Letter(WhyLetter::SeveralDigits)),
        (6, ComesIn::Letter(WhyLetter::Changed)),
        (7, ComesIn::Letter(WhyLetter::Changed)),
        (8, ComesIn::Letter(WhyLetter::Changed)),
        (9, ComesIn::Letter(WhyLetter::NoPassword)),
        (10, ComesIn::Letter(WhyLetter::HashNotKnown)),
        (11, ComesIn::Letter(WhyLetter::HashNotKnown)),
        (12, ComesIn::Letter(WhyLetter::HashNotKnown)),
    ] {
        assert_eq!(list.people[&there(number)].comes_in, comes_in, "{number}");
    }
    // Nothing of a hash or a key is in what is kept.
    let kept = serde_json::to_string(&list).unwrap();
    for secret in ["AAAA", "salt", "pbkdf2", "argon2", "abab"] {
        assert!(!kept.contains(secret), "{secret}: {kept}");
    }

    reading.proofs = None;
    let list = listed(&reading);
    let letter = ComesIn::Letter(WhyLetter::DatabaseNotRead);
    assert!(list.people.values().all(|one| one.comes_in == letter));
    assert_eq!(list.login, None);
}

/// Refusal: no app is given an id by which it could take somebody for another.
#[test]
fn ids_that_could_be_somebody_elses_are_not_kept() {
    let mut by_login = reading(5, KnownBy::Login);
    of(&mut by_login, 1).known_as.login = "Kim".to_owned();
    of(&mut by_login, 2).known_as.login = "kim".to_owned();
    of(&mut by_login, 3).known_as.login = "j\u{f6}rg".to_owned();
    let list = listed(&by_login);
    let [wiki] = &list.apps[..] else { panic!() };
    let without = [
        (there(1), WhyNoId::Alike),
        (there(2), WhyNoId::Alike),
        (there(3), WhyNoId::Invalid),
    ];
    assert_eq!(wiki.without, BTreeMap::from(without));
    let kept = list.ids_of(wiki);
    assert_eq!(
        kept,
        BTreeMap::from([(&*there(4), "person4"), (&*there(5), "person5")])
    );

    // Somebody could have made themselves another one there.
    let none = |reading: &Reading| match listed(reading).apps.remove(0).ids {
        IdsOf::Nobody(why) => Some(why),
        _ => None,
    };
    of(&mut by_login, 5).changes_login = true;
    assert_eq!(none(&by_login), Some(WhyNoIds::LoginCanChange));
    // Whoever does not come changes nothing.
    of(&mut by_login, 5).locked = true;
    assert_eq!(none(&by_login), None);
    let mut hashed = reading(3, KnownBy::Hashed);
    of(&mut hashed, 1).changes_login = true;
    assert_eq!(none(&hashed), None);
    let told = |reading: &mut Reading, change: &dyn Fn(&mut Told)| {
        change(reading.told.values_mut().next().unwrap().as_mut().unwrap());
    };
    told(&mut hashed, &|told| told.login = Some(true));
    assert_eq!(none(&hashed), Some(WhyNoIds::LoginCanChange));
    of(&mut hashed, 1).changes_login = false;
    assert_eq!(none(&hashed), None);
    assert!(listed(&hashed).apps[0].tells_login);
    told(&mut hashed, &|told| told.login = None);
    assert_eq!(none(&hashed), Some(WhyNoIds::LoginNotTold));
    *hashed.told.values_mut().next().unwrap() = None;
    assert_eq!(none(&hashed), Some(WhyNoIds::Fails));
    hashed.said = Said::default();
    assert_eq!(none(&hashed), Some(WhyNoIds::NobodyOpensIt));
}

/// Somebody's code makes the ids, so only those are kept that authentik was asked for.
#[test]
fn an_app_with_ids_of_its_own_keeps_what_it_was_told() {
    let mut reading = reading(4, KnownBy::Hashed);
    let told = reading.told.values_mut().next().unwrap().as_mut().unwrap();
    told.otherwise.insert(TheirPerson(2));
    told.ids.insert(TheirPerson(2), "by-code".to_owned());
    let list = listed(&reading);
    let kept = list.ids_of(&list.apps[0]);
    assert_eq!(
        kept,
        BTreeMap::from([(&*there(1), "hash-1"), (&*there(2), "by-code")])
    );
}

/// Refusal: nobody gets another person's things in an app by an id that they could write for themselves, in what
/// they sign in as, in their name or in anything else that somebody's code can read.
#[test]
fn an_id_that_code_makes_out_of_what_somebody_writes_is_not_kept() {
    let by_code = |change: &dyn Fn(&mut Reading)| {
        let mut reading = reading(3, KnownBy::Hashed);
        let told = reading.told.values_mut().next().unwrap().as_mut().unwrap();
        told.otherwise.insert(TheirPerson(1));
        told.ids.insert(TheirPerson(1), "kim".to_owned());
        change(&mut reading);
        let wiki = listed(&reading).apps.remove(0);
        wiki.without
    };
    let written = |who: &[i64]| {
        let who = who.iter().map(|one| (there(*one), WhyNoId::Written));
        who.collect::<BTreeMap<_, _>>()
    };
    assert_eq!(by_code(&|_| ()), written(&[]));
    let login = by_code(&|reading| of(reading, 1).changes_login = true);
    assert_eq!(login, written(&[1]));
    // Also of whoever has the usual id: the code may ask what it likes.
    let name = by_code(&|reading| of(reading, 2).changes_name = true);
    assert_eq!(name, written(&[2]));
    let signed_up = by_code(&|reading| {
        reading.changed.signed_up.insert(TheirPerson(1), DAY);
    });
    assert_eq!(signed_up, written(&[1]));
    let attribute = by_code(&|reading| reading.moving.writes_attributes = true);
    assert_eq!(attribute, written(&[1, 2]));

    // authentik itself makes this one out of one attribute, and of nothing else. Whoever has none is known by an
    // id that nobody writes.
    let mut by_upn = reading(2, KnownBy::Upn);
    of(&mut by_upn, 1).known_as.upn = Some("kim@corp".to_owned());
    by_upn.moving.writes_attributes = true;
    assert_eq!(listed(&by_upn).apps[0].without, written(&[]));
    by_upn.moving.writes_upn = true;
    assert_eq!(listed(&by_upn).apps[0].without, written(&[1]));
    // And this one out of nothing that anybody can write.
    let mut hashed = reading(2, KnownBy::Hashed);
    hashed.moving.writes_attributes = true;
    of(&mut hashed, 1).changes_name = true;
    assert_eq!(listed(&hashed).apps[0].without, written(&[]));
}

/// Refusal: to turn off that people write something gives nobody the id that they wrote before.
#[test]
fn an_id_that_somebody_wrote_is_not_kept_though_nobody_can_write_it_any_more() {
    let kept = |known_by, by_code: bool, wrote: Wrote, signed_up: bool| {
        let mut reading = reading(3, known_by);
        // Everybody was made after its log began.
        reading.changed.since = Some(DAY - time::Duration::days(9));
        reading.changed.wrote.insert(TheirPerson(1), wrote);
        if signed_up {
            reading.changed.signed_up.insert(TheirPerson(1), DAY);
        }
        for one in reading.moving.people.values_mut() {
            one.known_as.upn = Some(format!("{}@corp", one.known_as.login));
        }
        if by_code {
            let told = reading.told.values_mut().next().unwrap().as_mut().unwrap();
            told.otherwise.insert(TheirPerson(1));
        }
        let list = listed(&reading);
        let app = &list.apps[0];
        let one = there(1);
        let kept = match (app.without.get(&one), app.nobody_knows.contains(&one)) {
            (Some(WhyNoId::Written), false) => "no id",
            (None, true) => "named",
            (None, false) => "kept",
            other => panic!("{other:?}"),
        };
        // Only of the one that they have now, by the log, it is said that they did.
        let is_known = list.changed.wrote_logins.contains(&one);
        assert_eq!(is_known, wrote.has_login_they_wrote);
        let may_have = list.changed.logins.contains(&one);
        assert!(may_have || !signed_up && !is_known);
        (kept, may_have)
    };
    let wrote = |known_by, by_code, wrote| kept(known_by, by_code, wrote, false);
    // Whoever signed themselves up on a page that has no upn did not write the one they have.
    let none = Wrote::default();
    assert_eq!(kept(KnownBy::Upn, false, none, true).0, "kept");
    assert_eq!(kept(KnownBy::Login, false, none, true).0, "no id");
    assert_eq!(kept(KnownBy::Address, false, none, true).0, "named");
    assert_eq!(kept(KnownBy::Hashed, true, none, true).0, "no id");
    for (by_log, is) in [
        (ByLog::Changed, "no id"),
        // It was saved, and what it was before is not known. An owner has to say.
        (ByLog::NobodyKnows, "named"),
        (ByLog::Same, "kept"),
    ] {
        let any = Wrote {
            any: by_log,
            ..Wrote::default()
        };
        let login = Wrote {
            login: by_log,
            ..any
        };
        let upn = Wrote { upn: by_log, ..any };
        let told = by_log != ByLog::Same;
        // Code can read all of it.
        assert_eq!(wrote(KnownBy::Hashed, true, any), (is, false));
        assert_eq!(wrote(KnownBy::Login, false, login), (is, told));
        assert_eq!(wrote(KnownBy::Upn, false, upn), (is, false));
        // An id that is made of something else stays, and what they sign in as is named for the apps that are told it.
        assert_eq!(wrote(KnownBy::Login, false, any), ("kept", false));
        assert_eq!(wrote(KnownBy::Upn, false, login), ("kept", told));
        let theirs = Wrote {
            has_login_they_wrote: by_log == ByLog::Changed,
            ..login
        };
        assert_eq!(wrote(KnownBy::Upn, false, theirs), ("kept", told));
        assert_eq!(wrote(KnownBy::Hashed, false, login), ("kept", told));
        // An owner says of each address that it is theirs, so it is kept. Whoever wrote it is named at the app too.
        let address = Wrote {
            address: by_log,
            ..any
        };
        let named = if told { "named" } else { "kept" };
        assert_eq!(wrote(KnownBy::Address, false, address), (named, false));
    }
}

/// Refusal: nobody's id is kept without a word when nobody can know whether they wrote it.
#[test]
fn an_id_from_before_the_log_begins_is_kept_and_named() {
    let named = |known_by, change: &dyn Fn(&mut Reading)| {
        let mut reading = reading(3, known_by);
        for one in reading.moving.people.values_mut() {
            one.known_as.upn = Some(format!("{}@corp", one.known_as.login));
        }
        reading.changed.since = Some(DAY);
        of(&mut reading, 2).made_at = DAY + time::Duration::DAY;
        change(&mut reading);
        let list = listed(&reading);
        let app = &list.apps[0];
        let kept = list.ids_of(app);
        assert!(app.nobody_knows.iter().all(|one| kept.contains_key(&**one)));
        // An app that is told what they sign in as is told it of whoever nobody knows, whatever it knows them by.
        assert_eq!(
            list.changed.logins.contains(&there(1)),
            !list.changed.before.is_empty()
        );
        assert!(
            list.changed
                .before
                .iter()
                .all(|one| list.changed.logins.contains(one))
        );
        app.nobody_knows.clone()
    };
    let by_code = |reading: &mut Reading| {
        let told = reading.told.values_mut().next().unwrap().as_mut().unwrap();
        told.otherwise.insert(TheirPerson(1));
    };
    assert_eq!(named(KnownBy::Hashed, &|_| ()), [""; 0]);
    assert_eq!(named(KnownBy::Address, &|_| ()), [""; 0]);
    assert_eq!(named(KnownBy::Login, &|_| ()), [there(1), there(3)]);
    assert_eq!(named(KnownBy::Upn, &|_| ()), [there(1), there(3)]);
    // Only of those whom authentik was asked about does anybody know what the code makes.
    assert_eq!(named(KnownBy::Hashed, &by_code), [there(1)]);
    let none = named(KnownBy::Upn, &|reading| of(reading, 1).known_as.upn = None);
    assert_eq!(none, [there(3)]);
    // Its log is empty, so nothing is known of anybody.
    let empty = named(KnownBy::Login, &|reading| reading.changed.since = None);
    assert_eq!(empty, [there(1), there(2), there(3)]);
    // Somebody of whom it is known is in no doubt.
    let known = named(KnownBy::Login, &|reading| {
        let login = Wrote {
            login: ByLog::Changed,
            ..Wrote::default()
        };
        reading.changed.wrote.insert(TheirPerson(1), login);
    });
    assert_eq!(known, [there(3)]);
}

#[test]
fn whoever_cannot_open_an_app_there_is_not_said_to_lose_anything() {
    let mut reading = reading(4, KnownBy::Upn);
    reading.moving.writes_upn = true;
    for one in reading.moving.people.values_mut() {
        one.known_as.upn = Some("same".to_owned());
    }
    let list = listed(&reading);
    let app = &list.apps[0];
    // None of the four is kept, in case somebody is given the app later.
    assert_eq!((app.without.len(), list.ids_of(app).len()), (4, 0));
    assert_eq!(app.lose_nothing, [there(3), there(4)].into());
    assert_eq!((app.open_there, list.who_loses(app).count()), (2, 2));
}

#[test]
fn whoever_could_open_an_app_there_and_cannot_here_is_named_with_the_reason() {
    let mut reading = reading(3, KnownBy::Hashed);
    let wiki = TheirApp("wiki".to_owned());
    let access = |reading: &mut Reading, access| {
        reading.moving.apps.get_mut(&wiki).unwrap().access = access;
    };
    let one = Access::To([Holder::Person(TheirPerson(1))].into());
    access(&mut reading, one);
    let app = listed(&reading).apps.remove(0);
    assert_eq!((app.only_there, app.shut), (vec![there(2)], vec![]));
    assert_eq!(app.closed_to, [there(2), there(3)]);
    let nobody = Access::Nobody {
        because: vec![
            Condition::Flow {
                flow: "only-staff".to_owned(),
            },
            Condition::Ends,
        ],
        surely: BTreeSet::new(),
    };
    access(&mut reading, nobody);
    let app = listed(&reading).apps.remove(0);
    assert_eq!(app.only_there, [there(1), there(2)]);
    let shut = [
        WhyShut::Flow("only-staff".to_owned()),
        WhyShut::Other("somebody's access to it ends by itself".to_owned()),
    ];
    assert_eq!(app.shut, shut);
}

#[test]
fn only_a_flow_that_somebody_said_yes_to_is_let_past() {
    let mut reading = reading(2, KnownBy::Hashed);
    for let_past in [true, false] {
        reading.moving.gates.push(Gate {
            flow: format!("flow-{let_past}"),
            called: "In".to_owned(),
            turns_away: vec![Turns::SignsNobodyIn],
            apps: vec![TheirApp("wiki".to_owned())],
            let_past,
        });
    }
    let list = listed(&reading);
    let [one] = &list.let_past[..] else { panic!() };
    assert_eq!(
        (&*one.flow, &one.apps[..]),
        ("flow-true", &["Wiki".to_owned()][..])
    );
}

/// Refusal R41: an app that is told what people sign in as goes on being told the one with which somebody came, when
/// that one stays. So whoever has another by now keeps no id there, and is named with the reason.
#[test]
fn whoever_came_with_another_login_keeps_no_id_where_the_app_is_told_it() {
    let here = |stays| {
        let login = "boss".to_owned();
        Some(LoginHere { login, stays })
    };
    let told = WhyLoginStays::Told(Vec::new());
    let without = Some(WhyNoId::CameWithAnotherLogin);
    for (tells, here, expected) in [
        (true, here(Some(told)), without),
        (true, here(Some(WhyLoginStays::Taken)), without),
        // The same yes puts it right before any id is kept.
        (true, here(None), None),
        (true, None, None),
        (false, here(Some(WhyLoginStays::Taken)), None),
    ] {
        let mut reading = reading(2, KnownBy::Hashed);
        reading.changed.since = Some(DAY - time::Duration::days(9));
        let told = reading.told.values_mut().next().unwrap().as_mut().unwrap();
        told.login = Some(tells);
        let met = Meets::Here {
            already: HereAlready::Came,
            address: "person1@example.com".to_owned(),
            login: here.clone(),
        };
        let met = BTreeMap::from([(there(1), met)]);
        let list = reading.list("https://authentik.example.com", &met, 90);
        let app = &list.apps[0];
        assert_eq!(
            app.without.get(&there(1)).copied(),
            expected,
            "{tells} {here:?}"
        );
        assert_eq!(
            list.ids_of(app).contains_key(&*there(1)),
            expected.is_none()
        );
        assert_eq!(list.people[&there(1)].login_here, here);
    }
}
