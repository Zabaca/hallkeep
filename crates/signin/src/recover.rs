//! A new passkey for an owner who has lost theirs, with a link made at the machine itself. Opening
//! the link does not use it up; the passkey does.

use axum::Extension;
use axum::extract::State;
use axum::response::Response;
use hallkeep_core::{PersonId, SignedInBy, Try};
use hallkeep_keys::{TokenHash, TokenKind};
use serde::de::IgnoredAny;
use time::OffsetDateTime;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

use crate::pages::{Frame, RecoverPage, show};
use crate::problem::Problem;
use crate::site::{Here, Part};
use crate::steps::{Answer, Lost, Sent, Step, go};
use crate::{App, Storage};

const OVER: Problem = Problem::LinkOver {
    command: "hallkeep recover-owner",
};

/// The hash of a link that still works, and whose it is.
async fn working<S: Storage>(
    app: &App<S>,
    here: &Here,
    link: &str,
) -> Result<([u8; 32], PersonId, String), Problem> {
    let hash = TokenHash::of_presented(TokenKind::Recovery, link).map_err(|_| OVER)?;
    let hash = *hash.as_bytes();
    let attempt = here.attempt(Try::Link, Some(&hash));
    app.may_try(attempt).await?;
    let found = app.storage.recovering(hash, OffsetDateTime::now_utc());
    let (person, name) = found.await.map_err(Problem::stored::<S>)?.ok_or(OVER)?;
    app.storage.it_worked(attempt).await;
    Ok((hash, person, name))
}

pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(link): Part<String>,
) -> Result<Response, Problem> {
    let (_, _, name) = working(&app, &here, &link).await?;
    show(&RecoverPage {
        frame: Frame::of(&here),
        link,
        name,
    })
}

pub async fn page_again<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Lost(here, IgnoredAny): Lost<IgnoredAny>,
) -> Result<Response, Problem> {
    let (_, _, name) = working(&app, &here, &link).await?;
    show(&RecoverPage {
        frame: Frame::without_script(&here),
        link,
        name,
    })
}

pub async fn start<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Sent(here, ()): Sent<()>,
) -> Result<Response, Problem> {
    let (link, person, name) = working(&app, &here, &link).await?;
    let have = app.storage.passkey_ids(person, &here.site.domain);
    let have = have.await.map_err(Problem::stored::<S>)?;
    let (options, state) = here.site.passkeys.ask_new(person, &name, have)?;
    let step = Step::Recover {
        state,
        link,
        person: person.as_uuid(),
    };
    app.ask(&here, &step, options).await
}

pub async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Part(link): Part<String>,
    Sent(here, answer): Sent<Answer<RegisterPublicKeyCredential>>,
) -> Result<Response, Problem> {
    let (used, ..) = working(&app, &here, &link).await?;
    let step = app.step(&here, answer.step).await?;
    let Step::Recover {
        state,
        link,
        person,
    } = step
    else {
        return Err(Problem::StepOver);
    };
    if used != link {
        return Err(Problem::StepOver);
    }
    let person = PersonId::from_uuid(person);
    let passkey = here.site.passkeys.read_new(
        &answer.credential,
        &state,
        "Passkey made in recovery".to_owned(),
    )?;
    let now = OffsetDateTime::now_utc();
    let done = app.storage.recover(link, person, &passkey, now);
    if !done.await.map_err(Problem::stored::<S>)? {
        return Err(OVER);
    }
    let session = here.start_session(&app, person, SignedInBy::Passkey);
    Ok(go(&here.link("/"), session.await?.ok()))
}
