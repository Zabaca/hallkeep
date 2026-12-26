//! What is said of somebody who leaves: before it, right after it and later.

use serde_json::Value;

use crate::server::Ask;
use crate::shown::{flag, items, joined, table, text, time};

/// Asks what would end if somebody left now.
pub fn before(person: &str) -> Ask<'_> {
    Ask::get(&["people", person, "departure"]).with("before", Some("true"))
}

/// The whole report. What is left to do comes first, because that is what somebody has to act on.
pub fn departure(report: &Value) -> String {
    let who = text(report, "/person/name");
    let has_left = !text(report, "/at").is_empty();
    let mut parts = vec![if has_left {
        let by = match (text(report, "/by/kind").as_str(), text(report, "/by/name")) {
            ("operator", _) => "Whoever runs Hallkeep".to_owned(),
            ("person", name) => name.to_owned(),
            (kind, name) => format!("The {kind} {name}"),
        };
        format!(
            "{who} ({}) left the organization at {}. {by} ended it, and they open none of its apps any more. To have them back, invite them again.",
            text(report, "/person/address"),
            time(report, "/at"),
        )
    } else {
        let you = if flag(report, "/person/is_you") {
            " That is you: you will not be able to undo it."
        } else {
            ""
        };
        format!(
            "This is what ends when {who} ({}) leaves.{you}",
            text(report, "/person/address")
        )
    }];
    parts.extend(apps(report));
    parts.extend(files(report));
    parts.extend(invitations(report));
    parts.extend(keys(report));
    let had = [
        ("the groups", joined_titles(report)),
        ("the roles", joined(report, "/roles", "")),
    ];
    for (what, had) in had {
        if !had.is_empty() {
            parts.push(format!(
                "They {} {what} {had}.",
                if has_left { "had" } else { "have" }
            ));
        }
    }
    if has_left {
        parts.push(format!(
            "An app that checks tokens by itself may accept theirs until {}. This report can be read until {}, with \"hallkeep person departure {}\".",
            time(report, "/tokens_until"),
            time(report, "/kept_until"),
            text(report, "/person/id"),
        ));
    }
    let unread = joined(report, "/unread", "");
    if !unread.is_empty() {
        parts.push(format!(
            "This is not complete. These could not be read in time: {unread}."
        ));
    }
    parts.join("\n\n")
}

fn joined_titles(report: &Value) -> String {
    let groups = items(report, "/groups").iter();
    let titles: Vec<_> = groups.map(|group| text(group, "/title")).collect();
    titles.join(", ")
}

fn apps(report: &Value) -> Option<String> {
    let since = time(report, "/log_since");
    let apps = items(report, "/apps");
    if apps.is_empty() {
        return Some(format!(
            "They could open no app, and the log has no sign-in of theirs since {since}."
        ));
    }
    let unread = |part: &str| items(report, "/unread").iter().any(|one| one == part);
    let rows = apps.iter().map(|app| {
        let last = match time(app, "/last_opened_at") {
            _ if unread("apps_opened") => "not read".to_owned(),
            never if never.is_empty() => "not in the log".to_owned(),
            last => last,
        };
        [
            text(app, "/title"),
            text(app, "/name"),
            last,
            if unread("access") {
                "not read".to_owned()
            } else {
                through(app)
            },
            sign_ins(app),
        ]
    });
    Some(format!(
        "Hallkeep sees no account inside an app. Look in each of these for theirs, and remove it there. The log goes back to {since}.\n\n{}",
        table(
            ["APP", "NAME", "LAST SIGNED IN", "ACCESS", "SIGN-INS"],
            rows.collect()
        )
    ))
}

/// By what they could open it.
fn through(app: &Value) -> String {
    if !flag(app, "/is_here") {
        return "app is gone".to_owned();
    }
    let access = items(app, "/access").iter();
    let mut ways: Vec<_> = access
        .map(|one| match text(one, "/group/name") {
            own if own.is_empty() => "own".to_owned(),
            group => format!("group {group}"),
        })
        .collect();
    ways.dedup();
    if ways.is_empty() {
        return "taken before".to_owned();
    }
    ways.join(", ")
}

