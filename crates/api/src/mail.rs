//! How the organization sends its mail (ticket 13).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use axum::http::Method;
use hallkeep_core::{
    LETTERS_IN_A_DAY, LETTERS_TO_ONE_IN_A_DAY, MAIL_PORTS, Mail, MailChange, MailFailure,
    MailSecurity, MailServer, MailSettings, OrganizationId, Permission, SealedPassword,
    Undelivered, as_seen,
};
use hallkeep_keys::mail_password_place;
use serde::Serialize;
use serde_json::Value;
use time::{Duration, OffsetDateTime};
use url::Host;
use utoipa::ToSchema;

use crate::caller::failed;
use crate::description::Shape;
use crate::fields::{Read, text, wrong};
use crate::problem::{Code, Fault, Problem};
use crate::route::{Answer, Call, Route};
use crate::shown::Note;
use crate::{Storage, rules};

/// What the names in its paths stand for.
pub const NAMES: &[(&str, &str)] = &[];

/// How often an organization can try its mail server in an hour. Each is a letter to anybody, and a
/// connection to wherever the settings say.
const TRIES_IN_AN_HOUR: usize = 20;
/// How many of these letters can go out in a day through a mail server that it has no login for, beside its
/// invitations. That can be the one of whoever runs Hallkeep under any name.
const TRIES_WITHOUT_LOGIN: usize = 5;

pub fn routes<S: Storage>() -> Vec<Route<S>> {
    vec![
        Route::inside(
            Method::GET,
            "/mail",
            "get_mail",
            "Shows how the organization's invitations are sent.",
            Permission::Read,
            Shape::of::<MailShown>(),
            show,
        )
        .more("The password is never shown.")
        .tells_version(),
        Route::inside(
            Method::PATCH,
            "/mail",
            "change_mail",
            "Names a mail server of the organization's own, or changes what is sent of it.",
            Permission::ChangeOrganization,
            Shape::of::<MailShown>(),
            change,
        )
        .more("New settings need `host` and `sender`. With another host, port or security, the password has to be given again. A password says which mail server it is for: send `host` and `port` with it, or the version that you read as `If-Match`. New settings need no `port`. Otherwise it could go to one that somebody else named meanwhile. A mail server in a network that is not public is reached only when whoever runs Hallkeep allows that network. Codes and recovery never go this way, and a link that does is no proof of whose the address is. Without a login, its letters count like those through the mail server of whoever runs Hallkeep: 200 in a day, or as many as they set with HALLKEEP_MAIL_LETTERS_A_DAY, and 5 of those to one address. With a login of the organization's own there is no such limit. Try it afterwards with `POST .../mail/test`.")
        .takes::<MailToChange>()
        .versioned()
        .tells_version(),
        Route::inside(
            Method::POST,
            "/mail/test",
            "test_mail",
            "Sends a letter through the organization's own mail server now, and says what came of it.",
            Permission::ChangeOrganization,
            Shape::of::<MailTested>(),
            test,
        )
        .more("When it is not sent, the answer is still 200, with `sent` false and the reason.")
        .takes::<MailToTest>(),
        Route::inside(
            Method::DELETE,
            "/mail",
            "remove_mail",
            "Removes the organization's own mail server, with its password.",
            Permission::ChangeOrganization,
            Shape::of::<MailShown>(),
            remove,
        )
        .more("Letters that still wait for it are not sent any more, and their invitations say so: send those again. The answer is how invitations are sent from now on.")
        .versioned()
        .tells_version(),
    ]
}

/// How invitations are sent.
#[derive(Serialize, ToSchema)]
#[schema(as = MailSettings)]
pub struct MailShown {
    through: ThroughShown,
    /// The organization's own mail server. Null when it has none.
    #[schema(required = true)]
    server: Option<MailServerShown>,
    /// Goes up with each change, and is 0 when there is no server of its own. Send it as `If-Match` with
    /// a change that rests on what you read.
    #[schema(example = 3)]
    version: i64,
    /// What else to know. Often there is nothing.
    notes: Vec<Note>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = MailThrough, example = "own")]
pub enum ThroughShown {
    /// The organization's own mail server.
    Own,
    /// That of whoever runs Hallkeep.
    Installation,
    /// There is none: links are shown to whoever invites, to be passed on by hand.
    Nothing,
}

