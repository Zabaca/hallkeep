//! What is said of somebody who leaves: before it, right after it and later.

use serde_json::Value;

use crate::problem::with_commands;
use crate::server::Ask;
use crate::shown::{flag, items, joined, table, text, time};

/// Asks what would end if somebody left now.
pub fn before(person: &str) -> Ask<'_> {
    Ask::get(&["people", person, "departure"]).with("before", Some("true"))
}

/// Whether a part of the report could not be read, so that nothing is said of it as if it were known.
fn lacks(report: &Value, part: &str) -> bool {
    items(report, "/unread").iter().any(|one| one == part)
}

/// Whether they left and belong here again. Then they may use all that they had in an app again.
fn is_back(report: &Value) -> bool {
    !text(report, "/at").is_empty() && flag(report, "/person/is_here")
}

/// Whether an account that is named here can be one that they keep, since that was not read.
fn may_keep(report: &Value) -> bool {
    lacks(report, "accounts") || lacks(report, "customers")
}

/// The whole report. What is left to do comes first, because that is what somebody has to act on.
pub fn departure(report: &Value) -> String {
    let had = if text(report, "/at").is_empty() {
        "have"
    } else {
        "had"
    };
    let mut parts = vec![first(report)];
    if flag(report, "/stops_your_key") {
        parts.push(format!(
            "The key that you use goes back to {}, so it {} with this.",
            text(report, "/person/name"),
            if had == "have" {
                "stops working"
            } else {
                "stopped working"
            }
        ));
    }
    parts.push(apps(report));
    // Whoever is back has that address, and has come in again.
    if !is_back(report) {
        parts.extend(next_holder(report));
        parts.extend(open_to_anybody(report));
    }
    parts.extend(logins(report));
    parts.extend(servers(report));
    parts.extend(files(report));
    parts.extend(invitations(report));
    parts.extend(keys(report));
    parts.extend(requests(report));
    parts.extend(ticks(report));
    let groups = items(report, "/groups").iter();
    let groups: Vec<_> = groups.map(|group| text(group, "/title")).collect();
    for (what, all) in [
        ("the groups", groups.join(", ")),
        ("the roles", joined(report, "/roles", "")),
    ] {
        if !all.is_empty() {
            parts.push(format!("They {had} {what} {all}."));
        }
    }
    if had == "had" {
        parts.push(format!(
            "An app that checks tokens by itself may accept theirs until {}.",
            time(report, "/tokens_until")
        ));
        let until = time(report, "/kept_until");
        parts.push(if until.is_empty() {
            "This report could not be written down, and nobody can read it again. Keep what is printed here."
                .to_owned()
        } else {
            format!(
                "This report can be read until {until}, with \"hallkeep person departure {}\".",
                text(report, "/person/id")
            )
        });
    }
    let unread = items(report, "/unread").iter();
    let unread: Vec<_> = unread.map(|part| said(&text(part, ""))).collect();
    if !unread.is_empty() {
        parts.push(format!(
            "This is not complete. Hallkeep does not know {}.",
            unread.join(", nor ")
        ));
    }
    parts.join("\n\n")
}

/// What a part is called for whoever reads the report.
fn said(part: &str) -> String {
    match part {
        "apps_opened" => "every app that they opened",
        "access" => "what they had access to, nor their groups",
        "sign_ins" => "what became of each sign-in of theirs",
        "keys" => "which keys they made",
        "requests" => "what their agents still waited for",
        "invitations" => "which invitations they sent",
        "logins" => "which logins rest on something that they put there",
        "files" => "whom every configuration file names",
        "customers" => "whether they are a customer of one of these apps",
        "accounts" => "what became of their accounts in apps",
        other => other,
    }
    .to_owned()
}

