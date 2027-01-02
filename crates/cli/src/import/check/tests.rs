use hallkeep_authentik::{
    About, App, Condition, Connection, Group, KnownAs, Left, Oidc as TheirOidc, Person, TheirGroup,
};

use super::*;

fn set<T: Ord, const N: usize>(all: [T; N]) -> BTreeSet<T> {
    BTreeSet::from(all)
}

fn addresses(numbers: &[i64]) -> BTreeSet<String> {
    let address = |number: &i64| format!("person{number}@example.com");
    numbers.iter().map(address).collect()
}

/// Their ids here.
fn ids(numbers: &[i64]) -> BTreeSet<String> {
    let addresses = addresses(numbers).into_iter();
    addresses.map(|one| format!("id of {one}")).collect()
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
        title: "clinic".to_owned(),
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
        apps: BTreeMap::from([("wiki".to_owned(), ids(opens))]),
        others: BTreeMap::new(),
        by: BTreeMap::new(),
    }
}

fn by_oidc() -> Connection {
    Connection::Oidc(TheirOidc {
        number: 1,
        client_id: "wiki".to_owned(),
        public: false,
        redirect_addresses: Vec::new(),
        logout_addresses: Vec::new(),
        tell_sign_out_address: None,
        offline_access: false,
        told_in_id_token: true,
    })
}

/// The app is a mere link there, so nobody is asked whom it knows.
fn a_link() -> Again {
    BTreeMap::from([(wiki(), Err(None))])
}

fn answer(there: &(Moving, TheySay), here: &Here) -> Value {
    asked(there, here, &a_link()).0
}

#[test]
fn what_is_the_same_is_said_to_be() {
    let answer = answer(&there(), &here(&[1, 2, 3, 4], &[1, 2]));
    assert_eq!(answer["same"], true, "{answer:#}");
    let said = words(&answer);
    assert!(said.contains("wiki: 2 people can open it in both."));
    assert!(said.contains("There is no difference."));
    // One that is only a link knows nobody, so nothing is said of ids, and no yes either.
    assert!(!said.contains("somebody else") && !said.contains("can be switched:"));
    assert_eq!(answer["apps"][0]["switch"], "not_known");
    assert_eq!(answer["notes"], json!([]));
}

/// Everybody whom Hallkeep was asked about, by their number, each with what it answered.
fn known(who: &[(i64, &str)]) -> Again {
    let known = who.iter().map(|(number, is)| {
        let id = format!("id of person{number}@example.com");
        (id, (*is).to_owned())
    });
    let known = Known {
        people: known.collect(),
        ..Known::default()
    };
    BTreeMap::from([(wiki(), Ok(known))])
}

fn asked(there: &(Moving, TheySay), here: &Here, again: &Again) -> (Value, String) {
    let (moving, said) = there;
    let answer = compared(moving, &moving.app_names(), said, here, again, &[], true);
    let words = words(&answer);
    println!("{words}\n");
    (answer, words)
}

