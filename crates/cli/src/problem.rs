//! Why a command did not do what it was asked, for people and for programs.

use std::fmt;

use serde_json::{Value, json};

use crate::approvals::said_no_before;
use crate::departures::departure;
use crate::shown::{clean, items, pairs};

/// What a program sees of a command that failed. The numbers never change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// It failed, or it is not known whether it was done.
    Failed = 1,
    /// The command itself was wrong, and nothing was sent.
    Usage = 2,
    /// The server does not take the key.
    Key = 3,
    NotPermitted = 4,
    NotFound = 5,
    /// It does not go with what is there already.
    Conflict = 6,
    /// A value that was given cannot be taken.
    Refused = 7,
    /// Nothing was done, and the same can be tried again later.
    Later = 8,
    /// Nothing is wrong, and a person has to allow it first.
    Waits = 9,
    /// Nothing was done, because something would go that nobody can make again.
    ForGood = 10,
    /// Nothing is wrong with the command, and what it was asked about is not to be done yet.
    NotYet = 11,
}

impl Exit {
    /// Whether what is said is an answer, which goes to standard output, and no error.
    pub const fn is_answer(self) -> bool {
        matches!(self, Self::Waits | Self::NotYet)
    }
}

pub const EXIT_CODES: &str = "\
Exit codes:
  0  It was done.
  1  It failed, or it is not known whether it was done. The message says which.
  2  The command was wrong. Nothing was sent.
  3  The key is not one the server takes: unknown, ended or expired.
  4  The key's role does not allow it.
  5  Something that was named is not there.
  6  It does not go with what is there: a name in use, or a version that is old.
  7  A value that was given cannot be taken.
  8  Nothing was done. Try the same again later.
  9  A person has to allow it first. Nothing was done yet, and nothing is to be sent again.
  10 Nothing was done, because something would go that nobody can make again. The message says what.
  11 The answer is not a yes: \"hallkeep import authentik check\" says not to switch an app, or does not know.

With --json an error is an object on standard error. Decide by its \"code\", which never changes. When
something was done all the same, \"done\" in it says what. With 9 and 11 the object is on standard output,
because it is no error.";

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub exit: Exit,
    code: String,
    /// The problem as the server sent it, or as one of ours in the same form.
    said: Value,
    /// As the server sent it, before its advice was put in commands. For whoever types none.
    sent: Option<Value>,
    /// Whether a name and an address were given by flags, and not by themselves.
    by_flags: bool,
    /// More of it for people, after all else.
    below: Option<String>,
}

impl Problem {
    pub fn new(exit: Exit, code: &str, detail: impl Into<String>, fix: impl Into<String>) -> Self {
        Self {
            exit,
            code: code.to_owned(),
            said: json!({ "code": code, "detail": detail.into(), "fix": fix.into() }),
            sent: None,
            by_flags: false,
            below: None,
        }
    }

    /// With those whom it is about: under this name for a program, and written out for people.
    #[must_use]
    pub fn naming(mut self, name: &str, all: Vec<Value>, words: String) -> Self {
        if let Some(said) = self.said.as_object_mut() {
            said.insert(name.to_owned(), all.into());
        }
        self.below = Some(words);
        self
    }

    /// With more to do about it, after what there is.
    #[must_use]
    pub fn and(mut self, more: &str) -> Self {
        let fix = self
            .said
            .get("fix")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let fix = format!("{fix} {more}").trim().to_owned();
        if let Value::Object(said) = &mut self.said {
            said.insert("fix".to_owned(), fix.into());
        }
        self
    }

    /// As one of several that are wrong, about `of` at this field.
    pub(crate) fn as_fault(&self, field: &str, of: &str) -> Value {
        let detail = format!("{}: {}", clean(of), self.text("detail"));
        json!({ "field": field, "code": self.code, "detail": detail, "fix": self.text("fix") })
    }

    /// Of a command that takes a name and an address as `--name` and `--address`.
    pub(crate) fn by_flags(self) -> Self {
        Self {
            by_flags: true,
            ..self
        }
    }

    /// How a field of the API was given to the command.
    fn place(&self, field: &str) -> String {
        match field {
            "name" | "address" if self.by_flags => format!("--{field}"),
            other => given(other),
        }
    }

    /// Several things that are wrong, in the form in which the server says them.
    pub(crate) fn with_faults(
        exit: Exit,
        code: &str,
        detail: impl Into<String>,
        fix: impl Into<String>,
        faults: Vec<Value>,
    ) -> Self {
        let mut problem = Self::new(exit, code, detail, fix);
        if let Some(said) = problem.said.as_object_mut() {
            said.insert("faults".to_owned(), faults.into());
        }
        problem
    }

    /// With what would end if somebody left, to be read before it is done.
    pub(crate) fn with_departure(mut self, would: Value) -> Self {
        if let Some(said) = self.said.as_object_mut() {
            said.insert("would_end".to_owned(), would);
        }
        self
    }

