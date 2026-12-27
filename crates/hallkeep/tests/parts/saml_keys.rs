//! What ticket 32b writes to the log. Its routes come with 32e.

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
    ],
    ..Part::NONE
};
