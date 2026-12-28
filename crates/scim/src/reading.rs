//! Reading what an app answers. Whoever runs the app chooses every byte of it.

use std::collections::HashSet;
use std::time::Duration;

use hallkeep_core::{CUT, is_unseen, json_takes};
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc2822;

use crate::{AccountId, Answer, AppAccount, Fault, LONGEST_ANSWER, Token, matching};

const ERROR: &str = "urn:ietf:params:scim:api:messages:2.0:Error";

/// Letters that are kept of one text.
const SHOWN: usize = 300;
/// Addresses that are kept of one account.
const MOST_ADDRESSES: usize = 20;
/// Bytes that the values in an answer may take once they are read, beside its texts.
const MOST_TAKEN: usize = 20 * LONGEST_ANSWER;
const LONGEST_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

/// Takes the place of a letter that nobody sees. No id or address of ours has it, so a text that had one is
/// never taken for one of ours.
const UNSEEN: char = '\u{fffd}';

/// An account, and all that the app said of it.
#[derive(Clone)]
pub struct Read {
    pub account: AppAccount,
    pub raw: Map<String, Value>,
    /// The same, letter by letter: a number of more than 64 bits is another one in `raw`.
    pub text: Box<RawValue>,
}

/// One page of a list.
pub struct Page {
    /// How many there are in all, as the app says.
    pub total: usize,
    /// How many are on this page, read or not.
    pub length: usize,
    pub accounts: Vec<AppAccount>,
}

/// What was asked for, which is what a number means something for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    List,
    /// One account.
    One,
    Write,
    Delete,
}

/// What an answer that is no yes says, in our words.
pub fn fault(answer: &Answer, asked: Asked, now: OffsetDateTime) -> Option<Fault> {
    let is_read = matches!(asked, Asked::List | Asked::One);
    let otherwise = if is_read {
        Fault::NotScim
    } else {
        Fault::NotTaken
    };
    let wait = answer
        .retry_after
        .as_deref()
        .and_then(|text| wait(text, now));
    Some(match answer.status {
        200..=299 => return None,
        300..=399 => Fault::Redirect,
        401 => Fault::TokenRefused,
        // Some say so when they were asked too much.
        403 if wait.is_some() => Fault::Busy { wait },
        403 => Fault::NotAllowed,
        408 | 425 => Fault::NoAnswer,
        429 | 503 => Fault::Busy { wait },
        405 | 501 if asked == Asked::Delete => Fault::CannotDelete,
        409 if !is_read => Fault::AddressTaken,
        400 if !is_read && says(&answer.body, "uniqueness") => Fault::AddressTaken,
        400 if is_read && says(&answer.body, "tooMany") => Fault::TooMuch,
        501 => otherwise,
        500..=599 => Fault::NoAnswer,
        _ => otherwise,
    })
}

/// The kind of an error, which the standard has a list of. Nothing else of one is looked at.
fn says(body: &[u8], kind: &str) -> bool {
    let error = object(body).ok();
    let said = error.as_ref().and_then(|error| field(error, "scimType"));
    said.and_then(Value::as_str) == Some(kind)
}

/// Whether an app says that something is not there. Anything on the way can answer with a 404 of its own, so
/// it counts only as the error that the standard describes (RFC 7644, 3.12).
pub fn is_not_there(answer: &Answer) -> bool {
    let error = object(&answer.body).ok();
    let schemas = error.as_ref().and_then(|error| field(error, "schemas"));
    let mut schemas = schemas.and_then(Value::as_array).into_iter().flatten();
    let is_error = |schema: &Value| {
        schema
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(ERROR))
    };
    matches!(answer.status, 404 | 410) && schemas.any(is_error)
}

/// How long to wait: in seconds, or until a moment.
fn wait(text: &str, now: OffsetDateTime) -> Option<Duration> {
    let text = text.trim();
    let wait = match text.parse::<u64>() {
        Ok(seconds) => Duration::from_secs(seconds),
        Err(_) => {
            let until = OffsetDateTime::parse(text, &Rfc2822).ok()?;
            Duration::try_from(until - now).unwrap_or_default()
        }
    };
    Some(wait.clamp(Duration::from_secs(1), LONGEST_WAIT))
}

