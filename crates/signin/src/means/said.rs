//! Whether an address that an organization shows is somebody's: everybody is asked on the way into an app that
//! asks for it, or from the page of their apps. Until they say so, no app is told it (refusal R43).

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::{MeansChange, OwnMeans, Session};
use serde::Deserialize;

use crate::means::code::code_to_show;
use crate::means::own::{NotFresh, Said, change, who_is_fresh};
use crate::pages::{AddressPage, Frame, SaysSo, show};
use crate::problem::Problem;
use crate::sign_in::{Asked, Onward, Own};
use crate::site::Here;
use crate::steps::{Nothing, Posted};
use crate::{App, Storage};

/// What they are asked about.
struct NotSaid {
    organization: String,
    address: String,
    is_verified: bool,
}

/// The address of the organization that is named in `asked`, unless they have said already that it is theirs.
fn not_said(means: OwnMeans, asked: &Asked) -> Option<NotSaid> {
    let through = asked.through()?;
    means.addresses.into_iter().find_map(|own| {
        let mut shown_by = own.shown_by.into_iter();
        let there = shown_by.find(|one| one.organization == through && !one.is_said)?;
        Some(NotSaid {
            organization: there.title,
            address: own.address,
            is_verified: own.is_verified,
        })
    })
}

/// Whoever is not signed in with something of their own is sent to do that first. An outside login says who
/// they are, and whoever runs it would read here what they have shown elsewhere.
async fn session_of_their_own<S: Storage>(
    app: &App<S>,
    here: &Here,
    asked: &Asked,
) -> Result<Result<Session, Response>, Problem> {
    let session = here.session(app).await?;
    Ok(session.filter(Session::has_own_sign_in).ok_or_else(|| {
        let to = asked.by_way_of(Own::Address).at("/sign-in");
        Redirect::to(&here.link(&to)).into_response()
    }))
}

/// Where they go on to when there is nothing to ask. They can come here from a form that they signed in with.
async fn onwards<S: Storage>(
    app: &App<S>,
    here: &Here,
    asked: &Asked,
) -> Result<Response, Problem> {
    let to = if asked.is_on_the_way() {
        app.goes_to(here, asked).await?
    } else {
        Onward::here(here.link("/apps"))
    };
    to.answer(app, here).await
}

pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = Asked::of(asked).without_own();
    let session = match session_of_their_own(&app, &here, &asked).await? {
        Ok(session) => session,
        Err(sign_in) => return Ok(sign_in),
    };
    let means = app.storage.own_means(session.person).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let Some(one) = not_said(means, &asked) else {
        return onwards(&app, &here, &asked).await;
    };
    let request = app.request(&here, asked.request.as_deref()).await?;
    // Whether it is shown already is told only to somebody who is surely them.
    let says_so = match who_is_fresh(&app, &here).await? {
        Err(NotFresh::ShowFirst(path)) => {
            SaysSo::SignsInFirst(here.link(&asked.by_way_of(Own::Address).at(path)))
        }
        Err(NotFresh::NotEnough) => SaysSo::NeedsHelp,
        Ok(_) if one.is_verified => SaysSo::AtOnce,
        Ok(_) if app.sends_mail => SaysSo::ByCode,
        Ok(_) => SaysSo::ByTheOperator,
    };
    let for_app = request.and_then(|(_, request)| request.app);
    let way = app.named(for_app.as_ref()).await?;
    let way = app.or_the_only_look(way).await?;
    show(&AddressPage {
        frame: Frame::of(&here).on(way),
        asked,
        organization: one.organization,
        address: one.address,
        app: for_app.map(|app| app.title),
        says_so,
    })
}

/// The address that was on the page, so that nobody says yes to another that was written meanwhile.
#[derive(Deserialize)]
pub struct Theirs {
    #[serde(default)]
    address: String,
}

pub async fn yes<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, theirs): Posted<Theirs>,
) -> Result<Response, Problem> {
    let asked = asked.without_own();
    let again = || Redirect::to(&here.link(&asked.at(Own::Address.path()))).into_response();
    let Ok((_, full)) = who_is_fresh(&app, &here).await? else {
        return Ok(again());
    };
    let means = app.storage.own_means(full.person()).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let one = not_said(means, &asked).filter(|one| one.address == theirs.address);
    let (Some(one), Some(to)) = (one, asked.through()) else {
        return Ok(again());
    };
    if !one.is_verified {
        return code_to_show(&app, &here, &full, &one.address, &asked, &[to]).await;
    }
    let address = one.address;
    change(&app, &full, &MeansChange::SayAddress { address, to }).await?;
    let to = Said::AddressShown.then_on(&app, &here, &asked).await?;
    to.answer(&app, &here).await
}

/// They go on without saying it, and are not asked again on the way to this app while they are signed in. The
/// answer is the same whatever is known of the address. "My apps" goes on saying that the app is not told it.
pub async fn not_now<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, Nothing {}): Posted<Nothing>,
) -> Result<Response, Problem> {
    let asked = asked.without_own();
    let session = match session_of_their_own(&app, &here, &asked).await? {
        Ok(session) => session,
        Err(sign_in) => return Ok(sign_in),
    };
    let request = app.request(&here, asked.request.as_deref()).await?;
    if let Some(to) = request.and_then(|(_, request)| request.app) {
        let left_out = app
            .storage
            .leave_address_out(session.person, session.id, to.id);
        left_out.await.map_err(Problem::stored::<S>)?;
    }
    onwards(&app, &here, &asked).await
}
