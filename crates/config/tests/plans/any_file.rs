//! What holds for any file and any organization.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use hallkeep_config::write;
use hallkeep_core::{AppId, AppThere, OutsideLoginSettings, SamlConnection, Setup, There, Wanted};
use proptest::prelude::*;

use crate::model::*;

/// Picks what a file has, one number after the other.
struct Picks<'a>(std::slice::Iter<'a, u8>);

impl Picks<'_> {
    fn below(&mut self, end: usize) -> usize {
        usize::from(self.0.next().copied().unwrap_or(0)) % end
    }

    fn one_in(&mut self, of: usize) -> bool {
        self.below(of) == of - 1
    }

    fn of<'b>(&mut self, all: &[&'b str]) -> &'b str {
        all[self.below(all.len())]
    }

    /// Some of these, in their order.
    fn some<'b>(&mut self, all: &[&'b str]) -> Vec<&'b str> {
        all.iter().filter(|_| self.below(2) == 0).copied().collect()
    }
}

const GROUPS: [&str; 4] = ["g1", "g2", "g3", "g4"];
const APPS: [&str; 4] = ["a1", "a2", "a3", "a4"];
/// Those that use SAML. An app never goes from the one to the other, so they have names of their own.
const BY_SAML: [&str; 2] = ["s1", "s2"];
/// Any three letters are a certificate to these tests.
const CERTIFICATES: [&str; 2] = ["AQID", "BAUG"];
const ROLES: [&str; 3] = ["r1", "r2", "r3"];
/// Outside logins by their titles, each with what makes it one of its kind.
const LOGINS: [(&str, &str); 6] = [
    ("Google", "kind = \"google\""),
    ("GitHub", "kind = \"github\""),
    (
        "The first",
        "kind = \"open_id\"\nissuer = \"https://1.example.com\"",
    ),
    (
        "The second",
        "kind = \"open_id\"\nissuer = \"https://2.example.com\"",
    ),
    ("S1", "kind = \"saml\"\nissuer = \"urn:one\""),
    ("S2", "kind = \"saml\"\nissuer = \"urn:two\""),
];
const TITLES: [&str; 4] = [
    "One",
    "Two \\\"2\\\"",
    "D\\u00fcnn # 'x'",
    "Vier\\\\ \\u00a0 4",
];

fn list(items: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", items.into_iter().collect::<Vec<_>>().join(", "))
}

fn people(picks: &mut Picks<'_>, from: &[&str]) -> String {
    let some = picks.some(from);
    list(
        some.into_iter()
            .map(|name| format!("\"{name}@Example.com\"")),
    )
}

/// A file with some of everything. Most of them fit an organization that another one made.
fn file(picks: &mut Picks<'_>) -> String {
    let mut file = String::new();
    if picks.one_in(3) {
        let (title, days) = (picks.of(&TITLES), 30 + picks.below(200));
        let _ = write!(
            file,
            "[organization]\nname = \"example\"\ntitle = \"{title}\"\naudit_kept_days = {days}\n"
        );
    }
    if picks.one_in(3) {
        let _ = write!(file, "[rules]\nidle_minutes = {}\n", 1 + picks.below(90));
        if picks.one_in(2) {
            let _ = writeln!(
                file,
                "methods = [\"passkey\"]\nsecond_step = false\nlongest_hours = 12"
            );
        }
    }
    file.push_str("[roles]\n");
    if picks.one_in(2) {
        let more = people(picks, &PEOPLE[1..]).replace('[', "[\"ada@example.com\", ");
        let _ = writeln!(file, "owner = {}", more.replace(", ]", "]"));
    }
    for role in ["admin", "helper", "auditor"] {
        if picks.one_in(3) {
            let _ = writeln!(file, "{role} = {}", people(picks, &PEOPLE));
        }
    }
    let groups = picks.some(&GROUPS);
    let mut before: Vec<_> = GROUPS
        .into_iter()
        .filter(|one| !groups.contains(one))
        .collect();
    let mut outside = vec!["o1", "o2", "o3"];
    for name in &groups {
        let _ = writeln!(file, "[groups.{name}]");
        if picks.one_in(8) && !before.is_empty() {
            let _ = writeln!(file, "renamed_from = \"{}\"", before.remove(0));
        }
        if picks.one_in(2) {
            let _ = writeln!(file, "title = \"{}\"", picks.of(&TITLES));
        }
        if picks.one_in(2) && !outside.is_empty() {
            let _ = writeln!(
                file,
                "external_id = \"{}\"",
                outside.remove(picks.below(outside.len()))
            );
        } else if picks.one_in(2) {
            file.push_str("external_id = \"\"\n");
        }
        if picks.below(3) > 0 {
            let _ = writeln!(file, "members = {}", people(picks, &PEOPLE));
        }
    }
    let mut hosts = vec!["h1.example.com", "h2.example.com", "h3.example.com"];
    let apps = picks.some(&APPS);
    let mut before: Vec<_> = APPS.into_iter().filter(|one| !apps.contains(one)).collect();
    for name in apps {
        let _ = writeln!(file, "[apps.{name}]");
        if picks.one_in(8) && !before.is_empty() {
            let _ = writeln!(file, "renamed_from = \"{}\"", before.remove(0));
        }
        app(picks, &mut file, name, &groups, &mut hosts);
    }
    for name in picks.some(&BY_SAML) {
        let _ = writeln!(file, "[apps.{name}]");
        saml_app(picks, &mut file, name, &groups);
    }
    for (title, kind) in LOGINS {
        if picks.one_in(3) {
            outside_login(picks, &mut file, title, kind);
        }
    }
    owners_by_id(&file)
}

