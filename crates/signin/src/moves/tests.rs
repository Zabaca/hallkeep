use hallkeep_core::{
    ChangedOwn, ChangedThere, IdsOf, LetPast, LoginThere, OwnerWaits, PasswordThere, Stays,
    WhyLetter, WhyNoIds, WhyStays,
};
use time::macros::datetime;

use super::*;

const NOW: OffsetDateTime = datetime!(2026-12-27 09:00 UTC);

fn id(number: usize) -> String {
    format!("there-{number:04}")
}

fn person(number: usize) -> PersonComes {
    PersonComes {
        name: format!("Person {number}"),
        address: format!("person{number}@example.com"),
        login: format!("login{number}"),
        ids: BTreeMap::from([("hashed_user_id".to_owned(), format!("hash-{number}"))]),
        comes_in: ComesIn::Password(PasswordThere {
            rounds: 1_000_000,
            set_at: NOW,
        }),
        here: HereAlready::No,
    }
}

/// So many with a password each, and one app that all of them can open. Nothing is odd.
fn list(count: usize) -> MoveList {
    MoveList {
        from: "https://authentik.example.com".to_owned(),
        release: "2026.11.1".to_owned(),
        people: (0..count)
            .map(|number| (id(number), person(number)))
            .collect(),
        stay: Vec::new(),
        owners_wait: Vec::new(),
        changed: ChangedThere {
            kept_for: "days=365".to_owned(),
            ..ChangedThere::default()
        },
        apps: vec![AppComes {
            app: "wiki".to_owned(),
            name: Some("wiki".to_owned()),
            title: "Wiki".to_owned(),
            open_there: count,
            open_here: count,
            ids: IdsOf::Kind("hashed_user_id".to_owned()),
            tells_login: false,
            without: BTreeMap::new(),
        }],
        let_past: Vec::new(),
        unused_days: 90,
        login: Some(LoginThere::default()),
    }
}

fn titles(chapters: &[Chapter]) -> Vec<&str> {
    chapters.iter().map(|one| one.title).collect()
}

/// All that a chapter says, with its names.
fn words(chapters: &[Chapter], title: &str) -> String {
    let one = chapters.iter().find(|one| one.title == title).unwrap();
    format!("{one:?}")
}

#[test]
fn a_small_firm_with_nothing_odd_has_little_to_read() {
    let chapters = chapters(&list(12), true, NOW);
    assert_eq!(
        titles(&chapters),
        ["Who comes", "How they get in", "The apps"]
    );
    let items: Vec<_> = chapters.iter().map(|one| one.items.len()).collect();
    assert_eq!(items, [1, 1, 1]);
    // The names of those who come are the only ones that are not closed.
    let open: Vec<_> = chapters
        .iter()
        .flat_map(|one| &one.items)
        .map(Item::opens)
        .collect();
    assert_eq!(open, [true, false, false]);
    // No app, nothing on apps.
    let mut without = list(12);
    without.apps.clear();
    assert_eq!(
        titles(&self::chapters(&without, true, NOW)),
        ["Who comes", "How they get in"]
    );
}

