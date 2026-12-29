//! What tickets 31 and 32 have in the API, and what 33d writes to the log. The routes of 31 come with 36d, those of 33 with
//! 33e.

use super::Part;
use crate::saml_set_up::METADATA;

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/saml                           read
POST   /api/v1/organizations/{organization}/saml/keys                      manage_apps
POST   /api/v1/organizations/{organization}/saml/keys/{saml_key}/sign      manage_apps
DELETE /api/v1/organizations/{organization}/saml/keys/{saml_key}           manage_apps
POST   /api/v1/organizations/{organization}/saml/metadata                  manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/saml/check          manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/saml/people         read
POST   /api/v1/organizations/{organization}/apps/{app}/saml/people         manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/saml/people/{person} manage_apps
",
    held: 6,
    ids: &[(
        "saml_key",
        "SELECT id::text FROM saml_keys WHERE organization_id = '{organization}' AND signs",
    )],
    instead: &[("read_saml_metadata", "text", METADATA)],
    last: &["end_saml_person_id", "end_saml_key"],
    left: &["saml_key_signs"],
    entries: &[
        ("saml_key_added", r#"{ "key": "{id}" }"#),
        (
            "saml_key_activated",
            r#"{ "key": "{id}", "fingerprint": "AB:CD", "expires_at": "2032-01-09T12:00:00Z",
                "back": false, "since": "2027-01-10T12:00:00Z",
                "given": { "apps": [{ "id": "{id}", "name": "wiki", "title": "Wiki" }], "more": 2 } }"#,
        ),
        (
            "saml_app_key_changed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "key": "{id}",
                "fingerprint": "AB:CD", "expires_at": "2032-01-09T12:00:00Z", "back": false }"#,
        ),
        ("saml_key_ended", r#"{ "key": "{id}" }"#),
        (
            "saml_person_id_changed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "member": { "id": "{id}", "name": "Robin Vega" },
                "was": [{ "id": "{id}", "name": "Sam Lind", "left_at": "2027-01-10T12:00:00Z" }],
                "changes": [{ "field": "saml.person_id", "from": "", "to": "robin-7" }] }"#,
        ),
        ("move_agreed", r#"{ "move": "{id}" }"#),
        (
            "member_brought",
            r#"{ "member": { "id": "{id}", "name": "Robin Vega" }, "was_here": false,
                "with_password": true }"#,
        ),
        (
            "brought_password_ended",
            r#"{ "member": { "id": "{id}", "name": "Robin Vega" } }"#,
        ),
        (
            "brought_name_changed",
            r#"{ "member": { "id": "{id}", "name": "Robin Vega" } }"#,
        ),
        (
            "app_person_id_kept",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "member": { "id": "{id}", "name": "Robin Vega" } }"#,
        ),
        (
            "saml_name_refused",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "was": [{ "id": "{id}", "name": "Sam Lind" }], "elsewhere": false }"#,
        ),
        (
            "saml_answer_too_long",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" } }"#,
        ),
        (
            "saml_id_shared",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "saml_id": "https://wiki.example.com",
                "answers_to": ["https://wiki.example.com/saml"], "attributes": ["role=groups"],
                "others": [{ "id": "{id}", "name": "wiki-2", "title": "Second wiki", "now": "there",
                    "people": 2, "attributes": [], "addresses": ["https://wiki.example.com/2"],
                    "account": "same", "saml_id": "https://wiki.example.com" }] }"#,
        ),
        (
            "accounts_agreed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "preview": "{id}",
                "part": "usual", "counts": { "make": 40, "turn_off": 2 } }"#,
        ),
        (
            "account_answered",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "member": { "id": "{id}", "name": "Robin Vega" }, "answer": "hand_over",
                "had_by": { "id": "{id}", "name": "Kim Lee" },
                "beside": [{ "id": "{id}", "name": "Sam Lind" }] }"#,
        ),
        (
            "account_deletion_sent",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "member": { "id": "{id}", "name": "Robin Vega" }, "account": "7", "agreed": false }"#,
        ),
        (
            "account_stays",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" },
                "member": { "id": "{id}", "name": "Robin Vega" } }"#,
        ),
    ],
    ..Part::NONE
};
