//! What people are told when something is not as it should be. A page for a person, and JSON for the
//! script of the passkey button, both with a code that never changes.

use std::borrow::Cow;

use askama::Template;
use axum::Json;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use hallkeep_core::{A_MOMENT, Outage, Storage};
use serde::Serialize;
use time::Duration;

use crate::assets;

/// A field that cannot be taken as it was filled in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WrongField {
    /// The field's name on the page.
    pub name: &'static str,
    pub message: Cow<'static, str>,
}

/// Words that a module keeps beside its own pages, so that not every one of them is below.
#[derive(Debug, PartialEq, Eq)]
pub struct Told {
    pub status: StatusCode,
    pub code: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
}

impl From<&'static Told> for Problem {
    fn from(told: &'static Told) -> Self {
        Self::Told {
            told,
            reference: None,
        }
    }
}

/// What has had as many letters to people who sign up as it gets. None of them says whether an address is known,
/// since each counts for every address alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Address,
    Network,
    /// The app, or all apps together. Which of the two is in the log alone: it says that others here are flooded.
    App,
    /// At the last button.
    Domain,
    Mailbox,
}

impl Held {
    fn words(self, wait: &str) -> (&'static str, &'static str, String) {
        match self {
            Self::Address => (
                "sign_up_address_held",
                "Letters enough went to this address today",
                format!(
                    "Look at the newest one, also in the spam folder. The next can go out {wait}. This holds up no sign-in of somebody who has been here before."
                ),
            ),
            Self::Network => (
                "sign_up_network_held",
                "Many are signing up from where you are",
                format!(
                    "Nothing is wrong with your address. Try again {wait}, or from another network, such as your phone's."
                ),
            ),
            Self::App => (
                "sign_up_held",
                "Many are signing up just now",
                format!(
                    "Nothing is wrong with your address, and no letter was sent. Try again {wait}. This holds up no sign-in of somebody who has been here before."
                ),
            ),
            Self::Domain => (
                "sign_up_domain_held",
                "Many are signing up with addresses like yours",
                format!(
                    "You have not signed up yet. Go back and try again {wait}. Do it within the hour, or you begin anew. Whoever is invited does not wait."
                ),
            ),
            Self::Mailbox => (
                "sign_up_mailbox_held",
                "Several people have signed up with this mailbox",
                format!(
                    "What stands behind a + in an address makes no other mailbox of it. You have not signed up. Sign in with the address that you signed up with before, or open the app again {wait}. Whoever is invited does not wait."
                ),
            ),
        }
    }
}

/// So many minutes as [`in_about`] says, and never less than it is: whole hours from the first on.
fn minutes_said(wait: Duration) -> u64 {
    let minutes = wait.whole_seconds().max(1).unsigned_abs().div_ceil(60);
    match minutes {
        ..=60 => minutes,
        _ => minutes.div_ceil(60) * 60,
    }
}

/// How long something takes, as one says it.
fn in_about(wait: Duration) -> String {
    match minutes_said(wait) {
        1 => "in a minute".to_owned(),
        60 => "in an hour".to_owned(),
        minutes @ ..60 => format!("in {minutes} minutes"),
        minutes => format!("in {} hours", minutes / 60),
    }
}

/// Everything that can be wrong, with the words for it. None of them says whether a person exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    NotFound,
    Method,
    NotSetUp,
    /// A setup or recovery link that does not work, with the command that makes another.
    LinkOver {
        command: &'static str,
    },
    /// The browser says that the request comes from another site, or not where it comes from.
    FromElsewhere,
    /// The token of the page is missing, or belongs to another browser cookie.
    PageOver,
    Unreadable,
    TooLong,
    Fields(Vec<WrongField>),
    /// The state between a passkey's two steps is not there any more.
    StepOver,
    PasskeyNotMade,
    /// The same whatever was wrong, and whether or not anyone has the passkey (refusal R13).
    PasskeyRefused {
        reference: String,
    },
    PersonDisabled {
        reference: String,
    },
    /// Adding a passkey needs a sign-in from a moment ago.
    SignInAgain,
    /// An app sent someone here by a name that no app has.
    AppUnknown {
        reference: String,
    },
    /// An app asked to have someone sent to an address that is not its own. The page does not say
    /// which: whoever made the address would have their words on it.
    AppAddress {
        app: String,
        reference: String,
    },
    /// What an app sent with someone is no form, or a longer one than Hallkeep reads.
    AppRequest {
        reference: String,
    },
    /// An app sent someone here to sign out, and something is wrong with how it did.
    AppSignOut {
        reference: String,
    },
    /// What someone was on the way to was finished, is too old, or was begun in another browser.
    RequestOver,
    /// The same for a program that wanted to be let in: it was answered, or is over.
    ProgramAnswered,
    /// Too much was tried from one place, or about one thing.
    TooManyTries {
        wait: Duration,
    },
    /// No more letters go out to people who sign up, for a while.
    SignUpHeld {
        by: Held,
        wait: Duration,
    },
    /// The words are the module's whose page it is.
    Told {
        told: &'static Told,
        reference: Option<String>,
    },
    TookTooLong,
    /// The database is away or busy, which passes.
    Outage {
        outage: Outage,
        reference: Option<String>,
    },
    /// The reference finds the line in the log that says what it was.
    Failed {
        reference: Option<String>,
    },
}