    /// The file that the faults are in, by their lines.
    pub(crate) fn in_file(mut self, file: &str) -> Self {
        if let Some(said) = self.said.as_object_mut() {
            said.insert("file".to_owned(), file.into());
        }
        self
    }

    /// With what the command had done when it failed, and what the server said beside that. Whoever reads
    /// this one object has to learn that something was done.
    pub(crate) fn after(mut self, done: &[Value], warning: Option<&str>) -> Self {
        if let Some(said) = self.said.as_object_mut() {
            if !done.is_empty() {
                said.insert("done".to_owned(), done.into());
            }
            said.extend(warning.map(|warning| ("warning".to_owned(), warning.into())));
        }
        self
    }

    pub fn usage(code: &str, detail: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::new(Exit::Usage, code, detail, fix)
    }

    /// What the server answered in place of what was asked. None when it is not in the form in which
    /// Hallkeep says what is wrong.
    pub(crate) fn from_server(status: u16, mut said: Value) -> Option<Self> {
        let code = said.get("code")?.as_str()?.to_owned();
        said.get("detail")?.as_str()?;
        let sent = Some(said.clone());
        in_commands(&mut said);
        let exit = match (code.as_str(), status) {
            // The server lost sight of it in the middle.
            ("database_interrupted" | "took_too_long", _) => Exit::Failed,
            ("goes_for_good", _) => Exit::ForGood,
            (_, 401) => Exit::Key,
            (_, 403) => Exit::NotPermitted,
            (_, 404) => Exit::NotFound,
            (_, 409 | 412) => Exit::Conflict,
            (_, 400 | 413 | 415 | 422) => Exit::Refused,
            (_, 429 | 503) => Exit::Later,
            _ => Exit::Failed,
        };
        Some(Self {
            exit,
            code,
            said,
            sent,
            by_flags: false,
            below: None,
        })
    }

    /// For a command that gives the whole list: it takes no `--limit`, which the server advises for a list that
    /// takes too long.
    pub(crate) fn without_a_limit(mut self) -> Self {
        if self.code == "too_much_to_read"
            && let Some(fix) = self.said.get_mut("fix")
        {
            *fix = json!("Try again in a moment. If it goes on, tell whoever runs Hallkeep.");
        }
        self
    }

    /// What to do when more goes for good than whoever typed it said they know of.
    pub(crate) fn for_good(mut self, was_said: bool) -> Self {
        if self.exit == Exit::ForGood
            && let Some(fix) = self.said.get_mut("fix")
        {
            *fix = json!(if was_said {
                "Something of this came a moment ago. If that is what you want, type the same again."
            } else {
                "If that is what you want, say so with --for-good."
            });
        }
        self
    }

    /// The whole answer of a command that is asked whether to do something, when it is not a yes.
    pub(crate) fn not_yet(answer: Value, words: String) -> Self {
        Self {
            exit: Exit::NotYet,
            code: "not_yet".to_owned(),
            said: answer,
            sent: None,
            by_flags: false,
            below: Some(words),
        }
    }

    /// The server keeps the change until a person allows it. It is no error, and whoever asked still has to
    /// learn that it was not done.
    pub(crate) fn waits(mut said: Value) -> Self {
        let sent = Some(said.clone());
        in_commands(&mut said);
        Self {
            exit: Exit::Waits,
            code: "waits_for_approval".to_owned(),
            said,
            sent,
            by_flags: false,
            below: None,
        }
    }

    pub(crate) fn into_sent(self) -> Value {
        self.sent.unwrap_or(self.said)
    }

    /// What waits, for people.
    fn told(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}", self.text("detail"))?;
        for one in items(&self.said, "/approval/says") {
            write!(f, "\n  {}", clean(one.as_str().unwrap_or_default()))?;
        }
        let approval = self.said.get("approval").unwrap_or(&Value::Null);
        let before = said_no_before(approval);
        if !before.is_empty() {
            write!(f, "\n\n{}", pairs(&before))?;
        }
        let page = crate::shown::text(&self.said, "/approval/page");
        write!(
            f,
            "\n\nThe page to allow it on:\n\n  {page}\n\n{}",
            self.text("fix")
        )?;
        let secret = self.text("secret");
        if !secret.is_empty() {
            write!(
                f,
                "\n\nThis is shown once, and works from the moment that a person allows it:\n\n  {secret}"
            )?;
        }
        Ok(())
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    /// For a program.
    pub fn to_json(&self) -> String {
        format!("{:#}", self.said)
    }

    fn text(&self, name: &str) -> String {
        text(&self.said, name)
    }
}

