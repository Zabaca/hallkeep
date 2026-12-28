//! Trying an outside login (ticket 44, part 1): its page, the way to the other server, and the address that it sends
//! people back to, also those who came to sign in, with whom `coming` goes on.
//!
//! **A try signs nobody in, connects nobody and lets nobody join.** Whoever tries is signed in already, and may change
//! the organization. They are shown what came, and all that is written down is that it was tried. No try has a way
//! to a session: what was begun names who tried, and gives nothing else back.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use askama::Template;
use axum::extract::rejection::FormRejection;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Form, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{
    Acting, BegunOutside, BegunTry, Failure, LetsIn, OrganizationId, OutsideLoginFailure,
    OutsideLoginId, OutsideLoginSettings, OutsideLoginToTry, Permission, Try, outside_returns_to,
    outside_tried_at,
};
use hallkeep_keys::{Sealed, outside_begun_place, outside_secret_place};
use hallkeep_outside::{
    Asked, Begun, Browser, Fault, Kind, Login, NotFound, Returned, Said, Secret, Sends, Server,
    WHOEVER_RUNS_IT, Whose, found_at, they_learn, who_could_come,
};
use serde::Deserialize;
use time::OffsetDateTime;
use tokio::sync::Semaphore;
use tokio::time::timeout;
use url::Url;
use uuid::Uuid;

use crate::approvals::{path_of, stored_or_missing};
use crate::pages::{Frame, GoingOnPage, show, show_as};
use crate::problem::{Problem, Told};
use crate::site::{Here, Part};
use crate::{App, Storage, coming};

const AT: &str = "/outside/try";

/// How many questions to other servers are on their way at once.
const AT_ONCE: usize = 50;
/// How long somebody waits for their turn.
const WAITS: std::time::Duration = std::time::Duration::from_secs(3);
/// How long all of the questions of one step may take together, which is less than a request may.
const LASTS: std::time::Duration = std::time::Duration::from_secs(12);

/// Said alike of a login that is another organization's, of one that does not exist, and to whoever may not.
static NOT_TO_TRY: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "outside_login_not_to_try",
    title: "There is no outside login here that you can try",
    detail: "It is tried by an owner or an admin of the organization that it belongs to, signed in as that organization asks for. If you are one of them, look at the address: \"try_address\" of the login has the right one.",
};

static BUSY: Told = Told {
    status: StatusCode::SERVICE_UNAVAILABLE,
    code: "outside_logins_busy",
    title: "Many are signing in through other servers just now",
    detail: "Nothing was done. Wait a moment, then begin again.",
};

pub fn routes<S: Storage, O: Sends + Send + 'static>(sends: O) -> Router<App<S>> {
    Router::new()
        .route(
            "/outside/try/{organization}/{login}",
            get(page::<S, O>).post(go::<S, O>),
        )
        .route("/outside/go/{login}", get(coming::go::<S, O>))
        .route("/outside/back/{login}", get(back::<S, O>))
        .layer(Extension(Arc::new(Others {
            sends,
            servers: Mutex::default(),
            turns: Semaphore::new(AT_ONCE),
        })))
}

/// The servers of the outside logins, as this copy knows them.
pub struct Others<O> {
    sends: O,
    /// What each says of itself. It is the same for everybody, and counts for an hour.
    servers: Mutex<HashMap<OutsideLoginId, Server>>,
    turns: Semaphore,
}

impl<O: Sends> Others<O> {
    /// What is known of the login's server, asked for where it is not known or too old. Nobody has to be asked for a
    /// login that was looked up within the hour, so it takes no turn.
    pub async fn server(
        &self,
        id: OutsideLoginId,
        login: &Login,
        now: OffsetDateTime,
    ) -> Result<Result<Server, NotFound>, Problem> {
        if let Some(known) = self.known(id, now) {
            return Ok(Ok(known));
        }
        let found = self.asks(login.look_up(&self.sends, now)).await?;
        if let Ok(server) = &found {
            self.keep(id, server.clone(), now);
        }
        Ok(found)
    }

