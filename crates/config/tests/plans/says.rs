//! What a plan says of particular files.

use std::collections::BTreeSet;

use hallkeep_core::provisioning::{Closing, Connection, Ways};
use hallkeep_core::*;

use crate::model::*;

const SMALL: &str = r#"
[groups.staff]
title = "Staff"
external_id = "crm-1"
members = ["bo@example.com", "cy@example.com"]
[groups.ops]
members = ["cy@example.com", "di@example.com"]
[apps.wiki]
title = "Wiki"
redirect_addresses = ["https://wiki.example.com/back"]
roles = { admin = "Admin", reader = "Reader" }
access = ["staff", { to = "ops", role = "admin" }, "ed@example.com"]
secret = { variable = "WIKI" }
[apps.docs]
access = ["ops"]
[apps.docs.front_check]
host = "docs.example.com"
proxy_key = { variable = "DOCS" }
"#;

fn small() -> Setup {
    applied(&nothing(), SMALL)
}

/// An entry on one line.
fn line(entry: &PlanEntry) -> String {
    let mut line = format!("{:?} {:?} {}", entry.does, entry.kind, entry.at);
    if let Some(of) = &entry.of {
        line += &format!(" of {of}");
    }
    if let Some(role) = &entry.role {
        line += &format!(" as {role}");
    }
    for change in &entry.changes {
        line += &format!(
            ", {} \"{}\" to \"{}\"",
            change.field, change.from, change.to
        );
    }
    if !entry.who.is_empty() {
        line += &format!(": {}", names(&entry.who));
    }
    line
}

fn names(who: &[About]) -> String {
    let names = who.iter().map(|one| match one {
        About::Group { name, .. } => name.clone(),
        About::Person { address, .. } => address.replace("@example.com", ""),
    });
    names.collect::<Vec<_>>().join(" ")
}

fn lines(entries: &[PlanEntry]) -> Vec<String> {
    entries.iter().map(line).collect()
}

fn effects(tells: &Tells) -> Vec<String> {
    let line = |effect: &Effect| {
        let part = |what, people: &People| {
            if people.count == 0 {
                String::new()
            } else {
                format!(" {what} {}", names(&people.who))
            }
        };
        let (gain, lose) = (part("gain", &effect.gain), part("lose", &effect.lose));
        format!(
            "{}{gain}{lose}{}",
            effect.name,
            part("other", &effect.other_roles)
        )
    };
    tells.effects.iter().map(line).collect()
}

/// What each file does to the small organization, with removing allowed.
fn does(text: &str) -> (Vec<String>, Vec<String>) {
    let tells = plan(&small(), &removing(text)).tells;
    (lines(&tells.changes), effects(&tells))
}

/// The file of the small organization with something else in it.
fn with(from: &str, to: &str) -> String {
    assert!(SMALL.contains(from), "{from}");
    SMALL.replace(from, to)
}

fn faults(setup: &Setup, wanted: &Wanted) -> Vec<(u32, String, Misfit)> {
    let Err(PlanFailure::Misfits(faults)) = try_plan(setup, wanted) else {
        panic!("it fits");
    };
    assert_eq!(faults.first.len(), faults.count);
    let faults = faults.first.into_iter();
    faults.map(|one| (one.spot.line, one.at, one.why)).collect()
}

