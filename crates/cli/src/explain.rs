//! Explaining a sign-in and trying one (ticket 18). Its commands stand beside
//! the others: `Command` in `commands` flattens this one.

use clap::Subcommand;
use reqwest::Url;
use serde_json::{Value, json};

use crate::place::Place;
use crate::problem::{Problem, with_commands};
use crate::run::{Done, Said, named, person_among};
use crate::server::{Ask, Server};
use crate::shown::{SHELLS, clean, flag, items, one_word, text, time};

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
        #[arg(conflicts_with_all = ["person", "app"])]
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
    /// Print the link of a test sign-in: open it to see what an app asks for and what it would be told of
    /// you.
    ///
    /// It works before anyone was given access. No code, token or answer is made, and the app is told nothing.
    #[command(after_help = "\
Examples:
  hallkeep try wiki
  hallkeep try wiki --sent 'https://login.example.com/oauth/authorize?client_id=...&redirect_uri=...'")]
    Try {
        /// The app's short name or its id
        app: String,
        /// The address that the app sends a browser to when somebody signs in, to try that very request.
        /// Without it, the request is made from how the app is set here. An app with SAML that sends its request
        /// as a form (HTTP-POST) has none in the address, so that one cannot be tried
        #[arg(long, value_name = "ADDRESS")]
        sent: Option<String>,
        #[command(flatten)]
        place: Place,
    },
}

impl Explain {
    pub(crate) fn place(&self) -> &Place {
        match self {
            Self::Explain { place, .. } | Self::Try { place, .. } => place,
        }
    }
}