#[derive(Serialize)]
struct Shown<'a> {
    code: &'static str,
    title: &'static str,
    detail: String,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    fields: &'a [WrongField],
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<&'a str>,
}

#[derive(Template)]
#[template(path = "problem.html")]
struct ProblemPage<'a> {
    assets: &'static str,
    shown: Shown<'a>,
}

impl ProblemPage<'_> {
    /// Whether nothing of Hallkeep's helps them on. Whoever could not sign up, or
    /// not join yet, has no apps here, most likely.
    fn leads_nowhere(&self) -> bool {
        matches!(
            self.shown.code,
            "not_set_up"
                | "link_over"
                | "invitation_not_ready"
                | "sign_up_not_open"
                | "sign_up_not_there"
                | "sign_up_throwaway_address"
                | "sign_up_wrong_domain"
                | "sign_up_changed"
        )
    }

    /// Whether what they were doing goes on from the page about how they sign in. It asks for a new
    /// sign-in first, where that is what is missing.
    fn is_about_ways_in(&self) -> bool {
        matches!(
            self.shown.code,
            "sign_in_again"
                | "last_way_in"
                | "last_named_owner"
                | "means_gone"
                | "address_not_shown"
                | "address_taken"
                | "sign_up_other_address"
        )
    }
}

impl Problem {
    /// Something of ours did not work. What it was goes to the log, and only a number to the person.
    pub fn failed(error: impl std::fmt::Display) -> Self {
        let reference = hallkeep_keys::new_reference().ok();
        tracing::error!(reference, "a page could not be made: {error}");
        Self::Failed { reference }
    }

