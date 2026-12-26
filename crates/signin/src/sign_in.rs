//! Signing in with a passkey, and signing out.

use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Extension, Form};
use hallkeep_core::{
    OrganizationId, PendingRequest, PersonId, RequestId, SignInRefusal, SignedInBy, Try,
};
use hallkeep_keys::{TokenKind, new_reference};
use serde::Deserialize;
use time::OffsetDateTime;
use uuid::Uuid;
use webauthn_rs::prelude::PublicKeyCredential;

use crate::pages::{Frame, SignInPage, show};
use crate::problem::Problem;
use crate::site::{Here, secret_value};
use crate::steps::{Answer, Lost, Sent, Step, go};
use crate::{App, Storage};

/// What can be asked of a page in its address. Anything else in it is passed over.
#[derive(Default, Deserialize)]
pub struct Asked {
    /// The id of a pending request. It is text here, so that one that is no id is none.
    #[serde(default)]
    pub request: Option<String>,
    /// The id of the organization that they chose to open the app through.
    #[serde(default)]
    pub through: Option<String>,
    #[serde(default, rename = "signed-out")]
    signed_out: Option<String>,
}

impl Asked {
    /// An address that cannot be read, such as one that names two requests, asks for nothing.
    pub fn of(read: Result<Query<Self>, QueryRejection>) -> Self {
        read.map(|Query(asked)| asked).unwrap_or_default()
    }

    /// One that is no id is of no organization, and so not a choice.
    pub fn through(&self) -> Option<OrganizationId> {
        self.through.as_deref().and_then(|id| id.parse().ok())
    }
}

/// The way to where someone was going, with the organization that they chose to go through.
pub fn onward(path: &str, request: RequestId, through: Option<OrganizationId>) -> String {
    let through = through.map(|id| format!("&through={id}"));
    let and = if path.contains('?') { '&' } else { '?' };
    format!(
        "{path}{and}request={request}{}",
        through.unwrap_or_default()
    )
}

impl<S: Storage> App<S> {
    /// The pending request that is named, if it is this browser's.
    pub async fn request(
        &self,
        here: &Here,
        asked: Option<&str>,
    ) -> Result<Option<(RequestId, PendingRequest)>, Problem> {
        let Some(id) = asked.and_then(|id| id.parse().ok()) else {
            return Ok(None);
        };
        let now = OffsetDateTime::now_utc();
        let found = self.storage.request(id, here.browser(), now).await;
        Ok(found
            .map_err(Problem::stored::<S>)?
            .map(|request| (id, request)))
    }

    /// Writes a refused sign-in down, and gives the number it is found by.
    pub async fn refused(
        &self,
        person: Option<PersonId>,
        why: SignInRefusal,
    ) -> Result<String, Problem> {
        let reference = new_reference().map_err(Problem::failed)?;
        let noted = self.storage.sign_in_refused(person, why, &reference);
        noted.await.map_err(Problem::stored::<S>)?;
        Ok(reference)
    }
}

pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    shown(&app, &here, Frame::of(&here), &Asked::of(asked)).await
}

pub async fn page_again<S: Storage>(
    State(app): State<App<S>>,
    Lost(here, asked): Lost<Asked>,
) -> Result<Response, Problem> {
    shown(&app, &here, Frame::without_script(&here), &asked).await
}

async fn shown<S: Storage>(
    app: &App<S>,
    here: &Here,
    frame: Frame,
    asked: &Asked,
) -> Result<Response, Problem> {
    let request = app.request(here, asked.request.as_deref()).await?;
    // Whoever is on the way to something is asked although they are signed in: it was not enough.
    if request.is_none() && here.session(app).await?.is_some() {
        return Ok(Redirect::to(&here.link("/")).into_response());
    }
    let (id, request) = request.unzip();
    show(&SignInPage {
        frame,
        app: request.and_then(|request| request.app).map(|app| app.title),
        request: id.map(|id| id.to_string()),
        through: asked.through().map(|id| id.to_string()),
        signed_out: asked.signed_out.is_some(),
    })
}

