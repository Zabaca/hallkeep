//! What tickets 32b and 32c write to the log. Their routes come with 32e.

use super::Part;

pub const PART: Part = Part {
    entries: &[
        ("saml_key_added", r#"{ "key": "{id}" }"#),
        ("saml_key_activated", r#"{ "key": "{id}" }"#),
        ("saml_key_ended", r#"{ "key": "{id}" }"#),
        (
            "saml_person_id_changed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "member": { "id": "{id}", "name": "Robin Vega" }, 
                "changes": [{ "field": "saml.person_id", "from": "", "to": "robin-7" }] }"#,
        ),
    ],
    ..Part::NONE
};