/// Refusal: whatever makes the app take somebody for somebody else, the answer is no, with whom and what to do.
#[test]
fn an_app_is_switched_only_when_it_knows_everybody_again() {
    let (there, ours) = (there(), here(&[1, 2, 3, 4], &[1, 2]));
    let (answer, said) = asked(&there, &ours, &known(&[(1, "same"), (2, "same")]));
    let app = &answer["apps"][0];
    assert_eq!(
        (&app["switch"], &app["known_again"]),
        (&json!("yes"), &json!(2))
    );
    assert_eq!(
        (&answer["same"], &answer["notes"]),
        (&json!(true), &json!([]))
    );
    assert!(said.contains("it can be switched: of all 2 people looked at"));
    assert!(!said.contains("Not looked at"), "{said}");

    for (is, at, told, fix) in [
        (
            "none_kept",
            "/none_kept",
            "of whom it can be put right",
            "which says of whom it can be put right",
        ),
        (
            "another",
            "/another",
            "Another id or sign-in name is kept",
            "makes a new page",
        ),
        (
            "somebody_else",
            "/somebody_else",
            "as somebody else than has their address there",
            "on their page in the console",
        ),
        (
            "named_otherwise",
            "/named_otherwise",
            "A mapping in authentik tells",
            "A new page does not put this right",
        ),
        (
            "told_already",
            "/told_already",
            "stays for as long as the app does",
            "hallkeep app remove wiki --for-good",
        ),
        (
            "told_another_name",
            "/told_another_name",
            "to add the app anew does not change it",
            "Give them that name again there",
        ),
    ] {
        let (answer, said) = asked(&there, &ours, &known(&[(1, "same"), (2, is)]));
        let app = &answer["apps"][0];
        assert_eq!(
            (&app["switch"], &app["known_again"]),
            (&json!("no"), &json!(1))
        );
        assert_eq!(names(app, at), ["person2@example.com"]);
        assert_eq!(answer["same"], false);
        for part in ["Do not switch this app.", told, fix, "person2@example.com"] {
            assert!(said.contains(part), "{part}: {said}");
        }
        for untrue in ["can be switched", "No difference", "There is no difference"] {
            assert!(!said.contains(untrue), "{untrue}: {said}");
        }
        // Nobody is sent to add an app anew for a name, which stays all the same.
        assert_eq!(said.contains("--for-good"), is == "told_already", "{said}");
        // Only of whom an id can still be kept it is said how.
        assert_eq!(lacks_ids(&answer), is == "none_kept");
    }
    // With nobody who can open it here, such as while it is turned off, there is no yes.
    let nobody = here(&[1, 2, 3, 4], &[]);
    let (answer, said) = asked(&there, &nobody, &known(&[(1, "same"), (2, "same")]));
    assert_eq!(answer["apps"][0]["switch"], "not_known");
    assert!(
        said.contains("Nobody was looked at who can open it in both."),
        "{said}"
    );
    // What this command does not know is no yes either.
    let (answer, _) = asked(&there, &ours, &known(&[(1, "same"), (2, "perhaps")]));
    assert_eq!(answer["apps"][0]["switch"], "no");
}

/// Refusal: ids that are the same are no plain yes for an app that needs more than three settings. It is named, and the
/// yes comes once somebody has noted it.
#[test]
fn what_an_app_needs_beside_its_settings_is_noted_before_the_yes() {
    let (mut there, ours) = (there(), here(&[1, 2, 3, 4], &[1, 2]));
    let same = known(&[(1, "same"), (2, "same")]);
    let mut is = |app: &str, group: &str, noted: &[Noted]| {
        let theirs = there.0.apps.get_mut(&wiki()).unwrap();
        theirs.title = app.to_owned();
        theirs.connection = by_oidc();
        there.0.groups.values_mut().next().unwrap().title = group.to_owned();
        let (moving, said) = &there;
        let named = BTreeMap::from([(wiki(), "wiki".to_owned())]);
        let answer = compared(moving, &named, said, &ours, &same, noted, true);
        let words = words(&answer);
        println!("{words}\n");
        assert_eq!(
            answer["same"] == true,
            words.contains("There is no difference.")
        );
        (text(&answer, "/apps/0/switch"), words)
    };
    let (groups, both) = ([Noted::Groups], [Noted::Groups, Noted::Accounts]);
    for (app, group, noted, switch, says) in [
        ("Wiki", "clinic", &[][..], "yes", "There is no difference."),
        (
            "Wiki",
            "Clinic Admins",
            &[],
            "needs_more",
            "Clinic Admins (here clinic)",
        ),
        (
            "Grafana",
            "Clinic Admins",
            &[],
            "needs_more",
            "In Grafana: An expression in role_attribute_path",
        ),
        (
            "Grafana",
            "Clinic Admins",
            &groups,
            "yes",
            "You noted this for the day of the switch",
        ),
        // It reads no groups.
        ("Immich", "Clinic Admins", &[], "yes", "can be switched"),
        (
            "Home Assistant",
            "clinic",
            &[],
            "needs_more",
            "its own file of accounts",
        ),
        (
            "Home Assistant",
            "Clinic Admins",
            &groups,
            "needs_more",
            "check again with --noted groups --noted accounts",
        ),
        (
            "Home Assistant",
            "Clinic Admins",
            &both,
            "yes",
            "You noted this for the day of the switch",
        ),
        (
            "Vaultwarden",
            "Clinic Admins",
            &[],
            "needs_more",
            "its own link to the login before",
        ),
    ] {
        let (is, said) = is(app, group, noted);
        assert_eq!(is, switch, "{app}, {group}: {said}");
        assert!(said.contains(says), "{says}: {said}");
        assert_eq!(
            said.contains("Do not switch this app"),
            switch != "yes",
            "{said}"
        );
    }
}

