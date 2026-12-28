//! Where an app finds everything else, and the keys that it checks our tokens with.

use axum::Json;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use hallkeep_core::OidcAddresses;
use hallkeep_keys::Algorithm;
use hallkeep_visits::Failed;
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::claims::{ACR_VALUES, ALL, SCOPES};
use crate::problem::AppProblem;
use crate::token::GRANTS;
use crate::wanted::PROMPTS;
use crate::{App, Pages, Storage};

/// Keys are published for days before they sign, so nobody misses one by keeping these for an hour.
const KEPT: [(header::HeaderName, &str); 1] = [(header::CACHE_CONTROL, "public, max-age=3600")];

fn described(issuer: &str) -> Value {
    let addresses = OidcAddresses::of(issuer);
    json!({
        "issuer": issuer,
        "authorization_endpoint": addresses.authorization,
        "token_endpoint": addresses.token,
        "userinfo_endpoint": addresses.userinfo,
        "jwks_uri": addresses.keys,
        "scopes_supported": SCOPES,
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": GRANTS,
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": [Algorithm::default().as_str()],
        "token_endpoint_auth_methods_supported":
            ["client_secret_basic", "client_secret_post", "none"],
        "code_challenge_methods_supported": ["S256"],
        "revocation_endpoint": addresses.revocation,
        "revocation_endpoint_auth_methods_supported":
            ["client_secret_basic", "client_secret_post", "none"],
        "introspection_endpoint": addresses.introspection,
        "introspection_endpoint_auth_methods_supported":
            ["client_secret_basic", "client_secret_post"],
        "end_session_endpoint": addresses.sign_out,
        "backchannel_logout_supported": true,
        "backchannel_logout_session_supported": true,
        "prompt_values_supported": PROMPTS,
        "acr_values_supported": ACR_VALUES,
        "claim_types_supported": ["normal"],
        "claims_supported": ALL,
        "claims_parameter_supported": true,
        "request_parameter_supported": false,
        "request_uri_parameter_supported": false,
        "authorization_response_iss_parameter_supported": true,
    })
}

pub async fn document<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
) -> Result<Response, AppProblem> {
    let issuer = app.issuer().await?.ok_or(AppProblem::NotSetUp)?;
    Ok((KEPT, Json(described(&issuer))).into_response())
}

pub async fn keys<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
) -> Result<Response, AppProblem> {
    let now = OffsetDateTime::now_utc();
    let keys = match app.keys(now) {
        Err(_) if app.issuer().await?.is_none() => return Err(AppProblem::NotSetUp),
        keys => keys?,
    };
    let keys = keys.published.jwks(now).map_err(Failed::new)?;
    Ok((KEPT, Json(keys)).into_response())
}