fn fault(text: &str) -> (u32, String, Misfit) {
    let mut all = faults(&small(), &removing(text));
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

#[test]
fn a_first_file_says_all_that_it_makes() {
    let tells = plan(&nothing(), &wanted(SMALL)).tells;
    assert_eq!(
        lines(&tells.changes),
        [
            "Add Group groups.staff, external_id \"\" to \"crm-1\"",
            "Add GroupMembers groups.staff.members: bo cy",
            "Add Group groups.ops",
            "Add GroupMembers groups.ops.members: cy di",
            "Add App apps.wiki, redirect_addresses \"\" to \"https://wiki.example.com/back\"",
            "Add AppRole apps.wiki.roles.admin of Wiki",
            "Add AppRole apps.wiki.roles.reader of Wiki",
            "Add Access apps.wiki.access: staff ed",
            "Add Access apps.wiki.access as admin: ops",
            "Add App apps.docs",
            "Add FrontCheck apps.docs.front_check, host \"\" to \"docs.example.com\"",
            "Add Access apps.docs.access: ops",
        ]
    );
    assert_eq!(
        effects(&tells),
        ["docs gain cy di", "wiki gain bo cy di ed"]
    );
    assert!(tells.without_secret.is_empty() && tells.without_access.is_empty());
    assert!(tells.without_proxy_key.is_empty());
    assert_eq!(
        (tells.takes_up, tells.takes_away, tells.needs_owner),
        (5, false, false)
    );
}

/// Each setting of a new app that is not as usual is told.
#[test]
fn a_new_app_is_told_with_all_that_is_its_own() {
    let text = r#"
[apps.new]
enabled = false
launch_address = "https://new.example.com/"
redirect_addresses = ["https://new.example.com/back"]
logout_addresses = ["https://new.example.com/bye"]
pkce_required = false
groups_in_id_token = true
profile_in_id_token = true
offline_access = true
outlasts_sign_out = true
tell_sign_out_address = "https://new.example.com/told"
"#;
    let told = plan(&nothing(), &wanted(text)).tells.changes;
    let fields: Vec<_> = told[0].changes.iter().map(|one| &*one.field).collect();
    let mut expected: Vec<_> = text
        .lines()
        .filter_map(|line| line.split_once(" = "))
        .collect();
    assert_eq!(expected.len(), 10);
    for (name, is) in &mut expected {
        *is = is.trim_matches(['[', ']', '"']);
        let one = told[0].changes.iter().find(|one| one.field == *name);
        assert_eq!(one.map(|one| &*one.to), Some(*is), "{name}: {fields:?}");
    }
    assert_eq!(fields.len(), 10);
    // All that is wrong with one is told at once.
    let text = "[apps.new]\naccess = [\"stuff\"]";
    let whys = faults(&nothing(), &wanted(text));
    let whys: Vec<_> = whys.into_iter().map(|(_, _, why)| why).collect();
    assert_eq!(
        whys,
        [
            Misfit::NoAddress,
            Misfit::NoGroup("stuff".into(), Vec::new())
        ]
    );
}

/// What was forgotten is told, and only where it matters.
#[test]
fn a_new_app_without_access_or_a_secret_is_told() {
    let new = |more: &str| {
        let text =
            format!("[apps.new]\nredirect_addresses = [\"https://new.example.com/\"]\n{more}");
        let tells = plan(&small(), &wanted(&text)).tells;
        (tells.without_access.len(), tells.without_secret.len())
    };
    assert_eq!(new(""), (1, 1));
    assert_eq!(new("access = [\"staff\"]"), (0, 1));
    // An empty group opens nothing.
    assert_eq!(new("access = [\"none\"]\n[groups.none]"), (1, 1));
    assert_eq!(new("enabled = false"), (0, 1));
    assert_eq!(new("public = true"), (1, 0));
    assert_eq!(new("secret = { variable = \"NEW\" }"), (1, 0));
    let checked = "[apps.new.front_check]\nhost = \"new.example.com\"";
    let tells = plan(&small(), &wanted(checked)).tells;
    assert_eq!(
        (tells.without_secret.len(), tells.without_proxy_key.len()),
        (0, 1)
    );
}

/// Each change alone, as one line, and what it means for people.
#[test]
fn each_change_is_told_with_what_it_means_for_people() {
    for (text, says, means) in [
        (SMALL.to_owned(), vec![], vec![]),
        // Settings.
        (
            format!("{SMALL}[organization]\naudit_kept_days = 400\ntitle = \"New\""),
            vec![
                "Change Organization organization, title \"Example\" to \"New\", audit_kept_days \"365\" to \"400\"",
            ],
            vec![],
        ),
        (
            format!("{SMALL}[rules]\nidle_minutes = 5"),
            vec!["Change SignInRules rules, idle_minutes \"1440\" to \"5\""],
            vec![],
        ),
        // Groups.
        (
            with("external_id = \"crm-1\"", "external_id = \"\""),
            vec!["Change Group groups.staff, external_id \"crm-1\" to \"\""],
            vec![],
        ),
        (
            with("[groups.ops]", "[groups.platform]\nrenamed_from = \"ops\"")
                .replace("\"ops\", role", "\"platform\", role")
                .replace("access = [\"ops\"]", "access = [\"platform\"]"),
            vec!["Change Group groups.platform, name \"ops\" to \"platform\""],
            vec![],
        ),
        (
            with("\"bo@example.com\", \"cy", "\"flo@example.com\", \"cy"),
            vec![
                "Add GroupMembers groups.staff.members: flo",
                "Remove GroupMembers groups.staff.members: bo",
            ],
            vec!["wiki gain flo lose bo"],
        ),
        // Someone who is in another group that has the app loses nothing but the role.
        (
            with("[\"cy@example.com\", \"di", "[\"di"),
            vec!["Remove GroupMembers groups.ops.members: cy"],
            vec!["docs lose cy", "wiki other cy"],
        ),
        // Apps.
        (
            with("title = \"Wiki\"", "title = \"Wiki\"\nenabled = false"),
            vec!["Change App apps.wiki, enabled \"true\" to \"false\""],
            vec!["wiki lose bo cy di ed"],
        ),
        (
            with(
                "title = \"Wiki\"",
                "title = \"Wiki\"\nlaunch_address = \"https://wiki.example.com/\"\noffline_access = true",
            ),
            vec![
                "Change App apps.wiki, launch_address \"\" to \"https://wiki.example.com/\", offline_access \"false\" to \"true\"",
            ],
            vec![],
        ),
        (
            with("\"WIKI\"", "\"OTHER\""),
            vec!["Change AppSecret apps.wiki.secret"],
            vec![],
        ),
        (
            with("\"DOCS\"", "\"OTHER\""),
            vec!["Change ProxyKey apps.docs.front_check.proxy_key"],
            vec![],
        ),
        (
            with(
                "host = \"docs",
                "refuse_sent_headers = false\nhost = \"pages",
            ),
            vec![
                "Change FrontCheck apps.docs.front_check, host \"docs.example.com\" to \"pages.example.com\", refuse_sent_headers \"true\" to \"false\"",
            ],
            vec![],
        ),
        (
            with(
                "host = \"docs",
                "proxy_networks = [\"192.0.2.0/24\"]\nhost = \"docs",
            ),
            vec![
                "Change FrontCheck apps.docs.front_check, proxy_networks \"\" to \"192.0.2.0/24\"",
            ],
            vec![],
        ),
        // Its own address follows from the host, before and after.
        (
            with(
                "[apps.docs.front_check]",
                "redirect_addresses = [\"https://a.example.com/\"]\n[apps.docs.front_check]",
            ),
            vec!["Change App apps.docs, redirect_addresses \"\" to \"https://a.example.com/\""],
            vec![],
        ),
        (
            with(
                "reader = \"Reader\"",
                "reader = \"All\", writer = \"Writer\"",
            ),
            vec![
                "Change AppRole apps.wiki.roles.reader of Wiki, title \"Reader\" to \"All\"",
                "Add AppRole apps.wiki.roles.writer of Wiki",
            ],
            vec![],
        ),
        (
            with(
                "reader = \"Reader\"",
                "all = { title = \"Reader\", renamed_from = \"reader\" }",
            ),
            vec!["Change AppRole apps.wiki.roles.all of Wiki, name \"reader\" to \"all\""],
            vec![],
        ),
        (
            with("admin = \"Admin\", ", "").replace(", role = \"admin\"", ""),
            vec![
                "Remove AppRole apps.wiki.roles.admin of Wiki",
                "Add Access apps.wiki.access: ops",
            ],
            vec!["wiki other cy di"],
        ),
        (
            with("role = \"admin\"", "role = \"reader\""),
            vec![
                "Add Access apps.wiki.access as reader: ops",
                "Remove Access apps.wiki.access as admin: ops",
            ],
            vec!["wiki other cy di"],
        ),
        // Inside Hallkeep.
        (
            format!(
                "{SMALL}[roles]\nadmin = [\"bo@example.com\"]\nowner = [\"ada@example.com\", \"cy@example.com\"]"
            ),
            vec!["Add Role roles.owner: cy", "Add Role roles.admin: bo"],
            vec![],
        ),
    ] {
        let (changes, effects) = does(&owners_by_id(&text));
        assert_eq!((changes, effects), (own(&says), own(&means)), "{text}");
    }
}

/// An app can be open to other organizations, whose people nobody here can count.
#[test]
fn what_it_means_for_others_is_said_with_their_names() {
    let mut was = small();
    let wiki = was
        .apps
        .values_mut()
        .find(|one| one.row.name.name == "wiki");
    let wiki = wiki.unwrap().own.as_mut().unwrap();
    wiki.open_to = (0..25)
        .map(|number| Mention {
            id: OrganizationId::from_uuid(uuid::Uuid::from_u128(1000 + number)),
            name: format!("other-{number}"),
            title: format!("Other {number}"),
        })
        .collect();
    let said = |wanted: &Wanted| {
        let tells = plan(&was, wanted).tells;
        let said = tells.elsewhere.into_iter();
        let said = said.map(|one| (one.name, one.what, one.count, one.first.len()));
        said.collect::<Vec<_>>()
    };
    let whole = [("wiki".to_owned(), There::Lose, 25, 20)];
    let off = with("title = \"Wiki\"", "title = \"Wiki\"\nenabled = false");
    assert_eq!(said(&wanted(&off)), whole);
    let without = SMALL.split("[apps.wiki]").next().unwrap();
    assert_eq!(said(&removing(without)), whole);
    let no_admin = with("admin = \"Admin\", ", "").replace(", role = \"admin\"", "");
    let role = There::LoseRole("admin".to_owned());
    let role = [("wiki".to_owned(), role, 25, 20)];
    assert_eq!(said(&removing(&no_admin)), role);
    // Nothing goes, or it is open to nobody else.
    assert_eq!(said(&wanted(&no_admin)), []);
    assert_eq!(said(&wanted(without)), []);
    assert_eq!(
        said(&removing(&with("access = [\"ops\"]", "enabled = false"))),
        []
    );
    // It is off, and the file turns it on.
    let on = with("title = \"Wiki\"", "title = \"Wiki\"\nenabled = true");
    assert_eq!(said(&wanted(&on)), []);
    let wiki = was.apps.values_mut();
    let wiki = { wiki }.find(|one| one.row.name.name == "wiki").unwrap();
    wiki.own.as_mut().unwrap().app.enabled = false;
    wiki.row.disabled_at = Some(time::OffsetDateTime::UNIX_EPOCH);
    let tells = plan(&was, &wanted(&on)).tells;
    let [there] = &tells.elsewhere[..] else {
        panic!("{tells:?}");
    };
    assert_eq!((&there.what, there.count), (&There::Gain, 25));
    assert!(!tells.takes_away);
    // The proxy before it shows another key.
    let mut was = small();
    let docs = was.apps.values_mut();
    let docs = { docs }.find(|one| one.row.name.name == "docs").unwrap();
    docs.own.as_mut().unwrap().open_to.push(Mention {
        id: OrganizationId::from_uuid(uuid::Uuid::from_u128(1000)),
        name: "other".to_owned(),
        title: "Other".to_owned(),
    });
    let tells = plan(&was, &wanted(&with("\"DOCS\"", "\"NEW\""))).tells;
    let said: Vec<_> = tells.elsewhere.iter().map(|one| &one.what).collect();
    assert_eq!(said, [&There::SignInChanges]);
}

fn own(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

/// What a file named and does not name any more goes only when that is allowed. Until then it stays, no
/// file sets it, and the plan says so.
#[test]
fn what_is_left_out_goes_only_when_that_is_allowed() {
    let less = r#"
[groups.staff]
members = ["cy@example.com"]
[apps.wiki]
roles = { admin = "Admin" }
access = ["staff"]
"#;
    let gone = [
        "Remove Group groups.ops",
        "Remove App apps.docs",
        "Remove GroupMembers groups.staff.members: bo",
        "Remove AppRole apps.wiki.roles.reader of Wiki",
        "Remove Access apps.wiki.access: ed",
        "Remove Access apps.wiki.access as admin: ops",
    ];
    let was = small();
    let kept = plan(&was, &wanted(less)).tells;
    assert!(kept.is_empty() && !kept.takes_away && kept.effects.is_empty());
    assert_eq!(
        BTreeSet::from_iter(lines(&kept.left)),
        BTreeSet::from_iter(own(&gone))
    );
    // It stays the file's, so each plan says so again, and it can be removed at any later time.
    assert!(kept.lets_go.is_empty());
    let is = apply(&was, &wanted(less));
    assert_eq!(is.marks, was.marks);
    assert_eq!(plan(&is, &wanted(less)).tells, kept);
    assert_eq!(
        plan(&is, &removing(less)).tells,
        plan(&was, &removing(less)).tells
    );

    // Its front check goes with the app, without a word of its own.
    let let_go = plan(&was, &letting_go(less)).tells;
    assert_eq!(let_go.lets_go, ["groups.ops", "apps.docs"]);
    assert!(let_go.is_empty() && !let_go.takes_away);
    assert_eq!(lines(&let_go.left).len(), 4, "of lists that it has still");
    let is = apply(&was, &letting_go(less));
    assert_eq!(is.marks.len(), 2, "{:?}", is.marks);
    assert_eq!(is.apps.len(), was.apps.len());
    // Nothing of that is this file's any more, so allowing it later does not remove it either.
    assert!(!lines(&plan(&is, &removing(less)).tells.changes).contains(&own(&gone)[1]));

    let tells = plan(&was, &removing(less)).tells;
    // The access of a group goes with the group.
    let (with_group, others) = (gone[5].to_owned(), own(&gone[..5]));
    assert_eq!(
        BTreeSet::from_iter(lines(&tells.changes)),
        BTreeSet::from_iter(others)
    );
    assert!(!lines(&tells.changes).contains(&with_group));
    assert_eq!(
        effects(&tells),
        ["docs lose cy di", "wiki lose bo di ed other cy"]
    );
    assert!(tells.takes_away && tells.left.is_empty() && tells.lets_go.is_empty());
}

/// What is in the log and older goes for good, so that is agreed to like every other removal.
#[test]
fn a_shorter_log_takes_something_away() {
    let text = format!("{SMALL}[organization]\naudit_kept_days = 90\ntitle = \"New\"");
    let title = "Change Organization organization, title \"Example\" to \"New\"";
    let days = "Change Organization organization, audit_kept_days \"365\" to \"90\"";
    let kept = plan(&small(), &wanted(&text)).tells;
    assert_eq!(lines(&kept.changes), [title]);
    assert_eq!(lines(&kept.left), [days]);
    assert!(!kept.takes_away && !kept.needs_owner);
    let is = apply(&small(), &wanted(&text));
    assert_eq!(is.settings.audit_kept_days, 365);
    assert_eq!(lines(&plan(&is, &wanted(&text)).tells.left), [days]);

    let tells = plan(&small(), &removing(&text)).tells;
    assert_eq!(lines(&tells.changes), [title, days]);
    assert!(tells.takes_away && tells.needs_owner && tells.left.is_empty());
    assert_eq!(applied(&small(), &text).settings.audit_kept_days, 90);
}

/// Every file can say which organization it is for.
#[test]
fn the_name_of_the_organization_alone_sets_nothing() {
    let guard = "[organization]\nname = \"example\"\n";
    let was = small();
    let is = applied(&was, &format!("{SMALL}{guard}"));
    assert_eq!(is.marks, was.marks);
    let other = Wanted {
        file: "b.toml".into(),
        ..wanted(&format!("{guard}title = \"New\""))
    };
    let is = apply(&is, &other);
    let again = plan(&is, &wanted(&format!("{SMALL}{guard}")));
    assert!(again.tells.is_empty() && again.tells.takes_up == 0);
}

/// A key does no more than whoever made it, so taking their role is told with the keys.
#[test]
fn keys_that_do_less_are_said_beforehand() {
    let list =
        |who: &str| format!("{SMALL}[roles]\nadmin = [{who}]\nauditor = [\"cy@example.com\"]");
    let mut was = applied(
        &small(),
        &list("\"bo@example.com\", \"cy@example.com\", \"di@example.com\""),
    );
    let mut key = |name: &str, role, of: &str| {
        let agent = Named {
            id: AgentId::new(),
            name: name.to_owned(),
        };
        was.keys.push(KeyThere {
            id: KeyId::new(),
            agent,
            role,
            goes_back_to: person_id(of),
        });
    };
    key("bo-admin", Role::Admin, "bo");
    key("bo-member", Role::Member, "bo");
    key("cy-admin", Role::Admin, "cy");
    key("cy-auditor", Role::Auditor, "cy");
    key("di-admin", Role::Admin, "di");
    let text = list("\"di@example.com\"");
    let said = |wanted: &Wanted| {
        let keys = plan(&was, wanted).tells.keys.into_iter();
        let mut keys: Vec<_> = keys.map(|key| (key.agent.name, key.role)).collect();
        keys.sort();
        keys
    };
    let less = [
        ("bo-admin".to_owned(), Some(Role::Member)),
        ("cy-admin".to_owned(), Some(Role::Auditor)),
    ];
    assert_eq!(said(&removing(&text)), less);
    assert_eq!(said(&wanted(&text)), []);
    // Whoever loses one role and is given a higher one loses nothing.
    let text = format!(
        "{SMALL}[roles]\nadmin = [\"di@example.com\", \"cy@example.com\"]\nauditor = [\"cy@example.com\"]\nowner = [\"ada@example.com\", \"bo@example.com\"]"
    );
    assert_eq!(said(&removing(&owners_by_id(&text))), []);
}

/// Whoever connects an app needs its client id next, which an app with a front check alone has no use
/// for.
#[test]
fn new_apps_that_sign_in_are_told_with_their_ids() {
    let text = "[apps.one]\nredirect_addresses = [\"https://one.example.com/b\"]\n[apps.two.front_check]\nhost = \"two.example.com\"";
    let planned = plan(&small(), &wanted(text));
    let added = planned.steps.iter().filter_map(|step| match step {
        Step::AddApp(id, new) if new.name == "one" => Some(id.to_string()),
        _ => None,
    });
    let made = planned.made.iter().map(|made| made.client_id.clone());
    assert_eq!(made.collect::<Vec<_>>(), added.collect::<Vec<_>>());
    assert_eq!(planned.made[0].name, "one");
    assert!(planned.tells.made.is_empty(), "each plan would be another");
}

/// What there is always one of stays as it is, and no file sets it any more.
#[test]
fn what_cannot_go_is_let_go_of() {
    let text = "[organization]\ntitle = \"New\"\n[rules]\nidle_minutes = 5\n[roles]\nadmin = [\"bo@example.com\"]";
    let was = applied(&small(), text);
    let tells = plan(&was, &removing(SMALL)).tells;
    assert_eq!(tells.lets_go, ["organization", "rules", "roles.admin"]);
}

/// The front check alone can go, when the app has another address to come back to.
#[test]
fn a_front_check_that_is_left_out_goes_when_that_is_allowed() {
    let both = "[apps.docs]\nredirect_addresses = [\"https://docs.example.com/b\"]\n[apps.docs.front_check]\nhost = \"docs.example.com\"";
    let was = applied(&nothing(), both);
    let less = both.split("[apps.docs.front_check]").next().unwrap();
    let kept = plan(&was, &wanted(less)).tells;
    assert_eq!(
        lines(&kept.left),
        ["Remove FrontCheck apps.docs.front_check"]
    );
    assert!(kept.lets_go.is_empty());
    let let_go = plan(&was, &letting_go(less)).tells;
    assert_eq!(let_go.lets_go, ["apps.docs.front_check"]);
    let tells = plan(&was, &removing(less)).tells;
    assert_eq!(
        lines(&tells.changes),
        ["Remove FrontCheck apps.docs.front_check"]
    );
    let is = applied(&was, less);
    let own = is.apps.values().next().unwrap().own.as_ref().unwrap();
    assert_eq!(
        own.app.oidc().unwrap().redirect_addresses,
        ["https://docs.example.com/b"]
    );

    let (line, at, why) = fault(&with(
        "[apps.docs.front_check]\nhost = \"docs.example.com\"\nproxy_key = { variable = \"DOCS\" }\n",
        "",
    ));
    assert_eq!(
        (line, &*at, why),
        (14, "apps.docs.redirect_addresses", Misfit::NoAddress)
    );
}

/// Someone who allows removing may not see that a group goes which the file still counts on.
#[test]
fn a_group_that_goes_cannot_be_given_access() {
    let text = "[apps.wiki]\naccess = [\"staff\"]";
    let why = Misfit::GroupGoes;
    assert_eq!(fault(text), (2, "apps.wiki.access".into(), why));
    // One that never was is told as that, also when others go.
    let text = "[apps.wiki]\naccess = [\"stuff\"]";
    let why = Misfit::NoGroup("stuff".into(), Vec::new());
    assert_eq!(fault(text), (2, "apps.wiki.access".into(), why));
}

#[test]
fn what_does_not_fit_is_told_where_it_stands() {
    let names = |names: &[&str]| own(names);
    for (text, line, at, why) in [
        (
            "[organization]\nname = \"other\"",
            2,
            "organization.name",
            Misfit::OtherOrganization("example".into()),
        ),
        (
            "[groups.staff]\nmembers = [\"gus@example.com\"]",
            2,
            "groups.staff.members",
            Misfit::NobodyHere("gus@example.com".into()),
        ),
        (
            "[apps.wiki]\naccess = [\"stuff\"]",
            2,
            "apps.wiki.access",
            Misfit::NoGroup("stuff".into(), names(&["ops", "staff"])),
        ),
        (
            "[apps.wiki]\naccess = [{ to = \"staff\", role = \"boss\" }]",
            2,
            "apps.wiki.access",
            Misfit::NoAppRole("boss".into(), names(&["admin", "reader"])),
        ),
        (
            "[apps.new]",
            1,
            "apps.new.redirect_addresses",
            Misfit::NoAddress,
        ),
        (
            "[apps.wiki.front_check]\nproxy_networks = []",
            1,
            "apps.wiki.front_check.host",
            Misfit::NoHost,
        ),
        (
            "[apps.wiki]\npublic = true",
            2,
            "apps.wiki.public",
            Misfit::PublicNeverChanges,
        ),
        (
            "[groups.a]\nrenamed_from = \"b\"",
            2,
            "groups.a.renamed_from",
            Misfit::NothingToRename,
        ),
        (
            "[groups.ops]\nrenamed_from = \"staff\"",
            2,
            "groups.ops.renamed_from",
            Misfit::BothNamesThere,
        ),
        (
            "[groups.ops]\nexternal_id = \"crm-1\"",
            2,
            "groups.ops.external_id",
            Misfit::OutsideIdTaken("staff".into()),
        ),
        (
            "[apps.new.front_check]\nhost = \"docs.example.com\"",
            2,
            "apps.new.front_check.host",
            Misfit::HostTaken("docs".into()),
        ),
        (
            "[opened_apps.0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e]",
            1,
            "opened_apps.0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
            Misfit::NoOpenedApp,
        ),
    ] {
        let mut faults = faults(&small(), &wanted(text));
        for (_, _, why) in &mut faults {
            if let Misfit::NoGroup(_, names) | Misfit::NoAppRole(_, names) = why {
                names.sort();
            }
        }
        assert_eq!(faults, [(line, at.to_owned(), why)], "{text}");
    }
}

/// Refusal: another file sets it already, and nothing is taken over without a word.
#[test]
fn two_files_cannot_set_one_thing() {
    let was = small();
    let other = |text: &str| Wanted {
        file: "b.toml".into(),
        ..removing(text)
    };
    let fault = faults(
        &was,
        &other("[apps.docs]\n[apps.docs.front_check]\n[groups.new]"),
    );
    let by = || Misfit::SetByFile("a.toml".into());
    assert_eq!(
        fault,
        [
            (1, "apps.docs".into(), by()),
            (2, "apps.docs.front_check".into(), by())
        ]
    );
    // Each has its own part, and what one leaves out the other never removes.
    let new = "[groups.new]\n[organization]\ntitle = \"Example\"\n[rules]\n[roles]\nadmin = []";
    let is = apply(&was, &other(new));
    assert_eq!(
        is.marks.values().filter(|file| *file == "b.toml").count(),
        4
    );
    assert!(
        plan(&is, &other(""))
            .tells
            .changes
            .iter()
            .all(|one| one.at == "groups.new")
    );
    assert!(plan(&is, &removing(SMALL)).steps.is_empty());
    for part in [
        "[organization]\ntitle = \"A\"",
        "[rules]",
        "[roles]\nadmin = []",
    ] {
        let fault = faults(&is, &wanted(part));
        assert_eq!(fault[0].2, Misfit::SetByFile("b.toml".into()), "{part}");
    }
    // A file that takes the place of another has all that the other set.
    let follows = Wanted {
        takes_over: Some("a.toml".into()),
        ..other(&format!("{SMALL}{new}"))
    };
    let tells = plan(&is, &follows).tells;
    assert_eq!((tells.is_empty(), tells.takes_up), (true, 0));
    assert_eq!(tells.takes_from, Some(("a.toml".to_owned(), 5)));
    assert!(
        apply(&is, &follows)
            .marks
            .values()
            .all(|file| file == "b.toml")
    );
}

/// Refusal: a change for once does nothing to what a file sets, and leaves no trace of itself in the
/// next plan of that file.
#[test]
fn a_change_for_once_is_no_files() {
    let was = small();
    let once = |text: &str| Wanted {
        file: "once".into(),
        once: true,
        ..removing(text)
    };
    let of_file = faults(&was, &once("[apps.docs]\ntitle = \"Other\"\n[groups.new]"));
    let kept = Misfit::KeptByFile("a.toml".into());
    assert_eq!(of_file, [(1, "apps.docs".into(), kept)]);
    // Named as it is, it is in nobody's way.
    let is = apply(
        &was,
        &once("[apps.docs]\n[groups.new]\n[roles]\nadmin = [\"bo@example.com\"]"),
    );
    assert!(is.groups.values().any(|one| one.group.name == "new"));
    assert_eq!(is.marks, was.marks);
    let next = |setup| plan(setup, &removing(SMALL)).tells;
    assert_eq!(next(&is), next(&was));
    // Nor does a file of the same name take it for its own.
    let named = Wanted {
        file: "once".into(),
        ..removing("")
    };
    assert!(plan(&is, &named).tells.is_empty());
}

/// Refusal: nobody would be left who can do everything. It is judged by the end, so an owner can be
/// named in the place of another.
#[test]
fn an_owner_is_left_in_the_end() {
    let nobody = removing("[roles]\nowner = []");
    assert_eq!(
        faults(&small(), &nobody),
        [(2, "roles.owner".into(), Misfit::NoOwnerLeft)]
    );
    let other = owners_by_id(&format!("{SMALL}[roles]\nowner = [\"bo@example.com\"]"));
    let other = removing(&other);
    let planned = plan(&small(), &other);
    assert!(planned.tells.needs_owner && planned.tells.takes_away);
    assert_eq!(
        lines(&planned.tells.changes)[..2],
        ["Add Role roles.owner: bo", "Remove Role roles.owner: ada"]
    );
    apply(&small(), &other);
}

/// Refusal: an admin chooses the address that somebody is shown with, so an address makes no owner. It
/// is enough for someone who is one, and for every other role.
#[test]
fn an_address_makes_no_owner() {
    let text =
        "[roles]\nadmin = [\"cy@example.com\"]\nowner = [\"Ada@example.com\", \"BO@example.com\"]";
    for one in [wanted(text), removing(text), letting_go(text)] {
        assert_eq!(
            faults(&small(), &one),
            [(
                3,
                "roles.owner".into(),
                Misfit::OwnerByAddress(person_id("bo"), "BO@example.com".into())
            )]
        );
    }
    let by_id = text.replace("BO@example.com", &person_id("bo").to_string());
    let is = applied(&small(), &by_id);
    // From then on the address is theirs, as far as an admin goes.
    assert!(plan(&is, &wanted(text)).tells.is_empty());
}

/// Refusal: an admin can bring back an owner who left, with the id from before, and a file that names it
/// was never told. Any way to name them is refused, until somebody made them an owner by hand.
#[test]
fn whoever_came_back_is_made_no_owner() {
    let mut was = small();
    let bo = person_id("bo");
    let there = was.people.get_mut(&bo).unwrap();
    there.came_back = Some(NOW);
    let text = format!("[roles]\nadmin = [\"{bo}\"]\nowner = [\"ada@example.com\", \"{bo}\"]");
    let by_address = text.replace(&format!("\", \"{bo}\""), "\", \"bo@example.com\"");
    for text in [&text, &by_address] {
        let why = Misfit::OwnerCameBack(bo, "BO".into(), NOW);
        assert_eq!(
            faults(&was, &wanted(text)),
            [(3, "roles.owner".into(), why)],
            "{text}"
        );
    }
    let there = was.people.get_mut(&bo).unwrap();
    there.roles.insert(Role::Owner);
    let tells = plan(&was, &wanted(&text)).tells;
    assert_eq!(lines(&tells.changes), ["Add Role roles.admin: bo"]);
}

/// Of several groups, the one that has the outside id is named.
#[test]
fn the_group_with_the_outside_id_is_named() {
    let ops = wanted("[groups.ops]\nexternal_id = \"crm-2\"");
    let was = apply(&small(), &ops);
    for (outside, has_it) in [("crm-1", "staff"), ("crm-2", "ops")] {
        let text = wanted(&format!("[groups.new]\nexternal_id = \"{outside}\""));
        let why = Misfit::OutsideIdTaken(has_it.into());
        assert_eq!(
            faults(&was, &text),
            [(2, "groups.new.external_id".into(), why)]
        );
    }
}

/// Only an owner does these, and an admin hears it when planning.
#[test]
fn what_only_an_owner_may_is_said() {
    let was = applied(
        &small(),
        &format!("{SMALL}[roles]\nadmin = [\"ada@example.com\", \"bo@example.com\"]"),
    );
    for (text, needs) in [
        ("[organization]\naudit_kept_days = 364", true),
        ("[organization]\naudit_kept_days = 366", false),
        ("[organization]\ntitle = \"New\"", false),
        (
            "[roles]\nowner = [\"ada@example.com\", \"bo@example.com\"]",
            true,
        ),
        ("[roles]\nhelper = [\"bo@example.com\"]", false),
        ("[roles]\nhelper = [\"ada@example.com\"]", true),
        ("[roles]\nadmin = [\"ada@example.com\"]", false),
        ("[roles]\nadmin = [\"bo@example.com\"]", true),
    ] {
        let tells = plan(&was, &removing(&owners_by_id(&format!("{SMALL}{text}")))).tells;
        assert!(!tells.is_empty(), "{text}");
        assert_eq!(tells.needs_owner, needs, "{text}");
    }
    let kept = plan(&was, &wanted("[roles]\nowner = []\nadmin = []")).tells;
    assert!(!kept.needs_owner && kept.is_empty());
}

/// A host or an outside id that goes from one to another is free when the other takes it.
#[test]
fn what_is_there_once_can_go_from_one_to_another() {
    let two = |one: &str, other: &str| {
        format!(
            "[apps.a.front_check]\nhost = \"{one}.example.com\"\n[apps.b.front_check]\nhost = \"{other}.example.com\"\n"
        )
    };
    let was = applied(&nothing(), &two("x", "y"));
    for (one, other) in [("y", "z"), ("z", "x")] {
        applied(&was, &two(one, other));
    }
    let (line, at, why) = faults(&was, &wanted(&two("y", "x"))).remove(0);
    assert_eq!((line, &*at), (1, "apps.a.front_check.host"));
    assert_eq!(why, Misfit::HostTaken("b".into()));
    let to_another = "[apps.b.front_check]\nhost = \"y.example.com\"\n[apps.c.front_check]\nhost = \"x.example.com\"";
    applied(&was, to_another);

    let ids = |one: &str, other: &str| {
        format!("[groups.a]\nexternal_id = \"{one}\"\n[groups.b]\nexternal_id = \"{other}\"")
    };
    let was = applied(&nothing(), &ids("1", "2"));
    for (one, other) in [("2", "1"), ("", "1"), ("2", "")] {
        let is = applied(&was, &ids(one, other));
        let groups: Vec<_> = is
            .groups
            .values()
            .map(|there| there.group.external_id.clone().unwrap_or_default())
            .collect();
        assert_eq!(
            BTreeSet::from_iter(groups),
            BTreeSet::from([one.to_owned(), other.to_owned()])
        );
    }
}

/// An address that two people here have in different capitals names neither. An id does.
#[test]
fn someone_is_named_for_certain() {
    let mut was = small();
    was.people.get_mut(&person_id("flo")).unwrap().address = "BO@example.com".into();
    let text = "[groups.new]\nmembers = [\"bo@example.com\"]";
    assert_eq!(
        faults(&was, &wanted(text)),
        [(
            2,
            "groups.new.members".into(),
            Misfit::SeveralHere("bo@example.com".into())
        )]
    );
    let by_id = text.replace("bo@example.com", &person_id("bo").to_string());
    assert_eq!(
        lines(&plan(&was, &wanted(&by_id)).tells.changes)[1],
        "Add GroupMembers groups.new.members: bo"
    );
    let written = hallkeep_config::write(&was);
    assert!(plan(&was, &wanted(&written)).steps.is_empty(), "{written}");
}

/// An app of another organization has only who can open it, and one that is closed takes nobody new.
#[test]
fn an_opened_app_has_access_alone() {
    let mut was = small();
    let id = AppId::new();
    let mut there = was.apps.values().next().unwrap().clone();
    let here = was.settings.organization.id;
    there.row.name = Mention {
        id,
        name: "wiki".into(),
        title: "Their \u{1b}wiki".into(),
    };
    there.row.owner = OrganizationId::new();
    there.own = None;
    there.owner_title = Some("Partner".into());
    there.grants.clear();
    was.apps.insert(id, there);
    let text = format!("[opened_apps.{id}]\naccess = [\"ops\"]");
    let planned = plan(&was, &wanted(&text));
    let changes = lines(&planned.tells.changes);
    assert_eq!(
        changes,
        [format!("Add Access opened_apps.{id}.access: ops")]
    );
    assert_eq!(effects(&planned.tells), ["wiki gain cy di"]);
    assert!(planned.marks.contains(&Mark::OpenedApp(id)));
    let written = hallkeep_config::write(&apply(&was, &wanted(&text)));
    assert!(
        written.contains(&format!(
            "# Their \u{fffd}wiki, an app of Partner\n[opened_apps.{id}]\naccess = [\"ops\"]"
        )),
        "{written}"
    );
    let is = apply(&was, &wanted(&text));
    let again = plan(&is, &wanted(&text)).tells;
    assert!(again.is_empty() && again.lets_go.is_empty());
    let gone = plan(&is, &wanted("")).tells.lets_go;
    assert_eq!(gone, [format!("opened_apps.{id}")]);
    // The short name in a file is of the organization's own apps alone.
    assert!(
        matches!(&plan(&was, &wanted("[apps.wiki]\ntitle = \"W\"")).steps[..], [Step::ChangeApp(app, _)] if *app != id)
    );

    was.apps.get_mut(&id).unwrap().row.serves.remove(&here);
    was.apps
        .get_mut(&id)
        .unwrap()
        .row
        .serves
        .insert(OrganizationId::new());
    let elsewhere = plan(&was, &wanted(&text));
    assert!(elsewhere.tells.effects.is_empty(), "nobody opens it");
    was.apps.get_mut(&id).unwrap().row.serves.clear();
    assert_eq!(
        faults(&was, &wanted(&text)),
        [(2, format!("opened_apps.{id}.access"), Misfit::NotOpenHere)]
    );
}

/// Rules that are stored and cannot be read let nobody in. A file that has all of them mends that.
#[test]
fn rules_that_cannot_be_read_are_given_whole() {
    let mut was = small();
    was.rules = Rules::read(&serde_json::json!({ "methods": "?" }));
    assert!(was.rules.fault().is_some());
    let part = wanted("[rules]\nidle_minutes = 5");
    assert_eq!(
        faults(&was, &part),
        [(1, "rules".into(), Misfit::RulesUnread)]
    );
    let written = hallkeep_config::write(&was);
    assert!(written.contains("cannot be read") && !written.contains("\n[rules]"));
    let whole = wanted(
        "[rules]\nmethods = [\"passkey\"]\nsecond_step = true\nidle_minutes = 5\nlongest_hours = 9",
    );
    let means = effects(&plan(&was, &whole).tells);
    assert_eq!(means, ["docs gain cy di", "wiki gain bo cy di ed"]);
}

/// Rules that let nobody in because of what the file does not say are refused with just that.
#[test]
fn rules_that_nobody_meets_are_named() {
    let mut was = small();
    was.rules.idle_minutes = 0;
    let part = wanted("[rules]\nlongest_hours = 9");
    let nobody = Misfit::RulesNobodyMeets(RulesFault::NoIdleTime);
    assert_eq!(faults(&was, &part), [(1, "rules".into(), nobody)]);
}

/// What the plan read is noted, so a change of any of it is seen when the plan is applied. What it did
/// not read can change.
#[test]
fn what_a_plan_rests_on_is_noted() {
    let was = small();
    let text = "[organization]\ntitle = \"Example\"\n[rules]\n[roles]\nadmin = [\"bo@example.com\"]\n[apps.wiki]\naccess = [\"staff\", { to = \"ops\", role = \"admin\" }]";
    let wanted = wanted(text);
    let seen = |setup: &Setup| plan(setup, &wanted).seen;
    let before = seen(&was);
    let changed = |change: &dyn Fn(&mut Setup)| {
        let mut is = was.clone();
        change(&mut is);
        let after = seen(&is);
        let names = after
            .iter()
            .filter(|(at, what)| before.get(*at) != Some(what));
        names.map(|(at, _)| at.clone()).collect::<Vec<_>>()
    };
    let group = |setup: &Setup, name: &str| {
        setup
            .groups
            .values()
            .find(|one| one.group.name == name)
            .unwrap()
            .group
            .id
    };
    let app = |setup: &Setup, name: &str| {
        setup
            .apps
            .values()
            .find(|one| one.row.name.name == name)
            .unwrap()
            .row
            .name
            .id
    };
    assert_eq!(changed(&|is| is.settings.version += 1), ["organization"]);
    assert_eq!(changed(&|is| is.rules.idle_minutes = 7), ["rules"]);
    assert_eq!(
        changed(&|is| {
            is.marks.insert(Mark::Rules, "a.toml".into());
        }),
        ["rules"]
    );
    assert_eq!(
        changed(&|is| {
            is.people
                .get_mut(&person_id("ed"))
                .unwrap()
                .roles
                .insert(Role::Admin);
        }),
        ["roles.admin"]
    );
    assert_eq!(
        changed(&|is| {
            is.groups
                .get_mut(&group(is, "staff"))
                .unwrap()
                .members
                .insert(person_id("ed"));
        }),
        ["groups.staff"]
    );
    assert_eq!(
        changed(&|is| {
            let wiki = is.apps.get_mut(&app(&was, "wiki")).unwrap();
            wiki.own.as_mut().unwrap().secret = None;
        }),
        ["apps.wiki"]
    );
    assert!(
        changed(&|is| {
            is.people
                .get_mut(&person_id("ed"))
                .unwrap()
                .roles
                .insert(Role::Helper);
        })
        .is_empty()
    );
    // Bo was Bo's address. When it is someone else's, that is another person.
    let bo = changed(&|is| {
        is.people.get_mut(&person_id("bo")).unwrap().address = "x@example.com".into();
        is.people.get_mut(&person_id("flo")).unwrap().address = "bo@example.com".into();
    });
    assert_eq!(bo, ["people.bo@example.com"]);
}

/// All of them are named.
#[test]
fn many_people_are_counted() {
    let mut was = nothing();
    for number in 0..50 {
        let person = PersonThere {
            name: format!("P{number}"),
            given_name: None,
            family_name: None,
            address: format!("p{number}@example.com"),
            roles: BTreeSet::new(),
            came_back: None,
        };
        was.people.insert(MembershipId::new(), person);
    }
    let all: Vec<_> = (0..50)
        .map(|number| format!("\"p{number}@example.com\""))
        .collect();
    let text = format!(
        "[groups.all]\nmembers = [{}]\n[apps.a]\nredirect_addresses = [\"https://a.example.com/\"]\naccess = [\"all\"]",
        all.join(",")
    );
    let tells = plan(&was, &wanted(&text)).tells;
    let gain = &tells.effects[0].gain;
    assert_eq!((gain.count, gain.who.len()), (50, 50));
    assert_eq!(tells.changes[1].who.len(), 50);
}

/// What an app is already counts for a file that does not say it.
#[test]
fn an_app_that_is_there_keeps_what_it_is() {
    let phone = "[apps.phone]\npublic = true\nenabled = false\nredirect_addresses = [\"com.example.phone:/back\"]\n";
    let was = applied(&nothing(), phone);
    let secret = "[apps.phone]\nsecret = { variable = \"PHONE\" }";
    let at = |name: &str| format!("apps.phone.{name}");
    assert_eq!(
        faults(&was, &wanted(secret)),
        [(2, at("secret"), Misfit::PublicHasNoSecret)]
    );
    let pkce = "[apps.phone]\npkce_required = false";
    assert_eq!(
        faults(&was, &wanted(pkce)),
        [(2, at("pkce_required"), Misfit::PublicNeedsPkce)]
    );
    // It is off, so nothing is taken from anyone when the file says so again.
    let tells = plan(&was, &wanted(&format!("{phone}title = \"Phone\""))).tells;
    assert_eq!(
        lines(&tells.changes),
        ["Change App apps.phone, title \"phone\" to \"Phone\""]
    );
    assert!(!tells.takes_away);

    // With a front check it needs no address, also where the file does not have the check.
    let docs = "[apps.docs]\nredirect_addresses = [\"https://a.example.com/\"]\n";
    let check = "[apps.docs.front_check]\nhost = \"docs.example.com\"";
    let was = applied(&nothing(), &format!("{docs}{check}"));
    assert!(plan(&was, &wanted(docs)).tells.is_empty());
    let mut none = wanted(docs);
    none.apps[0].redirect_addresses.as_mut().unwrap().is.clear();
    assert_eq!(plan(&was, &none).steps.len(), 1);
}

/// A new app that is public, off, or closed by a front check alone.
#[test]
fn a_new_app_is_as_the_file_says() {
    let text = r#"
[apps.phone]
public = true
enabled = false
redirect_addresses = ["com.example.phone:/back"]
access = ["ada@example.com"]
[apps.pages.front_check]
host = "pages.example.com"
refuse_sent_headers = false
"#;
    let planned = plan(&nothing(), &wanted(text));
    // It shows its secret to nobody.
    assert!(planned.tells.without_secret.is_empty());
    assert_eq!(planned.tells.without_access, ["pages"]);
    assert_eq!(planned.tells.without_proxy_key, ["pages"]);
    assert!(planned.tells.effects.is_empty(), "it is off");
    let is = apply(&nothing(), &wanted(text));
    let find = |name: &str| {
        is.apps
            .values()
            .find(|one| one.row.name.name == name)
            .unwrap()
    };
    let phone = find("phone").own.as_ref().unwrap();
    assert!(phone.app.oidc().unwrap().public && !phone.app.enabled && phone.secret.is_none());
    let pages = find("pages").own.as_ref().unwrap();
    assert_eq!(pages.secret, Some([0xee; 32]));
    let check = pages.front_check.as_ref().unwrap();
    assert_eq!(
        (check.proxy_key, check.check.refuse_sent_headers),
        ([0xee; 32], false)
    );
    assert!(pages.app.oidc().unwrap().redirect_addresses.is_empty());
    let back = "https://pages.example.com/_hallkeep/back";
    assert_eq!(
        pages.app.oidc().unwrap().front_check_address.as_deref(),
        Some(back)
    );
}

/// How a mark is stored, and read again.
#[test]
fn a_mark_is_read_as_it_was_stored() {
    let here = OrganizationId::new();
    let marks = [
        Mark::Organization,
        Mark::Rules,
        Mark::Role(Role::Owner),
        Mark::Role(Role::Auditor),
        Mark::Group(GroupId::new()),
        Mark::App(AppId::new()),
        Mark::FrontCheck(AppId::new()),
        Mark::OpenedApp(AppId::new()),
    ];
    let mut kinds = BTreeSet::new();
    for mark in marks {
        let (kind, id) = mark.stored(here);
        assert_eq!(Mark::read(&kind, id), Some(mark));
        assert!(
            kind.len() <= 40
                && kind
                    .bytes()
                    .all(|one| one.is_ascii_lowercase() || one == b'_')
        );
        kinds.insert(kind);
    }
    assert_eq!(kinds.len(), marks.len());
    assert_eq!(Mark::read("mail", here.as_uuid()), None);
    assert_eq!(Mark::read("role_boss", here.as_uuid()), None);
}

/// Whether a plan takes something away is also whether an app can go on as before, and not only whether
/// people can.
#[test]
fn what_an_app_can_do_no_more_counts_as_taken_away() {
    let app = |settings: &str| {
        format!("[apps.lamp]\nredirect_addresses = [\"https://a.example.com/\"]\n{settings}")
    };
    let check = "[apps.lamp.front_check]\nhost = \"lamp.example.com\"\n";
    for (more, less) in [
        (
            "offline_access = true".to_owned(),
            "offline_access = false".to_owned(),
        ),
        (
            "logout_addresses = [\"https://a.example.com/bye\"]".to_owned(),
            "logout_addresses = []".to_owned(),
        ),
        (
            "groups_in_id_token = true".to_owned(),
            "groups_in_id_token = false".to_owned(),
        ),
        (
            "profile_in_id_token = true".to_owned(),
            "profile_in_id_token = false".to_owned(),
        ),
        (
            "tell_sign_out_address = \"https://a.example.com/out\"".to_owned(),
            "tell_sign_out_address = \"\"".to_owned(),
        ),
        (
            "pkce_required = false".to_owned(),
            "pkce_required = true".to_owned(),
        ),
        (
            format!("{check}refuse_sent_headers = false"),
            format!("{check}refuse_sent_headers = true"),
        ),
    ] {
        let (more, less) = (app(&more), app(&less));
        for (was, becomes, takes) in [(&more, &less, true), (&less, &more, false)] {
            let tells = plan(&applied(&nothing(), was), &wanted(becomes)).tells;
            assert_eq!(tells.changes.len(), 1, "{becomes}");
            assert_eq!(tells.takes_away, takes, "{becomes}");
        }
    }
    let two = app("").replace("com/\"]", "com/\", \"https://b.example.com/\"]");
    let other = app("").replace("//a.", "//c.");
    for (was, becomes, takes) in [
        (&two, &app(""), true),
        (&app(""), &two, false),
        (&two, &other, true),
    ] {
        let tells = plan(&applied(&nothing(), was), &wanted(becomes)).tells;
        assert_eq!(tells.takes_away, takes, "{becomes}");
    }
    // Another title takes nothing.
    let title = plan(
        &applied(&nothing(), &two),
        &wanted(&format!("{two}title = \"New\"")),
    );
    assert!(!title.tells.takes_away);
}

/// It takes both settings to outlast signing out, so either can begin it.
#[test]
fn an_app_outlasts_signing_out_only_with_refresh_tokens() {
    let app = |(offline, outlasts): (bool, bool)| {
        format!(
            "[apps.lamp]\ntitle = \"Lamp\"\nredirect_addresses = [\"https://a.example.com/\"]
            offline_access = {offline}\noutlasts_sign_out = {outlasts}"
        )
    };
    let all = [(false, false), (false, true), (true, false), (true, true)];
    let new = all.map(|is| (None, is));
    let changed = all
        .into_iter()
        .flat_map(|was| all.map(|is| (Some(was), is)));
    for (was, is) in new.into_iter().chain(changed) {
        let before = was.map_or(nothing(), |was| applied(&nothing(), &app(was)));
        let said = plan(&before, &wanted(&app(is))).tells.outlasting;
        let expected = match (was == Some((true, true)), is) {
            (false, (true, true)) => Some(true),
            (true, (true, false)) => Some(false),
            _ => None,
        };
        let from_now_on: Vec<_> = said.iter().map(|one| one.from_now_on).collect();
        assert_eq!(from_now_on, Vec::from_iter(expected), "{was:?} {is:?}");
        assert!(
            said.iter()
                .all(|one| (&*one.name, &*one.title) == ("lamp", "Lamp"))
        );
    }
    // One that is new and off is told once.
    let off = format!("{}\nenabled = false", app((true, true)));
    let said = plan(&nothing(), &wanted(&off)).tells.outlasting;
    assert_eq!(said.len(), 1);
}

/// A file says somebody's first and last name, takes them away with empty text and leaves them when it
/// does not say them. It says nothing else of anybody.
#[test]
fn a_file_says_first_and_last_names() {
    let both = "[people.\"bo@example.com\"]\ngiven_name = \"Bo\"\nfamily_name = \"de la Cruz\"";
    let tells = plan(&nothing(), &wanted(both)).tells;
    assert_eq!(
        lines(&tells.changes),
        [
            "Change Person people.bo@example.com, given_name \"\" to \"Bo\", family_name \"\" to \"de la Cruz\""
        ]
    );
    assert!(!tells.takes_away && !tells.needs_owner);
    let is = applied(&nothing(), both);
    assert!(plan(&is, &wanted(both)).tells.changes.is_empty());
    // The one that it does not say stays.
    let one = "[people.\"BO@example.com\"]\ngiven_name = \"\"";
    let after = applied(&is, one);
    let bo = &after.people[&person_id("bo")];
    assert_eq!(
        (bo.given_name.as_deref(), bo.family_name.as_deref()),
        (None, Some("de la Cruz"))
    );
    // Neither leaving the person out nor their section empties anything.
    for text in ["", "[people.\"bo@example.com\"]"] {
        let planned = plan(&is, &removing(text));
        assert!(
            planned.tells.changes.is_empty() && planned.steps.is_empty(),
            "{text}"
        );
    }
    // An owner's is for an owner.
    let ada = format!("[people.{}]\ngiven_name = \"Ada\"", person_id("ada"));
    assert!(plan(&nothing(), &wanted(&ada)).tells.needs_owner);
}

/// Refusal: a file makes nobody, names each person once and changes no name that Hallkeep shows.
#[test]
fn a_file_makes_nobody_and_names_each_once() {
    let text = "[people.\"zoe@example.com\"]\ngiven_name = \"Zoe\"";
    let (_, at, why) = fault(text);
    assert_eq!(at, "people.zoe@example.com");
    assert!(matches!(why, Misfit::NobodyHere(_)), "{why:?}");
    let twice = format!(
        "[people.\"bo@example.com\"]\ngiven_name = \"Bo\"\n[people.{}]\ngiven_name = \"Robert\"",
        person_id("bo")
    );
    let (line, _, why) = fault(&twice);
    assert_eq!(
        (line, matches!(why, Misfit::PersonTwice(_))),
        (3, true),
        "{why:?}"
    );
    // Nor in a change for once, which takes nothing for a file.
    let once = Wanted {
        once: true,
        ..removing(&twice)
    };
    let said = faults(&small(), &once);
    assert!(
        matches!(said[..], [(3, _, Misfit::PersonTwice(_))]),
        "{said:?}"
    );
    for setting in ["name", "address", "roles"] {
        let text = format!("[people.\"bo@example.com\"]\n{setting} = \"x\"");
        let faults = try_wanted(&text).unwrap_err();
        assert_eq!(faults.first[0].code, hallkeep_config::Code::SettingUnknown);
    }
    // What cannot be seen is no name.
    let hidden = "[people.\"bo@example.com\"]\ngiven_name = \"\\u200B\"";
    assert!(try_wanted(hidden).is_err());
}

/// The small organization, whose wiki signs people in with SAML.
fn by_saml() -> Setup {
    let mut setup = small();
    let own = setup
        .apps
        .values_mut()
        .filter_map(|there| there.own.as_mut());
    let wiki = own.into_iter().find(|own| own.app.name == "wiki").unwrap();
    wiki.secret = None;
    wiki.app.connection = AppConnection::Saml(Box::new(SamlConnection {
        id: "https://wiki.example.com".to_owned(),
        addresses: vec![SamlAddress {
            address: "https://wiki.example.com/saml".to_owned(),
            number: None,
        }],
        certificates: Vec::new(),
        checks_requests: false,
        naming: SamlNaming {
            format: SamlNameFormat::Email,
            from: SamlNameFrom::Address,
            within: None,
            meant_for: None,
        },
        attributes: Vec::new(),
        signed: SamlSigned::Both,
        answers_anyway: false,
    }));
    setup
}

/// Taken for one with OpenID Connect, it would be told that it is connected, and nobody would get in.
#[test]
fn a_file_sets_nothing_of_openid_connect_for_an_app_with_saml() {
    for (line, name) in [
        ("public = true", "public"),
        ("public = false", "public"),
        (
            "redirect_addresses = [\"https://wiki.example.com/b\"]",
            "redirect_addresses",
        ),
        ("logout_addresses = []", "logout_addresses"),
        ("pkce_required = true", "pkce_required"),
        ("groups_in_id_token = false", "groups_in_id_token"),
        ("profile_in_id_token = false", "profile_in_id_token"),
        ("offline_access = false", "offline_access"),
        ("outlasts_sign_out = false", "outlasts_sign_out"),
        ("tell_sign_out_address = \"\"", "tell_sign_out_address"),
        ("secret = { variable = \"WIKI\" }", "secret"),
        (
            "front_check = { host = \"wiki.example.com\" }",
            "front_check",
        ),
    ] {
        let text = format!("[apps.wiki]\n{line}");
        let at = format!("apps.wiki.{name}");
        let told = faults(&by_saml(), &removing(&text)).into_iter();
        let told: Vec<_> = told.map(|(_, at, why)| (at, why)).collect();
        assert_eq!(told, [(at, Misfit::UsesSaml)], "{line}");
    }
}

/// A template of an app that is there says nothing of it, and where one with SAML leads no file can change.
#[test]
fn a_template_is_left_out_for_an_app_with_saml() {
    let text = "[apps.wiki]\ntemplate = \"grafana\"\nblanks = { app_url = \"wiki.example.com\" }";
    let tells = plan(&by_saml(), &wanted(text)).tells;
    assert_eq!(tells.changes, []);
    let left: Vec<_> = tells.templates_left.iter().collect();
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].name.as_str(), &left[0].elsewhere), ("wiki", &None));
}

