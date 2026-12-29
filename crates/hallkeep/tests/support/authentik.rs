//! What an authentik answers, as far as it is asked, and as much of its database as is read.

use std::sync::{Arc, Mutex};

use aws_lc_rs::digest::{SHA256, digest};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_keys::{RandomToken, TokenKind};
use hallkeep_store::testing::{TestDatabase, TestLogin};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Browser, Server};

/// As much of an authentik as is asked for, with these people, of whom those in the clinic can open the wiki.
/// Whoever `has_digits` shows them beside the password. Every question has to come with its token.
pub async fn an_authentik(people: Arc<Mutex<Value>>) -> String {
    let id = |number: u128| Uuid::from_u128(number).to_string();
    let (flow, clinic) = (id(1), id(2));
    let page = |results: Value| {
        let count = results.as_array().unwrap().len();
        json!({ "pagination": { "count": count, "next": 0 }, "results": results })
    };
    let answer = move |path: &str, query: &str| -> Value {
        let people = people.lock().unwrap().clone();
        let asked = query.rsplit('=').next().unwrap_or_default();
        match path {
            "core/users/me" => json!({ "user": { "is_superuser": true } }),
            "admin/version" => json!({ "version_current": "2026.11.1" }),
            "admin/settings" => json!({
                "default_user_change_email": false, "default_user_change_username": false, "default_user_change_name": false, "event_retention": "days=365", "flags": { "core_default_app_access": true },
            }),
            "core/users" => page(people),
            // Whoever `wrote_login` had another before, and saved this one themselves.
            "events/events" => {
                let is_of = |action: &str| {
                    !query.contains("action=") || query.contains(&format!("action={action}&"))
                };
                let people = people.as_array().unwrap().iter();
                let of_each = people.filter(|one| one["wrote_login"].is_string()).flat_map(|one| {
                    let entry = |id: u64, action: &str, at: &str, login: &Value, context: Value| {
                        json!({
                            "pk": Uuid::from_u128(u128::from(one["pk"].as_u64().unwrap() * 10 + id)),
                            "action": action, "created": at, "context": context, "app": "x",
                            "user": { "pk": one["pk"], "username": login, "email": one["email"] },
                        })
                    };
                    let wrote = json!({ "username": one["wrote_login"], "email": one["email"] });
                    [
                        entry(1, "login", "2026-06-02T09:00:00Z", &json!("before"), json!({})),
                        entry(2, "user_write", "2026-06-03T09:00:00Z", &json!("before"), wrote),
                    ]
                });
                let of_a_kind = of_each.filter(|one| is_of(one["action"].as_str().unwrap()));
                let is_of_a_model = query.contains("context_model_pk");
                page(of_a_kind.filter(|_| !is_of_a_model).collect())
            }
            "core/groups" => page(json!([{
                "pk": clinic, "name": "Clinic", "is_superuser": false, "parents": [], "attributes": {},
            }])),
            "core/applications" => page(json!([{
                "pk": id(3), "pbm_uuid": id(4), "name": "Wiki", "slug": "wiki",
                "policy_engine_mode": "any", "meta_launch_url": "", "backchannel_providers_obj": [],
                "provider_obj": {
                    "pk": 1, "verbose_name": "OAuth2/OpenID Provider", "property_mappings": [],
                    "meta_model_name": "authentik_providers_oauth2.oauth2provider",
                    "authentication_flow": flow, "authorization_flow": id(5),
                },
            }])),
            "policies/bindings" => page(json!([{
                "pk": id(6), "target": id(4), "policy": null, "group": clinic, "user": null,
                "negate": false, "enabled": true, "expiring": false, "expires": null,
            }])),
            "providers/oauth2" => page(json!([{
                "pk": 1, "client_type": "confidential", "client_id": "its-id",
                "client_secret": "its-secret-there", "grant_types": ["authorization_code"],
                "redirect_uris": [{
                    "matching_mode": "strict", "url": "https://wiki.example.com/back",
                    "redirect_uri_type": "authorization",
                }],
                "sub_mode": people[0].get("sub_mode").unwrap_or(&json!("hashed_user_id")), "logout_uri": "", "logout_method": "backchannel",
                "include_claims_in_id_token": true, "signing_key": id(9), "encryption_key": null,
                "issuer_mode": "per_provider", "jwt_federation_sources": [],
                "jwt_federation_providers": [],
            }])),
            "flows/instances" => page(json!([
                {
                    "pk": flow, "policybindingmodel_ptr_id": id(11), "name": "In", "slug": "sign-in",
                    "designation": "authentication", "authentication": "none", "policies": [],
                },
                {
                    "pk": id(5), "policybindingmodel_ptr_id": id(12), "name": "On", "slug": "go-on",
                    "designation": "authorization", "authentication": "require_authenticated",
                    "policies": [],
                },
            ])),
            "flows/bindings" => page(json!([{
                "pk": id(13), "policybindingmodel_ptr_id": id(14), "target": flow, "stage": id(15),
                "stage_obj": {
                    "name": "In", "verbose_name": "User Login Stage",
                    "meta_model_name": "authentik_stages_user_login.userloginstage",
                },
            }])),
            "core/applications/wiki/check_access" => {
                let mut all = people.as_array().unwrap().iter();
                let who = all
                    .find(|one| one["pk"] == asked.parse::<i64>().unwrap())
                    .unwrap();
                json!({ "passing": who["groups"] == json!([clinic]) })
            }
            "providers/oauth2/1/preview_user" => {
                let mut all = people.as_array().unwrap().iter();
                let who = all.find(|one| one["pk"].as_u64() == asked.parse().ok());
                let who = who.unwrap();
                let sub = match people[0]["sub_mode"].as_str() {
                    Some("user_username") => "username",
                    Some("user_email") => "email",
                    _ => "uid",
                };
                let mut told = json!({ "sub": who[sub] });
                if who["is_told_by_login"] == true {
                    // A mapping of the company's own can make it of anything.
                    let mapped = who.get("told_name").unwrap_or(&who["username"]);
                    told["preferred_username"] = mapped.clone();
                }
                if who["is_not_told"] == true {
                    told = json!({});
                }
                json!({ "preview": told })
            }
            "authenticators/admin/all" => {
                let mut all = people.as_array().unwrap().iter();
                let has = all.any(|one| {
                    one["pk"].as_u64() == asked.parse().ok() && one["has_digits"] == true
                });
                let digits = json!({
                    "type": "authentik_stages_authenticator_totp.TOTPDevice", "confirmed": true,
                });
                if has { json!([digits]) } else { json!([]) }
            }
            _ => page(json!([])),
        }
    };
    let app = axum::Router::new().fallback(move |request: axum::extract::Request| {
        let is_known = request
            .headers()
            .get("authorization")
            .is_some_and(|sent| sent == "Bearer open-sesame");
        let path = request.uri().path().trim_start_matches("/api/v3/");
        let said = answer(
            path.trim_end_matches('/'),
            request.uri().query().unwrap_or_default(),
        );
        let status = if is_known { 200 } else { 401 };
        async move {
            (
                axum::http::StatusCode::from_u16(status).unwrap(),
                axum::Json(said),
            )
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    at
}

/// Whoever is signed in with this browser opens an app that was brought, and the app asks who they are. It has been
/// given a secret of its own, as an admin would.
pub async fn an_app_is_told_of(server: &Server, browser: &mut Browser, app: &str) -> Value {
    let secret = RandomToken::new(TokenKind::AppSecret).unwrap();
    let hash = secret.hash();
    let hash: String = hash.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    let of = format!("app_id = (SELECT id FROM apps WHERE name = '{app}')");
    let is_set = format!(
        "UPDATE oidc_connections SET client_secret_hash = decode('{hash}', 'hex') WHERE {of}"
    );
    server.database.run(is_set).await;
    let about = format!(
        "SELECT client_id || ' ' || redirect_addresses[1] FROM oidc_connections WHERE {of}"
    );
    let about = server.database.value(&about).await;
    let (client, back) = about.split_once(' ').unwrap();
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let challenge = super::text(digest(&SHA256, verifier.as_bytes()).as_ref());
    let mut url = url::Url::parse(super::ISSUER).unwrap();
    url.query_pairs_mut().extend_pairs([
        ("client_id", client),
        ("redirect_uri", back),
        ("response_type", "code"),
        ("scope", "openid profile email"),
        ("state", "state"),
        ("nonce", "nonce"),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ]);
    let mut page = browser
        .get(&format!("/oauth/authorize?{}", url.query().unwrap()))
        .await;
    // Whoever came is asked once whether the address is theirs. They go on without saying so.
    if let Some((_, on)) = page.header("location").split_once("/address?") {
        let on = on.to_owned();
        let form = browser.get(&format!("/address?{on}")).await.form_token();
        let not_now = format!("/address/not-now?{on}");
        let not_now = browser.send_in(&not_now, &form, &[]).await;
        page = browser.get(&not_now.onward()).await;
    }
    let to = url::Url::parse(page.header("location")).unwrap();
    assert!(to.as_str().starts_with(back), "{to} {}", page.body);
    let code = to.query_pairs().find(|(name, _)| name == "code");
    let code = code.unwrap().1.into_owned();
    let basic = STANDARD.encode(format!("{client}:{}", secret.expose()));
    let mut caller = server
        .browser()
        .with("authorization", &format!("Basic {basic}"));
    let sent = [
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", back),
        ("code_verifier", verifier),
    ];
    let tokens = caller.send_form("/oauth/token", &sent).await;
    assert_eq!(tokens.status, 200, "{}", tokens.body);
    let bearer = format!("Bearer {}", tokens.json()["access_token"].as_str().unwrap());
    let told = server
        .browser()
        .with("authorization", &bearer)
        .get("/oauth/userinfo")
        .await;
    assert_eq!(told.status, 200, "{}", told.body);
    told.json()
}

/// Its database, with a login as docs/moving makes it.
pub struct ItsDatabase {
    there: TestDatabase,
    login: TestLogin,
}

impl ItsDatabase {
    pub const PASSWORD: &str = "only-for-tests";
    /// Of the apps that show digits.
    pub const KEY: &[u8; 20] = b"12345678901234567890";

    pub async fn create() -> Self {
        let login = TestLogin::create("CONNECTION LIMIT 1 VALID UNTIL 'tomorrow'").await;
        let there = TestDatabase::create().await;
        let tables = "SET search_path = public;
            CREATE TABLE authentik_core_user (id serial PRIMARY KEY, uuid uuid NOT NULL UNIQUE);
            CREATE TABLE authentik_stages_password_passworddevice (id serial PRIMARY KEY,
                user_id integer NOT NULL UNIQUE, password varchar(128) NOT NULL,
                password_change_date timestamptz NOT NULL, failed_attempts integer NOT NULL DEFAULT 0,
                locked_at timestamptz);
            CREATE TABLE authentik_stages_authenticator_totp_totpdevice (id serial PRIMARY KEY,
                user_id integer NOT NULL, confirmed boolean NOT NULL DEFAULT true, key varchar(80) NOT NULL,
                step smallint NOT NULL DEFAULT 30, t0 bigint NOT NULL DEFAULT 0,
                digits smallint NOT NULL DEFAULT 6);
            REVOKE CREATE ON SCHEMA public FROM PUBLIC;";
        there.run(tables).await;
        // The login itself is made above, so that it goes when the test is over.
        let made = include_str!("../../../../docs/moving/login-2026.11.sql");
        let made = made.replace("hallkeep_import", &login.name);
        let statements = made.split(';').filter(|one| !one.contains("CREATE ROLE"));
        let gives: Vec<_> = statements.collect();
        there.run(format!("BEGIN;{}", gives.join(";"))).await;
        Self { there, login }
    }

    /// The server that it is on has Hallkeep's database too, which can be shut and opened from this one.
    pub async fn run_beside(&self, sql: String) {
        self.there.run(sql).await;
    }

    /// Without its password, as whoever types it has to.
    pub fn address(&self) -> String {
        let mut address: url::Url = self.there.url_as(&self.login).parse().unwrap();
        address.set_password(None).unwrap();
        address.set_query(None);
        address.to_string()
    }

    /// Somebody's password there, chosen at this moment. Whoever is named twice has another one.
    pub async fn password(&self, person: u64, hash: &str, set_at: &str) {
        self.there
            .run(format!(
                "SET search_path = public;
                INSERT INTO authentik_core_user (id, uuid) VALUES ({person}, '{}') ON CONFLICT DO NOTHING;
                INSERT INTO authentik_stages_password_passworddevice (user_id, password, password_change_date)
                    VALUES ({person}, '{hash}', '{set_at}')
                    ON CONFLICT (user_id) DO UPDATE SET password = excluded.password,
                        password_change_date = excluded.password_change_date;",
                Uuid::from_u128(person.into())
            ))
            .await;
    }

    /// An app that shows digits by this key, in the place of any that they had.
    pub async fn digits(&self, person: u64, key: &[u8; 20]) {
        let key: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
        self.there
            .run(format!(
                "DELETE FROM public.authentik_stages_authenticator_totp_totpdevice WHERE user_id = {person};
                INSERT INTO public.authentik_stages_authenticator_totp_totpdevice (user_id, key)
                VALUES ({person}, '{key}')"
            ))
            .await;
    }
}
