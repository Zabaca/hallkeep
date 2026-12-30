//! The JSON Schema of a file, with which an editor completes names and says what each is for.

use hallkeep_core::{LONGEST_SAML_URI, MOST_SAML_ATTRIBUTES, MOST_SIGN_UP_DOMAINS};
use serde_json::{Map, Value, json};

use crate::shape::{SECTIONS, SOURCES, Section, Takes, WAYS};
use crate::values::{MOST_ADDRESSES, MOST_ANSWER_ADDRESSES, MOST_NETWORKS};

const NAME: &str = "^[a-z0-9]([a-z0-9-]*[a-z0-9])?$";
const ID: &str = "^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$";
/// What stands on the button, or an id.
const TITLE: &str = "^.{1,200}$";
/// An address or an id.
const PERSON: &str = "@|^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$";

/// It says less than `hallkeep check`, which knows more than a schema can say.
pub fn schema() -> Value {
    let mut whole = section("");
    if let Some(schema) = whole.as_object_mut() {
        schema.insert(
            "$schema".to_owned(),
            json!("https://json-schema.org/draft/2020-12/schema"),
        );
        schema.insert("title".to_owned(), json!("A Hallkeep configuration file"));
    }
    whole
}

fn section(at: &str) -> Value {
    let found = SECTIONS.iter().find(|section| section.at == at);
    let Some(Section { what, settings, .. }) = found else {
        return Value::Bool(true);
    };
    let below = |name: &str| {
        if at.is_empty() {
            name.to_owned()
        } else {
            format!("{at}.{name}")
        }
    };
    let properties = settings.iter().map(|setting| {
        let mut value = takes(setting.takes, &below(setting.name));
        if let Some(value) = value.as_object_mut() {
            value.insert("description".to_owned(), json!(setting.what));
        }
        (setting.name.to_owned(), value)
    });
    json!({
        "type": "object",
        "description": what,
        "properties": properties.collect::<Map<_, _>>(),
        "additionalProperties": false,
    })
}

fn list(items: Value) -> Value {
    json!({ "type": "array", "items": items, "uniqueItems": true })
}

fn takes(takes: Takes, at: &str) -> Value {
    let name = json!({ "type": "string", "pattern": NAME, "maxLength": 63 });
    let title = json!({ "type": "string", "minLength": 1, "maxLength": 200 });
    match takes {
        Takes::Table => section(at),
        Takes::Named => {
            let names = match at {
                "opened_apps" => ID,
                "people" => PERSON,
                "outside_logins" => TITLE,
                _ => NAME,
            };
            json!({
                "type": "object",
                "patternProperties": { names: section(&format!("{at}.*")) },
                "additionalProperties": false,
            })
        }
        Takes::Name => name,
        Takes::Title => title,
        Takes::Flag => json!({ "type": "boolean" }),
        Takes::Number(from, to) => json!({ "type": "integer", "minimum": from, "maximum": to }),
        Takes::TextOrNone => json!({ "type": "string", "maxLength": 200 }),
        Takes::AddressOrNone => json!({ "type": "string", "maxLength": 2000 }),
        Takes::Some(of) => {
            let mut some = list(json!({ "enum": of }));
            if of == WAYS
                && let Some(some) = some.as_object_mut()
            {
                some.insert("minItems".to_owned(), json!(1));
            }
            some
        }
        Takes::Addresses => {
            let mut some = list(json!({ "type": "string", "maxLength": 2000 }));
            if let Some(some) = some.as_object_mut() {
                some.insert("maxItems".to_owned(), json!(MOST_ADDRESSES));
            }
            some
        }
        Takes::Domains => {
            let mut some = list(json!({ "type": "string", "maxLength": 253 }));
            if let Some(some) = some.as_object_mut() {
                some.insert("maxItems".to_owned(), json!(MOST_SIGN_UP_DOMAINS));
            }
            some
        }
        Takes::Networks => {
            let mut some = list(json!({ "type": "string" }));
            if let Some(some) = some.as_object_mut() {
                some.insert("maxItems".to_owned(), json!(MOST_NETWORKS));
            }
            some
        }
        Takes::Host => json!({ "type": "string", "maxLength": 259 }),
        Takes::People => list(json!({ "type": "string", "maxLength": 320 })),
        Takes::Access => list(json!({
            "oneOf": [
                { "type": "string", "maxLength": 320 },
                {
                    "type": "object",
                    "properties": {
                        "to": {
                            "type": "string",
                            "description": "The short name of a group, or the email address of a person."
                        },
                        "role": {
                            "type": "string",
                            "description": "What it makes them in the app: one of its roles."
                        },
                    },
                    "required": ["to"],
                    "additionalProperties": false,
                },
            ],
        })),
        Takes::Secret => json!({
            "oneOf": [
                one_place("variable", "The name of a variable where \"hallkeep plan\" runs."),
                one_place("file", "The path of a file there. It begins at this file's folder."),
            ],
        }),
        Takes::Text(most) => json!({ "type": "string", "minLength": 1, "maxLength": most }),
        Takes::One(of) => json!({ "enum": of }),
        Takes::AnswerAddresses => json!({
            "type": "array",
            "minItems": 1,
            "maxItems": MOST_ANSWER_ADDRESSES,
            "items": {
                "type": "object",
                "properties": {
                    "address": {
                        "type": "string",
                        "maxLength": LONGEST_SAML_URI,
                        "description": "Exactly as the app has it, since it compares it."
                    },
                    "number": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": u16::MAX,
                        "description": "What the app's metadata calls it by (index), for one whose requests give only that."
                    },
                },
                "required": ["address"],
                "additionalProperties": false,
            },
        }),
        Takes::OnlyWith => json!({
            "type": "object",
            "properties": {
                "claim": { "type": "string", "description": "Its name, such as department." },
                "is": { "type": "string", "description": "What it has to say, letter for letter." },
            },
            "required": ["claim", "is"],
            "additionalProperties": false,
        }),
        Takes::Certificates => json!({ "type": "array", "items": { "type": "string" } }),
        Takes::Attributes => json!({
            "type": "array",
            "maxItems": MOST_SAML_ATTRIBUTES,
            "items": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "As the app wants it." },
                    "from": { "enum": SOURCES, "description": "What it is filled from." },
                },
                "required": ["name", "from"],
                "additionalProperties": false,
            },
        }),
        Takes::Blanks => json!({
            "type": "object",
            "additionalProperties": { "type": "string", "maxLength": 2000 },
        }),
        Takes::AppRoles => json!({
            "type": "object",
            "patternProperties": {
                NAME: {
                    "oneOf": [
                        title,
                        {
                            "type": "object",
                            "properties": { "title": title, "renamed_from": name },
                            "additionalProperties": false,
                        },
                    ],
                },
            },
            "additionalProperties": false,
        }),
    }
}

fn one_place(name: &str, what: &str) -> Value {
    json!({
        "type": "object",
        "properties": { name: { "type": "string", "description": what } },
        "required": [name],
        "additionalProperties": false,
    })
}