fn outside_login(picks: &mut Picks<'_>, file: &mut String, title: &str, kind: &str) {
    let _ = writeln!(file, "[outside_logins.\"{title}\"]\n{kind}");
    // As when somebody gives another its place: what was before is of the same kind, so it can become this one.
    if title == "The second" && !file.contains("\"The first\"") && picks.one_in(4) {
        file.truncate(file.len() - "https://2.example.com\"\n".len());
        file.push_str("https://1.example.com\"\nrenamed_from = \"The first\"\n");
    }
    if picks.one_in(2) {
        let _ = writeln!(file, "enabled = {}", picks.one_in(6));
    }
    if picks.one_in(3) {
        let all = ["here_or_invited", "everybody"];
        let _ = writeln!(file, "lets_in = \"{}\"", picks.of(&all));
    }
    let is = |of: &str| kind.contains(of);
    if is("google") && picks.one_in(2) {
        let domain = picks.of(&["", "a.example", "b.example"]);
        let _ = writeln!(file, "only_domain = \"{domain}\"");
    }
    if is("open_id") && picks.one_in(2) {
        let (claim, says) = [("", ""), ("team", "one"), ("team", "two")][picks.below(3)];
        let _ = writeln!(
            file,
            "only_with = {{ claim = \"{claim}\", is = \"{says}\" }}"
        );
    }
    if !is("saml") {
        if picks.one_in(2) {
            let _ = writeln!(file, "client_id = \"{}\"", picks.of(&["one", "two"]));
        }
        return;
    }
    let _ = writeln!(file, "[outside_logins.\"{title}\".saml]");
    if picks.one_in(2) {
        let _ = writeln!(
            file,
            "sign_in_address = \"https://{}.example.com/in\"",
            picks.below(3)
        );
    }
    if picks.one_in(2) {
        let all = picks.some(&CERTIFICATES);
        let _ = writeln!(file, "certificates = {}", list(all.iter().map(pem)));
    }
    if picks.one_in(2) {
        let _ = writeln!(file, "name_attribute = \"{}\"", picks.of(&["", "cn"]));
    }
}

fn pem(one: &&str) -> String {
    format!("\"\"\"\n-----BEGIN CERTIFICATE-----\n{one}\n-----END CERTIFICATE-----\n\"\"\"")
}

