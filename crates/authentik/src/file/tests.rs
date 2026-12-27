use std::collections::BTreeSet;

use hallkeep_config::Kept;
use hallkeep_core::Who;
use uuid::Uuid;

use super::*;
use crate::{About, Turns};
use crate::{Condition, Frozen, Gate, Group, KnownAs, Left, Oidc, Person, Saml};

const STAFF: TheirGroup = TheirGroup(Uuid::from_u128(1));

fn person(number: i64) -> Person {
    Person {
        name: format!("Person {number}"),
        address: Some(format!("person{number}@example.com")),
        known_as: KnownAs {
            hashed: format!("hash-{number}"),
            number: TheirPerson(number),
            uuid: Uuid::from_u128(1),
            login: format!("person{number}"),
            address: format!("person{number}@example.com"),
            upn: None,
        },
    }
}

fn app(title: &str, access: Access) -> App {
    App {
        title: title.to_owned(),
        launch_address: Some("https://app.example.com/".to_owned()),
        connection: Connection::Oidc(Oidc {
            client_id: "its-id".to_owned(),
            public: false,
            secret: Some(Secret::new("open-sesame".to_owned())),
            redirect_addresses: vec!["https://app.example.com/in".to_owned()],
            logout_addresses: vec!["https://app.example.com/out".to_owned()],
            tell_sign_out_address: Some("https://app.example.com/told".to_owned()),
            offline_access: true,
            told_in_id_token: true,
        }),
        known_by: None,
        access,
        let_past: Vec::new(),
    }
}

fn moving(apps: Vec<(&str, App)>) -> Moving {
    let staff = Group {
        title: "Staff & Friends".to_owned(),
        members: BTreeSet::from([TheirPerson(1), TheirPerson(2)]),
    };
    let apps = apps.into_iter();
    Moving {
        version: "2026.11.1".to_owned(),
        people: (1..4)
            .map(|number| (TheirPerson(number), person(number)))
            .collect(),
        groups: BTreeMap::from([(STAFF, staff)]),
        apps: apps
            .map(|(name, app)| (TheirApp(name.to_owned()), app))
            .collect(),
        gates: Vec::new(),
        left: Vec::new(),
    }
}

fn to_staff_and(number: i64) -> Access {
    Access::To(BTreeSet::from([
        Holder::Group(STAFF),
        Holder::Person(TheirPerson(number)),
    ]))
}

/// The file, when authentik says of everybody who gets in that they could there.
fn file(moving: &Moving) -> File {
    moving.file("northwind", &said(moving)).unwrap()
}

fn said(moving: &Moving) -> Said {
    let opens = moving
        .apps
        .iter()
        .map(|(id, app)| (id.clone(), app.access.who(&moving.groups)));
    Said {
        opens: opens.collect(),
    }
}

/// The file as the plan reads it.
fn read(file: &File) -> hallkeep_config::File {
    let read = hallkeep_config::read(&file.text, "authentik.toml", None);
    read.unwrap_or_else(|faults| panic!("{faults:?}\n{}", file.text))
}

/// Who can open each app by the file, groups looked up: what Hallkeep will do.
fn opens(file: &File, app: &str) -> Vec<String> {
    let wanted = read(file).wanted;
    let address = |who: &Who| match who {
        Who::Address(address) => address.clone(),
        Who::Id(id) => panic!("nobody has an id yet: {id}"),
    };
    let app = wanted.apps.iter().find(|one| one.name == app).unwrap();
    let mut opens = BTreeSet::new();
    for access in app.access.as_ref().unwrap() {
        match &access.to {
            Holder::Person(who) => {
                opens.insert(address(who));
            }
            Holder::Group(name) => {
                let group = wanted.groups.iter().find(|group| group.name == *name);
                let members = group.unwrap().members.as_ref().unwrap();
                opens.extend(members.iter().map(|who| address(&who.is)));
            }
        }
    }
    opens.into_iter().collect()
}

fn addresses(numbers: &[i64]) -> Vec<String> {
    numbers
        .iter()
        .map(|number| format!("person{number}@example.com"))
        .collect()
}

