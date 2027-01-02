//! What a file can make the server do. Whoever may read an organization may plan any file, so what goes
//! into one may not grow faster than the file and the organization do. These count and measure no time.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::time::Duration;

use hallkeep_config::{Code, Faults, File, LONGEST, SecretRef, read_within};
use hallkeep_core::*;

use crate::model::*;

/// How many steps it takes to read a file and to work out what it does, and what comes of it.
fn work(was: &Setup, text: &str) -> (usize, Result<Tells, PlanFailure>) {
    let (effort, done) = effort(was, text);
    (effort.spent(), done)
}

fn effort(was: &Setup, text: &str) -> (Effort, Result<Tells, PlanFailure>) {
    assert!(text.len() <= LONGEST, "{}", text.len());
    let mut effort = Effort::unlimited();
    let file = read_within(text, "a.toml", None, &mut effort).unwrap();
    let hash = |_: &SecretRef| Some([1; 32]);
    let wanted = Wanted {
        allow_remove: true,
        ..file.with_hashes(hash, |_| [2; 32], |_| None, |_| None)
    };
    let planned = work_out(was, &wanted, NOW, &mut effort);
    (effort, planned.map(|planned| planned.tells))
}

/// As many of these as fit.
fn until_full(mut text: String, end: &str, one: impl Fn(usize) -> String) -> (String, usize) {
    let mut number = 0;
    loop {
        let one = one(number);
        if text.len() + one.len() + end.len() > LONGEST {
            return (text + end, number);
        }
        text += &one;
        number += 1;
    }
}

fn misfits(done: Result<Tells, PlanFailure>) -> Misfits {
    match done {
        Err(PlanFailure::Misfits(faults)) => faults,
        other => panic!("{other:?}"),
    }
}

/// With so many people, who are all in one group.
fn everyone(people: usize) -> Setup {
    let mut is = nothing();
    for number in 0..people {
        let person = PersonThere {
            name: format!("Person {number}"),
            given_name: None,
            family_name: None,
            address: format!("p{number}@example.com"),
            roles: BTreeSet::new(),
            came_back: None,
        };
        is.people.insert(MembershipId::new(), person);
    }
    let id = GroupId::new();
    let group = Group {
        id,
        name: "everyone".to_owned(),
        title: "Everyone".to_owned(),
        external_id: None,
        version: 1,
        created_at: NOW,
    };
    let members = is.people.keys().copied().collect();
    is.groups.insert(id, GroupThere { group, members });
    is
}

#[test]
fn each_app_with_a_host_is_looked_at_a_few_times() {
    let app = |number, host| format!("[apps.a{number}.front_check]\nhost = \"{host}.a.example\"\n");
    let (text, apps) = until_full(String::new(), "", |number| app(number, number));
    assert!(apps > 15_000);
    let (steps, done) = work(&nothing(), &text);
    assert!(steps < 20 * apps, "{steps}");
    // What it would say does not fit in a plan.
    assert_eq!(done, Err(PlanFailure::TooMuch));
    // The first few are told, and all are counted.
    let (text, apps) = until_full(String::new(), "", |number| app(number, 1));
    let (steps, done) = work(&nothing(), &text);
    let faults = misfits(done);
    assert!(steps < 20 * apps, "{steps}");
    assert_eq!((faults.first.len(), faults.count), (100, apps));
}

/// What is stored is gone through once, and not for each thing in the file that is held against it.
#[test]
fn what_is_taken_only_where_it_is_there_is_looked_up() {
    const MANY: usize = 5000;
    let mut was = everyone(MANY);
    let all = was.groups.values().next().unwrap().clone();
    let piled = format!("No{}", "\u{301}".repeat(9));
    let mut text = String::new();
    for number in 0..MANY {
        let group = Group {
            id: GroupId::new(),
            name: format!("g{number}"),
            title: piled.clone(),
            ..all.group.clone()
        };
        let members = BTreeSet::new();
        was.groups.insert(group.id, GroupThere { group, members });
        let _ = write!(text, "[groups.g{number}]\ntitle = \"{piled}\"\n");
    }
    for number in 0..MANY {
        // Half of them are here, in other letters.
        let number = number * 2;
        let _ = write!(
            text,
            "[people.\"P{number}@example.com\"]\ngiven_name = \"{piled}\"\n"
        );
    }
    for person in was.people.values_mut() {
        person.given_name = Some(piled.clone());
    }
    let file = read_within_time(&text).unwrap();
    let mut effort = Effort::unlimited();
    let new = file.doubted().unwrap().new_faults(&was, &mut effort);
    assert_eq!(new.len(), MANY / 2);
    let steps = effort.spent();
    assert!((4 * MANY..6 * MANY).contains(&steps), "{steps}");
}

