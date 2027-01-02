use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{
    AppBeside, AppComes, AppHere, AppId, CameFromThere, ChangedOwn, ChangedThere, ComesIn,
    HereAlready, IdsOf, KeptId, KeptOtherwise, LetPast, LoginHere, LoginThere, Method, OwnerWaits,
    PasswordThere, PersonComes, Rules, SignsInBy, Stays, WhyLetter, WhyLoginStays, WhyNoId,
    WhyNoIds, WhyShut, WhyStays,
};
use time::Duration;
use time::macros::datetime;

use super::words::Mark;
use super::*;

const NOW: OffsetDateTime = datetime!(2026-12-27 09:00 UTC);

fn id(number: usize) -> String {
    format!("there-{number:04}")
}

const THERE: PasswordThere = PasswordThere {
    rounds: 1_000_000,
    set_at: NOW,
};

fn person(number: usize) -> PersonComes {
    PersonComes {
        name: format!("Person {number}"),
        address: format!("person{number}@example.com"),
        address_here: None,
        login_here: None,
        login: format!("person{number}"),
        ids: BTreeMap::from([("hashed_user_id".to_owned(), format!("hash-{number}"))]),
        comes_in: ComesIn::PasswordAndDigits {
            password: THERE,
            app: 1,
        },
        here: HereAlready::No,
    }
}

/// So many with a password and digits each, and one app that all of them can open. Nothing is odd.
fn list(count: usize) -> MoveList {
    MoveList {
        page: MoveList::PAGE,
        from: "https://authentik.example.com".to_owned(),
        release: "2026.11.1".to_owned(),
        people: (0..count)
            .map(|number| (id(number), person(number)))
            .collect(),
        stay: Vec::new(),
        owners_wait: Vec::new(),
        came_before: Vec::new(),
        changed: ChangedThere {
            since: Some(NOW - Duration::days(365)),
            ..ChangedThere::default()
        },
        apps: vec![AppComes {
            app: "wiki".to_owned(),
            name: Some("wiki".to_owned()),
            title: "Wiki".to_owned(),
            open_there: count,
            open_here: count,
            only_there: Vec::new(),
            closed_to: Vec::new(),
            shut: Vec::new(),
            ids: IdsOf::Kind("hashed_user_id".to_owned()),
            tells_login: false,
            without: BTreeMap::new(),
            lose_nothing: BTreeSet::new(),
            kept_otherwise: Vec::new(),
            nobody_knows: Vec::new(),
            no_ids_until: None,
            open_to_others: false,
            lack_ids: 0,
            perhaps_another: None,
            called_here: None,
        }],
        let_past: Vec::new(),
        unused_days: 90,
        login: Some(LoginThere::default()),
    }
}

fn rules_with(methods: &[Method]) -> Rules {
    let mut rules = Rules::default();
    rules.methods = methods.iter().copied().collect();
    rules
}

fn around(sends_mail: bool) -> Around {
    Around {
        old: "authentik.example.com".to_owned(),
        new: "login.example.com".to_owned(),
        sends_mail,
        rules: Rules::default(),
        now: NOW,
    }
}

fn read_with_mail(list: &MoveList) -> Read {
    read(list, &around(true))
}

/// The keys of a chapter, each with how many are in it.
fn keys<'a>(read: &'a Read, title: &str) -> Vec<(&'a str, usize)> {
    let one = read.owner.iter().find(|one| one.title == title);
    let items = one.into_iter().flat_map(|one| &one.items);
    items.map(|one| (&*one.key, one.names.len())).collect()
}

fn of<'a>(read: &'a Read, key: &str) -> &'a Item {
    let owner = read.owner.iter().flat_map(|one| &one.items);
    let mut all = read.first.iter().chain(owner);
    all.find(|item| item.key == key).unwrap()
}

/// What stands beside the button.
fn marked(read: &Read) -> Vec<String> {
    let all = read.marked().into_iter();
    all.map(|one| one.says).collect()
}

fn says(items: &[Item]) -> Vec<&str> {
    items.iter().map(|one| &*one.says).collect()
}

const ADDRESSES: &str = "Are these addresses still theirs?";
const COMES: &str = "Who comes";
const STAYS: &str = "Who stays behind";
const FIRST_TIME: &str = "How they get in the first time";
const APPS: &str = "What they find in their apps";

fn set_here(list: &mut MoveList, number: usize, here: HereAlready) {
    list.people.get_mut(&id(number)).unwrap().here = here;
}

fn set_comes_in(list: &mut MoveList, number: usize, comes_in: ComesIn) {
    list.people.get_mut(&id(number)).unwrap().comes_in = comes_in;
}

#[test]
fn a_small_firm_with_nothing_odd_has_little_to_read() {
    let read = read_with_mail(&list(12));
    let titles: Vec<_> = read.owner.iter().map(|one| one.title).collect();
    assert_eq!(titles, [COMES, FIRST_TIME, APPS]);
    assert!(read.first.is_empty() && read.helper.is_empty(), "{read:?}");
    assert_eq!(marked(&read), [""; 0]);
    assert_eq!(
        read.adds_up,
        "12 people are in the old login, and all of them come."
    );
    // What does not come over by itself, in the place where an owner reads how they get in.
    let first_time = &read.owner[1];
    assert!(first_time.after[1].contains("still has the old one here"));
    assert!(of(&read, "digits").then[0].contains("Recovery codes"));
    // The names of those who come are the only ones that are not closed.
    let open: Vec<_> = read
        .items()
        .map(|one| (one.key.clone(), one.opens()))
        .collect();
    let expected = [("people", true), ("digits", false), ("apps", true)];
    assert_eq!(open, expected.map(|(key, open)| (key.to_owned(), open)));
    // No app, nothing on apps.
    let mut without = list(12);
    without.apps.clear();
    assert_eq!(read_with_mail(&without).owner.len(), 2);
}

