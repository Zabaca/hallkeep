//! Trying an outside login (ticket 44, part 1): its page, the way to the other server, and the address that it sends
//! people back to, also those who came to sign in, with whom `coming` goes on.
//!
//! **A try signs nobody in, connects nobody and lets nobody join.** Whoever tries is signed in already, and may change
//! the organization. They are shown what came, and all that is written down is that it was tried. No try has a way
//! to a session: what was begun names who tried, and gives nothing else back.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use askama::Template;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Form, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{
    Acting, BegunOutside, BegunTry, CameFrom, Failure, LetsIn, OrganizationId, OutsideLoginFailure,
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
use tokio::time::{Instant, timeout};
use url::Url;
use uuid::Uuid;

use crate::approvals::{path_of, stored_or_missing};
use crate::pages::{Frame, GoingOnPage, show, show_as};
use crate::problem::{Problem, Told};
use crate::sign_in::Asked as OnTheWay;
use crate::site::{Here, Part};
use crate::turns::{Asker, Turns, WAITS};
use crate::when::When;
use crate::{App, Storage, coming, outside_saml};

const AT: &str = "/outside/try";

/// How many servers are remembered at once. One more takes the place of another, which is asked again when somebody
/// comes by it.
const MOST_KNOWN: usize = 100;
/// How long what a server says of itself is remembered, and how long that it did not answer.
const KNOWN_FOR: Duration = Duration::from_secs(60 * 60);
const SILENT_FOR: Duration = Duration::from_secs(10);
/// How long all of the questions of one step may take together.
const LASTS: Duration = Duration::from_secs(12);

/// Said alike of a login that is another organization's, of one that does not exist, and to whoever may not.
pub static NOT_TO_TRY: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "outside_login_not_to_try",
    title: "There is no outside login here that you can try",
    detail: "It is tried by an owner or an admin of the organization that it belongs to, signed in as that organization asks for. If you are one of them, look at the address: \"try_address\" of the login has the right one.",
};

pub static BUSY: Told = Told {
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
        .route("/outside/go/{login}", get(sets_off::<S, O>))
        .route("/outside/back/{login}", get(back::<S, O>))
        .layer(Extension(Arc::new(Others {
            sends,
            servers: Mutex::default(),
            looks: Mutex::default(),
            turns: Turns::default(),
        })))
}

/// The same for whoever came to sign in, with the ways on.
#[derive(Template)]
#[template(path = "outside_not_in.html")]
struct BusyPage {
    frame: Frame,
    title: &'static str,
    detail: &'static str,
    /// No admin has anything to look up.
    reference: Option<String>,
    again: Option<String>,
    another_way: String,
}

impl BusyPage {
    /// In place of [`BUSY`]. What else went wrong is told as it is.
    fn instead_of(
        problem: Problem,
        here: &Here,
        login: &str,
        asked: &OnTheWay,
    ) -> Result<Response, Problem> {
        let login = login.parse::<OutsideLoginId>();
        let (true, Ok(login)) = (problem == Problem::from(&BUSY), login) else {
            return Err(problem);
        };
        let page = Self {
            frame: Frame::of(here),
            title: BUSY.title,
            detail: "Your account is fine. Wait a moment, then try again.",
            reference: None,
            again: Some(here.link(&asked.at(&coming::way_to(login)))),
            another_way: here.link(&asked.at(coming::SIGN_IN)),
        };
        show_as(BUSY.status, &page)
    }
}

/// What is read here of the sealed part of a sign-in, which `coming` writes: where they were going.
#[derive(Deserialize)]
struct Left {
    going: Going,
}

#[derive(Deserialize)]
struct Going {
    asked: OnTheWay,
}

/// A login as it is set up, and whose it is.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    pub organization: OrganizationId,
    pub settings: &'a OutsideLoginSettings,
    /// Whoever comes by it.
    pub from: Option<CameFrom>,
    /// It is an admin's try, for which its server is always asked.
    pub is_tried: bool,
}

