//! Signing in with a password, and setting or removing one.

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{JustShown, MeansChange, OwnMeans, SignInRefusal, SignedInBy, Try};
use hallkeep_keys::{LONGEST, Password, SHORTEST, Unfit};
use serde::Deserialize;
use time::OffsetDateTime;
use tokio::time::Instant;

use crate::hashing::{BUSY, Sets};
use crate::means::NO_ADDRESS;
use crate::means::own::{Said, change, fresh, fresh_to_change};
use crate::pages::{Frame, PasswordPage, SetPasswordPage, Wrong, show, show_as};
use crate::problem::Problem;
use crate::setup::typed_address;
use crate::sign_in::{Asked, Own};
use crate::site::Here;
use crate::steps::{Nothing, Posted};
use crate::{App, Storage};

/// The way to recovery from a password that did not work.
fn and_after_password(recover: &str) -> String {
    let with = if recover.contains('?') { '&' } else { '?' };
    format!("{recover}{with}after=password")
}

pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = Asked::of(asked);
    let way = app.at_sign_in(&here, &asked).await?;
    show(&PasswordPage {
        frame: Frame::of(&here).on(way),
        recover: asked.at("/recover"),
        asked,
        address: String::new(),
        wrong_address: None,
        wrong: None,
    })
}

#[derive(Deserialize)]
pub struct Typed {
    #[serde(default)]
    address: String,
    #[serde(default)]
    password: String,
}

/// An address that nobody has, one whose password is another and one that has none go through the same
/// steps, and get the same answer at a moment that was set before any of it (refusal R13).
pub async fn typed<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<Typed>,
) -> Result<Response, Problem> {
    let came = Instant::now();
    let way = app.at_sign_in(&here, &asked).await?;
    let again = |wrong_address, wrong| PasswordPage {
        frame: Frame::of(&here).on(way.clone()),
        asked: asked.clone(),
        recover: asked.at("/recover"),
        address: typed.address.trim().to_owned(),
        wrong_address,
        wrong,
    };
    let address = match typed_address(&typed.address) {
        Ok(address) => address,
        Err(message) => {
            let page = again(Some(message), None);
            return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
        }
    };
    let attempt = here.attempt(Try::Password, Some(address.as_bytes()));
    app.may_try(attempt).await?;
    let kept = app.storage.password_of(&address).await;
    let kept = kept.map_err(Problem::stored::<S>)?;
    let password = Password::typed(typed.password);
    let looked = app.is_their_password(&attempt, came, password, kept.person, kept.hash);
    let (is_right, answer) = looked.await?;
    let Some(person) = kept.person.filter(|_| is_right) else {
        let reference = app.refused(kept.person, SignInRefusal::PasswordWrong);
        let reference = Some(reference.await?);
        answer.is_due().await;
        if answer.is_cut {
            return Err(Problem::Told {
                told: &BUSY,
                reference,
            });
        }
        let wrong = Wrong {
            title: "That address and that password do not go together",
            detail: "Check both. If you are sure that it is right, try once more in a moment. If you are not sure of your password, sign in another way.",
            reference,
        };
        let mut page = again(None, Some(wrong));
        // Whoever gives up on the password does not type the address again.
        page.recover = and_after_password(&page.recover);
        let mut response = show_as(StatusCode::FORBIDDEN, &page)?;
        here.keep(&here.browser(), typed.address.trim(), &mut response)?;
        return Ok(response);
    };
    app.hashing.was_right(here.from);
    app.storage.it_worked(attempt).await;
    // It may have been changed while it was looked at, and then it is the old one that was right.
    let by = JustShown::new(SignedInBy::Password, kept.version);
    app.first_shown(&here, person, by, &asked).await
}

