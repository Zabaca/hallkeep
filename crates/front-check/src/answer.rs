//! What a proxy is told, which it passes on to whoever asked. Every answer but one refuses.

use axum::Json;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::Outage;
use hallkeep_keys::NoKeys;
use serde::Serialize;
use time::Duration;

/// Why someone is not let through, or one of our own pages on an app's host does not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The proxy did not say what was asked for.
    Unclear,
    /// No app has this host, or whoever asks is no proxy of it. The two are not told apart.
    ProxyUnknown,
    TooManyTries(Duration),
    /// A header of ours came with the request.
    SentHeaders,
    /// The proxy asks about our own pages in place of sending them here.
    OwnPath,
    CookieTwice,
    /// Nobody is signed in, or not any more. `sign_in_at` is where to, for someone who opens a page.
    SignIn {
        sign_in_at: Option<String>,
    },
    /// Whoever is signed in may not open the app.
    NoAccess,
    NotSetUp,
    /// Something of ours did not work.
    Failed {
        outage: Option<Outage>,
        reference: Option<String>,
    },
}

#[derive(Serialize)]
struct Shown<'a> {
    code: &'static str,
    detail: &'static str,
    fix: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<&'a str>,
}

impl Refusal {
    /// Something of ours did not work. What it was goes to the log.
    pub fn failed(error: impl std::fmt::Display) -> Self {
        let reference = hallkeep_keys::new_reference().ok();
        tracing::error!(reference, "a front check could not be made: {error}");
        Self::Failed {
            outage: None,
            reference,
        }
    }

    /// Without a reference: nothing is wrong yet, or the log says what is each minute.
    pub fn without_keys(why: NoKeys) -> Self {
        tracing::warn!("a front check could not be made: {why}");
        Self::Failed {
            outage: Some(why.outage()),
            reference: None,
        }
    }

    pub fn stored<S: hallkeep_core::Storage>(error: S::Error) -> Self {
        let outage = S::outage(&error);
        match Self::failed(error) {
            Self::Failed { reference, .. } => Self::Failed { outage, reference },
            other => other,
        }
    }

    /// The status, a code that never changes, what is the matter and what to do.
    fn words(&self) -> (StatusCode, &'static str, &'static str, &'static str) {
        const SEE: &str = "Whoever runs the proxy finds what to correct in Hallkeep's guide to front checks, docs/front-check.";
        const LATER: &str = "Try again in a moment.";
        match self {
            Self::Unclear => (
                StatusCode::FORBIDDEN,
                "question_unclear",
                "The proxy in front of this app did not say clearly to Hallkeep what was asked for, so nobody is let through.",
                SEE,
            ),
            Self::ProxyUnknown => (
                StatusCode::FORBIDDEN,
                "proxy_unknown",
                "No app has a front check at this host that this proxy may ask for, so nobody is let through.",
                SEE,
            ),
            Self::TooManyTries(_) => (
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_tries",
                "Too many wrong proxy keys were shown from the same place.",
                "Check the key that the proxy has, then try again after the time in Retry-After.",
            ),
            Self::SentHeaders => (
                StatusCode::FORBIDDEN,
                "header_sent",
                "The request came with a header whose name begins with Hallkeep. Only Hallkeep may say who someone is, so it is not let through.",
                "Leave the header out. If you did not send one, the proxy in front of this app has to remove such headers before it asks. See Hallkeep's guide to front checks, docs/front-check.",
            ),
            Self::OwnPath => (
                StatusCode::FORBIDDEN,
                "own_path_not_sent_on",
                "The proxy in front of this app asks about addresses under /_hallkeep/, and has to send them to Hallkeep. Nobody can sign in before it does.",
                SEE,
            ),
            Self::CookieTwice => (
                StatusCode::FORBIDDEN,
                "cookie_twice",
                "Your browser sent the cookie of your sign-in twice, and nothing says which one is yours.",
                "Clear the cookies of this site, then open it again.",
            ),
            Self::SignIn { .. } => (
                StatusCode::UNAUTHORIZED,
                "sign_in_missing",
                "Nobody is signed in to this app, or not any more.",
                "Open the app in a browser to sign in, then do this again.",
            ),
            Self::NoAccess => (
                StatusCode::FORBIDDEN,
                "no_access",
                "You are signed in, and may not open this app.",
                "Ask someone who runs it to give you access. Opening it in a browser says more.",
            ),
            Self::NotSetUp => (
                StatusCode::SERVICE_UNAVAILABLE,
                "not_set_up",
                "Hallkeep is not set up yet.",
                "Open the link that it printed when it started.",
            ),
            Self::Failed {
                outage: Some(Outage::Starting),
                ..
            } => (
                StatusCode::SERVICE_UNAVAILABLE,
                "starting",
                "Hallkeep is still starting, so nobody is let through yet.",
                LATER,
            ),
            Self::Failed {
                outage: Some(Outage::KeyClosed),
                ..
            } => (
                StatusCode::SERVICE_UNAVAILABLE,
                "signing_key_closed",
                "Hallkeep's signing key does not open, so nobody is let through.",
                "Whoever runs Hallkeep has to look at it, and its log says what to do.",
            ),
            Self::Failed {
                outage: Some(Outage::Away | Outage::Busy),
                ..
            } => (
                StatusCode::SERVICE_UNAVAILABLE,
                "database_unavailable",
                "Hallkeep cannot say at the moment who may open this app, so nobody is let through.",
                LATER,
            ),
            Self::Failed { outage: None, .. } => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed",
                "Something went wrong in Hallkeep, so nobody is let through.",
                "Try again in a moment. If it goes on, whoever runs Hallkeep finds the reference in its log.",
            ),
        }
    }

    /// `reads_pages` is whether a person reads it, and `may_redirect` whether the proxy passes on a
    /// redirect. nginx does not: it takes the address out of the answer and makes its own.
    pub fn answer(&self, reads_pages: bool, may_redirect: bool) -> Response {
        let (mut status, code, detail, fix) = self.words();
        let reference = match self {
            Self::Failed { reference, .. } => reference.as_deref(),
            _ => None,
        };
        let sign_in_at = match self {
            Self::SignIn { sign_in_at } => sign_in_at.as_deref(),
            _ => None,
        };
        if sign_in_at.is_some() && may_redirect {
            status = StatusCode::SEE_OTHER;
        }
        let mut response = if reads_pages {
            let reference = reference.map(|one| format!("\n\nReference: {one}"));
            let text = format!("{detail}\n\n{fix}{}\n", reference.unwrap_or_default());
            (status, text).into_response()
        } else {
            let shown = Shown {
                code,
                detail,
                fix,
                reference,
            };
            (status, Json(shown)).into_response()
        };
        let headers = response.headers_mut();
        protect(headers);
        if let Some(to) = sign_in_at.and_then(|to| HeaderValue::from_str(to).ok()) {
            headers.insert(header::LOCATION, to);
        }
        if let Self::TooManyTries(wait) = self {
            headers.insert(header::RETRY_AFTER, wait.whole_seconds().max(1).into());
        }
        if let Self::Failed { outage, .. } = self
            && let Some(wait) = outage.and_then(Outage::retry_after)
        {
            headers.insert(header::RETRY_AFTER, wait.into());
        }
        response
    }
}

/// None of this is kept, or read as something else than it is, and no address is told on.
pub fn protect(headers: &mut HeaderMap) {
    for (name, value) in [
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
}