/// Refusal: whoever would lose or gain rights in an app by a group is named before the yes, also when one app is asked
/// about, and noting another thing does not lead past them.
#[test]
fn whoever_is_in_a_group_on_one_side_alone_holds_up_the_yes() {
    let (one, two, three) = (&[1][..], &[1, 2][..], &[1, 2, 3][..]);
    let same = known(&[(1, "same"), (2, "same")]);
    // Who is in it there and here, what is said, and by which command it is put right.
    for (theirs, ours, said_of, fix) in [
        (
            two,
            one,
            "in Clinic there, and not in clinic here: person2@example.com",
            "group add-member clinic --person person2@example.com",
        ),
        (
            one,
            two,
            "in clinic here, and not in Clinic there: person2@example.com",
            "group remove-member clinic --person person2@example.com",
        ),
        // They cannot open the app.
        (two, three, "", ""),
        (two, two, "", ""),
    ] {
        for (title, all, noted) in [
            ("Wiki", false, &[Noted::Groups][..]),
            ("Wiki", true, &[Noted::Groups]),
            ("Wiki", false, &[Noted::Groups, Noted::Members]),
            // It reads no groups.
            ("Immich", false, &[]),
        ] {
            let (mut there, mut here) = (there(), here(&[1, 2, 3, 4], two));
            there.0.apps.get_mut(&wiki()).unwrap().title = title.to_owned();
            there.0.apps.get_mut(&wiki()).unwrap().connection = by_oidc();
            let clinic = there.0.groups.values_mut().next().unwrap();
            clinic.title = "Clinic".to_owned();
            clinic.members = theirs.iter().map(|one| TheirPerson(*one)).collect();
            here.groups[0].members = addresses(ours);
            let named = BTreeMap::from([(wiki(), "wiki".to_owned())]);
            let answer = compared(&there.0, &named, &there.1, &here, &same, noted, all);
            let said = words(&answer);
            println!("{said}\n");
            let differs = !fix.is_empty() && title == "Wiki";
            let is_yes = !differs || noted.contains(&Noted::Members);
            let switch = if is_yes { "yes" } else { "needs_more" };
            assert_eq!(text(&answer, "/apps/0/switch"), switch, "{said}");
            assert_eq!(
                said.contains("There is no difference."),
                title == "Immich",
                "{said}"
            );
            if differs {
                for part in [
                    said_of,
                    fix,
                    "Only if it is meant to be so, give --noted members",
                ] {
                    assert!(said.contains(part), "{part}: {said}");
                }
            }
            assert_eq!(said.contains("Do not switch this app"), !is_yes, "{said}");
            // Nobody is told to type what leads past them.
            assert!(!said.contains("check again with --noted groups --noted members"));
        }
    }
}

/// An app that somebody gave a name of its own there is known by no template, and may need more all the same.
#[test]
fn an_app_with_a_name_of_its_own_is_not_said_to_need_nothing_more() {
    let same = known(&[(1, "same"), (2, "same")]);
    for (title, is_known) in [("Home", false), ("Grafana", true)] {
        for noted in [&[][..], &[Noted::Groups]] {
            let mut there = there();
            let theirs = there.0.apps.get_mut(&wiki()).unwrap();
            (theirs.title, theirs.connection) = (title.to_owned(), by_oidc());
            there.0.groups.values_mut().next().unwrap().title = "Admins".to_owned();
            let named = BTreeMap::from([(wiki(), "wiki".to_owned())]);
            let ours = here(&[1, 2, 3, 4], &[1, 2]);
            let said = words(&compared(
                &there.0, &named, &there.1, &ours, &same, noted, false,
            ));
            let leads = said.contains("What each app needs");
            assert_eq!(leads, !is_known, "{said}");
        }
    }
}