impl Known<'_> {
    fn asker(&self) -> Asker {
        Asker::of(self.organization, self.from)
    }
}

/// The servers of the outside logins, as this copy knows them.
pub struct Others<O> {
    sends: O,
    /// What each says of itself, which is the same for everybody.
    servers: Mutex<HashMap<OutsideLoginId, Seen>>,
    /// The logins whose servers are looked up now.
    looks: Mutex<HashMap<OutsideLoginId, Arc<tokio::sync::Mutex<()>>>>,
    turns: Turns,
}

/// What is known of a server, for the login as it was set up then.
struct Seen {
    version: i64,
    /// When it was last looked up.
    at: Instant,
    is: Is,
}

enum Is {
    There(Server),
    /// It was there, and gave no answer to the last code.
    Doubted(Server),
    Silent,
}

impl<O: Sends> Others<O> {
    /// Somebody of the organization came in from there. That the other server knew them is not enough: at many of them
    /// anybody can have an account.
    pub fn let_in(&self, of: Known<'_>) {
        self.turns.answered(of.asker(), true);
    }

    /// What is known of the login's server, asked for where it is not known or too old. Nobody has to be asked for a
    /// login that was looked up within the hour, so it takes no turn. One look at a time is enough for everybody, and
    /// **a server that did not answer is not asked again for a moment**: whoever comes to it hears so at once, and
    /// takes no turn from the people of others.
    pub async fn server(
        &self,
        of: Known<'_>,
        login: &Login,
        now: OffsetDateTime,
    ) -> Result<Result<Server, NotFound>, Problem> {
        if let Some(seen) = self.seen(of, now) {
            return Ok(seen);
        }
        let looks = {
            let mut looks = self.looks.lock().unwrap_or_else(PoisonError::into_inner);
            looks.retain(|_, look| Arc::strong_count(look) > 1);
            looks.entry(of.settings.id).or_default().clone()
        };
        let Ok(_look) = timeout(WAITS + LASTS, looks.lock()).await else {
            return Err((&BUSY).into());
        };
        // Somebody else had a look meanwhile.
        if let Some(seen) = self.seen(of, now) {
            return Ok(seen);
        }
        let found = self.asks(of.asker(), login.look_up(&self.sends, now));
        let found = found.await?;
        match &found {
            Ok(server) => self.keep(of.settings, Is::There(server.clone()), Some(Instant::now())),
            Err(not) if not.fault == Fault::NoAnswer => {
                self.keep(of.settings, Is::Silent, Some(Instant::now()));
            }
            Err(_) => {}
        }
        Ok(found)
    }

    /// None when somebody has to look.
    fn seen(&self, of: Known<'_>, now: OffsetDateTime) -> Option<Result<Server, NotFound>> {
        let servers = self.servers.lock().unwrap_or_else(PoisonError::into_inner);
        let seen = servers.get(&of.settings.id)?;
        let is_new = seen.at.elapsed() < SILENT_FOR;
        match &seen.is {
            _ if seen.version != of.settings.version => None,
            Is::There(server) if !server.is_stale(now) => Some(Ok(server.clone())),
            Is::Doubted(server) if is_new && !server.is_stale(now) => Some(Ok(server.clone())),
            Is::Silent if is_new && !of.is_tried => Some(Err(Fault::NoAnswer.into())),
            _ => None,
        }
    }

    /// `looked` is when it was looked up, unless that is as it was.
    fn keep(&self, login: &OutsideLoginSettings, is: Is, looked: Option<Instant>) {
        let mut servers = self.servers.lock().unwrap_or_else(PoisonError::into_inner);
        let before = servers.get(&login.id).map(|seen| seen.at);
        let at = looked.or(before).unwrap_or_else(Instant::now);
        servers.retain(|_, seen| seen.at.elapsed() < KNOWN_FOR);
        if servers.len() >= MOST_KNOWN && !servers.contains_key(&login.id) {
            let one = servers.keys().next().copied();
            one.and_then(|one| servers.remove(&one));
        }
        let version = login.version;
        servers.insert(login.id, Seen { version, at, is });
    }