    /// The store did not do its work. That is a fault, or it passes.
    pub fn stored<S: Storage>(error: S::Error) -> Self {
        match (S::outage(&error), Self::failed(error)) {
            (Some(outage), Self::Failed { reference }) => Self::Outage { outage, reference },
            (_, failed) => failed,
        }
    }

    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound | Self::LinkOver { .. } => StatusCode::NOT_FOUND,
            Self::Method => StatusCode::METHOD_NOT_ALLOWED,
            Self::NotSetUp | Self::TookTooLong | Self::Outage { .. } => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Self::FromElsewhere
            | Self::PageOver
            | Self::PasskeyRefused { .. }
            | Self::PersonDisabled { .. }
            | Self::SignInAgain => StatusCode::FORBIDDEN,
            Self::Unreadable
            | Self::AppUnknown { .. }
            | Self::AppAddress { .. }
            | Self::AppRequest { .. }
            | Self::AppSignOut { .. } => StatusCode::BAD_REQUEST,
            Self::RequestOver | Self::ProgramAnswered => StatusCode::GONE,
            Self::TooLong => StatusCode::PAYLOAD_TOO_LARGE,
            Self::TooManyTries { .. } | Self::SignUpHeld { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Told { told, .. } => told.status,
            Self::Fields(_) | Self::PasskeyNotMade => StatusCode::UNPROCESSABLE_ENTITY,
            Self::StepOver => StatusCode::CONFLICT,
            Self::Failed { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn shown(&self) -> Shown<'_> {
        let (code, title, detail) = match self {
            Self::NotFound => (
                "page_not_found",
                "There is no page here",
                "Check the address, or start again from the first page.",
            ),
            Self::Method => (
                "method_not_allowed",
                "This address does not take that",
                "Go back to the page you came from and use its button.",
            ),
            Self::NotSetUp => (
                "not_set_up",
                "Hallkeep is not set up yet",
                "Whoever runs it finds a link in what Hallkeep wrote when it started. The command \"hallkeep setup-link\" makes a new one.",
            ),
            Self::LinkOver { command } => {
                return Shown {
                    code: "link_over",
                    title: "This link does not work any more",
                    detail: format!(
                        "A link works once and for an hour. Whoever runs Hallkeep makes a new one with the command \"{command}\"."
                    ),
                    fields: &[],
                    reference: None,
                };
            }
            Self::FromElsewhere => (
                "request_from_elsewhere",
                "This did not come from Hallkeep's own page",
                "Nothing was done. Open Hallkeep at its own address and try there.",
            ),
            Self::PageOver => (
                "page_out_of_date",
                "This page is out of date",
                "Nothing was done. Load the page again. If this goes on, allow cookies for this address.",
            ),
            Self::Unreadable => (
                "request_unreadable",
                "Hallkeep could not read what was sent",
                "Nothing was done. Load the page again and try once more.",
            ),
            Self::TooLong => (
                "request_too_long",
                "That is more than Hallkeep takes at once",
                "Nothing was done. Shorten what you typed and try again.",
            ),
            Self::Fields(_) => (
                "fields_wrong",
                "Something needs another look",
                "Look at what is marked, then try again.",
            ),
            Self::StepOver => (
                "passkey_step_over",
                "That took too long, or was already used",
                "Nothing was done. Press the button again.",
            ),
            Self::PasskeyNotMade => (
                "passkey_not_made",
                "The passkey could not be kept",
                "What your device sent does not fit this page. Press the button again, and use a passkey that asks for your fingerprint, face or screen lock.",
            ),
            Self::PasskeyRefused { .. } => (
                "passkey_refused",
                "That passkey does not work here",
                "Try another passkey. If this one used to work, someone who runs Hallkeep can look the number up.",
            ),
            Self::PersonDisabled { .. } => (
                "person_disabled",
                "Your sign-in is turned off",
                "What you showed is right, and nobody can sign in as you at the moment. Someone who runs Hallkeep can turn it on again.",
            ),
            Self::SignInAgain => (
                "sign_in_again",
                "Sign in again first",
                "Nothing was changed. How you sign in opens everything you can open, so to change it Hallkeep asks for a sign-in from the last few minutes. Go to the page about how you sign in: it asks you for one, and then you can do this again.",
            ),
            Self::AppUnknown { .. } => (
                "app_unknown",
                "Hallkeep does not know this app",
                "The app that sent you here gave a name that no app has. Nothing is wrong with your sign-in, and there is nothing for you to change. Whoever looks after the app can put it right.",
            ),
            Self::AppAddress { app, reference } => {
                return Shown {
                    code: "app_address_unknown",
                    title: "This app cannot sign you in yet",
                    detail: format!(
                        "{app} asked Hallkeep to send you to an address that is not set up for it, so Hallkeep stopped here. Nothing is wrong with your sign-in. Whoever looks after {app} can put it right."
                    ),
                    fields: &[],
                    reference: Some(reference),
                };
            }
            Self::AppRequest { .. } => (
                "app_request_unreadable",
                "Hallkeep could not read what the app sent",
                "Nothing is wrong with your sign-in, and there is nothing for you to change. Whoever looks after the app can put it right: it has to send its request in the address, or as a form of at most 16 KiB (application/x-www-form-urlencoded).",
            ),
            Self::AppSignOut { .. } => (
                "sign_out_request",
                "The app could not sign you out here",
                "Hallkeep could not take what the app sent, so nothing has ended. You did nothing wrong, and you can sign out of Hallkeep yourself. Whoever looks after the app can put it right.",
            ),
            Self::RequestOver => (
                "request_over",
                "This sign-in is over",
                "It was finished already, took longer than an hour, or was begun in another browser. Open the app again to begin a new one.",
            ),
            Self::ProgramAnswered => (
                "program_answered",
                "This was answered already",
                "If you pressed twice, your first answer counts: look in the program whether it was let in. It is also over an hour after it began, and in another browser. Then begin again in the program.",
            ),
            Self::TooManyTries { wait } | Self::SignUpHeld { wait, .. } if *wait <= A_MOMENT => (
                "try_again",
                "Try again in a moment",
                "Nothing was done with this try, and nothing that you typed was looked at. Go back and do it once more.",
            ),
            Self::TooManyTries { .. } => (
                "too_many_tries",
                "That was tried too often",
                "Nothing was done with this try. Wait a few minutes, then try again. If you have a passkey, that can get you in meanwhile.",
            ),
            Self::SignUpHeld { by, wait } => {
                let (code, title, detail) = by.words(&in_about(*wait));
                return Shown {
                    code,
                    title,
                    detail,
                    fields: &[],
                    reference: None,
                };
            }
            Self::Told { told, .. } => (told.code, told.title, told.detail),
            Self::TookTooLong => (
                "took_too_long",
                "Hallkeep could not answer in time",
                "Try again in a moment. If you were changing something, look first whether it was done.",
            ),
            Self::Outage {
                outage: Outage::Away,
                ..
            } => (
                "database_unavailable",
                "Hallkeep cannot reach its database",
                "Try again in a moment. If you were changing something, look first whether it was done. If this goes on, tell whoever runs Hallkeep.",
            ),
            Self::Outage {
                outage: Outage::Busy,
                ..
            } => (
                "database_busy",
                "Hallkeep is doing as much as it can",
                "Try again in a moment. If you were changing something, look first whether it was done.",
            ),
            Self::Outage {
                outage: Outage::Starting,
                ..
            } => (
                "starting",
                "Hallkeep is still starting",
                "It takes a few seconds before anyone can sign in to an app. Try again in a moment. If this goes on, tell whoever runs Hallkeep.",
            ),
            Self::Outage {
                outage: Outage::KeyClosed,
                ..
            } => (
                "signing_key_closed",
                "Hallkeep cannot sign anyone in to an app",
                "You did nothing wrong, and trying again does not help. Tell whoever runs Hallkeep: its signing key does not open, and its log says what to do.",
            ),
            Self::Failed { .. } => (
                "failed",
                "Something went wrong here",
                "It is a fault of Hallkeep and nothing you did. Try again in a moment.",
            ),
        };
        Shown {
            code,
            title,
            detail: detail.to_owned(),
            fields: match self {
                Self::Fields(fields) => fields,
                _ => &[],
            },
            reference: match self {
                Self::PasskeyRefused { reference }
                | Self::PersonDisabled { reference }
                | Self::AppUnknown { reference }
                | Self::AppRequest { reference }
                | Self::AppSignOut { reference } => Some(reference),
                Self::Outage { reference, .. }
                | Self::Failed { reference }
                | Self::Told { reference, .. } => reference.as_deref(),
                _ => None,
            },
        }
    }

    /// As whoever asked with these headers reads it.
    pub fn answer(&self, asked: &HeaderMap) -> Response {
        let script = asked
            .get(header::ACCEPT)
            .is_some_and(|accepts| accepts == "application/json");
        let shown = self.shown();
        let status = self.status();
        let mut response = if script {
            (status, Json(shown)).into_response()
        } else {
            let assets = assets::version();
            match (ProblemPage { assets, shown }).render() {
                Ok(page) => (status, Html(page)).into_response(),
                Err(error) => {
                    tracing::error!("the page for a problem could not be made: {error}");
                    status.into_response()
                }
            }
        };
        if let Self::TooManyTries { wait } | Self::SignUpHeld { wait, .. } = self {
            let wait = match self {
                // As long as the page says.
                Self::SignUpHeld { .. } if *wait > A_MOMENT => minutes_said(*wait) * 60,
                _ => wait.whole_seconds().max(1).unsigned_abs(),
            };
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, wait.into());
        }
        if let Self::Outage { outage, .. } = self
            && let Some(wait) = outage.retry_after()
        {
            let headers = response.headers_mut();
            headers.insert(header::RETRY_AFTER, wait.into());
        }
        protect(response.headers_mut());
        response
    }
}

