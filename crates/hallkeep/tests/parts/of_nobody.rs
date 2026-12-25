//! What tickets 10b, 11 and 12 write to the log. They have no routes in the API.

use super::Part;

pub const PART: Part = Part {
    entries: &[
        ("tries_refused", r#"{ "what": "app_secret", "count": 40 }"#),
        (
            "app_signed_out",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "refresh_replayed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "sign_out_not_told",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "recovery_started",
            r#"{ "member": { "id": "{id}", "name": "Robin" } }"#,
        ),
    ],
    ..Part::NONE
};
