//! What every connection does alike with somebody whom an app sent: who is signed in at this browser, how a
//! request is kept while they sign in, whose it was when something is wrong with it, and what they are asked
//! who have the app through several organizations. `oidc` and `saml-sign-in` say the rest, each in the words of
//! its standard. It depends on `core` and `keys`; what it reads and writes goes through traits in `core`.
//!
//! It lets nobody in. Whoever opens an app asks [`decide_access`] itself.

use std::sync::{Arc, OnceLock};

use axum::extract::Request;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use hallkeep_core::{
    AccessStorage, AppId, Attempt, CameAs, CameFrom, Choice, Decision, MayTry, OfApp,
    OrganizationId, Outage, PendingRequest, PersonId, REQUEST_LASTS, REQUESTS_OF_A_BROWSER,
    RequestId, Session, Sessions, SignIns, Tries, Try, Visitor, Waiting, decide_access,
};
use hallkeep_keys::{Cookies, NoKeys, TokenKind};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use time::{Duration, OffsetDateTime};

/// The installation's issuer, read once: it never changes after setup.
pub type Issuer = Arc<OnceLock<Arc<str>>>;

/// What is asked of the database for a visit, on behalf of one connection.
pub struct Visits<'a, S> {
    pub storage: &'a S,
    pub issuer: &'a Issuer,
}

/// What someone is asked who has an app through several organizations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choosing {
    /// This server's address.
    pub issuer: String,
    /// The app's title.
    pub app: String,
    /// Whose the app is, and how it looks.
    pub of: Option<OfApp>,
    pub choices: Vec<Choose>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choose {
    /// The organization's title.
    pub title: String,
    /// Where choosing it leads: a link, because a page of ours may not send a form that ends at an
    /// app.
    pub address: String,
}

impl Choosing {
    /// `go_on` is where the request goes on, with its id in it.
    pub fn of(
        issuer: String,
        app: String,
        of: Option<OfApp>,
        choices: Vec<Choice>,
        go_on: &str,
    ) -> Self {
        let choices = choices.into_iter().map(|choice| Choose {
            address: format!("{go_on}&through={}", choice.place.organization),
            title: choice.title,
        });
        Self {
            issuer,
            app,
            of,
            choices: choices.collect(),
        }
    }
}

/// Whose request is kept.
pub struct By<'a> {
    pub headers: &'a HeaderMap,
    pub issuer: &'a str,
    pub from: Option<CameFrom>,
    /// Who is signed in, once that is known.
    pub person: Option<PersonId>,
    /// The app that sent them, and whose it is, where that was looked up.
    pub at: Option<(OrganizationId, AppId)>,
}

/// The kept request that the person came back with.
#[derive(Clone, Copy)]
pub struct Return {
    pub request: RequestId,
    /// The hash of the cookie it was found with.
    pub browser: [u8; 32],
    pub through: Option<OrganizationId>,
}

#[derive(Deserialize)]
pub struct GoOn {
    /// Text, so that one that is no id is none.
    pub request: String,
    pub through: Option<String>,
}

/// Why a visit does not go on, on a page that each connection's own pages draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The request was answered, is too old, or was begun in another browser.
    RequestOver,
    /// Too many sign-ins were begun from one place.
    TooManyTries {
        wait: Duration,
    },
    NotSetUp,
    /// Something of ours did not work, or the database is away.
    Failed(Failed),
}

impl From<Failed> for Stop {
    fn from(failed: Failed) -> Self {
        Self::Failed(failed)
    }
}

/// Something of ours did not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub outage: Option<Outage>,
    /// Finds the line in the log that says what it was.
    pub reference: Option<String>,
}

impl Failed {
    pub fn new(error: impl std::fmt::Display) -> Self {
        let reference = hallkeep_keys::new_reference().ok();
        tracing::error!(reference, "a sign-in to an app could not go on: {error}");
        Self {
            outage: None,
            reference,
        }
    }

    /// Without a reference: nothing is wrong yet, or the log says what is each minute.
    pub fn without_keys(why: NoKeys) -> Self {
        tracing::warn!("a sign-in to an app could not go on: {why}");
        Self {
            outage: Some(why.outage()),
            reference: None,
        }
    }

    pub fn stored<S: hallkeep_core::Storage>(error: S::Error) -> Self {
        Self {
            outage: S::outage(&error),
            ..Self::new(error)
        }
    }
}

/// `HEAD` only looks, so it gets no code and nothing is kept for it. Without this it would be answered
/// as `GET` is, with all that comes of that.
pub fn no_head(allowed: &'static str) -> Response {
    let allow = [(header::ALLOW, allowed)];
    (StatusCode::METHOD_NOT_ALLOWED, allow).into_response()
}

pub fn cookies(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    let sent = headers.get_all(header::COOKIE).into_iter();
    sent.filter_map(|value| value.to_str().ok())
}

