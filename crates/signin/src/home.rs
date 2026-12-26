//! What someone who is signed in sees: their apps, why one does not open, and another passkey.

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    Decision, FullySignedIn, Home, Missing, PendingRequest, PersonId, Reason, Role, Session, Try,
    Visitor, decide_access, decide_fully_signed_in,
};
use hallkeep_keys::new_reference;
use serde::Deserialize;
use time::{Duration, OffsetDateTime};
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::pages::{AppsPage, Frame, NoAccess, NoAccessPage, PasskeyPage, show};
use crate::problem::{Problem, WrongField};
use crate::setup::wrong_title;
use crate::sign_in::{Asked, onward};
use crate::site::Here;
use crate::steps::{Answer, Lost, Sent, Step, go};
use crate::{App, Storage};

/// How old a sign-in may be to add a passkey with. Whoever finds an open browser is not to make
/// themselves one that lasts.
const FRESH_FOR: Duration = Duration::minutes(15);

/// The console for whoever does something in it, and everyone else's own apps.
pub async fn front<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
) -> Result<Response, Problem> {
    let to = match here.session(&app).await? {
        Some(session) => {
            let home = app.storage.home(&session).await;
            if looks_after_something(&home.map_err(Problem::stored::<S>)?) {
                "/console"
            } else {
                "/apps"
            }
        }
        None => "/sign-in",
    };
    Ok(Redirect::to(&here.link(to)).into_response())
}

pub fn looks_after_something(home: &Home) -> bool {
    home.places.iter().any(|place| place.role != Role::Member)
}

pub async fn apps<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
) -> Result<Response, Problem> {
    let Some(session) = here.session(&app).await? else {
        return Ok(Redirect::to(&here.link("/sign-in")).into_response());
    };
    let home = app.storage.home(&session).await;
    show(&AppsPage {
        frame: Frame::of(&here),
        home: home.map_err(Problem::stored::<S>)?,
    })
}

/// Says why the app of a pending request does not open. It decides again itself, so that nobody is
/// refused by an address, and what has changed meanwhile counts.
pub async fn no_access<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let to = |path: &str| Ok(Redirect::to(&here.link(path)).into_response());
    app.may_try(here.attempt(Try::NoAccessPage, None)).await?;
    let asked = Asked::of(asked);
    let Some((id, request)) = app.request(&here, asked.request.as_deref()).await? else {
        return to("/apps");
    };
    let Some(wanted) = request.app else {
        return to("/apps");
    };
    let through = asked.through();
    let sign_in = onward("/sign-in", id, through);
    let Some(session) = here.session(&app).await? else {
        return to(&sign_in);
    };
    let (person, now) = (session.person, OffsetDateTime::now_utc());
    let decided = decide_access(&app.storage, person, wanted.id, through, session.id, now).await;
    let refused = match decided.map_err(Problem::stored::<S>)? {
        Decision::Granted(_) | Decision::Choose(_) => {
            return to(&onward(&request.continue_at, id, through));
        }
        Decision::Refused(refused) => refused,
    };
    let why = match refused.reason {
        Reason::ProofMissing(Missing::SignIn) => return to(&sign_in),
        Reason::ProofMissing(_) => NoAccess::AnotherProof,
        Reason::AppOff => NoAccess::AppOff,
        Reason::Disabled | Reason::NotAMember | Reason::Ended | Reason::NoAccess => {
            NoAccess::NotGiven
        }
    };
    let reference = new_reference().map_err(Problem::failed)?;
    let noted = app
        .storage
        .app_refused(person, &wanted, &refused, None, &reference);
    noted.await.map_err(Problem::stored::<S>)?;
    let home = app
        .storage
        .home(&session)
        .await
        .map_err(Problem::stored::<S>)?;
    show(&NoAccessPage {
        frame: Frame::of(&here),
        name: home.name,
        app: wanted.title,
        why,
        request: id.to_string(),
        reference,
    })
}

fn is_fresh(signed_in_at: OffsetDateTime, now: OffsetDateTime) -> bool {
    now - signed_in_at < FRESH_FOR
}

