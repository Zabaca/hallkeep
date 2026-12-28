use std::collections::BTreeSet;

use hallkeep_core::{WantedApp, WantedGroup, Who};
use uuid::Uuid;

use super::*;
use crate::{About, Turns};
use crate::{Condition, Frozen, Gate, Group, KnownAs, Left, Oidc, Person, Saml};

const STAFF: TheirGroup = TheirGroup(Uuid::from_u128(1));

fn person(number: i64) -> Person {
    Person {
        name: format!("Person {number}"),
        address: Some(format!("person{number}@example.com")),
        changes_address: false,
        changes_login: false,
        locked: false,
        password_set_at: None,
        changes_name: false,
        made_at: time::OffsetDateTime::UNIX_EPOCH,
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
            number: 1,
            client_id: "its-id".to_owned(),
            public: false,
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
        disabled: BTreeMap::new(),
        groups: BTreeMap::from([(STAFF, staff)]),
        apps: apps
            .map(|(name, app)| (TheirApp(name.to_owned()), app))
            .collect(),
        gates: Vec::new(),
        left: Vec::new(),
        log_kept: "days=365".to_owned(),
        writes_attributes: false,
        writes_upn: false,
    }
}

fn to_staff_and(number: i64) -> Access {
    Access::To(BTreeSet::from([
        Holder::Group(STAFF),
        Holder::Person(TheirPerson(number)),
    ]))
}