/// Refusal: nobody's address is vouched for without a word that they wrote it themselves, or that nobody knows.
#[test]
fn who_wrote_their_own_address_stands_before_all_else_that_an_owner_reads() {
    let mut list = list(8);
    let own = |number, days| ChangedOwn {
        person: id(number),
        at: NOW - Duration::days(days),
    };
    list.changed.signed_up = vec![own(6, 5), own(7, 300)];
    list.changed.before = vec![id(4), id(5)];
    list.changed.people = vec![own(0, 1), own(1, 89), own(2, 91)];
    let read = read_with_mail(&list);
    assert_eq!(read.owner[0].title, ADDRESSES);
    assert_eq!(
        keys(&read, ADDRESSES),
        [
            ("signed-up", 2),
            ("before", 2),
            ("changed", 2),
            ("changed-before", 1)
        ]
    );
    assert_eq!(
        of(&read, "signed-up").says,
        "2 people signed themselves up at the old login and typed their own address"
    );
    // What to look at before the yes is open, and leads there from beside the button.
    let all = &read.owner[0].items;
    assert!(
        all.iter()
            .all(|one| one.opens() && one.mark == Some(Mark::BeforeYes))
    );
    let leads_to: Vec<_> = all
        .iter()
        .map(|one| (one.anchor.as_deref().unwrap(), &*one.says))
        .collect();
    assert_eq!(read.marked()[0].leads_to, leads_to);
    assert_eq!((leads_to[0].0, leads_to[3].0), ("look-1", "look-4"));
    assert_eq!(
        of(&read, "before").says,
        "Of 2 other people nobody can tell whether they typed their own address too"
    );
    assert!(of(&read, "before").then[0].contains("before 27 December 2025"));
    // Also when nobody is known to have done so.
    list.changed.signed_up.clear();
    list.changed.since = None;
    let read = read_with_mail(&list);
    let before = of(&read, "before");
    assert_eq!(
        before.says,
        "Of 2 people nobody can tell whether they typed their own address"
    );
    assert!(before.then[0].contains("has no record of"), "{before:?}");
}

/// Everybody who comes is in one of the groups, also whoever is here already.
#[test]
fn the_numbers_add_up() {
    let mut list = list(12);
    set_comes_in(&mut list, 0, ComesIn::Password(THERE));
    set_comes_in(&mut list, 1, ComesIn::Letter(WhyLetter::NoPassword));
    set_comes_in(&mut list, 2, ComesIn::Letter(WhyLetter::Beside));
    // They get in as they do now, whatever they have there.
    set_comes_in(&mut list, 3, ComesIn::Letter(WhyLetter::NoPassword));
    set_here(&mut list, 3, HereAlready::Member);
    set_here(&mut list, 4, HereAlready::Waits);
    set_here(&mut list, 5, HereAlready::Came);
    let stays = |name: &str, why| Stays {
        person: None,
        name: name.to_owned(),
        login: "x".to_owned(),
        address: None,
        why,
    };
    list.stay = vec![
        stays("Kim", WhyStays::WritesAddress),
        stays("Ana", WhyStays::Disabled),
        stays("Bo", WhyStays::CameAndLeft),
    ];
    for (rules, sends_mail) in [
        (Rules::default(), true),
        (Rules::default(), false),
        (rules_with(&[Method::OutsideLogin]), true),
    ] {
        let around = Around {
            rules,
            ..around(sends_mail)
        };
        let read = read(&list, &around);
        assert_eq!(
            read.adds_up,
            "15 people are in the old login: 12 come, 3 stay behind."
        );
        for (title, count) in [(COMES, 12), (FIRST_TIME, 12), (STAYS, 3)] {
            let all: usize = keys(&read, title).iter().map(|(_, count)| count).sum();
            assert_eq!(all, count, "{title} {read:?}");
        }
    }
    let read = read_with_mail(&list);
    assert_eq!(
        keys(&read, FIRST_TIME),
        [("digits", 7), ("step", 1), ("letter", 2), ("as-now", 2)]
    );
    // Each with their own reason, and one reason once for all.
    assert_eq!(
        of(&read, "letter").names[0].more,
        ["They have no password at the old login."]
    );
    set_comes_in(&mut list, 2, ComesIn::Letter(WhyLetter::NoPassword));
    let same = read_with_mail(&list);
    let letter = of(&same, "letter");
    assert!(letter.names.iter().all(|one| one.more.is_empty()));
    assert!(letter.then[0].contains("no password"));
    assert_eq!(
        keys(&read, COMES),
        [("people", 9), ("members", 1), ("waits", 1), ("came", 1)]
    );
}

/// Refusal: nobody is said to get in with their password who then opens nothing. Without mail nobody can set up
/// what the usual rules ask for.
#[test]
fn whoever_could_open_nothing_here_is_named_at_the_top() {
    let mut list = list(3);
    set_comes_in(&mut list, 0, ComesIn::Password(THERE));
    set_comes_in(&mut list, 1, ComesIn::Letter(WhyLetter::NoPassword));
    let with = read_with_mail(&list);
    assert!(with.first.is_empty());
    assert!(
        of(&with, "step")
            .says
            .contains("and then sets up a second step")
    );
    let without = read(&list, &around(false));
    let stuck = of(&without, "stuck");
    assert_eq!(stuck.names.len(), 2);
    assert!(stuck.opens() && stuck.then[0].contains("cannot send mail"));
    assert!(
        marked(&without)[0]
            .starts_with("The 1 thing marked \"To put right before the switch\" can wait")
    );
    assert_eq!(
        keys(&without, FIRST_TIME),
        [("digits", 1), ("stuck-too", 2)]
    );
    assert!(says(&without.helper).contains(&"Hallkeep has no mail server"));
    // Rules that let nobody in are no matter of the mail.
    let nobody = Around {
        rules: rules_with(&[]),
        ..around(true)
    };
    let nobody = read(&list, &nobody);
    assert_eq!(of(&nobody, "stuck").names.len(), 3);
    assert!(of(&nobody, "stuck").then[0].contains("let nobody in"));
    assert!(nobody.helper.is_empty());
}