/// Someone who showed a moment ago all that it takes to be them.
pub async fn fresh<S: Storage>(
    app: &App<S>,
    here: &Here,
) -> Result<Option<(Session, FullySignedIn)>, Problem> {
    let Some(session) = here.session(app).await? else {
        return Ok(None);
    };
    let now = OffsetDateTime::now_utc();
    let decided = decide_fully_signed_in(&app.storage, session.person, session.id, now).await;
    let full = decided.map_err(Problem::stored::<S>)?.ok();
    Ok(full
        .filter(|full| is_fresh(full.auth_time(), now))
        .map(|full| (session, full)))
}

impl<S: Storage> App<S> {
    /// Sends someone to sign in, and from there to `continue_at`, which finds `data` in the request.
    pub async fn sign_in_first(
        &self,
        here: &Here,
        continue_at: &str,
        data: String,
    ) -> Result<Response, Problem> {
        self.may_try(here.attempt(Try::SignInBegun, None)).await?;
        let back = PendingRequest {
            app: None,
            continue_at: continue_at.to_owned(),
            data,
        };
        let now = OffsetDateTime::now_utc();
        let visitor = Visitor {
            browser: here.browser(),
            also: &[],
            from: here.from,
            person: here.session(self).await?.map(|session| session.person),
        };
        let kept = self.storage.keep_request(visitor, &back, now);
        let id = kept.await.map_err(Problem::stored::<S>)?;
        let sign_in = here.link(&onward("/sign-in", id, None));
        Ok(Redirect::to(&sign_in).into_response())
    }
}

pub async fn passkey_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
) -> Result<Response, Problem> {
    passkey_shown(&app, &here, Frame::of(&here), String::new()).await
}

pub async fn passkey_page_again<S: Storage>(
    State(app): State<App<S>>,
    Lost(here, typed): Lost<Fields>,
) -> Result<Response, Problem> {
    passkey_shown(&app, &here, Frame::without_script(&here), typed.name).await
}

async fn passkey_shown<S: Storage>(
    app: &App<S>,
    here: &Here,
    frame: Frame,
    name: String,
) -> Result<Response, Problem> {
    if fresh(app, here).await?.is_none() {
        return app
            .sign_in_first(here, "/passkeys/new", "{}".to_owned())
            .await;
    }
    show(&PasskeyPage { frame, name })
}

#[derive(Deserialize)]
pub struct Fields {
    #[serde(default)]
    name: String,
}

pub async fn passkey_start<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, fields): Sent<Fields>,
) -> Result<Response, Problem> {
    let (session, _) = fresh(&app, &here).await?.ok_or(Problem::SignInAgain)?;
    let name = fields.name.trim().to_owned();
    if let Some(message) = wrong_title(&name) {
        let name = "name";
        return Err(Problem::Fields(vec![WrongField { name, message }]));
    }
    let person = session.person;
    let home = app
        .storage
        .home(&session)
        .await
        .map_err(Problem::stored::<S>)?;
    let have = app.storage.passkey_ids(person, &here.site.domain);
    let have = have.await.map_err(Problem::stored::<S>)?;
    let (options, state) = here.site.passkeys.ask_new(person, &home.name, have)?;
    let step = Step::Add {
        state,
        person: person.as_uuid(),
        name,
    };
    app.ask(&here, &step, options).await
}

pub async fn passkey_finish<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    let (_, full) = fresh(&app, &here).await?.ok_or(Problem::SignInAgain)?;
    let step = app.step(&here, answer.step).await?;
    let Step::Add {
        state,
        person,
        name,
    } = step
    else {
        return Err(Problem::StepOver);
    };
    // The browser can have changed hands between the two steps.
    if PersonId::from_uuid(person) != full.person() {
        return Err(Problem::StepOver);
    }
    let passkey = here
        .site
        .passkeys
        .read_new(&answer.credential, &state, name)?;
    let now = OffsetDateTime::now_utc();
    let domain = &here.site.domain;
    let added = app.storage.add_passkey(&full, domain, &passkey, now);
    if !added.await.map_err(Problem::stored::<S>)? {
        return Err(Problem::SignInAgain);
    }
    Ok(go(&here.link("/apps"), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_is_fresh_for_less_than_a_quarter_of_an_hour() {
        let now = OffsetDateTime::UNIX_EPOCH;
        let second = Duration::seconds(1);
        assert!(is_fresh(now, now));
        assert!(is_fresh(now - FRESH_FOR + second, now));
        assert!(!is_fresh(now - FRESH_FOR, now));
    }
}