/// Until when no id is kept is said beside those who lack one, and nowhere else.
#[test]
fn an_app_that_was_open_to_others_has_a_time_before_which_none_is_kept() {
    let (there, ours) = (there(), here(&[1, 2, 3, 4], &[1, 2]));
    let until = json!("2027-01-11T09:30:00Z");
    let words =
        "None is kept before 2027-01-11 09:30 UTC: the app was open to another organization";
    for (is, is_said) in [
        ("none_kept", true),
        ("told_already", false),
        ("same", false),
    ] {
        let mut again = known(&[(1, "same"), (2, is)]);
        let known = again.get_mut(&wiki()).unwrap().as_mut().unwrap();
        known.no_ids_until = until.clone();
        let (answer, said) = asked(&there, &ours, &again);
        assert_eq!(answer["apps"][0]["no_ids_until"], until);
        assert_eq!(said.contains(words), is_said, "{is}: {said}");
    }
    let (_, said) = asked(&there, &ours, &known(&[(1, "same"), (2, "none_kept")]));
    assert!(!said.contains("None is kept before"), "{said}");
}

/// Refusal: a yes is never about somebody whom nobody looked at. They are counted, and named.
#[test]
fn a_yes_says_of_how_many_it_is_not() {
    let mut there = there();
    let opens = there.1.opens.get_mut(&wiki()).unwrap();
    // 3 has no address there, 4 is no member here, and 6 was never there. 7 and 8 have one address here.
    opens.extend([TheirPerson(3), TheirPerson(4)]);
    let third = there.0.people.get_mut(&TheirPerson(3)).unwrap();
    third.address = None;
    third.known_as.login = "nobody3".to_owned();
    let mut ours = here(&[1, 2, 6], &[1, 2, 6]);
    for id in ["7", "8"] {
        let address = "both@example.com".to_owned();
        ours.people.insert(id.to_owned(), address);
        ours.apps.get_mut("wiki").unwrap().insert(id.to_owned());
    }
    ours.others.insert("wiki".to_owned(), 2);
    let (answer, said) = asked(&there, &ours, &known(&[(1, "same"), (2, "same")]));
    let app = &answer["apps"][0];
    assert_eq!(
        (&app["switch"], &answer["same"]),
        (&json!("yes"), &json!(false))
    );
    let mut who = names(app, "/not_looked_at");
    who.sort();
    let both = "both@example.com";
    assert_eq!(
        who,
        [
            both,
            both,
            "nobody3",
            "person4@example.com",
            "person6@example.com"
        ]
    );
    assert!(
        said.contains("Not looked at, so this says nothing of 5 others"),
        "{said}"
    );
    assert!(
        said.contains("open to other organizations too (2)")
            && said.contains("Ask those organizations, or look in the app"),
        "{said}"
    );

    // Whoever is left out by the answer is not in the yes, and with nobody in it there is none.
    let (answer, _) = asked(&there, &ours, &known(&[(1, "same")]));
    let who = names(&answer["apps"][0], "/not_looked_at");
    assert!(who.contains(&"person2@example.com".to_owned()), "{who:?}");
    let (answer, said) = asked(&there, &ours, &known(&[]));
    assert_eq!(answer["apps"][0]["switch"], "not_known");
    assert!(
        said.contains("Nobody was looked at who can open it in both."),
        "{said}"
    );
}

/// Refusal: whoever can open the app here, and may be known to it from there, holds it up when nobody can compare them.
/// Whoever only joined here does not.
#[test]
fn whoever_may_be_known_to_it_and_is_not_found_there_is_no_yes() {
    let there = there();
    // 1 is as they were, 3 and 5 have an address there, and 6 and 7 have none that is known there.
    let ours = here(&[1, 3, 5, 6, 7], &[1, 3, 5, 6, 7]);
    let answers = [
        (1, "same"),
        (3, "only_here"),
        (5, "only_here"),
        (6, "from_there"),
        (7, "only_here"),
    ];
    let mut again = known(&answers);
    let all = again.remove(&wiki()).unwrap().unwrap().people;
    let mut all = judged(all, &There::of(&there.0), &ours);
    let is = |all: &BTreeMap<_, _>| {
        let known = Known {
            people: all.clone(),
            ..Known::default()
        };
        asked(&there, &ours, &BTreeMap::from([(wiki(), Ok(known))]))
    };
    let (answer, said) = is(&all);
    let app = &answer["apps"][0];
    assert_eq!(app["switch"], "not_known");
    assert_eq!(app["not_known_why"]["code"], "not_all_were_found");
    let expected = [3, 5, 6].map(|number| format!("person{number}@example.com"));
    assert_eq!(names(app, "/not_found_there"), expected);
    assert!(names(app, "/not_looked_at").contains(&"person7@example.com".to_owned()));
    for part in [
        "Do not switch this app yet.",
        &expected[2],
        "End whoever left",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("can be switched"), "{said}");
    // Beside somebody of whom it is surely wrong both are said.
    all.insert("id of person1@example.com".to_owned(), "another".to_owned());
    let (answer, said) = is(&all);
    assert_eq!(answer["apps"][0]["switch"], "no");
    for part in ["Another id or sign-in name is kept", &expected[0]] {
        assert!(said.contains(part), "{part}: {said}");
    }
    // The one who joined here holds up nothing.
    all.retain(|_, is| is != NOT_FOUND);
    all.insert("id of person1@example.com".to_owned(), "same".to_owned());
    assert_eq!(is(&all).0["apps"][0]["switch"], "yes");
}