#[test]
fn whoever_stays_is_named_for_the_owner_and_mended_by_the_other() {
    let mut list = list(2);
    let stays = |name: &str, why| Stays {
        person: None,
        name: name.to_owned(),
        login: name.to_lowercase(),
        address: None,
        why,
    };
    list.stay = vec![
        stays("Kim", WhyStays::WritesAddress),
        stays("Ana", WhyStays::LeftHere),
        stays("Bo", WhyStays::CameAndLeft),
    ];
    let read = read_with_mail(&list);
    let chapter = read.owner.iter().find(|one| one.title == STAYS).unwrap();
    let words = format!("{chapter:?}");
    // Whoever was ended here is invited, and nobody else, for the reason that is said to both.
    let left = |why: WhyStays| {
        why.fix()
            .contains("invite them here. An app may take them for")
    };
    assert!(left(WhyStays::CameAndLeft) && left(WhyStays::LeftHere));
    assert_eq!(
        words
            .matches("invite them here. An app may take them for")
            .count(),
        2
    );
    assert!(words.contains("Kim") && words.contains("Do not invite them"));
    assert!(!words.contains("goauthentik"), "{words}");
    let helper = format!("{:?}", read.helper);
    assert!(helper.contains("can-change-email") && !helper.contains("member here"));
    // An invitation is right for whoever left here.
    list.stay.remove(0);
    let read = read_with_mail(&list);
    let chapter = read.owner.iter().find(|one| one.title == STAYS).unwrap();
    assert!(chapter.after.is_empty() && read.helper.is_empty());
    assert_eq!(marked(&read), [""; 0]);
}

/// Refusal: an app that would know nobody is not one thing among others, and one that knows some says who it
/// would not know.
#[test]
fn an_app_that_takes_people_for_new_ones_is_not_among_those_that_know_them() {
    let mut list = list(4);
    let mut other = |title: &str, change: &dyn Fn(&mut AppComes)| {
        let mut app = list.apps[0].clone();
        app.title = title.to_owned();
        app.app = title.to_lowercase();
        change(&mut app);
        list.apps.push(app);
    };
    other("Vault", &|app| {
        app.ids = IdsOf::Nobody(WhyNoIds::LoginCanChange);
    });
    other("Notes", &|app| {
        app.without = BTreeMap::from([(id(0), WhyNoId::Invalid), (id(1), WhyNoId::Written)]);
    });
    other("Books", &|app| {
        app.without = (0..4).map(|one| (id(one), WhyNoId::Written)).collect();
    });
    other("Photos", &|app| app.ids = IdsOf::Nobody(WhyNoIds::Proxy));
    other("Link", &|app| {
        app.ids = IdsOf::Nobody(WhyNoIds::NotConnected);
    });
    // By code, and nobody who comes was among those whom it was asked for.
    other("Till", &|app| app.ids = IdsOf::Each(BTreeMap::new()));
    let read = read_with_mail(&list);
    assert_eq!(
        says(&read.first),
        [
            "In Vault everybody would start from nothing",
            "In Books everybody would start from nothing"
        ]
    );
    assert_eq!(
        keys(&read, APPS),
        [("apps", 1), ("without-notes", 2), ("", 0), ("not-in-it", 2)]
    );
    // Nothing is kept of those, so a yes now does no harm.
    assert_eq!(
        marked(&read),
        [
            "The 3 things marked \"To put right before the switch\" can wait until an app is switched, but no longer. A yes now makes them no worse: it copies people and switches no app."
        ]
    );
    assert_eq!(
        of(&read, "without-notes").names[1].more,
        ["what it knows them by is something that they wrote themselves, or can write"]
    );
    let helper = says(&read.helper).join("\n");
    for app in ["Vault", "Notes", "Books", "Photos"] {
        assert!(helper.contains(&format!("{app}: ")), "{app}: {helper}");
    }
    assert!(!helper.contains("Link"));
}

#[test]
fn whoever_opens_an_app_there_and_not_here_is_named_and_the_reason_said() {
    let mut list = list(12);
    let wiki = &mut list.apps[0];
    wiki.open_here = 11;
    wiki.closed_to = vec![id(3)];
    let read = read_with_mail(&list);
    assert_eq!(
        of(&read, "apps").names[0].more,
        ["11 of the 12 who come can open it, all but Person 3"]
    );
    let wiki = &mut list.apps[0];
    wiki.only_there = vec![id(3)];
    let read = read_with_mail(&list);
    assert_eq!(
        of(&read, "closed-wiki").says,
        "1 person can open Wiki today and could not through the new login"
    );
    let wiki = &mut list.apps[0];
    wiki.shut = vec![WhyShut::Flow("only-staff".to_owned())];
    let read = read_with_mail(&list);
    let shut = of(&read, "closed-wiki");
    assert_eq!(
        shut.says,
        "Nobody could open Wiki through the new login yet"
    );
    assert!(shut.then[1].contains("makes a check"));
    assert!(read.helper[0].then[0].contains("--let-past only-staff"));

    // Somebody said that it may be left out.
    let wiki = &mut list.apps[0];
    (wiki.shut, wiki.only_there, wiki.closed_to) = (vec![], vec![], vec![]);
    wiki.open_here = 12;
    list.let_past = vec![LetPast {
        flow: "only-staff".to_owned(),
        called: "Staff".to_owned(),
        turns_away: vec!["It asks for a group.".to_owned()],
        apps: vec!["Wiki".to_owned()],
    }];
    let read = read_with_mail(&list);
    let apps = &read.owner.last().unwrap().items;
    assert_eq!(
        apps[1].says,
        "More people than today may be able to open Wiki"
    );
    assert_eq!(read.helper[0].then[0], "It asks for a group.");
    // It counts as much as an app that is closed to somebody.
    assert_eq!(apps[1].mark, Some(Mark::BeforeSwitch));
    assert_eq!(read.marked().len(), 1);
}