/// Each of them would name all the others, and each address is held against all that there are.
#[test]
fn many_apps_with_one_id_are_looked_at_a_few_times() {
    let app = |number: usize, addresses: std::ops::Range<usize>| {
        let addresses = addresses.map(|one| format!("{{address=\"https://{one}.example\"}}"));
        let addresses = addresses.collect::<Vec<_>>().join(",");
        format!("[apps.a{number}.saml]\nid=\"urn:a\"\naddresses=[{addresses}]\n")
    };
    let (text, apps) = until_full(String::new(), "", |number| app(number, number..number + 1));
    assert!(apps > 8_000);
    let (steps, done) = work(&nothing(), &text);
    assert!(steps < 30 * apps, "{steps}");
    assert_eq!(done, Err(PlanFailure::TooMuch));
    // All at the same.
    let (text, apps) = until_full(String::new(), "", |number| app(number, 0..100));
    let (steps, done) = work(&nothing(), &text);
    assert!(steps < 1000 * apps, "{steps}");
    assert_eq!(misfits(done).count, apps);
}

/// Hosts that go from one app to the next are put in their turn, however long the row is.
#[test]
fn a_long_row_of_hosts_is_put_in_order() {
    const APPS: usize = 2000;
    let file = |apps: usize, more: usize| {
        let app = |number: usize| {
            let host = number + more;
            format!("[apps.a{number}.front_check]\nhost = \"{host}.a.example\"\n")
        };
        (0..apps).map(app).collect::<String>()
    };
    let was = applied(&nothing(), &file(APPS, 0));
    let (steps, done) = work(&was, &file(APPS, 1));
    assert_eq!(done.unwrap().changes.len(), APPS);
    assert!(steps < 20 * APPS, "{steps}");
    // The model holds each host to be there once after every step.
    apply(&applied(&nothing(), &file(50, 0)), &wanted(&file(50, 1)));
}

#[test]
fn faults_do_not_say_all_the_names_each_time() {
    let name = |number| format!("g{number:0>61}");
    let mut text = String::new();
    for number in 0..200 {
        let _ = writeln!(text, "[groups.{}]", name(number));
    }
    text += "[apps.wiki]\nredirect_addresses = [\"https://a.example.com/\"]\naccess = [";
    let (text, unknown) = until_full(text, "]", |number| format!("\"{number:x}\","));
    let (steps, done) = work(&nothing(), &text);
    let faults = misfits(done);
    assert!(unknown > 100_000 && steps < 10 * unknown, "{steps}");
    assert_eq!((faults.first.len(), faults.count), (100, unknown));
    assert!(format!("{faults:?}").len() < 2 * LONGEST);
}

#[test]
fn a_file_on_one_line_is_read_once() {
    let begins = "[groups.staff]\nmembers = [";
    let (text, people) = until_full(begins.to_owned(), "]", |number| {
        format!("\"{number:x}@a\",")
    });
    let (steps, done) = work(&nothing(), &text);
    assert!(people > 90_000 && steps < 10 * people, "{steps}");
    assert_eq!(misfits(done).count, people);
}

/// Someone can have each of an app's roles, in as many entries.
#[test]
fn many_roles_of_one_person_are_not_copied_for_each() {
    const ROLES: usize = MOST_APP_ROLES;
    let mut text = "[apps.a]\nredirect_addresses = [\"https://a.example.com/\"]\n".to_owned();
    text += "access = [";
    for number in 0..ROLES {
        let _ = write!(text, "{{to=\"bo@example.com\",role=\"r{number}\"}},");
    }
    text += "]\n[apps.a.roles]\n";
    for number in 0..ROLES {
        let _ = writeln!(text, "r{number} = \"R\"");
    }
    let (steps, done) = work(&nothing(), &text);
    assert!(steps < 20 * ROLES, "{steps}");
    assert_eq!(done.unwrap().effects[0].gain.count, 1);
}