    fn known(&self, id: OutsideLoginId, now: OffsetDateTime) -> Option<Server> {
        let servers = self.servers.lock().unwrap_or_else(PoisonError::into_inner);
        let known = servers.get(&id).filter(|server| !server.is_stale(now));
        known.cloned()
    }

    fn keep(&self, id: OutsideLoginId, server: Server, now: OffsetDateTime) {
        let mut servers = self.servers.lock().unwrap_or_else(PoisonError::into_inner);
        servers.retain(|_, server| !server.is_stale(now));
        servers.insert(id, server);
    }

    /// Asks when it is its turn, and holds nothing of the database meanwhile.
    async fn asks<T, E: From<Fault>>(
        &self,
        question: impl Future<Output = Result<T, E>>,
    ) -> Result<Result<T, E>, Problem> {
        let turn = timeout(WAITS, self.turns.acquire()).await;
        let Ok(Ok(_turn)) = turn else {
            return Err((&BUSY).into());
        };
        let answer = timeout(LASTS, question).await;
        Ok(answer.unwrap_or_else(|_| Err(Fault::NoAnswer.into())))
    }
}

/// Something that does not fit, and whose it is to mend.
struct Trouble {
    whose: &'static str,
    detail: String,
    /// The issuer that the server says it is, when that is another one.
    names: Option<String>,
}

impl Trouble {
    fn of(fault: Fault) -> Self {
        let whose = match fault.whose() {
            Whose::Admin => {
                "You can mend this in the settings of the login, here or at the other server."
            }
            Whose::Theirs => "This is for whoever runs the other server.",
            Whose::Person => "This is for whoever tries it, which is you.",
            Whose::Ours => "This is for whoever runs Hallkeep.",
        };
        Self {
            whose,
            detail: fault.to_string(),
            names: None,
        }
    }
}

/// The page from which a login is tried.
#[derive(Template)]
#[template(path = "outside_try.html")]
struct TryPage {
    frame: Frame,
    /// The address of the page itself.
    here: String,
    title: String,
    return_address: String,
    /// Where the client ID and the secret come from, when one of them is missing.
    missing: Option<&'static str>,
    trouble: Option<Trouble>,
    /// What the server says that it is, once it was found.
    found: Option<String>,
    /// Whether it promises to say who it is when it sends somebody back.
    names_itself: bool,
    they_learn: String,
    who_could_come: String,
    whoever_runs_it: &'static str,
}

/// What came of a try.
#[derive(Template)]
#[template(path = "outside_tried.html")]
struct TriedPage {
    frame: Frame,
    title: String,
    /// Where it is tried again.
    again: Option<String>,
    trouble: Option<Trouble>,
    came: Option<Came>,
}

/// Who came, in the other server's words.
struct Came {
    name: Option<String>,
    /// Each address, and whether that server calls it verified.
    addresses: Vec<(String, bool)>,
    subject: String,
    /// Who they would be here.
    here: &'static str,
    who_could_come: String,
}

impl Came {
    fn of(said: &Said, login: &OutsideLoginSettings) -> Result<Self, Fault> {
        let claims = said.claims()?;
        let addresses = claims.addresses.iter().map(|one| {
            let one = one.as_they_say();
            (one.address.clone(), one.they_call_it_verified)
        });
        Ok(Self {
            name: claims.name.as_ref().map(|name| name.as_they_say().clone()),
            addresses: addresses.collect(),
            subject: said.who().subject().to_owned(),
            here: match login.lets_in {
                LetsIn::HereOrInvited => {
                    "Nobody yet. Whoever is here already would be asked to sign in once with what they have, and somebody new would need an invitation."
                }
                LetsIn::Everybody => {
                    "Nobody yet. Whoever is here already would be asked to sign in once with what they have, and somebody new would be let in."
                }
            },
            who_could_come: who_could_come(&login.kind, login.only.as_ref()),
        })
    }
}

/// Which browser it is. What it holds is a secret, and only its hash is used here.
pub fn browser(here: &Here) -> Result<Browser, Problem> {
    Browser::of(&URL_SAFE_NO_PAD.encode(here.browser())).map_err(Problem::failed)
}

