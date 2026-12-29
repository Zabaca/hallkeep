//! Ticket 33.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/apps/{app}/provisioning       read
PATCH  /api/v1/organizations/{organization}/apps/{app}/provisioning       manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/provisioning       manage_apps
",
    // The host of the example, so that no token is given for another one.
    lacks: &[
        "UPDATE provisioning SET address = 'https://app.example.com/scim' WHERE organization_id = '{organization}'",
    ],
    held: 3,
    headers: &[
        "change_provisioning If-Match",
        "remove_provisioning If-Match",
    ],
    last: &["remove_provisioning"],
    ..Part::NONE
};