/// Refusal: nobody says yes to an id that may be another person's without seeing it. That is for good.
#[test]
fn an_id_that_somebody_may_have_written_is_shown_and_comes_before_the_yes() {
    let mut list = list(4);
    list.apps[0].nobody_knows = vec![id(1), id(2)];
    let read = read_with_mail(&list);
    assert_eq!(keys(&read, APPS), [("nobody-knows-wiki", 2)]);
    let unsure = of(&read, "nobody-knows-wiki");
    assert_eq!(unsure.names[0].more, ["is hash-1 in Wiki"]);
    assert_eq!(unsure.mark, Some(Mark::BeforeYes));
    assert_eq!(
        marked(&read),
        [
            "First read the 1 thing marked \"Look at this before you say yes\". Not all that a yes copies can be put right later."
        ]
    );
    // The same of what it is told that they sign in as.
    list.apps[0].nobody_knows.clear();
    list.apps[0].tells_login = true;
    list.changed.logins = [id(3)].into();
    let read = read_with_mail(&list);
    let logins = of(&read, "logins-0");
    assert_eq!(logins.mark, Some(Mark::BeforeYes));
    let more = [
        "is still called person3 in Wiki",
        "may have written that themselves",
    ];
    // They come first, before whoever has nothing to be looked at.
    assert_eq!(logins.names[0].more, more);
    assert_eq!(logins.names[1].more.len(), 1);
    // It is not settled yet whether the app is told it. It is copied with the yes all the same.
    for why in [WhyNoIds::LoginCanChange, WhyNoIds::LoginNotTold] {
        list.apps[0].ids = IdsOf::Nobody(why);
        list.apps[0].tells_login = false;
        let read = read_with_mail(&list);
        let logins = of(&read, "logins-unsettled");
        assert_eq!(logins.names.len(), 1);
        assert_eq!(logins.names[0].name, "Person 3");
        assert!(logins.then[0].contains("so may Wiki"));
        assert_eq!(logins.mark, Some(Mark::BeforeYes));
    }
    list.changed.logins.clear();
    let read = read_with_mail(&list);
    assert!(
        marked(&read)
            .iter()
            .all(|one| !one.contains("before you say yes"))
    );
}

/// Refusal: of whoever wrote their sign-in name themselves, by the log there, it is said as what is known, by name and
/// before those of whom nobody can say. That holds for whoever is new, and for whoever gets another name by the yes.
#[test]
fn whoever_wrote_their_sign_in_name_is_named_as_known() {
    let mut list = list(5);
    list.changed.logins = [id(1), id(3)].into();
    list.changed.wrote_logins = [id(3)].into();
    let known = "wrote this sign-in name themselves";
    let may = "may have written that themselves";
    let says = "Person 3 wrote this sign-in name themselves. 1 person may have written it themselves, and nobody can say whether they did.";
    let look = |list: &MoveList, key: &str| {
        let read = read_with_mail(list);
        let item = of(&read, key);
        assert_eq!(item.mark, Some(Mark::BeforeYes));
        assert_eq!(item.names[0].name, "Person 3", "{key}");
        assert_eq!(item.names[0].more[1], known, "{key}");
        assert_eq!(item.names[1].more[1], may, "{key}");
        let said = item.names.iter().filter(|line| line.more.len() > 1);
        assert_eq!(said.count(), 2, "{key}");
        assert!(item.then.concat().contains(says), "{key}: {:?}", item.then);
    };
    list.apps[0].tells_login = true;
    look(&list, "logins-0");
    for number in [0, 1, 3] {
        let login = "before".to_owned();
        list.people.get_mut(&id(number)).unwrap().login_here =
            Some(LoginHere { login, stays: None });
    }
    look(&list, "logins-right");
    list.apps[0].tells_login = false;
    list.apps[0].ids = IdsOf::Nobody(WhyNoIds::LoginNotTold);
    look(&list, "logins-unsettled");
    // Of several it stays one sentence.
    list.changed.wrote_logins = [id(1), id(3)].into();
    let read = read_with_mail(&list);
    let item = of(&read, "logins-unsettled");
    let says = "Person 1 and Person 3 wrote theirs themselves. Look";
    assert!(item.then[1].starts_with(says), "{:?}", item.then);
}

/// Of whoever is named as unsure nobody says that they find their own.
#[test]
fn everybody_else_finds_their_own_only_where_nobody_is_in_doubt() {
    let mut list = list(4);
    list.apps[0].without = [(id(0), WhyNoId::Written)].into();
    let says = |list: &MoveList| of(&read_with_mail(list), "without-wiki").then.concat();
    assert!(says(&list).contains("Everybody else will find their own things again."));
    list.apps[0].nobody_knows = vec![id(1)];
    assert!(!says(&list).contains("Everybody else"));
    // Nor where it is what the app is told that they sign in as.
    list.apps[0].nobody_knows.clear();
    list.changed.logins = [id(1)].into();
    assert!(says(&list).contains("Everybody else"));
    list.apps[0].tells_login = true;
    assert!(!says(&list).contains("Everybody else"));
    list.apps[0].without.clear();
    assert_eq!(keys(&read_with_mail(&list), APPS), [("logins-0", 4)]);
    // Whoever has no id there is told to it neither.
    list.apps[0].without = [(id(1), WhyNoId::Written)].into();
    assert!(says(&list).contains("Everybody else"));
}

/// Refusal: nobody is said to lose what they do not have.
#[test]
fn whoever_cannot_open_an_app_loses_nothing_in_it() {
    let mut list = list(4);
    let wiki = &mut list.apps[0];
    wiki.open_there = 2;
    wiki.without = (0..4).map(|one| (id(one), WhyNoId::Written)).collect();
    wiki.lose_nothing = [id(2), id(3)].into();
    let all = read_with_mail(&list);
    assert_eq!(
        says(&all.first),
        ["In Wiki everybody would start from nothing"]
    );
    list.apps[0].without.remove(&id(1));
    let read = read_with_mail(&list);
    assert_eq!(keys(&read, APPS), [("without-wiki", 1)]);
    // Of those who come nobody opens it, and nobody is told anything of it.
    let wiki = &mut list.apps[0];
    wiki.open_there = 0;
    wiki.lose_nothing = [id(0), id(2), id(3)].into();
    let read = read_with_mail(&list);
    assert!(
        read.first.is_empty() && read.marked().is_empty(),
        "{read:?}"
    );
}

