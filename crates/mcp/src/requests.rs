//! What Hallkeep says names its own requests and commands. Whoever reads it here has tools, so each is
//! told as the tool that does it. Every sentence that a tool answers with goes through
//! [`told`](crate::data::told), so no tool has to think of it.

const METHODS: [&str; 5] = ["GET ", "POST ", "PATCH ", "PUT ", "DELETE "];
const API: &str = "/api/v1";
/// Beside a command that no tool stands for.
const BY_HAND: &str = "(no tool does this: a person types it)";

const NO_SECRETS: &str = "No tool takes a secret. Leave this setting out here. For an app that is new, add_app makes a secret and shows it. For one that is there, a person types \"hallkeep app new-secret\", or \"hallkeep front-check new-key\" for its proxy.";

/// Puts tools in the place of requests and commands in a sentence of the API. No name may be in it any more
/// that somebody else wrote: see [`told`](crate::data::told), which is the one that asks.
pub fn with_tools(text: &str) -> String {
    // No tool takes a secret: what a model is given can end up anywhere.
    if text.starts_with("Send it in \"secrets\"") || text.contains("{ variable = ") {
        return NO_SECRETS.to_owned();
    }
    let mut told = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, request, after)) = next_request(rest) {
        told.push_str(before);
        told.push_str(&tool_for(request));
        // The command that does the same, which stands beside many of them.
        rest = after;
        if let Some((_, after)) = after
            .strip_prefix("\", or \"hallkeep ")
            .and_then(|command| command.split_once('"'))
        {
            told.push('"');
            rest = after;
        }
    }
    told.push_str(rest);
    commands_in(&told)
}

/// The first request in a text, with what is before and after it.
fn next_request(text: &str) -> Option<(&str, &str, &str)> {
    let (at, _) = text.match_indices(API).find(|(at, _)| {
        let before = text.get(..*at).unwrap_or_default();
        METHODS.iter().any(|method| before.ends_with(method))
    })?;
    let before = text.get(..at)?;
    let method = METHODS.iter().find(|method| before.ends_with(*method))?;
    let begins = at - method.len();
    let path = text.get(at..)?;
    let ends = path
        .find(|letter: char| letter.is_whitespace() || "\"`".contains(letter))
        .unwrap_or(path.len());
    // At the end of a sentence that has no quotes around it.
    let path = path
        .get(..ends)?
        .trim_end_matches(['.', ',', ';', ':', ')']);
    let ends = at + path.len();
    Some((
        text.get(..begins)?,
        text.get(begins..ends)?,
        text.get(ends..)?,
    ))
}

/// The commands between quotes.
fn commands_in(text: &str) -> String {
    let parts: Vec<_> = text.split('"').collect();
    let mut told = String::with_capacity(text.len());
    let mut skip_quote = false;
    for (place, part) in parts.iter().enumerate() {
        if place > 0 && !std::mem::take(&mut skip_quote) {
            told.push('"');
        }
        // Every second one stands between two.
        let is_command = place % 2 == 1 && part.starts_with("hallkeep ");
        match TOOLS_OF_COMMANDS
            .iter()
            .find(|(command, _)| is_command && part.starts_with(command))
        {
            // The same twice is once enough.
            Some((_, tool))
                if told.contains(&format!("\"{tool}\"")) && told.ends_with(", or \"") =>
            {
                told.truncate(told.len() - ", or \"".len());
                skip_quote = true;
            }
            Some((_, tool)) => told.push_str(tool),
            None => told.push_str(part),
        }
        let was_command = place > 1
            && place % 2 == 0
            && parts.get(place - 1).is_some_and(|before| {
                before.starts_with("hallkeep ")
                    && !TOOLS_OF_COMMANDS
                        .iter()
                        .any(|(command, _)| before.starts_with(command))
            });
        if was_command {
            told.truncate(told.len() - part.len());
            told.push_str(&format!(" {BY_HAND}{part}"));
        }
    }
    told
}

