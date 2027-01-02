//! What an app's key does at a customer of it, over the API (ticket 42, refusal R58).

use hallkeep_core::{AccessRequestId, Answer, Answers, AppId, MembershipId};

use super::*;

/// The routes by which a key of an app does something at a customer of it, and what each needs there. Every other
/// route knows nothing of customers.
pub const AT_A_CUSTOMER: &[(&str, &[ForCustomer])] = &[
    ("see_customer", &[ForCustomer::SeeTitle]),
    ("list_customer_people", &[ForCustomer::SeeAccess]),
    (
        "invite_to_customer_app",
        &[ForCustomer::InviteMembers, ForCustomer::ChangeAccess],
    ),
    ("give_customer_access", &[ForCustomer::ChangeAccess]),
    ("take_customer_access", &[ForCustomer::ChangeAccess]),
];

/// The routes with a customer in the address that are the app's organization's own, by which it writes down what
/// it calls a customer and no more.
const OF_THE_MAKER: &[&str] = &["change_customer"];

const ROLES: [Role; 5] = [
    Role::Owner,
    Role::Admin,
    Role::Helper,
    Role::Auditor,
    Role::Member,
];

#[test]
fn every_route_at_a_customer_is_listed_with_what_it_needs() {
    let routes = table::<Store>();
    let listed = |id: &str| {
        let listed = AT_A_CUSTOMER.iter().find(|(one, _)| *one == id);
        listed.map(|(_, needs)| *needs)
    };
    for route in &routes {
        assert_eq!(route.for_customer(), listed(route.id), "{}", route.id);
        if route.path.contains("{customer}") && !OF_THE_MAKER.contains(&route.id) {
            assert!(listed(route.id).is_some(), "{}", route.id);
        }
    }
    for (id, _) in AT_A_CUSTOMER {
        assert!(routes.iter().any(|route| route.id == *id), "{id}");
    }
}

/// A customer of `a`'s app, with two who belong there and have no app.
pub struct There {
    pub api: Api,
    pub id: OrganizationId,
    /// Its address is one that they have shown to be theirs.
    pub robin: MembershipId,
    /// The organization wrote down an address for them that they have not shown.
    pub sam: MembershipId,
}

impl There {
    pub async fn start() -> Self {
        let api = Api::start().await;
        let (a, b) = (&api.fixture.a, &api.fixture.b);
        let new = NewCustomer {
            id: OrganizationId::new(),
            app: a.app,
            title: "Lakeside Bakery".to_owned(),
            owner: "owner@example.com".to_owned(),
            owner_mark: None,
            link: NewLink {
                hash: [7; 32],
                letter: None,
                handed: false,
            },
            their_id: Some("shop-7".to_owned()),
            had_by: None,
        };
        let by = Acting::operator(a.organization);
        let now = OffsetDateTime::now_utc();
        let made = api.fixture.store.make_customer(&by, &new, None, now);
        made.await.unwrap();
        let (robin, sam) = (MembershipId::new(), MembershipId::new());
        for (id, person, name, address) in [
            (
                robin,
                a.member.person,
                "Robin Baker",
                "member-a@example.com",
            ),
            // Has never signed in to anything of the app's organization.
            (sam, b.member.person, "Sam Cole", "sam@written.example.com"),
        ] {
            let sql = format!(
                "INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                VALUES ('{}', '{}', '{}', '{name}', '{address}', true)",
                id.as_uuid(),
                new.id,
                person.as_uuid(),
            );
            api.fixture.database.run(sql).await;
        }
        Self {
            api,
            id: new.id,
            robin,
            sam,
        }
    }

    /// The address of the customer's routes, as the app's organization names them.
    pub fn path(&self, rest: &str) -> String {
        let a = &self.api.fixture.a;
        format!(
            "/api/v1/organizations/{}/apps/{}/customers/{}{rest}",
            a.organization, a.app, self.id
        )
    }

    /// A key of the app's organization that names these apps, or none.
    pub async fn key(&self, apps: Option<AppId>, role: Role) -> (KeyId, As) {
        let of = self.api.fixture.a.organization;
        key_of(&self.api, of, apps, role).await
    }

    pub async fn app_key(&self) -> As {
        let app = self.api.fixture.a.app;
        self.key(Some(app), Role::Admin).await.1
    }