fn sign_ins(app: &Value) -> String {
    let (at, why) = (time(app, "/sign_ins/at"), text(app, "/sign_ins/why"));
    let said = match text(app, "/sign_ins/state").as_str() {
        "unknown" => "not read".to_owned(),
        "none" => "none".to_owned(),
        "open" => "open".to_owned(),
        "ended" => "ended, app is not told".to_owned(),
        "telling" if why.is_empty() => "ended, app is being told".to_owned(),
        "telling" => format!("ended, app is being told. So far: {why}"),
        "told" => format!("ended, app told {at}"),
        "not_told" => format!("ended, app NOT told {at}: {why}"),
        other => other.to_owned(),
    };
    if flag(app, "/front_check") {
        format!("{said}; its proxy turns them away")
    } else {
        said
    }
}

fn files(report: &Value) -> Option<String> {
    let files = joined(report, "/files", "");
    (!files.is_empty()).then(|| {
        format!(
            "These configuration files name them, and the next plan of each is refused until they are out of it: {files}."
        )
    })
}

fn invitations(report: &Value) -> Option<String> {
    let invitations = items(report, "/invitations");
    let rows: Vec<_> = invitations
        .iter()
        .map(|one| [text(one, "/address"), text(one, "/id")])
        .collect();
    (!rows.is_empty()).then(|| {
        format!(
            "Invitations that they sent do nothing until somebody sends them again, with \"hallkeep invitation send-again\".\n\n{}",
            table(["TO", "ID"], rows)
        )
    })
}

