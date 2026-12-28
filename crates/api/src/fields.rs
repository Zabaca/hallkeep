//! Reads what was sent, field by field, and says everything that is wrong with it at once. A field
//! that nothing asked for is refused with the name it was probably meant to have: an agent that
//! guessed a name would otherwise be told that all went well.

use hallkeep_config::names::nearest;
use serde_json::{Map, Value};

use crate::problem::{Code, Fault, MOST_FAULTS, Problem};

/// What a rule makes of a value. The faults say where in it, which is mostly the whole: "".
pub type Read<T> = Result<T, Vec<Fault>>;

/// The object that was sent, or an object in it.
#[derive(Default)]
pub struct Fields {
    /// Where this object is, with a dot at the end.
    at: String,
    left: Map<String, Value>,
    /// Every field that was asked for, by its whole name.
    known: Vec<String>,
    /// By their whole names.
    unknown: Vec<String>,
    faults: Vec<Fault>,
}

/// One fault with the whole of a value.
pub fn wrong<T>(detail: impl Into<String>, fix: impl Into<String>) -> Read<T> {
    Err(vec![Fault::new("", Code::ValueWrong, detail, fix)])
}

pub fn text(value: &Value) -> Read<&str> {
    match value {
        Value::String(text) => Ok(text),
        other => wrong(
            format!("This is {}, and it has to be text.", kind_of(other)),
            "Give text, in quotes.",
        ),
    }
}