/// Refusal: a yes covers nothing that the page does not show: what an app goes on being told of each person.
#[test]
fn a_sign_in_name_that_an_app_is_told_is_shown_person_by_person() {
    let mut list = list(3);
    list.people.get_mut(&id(1)).unwrap().login = "boss".to_owned();
    let page = |list: &MoveList| format!("{:?}", read_with_mail(list));
    assert!(page(&list).contains("signs in at the old login as boss"));
    assert!(!page(&list).contains("as person2"));
    list.apps[0].tells_login = true;
    let mut second = list.apps[0].clone();
    second.title = "Books".to_owned();
    let mut third = second.clone();
    third.title = "Notes".to_owned();
    third.without = BTreeMap::from([(id(0), WhyNoId::Alike)]);
    list.apps.extend([second, third]);
    let read = read_with_mail(&list);
    let two = of(&read, "logins-0");
    assert_eq!(two.says, "Wiki and Books are also told a sign-in name");
    assert_eq!(
        two.names[2].more,
        ["is still called person2 in Wiki and Books"]
    );
    assert_eq!(of(&read, "logins-1").names.len(), 2);
}

/// Refusal: an app that is told a sign-in name is told the one with which somebody came. Whoever has another there
/// by now is not said to find their own things in it, and both readers learn why.
#[test]
fn whoever_came_with_another_sign_in_name_starts_anew_where_an_app_is_told_it() {
    let mut list = list(3);
    let one = list.people.get_mut(&id(1)).unwrap();
    one.here = HereAlready::Came;
    one.login = "boss".to_owned();
    let login = "person1".to_owned();
    let stays = Some(WhyLoginStays::Told(vec![AppHere {
        name: Some("books".to_owned()),
        title: "Books".to_owned(),
    }]));
    one.login_here = Some(LoginHere { login, stays });
    list.apps[0].tells_login = true;
    list.apps[0].without = BTreeMap::from([(id(1), WhyNoId::CameWithAnotherLogin)]);
    let read = read_with_mail(&list);
    let shown = format!("{read:?}");
    assert!(shown.contains("copied before with another sign-in name, which stays"));
    assert!(shown.contains("Wiki: somebody came before with another username"));
    let logins = of(&read, "logins-0");
    let named = logins
        .names
        .iter()
        .any(|line| line.address == list.people[&id(1)].address);
    assert!(!named, "{:?}", logins.names);
    assert!(!shown.contains("is still called boss"), "{shown}");
    let here = of(&read, "logins-here");
    assert_eq!(here.says, "1 person keeps another sign-in name here");
    let more = [
        "signs in at the old login as boss",
        "is person1 here, and boss at the old login by now",
        "Books was told the one here already",
    ];
    assert!(more[1..].iter().all(|one| shown.contains(one)), "{shown}");
    // The one that was told knows them, by the one here, and is not among those that know everybody again.
    assert!(shown.contains("would start from nothing"), "{shown}");
    list.apps[0].name = Some("books".to_owned());
    let shown = format!("{:?}", read_with_mail(&list));
    for never in [
        "would start from nothing",
        "everybody will find their own things again",
        "nobody who comes can open it",
        "Wiki: somebody came before with another username",
    ] {
        assert!(!shown.contains(never), "{never}: {shown}");
    }
}

/// Refusal: an app that is told another sign-in name of somebody than theirs there is in no sentence that sounds as if
/// all were well with it, whatever it knows people by, and whether they come, stay behind or are gone.
#[test]
fn an_app_that_is_told_a_name_that_stays_is_not_said_to_be_right() {
    let right = "everybody will find their own things again";
    let nobody = "nobody who comes can open it";
    let login = "person1".to_owned();
    let mut taken = list(3);
    let one = taken.people.get_mut(&id(1)).unwrap();
    one.login = "kim".to_owned();
    one.login_here = Some(LoginHere {
        login: login.clone(),
        stays: Some(WhyLoginStays::Taken),
    });
    let mut behind = list(3);
    behind.set_came_before(vec![CameFromThere {
        id_there: id(7),
        name: "Person 7".to_owned(),
        address: "person7@example.com".to_owned(),
        login,
    }]);
    for mut list in [taken, behind] {
        assert!(format!("{:?}", read_with_mail(&list)).contains(right));
        list.apps[0].tells_login = true;
        let shown = format!("{:?}", read_with_mail(&list));
        assert!(
            !shown.contains(right) && shown.contains("do not switch Wiki"),
            "{shown}"
        );
        // Nothing is copied of it for anybody, and it is told the name all the same.
        let everybody = list.people.keys().cloned();
        let without = everybody.map(|id| (id, WhyNoId::CameWithAnotherLogin));
        list.apps[0].without = without.collect();
        list.apps[0].lose_nothing = list.people.keys().cloned().collect();
        let shown = format!("{:?}", read_with_mail(&list));
        assert!(!shown.contains(nobody), "{shown}");
        list.apps[0].open_here = 0;
        assert!(format!("{:?}", read_with_mail(&list)).contains(nobody));
    }
}

/// Refusal: nobody gets another sign-in name here that the owner did not read, and it is said before the yes which
/// one takes the place of which.
#[test]
fn whoever_gets_another_sign_in_name_by_a_yes_is_shown_with_both() {
    let mut list = list(3);
    let one = list.people.get_mut(&id(1)).unwrap();
    one.here = HereAlready::Came;
    one.login = "lee".to_owned();
    let login = "boss".to_owned();
    one.login_here = Some(LoginHere { login, stays: None });
    // No app is told one, so there is nothing to find by it.
    let read = read_with_mail(&list);
    let item = of(&read, "logins-right");
    assert_eq!(item.says, "1 person gets another sign-in name here");
    assert_eq!(item.mark, None);
    assert_eq!(
        item.names[0].more,
        ["is boss here, and lee at the old login by now"]
    );
    list.apps[0].tells_login = true;
    list.changed.logins.insert(id(1));
    let read = read_with_mail(&list);
    let item = of(&read, "logins-right");
    assert_eq!(item.mark, Some(Mark::BeforeYes));
    assert_eq!(item.names[0].more[1], "may have written that themselves");
    assert!(
        item.then
            .iter()
            .any(|one| one.contains("Wiki can know people by it"))
    );
    let shown = format!("{read:?}");
    assert!(!shown.contains("logins-here"), "{shown}");
    assert!(shown.contains("is still called lee in Wiki"), "{shown}");
}