pub async fn run(server: &Server, command: &Explain) -> Done {
    let (reference, person, app) = match command {
        Explain::Explain {
            reference,
            person,
            app,
            ..
        } => (reference, person, app),
        Explain::Try { app, sent, .. } => {
            let app = server.ask(Ask::get(&["apps", named(app)?])).await?;
            return Ok(Said::new(trial(&app, sent.as_deref())?, tried));
        }
    };
    if reference.is_none() && person.is_none() {
        return Err(Problem::usage(
            "sign_in_not_said",
            "Nothing says which sign-in it is about.",
            "Give the reference on the page that they were shown: \"hallkeep explain 7F3K-20QX\". Without one, say who and which app: \"hallkeep explain --person robin@example.com --app wiki\".",
        ));
    }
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

/// What of a request is tried as it is.
const TRIED: [&str; 12] = [
    "redirect_uri",
    "response_type",
    "response_mode",
    "scope",
    "code_challenge",
    "code_challenge_method",
    "prompt",
    "max_age",
    "claims",
    "request",
    "request_uri",
    "registration",
];

/// What is the app's own business or says who somebody is. That it was sent, how often and how long it
/// was can be wrong with a request, so something stands in its place.
const PRIVATE: [&str; 5] = [
    "state",
    "nonce",
    "id_token_hint",
    "login_hint",
    "acr_values",
];

/// As long as this, and as hard to read, with nothing of it.
fn in_its_place(value: &str) -> String {
    let instead = |letter: char| match letter {
        char::REPLACEMENT_CHARACTER => letter.to_string(),
        _ if letter.is_control() => letter.to_string(),
        _ => "x".repeat(letter.len_utf8()),
    };
    value.chars().map(instead).collect()
}

/// The names of the parameters that nobody here knows, such as `redirect_url`. Anything can be in them.
fn not_known(sent: &Url) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (name, _) in sent.query_pairs() {
        let is_known = name == "client_id"
            || TRIED.contains(&name.as_ref())
            || PRIVATE.contains(&name.as_ref());
        let name: String = clean(&name).chars().take(40).collect();
        if !is_known && !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names.truncate(5);
    names
}

fn broken(detail: &str) -> Problem {
    let fix = "Copy the whole address that the browser is at when the app sends it to Hallkeep, from https:// to the end, and put it in single quotes.";
    Problem::usage("value_wrong", detail.to_owned(), fix)
}

/// What the app sent, as an address with something in it.
fn whole(sent: &str) -> Result<Url, Problem> {
    let sent = Url::parse(sent.trim()).map_err(|_| broken("This is no whole address."))?;
    if sent.query().is_none() {
        return Err(broken("There is nothing after a ? in this address."));
    }
    Ok(sent)
}

/// What is wrong with where the app sends people.
fn elsewhere(title: &str, sent: &Url, right: &str) -> Option<String> {
    let mut at = sent.clone();
    at.set_query(None);
    at.set_fragment(None);
    (at.as_str() != right).then(|| {
        format!(
            "{title} sends people to {}, and should to {right}. Set that in {title}.",
            clean(at.as_str())
        )
    })
}

/// The same for an app with SAML. The link has what the app sent, letter for letter, since a signature is over
/// these.
fn trial_by_saml(app: &Value, sent: Option<&str>) -> Result<Value, Problem> {
    let (title, right) = (
        text(app, "/title"),
        text(app, "/saml_settings/sign_in_address"),
    );
    let no_address = || broken("The server gave no address of its own.");
    let mut link = Url::parse(&right).map_err(|_| no_address())?;
    link.path_segments_mut()
        .map_err(|()| no_address())?
        .pop()
        .extend(["try", &text(app, "/id")]);
    let mut notes = Vec::new();
    if let Some(sent) = sent {
        let sent = whole(sent)?;
        if !sent.query_pairs().any(|(name, _)| name == "SAMLRequest") {
            return Err(Problem::usage(
                "value_wrong",
                "There is no SAMLRequest in this address.",
                format!(
                    "Copy the address that the browser is at when {title} sends it to Hallkeep. If it never has a SAMLRequest, {title} sends its request as a form (HTTP-POST), and that cannot be tried: try it without --sent, and then open {title} itself."
                ),
            ));
        }
        notes.extend(elsewhere(&title, &sent, &right));
        link.set_query(sent.query());
    }
    Ok(json!({ "app": title, "address": link.as_str(), "notes": notes }))
}

/// The link that tries an app, and what can be seen from here to be wrong with what it sent.
fn trial(app: &Value, sent: Option<&str>) -> Result<Value, Problem> {
    let (title, client_id) = (text(app, "/title"), text(app, "/settings/client_id"));
    if app.get("saml").is_some_and(|saml| !saml.is_null()) {
        return trial_by_saml(app, sent);
    }
    if app.get("oidc").is_some_and(Value::is_null) {
        return Err(Problem::usage(
            "app_not_oidc",
            format!(
                "{title} signs nobody in with OpenID Connect or SAML, so nothing can be tried."
            ),
            "\"hallkeep app show\" says how it is set.",
        ));
    }
    let mut link = Url::parse(&text(app, "/settings/issuer"))
        .map_err(|_| broken("The server gave no address of its own."))?;
    link.set_path("/oauth/try");
    link.query_pairs_mut().append_pair("client_id", &client_id);
    let mut notes = Vec::new();
    if let Some(sent) = sent {
        let sent = whole(sent)?;
        let right = text(app, "/settings/authorization_address");
        notes.extend(elsewhere(&title, &sent, &right));
        let its = sent.query_pairs().find(|(name, _)| name == "client_id");
        let its = its.map(|(_, id)| clean(&id)).unwrap_or_default();
        if its != client_id {
            let its = if its.is_empty() { "none" } else { &its };
            notes.push(format!(
                "The client_id of {title} is {client_id}, and it sent {its}. Set that in {title}. The link goes on as if it were right."
            ));
        }
        let is_sent = |one: &str| sent.query_pairs().filter(|(name, _)| name == one).count();
        if is_sent("client_id") > 1 {
            notes.push(format!(
                "{title} sent its client_id twice, and nobody gets in like that. Look in {title} where the second one comes from. The link goes on as if it were there once."
            ));
        }
        if is_sent("id_token_hint") > 0 {
            notes.push(format!(
                "{title} sent an id_token_hint, which says for whom it asks. The link does not have it, so whether that is you is not looked at."
            ));
        }
        // What is not there was not sent, and is not to be made up.
        link.query_pairs_mut().append_pair("as_sent", "true");
        for (name, value) in sent.query_pairs() {
            if TRIED.contains(&name.as_ref()) {
                link.query_pairs_mut().append_pair(&name, &value);
            } else if PRIVATE.contains(&name.as_ref()) {
                let value = in_its_place(&value);
                link.query_pairs_mut().append_pair(&name, &value);
            }
        }
        let not_known = not_known(&sent);
        if !not_known.is_empty() {
            notes.push(format!(
                "Hallkeep passes over what it does not know, and {title} sent {}. If one of them is to be something else, such as redirect_uri, it has to have that name.",
                not_known.join(", ")
            ));
        }
    }
    Ok(json!({ "app": title, "address": link.as_str(), "notes": notes }))
}

fn tried(said: &Value) -> String {
    let app = text(said, "/app");
    let notes = items(said, "/notes").iter();
    let notes: String = notes
        .map(|note| format!("{}\n\n", text(note, "")))
        .collect();
    format!(
        "{notes}Open this in a browser, and sign in as yourself when you are asked to:\n\n  {}\n\nIt shows whether anything is wrong with what {app} asks for, whether {app} opens for you, and what it would be told of you. Nothing comes of it: no code, token or answer is made, and {app} hears nothing.",
        text(said, "/address")
    )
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
        let mut not_in_it = Vec::new();
        for request in commands {
            let command = command(request);
            let has_quotes = command.starts_with("hallkeep") && command.contains('\'');
            if command.starts_with("hallkeep") {
                left_out(request.get("body").unwrap_or(&Value::Null), &mut not_in_it);
            }
            lines.push(format!("  {command}"));
            if has_quotes {
                lines.push(format!("    {SHELLS}"));
            }
            for value in not_in_it.drain(..) {
                lines.push(format!("    {VALUE}: {value}"));
                lines.push("      Not every shell reads this the same, so it is not in the command. Type it there by hand, quoted as yours wants it.".to_owned());
            }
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
        ("PATCH", ["apps", app]) if body.get("saml").is_some() => vec!["saml", "change", app],
        ("PATCH", ["apps", app]) => vec!["app", "change", app],
        ("POST", ["apps", app, "secret"]) => vec!["app", "new-secret", app],
        ("POST", ["apps", app, "offers"]) => vec!["offer", "make", app],
        ("POST", ["apps", app, "customers"]) => vec!["app", "customers", "add", app],
        ("POST", ["offers", offer, "accept"]) => vec!["offer", "accept", offer],
        ("PATCH", ["rules"]) => vec!["rules", "change"],
        ("POST", ["apps", app, "saml", "people"]) => vec!["saml", "give-id", app],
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

/// What stands in a command for something that is no word of it.
const VALUE: &str = "VALUE";

/// What of a request's body its command has [`VALUE`] for, in the order in which it stands there.
fn left_out(body: &Value, found: &mut Vec<String>) {
    let one = match body {
        Value::Object(fields) => match numbered(fields) {
            Some(one) => one,
            None => return fields.values().for_each(|one| left_out(one, found)),
        },
        Value::Array(all) => return all.iter().for_each(|one| left_out(one, found)),
        Value::String(text) => clean(text),
        _ => return,
    };
    if quoted(&one) == VALUE {
        found.push(one);
    }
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
            "id_there" => "--id-there",
            "was" => "--was",
            "at_other_accounts" => "--at-other-accounts",
            "saml.checks_requests" => "--checks-requests",
            "saml.addresses" => "--address",
            "to" => "--to",
            "title" => "--title",
            "owner" => "--owner",
            "their_id" => "--their-id",
            "in_place_of" => "--in-place-of",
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
                // An address of an app with SAML, with the number that the app has for it.
                Value::Object(one) => numbered(one)?,
                other => other.to_string(),
            };
            words.push(flag.to_owned());
            words.push(quoted(&one));
        }
    }
    Some(words)
}