/// Refusal: where nobody can be asked there is no yes.
#[test]
fn an_app_of_which_nobody_can_say_it_is_not_said_to_be_ready() {
    let (there, ours) = (there(), here(&[1, 2, 3, 4], &[1, 2]));
    for (why, code) in [
        (Some(WhyNoIds::Saml), "uses_saml"),
        (Some(WhyNoIds::Proxy), "behind_a_proxy"),
        (Some(WhyNoIds::Fails), "authentik_fails"),
        (None, "not_connected"),
    ] {
        let again = BTreeMap::from([(wiki(), Err(why))]);
        let (answer, said) = asked(&there, &ours, &again);
        let app = &answer["apps"][0];
        assert_eq!(app["switch"], "not_known");
        assert_eq!(app["not_known_why"]["code"], code);
        assert!(!may_be_switched(app));
        assert_eq!(names(app, "/not_looked_at").len(), 2);
        assert!(
            said.contains("Whether it can be switched is not known"),
            "{said}"
        );
        // A mere link knows nobody.
        assert_eq!(answer["same"], why.is_none());
    }
    // One that is not here yet cannot be switched at all.
    let mut nothing = ours;
    nothing.apps.clear();
    let (answer, _) = asked(&there, &nothing, &BTreeMap::new());
    assert_eq!(answer["apps"][0]["switch"], "no");
    assert_eq!(answer["notes"][0]["code"], "ids_are_not_kept");
}

/// Only whoever can be told apart in both is asked about, and with the sign-in name wherever the app may be told it.
#[test]
fn what_is_asked_of_somebody_is_what_the_app_is_told_there() {
    let (mut moving, _) = there();
    moving.people.get_mut(&TheirPerson(3)).unwrap().address = None;
    let mut ours = here(&[1, 2, 3], &[1, 2]);
    let twice = "person2@example.com".to_owned();
    ours.people.insert("another".to_owned(), twice);
    for (login, sent) in [(Some(false), false), (Some(true), true), (None, true)] {
        let ids = (1..5).map(|number| (TheirPerson(number), format!("hash-{number}")));
        let told = Told {
            login,
            ids: ids.collect(),
            ..Told::default()
        };
        let mut one = json!({ "person": "id of person1@example.com", "id": "hash-1",
            "person_there": "00000000-0000-0000-0000-000000000000" });
        if sent {
            one["sign_in_name"] = json!("person1");
        }
        let (asked, named_otherwise) = told_there(&moving, &told, &There::of(&moving), &ours);
        assert_eq!(asked, [one], "{login:?}");
        assert!(named_otherwise.is_empty());
    }
    // Refusal: a sign-in name that a mapping there makes is held against nobody's own, and is no yes.
    let mut told = Told {
        login: Some(true),
        ids: BTreeMap::from([(TheirPerson(1), "hash-1".to_owned())]),
        names: BTreeMap::from([(TheirPerson(1), "person1".to_owned())]),
        ..Told::default()
    };
    let is_same = told_there(&moving, &told, &There::of(&moving), &ours);
    assert_eq!((is_same.0.len(), is_same.1.len()), (1, 0));
    let mapped = "person1@example.com".to_owned();
    told.names.insert(TheirPerson(1), mapped.clone());
    let (asked, named_otherwise) = told_there(&moving, &told, &There::of(&moving), &ours);
    assert_eq!(asked, Vec::<Value>::new());
    assert_eq!(named_otherwise, BTreeSet::from([format!("id of {mapped}")]));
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
    assert!(words(&answer).contains("Groups that are not here: clinic."));
}

