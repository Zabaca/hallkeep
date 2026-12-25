//! Ticket 14.

use super::Part;

pub const PART: Part = Part {
    entries: &[
        (
            "organization_changed",
            r#"{ "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        (
            "sign_in_rules_changed",
            r#"{ "changes": [{ "field": "methods", "from": "a", "to": "b" }] }"#,
        ),
        (
            "group_changed",
            r#"{ "group": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        (
            "app_role_added",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "role": "editor" }"#,
        ),
        (
            "app_role_changed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "role": "editor", "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        (
            "app_role_removed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "role": "editor" }"#,
        ),
        (
            "app_offered",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "to": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "app_offer_answered",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "by": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "accepted": true }"#,
        ),
        (
            "app_closed_to",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "organization": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
    ],
    ..Part::NONE
};