#[test]
fn what_is_odd_stands_first_and_by_name() {
    let mut list = list(6);
    let at = |days| NOW - Duration::days(days);
    let changed = [(0, 1), (1, 89), (2, 91)];
    let changed = changed.map(|(number, days)| ChangedOwn {
        person: id(number),
        at: at(days),
    });
    list.changed.people = changed.into();
    list.login = Some(LoginThere {
        everybody_may: vec!["make things in the schema public".to_owned()],
        has_no_end: false,
    });
    list.owners_wait = vec![OwnerWaits {
        name: "Noor Haddad".to_owned(),
        address: "noor@example.com".to_owned(),
    }];
    list.people.get_mut(&id(3)).unwrap().here = HereAlready::Member;
    list.apps[0].without = BTreeMap::from([(id(4), WhyNoId::Alike), (id(5), WhyNoId::Invalid)]);
    let all = chapters(&list, true, NOW);
    assert_eq!(all[0].title, "Look at this first");
    let first: Vec<_> = all[0]
        .items
        .iter()
        .map(|one| (&*one.key, one.names.len()))
        .collect();
    assert_eq!(
        first,
        [
            ("", 0),
            ("changed", 2),
            ("changed-before", 1),
            ("owners", 1),
            ("members", 1),
            ("without-wiki", 2)
        ]
    );
    let said = words(&all, "Look at this first");
    for part in [
        "Everybody may make things in the schema public",
        "authentik keeps this for 365 days.",
        "Noor Haddad",
        "does not end after 90 days",
        "signs in there as login4",
        "Person 5",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    list.changed.back_to = Some(at(300));
    let said = words(&chapters(&list, true, NOW), "Look at this first");
    assert!(
        said.contains("more than were read") && !said.contains("365"),
        "{said}"
    );
}

/// Refusal: whoever does not get in with what they had is told apart, and who does not come is not among them.
#[test]
fn whoever_needs_a_letter_or_stays_is_named_with_the_reason() {
    let mut list = list(4);
    let letter = |list: &mut MoveList, number, why| {
        list.people.get_mut(&id(number)).unwrap().comes_in = ComesIn::Letter(why);
    };
    letter(&mut list, 0, WhyLetter::NoPassword);
    letter(&mut list, 1, WhyLetter::Beside);
    // A member gets in as they do now.
    letter(&mut list, 2, WhyLetter::NoPassword);
    list.people.get_mut(&id(2)).unwrap().here = HereAlready::Member;
    let stays = |name: &str, why| Stays {
        name: name.to_owned(),
        login: "x".to_owned(),
        address: None,
        why,
    };
    list.stay = vec![
        stays("Kim", WhyStays::WritesAddress),
        stays("Ana", WhyStays::LeftHere),
    ];
    list.let_past = vec![LetPast {
        flow: "only-staff".to_owned(),
        called: "Staff".to_owned(),
        turns_away: vec!["It asks for a group.".to_owned()],
        apps: vec!["Wiki".to_owned()],
    }];
    let all = chapters(&list, true, NOW);
    let in_ = words(&all, "How they get in");
    for part in [
        "1 person by a letter",
        "They have no password there.",
        "such as a passkey",
    ] {
        assert!(in_.contains(part), "{part}: {in_}");
    }
    assert!(
        !in_.contains("Person 2") && !in_.contains("sends no mail"),
        "{in_}"
    );
    let without_mail = words(&chapters(&list, false, NOW), "How they get in");
    assert!(without_mail.contains("sends no mail"), "{without_mail}");
    let stay = words(&all, "Who stays behind");
    for part in ["Kim", "can-change-email", "Ana", "Do not invite"] {
        assert!(stay.contains(part), "{part}: {stay}");
    }
    let past = words(&all, "What people had to pass there, and do not here");
    assert!(
        past.contains("only-staff") && past.contains("Before Wiki."),
        "{past}"
    );
    // An invitation is right for whoever left here.
    list.stay.remove(0);
    let stay = words(&chapters(&list, true, NOW), "Who stays behind");
    assert!(!stay.contains("Do not invite"), "{stay}");
}

#[test]
fn an_app_that_takes_people_for_new_ones_is_not_among_those_that_know_them() {
    let mut list = list(2);
    let mut other = list.apps[0].clone();
    other.title = "Vault".to_owned();
    other.ids = IdsOf::Nobody(WhyNoIds::LoginCanChange);
    let mut closed = list.apps[0].clone();
    closed.title = "Ledger".to_owned();
    closed.open_here = 0;
    let mut in_part = list.apps[0].clone();
    in_part.title = "Notes".to_owned();
    in_part.tells_login = true;
    in_part.without = BTreeMap::from([(id(0), WhyNoId::Invalid)]);
    list.apps.extend([other, closed, in_part]);
    let all = chapters(&list, true, NOW);
    let apps = &all.last().unwrap().items;
    let says: Vec<_> = apps.iter().map(|one| &*one.says).collect();
    assert_eq!(
        says,
        [
            "1 app knows everybody again",
            "\"Vault\"",
            "\"Ledger\"",
            "\"Notes\""
        ]
    );
    assert!(apps[1].then[1].contains("can-change-username"));
    assert_eq!(
        apps[2].then,
        [
            "2 people could open it there, and 0 can here.",
            "It knows those who come again."
        ]
    );
    assert_eq!(
        apps[3].then[1],
        "It knows those who come again, but for those named at the top. It goes on being told what they signed in as there."
    );
}

#[test]
fn a_later_run_begins_with_who_is_new() {
    let mut list = list(5);
    list.people.get_mut(&id(1)).unwrap().here = HereAlready::Waits;
    list.people.get_mut(&id(2)).unwrap().here = HereAlready::Came;
    let comes = who_comes(&list);
    let items = comes
        .items
        .iter()
        .map(|one| (&*one.key, one.names.len(), one.opens()));
    let items: Vec<_> = items.collect();
    assert_eq!(
        items,
        [("people", 3, true), ("waits", 1, false), ("came", 1, false)]
    );
}

#[test]
fn a_long_list_is_closed_and_a_longer_one_has_pages() {
    for (count, opens, has_pages) in [(200, true, false), (201, false, false), (501, false, true)] {
        let comes = who_comes(&list(count));
        assert_eq!(
            (comes.items[0].opens(), comes.items[0].has_pages()),
            (opens, has_pages)
        );
    }
}

#[test]
fn a_length_of_time_is_said_in_words() {
    assert_eq!(kept("days=365"), "365 days");
    assert_eq!(kept("weeks=3;days=2"), "3 weeks and 2 days");
    assert_eq!(kept("x"), "x");
}