    /// Everything of the customer that any of this could change, and what the app's organization wrote of it.
    pub async fn rows(&self) -> String {
        let of = [
            ("organizations", "id"),
            ("app_organizations", "served_organization_id"),
            ("invitations", "organization_id"),
            ("memberships", "organization_id"),
            ("access", "organization_id"),
            ("app_access_taken", "organization_id"),
            ("jobs", "organization_id"),
            ("audit_log", "organization_id"),
        ]
        .map(|(table, whose)| {
            format!(
                "(SELECT string_agg(t::text, ' ' ORDER BY t::text) FROM {table} t WHERE {whose} = '{}')",
                self.id
            )
        });
        let sql = format!(
            "SELECT concat_ws(' ', {}, (SELECT count(*) FROM audit_log WHERE kind = 'customer_invited'))",
            of.join(", ")
        );
        self.api.fixture.database.value(sql).await
    }

    async fn count(&self, sql: &str) -> String {
        let sql = sql.replace("{customer}", &self.id.to_string());
        self.api.fixture.database.value(sql).await
    }
}

pub async fn key_of(api: &Api, of: OrganizationId, app: Option<AppId>, role: Role) -> (KeyId, As) {
    let secret = RandomToken::new(TokenKind::Key).unwrap();
    let now = OffsetDateTime::now_utc();
    let which = if app.is_some() { "app" } else { "any" };
    let new = NewKey {
        agent: format!(
            "{which}-{}-{}",
            role.as_str(),
            KeyId::new().as_uuid().simple()
        ),
        role: Some(role),
        read_only: false,
        apps: app.map(|app| vec![Ref::Id(app)]),
        expires_at: now + Duration::HOUR,
        may_end_sooner: false,
        hash: *secret.hash().as_bytes(),
    };
    let by = Acting::operator(of);
    let made = api.fixture.store.add_key(&by, &new, None, now).await;
    let id = made.unwrap().into_inner().id;
    (id, As::Key(secret.expose().to_owned()))
}

/// A request of each route that is right in every way, about Robin.
fn each_request(there: &There) -> Vec<(&'static str, Method, String, Option<Value>)> {
    let robin = format!("/people/{}", there.robin);
    let invite = json!({ "address": "new@example.com" });
    vec![
        ("see_customer", Method::GET, there.path(""), None),
        (
            "list_customer_people",
            Method::GET,
            there.path("/people"),
            None,
        ),
        (
            "invite_to_customer_app",
            Method::POST,
            there.path("/invitations"),
            Some(invite),
        ),
        (
            "give_customer_access",
            Method::PUT,
            there.path(&robin),
            Some(json!({})),
        ),
        (
            "take_customer_access",
            Method::DELETE,
            there.path(&robin),
            None,
        ),
    ]
}

/// Sends each of them, and holds that every one is refused so, with the customer's rows as before.
async fn all_refused(
    there: &There,
    by: &As,
    status: u16,
    code: &str,
    change: impl Fn(&str) -> String,
) {
    let before = there.rows().await;
    let requests = each_request(there);
    assert_eq!(requests.len(), AT_A_CUSTOMER.len());
    for (id, method, path, body) in requests {
        let asked = Asked {
            path: change(&path),
            body,
            version: None,
        };
        let said = there.api.ask(&method, &asked, by).await;
        assert_eq!(
            (said.status, said.problem().as_str()),
            (status, code),
            "{id} {}: {}",
            asked.path,
            said.text
        );
    }
    assert_eq!(there.rows().await, before, "{code}");
}