/// The login as it is used, or None while its client ID or its secret is missing.
pub fn whole<S: Storage>(
    app: &App<S>,
    here: &Here,
    of: OrganizationId,
    login: &OutsideLoginToTry,
) -> Result<Option<Result<Login, Fault>>, Problem> {
    let OutsideLoginToTry { settings, secret } = login;
    let (Some(client_id), Some(secret)) = (&settings.client_id, secret) else {
        return Ok(None);
    };
    let place = outside_secret_place(of, settings.id);
    let opened = app.ring.open(&place, &Sealed::from_bytes(secret.0.clone()));
    let opened = opened.map_err(Problem::failed)?;
    let secret = std::str::from_utf8(opened.expose()).map_err(Problem::failed)?;
    let returns_to = outside_returns_to(&here.site.issuer, settings.id);
    let returns_to = Url::parse(&returns_to).map_err(Problem::failed)?;
    let kind = Kind::of(&settings.kind, settings.only.as_ref());
    let login = Login::new(kind, client_id, Secret::new(secret), returns_to);
    Ok(Some(login))
}

impl<S: Storage> App<S> {
    /// The login with its secret, for whoever may change it. It is alike for whoever may not, and for one that is not
    /// there.
    async fn to_try(&self, by: &Acting, login: &str) -> Result<OutsideLoginToTry, Problem> {
        let id = login.parse::<OutsideLoginId>();
        let (Ok(id), true) = (id, by.may(Permission::ChangeOrganization)) else {
            return Err((&NOT_TO_TRY).into());
        };
        match self.storage.outside_login_to_try(by, id).await {
            Ok(login) => Ok(login),
            Err(error) if S::outage(&error).is_some() => Err(Problem::stored::<S>(error)),
            Err(error) => match error.into() {
                Failure::OutsideLogin(OutsideLoginFailure::NotThere) | Failure::NotAllowed(_) => {
                    Err((&NOT_TO_TRY).into())
                }
                other => Err(crate::approvals::failed(other)),
            },
        }
    }
}

/// Whoever is in no such organization is told the same as whoever may not try there.
fn alike(problem: Problem) -> Problem {
    match problem {
        Problem::NotFound => (&NOT_TO_TRY).into(),
        other => other,
    }
}

async fn page<S: Storage, O: Sends + Send + 'static>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(others): Extension<Arc<Others<O>>>,
    Part(names): Part<(String, String)>,
) -> Result<Response, Problem> {
    let inside = app.in_organization(&here, &names.0).await.map_err(alike)?;
    let Some((by, _)) = inside else {
        let to = path_of(AT, &names).ok_or(Problem::NotFound)?;
        return app.sign_in_first(&here, &to).await;
    };
    let login = app.to_try(&by, &names.1).await?;
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let used = whole(&app, &here, by.organization(), &login)?;
    let found = match &used {
        None => None,
        Some(Err(fault)) => Some(Err(NotFound::from(*fault))),
        Some(Ok(used)) => {
            let now = OffsetDateTime::now_utc();
            Some(others.server(login.settings.id, used, now).await?)
        }
    };
    let settings = login.settings;
    let mut page = TryPage {
        frame: Frame::of(&here),
        here: outside_tried_at(&here.site.issuer, by.organization(), settings.id),
        return_address: outside_returns_to(&here.site.issuer, settings.id),
        missing: used.is_none().then(|| found_at(&settings.kind)),
        trouble: None,
        found: None,
        names_itself: true,
        they_learn: they_learn(&settings.kind),
        who_could_come: who_could_come(&settings.kind, settings.only.as_ref()),
        whoever_runs_it: WHOEVER_RUNS_IT,
        title: settings.title,
    };
    match found {
        None => {}
        Some(Ok(server)) => {
            page.names_itself = server.told().names_itself;
            page.found = Some(server.told().issuer.to_owned());
        }
        Some(Err(not)) => {
            page.trouble = Some(Trouble {
                names: not.names.map(|names| names.as_they_say().clone()),
                ..Trouble::of(not.fault)
            });
        }
    }
    show(&page)
}

