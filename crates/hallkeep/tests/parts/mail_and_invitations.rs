//! Ticket 13.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/invitations                   read
GET    /api/v1/organizations/{organization}/invitations/{invitation}      read
POST   /api/v1/organizations/{organization}/invitations                   manage_people
POST   /api/v1/organizations/{organization}/invitations/{invitation}/send-again manage_people
DELETE /api/v1/organizations/{organization}/invitations/{invitation}      manage_people
PATCH  /api/v1/organizations/{organization}/people/{person}               manage_people
DELETE /api/v1/organizations/{organization}/people/{person}               manage_people
GET    /api/v1/organizations/{organization}/mail/failed-letters           read
GET    /api/v1/organizations/{organization}/mail                          read
PATCH  /api/v1/organizations/{organization}/mail                          change_organization
POST   /api/v1/organizations/{organization}/mail/test                     change_organization
DELETE /api/v1/organizations/{organization}/mail                          change_organization
",
    ids: &[(
        "invitation",
        "SELECT id FROM invitations WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
    )],
    held: 5,
    headers: &[
        "change_mail If-Match",
        "change_person If-Match",
        "invite Idempotency-Key",
        "remove_mail If-Match",
    ],
    last: &["end_invitation", "remove_mail"],
    entries: &[
        (
            "invitation_made",
            r#"{ "invitation": "{id}", "address": "robin@example.com", "role": "member", "groups": [{ "id": "{id}", "name": "wiki", "title": "Wiki" }] }"#,
        ),
        (
            "invitation_ended",
            r#"{ "invitation": "{id}", "address": "robin@example.com" }"#,
        ),
        (
            "invitation_accepted",
            r#"{ "invitation": "{id}", "member": { "id": "{id}", "name": "Robin" } }"#,
        ),
        (
            "member_changed",
            r#"{ "member": { "id": "{id}", "name": "Robin" }, "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        (
            "address_vouched",
            r#"{ "member": { "id": "{id}", "name": "Robin" } }"#,
        ),
        (
            "address_taken_back",
            r#"{ "member": { "id": "{id}", "name": "Robin" } }"#,
        ),
        ("address_given_up", r#"{ "address": "a@example.com" }"#),
        (
            "mail_settings_changed",
            r#"{ "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        ("mail_settings_removed", "{}"),
    ],
    ..Part::NONE
};