/// Refusal: an app is told of everybody who came, so whoever stays behind this time or is there no more is named
/// too, with the name that is kept. Where no app is told one, nobody has to look.
#[test]
fn whoever_came_before_and_does_not_come_now_is_shown_with_the_name_that_is_kept() {
    let mut list = list(2);
    let came = |number: usize, login: &str| CameFromThere {
        id_there: id(number),
        name: format!("Person {number}"),
        address: format!("person{number}@example.com"),
        login: login.to_owned(),
    };
    for (number, login) in [(5, "lee"), (6, "same")] {
        list.stay.push(Stays {
            person: Some(id(number)),
            name: format!("Person {number}"),
            login: login.to_owned(),
            address: None,
            why: WhyStays::WritesAddress,
        });
    }
    // Of the first it is said where they stand, since they come.
    let all = vec![
        came(0, "boss"),
        came(5, "boss5"),
        came(6, "same"),
        came(7, "boss7"),
    ];
    list.set_came_before(all);
    let nobody = read_with_mail(&list);
    assert!(!format!("{nobody:?}").contains("logins-"), "{nobody:?}");
    list.apps[0].tells_login = true;
    let read = read_with_mail(&list);
    let one = |key| {
        let item = of(&read, key);
        assert_eq!(item.names.len(), 1, "{item:?}");
        (
            item.names[0].name.as_str(),
            item.names[0].more.join(", "),
            item.mark,
        )
    };
    assert_eq!(
        one("logins-here"),
        (
            "Person 5",
            "is boss5 here, and lee at the old login by now, stays behind this time".to_owned(),
            Some(Mark::BeforeYes)
        )
    );
    assert_eq!(
        one("logins-gone"),
        (
            "Person 7",
            "is boss7 here".to_owned(),
            Some(Mark::BeforeSwitch)
        )
    );
}

/// Refusal: what stands there by now is not shown as if it were the address here.
#[test]
fn whoever_came_before_stands_with_the_address_here() {
    let mut list = list(3);
    for (number, here) in [(1, HereAlready::Waits), (2, HereAlready::Came)] {
        let one = list.people.get_mut(&id(number)).unwrap();
        one.here = here;
        one.address_here = Some(format!("here{number}@example.com"));
        one.login = format!("person{number}@example.com");
    }
    let read = read_with_mail(&list);
    for (key, number) in [("waits", 1), ("came", 2)] {
        let item = of(&read, key);
        let one = &item.names[0];
        assert_eq!(one.address, format!("here{number}@example.com"));
        let by_now = format!("the old login has person{number}@example.com by now");
        assert_eq!(one.more, [by_now]);
        assert!(item.then[1].contains("change it here in the console"));
    }
    assert_eq!(of(&read, "people").says, "1 person for the first time");
}

#[test]
fn what_whoever_runs_the_move_has_to_know_begins_with_the_login_to_the_database() {
    let mut list = list(3);
    list.login = Some(LoginThere {
        everybody_may: vec!["make things in the schema public".to_owned()],
        has_no_end: false,
    });
    list.stay = vec![Stays {
        person: None,
        name: "Kim".to_owned(),
        login: "kim".to_owned(),
        address: None,
        why: WhyStays::Locked,
    }];
    list.owners_wait = vec![OwnerWaits {
        name: "Noor Haddad".to_owned(),
        address: "noor@example.com".to_owned(),
    }];
    let read = read_with_mail(&list);
    assert!(
        read.helper[0]
            .says
            .contains("make things in the schema public")
    );
    assert_eq!(read.helper.len(), 2);
    let owner = format!("{:?}", read.owner);
    assert!(owner.contains("Noor Haddad") && !owner.contains("schema"));
}

#[test]
fn a_long_list_is_closed_and_a_longer_one_has_pages() {
    for (count, opens, has_pages) in [(200, true, false), (201, false, false), (501, false, true)] {
        let read = read_with_mail(&list(count));
        let all = of(&read, "people");
        assert_eq!((all.opens(), all.has_pages()), (opens, has_pages));
    }
}

/// Each has a page by it, so no two may be the same.
#[test]
fn no_two_lists_have_one_key() {
    let mut list = list(6);
    let mut second = list.apps[0].clone();
    second.app = "notes".to_owned();
    list.apps.push(second);
    for app in &mut list.apps {
        app.tells_login = true;
        app.only_there = vec![id(1)];
        app.without = BTreeMap::from([(id(0), WhyNoId::Alike)]);
    }
    for (number, why) in [(2, WhyLetter::NoPassword), (3, WhyLetter::Beside)] {
        set_comes_in(&mut list, number, ComesIn::Letter(why));
    }
    let mut keys: Vec<_> = read_with_mail(&list).items().map(|one| one.key).collect();
    keys.retain(|key| !key.is_empty());
    let count = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), count);
    assert!(count > 7, "{keys:?}");
}