pub async fn start<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, asked): Sent<Asked>,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::PasskeyAsked, None)).await?;
    let request = app.request(&here, asked.request.as_deref()).await?;
    let (options, state) = here.site.passkeys.ask()?;
    let step = Step::SignIn {
        state,
        request: request.map(|(id, _)| id),
        through: asked.through(),
    };
    app.ask(&here, &step, options).await
}

/// Someone nobody knows and someone whose passkey fails go through the same steps, and get the same
/// answer (refusal R13).
pub async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, answer): Sent<Answer<PublicKeyCredential>>,
) -> Result<Response, Problem> {
    let id = answer.credential.get_credential_id();
    let attempt = here.attempt(Try::PasskeyAnswered, Some(id));
    app.may_try(attempt).await?;
    let step = app.step(&here, answer.step).await?;
    let Step::SignIn {
        state,
        request,
        through,
    } = step
    else {
        return Err(Problem::StepOver);
    };
    let credential = &answer.credential;
    // The passkey holds whose it is. What does not is held against the id zero, which nobody has.
    let named = credential.get_user_unique_id();
    let named = named.and_then(|id| Uuid::from_slice(id).ok());
    let person = PersonId::from_uuid(named.unwrap_or_default());
    let known = app.storage.passkey(person, &here.site.domain, id);
    let known = known.await.map_err(Problem::stored::<S>)?;

    let checked = here
        .site
        .passkeys
        .check(credential, state, known.as_deref())?;
    let (Some(was), Some(becomes)) = (&known, checked) else {
        let (whose, why) = match known {
            Some(_) => (Some(person), SignInRefusal::PasskeyFailed),
            None => (None, SignInRefusal::PasskeyUnknown),
        };
        let reference = app.refused(whose, why).await?;
        return Err(Problem::PasskeyRefused { reference });
    };
    let now = OffsetDateTime::now_utc();
    let used = app.storage.passkey_used(person, id, was, &becomes, now);
    if !used.await.map_err(Problem::stored::<S>)? {
        return Err(Problem::StepOver);
    }

    app.storage.it_worked(attempt).await;

    let by = SignedInBy::Passkey;
    let session = match here.start_session(&app, person, by).await? {
        Ok(session) => session,
        // Someone with a passkey that works is refused only for being disabled.
        Err(why) => {
            let reference = app.refused(Some(person), why).await?;
            return Err(Problem::PersonDisabled { reference });
        }
    };
    let id = request.map(|id| id.to_string());
    let onward = match app.request(&here, id.as_deref()).await? {
        Some((id, request)) => onward(&request.continue_at, id, through),
        None => "/".to_owned(),
    };
    Ok(go(&here.link(&onward), Some(session)))
}

#[derive(Deserialize)]
pub struct SignOut {
    form: String,
    /// Where they were going, for someone else to go on with.
    request: Option<String>,
    /// Sent when they came here to sign out, and go on to where the request says without signing in.
    back: Option<String>,
}

pub async fn out<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    sent: Result<Form<SignOut>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    if let Some(found) = here.to_sign_out(&app).await? {
        let now = OffsetDateTime::now_utc();
        let ended = app.storage.end_session(found.person, found.session, now);
        ended.await.map_err(Problem::stored::<S>)?;
    }
    let to = match app.request(&here, sent.request.as_deref()).await? {
        Some((id, request)) if sent.back.is_some() => onward(&request.continue_at, id, None),
        // What one chose says nothing of whoever comes next.
        Some((id, _)) => onward("/sign-in", id, None),
        None => "/sign-in?signed-out".to_owned(),
    };
    // 303, so that the browser does not send the form on (refusal R8).
    let mut response = Redirect::to(&here.link(&to)).into_response();
    let cleared = secret_value(&here.site.cookies.clear(TokenKind::Session))?;
    response.headers_mut().append(SET_COOKIE, cleared);
    Ok(response)
}
