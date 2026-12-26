//! Ticket 18.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/explanation                   read_audit_log
",
    queries: &[("explain_sign_in", "person={person}&app={app}")],
    held: 1,
    ..Part::NONE
};
