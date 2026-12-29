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
GET    /api/v1/organizations/{organization}/mail/failed-letters           read
DELETE /api/v1/organizations/{organization}/people/{person}               manage_people
POST   /api/v1/organizations/{organization}/departures                    manage_people
GET    /api/v1/organizations/{organization}/people/{person}/departure     read_audit_log
PUT    /api/v1/organizations/{organization}/people/{person}/departure/ticks manage_people
DELETE /api/v1/organizations/{organization}/people/{person}/departure/ticks manage_people
GET    /api/v1/organizations/{organization}/people/{person}/name          read_audit_log
DELETE /api/v1/organizations/{organization}/people/{person}/name          manage_people
PUT    /api/v1/organizations/{organization}/people/{person}/leaving       manage_people
DELETE /api/v1/organizations/{organization}/people/{person}/leaving       manage_people
PUT    /api/v1/organizations/{organization}/leaving                       manage_people
GET    /api/v1/organizations/{organization}/leaving                       read
GET    /api/v1/organizations/{organization}/mail                          read
PATCH  /api/v1/organizations/{organization}/mail                          change_organization
POST   /api/v1/organizations/{organization}/mail/test                     change_organization
DELETE /api/v1/organizations/{organization}/mail                          change_organization
",
    ids: &[(
        "invitation",
        "SELECT id FROM invitations WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
    )],
    // The report on somebody who left and came back.
    lacks: &[
        "UPDATE memberships SET last_ended_at = '2026-01-10' WHERE organization_id = '{organization}' AND name LIKE 'admin%'",
        "INSERT INTO departures (id, organization_id, membership_id, at, report)
            SELECT gen_random_uuid(), organization_id, id, now(), jsonb_build_object(
                'person', jsonb_build_object('id', id, 'name', name), 'address', address,
                'left', jsonb_build_object('at', '2026-01-10T09:30:00Z', 'by', 'Operator', 'kept_until', '2027-01-10T09:30:00Z'),
                'roles', '[]'::jsonb, 'groups', '[]'::jsonb, 'apps', '[]'::jsonb, 'keys', '[]'::jsonb,
                'invitations', jsonb_build_array(jsonb_build_object(
                    'id', '0193e0a2-0000-7000-8000-000000000034', 'address', 'sam@example.com')), 'log_since', '2026-01-10T09:30:00Z', 'unread', '[]'::jsonb)
            FROM memberships WHERE organization_id = '{organization}' AND name LIKE 'admin%'",
    ],
    instead: &[(
        "tick_departure_line",
        "line",
        "invitation:0193e0a2-0000-7000-8000-000000000034",
    )],
    queries: &[(
        "untick_departure_line",
        "line=invitation:0193e0a2-0000-7000-8000-000000000034",
    )],
    held: 10,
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
            "departure_ticked",
            r#"{ "member": { "id": "{id}", "name": "Robin" }, "line": { "kind": "invitation", "invitation": { "id": "{id}", "address": "sam@example.com" } } }"#,
        ),
        (
            "departure_unticked",
            r#"{ "member": { "id": "{id}", "name": "Robin" }, "line": { "kind": "file", "file": "hallkeep.toml" } }"#,
        ),
        (
            "mail_settings_changed",
            r#"{ "changes": [{ "field": "title", "from": "a", "to": "b" }] }"#,
        ),
        ("mail_settings_removed", "{}"),
    ],
    ..Part::NONE
};