fn first(report: &Value) -> String {
    let who = format!(
        "{} ({})",
        text(report, "/person/name"),
        text(report, "/person/address")
    );
    let at = time(report, "/at");
    if at.is_empty() {
        return format!("This is what ends when {who} leaves.");
    }
    let by = match (text(report, "/by/kind").as_str(), text(report, "/by/name")) {
        ("operator", _) => "Whoever runs Hallkeep".to_owned(),
        ("person", name) => name,
        (kind, name) => format!("The {kind} {name}"),
    };
    let due = match time(report, "/due") {
        none if none.is_empty() => String::new(),
        due => format!(" by the date that was set, {due}"),
    };
    let left = format!("{who} left the organization at {at}. {by} ended it{due}");
    if !flag(report, "/person/is_here") {
        return format!(
            "{left}. As a member of it, Hallkeep lets them into no app any more. To have them back, invite them again."
        );
    }
    let since = match time(report, "/person/back_since") {
        unknown if unknown.is_empty() => String::new(),
        since => format!(" since {since}"),
    };
    format!(
        "{left}. They belong to it again{since}: this is about the time before, and says nothing of what they have now."
    )
}

fn apps(report: &Value) -> String {
    // Nothing when the log could not be read at all, and not only so far.
    let since = time(report, "/log_since");
    let is_before = text(report, "/at").is_empty();
    let (opened, access) = (lacks(report, "apps_opened"), lacks(report, "access"));
    let apps = items(report, "/apps");
    if apps.is_empty() {
        return match (opened, access) {
            (false, false) => format!(
                "They could open no app, and the log has no sign-in of theirs since {since}."
            ),
            (false, true) => format!(
                "The log has no sign-in of theirs since {since}. Which apps they could open is not known."
            ),
            (true, false) => {
                format!("They could open no app. {}", what_they_opened(&since, is_before))
            }
            (true, true) => {
                "Which apps they could open, or opened, is not known. Look in each app for an account of theirs."
                    .to_owned()
            }
        };
    }
    let rows = apps.iter().map(|app| {
        let last = match time(app, "/last_opened_at") {
            unknown if unknown.is_empty() && opened => "not known".to_owned(),
            never if never.is_empty() => "not in the log".to_owned(),
            last => last,
        };
        let through = if access {
            "not known".to_owned()
        } else {
            through(app)
        };
        [
            text(app, "/title"),
            text(app, "/name"),
            last,
            through,
            sign_ins(app, is_before),
        ]
    });
    let known = if opened {
        what_they_opened(&since, is_before)
    } else {
        format!("Sign-ins are known since {since}. That is as far as the log goes back.")
    };
    let mut said = format!(
        "{} {known}\n\n{}",
        what_to_do(report, apps),
        table(
            ["APP", "NAME", "LAST SIGNED IN", "ACCESS", "SIGN-INS"],
            rows.collect()
        )
    );
    if let Some(accounts) = accounts(apps, is_before) {
        said.push_str(&format!("\n\n{accounts}"));
    }
    if !is_back(report) && apps.iter().any(can_keep_them) {
        said.push_str("\n\nAn app that was not told can keep them signed in until it ends that itself. Sign them out there.");
    }
    said
}

/// What there is to do about their accounts, before each is said.
fn what_to_do(report: &Value, apps: &[Value]) -> String {
    let hand: Vec<_> = apps.iter().filter(|app| is_by_hand(app)).collect();
    if is_back(report) {
        return "They may use their accounts in these again. Remove none before you have asked them."
            .to_owned();
    }
    if !hand.is_empty() && may_keep(report) {
        return "Their account in any of these may be open, and it may be one that they keep: not all of that could be read. Look in each, and ask them before you remove one. \"hallkeep person departure\" reads it again once they have left."
            .to_owned();
    }
    let same = "If they have the app through another organization too, it is the same account. Ask them before you remove it.";
    if hand.len() == apps.len() {
        return format!(
            "Hallkeep sees no account inside an app. Look in each of these for theirs, and remove it there. {same}"
        );
    }
    if hand.is_empty() {
        return "What became of their account in each of these is below.".to_owned();
    }
    let titles: Vec<_> = hand.iter().map(|app| text(app, "/title")).collect();
    format!(
        "Hallkeep does nothing inside {}. Look there for theirs, and remove it. {same} What became of it in the others is below.",
        titles.join(" and ")
    )
}