/// A mail server, without its password.
#[derive(Serialize, ToSchema)]
#[schema(as = MailServer)]
pub struct MailServerShown {
    #[schema(example = "smtp.example.com")]
    host: String,
    #[schema(example = 465)]
    port: u16,
    security: MailSecurityShown,
    /// What the mail server knows Hallkeep by. Null when it asks for no login. With one there is a
    /// password too.
    #[schema(required = true, example = "hallkeep")]
    login: Option<String>,
    /// The address that letters come from.
    #[schema(example = "login@example.com")]
    sender: String,
    /// The name that they come from. Empty when there is none.
    #[schema(example = "Northwind Dental")]
    sender_name: String,
}

/// How what is sent is kept from others on the way.
#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = MailSecurity, example = "tls")]
pub enum MailSecurityShown {
    /// TLS from the first moment on, usually with port 465.
    Tls,
    /// TLS that is asked for first, usually with port 587. A server that does not offer it is not used.
    Starttls,
    /// Nothing is kept from anybody, so there can be no password.
    None,
}

/// What to change of the mail server.
#[derive(ToSchema)]
#[schema(example = json!({
    "host": "smtp.example.com",
    "port": 465,
    "login": "hallkeep",
    "password": "...",
    "sender": "login@example.com",
    "sender_name": "Northwind Dental"
}))]
#[allow(dead_code, reason = "it describes what `change` reads")]
pub struct MailToChange {
    /// Its name, without a port.
    #[schema(max_length = 253, nullable = false)]
    host: Option<String>,
    /// 25, 465, 587 or 2525. Without it, the usual one for `security` when the settings are new.
    #[schema(nullable = false)]
    port: Option<u16>,
    /// Without it, `tls` when the settings are new.
    #[schema(nullable = false)]
    security: Option<MailSecurityShown>,
    /// Null takes the login and the password away.
    #[schema(max_length = 320)]
    login: Option<String>,
    /// It is kept sealed, and never shown again. A login that is new needs one. It needs `host` and `port` beside it,
    /// or `If-Match`. New settings need no `port`.
    #[schema(max_length = 500, nullable = false)]
    password: Option<String>,
    /// The mail server has to let its login send as this address.
    #[schema(max_length = 254, nullable = false)]
    sender: Option<String>,
    #[schema(max_length = 200, nullable = false)]
    sender_name: Option<String>,
}

/// Where to send a letter to see whether it works.
#[derive(ToSchema)]
#[schema(example = json!({ "address": "robin@example.com" }))]
#[allow(dead_code, reason = "it describes what `test` reads")]
pub struct MailToTest {
    /// An address whose mail you can read, so that you see whether it arrives.
    #[schema(max_length = 254)]
    address: String,
}

/// What came of it.
#[derive(Serialize, ToSchema)]
pub struct MailTested {
    /// Whether the mail server took the letter. It can still end where unwanted mail goes.
    #[schema(example = true)]
    sent: bool,
    /// Why not. Null when it was sent.
    #[schema(required = true, example = json!(null))]
    reason: Option<Note>,
}

impl From<MailServer> for MailServerShown {
    fn from(server: MailServer) -> Self {
        Self {
            host: server.host,
            port: server.port,
            security: match server.security {
                MailSecurity::Tls => MailSecurityShown::Tls,
                MailSecurity::Starttls => MailSecurityShown::Starttls,
                MailSecurity::None => MailSecurityShown::None,
            },
            login: server.login,
            sender: server.sender,
            sender_name: server.sender_name,
        }
    }
}

fn shown<S>(call: &Call<S>, settings: Option<MailSettings>) -> Answer {
    let version = settings.as_ref().map_or(0, |settings| settings.version);
    let through = if settings.is_some() {
        ThroughShown::Own
    } else if call.post.has_server() {
        ThroughShown::Installation
    } else {
        ThroughShown::Nothing
    };
    let server = settings.as_ref().map(|settings| &settings.server);
    let has_no_login = server.is_some_and(|server| server.login.is_none());
    let counted = has_no_login.then(|| {
        Note::new(
            "letters_are_counted",
            format!("The organization has no login for this mail server, so its letters count like those through the one of whoever runs Hallkeep: {LETTERS_IN_A_DAY} in a day, or as many as they set, and {LETTERS_TO_ONE_IN_A_DAY} of those to one address."),
            "For more, give \"login\" and \"password\" if the mail server takes one, or ask whoever runs Hallkeep to set HALLKEEP_MAIL_LETTERS_A_DAY.",
        )
    });
    let shown = MailShown {
        through,
        notes: counted.into_iter().collect(),
        server: settings.map(|settings| settings.server.into()),
        version,
    };
    Answer::of(&shown).at_version(version)
}

