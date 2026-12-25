//! Explaining a sign-in and trying one (ticket 18). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use clap::Subcommand;
use serde_json::Value;

use crate::place::Place;
use crate::problem::with_commands;
use crate::run::{Done, Said, named, person_among};
use crate::server::{Ask, Server};
use crate::shown::{clean, flag, items, text, time};

#[derive(Subcommand)]
pub enum Explain {
    /// Say why somebody did not get into an app, and what to do about it.
    ///
    /// Give the reference from the page that they were shown, or who it is and which app they want.
    /// The second way also works before anyone has tried, and changes nothing.
    #[command(after_help = "\
Examples:
  hallkeep explain 7F3K-20QX
  hallkeep explain --person robin@example.com --app wiki")]
    Explain {
        /// The reference on the page that they were shown, or in what the app was answered
        #[arg(required_unless_present = "person", conflicts_with_all = ["person", "app"])]
        reference: Option<String>,
        /// Who it is: their email address or their id
        #[arg(long, value_name = "PERSON", requires = "app")]
        person: Option<String>,
        /// The app's short name or its id
        #[arg(long, requires = "person")]
        app: Option<String>,
        #[command(flatten)]
        place: Place,
    },
}

impl Explain {
    pub(crate) fn place(&self) -> &Place {
        let Self::Explain { place, .. } = self;
        place
    }
}

pub async fn run(server: &Server, command: &Explain) -> Done {
    let Explain::Explain {
        reference,
        person,
        app,
        ..
    } = command;
    let person = match person {
        // Whoever has left is one of those who cannot get in.
        Some(person) => Some(person_among(server, person, true).await?),
        None => None,
    };
    let app = app.as_deref().map(named).transpose()?;
    let ask = Ask::get(&["explanation"])
        .with("reference", reference.as_ref())
        .with("person", person.as_ref())
        .with("app", app);
    Ok(Said::new(server.ask(ask).await?, explained))
}

/// How far the words of a step stand from the left.
const STATE: usize = 9;

fn explained(said: &Value) -> String {
    let mut lines = vec![format!(
        "{} [{}]",
        text(said, "/title"),
        text(said, "/code")
    )];
    let when = time(said, "/at");
    if !when.is_empty() {
        let reference = text(said, "/reference");
        lines.push(match reference.as_str() {
            "" => when.clone(),
            reference => format!("{when}, reference {reference}"),
        });
    }
    lines.push(String::new());
    let steps = items(said, "/steps");
    let is_unknown = |step: &Value| text(step, "/state") == "unknown";
    let was_tried = !when.is_empty();
    let is_said_once = steps.iter().filter(|step| is_unknown(step)).count() > 2;
    let mut unknown = 0;
    for step in steps {
        if is_unknown(step) && !was_tried {
            continue;
        }
        if is_unknown(step) && is_said_once {
            unknown += 1;
            if unknown == 1 {
                lines.push(format!("  {:STATE$}What came then is not known.", "?"));
            }
            continue;
        }
        let state = match text(step, "/state").as_str() {
            "done" => "done",
            "stopped" => "STOPPED",
            "unknown" => "?",
            // What never happened is no answer.
            _ => continue,
        };
        lines.push(format!("  {state:STATE$}{}", text(step, "/detail")));
    }
    if text(said, "/stopped_at").is_empty() {
        lines.push(format!("\n{}", text(said, "/why")));
    }
    if let Some(compared) = said.get("compared").filter(|compared| compared.is_object()) {
        lines.push(String::new());
        lines.extend(side_by_side(compared));
    }
    let told = text(said, "/told_app/detail");
    if !told.is_empty() && !text(said, "/fix/detail").contains(&told) {
        lines.push(format!(
            "\nThe app was told: {}: {told}",
            text(said, "/told_app/error")
        ));
    }
    if let Some(fix) = said.get("fix").filter(|fix| fix.is_object()) {
        lines.push(format!("\nWhat to do ({})", who(&text(fix, "/who"))));
        lines.push(format!("  {}", with_commands(&text(fix, "/detail"))));
        let commands: Vec<_> = items(fix, "/requests").iter().collect();
        if !commands.is_empty() {
            lines.push(String::new());
        }
        for request in commands {
            lines.push(format!("  {}", command(request)));
            for one in items(request, "/fill_in") {
                lines.push(format!(
                    "    {}: {}",
                    in_place_of(&text(one, "/name")),
                    with_commands(&text(one, "/detail"))
                ));
            }
        }
    }
    for note in items(said, "/notes") {
        lines.push(format!("\n{}", text(note, "/detail")));
        let fix = with_commands(&text(note, "/fix"));
        if !fix.is_empty() {
            lines.push(format!("  {fix}"));
        }
    }
    if flag(said, "/now/opens") {
        let roles = items(said, "/now/roles").iter().map(|role| text(role, ""));
        let roles: Vec<_> = roles.collect();
        let app = text(said, "/app/title");
        lines.push(match roles.as_slice() {
            [] => format!("\nAs things are now, {app} is open to them."),
            roles => format!(
                "\nAs things are now, {app} is open to them, as {}.",
                roles.join(", ")
            ),
        });
    }
    lines.join("\n")
}

