//! A company as an authentik may hold it: 200 people, groups in groups, 14 apps, and what is awkward to
//! move. All of it is made over authentik's own API.

use std::collections::BTreeMap;
use std::time::Duration;

use futures_util::future::join_all;
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};

pub const PEOPLE: usize = 200;

/// Each group, with those above it. Whoever is in one is there also in all above it.
const GROUPS: [(&str, &[&str]); 7] = [
    ("Staff", &[]),
    ("Clinic", &["Staff"]),
    ("Surgery", &["Clinic"]),
    ("Office", &["Staff"]),
    // Two above it.
    ("Reception", &["Clinic", "Office"]),
    ("Accounts", &["Office"]),
    ("Contractors", &[]),
];

pub struct Person {
    pub login: String,
    pub address: String,
    pub kind: &'static str,
    pub disabled: bool,
    pub group: Option<&'static str>,
}

impl Person {
    /// Whether they are in a group, or in one below it.
    pub fn is_in(&self, group: &str) -> bool {
        fn below(this: &str, group: &str) -> bool {
            let above = GROUPS.iter().find(|(name, _)| *name == this).unwrap().1;
            this == group || above.iter().any(|above| below(above, group))
        }
        self.group.is_some_and(|own| below(own, group))
    }
}

/// All 200, the awkward ones first.
pub fn company() -> Vec<Person> {
    let person = |number: usize| {
        let groups = GROUPS.map(|(name, _)| name);
        Person {
            login: format!("person{number:03}"),
            address: format!("person{number:03}@example.com"),
            kind: "internal",
            disabled: false,
            // One of eight is in none.
            group: groups.get(number % 8).copied(),
        }
    };
    let mut people: Vec<_> = (0..PEOPLE).map(person).collect();
    // Two with one address, but for how it is written.
    people[1].address = "Robin@example.com".to_owned();
    people[2].address = "robin@example.com".to_owned();
    // In a group that opens much, and cannot sign in.
    people[3].disabled = true;
    people[4].address = String::new();
    people[6].kind = "service_account";
    people[7].kind = "external";
    people
}

pub struct App {
    pub name: &'static str,
    /// "any" or "all" of what is bound to it.
    mode: &'static str,
    connection: Connection,
    bound: &'static [Bound],
    /// What authentik answers when it is asked. It asks neither whether somebody can sign in nor what the
    /// app's flow does.
    pub authentik_says: fn(&Person) -> bool,
    /// Whether nobody can open it here, whatever that is, because of what it rests on.
    pub for_nobody: bool,
}

enum Connection {
    None,
    /// How it knows people, and where they are sent back to, some of it as a pattern.
    Oidc(&'static str, &'static [(&'static str, &'static str)]),
    /// OpenID Connect that may be used for these grants alone, none of which is a page to sign in on.
    Grants(&'static [&'static str]),
    /// Through a flow that turns everybody away.
    Guarded,
    Saml,
    Proxy,
    Ldap,
}