#[test]
fn an_app_that_is_not_here_is_a_difference() {
    let mut ours = here(&[1, 2, 3, 4], &[]);
    ours.apps.clear();
    let answer = answer(&there(), &ours);
    assert_eq!(answer["same"], false);
    assert!(words(&answer).contains("Not here yet, or under another short name: wiki."));
}

/// Each of these alone keeps the two from being called the same, and nothing else is different beside it.
#[test]
fn one_difference_alone_is_a_difference() {
    // At an app, when that one alone was asked for, so that nothing is said of the installation as a whole.
    let one_app = |there: &(Moving, TheySay), here: &Here| {
        let (moving, said) = there;
        let names = moving.app_names();
        compared(moving, &names, said, here, &a_link(), &[], false)
    };
    let all = &[1, 2, 3, 4];
    assert_eq!(one_app(&there(), &here(all, &[1, 2]))["same"], true);
    for (ours, at) in [
        (here(all, &[1, 2, 3]), "/only_here"),
        (here(all, &[1]), "/only_there"),
        (here(&[1, 3, 4], &[1]), "/not_members_yet"),
    ] {
        let answer = one_app(&there(), &ours);
        assert_eq!(items(&answer["apps"][0], at).len(), 1, "{at}: {answer:#}");
        assert_eq!(answer["same"], false, "{at}");
    }
    // Who can open it there has no address, and that is said at the app.
    let mut nobody = there();
    let second = nobody.0.people.get_mut(&TheirPerson(2)).unwrap();
    second.address = None;
    second.known_as.login = "nobody2".to_owned();
    let said = words(&one_app(&nobody, &here(&[1, 3, 4], &[1])));
    assert!(said.contains("\n  Not compared. "), "{said}");

    // And in the installation as a whole, where the app is the same in both.
    let mut fewer = here(all, &[1, 2]);
    fewer.groups[0].members = addresses(&[1]);
    let mut unseen = there();
    let fourth = unseen.0.people.get_mut(&TheirPerson(4)).unwrap();
    fourth.address = None;
    fourth.known_as.login = "nobody4".to_owned();
    for (there, ours, at) in [
        (there(), here(&[1, 2, 3, 4, 5], &[1, 2]), "/disabled_there"),
        (there(), here(&[1, 2, 3], &[1, 2]), "/not_members_yet"),
        (there(), fewer, "/groups"),
        (unseen, here(all, &[1, 2]), "/not_compared"),
    ] {
        let answer = answer(&there, &ours);
        assert_eq!(items(&answer, at).len(), 1, "{at}: {answer:#}");
        assert_eq!(answer["same"], false, "{at}");
    }

    // And somebody whom nobody looked at, where the app is ready to be switched for the others.
    let again = known(&[(1, "same")]);
    let (answer, _) = asked(&there(), &here(all, &[1, 2]), &again);
    assert_eq!(answer["apps"][0]["switch"], "yes", "{answer:#}");
    assert_eq!(items(&answer["apps"][0], "/not_looked_at").len(), 1);
    assert_eq!(answer["same"], false);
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
    let one = compared(
        moving,
        &moving.app_names(),
        says,
        &ours,
        &a_link(),
        &[],
        false,
    );
    assert_eq!(one["same"], false);
    assert!(!words(&one).contains("There is no difference."));
    // With a real difference beside it, it is not said that there is none.
    ours.apps.insert("wiki".to_owned(), ids(&[1, 3]));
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

const BACK: &str = "https://wiki.example.com/back";

/// The app there goes by [`BACK`], and the one here, which is called Desk, by this.
fn wiki_sends_back_to(address: &str) -> (Moving, TheySay, Here) {
    let (mut moving, said) = there();
    let app = moving.apps.get_mut(&wiki()).unwrap();
    app.connection = by_oidc();
    if let Connection::Oidc(oidc) = &mut app.connection {
        oidc.redirect_addresses = vec![BACK.to_owned()];
    }
    let mut ours = here(&[1, 2, 3, 4], &[1, 2]);
    let app = json!({ "oidc": { "redirect_addresses": [address], "front_check_address": null } });
    let by = ("Desk".to_owned(), signs_in_by(&app));
    ours.by.insert("wiki".to_owned(), by);
    (moving, said, ours)
}

/// Refusal R41: no line to copy says for whoever runs it that it is one app. It is asked beside that.
#[test]
fn a_line_to_copy_says_for_nobody_that_it_is_one_app() {
    let may_be = "It may be another app than Wiki there";
    let other = "https://desk.example.com/back";
    let (mut moving, said, ours) = wiki_sends_back_to(other);
    let group = moving.groups.values_mut().next().unwrap();
    group.title = "Clinic Admins".to_owned();
    let same = known(&[(1, "same"), (2, "same")]);
    let named = moving.app_names();
    let is = |noted: &[Noted]| {
        let answer = compared(&moving, &named, &said, &ours, &same, noted, false);
        (text(&answer, "/apps/0/switch"), words(&answer))
    };
    let (switch, said) = is(&[]);
    assert_eq!(switch, "needs_more");
    for part in [
        may_be,
        "check again with --noted groups.",
        "Only if you know that it is one app, give --noted same-app too.",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    // What they have said themselves stays in the line.
    let (switch, said) = is(&[Noted::SameApp]);
    assert_eq!(switch, "needs_more");
    assert!(!said.contains(may_be) && said.contains("You said that it is the same app"));
    assert!(
        said.contains("check again with --noted same-app --noted groups."),
        "{said}"
    );
    let (switch, said) = is(&[Noted::Groups]);
    assert_eq!(switch, "needs_more");
    assert!(
        said.contains("check again with --noted groups.\n"),
        "{said}"
    );
    let (switch, said) = is(&[Noted::SameApp, Noted::Groups]);
    assert_eq!(switch, "yes");
    assert!(
        said.contains("You noted this for the day of the switch:\n    An app is told"),
        "{said}"
    );
}

/// Refusal R41: an app that may be another than the one there is no yes, whatever else is right, until somebody says
/// that it is the same one.
#[test]
fn an_app_that_may_be_another_is_no_yes() {
    let (back, with) = (BACK, wiki_sends_back_to);
    let may_be = "It may be another app than Wiki there";
    for (address, noted, switch) in [
        (back, &[][..], "yes"),
        ("https://desk.example.com/back", &[], "needs_more"),
        ("https://desk.example.com/back", &[Noted::SameApp], "yes"),
    ] {
        let (moving, said, ours) = with(address);
        let same = known(&[(1, "same"), (2, "same")]);
        let answer = compared(
            &moving,
            &moving.app_names(),
            &said,
            &ours,
            &same,
            noted,
            false,
        );
        let said = words(&answer);
        assert_eq!(answer["apps"][0]["switch"], switch, "{said}");
        assert_eq!(said.contains(may_be), switch == "needs_more", "{said}");
        // Whoever said that it is one app reads that they did, and not that nobody may open it.
        let told = said.contains("You said that it is the same app as Wiki there");
        assert_eq!(told, !noted.is_empty(), "{said}");
        for untrue in ["let nobody open it", "You noted this"] {
            assert!(noted.is_empty() || !said.contains(untrue), "{said}");
        }
        let asks = said.contains("check again with --noted same-app");
        assert_eq!(asks, switch == "needs_more", "{said}");
    }
    for (front_check, redirect, by) in [
        (
            json!("https://wiki.example.com:8443/_hallkeep/back"),
            json!([]),
            SignsInBy::FrontCheck("wiki.example.com:8443".to_owned()),
        ),
        (
            json!("https://wiki.example.com/_hallkeep/back"),
            json!([back]),
            SignsInBy::Oidc(vec![back.to_owned()]),
        ),
    ] {
        let app = json!({ "oidc": { "redirect_addresses": redirect, "front_check_address": front_check } });
        assert_eq!(signs_in_by(&app), by);
    }
    assert_eq!(signs_in_by(&json!({ "oidc": null })), SignsInBy::Saml);
}