/// R58: nobody but a key that names the app does any of it, at no customer but one of that app.
#[tokio::test]
async fn only_the_apps_own_key_gets_in_and_only_at_its_customers() {
    let there = There::start().await;
    let (a, b) = (&there.api.fixture.a, &there.api.fixture.b);
    let same = |path: &str| path.to_owned();

    all_refused(&there, &As::Nobody, 401, "not_signed_in", same).await;
    let unknown = RandomToken::new(TokenKind::Key).unwrap();
    let unknown = As::Key(unknown.expose().to_owned());
    all_refused(&there, &unknown, 401, "key_unknown", same).await;
    let (ended, key) = there.key(Some(a.app), Role::Admin).await;
    let end = format!("UPDATE keys SET ended_at = now() WHERE id = '{ended}'");
    there.api.fixture.database.run(end).await;
    all_refused(&there, &key, 401, "key_ended", same).await;

    // A person, also one who owns the app's organization, and one of another.
    for person in [a.admin.person, b.admin.person] {
        let session = there.api.console(person).await;
        all_refused(&there, &session, 403, "key_not_of_app", same).await;
    }

    let (_, any) = there.key(None, Role::Admin).await;
    all_refused(&there, &any, 403, "key_not_of_app", same).await;
    let admin = there.api.admin(a).await;
    let other = json!({ "name": "other", "oidc": { "redirect_addresses": ["https://other.example.com/in"] } });
    there
        .api
        .post("/api/v1/organizations/org-a/apps", other, &admin)
        .await
        .good();
    let other = "SELECT id::text FROM apps WHERE name = 'other'";
    let other = there.api.fixture.database.value(other).await;
    let other = AppId::from_uuid(other.parse().unwrap());
    let (_, of_other) = there.key(Some(other), Role::Admin).await;
    all_refused(&there, &of_other, 403, "key_not_of_app", same).await;
    // Its own app in the address, at a customer of the first.
    let in_other = |path: &str| path.replace(&a.app.to_string(), &other.to_string());
    all_refused(&there, &of_other, 404, "customer_not_found", in_other).await;

    let (_, theirs) = key_of(&there.api, b.organization, Some(b.app), Role::Admin).await;
    all_refused(&there, &theirs, 404, "organization_not_found", same).await;

    let key = there.app_key().await;
    // An organization that has the app open, and was not made for it.
    let open = format!(
        "INSERT INTO app_organizations (organization_id, app_id, served_organization_id, owner_title,
            served_name, served_title)
        VALUES ('{}', '{}', '{}', 'A', 'org-b', 'B') ON CONFLICT DO NOTHING",
        a.organization, a.app, b.organization
    );
    there.api.fixture.database.run(open).await;
    let short_name = there
        .count("SELECT name FROM organizations WHERE id = '{customer}'")
        .await;
    for instead in [
        OrganizationId::new().to_string(),
        short_name,
        a.organization.to_string(),
        b.organization.to_string(),
    ] {
        let at = |path: &str| path.replace(&there.id.to_string(), &instead);
        all_refused(&there, &key, 404, "customer_not_found", at).await;
    }
    let app = format!("/api/v1/organizations/org-a/apps/{}", a.app);
    let version = there.api.get(&app, &admin).await.header("etag").to_owned();
    let off = there
        .api
        .request(&Method::PATCH, &app, &admin)
        .header("if-match", &version)
        .json(&json!({ "enabled": false }));
    there.api.send(off).await.good();
    all_refused(&there, &key, 403, "customer_app_off", same).await;

    // The customer closed the app.
    let closed = "DELETE FROM app_organizations WHERE served_organization_id = '{customer}'";
    let closed = closed.replace("{customer}", &there.id.to_string());
    there.api.fixture.database.run(closed).await;
    all_refused(&there, &key, 404, "customer_not_found", same).await;
}

/// R58: a key does no more at a customer than its role lets it, and every role that a key can have is tried.
#[tokio::test]
async fn a_key_does_at_a_customer_what_its_role_lets_it() {
    let there = There::start().await;
    let app = there.api.fixture.a.app;
    for role in ROLES {
        let (_, key) = there.key(Some(app), role).await;
        for (id, method, path, body) in each_request(&there) {
            let (_, needs) = AT_A_CUSTOMER.iter().find(|(one, _)| *one == id).unwrap();
            let may = needs.iter().all(|what| role.may(what.needs()));
            let before = there.rows().await;
            let body = body.map(|mut body| {
                // One each time, or the second is answered by the first one's invitation.
                if body["address"].is_string() {
                    body["address"] = json!(format!("{}@example.com", role.as_str()));
                }
                body
            });
            let asked = Asked {
                path,
                body,
                version: None,
            };
            let said = there.api.ask(&method, &asked, &key).await;
            if may {
                let good = if method == Method::DELETE { 204 } else { 200 };
                assert_eq!(said.status, good, "{role:?} {id}: {}", said.text);
            } else {
                assert_eq!(
                    (said.status, said.problem().as_str()),
                    (403, "not_permitted"),
                    "{role:?} {id}"
                );
                assert_eq!(there.rows().await, before, "{role:?} {id}");
            }
        }
    }
}