fn saml_app(picks: &mut Picks<'_>, file: &mut String, name: &str, groups: &[&str]) {
    if picks.one_in(3) {
        let _ = writeln!(file, "title = \"{}\"", picks.of(&TITLES));
    }
    for flag in ["enabled", "needs_full_name"] {
        if picks.one_in(4) {
            let _ = writeln!(file, "{flag} = {}", picks.one_in(2));
        }
    }
    if picks.one_in(2) {
        let to = groups.first().copied().unwrap_or("bo@example.com");
        let _ = writeln!(file, "access = [\"{to}\"]");
    }
    let id = picks.of(&["https://a.example.com", "urn:b"]);
    let _ = writeln!(file, "[apps.{name}.saml]\nid = \"{id}\"");
    let count = 1 + picks.below(2);
    let addresses = (0..count).map(|number| {
        let at = 2 * picks.below(3) + number % 2;
        let index = picks.of(&["", ", number = 3"]);
        format!("{{ address = \"https://{at}.example.com/saml\"{index} }}")
    });
    let addresses: BTreeSet<_> = addresses.collect();
    let _ = writeln!(file, "addresses = {}", list(addresses));
    let checks = picks.one_in(3);
    if checks || picks.one_in(3) {
        let all = if checks {
            &CERTIFICATES[..1 + picks.below(2)]
        } else {
            &CERTIFICATES[..picks.below(3)]
        };
        let _ = writeln!(file, "certificates = {}", list(all.iter().map(pem)));
        let _ = writeln!(file, "checks_requests = {checks}");
    }
    if picks.one_in(3) {
        let _ = writeln!(
            file,
            "signed = \"{}\"",
            picks.of(&["both", "answer", "assertion"])
        );
    }
    if picks.one_in(3) {
        let _ = writeln!(file, "answers_anyway = {}", picks.one_in(2));
    }
    if picks.one_in(3) {
        let all = picks.some(&["name", "address", "groups"]);
        let one =
            |from: &str| format!("{{ name = \"{}\", from = \"{from}\" }}", from.split_at(1).0);
        let _ = writeln!(file, "attributes = {}", list(all.into_iter().map(one)));
    }
    if picks.one_in(3) {
        let from = picks.of(&["address", "permanent_id"]);
        let within = picks.of(&["", "within = \"\", ", "within = \"urn:c\", "]);
        let _ = writeln!(file, "naming = {{ {within}from = \"{from}\" }}");
    }
}

fn app(
    picks: &mut Picks<'_>,
    file: &mut String,
    name: &str,
    groups: &[&str],
    hosts: &mut Vec<&str>,
) {
    if picks.one_in(2) {
        let _ = writeln!(file, "title = \"{}\"", picks.of(&TITLES));
    }
    for flag in [
        "enabled",
        "groups_in_id_token",
        "profile_in_id_token",
        "offline_access",
        "outlasts_sign_out",
    ] {
        if picks.one_in(4) {
            let _ = writeln!(file, "{flag} = {}", picks.one_in(2));
        }
    }
    let address = |number: usize| format!("\"https://{number}.example.com/back\"");
    let count = 1 + picks.below(3);
    let _ = writeln!(
        file,
        "redirect_addresses = {}",
        list((0..count).map(address))
    );
    if picks.one_in(3) {
        let _ = writeln!(
            file,
            "logout_addresses = {}",
            list((0..picks.below(3)).map(address))
        );
    }
    if picks.one_in(3) {
        let _ = writeln!(
            file,
            "launch_address = \"{}\"",
            picks.of(&["", "https://a.example.com/"])
        );
    }
    if picks.one_in(3) {
        let _ = writeln!(
            file,
            "tell_sign_out_address = \"{}\"",
            picks.of(&["", "https://a.example.com/"])
        );
    }
    if picks.one_in(3) {
        let _ = writeln!(
            file,
            "secret = {{ variable = \"{}\" }}",
            picks.of(&["A", "B"])
        );
    }
    let roles = picks.some(&ROLES);
    if picks.one_in(2) {
        let titled = roles
            .iter()
            .map(|role| format!("{role} = \"{}\"", picks.of(&TITLES)));
        let titled = titled.collect::<Vec<_>>().join(", ");
        let _ = writeln!(file, "roles = {{ {titled} }}");
        let mut access = BTreeSet::new();
        for _ in 0..picks.below(5) {
            let person = format!("{}@example.com", picks.of(&PEOPLE));
            let to = if groups.is_empty() || picks.one_in(2) {
                person
            } else {
                picks.of(groups).to_owned()
            };
            access.insert(if roles.is_empty() || picks.one_in(2) {
                format!("\"{to}\"")
            } else {
                format!("{{ to = \"{to}\", role = \"{}\" }}", picks.of(&roles))
            });
        }
        let _ = writeln!(file, "access = {}", list(access));
    }
    if picks.one_in(3) && !hosts.is_empty() {
        let host = hosts.remove(picks.below(hosts.len()));
        let _ = write!(file, "[apps.{name}.front_check]\nhost = \"{host}\"\n");
        if picks.one_in(2) {
            let _ = writeln!(
                file,
                "refuse_sent_headers = {}\nproxy_networks = [\"192.0.2.0/24\"]",
                picks.one_in(2)
            );
        }
        if picks.one_in(2) {
            let _ = writeln!(
                file,
                "proxy_key = {{ file = \"{}\" }}",
                picks.of(&["a", "b"])
            );
        }
    }
}

