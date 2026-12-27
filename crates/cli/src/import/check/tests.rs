use hallkeep_authentik::{
    About, App, Condition, Connection, Group, KnownAs, Left, Person, TheirGroup,
};

use super::*;

fn set<T: Ord, const N: usize>(all: [T; N]) -> BTreeSet<T> {
    BTreeSet::from(all)
}

fn addresses(numbers: &[i64]) -> BTreeSet<String> {
    let address = |number: &i64| format!("person{number}@example.com");
    numbers.iter().map(address).collect()
}

fn person(number: i64) -> Person {
    Person {
        name: format!("Person {number}"),
        address: Some(format!("Person{number}@example.com")),
        changes_address: false,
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

fn wiki() -> TheirApp {
    TheirApp("wiki".to_owned())
}

fn app(title: &str) -> App {
    App {
        title: title.to_owned(),
        launch_address: None,
        connection: Connection::None,
        known_by: None,
        access: Access::To(BTreeSet::new()),
        let_past: Vec::new(),
    }
}

/// 1 to 4 come, and 5 is disabled. 1 and 2 are in the clinic, which has the wiki.
fn there() -> (Moving, TheySay) {
    let clinic = Group {
        title: "Clinic".to_owned(),
        members: set([TheirPerson(1), TheirPerson(2)]),
    };
    let moving = Moving {
        version: "2026.11.1".to_owned(),
        people: (1..5)
            .map(|number| (TheirPerson(number), person(number)))
            .collect(),
        disabled: BTreeMap::from([(TheirPerson(5), "person5@example.com".to_owned())]),
        groups: BTreeMap::from([(TheirGroup(Default::default()), clinic)]),
        apps: BTreeMap::from([(wiki(), app("Wiki"))]),
        gates: Vec::new(),
        left: Vec::new(),
    };
    let said = TheySay {
        opens: BTreeMap::from([(wiki(), set([TheirPerson(1), TheirPerson(2)]))]),
    };
    (moving, said)
}

/// The same people, the same group and the same app.
fn here(people: &[i64], opens: &[i64]) -> Here {
    let people = addresses(people);
    let clinic = GroupHere {
        name: "clinic".to_owned(),
        external_id: "00000000-0000-0000-0000-000000000000".to_owned(),
        members: people.intersection(&addresses(&[1, 2])).cloned().collect(),
    };
    Here {
        people: people
            .into_iter()
            .map(|one| (format!("id of {one}"), one))
            .collect(),
        groups: vec![clinic],
        apps: BTreeMap::from([("wiki".to_owned(), addresses(opens))]),
    }
}

fn answer(there: &(Moving, TheySay), here: &Here) -> Value {
    let (moving, said) = there;
    let answer = compared(moving, &moving.app_names(), said, here, true);
    println!("{}\n", words(&answer));
    answer
}

#[test]
fn what_is_the_same_is_said_to_be() {
    let answer = answer(&there(), &here(&[1, 2, 3, 4], &[1, 2]));
    assert_eq!(answer["same"], true, "{answer:#}");
    let said = words(&answer);
    assert!(said.contains("wiki: 2 people can open it in both."));
    assert!(said.contains("There is no difference."));
    // It has to be known before the first app is moved.
    assert!(said.contains("for somebody new"));
}

/// The one thing that must never be, with why, and never lost among the rest.
#[test]
fn whoever_gets_in_here_and_not_there_is_named_with_the_reason() {
    let mut there = there();
    let shared = Left {
        about: About::Installation,
        called: "Person4@example.com".to_owned(),
        why: Why::SameAddress(vec![TheirPerson(4), TheirPerson(9)]),
    };
    there.0.left.push(shared);
    let answer = answer(&there, &here(&[1, 2, 3, 4, 5, 6], &[1, 2, 3, 4, 5, 6]));
    assert_eq!(answer["same"], false);
    let whys: Vec<_> = items(&answer, "/apps/0/only_here")
        .iter()
        .map(|one| (text(one, "/address"), text(one, "/why")))
        .collect();
    let expected = [
        (3, "not_open_there"),
        (4, "several_have_the_address"),
        (5, "disabled_there"),
        (6, "unknown_there"),
    ];
    let expected = expected.map(|(n, why)| (format!("person{n}@example.com"), why.to_owned()));
    assert_eq!(whys, expected);
    assert_eq!(names(&answer, "/disabled_there"), ["person5@example.com"]);
    assert_eq!(names(&answer, "/unknown_there"), ["person6@example.com"]);
    let said = words(&answer);
    for part in [
        "hallkeep person end person5@example.com",
        "Here, and disabled there: person5@example.com",
        "Here, and authentik says no to them: person3@example.com",
        "hallkeep access who wiki --opens true",
    ] {
        assert!(said.contains(part), "{part}\n{said}");
    }
    let first = said.find("Disabled there").unwrap();
    assert!(first < said.find("wiki: ").unwrap());
    assert!(said.contains("whom that authentik does not know"));
}

#[test]
fn whoever_loses_it_or_is_not_here_yet_is_named_with_the_command() {
    let answer = answer(&there(), &here(&[2, 3], &[]));
    assert_eq!(answer["same"], false);
    let app = &answer["apps"][0];
    assert_eq!(names(app, "/only_there"), ["person2@example.com"]);
    assert_eq!(names(app, "/not_members_yet"), ["person1@example.com"]);
    let not_yet = names(&answer, "/not_members_yet");
    assert_eq!(not_yet, ["person1@example.com", "person4@example.com"]);
    let said = words(&answer);
    for part in [
        "hallkeep explain --person person2@example.com --app wiki",
        "hallkeep person invite person1@example.com",
        "2 people are there and not members here yet",
    ] {
        assert!(said.contains(part), "{part}\n{said}");
    }
}

/// By the id that the files set, whatever they are called by now. Whoever is not here yet is no difference
/// of a group.
#[test]
fn groups_are_held_against_each_other_by_their_external_id() {
    let there = there();
    let mut ours = here(&[1, 3, 4], &[1]);
    ours.groups[0].name = "surgery".to_owned();
    ours.groups[0].members = addresses(&[3]);
    let first = answer(&there, &ours);
    assert_eq!(
        names(&first, "/groups/0/only_here"),
        ["person3@example.com"]
    );
    assert_eq!(
        names(&first, "/groups/0/only_there"),
        ["person1@example.com"]
    );
    let said = words(&first);
    assert!(said.contains("hallkeep group add-member surgery --person person1@example.com"));
    assert!(said.contains("hallkeep group remove-member surgery --person person3@example.com"));
    ours.groups[0].external_id.clear();
    let answer = answer(&there, &ours);
    assert!(words(&answer).contains("Groups that are not here: Clinic."));
}

#[test]
fn an_app_that_is_not_here_is_a_difference() {
    let mut ours = here(&[1, 2, 3, 4], &[]);
    ours.apps.clear();
    let answer = answer(&there(), &ours);
    assert_eq!(answer["same"], false);
    assert!(words(&answer).contains("Not here yet, or under another short name: wiki."));
}

/// authentik says yes to everybody of whom its flow turns some away.
#[test]
fn what_authentiks_answer_leaves_out_is_said() {
    let mut there = there();
    let conditions = vec![
        Condition::Ends,
        Condition::Flow {
            flow: "staff-only".to_owned(),
        },
    ];
    there.0.apps.get_mut(&wiki()).unwrap().access = Access::Nobody {
        because: conditions,
        surely: BTreeSet::new(),
    };
    let answer = answer(&there, &here(&[1, 2, 3, 4], &[1, 2]));
    assert_eq!(
        names(&answer, "/apps/0/not_counted"),
        ["the flow staff-only can turn people away on their way to it"]
    );
    assert!(words(&answer).contains("does not count this: the flow staff-only"));
}