#[tokio::test]
async fn the_value_of_a_domain_names_the_server_that_asks_for_it() {
    let there = There::start().await;
    let api = &there.api;
    let admin = api.admin(&api.fixture.a).await;
    let asked = Asked {
        path: format!(
            "/api/v1/organizations/{}/domains",
            api.fixture.a.organization
        ),
        body: Some(json!({ "domain": "lakeside.example" })),
        version: None,
    };
    let added = api.ask(&Method::POST, &asked, &admin).await;
    assert_eq!(added.status, 200, "{}", added.text);
    let value = added.json()["record"]["value"].clone();
    let issuer = api
        .fixture
        .database
        .value("SELECT origin FROM issuers")
        .await;
    let host = issuer.split_once("://").unwrap().1.trim_end_matches('/');
    let begins = format!("hallkeep-domain={host}/");
    assert!(value.as_str().unwrap().starts_with(&begins), "{value}");
}

/// A domain is of the whole organization. A look writes nothing in the log, which would be what turns a key that
/// is for one app away, so the look asks of itself.
#[tokio::test]
async fn an_apps_key_has_no_domain_looked_at() {
    let there = There::start().await;
    let api = &there.api;
    let a = &api.fixture.a;
    let key = key_of(api, a.organization, Some(a.app), Role::Admin)
        .await
        .1;
    let database = &api.fixture.database;
    let path = format!(
        "/api/v1/organizations/{}/domains/{}.example",
        a.organization,
        a.organization.as_uuid()
    );
    let as_it_is = "SELECT concat_ws(' ', domain, looked_at, joins) FROM domains
        WHERE organization_id = (SELECT id FROM organizations WHERE name = 'org-a')";
    let before = database.value(as_it_is).await;
    for (method, of) in [(Method::POST, "/check"), (Method::DELETE, "/joining")] {
        let path = format!("{path}{of}");
        let asked = Asked {
            path,
            ..Asked::default()
        };
        let said = api.ask(&method, &asked, &key).await;
        assert_eq!(said.status, 403, "{of}: {}", said.text);
        assert_eq!(said.json()["code"], "other_apps", "{of}");
    }
    assert_eq!(database.value(as_it_is).await, before);
}

/// What the key sends wrong is refused in words, and changes nothing.
#[tokio::test]
async fn what_the_key_sends_wrong_changes_nothing() {
    let there = There::start().await;
    let key = there.app_key().await;
    let before = there.rows().await;
    let robin = format!("/people/{}", there.robin);
    let person = |id: &str| there.path(&format!("/people/{id}"));
    let ended = there.api.fixture.a.ended.membership.to_string();
    let elsewhere = there.api.fixture.a.member.membership.to_string();
    for id in [&MembershipId::new().to_string(), &ended, &elsewhere, "sam"] {
        for (method, body) in [(Method::PUT, Some(json!({}))), (Method::DELETE, None)] {
            let asked = Asked {
                path: person(id),
                body,
                version: None,
            };
            let said = there.api.ask(&method, &asked, &key).await;
            // A removal of an id is answered alike for whoever is not there, has left or has nothing.
            let code = if method == Method::DELETE && id != "sam" {
                "access_not_found"
            } else {
                "person_not_found"
            };
            assert_eq!(
                (said.status, said.problem().as_str()),
                (404, code),
                "{method} {id}"
            );
        }
    }
    let invite = there.path("/invitations");
    for body in [
        json!({}),
        json!({ "address": "no address" }),
        json!({ "address": "new@example.com", "role": "no such role" }),
        json!({ "address": "new@example.com", "owner": true }),
        json!({ "address": "new@example.com", "name": "Robin" }),
    ] {
        let said = there.api.post(&invite, body.clone(), &key).await;
        assert_eq!(said.status, 422, "{body}: {}", said.text);
    }
    let said = there
        .api
        .post(
            &invite,
            json!({ "address": "new@example.com", "role": "owner" }),
            &key,
        )
        .await;
    assert_eq!(said.problem(), "role_not_found");
    for (method, path) in [
        (Method::GET, there.path("?zzz=1")),
        (Method::GET, there.path("/people?zzz=1")),
        (Method::PUT, format!("{}?zzz=1", there.path(&robin))),
    ] {
        let asked = Asked {
            path: path.clone(),
            body: (method == Method::PUT).then(|| json!({})),
            version: None,
        };
        let said = there.api.ask(&method, &asked, &key).await;
        assert_eq!(said.status, 422, "{path}: {}", said.text);
    }
    for name in ["If-Match", "Idempotency-Key"] {
        let request = there.api.request(&Method::PUT, &there.path(&robin), &key);
        let said = there
            .api
            .send(request.header(name, "\"1\"").json(&json!({})))
            .await;
        assert_eq!(
            said.json()["faults"][0]["code"],
            "header_not_taken",
            "{name}"
        );
    }
    let said = there.api.request(&Method::GET, &there.path(""), &key);
    let said = there.api.send(said.json(&json!({ "x": 1 }))).await;
    assert_eq!(said.json()["faults"][0]["code"], "field_unknown");
    assert_eq!(there.rows().await, before);
}