/// What every app has is set by a file, and what the server writes of it changes nothing.
#[test]
fn a_file_sets_of_an_app_with_saml_what_every_app_has() {
    let was = by_saml();
    let text = "[apps.wiki]\ntitle = \"Notes\"\nenabled = false\nneeds_full_name = true\nlaunch_address = \"https://wiki.example.com/\"\naccess = [\"ops\"]\nroles = { boss = \"Boss\" }";
    let is = apply(&was, &wanted(text));
    let wiki = |setup: &Setup| {
        let mut own = setup.apps.values().filter_map(|there| there.own.as_ref());
        own.find(|own| own.app.name == "wiki").unwrap().app.clone()
    };
    let (before, after) = (wiki(&was), wiki(&is));
    assert_eq!(
        (&*after.title, after.enabled, after.needs_full_name),
        ("Notes", false, true)
    );
    assert_eq!(
        after.launch_address.as_deref(),
        Some("https://wiki.example.com/")
    );
    assert_eq!(after.connection, before.connection);

    let written = hallkeep_config::write(&is);
    let (_, of_wiki) = written.split_once("[apps.wiki]").unwrap();
    assert!(of_wiki.contains("[apps.wiki.saml]\nid = "), "{written}");
    for word in ["redirect_addresses", "pkce", "SECRET", "public"] {
        assert!(!of_wiki.contains(word), "{written}");
    }
    assert!(plan(&is, &wanted(&written)).tells.changes.is_empty());
}

