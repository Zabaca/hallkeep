//! What is left to look at after a restore (ticket 53a).

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/restore                       read_audit_log
POST   /api/v1/organizations/{organization}/restore/done                  change_organization
",
    // An admin is no owner.
    left: &["restore_done_by_owner"],
    ..Part::NONE
};