    /// A code was not answered. What anybody brings can be the reason, so that alone says nothing of others: whoever
    /// comes next has the server looked up again, if that was not just done. GitHub's cannot be looked up.
    fn doubt(&self, login: &OutsideLoginSettings, used: &Login, server: Server) {
        if *used.kind() == Kind::GitHub {
            return self.keep(login, Is::Silent, Some(Instant::now()));
        }
        let mut servers = self.servers.lock().unwrap_or_else(PoisonError::into_inner);
        let seen = servers.get_mut(&login.id);
        if let Some(seen) = seen.filter(|seen| seen.version == login.version)
            && matches!(seen.is, Is::There(_))
        {
            seen.is = Is::Doubted(server);
        }
    }

    /// Asks when it is its turn, and holds nothing of the database meanwhile.
    async fn asks<T, E: From<Fault>>(
        &self,
        by: Asker,
        question: impl Future<Output = Result<T, E>>,
    ) -> Result<Result<T, E>, Problem> {
        let Some(_turn) = self.turns.wait(by).await else {
            return Err((&BUSY).into());
        };
        let answer = timeout(LASTS, question).await;
        Ok(answer.unwrap_or_else(|_| Err(Fault::NoAnswer.into())))
    }
}

/// Something that does not fit, and whose it is to mend.
pub struct Trouble {
    pub whose: &'static str,
    pub detail: String,
    /// The issuer that the server says it is, when that is another one.
    names: Option<String>,
    /// The issuer as an admin entered it, where the server was not found by it.
    entered: Option<String>,
}

impl Trouble {
    fn of(fault: Fault) -> Self {
        Self::said(fault.whose(), fault.to_string())
    }

