//! Ticket 16.

use std::collections::BTreeSet;
use std::path::Path;

use hallkeep_api::{description, table};
use hallkeep_config::shape::{COVERED, LEFT_OUT};
use hallkeep_core::{Invitations, MOST_APP_ROLES, Role, Sessions, SignedInBy};
use hallkeep_keys::{RandomToken, TokenKind};
use hallkeep_store::Store;
use hallkeep_store::testing::until;
use hallkeep_store::testing::without_tokens;
use reqwest::Method;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::task::JoinSet;

use super::Part;
use crate::{APPS, Api, As, Asked, HERE, Said, asked, etag, leaves};

pub const PART: Part = Part {
    needs: "
GET    /api/v1/organizations/{organization}/export                           read
POST   /api/v1/organizations/{organization}/plans                            read
GET    /api/v1/organizations/{organization}/plans/{plan}                     read
POST   /api/v1/organizations/{organization}/plans/{plan}/apply               change_organization
",
    held: 2,
    // One of a file that says nothing, so it can be applied whatever was done before it.
    lacks: &[r#"
INSERT INTO plans (organization_id, actor_id, id, file, wanted, seen, changes, expires_at)
SELECT '{organization}', gen_random_uuid(), gen_random_uuid(), 'nothing.toml',
    '{"file": "nothing.toml", "allow_remove": false, "roles": [], "groups": [], "apps": [],
        "opened_apps": []}',
    '{}',
    '{"changes": [], "effects": [], "left": [], "takes_up": 0, "lets_go": [],
        "without_secret": [], "without_proxy_key": [], "needs_owner": false, "takes_away": false}',
    now() + interval '1 hour'
WHERE NOT EXISTS (SELECT FROM plans
    WHERE organization_id = '{organization}' AND file = 'nothing.toml')"#],
    ids: &[(
        "plan",
        "SELECT id FROM plans WHERE organization_id = '{organization}' AND file = 'nothing.toml'",
    )],
    entries: &[(
        "plan_applied",
        r#"{ "plan": "{id}", "file": "hallkeep.toml" }"#,
    )],
    ..Part::NONE
};

const PLANS: &str = "/api/v1/organizations/org-a/plans";

impl Api {
    /// A key of an owner, who may apply everything.
    async fn owner(&self) -> As {
        self.key(self.fixture.a.organization, Role::Owner).await.1
    }

    async fn plan(&self, file: &str, text: &str, more: Value, by: &As) -> Said {
        let mut body = json!({ "file": file, "text": text });
        let fields = body.as_object_mut().unwrap();
        fields.extend(more.as_object().cloned().unwrap_or_default());
        self.post(PLANS, body, by).await
    }

    async fn apply(&self, plan: &Value, by: &As) -> Said {
        let path = format!("{PLANS}/{}/apply", plan["id"].as_str().unwrap());
        self.post(&path, json!({}), by).await
    }

    /// Plans it and applies it.
    async fn have(&self, file: &str, text: &str, more: Value, by: &As) -> Value {
        let plan = self.plan(file, text, more, by).await.good();
        self.apply(&plan, by).await.good()
    }

    async fn exported(&self, by: &As) -> String {
        let said = self.get(&format!("{HERE}/export"), by).await.good();
        said["text"].as_str().unwrap().to_owned()
    }
}

/// All that a change can be told: each field of its body, and the route alone where it has none.
fn settings_of_the_api() -> BTreeSet<String> {
    let all = description::<Store>();
    let mut settings = BTreeSet::new();
    for route in table::<Store>() {
        if route.method == Method::GET || route.needs().is_none() {
            continue;
        }
        let place = &all["paths"][route.whole_path()][route.method.as_str().to_lowercase()];
        let schema = &place["requestBody"]["content"]["application/json"]["schema"];
        let mut names = Vec::new();
        if schema.is_object() {
            leaves(schema, &all, "", &mut names);
        }
        if names.is_empty() {
            settings.insert(route.id.to_owned());
        }
        settings.extend(names.iter().map(|name| format!("{}.{name}", route.id)));
    }
    settings
}

/// A setting that a later ticket adds to the API fails here until a file can have it.
#[test]
fn every_setting_of_the_api_is_in_a_file_or_left_out() {
    let is = settings_of_the_api();
    assert!(is.len() > 40, "{is:?}");
    let covered: BTreeSet<_> = COVERED.iter().map(|(name, _)| *name).collect();
    let left_out: BTreeSet<_> = LEFT_OUT.iter().map(|(name, _)| *name).collect();
    // A whole route, or a part of one, is left out with all that it takes.
    let known = |name: &str| {
        let mut wholes = name.match_indices('.').map(|(at, _)| &name[..at]);
        covered.contains(name)
            || left_out.contains(name)
            || wholes.any(|whole| left_out.contains(whole))
    };
    let missing: Vec<_> = is.iter().filter(|name| !known(name)).collect();
    assert!(
        missing.is_empty(),
        "The API can set {missing:?}, and a configuration file cannot.

An organization is set up with files, so give each of these a place in one:
  1. crates/config/src/shape.rs: the setting in SECTIONS, and its name here with that place in COVERED.
  2. crates/config/src/read.rs reads it and write.rs writes it; example.toml shows it.
  3. crates/core/src/plans.rs: a field in what is wanted and in Setup; plans/work_out.rs compares them.
  4. crates/store/src/plans.rs reads what is there and does the step, with the same function of Tx as
     the change by itself, so that both are judged alike.
  5. A new route that changes what a file sets: \"pointed\" in crates/api/src/plans.rs, for the warning.
  6. HALLKEEP_WRITE=1 cargo test -p hallkeep --test api schema_of_files
Or, when it is no setup to keep (a secret shown once, an answer to someone, a thing that ends by
itself), put it into LEFT_OUT in shape.rs with the reason, in a sentence that people can read."
    );
    let gone: Vec<_> = covered
        .iter()
        .chain(&left_out)
        .filter(|name| {
            let whole = format!("{name}.");
            !is.contains(**name) && !is.iter().any(|one| one.starts_with(&whole))
        })
        .collect();
    assert!(
        gone.is_empty(),
        "crates/config/src/shape.rs names {gone:?}, which the API does not have. Take them out there."
    );
}

/// `docs/configuration-files/schema.json` is what `hallkeep check --schema` prints. `HALLKEEP_WRITE=1`
/// writes it.
#[test]
fn schema_of_files_is_committed() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"));
    let file = file.join("../../docs/configuration-files/schema.json");
    let made = serde_json::to_string_pretty(&hallkeep_config::schema()).unwrap() + "\n";
    if std::env::var_os("HALLKEEP_WRITE").is_some() {
        std::fs::write(&file, &made).unwrap();
    }
    assert!(
        std::fs::read_to_string(&file).unwrap_or_default() == made,
        "docs/configuration-files/schema.json is old. Run HALLKEEP_WRITE=1 cargo test -p hallkeep --test api schema_of_files"
    );
}

/// Each change of something that a file sets says so, by whatever route.
#[tokio::test]
async fn whoever_changes_what_a_file_sets_is_told() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let ids = api.ids(a).await;
    let owner = api.owner().await;
    // A file says the names only of whom has one.
    let named = format!(
        "UPDATE memberships SET given_name = 'Ada' WHERE id = '{}'",
        a.admin.membership
    );
    api.fixture.database.run(named).await;
    // One that is open to customers is not removed.
    let closed = "DELETE FROM customer_logins";
    api.fixture.database.run(closed).await;
    let text = api.exported(&owner).await;
    let file = "f\u{fc}r \"alle\".toml";
    api.have(file, &text, json!({ "takes_over": "main" }), &owner)
        .await;

    let of_files: BTreeSet<_> = COVERED
        .iter()
        .map(|(name, _)| name.split('.').next().unwrap())
        .collect();
    let mut routes = table::<Store>();
    routes.retain(|route| of_files.contains(route.id));
    let order = [
        // Turned off by then, so that it can be.
        "change_outside_login",
        "remove_outside_login",
        "remove_access",
        "take_role",
        "remove_app_role",
        "remove_group_member",
        "remove_group",
        "end_front_check",
        "remove_app",
    ];
    routes.sort_by_key(|route| order.iter().position(|id| *id == route.id).map(|at| at + 1));
    for route in &routes {
        let mut asked = asked(route, &ids, "org-a");
        if route.id == "grant_access" {
            asked.body = Some(json!({ "app": "wiki", "group": "staff" }));
        }
        // An agent waits for a person there, also where it waits for nothing else.
        let by = match route.id {
            "let_people_sign_up" | "turn_off_outside_login" | "remove_outside_login" => {
                &api.console(a.admin.person).await
            }
            _ => &owner,
        };
        let said = api.ask(&route.method, &asked, by).await;
        // There is one already, and what was not done warns of nothing.
        if route.id == "add_front_check" {
            assert_eq!(said.problem(), "front_check_exists");
            continue;
        }
        assert!(
            matches!(said.status, 200 | 201),
            "{} {}",
            route.id,
            said.text
        );
        let told = said.header("hallkeep-warning");
        if ["add_group", "add_app", "add_outside_login"].contains(&route.id) {
            assert_eq!(told, "", "{}: no file sets what is new", route.id);
        } else {
            assert!(
                told.starts_with("The configuration file \"f\\u{fc}r ")
                    && told.contains("change it there as well"),
                "{} changes what a file sets and says {told:?}. See \"pointed\" in crates/api/src/plans.rs.",
                route.id
            );
        }
    }
}

/// Exported, taken away altogether and applied again, an organization is what it was. An app whose accounts are looked
/// after is connected in between.
#[tokio::test]
async fn an_organization_is_applied_again_as_it_was_exported() {
    let api = Api::start().await;
    api.ids(&api.fixture.a).await;
    let owner = api.owner().await;
    let first = api.exported(&owner).await;
    let again = json!({ "takes_over": "main" });
    let plan = api.plan("a.toml", &first, again, &owner).await.good();
    assert_eq!(plan["empty"], true, "{plan}");
    api.apply(&plan, &owner).await.good();

    // Nothing is left in it but the organization.
    let begins = first.split("[groups.").next().unwrap();
    let wiped = json!({ "allow_remove": true });
    let plan = api.plan("a.toml", begins, wiped, &owner).await.good();
    assert_eq!(plan["takes_away"], true);
    assert_eq!(plan["left"], json!([]));
    assert!(plan["changes"].as_array().unwrap().len() >= 2, "{plan}");
    api.apply(&plan, &owner).await.good();
    let empty = api.exported(&owner).await;
    assert!(
        !empty.contains("[groups.") && !empty.contains("[apps."),
        "{empty}"
    );

    let whole = api.plan("a.toml", &first, json!({}), &owner).await;
    assert_eq!(whole.json()["faults"][0]["code"], "app_not_provisioned");
    let (before, table) = first.split_once("\n[apps.wiki.provisioning]\n").unwrap();
    let after = table.find("\n[").map_or("", |at| &table[at..]);
    let without = format!("{before}{after}");
    api.have("a.toml", &without, json!({}), &owner).await;
    assert_eq!(api.exported(&owner).await, without);
    let connect = format!(
        "INSERT INTO provisioning (organization_id, app_id, address, token, ways, closing, puts_right)
        SELECT organization_id, id, 'https://app.example.com/scim', 'sealed', '{{}}',
            'deactivate', false FROM apps WHERE organization_id = '{}' AND name = 'wiki'",
        api.fixture.a.organization
    );
    api.fixture.database.run(connect).await;
    assert_eq!(api.exported(&owner).await, first);
    let plan = api.plan("a.toml", &first, json!({}), &owner).await.good();
    assert_eq!(plan["empty"], true, "{plan}");
}

