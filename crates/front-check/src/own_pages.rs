//! Our own pages on an app's host, to which people are sent to sign in and come back. The proxy sends
//! everything under `/_hallkeep/` here, and is asked about nothing of it.

use axum::extract::State;
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::{
    CodeTaken, FRONT_SESSION_LASTS, Guarded, NewFrontSession, OWN_PATH, OidcAddresses,
    REQUEST_LASTS, back_address, origin_of,
};
use hallkeep_keys::{Cookies, RandomToken, TokenHash, TokenKind, code_challenge};
use time::OffsetDateTime;
use url::{Url, form_urlencoded};
use uuid::Uuid;

use crate::answer::{Refusal, protect};
use crate::question::{host_of_own_page, is_target};
use crate::{App, Asks, Pages, Storage, cookies_sent};

/// On Hallkeep's own host, where the pages have their styles. It is not beside the addresses at which
/// proxies ask, so that those can be kept from everyone else.
pub const OVER: &str = "/sign-in-over";

/// The longest address that is remembered while someone signs in. It goes along in the `state` of the
/// request to Hallkeep, which has a limit of its own.
const LONGEST_TARGET: usize = 1500;
/// How many sign-ins one browser may be in the middle of. Each has a cookie, and those are sent to the
/// app with every request.
const MOST_TRIES: usize = 5;

const KIND: TokenKind = TokenKind::Front;
const SCOPES: &str = "openid profile email groups roles";

/// Whether someone can be sent there after they signed in. It is a path on the app's own host whatever
/// it says, so it leads nowhere else.
pub fn can_go_back_to(target: &str) -> bool {
    is_target(target) && target.len() <= LONGEST_TARGET && !target.starts_with(OWN_PATH)
}

/// The value of a parameter that is there once.
fn once(request: &Parts, name: &str) -> Option<String> {
    let query = request.uri.query().unwrap_or_default();
    let mut sent = form_urlencoded::parse(query.as_bytes()).filter(|(named, _)| *named == name);
    let (_, value) = sent.next()?;
    sent.next().is_none().then(|| value.into_owned())
}

fn redirect(to: &str, cookies: &[String]) -> Result<Response, Refusal> {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    protect(headers);
    // Both can hold a secret.
    let value = |text: &str| {
        let mut value = HeaderValue::from_str(text).map_err(Refusal::failed)?;
        value.set_sensitive(true);
        Ok(value)
    };
    headers.insert(header::LOCATION, value(to)?);
    for cookie in cookies {
        headers.append(header::SET_COOKIE, value(cookie)?);
    }
    Ok(response)
}

/// Begins a sign-in, for a browser that then holds the cookie of this one try.
pub async fn sign_in<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    request: Parts,
) -> Response {
    let answer = app.sign_in(&request).await;
    answer.unwrap_or_else(|refusal| refusal.answer(true, true))
}

/// Ends it, for the browser that began it.
pub async fn back<S: Storage, P: Pages>(State(app): State<App<S, P>>, request: Parts) -> Response {
    let answer = app.back(&request).await;
    answer.unwrap_or_else(|refusal| refusal.answer(true, true))
}

/// The page that says that a sign-in is over.
pub async fn over<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    asked: HeaderMap,
) -> Response {
    app.pages.over(&asked)
}

impl<S: Storage, P: Pages> App<S, P> {
    /// The app on whose host this page was opened, as its own proxy says.
    async fn own_page(&self, request: &Parts) -> Result<Guarded, Refusal> {
        let headers = &request.headers;
        // Looking with HEAD would use up a code.
        if request.method != Method::GET {
            return Err(Refusal::Unclear);
        }
        let host = host_of_own_page(headers).map_err(|unclear| {
            tracing::info!(
                code = "question_unclear",
                missing = unclear.0,
                "a page under /_hallkeep/ was asked for without a proxy that says clearly on which host"
            );
            Refusal::Unclear
        })?;
        let asks = Asks::of(request);
        Ok(self.of_a_proxy(&host, None, &asks).await?.0)
    }