#[derive(Deserialize)]
struct Pressed {
    form: String,
}

/// Sends the browser off. A page of ours goes on there by itself: `form-action` in our policy holds for where the answer
/// to a form leads, too.
async fn go<S: Storage, O: Sends + Send + 'static>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(others): Extension<Arc<Others<O>>>,
    Part(names): Part<(String, String)>,
    sent: Result<Form<Pressed>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let session = here.session(&app).await?.ok_or(Problem::PageOver)?;
    let inside = app.in_organization(&here, &names.0).await.map_err(alike)?;
    let (by, _) = inside.ok_or(Problem::PageOver)?;
    let login = app.to_try(&by, &names.1).await?;
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let again = outside_tried_at(&here.site.issuer, by.organization(), login.settings.id);
    let failed = |fault| not_gone(&here, &login.settings.title, Some(again), fault);
    let used = match whole(&app, &here, by.organization(), &login)? {
        Some(Ok(used)) => used,
        Some(Err(fault)) => return failed(fault),
        None => return failed(Fault::UnfitClient),
    };
    let now = OffsetDateTime::now_utc();
    let id = login.settings.id;
    let server = match others.server(id, &used, now).await? {
        Ok(server) => server,
        Err(not) => return failed(not.fault),
    };
    let begun = used.begin(&server, Asked::default(), browser(&here)?, now);
    let (to, begun) = match begun {
        Ok(begun) => begun,
        Err(fault) => return failed(fault),
    };
    let row = Uuid::now_v7();
    let text = begun.text().map_err(Problem::failed)?;
    let sealed = app
        .ring
        .seal(&outside_begun_place(id, row), text.as_bytes());
    let kept = BegunTry {
        id: row,
        state: begun.by().0,
        organization: by.organization(),
        login: id,
        version: login.settings.version,
        person: session.person,
        sealed: sealed.map_err(Problem::failed)?.as_bytes().to_vec(),
    };
    let kept = app.storage.begin_outside_try(&kept, now).await;
    kept.map_err(stored_or_missing::<S>)?;
    show(&GoingOnPage {
        frame: Frame::of(&here),
        app: login.settings.title,
        to: to.into(),
    })
}

fn not_gone(
    here: &Here,
    title: &str,
    again: Option<String>,
    fault: Fault,
) -> Result<Response, Problem> {
    let page = TriedPage {
        frame: Frame::of(here),
        title: title.to_owned(),
        again,
        trouble: Some(Trouble::of(fault)),
        came: None,
    };
    show_as(StatusCode::BAD_REQUEST, &page)
}

/// Whatever is shown here has a code in its address, so it leads nowhere with it (RFC 9700, 4.2.4).
async fn back<S: Storage, O: Sends + Send + 'static>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(others): Extension<Arc<Others<O>>>,
    Part(login): Part<String>,
    RawQuery(query): RawQuery,
) -> Response {
    let came = came_back(&app, &here, &others, &login, &query.unwrap_or_default()).await;
    let mut response = came.unwrap_or_else(IntoResponse::into_response);
    let nothing = HeaderValue::from_static("no-referrer");
    response
        .headers_mut()
        .insert(header::REFERRER_POLICY, nothing);
    response
}

