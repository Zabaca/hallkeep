//! A person's page about how they sign in, and what each change there has to pass.

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{
    Changed, FullySignedIn, MeansChange, MeansVersion, Method, Proven, RECOVERY_IS_SHOWN_FOR,
    Session, Show, decide_fully_signed_in,
};
use serde::Deserialize;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::means::{GONE, LAST_WAY_IN, NOT_ENOUGH, TAKEN};
use crate::pages::{Frame, WaysInPage, day, show};
use crate::problem::{Problem, WrongField};
use crate::setup::wrong_title;
use crate::sign_in::{Asked, Own};
use crate::site::{Here, Part};
use crate::steps::{Nothing, Posted};
use crate::{App, Storage};

/// How old a sign-in may be to change how one signs in. Whoever finds an open browser is not to make
/// themselves a way in that lasts.
const FRESH_FOR: Duration = Duration::minutes(15);

fn is_fresh(shown_at: OffsetDateTime, now: OffsetDateTime) -> bool {
    now - shown_at < FRESH_FOR
}

/// Where someone shows one of their own.
pub fn page_for(show: Show) -> &'static str {
    match show {
        Show::Passkey => "/sign-in",
        Show::Password => "/sign-in/password",
        Show::EmailCode => "/sign-in/code",
        Show::SecondStep => "/sign-in/second-step",
    }
}

async fn just_shown<S: Storage>(
    app: &App<S>,
    session: &Session,
    now: OffsetDateTime,
) -> Result<Option<FullySignedIn>, Problem> {
    let decided = decide_fully_signed_in(&app.storage, session.person, session.id, now).await;
    let full = decided.map_err(Problem::stored::<S>)?.ok();
    Ok(full.filter(|full| is_fresh(full.auth_time(), now)))
}

/// Why someone is not known well enough for what they are about to do.
pub enum NotFresh {
    /// They show something first, on this page.
    ShowFirst(&'static str),
    /// Nothing that they have would be enough.
    NotEnough,
}

impl NotFresh {
    pub fn page(self) -> Result<&'static str, Problem> {
        match self {
            Self::ShowFirst(path) => Ok(path),
            Self::NotEnough => Err(Problem::from(&NOT_ENOUGH)),
        }
    }
}

/// Someone who showed a moment ago all that it takes to be them, and in which session. Or what is still
/// missing.
pub async fn who_is_fresh<S: Storage>(
    app: &App<S>,
    here: &Here,
) -> Result<Result<(Session, FullySignedIn), NotFresh>, Problem> {
    let show_first = |show| Ok(Err(NotFresh::ShowFirst(page_for(show))));
    // An organization's word for who this is shows nothing of their own, so they begin anew.
    let session = here.session(app).await?;
    let Some(session) = session.filter(Session::has_own_sign_in) else {
        return show_first(Show::Passkey);
    };
    let now = OffsetDateTime::now_utc();
    if let Some(full) = just_shown(app, &session, now).await? {
        return Ok(Ok((session, full)));
    }
    let means = app.storage.own_means(session.person).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let recent = session
        .proofs
        .iter()
        .filter(|proof| is_fresh(proof.at, now));
    let recent: Vec<Proven> = recent.map(|proof| proof.proven).collect();
    match means.has.next_of_own(&means.belongs_to, &recent) {
        Some(show) => show_first(show),
        None => Ok(Err(NotFresh::NotEnough)),
    }
}

/// The same for a page of their own: they are sent to show what is missing, and come back to `own`.
pub async fn fresh<S: Storage>(
    app: &App<S>,
    here: &Here,
    own: Own,
    asked: &Asked,
) -> Result<Result<FullySignedIn, Response>, Problem> {
    let path = match who_is_fresh(app, here).await? {
        Ok((_, full)) => return Ok(Ok(full)),
        Err(missing) => missing.page()?,
    };
    let to = here.link(&asked.by_way_of(own).at(path));
    Ok(Err(Redirect::to(&to).into_response()))
}

/// The same where something is about to be changed: it was all shown for the page before.
pub async fn fresh_to_change<S: Storage>(
    app: &App<S>,
    here: &Here,
) -> Result<FullySignedIn, Problem> {
    let session = here.session(app).await?.ok_or(Problem::SignInAgain)?;
    let full = just_shown(app, &session, OffsetDateTime::now_utc()).await?;
    full.ok_or(Problem::SignInAgain)
}

/// Changes something, or says why it was not. Gives what it left, for what someone has shown by it: read
/// any later, something else can have been taken away.
pub async fn change<S: Storage>(
    app: &App<S>,
    by: &FullySignedIn,
    change: &MeansChange,
) -> Result<MeansVersion, Problem> {
    let now = OffsetDateTime::now_utc();
    let changed = app.storage.change_means(by, change, now);
    match changed.await.map_err(Problem::stored::<S>)? {
        Changed::Done(version) => Ok(version),
        other => Err(not_changed(other)),
    }
}

