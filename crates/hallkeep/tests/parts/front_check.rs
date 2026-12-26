//! Ticket 15.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/apps/{app}/front-check           read
POST   /api/v1/organizations/{organization}/apps/{app}/front-check           manage_apps
PATCH  /api/v1/organizations/{organization}/apps/{app}/front-check           manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/front-check           manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/front-check/proxy-key manage_apps
",
    held: 5,
    headers: &[
        "add_front_check Idempotency-Key",
        "add_front_check If-Match",
        "change_front_check If-Match",
        "end_front_check If-Match",
        "new_proxy_key If-Match",
    ],
    // The app of the fixture has one, and an app has only one.
    last: &["end_front_check", "add_front_check"],
    left: &["front_check_exists", "app_not_found"],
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
        (
            "host_freed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "host": "wiki.example.com" }"#,
        ),
    ],
    ..Part::NONE
};
