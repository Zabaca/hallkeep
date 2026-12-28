//! What tickets 31, 32b and 32c write to the log. Their routes come with 32e and 36d.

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
                "was": { "id": "{id}", "name": "Sam Lind", "left_at": "2027-01-10T12:00:00Z" },
                "changes": [{ "field": "saml.person_id", "from": "", "to": "robin-7" }] }"#,
        ),
        ("move_agreed", r#"{ "move": "{id}" }"#),
        (
            "member_brought",
            r#"{ "member": { "id": "{id}", "name": "Robin Vega" }, "was_here": false,
                "with_password": true }"#,
        ),
        (
            "app_person_id_kept",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "member": { "id": "{id}", "name": "Robin Vega" } }"#,
        ),
    ],
    ..Part::NONE
};
