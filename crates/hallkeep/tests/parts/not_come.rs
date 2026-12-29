//! Who was brought and has not come yet (ticket 36d-3).

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/not-come                      read
GET    /api/v1/organizations/{organization}/not-come/counts               read
POST   /api/v1/organizations/{organization}/not-come/letters              start_recovery
",
    ..Part::NONE
};
