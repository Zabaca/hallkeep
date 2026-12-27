//! Ticket 25b.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/access-requests                    read
GET    /api/v1/organizations/{organization}/access-requests/{request}          read
POST   /api/v1/organizations/{organization}/access-requests/{request}/accept   manage_access
POST   /api/v1/organizations/{organization}/access-requests/{request}/decline  manage_access
",
    ids: &[(
        "request",
        "SELECT r.id FROM access_requests r JOIN memberships m ON m.id = r.membership_id
        WHERE r.organization_id = '{organization}' AND m.name = 'member'",
    )],
    held: 3,
    left: &["access_request_not_found"],
    entries: &[
        (
            "access_asked",
            r#"{ "member": { "id": "{id}", "name": "robin" }, "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "access_declined",
            r#"{ "member": { "id": "{id}", "name": "robin" }, "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
    ],
    ..Part::NONE
};
