//! What tickets 32b to 32d write to the log. Their routes come with 32e.

use super::Part;

pub const PART: Part = Part {
    entries: &[
        ("saml_key_added", r#"{ "key": "{id}" }"#),
        (
            "saml_key_activated",
            r#"{ "key": "{id}", "fingerprint": "AB:CD", "expires_at": "2032-01-09T12:00:00Z",
                "back": false, "since": "2027-01-10T12:00:00Z" }"#,
        ),
        ("saml_key_ended", r#"{ "key": "{id}" }"#),
        (
            "saml_person_id_changed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "member": { "id": "{id}", "name": "Robin Vega" },
                "was": [{ "id": "{id}", "name": "Sam Lind", "left_at": "2027-01-10T12:00:00Z" }],
                "changes": [{ "field": "saml.person_id", "from": "", "to": "robin-7" }] }"#,
        ),
        (
            "saml_name_refused",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "was": [{ "id": "{id}", "name": "Sam Lind" }], "elsewhere": false }"#,
        ),
        (
            "saml_answer_too_long",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "saml_id_shared",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "saml_id": "https://wiki.example.com",
                "answers_to": ["https://wiki.example.com/saml"], "attributes": ["role=groups"],
                "others": [{ "id": "{id}", "name": "wiki-2", "title": "Second wiki", "now": "there",
                    "people": 2, "attributes": [], "addresses": ["https://wiki.example.com/2"],
                    "account": "same", "saml_id": "https://wiki.example.com" }] }"#,
        ),
    ],
    ..Part::NONE
};
