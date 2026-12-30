//! What tickets 44 and 45 have in the API: outside logins that can be set up and tried, and what the log says of them.

use super::Part;
use crate::saml_set_up::THEIR_METADATA;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/outside-logins                 read
POST   /api/v1/organizations/{organization}/outside-logins                 change_organization
POST   /api/v1/organizations/{organization}/outside-logins/metadata        change_organization
GET    /api/v1/organizations/{organization}/outside-logins/{outside_login} read
PATCH  /api/v1/organizations/{organization}/outside-logins/{outside_login} change_organization
DELETE /api/v1/organizations/{organization}/outside-logins/{outside_login} change_organization
POST   /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-off change_organization
PUT    /api/v1/organizations/{organization}/outside-logins/{outside_login}/customers-of/{app} change_organization
DELETE /api/v1/organizations/{organization}/outside-logins/{outside_login}/customers-of/{app} change_organization
GET    /api/v1/organizations/{organization}/outside-logins/{outside_login}/let-in change_organization
",
    // While it is on, only its title changes.
    lacks: &["UPDATE outside_logins SET disabled_at = now() WHERE organization_id = '{organization}'"],
    held: 7,
    ids: &[(
        "outside_login",
        "SELECT id::text FROM outside_logins WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
    )],
    instead: &[("read_outside_login_metadata", "text", THEIR_METADATA)],
    headers: &[
        "add_outside_login Idempotency-Key",
        "change_outside_login If-Match",
        "remove_outside_login If-Match",
    ],
    last: &["turn_off_outside_login", "remove_outside_login"],
    // Somebody is connected to the one that is there, and none is opened to customers before its server was tried.
    left: &["outside_login_is_open", "outside_login_not_tried", "outside_login_was_used"],
    entries: &[
        (
            "outside_login_added",
            r#"{ "login": { "id": "{id}", "name": "Google" },
                "set_up": { "kind": "google", "lets_in": "here_or_invited" } }"#,
        ),
        (
            "outside_login_changed",
            r#"{ "login": { "id": "{id}", "name": "Google" },
                "changes": [{ "field": "only", "from": "", "to": "hd: northwind.example" }],
                "set_up": { "kind": "google", "client_id": "hallkeep", "only": "hd: northwind.example",
                    "lets_in": "everybody" } }"#,
        ),
        (
            "outside_login_tried",
            r#"{ "login": { "id": "{id}", "name": "Google" } }"#,
        ),
        (
            "outside_login_removed",
            r#"{ "login": { "id": "{id}", "name": "Google" },
                "set_up": { "kind": "open_id", "issuer": "https://login.northwind.example",
                    "lets_in": "here_or_invited" } }"#,
        ),
        (
            "outside_login_added",
            r#"{ "login": { "id": "{id}", "name": "Northwind" },
                "set_up": { "kind": "saml", "issuer": "https://sso.northwind.example/metadata",
                    "sign_in_address": "https://sso.northwind.example/sign-in", "certificates": ["AB:CD"],
                    "lets_in": "here_or_invited" } }"#,
        ),
        (
            "outside_login_turned_off",
            r#"{ "login": { "id": "{id}", "name": "Google" },
                "set_up": { "kind": "google", "lets_in": "everybody", "on": true } }"#,
        ),
        (
            "outside_login_opened",
            r#"{ "login": { "id": "{id}", "name": "Google" },
                "app": { "id": "{id}", "name": "notes", "title": "Notes" } }"#,
        ),
        (
            "outside_login_closed",
            r#"{ "login": { "id": "{id}", "name": "Google" },
                "app": { "id": "{id}", "name": "notes", "title": "Notes" } }"#,
        ),
        (
            "outside_login_connected",
            r#"{ "login": { "id": "{id}", "name": "Google" }, "address": "robin@example.com" }"#,
        ),
        (
            "outside_login_disconnected",
            r#"{ "login": { "id": "{id}", "name": "Google" } }"#,
        ),
        (
            "outside_login_refused",
            r#"{ "login": { "id": "{id}", "name": "Google" } }"#,
        ),
        (
            "outside_login_failed",
            r#"{ "login": { "id": "{id}", "name": "Google" }, "why": "no_answer" }"#,
        ),
    ],
    ..Part::NONE
};
