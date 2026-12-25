//! Ticket 15.

use super::Part;

pub const PART: Part = Part {
    entries: &[
        (
            "front_check_added",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "front_check_changed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        (
            "proxy_key_made",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "front_check_ended",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
    ],
    ..Part::NONE
};
