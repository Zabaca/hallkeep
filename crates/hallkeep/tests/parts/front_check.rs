//! Ticket 15.

use super::Part;

pub const PART: Part = Part {
    entries: &[(
        "front_check_changed",
        r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
    )],
    ..Part::NONE
};