    pub fn said(whose: Whose, detail: String) -> Self {
        let whose = match whose {
            Whose::Admin => {
                "You can mend this in the settings of the login, here or at the other server."
            }
            Whose::Theirs => "This is for whoever runs the other server.",
            Whose::Person => "This is for whoever tries it, which is you.",
            Whose::Ours => "This is for whoever runs Hallkeep.",
        };
        Self {
            whose,
            detail,
            names: None,
            entered: None,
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
pub struct TriedPage {
    pub frame: Frame,
    pub title: String,
    /// Where it is tried again.
    pub again: Option<String>,
    pub trouble: Option<Trouble>,
    pub came: Option<Came>,
}

/// Who came, in the other server's words.
pub struct Came {
    pub name: Option<String>,
    /// Each address, and whether that server calls it verified, where it can say so.
    pub addresses: Vec<(String, Option<bool>)>,
    pub subject: String,
    pub by_saml: Option<BySaml>,
    /// Who they would be here.
    pub here: &'static str,
    pub who_could_come: String,
    pub next: &'static str,
}

/// What only an answer by SAML has to be asked about.
pub struct BySaml {
    /// What kind of name they are known by here, as the other server says it.
    pub kind: Option<String>,
    /// That name goes to somebody else when the address does.
    pub is_address: bool,
    /// The fingerprint of the certificate that signed.
    pub signed: String,
    /// All the others there are. Whoever has the key to one comes in as anybody.
    pub others: Vec<Unsigned>,
}

/// A certificate that did not sign this answer.
pub struct Unsigned {
    pub fingerprint: String,
    /// It has the key of the one that did, so whoever signs by the one signs by the other too.
    pub has_the_key: bool,
    /// When it last signed, before this. **That says nothing for it:** whoever put it there can have signed with it.
    pub last: Option<When>,
    /// So in whose try that was stands beside it. None for somebody who signed in.
    pub tried_by: Option<String>,
}

/// Who somebody unknown would be here.
pub fn who_here(lets_in: LetsIn) -> &'static str {
    match lets_in {
        LetsIn::HereOrInvited => {
            "Nobody yet. Whoever is here already would be asked to sign in once with what they have, and somebody new would need an invitation."
        }
        LetsIn::Everybody => {
            "Nobody yet. Whoever is here already would be asked to sign in once with what they have, and somebody new would join as a plain member, with no role, group or app."
        }
    }
}

/// What there is to do once it was tried, with whether it is on.
pub fn what_is_next(login: &OutsideLoginSettings) -> &'static str {
    if login.on {
        "Nothing. It is on, and people sign in by it. An owner or an admin can turn it off at any time."
    } else if login.kind.saml().is_some() {
        "It is off, so nobody signs in by it yet. An owner who has tried it last can turn it on, where who set each certificate and the address stands beside it. Whoever changes more of it than its title has to try it again first."
    } else {
        "It is off, so nobody signs in by it yet. An owner can turn it on now, by the API. Whoever changes more of it than its title has to try it again first."
    }
}

impl Came {
    fn of(said: &Said, login: &OutsideLoginSettings) -> Result<Self, Fault> {
        let claims = said.claims()?;
        let addresses = claims.addresses.iter().map(|one| {
            let one = one.as_they_say();
            (one.address.clone(), Some(one.they_call_it_verified))
        });
        Ok(Self {
            name: claims.name.as_ref().map(|name| name.as_they_say().clone()),
            addresses: addresses.collect(),
            subject: said.who().subject().to_owned(),
            by_saml: None,
            here: who_here(login.lets_in),
            who_could_come: who_could_come(&login.kind, login.only.as_ref()),
            next: what_is_next(login),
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
    let Some(kind) = Kind::of(&settings.kind, settings.only.as_ref()) else {
        return Ok(None);
    };
    let login = Login::new(kind, client_id, Secret::new(secret), returns_to);
    Ok(Some(login))
}

impl<S: Storage> App<S> {
    /// The login with its secret, for whoever may change it. It is alike for whoever may not, and for one that is not
    /// there.
    pub async fn to_try(&self, by: &Acting, login: &str) -> Result<OutsideLoginToTry, Problem> {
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

fn of_theirs<'a>(here: &Here, by: &Acting, login: &'a OutsideLoginToTry) -> Known<'a> {
    Known {
        organization: by.organization(),
        settings: &login.settings,
        from: here.from,
        is_tried: true,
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
    if login.settings.kind.saml().is_some() {
        return outside_saml::page(&app, &here, by.organization(), login.settings);
    }
    let used = whole(&app, &here, by.organization(), &login)?;
    let found = match &used {
        None => None,
        Some(Err(fault)) => Some(Err(NotFound::from(*fault))),
        Some(Ok(used)) => {
            let now = OffsetDateTime::now_utc();
            Some(
                others
                    .server(of_theirs(&here, &by, &login), used, now)
                    .await?,
            )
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
    let entered = settings.kind.issuer().map(str::to_owned);
    match found {
        None => {}
        Some(Ok(server)) => {
            page.names_itself = server.told().names_itself;
            page.found = Some(server.told().issuer.to_owned());
        }
        Some(Err(not)) => {
            page.trouble = Some(Trouble {
                names: not.names.map(|names| names.as_they_say().clone()),
                entered,
                ..Trouble::of(not.fault)
            });
        }
    }
    show(&page)
}

#[derive(Deserialize)]
struct Pressed {
    form: String,
    /// The version of the login that the page showed, where it says where people go.
    version: Option<i64>,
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
    if login.settings.kind.saml().is_some() {
        let (person, seen) = (session.person, sent.version);
        return outside_saml::go(&app, &here, &by, person, login.settings, seen).await;
    }
    let again = outside_tried_at(&here.site.issuer, by.organization(), login.settings.id);
    let failed = |fault| not_gone(&here, &login.settings.title, again, Trouble::of(fault));
    let used = match whole(&app, &here, by.organization(), &login)? {
        Some(Ok(used)) => used,
        Some(Err(fault)) => return failed(fault),
        None => return failed(Fault::UnfitClient),
    };
    let now = OffsetDateTime::now_utc();
    let id = login.settings.id;
    let server = match others
        .server(of_theirs(&here, &by, &login), &used, now)
        .await?
    {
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

pub fn not_gone(
    here: &Here,
    title: &str,
    again: String,
    trouble: Trouble,
) -> Result<Response, Problem> {
    let page = TriedPage {
        frame: Frame::of(here),
        title: title.to_owned(),
        again: Some(again),
        trouble: Some(trouble),
        came: None,
    };
    show_as(StatusCode::BAD_REQUEST, &page)
}

/// Sends somebody off to sign in, or says that too many are on their way.
async fn sets_off<S: Storage, O: Sends + Send + 'static>(
    app: State<App<S>>,
    Extension(here): Extension<Here>,
    others: Extension<Arc<Others<O>>>,
    Part(login): Part<String>,
    asked: Result<Query<OnTheWay>, QueryRejection>,
    another: Result<Query<coming::Another>, QueryRejection>,
) -> Result<Response, Problem> {
    let asked = OnTheWay::of(asked);
    let (for_them, to) = (Extension(here.clone()), Part(login.clone()));
    let went = coming::go(app, for_them, others, to, Ok(Query(asked.clone())), another).await;
    went.or_else(|problem| BusyPage::instead_of(problem, &here, &login, &asked))
}

/// Whatever is shown here has a code in its address, so it leads nowhere with it (RFC 9700, 4.2.4).
async fn back<S: Storage, O: Sends + Send + 'static>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(others): Extension<Arc<Others<O>>>,
    Part(login): Part<String>,
    RawQuery(query): RawQuery,
) -> Response {
    leading_nowhere(came_back(&app, &here, &others, &login, &query.unwrap_or_default()).await)
}

/// A page whose own address nobody else may learn.
pub fn leading_nowhere(came: Result<Response, Problem>) -> Response {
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
            let (of, row, sealed) = (begun.login.id, begun.id, begun.sealed.clone());
            let came = coming::comes(app, here, others, begun, returned, now).await;
            // Whoever gets as far as a turn is in the browser that set off, so it may be told where that was going.
            return match came {
                Err(problem) if problem == Problem::from(&BUSY) => {
                    let left: Left = app.unseal(of, row, sealed)?;
                    BusyPage::instead_of(problem, here, login, &left.going.asked)
                }
                came => came,
            };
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
        not_gone(here, &title, again.clone(), Trouble::of(fault))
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
    let of = of_theirs(here, &by, &login);
    let said = said(here, others, of, &used, text, returned, now).await?;
    let said = said.map_err(|why| why.fault);
    let came = said.and_then(|said| Came::of(&said, &login.settings));
    let came = match came {
        Ok(came) => came,
        Err(fault) => return failed(fault),
    };
    let tried = app
        .storage
        .outside_login_tried(&by, begun.login, begun.version, None, now)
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

/// Why nobody is known by what came back.
pub struct NotSaid {
    pub fault: Fault,
    /// It is by what stood in the address, where anybody can write anything. The other server was not asked yet.
    pub brought_by_browser: bool,
}

impl From<Fault> for NotSaid {
    fn from(fault: Fault) -> Self {
        Self {
            fault,
            brought_by_browser: false,
        }
    }
}

/// What the other server says of whoever came back, with everything about it checked. `begun` is what was kept when
/// they left.
pub async fn said<O: Sends>(
    here: &Here,
    others: &Others<O>,
    of: Known<'_>,
    used: &Login,
    begun: &str,
    returned: Returned,
    now: OffsetDateTime,
) -> Result<Result<Said, NotSaid>, Problem> {
    let kept = match Begun::read(begun) {
        Ok(kept) => kept,
        Err(fault) => return Ok(Err(fault.into())),
    };
    let mut server = match others.server(of, used, now).await? {
        Ok(server) => server,
        Err(not) => return Ok(Err(not.fault.into())),
    };
    let came = match kept.back(returned, used, &server, browser(here)?, now) {
        Ok(came) => came,
        Err(fault) => {
            return Ok(Err(NotSaid {
                fault,
                brought_by_browser: true,
            }));
        }
    };
    let finished = came.finish(&others.sends, &mut server, now);
    let said = others.asks(of.asker(), finished).await?;
    // Also after a fault: it knows when it was last asked for its keys.
    match &said {
        Err(Fault::NoAnswer) => others.doubt(of.settings, used, server),
        _ => others.keep(of.settings, Is::There(server), None),
    }
    if said.as_ref().is_err_and(is_a_no) {
        others.turns.answered(of.asker(), false);
    }
    Ok(said.map_err(NotSaid::from))
}

/// What the other server said to a code, by the fault that came of asking. It is a no only where it does not take that
/// code. How a login is set up, and what is wrong with that server, says nothing of whoever came.
fn is_a_no(fault: &Fault) -> bool {
    matches!(fault, Fault::Over | Fault::TheyRefused)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use serde_json::json;

    use hallkeep_core::OutsideKind;

    use super::*;

    /// Answers as it is told to, and counts how often it was asked.
    #[derive(Default)]
    struct Theirs {
        is_there: AtomicBool,
        asked: AtomicUsize,
    }

    impl Sends for Theirs {
        async fn send(
            &self,
            question: hallkeep_outside::Request,
        ) -> Result<hallkeep_outside::Answer, hallkeep_outside::NotSent> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if !self.is_there.load(Ordering::SeqCst) {
                tokio::time::sleep(LASTS).await;
                return Err(hallkeep_outside::NotSent::NoAnswer);
            }
            let said = match question.address.path() {
                "/keys" => {
                    let point = "A".repeat(43);
                    json!({ "keys": [{ "kty": "EC", "crv": "P-256", "kid": "a", "x": point, "y": point }] })
                }
                _ => json!({
                    "issuer": "https://login.northwind.example",
                    "authorization_endpoint": "https://login.northwind.example/authorize",
                    "token_endpoint": "https://login.northwind.example/token",
                    "jwks_uri": "https://login.northwind.example/keys",
                    "id_token_signing_alg_values_supported": ["ES256"],
                }),
            };
            Ok(hallkeep_outside::Answer {
                status: 200,
                body: said.to_string().into_bytes().into(),
            })
        }
    }

    type Asks = Others<Theirs>;

    fn others(is_there: bool) -> Asks {
        Others {
            sends: Theirs {
                is_there: AtomicBool::new(is_there),
                asked: AtomicUsize::new(0),
            },
            servers: Mutex::default(),
            looks: Mutex::default(),
            turns: Turns::default(),
        }
    }

    fn of(settings: &OutsideLoginSettings) -> Known<'_> {
        Known {
            organization: OrganizationId::new(),
            settings,
            from: None,
            is_tried: false,
        }
    }

    fn set_up(kind: OutsideKind) -> (OutsideLoginSettings, Login) {
        let now = OffsetDateTime::now_utc();
        let back = Url::parse("https://login.example.com/outside/back").unwrap();
        let of = Kind::of(&kind, None).unwrap();
        let used = Login::new(of, "us", Secret::new("secret"), back);
        let settings = OutsideLoginSettings::new(OutsideLoginId::new(), kind, now);
        (settings, used.unwrap())
    }

    fn northwinds() -> (OutsideLoginSettings, Login) {
        set_up(OutsideKind::OpenId {
            issuer: "https://login.northwind.example".to_owned(),
        })
    }

    async fn looks(others: &Asks, of: Known<'_>, used: &Login) -> Result<Server, Fault> {
        let found = others.server(of, used, OffsetDateTime::now_utc()).await;
        found.unwrap().map_err(|not| not.fault)
    }

    impl Asks {
        /// How often the server was asked since this was last read.
        fn asked(&self) -> usize {
            self.sends.asked.swap(0, Ordering::SeqCst)
        }
    }

    /// Many come at once to a server that never answers. It is asked once, by one turn, and whoever comes a moment later
    /// hears at once that it does not answer.
    #[tokio::test(start_paused = true)]
    async fn a_silent_server_is_asked_once_in_a_while() {
        let others = others(false);
        let (mut settings, used) = northwinds();
        let begun = Instant::now();
        let many = (0..60).map(|_| looks(&others, of(&settings), &used));
        let told = futures_util::future::join_all(many).await;
        assert!(told.iter().all(|told| matches!(told, Err(Fault::NoAnswer))));
        assert_eq!((others.asked(), begun.elapsed()), (1, LASTS));
        assert!(looks(&others, of(&settings), &used).await.is_err());
        assert_eq!((others.asked(), begun.elapsed()), (0, LASTS));

        // An admin who tries it has it asked, and so does whoever comes after a change. It is there again.
        others.sends.is_there.store(true, Ordering::SeqCst);
        settings.version += 1;
        looks(&others, of(&settings), &used).await.unwrap();
        assert_eq!(others.asked(), 2);
        settings.version -= 1;
        others.keep(&settings, Is::Silent, Some(Instant::now()));
        assert!(looks(&others, of(&settings), &used).await.is_err());
        let tries = Known {
            is_tried: true,
            ..of(&settings)
        };
        looks(&others, tries, &used).await.unwrap();
        looks(&others, of(&settings), &used).await.unwrap();
        assert_eq!(others.asked(), 2);

        others.keep(&settings, Is::Silent, Some(Instant::now()));
        tokio::time::sleep(SILENT_FOR).await;
        looks(&others, of(&settings), &used).await.unwrap();
        assert_eq!(others.asked(), 2);
    }

    /// Whoever comes back can bring a code to which that server has no answer, and to all others it has. It is looked up
    /// again then, once in a while, and nobody is told that it does not answer.
    #[tokio::test(start_paused = true)]
    async fn one_code_without_an_answer_says_nothing_of_others() {
        let others = others(true);
        let (settings, used) = northwinds();
        let server = looks(&others, of(&settings), &used).await.unwrap();
        assert_eq!(others.asked(), 2);
        others.doubt(&settings, &used, server.clone());
        looks(&others, of(&settings), &used).await.unwrap();
        // It was looked up a moment ago.
        assert_eq!(others.asked(), 0);
        tokio::time::sleep(SILENT_FOR).await;
        looks(&others, of(&settings), &used).await.unwrap();
        assert_eq!(others.asked(), 2);
        // Now it is away, which the look finds.
        others.sends.is_there.store(false, Ordering::SeqCst);
        tokio::time::sleep(SILENT_FOR).await;
        others.doubt(&settings, &used, server.clone());
        assert!(looks(&others, of(&settings), &used).await.is_err());
        assert_eq!(others.asked(), 1);
        // One more code that was on its way does not say that it is there.
        others.doubt(&settings, &used, server);
        assert!(looks(&others, of(&settings), &used).await.is_err());
        assert_eq!(others.asked(), 0);
    }

    /// GitHub has nothing to look up, so a code without an answer has to do.
    #[tokio::test(start_paused = true)]
    async fn github_is_silent_when_it_does_not_answer_a_code() {
        let others = others(false);
        let (settings, used) = set_up(OutsideKind::GitHub);
        let server = looks(&others, of(&settings), &used).await.unwrap();
        others.doubt(&settings, &used, server);
        assert!(looks(&others, of(&settings), &used).await.is_err());
        tokio::time::sleep(SILENT_FOR).await;
        looks(&others, of(&settings), &used).await.unwrap();
        assert_eq!(others.asked(), 0);
    }

    /// Refusal R54: at most so many are remembered, each for the version of the login that it was asked for, and for an
    /// hour.
    #[tokio::test(start_paused = true)]
    async fn only_so_many_servers_are_remembered() {
        let others = others(true);
        let (mut settings, used) = northwinds();
        for _ in 0..3 * MOST_KNOWN {
            settings.id = OutsideLoginId::new();
            looks(&others, of(&settings), &used).await.unwrap();
        }
        let known = || others.servers.lock().unwrap().len();
        assert_eq!(known(), MOST_KNOWN);
        others.asked();
        looks(&others, of(&settings), &used).await.unwrap();
        assert_eq!(others.asked(), 0);
        let later = OffsetDateTime::now_utc() + time::Duration::hours(1);
        others
            .server(of(&settings), &used, later)
            .await
            .unwrap()
            .unwrap();
        assert_eq!((others.asked(), known()), (2, MOST_KNOWN));
        tokio::time::sleep(KNOWN_FOR).await;
        settings.version += 1;
        looks(&others, of(&settings), &used).await.unwrap();
        assert_eq!((others.asked(), known()), (2, 1));
        assert!(others.looks.lock().unwrap().len() <= 1);
    }

    #[test]
    fn only_a_code_that_is_not_taken_is_a_no() {
        for fault in [Fault::Over, Fault::TheyRefused] {
            assert!(is_a_no(&fault), "{fault}");
        }
        for fault in [
            Fault::NotAgreed,
            Fault::NoAnswer,
            Fault::ClientRefused,
            Fault::ReturnAddressRefused,
            Fault::NotForThisAccount,
            Fault::NotSigned,
        ] {
            assert!(!is_a_no(&fault), "{fault}");
        }
    }

    /// Whoever gets no turn is told so, and one that never answers has an end too.
    #[tokio::test(start_paused = true)]
    async fn whoever_gets_no_turn_is_told_that_many_are_there() {
        let others = others(true);
        let by = Asker::of(OrganizationId::new(), None);
        others.turns.answered(by, true);
        let never = std::future::pending::<Result<(), Fault>>;
        let all = futures_util::future::join_all((0..11).map(|_| others.asks(by, never()))).await;
        let (told, busy): (Vec<_>, Vec<_>) = all.into_iter().partition(Result::is_ok);
        assert_eq!((told.len(), busy.len()), (10, 1));
        assert!(
            told.into_iter()
                .all(|told| told.unwrap() == Err(Fault::NoAnswer))
        );
        assert_eq!(
            busy.into_iter().next().unwrap().unwrap_err(),
            Problem::from(&BUSY)
        );
    }

    /// Whoever reads a host on a button is led there, however the issuer is written. One that a browser reads as
    /// another host is not set up at all.
    #[test]
    fn a_host_that_is_shown_is_the_one_that_is_asked() {
        let mut set_up = 0;
        for (issuer, fits) in [
            ("https://login.northwind.example", true),
            ("https://login.northwind.example:8443/of/people", true),
            (
                "https://login.northwind.example/https://accounts.google.com",
                true,
            ),
            ("https:evil.example/x://login.northwind.example", false),
            ("https:/evil.example/x://accounts.google.com", false),
            (r"https:\\evil.example\x://accounts.google.com", false),
            (r"https://evil.example\accounts", false),
            ("https:///evil.example/people", false),
            ("https:evil.example/people", false),
            ("HTTPS://evil.example/people", false),
            ("https://EVIL.example/people", false),
            ("https://evil%2eexample/people", false),
            ("https://ev\u{ec}l.example/people", false),
            ("https://login.northwind.example@evil.example/people", false),
            (
                "https://login.northwind.example:443@evil.example/people",
                false,
            ),
        ] {
            let kind = Kind::OpenId {
                issuer: issuer.to_owned(),
                only: None,
            };
            let returns_to = Url::parse("https://login.example.com/outside/back/a").unwrap();
            let login = Login::new(kind, "hallkeep", Secret::new("secret"), returns_to);
            assert_eq!(login.is_ok(), fits, "{issuer}");
            if fits {
                let shown = OutsideKind::OpenId {
                    issuer: issuer.to_owned(),
                };
                let asked = Url::parse(issuer).unwrap();
                assert_eq!(shown.host(), asked.host_str(), "{issuer}");
                set_up += 1;
            }
        }
        assert_eq!(set_up, 3);
    }
}