/// An address as "hallkeep saml change" takes it. None for what is no address.
fn numbered(one: &serde_json::Map<String, Value>) -> Option<String> {
    let address = clean(one.get("address")?.as_str()?);
    Some(match one.get("number").and_then(Value::as_u64) {
        Some(number) => format!("{number}={address}"),
        None => address,
    })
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
    one_word(word).unwrap_or_else(|| VALUE.to_owned())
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
    fn the_link_tries_what_the_app_sent() {
        let app = json!({ "title": "Wiki", "settings": {
            "issuer": "https://login.example.com", "client_id": "0193",
            "authorization_address": "https://login.example.com/oauth/authorize",
        } });
        const LINK: &str = "https://login.example.com/oauth/try?client_id=0193";
        let of = |sent: Option<&str>| {
            let made = trial(&app, sent).ok()?;
            let words = tried(&made);
            assert!(words.contains(&text(&made, "/address")));
            Some((text(&made, "/address"), items(&made, "/notes").len()))
        };
        assert_eq!(of(None), Some((LINK.to_owned(), 0)));
        let sent = "https://login.example.com/oauth/authorize?client_id=0193&scope=openid%20email&state=hush&nonce=hush&redirect_uri=https%3A%2F%2Fa.example.com%2F&scope=roles#x";
        let link = format!(
            "{LINK}&as_sent=true&scope=openid+email&state=xxxx&nonce=xxxx&redirect_uri=https%3A%2F%2Fa.example.com%2F&scope=roles"
        );
        assert_eq!(of(Some(sent)), Some((link, 0)));
        // What cannot be read still cannot be, and what is there twice still is.
        let sent = "https://login.example.com/oauth/authorize?client_id=0193&state=hush%00%FF&nonce=%C3%A4&nonce=";
        let link = format!("{LINK}&as_sent=true&state=xxxx%00%EF%BF%BD&nonce=xx&nonce=");
        assert_eq!(of(Some(sent)), Some((link, 0)));
        let elsewhere =
            "http://login.example.com/oauth/authorize?client_id=wiki&redirect_url=a&redirect_url=b";
        assert_eq!(
            of(Some(elsewhere)),
            Some((format!("{LINK}&as_sent=true"), 3))
        );
        let made = trial(&app, Some(elsewhere)).ok().unwrap();
        assert!(tried(&made).contains("Wiki sent redirect_url. "));
        for broken in ["", "wiki", "https://login.example.com/oauth/authorize"] {
            assert_eq!(of(Some(broken)), None);
        }
    }

    #[test]
    fn the_link_has_what_an_app_with_saml_sent_letter_for_letter() {
        const LOGIN: &str = "https://login.example.com/saml/0193";
        let app = json!({ "title": "Wiki", "id": "0194", "oidc": null, "saml": {},
            "saml_settings": { "sign_in_address": format!("{LOGIN}/sign-in") } });
        let of = |sent: Option<&str>| {
            let made = trial(&app, sent).ok()?;
            assert!(tried(&made).contains(&text(&made, "/address")));
            Some((text(&made, "/address"), items(&made, "/notes").len()))
        };
        let link = format!("{LOGIN}/try/0194");
        assert_eq!(of(None), Some((link.clone(), 0)));
        // Read and written again, the signature would be over something else.
        let query = "SAMLRequest=a%2fb%2B&RelayState=x+y%20z&SigAlg=c&Signature=d%3D";
        let with = format!("{link}?{query}");
        let sent = format!("{LOGIN}/sign-in?{query}#more");
        assert_eq!(of(Some(&sent)), Some((with.clone(), 0)));
        let sent = format!("https://login.example.com/saml/0195/sign-in?{query}");
        assert_eq!(of(Some(&sent)), Some((with, 1)));
        for broken in ["", "wiki", LOGIN] {
            assert_eq!(of(Some(broken)), None);
        }
        // As the browser is at when the request came as a form.
        let form = format!("{LOGIN}/sign-in?RelayState=a");
        let problem = trial(&app, Some(&form)).err().unwrap();
        assert!(format!("{problem:?}").contains("HTTP-POST"));
        let neither = json!({ "title": "Wiki", "oidc": null, "saml": null });
        assert!(trial(&neither, None).is_err());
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
                "PATCH",
                "/apps/wiki",
                json!({ "saml": { "addresses": [
                    { "address": "https://a.example.com/acs", "number": 0 },
                    { "address": "https://a.example.com/acs?a=b&c", "number": null },
                ] } }),
                "hallkeep saml change wiki --address 0=https://a.example.com/acs --address 'https://a.example.com/acs?a=b&c'",
            ),
            (
                "PATCH",
                "/apps/wiki",
                json!({ "saml": { "checks_requests": false } }),
                "hallkeep saml change wiki --checks-requests false",
            ),
            (
                "POST",
                "/apps/wiki/saml/people",
                json!({ "person": "0193", "id_there": "{id}", "was": ["0194", "0195"] }),
                "hallkeep saml give-id wiki --id-there ID --person 0193 --was 0194 --was 0195",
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
            ("https://a.example.com/';id;'", VALUE),
            ("https://a.example.com/\u{2019}", VALUE),
            ("a\\b", VALUE),
            ("a b", "'a b'"),
            ("`id`", "'`id`'"),
            ("{a;id}", "'{a;id}'"),
            ("~", "'~'"),
            ("", "''"),
            ("a\nid", VALUE),
        ] {
            assert_eq!(quoted(word), expected);
        }
        let body = json!({ "oidc": { "redirect_addresses": ["https://a.example.com/\n;id"] } });
        let told = request("PATCH", "/apps/wiki", body);
        assert_eq!(told, format!("hallkeep app change wiki --redirect {VALUE}"));
        // It is said beside the command, and for which shells that is.
        let addresses = ["https://a.example.com/'b", "https://a.example.com/?a=1&b=2"];
        let fix = json!({ "requests": [{
            "method": "PATCH",
            "path": "/api/v1/organizations/northwind/apps/wiki",
            "body": { "oidc": { "redirect_addresses": addresses } },
        }] });
        let told = explained(&json!({ "fix": fix }));
        let [hard, easy] = addresses;
        assert!(told.contains(&format!(
            "--redirect {VALUE} --redirect '{easy}'\n    {SHELLS}"
        )));
        assert!(told.contains(&format!("\n    {VALUE}: {hard}\n")), "{told}");
        assert!(!told.contains(&format!("{VALUE}: {easy}")), "{told}");
        // With the number that belongs to it.
        let fix = json!({ "requests": [{
            "method": "PATCH",
            "path": "/api/v1/organizations/northwind/apps/wiki",
            "body": { "saml": { "addresses": [{ "address": hard, "number": 3 }] } },
        }] });
        let told = explained(&json!({ "fix": fix }));
        assert!(
            told.contains(&format!(
                "hallkeep saml change wiki --address {VALUE}\n    {VALUE}: 3={hard}\n"
            )),
            "{told}"
        );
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
