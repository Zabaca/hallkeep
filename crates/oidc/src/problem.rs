//! What is said when something is not as it should be: to an app in the words of the standard, and to
//! a person on a page, which others draw.

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::{
    AppId, AskedAt, CameAs, CodeOf, Event, Mention, Outage, RequestFault, ToldApp,
};
use hallkeep_keys::NoKeys;
use serde::Serialize;
use time::Duration;
use uuid::Uuid;

use crate::parameters::{cleaned, cleaned_address, cleaned_client_id, known_words};

/// What is wrong with what an app sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub why: RequestFault,
    /// One of the names that the standard has.
    pub error: &'static str,
    /// For whoever set the app up. Without quotes and backslashes, which the standard does not allow
    /// here.
    pub detail: String,
    /// A box, which keeps the whole small enough to be an error.
    sent: Option<Box<str>>,
    allowed: Vec<String>,
    /// Whom to name in the audit log, where they are known.
    pub person: Option<Box<CameAs>>,
    /// The sign-in that it is about, as the app knows it.
    sign_in: Option<Uuid>,
}

impl Wrong {
    pub fn new(why: RequestFault, error: &'static str, detail: impl Into<String>) -> Self {
        Self {
            why,
            error,
            detail: detail.into(),
            sent: None,
            allowed: Vec::new(),
            person: None,
            sign_in: None,
        }
    }

    pub fn unreadable(detail: impl Into<String>) -> Self {
        Self::new(RequestFault::Unreadable, "invalid_request", detail)
    }

    /// What an app sent, for the audit log only: the words of it that are among these.
    pub fn sent_words(self, sent: &str, known: &[&str]) -> Self {
        self.sent(&known_words(sent, known))
    }

    /// What was wrong, in words of our own, for the audit log only. What an app sent goes through
    /// [`Self::sent_words`], [`Self::sent_client_id`] or [`Self::instead_of`].
    pub fn sent(self, sent: &str) -> Self {
        Self {
            sent: Some(cleaned(sent).into()),
            ..self
        }
    }

    /// The client_id that was wrong, for the audit log only.
    pub fn sent_client_id(self, sent: &str) -> Self {
        self.sent(&cleaned_client_id(sent))
    }

    /// What would have been right, for the audit log only.
    pub fn allowed(self, allowed: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            allowed: allowed.into_iter().map(Into::into).collect(),
            ..self
        }
    }

    /// An address that was not one of these, for the audit log only.
    pub fn instead_of(self, sent: &str, registered: &[String]) -> Self {
        Self {
            sent: Some(cleaned_address(sent, registered).into()),
            ..self.allowed(registered)
        }
    }

    /// Whose request it was, as far as an organization may know.
    pub fn by(self, person: Option<CameAs>) -> Self {
        Self {
            person: person.map(Box::new),
            ..self
        }
    }

    /// The sign-in that it is about. Whoever writes it down sees to it that only the organization they
    /// came through is told who it was.
    pub fn about(self, of: CodeOf) -> Self {
        Self {
            sign_in: Some(of.sid),
            ..self.by(Some(CameAs {
                person: of.person,
                through: of.organization,
            }))
        }
    }

    /// For the audit log. `is_told` is whether the app hears of it, and not only the person on a page.
    pub fn event(&self, app: Option<Mention<AppId>>, asked_at: AskedAt, is_told: bool) -> Event {
        Event::AppRequestRefused {
            app,
            why: self.why,
            sign_in: self.sign_in,
            sent: self.sent.as_deref().map(str::to_owned),
            allowed: self.allowed.clone(),
            asked_at: Some(asked_at),
            told_app: is_told.then(|| ToldApp {
                error: self.error.to_owned(),
                detail: self.detail.clone(),
            }),
        }
    }
}

impl Wrong {
    /// What was sent, as it may be shown, and what would have been right.
    pub fn beside(&self) -> (Option<&str>, &[String]) {
        (self.sent.as_deref(), &self.allowed)
    }
}

/// What a person has to be told on a page, because they cannot be sent back to the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageProblem {
    /// No app has the client id that was sent, or none was.
    AppUnknown {
        reference: String,
    },
    /// The app did not say where to send the person back to, or not to one of its own addresses.
    RedirectAddress {
        app: String,
        reference: String,
    },
    /// What the app sent is no form, or too long to be read.
    Unreadable {
        reference: String,
    },
    /// An app sent someone to sign out, and something is wrong with how it did. Nothing was ended.
    SignOut {
        reference: String,
    },
    /// The request was answered, is too old, or was begun in another browser.
    RequestOver,
    /// Someone tries an app that is not theirs to look after, or that does not exist. Which of the two is
    /// not said.
    NotToTry,
    /// Too many sign-ins were begun from one place.
    TooManyTries {
        wait: Duration,
    },
    NotSetUp,
    /// Something of ours did not work, or the database is away.
    Failed {
        outage: Option<Outage>,
        reference: Option<String>,
    },
}