/// Only [`dress`] knows who asked, so it makes the words.
impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let mut response = self.status().into_response();
        response.extensions_mut().insert(self);
        response
    }
}

/// Gives each problem its words, and everything the headers that protect it.
pub async fn dress(request: Request, next: Next) -> Response {
    let asked = request.headers().clone();
    let mut response = next.run(request).await;
    if let Some(problem) = response.extensions_mut().remove::<Problem>() {
        let mut dressed = problem.answer(&asked);
        // A cookie that was set on the way.
        for cookie in response.headers().get_all(header::SET_COOKIE) {
            let headers = dressed.headers_mut();
            headers.append(header::SET_COOKIE, cookie.clone());
        }
        // A page whose own address is a secret says so itself.
        if let Some(policy) = response.headers().get(header::REFERRER_POLICY) {
            let headers = dressed.headers_mut();
            headers.insert(header::REFERRER_POLICY, policy.clone());
        }
        return dressed;
    }
    protect(response.headers_mut());
    response
}

/// `same-origin` for the referrer: with none at all, browsers also hide where a form comes from.
const PROTECTION: [(HeaderName, HeaderValue); 6] = [
    (
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        ),
    ),
    (header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")),
    (
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    ),
    (
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    ),
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    ),
    (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
];

pub(crate) fn protect(headers: &mut HeaderMap) {
    for (name, value) in PROTECTION {
        // What an asset says of its own caching stays.
        headers.entry(name).or_insert(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_of_ours_is_told_by_its_number_alone() {
        let problem = Problem::failed("the database said this");
        let shown = problem.shown();
        assert_eq!(shown.reference.unwrap().len(), 9);
        let told = serde_json::to_string(&shown).unwrap();
        assert!(!told.contains("database"), "{told}");
    }

    /// Whoever pressed a button once is told so when there was no turn to count it, and that is no fault of theirs.
    #[test]
    fn whoever_waits_for_a_moment_did_nothing_too_often() {
        let tried = |wait| Problem::TooManyTries { wait };
        let held = |by| move |wait| Problem::SignUpHeld { by, wait };
        let all: [(&dyn Fn(Duration) -> Problem, &str); 6] = [
            (&tried, "too_many_tries"),
            (&held(Held::Address), "sign_up_address_held"),
            (&held(Held::Network), "sign_up_network_held"),
            (&held(Held::App), "sign_up_held"),
            (&held(Held::Domain), "sign_up_domain_held"),
            (&held(Held::Mailbox), "sign_up_mailbox_held"),
        ];
        for (problem, code) in all {
            assert_eq!(problem(A_MOMENT).shown().code, "try_again");
            let longer = problem(A_MOMENT + Duration::SECOND);
            assert_eq!(longer.shown().code, code);
            for one in [problem(A_MOMENT), longer] {
                assert_eq!(one.status(), StatusCode::TOO_MANY_REQUESTS);
            }
        }
    }

    /// Whoever asks by a program is told the same time as whoever reads the page, and never less than it takes.
    #[test]
    fn the_header_says_the_time_that_the_page_says() {
        for (wait, says, header) in [
            (1, "Try again in a moment", "1"),
            (3, "in a minute.", "60"),
            (60, "in a minute.", "60"),
            (61, "in 2 minutes.", "120"),
            (3_541, "in an hour.", "3600"),
            (3_601, "in 2 hours.", "7200"),
            (15 * 3_600, "in 15 hours.", "54000"),
        ] {
            let wait = Duration::seconds(wait);
            let problem = Problem::SignUpHeld {
                by: Held::App,
                wait,
            };
            let shown = problem.shown();
            let told = format!("{}. {}", shown.title, shown.detail);
            assert!(told.contains(says), "{told}");
            let answer = problem.answer(&HeaderMap::new());
            assert_eq!(answer.headers()[header::RETRY_AFTER], header);
        }
    }

    #[test]
    fn a_database_that_is_away_or_busy_is_no_fault_of_hallkeeps() {
        for (outage, code) in [
            (Outage::Away, "database_unavailable"),
            (Outage::Busy, "database_busy"),
            (Outage::Starting, "starting"),
            (Outage::KeyClosed, "signing_key_closed"),
        ] {
            let reference = Some("7F3K-20QX".to_owned());
            let problem = Problem::Outage { outage, reference };
            assert_eq!(problem.status(), StatusCode::SERVICE_UNAVAILABLE);
            let shown = problem.shown();
            assert_eq!((shown.code, shown.reference), (code, Some("7F3K-20QX")));
        }
    }
}