pub fn page(body: &[u8], token: &Token) -> Result<Page, Fault> {
    let list = object(body)?;
    let total = field(&list, "totalResults").and_then(Value::as_u64);
    let total = total.and_then(|total| usize::try_from(total).ok());
    let resources = match field(&list, "Resources") {
        Some(Value::Array(resources)) => resources.as_slice(),
        None => &[],
        Some(_) => return Err(Fault::NotScim),
    };
    let accounts = resources.iter().filter_map(Value::as_object);
    Ok(Page {
        total: total.ok_or(Fault::NotScim)?,
        length: resources.len(),
        accounts: accounts.filter_map(|raw| account(raw, token)).collect(),
    })
}

pub fn one(body: &[u8], token: &Token) -> Result<Read, Fault> {
    let raw = object(body)?;
    let account = account(&raw, token).ok_or(Fault::NotScim)?;
    let text = serde_json::from_slice(body).map_err(|_| Fault::NotScim)?;
    Ok(Read { account, raw, text })
}

fn object(body: &[u8]) -> Result<Map<String, Value>, Fault> {
    if body.len() > LONGEST_ANSWER || json_takes(body) > MOST_TAKEN {
        return Err(Fault::TooMuch);
    }
    match serde_json::from_slice(body) {
        Ok(Value::Object(object)) => Ok(object),
        _ => Err(Fault::NotScim),
    }
}

/// The name of an attribute as this object writes it. Capitals do not count in one (RFC 7643, 2.1).
pub fn key<'a>(object: &'a Map<String, Value>, name: &'a str) -> &'a str {
    if object.contains_key(name) {
        return name;
    }
    let mut keys = object.keys().map(String::as_str);
    keys.find(|key| key.eq_ignore_ascii_case(name))
        .unwrap_or(name)
}

/// An attribute that is there and says something.
pub fn field<'a>(object: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    let exact = object.get(name);
    let found = exact.or_else(|| {
        let mut all = object.iter();
        all.find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    });
    found.filter(|value| !value.is_null())
}

/// None without an id that can be one, since nothing could be asked about it.
fn account(raw: &Map<String, Value>, token: &Token) -> Option<AppAccount> {
    let id = text(field(raw, "id")?)?;
    if token.is_in(&id) {
        return None;
    }
    let read = |object: &Map<String, Value>, name: &str| {
        let text = field(object, name).and_then(text)?;
        let is_told = !text.trim().is_empty();
        is_told.then(|| kept(&text, token))
    };
    let name = field(raw, "name").and_then(Value::as_object);
    let of_name = |part: &str| read(name?, part);
    let mut emails: Vec<(bool, String)> = Vec::new();
    for email in entries(raw) {
        let is_main = email.as_object().and_then(|email| field(email, "primary"));
        let is_main = is_main.and_then(truth) == Some(true);
        emails.extend(address(email).map(|address| (is_main, kept(&address, token))));
    }
    // The order stays but for the main one.
    emails.sort_by_key(|(is_main, _)| !is_main);
    // The main one is never among those that are left out, and one that stands there often hides none.
    let mut met = HashSet::new();
    emails.retain(|(_, address)| met.insert(matching::form(address)));
    emails.truncate(MOST_ADDRESSES);
    Some(AppAccount {
        id: AccountId::try_from(id).ok()?,
        // One that is no text of ours is somebody's all the same.
        external_id: match field(raw, "externalId") {
            Some(id) if text(id).is_none() => Some(kept(&id.to_string(), token)),
            _ => read(raw, "externalId"),
        },
        user_name: read(raw, "userName").unwrap_or_default(),
        addresses: emails.into_iter().map(|(_, value)| value).collect(),
        name: read(raw, "displayName").or_else(|| of_name("formatted")),
        given_name: of_name("givenName"),
        family_name: of_name("familyName"),
        is_open: field(raw, "active").and_then(truth) != Some(false),
    })
}

/// What stands in `emails`.
pub fn entries(raw: &Map<String, Value>) -> &[Value] {
    match field(raw, "emails") {
        Some(Value::Array(emails)) => emails,
        Some(one) => std::slice::from_ref(one),
        None => &[],
    }
}