/// The export says how an app uses SAML, all of it, and applied again with leave to remove as well it changes
/// nothing. Where the app is gone, the file makes it as it was.
#[tokio::test]
async fn an_app_with_saml_is_made_again_from_its_export() {
    let api = Api::start().await;
    let none = "DELETE FROM saml_connections; DELETE FROM saml_keys";
    api.fixture.database.run(none).await;
    let owner = api.owner().await;
    // An agent waits for somebody's word on an app that shares an id, and a person does not.
    let admin = api.console(api.fixture.a.admin.person).await;
    let saml = json!({
        "id": "https://notes.example.com",
        "addresses": [
            { "address": "https://notes.example.com/saml", "number": 4 },
            { "address": "https://notes.example.com/other" },
        ],
        "naming": { "from": "permanent_id", "within": "urn:notes" },
        "attributes": [{ "name": "mail \"x\"", "from": "address" }],
        "signed": "answer",
        "answers_anyway": true,
    });
    let new = json!({ "name": "notes", "title": "Notes", "needs_full_name": true, "saml": saml });
    api.post(APPS, new, &admin).await.good();
    let notes = format!("{APPS}/notes");
    // Any certificate will do, and there is one.
    let app = api.get(&notes, &owner).await.good();
    let pem = &app["saml_settings"]["certificates"][0]["pem"];
    let checks = json!({ "saml": { "certificates": [pem], "checks_requests": true } });
    api.patch(&notes, checks, &admin).await.good();
    let login = format!("{HERE}/saml");
    let stands = async || {
        let mut app = api.get(&notes, &owner).await.good();
        let file = app["set_by_file"].take();
        (app, api.get(&login, &owner).await.good(), file)
    };
    let (app, keys, _) = stands().await;

    let text = api.exported(&owner).await;
    // The second time the file has it already, so all that it does not name would go.
    for more in [
        json!({ "allow_remove": true, "takes_over": "main" }),
        json!({ "allow_remove": true }),
    ] {
        let plan = api.plan("a.toml", &text, more, &owner).await.good();
        assert_eq!(plan["empty"], true, "{plan}");
        assert_eq!(plan["takes_away"], false, "{plan}");
        api.apply(&plan, &owner).await.good();
        assert_eq!(stands().await, (app.clone(), keys.clone(), json!("a.toml")));
        assert_eq!(api.exported(&owner).await, text);
    }

    // It knows whom it knew before, so an agent waits for a word on this too.
    api.delete(&notes, &admin).await.good();
    api.fixture
        .database
        .run("DELETE FROM saml_apps_staying; DELETE FROM saml_keys")
        .await;
    let plan = api.plan("a.toml", &text, json!({}), &owner).await.good();
    assert_eq!(plan["changes"].as_array().unwrap().len(), 1, "{plan}");
    let done = api.apply(&plan, &admin).await.good();
    // It is told where to find what goes into the app's own settings, and has the key that signs.
    let codes = |plan: &Value| -> Vec<String> {
        let notes = plan["notes"].as_array().unwrap().iter();
        notes
            .map(|note| note["code"].as_str().unwrap().to_owned())
            .collect()
    };
    assert!(
        !codes(&plan).contains(&"saml_app_to_be_told".to_owned()),
        "{plan}"
    );
    assert!(
        codes(&done).contains(&"saml_app_to_be_told".to_owned()),
        "{done}"
    );
    assert!(
        codes(&done).contains(&"saml_answered_anyway".to_owned()),
        "{done}"
    );
    assert_eq!(done["new_apps"], json!([]));
    let (again, keys, _) = stands().await;
    assert_eq!(again["saml"], app["saml"]);
    assert_eq!(keys["keys"].as_array().unwrap().len(), 1);
    assert_eq!(
        again["saml_settings"]["certificates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(api.exported(&owner).await, text);
}

/// Refusal R40. Where an app is not connected the whole plan is refused, and says in which order it goes. From then on
/// the file says how its accounts are looked after, and an export of it asks for nothing.
#[tokio::test]
async fn how_accounts_are_looked_after_is_in_a_file_and_connecting_is_not() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let path = format!("{APPS}/wiki/provisioning");
    let is = async || api.get(&path, &owner).await.good();
    let before = is().await;
    let address = before["connection"]["address"].as_str().unwrap();
    let text = api.exported(&owner).await;
    assert!(text.contains("[apps.wiki.provisioning]\n"), "{text}");
    let all = || json!({ "allow_remove": true, "takes_over": "main" });
    let plan = api.plan("a.toml", &text, all(), &owner).await.good();
    assert_eq!(plan["empty"], true, "{plan}");

    let deletes = "[apps.wiki.provisioning]\nclosing = \"delete\"\n";
    let over = || json!({ "takes_over": "main" });
    let plan = api.plan("a.toml", deletes, over(), &owner).await.good();
    assert_eq!(plan["takes_away"], false);
    // Nobody has said yet whose the workspace is, and so none is deleted without a word.
    let says = note(&plan, "accounts_deleted").unwrap();
    let first = "Where nobody has said that an app's workspace is this organization's alone, somebody is asked about each account first.";
    assert!(says.contains(first), "{says}");
    let done = api.apply(&plan, &owner).await.good();
    assert!(note(&done, "accounts_deleted").is_some(), "{done}");
    let after = is().await;
    let mut becomes = before["connection"].clone();
    becomes["closing"] = json!("delete");
    assert_eq!(after["connection"], becomes);

    let moved = "[apps.wiki.provisioning]\naddress = \"https://other.example.com/scim\"\n";
    let said = api.plan("a.toml", moved, json!({}), &owner).await;
    let fault = said.json()["faults"][0].clone();
    assert_eq!(said.problem(), "file_wrong");
    assert_eq!(fault["code"], "value_wrong");
    assert_eq!(fault["line"], 2);
    assert!(fault["detail"].as_str().unwrap().contains(address));

    api.delete(&path, &owner).await.good();
    let said = api.plan("a.toml", deletes, json!({}), &owner).await;
    let fault = said.json()["faults"][0].clone();
    assert_eq!(said.problem(), "file_wrong");
    assert_eq!(fault["code"], "app_not_provisioned");
    assert_eq!(fault["field"], "apps.wiki.provisioning");
    let fix = fault["fix"].as_str().unwrap();
    let order = [
        "without [apps.wiki.provisioning]",
        "Then connect the app with",
        "apps/wiki/provisioning\"",
        "Then plan and apply",
    ];
    let places = order.map(|part| fix.find(part).unwrap_or_else(|| panic!("{part} in {fix}")));
    assert!(places.is_sorted(), "{fix}");
    assert!(!api.exported(&owner).await.contains(".provisioning]"));
}

/// What only the server can find wrong is told where it stands in the file, all of it at once, and nothing of
/// what stands there is said.
#[tokio::test]
async fn what_is_wrong_with_saml_in_a_file_is_told_with_its_line() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let pem =
        "\"\"\"\n-----BEGIN CERTIFICATE-----\nbm90aGluZw==\n-----END CERTIFICATE-----\n\"\"\"";
    let text = format!(
        "[apps.notes.saml]\nid = \"https://notes.example.com\"\naddresses = [{{ address = \"https://notes.example.com/saml\" }}]\ncertificates = [{pem}]\n"
    );
    let said = api.plan("a.toml", &text, json!({}), &owner).await;
    assert_eq!(said.problem(), "file_wrong");
    let told = |said: &Said| -> Vec<(String, u64)> {
        let faults = said.json()["faults"].as_array().unwrap().clone();
        let one = |fault: &Value| {
            let at = fault["field"].as_str().unwrap().to_owned();
            (at, fault["line"].as_u64().unwrap())
        };
        faults.iter().map(one).collect()
    };
    assert_eq!(
        told(&said),
        [("apps.notes.saml.certificates[0]".to_owned(), 4)]
    );
    assert!(!said.json().to_string().contains("bm90"));

    let text = "[apps.notes.saml]\nid = \"not an id\"\naddresses = [{ address = \"http://notes.example.com/saml#a\" }]\nnaming = { within = \"a b\" }\nattributes = [{ name = \"\", from = \"name\" }]\n";
    let said = api.plan("a.toml", text, json!({}), &owner).await;
    assert_eq!(said.problem(), "file_wrong");
    let at = |name: &str, line| (format!("apps.notes.saml.{name}"), line);
    assert_eq!(
        told(&said),
        [
            at("id", 2),
            at("addresses", 3),
            at("naming", 4),
            at("attributes", 5)
        ],
        "{}",
        said.json()
    );
}

/// Refusal R44, as a person reads it who plans: what a change means for whom, before and after, with what to
/// write into the file.
#[tokio::test]
async fn what_a_plan_does_to_who_is_who_is_said_in_the_words_of_a_file() {
    let api = Api::start().await;
    // A person, who needs nobody else to allow it.
    let admin = api.console(api.fixture.a.admin.person).await;
    let saml = |name: &str, more: &str| {
        format!(
            "[apps.{name}]\naccess = [\"staff\"]\n[apps.{name}.saml]\nid = \"https://notes.example.com\"\naddresses = [{{ address = \"https://{name}.example.com/saml\" }}]\n{more}"
        )
    };
    api.have("a.toml", &saml("notes", ""), json!({}), &admin)
        .await;
    let both = saml("notes", "") + &saml("second", "");
    let plan = api.plan("a.toml", &both, json!({}), &admin).await.good();
    let note = |plan: &Value, code: &str| {
        let notes = plan["notes"].as_array().unwrap().clone();
        let note = notes.into_iter().find(|note| note["code"] == code);
        note.unwrap_or_else(|| panic!("no {code}: {plan}"))
    };
    let shared = note(&plan, "saml_id_shared");
    let detail = shared["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("About the app \"second\" (second): This id is also that of \"notes\"."),
        "{detail}"
    );
    let fix = shared["fix"].as_str().unwrap();
    assert!(
        fix.contains("another_account = true under [apps.second.saml]"),
        "{fix}"
    );
    // Said in the file it is no longer so, and is in the plan as something that it does.
    let apart = saml("notes", "") + &saml("second", "another_account = true\n");
    let plan = api.plan("a.toml", &apart, json!({}), &admin).await.good();
    assert!(
        !plan["notes"].to_string().contains("saml_id_shared"),
        "{plan}"
    );
    assert!(
        plan["changes"][0]["settings"]
            .to_string()
            .contains("saml.another_account")
    );
    // Done without that, the file is no longer where it can be said.
    let plan = api.plan("a.toml", &both, json!({}), &admin).await.good();
    let done = api.apply(&plan, &admin).await.good();
    let fix = note(&done, "saml_id_shared")["fix"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(fix.contains("\"another_account\": true"), "{fix}");
}

/// Refusal R44. Whichever of two new apps says that they are two accounts, the plan says so of both, and so does an
/// export, from which both are made again as they were.
#[tokio::test]
async fn two_accounts_with_one_id_are_made_again_from_an_export() {
    let api = Api::start().await;
    let admin = api.console(api.fixture.a.admin.person).await;
    let saml = |name: &str, more: &str| {
        format!(
            "[apps.{name}.saml]\nid = \"https://notes.example.com\"\naddresses = [{{ address = \"https://{name}.example.com/saml\" }}]\n{more}"
        )
    };
    let new = saml("archive", "another_account = true\n") + &saml("notes", "");
    let plan = api.plan("a.toml", &new, json!({}), &admin).await.good();
    let done = api.apply(&plan, &admin).await.good();
    for plan in [plan, done] {
        assert!(
            !plan["notes"].to_string().contains("saml_id_shared"),
            "{plan}"
        );
    }
    let text = api.exported(&admin).await;
    let of = |name: &str| {
        let (_, app) = text.split_once(&format!("[apps.{name}.saml]")).unwrap();
        app.split_once("\n[").map_or(app, |(app, _)| app).to_owned()
    };
    let (says, is_said) = (
        "# said again: another_account = true",
        "# Another app with its id was said to be",
    );
    assert!(
        of("archive").contains(says) && !of("archive").contains(is_said),
        "{text}"
    );
    assert!(
        of("notes").contains(is_said) && !of("notes").contains(says),
        "{text}"
    );
    // Said again as it stands there, both are made as they were.
    api.delete(&format!("{APPS}/notes"), &admin).await.good();
    api.delete(&format!("{APPS}/archive"), &admin).await.good();
    api.fixture
        .database
        .run("DELETE FROM saml_app_ids WHERE entity_id = 'https://notes.example.com'")
        .await;
    let again = text.replace(says, "another_account = true");
    let plan = api
        .plan("a.toml", &again, json!({ "takes_over": "main" }), &admin)
        .await
        .good();
    assert!(
        !plan["notes"].to_string().contains("saml_id_shared"),
        "{plan}"
    );
    api.apply(&plan, &admin).await.good();
    assert_eq!(api.exported(&admin).await, text);
    let pairs = "SELECT count(*)::text FROM saml_other_accounts o JOIN apps a ON a.id = o.app_id
        JOIN apps b ON b.id = o.other_app_id WHERE a.name = 'archive' AND b.name = 'notes'";
    assert_eq!(api.fixture.database.value(pairs).await, "1");
}

