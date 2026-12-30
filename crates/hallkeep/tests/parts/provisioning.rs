//! Ticket 33.

use super::Part;

/// A line for each of those who can open the app or have an account there, as the preview has to have.
pub const EVERYBODY: &str = "INSERT INTO provisioning_steps (organization_id, preview_id, place, membership_id, step)
    SELECT v.organization_id, v.id, 100 + row_number() OVER (ORDER BY k.waits IS NULL, m.id), m.id, jsonb_build_object(
        'kind', CASE WHEN k.waits IS NULL THEN 'not_told' ELSE 'asks' END, 'step', k.waits -> 'step',
        'should', CASE WHEN may.has AND m.ended_at IS NULL THEN 'have' ELSE 'have_none' END)
    FROM provisioning_previews v
    JOIN memberships m ON m.organization_id = v.organization_id
    LEFT JOIN app_accounts k ON k.organization_id = v.organization_id AND k.app_id = v.app_id AND k.membership_id = m.id
    CROSS JOIN LATERAL (SELECT EXISTS (SELECT FROM access g WHERE g.organization_id = v.organization_id AND g.app_id = v.app_id
        AND (g.membership_id = m.id OR g.group_id IN (SELECT group_id FROM group_members WHERE membership_id = m.id)))
        AND EXISTS (SELECT FROM app_organizations s WHERE s.app_id = v.app_id
            AND s.served_organization_id = v.organization_id) AS has) may
    WHERE v.organization_id = '{organization}' AND (k.membership_id IS NOT NULL OR may.has AND m.ended_at IS NULL)
        AND NOT EXISTS (SELECT FROM provisioning_steps s WHERE s.organization_id = v.organization_id
            AND s.preview_id = v.id AND s.membership_id = m.id)";

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/apps/{app}/provisioning       read
PATCH  /api/v1/organizations/{organization}/apps/{app}/provisioning       manage_apps
DELETE /api/v1/organizations/{organization}/apps/{app}/provisioning       manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/provisioning/workspace manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/provisioning/preview read
POST   /api/v1/organizations/{organization}/apps/{app}/provisioning/preview manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/provisioning/preview/{preview}/lines manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/provisioning/preview/{preview}/yes manage_apps
GET    /api/v1/organizations/{organization}/apps/{app}/provisioning/waiting manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/provisioning/waiting/yes manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/provisioning/waiting/not-theirs manage_apps
GET    /api/v1/organizations/{organization}/provisioning                  manage_apps
POST   /api/v1/organizations/{organization}/apps/{app}/provisioning/again manage_apps
",
    // The host of the example, so that no token is given for another one, and everybody who can open the app in the
    // preview. The member's account waits, since it has an address that is not known as theirs.
    lacks: &[
        "UPDATE provisioning SET address = 'https://app.example.com/scim', agreed_at = now()
            WHERE organization_id = '{organization}'",
        "UPDATE app_accounts SET waits_since = now(), waits =
            '{ \"step\": { \"matched\": { \"account\": { \"id\": \"robin\", \"user_name\": \"robin@example.com\", \"addresses\": [\"office@example.com\"], \"is_open\": true },
                \"by\": \"account\", \"strange\": [{ \"address\": \"office@example.com\", \"of\": [] }] } } }'
            WHERE organization_id = '{organization}' AND waits IS NULL",
        "DELETE FROM provisioning_steps WHERE organization_id = '{organization}' AND place = 0",
        EVERYBODY,
        "UPDATE provisioning_previews SET counts = '{ \"asks\": 1 }' WHERE organization_id = '{organization}'",
    ],
    ids: &[(
        "preview",
        "SELECT id FROM provisioning_previews WHERE organization_id = '{organization}'",
    )],
    held: 11,
    headers: &[
        "change_provisioning If-Match",
        "remove_provisioning If-Match",
        "say_whose_workspace If-Match",
    ],
    // What was shown before it is said whose the workspace is, or an app is connected anew, is a preview no more.
    last: &[
        "say_whose_workspace",
        "change_provisioning",
        "remove_provisioning",
    ],
    left: &[
        "app_not_found",
        "preview_outdated",
        "question_outdated",
        "request_wrong",
    ],
    entries: &[
        (
            "accounts_agreed",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "preview": "{id}", "part": "usual", "counts": { "make": 3 } }"#,
        ),
        (
            "account_answered",
            r#"{ "app": { "id": "{id}", "name": "wiki", "title": "Wiki" }, "member": { "id": "{id}", "name": "Robin" }, "answer": "theirs" }"#,
        ),
    ],
    ..Part::NONE
};