#[test]
fn the_plan_reads_the_file_as_it_was_meant() {
    let mut proxied = app("Rota", to_staff_and(1));
    proxied.connection = Connection::FrontCheck {
        host: "rota.example.com".to_owned(),
    };
    let made = Access::Made {
        who: BTreeSet::from([TheirPerson(2), TheirPerson(3)]),
        from: Frozen::OpenToAll,
    };
    let nobody = Access::Nobody {
        because: vec![Condition::Ends],
        surely: BTreeSet::from([Holder::Person(TheirPerson(1))]),
    };
    let file = file(&moving(vec![
        ("wiki", app("Wiki", to_staff_and(3))),
        ("rota", proxied),
        ("Hand_Book", app("Handbook", made)),
        ("payroll", app("Payroll", nobody)),
    ]));
    let wanted = read(&file).wanted;
    assert_eq!(wanted.organization.unwrap().name.unwrap().is, "northwind");
    assert_eq!(opens(&file, "wiki"), addresses(&[1, 2, 3]));
    assert_eq!(opens(&file, "rota"), addresses(&[1, 2]));
    assert_eq!(opens(&file, "hand-book"), addresses(&[2, 3]));
    assert_eq!(opens(&file, "payroll"), addresses(&[]));
    // Rights inside Hallkeep and its rules are left as they are.
    assert!(wanted.roles.is_empty() && wanted.rules.is_none());

    let wiki = wanted.apps.iter().find(|app| app.name == "wiki").unwrap();
    assert_eq!(wiki.title.as_deref(), Some("Wiki"));
    assert_eq!(
        wiki.redirect_addresses.as_ref().unwrap().is,
        ["https://app.example.com/in"]
    );
    assert_eq!(wiki.offline_access, Some(true));
    let rota = wanted.apps.iter().find(|app| app.name == "rota").unwrap();
    let host = rota.front_check.as_ref().unwrap().host.as_ref();
    assert_eq!(host.unwrap().is, "rota.example.com");
    assert!(file.without.is_empty());
}