/// What is there, without the ids and the times, which nobody chose.
fn shown(setup: &Setup) -> String {
    write(setup)
}

/// All that has to do with signing in to an app, beside who may.
fn signs_in_by(there: &AppThere) -> String {
    let own = there.own.as_ref().unwrap();
    let front_check = own.front_check.as_ref().map(|there| {
        let check = &there.check;
        let from = (&check.proxy_networks, check.refuse_sent_headers);
        (&check.host, from, there.proxy_key)
    });
    format!("{:?} {:?} {front_check:?}", own.app.connection, own.secret)
}

/// Whether an app is on. Nobody loses one that is off, though the access to it goes.
fn is_on(is: &Setup, name: &str) -> bool {
    let mut apps = is.apps.values();
    apps.any(|there| there.row.name.name == name && there.row.disabled_at.is_none())
}

/// An organization that some files made, each after the other. One that does not fit is left out.
fn made(files: &[Vec<u8>]) -> Setup {
    let mut is = nothing();
    for picks in files {
        let wanted = removing(&file(&mut Picks(picks.iter())));
        if try_plan(&is, &wanted).is_ok() {
            is = apply(&is, &wanted);
        }
    }
    is
}

/// The same, with some of its outside logins on, which no file does.
fn made_and_on(files: &[Vec<u8>], on: u8) -> Setup {
    let mut is = made(files);
    for (number, (title, _)) in LOGINS.iter().enumerate() {
        // One by SAML is on with a certificate alone.
        let can_be_on = |one: &OutsideLoginSettings| {
            let server = one.kind.saml();
            server.is_none_or(|server| !server.certificates.is_empty())
        };
        let mut logins = is.outside_logins.values();
        let is_there = logins.any(|one| one.title == *title && can_be_on(one));
        if is_there && on & (1 << number) != 0 {
            is = turned_on(is, title);
        }
    }
    is
}

fn some_files() -> impl Strategy<Value = Vec<Vec<u8>>> {
    prop::collection::vec(prop::collection::vec(any::<u8>(), 260), 0..3)
}