pub fn flag(value: &Value) -> Read<bool> {
    value.as_bool().map_or_else(
        || {
            wrong(
                format!(
                    "This is {}, and it has to be true or false.",
                    kind_of(value)
                ),
                "Give true or false, without quotes.",
            )
        },
        Ok,
    )
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "true or false",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// Each of a list of up to `most`, and every fault of each. `fewer` says what to do when there are
/// more.
pub fn each<T>(
    value: &Value,
    most: usize,
    fewer: &str,
    read: impl Fn(&Value) -> Read<T>,
) -> Read<Vec<T>> {
    let Value::Array(items) = value else {
        return wrong(
            format!("This is {}, and it has to be a list.", kind_of(value)),
            "Give a list, in square brackets, also when there is only one.",
        );
    };
    if items.len() > most {
        let detail = format!(
            "There are {} of these, and at most {most} are taken.",
            items.len()
        );
        return wrong(detail, fewer);
    }
    let (mut good, mut faults) = (Vec::new(), Vec::new());
    for (at, item) in items.iter().enumerate() {
        match read(item) {
            Ok(item) => good.push(item),
            Err(wrong) => faults.extend(wrong.into_iter().map(|fault| Fault {
                field: format!("[{at}]{}", fault.field),
                ..fault
            })),
        }
    }
    if faults.is_empty() {
        Ok(good)
    } else {
        Err(faults)
    }
}

/// The fields of an object in a list. Whatever is wrong is told with where it is in the object.
pub fn object<T>(value: &Value, read: impl FnOnce(&mut Fields) -> Option<T>) -> Read<T> {
    let Value::Object(sent) = value else {
        return wrong(
            format!("This is {}, and it has to be an object.", kind_of(value)),
            "Give an object, in curly brackets.",
        );
    };
    let mut fields = Fields::of(sent.clone());
    let made = read(&mut fields);
    fields.leave();
    let Fields {
        known,
        unknown,
        mut faults,
        ..
    } = fields;
    let unknown = unknown.iter().take(MOST_FAULTS);
    faults.extend(unknown.map(|name| unknown_field("field", name, &known)));
    match made {
        Some(made) if faults.is_empty() => Ok(made),
        None if faults.is_empty() => wrong("Something in this was not read.", "Send it again."),
        _ => Err(faults
            .into_iter()
            .map(|fault| Fault {
                field: format!(".{}", fault.field),
                ..fault
            })
            .collect()),
    }
}

impl Fields {
    pub fn of(sent: Map<String, Value>) -> Self {
        Self {
            left: sent,
            ..Self::default()
        }
    }

    /// Whether a field that was not read yet was sent, right or wrong.
    pub fn has(&self, name: &str) -> bool {
        self.left.contains_key(name)
    }

    /// A field that was not read yet, as it was sent.
    pub fn peek(&self, name: &str) -> Option<&Value> {
        self.left.get(name)
    }

    /// A field that has to be there. `such_as` is shown to whoever left it out.
    pub fn need<T>(
        &mut self,
        name: &str,
        such_as: &str,
        read: impl FnOnce(&Value) -> Read<T>,
    ) -> Option<T> {
        self.has_to_be_there(name, such_as);
        self.may(name, read)
    }

    pub fn has_to_be_there(&mut self, name: &str, such_as: &str) {
        if !self.left.contains_key(name) {
            let whole = format!("{}{name}", self.at);
            self.faults.push(Fault::new(
                &whole,
                Code::FieldMissing,
                "This has to be there.",
                format!("Add \"{whole}\", such as {such_as}."),
            ));
        }
    }

    /// Puts `value` in the place of a field that was not sent. Of an object, each field that it was
    /// sent without.
    pub fn unless_sent(&mut self, name: &str, value: Value) {
        match (self.left.get_mut(name), value) {
            (None, value) => {
                self.left.insert(name.to_owned(), value);
            }
            (Some(Value::Object(sent)), Value::Object(value)) => {
                for (name, value) in value {
                    sent.entry(name).or_insert(value);
                }
            }
            // What was sent counts, right or wrong.
            (Some(_), _) => {}
        }
    }

    /// A field that may be left out.
    pub fn may<T>(&mut self, name: &str, read: impl FnOnce(&Value) -> Read<T>) -> Option<T> {
        let whole = format!("{}{name}", self.at);
        self.known.push(whole.clone());
        let value = self.left.remove(name)?;
        let value = if value.is_null() {
            wrong(
                "This is null, which says nothing.",
                "Leave it out, or give it a value.",
            )
        } else {
            read(&value)
        };
        match value {
            Ok(value) => Some(value),
            Err(faults) => {
                self.faults.extend(faults.into_iter().map(|fault| Fault {
                    field: format!("{whole}{}", fault.field),
                    ..fault
                }));
                None
            }
        }
    }

    /// A field that may be left out, and with null takes away what is there.
    pub fn may_end<T>(
        &mut self,
        name: &str,
        read: impl FnOnce(&Value) -> Read<T>,
    ) -> Option<Option<T>> {
        if self.left.get(name).is_some_and(Value::is_null) {
            self.left.remove(name);
            self.known.push(format!("{}{name}", self.at));
            return Some(None);
        }
        self.may(name, read).map(Some)
    }

    /// The fields of an object in this one. When it is not there, each of them is missing, and not
    /// it.
    pub fn part<T>(&mut self, name: &str, read: impl FnOnce(&mut Self) -> T) -> T {
        let sent = match self.left.remove(name) {
            None => Map::new(),
            Some(Value::Object(sent)) => sent,
            Some(other) => {
                self.faults.push(Fault::new(
                    format!("{}{name}", self.at),
                    Code::ValueWrong,
                    format!("This is {}, and it has to be an object.", kind_of(&other)),
                    "Give an object, in curly brackets.",
                ));
                Map::new()
            }
        };
        let mut part = Self {
            at: format!("{}{name}.", self.at),
            ..Self::of(sent)
        };
        let value = read(&mut part);
        part.leave();
        self.known.append(&mut part.known);
        self.unknown.append(&mut part.unknown);
        self.faults.append(&mut part.faults);
        value
    }

    pub fn has_faults(&self) -> bool {
        !self.faults.is_empty()
    }

    /// Ends the reading here when there was a fault: what would be read next hangs on what was wrong.
    pub fn stop(&mut self) -> Result<(), Problem> {
        if self.faults.is_empty() {
            return Ok(());
        }
        let count = self.faults.len();
        Err(Problem::first_faults(
            std::mem::take(&mut self.faults),
            count,
        ))
    }

    /// Something that is wrong with several fields together.
    pub fn fault(&mut self, field: &str, detail: &str, fix: &str) {
        let field = format!("{}{field}", self.at);
        self.faults
            .push(Fault::new(field, Code::ValueWrong, detail, fix));
    }

    pub fn has_fault(&self) -> bool {
        !self.faults.is_empty()
    }

    /// What is still here was never asked for.
    fn leave(&mut self) {
        let left = std::mem::take(&mut self.left);
        let names = left.into_iter().map(|(name, _)| name);
        self.unknown
            .extend(names.map(|name| format!("{}{name}", self.at)));
    }

    /// The end of reading. `made` is None only when there was a fault.
    pub fn done<T>(mut self, made: Option<T>) -> Result<T, Problem> {
        self.leave();
        let count = self.faults.len() + self.unknown.len();
        let room = MOST_FAULTS.saturating_sub(self.faults.len());
        let (known, unknown) = (&self.known, self.unknown.iter().take(room));
        let faults = unknown.map(|name| unknown_field("field", name, known));
        self.faults.extend(faults);
        if self.faults.is_empty() {
            made.ok_or_else(|| {
                Problem::failed("something was read without a fault and is not whole")
            })
        } else {
            Err(Problem::first_faults(self.faults, count))
        }
    }
}

/// `what` is a field or a parameter.
pub fn unknown_field(what: &str, name: &str, known: &[impl AsRef<str>]) -> Fault {
    let known: Vec<&str> = known.iter().map(AsRef::as_ref).collect();
    let fix = match nearest(name, &known) {
        Some(meant) => format!("You probably meant \"{meant}\". "),
        None => String::new(),
    };
    let there_are = if known.is_empty() {
        format!("This takes no {what}s.")
    } else {
        format!("The {what}s here are: {}.", known.join(", "))
    };
    Fault::new(
        shortened(name),
        Code::FieldUnknown,
        format!("There is no such {what}, so it was not read."),
        format!("{fix}{there_are}"),
    )
}

/// A name that was sent is shown again, and not more of it than a name can be.
pub fn shortened(name: &str) -> String {
    name.chars().take(100).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn fields(sent: Value) -> Fields {
        Fields::of(sent.as_object().unwrap().clone())
    }

    fn read(sent: Value) -> Result<(String, bool, Vec<String>), Problem> {
        let mut fields = fields(sent);
        let text = |value: &Value| text(value).map(str::to_owned);
        let name = fields.need("name", "\"wiki\"", text);
        let (on, list) = fields.part("oidc", |oidc| {
            let on = oidc.may("pkce_required", flag).unwrap_or(true);
            let list = oidc.need("redirect_addresses", "[\"a\"]", |value| {
                each(value, 3, "Leave some out.", text)
            });
            (on, list)
        });
        let made = || Some((name?, on, list?));
        fields.done(made())
    }

    fn faults(sent: Value) -> Vec<(String, &'static str)> {
        let problem = read(sent).unwrap_err();
        let faults = problem.faults.into_iter();
        faults
            .map(|fault| (fault.field, fault.code.as_str()))
            .collect()
    }

    #[test]
    fn what_is_wrong_in_an_object_of_a_list_is_told_with_its_place() {
        let read = |sent: Value| {
            each(&sent, 3, "Leave some out.", |one| {
                object(one, |one| {
                    let on = one.may("on", flag).unwrap_or(false);
                    let name = |value: &Value| text(value).map(str::to_owned);
                    Some((one.need("name", "\"wiki\"", name)?, on))
                })
            })
        };
        let good = read(json!([{ "name": "a", "on": true }, { "name": "b" }]));
        assert_eq!(
            good,
            Ok(vec![("a".to_owned(), true), ("b".to_owned(), false)])
        );
        let wrong = json!([{ "name": 1 }, "b", { "on": 1, "nam": "c" }]);
        let wrong = read(wrong).unwrap_err();
        let told: Vec<_> = wrong
            .iter()
            .map(|fault| (fault.field.as_str(), fault.code.as_str()))
            .collect();
        let expected = [
            ("[0].name", "value_wrong"),
            ("[1]", "value_wrong"),
            ("[2].on", "value_wrong"),
            ("[2].name", "field_missing"),
            ("[2].nam", "field_unknown"),
        ];
        assert_eq!(told, expected);
    }

    #[test]
    fn what_is_right_is_read() {
        let sent = json!({ "name": "wiki", "oidc": { "redirect_addresses": ["a", "b"] } });
        let list = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(read(sent), Ok(("wiki".to_owned(), true, list)));
    }

    #[test]
    fn everything_that_is_wrong_is_said_at_once_and_where() {
        let sent = json!({
            "name": null,
            "nmae": "wiki",
            "oidc": { "pkce_required": "yes", "redirect_addresses": ["a", 1, null], "extra": 1 },
        });
        assert_eq!(
            faults(sent),
            [
                ("name".to_owned(), "value_wrong"),
                ("oidc.pkce_required".to_owned(), "value_wrong"),
                ("oidc.redirect_addresses[1]".to_owned(), "value_wrong"),
                ("oidc.redirect_addresses[2]".to_owned(), "value_wrong"),
                ("oidc.extra".to_owned(), "field_unknown"),
                ("nmae".to_owned(), "field_unknown"),
            ]
        );
        assert_eq!(
            faults(json!({})),
            [
                ("name".to_owned(), "field_missing"),
                ("oidc.redirect_addresses".to_owned(), "field_missing"),
            ]
        );
        assert_eq!(
            faults(json!({ "name": "wiki", "oidc": [] }))[0],
            ("oidc".to_owned(), "value_wrong")
        );
    }

    #[test]
    fn of_many_faults_the_first_are_told_and_the_rest_counted() {
        let list = json!([1, 1, 1, 1]);
        let sent = json!({ "name": "wiki", "oidc": { "redirect_addresses": list } });
        assert_eq!(faults(sent).len(), 1);
        for (unknown, told) in [(19, 20), (20, 20), (5000, 20)] {
            let mut sent: Map<String, Value> = (0..unknown)
                .map(|at| (format!("x{at}"), at.into()))
                .collect();
            sent.insert("name".to_owned(), "wiki".into());
            let problem = read(Value::Object(sent)).unwrap_err();
            assert_eq!(problem.faults.len(), told);
            let count = format!("{} things are wrong", unknown + 1);
            assert!(problem.detail.starts_with(&count), "{}", problem.detail);
            assert_eq!(problem.detail.contains("The first 20"), unknown > 19);
        }
    }

    #[test]
    fn an_unknown_field_is_told_what_it_was_meant_to_be() {
        let known = [
            "name",
            "title",
            "oidc.pkce_required",
            "oidc.redirect_addresses",
        ];
        for (sent, meant) in [
            ("nmae", Some("name")),
            ("Title", Some("title")),
            ("redirect_uris", Some("oidc.redirect_addresses")),
            ("oidc.redirectUris", None),
            ("redirect_address", Some("oidc.redirect_addresses")),
            ("oidc.name", Some("name")),
            ("pkce-required", Some("oidc.pkce_required")),
            ("id", None),
            ("user", None),
            ("", None),
        ] {
            assert_eq!(nearest(sent, &known), meant, "{sent}");
        }
        let long = "x".repeat(60_000);
        let fault = unknown_field("field", &long, &known);
        assert_eq!(fault.field.len(), 100);
        assert_eq!(
            fault.fix,
            "The fields here are: name, title, oidc.pkce_required, oidc.redirect_addresses."
        );
        let none: [&str; 0] = [];
        assert_eq!(
            unknown_field("parameter", "page", &none).fix,
            "This takes no parameters."
        );
    }
}