/// 303, so that a browser does not send a form on (refusal R8). The address can hold a code.
pub fn redirect(to: &str) -> Result<Response, Failed> {
    let mut to = HeaderValue::from_str(to).map_err(Failed::new)?;
    to.set_sensitive(true);
    Ok((StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response())
}

pub fn set_cookie(response: &mut Response, cookie: &str) -> Result<(), Failed> {
    let mut cookie = HeaderValue::from_str(cookie).map_err(Failed::new)?;
    cookie.set_sensitive(true);
    response.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(())
}

/// None of this is kept, but for what says so itself, and no address is told to where someone goes
/// next: ours can hold what an app sent.
pub async fn protect(request: Request, next: Next) -> Response {
    const PROTECTION: [(HeaderName, HeaderValue); 3] = [
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ),
    ];
    let mut response = next.run(request).await;
    for (name, value) in PROTECTION {
        response.headers_mut().entry(name).or_insert(value);
    }
    response
}

impl<S: Tries> Visits<'_, S> {
    /// How long to wait before this try is looked at, if it has to.
    pub async fn has_to_wait(&self, attempt: Attempt<'_>) -> Result<Option<Duration>, Failed> {
        let asked = self.storage.may_try(attempt, OffsetDateTime::now_utc());
        Ok(match asked.await.map_err(Failed::stored::<S>)? {
            MayTry::Now => None,
            MayTry::After(wait) => Some(wait),
        })
    }
}