/// Refusal R27, and what is left of a plan for whoever asks for it in vain.
#[tokio::test]
async fn a_plan_is_applied_once_as_it_was_planned_and_only_where_it_was_made() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let text = "[groups.night]\ntitle = \"Night\"\nmembers = []\n";
    let one = api.plan("a.toml", text, json!({}), &owner).await.good();
    let other = api.plan("b.toml", text, json!({}), &owner).await.good();
    assert_eq!(one["changes"][0]["does"], "add");
    assert_eq!(one["changes"][0]["at"], "groups.night");
    assert_eq!(one["needs_role"], "admin");
    assert_eq!(one["applied_at"], Value::Null);

    // Of organization A, and asked for by B: as one that never was.
    let b = api.key(api.fixture.b.organization, Role::Owner).await.1;
    let id = one["id"].as_str().unwrap();
    for made_up in [id, "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e"] {
        for of in ["org-b", &api.fixture.b.organization.to_string()] {
            let path = format!("/api/v1/organizations/{of}/plans/{made_up}");
            assert_eq!(api.get(&path, &b).await.problem(), "plan_not_found");
            let path = format!("{path}/apply");
            let said = api.post(&path, json!({}), &b).await;
            assert_eq!(said.problem(), "plan_not_found");
        }
    }
    // Whoever may only read plans it and applies nothing.
    let auditor = api.key(api.fixture.a.organization, Role::Auditor).await.1;
    let own = api.plan("a.toml", text, json!({}), &auditor).await.good();
    assert_eq!(own["changes"], one["changes"]);
    assert_eq!(api.apply(&own, &auditor).await.problem(), "not_permitted");
    assert!(!without_tokens(&api.exported(&owner).await).contains("night"));

    let done = api.apply(&one, &owner).await.good();
    assert_eq!(done["changes"], one["changes"]);
    assert!(done["applied_at"].is_string());
    assert_eq!(api.apply(&one, &owner).await.problem(), "plan_applied");
    let said = api.apply(&other, &owner).await;
    assert_eq!(said.problem(), "plan_outdated");
    assert!(said.text.contains("groups.night"), "{}", said.text);
    let shown = api.get(&format!("{PLANS}/{id}"), &auditor).await.good();
    assert_eq!(shown["applied_at"], done["applied_at"]);
}

/// All that is wrong with a file is said at once, each with its line and what to write.
#[tokio::test]
async fn each_fault_of_a_file_has_its_line_and_what_to_write() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let faults = async |text: &str, more: Value| {
        let said = api.plan("a.toml", text, more, &owner).await;
        assert_eq!((said.status, said.problem().as_str()), (422, "file_wrong"));
        let said = said.json();
        let faults = said["faults"].as_array().unwrap().iter().map(|one| {
            assert!(!one["fix"].as_str().unwrap().is_empty(), "{one}");
            (
                one["code"].as_str().unwrap().to_owned(),
                one["line"].as_u64().unwrap_or_default(),
                one["column"].as_u64().unwrap_or_default(),
            )
        });
        faults.collect::<Vec<_>>()
    };
    let at = |code: &str, line, column| (code.to_owned(), line, column);
    let text = "[apps.wiki]\ntitel = \"W\"\nenabled = 1\n[groups.staff]\nmembers = [\"nobody@example.com\"]";
    // What the text alone shows comes first, then what only the organization tells.
    assert_eq!(
        faults(text, json!({})).await,
        [at("setting_unknown", 2, 1), at("value_wrong", 3, 11)]
    );
    let text = "[groups.staff]\nmembers = [\"nobody@example.com\"]\n[apps.new]\naccess = [\"stuff\"]\nredirect_addresses = [\"https://new.example.com/\"]";
    assert_eq!(
        faults(text, json!({})).await,
        [at("person_not_found", 2, 12), at("group_not_found", 4, 11)]
    );
    assert_eq!(faults("[apps", json!({})).await[0].0, "file_not_toml");
    let other = "[organization]\nname = \"org-b\"";
    assert_eq!(
        faults(other, json!({})).await,
        [at("other_organization", 2, 8)]
    );

    // A secret is sent for the setting that refers to it, whole, and never told again.
    let text = "[apps.wiki]\nsecret = { variable = \"WIKI_SECRET\" }";
    assert_eq!(
        faults(text, json!({})).await,
        [at("secret_not_sent", 2, 10)]
    );
    let half = json!({ "secrets": { "apps.wiki.secret": "hk_app_half", "apps.b": "x" } });
    let said = api.plan("a.toml", text, half, &owner).await;
    assert_eq!(said.problem(), "file_wrong");
    assert!(!said.text.contains("hk_app_half"), "{}", said.text);
    let codes = said.json();
    assert_eq!(codes["faults"][0]["code"], "value_wrong");
    assert_eq!(codes["faults"][1]["code"], "field_unknown");
}

/// Refusal R19: an admin gives an address that a file names to somebody of their own, and the file is
/// applied by an owner, or by nobody who looks.
#[tokio::test]
async fn an_admin_makes_no_owner_by_an_address_in_a_file() {
    let api = Api::start().await;
    let over = || json!({ "takes_over": "main" });
    let (owner, admin) = (api.owner().await, api.admin(&api.fixture.a).await);
    let theirs = api.fixture.a.member.membership;
    let change = json!({ "address": "kim@example.com" });
    let person = format!("{HERE}/people/{theirs}");
    api.patch(&person, change, &admin).await.good();

    let has = "[roles]\nowner = [";
    let exported = api.exported(&owner).await;
    assert!(!exported.contains("\"kim@example.com\"]\nadmin"));
    let with = |who: &str| exported.replace(has, &format!("{has}\"{who}\", "));
    let file = with("kim@example.com");
    assert_ne!(file, exported);
    let said = api.plan("a.toml", &file, over(), &owner).await;
    assert_eq!(said.problem(), "file_wrong");
    let faults = said.json()["faults"].clone();
    assert_eq!(faults.as_array().unwrap().len(), 1, "{faults}");
    assert_eq!(faults[0]["code"], "owner_by_address");
    assert_eq!(faults[0]["field"], "roles.owner");
    let fix = faults[0]["fix"].as_str().unwrap();
    assert!(fix.contains(&theirs.to_string()), "{fix}");

    // An owner who means them says so, and then the address will do: an admin cannot change it.
    let by_id = with(&theirs.to_string());
    api.have("a.toml", &by_id, over(), &owner).await;
    let plan = api.plan("a.toml", &file, over(), &owner).await.good();
    assert_eq!(plan["empty"], true, "{plan}");
    let change = json!({ "address": "lee@example.com" });
    let said = api.patch(&person, change, &admin).await;
    assert_eq!(said.problem(), "role_above_own");
}

/// Refusal R19: whoever comes back begins with nothing, also when a file still names them as an owner. An
/// admin alone can bring them back.
#[tokio::test]
async fn whoever_came_back_is_made_no_owner_by_a_file() {
    let api = Api::start().await;
    let over = || json!({ "takes_over": "main" });
    let (owner, admin) = (api.owner().await, api.admin(&api.fixture.a).await);
    let (a, bo) = (&api.fixture.a, &api.fixture.a.member);
    // Or Bo would be the last who can sign in.
    api.make_owner(a, &a.admin.membership).await;
    let has = "[roles]\nowner = [";
    let file = api.exported(&owner).await;
    let file = file.replace(has, &format!("{has}\"{}\", ", bo.membership));
    let person = format!("{HERE}/people/{}", bo.membership);
    let owns = async || {
        let shown = api.get(&person, &owner).await.good();
        shown["roles"].to_string().contains("owner")
    };
    let earlier = api.plan("a.toml", &file, over(), &owner).await.good();
    api.have("a.toml", &file, over(), &owner).await;
    assert!(owns().await);

    // An owner lets them go, and an admin invites them again, as a member.
    api.delete(&person, &owner).await.good();
    let invite = json!({ "address": "member@example.com", "hand_me_the_link": true });
    let invitations = format!("{HERE}/invitations");
    let invited = api.post(&invitations, invite, &admin).await.good();
    let link = invited["link"].as_str().unwrap().to_owned();
    let link = link.rsplit('/').next().unwrap();
    let link = RandomToken::presented(TokenKind::Invitation, link).unwrap();
    let link = *link.hash().as_bytes();
    let (store, now) = (&api.fixture.store, OffsetDateTime::now_utc());
    let session = store.start_session(bo.person, SignedInBy::Passkey, [9; 32], now);
    let session = session.await.unwrap().unwrap();
    let by = hallkeep_core::decide_fully_signed_in(store, bo.person, session, now).await;
    let by = by.unwrap().unwrap();
    // They keep all that they sign in with.
    let invited = store.invited(link, now).await.unwrap().unwrap();
    let invited_as = store.invited_as(&invited, bo.person, Some(&by)).await;
    let hallkeep_core::InvitedAs::CanJoin(joins) = invited_as.unwrap() else {
        panic!("they belong there");
    };
    let all: std::collections::BTreeSet<_> = joins.opens.iter().map(|one| one.key()).collect();
    let keeps = hallkeep_core::Keeps {
        shown: all.clone(),
        mine: all,
    };
    let none = hallkeep_core::NameParts::default();
    let joined = store.join(link, &by, &keeps, None, &none, now).await;
    assert_eq!(joined, Ok(hallkeep_core::Accepted::Joined));
    // Whoever gives the role by hand sees that it was the admin who wrote name and address.
    let shown = api.get(&person, &owner).await.good();
    let wrote = &shown["changed"]["by"];
    assert_eq!(
        (&wrote["kind"], &wrote["name"]),
        (&json!("agent"), &json!("test-admin"))
    );

    let said = api.plan("a.toml", &file, json!({}), &owner).await;
    assert_eq!(said.problem(), "file_wrong");
    let faults = said.json()["faults"].clone();
    assert_eq!(faults[0]["code"], "owner_came_back", "{faults}");
    let by_hand = format!("people/{}/roles", bo.membership);
    assert!(faults[0]["fix"].as_str().unwrap().contains(&by_hand));
    assert_ne!(api.apply(&earlier, &owner).await.status, 200);
    assert!(!owns().await);

    // Once an owner has said it by hand, the file fits again.
    api.post(
        &format!("{HERE}/{by_hand}"),
        json!({ "role": "owner" }),
        &owner,
    )
    .await
    .good();
    api.plan("a.toml", &file, json!({}), &owner).await.good();
}