/// The same for whoever asks from a program.
#[derive(Debug)]
pub enum AppProblem {
    Wrong {
        status: StatusCode,
        error: &'static str,
        detail: String,
        /// Finds the entry in the audit log.
        reference: Option<String>,
        /// How to say who one is.
        authenticate: Option<HeaderValue>,
    },
    /// Too many secrets were wrong.
    TooManyTries(Duration),
    NotSetUp,
    Failed(Failed),
}

/// Something of ours did not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub outage: Option<Outage>,
    /// Finds the line in the log that says what it was.
    pub reference: Option<String>,
}

impl Failed {
    pub fn new(error: impl std::fmt::Display) -> Self {
        let reference = hallkeep_keys::new_reference().ok();
        tracing::error!(reference, "a sign-in to an app could not go on: {error}");
        Self {
            outage: None,
            reference,
        }
    }

    /// Without a reference: nothing is wrong yet, or the log says what is each minute.
    pub fn without_keys(why: NoKeys) -> Self {
        tracing::warn!("a sign-in to an app could not go on: {why}");
        Self {
            outage: Some(why.outage()),
            reference: None,
        }
    }

    pub fn stored<S: hallkeep_core::Storage>(error: S::Error) -> Self {
        Self {
            outage: S::outage(&error),
            ..Self::new(error)
        }
    }
}

impl From<Failed> for PageProblem {
    fn from(failed: Failed) -> Self {
        Self::Failed {
            outage: failed.outage,
            reference: failed.reference,
        }
    }
}

impl From<Failed> for AppProblem {
    fn from(failed: Failed) -> Self {
        Self::Failed(failed)
    }
}

#[derive(Serialize)]
struct Shown<'a> {
    error: &'a str,
    error_description: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<&'a str>,
}

impl IntoResponse for AppProblem {
    fn into_response(self) -> Response {
        const LATER: &str = "Hallkeep cannot answer at the moment. Try again in a moment.";
        let unavailable = StatusCode::SERVICE_UNAVAILABLE;
        let (status, error, detail, reference) = match &self {
            Self::Wrong {
                status,
                error,
                detail,
                reference,
                ..
            } => (*status, *error, detail.as_str(), reference.as_deref()),
            Self::TooManyTries(_) => (
                StatusCode::TOO_MANY_REQUESTS,
                "temporarily_unavailable",
                "The client_id or the secret of the app is wrong, and too many that were came from the same place. Copy both again from where the app was added. The right ones work at once.",
                None,
            ),
            Self::NotSetUp => (
                unavailable,
                "temporarily_unavailable",
                "Hallkeep is not set up yet. Open the link that it printed when it started.",
                None,
            ),
            Self::Failed(failed) => {
                let reference = failed.reference.as_deref();
                match failed.outage {
                    Some(Outage::Starting) => (
                        unavailable,
                        "temporarily_unavailable",
                        "Hallkeep is still starting. Try again in a moment.",
                        reference,
                    ),
                    Some(Outage::KeyClosed) => (
                        unavailable,
                        "server_error",
                        "Hallkeep cannot sign anyone in to an app: its signing key does not open. Whoever runs Hallkeep has to look at it, and its log says what to do.",
                        reference,
                    ),
                    Some(Outage::Away | Outage::Busy) => {
                        (unavailable, "temporarily_unavailable", LATER, reference)
                    }
                    None => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "server_error",
                        "Something went wrong in Hallkeep. Whoever runs it finds the reference in its log.",
                        reference,
                    ),
                }
            }
        };
        let shown = Shown {
            error,
            error_description: detail,
            reference,
        };
        let mut response = (status, Json(shown)).into_response();
        let headers = response.headers_mut();
        match self {
            Self::Wrong {
                authenticate: Some(authenticate),
                ..
            } => {
                headers.insert(header::WWW_AUTHENTICATE, authenticate);
            }
            Self::TooManyTries(wait) => {
                headers.insert(header::RETRY_AFTER, wait.whole_seconds().max(1).into());
            }
            Self::Failed(failed) => {
                if let Some(wait) = failed.outage.and_then(Outage::retry_after) {
                    headers.insert(header::RETRY_AFTER, wait.into());
                }
            }
            _ => {}
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_tried_too_often_is_told_how_long_to_wait() {
        for (wait, told) in [(Duration::seconds(90), "90"), (Duration::ZERO, "1")] {
            let response = AppProblem::TooManyTries(wait).into_response();
            assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
            assert_eq!(response.headers()[header::RETRY_AFTER], told);
        }
    }

    #[test]
    fn what_was_sent_is_cleaned_before_it_is_written_down() {
        let wrong = Wrong::unreadable("a").sent("b\n\u{202e}c").allowed(["d"]);
        let Event::AppRequestRefused { sent, allowed, .. } =
            wrong.event(None, AskedAt::Token, true)
        else {
            panic!("another event");
        };
        assert_eq!(
            (sent.as_deref(), allowed),
            (Some("bc"), vec!["d".to_owned()])
        );
    }
}
