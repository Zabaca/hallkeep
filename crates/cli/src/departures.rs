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
            ("operator", _) => "whoever runs Hallkeep".to_owned(),
            (kind, name) => format!("the {kind} {name}"),
        };
        format!(
            "{who} ({}) left the organization at {}. {by} ended it, and they open none of its apps any more. To have them back, invite them again.",
            text(report, "/person/address"),
            time(report, "/at"),
        )
    } else {
        format!(
            "This is what ends when {who} ({}) leaves.",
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
    let rows = apps.iter().map(|app| {
        let last = match time(app, "/last_opened_at") {
            never if never.is_empty() => "not in the log".to_owned(),
            last => last,
        };
        [
            text(app, "/title"),
            text(app, "/name"),
            last,
            through(app),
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
    (!rows.is_empty()).then(|| {
        format!(
            "Keys that they made stop working. Where an agent is still needed, make it a new one with \"hallkeep key create\".\n\n{}",
            table(["AGENT", "KEY"], rows)
        )
    })
}