/// What no file sets is not lost in silence: an exported file names it, with the mail server when there
/// is one, and nothing of that server.
#[tokio::test]
async fn an_exported_file_says_what_is_not_in_it() {
    let api = Api::start().await;
    let over = || json!({ "takes_over": "main" });
    let owner = api.owner().await;
    let mail = format!("{HERE}/mail");
    let server = json!({ "host": "smtp.example.com", "port": 465, "sender": "login@example.com",
        "login": "hallkeep", "password": "correct-horse-battery" });
    api.patch(&mail, server, &owner).await.good();
    let text = api.exported(&owner).await;
    for part in [
        "people and their invitations",
        "agents and keys",
        "offers",
        "the secrets of outside logins",
        "\"hallkeep outside-login set\"",
        "\"hallkeep mail show\"",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(!text.contains("smtp.example.com") && !text.contains("correct-horse"));
    api.delete(&mail, &owner).await.good();
    let without = api.exported(&owner).await;
    assert!(!without.contains("mail show") && without.contains("the mail server"));
    let plan = api.plan("a.toml", &text, over(), &owner).await.good();
    assert_eq!(plan["empty"], true, "no plan brings it back: {plan}");
}

/// Two files each set their part, and no file sets what another does.
#[tokio::test]
async fn two_files_set_their_own_parts_and_never_the_same_thing() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let people = "[groups.night]\ntitle = \"Night\"\n";
    let apps = "[apps.lamp]\ntitle = \"Lamp\"\nredirect_addresses = [\"https://lamp.example.com/back\"]\naccess = [\"night\"]\n";
    api.have("people.toml", people, json!({}), &owner).await;
    api.have("apps.toml", apps, json!({}), &owner).await;
    let both = format!("{apps}{people}");
    let said = api.plan("apps.toml", &both, json!({}), &owner).await;
    assert_eq!(said.problem(), "file_wrong");
    let fault = &said.json()["faults"][0];
    assert_eq!(fault["code"], "set_by_another_file");
    assert!(fault["detail"].as_str().unwrap().contains("people.toml"));
    // Emptied with leave to remove, a file removes its own and nothing of the other.
    let gone = json!({ "allow_remove": true });
    let plan = api.plan("apps.toml", "", gone, &owner).await.good();
    let at: Vec<_> = plan["changes"].as_array().unwrap().iter().collect();
    assert!(at.iter().all(|one| one["at"] == "apps.lamp"), "{plan}");
    api.apply(&plan, &owner).await.good();
    let left = api.exported(&owner).await;
    assert!(left.contains("[groups.night]") && !left.contains("[apps.lamp]"));
}

/// Refusal: a change for once takes nothing up. The next plan of the organization's own file says what it
/// said before, and what somebody changes by hand later stays.
#[tokio::test]
async fn a_change_for_once_is_no_files_and_changes_nothing_of_one() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let real = "[groups.night]\ntitle = \"Night\"\n";
    api.have("hallkeep.toml", real, json!({}), &owner).await;
    let next = async || {
        let mut plan = api
            .plan("hallkeep.toml", real, json!({}), &owner)
            .await
            .good();
        for other in ["id", "created_at", "expires_at"] {
            plan[other].take();
        }
        plan
    };
    let before = next().await;
    let once = async |text: &str| {
        let body = json!({ "once": true, "text": text });
        api.post(PLANS, body, &owner).await
    };

    let address = "member@example.com";
    let day = format!("[groups.day]\ntitle = \"Day\"\nmembers = [\"{address}\"]\n");
    let plan = once(&format!("{day}[roles]\nauditor = [\"{address}\"]\n"))
        .await
        .good();
    assert_eq!(plan["file"], Value::Null);
    assert_eq!(note(&plan, "file_takes_up"), None, "{plan}");
    let applied = api.apply(&plan, &owner).await.good();
    assert_eq!(applied["file"], Value::Null);
    let marks = "SELECT string_agg(kind || ' ' || file, ',') FROM managed";
    let marks = api.fixture.database.value(marks).await;
    assert!(
        !marks.contains("once") && !marks.contains("role_"),
        "{marks}"
    );
    assert_eq!(next().await, before);

    // By hand, with no warning of a file, and nothing changes it back.
    let to = json!({ "title": "Daytime" });
    let path = format!("{HERE}/groups/day");
    let said = api.patch(&path, to, &owner).await;
    assert_eq!(said.header("hallkeep-warning"), "");
    said.good();
    assert_eq!(next().await, before);
    assert!(api.exported(&owner).await.contains("Daytime"));

    let said = once("[groups.night]\ntitle = \"Nights\"\n").await;
    assert_eq!(said.problem(), "file_wrong");
    let fault = &said.json()["faults"][0];
    assert_eq!(fault["code"], "set_by_another_file");
    assert!(fault["detail"].as_str().unwrap().contains("hallkeep.toml"));
    for more in [
        json!({ "file": "hallkeep.toml" }),
        json!({ "let_go": true }),
        json!({ "takes_over": "hallkeep.toml" }),
    ] {
        let mut body = json!({ "once": true, "text": "" });
        let fields = body.as_object_mut().unwrap();
        fields.extend(more.as_object().cloned().unwrap());
        let said = api.post(PLANS, body, &owner).await;
        assert_eq!(said.status, 422, "{more}: {}", said.text);
    }
    assert_eq!(
        api.post(PLANS, json!({ "text": "" }), &owner).await.status,
        422
    );
}

/// A secret goes from whoever has it to its hash and nowhere else, whether or not it is taken.
#[tokio::test]
async fn a_secret_of_a_file_is_kept_nowhere() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let secret = RandomToken::new(TokenKind::AppSecret).unwrap();
    let hash = *secret.hash().as_bytes();
    let secret = secret.expose();
    let text = "[apps.lamp]\nredirect_addresses = [\"https://lamp.example.com/back\"]\nsecret = { variable = \"LAMP_SECRET\" }\n";
    let more = json!({ "secrets": { "apps.lamp.secret": secret } });
    let plan = api.plan("a.toml", text, more.clone(), &owner).await;
    let mut said = plan.text.clone();
    let plan = plan.good();
    let applied = api.apply(&plan, &owner).await;
    said.push_str(&applied.text);
    applied.good();
    // In the wrong place it is not repeated either.
    let within = format!("[apps.lamp]\nsecret = \"{secret}\"\n");
    let wrong = api.plan("a.toml", &within, json!({}), &owner).await;
    assert_eq!(wrong.json()["faults"][0]["code"], "secret_in_file");
    said.push_str(&wrong.text);
    let sent = json!({ "secrets": { "apps.lamp.secret": secret }, "allow_remove": 1 });
    let wrong = api.plan("a.toml", text, sent, &owner).await;
    wrong.problem();
    said.push_str(&wrong.text);
    said.push_str(&api.exported(&owner).await);
    said.push_str(
        &api.get(&format!("{HERE}/audit-log?limit=200"), &owner)
            .await
            .text,
    );
    let kept = "SELECT string_agg(row_to_json(p)::text, '') FROM plans p";
    said.push_str(&api.fixture.database.value(kept).await);
    let log = "SELECT string_agg(row_to_json(l)::text, '') FROM audit_log l";
    said.push_str(&api.fixture.database.value(log).await);
    assert!(!said.contains(secret));
    // Not the hash either, once the plan was applied, and what an app shows is what was sent.
    let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    assert!(!said.contains(&hex));
    let same = api.plan("a.toml", text, more, &owner).await.good();
    assert_eq!(same["empty"], true, "{same}");
    let new = RandomToken::new(TokenKind::AppSecret).unwrap();
    // It never was at the login server that people here came from.
    let more = json!({ "secrets": { "apps.lamp.secret": new.expose() }, "without_ids": true });
    let plan = api.plan("a.toml", text, more, &owner).await.good();
    assert_eq!(plan["changes"][0]["kind"], "app_secret");
    assert_eq!(plan["changes"][0]["settings"], json!([]));
    assert_eq!(plan["takes_away"], true);
}

/// Whoever may only read can send any file, and as many as they like. Everyone else is let in and
/// answered meanwhile, and each file is answered in words.
#[tokio::test]
async fn files_that_take_long_keep_nobody_from_signing_in() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let hosts: String = (0..6_000)
        .map(|app| format!("[apps.a{app}.front_check]\nhost = \"a{app}.a.example\"\n"))
        .collect();
    let names: String = (0..100_000).map(|name| format!("\"g{name}\",")).collect();
    let names = format!("[apps.wiki]\naccess = [{names}]");
    let mut plans = JoinSet::new();
    for (organization, place) in [(a.organization, "org-a"), (b.organization, "org-b")] {
        let auditor = api.key(organization, Role::Auditor).await.1;
        for text in [&hosts, &names].into_iter().cycle().take(8) {
            let http = api.http.clone();
            let As::Key(key) = auditor.clone() else {
                panic!("it is a key");
            };
            let url = format!("{}/api/v1/organizations/{place}/plans", api.base);
            let body = json!({ "file": "a.toml", "text": text });
            plans.spawn(async move {
                let said = http.post(url).bearer_auth(key).json(&body).send().await;
                said.unwrap().json::<Value>().await.unwrap()
            });
        }
    }
    let (_, admin) = api.key(b.organization, Role::Admin).await;
    let mut codes = BTreeSet::new();
    let mut signed_in = 0_u32;
    while !plans.is_empty() {
        let mut hash = [0; 32];
        hash[..4].copy_from_slice(&signed_in.to_be_bytes());
        let person = b.member.person;
        let store = &api.fixture.store;
        let session =
            store.start_session(person, SignedInBy::Passkey, hash, OffsetDateTime::now_utc());
        assert!(session.await.unwrap().is_ok());
        // One caller may ask only so often, whatever goes on.
        if signed_in < 50 {
            assert_eq!(api.get("/api/v1/me", &admin).await.status, 200);
        }
        signed_in += 1;
        while let Some(done) = plans.try_join_next() {
            codes.insert(
                done.unwrap()["code"]
                    .as_str()
                    .unwrap_or("planned")
                    .to_owned(),
            );
        }
    }
    assert!(signed_in > 1, "{codes:?}");
    // On a slow machine the time of some is over before they are done.
    let told = ["planned", "file_wrong", "plan_too_large", "plans_busy"];
    assert!(
        codes.iter().all(|code| told.contains(&&**code)),
        "{codes:?}"
    );
    assert!(codes.contains("file_wrong"), "{codes:?}");
}

/// Whoever has one of the few places for files waits there for the store too, and never the other way
/// round. So with all places taken by some who get no answer from the database, everything else goes on,
/// in their own organization too, and they are told in the end.
#[tokio::test]
async fn files_that_wait_for_the_database_hold_up_nothing_else() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let (admin, auditor) = (
        api.admin(a).await,
        api.key(a.organization, Role::Auditor).await.1,
    );
    let title = "[groups.staff]\ntitle = \"New\"";
    let plan = api.plan("a.toml", title, json!({}), &admin).await.good();
    let apply = format!("{HERE}/plans/{}/apply", plan["id"].as_str().unwrap());
    let (stolen, _) = api.key(a.organization, Role::Admin).await;
    // Only what is about files asks this one.
    let database = &api.fixture.database;
    let hold = "DO $$ BEGIN
            LOCK TABLE plans IN ACCESS EXCLUSIVE MODE;
            FOR round IN 1..6000 LOOP
                EXIT WHEN EXISTS (SELECT FROM pg_class WHERE relname = 'let_go');
                PERFORM pg_sleep(0.01);
            END LOOP;
        END $$";
    let until_wait = async |event: &str, count: &str| {
        let waiting = format!(
            "SELECT count(*) FROM pg_stat_activity
            WHERE datname = current_database() AND '{event}' IN (wait_event, wait_event_type)"
        );
        until("they wait", async || {
            database.value(waiting.as_str()).await == count
        })
        .await;
    };

    let done = std::cell::Cell::new(false);
    let file = |place: &str| (Method::POST, format!("/api/v1/organizations/{place}/plans"));
    let never_stops = async |(method, path): (Method, String), by: As| {
        until_wait("PgSleep", "1").await;
        let mut told = BTreeSet::new();
        while !done.get() {
            let body = json!({ "file": "a.toml", "text": title });
            let asked = api.request(&method, &path, &by);
            let asked = if path.ends_with("/plans") {
                asked.json(&body)
            } else {
                asked
            };
            let said = api.send(asked).await;
            told.insert((
                said.status,
                said.json()["code"].as_str().unwrap_or("").to_owned(),
            ));
        }
        told
    };
    let others = async {
        // One file of each organization, and the plan that is applied.
        until_wait("Lock", "3").await;
        for round in 0..3 {
            api.get(&format!("{HERE}/groups"), &admin).await.good();
            let title = json!({ "title": format!("Round {round}") });
            api.patch(&format!("{HERE}/groups/staff"), title, &admin)
                .await
                .good();
        }
        let ended = api.delete(&format!("{HERE}/keys/{stolen}"), &admin).await;
        assert!(ended.status < 300, "{}", ended.text);
        let session = api.console(b.member.person).await;
        assert_eq!(api.get("/api/v1/me", &session).await.status, 200);
        done.set(true);
        database.run("CREATE TABLE public.let_go ()").await;
    };
    let keys = [
        api.key(b.organization, Role::Admin).await.1,
        api.key(b.organization, Role::Auditor).await.1,
    ];
    let [one, two] = keys;
    let (in_a, in_b, more, applied, (), ()) = tokio::join!(
        never_stops(file("org-a"), auditor),
        never_stops(file("org-b"), one),
        never_stops(file("org-b"), two),
        never_stops((Method::POST, apply), api.admin(a).await),
        others,
        database.run(hold)
    );
    assert!(
        applied.contains(&(503, "database_busy".to_owned())),
        "{applied:?}"
    );
    for told in [in_a, in_b, more, applied] {
        // A question that takes longer than a second counts as one for too much.
        let known = [
            "",
            "plans_busy",
            "database_busy",
            "took_too_long",
            "plan_outdated",
            "plan_too_large",
        ];
        assert!(
            told.iter().all(|(_, code)| known.contains(&&**code)),
            "{told:?}"
        );
    }
}