/// Everyone can have each role of an app, and everyone in another way. What is kept for that grows with
/// the people and their groups, and not with the roles as well.
#[test]
fn what_is_kept_does_not_grow_by_people_times_roles() {
    const PEOPLE: usize = 1000;
    const GROUPS: usize = 10;
    let mut was = everyone(PEOPLE);
    let people: Vec<_> = was.people.keys().copied().collect();
    let all = was.groups.values().next().unwrap().clone();
    for number in 0..GROUPS {
        let id = GroupId::new();
        let name = format!("g{number}");
        let some = people.iter().enumerate();
        let some = some.filter(|(at, _)| (at >> number) % 2 == 1);
        let members = some.map(|(_, person)| *person).collect();
        let group = Group {
            id,
            name,
            ..all.group.clone()
        };
        was.groups.insert(id, GroupThere { group, members });
    }
    let kept = |roles: usize| {
        let name = |number| format!("{}{number}", "r".repeat(50));
        let mut text =
            "[apps.a]\nredirect_addresses = [\"https://a.example.com/\"]\naccess = [".to_owned();
        for number in 0..roles {
            let _ = write!(text, "{{to=\"everyone\",role=\"{}\"}},", name(number));
        }
        for number in 0..GROUPS {
            let _ = write!(text, "\"g{number}\",");
        }
        text += "]\n[apps.a.roles]\n";
        for number in 0..roles {
            let _ = writeln!(text, "{} = \"R\"", name(number));
        }
        let (effort, done) = effort(&was, &text);
        assert_eq!(done.unwrap().effects[0].gain.count, people.len());
        effort.kept_once()
    };
    let (few, many) = (kept(1), kept(MOST_APP_ROLES));
    // They are counted, or there would be no end to them.
    assert!(few > PEOPLE * size_of::<MembershipId>(), "{few}");
    assert!(many < few + MOST_APP_ROLES, "{few} and {many}");
}

/// Refusal: more roles than an app can have, also together with those that are there and stay.
#[test]
fn an_app_has_an_end_of_roles() {
    let file = |from: usize, to: usize| {
        let roles = (from..to).map(|number| format!("r{number} = \"R\"\n"));
        let begins =
            "[apps.a]\nredirect_addresses = [\"https://a.example.com/\"]\n[apps.a.roles]\n";
        begins.to_owned() + &roles.collect::<String>()
    };
    let most = file(0, MOST_APP_ROLES);
    let was = applied(&nothing(), &most);
    let faults = |was: &Setup, text: &str| match try_plan(was, &wanted(text)) {
        Err(PlanFailure::Misfits(faults)) => faults.first.into_iter().map(|one| one.why).collect(),
        other => {
            other.unwrap();
            Vec::new()
        }
    };
    let more = [Misfit::TooManyAppRoles(MOST_APP_ROLES + 1)];
    assert_eq!(faults(&nothing(), &file(0, MOST_APP_ROLES + 1)), more);
    let one_other = file(1, MOST_APP_ROLES + 1);
    assert_eq!(faults(&was, &one_other), more);
    assert!(try_plan(&was, &removing(&one_other)).is_ok());
    assert_eq!(faults(&was, &most), []);
}

/// Who can open each app is as much as there are people in all that has access to it. There is an end
/// to how many of them are named.
#[test]
fn people_are_named_as_long_as_there_is_room() {
    const PEOPLE: usize = 1000;
    const APPS: usize = 100;
    let was = everyone(PEOPLE);
    let app = |number| {
        format!(
            "[apps.a{number:03}]\nredirect_addresses = [\"https://a.example.com/\"]\naccess = [\"everyone\"]\n"
        )
    };
    let text: String = (0..APPS).map(app).collect();
    let (steps, done) = work(&was, &text);
    assert!(
        // Once in the group, and once to see what it comes to.
        (2 * APPS * PEOPLE..2 * APPS * (PEOPLE + 100)).contains(&steps),
        "{steps}"
    );
    let effects = done.unwrap().effects;
    let all = was.people.len();
    assert!(effects.iter().all(|one| one.gain.count == all));
    let named: Vec<_> = effects.iter().map(|one| one.gain.who.len()).collect();
    let whole = named.iter().take_while(|named| **named == all).count();
    assert!(whole > 5 && whole < APPS, "{named:?}");
    assert!(named[whole..].iter().all(|named| *named == MOST_NAMED));
}

/// Its time counts while it goes on, and not only at its end.
#[test]
fn what_takes_too_long_is_stopped() {
    let text = "[groups.staff]\n";
    let (mut effort, _waits) = Effort::within(Duration::ZERO);
    let faults = read_within(text, "a.toml", None, &mut effort).unwrap_err();
    assert_eq!((faults.count, faults.first[0].code), (1, Code::TooLong));

    let (mut effort, waits) = Effort::within(Duration::from_secs(3600));
    drop(waits);
    let done = work_out(&nothing(), &wanted(text), NOW, &mut effort);
    assert_eq!(done.err(), Some(PlanFailure::TooMuch));
}