fn text(value: &Value, name: &str) -> String {
    clean(value.get(name).and_then(Value::as_str).unwrap_or_default())
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.exit == Exit::Waits {
            return self.told(f);
        }
        if let (Exit::NotYet, Some(words)) = (self.exit, &self.below) {
            return f.write_str(words);
        }
        let faults = self.said.get("faults").and_then(Value::as_array);
        let faults = faults.map(Vec::as_slice).unwrap_or_default();
        let code = clean(&self.code);
        let file = self.text("file");
        if let Some(would) = self.said.get("would_end") {
            // One report, or one for each of several.
            let each = would
                .as_array()
                .map_or_else(|| std::slice::from_ref(would), Vec::as_slice);
            for one in each {
                write!(f, "{}\n\n", departure(one))?;
            }
        }
        match faults {
            // As compilers say it, so that an editor finds the place.
            [_, ..] if !file.is_empty() => {
                write!(f, "{} [{code}]", self.text("detail"))?;
                for one in faults {
                    let place = |name| one.get(name).and_then(Value::as_u64);
                    let place = match (place("line"), place("column")) {
                        (Some(line), Some(column)) => format!("{file}:{line}:{column}"),
                        _ => file.clone(),
                    };
                    let field = text(one, "field");
                    let between = if field.is_empty() { "" } else { ": " };
                    let (detail, code) = (text(one, "detail"), text(one, "code"));
                    write!(f, "\n\n{place}{between}{field}: {detail} [{code}]")?;
                    write!(f, "\n  {}", text(one, "fix"))?;
                }
            }
            [] => write!(
                f,
                "{} [{code}]\n  {}",
                self.text("detail"),
                self.text("fix")
            )?,
            [only] => {
                let place = self.place(&text(only, "field"));
                let (detail, fix) = (text(only, "detail"), fix_of(only));
                write!(f, "{place}: {detail} [{code}]\n  {fix}")?;
            }
            several => {
                write!(f, "{} [{code}]", self.text("detail"))?;
                for one in several {
                    let place = self.place(&text(one, "field"));
                    let (detail, fix) = (text(one, "detail"), fix_of(one));
                    write!(f, "\n  {place}: {detail} {fix}")?;
                }
            }
        }
        let reference = self.text("reference");
        if self.exit == Exit::Failed && !reference.is_empty() {
            write!(f, "\n  Its reference in the server's log is {reference}.")?;
        }
        if let Some(below) = &self.below {
            write!(f, "\n\n{below}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Problem {}

/// What to do about a fault. A few are done with a flag that the API does not have.
fn fix_of(fault: &Value) -> String {
    match text(fault, "field").as_str() {
        "oidc.pkce_required" => "Leave out --no-pkce, or --pkce false.".to_owned(),
        _ => text(fault, "fix"),
    }
}

/// How a field of the API is given to the command.
fn given(field: &str) -> String {
    let (name, number) = match field.split_once('[') {
        Some((name, number)) => {
            let number = number.split(']').next().unwrap_or_default();
            (name, number.parse::<usize>().ok())
        }
        None => (field, None),
    };
    let flag = match name {
        "name" => "The name",
        "template" => "--template",
        "blanks" => "--blank",
        name if name.starts_with("blanks.") => {
            return format!("--blank {}=", name.trim_start_matches("blanks."));
        }
        "agent" => "The agent's name",
        "title" => "--title",
        "given_name" => "--given-name",
        "family_name" => "--family-name",
        "needs_full_name" => "--needs-full-name",
        "oidc.redirect_addresses" => "--redirect",
        "oidc.logout_addresses" => "--logout",
        "oidc.pkce_required" => "PKCE",
        "oidc.groups_in_id_token" => "--groups-in-id-token",
        "oidc.profile_in_id_token" => "--profile-in-id-token",
        "oidc.offline_access" => "--offline-access",
        "oidc.outlasts_sign_out" => "--outlasts-sign-out",
        "oidc.tell_sign_out_address" => "--tell-sign-out",
        "saml.id" => "--id",
        "saml.addresses" => "--address",
        "saml.certificates" => "--certificate",
        "saml.checks_requests" => "--checks-requests",
        "saml.answers_anyway" => "--answers-anyway",
        "saml.naming.from" => "--name-from",
        "saml.naming.format" => "--name-format",
        "saml.naming.within" => "--name-within",
        "saml.naming.meant_for" => "--name-for",
        "saml.attributes" => "--attribute",
        "saml.signed" => "--signed",
        "saml.another_account" => "--another-account",
        "id_there" => "--id-there",
        "text" => "--file",
        "launch_address" => "--launch",
        "host" => "--host",
        "address" => "The address",
        "groups" => "--group",
        "people" => "Person",
        "send" => "--by-hand",
        "port" => "--port",
        "security" => "--security",
        "login" => "--login",
        "password" => "--password-file",
        "token" => "--token-file",
        "closing" => "--closing",
        "puts_right" => "--puts-right",
        "closes" => "--closes",
        name if name.starts_with("ways.") => {
            return format!("--{}", name.trim_start_matches("ways.").replace('_', "-"));
        }
        "issuer" => "--issuer",
        "client_id" => "--client-id",
        "client_secret" => "--secret-file",
        "only_domain" => "--only-domain",
        "only_with" | "only_with.claim" | "only_with.is" => "--claim",
        "lets_in" => "--lets-in",
        "end_agents" => "--end-agent",
        "kept_certificates" => "--keep-certificate",
        "names_are_addresses" => "--names-are-addresses",
        "sender" => "--sender",
        "sender_name" => "--sender-name",
        "keeps_apart" => "--keeps-apart",
        "waits" => "--wait",
        "proxy_networks" => "--network",
        "expires_in_days" => "--days",
        "apps" => "--app",
        "read_only" => "--read-only",
        "to" => "--to",
        "external_id" => "--external-id",
        "methods" => "--method",
        "second_step" => "--second-step",
        "idle_minutes" => "--idle-minutes",
        "longest_hours" => "--longest-hours",
        "audit_kept_days" => "--audit-kept-days",
        "Idempotency-Key" => "--idempotency-key",
        "If-Match" => "--if-version",
        "app" | "group" | "person" | "role" | "kind" | "actor" | "about" | "from" | "until"
        | "reference" | "search" | "state" => return format!("--{name}"),
        other => other,
    };
    match number {
        Some(number) => format!("{flag} number {}", number + 1),
        None => flag.to_owned(),
    }
}

/// Puts commands in the place of the requests that the server's `fix` names, for whoever reads it
/// typed a command.
fn in_commands(said: &mut Value) {
    if let Some(Value::String(fix)) = said.get_mut("fix") {
        *fix = with_commands(fix);
    }
    let faults = said.get_mut("faults").and_then(Value::as_array_mut);
    for fault in faults.into_iter().flatten() {
        in_commands(fault);
    }
}

/// A setting of an app with SAML that stands beside the request that sends it becomes the whole command, or
/// whoever reads it has to know that this is not one of `hallkeep app change`.
fn whole_commands(text: &str) -> String {
    let mut told = String::new();
    let mut rest = text;
    while let Some((before, one)) = rest.split_once("\"saml.") {
        told.push_str(before);
        let command = one.split_once("\": ").and_then(|(field, after)| {
            let (value, after) = after.split_once(" in \"PATCH /api/v1/organizations/")?;
            let (path, after) = after.split_once('"')?;
            let (_, app) = path.split_once("/apps/")?;
            let flag = given(&format!("saml.{field}"));
            let value = match field {
                "certificates" => "FILE",
                _ => value.trim_matches('"'),
            };
            let is_one = |word: &str| !word.contains(['"', ' ', '/']);
            (flag.starts_with("--") && is_one(field) && is_one(value) && is_one(app)).then(|| {
                (
                    format!("\"hallkeep saml change {app} {flag} {value}\""),
                    after,
                )
            })
        });
        match command {
            Some((command, after)) => {
                told.push_str(&command);
                rest = after;
            }
            None => {
                told.push_str("\"saml.");
                rest = one;
            }
        }
    }
    told.push_str(rest);
    told
}

/// The parts between quotes that are a request of the API become the command that sends it.
pub(crate) fn with_commands(text: &str) -> String {
    if let Some((before, after)) = text.split_once("If-Match: \"")
        && let Some((version, after)) = after.split_once('"')
    {
        return format!("{before}--if-version {version}{after}");
    }
    let text = &whole_commands(text);
    let text = text.replace("\"hand_me_the_link\": true", "\"--hand-me-the-link\"");
    let text = text.replace("\"login\": null", "--login \"\"");
    let text = text.replace("\"names_are_addresses\": true", "--names-are-addresses");
    let text = text.replace("\"kept_certificates\"", "--keep-certificate");
    let text = text.replace("\"without_ids\" as true", "--without-ids");
    let text = text.replace("\"another_account\": true", "--another-account");
    let text = text.replace("\"saml.answers_anyway\": true", "--answers-anyway true");
    let text = text.replace("\"answers_anyway\": true", "--answers-anyway true");
    let text = ["from", "format"].iter().fold(text, |text, part| {
        text.replace(
            &format!("\"saml.naming.{part}\": \""),
            &format!("\"--name-{part} "),
        )
    });
    let text = text.replace(", with \"saml\"", ", with \"hallkeep saml add\"");
    let text = text.replace("in `was`", "with --was");
    let text = ["kept", "given_up"].iter().fold(text, |text, what| {
        text.replace(
            &format!("\"at_other_accounts\": \"{what}\""),
            &format!("--at-other-accounts {what}"),
        )
    });
    let text = text.replace(
        "the same request with \"apps_stay\": true",
        "the same command with --apps-stay",
    );
    // What a new connection to an app lacks, and the number that whoever says whose a workspace is has read.
    let text = [
        ("Add \"address\",", "Add --address,"),
        (
            "Add \"token\".",
            "Add --token-file, or --new-token to be asked.",
        ),
        (
            "Give \"token\" too,",
            "Give --new-token or --token-file too,",
        ),
        (
            "send the number that it has under \"closed_when_said\" now",
            "give --closes the number that it has now",
        ),
    ]
    .iter()
    .fold(text, |text, (said, told)| text.replace(said, told));
    let parts: Vec<_> = text
        .split('"')
        .map(|part| command_for(part).unwrap_or_else(|| part.to_owned()))
        .collect();
    // Which app it is stands beside the request, and is a word of the command.
    let text = parts
        .join("\"")
        .replace("--app\" with \"app\": \"", "--app ")
        .replace("--app\" with \"app\"", "--app APP\"");
    // What an app with SAML alone has is changed by a command of its own.
    if text.contains("\"--address\"") || text.contains("\"--attribute\"") {
        return text.replace("\"hallkeep app change ", "\"hallkeep saml change ");
    }
    text
}

fn command_for(request: &str) -> Option<String> {
    if request == "GET /api/v1/me" {
        return Some("hallkeep whoami".to_owned());
    }
    if matches!(request, "allow_remove" | "takes_over" | "let_go") {
        return Some(format!("--{}", request.replace('_', "-")));
    }
    if matches!(request, "limit" | "from" | "until") {
        return Some(format!("--{request}"));
    }
    if matches!(
        request,
        "methods"
            | "second_step"
            | "idle_minutes"
            | "longest_hours"
            | "external_id"
            | "host"
            | "port"
            | "security"
            | "login"
            | "password"
            | "sender"
            | "keeps_apart"
            | "waits"
    ) {
        return Some(given(request));
    }
    if matches!(
        request,
        "saml.answers_anyway" | "saml.naming.meant_for" | "saml.addresses" | "saml.attributes"
    ) {
        return Some(given(request));
    }
    if matches!(request, "saml.checks_requests" | "checks_requests") {
        return Some("--checks-requests".to_owned());
    }
    if matches!(
        request,
        "redirect_addresses" | "logout_addresses" | "profile_in_id_token"
    ) {
        return Some(given(&format!("oidc.{request}")));
    }
    let (method, path) = request.split_once(' ')?;
    let inside = path.strip_prefix("/api/v1/organizations/")?;
    let (_, path) = inside.split_once('/')?;
    // Where the server means any of several.
    let path = path.replace("{app}", "APP");
    let parts: Vec<_> = path.split('/').collect();
    Some(match (method, parts.as_slice()) {
        ("GET", ["people"]) => "hallkeep person list".to_owned(),
        ("GET", ["templates"]) => "hallkeep app templates".to_owned(),
        ("GET", ["templates", name]) => {
            let word = hallkeep_core::plain_or(name, "NAME");
            format!("hallkeep app templates {word}")
        }
        ("GET", ["invitations"]) => "hallkeep invitation list".to_owned(),
        ("POST", ["invitations"]) => "hallkeep person invite".to_owned(),
        ("GET", ["invitations?state=open"]) => "hallkeep invitation list --state open".to_owned(),
        ("GET", ["invitations", id]) => format!("hallkeep invitation show {id}"),
        ("POST", ["invitations", id, "send-again"]) => {
            format!("hallkeep invitation send-again {id}")
        }
        ("GET", ["saml"]) => "hallkeep saml show".to_owned(),
        ("POST", ["saml", "keys"]) => "hallkeep saml new-key".to_owned(),
        ("POST", ["saml", "keys", key, "sign"]) => format!("hallkeep saml sign-with {key} --app"),
        ("POST", ["apps", app, "saml", "people"]) => format!("hallkeep saml give-id {app}"),
        ("GET", ["people", person, "outside-accounts"]) => {
            format!("hallkeep outside-login accounts {person}")
        }
        ("DELETE", ["people", person, "outside-accounts", account]) => {
            format!("hallkeep outside-login remove-account {person} {account}")
        }
        ("GET", ["outside-logins"]) => "hallkeep outside-login list".to_owned(),
        ("GET", ["outside-logins", login]) => format!("hallkeep outside-login show {login}"),
        ("GET", ["outside-logins", login, "let-in"]) => {
            format!("hallkeep outside-login let-in {login}")
        }
        ("PATCH", ["outside-logins", login]) => format!("hallkeep outside-login set {login}"),
        ("DELETE", ["outside-logins", login]) => format!("hallkeep outside-login remove {login}"),
        ("POST", ["outside-logins", login, "turn-on"]) => {
            format!("hallkeep outside-login turn-on {login}")
        }
        ("POST", ["outside-logins", login, "turn-off"]) => {
            format!("hallkeep outside-login turn-off {login}")
        }
        ("GET", ["mail"]) => "hallkeep mail show".to_owned(),
        ("PATCH", ["mail"]) => "hallkeep mail change".to_owned(),
        ("GET", ["groups"]) => "hallkeep group list".to_owned(),
        ("GET", ["groups", group, "members"]) => format!("hallkeep group show {group}"),
        ("GET", ["apps"]) => "hallkeep app list".to_owned(),
        ("GET", ["apps", app]) => format!("hallkeep app show {app}"),
        ("GET", ["apps", app, "customers"]) => format!("hallkeep app customers list {app}"),
        ("GET", ["apps", app, asked]) if asked.starts_with("customers?their_id=") => {
            format!("hallkeep app customers list {app} --their-id TEXT")
        }
        ("GET", [asked]) if asked.starts_with("explanation?") => {
            let (_, asked) = asked.split_once('?')?;
            match asked.split_once('&') {
                None => format!("hallkeep explain {}", asked.strip_prefix("reference=")?),
                Some((person, app)) => format!(
                    "hallkeep explain --person {} --app {}",
                    person.strip_prefix("person=")?,
                    app.strip_prefix("app=")?
                ),
            }
        }
        ("GET", [asked]) if asked.starts_with("audit-log?about=") => {
            format!("hallkeep audit --about {}", asked.split_once('=')?.1)
        }
        ("GET", [asked]) if asked.starts_with("audit-log?kind=") => {
            format!("hallkeep audit --kind {}", asked.split_once('=')?.1)
        }
        ("GET", ["access"]) => "hallkeep access list".to_owned(),
        ("GET", ["access-requests"]) => "hallkeep access-request list".to_owned(),
        ("GET", ["audit-log"]) => "hallkeep audit".to_owned(),
        ("GET", ["people", person]) => format!("hallkeep person show {person}"),
        ("GET", ["people", person, "departure?before=true"]) => {
            format!("hallkeep person departure {person} --before")
        }
        ("POST", ["people", person, "roles"]) => format!("hallkeep person give-role {person}"),
        ("DELETE", ["people", "{person}"]) => "hallkeep person end PERSON".to_owned(),
        ("DELETE", ["people", person]) => format!("hallkeep person end {person}"),
        ("PUT", ["people", _, "leaving"]) => "hallkeep person end PERSON --on TIME".to_owned(),
        ("DELETE", ["people", _, "leaving"]) => "hallkeep person stay PERSON".to_owned(),
        ("GET", ["leaving"]) => "hallkeep person list".to_owned(),
        ("PATCH", ["apps", app]) => format!("hallkeep app change {app}"),
        ("GET", ["apps", app, "provisioning"]) => format!("hallkeep provisioning show {app}"),
        ("GET", ["apps", app, "provisioning", "waiting"]) => {
            format!("hallkeep provisioning waiting {app}")
        }
        ("POST", ["apps", app, "provisioning", "again"]) => {
            format!("hallkeep provisioning again {app}")
        }
        ("PATCH", ["apps", app, "provisioning"]) => {
            format!("hallkeep provisioning connect {app} --address ADDRESS")
        }
        ("POST", ["apps", app, "provisioning", "workspace"]) => {
            format!("hallkeep provisioning workspace {app} --own")
        }
        ("POST", ["apps", app, "provisioning", "preview"]) => {
            format!("hallkeep provisioning preview {app}")
        }
        ("POST", ["apps", app, "provisioning", "preview", _, "yes"]) => {
            format!("hallkeep provisioning agree {app}")
        }
        ("GET", ["rules"]) => "hallkeep rules show".to_owned(),
        ("PATCH", ["rules"]) => "hallkeep rules change".to_owned(),
        ("GET", ["look"]) => "hallkeep look show".to_owned(),
        ("PATCH", ["look"]) => "hallkeep look set".to_owned(),
        ("GET", ["apps", app, "look"]) => format!("hallkeep look show --app {app}"),
        ("PATCH", ["apps", app, "look"]) => format!("hallkeep look set --app {app}"),
        ("GET", ["apps", app, "roles"]) => format!("hallkeep app-role list {app}"),
        ("GET", ["apps", app, "organizations"]) => format!("hallkeep app opened-to {app}"),
        ("GET", ["apps", app, "sign-up"]) => format!("hallkeep app sign-up {app}"),
        ("DELETE", ["apps", app, "sign-up"]) => format!("hallkeep app sign-up {app} --off"),
        ("DELETE", ["apps", app, "organizations", ""]) => format!("hallkeep app close {app} --to"),
        ("POST", ["apps", app, "offers"]) => format!("hallkeep offer make {app} --to"),
        ("GET", ["apps-from-others"]) => "hallkeep app from-others".to_owned(),
        ("GET", ["offers"]) => "hallkeep offer list".to_owned(),
        ("POST", ["plans"]) => "hallkeep plan FILE".to_owned(),
        ("GET", ["audit-log", "export"]) => "hallkeep audit --export FILE".to_owned(),
        ("GET", ["keys"]) => "hallkeep key list".to_owned(),
        ("POST", ["keys"]) => "hallkeep key create".to_owned(),
        ("GET", ["approvals?waiting=true"]) => "hallkeep approval list".to_owned(),
        ("GET", ["approvals"]) => "hallkeep approval list --all".to_owned(),
        ("GET", ["approvals", approval]) => format!("hallkeep approval show {approval}"),
        ("GET", ["agents", agent]) => format!("hallkeep agent show {agent}"),
        ("POST", ["access"]) => "hallkeep access grant".to_owned(),
        ("POST", ["apps", app, "secret"]) => format!("hallkeep app new-secret {app}"),
        ("POST", ["apps", app, "front-check"]) => {
            format!("hallkeep front-check add {app} --host HOST")
        }
        ("POST", ["apps", app, "front-check", "proxy-key"]) => {
            format!("hallkeep front-check new-key {app}")
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_told_as_the_command_that_sends_it() {
        for (fix, told) in [
            (
                "List what there is with \"GET /api/v1/organizations/northwind/apps\", and use the id from there.",
                "List what there is with \"hallkeep app list\", and use the id from there.",
            ),
            (
                "\"GET /api/v1/organizations/northwind/groups/staff/members\" lists who is in it.",
                "\"hallkeep group show staff\" lists who is in it.",
            ),
            (
                "\"GET /api/v1/me\" says what",
                "\"hallkeep whoami\" says what",
            ),
            (
                "Use \"DELETE /api/v1/organizations/northwind/apps/wiki/organizations/\" with its id.",
                "Use \"hallkeep app close wiki --to\" with its id.",
            ),
            (
                "Send \"idle_minutes\" with a value that can be met.",
                "Send \"--idle-minutes\" with a value that can be met.",
            ),
            (
                "\"GET /api/v1/organizations/northwind/explanation?reference=7F3K-20QX\" explains it.",
                "\"hallkeep explain 7F3K-20QX\" explains it.",
            ),
            (
                "Send it as \"logout_addresses\" with \"PATCH /api/v1/organizations/northwind/apps/wiki\".",
                "Send it as \"--logout\" with \"hallkeep app change wiki\".",
            ),
            (
                "\"GET /api/v1/organizations/northwind/audit-log?kind=tries_refused\" shows how often.",
                "\"hallkeep audit --kind tries_refused\" shows how often.",
            ),
            (
                "Ask: \"GET /api/v1/organizations/northwind/explanation?person=PERSON&app=APP\".",
                "Ask: \"hallkeep explain --person PERSON --app APP\".",
            ),
            (
                "\"GET /api/v1/organizations/northwind/apps/APP\" shows it.",
                "\"hallkeep app show APP\" shows it.",
            ),
            (
                "Pass it on with \"hand_me_the_link\": true, or send \"login\": null and \"password\".",
                "Pass it on with \"--hand-me-the-link\", or send --login \"\" and \"--password-file\".",
            ),
            (
                "Use \"POST /api/v1/organizations/northwind/people/0193/roles\" and the role owner.",
                "Use \"hallkeep person give-role 0193\" and the role owner.",
            ),
            (
                "Use \"POST /api/v1/organizations/northwind/invitations/0193/send-again\".",
                "Use \"hallkeep invitation send-again 0193\".",
            ),
            (
                "Invite them with \"POST /api/v1/organizations/northwind/invitations\".",
                "Invite them with \"hallkeep person invite\".",
            ),
            (
                "\"GET /api/v1/organizations/northwind/invitations?state=open\" lists them.",
                "\"hallkeep invitation list --state open\" lists them.",
            ),
            (
                "Look: \"GET /api/v1/organizations/northwind/saml\". Or \"POST /api/v1/organizations/northwind/saml/keys\".",
                "Look: \"hallkeep saml show\". Or \"hallkeep saml new-key\".",
            ),
            (
                "Say so: \"POST /api/v1/organizations/northwind/saml/keys/0193/sign\" with \"app\": \"notes\".",
                "Say so: \"hallkeep saml sign-with 0193 --app notes\".",
            ),
            (
                "Say so of it: \"POST /api/v1/organizations/northwind/saml/keys/KEY/sign\" with \"app\", where KEY is its id.",
                "Say so of it: \"hallkeep saml sign-with KEY --app APP\", where KEY is its id.",
            ),
            (
                "First: the same request with \"apps_stay\": true.",
                "First: the same command with --apps-stay.",
            ),
            (
                "Say so before anybody opens it: \"another_account\": true.",
                "Say so before anybody opens it: --another-account.",
            ),
            (
                "Add it again under another short name, with \"saml\".",
                "Add it again under another short name, with \"hallkeep saml add\".",
            ),
            (
                "Send it again with everybody who had it in `was`: 7.",
                "Send it again with everybody who had it with --was: 7.",
            ),
            (
                "Say it: \"at_other_accounts\": \"kept\" when both have it, and \"at_other_accounts\": \"given_up\" when not.",
                "Say it: --at-other-accounts kept when both have it, and --at-other-accounts given_up when not.",
            ),
            (
                "Say whose it is: \"POST /api/v1/organizations/northwind/apps/notes/saml/people\" gives it to one.",
                "Say whose it is: \"hallkeep saml give-id notes\" gives it to one.",
            ),
            (
                "If it posts its requests, change \"saml.checks_requests\" to false.",
                "If it posts its requests, change \"--checks-requests\" to false.",
            ),
            (
                "If it cannot be told to, \"saml.answers_anyway\": true lets people in all the same.",
                "If it cannot be told to, --answers-anyway true lets people in all the same.",
            ),
            (
                "Give it those with \"saml.naming.from\": \"permanent_id\", or set \"saml.naming.meant_for\".",
                "Give it those with \"--name-from permanent_id\", or set \"--name-for\".",
            ),
            (
                "Give it \"saml.naming.from\": \"address\" in \"PATCH /api/v1/organizations/northwind/apps/wiki\", or \"saml.answers_anyway\": true in \"PATCH /api/v1/organizations/northwind/apps/wiki\".",
                "Give it \"hallkeep saml change wiki --name-from address\", or \"hallkeep saml change wiki --answers-anyway true\".",
            ),
            (
                "Give it \"saml.certificates\": [\"CERTIFICATE\"] in \"PATCH /api/v1/organizations/northwind/apps/wiki\".",
                "Give it \"hallkeep saml change wiki --certificate FILE\".",
            ),
            // Nothing that is more than a word gets into a command.
            (
                "Give it \"saml.id\": \"a b\" in \"PATCH /api/v1/organizations/northwind/apps/wiki\".",
                "Give it \"saml.id\": \"a b\" in \"hallkeep app change wiki\".",
            ),
            (
                "\"GET /api/v1/organizations/northwind/apps/wiki/customers?their_id=...\" shows which one.",
                "\"hallkeep app customers list wiki --their-id TEXT\" shows which one.",
            ),
            ("\"GET /api/v1/unheard-of\"", "\"GET /api/v1/unheard-of\""),
            (
                "Use \"POST /api/v1/organizations/northwind/apps/{app}/secret\" for each.",
                "Use \"hallkeep app new-secret APP\" for each.",
            ),
            ("Leave it out.", "Leave it out."),
            (
                "A smaller \"limit\", or a later \"from\".",
                "A smaller \"--limit\", or a later \"--from\".",
            ),
            (
                "Read them with \"POST /api/v1/organizations/northwind/apps/notes/provisioning/preview\". Then \"POST /api/v1/organizations/northwind/apps/notes/provisioning/preview/{preview}/yes\".",
                "Read them with \"hallkeep provisioning preview notes\". Then \"hallkeep provisioning agree notes\".",
            ),
            (
                "See \"GET /api/v1/organizations/northwind/apps/notes/provisioning/waiting\", or \"POST /api/v1/organizations/northwind/apps/notes/provisioning/again\".",
                "See \"hallkeep provisioning waiting notes\", or \"hallkeep provisioning again notes\".",
            ),
            (
                "Connect it with \"PATCH /api/v1/organizations/northwind/apps/notes/provisioning\".",
                "Connect it with \"hallkeep provisioning connect notes --address ADDRESS\".",
            ),
            (
                "Add \"token\". The app makes one in its settings for SCIM.",
                "Add --token-file, or --new-token to be asked. The app makes one in its settings for SCIM.",
            ),
            (
                "Send that with If-Match: \"3\".",
                "Send that with --if-version 3.",
            ),
        ] {
            assert_eq!(with_commands(fix), told);
        }
    }

    #[test]
    fn a_program_can_tell_by_the_exit_code_what_to_do_next() {
        let exit = |status, code: &str| {
            let said = json!({ "code": code, "detail": "It did not work." });
            Problem::from_server(status, said).unwrap().exit as u8
        };
        for (status, code, expected) in [
            (401, "key_ended", 3),
            (403, "not_permitted", 4),
            (404, "app_not_found", 5),
            (409, "name_taken", 6),
            (412, "version_old", 6),
            (400, "body_unreadable", 7),
            (413, "body_too_long", 7),
            (422, "request_wrong", 7),
            (429, "too_many_requests", 8),
            (503, "database_busy", 8),
            (503, "plans_busy", 8),
            // Whether these were done is not known, so the same must not just be sent again.
            (503, "database_interrupted", 1),
            (503, "took_too_long", 1),
            (500, "failed", 1),
        ] {
            assert_eq!(exit(status, code), expected, "{code}");
        }
        for other in [json!({}), json!({ "code": 7 }), json!([]), json!("no")] {
            assert_eq!(Problem::from_server(404, other), None);
        }
    }

    #[test]
    fn every_fault_is_told_by_the_flag_it_was_given_with() {
        let fault =
            |field: &str| json!({ "field": field, "detail": "It is wrong.", "fix": "Correct it." });
        let several = json!({
            "code": "request_wrong",
            "detail": "3 things are wrong with it, and nothing was changed.",
            "fix": "Correct everything.",
            "faults": [fault("oidc.redirect_addresses[1]"), fault("name"), fault("new\u{1b}[2Jfield")],
            "reference": "7F3K-20QX",
        });
        let several = Problem::from_server(422, several).unwrap();
        assert_eq!(
            several.to_string(),
            "3 things are wrong with it, and nothing was changed. [request_wrong]
  --redirect number 2: It is wrong. Correct it.
  The name: It is wrong. Correct it.
  new\u{fffd}field: It is wrong. Correct it."
        );
        let one =
            json!({ "code": "name_taken", "detail": "It is wrong.", "faults": [fault("group")] });
        let one = Problem::from_server(409, one).unwrap();
        assert_eq!(
            one.to_string(),
            "--group: It is wrong. [name_taken]\n  Correct it."
        );
        let fault = json!({ "code": "failed", "detail": "A fault.", "fix": "Ask.", "reference": "7F3K-20QX" });
        let fault = Problem::from_server(500, fault).unwrap();
        assert!(fault.to_string().ends_with("log is 7F3K-20QX."));
    }
}