fn codes(plan: &Value) -> Vec<&str> {
    let notes = plan["notes"].as_array().unwrap().iter();
    notes.map(|note| note["code"].as_str().unwrap()).collect()
}

fn note(plan: &Value, code: &str) -> Option<String> {
    let mut notes = plan["notes"].as_array().unwrap().iter();
    let note = notes.find(|note| note["code"] == code)?;
    Some(format!("{} {}", note["detail"], note["fix"]).replace('\\', ""))
}

/// What the help of a change warns of, a plan with that change says as well.
#[tokio::test]
async fn what_comes_with_a_change_is_said_beforehand() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let was = r#"
[organization]
audit_kept_days = 400
[groups.night]
title = "Night"
[apps.lamp]
title = "Lamp"
redirect_addresses = ["https://lamp.example.com/a", "https://lamp.example.com/b"]
offline_access = true
tell_sign_out_address = "https://lamp.example.com/out"
access = ["night"]
[apps.lamp.roles]
reader = "Reader"
[apps.lamp.front_check]
host = "lamp.example.com"
proxy_networks = ["10.0.0.0/8"]
"#;
    let becomes = r#"
[organization]
audit_kept_days = 90
[groups.late]
renamed_from = "night"
title = "Night"
[apps.light]
renamed_from = "lamp"
title = "Lamp"
redirect_addresses = ["https://lamp.example.com/a"]
pkce_required = false
offline_access = false
outlasts_sign_out = true
tell_sign_out_address = ""
access = ["late"]
[apps.light.roles]
viewer = { title = "Reader", renamed_from = "reader" }
[apps.light.front_check]
host = "light.example.com"
proxy_networks = ["10.1.0.0/16"]
refuse_sent_headers = false
"#;
    let warned = [
        ("group_renamed", "night becomes late"),
        ("app_renamed", "lamp becomes light"),
        ("app_role_renamed", "reader becomes viewer in \"Lamp\""),
        (
            "redirect_address_goes",
            "\"https://lamp.example.com/b\" from \"Lamp\" (light)",
        ),
        ("pkce_not_required", "\"Lamp\" (light)"),
        ("refresh_tokens_stop", "\"Lamp\" (light)"),
        ("sign_out_not_told", "\"Lamp\" (light)"),
        ("front_check_host_changed", "\"Lamp\" (light)"),
        ("proxy_networks_changed", "\"10.1.0.0/16\""),
        ("sent_headers_taken", "\"Lamp\" (light)"),
    ];
    let first = api.have("a.toml", was, json!({}), &owner).await;
    for (code, _) in warned.iter().chain(&[("log_shortened", "")]) {
        assert!(!codes(&first).contains(code), "{code}: {first}");
    }
    let without = api.plan("a.toml", becomes, json!({}), &owner).await.good();
    let days = json!([{ "field": "audit_kept_days", "from": "400", "to": "90" }]);
    let left = without["left"].as_array().unwrap();
    assert!(left.iter().any(|one| one["settings"] == days), "{without}");
    assert!(!codes(&without).contains(&"log_shortened"));

    let more = json!({ "allow_remove": true });
    let plan = api.plan("a.toml", becomes, more, &owner).await.good();
    assert_eq!(plan["takes_away"], true);
    assert_eq!(plan["needs_role"], "owner");
    // Without refresh tokens nothing outlasts it.
    assert!(!codes(&plan).contains(&"sign_out_outlasted"), "{plan}");
    let notes = plan["notes"].as_array().unwrap();
    for (code, part) in warned
        .iter()
        .chain(&[("log_shortened", "older than 90 days")])
    {
        let note = notes.iter().find(|note| note["code"] == *code);
        let detail = note.map(|note| note["detail"].as_str().unwrap());
        assert!(
            detail.is_some_and(|detail| detail.contains(part)),
            "{code}: {detail:?}"
        );
    }
    assert!(!plan.to_string().contains("{organization}"), "{plan}");
    let applied = api.apply(&plan, &owner).await.good();
    assert_eq!(applied["changes"], plan["changes"]);
    let days = api.get(HERE, &owner).await.good();
    assert_eq!(days["audit_kept_days"], 90, "{days}");
}

/// Which sign-ins outlast signing out is said as it is: those from then on, and when that ends, those from
/// before keep it.
#[tokio::test]
async fn what_outlasts_signing_out_is_said_for_whom_it_counts() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let lamp = |outlasts: bool| {
        format!(
            "[apps.lamp]\ntitle = \"Lamp\"\nredirect_addresses = [\"https://a.example.com/\"]
            offline_access = true\noutlasts_sign_out = {outlasts}"
        )
    };
    let first = api.have("a.toml", &lamp(false), json!({}), &owner).await;
    assert!(
        !codes(&first)
            .iter()
            .any(|code| code.starts_with("sign_out"))
    );
    let begins = api.have("a.toml", &lamp(true), json!({}), &owner).await;
    let said = note(&begins, "sign_out_outlasted").unwrap();
    assert!(
        said.contains("\"Lamp\" (lamp). This counts for those who sign in"),
        "{said}"
    );
    let ends = api.have("a.toml", &lamp(false), json!({}), &owner).await;
    let said = note(&ends, "sign_out_outlasted_before").unwrap();
    assert!(
        said.contains("Whoever signed in before keeps one"),
        "{said}"
    );
    assert_eq!(note(&ends, "sign_out_outlasted"), None);
    assert_eq!(ends["takes_away"], false);
    // Nobody loses the app by it, but the app its tokens.
    let none = lamp(false).replace("offline_access = true", "offline_access = false");
    let none = api.have("a.toml", &none, json!({}), &owner).await;
    assert_eq!(none["takes_away"], true);
}

/// However many apps a file sets up, what was forgotten for them is said once.
#[tokio::test]
async fn what_is_missing_for_new_apps_is_one_note_for_all() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let apps = |count: usize| -> String {
        let one = |number| {
            format!(
                "[apps.new-{number}]\nredirect_addresses = [\"https://a.example.com/\"]
                [apps.checked-{number}.front_check]\nhost = \"new-{number}.example.com\"\n"
            )
        };
        (0..count).map(one).collect()
    };
    for (count, names, app) in [
        (1, "new-0", "new-0"),
        (12, "new-7, new-8, new-9 and 2 more", "{app}"),
    ] {
        let plan = api
            .plan("a.toml", &apps(count), json!({}), &owner)
            .await
            .good();
        for (code, path) in [
            ("nobody_can_open", String::new()),
            ("secret_unknown", format!("/apps/{app}/secret\"")),
            ("proxy_key_unknown", String::new()),
        ] {
            let notes = plan["notes"].as_array().unwrap().iter();
            let notes: Vec<_> = notes.filter(|note| note["code"] == code).collect();
            assert_eq!(notes.len(), 1, "{code}: {plan}");
            let text = |field: &str| notes[0][field].as_str().unwrap();
            assert!(text("fix").contains(&path), "{}", text("fix"));
            if code == "secret_unknown" {
                assert!(text("detail").contains(names), "{}", text("detail"));
            }
        }
    }
}

/// Leaving something out of a file and removing it are two steps, and between them it is not forgotten.
#[tokio::test]
async fn what_a_file_leaves_out_can_be_removed_later_or_let_go() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let both = "[groups.day]\ntitle = \"Day\"\n[groups.night]\ntitle = \"Night\"\n";
    let one = "[groups.day]\ntitle = \"Day\"\n";
    let file = async |group: &str| {
        let path = format!("{HERE}/groups/{group}");
        api.get(&path, &owner).await.good()["set_by_file"].clone()
    };
    api.have("a.toml", both, json!({}), &owner).await;
    assert_eq!(
        (file("night").await, file("staff").await),
        (json!("a.toml"), Value::Null)
    );

    for _ in 0..2 {
        let plan = api.have("a.toml", one, json!({}), &owner).await;
        assert_eq!(plan["left"][0]["at"], "groups.night", "{plan}");
        assert!(codes(&plan).contains(&"not_removed"));
        assert_eq!(file("night").await, "a.toml");
    }
    let removing = json!({ "allow_remove": true });
    let plan = api
        .plan("a.toml", one, removing.clone(), &owner)
        .await
        .good();
    assert_eq!(plan["changes"][0]["does"], "remove", "{plan}");

    // Another file can have it once this one lets go of it.
    let night = "[groups.night]\ntitle = \"Night\"\n";
    let said = api.plan("b.toml", night, json!({}), &owner).await;
    let fault = &said.json()["faults"][0];
    assert_eq!(fault["code"], "set_by_another_file");
    assert!(fault["fix"].as_str().unwrap().contains("\"let_go\""));
    let both_ways = json!({ "allow_remove": true, "let_go": true });
    let said = api.plan("a.toml", one, both_ways, &owner).await;
    assert_eq!(said.json()["faults"][0]["field"], "let_go");
    let plan = api
        .have("a.toml", one, json!({ "let_go": true }), &owner)
        .await;
    assert_eq!((&plan["empty"], &plan["left"]), (&json!(true), &json!([])));
    assert!(codes(&plan).contains(&"file_lets_go"));
    assert_eq!(file("night").await, Value::Null);
    api.have("b.toml", night, json!({}), &owner).await;
    assert_eq!(file("night").await, "b.toml");
    let plan = api.plan("a.toml", one, removing, &owner).await.good();
    assert_eq!((&plan["empty"], &plan["left"]), (&json!(true), &json!([])));
}

/// Whoever connects an app needs its client id next, and reads it where the app was added.
#[tokio::test]
async fn a_new_app_is_told_with_its_client_id() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let text = "[apps.lamp]\ntitle = \"Lamp\"\npublic = true\nredirect_addresses = [\"https://lamp.example.com/a\"]\n";
    let plan = api.plan("a.toml", text, json!({}), &owner).await.good();
    assert_eq!(plan["new_apps"], json!([]), "it has none yet");
    let says = plan["changes"][0]["says"].as_str().unwrap();
    assert!(
        says.contains("public is \"true\"") && !says.contains("was"),
        "{says}"
    );
    let done = api.apply(&plan, &owner).await.good();
    let app = api.get(&format!("{HERE}/apps/lamp"), &owner).await.good();
    let told = json!([{
        "app": "lamp",
        "client_id": app["settings"]["client_id"],
        "issuer": app["settings"]["issuer"],
    }]);
    assert_eq!(done["new_apps"], told);
    assert_eq!(app["set_by_file"], "a.toml");
    let path = format!("{PLANS}/{}", plan["id"].as_str().unwrap());
    let shown = api.get(&path, &owner).await.good();
    assert_eq!(shown["new_apps"], told);
}