fn differences(was: &Setup, is: &Setup) -> BTreeMap<String, (usize, usize, usize)> {
    let (before, after) = (who_opens(was), who_opens(is));
    let called = |id: &hallkeep_core::AppId| {
        let there = is.apps.get(id).or_else(|| was.apps.get(id));
        there.unwrap().row.name.name.clone()
    };
    let none = BTreeMap::new();
    let names: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    let counts = names.into_iter().map(|name| {
        let (was, is) = (
            before.get(&name).unwrap_or(&none),
            after.get(&name).unwrap_or(&none),
        );
        let gain = is.keys().filter(|id| !was.contains_key(id)).count();
        let lose = was.keys().filter(|id| !is.contains_key(id)).count();
        let other = is
            .iter()
            .filter(|(id, roles)| was.get(id).is_some_and(|was| was != *roles));
        (called(&name), (gain, lose, other.count()))
    });
    counts.filter(|(_, counts)| *counts != (0, 0, 0)).collect()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    /// What is written of an organization asks for nothing when it is read again, whoever made it.
    #[test]
    fn an_exported_file_changes_nothing(files in some_files(), on in any::<u8>()) {
        let mut is = made_and_on(&files, on);
        let text = write(&is);
        for allow_remove in [false, true] {
            let planned = plan(&is, &Wanted { allow_remove, ..wanted(&text) });
            prop_assert!(planned.steps.is_empty(), "{:#?}\n{text}", planned.steps);
            prop_assert!(planned.tells.is_empty() && planned.tells.left.is_empty());
            prop_assert!(planned.tells.effects.is_empty() && !planned.tells.takes_away);
        }
        // With another file for a part of it, that part is said to be the other's.
        is.marks.clear();
        prop_assert_eq!(shown(&apply(&is, &wanted(&text))), text);
    }

    /// An organization that is made from nothing out of what was written of another is the same.
    #[test]
    fn an_exported_file_makes_the_same_again(files in some_files()) {
        let text = write(&made(&files));
        prop_assert_eq!(shown(&applied(&nothing(), &owners_by_id(&text))), text);
    }

    /// Every step of a plan can be done where it comes, all of them make what the file asks for, and
    /// what is said of who gains and loses is what comes of it.
    #[test]
    fn a_plan_does_what_it_says(
        files in some_files(), on in any::<u8>(), last in prop::collection::vec(any::<u8>(), 260),
    ) {
        let was = made_and_on(&files, on);
        let text = file(&mut Picks(last.iter()));
        for wanted in [removing(&text), wanted(&text), letting_go(&text)] {
            let Ok(planned) = try_plan(&was, &wanted) else { continue };
            let is = apply(&was, &wanted);
            let mut names = differences(&was, &is);
            for effect in &planned.tells.effects {
                let counts = (effect.gain.count, effect.lose.count, effect.other_roles.count);
                prop_assert_eq!(names.remove(&effect.name), Some(counts), "{}\n{}", effect.name, text);
            }
            prop_assert!(names.is_empty(), "{names:?} is not told of\n{text}");
            prop_assert_eq!(planned.tells.is_empty(), planned.steps.is_empty());
            let takes = planned.steps.iter().any(hallkeep_core::Step::takes_away);
            prop_assert_eq!(planned.tells.takes_away, takes || stops_something(&was, &is), "{}", text);
            if !wanted.allow_remove {
                let lost = names.values().map(|(_, lose, _)| lose).sum::<usize>();
                prop_assert_eq!(lost, 0);
            }
            // Asked again, there is nothing left to do.
            let again = plan(&is, &wanted);
            prop_assert!(again.steps.is_empty(), "{:#?}\n{text}", again.steps);
            prop_assert_eq!(again.tells.takes_up, 0);
            prop_assert!(again.tells.lets_go.is_empty());
            prop_assert_eq!(again.tells.left.len(), planned.tells.left.len());
        }
        // Removing can come later: it is the same as removing at once.
        let (first, then) = (wanted(&text), removing(&text));
        if try_plan(&was, &first).is_ok() && try_plan(&was, &then).is_ok() {
            let later = apply(&apply(&was, &first), &then);
            let at_once = apply(&was, &then);
            prop_assert_eq!(shown(&later), shown(&at_once), "{}", text);
            prop_assert_eq!(later.marks.len(), at_once.marks.len());
        }
    }

    /// What others lose and gain is said, and that they sign in in another way, with what they are called,
    /// and only then.
    #[test]
    fn what_it_means_for_others_is_said(
        first in prop::collection::vec(any::<u8>(), 200),
        last in prop::collection::vec(any::<u8>(), 200),
        open in prop::collection::vec(any::<bool>(), 8),
    ) {
        let mut was = made(&[first]);
        let mut others = ["Beta", "Gamma"].map(|title| Other {
            title: title.to_owned(),
            access: BTreeSet::new(),
        });
        let ids: Vec<_> = was.apps.keys().copied().collect();
        for (number, _) in open.iter().enumerate().filter(|(_, open)| **open) {
            if let Some(app) = ids.get(number / 2) {
                others[number % 2].is_given(&mut was, *app);
            }
        }
        let text = file(&mut Picks(last.iter()));
        for wanted in [removing(&text), wanted(&text)] {
            let Ok(planned) = try_plan(&was, &wanted) else { continue };
            let is = apply(&was, &wanted);
            for other in &others {
                let named = |apps: BTreeSet<AppId>| -> BTreeSet<String> {
                    apps.iter().map(|app| was.apps[app].row.name.name.clone()).collect()
                };
                let said = |of: fn(&There) -> bool| -> BTreeSet<String> {
                    let all = planned.tells.elsewhere.iter();
                    let all = all.filter(|one| one.first.contains(&other.title) && of(&one.what));
                    all.map(|one| one.name.clone()).collect()
                };
                let lost = named(other.loses(&was, &is));
                let mut lose = said(|what| matches!(what, There::Lose | There::LoseRole(_)));
                lose.retain(|name| is_on(&was, name));
                prop_assert_eq!(&lose, &lost, "{}\n{}", other.title, text);
                prop_assert!(lost.is_empty() || planned.tells.takes_away);
                let gain = said(|what| *what == There::Gain);
                prop_assert_eq!(gain, named(other.gains(&was, &is)), "{}\n{}", other.title, text);
                let there = other.access.iter().map(|(app, ..)| *app);
                let other_way = there.filter(|app| {
                    let now = is.apps.get(app);
                    now.is_some_and(|now| signs_in_by(now) != signs_in_by(&was.apps[app]))
                });
                let whole = said(|what| matches!(what, There::Lose | There::Gain));
                let other_way = &named(other_way.collect()) - &whole;
                prop_assert_eq!(said(|what| *what == There::SignInChanges), other_way, "{}", text);
            }
        }
    }

    /// The same is worked out from the same, or a plan could never be applied.
    #[test]
    fn a_plan_comes_out_the_same_twice(files in some_files(), last in prop::collection::vec(any::<u8>(), 200)) {
        let was = made(&files);
        let wanted = removing(&file(&mut Picks(last.iter())));
        let twice = [try_plan(&was, &wanted), try_plan(&was.clone(), &wanted)];
        let twice = twice.map(|one| one.map(|planned| (planned.tells, planned.seen)));
        prop_assert_eq!(&twice[0], &twice[1]);
    }
}

