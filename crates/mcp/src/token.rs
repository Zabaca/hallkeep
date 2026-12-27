//! Where the program of an agent that was let in gets its tokens: first for the code that it came back
//! with, then for each refresh token.
//!
//! The programs have no secret, as nobody could keep one in them. What they prove instead is that they
//! are the one that began (PKCE), and a code or a token that turns up twice ends the agent.

use axum::Json;
use axum::extract::rejection::RawFormRejection;
use axum::extract::{RawForm, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::{AGENT_TOKEN_LASTS, AgentCode, AgentTokenRefused, AgentTokens, Outage};
use hallkeep_keys::{RandomToken, TokenKind, code_challenge, new_salt};
use serde_json::json;
use time::OffsetDateTime;
use url::form_urlencoded;

use crate::Storage;
use crate::http::{App, not_kept};
use crate::resource;

/// Why no tokens were given, in the words of the standard (RFC 6749, 5.2).
#[derive(Debug, PartialEq, Eq)]
pub struct Refused {
    status: StatusCode,
    error: &'static str,
    detail: &'static str,
}

fn wrong(error: &'static str, detail: &'static str) -> Refused {
    Refused {
        status: StatusCode::BAD_REQUEST,
        error,
        detail,
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let said = json!({ "error": self.error, "error_description": self.detail });
        (self.status, not_kept(), Json(said)).into_response()
    }
}

impl From<AgentTokenRefused> for Refused {
    fn from(why: AgentTokenRefused) -> Self {
        wrong(
            "invalid_grant",
            match why {
                // The same for one of another program, which is not to learn that there is one.
                AgentTokenRefused::Unknown | AgentTokenRefused::OtherProgram => {
                    "There is no such code or refresh token for this program. Have the person let it in again."
                }
                AgentTokenRefused::Over => {
                    "This is over: its time has passed, or somebody ended the agent. Have the person let it in again."
                }
                AgentTokenRefused::UsedTwice => {
                    "This was used before, so somebody else may have it, and the agent was ended. Have the person let it in again."
                }
                AgentTokenRefused::RedirectAddress => {
                    "The redirect_uri is another than the one that the code was sent to. Send the same."
                }
                AgentTokenRefused::Verifier => {
                    "The code_verifier does not belong to the code_challenge that the program began with."
                }
            },
        )
    }
}

/// Whether what went wrong passes. The program may then send the same again.
fn failed<S: Storage>(error: S::Error) -> Refused {
    let outage = S::outage(&error);
    if outage.is_none() {
        tracing::error!("no tokens could be given to an agent: {error}");
    }
    let detail = match outage {
        Some(Outage::Busy) => {
            "Hallkeep is doing as much as it can. Send the same again in a moment."
        }
        Some(_) => "Hallkeep cannot reach its database. Send the same again in a moment.",
        None => "This failed inside Hallkeep. Its log says why.",
    };
    Refused {
        status: match outage {
            Some(_) => StatusCode::SERVICE_UNAVAILABLE,
            None => StatusCode::INTERNAL_SERVER_ERROR,
        },
        error: "server_error",
        detail,
    }
}

struct Sent(Vec<(String, String)>);

impl Sent {
    /// None when it was sent twice too.
    fn get(&self, name: &str) -> Option<&str> {
        let mut all = self.0.iter().filter(|(sent, _)| sent == name);
        let (_, value) = all.next()?;
        (all.next().is_none() && !value.is_empty()).then_some(value)
    }

    fn needed(&self, name: &'static str) -> Result<&str, Refused> {
        self.get(name).ok_or(wrong(
            "invalid_request",
            match name {
                "code" => "Send the code, once.",
                "redirect_uri" => "Send the redirect_uri that the code was sent to, once.",
                "code_verifier" => "Send the code_verifier, once.",
                "refresh_token" => "Send the refresh_token, once.",
                "client_id" => "Send the client_id of the program, once.",
                _ => "Something is missing.",
            },
        ))
    }
}

fn new(kind: TokenKind) -> Result<RandomToken, Refused> {
    RandomToken::new(kind).map_err(|error| broken(&error))
}

fn broken(error: &dyn std::fmt::Display) -> Refused {
    tracing::error!("no tokens could be made for an agent: {error}");
    Refused {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        error: "server_error",
        detail: "This failed inside Hallkeep. Its log says why.",
    }
}

pub async fn give<S: Storage>(
    State(app): State<App<S>>,
    sent: Result<RawForm, RawFormRejection>,
) -> Result<Response, Refused> {
    let unreadable = "Send this as a form, with Content-Type: application/x-www-form-urlencoded.";
    let RawForm(sent) = sent.map_err(|_| wrong("invalid_request", unreadable))?;
    let sent = Sent(form_urlencoded::parse(&sent).into_owned().collect());
    // A token is for one place. A program that wants one for another is not to get it here.
    let meant = sent
        .get("resource")
        .map(|meant| meant.trim_end_matches('/'));
    if meant.is_some_and(|meant| meant != resource(&app.issuer)) {
        let detail = "The resource is not this one. Send the one that the protected resource metadata names.";
        return Err(wrong("invalid_target", detail));
    }
    let now = OffsetDateTime::now_utc();
    let access = new(TokenKind::Agent)?;
    let refresh = match sent.get("grant_type") {
        Some("authorization_code") => {
            let first = new(TokenKind::Refresh)?;
            let code = RandomToken::presented(TokenKind::Code, sent.needed("code")?);
            let code = code.map_err(|_| AgentTokenRefused::Unknown)?;
            let sent = AgentCode {
                code: *code.hash().as_bytes(),
                client_id: sent.needed("client_id")?,
                redirect_address: sent.needed("redirect_uri")?,
                code_challenge: &code_challenge(sent.needed("code_verifier")?),
            };
            let tokens = AgentTokens {
                access: *access.hash().as_bytes(),
                refresh: *first.hash().as_bytes(),
            };
            app.storage
                .agent_code(sent, tokens, now)
                .await
                .map_err(failed::<S>)??;
            first
        }
        Some("refresh_token") => {
            let token = RandomToken::presented(TokenKind::Refresh, sent.needed("refresh_token")?);
            let token = token.map_err(|_| AgentTokenRefused::Unknown)?;
            let (hash, client_id) = (*token.hash().as_bytes(), sent.needed("client_id")?);
            let salt = new_salt().map_err(|error| broken(&error))?;
            let next = |salt: &[u8; 32]| *token.next_refresh(salt).hash().as_bytes();
            let access = *access.hash().as_bytes();
            let given = app
                .storage
                .refresh_agent(hash, client_id, access, salt, next, now);
            let salt = given.await.map_err(failed::<S>)??;
            token.next_refresh(&salt)
        }
        _ => {
            let detail = "Send grant_type=authorization_code, or refresh_token.";
            return Err(wrong("unsupported_grant_type", detail));
        }
    };
    let tokens = json!({
        "access_token": access.expose(),
        "token_type": "Bearer",
        "expires_in": AGENT_TOKEN_LASTS.whole_seconds(),
        "refresh_token": refresh.expose(),
    });
    let kind = [(header::PRAGMA, "no-cache")];
    Ok((not_kept(), kind, Json(tokens)).into_response())
}