/// Whoever is not found is named, since one list can have many.
#[tokio::test]
async fn whoever_is_not_found_is_named() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let fault = async |access: &str| {
        let text = format!("[apps.wiki]\naccess = [{access}]");
        let said = api.plan("a.toml", &text, json!({ "takes_over": "main" }), &owner);
        let said = said.await.json();
        assert_eq!(said["faults"].as_array().map(Vec::len), Some(1), "{said}");
        said["faults"][0].to_string().replace('\\', "")
    };
    for (access, part) in [
        ("\"stuff\"", "There is no group \"stuff\""),
        ("\"gus@example.com\"", "address or id \"gus@example.com\""),
        ("{ to = \"staff\", role = \"boss\" }", "no role \"boss\""),
        ("\"everyone\"", "There is no word for everyone"),
        ("\"*\"", "There is no word for everyone"),
    ] {
        let said = fault(access).await;
        assert!(said.contains(part), "{access}: {said}");
    }
    assert!(!fault("\"stuff\"").await.contains("everyone"));
}

/// Whoever is asked to agree to a plan is told whom it reaches beyond those who are counted.
#[tokio::test]
async fn what_a_plan_means_for_other_organizations_is_noted() {
    let api = Api::start().await;
    let (a, b) = (&api.fixture.a, &api.fixture.b);
    let owner = api.owner().await;
    api.fixture
        .open_app(a.app, a.organization, b.organization)
        .await;
    api.fixture
        .database
        .run(format!(
            "UPDATE app_organizations SET served_name = 'beta', served_title = 'Be\"ta'
            WHERE app_id = '{}' AND served_organization_id = '{}'",
            a.app, b.organization
        ))
        .await;
    let noted = async |text: &str, allow_remove, code: &str| {
        let more = json!({ "allow_remove": allow_remove, "takes_over": "main" });
        let plan = api.plan("a.toml", text, more, &owner).await.good();
        let notes = plan["notes"].as_array().unwrap().iter();
        let of = notes.filter(|note| note["code"] == code);
        let said: Vec<_> = of
            .map(|note| note["detail"].as_str().unwrap().to_owned())
            .collect();
        let loses = code == "other_organizations_lose" && !said.is_empty();
        assert!(!loses || plan["takes_away"] == true, "{plan}");
        // What it means for others comes before all that is about the file itself.
        assert!(said.is_empty() || codes(&plan)[0] == code, "{plan}");
        said
    };
    let lose = "other_organizations_lose";
    let off = noted("[apps.wiki]\nenabled = false", false, lose).await;
    assert_eq!(off.len(), 1, "{off:?}");
    assert!(
        off[0].contains("also open to \"Be\\\"ta\". Its people there lose it too"),
        "{off:?}"
    );
    let no_role = noted("[apps.wiki]\nroles = {}\naccess = []", true, lose).await;
    assert!(
        no_role[0].contains("with the role editor too"),
        "{no_role:?}"
    );
    let nothing = noted("[apps.wiki]\nroles = {}", false, lose).await;
    assert!(nothing.is_empty());
    let changed = "[apps.wiki]\ngroups_in_id_token = true";
    let changed = noted(changed, false, "other_organizations_sign_in").await;
    assert!(
        changed[0].contains("also open to \"Be\\\"ta\"."),
        "{changed:?}"
    );

    // Whoever turned it off to keep them out is told that they are let in again, and whoever agrees.
    let there = api.key(b.organization, Role::Admin).await.1;
    let given = json!({ "app": a.app, "person": b.member.membership });
    let path = "/api/v1/organizations/org-b/access";
    api.post(path, given, &there).await.good();
    let off = json!({ "enabled": false });
    let wiki = format!("{HERE}/apps/wiki");
    api.patch(&wiki, off, &owner).await.good();
    let gain = "other_organizations_gain";
    let on = noted("[apps.wiki]\nenabled = true", false, gain).await;
    assert!(
        on.len() == 1
            && on[0].contains("also open to \"Be\\\"ta\". This turns it on for them as well"),
        "{on:?}"
    );
    let same = noted("[apps.wiki]\ntitle = \"Wiki\"", false, gain).await;
    assert!(same.is_empty(), "{same:?}");
}

/// What a note advises does something about what it tells, for the one who reads it.
#[tokio::test]
async fn a_note_advises_what_helps() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let admin = api.admin(&api.fixture.a).await;
    let both = "[groups.day]\n[groups.night]\nmembers = [\"member@example.com\"]\n";
    api.have("a.toml", both, json!({}), &owner).await;

    // Someone who is in a list beside those the file names is not let go of, and a group is.
    let nobody = "[groups.day]\n[groups.night]\nmembers = []\n";
    for let_go in [false, true] {
        let more = json!({ "let_go": let_go });
        let plan = api.plan("a.toml", nobody, more, &owner).await.good();
        assert_eq!(
            (&plan["empty"], &plan["changes"]),
            (&json!(true), &json!([]))
        );
        let said = note(&plan, "not_removed").unwrap();
        assert!(!said.contains("let_go"), "{said}");
    }
    let plan = api.plan("a.toml", "[groups.day]", json!({}), &owner).await;
    let said = note(&plan.good(), "not_removed").unwrap();
    assert!(said.contains("\"let_go\""), "{said}");

    // The file asks for a shorter log, and has not got it.
    let log = "[organization]\naudit_kept_days = 60\n[groups.day]\n[groups.night]\n";
    let plan = api.plan("a.toml", log, json!({}), &admin).await.good();
    assert_eq!(
        (&plan["empty"], &plan["changes"]),
        (&json!(false), &json!([]))
    );
    assert_eq!(note(&plan, "not_removed"), None);
    let said = note(&plan, "log_not_shortened").unwrap();
    assert!(said.contains("To shorten it"), "{said}");
    let more = json!({ "allow_remove": true });
    let plan = api.plan("a.toml", log, more.clone(), &admin).await.good();
    assert_eq!(plan["needs_role"], "owner");
    assert!(note(&plan, "owner_needed").is_some());
    let plan = api.plan("a.toml", log, more, &owner).await.good();
    assert_eq!(
        (note(&plan, "owner_needed"), &plan["needs_role"]),
        (None, &json!("owner"))
    );

    // What another file set was not set by none.
    let over = json!({ "takes_over": "a.toml" });
    let plan = api.plan("b.toml", both, over, &owner).await.good();
    assert_eq!(note(&plan, "file_takes_up"), None);
    let said = note(&plan, "file_takes_over").unwrap();
    assert!(
        said.contains("2 things from now on that the file \"a.toml\" set"),
        "{said}"
    );
}

/// What others wrote stands in quotes in a sentence, begins no line and moves no letters about, and in
/// a file it is one value.
#[tokio::test]
async fn text_of_others_breaks_neither_a_sentence_nor_a_file() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let title = async |title: &str| {
        let sql = format!(
            "UPDATE groups SET title = '{}' WHERE id = '{}'",
            title.replace('\'', "''"),
            api.fixture.a.group
        );
        api.fixture.database.run(sql).await;
    };
    // The API takes no such title. One that is there from before that is read as one line, and is a value in
    // the file.
    title("Pay\"\n[apps.evil]\ntitle = \"x\u{202e}\u{1b}[2J' # \\").await;
    let text = api.exported(&owner).await;
    assert!(!text.contains(['\u{1b}', '\u{202e}']) && !text.contains("\n[apps.evil]"));
    let read = hallkeep_config::read(&text, "a.toml", None).unwrap();
    assert!(read.wanted.apps.iter().all(|app| app.name != "evil"));
    let titles = read
        .wanted
        .groups
        .iter()
        .map(|group| group.title.as_deref());
    let one_line = "Pay\" [apps.evil] title = \"x [2J' # \\";
    assert!(
        titles.into_iter().any(|title| title == Some(one_line)),
        "{text}"
    );
    // This one it takes.
    title("Pay\" [apps.evil] \'\'\' \"\"\" = # \\").await;
    let text = api.exported(&owner).await;
    let read = hallkeep_config::read(&text, "a.toml", None).unwrap();
    assert!(read.wanted.apps.iter().all(|app| app.name != "evil"));
    let over = json!({ "takes_over": "main" });
    let plan = api.plan("a.toml", &text, over, &owner).await.good();
    assert_eq!(plan["empty"], true, "{plan}");
    let gone = "[groups.staff]\ntitle = \"Staff\"\n";
    let plan = api.plan("b.toml", gone, json!({}), &owner).await.good();
    let says = plan["changes"][0]["says"].as_str().unwrap();
    assert!(
        !says.contains(['\n', '\u{1b}', '\u{202e}']) && says.contains("Pay\\\""),
        "{says}"
    );
}

/// Refusal: an app has an end of roles, whichever way one is added.
#[tokio::test]
async fn an_app_does_not_get_too_many_roles() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let a = &api.fixture.a;
    let fill = format!(
        "INSERT INTO roles (id, organization_id, app_id, key, title)
        SELECT gen_random_uuid(), '{0}', '{1}', 'r' || n, 'R' FROM generate_series(1, {MOST_APP_ROLES} - 1
            - (SELECT count(*) FROM roles WHERE app_id = '{1}')) n",
        a.organization, a.app
    );
    api.fixture.database.run(fill).await;
    let path = format!("{HERE}/apps/wiki/roles");
    let add = async |name: &str| {
        let new = json!({ "name": name, "title": "One" });
        api.post(&path, new, &owner).await
    };
    add("one").await.good();
    let said = add("two").await;
    assert_eq!(
        (said.status, said.json()["code"].as_str()),
        (409, Some("too_many_app_roles"))
    );
    let text = "[apps.wiki]\n[apps.wiki.roles]\ntwo = \"Two\"\n";
    let over = json!({ "takes_over": "main" });
    let said = api.plan("a.toml", text, over, &owner).await.json();
    assert_eq!(said["faults"][0]["code"], "too_many_app_roles", "{said}");
    assert_eq!(said["faults"][0]["field"], "apps.wiki.roles", "{said}");
    api.delete(&format!("{path}/one"), &owner).await.good();
    add("two").await.good();
}

/// What was ended by hand and made again by hand is no file's, so no file removes it.
#[tokio::test]
async fn a_front_check_made_again_by_hand_is_not_the_files() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let app = "[apps.pages]\n";
    let whole = format!("{app}[apps.pages.front_check]\nhost = \"pages.example.com\"\n");
    api.have("a.toml", &whole, json!({}), &owner).await;
    let path = format!("{HERE}/apps/pages/front-check");
    api.delete(&path, &owner).await.good();
    let new = json!({ "host": "pages.example.com" });
    api.post(&path, new, &owner).await.good();
    let text = "[apps.pages]\nredirect_addresses = [\"https://pages.example.com/a\"]\n";
    for more in [json!({}), json!({ "allow_remove": true })] {
        let plan = api.plan("a.toml", text, more, &owner).await.good();
        assert_eq!(plan["left"], json!([]), "{plan}");
        let all = plan["changes"].as_array().unwrap().iter();
        assert!(all.clone().all(|one| one["does"] != "remove"), "{plan}");
    }
}

/// A file sets and takes away first and last names, its export says them, and no two files say one
/// person's.
#[tokio::test]
async fn a_file_sets_first_and_last_names_and_its_export_says_them() {
    let api = Api::start().await;
    let a = &api.fixture.a;
    let owner = api.owner().await;
    let text =
        "[people.\"MEMBER@example.com\"]\ngiven_name = \"Ada\"\nfamily_name = \"de la Cruz\"";
    api.have("names.toml", text, json!({}), &owner).await;
    let member = format!("{HERE}/people/{}", a.member.membership);
    let names = async || {
        let is = api.get(&member, &owner).await.good();
        (is["given_name"].clone(), is["family_name"].clone())
    };
    assert_eq!(names().await, (json!("Ada"), json!("de la Cruz")));
    let exported = api.exported(&owner).await;
    assert!(
        exported.contains("[people.\"member@example.com\"]"),
        "{exported}"
    );
    let over = json!({ "takes_over": "main" });
    let plan = api.plan("names.toml", &exported, over, &owner).await.good();
    assert_eq!(plan["empty"], true, "{plan}");
    // A second file does not say what the first one does.
    let other = "[people.\"member@example.com\"]\ngiven_name = \"Robin\"";
    let said = api.plan("other.toml", other, json!({}), &owner).await;
    assert_eq!(said.json()["faults"][0]["code"], "set_by_another_file");
    let text = "[people.\"member@example.com\"]\ngiven_name = \"\"";
    api.have("names.toml", text, json!({}), &owner).await;
    assert_eq!(names().await, (Value::Null, json!("de la Cruz")));
    // Without the line it stays.
    api.have("names.toml", "", json!({}), &owner).await;
    assert_eq!(names().await, (Value::Null, json!("de la Cruz")));
}