/// Why something was not changed.
pub fn not_changed(changed: Changed) -> Problem {
    match changed {
        Changed::LastWayIn => Problem::from(&LAST_WAY_IN),
        Changed::Done(_) | Changed::DoneBefore | Changed::Gone => Problem::from(&GONE),
        Changed::Taken => Problem::from(&TAKEN),
        Changed::SessionOver => Problem::SignInAgain,
    }
}

/// What the page says was just done. The name is in its address, and one that is none is passed over.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Said {
    PasskeyAdded,
    PasskeyRemoved,
    PasskeyRenamed,
    PasswordSet,
    PasswordRemoved,
    SecondStepSet,
    SecondStepRemoved,
    AddressShown,
}

impl Said {
    const ALL: [(Self, &str, &str); 8] = [
        (
            Self::PasskeyAdded,
            "passkey-added",
            "Your new passkey works from now on.",
        ),
        (
            Self::PasskeyRemoved,
            "passkey-removed",
            "The passkey is removed. Wherever else you were signed in, you are signed out.",
        ),
        (
            Self::PasskeyRenamed,
            "passkey-renamed",
            "The passkey has its new name.",
        ),
        (
            Self::PasswordSet,
            "password-set",
            "Your password works from now on.",
        ),
        (
            Self::PasswordRemoved,
            "password-removed",
            "Your password is removed. Wherever else you were signed in, you are signed out.",
        ),
        (
            Self::SecondStepSet,
            "second-step-set",
            "Your second step is set up. You are asked for it from now on.",
        ),
        (
            Self::SecondStepRemoved,
            "second-step-removed",
            "Your second step and your recovery codes are removed. Wherever else you were signed in, you are signed out.",
        ),
        (
            Self::AddressShown,
            "address-shown",
            "The address is yours. Apps can be told it, and a link to get back in can reach you there.",
        ),
    ];

    /// The page about their own, which says this.
    pub fn page(self, here: &Here) -> String {
        let mut all = Self::ALL.iter();
        let name = all
            .find(|(said, ..)| *said == self)
            .map(|(_, name, _)| *name);
        let path = Own::WaysIn.path();
        here.link(&format!("{path}?said={}", name.unwrap_or_default()))
    }

    /// Where someone goes on to who did this on their way to something. That page, for whoever was on
    /// the way to nothing.
    pub async fn then_on<S: Storage>(
        self,
        app: &App<S>,
        here: &Here,
        asked: &Asked,
    ) -> Result<String, Problem> {
        if asked.fields().is_empty() {
            Ok(self.page(here))
        } else {
            app.goes_to(here, asked).await
        }
    }
}

#[derive(Default, Deserialize)]
pub struct Saying {
    said: Option<String>,
}

pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
    saying: Result<Query<Saying>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = Asked::of(asked);
    let full = match fresh(&app, &here, Own::WaysIn, &asked).await? {
        Ok(full) => full,
        Err(show_first) => return Ok(show_first),
    };
    let means = app.storage.own_means(full.person()).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let now = OffsetDateTime::now_utc();
    let recovered = means.recovered_at;
    let recovered = recovered.filter(|at| now - *at < RECOVERY_IS_SHOWN_FOR);
    let said = saying.ok().and_then(|Query(saying)| saying.said);
    let said = said.and_then(|name| Said::ALL.iter().find(|(_, known, _)| *known == name));
    // Whether a password or a second step does anything for them.
    let takes_password = means.takes(Method::Password);
    let takes_step = takes_password || means.takes(Method::EmailCode);
    show(&WaysInPage {
        frame: Frame::of(&here),
        asked,
        said: said.map(|(_, _, words)| *words),
        recovered: recovered.as_ref().map(day),
        takes_password: takes_password || means.has.password_since.is_some(),
        takes_step: takes_step || means.has.second_step,
        sends_mail: app.sends_mail,
        means,
    })
}

#[derive(Deserialize)]
pub struct Name {
    #[serde(default)]
    name: String,
}

pub async fn rename<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, _, typed): Posted<Name>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    let name = typed.name.trim().to_owned();
    if let Some(message) = wrong_title(&name) {
        let name = "name";
        return Err(Problem::Fields(vec![WrongField {
            name,
            message: message.into(),
        }]));
    }
    change(&app, &full, &MeansChange::RenamePasskey { id, name }).await?;
    Ok(Redirect::to(&Said::PasskeyRenamed.page(&here)).into_response())
}

pub async fn remove<S: Storage>(
    State(app): State<App<S>>,
    Part(id): Part<Uuid>,
    Posted(here, _, Nothing {}): Posted<Nothing>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    change(&app, &full, &MeansChange::RemovePasskey { id }).await?;
    Ok(Redirect::to(&Said::PasskeyRemoved.page(&here)).into_response())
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
