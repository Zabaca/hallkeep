//! The page that asks before someone is signed out, and the one that says that they are. An app can
//! send people here, and so can any site, so nothing is ended before the button is pressed.

use askama::Template;
use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use hallkeep_core::Look;

use crate::assets;
use crate::pages::Line;
use crate::pages::{Frame, show};
use crate::problem::{Problem, protect};
use crate::sign_in::{Asked, onward};
use crate::site::Here;
use crate::{App, Storage};

#[derive(Template)]
#[template(path = "sign_out.html")]
struct SignOutPage {
    frame: Frame,
    /// None when their session is over by its time, and only the apps they opened go on.
    name: Option<String>,
    /// The title of the app that sent them.
    app: Option<String>,
    request: Option<String>,
}

/// Asks whether to sign out. Whoever is signed out already goes where the button leads.
pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = Asked::of(asked);
    let request = app.request(&here, asked.request.as_deref()).await?;
    let Some(found) = here.to_sign_out(&app).await? else {
        here.forget_typed();
        let to = match request {
            Some((id, request)) => onward(&request.continue_at, id, None),
            None => "/sign-in?signed-out".to_owned(),
        };
        return Ok(Redirect::to(&here.link(&to)).into_response());
    };
    // After its time a session says nothing of whoever sits there now.
    let session = if found.is_open {
        here.session(&app).await?
    } else {
        None
    };
    let name = match session {
        Some(session) => {
            let home = app.storage.home(&session).await;
            Some(home.map_err(Problem::stored::<S>)?.name)
        }
        None => None,
    };
    let (id, request) = request.unzip();
    let for_app = request.and_then(|request| request.app);
    // The app's look, under the line of this server: nobody is signing in to it.
    let way = app.named(for_app.as_ref()).await?;
    show(&SignOutPage {
        frame: Frame::of(&here).looking(&way.look, &way.owner),
        name,
        app: for_app.map(|app| app.title),
        request: id.map(|id| id.to_string()),
    })
}

/// Says that someone is signed out who came from an app. Whoever sent them has it drawn here, so that
/// it looks like the rest.
#[derive(Template)]
#[template(path = "signed_out.html")]
pub struct SignedOutPage {
    assets: &'static str,
    line: Line,
    look: Look,
    /// The app's title, and the address that it wants them back at.
    back: Option<(String, String)>,
}

impl SignedOutPage {
    /// `issuer` is this server's address, and `look` that of the app that they came from.
    pub fn answer(issuer: &str, back: Option<(String, String)>, look: Look) -> Response {
        let assets = assets::version();
        let line = Line::at(issuer);
        let page = Self {
            assets,
            line,
            look,
            back,
        };
        match show(&page) {
            Ok(mut page) => {
                protect(page.headers_mut());
                page
            }
            Err(problem) => problem.answer(&HeaderMap::new()),
        }
    }
}