/// A template counts when the app is made and never after: for one that is there, a file manages
/// what it says itself, and no version of a template changes it.
#[tokio::test]
async fn a_template_changes_nothing_of_an_app_that_is_there() {
    let api = Api::start().await;
    let by = api.owner().await;
    let apps = format!("{HERE}/apps");
    let file = |name: &str, host: &str| {
        format!("[apps.{name}]\ntemplate = \"grafana\"\nblanks = {{ app_url = \"{host}\" }}\n")
    };
    let app = async |name: &str| api.get(&format!("{apps}/{name}"), &by).await.good();
    // The plan for this text, which changes nothing and says so of the template once.
    let nothing = async |file: &str, text: &str| {
        let plan = api.plan(file, text, json!({}), &by).await.good();
        assert_eq!(plan["changes"], json!([]), "{plan}");
        let notes = plan["notes"].as_array().unwrap().iter();
        let notes: Vec<_> = notes
            .filter(|note| note["code"] == "template_left")
            .collect();
        assert_eq!(notes.len(), 1, "{plan}");
        api.apply(&plan, &by).await.good();
        format!("{} {}", notes[0]["detail"], notes[0]["fix"])
    };

    // Made by the file, then changed by hand: as after an upgrade whose template says otherwise.
    let dash = file("dash", "grafana.example.com");
    api.have("a.toml", &dash, json!({}), &by).await;
    assert_eq!(app("dash").await["title"], "Grafana");
    let change = json!({ "title": "Mine", "launch_address": null, "oidc": {
        "pkce_required": false, "groups_in_id_token": false,
        "redirect_addresses": ["https://grafana.example.com/login/generic_oauth", "https://two.example.com/back"] } });
    let path = format!("{apps}/dash");
    api.send(api.request(&Method::PATCH, &path, &by).json(&change))
        .await
        .good();
    let before = app("dash").await;
    let note = nothing("a.toml", &dash).await;
    assert!(
        note.contains("is there already") && !note.contains("blanks"),
        "{note}"
    );
    let note = nothing("a.toml", &file("dash", "new.example.com")).await;
    assert!(
        note.contains("neither do the blanks")
            && note.contains(r#"redirect_addresses = [\"https://new.example.com/login/generic_oauth\"] under [apps.dash]"#),
        "{note}"
    );
    assert_eq!(app("dash").await, before);

    // One that was made by hand, and a file that only names the template.
    let by_hand = json!({ "name": "hand", "title": "By hand", "launch_address": "https://grafana.example.com/d/home",
        "oidc": { "redirect_addresses": ["https://old.example.com/back"] } });
    api.post(&apps, by_hand, &by).await.good();
    let before = app("hand").await;
    nothing("b.toml", &file("hand", "grafana.example.com")).await;
    let after = app("hand").await;
    for field in ["title", "launch_address", "oidc"] {
        assert_eq!(after[field], before[field], "{field}");
    }
    // What the file says itself it manages, and nothing else with it.
    let text = format!("{}title = \"Said\"\n", file("hand", "grafana.example.com"));
    api.have("b.toml", &text, json!({}), &by).await;
    let after = app("hand").await;
    assert_eq!(after["title"], "Said");
    assert_eq!(after["oidc"], before["oidc"]);
    assert_eq!(after["launch_address"], before["launch_address"]);
}

const LOGINS: &str = "/api/v1/organizations/org-a/outside-logins";

/// The outside login of this title.
async fn login(api: &Api, title: &str, by: &As) -> Value {
    let all = api.get(LOGINS, by).await.good();
    let mut all = all["logins"].as_array().unwrap().iter();
    let found = all.find(|one| one["title"] == title);
    found.unwrap_or_else(|| panic!("no {title}")).clone()
}

/// The part of an exported file from this heading to the end of what belongs to it.
fn part_of<'a>(text: &'a str, heading: &str) -> &'a str {
    let at = text.find(&format!("[{heading}]")).unwrap();
    let rest = &text[at..];
    let inside = format!("\n[{heading}.");
    let mut ends = rest.match_indices("\n[").map(|(end, _)| end);
    let end = ends.find(|end| !rest[*end..].starts_with(&inside));
    &rest[..end.unwrap_or(rest.len())]
}

/// Each kind as a file has it, and in the export with all that it is but the secret. The same file asks nobody for
/// anything the second time.
#[tokio::test]
async fn a_file_sets_up_outside_logins_and_its_export_says_them() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let agent = api.admin(&api.fixture.a).await;
    let before = api.exported(&owner).await;
    // The one that is there has a certificate that reads.
    let sso = part_of(&before, "outside_logins.\"Northwind\"");
    let certificates = sso.split("certificates = ").nth(1).unwrap();
    let certificates = certificates.split(']').next().unwrap();
    let text = format!(
        "[outside_logins.\"Company at Google\"]
kind = \"google\"
client_id = \"hallkeep\"
only_domain = \"Northwind.example\"
lets_in = \"everybody\"
[outside_logins.GitHub]
kind = \"github\"
enabled = false
[outside_logins.\"Example login\"]
kind = \"open_id\"
issuer = \"https://login.northwind.example\"
only_with = {{ claim = \"department\", is = \"sales\" }}
[outside_logins.\"Example by SAML\"]
kind = \"saml\"
issuer = \"https://sso.northwind.example/metadata\"
[outside_logins.\"Example by SAML\".saml]
sign_in_address = \"https://sso.northwind.example/sign-in\"
certificates = {certificates}]
name_attribute = \"displayName\"
"
    );
    let plan = api.plan("a.toml", &text, json!({}), &owner).await.good();
    assert_eq!(plan["changes"].as_array().unwrap().len(), 4, "{plan}");
    assert_eq!(plan["takes_away"], false, "{plan}");
    let says = plan["changes"][0]["says"].as_str().unwrap();
    assert_eq!(
        says,
        "Add the outside login \"Company at Google\", turned off: kind is \"google\"; client_id is \"hallkeep\"; only_domain is \"northwind.example\"; lets_in is \"everybody\"."
    );
    for code in ["outside_login_to_be_tried", "everybody_joins"] {
        assert!(codes(&plan).contains(&code), "{code} {plan}");
    }
    api.apply(&plan, &owner).await.good();
    let google = login(&api, "Company at Google", &owner).await;
    assert_eq!(google["only_domain"], "northwind.example", "{google}");
    assert_eq!(
        (&google["enabled"], &google["has_secret"]),
        (&json!(false), &json!(false))
    );
    let sso = login(&api, "Example by SAML", &owner).await;
    assert_eq!(sso["saml"]["name_attribute"], "displayName", "{sso}");
    assert_eq!(sso["saml"]["certificates"].as_array().unwrap().len(), 1);

    let google = google["id"].as_str().unwrap();
    let secret = json!({ "client_secret": "correct-horse-battery" });
    api.patch(&format!("{LOGINS}/{google}"), secret, &owner)
        .await
        .good();
    let text = api.exported(&owner).await;
    assert!(!text.contains("correct-horse"), "{text}");
    for part in [
        "only_domain = \"northwind.example\"\nlets_in = \"everybody\"\nenabled = false\n",
        "only_with = { claim = \"department\", is = \"sales\" }",
        "sign_in_address = \"https://sso.northwind.example/sign-in\"",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    // An agent, for whom a change that is risky would wait.
    let marks = "TRUNCATE managed; TRUNCATE known_files CASCADE";
    api.fixture.database.run(marks).await;
    for more in [json!({}), json!({ "allow_remove": true })] {
        let plan = api.plan("a.toml", &text, more, &agent).await.good();
        assert_eq!(plan["empty"], true, "{plan}");
        assert_eq!(plan["takes_away"], false, "{plan}");
        assert!(!codes(&plan).contains(&"waits_for_approval"), "{plan}");
        api.apply(&plan, &agent).await.good();
    }
    assert_eq!(api.exported(&owner).await, text);
}

/// Refusal: a file turns none on, says no secret, and has no login that nobody could use. Each is told where it
/// stands, and nothing of a secret.
#[tokio::test]
async fn what_no_file_says_of_an_outside_login_is_told_where_it_stands() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let off = "UPDATE outside_logins SET disabled_at = now()";
    api.fixture.database.run(off).await;
    let id = login(&api, "Google", &owner).await["id"].clone();
    let id = id.as_str().unwrap();
    let on = |title: &str| format!("[outside_logins.{title}]\nkind = \"google\"\nenabled = true\n");
    let with =
        |kind: &str, line: &str| format!("[outside_logins.New]\nkind = \"{kind}\"\n{line}\n");
    let issuer = "issuer = \"https://login.northwind.example\"";
    for (text, at, line, code) in [
        (on("Google"), "Google.enabled", 3, "outside_login_by_owner"),
        (on("New"), "New.enabled", 3, "outside_login_by_owner"),
        (
            with("google", "client_secret = \"correct horse\""),
            "New.client_secret",
            3,
            "secret_in_file",
        ),
        (
            with("google", "client_secret = { variable = \"HORSE\" }"),
            "New.client_secret",
            3,
            "secret_in_file",
        ),
        // What people write themselves says nothing of them.
        (
            with(
                "open_id",
                &format!("{issuer}\nonly_with = {{ claim = \"email\", is = \"a@example.com\" }}"),
            ),
            "New.only_with",
            4,
            "value_wrong",
        ),
        (
            with("open_id", "issuer = \"http://login.northwind.example\""),
            "New.issuer",
            3,
            "value_wrong",
        ),
        (
            with("github", "lets_in = \"everybody\""),
            "New.lets_in",
            3,
            "value_wrong",
        ),
        (
            "[outside_logins.Google]\nkind = \"open_id\"\nissuer = \"https://login.northwind.example\"\n"
                .to_owned(),
            "Google",
            0,
            "value_wrong",
        ),
        (
            with("saml", "saml.certificates = [\"-----BEGIN CERTIFICATE-----\\nAQID\\n-----END CERTIFICATE-----\"]"),
            "New.saml.certificates[0]",
            3,
            "value_wrong",
        ),
    ] {
        let said = api.plan("a.toml", &text, json!({}), &owner).await;
        assert_eq!(said.status, 422, "{text}\n{}", said.text);
        assert!(!said.text.to_lowercase().contains("horse"), "{}", said.text);
        let fault = &said.json()["faults"][0];
        if line == 0 {
            // The kind of one that is there never changes.
            assert_eq!(fault["code"], "never_changes", "{fault}");
            continue;
        }
        assert_eq!(fault["field"], format!("outside_logins.{at}"), "{fault}");
        assert_eq!((&fault["line"], &fault["code"]), (&json!(line), &json!(code)));
        if at == "Google.enabled" {
            let page = format!("/console/org-a/settings?open=outside.{id}");
            assert!(fault["fix"].as_str().unwrap().contains(&page), "{fault}");
        }
    }
    let is = login(&api, "Google", &owner).await;
    assert_eq!(is["enabled"], false, "{is}");
}

/// It is off at once, with the rules after it, and the plan says so by name before it is.
#[tokio::test]
async fn a_file_turns_an_outside_login_off_and_removes_it() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let google = login(&api, "Google", &owner).await;
    let version = api.can_be_turned_on(google["id"].as_str().unwrap()).await;
    let person = api.console(api.fixture.a.admin.person).await;
    let on = Asked {
        path: format!("{LOGINS}/{}/turn-on", google["id"].as_str().unwrap()),
        body: None,
        version: Some(etag(version)),
    };
    api.ask(&Method::POST, &on, &person).await.good();
    let rules = format!("{HERE}/rules");
    let takes = async || {
        let rules = api.get(&rules, &owner).await.good();
        rules["methods"].to_string().contains("outside_login")
    };
    assert!(takes().await);

    // Open to the customers of the wiki it stays.
    let remove = json!({ "allow_remove": true });
    api.have(
        "a.toml",
        "[outside_logins.Google]\nkind = \"google\"\n",
        json!({}),
        &owner,
    )
    .await;
    let open = api.plan("a.toml", "", remove, &owner).await;
    let fault = &open.json()["faults"][0];
    assert_eq!(fault["code"], "outside_login_is_open", "{}", open.text);
    let close = format!(
        "{LOGINS}/{}/customers-of/wiki",
        google["id"].as_str().unwrap()
    );
    assert!(fault["fix"].as_str().unwrap().contains(&close), "{fault}");
    api.fixture
        .database
        .run("DELETE FROM customer_logins")
        .await;

    let text = "[outside_logins.Google]\nkind = \"google\"\nenabled = false\n";
    let plan = api.plan("a.toml", text, json!({}), &owner).await.good();
    assert_eq!(plan["takes_away"], true, "{plan}");
    let says: Vec<_> = plan["changes"].as_array().unwrap().iter().collect();
    assert_eq!(says.len(), 2, "{plan}");
    assert_eq!(
        says[0]["says"],
        "Turn off the outside login \"Google\". Nobody comes in by it from then on, and whoever is signed in by it alone is asked to sign in again."
    );
    assert_eq!(says[1]["kind"], "sign_in_rules", "{plan}");
    let told = note(&plan, "outside_login_goes_off").unwrap();
    assert!(told.contains("\"Google\""), "{told}");
    api.apply(&plan, &person).await.good();
    assert_eq!(login(&api, "Google", &owner).await["enabled"], false);
    assert!(!takes().await);

    // Left out, it stays, until that is allowed.
    let left = api.plan("a.toml", "", json!({}), &owner).await.good();
    assert_eq!(left["changes"], json!([]));
    assert_eq!(left["left"][0]["kind"], "outside_login", "{left}");
    let more = json!({ "allow_remove": true });
    let gone = api.plan("a.toml", "", more, &owner).await.good();
    assert!(note(&gone, "outside_login_goes").is_some(), "{gone}");
    api.apply(&gone, &person).await.good();
    let all = api.get(LOGINS, &owner).await.good();
    assert!(!all.to_string().contains("\"title\":\"Google\""), "{all}");
}

/// Refusal: another certificate would let somebody else come in as whoever is connected, by a file as by hand.
#[tokio::test]
async fn a_file_gives_a_login_that_was_used_no_other_certificate() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let connected = "UPDATE outside_people SET by_saml = true, login_id =
        (SELECT l.id FROM outside_logins l WHERE l.by_saml AND l.organization_id = outside_people.organization_id)";
    api.fixture.database.run(connected).await;
    let before = api.exported(&owner).await;
    let is = part_of(&before, "outside_logins.\"Northwind\"");
    let (first, rest) = is.split_once("certificates = ").unwrap();
    let after = rest.split_once(']').unwrap().1;
    let text = format!("{first}certificates = []{after}");
    let off = "UPDATE outside_logins SET disabled_at = now() WHERE by_saml";
    api.fixture.database.run(off).await;
    let said = api.plan("a.toml", &text, json!({}), &owner).await;
    assert_eq!(said.problem(), "outside_login_by_owner", "{}", said.text);
    // The sentence is about what the file asks for, and says who does it, and where.
    let told = said.json();
    let (detail, fix) = (
        told["detail"].as_str().unwrap(),
        told["fix"].as_str().unwrap(),
    );
    assert!(
        detail.contains("no file says") && fix.contains("in the console"),
        "{told}"
    );
    assert_eq!(api.exported(&owner).await, before);
}

/// Refusals R19 and R51: rules by which nothing of a person's own opens anything, and turning off the login that no owner
/// gets in without. A plan refuses both with the code that the same has by hand, and nothing is done.
#[tokio::test]
async fn a_file_is_refused_with_the_code_that_the_same_has_by_hand() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let (a, database) = (&api.fixture.a, &api.fixture.database);
    let rules = format!(
        "SELECT rules::text FROM organizations WHERE id = '{}'",
        a.organization
    );
    let was = database.value(rules.as_str()).await;
    for (methods, code) in [
        (json!(["outside_login"]), "only_outside_by_owner"),
        (json!(["outside_login_of_app"]), "rules_shut_out_owners"),
        (
            json!(["outside_login", "outside_login_of_app"]),
            "rules_shut_out_owners",
        ),
    ] {
        let body = json!({ "methods": methods, "second_step": false });
        let by_hand = api.patch(&format!("{HERE}/rules"), body, &owner).await;
        assert_eq!(by_hand.json()["code"], code, "{}", by_hand.text);
        let text = format!("[rules]\nmethods = {methods}\nsecond_step = false\n");
        let said = api.plan("a.toml", &text, json!({}), &owner).await;
        let fault = &said.json()["faults"][0];
        assert_eq!(
            (said.status, &fault["code"]),
            (422, &json!(code)),
            "{}",
            said.text
        );
        assert_eq!(fault["field"], "rules.methods");
    }
    assert_eq!(database.value(rules.as_str()).await, was);

    let id = login(&api, "Google", &owner).await["id"].clone();
    let alone = format!(
        "SET session_replication_role = replica;
        DELETE FROM membership_roles WHERE organization_id = '{0}' AND role_id = '{1}';
        INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{0}', '{2}', '{1}');
        UPDATE memberships SET created_at = now() - interval '30 days', came_back_at = NULL, address_said = true;
        UPDATE organizations SET rules = '{{\"methods\": [\"passkey\", \"outside_login\"], \"second_step\": false}}'
            WHERE id = '{0}';
        DELETE FROM passkeys WHERE person_id = '{3}'",
        a.organization,
        a.roles.owner,
        a.admin.membership,
        a.admin.person.as_uuid()
    );
    database.run(alone).await;
    let off = format!("{LOGINS}/{}/turn-off", id.as_str().unwrap());
    let by_hand = api.post(&off, json!({}), &owner).await;
    let text = "[outside_logins.Google]\nkind = \"google\"\nenabled = false\n";
    let said = api.plan("a.toml", text, json!({}), &owner).await;
    for refused in [by_hand, said] {
        assert_eq!(refused.status, 409, "{}", refused.text);
        assert_eq!(refused.json()["code"], "no_owner_left");
    }
    assert_eq!(login(&api, "Google", &owner).await["enabled"], true);
}