/// The files, when authentik says of everybody who gets in that they could there.
fn files(moving: &Moving) -> Files {
    moving
        .files("northwind", &said(moving), moving.reached())
        .unwrap()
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

/// Each file as the plan reads it.
fn read(files: &Files) -> Vec<hallkeep_config::File> {
    let read = files.all.iter().map(|file| {
        let read = hallkeep_config::read(&file.text, &file.name, None);
        read.unwrap_or_else(|faults| panic!("{faults:?}\n{}", file.text))
    });
    read.collect()
}

/// All groups, and all apps.
fn wanted(files: &Files) -> (Vec<WantedGroup>, Vec<WantedApp>) {
    let all: Vec<_> = read(files).into_iter().map(|file| file.wanted).collect();
    let groups = all.iter().flat_map(|one| one.groups.clone());
    (
        groups.collect(),
        all.into_iter().flat_map(|one| one.apps).collect(),
    )
}

fn texts_of(files: &Files) -> String {
    files.all.iter().map(|file| file.text.as_str()).collect()
}

/// Who can open each app by the files, groups looked up: what Hallkeep will do.
fn opens(files: &Files, app: &str) -> Vec<String> {
    let (groups, apps) = wanted(files);
    let address = |who: &Who| match who {
        Who::Address(address) => address.clone(),
        Who::Id(id) => panic!("nobody has an id yet: {id}"),
    };
    let app = apps.iter().find(|one| one.name == app).unwrap();
    let mut opens = BTreeSet::new();
    for access in app.access.as_ref().unwrap() {
        match &access.to {
            Holder::Person(who) => {
                opens.insert(address(who));
            }
            Holder::Group(name) => {
                let group = groups.iter().find(|group| group.name == *name);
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
    let files = files(&moving(vec![
        ("wiki", app("Wiki", to_staff_and(3))),
        ("rota", proxied),
        ("Hand_Book", app("Handbook", made)),
        ("payroll", app("Payroll", nobody)),
    ]));
    let names: Vec<_> = files.all.iter().map(|file| file.name.as_str()).collect();
    let apart = [
        "groups.toml",
        "app-hand-book.toml",
        "app-payroll.toml",
        "app-rota.toml",
        "app-wiki.toml",
    ];
    assert_eq!(names, apart);
    for file in read(&files) {
        let organization = file.wanted.organization.unwrap();
        assert_eq!(organization.name.unwrap().is, "northwind");
        // Rights inside Hallkeep and its rules are left as they are.
        assert!(file.wanted.roles.is_empty() && file.wanted.rules.is_none());
    }
    let (groups, apps) = wanted(&files);
    // By it a group is found again, whatever it is called later.
    let staff = groups.iter().find(|group| group.name == "staff-friends");
    let external_id = staff.unwrap().external_id.as_ref().unwrap();
    assert_eq!(external_id.is, STAFF.0.to_string());
    assert_eq!(opens(&files, "wiki"), addresses(&[1, 2, 3]));
    assert_eq!(opens(&files, "rota"), addresses(&[1, 2]));
    assert_eq!(opens(&files, "hand-book"), addresses(&[2, 3]));
    assert_eq!(opens(&files, "payroll"), addresses(&[]));

    let wiki = apps.iter().find(|app| app.name == "wiki").unwrap();
    assert_eq!(wiki.title.as_deref(), Some("Wiki"));
    assert_eq!(
        wiki.redirect_addresses.as_ref().unwrap().is,
        ["https://app.example.com/in"]
    );
    assert_eq!(wiki.offline_access, Some(true));
    let rota = apps.iter().find(|app| app.name == "rota").unwrap();
    let host = rota.front_check.as_ref().unwrap().host.as_ref();
    assert_eq!(host.unwrap().is, "rota.example.com");
    assert!(files.without.is_empty());
}

/// Hallkeep takes none from elsewhere, so each app gets a new one, which is in no file.
#[test]
fn no_file_has_a_secret_or_refers_to_one() {
    let mut public = app("Timer", to_staff_and(3));
    if let Connection::Oidc(oidc) = &mut public.connection {
        oidc.public = true;
    }
    let files = files(&moving(vec![
        ("wiki", app("Wiki", to_staff_and(3))),
        ("timer", public),
    ]));
    assert!(read(&files).iter().all(|file| file.secrets.is_empty()));
    let says = |app: &str| {
        let file = files.all.iter().find(|file| file.name == app).unwrap();
        file.text.contains("\"hallkeep app new-secret ")
    };
    assert!(says("app-wiki.toml") && !says("app-timer.toml"));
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
    let files = files(&moving);
    assert_eq!(opens(&files, "wiki"), addresses(&[1]));
    assert!(!texts_of(&files).contains("robin"));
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
    let files = files(&moving(vec![
        ("ledger", saml),
        ("lounge", link),
        ("nowhere", nowhere),
        ("rota", first),
        ("rota-2", second),
    ]));
    let without: Vec<_> = files.without.iter().map(|app| app.0.as_str()).collect();
    assert_eq!(without, ["ledger", "lounge", "nowhere", "rota-2"]);
    assert_eq!(wanted(&files).1.len(), 1);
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
        let files = files(&moving);
        let roles = read(&files).into_iter().map(|file| file.wanted.roles.len());
        assert_eq!(roles.sum::<usize>(), 0, "{title}");
        let (groups, apps) = wanted(&files);
        assert_eq!((groups.len(), apps.len()), (40, 2), "{title}");
        assert_eq!(opens(&files, "wiki"), addresses(&[3]), "{title}");
        assert_eq!(opens(&files, "rota"), addresses(&[1, 2, 3]), "{title}");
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
    let (groups, _) = wanted(&files(&moving));
    let admins = groups.iter().find(|group| group.name == "admins");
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
    let files = files(&moving);
    assert_eq!(wanted(&files).0.len(), 4);
    for app in ["a", "b", "c"] {
        assert_eq!(opens(&files, app).len(), 5000);
    }
    let made_for = |at: usize| files.all[at].text.contains("# Made for ");
    assert!(files.all[0].text.contains("# Made for a, b. "));
    // The one for an app by itself is with the app.
    assert!(!made_for(1) && !made_for(2) && made_for(3));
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
        moving
            .files("northwind", &said, moving.reached())
            .unwrap_err(),
        NoFile::GetsIn(vec![gets_in])
    );
    // An app that it was not asked about, and none at all.
    said.opens.remove(&wiki);
    for said in [said, Said::default()] {
        assert!(matches!(
            moving.files("northwind", &said, moving.reached()),
            Err(NoFile::GetsIn(_))
        ));
    }
}

/// Together they would be more than a plan reads.
#[test]
fn groups_take_as_many_files_as_they_need() {
    let everybody: BTreeSet<_> = (1..=9000).map(TheirPerson).collect();
    let mut moving = moving(vec![]);
    moving.people = (1..=9000)
        .map(|number| (TheirPerson(number), person(number)))
        .collect();
    for number in 2..12 {
        let group = Group {
            title: format!("Group {number}"),
            members: everybody.clone(),
        };
        moving
            .groups
            .insert(TheirGroup(Uuid::from_u128(number)), group);
    }
    let files = files(&moving);
    assert!(files.all.len() > 1);
    assert_eq!(files.all[1].name, "groups-2.toml");
    assert!(files.all.iter().all(|file| file.text.len() <= LONGEST));
    let (groups, _) = wanted(&files);
    let names: BTreeSet<_> = groups.iter().map(|group| &group.name).collect();
    assert_eq!((names.len(), groups.len()), (11, 11));
}

#[test]
fn a_file_that_no_plan_reads_is_not_written() {
    let access = Access::Made {
        who: (1..=50_000).map(TheirPerson).collect(),
        from: Frozen::AllBut,
    };
    let mut moving = moving(vec![("wiki", app("Wiki", access))]);
    moving.people = (1..=50_000)
        .map(|number| (TheirPerson(number), person(number)))
        .collect();
    let too_long = moving
        .files("northwind", &said(&moving), moving.reached())
        .unwrap_err();
    assert!(
        matches!(&too_long, NoFile::TooLong(name, bytes) if name == "app-wiki.toml" && *bytes > LONGEST),
        "{too_long:?}"
    );
}

#[test]
fn every_way_to_no_file_says_what_to_do() {
    for (no_file, code) in [
        (NoFile::GetsIn(Vec::new()), "authentik_gets_in"),
        (
            NoFile::SameName(vec!["admins".to_owned()]),
            "authentik_same_name",
        ),
        (
            NoFile::TooLong("groups.toml".to_owned(), 1),
            "authentik_file_too_long",
        ),
    ] {
        assert_eq!(no_file.code(), code);
        assert!(no_file.to_string().ends_with('.') && no_file.fix().ends_with('.'));
    }
}