/// An app that comes with nothing but what it needs, and one with all that there is.
#[test]
fn a_new_app_with_saml_is_told_with_all_that_is_its_own() {
    let usual = "[apps.notes]\naccess = [\"staff\"]\n[apps.notes.saml]\nid = \"https://notes.example.com\"\naddresses = [{ address = \"https://notes.example.com/saml\" }]\n";
    let planned = plan(&small(), &wanted(usual));
    assert!(planned.tells.adds_saml());
    assert!(!planned.tells.needs_owner && !planned.tells.takes_away);
    assert_eq!(planned.tells.made, []);
    assert_eq!(planned.tells.without_secret, Vec::<String>::new());
    assert_eq!(planned.to_count(), []);
    let told = lines(&planned.tells.changes);
    assert_eq!(
        told[0],
        "Add App apps.notes, saml.id \"\" to \"https://notes.example.com\", saml.addresses \"\" to \"https://notes.example.com/saml\""
    );
    assert!(planned.tells.changes[0].by_saml);
    let does = |planned: &Planned| {
        let one = &planned.tells.saml[..];
        assert_eq!(one.len(), 1, "{one:?}");
        (
            one[0].name.clone(),
            one[0].app.is_none(),
            one[0].does.clone(),
        )
    };
    assert_eq!(
        does(&planned),
        ("notes".to_owned(), true, SamlDoes::default())
    );

    let all = "[apps.notes]\ntitle = \"Notes\"\nenabled = false\nlaunch_address = \"https://notes.example.com/\"\n[apps.notes.saml]\nid = \"urn:notes\"\naddresses = [{ address = \"https://a.example.com\", number = 4 }, { address = \"https://b.example.com\" }]\ncertificates = [\"-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\"]\nchecks_requests = true\nnaming = { from = \"permanent_id\", within = \"urn:a\" }\nattributes = [{ name = \"mail\", from = \"address\" }]\nsigned = \"answer\"\nanswers_anyway = true\nanother_account = true\n"
        .replace("-----\nAQID\n-----", "-----\\nAQID\\n-----");
    let was = small();
    let planned = plan(&was, &wanted(&all));
    let is = apply(&was, &wanted(&all));
    let fields: Vec<_> = planned.tells.changes[0]
        .changes
        .iter()
        .map(|one| one.field.as_str())
        .collect();
    assert_eq!(
        fields,
        [
            "enabled",
            "launch_address",
            "saml.id",
            "saml.addresses",
            "saml.addresses.number",
            "saml.certificates",
            "saml.checks_requests",
            "saml.naming.format",
            "saml.naming.from",
            "saml.naming.within",
            "saml.attributes",
            "saml.signed",
            "saml.answers_anyway",
            "saml.another_account",
        ]
    );
    let notes = of(&is, "notes");
    let saml = notes.app.saml().unwrap();
    assert!(!notes.app.enabled && saml.checks_requests && saml.answers_anyway);
    assert_eq!(saml.naming.format, SamlNameFormat::Persistent);
    assert!(notes.said.another_account);

    // It was said once, so the file asks for nothing more, and what is written says that it was said.
    assert!(plan(&is, &wanted(&all)).tells.changes.is_empty());
    let written = hallkeep_config::write(&is);
    assert!(written.contains("# said again: another_account = true"));
    assert!(plan(&is, &wanted(&written)).tells.changes.is_empty());
}