/// What came of a password that somebody wants to have.
pub enum New {
    /// Its hash.
    Kept(String),
    /// Why it is not taken, for beside the field.
    Unfit(&'static str),
}

/// Looks whether a new password may be one, and hashes it. `about` is what others would
/// try first: their name and addresses.
pub async fn new_password<S: Storage>(
    app: &App<S>,
    here: &Here,
    sets: Sets,
    password: String,
    about: &[&str],
) -> Result<New, Problem> {
    const {
        assert!(
            SHORTEST == 12 && LONGEST == 256,
            "the words below say these numbers"
        );
    }
    let password = Password::typed(password);
    let of_the_place = [here.site.title.as_str(), here.site.domain.as_str()];
    Ok(match password.is_fit(&[about, &of_the_place].concat()) {
        Ok(()) => New::Kept(app.hash_password(here, sets, password).await?),
        Err(Unfit::TooShort) => {
            New::Unfit("Use at least 12 characters. A few words in a row are easy to remember.")
        }
        Err(Unfit::TooLong) => New::Unfit("Use at most 256 characters."),
        Err(Unfit::Common) => {
            New::Unfit("Many people use this one, so it is tried first. Choose another.")
        }
        Err(Unfit::AboutThem) => New::Unfit(
            "This is little more than your name, your address or this place. Choose something else.",
        ),
    })
}

pub fn about(means: &OwnMeans) -> Vec<&str> {
    let addresses = means.addresses.iter().map(|one| one.address.as_str());
    let places = means.places.iter().map(|place| place.title.as_str());
    let name = std::iter::once(means.name.as_str());
    name.chain(addresses).chain(places).collect()
}

fn set_as(
    here: &Here,
    asked: Asked,
    means: &OwnMeans,
    wrong: Option<&'static str>,
) -> SetPasswordPage {
    let own = means.addresses.iter().find(|one| one.is_verified);
    SetPasswordPage {
        frame: Frame::of(here),
        asked,
        address: own.map(|one| one.address.clone()).unwrap_or_default(),
        has_one: means.has.password_since.is_some(),
        wrong,
    }
}

pub async fn set_page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = Asked::of(asked);
    let full = match fresh(&app, &here, Own::Password, &asked).await? {
        Ok(full) => full,
        Err(show_first) => return Ok(show_first),
    };
    let means = app.storage.own_means(full.person()).await;
    let means = means.map_err(Problem::stored::<S>)?;
    if !means.has.address {
        return Err(Problem::from(&NO_ADDRESS));
    }
    let mut page = set_as(&here, asked, &means, None);
    let way = app.on_the_way(&here, &page.asked).await?;
    page.frame.set_way(way);
    show(&page)
}

#[derive(Deserialize)]
pub struct NewOne {
    #[serde(default)]
    password: String,
}

pub async fn set<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, typed): Posted<NewOne>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    let means = app.storage.own_means(full.person()).await;
    let means = means.map_err(Problem::stored::<S>)?;
    if !means.has.address {
        return Err(Problem::from(&NO_ADDRESS));
    }
    let (person, about) = (full.person(), about(&means));
    let hash = match new_password(&app, &here, Sets::Person(person), typed.password, &about).await?
    {
        New::Kept(hash) => hash,
        New::Unfit(message) => {
            let mut page = set_as(&here, asked, &means, Some(message));
            let way = app.on_the_way(&here, &page.asked).await?;
            page.frame.set_way(way);
            return show_as(StatusCode::UNPROCESSABLE_ENTITY, &page);
        }
    };
    let version = change(&app, &full, &MeansChange::SetPassword { hash }).await?;
    // Whoever set it knows it.
    let (by, now) = (SignedInBy::Password, OffsetDateTime::now_utc());
    let by = JustShown::new(by, version);
    let shown = here.shown(&app, person, by, None, now);
    let cookie = shown.await?.map_err(|_| Problem::SignInAgain)?;
    let to = Said::PasswordSet.then_on(&app, &here, &asked).await?;
    to.answer_with(&app, &here, cookie).await
}

pub async fn remove<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, _, Nothing {}): Posted<Nothing>,
) -> Result<Response, Problem> {
    let full = fresh_to_change(&app, &here).await?;
    change(&app, &full, &MeansChange::RemovePassword).await?;
    Ok(Redirect::to(&Said::PasswordRemoved.page(&here)).into_response())
}