/// Refusal: an app of which somebody has a wrong id here is not among those that go well (R41).
#[test]
fn whoever_is_known_to_an_app_by_another_id_than_today_is_named() {
    let kept = |who: usize, there: Option<&str>, now_of: Option<&str>| KeptOtherwise {
        person: id(who),
        name: format!("Name {who}"),
        address: format!("name{who}@example.com"),
        id_here: "desk".to_owned(),
        id_there: there.map(ToOwned::to_owned),
        now_of: now_of.map(ToOwned::to_owned),
        told: true,
        put_right: false,
    };
    let mut list = list(4);
    list.apps[0].kept_otherwise = vec![
        kept(0, Some("kim"), Some("Lee Hart")),
        kept(1, Some("robin"), None),
        kept(9, None, None),
    ];
    list.apps[0].without = BTreeMap::from([(id(2), WhyNoId::KeptForAnother)]);
    let read = read_with_mail(&list);
    let chapter = read.owner.iter().find(|one| one.title == APPS).unwrap();
    assert_eq!(
        says(&chapter.items),
        [
            "What was copied for Wiki is not right any more for 2 people",
            "Nobody can tell whether what was copied for Wiki is still right for 1 person",
            "In Wiki 1 person would start from nothing",
        ]
    );
    let wrong = of(&read, "kept-wiki");
    assert_eq!(wrong.names[0].more, ["has what is Lee Hart's by now"]);
    assert_eq!(wrong.mark, Some(Mark::BeforeSwitch));
    let text = format!("{:?}", chapter.items);
    assert!(!text.contains("find their own things again"), "{text}");

    // With those that this yes puts right everybody finds their own.
    let app = &mut list.apps[0];
    app.without.clear();
    app.kept_otherwise.truncate(1);
    app.kept_otherwise[0].put_right = true;
    let read = read_with_mail(&list);
    let chapter = read.owner.iter().find(|one| one.title == APPS).unwrap();
    assert_eq!(
        says(&chapter.items),
        [
            "In 1 app everybody will find their own things again",
            "What was copied for Wiki is put right for 1 person"
        ]
    );
    assert_eq!(of(&read, "kept-right-wiki").mark, None);
}

/// Refusal: of an app of which no id is kept yet it is not said that everybody finds their own things.
#[test]
fn an_app_that_was_open_to_others_is_not_said_to_be_ready() {
    let mut list = list(4);
    let until = time::macros::datetime!(2027-01-11 09:30 UTC);
    let name = list.apps[0].name.get_or_insert("wiki".to_owned()).clone();
    let kept = |who: std::ops::Range<usize>| {
        let one = |at| KeptId {
            app: name.clone(),
            id_there: Some(id(at)),
            name: String::new(),
            address: String::new(),
            called: format!("of {at}"),
            is_here: true,
            told: false,
        };
        who.map(one).collect::<Vec<_>>()
    };
    let untils = BTreeMap::from([(name.clone(), Some(until))]);
    list.set_no_ids_until(&untils, &kept(0..3));
    let read = read_with_mail(&list);
    let chapter = read.owner.iter().find(|one| one.title == APPS).unwrap();
    let says = says(&chapter.items);
    assert_eq!(
        says,
        ["What Wiki knows 1 person by is not copied before 11 January 2027 at 09:30 UTC"]
    );
    assert_eq!(chapter.items[0].mark, Some(Mark::BeforeSwitch));
    // Where everybody has one already nothing is held up.
    list.set_no_ids_until(&untils, &kept(0..4));
    assert_eq!(list.apps[0].no_ids_until, None);

    // While it is open to others there is no time to name.
    let open = BTreeMap::from([(name.clone(), None)]);
    list.set_no_ids_until(&open, &[]);
    let read = read_with_mail(&list);
    let chapter = read.owner.iter().find(|one| one.title == APPS).unwrap();
    let while_open =
        "What Wiki knows people by is not copied while it is open to another organization";
    assert_eq!(self::says(&chapter.items), [while_open]);
    assert_eq!(chapter.items[0].mark, Some(Mark::BeforeSwitch));
    list.set_no_ids_until(&open, &kept(0..4));
    assert!(!list.apps[0].open_to_others);
}

/// Refusal: while no ids are kept for an app, nobody is said to find their own things in it, also not beside somebody
/// who would start from nothing.
#[test]
fn nobody_else_finds_their_own_either_while_no_ids_are_kept() {
    let until = time::macros::datetime!(2027-01-11 09:30 UTC);
    for is in [None, Some(until)] {
        let mut list = list(4);
        let name = list.apps[0].name.get_or_insert("wiki".to_owned()).clone();
        list.apps[0].without.insert(id(0), WhyNoId::Invalid);
        assert!(
            format!("{:?}", read_with_mail(&list).owner)
                .contains("Everybody else will find their own things again.")
        );
        list.set_no_ids_until(&BTreeMap::from([(name, is)]), &[]);
        let read = read_with_mail(&list);
        let chapter = read.owner.iter().find(|one| one.title == APPS).unwrap();
        println!("Y {:?}", self::says(&chapter.items));
        let text = format!("{:?}", chapter.items);
        assert!(
            !text.contains("find their own things again"),
            "{is:?}: {text}"
        );
    }
}

