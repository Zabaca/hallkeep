//! What a change of a setting comes to, in sentences for someone who never saw its name. The words for
//! each are here and nowhere else.

use hallkeep_core::{Change, NEED_APPROVAL};

use crate::plans::words::{count, listed, quoted};

/// Each in a sentence of its own, with what it was before.
pub fn say(changes: &[Change]) -> String {
    changes.iter().map(one).collect::<Vec<_>>().join(" ")
}

fn one(change: &Change) -> String {
    let (from, to) = (change.from.as_str(), change.to.as_str());
    let on = to == "true";
    let begins = match change.field.as_str() {
        "idle_minutes" => {
            return format!(
                "Whoever is away for {} signs in again. Before: {}.",
                time(to, 1),
                time(from, 1)
            );
        }
        "longest_hours" => {
            return format!(
                "After {} everyone signs in again in any case. Before: {}.",
                time(to, 60),
                time(from, 60)
            );
        }
        "audit_kept_days" => {
            return format!(
                "The audit log is kept for {}. Before: {}.",
                time(to, 24 * 60),
                time(from, 24 * 60)
            );
        }
        "methods" => {
            return format!(
                "To sign in, people can use {}. Before: {}.",
                methods(to),
                methods(from)
            );
        }
        "rules" => return "The rules before could not be read.".to_owned(),
        "second_step" if on => return "Whoever signs in with a password or a code sent by mail has to show a second step too.".to_owned(),
        "second_step" => return "A password or a code sent by mail is enough, without a second step.".to_owned(),
        NEED_APPROVAL if on => return "Agents ask a person before a risky change.".to_owned(),
        NEED_APPROVAL => return "Agents make risky changes without asking anyone.".to_owned(),
        "enabled" if on => return "It is turned on.".to_owned(),
        "enabled" => return "It is turned off, so nobody can open it.".to_owned(),
        "oidc.pkce_required" => "It has to prove that it began the sign-in itself (PKCE)",
        "oidc.groups_in_id_token" => {
            "It is told the groups of whoever signs in with the sign-in itself"
        }
        "oidc.offline_access" => "It may stay signed in while nobody uses it",
        "oidc.outlasts_sign_out" => "Its access outlasts a sign-out",
        "refuse_sent_headers" => "A request that brings one of Hallkeep's own headers is refused",
        "name" => "The name",
        "title" => "The title",
        "address" => "The address",
        "launch_address" => "The address that it opens at",
        "oidc.redirect_addresses" => "Where people are sent after signing in",
        "oidc.logout_addresses" => "Where people are sent after signing out",
        "oidc.tell_sign_out_address" => "Where it is told that somebody signed out",
        "host" => "The host",
        "port" => "The port",
        "sender" => "The address that letters come from",
        "sender_name" => "The name that letters come from",
        "proxy_networks" => "The networks that its proxy may ask from",
        other => {
            let name = other.replace(['_', '.'], " ");
            return format!("{name}: {}. Before: {}.", value(to), value(from));
        }
    };
    format!("{begins}: {}. Before: {}.", value(to), value(from))
}

/// So many of what has this many minutes, in the largest measure that leaves nothing over.
fn time(number: &str, minutes: u32) -> String {
    let Some(minutes) = number
        .parse::<u32>()
        .ok()
        .and_then(|n| n.checked_mul(minutes))
    else {
        return quoted(number);
    };
    let (measure, one, more) = match minutes {
        0 => (1, "minute", "minutes"),
        _ if minutes.is_multiple_of(24 * 60) => (24 * 60, "day", "days"),
        _ if minutes.is_multiple_of(60) => (60, "hour", "hours"),
        _ => (1, "minute", "minutes"),
    };
    let times = usize::try_from(minutes / measure).unwrap_or(usize::MAX);
    count(times, one, more)
}

fn methods(all: &str) -> String {
    let all = all.split(", ").filter(|method| !method.is_empty());
    let all: Vec<_> = all
        .map(|method| match method {
            "passkey" => "a passkey".to_owned(),
            "password" => "a password".to_owned(),
            "email_code" => "a code sent by mail".to_owned(),
            "outside_login" => "another login that the organization connected".to_owned(),
            other => quoted(other),
        })
        .collect();
    if all.is_empty() {
        return "nothing".to_owned();
    }
    listed(&all)
}

fn value(value: &str) -> String {
    match value {
        "" => "nothing".to_owned(),
        "true" => "yes".to_owned(),
        "false" => "no".to_owned(),
        number if number.parse::<u32>().is_ok() => number.to_owned(),
        text => quoted(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(field: &str, from: &str, to: &str) -> String {
        say(&[Change {
            field: field.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        }])
    }

    #[test]
    fn a_setting_is_said_in_words() {
        for (field, from, to, words) in [
            (
                "idle_minutes",
                "1440",
                "45",
                "Whoever is away for 45 minutes signs in again. Before: 1 day.",
            ),
            (
                "longest_hours",
                "168",
                "10",
                "After 10 hours everyone signs in again in any case. Before: 7 days.",
            ),
            (
                "audit_kept_days",
                "365",
                "1",
                "The audit log is kept for 1 day. Before: 365 days.",
            ),
            (
                "methods",
                "passkey, outside_login",
                "passkey",
                "To sign in, people can use a passkey. Before: a passkey and another login that the organization connected.",
            ),
            ("port", "25", "587", "The port: 587. Before: 25."),
            (
                "title",
                "Wiki",
                "a \"b\"",
                "The title: \"a \\\"b\\\"\". Before: \"Wiki\".",
            ),
            (
                "launch_address",
                "",
                "https://a.example.com/",
                "The address that it opens at: \"https://a.example.com/\". Before: nothing.",
            ),
            (
                "oidc.offline_access",
                "false",
                "true",
                "It may stay signed in while nobody uses it: yes. Before: no.",
            ),
            ("of_tomorrow", "1", "x", "of tomorrow: \"x\". Before: 1."),
            // What is no number is said as it is.
            (
                "idle_minutes",
                "?",
                "4294967295",
                "Whoever is away for 4294967295 minutes signs in again. Before: \"?\".",
            ),
        ] {
            assert_eq!(said(field, from, to), words);
        }
    }
}