fn is_by_hand(app: &Value) -> bool {
    matches!(text(app, "/account").as_str(), "" | "by_hand")
}

/// What became of their account where there is something to say of it. Those that wait come first. It says
/// "closed" only where the report does.
fn accounts(apps: &[Value], is_before: bool) -> Option<String> {
    let mut lines = Vec::new();
    for app in apps {
        let notes = items(app, "/account_notes");
        if is_by_hand(app) && notes.is_empty() {
            continue;
        }
        let (rank, became) = match text(app, "/account").as_str() {
            "waits_for_person" if is_before => {
                (0, "Hallkeep will ask before it closes it".to_owned())
            }
            "waits_for_person" => (0, "waits for a yes".to_owned()),
            "not_sure" => (1, "could not be made sure of: look in the app".to_owned()),
            "being_closed" if is_before => (
                2,
                "Hallkeep will close it, if they then have the app by no other way".to_owned(),
            ),
            "being_closed" => (2, "being closed".to_owned()),
            "" | "by_hand" => (3, "by hand".to_owned()),
            "closed" => (4, format!("closed at {}", time(app, "/account_closed_at"))),
            "none_known" => (5, "Hallkeep knows of none".to_owned()),
            "stays" => (6, "stays".to_owned()),
            other => (1, format!("{other}: look in the app")),
        };
        let mut said = format!("{}: {became}.", text(app, "/title"));
        for note in notes {
            let fix = with_commands(&text(note, "/fix"));
            said.push_str(&format!("\n  {} {fix}", text(note, "/detail")));
        }
        lines.push((rank, said));
    }
    lines.sort_by_key(|(rank, _)| *rank);
    let lines: Vec<_> = lines.into_iter().map(|(_, said)| said).collect();
    (!lines.is_empty()).then(|| format!("THEIR ACCOUNTS\n{}", lines.join("\n")))
}

/// Whether they can still be in it by what the app made of a sign-in that is over. Behind a proxy that asks
/// Hallkeep they are not.
fn can_keep_them(app: &Value) -> bool {
    let state = text(app, "/sign_ins/state");
    matches!(state.as_str(), "ended" | "telling" | "not_told")
        && !flag(app, "/front_check")
        && !keeps_it(app)
}

/// Whether they have the app without this organization, and keep their account there.
fn keeps_it(app: &Value) -> bool {
    text(app, "/account") == "stays"
}

/// When not all of it is known.
fn what_they_opened(since: &str, is_before: bool) -> String {
    if since.is_empty() {
        return "Which apps they opened could not be read, so there can be others.".to_owned();
    }
    let reading = if is_before {
        "is still reading the log from before that"
    } else {
        "was still reading the log from before that when they left"
    };
    format!(
        "Sign-ins are known since {since}. Hallkeep {reading}, so there can be others that they opened."
    )
}