/// Refusal R41: whoever says yes reads before it that an app here may be another than the one of the same short name
/// there, and what that would do to people.
#[test]
fn an_app_that_may_be_another_is_shown_before_the_yes() {
    let oidc = |all: &[&str]| SignsInBy::Oidc(all.iter().map(|one| (*one).to_owned()).collect());
    let (old, new) = (
        "https://wiki.example.com/back",
        "https://desk.example.com/back",
    );
    let front = |host: &str| SignsInBy::FrontCheck(host.to_owned());
    let with = |here: SignsInBy, there: SignsInBy, kept: &[KeptId]| {
        let mut list = list(3);
        list.set_ids_here(kept);
        let desk = AppBeside {
            id: AppId::from_uuid(uuid::Uuid::from_u128(7)),
            title: "Desk".to_owned(),
            by: here,
        };
        let here = BTreeMap::from([("wiki".to_owned(), desk)]);
        list.set_perhaps_another(&here, &BTreeMap::from([("wiki".to_owned(), there)]), kept);
        list
    };
    let asks = "Is Wiki at the old login the same app as Desk here?";
    let right = "everybody will find their own things again";
    // The title is another, so an owner reads what is here and where, and is asked nothing.
    let at_old = format!("is called Desk here, at {old}");
    for (here, there, called) in [
        (oidc(&[old]), oidc(&[old]), &*at_old),
        (
            oidc(&[new, old]),
            oidc(&["https://other.example.com/", old]),
            &at_old,
        ),
        (
            front("wiki.example.com"),
            front("WIKI.example.com"),
            "is called Desk here, at wiki.example.com",
        ),
        (SignsInBy::Saml, SignsInBy::Saml, "is called Desk here\""),
    ] {
        let mut list = with(here, there, &[]);
        let read = format!("{:?}", read_with_mail(&list));
        assert!(!read.contains(asks) && read.contains(right), "{read}");
        assert!(read.contains(called), "{read}");
        // Also where it is not among those in which everybody finds their own.
        list.apps[0].without.insert(id(0), WhyNoId::Invalid);
        let read = format!("{:?}", read_with_mail(&list));
        assert!(read.contains(called) && !read.contains(right), "{read}");
    }
    // Two programs on somebody's own machine easily have the same address there.
    for own in [
        "http://localhost:8000/callback",
        "http://127.0.0.1:8000/callback",
        "http://[::1]:8000/callback",
        "http://wiki.localhost/callback",
    ] {
        let list = with(oidc(&[new, own]), oidc(&[own, old]), &[]);
        assert!(says_of_all(&read_with_mail(&list)).contains(asks), "{own}");
    }
    for (here, there, says) in [
        (oidc(&[new]), oidc(&[old]), [new, old]),
        (oidc(&[new]), oidc(&[]), [new, "has no whole address"]),
        (
            front("wiki.example.com"),
            oidc(&[old]),
            ["is at wiki.example.com, behind a proxy", old],
        ),
    ] {
        let read = read_with_mail(&with(here, there, &[]));
        let owner = read.owner.iter().flat_map(|one| &one.items);
        let item = owner.into_iter().find(|one| one.says == asks).unwrap();
        assert_eq!(item.mark, Some(Mark::BeforeYes));
        let then = item.then.concat();
        for part in [
            says[0],
            says[1],
            "\"wiki\"",
            "told of up to 3 people",
            "taken for somebody else",
            "the same app if",
            "do not say yes",
        ] {
            assert!(then.contains(part), "{part}: {then}");
        }
        assert!(
            read.marked()[0]
                .leads_to
                .iter()
                .any(|(_, says)| *says == asks)
        );
        assert!(says_of_all(&read).contains("hallkeep app change wiki --name"));
        assert!(!says_of_all(&read).contains(right));
    }
    // No id is kept for an app with SAML, so a yes makes nobody somebody else there.
    let saml = read_with_mail(&with(SignsInBy::Saml, oidc(&[old]), &[]));
    let item = saml.items().find(|one| one.says == asks).unwrap();
    assert!(item.mark.is_none() && item.then.concat().contains("signs people in by SAML"));
    assert!(item.then.concat().contains("copies nothing for it"));
    let kept = |who: usize| KeptId {
        app: "wiki".to_owned(),
        id_there: Some(id(who)),
        name: String::new(),
        address: String::new(),
        called: format!("hash-{who}"),
        is_here: true,
        told: false,
    };
    // Once an owner has said yes to it nobody is asked, until something of it is another.
    let said = |list: &MoveList| list.asks_whether_one().collect::<BTreeMap<_, _>>();
    let asked = |list: &MoveList| list.apps[0].perhaps_another.is_some();
    let of = said(&with(oidc(&[new]), oidc(&[old]), &[]));
    for (here, there, kept_now, is_asked) in [
        (oidc(&[new]), oidc(&[old]), 0, false),
        (oidc(&[new]), oidc(&[old]), 2, false),
        (oidc(&["https://third.example.com/"]), oidc(&[old]), 0, true),
        (oidc(&[new]), oidc(&["https://third.example.com/"]), 0, true),
    ] {
        let kept: Vec<_> = (0..kept_now).map(kept).collect();
        let mut list = with(here, there, &kept);
        list.ask_no_more(&of);
        assert_eq!(asked(&list), is_asked, "{list:?}");
    }
    // One of which nothing is to be copied was no question, and no yes answers it.
    let mut saml = with(SignsInBy::Saml, oidc(&[old]), &[]);
    assert_eq!(said(&saml), BTreeMap::new());
    saml.ask_no_more(&of);
    assert!(asked(&saml));
    // An earlier yes copied for it before anybody read this.
    for (kept, more) in [
        (vec![kept(0), kept(1), kept(2)], None),
        (vec![kept(1), kept(2)], Some("for up to 1 person more")),
    ] {
        let read = read_with_mail(&with(oidc(&[new]), oidc(&[old]), &kept));
        let item = read.items().find(|one| one.says == asks).unwrap();
        assert_eq!(item.mark, Some(Mark::BeforeYes));
        let then = item.then.concat();
        let count = format!("knows {} people by", kept.len());
        for part in [
            &*count,
            "taken for somebody else",
            "added anew",
            "Whoever opened it from here before that yes stays",
        ] {
            assert!(then.contains(part), "{part}: {then}");
        }
        assert!(!then.contains("nobody somebody else"), "{then}");
        assert_eq!(then.contains("This yes would"), more.is_some(), "{then}");
        assert!(more.is_none_or(|more| then.contains(more)), "{then}");
        let read = read_with_mail(&with(oidc(&[new]), oidc(&[old]), &kept));
        assert!(says_of_all(&read).contains("another short name is not enough"));
        assert!(!says_of_all(&read).contains(right));
    }
}

fn says_of_all(read: &Read) -> String {
    format!("{read:?}")
}

/// Where an earlier yes copied something for an app, nobody is told that all would start from nothing in it, also when
/// this one copies nothing since somebody can change their sign-in name.
#[test]
fn an_app_that_knows_some_from_before_is_not_said_to_know_nobody() {
    let mut list = list(3);
    list.apps[0].ids = IdsOf::Nobody(WhyNoIds::LoginCanChange);
    let nobody = "In Wiki everybody would start from nothing";
    assert_eq!(says(&read_with_mail(&list).first), [nobody]);
    let kept = [KeptId {
        app: "wiki".to_owned(),
        id_there: Some(id(1)),
        name: "Person 1".to_owned(),
        address: "person1@example.com".to_owned(),
        called: "hash-1".to_owned(),
        is_here: true,
        told: false,
    }];
    list.set_ids_here(&kept);
    let read = read_with_mail(&list);
    assert!(read.first.is_empty());
    let more = "For Wiki nothing more is copied than an earlier yes did";
    let item = read.items().find(|one| one.says == more).unwrap();
    assert_eq!(item.mark, Some(Mark::BeforeSwitch));
}