async fn show<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let settings = call.storage.mail_settings(&call.by).await;
    Ok(shown(&call, settings.map_err(failed)?))
}

fn host(value: &Value) -> Read<String> {
    let sent = text(value)?;
    // It is read in the same way when a letter is sent.
    match Host::parse(sent) {
        Ok(host) if sent.len() <= 253 => Ok(host.to_string()),
        _ => wrong(
            "This is not the name of a mail server.",
            "Give the name and nothing else, such as smtp.example.com. The port goes in \"port\".",
        ),
    }
}

fn port(value: &Value) -> Read<u16> {
    let port = value.as_u64().and_then(|port| u16::try_from(port).ok());
    port.filter(|port| MAIL_PORTS.contains(port)).map_or_else(
        || {
            wrong(
                "Mail is taken on port 25, 465, 587 or 2525, and Hallkeep connects to no other for an organization.",
                "Give one of those, without quotes. 465 usually goes with tls, and 587 with starttls.",
            )
        },
        Ok,
    )
}

fn security(value: &Value) -> Read<MailSecurity> {
    MailSecurity::from_name(text(value)?).map_or_else(
        || {
            wrong(
                "There is no such way to keep letters from others.",
                "Give tls, starttls or none.",
            )
        },
        Ok,
    )
}

/// How long a login can be, which the database holds it to, and a password.
const LOGIN: usize = 320;
const PASSWORD: usize = 500;

/// It is read as it is kept, also by whoever says yes to an agent that sets it.
fn login_name(value: &Value) -> Read<String> {
    let sent = credential(value, LOGIN)?;
    if as_seen(&sent) == sent {
        Ok(sent)
    } else {
        unseen(LOGIN)
    }
}

/// A login or a password. What it is, is not repeated.
fn credential(value: &Value, most: usize) -> Read<String> {
    let sent = text(value)?;
    if sent.is_empty() || sent.chars().count() > most || sent.contains(char::is_control) {
        return unseen(most);
    }
    Ok(sent.to_owned())
}

fn unseen(most: usize) -> Read<String> {
    wrong(
        format!(
            "This is empty, longer than {most} characters, or has a character in it that cannot be seen."
        ),
        "Copy it again, as the mail server's own settings show it.",
    )
}

async fn change<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let (has_host, has_port) = (body.has("host"), body.has("port"));
    let login = body.may_end("login", login_name);
    let password = body.may("password", |value| credential(value, PASSWORD));
    let mut change = MailChange {
        host: body.may("host", host),
        port: body.may("port", port),
        security: body.may("security", security),
        login: None,
        sender: body.may("sender", rules::mail_address),
        sender_name: body.may("sender_name", rules::title),
    };
    match (&login, &password) {
        (Some(None), Some(_)) => body.fault(
            "password",
            "The login is taken away, and there is no password without one.",
            "Leave the password out, or give the login that it belongs to.",
        ),
        (Some(Some(_)), None) if !body.has_faults() => body.fault(
            "login",
            "A login needs its password.",
            "Give \"password\" too.",
        ),
        _ => {}
    }
    body.done(Some(()))?;
    // It would go to the server that is kept by then, or to the port of that one, whoever has named it meanwhile.
    if password.is_some() && call.version.is_none() && !(has_host && has_port) {
        let is = call.storage.mail_settings(&call.by).await.map_err(failed)?;
        if is.is_some() || !has_host {
            return Err(names_no_server(is.as_ref(), has_host).into());
        }
        // Theirs are the first settings, or none.
        call.version = Some(0);
    }
    let login = match (login, password) {
        (None, None) => None,
        (Some(login), Some(password)) => Some(login.zip(Some(password))),
        (Some(_), None) => Some(None),
        // Another password for the login that is there.
        (None, Some(password)) => {
            let is = call.storage.mail_settings(&call.by).await.map_err(failed)?;
            let login = is.and_then(|is| is.server.login).ok_or_else(|| {
                Problem::from(Fault::new(
                    "login",
                    Code::FieldMissing,
                    "There is no login that this password could belong to.",
                    "Give \"login\" too.",
                ))
            })?;
            Some(Some((login, password)))
        }
    };
    let place = mail_password_place(call.by.organization());
    change.login = match login {
        None => None,
        Some(None) => Some(None),
        Some(Some((login, password))) => {
            let sealed = call.ring.seal(&place, password.as_bytes());
            let sealed = sealed.map_err(Problem::failed)?;
            Some(Some((login, SealedPassword(sealed.as_bytes().to_vec()))))
        }
    };
    let done = call
        .storage
        .change_mail_settings(&call.by, call.version, &change);
    let done = done.await.map_err(failed)?;
    Ok(shown(&call, Some(done)))
}

