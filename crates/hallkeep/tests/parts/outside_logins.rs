//! What ticket 44 has in the API: outside logins that can be set up and tried, and what the log says of them.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/outside-logins                 read
POST   /api/v1/organizations/{organization}/outside-logins                 change_organization
GET    /api/v1/organizations/{organization}/outside-logins/{outside_login} read
PATCH  /api/v1/organizations/{organization}/outside-logins/{outside_login} change_organization
DELETE /api/v1/organizations/{organization}/outside-logins/{outside_login} change_organization
",
    held: 3,
    ids: &[(
        "outside_login",
        "SELECT id::text FROM outside_logins WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
    )],
    headers: &[
        "add_outside_login Idempotency-Key",
        "change_outside_login If-Match",
        "remove_outside_login If-Match",
    ],
    last: &["remove_outside_login"],
    entries: &[
        (
            "outside_login_added",
            r#"{ "login": { "id": "{id}", "name": "Google" } }"#,
        ),
        (
            "outside_login_changed",
            r#"{ "login": { "id": "{id}", "name": "Google" },
                "changes": [{ "field": "only_domain", "from": "", "to": "northwind.example" }] }"#,
        ),
        (
            "outside_login_tried",
            r#"{ "login": { "id": "{id}", "name": "Google" } }"#,
        ),
        (
            "outside_login_removed",
            r#"{ "login": { "id": "{id}", "name": "Google" } }"#,
        ),
        (
            "outside_login_connected",
            r#"{ "login": { "id": "{id}", "name": "Google" } }"#,
        ),
        (
            "outside_login_failed",
            r#"{ "login": { "id": "{id}", "name": "Google" }, "why": "no_answer" }"#,
        ),
    ],
    ..Part::NONE
};