/// The address that an entry in `emails` says. Some apps have a list of addresses and nothing about them.
/// What is there and is no text is kept as the app wrote it: it is somebody's all the same, and nobody would
/// be asked about what is not seen. So is an entry that says something and not under `value`.
pub fn address(entry: &Value) -> Option<String> {
    let says = |value: &Value| match value {
        Value::Null => false,
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(all) => !all.is_empty(),
        Value::Object(all) => !all.is_empty(),
        Value::Bool(_) | Value::Number(_) => true,
    };
    let value = match entry {
        Value::Object(email) => match field(email, "value").filter(|value| says(value)) {
            Some(value) => value,
            None => {
                let mut others = email.iter().filter(|(name, _)| {
                    let is_about_it = ["value", "type", "primary"];
                    !is_about_it.iter().any(|one| name.eq_ignore_ascii_case(one))
                });
                others.any(|(_, value)| says(value)).then_some(entry)?
            }
        },
        other => other,
    };
    says(value).then(|| text(value).unwrap_or_else(|| value.to_string()))
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        // A longer one was rounded, and is another one.
        Value::Number(number) if !number.is_f64() => Some(number.to_string()),
        _ => None,
    }
}

/// Yes or no, also as a text, which some send.
pub fn truth(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(truth) => Some(*truth),
        Value::String(text) if text.eq_ignore_ascii_case("true") => Some(true),
        Value::String(text) if text.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn kept(text: &str, token: &Token) -> String {
    if token.is_in(text) {
        return UNSEEN.to_string();
    }
    shown(text)
}

/// A text as it is kept and compared: one line, no longer than people read, with nothing in it unseen.
pub fn shown(text: &str) -> String {
    let is_seen = |letter: char| {
        letter == ' '
            || !(letter.is_control()
                || is_unseen(letter)
                || matches!(letter, '\u{fffe}' | '\u{ffff}'))
    };
    let mut letters = text.trim().chars();
    let line = letters.by_ref().take(SHOWN);
    let mut shown: String = line
        .map(|letter| if is_seen(letter) { letter } else { UNSEEN })
        .collect();
    if letters.next().is_some() {
        shown.push_str(CUT);
    }
    shown
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::macros::datetime;

    use super::*;

    const NOW: OffsetDateTime = datetime!(2026-12-27 12:00 UTC);

    fn token() -> Token {
        Token::new("a-long-token").unwrap()
    }

    fn read(raw: Value) -> Option<AppAccount> {
        one(raw.to_string().as_bytes(), &token())
            .ok()
            .map(|read| read.account)
    }

    fn answer(status: u16, retry_after: Option<&str>, body: &str) -> Answer {
        Answer {
            status,
            retry_after: retry_after.map(str::to_owned),
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn an_account_is_read_as_apps_write_it() {
        let whole = read(json!({
            "id": "a1", "externalId": "x", "userName": "robin@example.com", "active": true,
            "name": { "formatted": "R. Vega", "givenName": "Robin", "familyName": "Vega" },
            "displayName": "Robin Vega",
            "emails": [
                { "value": "home@example.com", "type": "home" },
                { "value": "robin@example.com", "type": "work", "primary": true },
            ],
        }))
        .unwrap();
        assert_eq!(whole.addresses, ["robin@example.com", "home@example.com"]);
        assert_eq!(whole.name.as_deref(), Some("Robin Vega"));
        assert_eq!(whole.given_name.as_deref(), Some("Robin"));
        assert!(whole.is_open);

        // Capitals in names of attributes, a number as an id, yes and no as texts, addresses alone.
        let odd = read(json!({
            "ID": 17, "USERNAME": "robin", "Active": "False", "externalid": null, "displayName": " ",
            "Name": { "Formatted": "Robin Vega" }, "emails": ["robin@example.com", 3, null, {}],
        }))
        .unwrap();
        assert_eq!(odd.id.as_str(), "17");
        assert_eq!(odd.user_name, "robin");
        assert_eq!(odd.external_id, None);
        assert_eq!(odd.name.as_deref(), Some("Robin Vega"));
        assert_eq!(odd.addresses, ["robin@example.com", "3"]);
        assert!(!odd.is_open);

        // What says nothing is open: a closed one is never taken for granted.
        for silent in [json!({}), json!({ "active": null }), json!({ "active": 0 })] {
            let mut raw = silent;
            raw["id"] = json!("a");
            assert!(read(raw.clone()).unwrap().is_open, "{raw}");
        }
    }

    /// Twenty of them, and the main one is always there. Otherwise one that is somebody else's could stand
    /// behind many that are theirs, and nobody would be asked.
    #[test]
    fn no_address_hides_behind_many() {
        let mut emails = vec![json!("robin@example.com"); MOST_ADDRESSES];
        emails.push(json!("kim@example.com"));
        let account = read(json!({ "id": "a", "emails": emails })).unwrap();
        assert_eq!(account.addresses, ["robin@example.com", "kim@example.com"]);

        // One address in as many spellings is one.
        let spelled = |n: usize| {
            let letters = "robin@example.com".chars().enumerate();
            let own = |(at, letter): (usize, char)| {
                if at == n {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                }
            };
            letters.map(own).collect::<String>()
        };
        let mut emails: Vec<_> = (0..MOST_ADDRESSES).map(|n| json!(spelled(n))).collect();
        emails.push(json!("kim@example.com"));
        let account = read(json!({ "id": "a", "emails": emails })).unwrap();
        assert_eq!(account.addresses, ["Robin@example.com", "kim@example.com"]);

        let mut emails: Vec<_> = (0..50)
            .map(|n| json!(format!("p{n}@example.com")))
            .collect();
        emails.push(json!({ "value": "kim@example.com", "primary": true }));
        let account = read(json!({ "id": "a", "emails": emails })).unwrap();
        assert_eq!(account.addresses.len(), MOST_ADDRESSES);
        assert_eq!(
            account.addresses[..2],
            ["kim@example.com", "p0@example.com"]
        );
    }

    /// What does not read as an address is shown as the app wrote it, and is not nothing.
    #[test]
    fn an_address_that_is_no_text_is_not_passed_over() {
        for (entry, expected) in [
            (
                json!({ "value": { "x": "kim@example.com" } }),
                Some(r#"{"x":"kim@example.com"}"#),
            ),
            (
                json!({ "value": ["kim@example.com"] }),
                Some(r#"["kim@example.com"]"#),
            ),
            (json!({ "value": 1.5 }), Some("1.5")),
            (json!({ "value": true }), Some("true")),
            (json!(["kim@example.com"]), Some(r#"["kim@example.com"]"#)),
            (json!({ "email": "kim" }), Some(r#"{"email":"kim"}"#)),
            (
                json!({ "value": "", "display": "kim" }),
                Some(r#"{"display":"kim","value":""}"#),
            ),
            (
                json!({ "value": null, "type": "work", "primary": true }),
                None,
            ),
            (json!({ "VALUE": " ", "Type": "work", "display": "" }), None),
            (json!({ "value": {}, "display": null }), None),
            (json!({ "value": [] }), None),
            (json!({}), None),
            (json!(null), None),
        ] {
            let account = read(json!({ "id": "a", "emails": [entry] })).unwrap();
            assert_eq!(
                account.addresses.first().map(String::as_str),
                expected,
                "{entry}"
            );
        }
    }

    /// Refusal R20, and what nobody could see on a page.
    #[test]
    fn nothing_of_an_account_is_long_or_unseen() {
        let long = "é".repeat(5000);
        let many: Vec<_> = (0..1000)
            .map(|n| json!({ "value": n.to_string() }))
            .collect();
        let raw = json!({
            "id": "a", "externalId": "b\u{0}c", "userName": long, "emails": many,
            "displayName": "Robin\u{202e}\n\u{200b}Vega",
        });
        let account = read(raw).unwrap();
        assert_eq!(account.user_name, "é".repeat(SHOWN) + CUT);
        assert_eq!(account.addresses.len(), MOST_ADDRESSES);
        assert_eq!(account.external_id.as_deref(), Some("b\u{fffd}c"));
        let name = account.name.unwrap();
        assert_eq!(name, "Robin\u{fffd}\u{fffd}\u{fffd}Vega");
    }

    #[test]
    fn an_id_that_leads_elsewhere_or_that_nobody_sees_is_none() {
        for id in [
            json!(""),
            json!("."),
            json!(".."),
            json!("a b"),
            json!("a\nb"),
            json!("a\u{200b}"),
            json!("a".repeat(256)),
            json!(null),
            json!(["a"]),
            json!(true),
            json!(1.5),
            json!("x-a-long-token-x"),
        ] {
            assert_eq!(read(json!({ "id": id })), None, "{id}");
        }
        assert!(read(json!({ "id": "a".repeat(255) })).is_some());
        assert!(read(json!({ "id": "../a?b#c%2e" })).is_some());
        assert_eq!(read(json!({ "userName": "robin" })), None);
        assert!(serde_json::from_value::<AccountId>(json!("..")).is_err());
    }

    /// Refusal R9 for this token.
    #[test]
    fn a_token_that_an_app_sends_back_is_not_kept() {
        let account = read(json!({
            "id": "a", "externalId": "a-long-token", "userName": "Bearer a-long-token",
            "displayName": "a-long-token", "emails": ["a-long-token", { "value": "a-long-token" }],
            "name": { "givenName": "a-long-token", "familyName": "a-long-token" },
        }));
        assert!(!format!("{account:?}").contains("a-long-token"));
        assert_eq!(account.unwrap().user_name, "\u{fffd}");
    }

    #[test]
    fn what_is_no_list_is_refused() {
        let read = |body: &str| page(body.as_bytes(), &token()).err();
        assert_eq!(read(r#"{"totalResults":0}"#), None);
        assert_eq!(read(r#"{"totalResults":0,"Resources":null}"#), None);
        for wrong in [
            "",
            "<!doctype html>",
            "[]",
            "null",
            "{}",
            r#"{"Resources":[]}"#,
            r#"{"totalResults":"3","Resources":[]}"#,
            r#"{"totalResults":-1,"Resources":[]}"#,
            r#"{"totalResults":1,"Resources":{}}"#,
            r#"{"totalResults":0} "#.repeat(2).as_str(),
            "[".repeat(100_000).as_str(),
        ] {
            assert_eq!(read(wrong), Some(Fault::NotScim), "{:.40}", wrong);
        }
        let long = format!(
            r#"{{"totalResults":0,"a":"{}"}}"#,
            "a".repeat(LONGEST_ANSWER)
        );
        assert_eq!(read(&long), Some(Fault::TooMuch));
        // Shorter, and it would take a hundred times its length (refusal R54). A full page of real accounts
        // is read.
        let made = format!(
            r#"{{"totalResults":0,"a":[{}1]}}"#,
            r#"{"":0},"#.repeat(40_000)
        );
        assert!(made.len() < LONGEST_ANSWER);
        assert_eq!(read(&made), Some(Fault::TooMuch));
        let real = r#"{"id":"a","userName":"p@a","name":{"givenName":"A"},"emails":[{"value":"p@a","primary":true}],"groups":[{"value":"a"},{"value":"b"}],"meta":{"resourceType":"User"},"active":true},"#;
        let real = real.repeat(4_000);
        let full = format!(
            r#"{{"totalResults":4000,"Resources":[{}]}}"#,
            real.trim_end_matches(',')
        );
        assert_eq!(read(&full), None);

        // One that does not read is counted, and the others are there.
        let list = json!({ "totalResults": 4, "resources": [{ "id": "a" }, { "id": "" }, 3, { "id": "b" }] });
        let page = page(list.to_string().as_bytes(), &token()).unwrap();
        assert_eq!((page.total, page.length, page.accounts.len()), (4, 4, 2));
    }

    /// Anything between us and an app has a 404 of its own.
    #[test]
    fn that_something_is_not_there_is_said_as_the_standard_says_it() {
        let error = json!({ "Schemas": [ERROR], "status": "404" }).to_string();
        let other = error.replace(":Error", ":ListResponse");
        assert!(is_not_there(&answer(404, None, &error)));
        assert!(is_not_there(&answer(410, None, &error)));
        for (status, body) in [
            (404, ""),
            (404, "{}"),
            (404, "<html>"),
            (404, other.as_str()),
            (200, error.as_str()),
            (500, error.as_str()),
        ] {
            assert!(
                !is_not_there(&answer(status, None, body)),
                "{status} {body}"
            );
        }
    }

    /// Two that differ in their last letters alone would be one.
    #[test]
    fn a_number_that_does_not_fit_is_no_id() {
        let read = |id: &str| one(format!(r#"{{"id":{id}}}"#).as_bytes(), &token());
        let largest = u64::MAX.to_string();
        assert_eq!(read(&largest).unwrap().account.id.as_str(), largest);
        assert!(read("123456789012345678901").is_err());
    }

    #[test]
    fn yes_and_no_are_read_and_nothing_else_is_either() {
        for (value, expected) in [
            (json!(true), Some(true)),
            (json!("True"), Some(true)),
            (json!(false), Some(false)),
            (json!("False"), Some(false)),
            (json!("no"), None),
            (json!(""), None),
            (json!(0), None),
        ] {
            assert_eq!(truth(&value), expected, "{value}");
        }
    }

    #[test]
    fn a_number_is_said_back_in_our_words() {
        use Asked::{Delete, List, One, Write};
        let busy = |seconds: u64| {
            Some(Fault::Busy {
                wait: Some(Duration::from_secs(seconds)),
            })
        };
        let said = |status, asked, body: &str| fault(&answer(status, None, body), asked, NOW);
        let taken = r#"{"scimType":"uniqueness","detail":"a"}"#;
        let many = r#"{"scimType":"tooMany"}"#;
        for (status, asked, body, expected) in [
            (200, List, "", None),
            (204, Write, "", None),
            (302, One, "", Some(Fault::Redirect)),
            (401, List, "", Some(Fault::TokenRefused)),
            (403, Write, "", Some(Fault::NotAllowed)),
            (404, List, "", Some(Fault::NotScim)),
            (400, List, "", Some(Fault::NotScim)),
            (400, List, many, Some(Fault::TooMuch)),
            (400, List, taken, Some(Fault::NotScim)),
            (400, Write, "no json", Some(Fault::NotTaken)),
            (400, Write, taken, Some(Fault::AddressTaken)),
            (400, Write, many, Some(Fault::NotTaken)),
            (409, Write, "", Some(Fault::AddressTaken)),
            (405, Write, "", Some(Fault::NotTaken)),
            (405, Delete, "", Some(Fault::CannotDelete)),
            (501, Delete, "", Some(Fault::CannotDelete)),
            (501, Write, "", Some(Fault::NotTaken)),
            (500, Write, "", Some(Fault::NoAnswer)),
            (504, List, "", Some(Fault::NoAnswer)),
            (429, List, "", Some(Fault::Busy { wait: None })),
            (408, Write, "", Some(Fault::NoAnswer)),
            (409, List, "", Some(Fault::NotScim)),
            (100, List, "", Some(Fault::NotScim)),
            (999, Write, "", Some(Fault::NotTaken)),
        ] {
            assert_eq!(said(status, asked, body), expected, "{status} {body}");
        }
        for (header, expected) in [
            ("30", busy(30)),
            (" 0 ", busy(1)),
            ("99999999999", busy(86400)),
            ("Sun, 27 Dec 2026 12:01:00 GMT", busy(60)),
            ("Sun, 27 Dec 2026 11:00:00 GMT", busy(1)),
            ("Sun, 27 Dec 2099 11:00:00 GMT", busy(86400)),
            ("soon", Some(Fault::Busy { wait: None })),
            ("-3", Some(Fault::Busy { wait: None })),
        ] {
            for status in [429, 503] {
                let answer = answer(status, Some(header), "");
                assert_eq!(fault(&answer, List, NOW), expected, "{header}");
            }
        }
        let limited = answer(403, Some("5"), "");
        assert_eq!(fault(&limited, List, NOW), busy(5));
    }
}