enum Bound {
    Group(&'static str),
    NotGroup(&'static str),
    Person(&'static str),
    /// A policy written as code.
    Code(&'static str),
    /// Judged there and not counted. 2026.8 has no such thing.
    DryRun(&'static str),
    /// Turned off.
    Off(&'static str),
}

/// Made of what somebody is called, which no list of groups shows.
const EVEN: &str = "return request.user.username[-1] in \"02468\"";

fn is_even(person: &Person) -> bool {
    person.login.ends_with(['0', '2', '4', '6', '8'])
}

pub const APPS: [App; 14] = [
    App {
        name: "wiki",
        mode: "any",
        connection: Connection::Oidc(
            "hashed_user_id",
            &[("strict", "https://wiki.example.com/callback")],
        ),
        bound: &[Bound::Group("Clinic"), Bound::Person("person007")],
        authentik_says: |person| person.is_in("Clinic") || person.login == "person007",
        for_nobody: false,
    },
    // Open to all, a program and a contractor too.
    App {
        name: "handbook",
        mode: "any",
        connection: Connection::Oidc(
            "user_email",
            &[
                ("strict", "https://handbook.example.com/callback"),
                ("regex", r"https://.*\.handbook\.example\.com/callback"),
            ],
        ),
        bound: &[],
        authentik_says: |_| true,
        for_nobody: false,
    },
    App {
        name: "payroll",
        mode: "any",
        connection: Connection::Oidc("user_id", &[("strict", "https://payroll.example.com/in")]),
        bound: &[Bound::Code(EVEN)],
        authentik_says: is_even,
        for_nobody: true,
    },
    // Some could open it whatever the code says.
    App {
        name: "charts",
        mode: "any",
        connection: Connection::Oidc("user_uuid", &[("strict", "https://charts.example.com/in")]),
        bound: &[Bound::Group("Surgery"), Bound::Code(EVEN)],
        authentik_says: |person| person.is_in("Surgery") || is_even(person),
        for_nobody: true,
    },
    App {
        name: "rota",
        mode: "any",
        connection: Connection::Proxy,
        bound: &[Bound::Group("Office")],
        authentik_says: |person| person.is_in("Office"),
        for_nobody: false,
    },
    App {
        name: "ledger",
        mode: "any",
        connection: Connection::Saml,
        bound: &[Bound::Group("Accounts")],
        authentik_says: |person| person.is_in("Accounts"),
        for_nobody: false,
    },
    // Only reception is in both.
    App {
        name: "front-desk",
        mode: "all",
        connection: Connection::Oidc(
            "user_username",
            &[("strict", "https://desk.example.com/in")],
        ),
        bound: &[Bound::Group("Clinic"), Bound::Group("Office")],
        authentik_says: |person| person.is_in("Clinic") && person.is_in("Office"),
        for_nobody: false,
    },
    App {
        name: "lounge",
        mode: "any",
        connection: Connection::None,
        bound: &[Bound::NotGroup("Contractors")],
        authentik_says: |person| !person.is_in("Contractors"),
        for_nobody: false,
    },
    // What is bound to it counts for nothing, so it is open to all.
    App {
        name: "archive",
        mode: "all",
        connection: Connection::Oidc("user_upn", &[("strict", "https://archive.example.com/in")]),
        bound: &[Bound::DryRun("Accounts"), Bound::Off("Surgery")],
        authentik_says: |_| true,
        for_nobody: false,
    },
    // authentik says yes, and nobody gets in.
    App {
        name: "vault",
        mode: "any",
        connection: Connection::Guarded,
        bound: &[Bound::Group("Staff")],
        authentik_says: |person| person.is_in("Staff"),
        for_nobody: true,
    },
    // authentik says yes to everybody, and its sign-in page no.
    App {
        name: "courier",
        mode: "any",
        connection: Connection::Grants(&["client_credentials"]),
        bound: &[],
        authentik_says: |_| true,
        for_nobody: true,
    },
    App {
        name: "kiosk",
        mode: "any",
        connection: Connection::Grants(&["urn:ietf:params:oauth:grant-type:device_code"]),
        bound: &[Bound::Group("Office")],
        authentik_says: |person| person.is_in("Office"),
        for_nobody: true,
    },
    App {
        name: "scanner",
        mode: "any",
        connection: Connection::Ldap,
        bound: &[Bound::Group("Surgery")],
        authentik_says: |person| person.is_in("Surgery"),
        for_nobody: false,
    },
    App {
        name: "x-rays",
        mode: "all",
        connection: Connection::Oidc(
            "hashed_user_id",
            &[("strict", "https://xray.example.com/in")],
        ),
        bound: &[Bound::Group("Staff"), Bound::Code(EVEN)],
        authentik_says: |person| person.is_in("Staff") && is_even(person),
        for_nobody: true,
    },
];

/// What a program says that runs inside authentik.
fn inside(program: &str) -> String {
    let server = std::env::var("HALLKEEP_TEST_AUTHENTIK_SERVER").expect("the script sets this");
    let ran = std::process::Command::new("docker")
        .args(["exec", &server, "ak", "shell", "-c", program])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout).into_owned();
    let last = String::from_utf8_lossy(&ran.stderr);
    let last: Vec<_> = last.lines().rev().take(20).collect();
    assert!(ran.status.success(), "{said} {last:?}");
    said
}

/// The authentik that scripts/test-authentik started, with the right to do everything.
pub struct Authentik {
    http: Client,
    pub at: String,
    pub token: String,
}

impl Authentik {
    /// Waits until it answers. The first time it sets up its database.
    pub async fn started() -> Self {
        let set = |name| std::env::var(name).expect("scripts/test-authentik sets this");
        let limit = Duration::from_secs(60);
        let this = Self {
            http: Client::builder().timeout(limit).build().unwrap(),
            at: set("HALLKEEP_TEST_AUTHENTIK"),
            token: set("HALLKEEP_TEST_AUTHENTIK_TOKEN"),
        };
        for _ in 0..300 {
            let me = this.request(Method::GET, "core/users/me/").send().await;
            // Its worker makes the flows, after the server answers.
            if me.is_ok_and(|me| me.status().is_success()) && this.flows().await.len() == 3 {
                return this;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        panic!("authentik has not started after five minutes");
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let request = self
            .http
            .request(method, format!("{}/api/v3/{path}", self.at));
        request.bearer_auth(&self.token)
    }

    pub async fn get(&self, path: &str) -> Value {
        // It has said once, after some thousand questions, that it is not there, and nothing in its log says why.
        for again in 0..6 {
            let answer = self.request(Method::GET, path).send().await.unwrap();
            if answer.status() != StatusCode::SERVICE_UNAVAILABLE {
                assert!(answer.status().is_success(), "{path}: {}", answer.status());
                return answer.json().await.unwrap();
            }
            println!("{path}: authentik is not there, try {again}");
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        panic!("{path}: authentik was not there for half a minute");
    }

    /// What was made.
    pub async fn make(&self, path: &str, body: Value) -> Value {
        let request = self.request(Method::POST, path).json(&body);
        let answer = request.send().await.unwrap();
        let status = answer.status();
        let text = answer.text().await.unwrap();
        assert!(status.is_success(), "{path} with {body}: {status} {text}");
        serde_json::from_str(&text).unwrap()
    }

    /// Those of its own flows that a connection names.
    async fn flows(&self) -> BTreeMap<&'static str, Value> {
        let listed = self.get("flows/instances/?page_size=100").await;
        let wanted = [
            "default-authentication-flow",
            "default-provider-authorization-implicit-consent",
            "default-provider-invalidation-flow",
        ];
        let listed = listed["results"].as_array().unwrap();
        let found = wanted.into_iter().filter_map(|slug| {
            let flow = listed.iter().find(|flow| flow["slug"] == slug)?;
            Some((slug, flow["pk"].clone()))
        });
        found.collect()
    }

    /// The numbers it gave the people, in their order.
    pub async fn fill(&self, people: &[Person]) -> Vec<i64> {
        let mut groups: BTreeMap<&'static str, Value> = BTreeMap::new();
        for (name, above) in GROUPS {
            let above: Vec<Value> = above.iter().map(|above| groups[above].clone()).collect();
            let body = json!({ "name": name, "parents": above });
            groups.insert(name, self.make("core/groups/", body).await["pk"].clone());
        }
        let mut ids = Vec::new();
        for person in people {
            let group = person.group.map(|group| groups[group].clone());
            let body = json!({
                "username": person.login, "name": person.login, "email": person.address,
                "type": person.kind, "is_active": !person.disabled,
                "groups": group.into_iter().collect::<Vec<_>>(),
            });
            let made = self.make("core/users/", body).await;
            ids.push(made["pk"].as_i64().unwrap());
        }
        for app in &APPS {
            self.add(app, &groups, people, &ids).await;
        }
        ids
    }

    /// The token of a program that is no superuser.
    pub async fn token_of_another(&self) -> String {
        let person = json!({ "username": "reader", "name": "reader", "type": "service_account" });
        let person = self.make("core/users/", person).await["pk"].clone();
        let token = json!({ "identifier": "reader", "intent": "api", "user": person });
        self.make("core/tokens/", token).await;
        let token = self.get("core/tokens/reader/view_key/").await;
        token["key"].as_str().unwrap().to_owned()
    }

    /// Whether an app that nothing is bound to is open to everybody.
    pub async fn open_without_bindings(&self, open: bool) {
        let mut flags = self.get("admin/settings/").await["flags"].clone();
        flags["core_default_app_access"] = json!(open);
        let request = self.request(Method::PATCH, "admin/settings/");
        let set = request.json(&json!({ "flags": flags })).send().await;
        assert!(set.unwrap().status().is_success());
    }

    /// Turns off that people write their own details, as docs/moving asks for, and waits until all of its
    /// processes have it.
    #[allow(dead_code, reason = "only the move needs it")]
    pub async fn nobody_writes_their_own(&self) {
        let off = ["change_email", "change_username", "change_name"];
        let off = off.map(|what| (format!("default_user_{what}"), json!(false)));
        let off = Value::Object(off.clone().into_iter().collect());
        self.change("admin/settings/", off.clone()).await;
        let mut agreed = 0;
        for _ in 0..180 {
            let answers = join_all((0..8).map(|_| self.get("admin/settings/"))).await;
            let has = |answer: &Value| {
                let mut set = off.as_object().unwrap().iter();
                set.all(|(name, value)| answer[name] == *value)
            };
            agreed = if answers.iter().all(has) {
                agreed + 1
            } else {
                0
            };
            if agreed == 30 {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        panic!("the setting does not hold after three minutes");
    }

    /// Waits until it says so of somebody and an app. After a setting changed, one of its processes still
    /// answers by the old one for some seconds while another has the new one, so all have to agree a while.
    pub async fn settles_on(&self, says: bool, app: &str, person: i64) {
        let mut agreed = 0;
        for _ in 0..180 {
            let answers = join_all((0..8).map(|_| self.says(app, person))).await;
            let all = answers.iter().all(|answer| *answer == says);
            agreed = if all { agreed + 1 } else { 0 };
            if agreed == 30 {
                return;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        panic!("the setting does not hold after three minutes");
    }

    pub async fn remove_brands(&self) {
        for brand in self.get("core/brands/").await["results"]
            .as_array()
            .unwrap()
        {
            let path = format!("core/brands/{}/", brand["brand_uuid"].as_str().unwrap());
            let gone = self.request(Method::DELETE, &path).send().await.unwrap();
            assert!(gone.status().is_success());
        }
    }

    /// Has code of ours decide what an app is told: one id for all, and what they are called.
    pub async fn tell_by_code(&self, app: &str) {
        let code =
            "return {\"sub\": \"one-for-all\", \"preferred_username\": request.user.username}";
        let mapping = json!({ "name": "By code", "scope_name": "openid", "expression": code });
        let mapping = self.make("propertymappings/provider/scope/", mapping).await;
        let app = self.get(&format!("core/applications/{app}/")).await;
        let path = format!("providers/oauth2/{}/", app["provider"]);
        let told = json!({ "property_mappings": [mapping["pk"]] });
        self.change(&path, told).await;
    }

    pub async fn set_attributes(&self, group: &str, attributes: Value) {
        let group = self.get(&format!("core/groups/?name={group}")).await["results"][0].clone();
        let path = format!("core/groups/{}/", group["pk"].as_str().unwrap());
        self.change(&path, json!({ "attributes": attributes }))
            .await;
    }

    pub async fn change(&self, path: &str, to: Value) {
        let request = self.request(Method::PATCH, path).json(&to);
        let status = request.send().await.unwrap().status();
        assert!(status.is_success(), "{path} with {to}: {status}");
    }

    /// To four people. Nobody here has a phone or a key to make them with.
    pub fn give_second_steps(&self) {
        let said = inside(
            "from authentik.core.models import User\n\
            from authentik.stages.authenticator_email.models import AuthenticatorEmailStage, EmailDevice\n\
            from authentik.stages.authenticator_static.models import StaticDevice\n\
            from authentik.stages.authenticator_totp.models import TOTPDevice\n\
            from authentik.stages.authenticator_webauthn.models import WebAuthnDevice\n\
            who = lambda login: User.objects.get(username=login)\n\
            TOTPDevice.objects.create(user=who('person010'), name='phone', confirmed=True)\n\
            StaticDevice.objects.create(user=who('person010'), name='codes', confirmed=True)\n\
            WebAuthnDevice.objects.create(user=who('person011'), name='key', confirmed=True, credential_id='x', public_key='x', sign_count=0, rp_id='authentik.example.com')\n\
            EmailDevice.objects.create(user=who('person012'), name='mail', confirmed=True, email='person012@example.com', stage=AuthenticatorEmailStage.objects.create(name='mail'))\n\
            TOTPDevice.objects.create(user=who('person013'), name='phone', confirmed=False)\n\
            print('GIVEN')",
        );
        assert!(said.lines().any(|line| line == "GIVEN"), "{said}");
    }

    pub async fn give_password(&self, person: i64, password: &str) {
        let path = format!("core/users/{person}/set_password/");
        let request = self
            .request(Method::POST, &path)
            .json(&json!({ "password": password }));
        let status = request.send().await.unwrap().status();
        assert!(status.is_success(), "{path}: {status}");
    }

    /// Writes a new name for somebody, as an admin there does.
    pub async fn rename(&self, person: i64, name: &str) {
        let path = format!("core/users/{person}/");
        self.change(&path, json!({ "name": name })).await;
    }

    #[allow(dead_code, reason = "only the move needs it")]
    pub async fn change_address(&self, person: i64, address: &str) {
        let path = format!("core/users/{person}/");
        self.change(&path, json!({ "email": address })).await;
    }

    /// Signs somebody in and sends in the page of their own settings with another name. Or an admin does it, by
    /// that name, while acting as them.
    pub fn renames_themselves(&self, login: &str, name: &str, admin: &str) {
        let program = include_str!("own_settings.py");
        let who = format!("LOGIN, NAME, ADMIN = '{login}', '{name}', '{admin}'");
        let said = inside(&format!("{who}\n{program}"));
        assert!(said.lines().any(|line| line == "RENAMED"), "{said}");
    }

    /// Makes a page to sign up on, and somebody who does. Their number.
    pub fn signs_up(&self, login: &str) -> i64 {
        let program = include_str!("sign_up.py");
        let said = inside(&format!("LOGIN = '{login}'\n{program}"));
        let number = said
            .lines()
            .find_map(|line| line.strip_prefix("SIGNED UP "));
        number.unwrap_or_else(|| panic!("{said}")).parse().unwrap()
    }

    /// Whether authentik takes these digits of an app now.
    pub fn takes_digits(&self, login: &str, digits: &str) -> bool {
        let said = inside(&format!(
            "from authentik.stages.authenticator_totp.models import TOTPDevice\n\
            device = TOTPDevice.objects.get(user__username='{login}', confirmed=True)\n\
            print('TAKEN' if device.verify_token('{digits}') else 'REFUSED')"
        ));
        said.lines().any(|line| line == "TAKEN")
    }

    async fn add(&self, app: &App, groups: &BTreeMap<&str, Value>, people: &[Person], ids: &[i64]) {
        let connection = self.connect(app).await;
        let body = json!({
            "name": app.name, "slug": app.name, "provider": connection,
            "policy_engine_mode": app.mode,
            "meta_launch_url": format!("https://{}.example.com/", app.name),
        });
        let made = self.make("core/applications/", body).await;
        for (order, bound) in app.bound.iter().enumerate() {
            let mut body = json!({ "target": made["pbm_uuid"], "order": order });
            match bound {
                Bound::Group(group) => body["group"] = groups[group].clone(),
                Bound::NotGroup(group) => {
                    body["group"] = groups[group].clone();
                    body["negate"] = json!(true);
                }
                Bound::Person(login) => {
                    let at = people.iter().position(|person| person.login == *login);
                    body["user"] = json!(ids[at.unwrap()]);
                }
                Bound::Code(code) => {
                    let policy =
                        json!({ "name": format!("{} by code", app.name), "expression": code });
                    body["policy"] = self.make("policies/expression/", policy).await["pk"].clone();
                }
                Bound::DryRun(_) if !self.has_dry_runs().await => continue,
                Bound::DryRun(group) => {
                    body["group"] = groups[group].clone();
                    body["dry_run"] = json!(true);
                }
                Bound::Off(group) => {
                    body["group"] = groups[group].clone();
                    body["enabled"] = json!(false);
                }
            }
            self.make("policies/bindings/", body).await;
        }
    }

    /// The number of what an app is connected by.
    async fn connect(&self, app: &App) -> Value {
        let flows = self.flows().await;
        let mut body = json!({
            "name": app.name,
            "authorization_flow": flows["default-provider-authorization-implicit-consent"],
            "invalidation_flow": flows["default-provider-invalidation-flow"],
        });
        let kind = match &app.connection {
            Connection::None => return Value::Null,
            Connection::Oidc(known_by, back) => {
                body["sub_mode"] = json!(known_by);
                body["grant_types"] = json!(["authorization_code", "refresh_token"]);
                let address =
                    |(mode, url): &(&str, &str)| json!({ "matching_mode": mode, "url": url });
                body["redirect_uris"] = back.iter().map(address).collect();
                "oauth2"
            }
            Connection::Grants(grants) => {
                body["grant_types"] = json!(grants);
                let back = format!("https://{}.example.com/in", app.name);
                body["redirect_uris"] = json!([{ "matching_mode": "strict", "url": back }]);
                "oauth2"
            }
            Connection::Guarded => {
                body["grant_types"] = json!(["authorization_code"]);
                body["authorization_flow"] = self.guarded(app).await;
                let back = "https://vault.example.com/in";
                body["redirect_uris"] = json!([{ "matching_mode": "strict", "url": back }]);
                "oauth2"
            }
            Connection::Saml => {
                body["acs_url"] = json!("https://ledger.example.com/saml");
                body["audience"] = json!("https://ledger.example.com");
                "saml"
            }
            Connection::Proxy => {
                body["mode"] = json!("forward_single");
                body["external_host"] = json!("https://rota.example.com");
                "proxy"
            }
            Connection::Ldap => {
                body["authorization_flow"] = flows["default-authentication-flow"].clone();
                "ldap"
            }
        };
        let made = self.make(&format!("providers/{kind}/"), body).await["pk"].clone();
        if kind == "proxy" {
            let host = "http://authentik.example.com";
            let outpost = json!({
                "name": "Outpost", "type": "proxy", "providers": [made], "config": { "authentik_host": host },
            });
            self.make("outposts/instances/", outpost).await;
        }
        made
    }

    /// Who comes back from its own sign-in page with a code, by app: each person who can sign in, and each
    /// app that is connected by OpenID Connect.
    pub fn lets_in(&self) -> BTreeMap<String, Vec<i64>> {
        let said = inside(include_str!("authorize.py"));
        let opens = said.lines().find_map(|line| line.strip_prefix("OPENS "));
        serde_json::from_str(opens.unwrap_or_else(|| panic!("{said}"))).unwrap()
    }

    /// Gives a group an app until tomorrow. Over the API that takes a licence of theirs.
    pub fn give_until_tomorrow(&self, app: &str, group: &str) {
        let said = inside(&format!(
            "from datetime import timedelta\nfrom django.utils.timezone import now\n\
            from authentik.core.models import Application, Group\nfrom authentik.policies.models import PolicyBinding\n\
            app, group = Application.objects.get(slug='{app}'), Group.objects.get(name='{group}')\n\
            PolicyBinding.objects.create(target=app, group=group, order=9, expiring=True, expires=now() + timedelta(days=1))\n\
            print('GIVEN')"
        ));
        assert!(said.lines().any(|line| line == "GIVEN"), "{said}");
    }

    pub fn take_what_ends(&self) {
        let said = inside(
            "from authentik.policies.models import PolicyBinding\n\
            print('TAKEN', PolicyBinding.objects.filter(expiring=True).delete()[0] > 0)",
        );
        assert!(said.lines().any(|line| line == "TAKEN True"), "{said}");
    }

    async fn has_dry_runs(&self) -> bool {
        let version = self.get("admin/version/").await;
        !version["version_current"]
            .as_str()
            .unwrap()
            .starts_with("2026.8.")
    }

    async fn guarded(&self, app: &App) -> Value {
        let flow = json!({
            "name": "Vault, closed", "slug": "vault-closed", "title": "Vault",
            "designation": "authorization", "authentication": "require_authenticated",
        });
        let flow = self.make("flows/instances/", flow).await;
        let policy =
            json!({ "name": format!("{} by its flow", app.name), "expression": "return False" });
        let policy = self.make("policies/expression/", policy).await;
        let bound = json!({
            "target": flow["policybindingmodel_ptr_id"], "order": 0, "policy": policy["pk"],
        });
        self.make("policies/bindings/", bound).await;
        flow["pk"].clone()
    }

    /// Its own answer on whether somebody can open an app.
    pub async fn says(&self, app: &str, person: i64) -> bool {
        let path = format!("core/applications/{app}/check_access/?for_user={person}");
        self.get(&path).await["passing"].as_bool().unwrap()
    }
}