fn keys(report: &Value) -> Option<String> {
    let rows: Vec<_> = items(report, "/keys")
        .iter()
        .map(|key| [text(key, "/agent/name"), text(key, "/id")])
        .collect();
    let yours = items(report, "/keys").iter();
    let yours = match yours.filter(|key| flag(key, "/is_yours")).count() {
        0 => "",
        _ => " The key that you use now is one of them.",
    };
    (!rows.is_empty()).then(|| {
        format!(
            "Keys that they made stop working.{yours} Where an agent is still needed, make it a new one with \"hallkeep key create\".\n\n{}",
            table(["AGENT", "KEY"], rows)
        )
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// All that can be in one, as whoever reads it sees it.
    #[test]
    fn a_report_says_first_what_somebody_has_to_do() {
        let app = |name: &str, access: Value, last: Value, state: Value, front: bool| {
            json!({
                "name": name.to_lowercase(), "title": name, "is_here": name != "Desk", "access": access,
                "last_opened_at": last, "sign_ins": state, "front_check": front, "account": "by_hand",
            })
        };
        let state =
            |state: &str, at: Value, why: Value| json!({ "state": state, "at": at, "why": why });
        let own = json!([{ "group": null, "role": null }]);
        let group = json!([{ "group": { "name": "staff" }, "role": "editor" }]);
        let (last, none) = (json!("2027-01-08T09:30:00Z"), Value::Null);
        let said = "The app answered with 500.";
        let mut report = json!({
            "person": { "id": "an-id", "name": "Ana Duarte", "address": "ana@example.com" },
            "at": "2027-01-10T14:03:11Z",
            "by": { "kind": "person", "name": "Robin Vega" },
            "roles": ["admin"],
            "groups": [{ "title": "Staff" }, { "title": "Office" }],
            "apps": [
                app("Books", own.clone(), last.clone(), state("ended", none.clone(), none.clone()), false),
                app("Crm", json!([]), last.clone(), state("none", none.clone(), none.clone()), false),
                app("Desk", json!([]), last.clone(), state("none", none.clone(), none.clone()), false),
                app("Forum", group.clone(), none.clone(), state("told", json!("2027-01-10T14:03:14Z"), none.clone()), false),
                app("Mail", group.clone(), last.clone(), state("telling", none.clone(), json!(said)), false),
                app("Shop", group.clone(), last.clone(), state("telling", none.clone(), none.clone()), false),
                app("Status", group.clone(), last.clone(), state("ended", none.clone(), none.clone()), true),
                app("Wiki", json!([own[0], group[0]]), last, state("not_told", json!("2027-01-11T14:03:14Z"), json!(said)), false),
            ],
            "tokens_until": "2027-01-10T14:08:11Z",
            "keys": [{ "id": "a-key", "agent": { "name": "deploy" } }],
            "invitations": [{ "id": "an-invitation", "address": "sam@example.com" }],
            "files": ["hallkeep.toml"],
            "log_since": "2026-01-10T00:00:00Z",
            "unread": ["keys"],
            "kept_until": "2028-01-10T14:03:11Z",
        });
        let expected = "Ana Duarte (ana@example.com) left the organization at 2027-01-10 14:03 UTC. Robin Vega ended it, and they open none of its apps any more. To have them back, invite them again.

Hallkeep sees no account inside an app. Look in each of these for theirs, and remove it there. The log goes back to 2026-01-10 00:00 UTC.

APP     NAME    LAST SIGNED IN        ACCESS            SIGN-INS
Books   books   2027-01-08 09:30 UTC  own               ended, app is not told
Crm     crm     2027-01-08 09:30 UTC  taken before      none
Desk    desk    2027-01-08 09:30 UTC  app is gone       none
Forum   forum   not in the log        group staff       ended, app told 2027-01-10 14:03 UTC
Mail    mail    2027-01-08 09:30 UTC  group staff       ended, app is being told. So far: The app answered with 500.
Shop    shop    2027-01-08 09:30 UTC  group staff       ended, app is being told
Status  status  2027-01-08 09:30 UTC  group staff       ended, app is not told; its proxy turns them away
Wiki    wiki    2027-01-08 09:30 UTC  own, group staff  ended, app NOT told 2027-01-11 14:03 UTC: The app answered with 500.

These configuration files name them, and the next plan of each is refused until they are out of it: hallkeep.toml.

Invitations that they sent do nothing until somebody sends them again, with \"hallkeep invitation send-again\".

TO               ID
sam@example.com  an-invitation

Keys that they made stop working. Where an agent is still needed, make it a new one with \"hallkeep key create\".

AGENT   KEY
deploy  a-key

They had the groups Staff, Office.

They had the roles admin.

An app that checks tokens by itself may accept theirs until 2027-01-10 14:08 UTC. This report can be read until 2028-01-10 14:03 UTC, with \"hallkeep person departure an-id\".

This is not complete. These could not be read in time: keys.";
        assert_eq!(departure(&report), expected);

        report["at"] = Value::Null;
        report["unread"] = json!([]);
        report["person"]["is_you"] = json!(true);
        report["keys"][0]["is_yours"] = json!(true);
        report["apps"] = json!([app(
            "Wiki",
            own,
            none.clone(),
            state("open", none.clone(), none),
            false
        )]);
        let before = departure(&report);
        assert!(
            before.contains("That is you: you will not be able to undo it."),
            "{before}"
        );
        assert!(
            before.contains("The key that you use now is one of them."),
            "{before}"
        );
        report["unread"] = json!(["access", "apps_opened"]);
        report["apps"][0]["sign_ins"]["state"] = json!("unknown");
        let little = departure(&report);
        assert!(
            little.contains("Wiki  wiki  not read        not read  not read"),
            "{little}"
        );
        assert!(before.starts_with("This is what ends when Ana Duarte (ana@example.com) leaves."));
        assert!(
            before.contains("wiki  not in the log  own     open"),
            "{before}"
        );
        assert!(before.contains("They have the roles admin."), "{before}");
        assert!(!before.contains("not complete") && !before.contains("can be read until"));
    }
}