fn who(who: &str) -> &str {
    match who {
        "admin" => "an admin here",
        "other_organization" => "the organization that the app belongs to",
        "app_keeper" => "whoever looks after the app",
        "person" => "the person themselves",
        "operator" => "whoever runs Hallkeep",
        other => other,
    }
}

/// Two addresses under each other, with a mark under each part of the first that differs.
fn side_by_side(compared: &Value) -> Vec<String> {
    const BEFORE: &str = "  Registered  ";
    let sent = text(compared, "/sent");
    let differences = items(compared, "/differences");
    let mut marks = String::new();
    let mut from = 0;
    for one in differences {
        let part = text(one, "/sent");
        let registered = text(one, "/registered");
        let rest = sent.get(from..).unwrap_or_default();
        let Some(at) = rest.find(&part).filter(|_| !part.is_empty()) else {
            continue;
        };
        // Of a path only what comes after the part that is the same. Any other part is short.
        let is_path = matches!(text(one, "/what").as_str(), "path" | "slash_at_end");
        let same: usize = part
            .chars()
            .zip(registered.chars())
            .take_while(|(one, other)| is_path && one == other)
            .map(|(one, _)| one.len_utf8())
            .sum();
        let begins = from + at + same;
        let ends = from + at + part.len();
        let width = |to: usize| sent.get(..to).map_or(0, |text| text.chars().count());
        let before = width(begins).saturating_sub(marks.chars().count());
        marks.push_str(&" ".repeat(before));
        marks.push_str(&"^".repeat(width(ends).saturating_sub(width(begins))));
        from = ends;
    }
    let mut lines = vec![format!("  Sent        {sent}")];
    if !marks.trim().is_empty() {
        lines.push(format!("{}{marks}", " ".repeat(BEFORE.len())));
    }
    lines.push(format!("{BEFORE}{}", text(compared, "/registered")));
    lines.extend(
        differences
            .iter()
            .map(|one| format!("  {}", text(one, "/detail"))),
    );
    lines
}

/// The command that sends a request. One that there is no command for is told as it is.
fn command(request: &Value) -> String {
    let (method, path) = (text(request, "/method"), text(request, "/path"));
    let body = request.get("body").unwrap_or(&Value::Null);
    let as_it_is = || match body {
        Value::Null => format!("{method} {path}"),
        body => format!("{method} {path} {}", clean(&body.to_string())),
    };
    let inside = path.strip_prefix("/api/v1/organizations/");
    let Some((_, path)) = inside.and_then(|path| path.split_once('/')) else {
        return as_it_is();
    };
    let parts: Vec<_> = path.split('/').collect();
    let begins: Vec<&str> = match (method.as_str(), parts.as_slice()) {
        ("POST", ["access"]) => vec!["access", "grant"],
        ("PATCH", ["apps", app]) => vec!["app", "change", app],
        ("POST", ["apps", app, "secret"]) => vec!["app", "new-secret", app],
        ("POST", ["apps", app, "offers"]) => vec!["offer", "make", app],
        ("POST", ["offers", offer, "accept"]) => vec!["offer", "accept", offer],
        ("PATCH", ["rules"]) => vec!["rules", "change"],
        _ => return as_it_is(),
    };
    let mut words = vec!["hallkeep".to_owned()];
    words.extend(begins.into_iter().map(quoted));
    let Some(flags) = flags("", body) else {
        return as_it_is();
    };
    words.extend(flags);
    words.join(" ")
}

/// Each field of a body as the flag that sets it. None when there is one without a flag.
fn flags(at: &str, body: &Value) -> Option<Vec<String>> {
    let mut words = Vec::new();
    for (name, value) in body.as_object().into_iter().flatten() {
        let name = format!("{at}{name}");
        if value.is_object() {
            words.extend(flags(&format!("{name}."), value)?);
            continue;
        }
        let flag = match name.as_str() {
            "app" => "--app",
            "person" => "--person",
            "to" => "--to",
            "enabled" => "--enabled",
            "oidc.redirect_addresses" => "--redirect",
            "oidc.logout_addresses" => "--logout",
            "oidc.pkce_required" => "--pkce",
            "oidc.offline_access" => "--offline-access",
            "methods" => "--method",
            "second_step" => "--second-step",
            "idle_minutes" => "--idle-minutes",
            "longest_hours" => "--longest-hours",
            _ => return None,
        };
        let all = match value {
            Value::Array(all) => all.iter().collect(),
            one => vec![one],
        };
        for one in all {
            let one = match one {
                Value::String(text) => clean(text),
                other => other.to_string(),
            };
            words.push(flag.to_owned());
            words.push(quoted(&one));
        }
    }
    Some(words)
}