impl<S: SignIns + Waiting + Sessions + AccessStorage + Tries> Visits<'_, S> {
    /// The stored one, whatever the request says it was sent to (refusal R14). None before setup.
    pub async fn issuer(&self) -> Result<Option<Arc<str>>, Failed> {
        if let Some(issuer) = self.issuer.get() {
            return Ok(Some(issuer.clone()));
        }
        let installation = self.storage.installation().await;
        let Some(made) = installation.map_err(Failed::stored::<S>)? else {
            return Ok(None);
        };
        Ok(Some(self.issuer.get_or_init(|| made.issuer.into()).clone()))
    }

    /// Whose request it was that turned out wrong before it was looked at who came: whoever is signed in
    /// at this browser. It is asked only then, so it costs no other sign-in anything. That it was their
    /// browser does not say that the app sent them: any page can have a link to here.
    pub async fn who_asks(
        &self,
        headers: &HeaderMap,
        app: AppId,
        owner: OrganizationId,
        through: Option<OrganizationId>,
    ) -> Option<CameAs> {
        let now = OffsetDateTime::now_utc();
        // What cannot be read now is told all the same, and only not whose it was.
        let issuer = self.issuer().await.ok()??;
        let session = self.session(headers, &issuer, now).await.ok()??;
        self.came_as(&session, app, owner, through, now).await
    }

    /// Which organization may be told that someone sent a wrong request: the one that they chose, or the
    /// one that they would come through. That is asked of the decision. Where there are several, it is
    /// the app's own, and otherwise nobody can say which. The app's own is not told of someone who could
    /// come through another one alone.
    pub async fn came_as(
        &self,
        session: &Session,
        app: AppId,
        owner: OrganizationId,
        through: Option<OrganizationId>,
        now: OffsetDateTime,
    ) -> Option<CameAs> {
        let person = session.person;
        let decided = decide_access(self.storage, person, app, through, session.id, now);
        let decided = decided.await.map_err(Failed::stored::<S>).ok()?;
        let places: Vec<_> = match &decided {
            Decision::Granted(granted) => vec![granted.place()],
            Decision::Choose(choices) => choices.iter().map(|choice| choice.place).collect(),
            Decision::Refused(refused) => refused.places.clone(),
        };
        let places: Vec<_> = places.iter().map(|place| place.organization).collect();
        let through = match places[..] {
            [only] => only,
            _ if places.contains(&owner) => owner,
            _ => return None,
        };
        Some(CameAs { person, through })
    }

    /// The kept request that is named, if it is this browser's and goes on at `at`.
    pub async fn kept<T: DeserializeOwned>(
        &self,
        headers: &HeaderMap,
        asked: &GoOn,
        at: &str,
    ) -> Result<(T, Return), Stop> {
        let issuer = self.issuer().await?.ok_or(Stop::NotSetUp)?;
        let over = Stop::RequestOver;
        let request: RequestId = asked.request.parse().map_err(|_| over.clone())?;
        let kind = TokenKind::Browser;
        let ours = Cookies::of(&issuer);
        let browser = ours
            .read_for(cookies(headers), kind, request.as_uuid())
            .or_else(|| ours.read(cookies(headers), kind));
        let browser = *browser.ok_or(over.clone())?.hash().as_bytes();
        let now = OffsetDateTime::now_utc();
        let found = self.storage.request(request, browser, now).await;
        let found = found.map_err(Failed::stored::<S>)?;
        // One of another page of ours is not for here.
        let found = found.filter(|found| found.continue_at == at);
        let kept = serde_json::from_str(&found.ok_or(over)?.data).map_err(Failed::new)?;
        let returned = Return {
            request,
            browser,
            // One that is no id is of no organization, and so not a choice.
            through: asked.through.as_deref().and_then(|id| id.parse().ok()),
        };
        Ok((kept, returned))
    }

    /// Who is signed in at this browser.
    pub async fn session(
        &self,
        headers: &HeaderMap,
        issuer: &str,
        now: OffsetDateTime,
    ) -> Result<Option<Session>, Failed> {
        let cookie = Cookies::of(issuer).read(cookies(headers), TokenKind::Session);
        let Some(cookie) = cookie else {
            return Ok(None);
        };
        let found = self.storage.session(*cookie.hash().as_bytes(), now).await;
        found.map_err(Failed::stored::<S>)
    }

    /// Counts a sign-in that begins, with all others from there.
    pub async fn may_begin(&self, by: &By<'_>) -> Result<(), Stop> {
        self.may(Try::SignInBegun, by).await
    }

    /// Counts a question of an app that wants no page shown, about nobody who is signed in. Nothing is kept for it,
    /// and it takes nothing from those who begin to sign in there.
    pub async fn may_ask_quietly(&self, by: &By<'_>) -> Result<(), Stop> {
        self.may(Try::AskedQuietly, by).await
    }

    async fn may(&self, what: Try, by: &By<'_>) -> Result<(), Stop> {
        let session = Cookies::of(by.issuer).read(cookies(by.headers), TokenKind::Session);
        let attempt = Attempt {
            what,
            about: None,
            from: by.from,
            at: by.at,
            session: session.map(|cookie| *cookie.hash().as_bytes()),
        };
        match self.has_to_wait(attempt).await? {
            Some(wait) => Err(Stop::TooManyTries { wait }),
            None => Ok(()),
        }
    }

    /// Keeps a request for this browser alone, and sends the person to the page that `to` makes of
    /// its id.
    pub async fn keep_and_send(
        &self,
        by: &By<'_>,
        request: &PendingRequest,
        to: impl Fn(RequestId) -> String,
    ) -> Result<Response, Stop> {
        self.may_begin(by).await?;
        let ours = Cookies::of(by.issuer);
        let kept_for = ours.keep_for(cookies(by.headers));
        let kept_for = kept_for.map_err(Failed::new)?;
        let visitor = Visitor {
            browser: kept_for.browser(),
            also: &kept_for.also(),
            from: by.from,
            person: by.person,
        };
        let now = OffsetDateTime::now_utc();
        let kept = self.storage.keep_request(visitor, request, now).await;
        let request = kept.map_err(Failed::stored::<S>)?;
        let mut response = redirect(&to(request))?;
        for cookie in kept_for.set(request.as_uuid(), REQUEST_LASTS, REQUESTS_OF_A_BROWSER) {
            set_cookie(&mut response, &cookie)?;
        }
        Ok(response)
    }
    /// The reference to tell. What is wrong was found out before it is written down, so it is said also
    /// when the database went away in between. The reference then finds the line in the program's own
    /// log.
    pub fn noted(&self, noted: Result<(), S::Error>, reference: String) -> String {
        match noted {
            Ok(()) => reference,
            Err(error) => Failed::stored::<S>(error).reference.unwrap_or(reference),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use hallkeep_core::Storage;

    use super::*;

    const WAIT: Duration = Duration::seconds(90);

    /// Lets nothing through.
    struct Full;

    impl Storage for Full {
        type Error = io::Error;

        fn outage(_: &io::Error) -> Option<Outage> {
            Some(Outage::Away)
        }
    }

    impl Tries for Full {
        async fn may_try(&self, _: Attempt<'_>, _: OffsetDateTime) -> io::Result<MayTry> {
            Ok(MayTry::After(WAIT))
        }

        async fn may_try_all(
            &self,
            _: &[Attempt<'_>],
            _: OffsetDateTime,
        ) -> io::Result<Result<(), (usize, Duration)>> {
            Ok(Err((0, WAIT)))
        }

        async fn it_worked(&self, _: Attempt<'_>) {}
    }

    #[tokio::test]
    async fn a_try_waits_as_long_as_the_store_says() {
        let visits = Visits {
            storage: &Full,
            issuer: &Issuer::default(),
        };
        let attempt = Attempt {
            what: Try::AppSecret,
            about: None,
            from: None,
            at: None,
            session: None,
        };
        assert_eq!(visits.has_to_wait(attempt).await, Ok(Some(WAIT)));
    }
}
