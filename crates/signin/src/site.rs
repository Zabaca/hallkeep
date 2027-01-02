//! What is known before a handler runs: the installation, and the browser that asks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::{FromRequestParts, MatchedPath, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use hallkeep_core::{
    CameFrom, JustShown, PersonId, Proven, SecondStep, Session, SessionId, SignInRefusal,
    SignedInBy, Takes, ToSignOut,
};
use hallkeep_keys::{Cookies, RandomToken, TokenKind, Typed, sent_by_own_page};
use serde::de::DeserializeOwned;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::passkeys::Passkeys;
use crate::problem::Problem;
use crate::sign_in::Asked;
use crate::{App, Storage};

/// The installation as it is now.
pub struct Site {
    /// The stored issuer, or before setup what will become it.
    pub issuer: String,
    pub domain: String,
    /// What the pages call the place someone signs in to.
    pub title: String,
    /// What any organization here takes besides a passkey.
    pub takes: Takes,
    pub passkeys: Passkeys,
    pub cookies: Cookies,
}

/// Who asks, as far as cookies tell.
struct Visitor {
    /// All that the browser is known by. Beside the one for everything, there can be one for each
    /// request of an app that it is in the middle of.
    browsers: Vec<Arc<RandomToken>>,
    session: Option<RandomToken>,
    typed: Option<Typed>,
    /// Whether the answer takes away what was typed.
    typed_is_over: AtomicBool,
}

/// Handlers take this with `Extension`, or from [`Sent`](crate::steps::Sent) when a page sent
/// something.
#[derive(Clone)]
pub struct Here {
    pub site: Arc<Site>,
    /// The one that what is asked for here belongs to.
    browser: Arc<RandomToken>,
    visitor: Arc<Visitor>,
    pub from: Option<CameFrom>,
}

impl Here {
    pub fn browser(&self) -> [u8; 32] {
        *self.browser.hash().as_bytes()
    }

    /// Goes back with everything that a page made for this browser sends.
    pub fn form_token(&self) -> String {
        self.browser.form_token()
    }

    /// The same, as the page was made that sent this form token. None when it was not made for this
    /// browser.
    pub fn of_form(self, form: &str) -> Option<Self> {
        let mut browsers = self.visitor.browsers.iter();
        let browser = browsers.find(|browser| browser.made_form_token(form))?;
        Some(Self {
            browser: browser.clone(),
            ..self
        })
    }

    /// The same, as the browser that something of its own was kept for. None when it is another one.
    pub fn as_browser(&self, kept_for: [u8; 32]) -> Option<Self> {
        let mut browsers = [&self.browser].into_iter().chain(&self.visitor.browsers);
        let browser = browsers.find(|browser| *browser.hash().as_bytes() == kept_for)?;
        Some(Self {
            browser: browser.clone(),
            ..self.clone()
        })
    }

    /// An address on this server. `path` begins with a slash.
    pub fn link(&self, path: &str) -> String {
        format!("{}{path}", self.site.issuer)
    }

    /// What was typed for `whose` a moment ago, in this browser.
    pub fn typed_by(&self, whose: &[u8]) -> Option<String> {
        self.visitor.typed.as_ref()?.by(whose)
    }

    /// Keeps what somebody typed, so that a later page of theirs has it. It goes to their browser
    /// with this answer, and is never in an address or a log (refusal R30).
    pub fn keep(&self, whose: &[u8], typed: &str, answer: &mut Response) -> Result<(), Problem> {
        if let Some(cookie) = self.site.cookies.keep_typed(whose, typed) {
            let cookie = secret_value(&cookie)?;
            answer.headers_mut().append(header::SET_COOKIE, cookie);
        }
        Ok(())
    }

    /// What was typed goes with this answer, as whoever typed it is in or has left: the next person at this browser
    /// would read whose address it was.
    pub fn forget_typed(&self) {
        if self.visitor.typed.is_some() {
            self.visitor.typed_is_over.store(true, Ordering::Relaxed);
        }
    }

    /// The same once `person` is in, but for what is theirs: they go on with that after signing in again.
    fn forget_typed_by_others(&self, person: PersonId) {
        if self.typed_by(person.as_uuid().as_bytes()).is_none() {
            self.forget_typed();
        }
    }

    /// The hash of the session's cookie, whether it is still open or not.
    pub fn session_shown(&self) -> Option<[u8; 32]> {
        let cookie = self.visitor.session.as_ref()?;
        Some(*cookie.hash().as_bytes())
    }

    /// The session the browser holds, if it is still open.
    pub async fn session<S: Storage>(&self, app: &App<S>) -> Result<Option<Session>, Problem> {
        let Some(cookie) = &self.visitor.session else {
            return Ok(None);
        };
        let now = OffsetDateTime::now_utc();
        let session = app.storage.session(*cookie.hash().as_bytes(), now);
        session.await.map_err(Problem::stored::<S>)
    }