/// The customer and its people as the key sees them, and no address that was not shown to be theirs (R43).
#[tokio::test]
async fn the_key_is_told_of_the_people_who_have_the_app_and_no_more() {
    let there = There::start().await;
    let a = &there.api.fixture.a;
    let key = there.app_key().await;
    let seen = there.api.get(&there.path(""), &key).await.good();
    assert_eq!(
        seen,
        json!({ "id": there.id.to_string(), "title": "Lakeside Bakery", "their_id": "shop-7" })
    );
    let none = there.api.get(&there.path("/people"), &key).await.good();
    assert_eq!(none["items"], json!([]));

    // Robin by name with a role, Sam through a group, which the organization gave.
    let group = "a1b2c3d4-0000-4000-8000-000000000001";
    for sql in [
        format!(
            "INSERT INTO groups (organization_id, id, name, title) VALUES ('{customer}', '{group}', 'bakers', 'Bakers')"
            , customer = there.id
        ),
        format!(
            "INSERT INTO group_members (organization_id, group_id, membership_id) VALUES ('{}', '{group}', '{}')",
            there.id, there.sam.as_uuid()
        ),
        format!(
            "INSERT INTO access (organization_id, id, app_id, group_id) VALUES ('{}', gen_random_uuid(), '{}', '{group}')",
            there.id, a.app
        ),
        format!(
            "INSERT INTO access (organization_id, id, app_id, membership_id, role_id)
            VALUES ('{}', gen_random_uuid(), '{}', '{}', '{}')",
            there.id, a.app, there.robin.as_uuid(), a.app_role.as_uuid()
        ),
        format!(
            "INSERT INTO subjects (organization_id, person_id, subject) VALUES ('{}', '{}', 'b1b2c3d4-0000-4000-8000-000000000002')
            ON CONFLICT (organization_id, person_id) DO NOTHING",
            a.organization, a.member.person.as_uuid()
        ),
    ] {
        there.api.fixture.database.run(sql).await;
    }
    // What a sign-in to the app would tell it.
    let subject = format!(
        "SELECT app_calls('{}', '{}', '{}')",
        a.organization,
        a.app,
        a.member.person.as_uuid()
    );
    let subject = there.api.fixture.database.value(subject).await;
    let role = format!(
        "SELECT key::text FROM roles WHERE id = '{}'",
        a.app_role.as_uuid()
    );
    let role = there.api.fixture.database.value(role).await;
    let people = there.api.get(&there.path("/people"), &key).await.good();
    let by_name = |name: &str| {
        let found = people["items"].as_array().unwrap().iter();
        let mut found = found.filter(|one| one["name"] == name);
        found.next().unwrap().clone()
    };
    assert_eq!(
        by_name("Robin Baker"),
        json!({
            "membership": there.robin.to_string(), "name": "Robin Baker", "subject": subject,
            "address": "member-a@example.com", "roles": [role], "by_name": true, "by_group": false,
        })
    );
    let sam = by_name("Sam Cole");
    assert_eq!(sam["address"], json!(null));
    assert_eq!(sam["subject"], json!(null));
    assert_eq!(
        (&sam["by_name"], &sam["by_group"]),
        (&json!(false), &json!(true))
    );
    assert!(
        !people.to_string().contains("written.example.com"),
        "{people}"
    );
    assert_eq!(people["items"].as_array().unwrap().len(), 2);

    let first = there
        .api
        .get(&there.path("/people?limit=1"), &key)
        .await
        .good();
    let next = first["next"].as_str().unwrap();
    let rest = there
        .api
        .get(&there.path(&format!("/people?limit=1&after={next}")), &key)
        .await
        .good();
    assert_eq!(rest["next"], json!(null));
    assert_eq!(rest["invitations"], json!([]));
    assert_ne!(
        first["items"][0]["membership"],
        rest["items"][0]["membership"]
    );
}

