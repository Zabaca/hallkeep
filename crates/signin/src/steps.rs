//! The two steps of using a passkey: Hallkeep asks, and the browser answers. What is needed to check
//! the answer stays in the database in between, for one use.

use std::collections::HashMap;

use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use axum::http::header::{HeaderValue, SET_COOKIE};
use axum::response::{IntoResponse, Response};
use axum::{Form, Json};
use hallkeep_core::{Agreed, Keeps, NameParts, OrganizationId, RequestId, StepId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;
use webauthn_rs::prelude::{DiscoverableAuthentication, PasskeyRegistration};

use crate::problem::Problem;
use crate::sign_in::Asked;
use crate::sign_up::SentPlace;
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
        /// The page of their own that they go to first.
        #[serde(default)]
        then: Option<String>,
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
        /// Whether what they had goes on working, as they chose. None when there was nothing to ask about.
        keeps_old: Option<bool>,
    },
    Add {
        state: PasskeyRegistration,
        person: Uuid,
        name: String,
        /// Where they were going.
        #[serde(default)]
        request: Option<String>,
        #[serde(default)]
        through: Option<String>,
    },
    Join {
        state: PasskeyRegistration,
        /// The hash of the invitation's link.
        link: [u8; 32],
        person: Uuid,
        /// What somebody new calls themselves. None for someone who signs in here already.
        name: Option<String>,
        /// What of their own stays with somebody who signs in here already.
        keeps: Keeps,
        /// The first and last name that they typed, if any.
        #[serde(default)]
        parts: NameParts,
    },
    SignUp {
        state: PasskeyRegistration,
        /// Where they were going.
        request: Option<String>,
        /// The digits of somebody new. None for someone who signs in here already.
        code: Option<Uuid>,
        person: Uuid,
        name: String,
        parts: NameParts,
        /// Where they come into, as the page said it.
        #[serde(default)]
        place: SentPlace,
        /// Of someone who signs in here already, as are the next two: whether an invitation is open to them, and what
        /// stays with them.
        address: String,
        #[serde(default)]
        is_invited: bool,
        keeps: Keeps,
        /// See [`Asked::account`](crate::sign_in::Asked).
        #[serde(default)]
        account: Option<Uuid>,
        /// What the page on which they pressed asked them to agree to.
        #[serde(default)]
        agreed: Option<Agreed>,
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

/// What a form sends that works without a script, once it is known to come from a page made for this
/// browser: where they were going, and what they filled in.
pub struct Posted<T>(pub Here, pub Asked, pub T);

/// What a form fills in that is a button alone.
#[derive(Deserialize)]
pub struct Nothing {}

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Posted<T> {
    type Rejection = Problem;

    async fn from_request(request: Request, state: &S) -> Result<Self, Problem> {
        let here = request.extensions().get::<Here>().cloned();
        let here = here.ok_or(Problem::NotFound)?;
        let sent = Form::<HashMap<String, String>>::from_request(request, state).await;
        let Form(mut sent) = sent.map_err(|rejected| unread(rejected.status()))?;
        let form = sent.remove("form").ok_or(Problem::Unreadable)?;
        let here = here.of_form(&form).ok_or(Problem::PageOver)?;
        let sent: Value = sent.into_iter().collect();
        let asked = serde_json::from_value(sent.clone()).map_err(|_| Problem::Unreadable)?;
        let filled_in = serde_json::from_value(sent).map_err(|_| Problem::Unreadable)?;
        Ok(Self(here, asked, filled_in))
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
