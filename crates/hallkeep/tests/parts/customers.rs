//! The routes of ticket 42 by which an app's organization makes its customers and finds them again.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/apps/{app}/customers           read
POST   /api/v1/organizations/{organization}/apps/{app}/customers           manage_apps
PATCH  /api/v1/organizations/{organization}/apps/{app}/customers/{customer} manage_apps
",
    lacks: &[
        "SET session_replication_role = replica;
        INSERT INTO organizations (id, name, title)
        VALUES (md5('customer {organization}')::uuid, 'customer-' || right('{organization}', 12),
            'Lakeside Bakery')
        ON CONFLICT DO NOTHING;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title,
            served_name, served_title, made_for_app)
        SELECT organization_id, id, md5('customer {organization}')::uuid, 'Maker',
            'customer-' || right('{organization}', 12), 'Lakeside Bakery', true
        FROM apps WHERE organization_id = '{organization}' AND name = 'wiki'
        ON CONFLICT DO NOTHING",
    ],
    ids: &[(
        "customer",
        "SELECT served_organization_id FROM app_organizations
        WHERE organization_id = '{organization}' AND made_for_app ORDER BY created_at, 1 LIMIT 1",
    )],
    // The walk makes one and then calls the one that is there the same, unless they are told apart.
    instead: &[("make_customer", "their_id", "account-8")],
    headers: &["make_customer Idempotency-Key"],
    held: 3,
    entries: &[(
        "customer_changed",
        r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "customer": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "their_id": "acct-7" }"#,
    )],
    ..Part::NONE
};
