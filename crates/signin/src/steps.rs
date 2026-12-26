//! The two steps of using a passkey: Hallkeep asks, and the browser answers. What is needed to check
//! the answer stays in the database in between, for one use.

use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use axum::http::header::{HeaderValue, SET_COOKIE};
use axum::response::{IntoResponse, Response};
use axum::{Form, Json};
use hallkeep_core::{OrganizationId, RequestId, StepId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use webauthn_rs::prelude::{DiscoverableAuthentication, PasskeyRegistration};

use crate::problem::Problem;
use crate::site::Here;
use crate::{App, Storage};

/// What is kept between the steps. Each kind is good only for the button that made it. Whose passkey
/// it is stays on the server: a person's id is not for others to see.
#[derive(Serialize, Deserialize)]
pub enum Step {
    SignIn {
        state: DiscoverableAuthentication,
        request: Option<RequestId>,
        /// The organization that they chose to open the app through.
        through: Option<OrganizationId>,
    },
    SetUp {
        state: PasskeyRegistration,
        link: [u8; 32],
        person: Uuid,
        organization: String,
        name: String,
        address: String,
    },
    Recover {
        state: PasskeyRegistration,
        link: [u8; 32],
        person: Uuid,
    },
    Add {
        state: PasskeyRegistration,
        person: Uuid,
        name: String,
    },
    // 12
    Join {
        state: PasskeyRegistration,
        /// The hash of the invitation's link.
        link: [u8; 32],
        person: Uuid,
        /// What somebody new calls themselves. None for someone who signs in here already.
        name: Option<String>,
    },
}

/// What the script sends, once it is known to come from a page made for this browser, and what that
/// page was made with.
pub struct Sent<T>(pub Here, pub T);

#[derive(Deserialize)]
struct Envelope<T> {
    form: String,
    data: T,
}

/// The browser's answer to the first step.
#[derive(Deserialize)]
pub struct Answer<C> {
    pub step: StepId,
    pub credential: C,
}

/// Why nothing was read of what a page sent.
fn unread(status: StatusCode) -> Problem {
    if status == StatusCode::PAYLOAD_TOO_LARGE {
        Problem::TooLong
    } else {
        Problem::Unreadable
    }
}

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Sent<T> {
    type Rejection = Problem;

    async fn from_request(request: Request, state: &S) -> Result<Self, Problem> {
        let here = request.extensions().get::<Here>().cloned();
        let here = here.ok_or(Problem::NotFound)?;
        let sent = Json::<Envelope<T>>::from_request(request, state).await;
        let Json(sent) = sent.map_err(|rejected| unread(rejected.status()))?;
        let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
        Ok(Self(here, sent.data))
    }
}

/// What such a page sends when its script did not load: its button is one of a plain form then. The
/// answer is the page once more, with what was typed.
pub struct Lost<T>(pub Here, pub T);

#[derive(Deserialize)]
struct Plain<T> {
    form: String,
    #[serde(flatten)]
    typed: T,
}

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Lost<T> {
    type Rejection = Problem;

    async fn from_request(request: Request, state: &S) -> Result<Self, Problem> {
        let here = request.extensions().get::<Here>().cloned();
        let here = here.ok_or(Problem::NotFound)?;
        let sent = Form::<Plain<T>>::from_request(request, state).await;
        let Form(sent) = sent.map_err(|rejected| unread(rejected.status()))?;
        let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
        Ok(Self(here, sent.typed))
    }
}

impl<S: Storage> App<S> {
    /// Keeps a step and gives the browser what it is asked.
    pub async fn ask(&self, here: &Here, step: &Step, options: Value) -> Result<Response, Problem> {
        let data = serde_json::to_string(step).map_err(Problem::failed)?;
        let now = OffsetDateTime::now_utc();
        let kept = self
            .storage
            .keep_step(here.browser(), here.from, &data, now);
        let id = kept.await.map_err(Problem::stored::<S>)?;
        Ok(Json(json!({ "step": id, "options": options })).into_response())
    }

    /// Takes a step out. Whatever comes of the answer, it cannot be tried again.
    pub async fn step(&self, here: &Here, id: StepId) -> Result<Step, Problem> {
        let now = OffsetDateTime::now_utc();
        let taken = self.storage.take_step(id, here.browser(), now);
        let data = taken.await.map_err(Problem::stored::<S>)?;
        let data = data.ok_or(Problem::StepOver)?;
        serde_json::from_str(&data).map_err(Problem::failed)
    }
}

/// Tells the script where to go, with the session's cookie.
pub fn go(to: &str, cookie: Option<HeaderValue>) -> Response {
    let mut response = Json(json!({ "go": to })).into_response();
    if let Some(cookie) = cookie {
        response.headers_mut().append(SET_COOKIE, cookie);
    }
    response
}