/// An invitation by the key, and one for somebody who belongs there already: the answers are alike.
#[tokio::test]
async fn an_invitation_by_the_key_brings_the_app_and_answers_alike() {
    let there = There::start().await;
    let a = &there.api.fixture.a;
    let key = there.app_key().await;
    let invite = there.path("/invitations");
    let role = a.app_role.as_uuid().to_string();
    let name = format!("SELECT key::text FROM roles WHERE id = '{role}'");
    let name = there.api.fixture.database.value(name).await;

    let body = json!({ "address": "new@example.com", "role": role });
    let first = there.api.post(&invite, body.clone(), &key).await.good();
    assert_eq!(first, json!({ "address": "new@example.com", "role": name }));
    assert_eq!(there.api.post(&invite, body, &key).await.good(), first);
    let letters =
        "SELECT count(*) FROM jobs WHERE organization_id = '{customer}' AND kind = 'send_mail'";
    assert_eq!(there.count(letters).await, "1");
    let listed = there.api.get(&there.path("/people"), &key).await.good();
    // The first owner's invitation brings the app too.
    let owner = json!({ "address": "owner@example.com", "role": null });
    assert_eq!(listed["invitations"], json!([owner, first]));
    // A plain member, by nobody who is there.
    let invitation = "SELECT concat_ws(' ', r.key, made_by_agent IS NULL, made_with IS NULL, gives_app IS NOT NULL)
        FROM invitations i JOIN roles r ON r.id = i.role_id
        WHERE i.organization_id = '{customer}' AND i.address = 'new@example.com'";
    assert_eq!(there.count(invitation).await, "member t t t");
    let logged = "SELECT concat_ws(' ', actor, details -> 'by_app' ->> 'name') FROM audit_log
        WHERE organization_id = '{customer}' AND kind = 'invitation_made' AND details ->> 'address' = 'new@example.com'";
    assert_eq!(there.count(logged).await, "system wiki");
    // The customer's own list says the same as its log.
    let (_, theirs) = key_of(&there.api, there.id, None, Role::Admin).await;
    let list = format!("/api/v1/organizations/{}/invitations", there.id);
    let list = there.api.get(&list, &theirs).await.good();
    let by = |address: &str| {
        let mut all = list["items"].as_array().unwrap().iter();
        let one = all.find(|one| one["address"] == address).unwrap();
        (one["made_by"].clone(), one["by_app"]["name"].clone())
    };
    let nobody = |kind: &str| json!({ "kind": kind, "id": null, "name": null });
    assert_eq!(by("new@example.com"), (nobody("system"), json!("wiki")));
    assert_eq!(by("owner@example.com"), (nobody("operator"), json!(null)));
    let of_maker = format!(
        "SELECT concat_ws(' ', actor, key_id IS NOT NULL, details::text) FROM audit_log
        WHERE organization_id = '{}' AND kind = 'customer_invited'",
        a.organization
    );
    let of_maker = there.api.fixture.database.value(of_maker).await;
    assert!(of_maker.starts_with("agent t "), "{of_maker}");
    assert!(!of_maker.contains("new@example.com"), "{of_maker}");

    // For somebody who is there, the same shape, and no letter.
    let body = json!({ "address": "member-a@example.com", "role": role });
    let answered = there.api.post(&invite, body, &key).await.good();
    assert_eq!(
        answered,
        json!({ "address": "member-a@example.com", "role": name })
    );
    assert_eq!(there.count(letters).await, "1");
    let listed = there.api.get(&there.path("/people"), &key).await.good();
    assert_eq!(listed["items"][0]["roles"], json!([name]));
}