/// So that the tests above are about something.
#[test]
fn most_files_fit() {
    let mut fit = 0;
    for seed in 0..200_u64 {
        let mut state = seed + 1;
        let picks = std::iter::repeat_with(|| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as u8
        });
        let picks: Vec<Vec<u8>> = picks
            .take(400)
            .collect::<Vec<_>>()
            .chunks(200)
            .map(<[u8]>::to_vec)
            .collect();
        let was = made(&picks[..1]);
        fit += usize::from(try_plan(&was, &removing(&file(&mut Picks(picks[1].iter())))).is_ok());
    }
    assert!(fit > 100, "{fit} of 200");
}

/// Whether an app that is still there cannot do what it could, by what it is before and after.
fn stops_something(was: &hallkeep_core::Setup, is: &hallkeep_core::Setup) -> bool {
    was.apps.iter().any(|(id, was)| {
        let after = is.apps.get(id).and_then(|there| there.own.as_ref());
        let (Some(was), Some(is)) = (&was.own, after) else {
            return false;
        };
        let checks = (&was.front_check, &is.front_check);
        let refuses = matches!(checks, (Some(was), Some(is))
            if is.check.refuse_sent_headers && !was.check.refuse_sent_headers);
        if let (Some(was), Some(is)) = (was.app.saml(), is.app.saml()) {
            let at = |saml: &SamlConnection| -> BTreeSet<String> {
                saml.addresses
                    .iter()
                    .map(|one| one.address.clone())
                    .collect()
            };
            let told = |saml: &SamlConnection| -> BTreeSet<String> {
                saml.attributes
                    .iter()
                    .map(|one| format!("{one:?}"))
                    .collect()
            };
            let known = |saml: &SamlConnection| -> BTreeSet<[u8; 32]> {
                saml.certificates
                    .iter()
                    .map(|one| one.fingerprint)
                    .collect()
            };
            return (&was.id, was.signed, &was.naming) != (&is.id, is.signed, &is.naming)
                || !at(was).is_subset(&at(is))
                || !told(was).is_subset(&told(is))
                || !known(was).is_subset(&known(is))
                || (is.checks_requests && !was.checks_requests)
                || (was.answers_anyway && !is.answers_anyway);
        }
        let (was, is) = (was.app.oidc().unwrap(), is.app.oidc().unwrap());
        let kept = |was: &[String], is: &[String]| was.iter().all(|one| is.contains(one));
        refuses
            || !kept(&was.redirect_addresses, &is.redirect_addresses)
            || !kept(&was.logout_addresses, &is.logout_addresses)
            || (was.offline_access && !is.offline_access)
            || (was.groups_in_id_token && !is.groups_in_id_token)
            || (was.profile_in_id_token && !is.profile_in_id_token)
            || (was.tell_sign_out_address.is_some() && is.tell_sign_out_address.is_none())
            || (!was.pkce_required && is.pkce_required)
    })
}