    async fn sign_in(&self, request: &Parts) -> Result<Response, Refusal> {
        let guarded = self.own_page(request).await?;
        let issuer = self.issuer().await?;
        let to = once(request, "to").filter(|to| can_go_back_to(to));
        let to = to.unwrap_or_else(|| "/".to_owned());
        let (id, token) = (
            Uuid::now_v7(),
            RandomToken::new(KIND).map_err(Refusal::failed)?,
        );

        let mut address =
            Url::parse(&OidcAddresses::of(&issuer).authorization).map_err(Refusal::failed)?;
        address.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", &guarded.client_id),
            ("redirect_uri", &back_address(&guarded.host)),
            ("scope", SCOPES),
            ("code_challenge_method", "S256"),
            ("code_challenge", &code_challenge(token.expose())),
            ("state", &format!("{}.{to}", id.simple())),
        ]);

        let cookies = Cookies::of(&origin_of(&guarded.host));
        let sent = cookies_sent(&request.headers);
        let tries = cookies.read_each(sent.iter().map(String::as_str), KIND);
        // With the new one. They are in the order in which they were begun.
        let too_many = (tries.len() + 1).saturating_sub(MOST_TRIES);
        let oldest = tries.iter().take(too_many);
        let mut set: Vec<_> = oldest.map(|(id, _)| cookies.clear_for(KIND, *id)).collect();
        set.push(cookies.set_for(KIND, id, &token, REQUEST_LASTS));
        redirect(address.as_str(), &set)
    }

    async fn back(&self, request: &Parts) -> Result<Response, Refusal> {
        let guarded = self.own_page(request).await?;
        let issuer = self.issuer().await?;
        // Without the cookie of the try there is nothing to go on with. To begin another by itself
        // would go round and round in a browser that keeps no cookies.
        let over = || redirect(&format!("{issuer}{OVER}"), &[]);
        let state = once(request, "state");
        let state = state.as_deref().and_then(|state| state.split_once('.'));
        let Some((id, to)) = state else {
            return over();
        };
        let Ok(id) = Uuid::try_parse(id) else {
            return over();
        };
        let cookies = Cookies::of(&origin_of(&guarded.host));
        let sent = cookies_sent(&request.headers);
        let Some(begun) = cookies.read_for(sent.iter().map(String::as_str), KIND, id) else {
            return over();
        };
        let code = once(request, "code")
            .and_then(|code| TokenHash::of_presented(TokenKind::Code, &code).ok());
        let (Some(code), Some(true)) = (code, once(request, "iss").map(|iss| *iss == *issuer))
        else {
            return over();
        };

        let now = OffsetDateTime::now_utc();
        let taken = self
            .storage
            .take_code(guarded.app, guarded.owner, *code.as_bytes(), now);
        let CodeTaken::Taken(code) = taken.await.map_err(Refusal::stored::<S>)? else {
            return over();
        };
        let challenge = code_challenge(begun.expose());
        if code.redirect_address != back_address(&guarded.host)
            || code.code_challenge.as_deref() != Some(challenge.as_str())
        {
            // It was made for a sign-in that another browser began.
            let ended =
                self.storage
                    .end_app_session(code.sign_in.of.person, code.sign_in.app_session, now);
            ended.await.map_err(Refusal::stored::<S>)?;
            return over();
        }

        let token = RandomToken::new(KIND).map_err(Refusal::failed)?;
        let new = NewFrontSession {
            person: code.sign_in.of.person,
            organization: code.sign_in.of.organization,
            app: guarded.app,
            app_session: code.sign_in.app_session,
            host: &guarded.host,
            cookie_hash: *token.hash().as_bytes(),
            expires_at: now + FRONT_SESSION_LASTS,
        };
        let made = self.storage.start_front_session(&new).await;
        // The same code came a second time meanwhile, which ends all that came of it.
        if !made.map_err(Refusal::stored::<S>)? {
            return over();
        }
        if !code.is_app_known_to_work {
            // The first person, ever or after the app failed. Nobody waits for it, and where it fails the next sign-in does it.
            let (storage, app, owner) = (self.storage.clone(), guarded.app, guarded.owner);
            tokio::spawn(async move {
                if let Err(error) = storage.app_worked(app, owner, now).await {
                    tracing::warn!(code = "app_worked_not_noted", %app, %error, "That somebody got into this app could not be written down. The next sign-in to it tries again.");
                }
            });
        }
        let to = if can_go_back_to(to) { to } else { "/" };
        let set = [cookies.clear_for(KIND, id), cookies.set(KIND, &token)];
        redirect(&format!("{}{to}", origin_of(&guarded.host)), &set)
    }
}