/// What a plan rests on is written down as it was, and counts as kept: all of it, and not many times.
#[test]
fn what_a_plan_has_looked_at_counts_as_kept() {
    const GROUPS: usize = 500;
    let mut was = everyone(100);
    let all = was.groups.values().next().unwrap().clone();
    let name = |number: usize| format!("g{number:0>61}");
    let mut text = String::new();
    for number in 0..GROUPS {
        let (id, name) = (GroupId::new(), name(number));
        let _ = write!(text, "[groups.{name}]\ntitle = \"New\"\n");
        let group = Group {
            id,
            name,
            ..all.group.clone()
        };
        let members = BTreeSet::new();
        was.groups.insert(id, GroupThere { group, members });
    }
    text += "[groups.everyone]\ntitle = \"New\"\n";
    let mut effort = Effort::unlimited();
    let planned = work_out(&was, &wanted(&text), NOW, &mut effort).unwrap();
    let seen = planned.seen.iter();
    let seen: usize = seen.map(|(at, what)| at.len() + what.len()).sum();
    assert!(planned.seen.len() > GROUPS && seen > GROUPS * 61);
    let kept = effort.kept();
    assert!(
        (seen..seen + 200 * planned.seen.len()).contains(&kept),
        "{kept} for {seen}"
    );
}

/// Each thing in a file is a step, and work that is over looks at nothing any more.
#[test]
fn work_that_is_over_looks_no_further() {
    let app = |number| format!("[apps.a{number}.front_check]\nhost = \"h{number}.a.example\"\n");
    let (text, apps) = until_full(String::new(), "", app);
    let wanted = wanted(&text);
    let mut effort = Effort::unlimited();
    let _ = work_out(&nothing(), &wanted, NOW, &mut effort);
    assert!(effort.spent() > 2 * apps && effort.kept_once() > 40 * apps);
    let (mut effort, waits) = Effort::within(Duration::from_secs(3600));
    drop(waits);
    let done = work_out(&nothing(), &wanted, NOW, &mut effort);
    assert_eq!(done.err(), Some(PlanFailure::TooMuch));
    assert_eq!(effort.kept_once(), 0);
}

/// A file that is refused in any case is not worked out as to who gains what, which is most of the work.
#[test]
fn who_gains_an_app_is_looked_at_only_for_a_plan() {
    const PEOPLE: usize = 1000;
    let was = everyone(PEOPLE);
    let app = |number| {
        format!(
            "[apps.a{number}]\naccess = [\"everyone\"]\n[apps.a{number}.front_check]\nhost = \"a{number}.a.example\"\n"
        )
    };
    let few: String = (0..100).map(app).collect();
    let steps = |text: &str| work(&was, text);
    let (looked, done) = steps(&few);
    assert!(done.is_ok() && looked > 100 * PEOPLE, "{looked}");
    // One thing in it is wrong.
    let (looked, done) = steps(&format!(
        "{few}[groups.g]\nmembers = [\"nobody@example.com\"]\n"
    ));
    assert_eq!(misfits(done).count, 1);
    assert!(looked < 20 * 100, "{looked}");
    // It says too much.
    let (many, apps) = until_full(String::new(), "", app);
    let (looked, done) = steps(&many);
    assert_eq!(done, Err(PlanFailure::TooMuch));
    assert!(looked < 20 * apps, "{looked}");
}

/// What an export says of itself is so: the parts that it is split into change nothing when each is planned
/// by itself, and neither does a group without its list, which is too long for any file.
#[test]
fn an_export_that_is_too_long_says_how_to_plan_it() {
    let says = "It is longer than the 1 MiB that a plan takes";
    let small = hallkeep_config::write(&everyone(1000));
    assert!(!small.contains(says) && read_within_time(&small).is_ok());

    let mut is = everyone(45_000);
    let half: BTreeSet<_> = is.people.keys().copied().step_by(2).collect();
    for number in 0..2 {
        let name = format!("half-{number}");
        let group = Group {
            id: GroupId::new(),
            title: name.clone(),
            name,
            external_id: None,
            version: 1,
            created_at: NOW,
        };
        let members = half.clone();
        is.groups.insert(group.id, GroupThere { group, members });
    }
    for person in is.people.values_mut().take(3) {
        person.given_name = Some("Robin".to_owned());
    }
    let whole = hallkeep_config::write(&is);
    let first: Vec<_> = whole.lines().take(12).collect();
    let first = first.join("\n");
    assert!(
        first.contains(says) && first.contains("[people]"),
        "{first}"
    );
    let faults = read_within_time(&whole).unwrap_err();
    assert_eq!(faults.first[0].code, Code::TooLong);

    let mut parts = 0;
    for part in whole.split("\n[").skip(1) {
        let mut part = format!("[{part}");
        if part.len() > LONGEST {
            assert!(part.starts_with("[groups.everyone]"));
            part.truncate(part.find("members").unwrap());
        }
        let tells = work(&is, &part).1.unwrap();
        assert!(
            tells.changes.is_empty() && tells.left.is_empty(),
            "{tells:?}"
        );
        parts += 1;
    }
    assert!(parts >= 8, "{parts}");
}