/// What stands in a command for something that has to be looked up first.
fn in_place_of(name: &str) -> String {
    name.to_ascii_uppercase()
}

/// One word for a shell, whatever is in it. An address can come from anyone who sent one, and this is
/// there to be copied.
fn quoted(word: &str) -> String {
    if let Some(name) = word
        .strip_prefix('{')
        .and_then(|word| word.strip_suffix('}'))
        && name.bytes().all(|byte| byte.is_ascii_lowercase())
        && !name.is_empty()
    {
        return in_place_of(name);
    }
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_./:@%+,=".contains(&byte);
    if !word.is_empty() && word.bytes().all(is_plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn request(method: &str, path: &str, body: Value) -> String {
        let path = format!("/api/v1/organizations/northwind{path}");
        command(&json!({ "method": method, "path": path, "body": body }))
    }

    #[test]
    fn a_request_of_a_fix_is_told_as_a_command() {
        for (method, path, body, expected) in [
            (
                "POST",
                "/access",
                json!({ "app": "wiki", "person": "0193" }),
                "hallkeep access grant --app wiki --person 0193",
            ),
            (
                "PATCH",
                "/apps/wiki",
                json!({ "enabled": true }),
                "hallkeep app change wiki --enabled true",
            ),
            (
                "PATCH",
                "/apps/wiki",
                json!({ "oidc": { "redirect_addresses": ["https://a.example.com/", "https://a.example.com/?a=b&c"] } }),
                "hallkeep app change wiki --redirect https://a.example.com/ --redirect 'https://a.example.com/?a=b&c'",
            ),
            (
                "POST",
                "/apps/wiki/secret",
                Value::Null,
                "hallkeep app new-secret wiki",
            ),
            (
                "POST",
                "/apps/wiki/offers",
                json!({ "to": "{to}" }),
                "hallkeep offer make wiki --to TO",
            ),
            (
                "POST",
                "/offers/{offer}/accept",
                Value::Null,
                "hallkeep offer accept OFFER",
            ),
            (
                "PATCH",
                "/rules",
                json!({ "methods": ["passkey", "password"], "second_step": true }),
                "hallkeep rules change --method passkey --method password --second-step true",
            ),
            // Better as it is than a command that does something else.
            (
                "PATCH",
                "/apps/wiki",
                json!({ "later": 1 }),
                "PATCH /api/v1/organizations/northwind/apps/wiki {\"later\":1}",
            ),
            (
                "DELETE",
                "/apps/wiki",
                Value::Null,
                "DELETE /api/v1/organizations/northwind/apps/wiki",
            ),
        ] {
            assert_eq!(request(method, path, body), expected);
        }
    }

    /// Whoever sends an address to the server writes no command for whoever copies the fix.
    #[test]
    fn nothing_in_an_address_is_a_command_of_its_own() {
        for (word, expected) in [
            (
                "https://a.example.com/$(id)",
                "'https://a.example.com/$(id)'",
            ),
            (
                "https://a.example.com/';id;'",
                r"'https://a.example.com/'\'';id;'\'''",
            ),
            ("a b", "'a b'"),
            ("`id`", "'`id`'"),
            ("{a;id}", "'{a;id}'"),
            ("~", "'~'"),
            ("", "''"),
            ("a\nid", "'a\nid'"),
        ] {
            assert_eq!(quoted(word), expected);
        }
        let body = json!({ "oidc": { "redirect_addresses": ["https://a.example.com/\n;id"] } });
        let told = request("PATCH", "/apps/wiki", body);
        assert_eq!(told.lines().count(), 1, "{told}");
    }

    #[test]
    fn only_what_differs_is_marked() {
        let one = |what: &str, sent: &str, registered: &str| json!({ "what": what, "sent": sent, "registered": registered, "detail": "It differs." });
        let marks = |sent: &str, differences: Vec<Value>| {
            let compared = json!({ "sent": sent, "registered": "r", "differences": differences });
            side_by_side(&compared).join("\n")
        };
        assert_eq!(
            marks(
                "https://a.example.com/callback/",
                vec![one("slash_at_end", "/callback/", "/callback")]
            ),
            "  Sent        https://a.example.com/callback/
                                            ^
  Registered  r
  It differs."
        );
        assert_eq!(
            marks(
                "http://a.example.com:80/x",
                vec![
                    one("scheme", "http", "https"),
                    one("port", ":80", ":8443"),
                    one("path", "/x", "/y")
                ]
            ),
            "  Sent        http://a.example.com:80/x
              ^^^^                ^^^ ^
  Registered  r
  It differs.
  It differs.
  It differs."
        );
        // Something is missing in what was sent, so there is nothing to put a mark under.
        assert_eq!(
            marks("https://a.example.com", vec![one("path", "", "/callback")]),
            "  Sent        https://a.example.com\n  Registered  r\n  It differs."
        );
    }
}