fn names_no_server(is: Option<&MailSettings>, has_host: bool) -> Fault {
    let (detail, fix) = match is {
        Some(is) if has_host => (
            format!(
                "A password without \"port\" goes to the port that is kept, {}, and this does not say that it is the one you mean. Nothing was sent there or saved.",
                is.server.port
            ),
            format!(
                "Send \"port\" with the password too, or say what you have read with If-Match: \"{}\".",
                is.version
            ),
        ),
        Some(is) => (
            format!(
                "A password without \"host\" goes to the mail server that is kept, {} on port {}, and this does not say that it is the one you mean. Nothing was sent there or saved.",
                is.server.host, is.server.port
            ),
            format!(
                "Send \"host\" and \"port\" with the password, or say what you have read with If-Match: \"{}\".",
                is.version
            ),
        ),
        None => (
            "The organization has no mail server yet, and this does not say which one the password is for. Nothing was saved.".to_owned(),
            "Add \"host\", such as \"smtp.example.com\".".to_owned(),
        ),
    };
    let missing = if has_host { "port" } else { "host" };
    Fault::new(missing, Code::FieldMissing, detail, fix)
}

async fn remove<S: Storage>(call: Call<S>) -> Result<Answer, Problem> {
    let removed = call.storage.remove_mail_settings(&call.by, call.version);
    removed.await.map_err(failed)?;
    Ok(shown(&call, None))
}

/// When each organization tried its mail server.
#[derive(Default)]
pub struct Tests {
    all: Times,
    /// The letters that went out, or may have, where it has no login.
    without_login: Times,
}

/// When each organization did something, for as long as that counts.
#[derive(Default)]
pub(crate) struct Times(Mutex<HashMap<OrganizationId, Vec<OffsetDateTime>>>);

impl Times {
    /// Counts one more, or says when there can be one again.
    pub(crate) fn one_more(
        &self,
        of: OrganizationId,
        now: OffsetDateTime,
        (most, within): (usize, Duration),
    ) -> Result<(), Duration> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, times| {
            times.retain(|time| now - *time < within);
            !times.is_empty()
        });
        let times = all.entry(of).or_default();
        match times.first() {
            Some(first) if times.len() >= most => Err(*first + within - now),
            _ => {
                times.push(now);
                Ok(())
            }
        }
    }

    /// Takes one back that came to nothing.
    fn one_less(&self, of: OrganizationId, at: OffsetDateTime) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(times) = all.get_mut(&of)
            && let Some(at) = times.iter().position(|time| *time == at)
        {
            times.remove(at);
        }
    }
}

/// `fix` ends with when it can be tried again, which the answer says in its header too.
fn tried_too_often(wait: Duration, detail: String, fix: &str) -> Problem {
    Problem {
        retry_after: Some(wait.whole_seconds().max(1).unsigned_abs()),
        ..Problem::new(Code::TooManyLetters, detail, fix)
    }
}

async fn test<S: Storage>(mut call: Call<S>) -> Result<Answer, Problem> {
    let mut body = std::mem::take(&mut call.body);
    let to = body.need("address", "\"robin@example.com\"", rules::mail_address);
    let to = body.done(to)?;
    let organization = call.by.organization();
    let server = call.storage.mail_server_to_test(&call.by).await;
    let server = server.map_err(failed)?;
    let tests = &call.tests;
    let in_an_hour = (TRIES_IN_AN_HOUR, Duration::HOUR);
    if let Err(wait) = tests.all.one_more(organization, call.now, in_an_hour) {
        let detail = format!(
            "The mail server was tried {TRIES_IN_AN_HOUR} times within an hour. Nothing was sent."
        );
        let fix = "Wait, then try it again. Invitations are sent all the same.";
        return Err(tried_too_often(wait, detail, fix));
    }
    let has_no_login = server.server.login.is_none();
    if has_no_login {
        let in_a_day = (TRIES_WITHOUT_LOGIN, Duration::DAY);
        let counted = tests
            .without_login
            .one_more(organization, call.now, in_a_day);
        if let Err(wait) = counted {
            let detail = format!(
                "{TRIES_WITHOUT_LOGIN} letters went out within a day to try this mail server, which the organization has no login for. Nothing was sent."
            );
            let fix = "Give \"login\" and \"password\" if the mail server takes one, or go on tomorrow. Invitations are sent all the same.";
            return Err(tried_too_often(wait, detail, fix));
        }
    }
    let mail = Mail {
        to,
        subject: "A test from Hallkeep".to_owned(),
        text: "The mail server works: this letter came through it.\n\nYou need not do anything."
            .to_owned(),
        code: None,
        link: None,
        good_until: None,
        look: None,
    };
    let sent = call.post.send_through(organization, server, &mail).await;
    // What was not sent does not count, but for what may have been.
    let has_failed = |why: &Undelivered| why.code != "mail_not_confirmed";
    if has_no_login && sent.as_ref().is_err_and(has_failed) {
        tests.without_login.one_less(organization, call.now);
    }
    let reason = sent
        .err()
        .map(|why| Note::new(why.code, why.detail, why.fix));
    Ok(Answer::of(&MailTested {
        sent: reason.is_none(),
        reason,
    }))
}

