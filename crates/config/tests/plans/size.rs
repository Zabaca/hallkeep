//! What a file can make the server do. Whoever may read an organization may plan any file, so what goes
//! into one may not grow faster than the file and the organization do. These count and measure no time.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::time::Duration;

use hallkeep_config::{Code, LONGEST, SecretRef, read_within};
use hallkeep_core::*;

use crate::model::*;

/// How many steps it takes to read a file and to work out what it does, and what comes of it.
fn work(was: &Setup, text: &str) -> (usize, Result<Tells, PlanFailure>) {
    assert!(text.len() <= LONGEST, "{}", text.len());
    let mut effort = Effort::unlimited();
    let file = read_within(text, "a.toml", None, &mut effort).unwrap();
    let hash = |_: &SecretRef| Some([1; 32]);
    let wanted = Wanted {
        allow_remove: true,
        ..file.with_hashes(hash, |_| [2; 32])
    };
    let planned = work_out(was, &wanted, NOW, &mut effort);
    (effort.spent(), planned.map(|planned| planned.tells))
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
            address: format!("p{number}@example.com"),
            roles: BTreeSet::new(),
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
    const ROLES: usize = 10_000;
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
        (APPS * PEOPLE..APPS * (PEOPLE + 100)).contains(&steps),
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
