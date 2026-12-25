//! To the sign-in page and back. Where someone was is kept with the server while they sign in, so no
//! address that others could make up says where they are sent (refusal R2).

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    Attempt, CameFrom, MayTry, PendingRequest, REQUEST_LASTS, REQUESTS_OF_A_BROWSER, RequestId,
    Try, Visitor,
};
use hallkeep_keys::{Cookies, TokenKind};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use url::Url;

use crate::Storage;

const BACK: &str = "/console/_back";
/// As long as an address gets that the console makes.
const LONGEST: usize = 2000;

#[derive(Deserialize)]
pub struct Going {
    /// The page they were on.
    to: Option<String>,
}

#[derive(Deserialize)]
pub struct Returning {
    request: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    to: String,
}

fn sent(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    let sent = headers.get_all(header::COOKIE).into_iter();
    sent.filter_map(|value| value.to_str().ok())
}

fn set_cookie(response: &mut Response, cookie: &str) {
    if let Ok(mut cookie) = HeaderValue::from_str(cookie) {
        cookie.set_sensitive(true);
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
}

/// Asks for a sign-in also of someone who is signed in, because the API said that it was not enough.
///
/// What is kept for it, and the cookie it is found by, are as for a request of an app
/// (`hallkeep_oidc`), and have the same limits.
pub async fn go<S: Storage>(
    State(storage): State<S>,
    from: Option<Extension<CameFrom>>,
    headers: HeaderMap,
    asked: Result<Query<Going>, QueryRejection>,
) -> Response {
    let to = asked.ok().and_then(|Query(asked)| asked.to);
    // The sign-in page has the words for a database that is away and for one that is empty. When too
    // many wait already, whoever signs in there begins at the first page.
    let plainly = || Redirect::to("/sign-in").into_response();
    let Ok(Some(installation)) = storage.installation().await else {
        return plainly();
    };
    let issuer = installation.issuer;
    let to = to.and_then(|to| of_the_console(&issuer, &to));
    let now = OffsetDateTime::now_utc();
    let from = from.map(|Extension(from)| from);
    let session = Cookies::of(&issuer).read(sent(&headers), TokenKind::Session);
    let session = session.map(|cookie| *cookie.hash().as_bytes());
    let attempt = Attempt {
        what: Try::SignInBegun,
        about: None,
        from,
        at: None,
        session,
    };
    let Ok(MayTry::Now) = storage.may_try(attempt, now).await else {
        return plainly();
    };
    let Ok(kept_for) = Cookies::of(&issuer).keep_for(sent(&headers)) else {
        return plainly();
    };
    let kept = Kept {
        to: to.unwrap_or_else(|| "/console".to_owned()),
    };
    let Ok(data) = serde_json::to_string(&kept) else {
        return plainly();
    };
    let request = PendingRequest {
        app: None,
        continue_at: BACK.to_owned(),
        data,
    };
    let person = match session {
        Some(cookie) => storage.session(cookie, now).await,
        None => Ok(None),
    };
    let visitor = Visitor {
        browser: kept_for.browser(),
        also: &kept_for.also(),
        from,
        // Without knowing it they are one of those who are not signed in.
        person: person.ok().flatten().map(|session| session.person),
    };
    let request = match storage.keep_request(visitor, &request, now).await {
        Ok(request) => request,
        Err(error) => {
            tracing::error!("where someone was in the console could not be kept: {error}");
            return plainly();
        }
    };
    let to = format!("{issuer}/sign-in?request={request}");
    let mut response = Redirect::to(&to).into_response();
    for cookie in kept_for.set(request.as_uuid(), REQUEST_LASTS, REQUESTS_OF_A_BROWSER) {
        set_cookie(&mut response, &cookie);
    }
    response
}

/// Where they were, when this browser is the one that left from there.
pub async fn back<S: Storage>(
    State(storage): State<S>,
    headers: HeaderMap,
    asked: Result<Query<Returning>, QueryRejection>,
) -> Response {
    match was_at(&storage, &headers, asked.ok()).await {
        Some((to, cookie)) => {
            let mut response = Redirect::to(&to).into_response();
            set_cookie(&mut response, &cookie);
            response
        }
        None => Redirect::to("/console").into_response(),
    }
}

/// Also gives what takes the request's own cookie away.
async fn was_at<S: Storage>(
    storage: &S,
    headers: &HeaderMap,
    asked: Option<Query<Returning>>,
) -> Option<(String, String)> {
    let id: RequestId = asked?.0.request?.parse().ok()?;
    let issuer = storage.installation().await.ok()??.issuer;
    let (ours, kind) = (Cookies::of(&issuer), TokenKind::Browser);
    let browser = ours
        .read_for(sent(headers), kind, id.as_uuid())
        .or_else(|| ours.read(sent(headers), kind))?;
    let now = OffsetDateTime::now_utc();
    let request = storage.request(id, *browser.hash().as_bytes(), now);
    let request = request.await.ok()??;
    if request.continue_at != BACK {
        return None;
    }
    let kept: Kept = serde_json::from_str(&request.data).ok()?;
    let to = format!("{issuer}{}", of_the_console(&issuer, &kept.to)?);
    Some((to, ours.clear_for(kind, id.as_uuid())))
}

/// The address again, when it is a page of the console and of nothing else. It is read as a browser
/// would, so what looks like one of ours and leads elsewhere is not.
fn of_the_console(issuer: &str, to: &str) -> Option<String> {
    let issuer = Url::parse(issuer).ok()?;
    let there = issuer.join(to).ok()?;
    let path = there.path();
    let ours = path == "/console" || path.starts_with("/console/");
    let of_the_server = path.starts_with("/console/_");
    let plain = there.username().is_empty() && there.password().is_none();
    let to = there
        .as_str()
        .get(there.origin().ascii_serialization().len()..)?;
    (there.origin() == issuer.origin() && plain && ours && !of_the_server && to.len() <= LONGEST)
        .then(|| to.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_of_the_console_is_gone_back_to() {
        let issuer = "https://login.example.com";
        for good in [
            "/console",
            "/console/acme/groups?open=group.staff&add=1",
            "/console/acme/people#main",
        ] {
            assert_eq!(of_the_console(issuer, good).as_deref(), Some(good));
        }
        let whole = "https://login.example.com/console/acme";
        assert_eq!(
            of_the_console(issuer, whole).as_deref(),
            Some("/console/acme")
        );
        // A line's end is dropped as a browser would drop it, and never reaches a header.
        let split = of_the_console(issuer, "/console/a\r\nSet-Cookie: a=b");
        assert_eq!(split.as_deref(), Some("/console/aSet-Cookie:%20a=b"));
        for bad in [
            "",
            "/",
            "/apps",
            "/consoles",
            "/console/../sign-out",
            "/console/%2e%2e/sign-out",
            "/console/..\\apps",
            "/console/_sign-in?to=/console",
            "/console/_back?request=x",
            "//evil.example/console",
            "\\\\evil.example/console",
            "/\\evil.example/console",
            "/\t/evil.example/console",
            "https://evil.example/console",
            "https://login.example.com@evil.example/console",
            "https://login.example.com.evil.example/console",
            "https://robin@login.example.com/console",
            "http://login.example.com/console",
            "https://login.example.com:8443/console",
            "javascript:alert(1)//console",
            "data:text/html,/console",
        ] {
            assert_eq!(of_the_console(issuer, bad), None, "{bad}");
        }
        let long = format!("/console/{}", "a".repeat(LONGEST));
        assert_eq!(of_the_console(issuer, &long), None);
    }
}