fn of<'a>(setup: &'a Setup, name: &str) -> &'a OwnApp {
    let mut own = setup.apps.values().filter_map(|there| there.own.as_ref());
    own.find(|own| own.app.name == name).unwrap()
}

#[test]
fn a_new_app_with_saml_needs_an_id_and_an_address() {
    let told = faults(&small(), &wanted("[apps.notes.saml]\nsigned = \"both\""));
    let at = |name: &str| format!("apps.notes.saml.{name}");
    assert_eq!(
        told,
        [
            (1, at("id"), Misfit::NeededForSaml),
            (1, at("addresses"), Misfit::NeededForSaml)
        ]
    );
}

/// What it was is over for everybody who is in it, so nobody is to do that in passing.
#[test]
fn an_app_never_goes_from_openid_connect_to_saml() {
    let text = "[apps.wiki.saml]\nid = \"https://wiki.example.com\"\naddresses = [{ address = \"https://wiki.example.com/saml\" }]";
    assert_eq!(
        fault(text),
        (1, "apps.wiki.saml".to_owned(), Misfit::UsesOidc)
    );
    let docs = text.replace("wiki", "docs");
    assert_eq!(fault(&docs).2, Misfit::UsesOidc);
}

#[test]
fn requests_are_checked_only_against_a_certificate() {
    let at = "apps.wiki.saml.certificates".to_owned();
    let text = "[apps.wiki.saml]\nchecks_requests = true";
    let told = faults(&by_saml(), &wanted(text));
    assert_eq!(told, [(2, at.clone(), Misfit::NoSamlCertificate)]);

    let pem = "\"\"\"-----BEGIN CERTIFICATE-----\nAQID\n-----END CERTIFICATE-----\"\"\"";
    let with = format!("{text}\ncertificates = [{pem}]");
    let is = apply(&by_saml(), &wanted(&with));
    let none = "[apps.wiki.saml]\ncertificates = []";
    let told = faults(&is, &wanted(none));
    assert_eq!(told, [(2, at, Misfit::NoSamlCertificate)]);
}

/// What an admin said of the people of an app would come along to whatever has the new id.
#[test]
fn an_app_of_which_something_was_said_keeps_its_id() {
    let id = "[apps.wiki.saml]\nid = \"https://other.example.com\"";
    for said in [
        SamlSaid {
            has_own_ids: true,
            another_account: false,
            another_says_so: false,
        },
        SamlSaid {
            has_own_ids: false,
            another_account: true,
            another_says_so: false,
        },
    ] {
        let mut was = by_saml();
        let mut own = was.apps.values_mut().filter_map(|there| there.own.as_mut());
        own.find(|own| own.app.name == "wiki").unwrap().said = said;
        assert_eq!(
            faults(&was, &wanted(id)),
            [(2, "apps.wiki.saml.id".to_owned(), Misfit::SamlIdFixed)]
        );
        // The one that it has is no other.
        let same = "[apps.wiki.saml]\nid = \"https://wiki.example.com\"\nsigned = \"answer\"";
        assert_eq!(plan(&was, &wanted(same)).tells.changes.len(), 1);
    }
    assert_eq!(plan(&by_saml(), &wanted(id)).tells.changes.len(), 1);
}

/// Each step is done by itself, so an address is taken until the app that has it gave it up.
#[test]
fn two_apps_with_one_id_have_no_address_in_common() {
    let at = |app: &str, address: &str| {
        format!(
            "[apps.{app}.saml]\nid = \"https://wiki.example.com\"\naddresses = [{{ address = \"https://{address}.example.com/saml\" }}]\n"
        )
    };
    let taken = |line, app: &str, by: &str| {
        let at = format!("apps.{app}.saml.addresses");
        (line, at, Misfit::SamlAddressTaken(by.to_owned()))
    };
    assert_eq!(
        faults(&by_saml(), &wanted(&at("notes", "wiki"))),
        [taken(3, "notes", "wiki")]
    );
    // However the plan moves the one that has it.
    let moves = at("wiki", "new") + &at("notes", "wiki");
    assert_eq!(
        faults(&by_saml(), &wanted(&moves)),
        [taken(6, "notes", "wiki")]
    );
    // Two that both are new.
    let both = at("notes", "a") + &at("others", "a");
    let told = faults(&by_saml(), &wanted(&both));
    assert_eq!(
        told,
        [taken(3, "notes", "others"), taken(6, "others", "notes")]
    );
    // Or removes it.
    let mut was = by_saml();
    was.marks
        .insert(Mark::App(of(&was, "wiki").app.id), "a.toml".to_owned());
    let in_its_place = removing(&at("notes", "wiki"));
    assert_eq!(faults(&was, &in_its_place), [taken(3, "notes", "wiki")]);
    let is = apply(&by_saml(), &wanted(&at("notes", "notes")));
    assert_eq!(of(&is, "notes").app.saml().unwrap().addresses.len(), 1);
}

/// Apps with one id count as one, which whoever writes a file has to hear of whichever of them it makes.
#[test]
fn apps_that_get_the_id_of_others_are_told() {
    let of_wiki = "id = \"https://wiki.example.com\"\naddresses = [{ address = \"https://notes.example.com/saml\" }]\n";
    let new = format!("[apps.notes.saml]\n{of_wiki}");
    let same = |setup: &Setup, text: &str| -> Vec<(String, Vec<String>)> {
        let told = plan(setup, &wanted(text)).tells.saml.into_iter();
        told.map(|one| (one.name, one.does.same_id)).collect()
    };
    let one = |name: &str, titles: &[&str]| {
        let titles = titles.iter().map(|title| (*title).to_owned()).collect();
        (name.to_owned(), titles)
    };
    assert_eq!(same(&by_saml(), &new), [one("notes", &["Wiki"])]);
    // By the title that it has in the end.
    let titled = format!("[apps.wiki]\ntitle = \"The wiki\"\n{new}");
    assert_eq!(same(&by_saml(), &titled), [one("notes", &["The wiki"])]);
    let another = format!("{new}another_account = true\n");
    assert_eq!(same(&by_saml(), &another), [one("notes", &[])]);
    // Either of two can say it, whichever is made first.
    let beside = |name: &str, more: &str| {
        let text = new.replace("notes", name);
        format!("{text}{more}")
    };
    let says = "another_account = true\n";
    for (archive, notes) in [(says, ""), ("", says), (says, says)] {
        let both = beside("archive", archive) + &beside("notes", notes);
        let none = [one("archive", &[]), one("notes", &[])];
        let was = small();
        assert_eq!(same(&was, &both), none, "{archive:?} {notes:?}");
    }
    // One that gets it later. What had it before says nothing of that.
    let other = new.replace("//wiki.", "//other.");
    let was = apply(&by_saml(), &wanted(&other));
    assert_eq!(same(&was, &new), [one("notes", &["Wiki"])]);
    let is = apply(&was, &wanted(&new));
    assert_eq!(same(&is, &new), []);
    let signed = "[apps.notes.saml]\nsigned = \"answer\"";
    assert_eq!(same(&is, signed), [one("notes", &[])]);
}

/// It is a word about one moment. If it held for good, a third app with the id would be set apart unsaid.
#[test]
fn another_account_counts_only_with_a_new_id_or_address() {
    let alone = "[apps.wiki.saml]\nanother_account = true\n";
    assert_eq!(plan(&by_saml(), &wanted(alone)).tells.changes, []);
    let with = |line: &str| {
        let planned = plan(&by_saml(), &wanted(&format!("{alone}{line}")));
        let steps = planned.steps.iter().map(|step| match step {
            Step::ChangeSaml(_, change) => change.another_account,
            _ => panic!("{step:?}"),
        });
        assert_eq!(planned.tells.changes.len(), 1);
        steps.collect::<Vec<_>>()
    };
    assert_eq!(with("signed = \"answer\""), [false]);
    assert_eq!(with("id = \"urn:a\""), [true]);
    assert_eq!(
        with("addresses = [{ address = \"https://a.example.com\" }]"),
        [true]
    );
}

