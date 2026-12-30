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
POST   /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-on change_organization
POST   /api/v1/organizations/{organization}/outside-logins/{outside_login}/turn-off change_organization
PUT    /api/v1/organizations/{organization}/outside-logins/{outside_login}/customers-of/{app} change_organization
DELETE /api/v1/organizations/{organization}/outside-logins/{outside_login}/customers-of/{app} change_organization
GET    /api/v1/organizations/{organization}/outside-logins/{outside_login}/let-in change_organization
GET    /api/v1/organizations/{organization}/people/{person}/outside-accounts change_organization
DELETE /api/v1/organizations/{organization}/people/{person}/outside-accounts/{outside_account} change_organization
",
    // While it is on, only its title and its secret change.
    lacks: &[
        "UPDATE outside_logins SET disabled_at = now() WHERE organization_id = '{organization}'",
        // Of somebody with no role, so that it is not of whoever asks.
        "INSERT INTO outside_people (id, organization_id, person_id, issuer, subject, connected_at)
            SELECT gen_random_uuid(), m.organization_id, m.person_id, 'https://accounts.google.com', 'walked', now()
            FROM memberships m WHERE m.organization_id = '{organization}' AND m.ended_at IS NULL
                AND NOT EXISTS (SELECT FROM membership_roles r WHERE r.membership_id = m.id)
            ORDER BY m.id LIMIT 1 ON CONFLICT DO NOTHING",
    ],
    held: 10,
    ids: &[
        (
            "outside_login",
            "SELECT id::text FROM outside_logins WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
        ),
        (
            "outside_account",
            "SELECT id::text FROM outside_people WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
        ),
    ],
    instead: &[("read_outside_login_metadata", "text", THEIR_METADATA)],
    headers: &[
        "add_outside_login Idempotency-Key",
        "change_outside_login If-Match",
        "remove_outside_login If-Match",
        "turn_on_outside_login If-Match",
    ],
    last: &["turn_on_outside_login", "turn_off_outside_login", "remove_outside_login"],
    // Whoever asks may be the person that the address names, and the admin is no owner. None is opened to customers
    // before its server was tried, and it is removed before it is closed to them.
    left: &[
        "outside_account_is_yours",
        "outside_login_by_owner",
        "outside_login_kind_not_tried",
        "outside_login_not_found",
    ],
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
            "outside_login_turned_on",
            r#"{ "login": { "id": "{id}", "name": "Google" },
                "set_up": { "kind": "google", "lets_in": "everybody", "on": true } }"#,
        ),
        (
            "outside_login_added",
            r#"{ "login": { "id": "{id}", "name": "Northwind" },
                "set_up": { "kind": "saml", "issuer": "https://sso.northwind.example/metadata",
                    "sign_in_address": "https://sso.northwind.example/sign-in", "certificates": ["AB:CD"],
                    "lets_in": "here_or_invited" } }"#,
        ),
        (
            "outside_account_removed",
            r#"{ "member": { "id": "{id}", "name": "Sam Whitlock" }, "address": "sam@example.com" }"#,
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
            "outside_login_used",
            r#"{ "login": { "id": "{id}", "name": "Northwind" }, "certificate": "AB:CD" }"#,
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