async fn came_back<S: Storage, O: Sends + Send + 'static>(
    app: &App<S>,
    here: &Here,
    others: &Others<O>,
    login: &str,
    query: &str,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    // Until it is known whose it is, nothing is said of any login.
    let over = |fault| coming::over(here, fault);
    let returned = match Returned::read(query) {
        Ok(returned) => returned,
        Err(fault) => return over(fault),
    };
    let now = OffsetDateTime::now_utc();
    let taken = app.storage.take_outside_begun(returned.by().0, now).await;
    let Some(begun) = taken.map_err(Problem::stored::<S>)? else {
        return over(Fault::Over);
    };
    let id = match &begun {
        BegunOutside::Try(begun) => begun.login,
        BegunOutside::SignIn(begun) => begun.login.id,
    };
    // It counts at the login's own address and nowhere else (RFC 9700, 4.4).
    if id.to_string() != login {
        return over(Fault::Over);
    }
    let begun = match begun {
        BegunOutside::Try(begun) => begun,
        BegunOutside::SignIn(begun) => {
            return coming::comes(app, here, others, begun, returned, now).await;
        }
    };
    let Some(session) = here.session(app).await? else {
        return over(Fault::Over);
    };
    if session.person != begun.person {
        return over(Fault::AnotherBrowser);
    }
    let by = app.inside(&session, begun.organization).await?;
    let by = by.ok_or_else(|| Problem::from(&NOT_TO_TRY))?;
    let login = app.to_try(&by, login).await?;
    let title = login.settings.title.clone();
    let again = outside_tried_at(&here.site.issuer, by.organization(), begun.login);
    let failed = |fault| {
        tracing::info!(login = %begun.login, "an outside login was tried, and nothing came of it: {fault}");
        not_gone(here, &title, Some(again.clone()), fault)
    };
    if login.settings.version != begun.version {
        return failed(Fault::Over);
    }
    let Some(Ok(used)) = whole(app, here, by.organization(), &login)? else {
        return failed(Fault::Over);
    };
    let place = outside_begun_place(begun.login, begun.id);
    let opened = app.ring.open(&place, &Sealed::from_bytes(begun.sealed));
    let opened = opened.map_err(Problem::failed)?;
    let text = std::str::from_utf8(opened.expose()).map_err(Problem::failed)?;
    let said = said(here, others, begun.login, &used, text, returned, now).await?;
    let came = said.and_then(|said| Came::of(&said, &login.settings));
    let came = match came {
        Ok(came) => came,
        Err(fault) => return failed(fault),
    };
    let tried = app
        .storage
        .outside_login_tried(&by, begun.login, begun.version, now)
        .await;
    if !tried.map_err(stored_or_missing::<S>)? {
        return failed(Fault::Over);
    }
    show(&TriedPage {
        frame: Frame::of(here),
        title,
        again: Some(again),
        trouble: None,
        came: Some(came),
    })
}

/// What the other server says of whoever came back, with everything about it checked. `begun` is what was kept when
/// they left.
pub async fn said<O: Sends>(
    here: &Here,
    others: &Others<O>,
    id: OutsideLoginId,
    used: &Login,
    begun: &str,
    returned: Returned,
    now: OffsetDateTime,
) -> Result<Result<Said, Fault>, Problem> {
    let kept = match Begun::read(begun) {
        Ok(kept) => kept,
        Err(fault) => return Ok(Err(fault)),
    };
    let mut server = match others.server(id, used, now).await? {
        Ok(server) => server,
        Err(not) => return Ok(Err(not.fault)),
    };
    let came = match kept.back(returned, used, &server, browser(here)?, now) {
        Ok(came) => came,
        Err(fault) => return Ok(Err(fault)),
    };
    let said = others
        .asks(came.finish(&others.sends, &mut server, now))
        .await;
    // Also after a fault: it knows when it was last asked for its keys.
    others.keep(id, server, now);
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only one at a time asks here, and whoever waits too long is told so.
    #[tokio::test(start_paused = true)]
    async fn whoever_gets_no_turn_is_told_that_many_are_there() {
        struct Nobody;
        impl Sends for Nobody {
            async fn send(
                &self,
                _: hallkeep_outside::Request,
            ) -> Result<hallkeep_outside::Answer, hallkeep_outside::NotSent> {
                std::future::pending().await
            }
        }
        let others = Others {
            sends: Nobody,
            servers: Mutex::default(),
            turns: Semaphore::new(1),
        };
        let never = std::future::pending::<Result<(), Fault>>;
        let (first, second) = tokio::join!(others.asks(never()), others.asks(never()));
        // One that never answers has an end too.
        assert_eq!(first.unwrap(), Err(Fault::NoAnswer));
        assert_eq!(second.unwrap_err(), Problem::from(&BUSY));
        assert_eq!(others.turns.available_permits(), 1);
    }
}