/// What a file changes of it is one entry, with whatever else of the app it changes, and says whether anybody
/// can lose something by it.
#[test]
fn a_changed_app_with_saml_is_told_once() {
    let text = "[apps.wiki]\ntitle = \"Notes\"\n[apps.wiki.saml]\nsigned = \"answer\"\nnaming = { from = \"permanent_id\" }";
    let planned = plan(&by_saml(), &wanted(text));
    assert_eq!(
        lines(&planned.tells.changes),
        [
            "Change App apps.wiki, title \"Wiki\" to \"Notes\", saml.naming.format \"email\" to \"persistent\", saml.naming.from \"address\" to \"permanent_id\", saml.signed \"both\" to \"answer\""
        ]
    );
    let steps = &planned.steps[..];
    assert!(
        matches!(steps, [Step::ChangeApp(..), Step::ChangeSaml(..)]),
        "{steps:?}"
    );
    // How many are called something else only the database knows.
    assert_eq!(planned.to_count().len(), 1);
    for (line, takes) in [
        ("signed = \"answer\"", true),
        ("answers_anyway = true", false),
        ("attributes = [{ name = \"a\", from = \"name\" }]", false),
        (
            "addresses = [{ address = \"https://wiki.example.com/saml\" }, { address = \"https://b.example.com\" }]",
            false,
        ),
        (
            "addresses = [{ address = \"https://b.example.com\" }]",
            true,
        ),
        ("id = \"urn:a\"", true),
        ("naming = { meant_for = \"urn:a\" }", true),
    ] {
        let tells = plan(&by_saml(), &wanted(&format!("[apps.wiki.saml]\n{line}"))).tells;
        assert_eq!(
            (tells.takes_away, tells.changes.len()),
            (takes, 1),
            "{line}"
        );
    }
    let nothing =
        "[apps.wiki.saml]\nsigned = \"both\"\nnaming = { from = \"address\", within = \"\" }";
    assert!(plan(&by_saml(), &wanted(nothing)).steps.is_empty());
}

/// The wiki, connected as most apps are.
fn provisioned() -> Setup {
    let mut setup = small();
    let own = setup
        .apps
        .values_mut()
        .filter_map(|there| there.own.as_mut());
    let wiki = own.into_iter().find(|own| own.app.name == "wiki").unwrap();
    wiki.provisioning = Some(Connection {
        address: "https://wiki.example.com/scim/v2".to_owned(),
        ways: Ways {
            groups: false,
            ..Ways::default()
        },
        closing: Closing::Deactivate,
        puts_right: false,
    });
    setup
}

/// What a file says of it is told and done, and the rest stays, also a way that the file was written before.
#[test]
fn a_file_says_how_accounts_in_an_app_are_looked_after() {
    let was = provisioned();
    let written = hallkeep_config::write(&was);
    assert!(plan(&was, &removing(&written)).tells.changes.is_empty());
    for (from, to) in [
        ("closing = \"deactivate\"", "closing = \"delete\""),
        ("puts_right = false", "puts_right = true"),
        ("external_ids = \"kept\"", "external_ids = \"not_kept\""),
        ("keeps_user_name = true", "keeps_user_name = false"),
        (
            "finds_by_external_id = true",
            "finds_by_external_id = false",
        ),
        (
            "finds_by_address = \"standard\"",
            "finds_by_address = \"never\"",
        ),
        ("changes = \"patch\"", "changes = \"put\""),
        (
            "closed_holds_address = true",
            "closed_holds_address = false",
        ),
        ("groups = false", "groups = true"),
        ("plain_json = false", "plain_json = true"),
    ] {
        let there = format!("\n{from}\n");
        assert_eq!(written.matches(&there).count(), 1, "{from} in {written}");
        // Without the line, whatever is there stays.
        let changed = written.replace(&there, &format!("\n{to}\n"));
        let is = apply(&was, &wanted(&changed));
        let without = wanted(&written.replace(&there, "\n"));
        assert!(plan(&is, &without).tells.changes.is_empty(), "{from}");
        let planned = plan(&was, &wanted(&changed));
        let [entry] = &planned.tells.changes[..] else {
            panic!("{:?}", planned.tells.changes);
        };
        let word = |text: &str| text.split_once(" = ").unwrap().1.replace('"', "");
        let name = from.split_once(' ').unwrap().0;
        assert_eq!(
            line(entry),
            format!(
                "Change App apps.wiki.provisioning, provisioning.{name} \"{}\" to \"{}\"",
                word(from),
                word(to)
            )
        );
        assert!(!planned.tells.takes_away && !planned.tells.needs_owner);
        assert_eq!(hallkeep_config::write(&is), changed);
    }
}

/// An app that nobody names any more, or whose table is gone, is looked after as before.
#[test]
fn no_file_ends_how_accounts_are_looked_after() {
    let written = hallkeep_config::write(&provisioned());
    let is = apply(&provisioned(), &removing(&written));
    let (before, rest) = written.split_once("\n[apps.wiki.provisioning]").unwrap();
    let after = rest.split_once("\n[").map_or("", |(_, after)| after);
    let without = format!("{before}\n[{after}");
    let without = without.trim_end_matches('[');
    let planned = plan(&is, &removing(without));
    assert_eq!(
        (planned.tells.changes, planned.tells.left),
        (vec![], vec![])
    );
}

/// Refusal R40. Either takes a token, with which Hallkeep would send to wherever the file says.
#[test]
fn a_file_connects_no_app_and_moves_none() {
    let at = "apps.wiki.provisioning".to_owned();
    let text = "[apps.wiki.provisioning]\nclosing = \"delete\"";
    let told = |setup: &Setup, text: &str| faults(setup, &wanted(text));
    assert_eq!(
        told(&small(), text),
        [(1, at.clone(), Misfit::NotProvisioned)]
    );
    let new = "[apps.new]\nredirect_addresses = [\"https://new.example.com/\"]\n[apps.new.provisioning]\naddress = \"https://new.example.com/scim\"";
    assert_eq!(
        told(&provisioned(), new),
        [(
            3,
            "apps.new.provisioning".to_owned(),
            Misfit::NotProvisioned
        )]
    );
    let here = "https://wiki.example.com/scim/v2";
    for other in [
        "https://other.example.com/scim/v2",
        "https://wiki.example.com/scim/v2?a=b",
        "https://wiki.example.com/other",
        "",
    ] {
        let text = format!("{text}\naddress = \"{other}\"");
        let moves = Misfit::ProvisionedElsewhere(here.to_owned());
        assert_eq!(
            told(&provisioned(), &text),
            [(3, format!("{at}.address"), moves)]
        );
    }
    let same = format!("{text}\naddress = \" {here} \"");
    assert_eq!(plan(&provisioned(), &wanted(&same)).steps.len(), 1);
}

/// The wiki with an organization that everybody who signs up goes into, as somebody made it by hand.
fn signed_up_to(there: SignUpThere) -> Setup {
    let mut is = small();
    let mut own = is.apps.values_mut().filter_map(|there| there.own.as_mut());
    own.find(|own| own.app.name == "wiki").unwrap().sign_up = there;
    is
}

fn sign_up(is_on: bool, domains: &[&str], waits: bool) -> SignUpThere {
    SignUpThere {
        is_on,
        has_organization: true,
        rules: SignUpRules {
            domains: domains.iter().map(|one| (*one).to_owned()).collect(),
            waits,
            own: false,
        },
    }
}

#[test]
fn a_file_says_who_can_sign_up_and_leaves_the_rest() {
    let on = signed_up_to(sign_up(true, &["a.example"], true));
    let says = |setup: &Setup, text: &str| {
        let wanted = wanted(&format!("[apps.wiki.sign_up]\n{text}"));
        let tells = plan(setup, &wanted).tells;
        let is = of(&apply(setup, &wanted), "wiki").sign_up.clone();
        (lines(&tells.changes), is, tells.takes_away)
    };
    let at = "Change App apps.wiki.sign_up";
    assert_eq!(says(&on, "").0, [""; 0]);
    let (told, is, takes) = says(&on, "domains = [\"B.example\", \"a.example\"]");
    assert_eq!(
        told,
        [format!(
            "{at}, sign_up.domains \"a.example\" to \"a.example b.example\""
        )]
    );
    assert_eq!(is, sign_up(true, &["a.example", "b.example"], true));
    assert!(!takes);
    // Off, with what is to hold once it is on again.
    let (told, is, takes) = says(&on, "open = false\nwaits = false");
    assert_eq!(
        told,
        [format!(
            "{at}, sign_up.open \"true\" to \"false\", sign_up.waits \"true\" to \"false\""
        )]
    );
    assert_eq!(is, sign_up(false, &["a.example"], false));
    assert!(takes);
    let (told, is, _) = says(&signed_up_to(is), "open = true");
    assert_eq!(told, [format!("{at}, sign_up.open \"false\" to \"true\"")]);
    assert_eq!(is, sign_up(true, &["a.example"], false));
    // An app of which nothing was ever set can be told who will be able to.
    let (_, is, _) = says(&small(), "open = false\nwaits = true");
    assert_eq!(is.rules, sign_up(false, &[], true).rules);

    // What is written of it asks for nothing, and an app without it has nothing of it.
    let written = hallkeep_config::write(&on);
    let table = "[apps.wiki.sign_up]\nopen = true\ndomains = [\"a.example\"]\nwaits = true\n";
    assert!(written.contains(table), "{written}");
    assert_eq!(written.matches("sign_up").count(), 1);
    assert!(plan(&on, &wanted(&written)).tells.changes.is_empty());
}

#[test]
fn a_file_does_not_make_the_organization() {
    let text = "[apps.wiki.sign_up]\nopen = true";
    let at = "apps.wiki.sign_up.open".to_owned();
    let by_hand = Misfit::SignUpBegunByHand("wiki".to_owned());
    assert_eq!(fault(text), (2, at.clone(), by_hand));
    let new = "[apps.new]\nredirect_addresses = [\"https://new.example.com\"]\n[apps.new.sign_up]\nopen = true";
    assert_eq!(fault(new).2, Misfit::SignUpBegunByHand("new".to_owned()));

    for (domains, why) in [
        ("\"com\"", "no domain"),
        ("\"a.example\", \"A.example\"", "before"),
    ] {
        let faults =
            try_wanted(&format!("[apps.wiki.sign_up]\ndomains = [{domains}]")).unwrap_err();
        assert!(faults.first[0].detail.contains(why), "{faults:?}");
    }
}

fn owning(is_on: bool, has_organization: bool) -> SignUpThere {
    let mut there = sign_up(is_on, &[], false);
    there.has_organization = has_organization;
    there.rules.own = true;
    there
}

/// Refusal: each makes their own by a file that does not say that the app keeps its customers apart, each time that it
/// begins to hold, or that says that it does not.
#[test]
fn a_file_has_each_make_their_own_only_with_the_word_on_the_app() {
    let told = || {
        let roles = RolesTold {
            titles: ["Admin", "Reader"].map(str::to_owned).to_vec(),
            more: 0,
        };
        Misfit::HasToKeepApart(Box::new(("Wiki".to_owned(), roles)))
    };
    let on = || signed_up_to(sign_up(true, &[], false));
    let off = || signed_up_to(sign_up(false, &[], false));
    let own = |is_on| signed_up_to(owning(is_on, false));
    let word = "keeps_apart = true";
    for (is, says, at) in [
        (on(), "own = true", "own"),
        (off(), "own = true", "own"),
        (small(), "own = true\nopen = true", "own"),
        (on(), "own = true\nkeeps_apart = false", "own"),
        (own(false), "open = true", "open"),
        (own(false), "own = true\nopen = true", "open"),
    ] {
        let line = 2 + says.lines().position(|one| one.starts_with(at)).unwrap() as u32;
        let text = |more: &str| wanted(&format!("[apps.wiki.sign_up]\n{says}{more}"));
        let place = format!("apps.wiki.sign_up.{at}");
        assert_eq!(faults(&is, &text("")), [(line, place, told())], "{says}");
        if !says.contains("keeps_apart") {
            let is = apply(&is, &text(&format!("\n{word}")));
            assert!(of(&is, "wiki").sign_up.rules.own, "{says}");
        }
    }
    let on = own(true);
    let at = |part: &str| format!("apps.wiki.sign_up.{part}");
    let says = |text: &str| faults(&on, &wanted(&format!("[apps.wiki.sign_up]\n{text}")));
    let not = [(2, at("keeps_apart"), Misfit::DoesNotKeepApart)];
    assert_eq!(says("keeps_apart = false"), not);
    assert_eq!(
        says("waits = true"),
        [(2, at("waits"), Misfit::NobodySaysYes)]
    );
    // All of them into one takes an owner for it, which no file names.
    let by_hand = Misfit::SignUpBegunByHand("wiki".to_owned());
    assert_eq!(says("own = false"), [(2, at("own"), by_hand)]);
    // Turned off nothing has to be said, nor of the rest while it holds.
    for text in [
        "open = false",
        "own = false\nopen = false",
        "open = false\nkeeps_apart = false",
        "own = true\ndomains = [\"a.example\"]",
    ] {
        apply(&on, &wanted(&format!("[apps.wiki.sign_up]\n{text}")));
    }
    let mut theirs = small();
    theirs.made_by_signing_up = true;
    let text = format!("[apps.wiki.sign_up]\nown = true\nopen = true\n{word}");
    let why = Misfit::MadeBySigningUp;
    assert_eq!(faults(&theirs, &wanted(&text)), [(2, at("own"), why)]);
}

/// What is written of it asks for nothing, and says to whoever applies it elsewhere what else it takes.
#[test]
fn each_their_own_is_written_down_without_the_word() {
    for is_on in [true, false] {
        let mut there = owning(is_on, true);
        // It waits again only once all go into one.
        there.rules.waits = true;
        let is = signed_up_to(there);
        let written = hallkeep_config::write(&is);
        let table = "own = true\n";
        assert!(
            written.contains(table) && written.contains("say \"keeps_apart\" too"),
            "{written}"
        );
        assert!(!written.contains("waits") && !written.contains("keeps_apart ="));
        assert!(plan(&is, &wanted(&written)).tells.changes.is_empty());
    }
}

