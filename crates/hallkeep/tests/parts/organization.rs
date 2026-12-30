//! Ticket 14.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}                               read
PATCH  /api/v1/organizations/{organization}                               change_organization
GET    /api/v1/organizations/{organization}/rules                         read
PATCH  /api/v1/organizations/{organization}/rules                         change_organization
POST   /api/v1/organizations/{organization}/rules/touches                 change_organization
POST   /api/v1/organizations/{organization}/end                           change_organization
POST   /api/v1/organizations/{organization}/people/{person}/roles         manage_people
DELETE /api/v1/organizations/{organization}/people/{person}/roles/{inside_role} manage_people
GET    /api/v1/organizations/{organization}/apps/{app}/roles              read
POST   /api/v1/organizations/{organization}/apps/{app}/roles              manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/roles/{app_role}   read
PATCH  /api/v1/organizations/{organization}/apps/{app}/roles/{app_role}   manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/roles/{app_role}   manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/people             read
GET    /api/v1/organizations/{organization}/people/{person}/apps          read
GET    /api/v1/organizations/{organization}/apps/{app}/organizations      read
POST   /api/v1/organizations/{organization}/apps/{app}/offers             manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/organizations/{served} manage_apps
GET    /api/v1/organizations/{organization}/offers                        read
POST   /api/v1/organizations/{organization}/offers/{offer}/accept         manage_apps
DELETE /api/v1/organizations/{organization}/offers/{offer}                manage_apps
GET    /api/v1/organizations/{organization}/apps-from-others              read
DELETE /api/v1/organizations/{organization}/apps-from-others/{opened}     manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/people/known-again manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/sign-up            read
POST   /api/v1/organizations/{organization}/apps/{app}/sign-up            manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/sign-up            manage_apps
",
    // Something that is open from one organization to another: for each side a third one, with an app
    // that is open to it.
    lacks: &[
        "INSERT INTO organizations (id, name, title)
        VALUES (md5('third {organization}')::uuid, 'third-' || right('{organization}', 12), 'Third')
        ON CONFLICT DO NOTHING",
        "INSERT INTO apps (id, organization_id, issuer_id, name, title)
        SELECT md5('its app {organization}')::uuid, md5('third {organization}')::uuid, id, 'notes', 'Notes'
        FROM issuers
        ON CONFLICT DO NOTHING",
        "INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title)
        VALUES (md5('third {organization}')::uuid, md5('its app {organization}')::uuid, '{organization}', 'Third')
        ON CONFLICT DO NOTHING",
    ],
    ids: &[
        (
            "app_role",
            "SELECT id FROM roles WHERE organization_id = '{organization}' AND app_id IS NOT NULL ORDER BY id LIMIT 1",
        ),
        ("inside_role", "SELECT 'auditor'"),
        // Of the log, which has no part of its own.
        (
            "entry",
            "SELECT id FROM audit_log WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
        ),
        (
            "offer",
            "SELECT id FROM app_offers WHERE served_organization_id = '{organization}' LIMIT 1",
        ),
        ("opened", "SELECT md5('its app {organization}')::uuid"),
        // Whom an app is offered to, and then not.
        ("to", "SELECT md5('third {organization}')::uuid"),
        ("served", "SELECT md5('third {organization}')::uuid"),
    ],
    held: 20,
    headers: &[
        "let_people_sign_up If-Match",
        "add_app_role Idempotency-Key",
        "change_app_role If-Match",
        "change_organization If-Match",
        "change_rules If-Match",
        "offer_app Idempotency-Key",
        "remove_app_role If-Match",
        "weigh_rules If-Match",
    ],
    last: &[
        "take_role",
        "refuse_offer",
        "give_up_app",
        "close_app",
        "remove_app_role",
    ],
    left: &[
        // An offer is answered once, and an app takes its roles and its offers along.
        "offer_not_found",
        "app_not_found",
        // An admin is no owner.
        "ended_by_owner",
    ],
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
            "sign_up_turned_on",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "into": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "domains": ["a.example"], "waits": true }"#,
        ),
        (
            "sign_up_changed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "changes": [{ "field": "sign_up.waits", "from": "true", "to": "false" }] }"#,
        ),
        (
            "sign_up_turned_off",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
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