    /// What there is to sign out of, which can be more than a session that is open.
    pub async fn to_sign_out<S: Storage>(
        &self,
        app: &App<S>,
    ) -> Result<Option<ToSignOut>, Problem> {
        let Some(cookie) = &self.visitor.session else {
            return Ok(None);
        };
        let now = OffsetDateTime::now_utc();
        let found = app.storage.to_sign_out(*cookie.hash().as_bytes(), now);
        found.await.map_err(Problem::stored::<S>)
    }

    /// Starts a session for someone who has just proven who they are, in the place of the one the
    /// browser had. Gives the cookie, or why there is no session for them.
    pub async fn start_session<S: Storage>(
        &self,
        app: &App<S>,
        person: PersonId,
        by: JustShown<SignedInBy>,
    ) -> Result<Result<HeaderValue, SignInRefusal>, Problem> {
        let now = OffsetDateTime::now_utc();
        let begun = self.begin_session(app, person, by, now).await?;
        Ok(begun.map(|(_, cookie)| cookie))
    }

    async fn begin_session<S: Storage>(
        &self,
        app: &App<S>,
        person: PersonId,
        by: JustShown<SignedInBy>,
        now: OffsetDateTime,
    ) -> Result<Result<(SessionId, HeaderValue), SignInRefusal>, Problem> {
        let token = RandomToken::new(TokenKind::Session).map_err(Problem::failed)?;
        let hash = *token.hash().as_bytes();
        let started = match &self.visitor.session {
            Some(before) => {
                let before = *before.hash().as_bytes();
                let storage = &app.storage;
                storage
                    .start_session_after(before, person, by, hash, now)
                    .await
            }
            None => app.storage.start_session(person, by, hash, now).await,
        };
        let session = match started.map_err(Problem::stored::<S>)? {
            Ok(session) => session,
            Err(why) => return Ok(Err(why)),
        };
        self.forget_typed_by_others(person);
        Ok(Ok((session, self.cookie_of(&token)?)))
    }

    fn cookie_of(&self, session: &RandomToken) -> Result<HeaderValue, Problem> {
        secret_value(&self.site.cookies.set(TokenKind::Session, session))
    }

    /// Adds something that someone has shown to a session of theirs. None when that is over, or is
    /// somebody else's.
    pub async fn step_up<S: Storage>(
        &self,
        app: &App<S>,
        person: PersonId,
        session: SessionId,
        proven: JustShown<Proven>,
        at: OffsetDateTime,
    ) -> Result<Option<(SessionId, HeaderValue)>, Problem> {
        let token = RandomToken::new(TokenKind::Session).map_err(Problem::failed)?;
        let hash = *token.hash().as_bytes();
        let stepped = app.storage.step_up(person, session, proven, hash, at);
        let stepped = stepped.await.map_err(Problem::stored::<S>)?;
        if stepped.is_some() {
            self.forget_typed_by_others(person);
        }
        let cookie = self.cookie_of(&token)?;
        Ok(stepped.map(|session| (session, cookie)))
    }

    /// Signs someone in who has shown a password or a code by mail, and whatever second step they have.
    /// In a browser where they are signed in already it is added to what they showed there, since two
    /// such things can be enough where one is not. The version of `by` is as it was when that was looked at,
    /// at `at`: whatever was taken away since, both are over. Gives the cookie, or why there is none for
    /// them.
    pub async fn shown<S: Storage>(
        &self,
        app: &App<S>,
        person: PersonId,
        by: JustShown<SignedInBy>,
        second: Option<SecondStep>,
        at: OffsetDateTime,
    ) -> Result<Result<HeaderValue, SignInRefusal>, Problem> {
        let open = self.session(app).await?;
        let open = open.filter(|session| session.person == person);
        let (first, version) = (by.clone().map(Proven::SignIn), by.version);
        let added = match open {
            Some(open) => self.step_up(app, person, open.id, first, at).await?,
            None => None,
        };
        let (session, cookie) = match added {
            Some(added) => added,
            None => match self.begin_session(app, person, by, at).await? {
                Ok(begun) => begun,
                Err(why) => return Ok(Err(why)),
            },
        };
        let Some(second) = second else {
            return Ok(Ok(cookie));
        };
        let second = JustShown::new(Proven::SecondStep(second), version);
        let now = OffsetDateTime::now_utc();
        let whole = self.step_up(app, person, session, second, now).await?;
        // It was ended in this very moment, and no browser has the cookie of the first half.
        let (_, cookie) = whole.ok_or(Problem::SignInAgain)?;
        Ok(Ok(cookie))
    }
}