/// Whoever applies a plan by their own word has no page of a yes to read, so the plan names the roles.
#[test]
fn a_plan_names_the_roles_that_whoever_signs_up_can_take() {
    let taken = |setup: &Setup, text: &str| {
        let tells = plan(setup, &wanted(text)).tells;
        let one = |one: ToTake| (one.app, one.begins, one.roles.titles, one.roles.more);
        tells.to_take.into_iter().map(one).collect::<Vec<_>>()
    };
    let own = "[apps.wiki.sign_up]\nown = true\nopen = true\nkeeps_apart = true\n";
    let with = |more: &[&str]| {
        let all = ["Admin", "Reader"].iter().chain(more);
        all.map(|one| (*one).to_owned()).collect::<Vec<_>>()
    };
    let wiki = "Wiki".to_owned();
    assert_eq!(taken(&small(), own), [(wiki.clone(), true, with(&[]), 0)]);
    let more = "[apps.wiki.roles]\nadmin = \"Admin\"\nreader = \"Reader\"\nstaff = \"Staff\"\n";
    let both = format!("{own}{more}");
    assert_eq!(
        taken(&small(), &both),
        [(wiki.clone(), true, with(&["Staff"]), 0)]
    );
    let on = signed_up_to(owning(true, false));
    assert_eq!(
        taken(&on, more),
        [(wiki, false, vec!["Staff".to_owned()], 0)]
    );
    // Called something else it may be meant for somebody else.
    let other = "[apps.wiki.roles]\nadmin = \"Our staff\"\nreader = \"Reader\"\n";
    assert_eq!(
        taken(&on, other),
        [("Wiki".to_owned(), false, vec!["Our staff".to_owned()], 0)]
    );
    assert_eq!(
        taken(&on, "[apps.wiki.sign_up]\ndomains = [\"a.example\"]"),
        []
    );
    for off in [
        small(),
        signed_up_to(sign_up(true, &[], false)),
        signed_up_to(owning(false, true)),
    ] {
        assert_eq!(taken(&off, more), []);
    }
}

const LOGINS: &str = r#"
[rules]
methods = ["passkey"]
[outside_logins."Google"]
kind = "google"
client_id = "one"
[outside_logins."Work"]
kind = "open_id"
issuer = "https://login.example.com"
"#;

fn login(setup: &Setup, title: &str) -> OutsideLoginId {
    let mut all = setup.outside_logins.values();
    all.find(|one| one.title == title).unwrap().id
}

/// The file of the logins with something else in it.
fn login_with(from: &str, to: &str) -> String {
    assert!(LOGINS.contains(from), "{from}");
    LOGINS.replace(from, to)
}

/// Refusal: no file turns one on, whether it is there or not, and the plan has no step that could.
#[test]
fn no_file_turns_an_outside_login_on() {
    let text = login_with(
        "client_id = \"one\"\n",
        "client_id = \"one\"\nenabled = true\n",
    );
    let at = || "outside_logins.Google.enabled".to_owned();
    assert_eq!(
        faults(&nothing(), &wanted(&text)),
        [(7, at(), Misfit::LoginOnByOwner(None))]
    );
    let was = applied(&nothing(), LOGINS);
    let id = login(&was, "Google");
    assert_eq!(
        faults(&was, &wanted(&text)),
        [(7, at(), Misfit::LoginOnByOwner(Some(id)))]
    );
    // Once an owner did, the same file changes nothing.
    let is = turned_on(was, "Google");
    let methods = "[rules]\nmethods = [\"passkey\", \"outside_login\"]";
    let text = text.replace("[rules]\nmethods = [\"passkey\"]", methods);
    assert!(plan(&is, &removing(&text)).tells.is_empty());
    // However long ago it was tried, also when that would not do to turn it on now: what is written out fits.
    for tried_at in [None, Some(NOW - time::Duration::days(4000))] {
        let mut is = is.clone();
        is.outside_logins.get_mut(&id).unwrap().tried_at = tried_at;
        let written = hallkeep_config::write(&is);
        assert!(written.contains("enabled = true"), "{written}");
        assert!(plan(&is, &removing(&written)).tells.is_empty());
    }
}

/// It is said by name, with what becomes of the rules, and it takes something away.
#[test]
fn a_file_turns_an_outside_login_off() {
    let one_on = turned_on(applied(&nothing(), LOGINS), "Google");
    let off = login_with("client_id = \"one\"\n", "enabled = false\n").replace(
        "[rules]\nmethods = [\"passkey\"]\n",
        "[rules]\nidle_minutes = 7\n",
    );
    let planned = plan(&one_on, &wanted(&off));
    assert_eq!(
        lines(&planned.tells.changes),
        [
            "Change OutsideLogin outside_logins.Google, enabled \"true\" to \"false\"",
            "Change SignInRules rules, methods \"passkey, outside_login\" to \"passkey\", idle_minutes \"1440\" to \"7\"",
        ]
    );
    assert!(planned.tells.takes_away);
    // Without a word on the rules they follow all the same, and are said, and stay nobody's.
    let alone = "[outside_logins.Google]\nkind = \"google\"\nenabled = false\n";
    let mut unmarked = one_on.clone();
    unmarked.marks.clear();
    let planned = plan(&unmarked, &wanted(alone));
    assert_eq!(planned.steps.len(), 1);
    assert_eq!(
        lines(&planned.tells.changes)[1],
        "Change SignInRules rules, methods \"passkey, outside_login\" to \"passkey\""
    );
    let is = apply(&unmarked, &wanted(alone));
    assert!(!is.marks.contains_key(&Mark::Rules));
    // While another is on, the rules go on as they are.
    let both = turned_on(one_on, "Work");
    assert_eq!(lines(&plan(&both, &wanted(alone)).tells.changes).len(), 1);
}

/// Refusal: what would leave a login on that the rules do not take, or beside a second step that nobody who comes by
/// it is asked for.
#[test]
fn the_rules_of_a_file_go_with_the_logins_that_are_on() {
    let was = turned_on(applied(&nothing(), LOGINS), "Google");
    let rules = |line: &str| format!("[rules]\n{line}\n");
    let methods = |all: &str| rules(&format!("methods = [{all}]"));
    let refused = |text: &str| faults(&was, &wanted(text));
    assert_eq!(
        refused(&methods("\"passkey\"")),
        [(1, "rules.methods".into(), Misfit::OutsideStillOn)]
    );
    assert_eq!(
        refused(&rules("second_step = true")),
        [(1, "rules.second_step".into(), Misfit::SecondStepWithOutside)]
    );
    let off = "[outside_logins.Google]\nkind = \"google\"\nenabled = false\n";
    assert_eq!(
        refused(&format!(
            "{}{off}",
            methods("\"passkey\", \"outside_login\"")
        )),
        [(1, "rules.methods".into(), Misfit::OutsideGoesOff)]
    );
    // With the last one off in the same plan, both fit.
    let text = format!("[rules]\nmethods = [\"passkey\", \"password\"]\nsecond_step = true\n{off}");
    let is = apply(&was, &wanted(&text));
    assert!(is.rules.second_step && !is.rules.methods.contains(&Method::OutsideLogin));
}

/// One that is on stays what it is, until it is off. The same file can say that.
#[test]
fn an_outside_login_that_is_on_is_not_changed() {
    let was = turned_on(applied(&nothing(), LOGINS), "Google");
    let other = "[outside_logins.Google]\nkind = \"google\"\nclient_id = \"two\"\n";
    let why = Misfit::OutsideLogin(OutsideLoginFailure::IsOn);
    assert_eq!(
        faults(&was, &wanted(other)),
        [(1, "outside_logins.Google".into(), why)]
    );
    let planned = plan(&was, &wanted(&format!("{other}enabled = false\n")));
    // Off before it is changed.
    assert!(matches!(
        planned.steps.as_slice(),
        [Step::TurnOffOutsideLogin(_), Step::ChangeOutsideLogin(..)]
    ));
}

/// Refusal R69: a file says nothing anew of whom a login by SAML believes that is on, also where it is to go off in the
/// same file. What is there already fits, and so does all that lets nobody in.
#[test]
fn no_file_says_whom_a_login_by_saml_in_use_believes() {
    let file = |title: &str, more: &str, saml: &str| {
        format!(
            "[outside_logins.{title}]\nkind = \"saml\"\n{more}[outside_logins.{title}.saml]\n{saml}"
        )
    };
    let pem =
        |of: &str| format!("\"-----BEGIN CERTIFICATE-----\\n{of}\\n-----END CERTIFICATE-----\"");
    let certificates = |all: &[&str]| {
        let all: Vec<_> = all.iter().map(|one| pem(one)).collect();
        format!("certificates = [{}]\n", all.join(", "))
    };
    let at = |host: &str| format!("sign_in_address = \"https://{host}.example.com/in\"\n");
    let own = certificates(&["AQID"]) + &at("sso");
    let was = turned_on(applied(&nothing(), &file("S", "", &own)), "S");
    let why = Misfit::OutsideLogin(OutsideLoginFailure::NotByFile);
    for (saml, of) in [
        (certificates(&["AQID", "BAUG"]), "certificates"),
        (certificates(&["BAUG"]), "certificates"),
        ("certificates = []\n".to_owned(), "certificates"),
        (at("other"), "sign_in_address"),
    ] {
        for more in ["", "enabled = false\n"] {
            let text = file("S", more, &saml);
            let found = faults(&was, &wanted(&text));
            let line = if more.is_empty() { 4 } else { 5 };
            let place = format!("outside_logins.S.saml.{of}");
            assert_eq!(found, [(line, place, why.clone())], "{text}");
        }
    }
    let same = plan(&was, &wanted(&file("S", "", &own)));
    assert!(same.tells.is_empty(), "{:?}", same.steps);
    let more = own.clone() + "name_attribute = \"cn\"\n";
    let renamed = file("T", "renamed_from = \"S\"\n", &more);
    let is = apply(&was, &wanted(&renamed));
    let login = &is.outside_logins[&login(&is, "T")];
    assert!(login.on && login.kind.saml().unwrap().name_in.as_deref() == Some("cn"));
}

/// Refusal: it goes only when that is allowed, and only one that this file set.
#[test]
fn an_outside_login_that_is_left_out_goes_when_that_is_allowed() {
    let was = turned_on(applied(&nothing(), LOGINS), "Google");
    let left = plan(&was, &wanted("")).tells;
    assert!(left.changes.is_empty() && !left.takes_away);
    let names: Vec<_> = left.left.iter().map(|one| one.at.as_str()).collect();
    assert!(
        names.contains(&"outside_logins.Google") && names.contains(&"outside_logins.Work"),
        "{names:?}"
    );
    let planned = plan(&was, &removing(""));
    let told = lines(&planned.tells.changes);
    for line in [
        "Change OutsideLogin outside_logins.Google, enabled \"true\" to \"false\"",
        "Remove OutsideLogin outside_logins.Google",
        "Remove OutsideLogin outside_logins.Work",
    ] {
        assert!(told.contains(&line.to_owned()), "{told:?}");
    }
    assert!(planned.tells.takes_away);
    // Set by hand, or by another file, it is not this file's to remove.
    let mut by_hand = was.clone();
    by_hand.marks.clear();
    assert!(plan(&by_hand, &removing("")).tells.is_empty());
    let mut of_another = was;
    let marks = of_another.marks.values_mut();
    marks.for_each(|file| *file = "b.toml".into());
    assert!(plan(&of_another, &removing("")).tells.is_empty());
}

/// The title is what people read, so it can change while the login stays, with all who are connected to it.
#[test]
fn an_outside_login_keeps_its_id_under_a_new_title() {
    let was = applied(&nothing(), LOGINS);
    let id = login(&was, "Work");
    let renamed = login_with(
        "[outside_logins.\"Work\"]\n",
        "[outside_logins.\"The company\"]\nrenamed_from = \"Work\"\n",
    );
    let planned = plan(&was, &removing(&renamed));
    assert_eq!(
        lines(&planned.tells.changes),
        ["Change OutsideLogin outside_logins.\"The company\", title \"Work\" to \"The company\""]
    );
    let is = apply(&was, &removing(&renamed));
    assert_eq!(login(&is, "The company"), id);
    // By its id as well, and then nothing of the title is said.
    let by_id = login_with("\"Work\"", &format!("{id}"));
    assert!(plan(&was, &removing(&by_id)).tells.is_empty());
}

/// Refusal: a name that says several, one that is not there, one said twice, and what cannot be another.
#[test]
fn an_outside_login_that_does_not_fit_is_told_where_it_stands() {
    let mut was = applied(&nothing(), LOGINS);
    let of = |kind: &str, line: &str| format!("kind = \"{kind}\"\n{line}");
    let work = login(&was, "Work");
    let another = OutsideLoginId::new();
    let failure = Misfit::OutsideLogin;
    for (text, line, at, why) in [
        (
            format!("[outside_logins.{another}]\n{}", of("google", "")),
            1,
            format!("outside_logins.{another}"),
            Misfit::NoOutsideLogin,
        ),
        (
            format!(
                "[outside_logins.Work]\n{0}[outside_logins.{work}]\n{0}",
                of("open_id", "")
            ),
            3,
            format!("outside_logins.{work}"),
            Misfit::LoginTwice,
        ),
        (
            format!("[outside_logins.Work]\n{}", of("github", "")),
            2,
            "outside_logins.Work.kind".into(),
            Misfit::LoginOfKind(LoginKind::OpenId),
        ),
        (
            format!(
                "[outside_logins.Work]\n{}",
                of("open_id", "issuer = \"https://other.example.com\"\n")
            ),
            3,
            "outside_logins.Work.issuer".into(),
            failure(OutsideLoginFailure::AnotherServer),
        ),
        (
            format!(
                "[outside_logins.Work]\n{0}[outside_logins.New]\n{0}",
                of("open_id", "")
            ),
            3,
            "outside_logins.New.issuer".into(),
            Misfit::NeededForLogin,
        ),
        (
            format!(
                "[outside_logins.New]\n{}",
                of("google", "renamed_from = \"Never\"\n")
            ),
            3,
            "outside_logins.New.renamed_from".into(),
            Misfit::NothingToRename,
        ),
    ] {
        let told = faults(&was, &wanted(&text));
        assert_eq!(told, [(line, at, why)], "{text}");
    }
    let mut same = was.outside_logins[&work].clone();
    same.id = another;
    was.outside_logins.insert(another, same);
    let text = format!("[outside_logins.Work]\n{}", of("open_id", ""));
    let several = Misfit::SeveralLogins("Work".into());
    assert_eq!(
        faults(&was, &wanted(&text)),
        [(1, "outside_logins.Work".into(), several)]
    );
    // An export names each of the two by its id, and changes nothing.
    let text = hallkeep_config::write(&was);
    assert!(text.contains(&format!("[outside_logins.\"{another}\"]")));
    assert!(plan(&was, &wanted(&text)).tells.changes.is_empty());
}

