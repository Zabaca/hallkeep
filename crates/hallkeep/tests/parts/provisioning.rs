//! Ticket 33.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/apps/{app}/provisioning       read
PATCH  /api/v1/organizations/{organization}/apps/{app}/provisioning       manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/provisioning       manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/provisioning/preview read
POST   /api/v1/organizations/{organization}/apps/{app}/provisioning/preview manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/provisioning/preview/{preview}/lines manage_apps
",
    // The host of the example, so that no token is given for another one.
    lacks: &[
        "UPDATE provisioning SET address = 'https://app.example.com/scim' WHERE organization_id = '{organization}'",
    ],
    ids: &[(
        "preview",
        "SELECT id FROM provisioning_previews WHERE organization_id = '{organization}'",
    )],
    held: 6,
    headers: &[
        "change_provisioning If-Match",
        "remove_provisioning If-Match",
    ],
    // What an app is connected with anew is a preview no more.
    last: &["change_provisioning", "remove_provisioning"],
    left: &["app_not_found", "preview_outdated", "request_wrong"],
    ..Part::NONE
};