/// What stands in the address. One that cannot be read leads nowhere.
pub struct Part<T>(pub T);

impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S> for Part<T> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let read = Path::from_request_parts(parts, state).await;
        read.map(|Path(part)| Self(part))
            .map_err(|_| Problem::NotFound)
    }
}

/// A header's value that is not shown when headers are.
pub fn secret_value(value: &str) -> Result<HeaderValue, Problem> {
    let mut value = HeaderValue::from_str(value).map_err(Problem::failed)?;
    value.set_sensitive(true);
    Ok(value)
}

/// Runs before each page: finds the installation and the browser, and stops what another site sent.
pub async fn enter<S: Storage>(
    State(app): State<App<S>>,
    request: Request,
    next: Next,
) -> Response {
    let (mut parts, body) = request.into_parts();
    match prepare(&app, &parts).await {
        Ok((here, new)) => {
            let cookie = here.site.cookies.set(TokenKind::Browser, &here.browser);
            let (visitor, cookies) = (here.visitor.clone(), here.site.cookies);
            parts.extensions.insert(here);
            let request = Request::from_parts(parts, body);
            let mut response = next.run(request).await;
            if visitor.typed_is_over.load(Ordering::Relaxed)
                && let Ok(cookie) = secret_value(&cookies.forget_typed())
            {
                response.headers_mut().append(header::SET_COOKIE, cookie);
            }
            if new && let Ok(cookie) = secret_value(&cookie) {
                response.headers_mut().append(header::SET_COOKIE, cookie);
            }
            response
        }
        Err(problem) => problem.into_response(),
    }
}

/// Also says whether the browser is new here.
async fn prepare<S: Storage>(app: &App<S>, request: &Parts) -> Result<(Here, bool), Problem> {
    let installation = app
        .storage
        .installation()
        .await
        .map_err(Problem::stored::<S>)?;
    let for_setup = request
        .extensions
        .get::<MatchedPath>()
        .is_some_and(|path| path.as_str().starts_with("/setup/"));
    // Until setup is done there is nothing but setup, and after that there is none.
    let takes = installation.as_ref().map(|made| made.takes);
    let (issuer, domain, title) = match installation {
        None if for_setup => {
            let address = &app.address;
            let title = "Hallkeep".to_owned();
            (address.to_string(), address.domain().to_owned(), title)
        }
        Some(made) if !for_setup => {
            let title = made.place().to_owned();
            (made.issuer, made.passkey_domain, title)
        }
        None => return Err(Problem::NotSetUp),
        Some(_) => return Err(Problem::NotFound),
    };
    let all = |name: &'static str| {
        let all = request.headers.get_all(name).into_iter();
        all.map(HeaderValue::as_bytes)
    };
    if !request.method.is_safe() && !sent_by_own_page(&issuer, all("origin"), all("sec-fetch-site"))
    {
        return Err(Problem::FromElsewhere);
    }
    let cookies = Cookies::of(&issuer);
    let sent = || {
        let sent = request.headers.get_all(header::COOKIE).into_iter();
        sent.filter_map(|value| value.to_str().ok())
    };
    let kind = TokenKind::Browser;
    let mut browsers = Vec::from_iter(cookies.read(sent(), kind).map(Arc::new));
    let of_all = browsers.first().cloned();
    let of_requests = cookies.read_each(sent(), kind).into_iter();
    browsers.extend(of_requests.map(|(_, browser)| Arc::new(browser)));
    let known = if request.method.is_safe() {
        // A page about one request belongs to the cookie of that request, when it has one.
        let named = Query::<Asked>::try_from_uri(&request.uri);
        let named = named.ok().and_then(|Query(asked)| asked.request);
        let named = named.and_then(|id| Uuid::try_parse(&id).ok());
        let own = named.and_then(|id| cookies.read_for(sent(), kind, id));
        own.map(Arc::new).or(of_all)
    } else {
        // The form that was sent says which it is: see `Here::of_form`.
        browsers.first().cloned()
    };
    let new = known.is_none();
    let browser = match known {
        Some(browser) => browser,
        None => Arc::new(RandomToken::new(kind).map_err(Problem::failed)?),
    };
    let visitor = Visitor {
        browsers,
        session: cookies.read(sent(), TokenKind::Session),
        typed: cookies.typed(sent()),
        typed_is_over: AtomicBool::new(false),
    };
    let site = Site {
        passkeys: Passkeys::of(&issuer, &domain)?,
        issuer,
        domain,
        title,
        takes: takes.unwrap_or_default(),
        cookies,
    };
    let here = Here {
        site: Arc::new(site),
        browser,
        visitor: Arc::new(visitor),
        from: request.extensions.get().copied(),
    };
    Ok((here, new))
}
