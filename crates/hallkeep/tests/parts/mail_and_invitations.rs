//! Ticket 13.

use super::Part;

pub const PART: Part = Part {
    entries: &[
        (
            "invitation_made",
            r#"{ "invitation": "{id}", "address": "robin@example.com", "role": "member", "groups": [{ "id": "{id}", "name": "wiki", "title": "Wiki" }] }"#,
        ),
        (
            "invitation_ended",
            r#"{ "invitation": "{id}", "address": "robin@example.com" }"#,
        ),
        (
            "invitation_accepted",
            r#"{ "invitation": "{id}", "member": { "id": "{id}", "name": "Robin" } }"#,
        ),
        (
            "member_changed",
            r#"{ "member": { "id": "{id}", "name": "Robin" }, "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        (
            "address_vouched",
            r#"{ "member": { "id": "{id}", "name": "Robin" } }"#,
        ),
        (
            "mail_settings_changed",
            r#"{ "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        ("mail_settings_removed", "{}"),
    ],
    ..Part::NONE
};
