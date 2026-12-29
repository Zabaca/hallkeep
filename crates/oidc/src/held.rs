//! What an app does with a token that it holds: it gives it back, which ends the sign-in it is for
//! (RFC 7009), or asks whether it still counts (RFC 7662). Both are for the app that the token was
//! made for, and for no other.

use axum::extract::rejection::RawFormRejection;
use axum::extract::{RawForm, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use hallkeep_core::{
    AppSessionId, AskedAt, CameFrom, CodeOf, ConnectedApp, Granted, PersonId, RequestFault,
    decide_again,
};
use hallkeep_keys::{TokenHash, TokenKind};
use hallkeep_visits::Failed;
use serde_json::{Value, json};
use time::OffsetDateTime;

use crate::claims::through;
use crate::parameters::Parameters;
use crate::problem::{AppProblem, Wrong};
use crate::{App, Pages, Storage};

/// The parameters of both requests. What kind of token it is can be seen from the token, so
/// `token_type_hint` is passed over.
pub const PARAMETERS: &[&str] = &["token", "client_id", "client_secret"];

/// Ends the sign-in that a token is for, with every other token that was given for it. A token that
/// nobody knows, or that has expired, is as good as given back.
pub async fn revoke<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    headers: HeaderMap,
    sent: Result<RawForm, RawFormRejection>,
) -> Result<Response, AppProblem> {
    let app = app.at(AskedAt::Revocation).from(from);
    let (app, caller, sent) = app.asks_about_a_token(from, &headers, sent).await?;
    let token = sent.get("token").unwrap_or_default();
    let whose = match TokenHash::of_presented(TokenKind::Refresh, token) {
        Ok(hash) => {
            let row = app.storage.refresh_token(*hash.as_bytes()).await;
            let row = row.map_err(Failed::stored::<S>)?;
            row.map(|row| (row.app, row.of.person, row.app_session, Some(row.of)))
        }
        Err(_) => {
            let held = app.access_token(token).await?;
            held.map(|held| (held.app.app.id, held.person, held.app_session, None))
        }
    };
    let Some((of, person, app_session, sign_in)) = whose else {
        return Ok(StatusCode::OK.into_response());
    };
    if of != caller.app.id {
        let detail = "This token was made for another app, and only that app can give it back. Nothing was done.";
        let wrong = Wrong::new(RequestFault::TokenOfAnotherApp, "invalid_grant", detail);
        // Another organization's people are not this app's owner's to know of.
        let theirs = sign_in.filter(|of: &CodeOf| of.organization == caller.owner);
        let wrong = match theirs {
            Some(of) => wrong.about(of),
            None => wrong,
        };
        return Err(app.wrong(Some(&caller), wrong).await);
    }
    let now = OffsetDateTime::now_utc();
    let ended = app.storage.sign_out_of_app(person, app_session, now).await;
    ended.map_err(Failed::stored::<S>)?;
    Ok(StatusCode::OK.into_response())
}

/// Says of a token whether it still counts, decided anew each time.
pub async fn introspect<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    headers: HeaderMap,
    sent: Result<RawForm, RawFormRejection>,
) -> Result<Response, AppProblem> {
    let app = app.at(AskedAt::Introspection).from(from);
    let (app, caller, sent) = app.asks_about_a_token(from, &headers, sent).await?;
    // Anyone can call themselves an app that has none, and could then try out tokens they found.
    if caller.secret.is_none() {
        let detail = "Only an app with a secret can ask about a token.";
        let wrong = Wrong::new(RequestFault::AppNotProven, "invalid_client", detail);
        return Err(app.wrong(Some(&caller), wrong).await);
    }
    let token = sent.get("token").unwrap_or_default();
    let told = match TokenHash::of_presented(TokenKind::Refresh, token) {
        Ok(hash) => app.about_refresh(&caller, *hash.as_bytes()).await?,
        Err(_) => app.about_access(&caller, token).await?,
    };
    // Nothing more, for whichever reason: a token of another app is one that this app cannot use.
    let told = told.unwrap_or_else(|| json!({"active": false}));
    Ok(Json(told).into_response())
}

impl<S: Storage, P: Pages> App<S, P> {
    async fn asks_about_a_token(
        &self,
        from: Option<Extension<CameFrom>>,
        headers: &HeaderMap,
        sent: Result<RawForm, RawFormRejection>,
    ) -> Result<(Self, ConnectedApp, Parameters), AppProblem> {
        self.issuer().await?.ok_or(AppProblem::NotSetUp)?;
        let sent = self.read(sent, PARAMETERS).await?;
        let (app, caller) = self.caller(from, headers, &sent).await?;
        if sent.get("token").is_none() {
            let wrong = Wrong::unreadable("The parameter token is missing.");
            return Err(app.wrong(Some(&caller), wrong).await);
        }
        Ok((app, caller, sent))
    }

    async fn about_refresh(
        &self,
        caller: &ConnectedApp,
        hash: [u8; 32],
    ) -> Result<Option<Value>, AppProblem> {
        let row = self.storage.refresh_token(hash).await;
        let row = row.map_err(Failed::stored::<S>)?;
        let counts = caller.offline_access;
        let Some(row) = row.filter(|row| counts && row.app == caller.app.id && row.is_unused)
        else {
            return Ok(None);
        };
        let known = self.storage.app_session(row.of.sid, caller.owner).await;
        let subject = known
            .map_err(Failed::stored::<S>)?
            .and_then(|known| known.profile.subject);
        let now = OffsetDateTime::now_utc();
        if row.expires_at <= now {
            return Ok(None);
        }
        let opens = self.still_opens(caller, row.of.person, row.app_session);
        let Some(granted) = opens.await? else {
            return Ok(None);
        };
        Ok(Some(json!({
            "active": true,
            "client_id": caller.client_id,
            "sub": subject,
            "sid": row.of.sid,
            "organization": through(granted.tells()),
            "scope": row.scopes.join(" "),
            "exp": row.expires_at.unix_timestamp(),
        })))
    }

    async fn about_access(
        &self,
        caller: &ConnectedApp,
        token: &str,
    ) -> Result<Option<Value>, AppProblem> {
        let held = self.access_token(token).await?;
        let Some(held) = held.filter(|held| held.app.app.id == caller.app.id) else {
            return Ok(None);
        };
        let opens = self.still_opens(caller, held.person, held.app_session);
        let Some(granted) = opens.await? else {
            return Ok(None);
        };
        let access = held.access;
        Ok(Some(json!({
            "active": true,
            "token_type": "Bearer",
            "client_id": caller.client_id,
            "aud": caller.client_id,
            "sub": access.sub,
            "sid": access.sid,
            // From the decision and not from the token, which can be one from before tokens said it.
            "organization": through(granted.tells()),
            "scope": access.scope,
            "iat": access.iat,
            "exp": access.exp,
        })))
    }

    /// Asked last of all: see the crate's documentation.
    async fn still_opens(
        &self,
        caller: &ConnectedApp,
        person: PersonId,
        app_session: AppSessionId,
    ) -> Result<Option<Granted>, Failed> {
        let now = OffsetDateTime::now_utc();
        let decided = decide_again(&self.storage, person, app_session, now).await;
        let decided = decided.map_err(Failed::stored::<S>)?;
        let granted = decided.ok();
        Ok(granted.filter(|granted| granted.app().id == caller.app.id))
    }
}