#[test]
fn a_secret_is_named_and_never_written() {
    let file = file(&moving(vec![
        ("wiki", app("Wiki", to_staff_and(3))),
        // Both would be APP_1_SECRET.
        ("1", app("One", to_staff_and(3))),
        ("app-1", app("Another", to_staff_and(3))),
    ]));
    assert!(!file.text.contains("sesame") && !format!("{file:?}").contains("sesame"));
    let named: BTreeSet<_> = read(&file)
        .secrets
        .into_iter()
        .map(|secret| match secret.from {
            Kept::Variable(name) => name,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(named.len(), 3);
    assert_eq!(named, file.secrets.keys().cloned().collect());
}

#[test]
fn whoever_shares_an_address_is_not_in_it() {
    let mut moving = moving(vec![("wiki", app("Wiki", to_staff_and(3)))]);
    for number in [2, 3] {
        moving.people.get_mut(&TheirPerson(number)).unwrap().address =
            Some("robin@example.com".to_owned());
    }
    moving.left.push(Left {
        about: About::Installation,
        called: "robin@example.com".to_owned(),
        why: Why::SameAddress(vec![TheirPerson(2), TheirPerson(3)]),
    });
    let file = file(&moving);
    assert_eq!(opens(&file, "wiki"), addresses(&[1]));
    assert!(!file.text.contains("robin"));
}

#[test]
fn what_no_file_can_set_is_named() {
    let mut saml = app("Ledger", to_staff_and(3));
    saml.connection = Connection::Saml(Saml {
        app_id: None,
        answer_at: "https://ledger.example.com/saml".to_owned(),
    });
    let mut link = app("Lounge", to_staff_and(3));
    link.connection = Connection::None;
    let mut first = app("Rota", to_staff_and(3));
    first.connection = Connection::FrontCheck {
        host: "rota.example.com".to_owned(),
    };
    let second = first.clone();
    let mut nowhere = app("Nowhere", to_staff_and(3));
    if let Connection::Oidc(oidc) = &mut nowhere.connection {
        oidc.redirect_addresses.clear();
    }
    let file = file(&moving(vec![
        ("ledger", saml),
        ("lounge", link),
        ("nowhere", nowhere),
        ("rota", first),
        ("rota-2", second),
    ]));
    let without: Vec<_> = file.without.iter().map(|app| app.0.as_str()).collect();
    assert_eq!(without, ["ledger", "lounge", "nowhere", "rota-2"]);
    assert_eq!(read(&file).wanted.apps.len(), 1);
    for name in without {
        assert!(file.text.contains(name));
    }
}

/// Whatever something is called there, it is a name here and nothing more: it opens no section, ends no
/// text and sets nothing.
#[test]
fn a_title_cannot_write_into_the_file() {
    let odd = [
        "x\"\nmembers = [\"person3@example.com\"]\n[roles]\nowner = [\"person3@example.com\"]\n#",
        "\"\"\"",
        "'''",
        "\\",
        "\\u0022",
        "a\u{202e}b",
        "",
        "   ",
        "*",
        "everyone",
        "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
        "山田",
        &"long ".repeat(500),
    ];
    for title in odd {
        let mut one = app(title, to_staff_and(3));
        one.let_past = vec!["sign-in".to_owned()];
        one.access = Access::Made {
            who: BTreeSet::from([TheirPerson(3)]),
            from: Frozen::AllBut,
        };
        let mut moving = moving(vec![("wiki", one), ("rota", app(title, to_staff_and(3)))]);
        moving.version = crate::seen(title);
        // Many of one name.
        for number in 2..40 {
            let group = Group {
                title: crate::seen(title),
                members: BTreeSet::from([TheirPerson(1)]),
            };
            moving
                .groups
                .insert(TheirGroup(Uuid::from_u128(number)), group);
        }
        moving.gates.push(Gate {
            flow: "sign-in".to_owned(),
            called: crate::seen(title),
            turns_away: vec![Turns::SignsNobodyIn],
            apps: Vec::new(),
            let_past: true,
        });
        moving.left.push(Left {
            about: About::Installation,
            called: crate::seen(title),
            why: Why::Flow,
        });
        let file = file(&moving);
        let wanted = read(&file).wanted;
        assert!(wanted.roles.is_empty(), "{title}");
        assert_eq!((wanted.groups.len(), wanted.apps.len()), (40, 2), "{title}");
        assert_eq!(opens(&file, "wiki"), addresses(&[3]), "{title}");
        assert_eq!(opens(&file, "rota"), addresses(&[1, 2, 3]), "{title}");
    }
}

/// An app is told groups by these names, and can make whoever is in `admins` its admin.
#[test]
fn a_group_whose_name_is_a_short_name_keeps_it() {
    let mut moving = moving(vec![]);
    for (number, title) in [(2, "Admins!"), (3, "admins")] {
        let group = Group {
            title: title.to_owned(),
            members: BTreeSet::from([TheirPerson(number)]),
        };
        let id = Uuid::from_u128(number.unsigned_abs().into());
        moving.groups.insert(TheirGroup(id), group);
    }
    let wanted = read(&file(&moving)).wanted;
    let admins = wanted.groups.iter().find(|group| group.name == "admins");
    assert_eq!(admins.unwrap().title.as_deref(), Some("admins"));
}

/// 5,000 people in a group for each app are more than a file may be.
#[test]
fn apps_that_are_open_to_everybody_share_a_group() {
    let everybody: BTreeSet<_> = (1..=5000).map(TheirPerson).collect();
    let open = |title: &str| {
        let access = Access::Made {
            who: everybody.clone(),
            from: Frozen::OpenToAll,
        };
        app(title, access)
    };
    let some = Access::Made {
        who: everybody.clone(),
        from: Frozen::AllBut,
    };
    let mut moving = moving(vec![
        ("a", open("A")),
        ("b", open("B")),
        ("c", app("C", some)),
    ]);
    moving.people = (1..=5000)
        .map(|number| (TheirPerson(number), person(number)))
        .collect();
    // One that has the name is another group.
    let group = Group {
        title: "everybody-from-authentik".to_owned(),
        members: BTreeSet::new(),
    };
    moving.groups.insert(TheirGroup(Uuid::from_u128(7)), group);
    let file = file(&moving);
    let wanted = read(&file).wanted;
    assert_eq!(wanted.groups.len(), 4);
    for app in ["a", "b", "c"] {
        assert_eq!(opens(&file, app).len(), 5000);
    }
    assert!(file.text.contains("# Made for a, b. "));
}

/// Whatever goes wrong before it: whoever authentik turns away is in no file.
#[test]
fn there_is_no_file_when_somebody_gets_in() {
    let moving = moving(vec![
        ("rota", app("Rota", to_staff_and(1))),
        ("wiki", app("Wiki", to_staff_and(3))),
    ]);
    let mut said = said(&moving);
    let wiki = TheirApp("wiki".to_owned());
    said.opens.get_mut(&wiki).unwrap().remove(&TheirPerson(3));
    let gets_in = Difference {
        app: wiki.clone(),
        person: TheirPerson(3),
        is: Differs::GetsIn,
    };
    assert_eq!(
        moving.file("northwind", &said).unwrap_err(),
        NoFile::GetsIn(vec![gets_in])
    );
    // An app that it was not asked about, and none at all.
    said.opens.remove(&wiki);
    for said in [said, Said::default()] {
        assert!(matches!(
            moving.file("northwind", &said),
            Err(NoFile::GetsIn(_))
        ));
    }
}

#[test]
fn a_file_that_no_plan_reads_is_not_written() {
    let everybody: BTreeSet<_> = (1..=9000).map(TheirPerson).collect();
    let some = |title: &str| {
        app(
            title,
            Access::Made {
                who: everybody.clone(),
                from: Frozen::AllBut,
            },
        )
    };
    let apps = ["a", "b", "c", "d", "e"].map(|name| (name, some(name)));
    let mut moving = moving(apps.to_vec());
    moving.people = (1..=9000)
        .map(|number| (TheirPerson(number), person(number)))
        .collect();
    let too_long = moving.file("northwind", &said(&moving)).unwrap_err();
    assert!(
        matches!(too_long, NoFile::TooLong(bytes) if bytes > LONGEST),
        "{too_long:?}"
    );
    moving.apps.pop_last();
    moving.apps.pop_last();
    file(&moving);
}

#[test]
fn every_way_to_no_file_says_what_to_do() {
    for (no_file, code) in [
        (NoFile::GetsIn(Vec::new()), "authentik_gets_in"),
        (
            NoFile::SameName(vec!["admins".to_owned()]),
            "authentik_same_name",
        ),
        (NoFile::TooLong(1), "authentik_file_too_long"),
    ] {
        assert_eq!(no_file.code(), code);
        assert!(no_file.to_string().ends_with('.') && no_file.fix().ends_with('.'));
    }
}
