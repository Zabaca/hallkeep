//! What an authentik answers, as far as it is asked, and as much of its database as is read.

use std::sync::{Arc, Mutex};

use hallkeep_store::testing::{TestDatabase, TestLogin};
use serde_json::{Value, json};
use uuid::Uuid;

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
                "sub_mode": "hashed_user_id", "logout_uri": "", "logout_method": "backchannel",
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
                let mut told = json!({ "sub": who["uid"] });
                if who["is_told_by_login"] == true {
                    told["preferred_username"] = who["username"].clone();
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