const TOOLS_OF_COMMANDS: [(&str, &str); 13] = [
    ("hallkeep access grant", "give_access"),
    ("hallkeep access remove", "end_access"),
    ("hallkeep app add", "add_app"),
    ("hallkeep app change", "plan_changes"),
    ("hallkeep front-check add", "plan_changes"),
    ("hallkeep person invite", "invite_person"),
    ("hallkeep person end", "person_leaves"),
    ("hallkeep person stay", "person_leaves with stays"),
    ("hallkeep person give-role", "give_role"),
    ("hallkeep person take-role", "give_role"),
    ("hallkeep plan", "plan_changes"),
    ("hallkeep export", "what_is_here with what=file"),
    ("hallkeep explain", "explain_sign_in"),
];

pub const NO_TOOL: &str = "a request of the API that no tool sends";

/// The tool that sends this request, or the command where there is none.
pub fn tool_for(request: &str) -> String {
    let told = known(request);
    told.unwrap_or_else(|| NO_TOOL.to_owned())
}

fn known(request: &str) -> Option<String> {
    let (method, path) = request.split_once(' ')?;
    if path == "/api/v1/me" {
        return Some("what_is_here".to_owned());
    }
    let inside = path.strip_prefix("/api/v1/organizations/")?;
    let (_, inside) = inside.split_once('/')?;
    let (inside, query) = inside.split_once('?').unwrap_or((inside, ""));
    let shows = |what: &str| format!("what_is_here with what={what}");
    let with = |tool: &str| {
        if query.is_empty() {
            tool.to_owned()
        } else {
            format!("{tool} with {}", query.replace('&', " and "))
        }
    };
    let parts: Vec<_> = inside.split('/').collect();
    Some(match (method, parts.as_slice()) {
        ("GET", ["explanation"]) => with("explain_sign_in"),
        ("GET", ["audit-log"]) => with("search_log"),
        ("GET", ["audit-log", "export"]) => "search_log".to_owned(),
        ("GET", ["apps", app, "people"]) => format!("who_can_use with app={app}"),
        ("GET", ["apps", app, "provisioning"]) => format!("hallkeep provisioning show {app}"),
        ("GET", ["apps", app, "provisioning", "waiting"]) => {
            format!("hallkeep provisioning waiting {app}")
        }
        ("PATCH", ["apps", app, "provisioning"]) => {
            format!("hallkeep provisioning connect {app} --address ADDRESS")
        }
        ("POST", ["apps", app, "provisioning", "workspace"]) => {
            format!("hallkeep provisioning workspace {app} --own")
        }
        // Only a file has them.
        ("GET", ["apps", _, "roles"]) | ("GET", ["export"]) => shows("file"),
        ("DELETE", ["apps", app, "sign-up"]) => format!("hallkeep app sign-up {app} --off"),
        (_, ["apps", app, "sign-up"]) => format!("hallkeep app sign-up {app}"),
        ("GET", ["apps", app, "organizations"]) => format!("hallkeep app opened-to {app}"),
        ("GET", ["apps-from-others"]) => "hallkeep app from-others".to_owned(),
        ("GET", ["offers"]) => "hallkeep offer list".to_owned(),
        ("GET", ["apps", ..]) => shows("apps"),
        ("GET", ["access-requests", ..]) => "hallkeep access-request list".to_owned(),
        ("GET", ["people", person, "departure"]) => {
            format!("departure_report with person={person}")
        }
        ("PUT", ["people", person, "departure", "ticks"]) => {
            format!("departure_report with person={person} and tick")
        }
        ("DELETE", ["people", person, "departure", "ticks"]) => {
            format!("departure_report with person={person} and untick")
        }
        ("GET", ["people", person, "outside-accounts"]) => {
            format!("hallkeep outside-login accounts {person}")
        }
        ("DELETE", ["people", person, "outside-accounts", account]) => {
            format!("hallkeep outside-login remove-account {person} {account}")
        }
        // Who is in it is told with each person.
        ("GET", ["groups", _, "members"]) | ("GET", ["people", ..]) => shows("people"),
        ("GET", ["groups", ..]) => shows("groups"),
        ("GET", ["invitations", ..]) => shows("invitations"),
        ("GET", ["keys" | "agents", ..]) => shows("keys"),
        ("GET", ["rules"]) => shows("rules"),
        ("GET", ["approvals", ..]) => shows("waiting"),
        ("GET", ["access"]) => "who_can_use".to_owned(),
        ("GET", ["saml"]) => "hallkeep saml show".to_owned(),
        ("POST", ["saml", "keys"]) => "hallkeep saml new-key".to_owned(),
        ("POST", ["apps", app, "saml", "people"]) => format!("hallkeep saml give-id {app}"),
        ("POST", ["saml", "keys", key, "sign"]) => {
            format!("hallkeep saml sign-with {key} --app")
        }
        ("GET", ["mail"]) => "hallkeep mail show".to_owned(),
        ("GET", ["templates"]) => "what_is_here with what=templates".to_owned(),
        ("GET", ["templates", name]) => {
            format!("what_is_here with what=templates and search={name}")
        }
        ("POST", ["apps"]) => "add_app".to_owned(),
        ("POST", ["access"]) => "give_access".to_owned(),
        ("DELETE", ["access", ..]) => "end_access".to_owned(),
        ("POST", ["invitations"]) => "invite_person".to_owned(),
        ("POST", ["invitations", _, "send-again"]) => "invite_person with new_link".to_owned(),
        ("POST", ["plans", _, "apply"]) => "apply_plan".to_owned(),
        ("POST", ["plans"])
        | ("POST", ["groups", ..] | ["apps", _, "roles"] | ["apps", _, "front-check"])
        | ("PATCH", ["rules"] | ["groups", ..] | ["apps", ..] | [""]) => "plan_changes".to_owned(),
        ("POST", ["people", _, "roles"]) | ("DELETE", ["people", _, "roles", _]) => {
            "give_role".to_owned()
        }
        ("DELETE", ["people", _]) => "person_leaves".to_owned(),
        ("POST", ["departures"]) => "person_leaves with people and now".to_owned(),
        ("PUT", ["leaving"]) => "person_leaves with people and on".to_owned(),
        ("PUT", ["people", _, "leaving"]) => "person_leaves with on".to_owned(),
        ("DELETE", ["people", _, "leaving"]) => "person_leaves with stays".to_owned(),
        ("GET", ["leaving"]) => shows("people"),
        ("GET", ["outside-logins"]) => "hallkeep outside-login list".to_owned(),
        ("GET", ["outside-logins", login]) => format!("hallkeep outside-login show {login}"),
        ("GET", ["outside-logins", login, "let-in"]) => {
            format!("hallkeep outside-login let-in {login}")
        }
        ("POST", ["outside-logins"]) => "hallkeep outside-login add".to_owned(),
        ("PATCH", ["outside-logins", login]) => format!("hallkeep outside-login set {login}"),
        ("DELETE", ["outside-logins", login]) => format!("hallkeep outside-login remove {login}"),
        ("POST", ["outside-logins", login, "turn-on"]) => {
            format!("hallkeep outside-login turn-on {login}")
        }
        ("POST", ["outside-logins", login, "turn-off"]) => {
            format!("hallkeep outside-login turn-off {login}")
        }
        // Whoever makes an app opens a login to its customers through the API alone (ticket 44, part 6).
        (_, ["outside-logins", _, "customers-of", _]) => NO_TOOL.to_owned(),
        // Through the API and the console: an admin sets a record in their DNS by hand (ticket 42, part g).
        (_, ["domains", ..]) => NO_TOOL.to_owned(),
        // A login by SAML is set up with ticket 45.
        ("POST", ["outside-logins", "metadata"]) => NO_TOOL.to_owned(),
        // What a person has to do by hand, or no file can say.
        ("PATCH", ["mail"]) => "hallkeep mail change".to_owned(),
        ("POST", ["keys"]) => "hallkeep key create".to_owned(),
        ("POST", ["apps", app, "secret"]) => format!("hallkeep app new-secret {app}"),
        ("POST", ["apps", app, "front-check", "proxy-key"]) => {
            format!("hallkeep front-check new-key {app}")
        }
        ("POST", ["apps", app, "offers"]) => format!("hallkeep offer make {app} --to"),
        ("DELETE", ["apps", app, "organizations", ..]) => format!("hallkeep app close {app} --to"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    #[test]
    fn a_request_is_told_as_the_tool_that_sends_it() {
        for (said, told) in [
            (
                "See \"GET /api/v1/organizations/{organization}/people\".",
                "See \"what_is_here with what=people\".",
            ),
            (
                "Give access: \"POST /api/v1/organizations/x/access\" with {\"app\": \"a\"}, or \"hallkeep access grant --app a\".",
                "Give access: \"give_access\" with {\"app\": \"a\"}.",
            ),
            (
                "Add it: \"POST /api/v1/organizations/x/apps/a/front-check\", or \"hallkeep front-check add a --host ...\". Then go on.",
                "Add it: \"plan_changes\". Then go on.",
            ),
            (
                "Make another: \"POST /api/v1/organizations/x/apps/a/secret\", or \"hallkeep app new-secret a\". The one before stops.",
                "Make another: \"hallkeep app new-secret a\" (no tool does this: a person types it). The one before stops.",
            ),
            (
                "\"GET /api/v1/organizations/x/explanation?reference=8AJ5-GNYW\" explains it.",
                "\"explain_sign_in with reference=8AJ5-GNYW\" explains it.",
            ),
            (
                "Ask \"GET /api/v1/organizations/x/explanation?person=PERSON&app=APP\".",
                "Ask \"explain_sign_in with person=PERSON and app=APP\".",
            ),
            (
                "\"GET /api/v1/organizations/x/audit-log?kind=tries_refused\" shows it.",
                "\"search_log with kind=tries_refused\" shows it.",
            ),
            (
                "It is as GET /api/v1/me gives. Then `PATCH /api/v1/organizations/x/rules`.",
                "It is as what_is_here gives. Then `plan_changes`.",
            ),
            (
                "Type \"hallkeep vouch\" at the machine, or \"hallkeep plan\".",
                "Type \"hallkeep vouch\" (no tool does this: a person types it) at the machine, or \"plan_changes\".",
            ),
            ("Send \"to\" again.", "Send \"to\" again."),
            (
                "Send it in \"secrets\", under \"apps.wiki.secret\". The command \"hallkeep plan\" does that.",
                NO_SECRETS,
            ),
            (
                "Then \"DELETE /api/v1/organizations/x/people/0193\".",
                "Then \"person_leaves\".",
            ),
            ("It is called \"hallkeep\".", "It is called \"hallkeep\"."),
            (
                "See \"POST /api/v1/unheard-of\".",
                "See \"a request of the API that no tool sends\".",
            ),
        ] {
            assert_eq!(with_tools(said), told);
        }
    }

    /// The sentences of the API, wherever it says them: each request in them is one that is known here.
    #[test]
    fn every_request_that_the_api_names_has_a_tool_or_a_command() {
        fn read(folder: &Path, unknown: &mut Vec<String>, seen: &mut usize) {
            for one in fs::read_dir(folder).unwrap() {
                let path = one.unwrap().path();
                if path.is_dir() {
                    read(&path, unknown, seen);
                    continue;
                }
                // The description is read by programs and not in an answer.
                if path.ends_with("description.rs") || path.ends_with("tests.rs") {
                    continue;
                }
                let text = fs::read_to_string(&path).unwrap();
                let code = text.lines().take_while(|line| *line != "#[cfg(test)]");
                for line in code.filter(|line| !line.trim_start().starts_with("//")) {
                    let line = line
                        .replace("{{", "{")
                        .replace("}}", "}")
                        .replace("\\\"", "\"");
                    let mut rest = line.as_str();
                    while let Some((_, request, after)) = next_request(rest) {
                        *seen += 1;
                        // One of any list, which its caller fills in.
                        if known(request).is_none() && !request.ends_with("/{list}") {
                            unknown.push(request.to_owned());
                        }
                        rest = after;
                    }
                }
            }
        }
        let api = Path::new(env!("CARGO_MANIFEST_DIR")).join("../api/src");
        let (mut unknown, mut seen) = (Vec::new(), 0);
        read(&api, &mut unknown, &mut seen);
        assert!(seen > 30, "{seen}");
        assert_eq!(unknown, Vec::<String>::new());
    }
}