/// Giving and taking by name, and nothing that comes through a group.
#[tokio::test]
async fn the_key_gives_and_takes_what_is_by_name() {
    let there = There::start().await;
    let a = &there.api.fixture.a;
    let key = there.app_key().await;
    let robin = there.path(&format!("/people/{}", there.robin));
    let role = a.app_role.as_uuid().to_string();
    let name = format!("SELECT key::text FROM roles WHERE id = '{role}'");
    let name = there.api.fixture.database.value(name).await;

    let put = |body: Value| Asked {
        path: robin.clone(),
        body: Some(body),
        version: None,
    };
    let given = there
        .api
        .ask(&Method::PUT, &put(json!({ "role": role })), &key)
        .await
        .good();
    assert_eq!(given["roles"], json!([name]));
    let plain = there
        .api
        .ask(&Method::PUT, &put(json!({})), &key)
        .await
        .good();
    assert_eq!(
        (&plain["roles"], &plain["by_name"]),
        (&json!([]), &json!(true))
    );
    let grants = "SELECT count(*) FROM access WHERE organization_id = '{customer}'";
    assert_eq!(there.count(grants).await, "1");

    let delete = Asked {
        path: robin.clone(),
        body: None,
        version: None,
    };
    let gone = there.api.ask(&Method::DELETE, &delete, &key).await;
    assert_eq!((gone.status, gone.text.as_str()), (204, ""));
    assert_eq!(there.count(grants).await, "0");
    let again = there.api.ask(&Method::DELETE, &delete, &key).await;
    assert_eq!(again.problem(), "access_not_found");
    let log = "SELECT string_agg(concat_ws(' ', kind, actor, details -> 'by_app' ->> 'name'), ', ' ORDER BY at, id)
        FROM audit_log WHERE organization_id = '{customer}' AND kind LIKE 'access_%'";
    assert_eq!(
        there.count(log).await,
        "access_given system wiki, access_given system wiki, access_taken system wiki, access_taken system wiki"
    );
    // What the key took, it may give back.
    there
        .api
        .ask(&Method::PUT, &put(json!({})), &key)
        .await
        .good();

    let group = "a1b2c3d4-0000-4000-8000-000000000001";
    for sql in [
        format!(
            "INSERT INTO groups (organization_id, id, name, title) VALUES ('{}', '{group}', 'bakers', 'Bakers')",
            there.id
        ),
        format!(
            "INSERT INTO group_members (organization_id, group_id, membership_id) VALUES ('{}', '{group}', '{}')",
            there.id,
            there.robin.as_uuid()
        ),
        format!(
            "INSERT INTO access (organization_id, id, app_id, group_id) VALUES ('{}', gen_random_uuid(), '{}', '{group}')",
            there.id, a.app
        ),
    ] {
        there.api.fixture.database.run(sql).await;
    }
    let before = there.rows().await;
    let refused = there.api.ask(&Method::DELETE, &delete, &key).await;
    assert_eq!(
        (refused.status, refused.problem().as_str()),
        (409, "access_through_group")
    );
    assert_eq!(there.rows().await, before);
}

/// Refusal R58: neither who waits for a yes at the customer nor, while new people wait, somebody new gets past
/// an admin there by the app's key.
#[tokio::test]
async fn the_key_goes_past_neither_a_wait_nor_a_no() {
    let there = There::start().await;
    let a = &there.api.fixture.a;
    let key = there.app_key().await;
    let invite = there.path("/invitations");
    let robin = there.path(&format!("/people/{}", there.robin));
    let waits = format!(
        "SET session_replication_role = replica;
        INSERT INTO sign_ups (organization_id, app_id, into_organization_id, on_since, waits)
        VALUES ('{}', '{}', '{}', now(), true) ON CONFLICT (organization_id, app_id)
            DO UPDATE SET into_organization_id = excluded.into_organization_id, on_since = now(), waits = true;
        UPDATE memberships SET is_stranger = true WHERE id = '{}'",
        a.organization,
        a.app,
        there.id,
        there.robin.as_uuid()
    );
    there.api.fixture.database.run(waits).await;
    let before = there.rows().await;

    let put = Asked {
        path: robin,
        body: Some(json!({})),
        version: None,
    };
    let given = there.api.ask(&Method::PUT, &put, &key).await;
    assert_eq!(given.problem(), "their_admin_decides");
    for address in ["member-a@example.com", "new@example.com"] {
        let body = json!({ "address": address });
        let invited = there.api.post(&invite, body, &key).await;
        assert_eq!(invited.problem(), "their_admin_decides", "{address}");
    }
    assert_eq!(there.rows().await, before);
}

