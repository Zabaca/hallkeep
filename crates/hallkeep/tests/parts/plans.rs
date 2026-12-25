//! Ticket 16.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/export                           read
POST   /api/v1/organizations/{organization}/plans                            read
GET    /api/v1/organizations/{organization}/plans/{plan}                     read
POST   /api/v1/organizations/{organization}/plans/{plan}/apply               change_organization
",
    held: 2,
    // One of a file that says nothing, so it can be applied whatever was done before it.
    lacks: &[r#"
INSERT INTO plans (organization_id, actor_id, id, file, wanted, seen, changes, expires_at)
SELECT '{organization}', gen_random_uuid(), gen_random_uuid(), 'nothing.toml',
    '{"file": "nothing.toml", "allow_remove": false, "roles": [], "groups": [], "apps": [],
        "opened_apps": []}',
    '{}',
    '{"changes": [], "effects": [], "left": [], "takes_up": 0, "lets_go": [],
        "without_secret": [], "without_proxy_key": [], "needs_owner": false, "takes_away": false}',
    now() + interval '1 hour'
WHERE NOT EXISTS (SELECT FROM plans
    WHERE organization_id = '{organization}' AND file = 'nothing.toml')"#],
    ids: &[(
        "plan",
        "SELECT id FROM plans WHERE organization_id = '{organization}' AND file = 'nothing.toml'",
    )],
    entries: &[(
        "plan_applied",
        r#"{ "plan": "{id}", "file": "hallkeep.toml" }"#,
    )],
    ..Part::NONE
};