/// Refusal: more than there can be, and two that are one server by SAML.
#[test]
fn the_logins_are_judged_together() {
    let many: String = (0..21)
        .map(|at| format!("[outside_logins.L{at}]\nkind = \"github\"\n"))
        .collect();
    let told = faults(&nothing(), &wanted(&many));
    assert_eq!(
        told,
        [(
            41,
            "outside_logins.L20".into(),
            Misfit::OutsideLogin(OutsideLoginFailure::TooMany)
        )]
    );
    let two = "[outside_logins.A]\nkind = \"saml\"\nissuer = \"urn:one\"\n[outside_logins.B]\nkind = \"saml\"\nissuer = \"urn:one\"\n";
    let same = Misfit::OutsideLogin(OutsideLoginFailure::SameServer);
    assert_eq!(
        faults(&nothing(), &wanted(two)),
        [(6, "outside_logins.B.issuer".into(), same)]
    );
    // One takes the place of another in one plan, where there is no room for both.
    let full: String = (0..20)
        .map(|at| format!("[outside_logins.L{at}]\nkind = \"github\"\n"))
        .collect();
    let was = applied(&nothing(), &full);
    let other = full.replace(
        "[outside_logins.L19]\nkind = \"github\"",
        "[outside_logins.Google]\nkind = \"google\"",
    );
    assert_eq!(apply(&was, &removing(&other)).outside_logins.len(), 20);
}

/// What a plan rests on is all that is set, and not when somebody last came by it or tried it.
#[test]
fn a_plan_outlasts_a_sign_in_by_an_outside_login() {
    let was = applied(&nothing(), LOGINS);
    let wanted = wanted(LOGINS);
    let seen = |setup: &Setup| plan(setup, &wanted).seen;
    let changed = |change: &dyn Fn(&mut OutsideLoginSettings)| {
        let mut is = was.clone();
        let id = login(&is, "Google");
        change(is.outside_logins.get_mut(&id).unwrap());
        seen(&is) != seen(&was)
    };
    assert!(!changed(&|is| is.tried_at = Some(NOW)));
    assert!(!changed(&|is| is.version += 1));
    assert!(!changed(&|is| is.has_secret = true));
    assert!(changed(&|is| is.client_id = None));
    assert!(changed(&|is| {
        is.only = Some(OnlyIf {
            claim: "hd".into(),
            is: "example.com".into(),
        });
        is.lets_in = LetsIn::Everybody;
    }));
    assert!(changed(&|is| is.on = true));
    // By SAML each sign-in is written down beside the certificate that it was taken by.
    let file = "[outside_logins.S]\nkind = \"saml\"\nsaml.certificates = [\"-----BEGIN CERTIFICATE-----\\nAQID\\n-----END CERTIFICATE-----\"]\n";
    let was = applied(&nothing(), file);
    let id = login(&was, "S");
    let seen = |change: &dyn Fn(&mut TheirCertificate)| {
        let mut is = was.clone();
        let login = is.outside_logins.get_mut(&id).unwrap();
        let OutsideKind::Saml(server) = &mut login.kind else {
            panic!("it speaks SAML")
        };
        change(&mut server.certificates[0]);
        plan(&is, &crate::model::wanted(file)).seen
    };
    let before = seen(&|_| {});
    assert_eq!(seen(&|one| one.last_signed_at = Some(NOW)), before);
    let robin = Named {
        id: MembershipId::new(),
        name: "Robin".to_owned(),
    };
    let set = |one: &mut TheirCertificate| {
        one.last_tried_by = Some(robin.clone());
        one.added_by = Some(WhoSet {
            by: Maker::Person(robin.clone()),
            on_word_of: None,
        });
    };
    assert_eq!(seen(&set), before);
    assert_ne!(seen(&|one| one.key = [7; 32]), before);
}

/// With everybody coming through Google, as an owner set it who is named.
fn only_by_google() -> (Setup, MembershipId) {
    let mut is = turned_on(applied(&nothing(), LOGINS), "Google");
    let named = MembershipId::new();
    is.rules.methods = [Method::OutsideLogin].into();
    is.rules.owners_with_passkey = [named].into();
    (is, named)
}

/// Refusal R19: rules by which nothing of a person's own opens anything, whichever logins are there, on or off. An owner
/// says so who shows that they get in all the same, and a file shows nothing.
#[test]
fn no_file_has_everybody_come_through_an_outside_login() {
    let off = applied(&nothing(), LOGINS);
    let on = turned_on(off.clone(), "Google");
    let mut with_app = off.clone();
    with_app.rules.methods.insert(Method::OutsideLoginOfApp);
    let (only, _) = only_by_google();
    let goes_off = "\n[outside_logins.Google]\nkind = \"google\"\nenabled = false";
    let outside = "\"outside_login\"";
    let of_app = "\"outside_login_of_app\"";
    let both = format!("{outside}, {of_app}");
    for (was, methods, more, why) in [
        (&nothing(), outside, "", Misfit::OnlyOutsideByOwner),
        (&off, outside, "", Misfit::OnlyOutsideByOwner),
        (&on, outside, "", Misfit::OnlyOutsideByOwner),
        (&on, outside, goes_off, Misfit::OnlyOutsideByOwner),
        (&only, outside, goes_off, Misfit::OnlyOutsideByOwner),
        (&with_app, outside, "", Misfit::OnlyOutsideByOwner),
        (&off, of_app, "", Misfit::OnlyLoginOfApp),
        (&with_app, of_app, "", Misfit::OnlyLoginOfApp),
        (&on, &both, "", Misfit::OnlyLoginOfApp),
        (&only, &both, "", Misfit::OnlyLoginOfApp),
    ] {
        let text = format!("[rules]\nmethods = [{methods}]\nsecond_step = false{more}");
        let told = faults(was, &wanted(&text));
        assert_eq!(told, [(1, "rules.methods".into(), why)], "{text}");
    }
}

/// What an owner set stays when it is written out and put in again, and the rest can change beside it.
#[test]
fn a_file_leaves_that_everybody_comes_through_an_outside_login() {
    let (is, named) = only_by_google();
    let written = hallkeep_config::write(&is);
    assert!(written.contains("methods = [\"outside_login\"]") && written.contains("No file does."));
    assert!(plan(&is, &removing(&written)).tells.is_empty());
    let sooner = written.replace("idle_minutes = 1440", "idle_minutes = 7");
    let then = apply(&is, &removing(&sooner));
    assert_eq!(
        (then.rules.idle_minutes, then.rules.owners_with_passkey),
        (7, [named].into())
    );
}

/// The way back when the other server is away: off with the login the usual ways count again, and nobody is named.
#[test]
fn a_file_turns_off_the_login_that_everybody_comes_through() {
    let (is, _) = only_by_google();
    let off = "[outside_logins.Google]\nkind = \"google\"\nenabled = false\n";
    let told = lines(&plan(&is, &wanted(off)).tells.changes);
    assert!(
        told[1].contains("methods \"outside_login\" to \"passkey, password\""),
        "{told:?}"
    );
    let then = apply(&is, &wanted(off)).rules;
    let usual = Rules::default();
    assert_eq!(
        (then.methods, then.second_step),
        (usual.methods, usual.second_step)
    );
    assert!(then.owners_with_passkey.is_empty());
    // With the app's login beside it, that one is not left alone.
    let mut is = is;
    is.rules.owners_with_passkey.clear();
    is.rules.methods.insert(Method::OutsideLoginOfApp);
    let then = apply(&is, &wanted(off)).rules.methods;
    let left = [Method::Passkey, Method::Password, Method::OutsideLoginOfApp];
    assert_eq!(then, left.into());
}

/// Refusal R51: what people of customers connected would go with it, unless the app goes as well.
#[test]
fn a_file_removes_no_login_that_is_open_to_customers() {
    let text =
        format!("{LOGINS}[apps.notes]\nredirect_addresses = [\"https://notes.example.com/\"]\n");
    let text = text.replace("[rules]\nmethods = [\"passkey\"]\n", "");
    let mut is = turned_on(applied(&nothing(), &text), "Google");
    let app = is
        .apps
        .values()
        .find_map(|there| there.own.as_ref())
        .unwrap();
    let app = Mention {
        id: app.app.id,
        name: app.app.name.clone(),
        title: app.app.title.clone(),
    };
    let id = login(&is, "Google");
    is.outside_logins.get_mut(&id).unwrap().customers_of = vec![app.clone()];
    let without = text.replace(
        "[outside_logins.\"Google\"]\nkind = \"google\"\nclient_id = \"one\"\n",
        "",
    );
    let open = Misfit::LoginOpenTo(id, app);
    assert_eq!(
        faults(&is, &removing(&without)),
        [(0, "outside_logins.Google".into(), open)]
    );
    // It is left as it is, turned off, or goes with the app.
    assert!(plan(&is, &wanted(&without)).tells.changes.is_empty());
    let off = text.replace(
        "client_id = \"one\"\n",
        "client_id = \"one\"\nenabled = false\n",
    );
    assert!(!apply(&is, &removing(&off)).outside_logins[&id].on);
    assert!(!apply(&is, &removing("")).outside_logins.contains_key(&id));
}

/// Refusal R51: somebody gave a login another title by hand, and the file has the one before. The login that people are
/// connected to is not listed for removal beside an empty one of its name.
#[test]
fn a_login_with_another_title_by_hand_is_not_added_again() {
    let mut is = applied(&nothing(), LOGINS);
    let (google, work) = (login(&is, "Google"), login(&is, "Work"));
    let title = |is: &mut Setup, id, title: &str| {
        is.outside_logins.get_mut(&id).unwrap().title = title.into();
    };
    title(&mut is, google, "Staff");
    let renamed = |all: &[&str]| {
        Misfit::LoginRenamed(
            all.iter()
                .map(|one| LoginCalled::Title((*one).into()))
                .collect(),
        )
    };
    let told = [(4, "outside_logins.Google".into(), renamed(&["Staff"]))];
    // Whether it may remove anything or not, and under another name of the file.
    assert_eq!(faults(&is, &wanted(LOGINS)), told);
    assert_eq!(faults(&is, &removing(LOGINS)), told);
    let moved = Wanted {
        file: "b.toml".into(),
        takes_over: Some(wanted(LOGINS).file),
        ..wanted(LOGINS)
    };
    assert_eq!(faults(&is, &moved), told);

    // Both things that it says to do keep the login.
    let kept = login_with("\"Google\"", "\"Staff\"");
    assert!(plan(&is, &removing(&kept)).tells.is_empty());
    let back = login_with("\"Google\"]", "\"Google\"]\nrenamed_from = \"Staff\"");
    assert_eq!(login(&apply(&is, &removing(&back)), "Google"), google);
    // And the third is for another one: first what was goes.
    let without = login_with(
        "[outside_logins.\"Google\"]\nkind = \"google\"\nclient_id = \"one\"\n",
        "",
    );
    let then = apply(&is, &removing(&without));
    assert_ne!(login(&apply(&then, &removing(LOGINS)), "Google"), google);

    // One that this file did not set is another one, as is one of another kind or at another server.
    let mark = Mark::OutsideLogin(google);
    for file in [None, Some("b.toml")] {
        let mut is = is.clone();
        is.marks.remove(&mark);
        is.marks.extend(file.map(|file| (mark, file.to_owned())));
        assert_eq!(apply(&is, &wanted(LOGINS)).outside_logins.len(), 3);
    }
    // Here Google was given its title in the file as well, and so was the other, under which it was not set up.
    let staff = "[outside_logins.Staff]\nkind = \"google\"\n";
    for other in [
        "[outside_logins.Work]\nkind = \"github\"\n",
        "[outside_logins.New]\nkind = \"open_id\"\nissuer = \"https://other.example.com\"\n",
    ] {
        let mut is = is.clone();
        title(&mut is, work, "Old");
        let then = apply(&is, &wanted(&format!("{staff}{other}")));
        assert_eq!(then.outside_logins.len(), 3, "{other}");
        assert_eq!(then.outside_logins[&work].title, "Old");
    }

    // Of two nobody but they can say which it was, and none is added either.
    let two = LOGINS.replace(
        "[outside_logins.\"Work\"]\n",
        "[outside_logins.\"Third\"]\nkind = \"google\"\n[outside_logins.\"Work\"]\n",
    );
    let mut is = applied(&nothing(), &two);
    for (was, now) in [("Google", "One"), ("Third", "Two")] {
        let id = login(&is, was);
        title(&mut is, id, now);
    }
    let told = faults(&is, &wanted(&two));
    let places: Vec<_> = told.iter().map(|one| one.1.as_str()).collect();
    assert_eq!(places, ["outside_logins.Google", "outside_logins.Third"]);
    assert_eq!(told[0].2, renamed(&["One", "Two"]));
}

/// A file that gives one login another title names it by that, so another one of its kind can come in the same plan.
#[test]
fn a_login_is_renamed_beside_a_new_one_of_its_kind() {
    let is = applied(&nothing(), LOGINS);
    let google = login(&is, "Google");
    let title = "[outside_logins.\"Google\"]\n";
    for (now, before) in [
        ("Staff", "Google".to_owned()),
        ("Staff", google.to_string()),
    ] {
        let both = format!(
            "[outside_logins.Partners]\nkind = \"google\"\n[outside_logins.{now}]\nrenamed_from = \"{before}\"\n"
        );
        let then = apply(&is, &removing(&login_with(title, &both)));
        assert_eq!(then.outside_logins.len(), 3);
        assert_eq!(login(&then, now), google);
        assert_ne!(login(&then, "Partners"), google);
    }
}
