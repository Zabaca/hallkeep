use hallkeep_authentik::{
    App, Condition, Connection, Frozen, Group, KnownAs, Person, TheirGroup, Turns, seen,
};

use super::*;

fn person(number: i64) -> Person {
    Person {
        name: format!("Person {number}"),
        address: Some(format!("person{number}@example.com")),
        changes_address: number == 2,
        known_as: KnownAs {
            hashed: String::new(),
            number: TheirPerson(number),
            uuid: Default::default(),
            login: format!("person{number}"),
            address: String::new(),
            upn: None,
        },
    }
}

fn app(title: &str, who: &[i64]) -> App {
    let who = who.iter().map(|number| TheirPerson(*number));
    App {
        title: seen(title),
        launch_address: None,
        connection: Connection::None,
        known_by: None,
        access: if who.len() == 0 {
            Access::Nobody {
                because: vec![Condition::Ends],
                surely: BTreeSet::new(),
            }
        } else {
            Access::Made {
                who: who.collect(),
                from: Frozen::AllBut,
            }
        },
        let_past: Vec::new(),
    }
}

fn id(app: &str) -> TheirApp {
    TheirApp(app.to_owned())
}

fn left(about: About, called: &str, why: Why) -> Left {
    let called = seen(called);
    Left { about, called, why }
}

fn about_a_group() -> About {
    About::Group(TheirGroup(Default::default()))
}

fn new_name(here: &str) -> Why {
    Why::NewName {
        there: String::new(),
        here: here.to_owned(),
        taken_by: None,
    }
}

fn there(title: &str) -> Seen {
    let group = Group {
        title: seen(title),
        members: BTreeSet::new(),
    };
    let gate = Gate {
        flow: "staff-only".to_owned(),
        called: seen(title),
        turns_away: vec![Turns::Only("require_superuser".to_owned())],
        apps: vec![id("vault")],
        let_past: false,
    };
    let everybody: BTreeSet<_> = (1..4).map(TheirPerson).collect();
    let told = Told {
        otherwise: BTreeSet::from([TheirPerson(1)]),
        alike: vec![BTreeSet::from([TheirPerson(1), TheirPerson(3)])],
        login: Some(true),
    };
    Seen {
        moving: Moving {
            version: "2026.11.1".to_owned(),
            people: (1..4)
                .map(|number| (TheirPerson(number), person(number)))
                .collect(),
            disabled: BTreeMap::new(),
            groups: BTreeMap::from([(TheirGroup(Default::default()), group)]),
            apps: BTreeMap::from([
                (id("wiki"), app(title, &[1, 2, 3])),
                (id("vault"), app("Vault", &[])),
            ]),
            gates: vec![gate],
            left: vec![
                left(About::Person(TheirPerson(7)), "person7", Why::Disabled),
                left(About::Person(TheirPerson(8)), title, Why::Disabled),
                left(About::App(id("wiki")), title, Why::Link),
                left(about_a_group(), "Clinic", new_name("clinic")),
                left(about_a_group(), "Front desk", new_name("front-desk")),
                left(
                    About::Installation,
                    "robin@example.com",
                    Why::SameAddress(vec![TheirPerson(4), TheirPerson(5)]),
                ),
            ],
        },
        said: TheySay {
            opens: BTreeMap::from([(id("wiki"), everybody.clone()), (id("vault"), everybody)]),
        },
        told: BTreeMap::from([(id("wiki"), Some(told)), (id("vault"), None)]),
        steps: BTreeMap::from([
            (TheirPerson(1), BTreeSet::from([SecondStep::Passkey])),
            (TheirPerson(2), BTreeSet::from([SecondStep::Digits])),
            (TheirPerson(3), BTreeSet::new()),
        ]),
    }
}

#[test]
fn what_stops_the_move_comes_before_all_else() {
    let seen = there("Wiki");
    let report = report(&seen);
    let said = words(&seen, &report);
    println!("{said}");
    let at = |part: &str| said.find(part).unwrap_or_else(|| panic!("{part}\n{said}"));
    let order = [
        "3 people who come, 1 group and 2 apps. Nothing was changed there.",
        "Settle this in authentik first",
        "robin@example.com",
        "CAN OPEN IT THERE",
        "Flows that can turn people away",
        "look again with --let-past staff-only",
        "How people will sign in here",
        "What does not come, or comes and needs a look",
        "It is a link there.",
        "authentik fails when it is asked",
        "They are disabled there",
        "With --into FOLDER --organization NAME",
    ];
    let places = order.map(at);
    assert!(places.is_sorted(), "{places:?}\n{said}");
    for part in [
        "1 with a password, and nothing",
        "1 with a password and the digits",
        "1 by a letter",
        "1 of them can write another address",
        "It knows 1 person by an id that somebody's code makes",
        "It takes these for one person: person1, person3.",
        "(preferred_username)",
        // What is the same of several is said once.
        "person7, Wiki\n",
        "Clinic (here clinic), Front desk (here front-desk)\n",
    ] {
        at(part);
    }
    assert_eq!(report["to_settle"].as_array().unwrap().len(), 1);
    assert_eq!(report["people"]["by_letter"], 1);
    let vault = &report["apps"][0];
    assert_eq!(
        (&vault["app"], &vault["for_nobody"]),
        (&json!("vault"), &json!(true))
    );
    assert_eq!(
        (&vault["open_there"], &vault["open_here"]),
        (&json!(3), &json!(0))
    );
}

#[test]
fn a_name_from_there_adds_no_line_and_moves_no_cursor() {
    let plain = there("Wiki");
    let lines = words(&plain, &report(&plain)).lines().count();
    for title in ["\u{1b}[2J\u{1b}[31m", "a\nb\n\n  c", "\u{202e}ikiw", ""] {
        let seen = there(title);
        let said = words(&seen, &report(&seen));
        assert_eq!(said.lines().count(), lines, "{title:?}\n{said}");
        assert!(!said.contains(['\u{1b}', '\u{202e}']), "{said}");
    }
}

#[test]
fn files_go_into_a_new_folder_that_only_its_owner_can_open() {
    let folder = tempfile::tempdir().unwrap();
    let into = folder.path().join("from-authentik");
    let files = [("groups.toml", "a"), ("app-wiki.toml", "b")];
    write_all(&into, files.into_iter()).unwrap();
    assert_eq!(
        std::fs::read_to_string(into.join("app-wiki.toml")).unwrap(),
        "b"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&into).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    let again = write_all(&into, [("groups.toml", "c")].into_iter()).unwrap_err();
    assert_eq!(again.exit, Exit::Refused);
    assert_eq!(
        std::fs::read_to_string(into.join("groups.toml")).unwrap(),
        "a"
    );
}