impl From<MailFailure> for Problem {
    fn from(why: MailFailure) -> Self {
        match why {
            MailFailure::Missing(field) => Fault::new(
                field,
                Code::FieldMissing,
                "The organization has no mail server yet, and a new one needs this.",
                match field {
                    "host" => "Add \"host\", such as \"smtp.example.com\".",
                    _ => "Add \"sender\", such as \"login@example.com\". The mail server has to let its login send as it.",
                },
            )
            .into(),
            MailFailure::Port => Fault::new(
                "port",
                Code::ValueWrong,
                "Hallkeep connects to no such port for an organization.",
                "Give 25, 465, 587 or 2525.",
            )
            .into(),
            MailFailure::PasswordAgain => Fault::new(
                "password",
                Code::PasswordNeededAgain,
                "The password was given for the mail server as it was, and is sent to no other. Nothing was changed.",
                "Give \"login\" and \"password\" too, or \"login\": null for a server that asks for none.",
            )
            .as_problem(),
            MailFailure::PasswordOpen => Fault::new(
                "security",
                Code::ValueWrong,
                "With none, anybody on the way could read the password.",
                "Give tls or starttls, or \"login\": null for a server that asks for none.",
            )
            .into(),
            MailFailure::NoSettings => Self::new(
                Code::NoOwnMailServer,
                "The organization has no mail server of its own.",
                "Name one with \"PATCH /api/v1/organizations/{organization}/mail\". \"GET /api/v1/organizations/{organization}/mail\" says how invitations are sent now.",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use super::*;

    #[test]
    fn a_mail_server_is_a_name_and_one_of_the_ports_for_mail() {
        assert_eq!(
            host(&json!("SMTP.example.com")).unwrap(),
            "smtp.example.com"
        );
        for bad in [
            "",
            "smtp.example.com:25",
            "smtp://a",
            "a b",
            "a/b",
            &"a.".repeat(200),
        ] {
            assert!(host(&json!(bad)).is_err(), "{bad}");
        }
        for good in MAIL_PORTS {
            assert_eq!(port(&json!(good)).unwrap(), good);
        }
        for bad in [
            json!(22),
            json!(5432),
            json!(0),
            json!(66_001),
            json!("465"),
        ] {
            assert!(port(&bad).is_err(), "{bad}");
        }
        for (most, good) in [(LOGIN, 320), (LOGIN, 321), (PASSWORD, 500), (PASSWORD, 501)] {
            let read = credential(&json!("a".repeat(good)), most);
            assert_eq!(read.is_ok(), good <= most, "{good}");
        }
        assert!(credential(&json!("a\0b"), PASSWORD).is_err());
        let wrong = credential(&json!("secret\n"), PASSWORD).unwrap_err();
        assert!(!format!("{wrong:?}").contains("secret"));
    }

    #[test]
    fn a_mail_server_is_tried_so_often_in_an_hour() {
        let (tests, start) = (Times::default(), datetime!(2027-01-10 09:00 UTC));
        let most = (20, Duration::HOUR);
        let (one, other) = (OrganizationId::new(), OrganizationId::new());
        for minute in 0..20 {
            let now = start + Duration::minutes(minute);
            assert_eq!(tests.one_more(one, now, most), Ok(()));
        }
        let now = start + Duration::minutes(30);
        assert_eq!(tests.one_more(one, now, most), Err(Duration::minutes(30)));
        assert_eq!(tests.one_more(other, now, most), Ok(()));
        let now = start + Duration::minutes(60);
        assert_eq!(tests.one_more(one, now, most), Ok(()));
        assert!(tests.one_more(one, now, most).is_err());
        let _ = tests.one_more(one, start + Duration::DAY, most);
        assert_eq!(tests.0.lock().unwrap().len(), 1);
    }
}
