//! The routes of ticket 43: what the pages of the way in show.

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/look            read
PATCH  /api/v1/organizations/{organization}/look            change_organization
GET    /api/v1/organizations/{organization}/apps/{app}/look read
PATCH  /api/v1/organizations/{organization}/apps/{app}/look manage_apps
PUT    /api/v1/organizations/{organization}/look/picture           change_organization
DELETE /api/v1/organizations/{organization}/look/picture           change_organization
PUT    /api/v1/organizations/{organization}/look/picture-dark      change_organization
DELETE /api/v1/organizations/{organization}/look/picture-dark      change_organization
PUT    /api/v1/organizations/{organization}/apps/{app}/look/picture manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/look/picture manage_apps
PUT    /api/v1/organizations/{organization}/apps/{app}/look/picture-dark manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/look/picture-dark manage_apps
GET    /api/v1/organizations/{organization}/look/preview                 read
GET    /api/v1/organizations/{organization}/apps/{app}/look/preview      read
",
    held: 7,
    headers: &[
        "change_look If-Match",
        "change_app_look If-Match",
        "put_look_picture If-Match",
        "remove_look_picture If-Match",
        "put_look_picture_dark If-Match",
        "remove_look_picture_dark If-Match",
        "put_app_look_picture If-Match",
        "remove_app_look_picture If-Match",
        "put_app_look_picture_dark If-Match",
        "remove_app_look_picture_dark If-Match",
    ],
    entries: &[
        (
            "look_changed",
            r##"{ "changes": [{ "field": "colour", "from": "", "to": "#1a7f64" }] }"##,
        ),
        (
            "look_changed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "changes": [{ "field": "terms_address", "from": "", "to": "https://example.com/terms" }] }"#,
        ),
    ],
    ..Part::NONE
};
