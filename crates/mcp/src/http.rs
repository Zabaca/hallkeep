//! Agents over HTTP: the address that they call, and the documents by which a program finds out how to
//! be let in. It follows the authorization specification of MCP of 2026-07-28.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderName, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use hallkeep_core::{AgentToken, Attempt, CameFrom, MayTry, Try, WithKey, json_takes, judge_key};
use hallkeep_keys::{TokenHash, TokenKind};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use crate::server::Tools;
use crate::within::Within;
use crate::{Storage, authorizes_as, resource, token};

/// The longest that an agent may send. A plan of a configuration file is the largest thing.
const LONGEST: usize = 2 * 1024 * 1024;
/// Bytes that the values in it may take beside its texts, as at the API. The library keeps them up to three
/// times at once.
const MOST_TAKEN: usize = 20 * 64 * 1024;
/// Of what a program sends to get tokens.
const LONGEST_FORM: usize = 16 * 1024;

#[derive(Clone)]
pub struct App<S> {
    pub storage: S,
    pub issuer: Arc<str>,
    api: Router,
}

pub fn routes<S: Storage>(storage: S, issuer: &str, api: Router) -> Router {
    let app = App {
        storage,
        issuer: issuer.into(),
        api,
    };
    let described = get(async |State(app): State<App<S>>| kept(of_resource(&app.issuer)));
    Router::new()
        .route("/.well-known/oauth-protected-resource", described.clone())
        .route("/.well-known/oauth-protected-resource/mcp", described)
        .route(
            "/.well-known/oauth-authorization-server/mcp",
            get(async |State(app): State<App<S>>| kept(of_server(&app.issuer))),
        )
        .route(
            "/mcp/token",
            post(token::give::<S>).layer(DefaultBodyLimit::max(LONGEST_FORM)),
        )
        .route("/mcp", any(call::<S>))
        .with_state(app)
}

