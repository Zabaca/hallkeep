//! What tickets 10b, 11 and 12 write to the log, and the one route that these have: ticket 12's.

use super::Part;

pub const PART: Part = Part {
    needs: "
POST   /api/v1/organizations/{organization}/people/{person}/recovery      start_recovery
DELETE /api/v1/organizations/{organization}/people/{person}/recovery      start_recovery
",
    held: 2,
    // The admin who makes all changes is also the person whom the route names.
    left: &["own_recovery"],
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
        (
            "recovery_stopped",
            r#"{ "member": { "id": "{id}", "name": "Robin" } }"#,
        ),
    ],
    ..Part::NONE
};
