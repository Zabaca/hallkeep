//! What ticket 32b writes to the log. Its routes come with 32e.

use super::Part;

pub const PART: Part = Part {
    entries: &[
        ("saml_key_added", r#"{ "key": "{id}" }"#),
        ("saml_key_activated", r#"{ "key": "{id}" }"#),
        ("saml_key_ended", r#"{ "key": "{id}" }"#),
    ],
    ..Part::NONE
};
