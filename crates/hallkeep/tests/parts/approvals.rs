//! Ticket 17.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/approvals                     read
GET    /api/v1/organizations/{organization}/approvals/{approval}          read
GET    /api/v1/organizations/{organization}/agents                        read
GET    /api/v1/organizations/{organization}/agents/{agent}                read
DELETE /api/v1/organizations/{organization}/agents/{agent}                manage_agents
",
    ids: &[
        (
            "approval",
            "SELECT id FROM approvals WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
        ),
        (
            "agent",
            "SELECT agent_id FROM keys WHERE organization_id = '{organization}' ORDER BY id LIMIT 1",
        ),
    ],
    // A new agent has a name, and no id yet.
    instead: &[("add_key", "agent", "deploy-agent")],
    // Making another key names the one before.
    held: 4,
    headers: &["renew_key Idempotency-Key"],
    last: &["end_agent"],
    entries: &[
        (
            "approval_asked",
            r#"{ "approval": "{id}", "what": "makes_admin", "member": { "id": "{id}", "name": "Robin" }, "role": "admin" }"#,
        ),
        (
            "approval_answered",
            r#"{ "approval": "{id}", "approved": false }"#,
        ),
        (
            "agent_ended",
            r#"{ "agent": { "id": "{id}", "name": "ops" } }"#,
        ),
    ],
    ..Part::NONE
};
