//! Ticket 17.

use super::Part;

pub const PART: Part = Part {
    entries: &[
        (
            "approval_asked",
            r#"{ "approval": "{id}", "what": "make_admin" }"#,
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