/// Refusal R51: whoever gives a login another title by hand is told what the file's next plan does, and it does that: it
/// is refused, and what it says to write keeps the login with all who are connected to it.
#[tokio::test]
async fn a_login_with_another_title_by_hand_stays_the_files() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let id = login(&api, "Google", &owner).await["id"].clone();
    let path = format!("{LOGINS}/{}", id.as_str().unwrap());
    let text = "[outside_logins.Google]\nkind = \"google\"\n";
    api.have("a.toml", text, json!({}), &owner).await;
    let said = api
        .patch(&path, json!({ "title": "Our staff" }), &owner)
        .await;
    let warns = said.header("hallkeep-warning");
    assert!(
        warns.contains("the next plan of that file is refused"),
        "{warns}"
    );
    said.good();

    for how in [json!({}), json!({ "allow_remove": true })] {
        let refused = api.plan("a.toml", text, how, &owner).await;
        let fault = &refused.json()["faults"][0];
        assert_eq!(fault["code"], "outside_login_renamed", "{}", refused.text);
        assert_eq!(fault["line"], 1);
        for part in [
            "[outside_logins.\"Our staff\"]",
            "renamed_from = \"Our staff\"",
        ] {
            assert!(fault["fix"].as_str().unwrap().contains(part), "{fault}");
        }
    }
    let again = format!("{text}renamed_from = \"Our staff\"\n");
    api.have("a.toml", &again, json!({ "allow_remove": true }), &owner)
        .await;
    assert_eq!(login(&api, "Google", &owner).await["id"], id);
}

/// Whoever renames a group, an app or a role of one by hand is told what the file's next plan does, and it does that.
#[tokio::test]
async fn what_is_renamed_by_hand_is_new_to_the_file() {
    let api = Api::start().await;
    let owner = api.owner().await;
    let text = "[groups.one]\n[apps.uno]\nredirect_addresses = [\"https://uno.example.com/\"]\nroles = { boss = \"Boss\" }\n";
    api.have("a.toml", text, json!({}), &owner).await;
    let may = json!({ "allow_remove": true });
    for (path, before, now, thing) in [
        ("apps/uno/roles", "boss", "chef", "role"),
        ("groups", "one", "two", "group"),
        ("apps", "uno", "dos", "app"),
    ] {
        let change = async |name: &str, to: Value| {
            let path = format!("{HERE}/{path}/{name}");
            let said = api.patch(&path, to, &owner).await;
            let told = said.header("hallkeep-warning").to_owned();
            said.good();
            told
        };
        let told = change(before, json!({ "name": now })).await;
        let adds = format!("adds a new {thing} with the name before and lists this one");
        assert!(told.contains(&adds), "{told}");
        // Not a word on names where none was changed.
        let told = change(now, json!({ "title": "Another" })).await;
        assert!(told.contains("changes that back"), "{told}");

        let plan = api.plan("a.toml", text, may.clone(), &owner).await.good();
        let all = plan["changes"].as_array().unwrap();
        let is = |does: &str, name: &str| {
            all.iter()
                .any(|one| one["does"] == does && one["name"] == name)
        };
        assert!(is("add", before) && is("remove", now), "{thing}: {plan}");
        change(now, json!({ "name": before })).await;
    }
}

/// Refusal R51: a login was left out of a file and stayed, and another one of its kind is added. Nobody gave it another
/// title, so the refusal does not say that somebody did, and what it says to write keeps both and who is connected. After
/// `let_go` the file has nothing more to say of it.
#[tokio::test]
async fn a_login_that_was_left_out_stays_beside_a_new_one() {
    let google = "[outside_logins.\"Google\"]\nkind = \"google\"\n";
    let partners = "[outside_logins.Partners]\nkind = \"google\"\n";
    let may = json!({ "allow_remove": true });
    for lets_go in [false, true] {
        let api = Api::start().await;
        let owner = api.owner().await;
        let id = login(&api, "Google", &owner).await["id"].clone();
        let connected = async || {
            let id = id.as_str().unwrap();
            let count =
                format!("SELECT count(*)::text FROM outside_people WHERE login_id = '{id}'");
            api.fixture.database.value(&count).await
        };
        let before = connected().await;
        assert_ne!(before, "0");
        api.have("a.toml", google, json!({}), &owner).await;
        let left_out = json!({ "let_go": lets_go });
        api.have("a.toml", "[groups.one]\n", left_out, &owner).await;

        let mut text = format!("[groups.one]\n{partners}");
        if !lets_go {
            let refused = api.plan("a.toml", &text, may.clone(), &owner).await;
            let fault = &refused.json()["faults"][0];
            assert_eq!(fault["code"], "outside_login_renamed", "{}", refused.text);
            let detail = fault["detail"].as_str().unwrap();
            assert!(
                detail.contains("or it was left out of the file"),
                "{detail}"
            );
            let fix = fault["fix"].as_str().unwrap();
            let both = "name that one here too, [outside_logins.\"Google\"], and both stay";
            assert!(fix.contains(both), "{fix}");
            // Removing it comes last, with what goes with it.
            let removes = fix.find("allow_remove").unwrap();
            assert!(fix.find(both).unwrap() < removes, "{fix}");
            assert!(
                fix[..removes].contains("everybody's connection to it"),
                "{fix}"
            );
            text.push_str(google);
        }
        api.have("a.toml", &text, may.clone(), &owner).await;
        assert_eq!(login(&api, "Google", &owner).await["id"], id);
        assert_ne!(login(&api, "Partners", &owner).await["id"], id);
        assert_eq!(connected().await, before);
    }
}