fn read_within_time(text: &str) -> Result<File, Faults> {
    read_within(text, "a.toml", None, &mut Effort::unlimited())
}

/// Refusal R54. The place is where it is too much, and nothing after it is looked at.
#[test]
fn a_file_with_too_much_in_it_is_refused_before_it_is_read() {
    let list = |one: &str| until_full("a = [".to_owned(), "]", |_| one.to_owned()).0;
    let lines = |one: fn(usize) -> String| until_full(String::new(), "", one).0;
    let dotted = format!("{{{}a=1}},", "a.".repeat(70));
    for made in [
        list(&dotted),
        list("{a.a=1},"),
        list("{a=1},"),
        list("{},"),
        list("[],"),
        list("1,"),
        lines(|number| format!("{number:x}.a.a.a.a.a=1\n")),
        lines(|number| format!("[{number:x}]\na=1\n")),
        lines(|number| format!("[a.{number:x}.a.a]\n")),
        lines(|_| "[[a]]\n".to_owned()),
        lines(|_| "\n".to_owned()),
        // What is no TOML takes as much until that is found out.
        list("."),
        list("="),
        lines(|_| "'\n".to_owned()),
    ] {
        let begins: String = made.chars().take(40).collect();
        let refused = read_within(&made, "a.toml", None, &mut Effort::unlimited()).unwrap_err();
        assert_eq!((refused.count, refused.first.len()), (1, 1), "{begins}");
        let fault = &refused.first[0];
        assert_eq!(fault.code, Code::TooLong, "{begins}");
        assert!(fault.detail.contains("70000 tables"), "{}", fault.detail);
        assert!(fault.fix.starts_with("Split it"));
        assert!(fault.spot.line > 10_000 || fault.spot.column > 70_000);
    }
}

/// The most that an organization has to say in one file, with the shortest names there are.
#[test]
fn a_file_with_as_much_in_it_as_a_real_one_can_have_is_read() {
    let lines = |one: fn(usize) -> String| until_full(String::new(), "", one).0;
    let out_of_a_group: String = (0..40)
        .map(|group| {
            let people = (0..1000).map(|number| format!("    \"p{number}@example.com\",\n"));
            let people: String = people.collect();
            format!("[groups.g{group}]\nmembers = [\n{people}]\n")
        })
        .collect();
    let by_role = until_full("[apps.a]\naccess = [".to_owned(), "]", |number| {
        format!("{{to=\"p{number}@example.com\",role=\"r\"}},")
    });
    for real in [
        lines(|number| {
            format!("[groups.g{number}]\ntitle = \"G\"\nmembers = [\"p{number}@example.com\"]\n")
        }),
        lines(|number| {
            format!("[people.\"p{number}@example.com\"]\ngiven_name = \"A\"\nfamily_name = \"B\"\n")
        }),
        lines(|number| {
            format!(
                "[apps.a{number}]\nredirect_addresses = [\"https://a{number}.example.com/callback\"]\naccess = [\"g\"]\n[apps.a{number}.roles]\nadmin = \"A\"\n"
            )
        }),
        out_of_a_group,
        by_role.0,
    ] {
        let read = read_within(&real, "a.toml", None, &mut Effort::unlimited());
        assert!(
            read.is_ok(),
            "{:.60}: {:?}",
            real,
            read.unwrap_err().first[0]
        );
    }
}

/// The largest file of nothing but groups is one plan. What has more to say has an end, see
/// `each_app_with_a_host_is_looked_at_a_few_times`.
#[test]
fn there_is_room_for_a_large_organization() {
    let title = "t".repeat(30);
    let group = |number| format!("[groups.g{number}]\ntitle = \"{title}\"\n");
    let (text, groups) = until_full(String::new(), "", group);
    let tells = work(&nothing(), &text).1.unwrap();
    assert_eq!(tells.changes.len(), groups);
    let texts = tells.changes.iter();
    let texts = texts.map(|one| one.at.len() + one.name.len() + one.title.len());
    assert!(texts.sum::<usize>() + 60 * groups > 3 * LONGEST / 2);
}
