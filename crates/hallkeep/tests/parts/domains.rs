//! An organization's domains (ticket 42g).

use super::Part;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/domains                        read
POST   /api/v1/organizations/{organization}/domains                        change_organization
POST   /api/v1/organizations/{organization}/domains/{own_domain}/check         change_organization
DELETE /api/v1/organizations/{organization}/domains/{own_domain}               change_organization
",
    held: 2,
    ids: &[(
        "own_domain",
        "SELECT domain FROM domains WHERE organization_id = '{organization}' ORDER BY domain LIMIT 1",
    )],
    last: &["remove_domain"],
    left: &["domain_looked_just_now"],
    entries: &[
        ("domain_added", r#"{ "domain": "lakeside.example" }"#),
        ("domain_proven", r#"{ "domain": "lakeside.example" }"#),
        ("domain_lost", r#"{ "domain": "lakeside.example" }"#),
        ("domain_removed", r#"{ "domain": "lakeside.example" }"#),
    ],
    ..Part::NONE
};