pub fn not_kept() -> [(HeaderName, &'static str); 1] {
    [(header::CACHE_CONTROL, "no-store")]
}

fn kept(said: Value) -> Response {
    let kept = [(header::CACHE_CONTROL, "public, max-age=3600")];
    (kept, Json(said)).into_response()
}

fn described_at(issuer: &str) -> String {
    format!("{issuer}/.well-known/oauth-protected-resource/mcp")
}

/// RFC 9728.
fn of_resource(issuer: &str) -> Value {
    json!({
        "resource": resource(issuer),
        "resource_name": "Hallkeep",
        "authorization_servers": [authorizes_as(issuer)],
        "bearer_methods_supported": ["header"],
    })
}

/// RFC 8414. A program is known by the address of a document about itself, and nobody registers one.
fn of_server(issuer: &str) -> Value {
    json!({
        "issuer": authorizes_as(issuer),
        "authorization_endpoint": format!("{issuer}/connect"),
        "token_endpoint": format!("{issuer}/mcp/token"),
        "response_types_supported": ["code"],
        "response_modes_supported": ["query"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "token_endpoint_auth_methods_supported": ["none"],
        "code_challenge_methods_supported": ["S256"],
        "client_id_metadata_document_supported": true,
        "authorization_response_iss_parameter_supported": true,
    })
}

/// What was sent to show who calls. Never from the address, which ends up in logs.
fn shown(headers: &HeaderMap) -> Option<&str> {
    let mut sent = headers.get_all(header::AUTHORIZATION).into_iter();
    let only = sent.next()?.to_str().ok()?;
    let (scheme, token) = only.split_once(' ')?;
    (sent.next().is_none() && scheme.eq_ignore_ascii_case("bearer")).then_some(token.trim())
}

/// Why nobody gets further here, and where a program finds out how to be let in.
fn not_let_in(issuer: &str, sent_one: bool) -> Response {
    let at = described_at(issuer);
    let error = if sent_one {
        "error=\"invalid_token\", "
    } else {
        ""
    };
    let told = format!("Bearer {error}resource_metadata=\"{at}\"");
    let said = json!({
        "error": if sent_one { "invalid_token" } else { "unauthorized" },
        "error_description": "Send a token that Hallkeep made for this address, or the key of an agent, in the header Authorization: Bearer. The header WWW-Authenticate says where to begin for a token. One that worked before has ended or run out.",
    });
    let headers = [(header::WWW_AUTHENTICATE, told)];
    (StatusCode::UNAUTHORIZED, not_kept(), headers, Json(said)).into_response()
}

fn away<S: Storage>(error: &S::Error) -> Response {
    tracing::error!("it could not be found out who an agent is: {error}");
    let said = json!({
        "error": "temporarily_unavailable",
        "error_description": "Hallkeep cannot find out who this is at the moment. Try again shortly.",
    });
    (StatusCode::SERVICE_UNAVAILABLE, not_kept(), Json(said)).into_response()
}

/// What an agent sent, when it is no more than is read. The library that reads it looks at its length alone.
async fn no_more_than_is_read(request: Request) -> Result<Request, Response> {
    let too_much = |detail: &str| {
        let said = json!({ "error": "invalid_request", "error_description": detail });
        (StatusCode::PAYLOAD_TOO_LARGE, not_kept(), Json(said)).into_response()
    };
    let (parts, body) = request.into_parts();
    let sent = to_bytes(body, LONGEST).await.map_err(|_| {
        too_much("The call is longer than 2 MiB, or it ended too early. Nothing was changed. Send less at once, such as a part of the file.")
    })?;
    if json_takes(&sent) > MOST_TAKEN {
        return Err(too_much(
            "There are too many objects and values in the call. Nothing was changed. Send less at once: a file goes as one text.",
        ));
    }
    Ok(Request::from_parts(parts, Body::from(sent)))
}

/// Said to whoever has to wait before they ask again.
fn too_many(wait: Duration, detail: &str) -> Response {
    let wait = wait.whole_seconds().max(1).to_string();
    let said = json!({ "error": "too_many_requests", "error_description": detail });
    let headers = [(header::RETRY_AFTER, wait)];
    (
        StatusCode::TOO_MANY_REQUESTS,
        not_kept(),
        headers,
        Json(said),
    )
        .into_response()
}

impl<S: Storage> App<S> {
    /// Whoever comes with something that opens nothing is counted, as at the API, and by where they come
    /// from. What works is let in before anything is counted.
    async fn turned_away(&self, shown: &str, from: Option<CameFrom>) -> Response {
        let hash = TokenHash::of_presented(TokenKind::Key, shown)
            .or_else(|_| TokenHash::of_presented(TokenKind::Agent, shown));
        let Ok(hash) = hash else {
            // It is nothing that was ever looked up.
            return not_let_in(&self.issuer, true);
        };
        let attempt = Attempt {
            what: Try::UnknownKey,
            about: Some(hash.as_bytes()),
            from,
            at: None,
            session: None,
        };
        let now = OffsetDateTime::now_utc();
        match self.storage.may_try(attempt, now).await {
            Ok(MayTry::After(wait)) => too_many(
                wait,
                "This token or key does not work, and too many that do not were sent from the same place. One that works is let in at once.",
            ),
            Ok(MayTry::Now) => not_let_in(&self.issuer, true),
            Err(error) => away::<S>(&error),
        }
    }

    /// Who shows this: a key, or a token that stands for one. A token that was made for anything else, such as
    /// an app, is none of them, whoever signed in with it.
    async fn who(&self, shown: &str, now: OffsetDateTime) -> Result<Shows, S::Error> {
        let key = if let Ok(token) = TokenHash::of_presented(TokenKind::Agent, shown) {
            match self.storage.key_of_token(*token.as_bytes(), now).await? {
                Some(AgentToken::Works(key)) => key,
                Some(AgentToken::RanOut) => return Ok(Shows::Over),
                None => return Ok(Shows::Nothing),
            }
        } else if let Ok(key) = TokenHash::of_presented(TokenKind::Key, shown) {
            *key.as_bytes()
        } else {
            return Ok(Shows::Nothing);
        };
        // The API asks it again for everything that is done.
        let row = self.storage.key_row(key).await?;
        Ok(match (row.is_some(), judge_key(row, now)) {
            (_, Ok(_)) => Shows::Key(key),
            (true, Err(_)) => Shows::Over,
            (false, Err(_)) => Shows::Nothing,
        })
    }
}

enum Shows {
    Key([u8; 32]),
    /// Something that worked once. It is not counted: a good program sends it until it is told to get the next.
    Over,
    Nothing,
}

async fn call<S: Storage>(State(app): State<App<S>>, request: Request) -> Response {
    // A page of another site has nothing to ask here, whatever it has got hold of.
    let is_ours = |origin: &header::HeaderValue| origin.as_bytes() == app.issuer.as_bytes();
    let mut origins = request.headers().get_all(header::ORIGIN).iter();
    if !origins.all(is_ours) {
        let said = json!({
            "error": "forbidden",
            "error_description": "This comes from a page of another site. Agents call Hallkeep from a program.",
        });
        return (StatusCode::FORBIDDEN, not_kept(), Json(said)).into_response();
    }
    let Some(shown) = shown(request.headers()) else {
        let sent_one = request.headers().contains_key(header::AUTHORIZATION);
        return not_let_in(&app.issuer, sent_one);
    };
    let from = request.extensions().get::<CameFrom>().copied();
    let now = OffsetDateTime::now_utc();
    let key = match app.who(shown, now).await {
        Ok(Shows::Key(key)) => key,
        Ok(Shows::Over) => return not_let_in(&app.issuer, true),
        Ok(Shows::Nothing) => return app.turned_away(shown, from).await,
        Err(error) => return away::<S>(&error),
    };
    // Once for each call, however many requests of the API a tool makes of it.
    match app.storage.may_ask(key, now).await {
        Ok(MayTry::Now) => {}
        Ok(MayTry::After(wait)) => {
            return too_many(
                wait,
                "This agent calls more than 10 times a second, after 100 at once. Wait a second, then go on more slowly. Nothing was changed by this call.",
            );
        }
        Err(error) => return away::<S>(&error),
    }
    let request = match no_more_than_is_read(request).await {
        Ok(request) => request,
        Err(refused) => return refused,
    };
    let asks = Within {
        api: app.api.clone(),
        key: WithKey(key),
        from,
    };
    let host = app.issuer.split_once("://").map_or("", |(_, host)| host);
    let mut config = StreamableHttpServerConfig::default()
        .with_allowed_hosts([host])
        .enforce_origin_validation()
        .with_allowed_origins([app.issuer.as_ref()])
        // Nothing is kept between two requests, so each shows anew who it is from.
        .with_legacy_session_mode(false)
        .with_json_response(true);
    config.max_request_body_bytes = LONGEST;
    let tools = Tools { asks };
    let manager = Arc::new(NeverSessionManager::default());
    let service = StreamableHttpService::new(move || Ok(tools.clone()), manager, config);
    service.handle(request).await.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_read_from_its_header_alone_and_once() {
        let headers = |all: &[&str]| {
            let mut headers = HeaderMap::new();
            for one in all {
                headers.append(header::AUTHORIZATION, one.parse().unwrap());
            }
            shown(&headers).map(str::to_owned)
        };
        assert_eq!(headers(&["Bearer a"]).as_deref(), Some("a"));
        assert_eq!(headers(&["bearer a"]).as_deref(), Some("a"));
        for bad in [&[][..], &["Basic a"], &["a"], &["Bearer a", "Bearer b"]] {
            assert_eq!(headers(bad), None, "{bad:?}");
        }
    }

    /// Refusal R54. The library would keep two hundred times the length of the second.
    #[tokio::test]
    async fn a_call_with_too_much_in_it_is_not_read() {
        let send = async |sent: String| {
            let length = sent.len();
            let request = Request::new(Body::from(sent));
            match no_more_than_is_read(request).await {
                Ok(request) => {
                    let sent = to_bytes(request.into_body(), LONGEST).await.unwrap();
                    assert_eq!(sent.len(), length);
                    None
                }
                Err(refused) => {
                    assert_eq!(refused.status(), StatusCode::PAYLOAD_TOO_LARGE);
                    let said = to_bytes(refused.into_body(), LONGEST).await.unwrap();
                    Some(String::from_utf8(said.to_vec()).unwrap())
                }
            }
        };
        // A file is one text, whatever is in it.
        let file = json!({ "text": "{a=1},\n".repeat(140_000) }).to_string();
        assert_eq!(send(file).await, None);
        let made = format!("[{}1]", "{\"\":0},".repeat(200_000));
        assert!(send(made).await.unwrap().contains("too many objects"));
        let long = format!("\"{}\"", "a".repeat(LONGEST));
        assert!(send(long).await.unwrap().contains("longer than 2 MiB"));
    }

    #[test]
    fn a_program_finds_its_way_from_the_refusal_to_the_token() {
        let issuer = "https://login.example.com";
        let refused = not_let_in(issuer, false);
        assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            refused.headers()[header::WWW_AUTHENTICATE],
            "Bearer resource_metadata=\"https://login.example.com/.well-known/oauth-protected-resource/mcp\""
        );
        let (resource, server) = (of_resource(issuer), of_server(issuer));
        assert_eq!(resource["authorization_servers"][0], server["issuer"]);
        assert_eq!(resource["resource"], "https://login.example.com/mcp");
        assert_eq!(server["code_challenge_methods_supported"], json!(["S256"]));
    }
}