/// By what they could open it.
fn through(app: &Value) -> String {
    if !flag(app, "/is_here") {
        return "not open here any more".to_owned();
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

fn sign_ins(app: &Value, is_before: bool) -> String {
    let (at, why) = (time(app, "/sign_ins/at"), text(app, "/sign_ins/why"));
    let said = match text(app, "/sign_ins/state").as_str() {
        "unknown" => "not known".to_owned(),
        "none" => "none".to_owned(),
        "open" => "open".to_owned(),
        "ended" => "ended, app is not told".to_owned(),
        "telling" if why.is_empty() => "ended, app is being told".to_owned(),
        "telling" => format!("ended, app is being told. So far: {why}"),
        "told" => format!("ended, app told {at}"),
        "not_told" => format!("ended, app NOT told {at}: {why}"),
        other => other.to_owned(),
    };
    match (flag(app, "/front_check"), is_before) {
        (false, _) => said,
        (true, true) => format!("{said}; its proxy will turn those sign-ins away"),
        (true, false) => format!("{said}; its proxy turns those sign-ins away"),
    }
}

/// What the report has for the address of somebody whose name was taken out.
const NO_ADDRESS: &str = "removed@invalid";

/// What an app that knows people by their address can do with it, once anybody else has it.
fn next_holder(report: &Value) -> Option<String> {
    let mut apps = items(report, "/apps").iter();
    // Where the address was taken out of what the organization keeps, there is none to name.
    let known = text(report, "/person/address") != NO_ADDRESS;
    (known && apps.any(|app| !keeps_it(app))).then(|| {
        let first = if may_keep(report) {
            "Ask them about theirs"
        } else {
            "Close it there"
        };
        format!(
            "An app that knows people by their address may give whoever has {} next the old account. {first} before that address is invited again.",
            text(report, "/person/address")
        )
    })
}

/// The apps that they can come into again by themselves.
fn open_to_anybody(report: &Value) -> Option<String> {
    let open: Vec<_> = items(report, "/apps")
        .iter()
        .filter(|app| flag(app, "/anybody_may_sign_up") && !keeps_it(app))
        .map(|app| text(app, "/title"))
        .collect();
    (!open.is_empty()).then(|| {
        format!(
            "Anybody may sign up to {}: they can come in again as somebody new, and an app that knows them by their address gives them their old account.",
            open.join(" and to ")
        )
    })
}

/// Who ticked a line, and when.
pub fn ticked(line: &Value) -> String {
    let name = text(line, "/ticked/by/name");
    let who = match text(line, "/ticked/by/kind").as_str() {
        "operator" => "at the machine".to_owned(),
        "person" => name,
        kind => format!("the {kind} {name}"),
    };
    format!("{who}, {}", time(line, "/ticked/at"))
}

/// Each line that needs somebody, and who saw to it.
fn ticks(report: &Value) -> Option<String> {
    let id = text(report, "/person/id");
    let mut rows = Vec::new();
    for (at, what) in [
        ("/apps", ("/title", "")),
        ("/logins", ("/title", "the login ")),
        ("/files", ("/file", "the file ")),
        ("/invitations", ("/address", "the invitation to ")),
        ("/keys", ("/agent/name", "the key of ")),
    ] {
        for one in items(report, at) {
            let line = text(one, "/line");
            if line.is_empty() {
                continue;
            }
            let ticked = match time(one, "/ticked/at") {
                none if none.is_empty() => "not yet".to_owned(),
                _ => ticked(one),
            };
            rows.push([line, format!("{}{}", what.1, text(one, what.0)), ticked]);
        }
    }
    (!rows.is_empty()).then(|| {
        format!(
            "Tick what is done, with \"hallkeep person tick {id} LINE\".\n\n{}",
            table(["LINE", "WHAT", "TICKED"], rows)
        )
    })
}

/// The logins by SAML that are on and believe somebody by what they put there.
fn logins(report: &Value) -> Option<String> {
    let mut rows = Vec::new();
    let (mut addresses, mut certificates) = ("", "");
    for one in items(report, "/logins") {
        let id = text(one, "/id");
        let mut add = |what: String| rows.push([text(one, "/title"), what, id.clone()]);
        let address = text(one, "/sign_in_address");
        if !address.is_empty() {
            add(format!("the address {address}"));
            addresses = " People are sent to the address to sign in.";
        }
        for fingerprint in items(one, "/certificates") {
            add(format!("the certificate {}", text(fingerprint, "")));
            certificates = " Whoever has the key to a certificate there can come in as anybody who is connected, and they may still have it. Take away a certificate that is not that server's, with \"hallkeep outside-login remove-certificate\".";
        }
    }
    (!rows.is_empty()).then(|| {
        format!(
            "They put this into logins that are on. Ask whoever runs the other server whether each is that server's.{addresses}{certificates}\n\n{}",
            table(["LOGIN", "WHAT", "ID"], rows)
        )
    })
}

/// The logins by OpenID Connect that are on and whose server or client they chose, or nobody knows who did.
fn servers(report: &Value) -> Option<String> {
    let logins = items(report, "/logins").iter();
    let rows = logins.filter(|one| !text(one, "/server/issuer").is_empty());
    let rows: Vec<_> = rows
        .map(|one| {
            let by = |what: &str| text(one, &format!("/server/{what}"));
            let who = match (by("set_up").as_str(), by("client_set").as_str()) {
                ("by_them", _) => "they set it up",
                ("by_somebody_else", "by_them") => "they chose its client",
                (_, "by_them") => "they chose its client, not known who set it up",
                ("by_somebody_else", _) => "not known who chose its client",
                _ => "not known who set it up",
            };
            let server = text(one, "/server/issuer");
            [
                text(one, "/title"),
                server,
                who.to_owned(),
                text(one, "/id"),
            ]
        })
        .collect();
    (!rows.is_empty()).then(|| {
        format!(
            "These logins are on, and whoever runs the other server decides who comes in by them. Find out whose server it is. If it is theirs, or nobody can say, turn the login off with \"hallkeep outside-login turn-off\": another client secret does not keep them out. If it is the organization's own, make another client secret there, and give it with \"hallkeep outside-login set\": whoever set the login up or chose its client may know the one it has. Logins by Google and GitHub are not in this list.\n\n{}",
            table(["LOGIN", "SERVER", "WHO", "ID"], rows)
        )
    })
}

fn files(report: &Value) -> Option<String> {
    let mut said = Vec::new();
    let (applied, planned): (Vec<_>, Vec<_>) = items(report, "/files")
        .iter()
        .partition(|one| flag(one, "/in_effect"));
    let applied: Vec<_> = applied.iter().map(|one| text(one, "/file")).collect();
    if !applied.is_empty() {
        said.push(format!(
            "These configuration files name them, and the next plan of each is refused until they are out of it: {}.",
            applied.join(", ")
        ));
    }
    for one in planned {
        said.push(format!(
            "A text of {} that was planned on {} and not applied names them. Take them out of it before it is planned again.",
            text(one, "/file"),
            time(one, "/planned_at")
        ));
    }
    let unknown = joined(report, "/files_unknown", "");
    if !unknown.is_empty() {
        said.push(format!(
            "Hallkeep does not know whom these configuration files name. Look there: {unknown}."
        ));
    }
    (!said.is_empty()).then(|| said.join("\n\n"))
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

fn requests(report: &Value) -> Option<String> {
    let rows: Vec<_> = items(report, "/requests")
        .iter()
        .map(|one| {
            [
                text(one, "/agent/name"),
                time(one, "/asked_at"),
                text(one, "/id"),
            ]
        })
        .collect();
    (!rows.is_empty()).then(|| {
        format!(
            "What was asked for with those keys and still waits for a yes is over with them. For about a week \"hallkeep approval show\" says what it was. What is still wanted has to be asked for again.\n\n{}",
            table(["AGENT", "ASKED", "ID"], rows)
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
        let by = json!({ "kind": "agent", "name": "helpdesk" });
        let ticked = json!({ "by": by, "at": "2027-01-11T09:00:00Z" });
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
            "keys": [{ "id": "a-key", "agent": { "name": "deploy" }, "line": "key:a-key", "ticked": ticked }],
            "requests": [{ "id": "a-request", "agent": { "name": "deploy" }, "asked_at": "2027-01-10T09:30:00Z" }],
            "invitations": [{ "id": "an-invitation", "address": "sam@example.com", "line": "invitation:an-invitation", "ticked": null }],
            "logins": [{ "id": "a-login", "title": "Northwind", "sign_in_address": "https://sso.example.com/in",
                "certificates": ["3F:0A"], "server": null, "line": "login:a-login", "ticked": null },
                { "id": "b-login", "title": "Partner", "sign_in_address": null, "certificates": [], "server": {
                    "issuer": "https://login.example.com", "set_up": "by_them", "client_set": "by_somebody_else" },
                    "line": "login:b-login", "ticked": null }],
            "files": [
                { "file": "hallkeep.toml", "in_effect": true, "planned_at": null, "line": "file:hallkeep.toml" },
                { "file": "next.toml", "in_effect": false, "planned_at": "2027-01-09T10:00:00Z" },
            ],
            "files_unknown": ["old.toml"],
            "log_since": "2026-01-10T00:00:00Z",
            "unread": ["keys", "files"],
            "kept_until": "2028-01-10T14:03:11Z",
        });
        report["apps"][0]["line"] = json!("app:books");
        report["apps"][0]["ticked"] =
            json!({ "by": { "kind": "operator" }, "at": "2027-01-11T08:00:00Z" });
        report["apps"][7]["anybody_may_sign_up"] = json!(true);
        let expected = "Ana Duarte (ana@example.com) left the organization at 2027-01-10 14:03 UTC. Robin Vega ended it. As a member of it, Hallkeep lets them into no app any more. To have them back, invite them again.

Hallkeep sees no account inside an app. Look in each of these for theirs, and remove it there. If they have the app through another organization too, it is the same account. Ask them before you remove it. Sign-ins are known since 2026-01-10 00:00 UTC. That is as far as the log goes back.

APP     NAME    LAST SIGNED IN        ACCESS                  SIGN-INS
Books   books   2027-01-08 09:30 UTC  own                     ended, app is not told
Crm     crm     2027-01-08 09:30 UTC  taken before            none
Desk    desk    2027-01-08 09:30 UTC  not open here any more  none
Forum   forum   not in the log        group staff             ended, app told 2027-01-10 14:03 UTC
Mail    mail    2027-01-08 09:30 UTC  group staff             ended, app is being told. So far: The app answered with 500.
Shop    shop    2027-01-08 09:30 UTC  group staff             ended, app is being told
Status  status  2027-01-08 09:30 UTC  group staff             ended, app is not told; its proxy turns those sign-ins away
Wiki    wiki    2027-01-08 09:30 UTC  own, group staff        ended, app NOT told 2027-01-11 14:03 UTC: The app answered with 500.

An app that was not told can keep them signed in until it ends that itself. Sign them out there.

An app that knows people by their address may give whoever has ana@example.com next the old account. Close it there before that address is invited again.

Anybody may sign up to Wiki: they can come in again as somebody new, and an app that knows them by their address gives them their old account.

They put this into logins that are on. Ask whoever runs the other server whether each is that server's. People are sent to the address to sign in. Whoever has the key to a certificate there can come in as anybody who is connected, and they may still have it. Take away a certificate that is not that server's, with \"hallkeep outside-login remove-certificate\".

LOGIN      WHAT                                    ID
Northwind  the address https://sso.example.com/in  a-login
Northwind  the certificate 3F:0A                   a-login

These logins are on, and whoever runs the other server decides who comes in by them. Find out whose server it is. If it is theirs, or nobody can say, turn the login off with \"hallkeep outside-login turn-off\": another client secret does not keep them out. If it is the organization's own, make another client secret there, and give it with \"hallkeep outside-login set\": whoever set the login up or chose its client may know the one it has. Logins by Google and GitHub are not in this list.

LOGIN    SERVER                     WHO             ID
Partner  https://login.example.com  they set it up  b-login

These configuration files name them, and the next plan of each is refused until they are out of it: hallkeep.toml.

A text of next.toml that was planned on 2027-01-09 10:00 UTC and not applied names them. Take them out of it before it is planned again.

Hallkeep does not know whom these configuration files name. Look there: old.toml.

Invitations that they sent do nothing until somebody sends them again, with \"hallkeep invitation send-again\".

TO               ID
sam@example.com  an-invitation

Keys that they made stop working. Where an agent is still needed, make it a new one with \"hallkeep key create\".

AGENT   KEY
deploy  a-key

What was asked for with those keys and still waits for a yes is over with them. For about a week \"hallkeep approval show\" says what it was. What is still wanted has to be asked for again.

AGENT   ASKED                 ID
deploy  2027-01-10 09:30 UTC  a-request

Tick what is done, with \"hallkeep person tick an-id LINE\".

LINE                      WHAT                               TICKED
app:books                 Books                              at the machine, 2027-01-11 08:00 UTC
login:a-login             the login Northwind                not yet
login:b-login             the login Partner                  not yet
file:hallkeep.toml        the file hallkeep.toml             not yet
invitation:an-invitation  the invitation to sam@example.com  not yet
key:a-key                 the key of deploy                  the agent helpdesk, 2027-01-11 09:00 UTC

They had the groups Staff, Office.

They had the roles admin.

An app that checks tokens by itself may accept theirs until 2027-01-10 14:08 UTC.

This report can be read until 2028-01-10 14:03 UTC, with \"hallkeep person departure an-id\".

This is not complete. Hallkeep does not know which keys they made, nor whom every configuration file names.";
        assert_eq!(departure(&report), expected);
        // Each of these commands is there.
        let commands = expected.split("hallkeep outside-login ").skip(1);
        let commands: Vec<_> = commands.filter_map(|rest| rest.split('"').next()).collect();
        assert_eq!(commands, ["remove-certificate", "turn-off", "set"]);
        for one in commands {
            assert!(
                <crate::outside::OutsideCommand as clap::Subcommand>::has_subcommand(one),
                "{one}"
            );
        }

        // It is said for each of these alone, and of no app that they cannot be in.
        let all = std::mem::take(&mut report["apps"]);
        for one in all.as_array().unwrap() {
            let (name, state) = (text(one, "/name"), text(one, "/sign_ins/state"));
            report["apps"] = json!([one]);
            let is_said = departure(&report).contains("can keep them signed in");
            let can = ["ended", "telling", "not_told"].contains(&&*state) && name != "status";
            assert_eq!(is_said, can, "{name}");
        }
        // One that they keep: nobody is to remove that account, or to sign them out.
        let mut theirs = all[0].clone();
        theirs["account"] = json!("stays");
        theirs["account_notes"] = json!([{ "code": "still_have_app",
            "detail": "They still have this app, so their account there stays.", "fix": "Leave it there." }]);
        report["apps"] = json!([theirs]);
        let said = departure(&report);
        let stays = "What became of their account in each of these is below.";
        assert!(said.contains(stays), "{said}");
        let line = "Books: stays.\n  They still have this app, so their account there stays. Leave it there.";
        assert!(said.contains(line), "{said}");
        assert!(!said.contains("can keep them signed in"), "{said}");
        let states = [
            "closed",
            "waits_for_person",
            "by_hand",
            "not_sure",
            "being_closed",
            "none_known",
            "anything_new",
        ];
        let each: Vec<_> = states
            .iter()
            .map(|state| {
                let mut one = all[0].clone();
                one["title"] = json!(state);
                one["account"] = json!(state);
                one["account_closed_at"] = json!("2027-01-10T14:03:00Z");
                one
            })
            .collect();
        report["apps"] = json!(each);
        let said = departure(&report);
        let hand = "Hallkeep does nothing inside by_hand. Look there for theirs";
        assert!(said.contains(hand), "{said}");
        let lines = "THEIR ACCOUNTS
waits_for_person: waits for a yes.
not_sure: could not be made sure of: look in the app.
anything_new: anything_new: look in the app.
being_closed: being closed.
closed: closed at 2027-01-10 14:03 UTC.
none_known: Hallkeep knows of none.";
        assert!(said.contains(lines), "{said}");
        report["apps"] = all;

        // They are back, and the report was not kept.
        report["person"]["is_here"] = json!(true);
        report["person"]["back_since"] = json!("2027-02-01T08:00:00Z");
        report["kept_until"] = Value::Null;
        let back = departure(&report);
        assert!(back.contains("Robin Vega ended it. They belong to it again since 2027-02-01 08:00 UTC: this is about the time before"), "{back}");
        assert!(
            !back.contains("invite them again") && !back.contains("no app any more"),
            "{back}"
        );
        assert!(back.contains("nobody can read it again"), "{back}");
        // They may use what they had again.
        assert!(
            back.contains("Remove none before you have asked them"),
            "{back}"
        );
        for said in [
            "remove it there",
            "Sign them out there",
            "may give whoever has",
            "Anybody may sign up",
        ] {
            assert!(!back.contains(said), "{said}: {back}");
        }
        // One of those that were not read can be one that they keep.
        report["person"]["is_here"] = json!(false);
        for part in ["accounts", "customers"] {
            report["unread"] = json!([part]);
            let unread = departure(&report);
            assert!(unread.contains("it may be one that they keep"), "{unread}");
            assert!(!unread.contains("remove it there"), "{unread}");
            assert!(
                unread.contains("Ask them about theirs before that address"),
                "{unread}"
            );
            assert!(!unread.contains("Close it there"), "{unread}");
        }

        report["at"] = Value::Null;
        report["unread"] = json!([]);
        report["stops_your_key"] = json!(true);
        let wiki = |state: &str| {
            json!([app(
                "Wiki",
                own.clone(),
                Value::Null,
                json!({ "state": state }),
                true
            )])
        };
        report["apps"] = wiki("open");
        let before = departure(&report);
        assert!(before.starts_with("This is what ends when Ana Duarte (ana@example.com) leaves.\n\nThe key that you use goes back to Ana Duarte, so it stops working with this."), "{before}");
        assert!(
            before.contains(
                "wiki  not in the log  own     open; its proxy will turn those sign-ins away"
            ),
            "{before}"
        );
        assert!(before.contains("They have the roles admin."), "{before}");
        assert!(!before.contains("not complete") && !before.contains("can be read until"));

        report["unread"] = json!(["access", "apps_opened"]);
        report["apps"] = wiki("unknown");
        let little = departure(&report);
        assert!(
            little.contains("Wiki  wiki  not known       not known  not known"),
            "{little}"
        );
        assert!(
            little.contains("Sign-ins are known since 2026-01-10 00:00 UTC. Hallkeep is still reading the log from before that"),
            "{little}"
        );
        // Of what was not read then, nothing is read later.
        report["at"] = json!("2026-01-11T00:00:00Z");
        let after = departure(&report);
        assert!(
            after.contains("Hallkeep was still reading the log from before that when they left"),
            "{after}"
        );
        report["at"] = Value::Null;
        // Read not at all is not read so far.
        report["log_since"] = Value::Null;
        let less = departure(&report);
        assert!(
            less.contains("Which apps they opened could not be read")
                && !less.contains("known since"),
            "{less}"
        );
        // Nothing at all is claimed of apps when nothing could be read.
        report["apps"] = json!([]);
        for (unread, says) in [
            (
                json!([]),
                "They could open no app, and the log has no sign-in of theirs since",
            ),
            (
                json!(["access"]),
                "Which apps they could open is not known.",
            ),
            (
                json!(["apps_opened"]),
                "They could open no app. Which apps they opened could not be read, so there can be others.",
            ),
            (
                json!(["access", "apps_opened"]),
                "Which apps they could open, or opened, is not known.",
            ),
        ] {
            report["unread"] = unread;
            let none = departure(&report);
            assert!(none.contains(says), "{none}");
        }
    }
}