/// Refusal R58: who asks an admin there for the app, or was told no, gets it by the app's key in neither way.
#[tokio::test]
async fn the_key_does_not_give_what_an_admin_there_has_to_say() {
    let there = There::start().await;
    let a = &there.api.fixture.a;
    let key = there.app_key().await;
    let id = AccessRequestId::new();
    let asks = format!(
        "INSERT INTO access_requests
            (organization_id, id, app_id, membership_id, person_id, created_at, expires_at)
        VALUES ('{}', '{}', '{}', '{}', '{}', now(), now() + interval '9 days')",
        there.id,
        id.as_uuid(),
        a.app,
        there.robin.as_uuid(),
        a.member.person.as_uuid()
    );
    there.api.fixture.database.run(asks).await;
    for told_no in [false, true] {
        if told_no {
            let (by, no) = (Acting::operator(there.id), Answer::No { reason: None });
            let now = OffsetDateTime::now_utc();
            let answered = there
                .api
                .fixture
                .store
                .answer_access_request(&by, id, &no, now);
            answered.await.unwrap();
        }
        let before = there.rows().await;
        let put = Asked {
            path: there.path(&format!("/people/{}", there.robin)),
            body: Some(json!({})),
            version: None,
        };
        let given = there.api.ask(&Method::PUT, &put, &key).await;
        assert_eq!(given.problem(), "their_admin_decides", "{told_no}");
        let body = json!({ "address": "member-a@example.com" });
        let invited = there
            .api
            .post(&there.path("/invitations"), body, &key)
            .await;
        assert_eq!(invited.problem(), "their_admin_decides", "{told_no}");
        assert_eq!(there.rows().await, before, "{told_no}");
    }
}

/// Refusals R43 and R58: whom an admin of the customer invites to the app is not the key's to read, nor the address
/// that they wrote down.
#[tokio::test]
async fn the_key_does_not_read_whom_an_admin_there_invited_to_the_app() {
    let there = There::start().await;
    let app = there.api.fixture.a.app.to_string();
    let key = there.app_key().await;
    let admin = key_of(&there.api, there.id, None, Role::Admin).await.1;
    let theirs = format!("/api/v1/organizations/{}/invitations", there.id);
    let body = json!({ "address": "kim@written.example.com", "app": app });
    there.api.post(&theirs, body, &admin).await.good();
    let people = there.api.get(&there.path("/people"), &key).await.good();
    let owner = json!({ "address": "owner@example.com", "role": null });
    assert_eq!(people["invitations"], json!([owner]));
    let body = json!({ "address": "kim@written.example.com" });
    let same = there
        .api
        .post(&there.path("/invitations"), body, &key)
        .await;
    assert_eq!(same.problem(), "their_admin_decides", "{}", same.text);
}

/// Refusal R58: what an admin there ended, the app's key does not invite again, be it theirs or the key's own,
/// until an admin there invites that address again. One that ran out by itself does not stop it.
#[tokio::test]
async fn the_key_invites_nobody_again_whose_invitation_an_admin_there_ended() {
    let there = There::start().await;
    let app = there.api.fixture.a.app.to_string();
    let key = there.app_key().await;
    let admin = key_of(&there.api, there.id, None, Role::Admin).await.1;
    let theirs = format!("/api/v1/organizations/{}/invitations", there.id);
    let invite = there.path("/invitations");
    for (address, by_the_key, with_the_app) in [
        ("key@example.com", true, true),
        ("with@example.com", false, true),
        ("without@example.com", false, false),
    ] {
        let body = json!({ "address": address });
        if by_the_key {
            there.api.post(&invite, body.clone(), &key).await.good();
        } else {
            let mut body = body.clone();
            if with_the_app {
                body["app"] = json!(app);
            }
            there.api.post(&theirs, body, &admin).await.good();
        }
        let open = there.api.get(&theirs, &admin).await.good();
        let open = open["items"].as_array().unwrap();
        let one = open.iter().find(|one| one["address"] == address).unwrap();
        let one = format!("{theirs}/{}", one["id"].as_str().unwrap());
        let ended = there.api.request(&Method::DELETE, &one, &admin);
        there.api.send(ended).await.good();
        let before = there.rows().await;
        let again = there.api.post(&invite, body.clone(), &key).await;
        assert_eq!(again.problem(), "their_admin_decides", "{address}");
        assert_eq!(there.rows().await, before, "{address}");
        // Their own new one lifts that. Once it has run out, the key may invite, and after that one too.
        there.api.post(&theirs, body.clone(), &admin).await.good();
        for _ in 0..2 {
            run_out(&there, address).await;
            there.api.post(&invite, body.clone(), &key).await.good();
        }
    }
}

/// As though the time of every invitation to this address had passed.
async fn run_out(there: &There, address: &str) {
    let sql = format!(
        "DELETE FROM tries; UPDATE invitations SET expires_at = now() - interval '1 minute'
        WHERE address = '{address}' AND expires_at > now()"
    );
    there.api.fixture.database.run(sql).await;
}
