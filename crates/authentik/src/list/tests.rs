use hallkeep_core::Holder;
use time::OffsetDateTime;
use time::macros::datetime;
use uuid::Uuid;

use super::*;
use crate::database::{DigitsKey, Hash};
use crate::{Access, Gate, KnownAs, Left, Oidc, Password, Turns};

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
        (there(8), Meets::Here(HereAlready::Member)),
        // Whatever is said here of one who stays for something there.
        (there(2), Meets::Here(HereAlready::Member)),
    ]);
    let list = reading.list("https://authentik.example.com", &meets, 90);
    assert!(list.people.keys().eq([&there(1), &there(8)]));
    assert_eq!(list.people[&there(8)].here, HereAlready::Member);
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
    assert_eq!((wiki.open_there, wiki.open_here), (2, 1));
    let changed: Vec<_> = list.changed.people.iter().map(|one| &one.person).collect();
    assert_eq!(changed, [&there(1), &there(8)]);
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
    let key = || Digits::Come(DigitsKey::read(&"ab".repeat(20)).unwrap());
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
        (2, ComesIn::PasswordAndDigits(there_)),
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
