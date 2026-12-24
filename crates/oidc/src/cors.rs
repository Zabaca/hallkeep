//! Whom a browser lets read our answers: apps that run in a page, from the origins of their own
//! redirect addresses. Without this it lets nobody, which is right for all of our other addresses.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use url::Url;

use crate::problem::AppProblem;
use crate::{App, Pages, Storage};

/// The origin that a page of another site says it has. None when there is none that could be an app's.
fn origin(headers: &HeaderMap) -> Option<&str> {
    let mut sent = headers.get_all(header::ORIGIN).into_iter();
    let origin = sent.next()?.to_str().ok()?;
    let url = Url::parse(origin).ok()?;
    let is_plain = url.origin().ascii_serialization() == origin;
    (sent.next().is_none() && is_plain && matches!(url.scheme(), "https" | "http"))
        .then_some(origin)
}

/// Runs around the routes that an app's page may call, and answers what a browser asks before.
pub async fn allow<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    request: Request,
    next: Next,
) -> Response {
    let origin = origin(request.headers()).map(str::to_owned);
    let allowed = match &origin {
        None => None,
        // When it cannot be looked up, the browser is told nothing, and so lets nobody.
        Some(origin) => match app.storage.is_origin_of_an_app(origin).await {
            Ok(true) => HeaderValue::from_str(origin).ok(),
            Ok(false) => None,
            Err(error) => {
                tracing::error!("an app's origin could not be looked up: {error}");
                None
            }
        },
    };
    let asks_before = request.method() == Method::OPTIONS;
    let mut response = if asks_before {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    headers.append(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = allowed {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        if asks_before {
            let methods = HeaderValue::from_static("GET, POST");
            headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, methods);
            let sent = HeaderValue::from_static("authorization, content-type");
            headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, sent);
            let kept = HeaderValue::from_static("600");
            headers.insert(header::ACCESS_CONTROL_MAX_AGE, kept);
        } else {
            let read = HeaderValue::from_static("www-authenticate");
            headers.insert(header::ACCESS_CONTROL_EXPOSE_HEADERS, read);
        }
    }
    response
}

/// For a method that an address does not take.
pub async fn method() -> AppProblem {
    AppProblem::Wrong {
        status: StatusCode::METHOD_NOT_ALLOWED,
        error: "invalid_request",
        detail: "This address does not take this method. The header Allow names those it takes."
            .to_owned(),
        reference: None,
        authenticate: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_is_one_and_nothing_but_an_origin() {
        let read = |sent: &[&str]| {
            let mut headers = HeaderMap::new();
            for one in sent {
                headers.append(header::ORIGIN, HeaderValue::from_str(one).unwrap());
            }
            origin(&headers).map(str::to_owned)
        };
        for good in [
            "https://a.example.com",
            "http://localhost:3000",
            "https://[::1]:8443",
        ] {
            assert_eq!(read(&[good]).as_deref(), Some(good));
        }
        for bad in [
            &[][..],
            &["null"],
            &[""],
            &["https://a.example.com/"],
            &["https://a.example.com/b"],
            &["https://A.example.com"],
            &["https://a.example.com:443"],
            &["https://robin@a.example.com"],
            &["com.example.app://a"],
            &["https://a.example.com", "https://a.example.com"],
        ] {
            assert_eq!(read(bad), None, "{bad:?}");
        }
    }
}
