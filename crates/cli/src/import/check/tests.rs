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
        changes_login: false,
        locked: false,
        password_set_at: None,
        changes_name: false,
        made_at: std::time::SystemTime::UNIX_EPOCH.into(),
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
        log_kept: "days=365".to_owned(),
        writes_attributes: false,
        writes_upn: false,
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
        known: BTreeMap::new(),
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
    // One that is only a link knows nobody, so nothing is said of ids.
    assert!(!said.contains("somebody new") && !said.contains("again"));
    assert_eq!(answer["notes"], json!([]));
}

/// It has to be known before an app is moved, and is not said when all of them are known again.
#[test]
fn whom_an_app_takes_for_somebody_new_is_named() {
    let mut there = there();
    let host = "wiki.example.com".to_owned();
    there.0.apps.get_mut(&wiki()).unwrap().connection = Connection::FrontCheck { host };
    let kept_for = |known: &[i64]| {
        let mut here = here(&[1, 2, 3, 4], &[1, 2]);
        here.known.insert("wiki".to_owned(), addresses(known));
        let answer = answer(&there, &here);
        // Who can open it is the same in both all the while, but nobody held the ids against those of today.
        assert_eq!(answer["same"], false);
        let said = words(&answer);
        assert!(!said.contains("There is no difference") && !said.contains("again"));
        assert!(said.contains("No difference was found, but not all could be compared"));
        assert!(said.contains("Whether an id that is kept is still the one that authentik tells"));
        let known = answer["apps"][0]["ids_kept"].as_u64().unwrap();
        (
            known,
            names(&answer, "/apps/0/new_to_it"),
            words(&answer),
            answer,
        )
    };
    let (known, new, said, answer) = kept_for(&[1]);
    assert_eq!((known, &*new), (1, &["person2@example.com".to_owned()][..]));
    assert!(said.contains(
        "Of 1 of them an id is kept. These would start from nothing in it: person2@example.com"
    ));
    assert!(said.contains("hallkeep import authentik people"), "{said}");
    assert_eq!(answer["notes"][0]["code"], "ids_are_not_kept");
    let (known, new, said, answer) = kept_for(&[1, 2]);
    assert_eq!((known, new.len()), (2, 0));
    assert!(said.contains("An id is kept of all of them.") && !said.contains("somebody new"));
    assert_eq!(answer["notes"], json!([]));
    // One that is not here yet has no ids either.
    let mut here = here(&[1, 2, 3, 4], &[]);
    here.apps.clear();
    let answer = self::answer(&there, &here);
    assert_eq!(answer["notes"][0]["code"], "ids_are_not_kept");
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

/// Nobody can find these here by their address, so "no difference" would be a guess.
#[test]
fn whoever_cannot_be_compared_is_no_proof_that_there_is_no_difference() {
    // Who can open the app there has no address.
    let mut nobody = there();
    let second = nobody.0.people.get_mut(&TheirPerson(2)).unwrap();
    second.address = None;
    second.known_as.login = "nobody2".to_owned();
    let mut ours = here(&[1, 3, 4], &[1]);
    let first = answer(&nobody, &ours);
    let expected = json!([{ "called": "nobody2", "why": "no_address_there" }]);
    assert_eq!(first["same"], false);
    assert_eq!(first["not_compared"], expected);
    assert_eq!(first["apps"][0]["not_compared"], expected);
    let said = words(&first);
    assert!(said.contains("so nobody can say who they are here: nobody2"));
    assert!(said.contains("No difference was found, but not all could be compared"));
    // The same when one app was asked for.
    let (moving, says) = &nobody;
    let one = compared(moving, &moving.app_names(), says, &ours, false);
    assert_eq!(one["same"], false);
    assert!(!words(&one).contains("There is no difference."));
    // With a real difference beside it, it is not said that there is none.
    ours.apps.insert("wiki".to_owned(), addresses(&[1, 3]));
    assert!(!words(&answer(&nobody, &ours)).contains("No difference was found"));

    // Several there have one address.
    let mut several = there();
    several.0.left.push(Left {
        about: About::Installation,
        called: "person2@example.com".to_owned(),
        why: Why::SameAddress(vec![TheirPerson(2), TheirPerson(3)]),
    });
    let several = answer(&several, &here(&[1, 2, 3, 4], &[1, 2]));
    assert_eq!(several["same"], false);
    assert_eq!(
        several["apps"][0]["not_compared"],
        json!([{ "called": "person2", "why": "several_there_have_the_address" }])
    );

    // Two members here have one address, and by it nobody can see which of them can open the app.
    let mut twice = here(&[1, 2, 3, 4], &[1, 2]);
    let address = "person2@example.com".to_owned();
    twice.people.insert("another id".to_owned(), address);
    let twice = answer(&there(), &twice);
    let expected =
        json!([{ "called": "person2@example.com", "why": "several_here_have_the_address" }]);
    assert_eq!(twice["same"], false);
    assert_eq!(twice["apps"][0]["not_compared"], expected);
    assert_eq!(twice["not_compared"], expected);
}

/// People can write their own address there, and whoever moves copies what stands here.
#[test]
fn an_address_that_a_shell_could_read_in_another_way_is_in_no_command() {
    let evil = |number: i64| format!("'$(id)'{number}@example.com");
    let (mut moving, says) = there();
    moving.people.get_mut(&TheirPerson(1)).unwrap().address = Some(evil(1));
    moving.disabled = BTreeMap::from([(TheirPerson(5), evil(5))]);
    let there = (moving, says);
    let is_left_out = |ours: &Here, command: &str, number: i64| {
        let said = words(&answer(&there, ours));
        let line = said.lines().find(|line| line.contains(command));
        let line = line.unwrap_or_else(|| panic!("{command}\n{said}"));
        assert!(line.contains("ADDRESS"), "{line}");
        assert!(!line.contains(&evil(number)), "{line}");
        assert!(said.contains(&evil(number)), "{said}");
    };
    let mut ours = here(&[2, 3, 4], &[2]);
    is_left_out(&ours, "hallkeep person invite", 1);
    ours.people.insert("1".to_owned(), evil(1));
    ours.people.insert("5".to_owned(), evil(5));
    is_left_out(&ours, "hallkeep person end", 5);
    is_left_out(&ours, "hallkeep explain --person", 1);
    is_left_out(&ours, "hallkeep group add-member clinic --person", 1);
    ours.groups[0].members.insert(evil(5));
    is_left_out(&ours, "hallkeep group remove-member clinic --person", 5);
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
    let said = words(&answer);
    assert!(said.contains("does not count this: the flow staff-only"));
    assert_eq!(answer["same"], false);
    assert!(said.contains("No difference was found, but not all could be compared"));
}
