//! What an app is told of the person whose access token it shows. Whether they may still open the app
//! is decided anew each time.

use axum::Json;
use axum::extract::rejection::RawFormRejection;
use axum::extract::{RawForm, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::decide_again;
use hallkeep_keys::{CheckError, TokenType};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::claims::tell;
use crate::parameters::Parameters;
use crate::problem::{AppProblem, Failed};
use crate::{App, Pages, Storage};

/// What an access token of ours says, beside whom it is for.
#[derive(Deserialize)]
struct Access {
    sub: Uuid,
    sid: Uuid,
    userinfo_claims: Vec<String>,
}

/// The same for a token that was changed, one that has expired and one whose sign-in is over. The app
/// gets another, or sends the person to sign in.
fn wrong_token() -> AppProblem {
    AppProblem::Wrong {
        status: StatusCode::UNAUTHORIZED,
        error: "invalid_token",
        detail: "This access token does not work, or not any more. Get a new one.".to_owned(),
        reference: None,
        authenticate: Some(HeaderValue::from_static(
            "Bearer realm=\"Hallkeep\", error=\"invalid_token\"",
        )),
    }
}

fn no_token() -> AppProblem {
    AppProblem::Wrong {
        status: StatusCode::UNAUTHORIZED,
        error: "invalid_token",
        detail: "Send an access token of Hallkeep in the header Authorization, as Bearer."
            .to_owned(),
        reference: None,
        // Without an error, as the standard asks when nothing was sent (RFC 6750, 3.1).
        authenticate: Some(HeaderValue::from_static("Bearer realm=\"Hallkeep\"")),
    }
}

fn two_tokens() -> AppProblem {
    AppProblem::Wrong {
        status: StatusCode::BAD_REQUEST,
        error: "invalid_request",
        detail: "Send the access token once, in the header Authorization or in the form."
            .to_owned(),
        reference: None,
        authenticate: Some(HeaderValue::from_static(
            "Bearer realm=\"Hallkeep\", error=\"invalid_request\"",
        )),
    }
}

fn bearer(headers: &HeaderMap) -> Result<Option<&str>, AppProblem> {
    let mut sent = headers.get_all(header::AUTHORIZATION).into_iter();
    let Some(header) = sent.next() else {
        return Ok(None);
    };
    if sent.next().is_some() {
        return Err(two_tokens());
    }
    let token = header.to_str().ok().and_then(|header| {
        let (scheme, token) = header.split_once(' ')?;
        scheme
            .eq_ignore_ascii_case("bearer")
            .then_some(token.trim())
    });
    Ok(token)
}

pub async fn get<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    headers: HeaderMap,
) -> Result<Response, AppProblem> {
    let token = bearer(&headers)?.ok_or_else(no_token)?;
    app.tell(token).await
}

/// The token is in the header or in the form. Any other body says nothing.
pub async fn post<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    headers: HeaderMap,
    sent: Result<RawForm, RawFormRejection>,
) -> Result<Response, AppProblem> {
    let sent = sent.ok().and_then(|RawForm(sent)| {
        let sent = std::str::from_utf8(&sent).ok()?;
        Some(Parameters::read(sent, &["access_token"]))
    });
    let sent = sent.unwrap_or_default();
    if sent.faulty().is_some() {
        return Err(two_tokens());
    }
    let token = match (bearer(&headers)?, sent.get("access_token")) {
        (Some(_), Some(_)) => return Err(two_tokens()),
        (in_header, in_form) => in_header.or(in_form).ok_or_else(no_token)?,
    };
    app.tell(token).await
}

impl<S: Storage, P: Pages> App<S, P> {
    async fn tell(&self, token: &str) -> Result<Response, AppProblem> {
        let issuer = self.issuer().await?.ok_or(AppProblem::NotSetUp)?;
        let now = OffsetDateTime::now_utc();
        let keys = self.keys(now)?;
        let read = keys
            .published
            .check_for_any::<Access>(token, TokenType::Access, &issuer, now);
        let (client_id, access) = read.map_err(|error| match error {
            CheckError::Stale(error) => Failed::new(error).into(),
            _ => wrong_token(),
        })?;
        let app = self.app(Some(&client_id)).await?.ok_or_else(wrong_token)?;
        let found = self.storage.app_session(access.sid).await;
        let found = found.map_err(Failed::stored::<S>)?;
        let (person, app_session) = found.ok_or_else(wrong_token)?;
        let profile = self.storage.profile(person, app.owner).await;
        let profile = profile.map_err(Failed::stored::<S>)?;
        if profile.subject != Some(access.sub) {
            return Err(wrong_token());
        }

        // From here on nothing is read: see the crate's documentation.
        let now = OffsetDateTime::now_utc();
        let decided = decide_again(&self.storage, person, app_session, now).await;
        let granted = match decided.map_err(Failed::stored::<S>)? {
            Ok(granted) if granted.app().id == app.app.id => granted,
            Ok(_) => return Err(wrong_token()),
            Err(refused) => {
                // Not in the audit log: an app asks as often as it likes.
                tracing::info!(code = refused.reason.code(), "an app was told nothing");
                return Err(wrong_token());
            }
        };
        let mut told = tell(&access.userinfo_claims, &granted, &profile);
        told.insert("sub".to_owned(), access.sub.to_string().into());
        Ok(Json(told).into_response())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_sent_once_and_as_bearer() {
        let read = |sent: &[&'static str]| {
            let mut headers = HeaderMap::new();
            for value in sent {
                headers.append(header::AUTHORIZATION, HeaderValue::from_static(value));
            }
            match bearer(&headers) {
                Ok(token) => Ok(token.map(str::to_owned)),
                Err(_) => Err(()),
            }
        };
        let abc = Ok(Some("abc".to_owned()));
        assert_eq!(read(&["Bearer abc"]), abc);
        assert_eq!(read(&["bearer  abc"]), abc);
        for none in [&[][..], &["Basic abc"], &["Bearer"], &["abc"]] {
            assert_eq!(read(none), Ok(None));
        }
        assert_eq!(read(&["Bearer abc", "Bearer abc"]), Err(()));
    }
}
