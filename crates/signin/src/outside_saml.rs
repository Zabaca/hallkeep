//! An organization's own server that speaks SAML, tried (ticket 45, part e; refusal R68). What a try is stands in
//! `outside`.
//!
//! The answer is posted by a page of the other server's, for which a browser shows no cookie. **So whoever posts one
//! is nobody:** they get no cookie, end nothing that waits, and nothing is read for them while nobody waits. An
//! answer that holds is kept, and the browser goes on to an address of its own, where its cookie comes along.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use askama::Template;
use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{DefaultBodyLimit, FromRequest, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use hallkeep_core::{
    Acting, Attempt, BegunTry, CameFrom, OrganizationId, OutsideLoginId, OutsideLoginSettings,
    OutsideLoginToTry, Permission, PersonId, SamlAnswer, SamlCounts, TheirSaml, Try, host_in,
    outside_saml_answers_at, outside_saml_id, outside_tried_at, shown_fingerprint,
};
use hallkeep_keys::{RandomToken, Sealed, TokenKind, outside_begun_place, text_print};
use hallkeep_outside::{Fault as Theirs, WHOEVER_RUNS_IT, found_at, they_learn, who_could_come};
use hallkeep_saml::Certificate;
use hallkeep_saml::outside::{Begun, Fault, LONGEST_POSTED, Login, Returned, Said, SetUp, Whose};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use url::form_urlencoded;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::approvals::stored_or_missing;
use crate::hashing::network;
use crate::outside::{
    BUSY, BySaml, Came, NOT_TO_TRY, TriedPage, Trouble, leading_nowhere, not_gone, what_is_next,
    who_here,
};
use crate::pages::{Frame, GoingOnPage, show};
use crate::problem::Problem;
use crate::site::{Here, Part};
use crate::{App, Storage, coming};

/// Bytes of a form with an answer in it: what a form makes of `+`, `/` and the ends of lines comes on top.
const LONGEST_FORM: usize = LONGEST_POSTED + 64 * 1024;

/// How many answers are read at once, and how many of them for one network. An honest one takes less than a
/// thousandth of a second, and the worst some megabytes.
const AT_ONCE: usize = 2;
const AT_ONCE_FOR_ONE: usize = 1;
/// How long somebody waits for their turn.
const WAITS: Duration = Duration::from_secs(3);
/// How many logins are kept ready to read with. One more takes the place of another.
const MOST_READY: usize = 100;

/// Beside [`outside::routes`](crate::outside::routes), behind [`site::enter`](crate::site::enter).
pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route("/outside/answer/{value}", get(back::<S>))
        .route("/outside/saml/{login}/no", get(no::<S>))
}

/// **In front of `site::enter`,** which refuses what another site sends, and gives a browser that shows no cookie a
/// new one. That would take the place of the one that the try waits for.
pub fn route_for_strangers<S: Storage>() -> Router<App<S>> {
    Router::new().route(
        "/outside/saml/{login}/answer",
        post(answer::<S>)
            .fallback(async || Problem::Method)
            .layer(DefaultBodyLimit::max(LONGEST_FORM)),
    )
}

/// What answers are read with, as this copy has it.
#[derive(Default)]
pub struct Reads {
    ready: Mutex<HashMap<OutsideLoginId, (i64, Arc<Login>)>>,
    turns: Turns,
}

impl Reads {
    /// The login as it is set up in this version of it. To make it takes longer than to read an answer.
    fn login(&self, origin: &str, of: &OutsideLoginSettings) -> Result<Arc<Login>, Fault> {
        let ready = || self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((version, login)) = ready().get(&of.id)
            && *version == of.version
        {
            return Ok(login.clone());
        }
        let login = Arc::new(made(origin, of)?);
        let mut ready = ready();
        if ready.len() >= MOST_READY && !ready.contains_key(&of.id) {
            let one = ready.keys().next().copied();
            one.and_then(|one| ready.remove(&one));
        }
        ready.insert(of.id, (of.version, login.clone()));
        Ok(login)
    }

    /// Reads on a thread of its own, when it is its turn. The turn ends with the reading, also when nobody waits for
    /// it any more.
    async fn read(
        self: &Arc<Self>,
        from: Option<CameFrom>,
        origin: &str,
        of: OutsideLoginSettings,
        posted: Arc<Zeroizing<String>>,
        now: OffsetDateTime,
    ) -> Result<Result<Returned, Fault>, Problem> {
        let turn = self.turns.wait(network(from)).await;
        let turn = turn.ok_or_else(|| Problem::from(&BUSY))?;
        let (reads, origin) = (self.clone(), origin.to_owned());
        let read = tokio::task::spawn_blocking(move || {
            let _turn = turn;
            let login = reads.login(&origin, &of)?;
            Returned::read(&posted, &login, now)
        });
        read.await.map_err(Problem::failed)
    }
}

/// Whose turn it is to have an answer read, where one network alone cannot have them all.
struct Turns {
    all: Arc<Semaphore>,
    /// Those of each network that somebody has or waits for now.
    of_one: Mutex<HashMap<Option<IpAddr>, Arc<Semaphore>>>,
}

impl Default for Turns {
    fn default() -> Self {
        Self {
            all: Arc::new(Semaphore::new(AT_ONCE)),
            of_one: Mutex::default(),
        }
    }
}

impl Turns {
    /// None when it did not come in time. Whoever waits for one of their own takes none of all others'.
    async fn wait(&self, of: Option<IpAddr>) -> Option<[OwnedSemaphorePermit; 2]> {
        let own = {
            let mut of_one = self.of_one.lock().unwrap_or_else(PoisonError::into_inner);
            of_one.retain(|_, turns| Arc::strong_count(turns) > 1);
            let new = || Arc::new(Semaphore::new(AT_ONCE_FOR_ONE));
            of_one.entry(of).or_insert_with(new).clone()
        };
        let both = async {
            let own = own.acquire_owned().await.ok()?;
            Some([own, self.all.clone().acquire_owned().await.ok()?])
        };
        timeout(WAITS, both).await.ok().flatten()
    }
}

/// What stands in for what is not there is refused by the crate, with the words for it.
fn made(origin: &str, of: &OutsideLoginSettings) -> Result<Login, Fault> {
    let server = of.kind.saml().ok_or(Fault::Library)?;
    let certificates = server.certificates.iter();
    let certificates = certificates.map(|one| Certificate::from_der(&one.der));
    Login::new(SetUp {
        id: of.id,
        them: server.issuer.as_deref().unwrap_or_default(),
        sign_in: server.sign_in.as_deref().unwrap_or_default(),
        certificates: certificates
            .collect::<Result<_, _>>()
            .map_err(|_| Fault::NoCertificate)?,
        us: &outside_saml_id(origin, of.id),
        back_to: &outside_saml_answers_at(origin, of.id),
        address_in: server.address_in.as_deref(),
        name_in: server.name_in.as_deref(),
    })
}

/// What an admin has still to say before anybody can go there.
fn missing(server: &TheirSaml) -> Vec<&'static str> {
    let there = [
        (server.issuer.is_some(), "what it calls itself"),
        (server.sign_in.is_some(), "where people sign in"),
        (!server.certificates.is_empty(), "its certificate"),
    ];
    let missing = there.into_iter().filter(|(is_there, _)| !is_there);
    missing.map(|(_, what)| what).collect()
}

fn trouble(fault: Fault) -> Trouble {
    let whose = match fault.whose() {
        Whose::Admin => hallkeep_outside::Whose::Admin,
        Whose::Theirs => hallkeep_outside::Whose::Theirs,
        Whose::Person => hallkeep_outside::Whose::Person,
        Whose::Ours => hallkeep_outside::Whose::Ours,
    };
    Trouble::said(whose, fault.to_string())
}

/// The page from which it is tried.
#[derive(Template)]
#[template(path = "outside_saml_try.html")]
struct TryPage {
    frame: Frame,
    /// The address of the page itself.
    here: String,
    title: String,
    our_id: String,
    answers_at: String,
    found_at: &'static str,
    missing: Vec<&'static str>,
    trouble: Option<Trouble>,
    them: Option<String>,
    /// The host by itself, since that is what says where it leads.
    sign_in: Option<(String, String)>,
    they_learn: String,
    who_could_come: String,
    whoever_runs_it: &'static str,
}

pub fn page<S: Storage>(
    app: &App<S>,
    here: &Here,
    organization: OrganizationId,
    login: OutsideLoginSettings,
) -> Result<Response, Problem> {
    let origin = &here.site.issuer;
    let server = login.kind.saml().ok_or(Problem::NotFound)?;
    let sign_in = server.sign_in.as_deref();
    show(&TryPage {
        frame: Frame::of(here),
        here: outside_tried_at(origin, organization, login.id),
        our_id: outside_saml_id(origin, login.id),
        answers_at: outside_saml_answers_at(origin, login.id),
        found_at: found_at(&login.kind),
        missing: missing(server),
        trouble: app.saml.login(origin, &login).err().map(trouble),
        them: server.issuer.clone(),
        sign_in: sign_in.map(|at| (host_in(at).to_owned(), at.to_owned())),
        they_learn: they_learn(&login.kind),
        who_could_come: who_could_come(&login.kind, None),
        whoever_runs_it: WHOEVER_RUNS_IT,
        title: login.title,
    })
}

/// What is kept of a try until its answer is there.
#[derive(Serialize, Deserialize)]
struct Kept {
    begun: Begun,
    /// The hash of the cookie of the browser that set off.
    browser: [u8; 32],
}

/// An answer that held when it was posted.
#[derive(Serialize, Deserialize)]
struct Posted {
    answer: Zeroizing<String>,
    /// When that was, in seconds: it is held against the clock as of then.
    at: i64,
}

impl<S: Storage> App<S> {
    fn sealed(
        &self,
        login: OutsideLoginId,
        row: Uuid,
        what: &impl Serialize,
    ) -> Result<Vec<u8>, Problem> {
        let text = serde_json::to_vec(what).map(Zeroizing::new);
        let text = text.map_err(Problem::failed)?;
        let sealed = self.ring.seal(&outside_begun_place(login, row), &text);
        Ok(sealed.map_err(Problem::failed)?.as_bytes().to_vec())
    }

    fn opened<T: DeserializeOwned>(
        &self,
        login: OutsideLoginId,
        row: Uuid,
        sealed: Vec<u8>,
    ) -> Result<T, Problem> {
        let place = outside_begun_place(login, row);
        let opened = self.ring.open(&place, &Sealed::from_bytes(sealed));
        let opened = opened.map_err(Problem::failed)?;
        serde_json::from_slice(opened.expose()).map_err(Problem::failed)
    }
}

pub async fn go<S: Storage>(
    app: &App<S>,
    here: &Here,
    by: &Acting,
    person: PersonId,
    login: OutsideLoginSettings,
) -> Result<Response, Problem> {
    let origin = &here.site.issuer;
    let now = OffsetDateTime::now_utc();
    let ready = app.saml.login(origin, &login);
    let (begun, to) = match ready.and_then(|ready| ready.begin(now, false)) {
        Ok(begun) => begun,
        Err(fault) => {
            let again = outside_tried_at(origin, by.organization(), login.id);
            return not_gone(here, &login.title, again, trouble(fault));
        }
    };
    let row = Uuid::now_v7();
    let state = text_print(begun.request());
    let kept = Kept {
        begun,
        browser: here.browser(),
    };
    let kept = BegunTry {
        id: row,
        state,
        organization: by.organization(),
        login: login.id,
        version: login.version,
        person,
        sealed: app.sealed(login.id, row, &kept)?,
    };
    let kept = app.storage.begin_saml_try(&kept, now).await;
    kept.map_err(stored_or_missing::<S>)?;
    show(&GoingOnPage {
        frame: Frame::of(here),
        app: login.title,
        to,
    })
}

/// Takes what the other server's page posts. What is cheap comes first, since anybody can post here.
async fn answer<S: Storage>(
    State(app): State<App<S>>,
    Part(login): Part<String>,
    request: Request,
) -> Result<Response, Problem> {
    let from = request.extensions().get::<CameFrom>().copied();
    let attempt = Attempt {
        what: Try::SignInBegun,
        about: None,
        from,
        at: None,
        session: None,
    };
    app.may_try(attempt).await?;
    let login: OutsideLoginId = login.parse().map_err(|_| Problem::NotFound)?;
    let installation = app.storage.installation().await;
    let installation = installation.map_err(Problem::stored::<S>)?;
    let origin = installation.ok_or(Problem::NotSetUp)?.issuer;
    let on_to = |path: String| Redirect::to(&format!("{origin}{path}")).into_response();
    let refused = |why: &str| on_to(format!("/outside/saml/{login}/no?why={why}"));
    // To the second, as it is kept.
    let now = OffsetDateTime::now_utc().replace_nanosecond(0);
    let now = now.map_err(Problem::failed)?;
    let waits = app.storage.saml_waits(login, now).await;
    let Some(waits) = waits.map_err(Problem::stored::<S>)? else {
        return Ok(refused(OVER));
    };
    let form = Bytes::from_request(request, &app).await;
    let form = form.map_err(|why| match why.into_response().status() {
        StatusCode::PAYLOAD_TOO_LARGE => Problem::TooLong,
        _ => Problem::Unreadable,
    })?;
    let posted = Arc::new(posted(&form).ok_or(Problem::Unreadable)?);
    let read = app
        .saml
        .read(from, &origin, waits.login, posted.clone(), now);
    let returned = match read.await? {
        Ok(returned) => returned,
        Err(fault) => {
            if fault.whose() == Whose::Ours {
                tracing::error!(%login, "an answer by SAML could not be read: {fault}");
            }
            return Ok(refused(&fault.name()));
        }
    };
    let row = Uuid::now_v7();
    let value = RandomToken::new(TokenKind::Code).map_err(Problem::failed)?;
    let kept = Posted {
        answer: Zeroizing::new(posted.to_string()),
        at: now.unix_timestamp(),
    };
    let kept = SamlAnswer {
        id: row,
        value: *value.hash().as_bytes(),
        login,
        request: text_print(returned.asked()),
        sealed: app.sealed(login, row, &kept)?,
    };
    let kept = app.storage.keep_saml_answer(&kept, now).await;
    Ok(match kept.map_err(Problem::stored::<S>)? {
        true => on_to(format!("/outside/answer/{}", value.expose())),
        false => refused(&Fault::AnotherRequest.name()),
    })
}

/// The one answer in a form. Of two, each program could take another.
fn posted(form: &[u8]) -> Option<Zeroizing<String>> {
    let fields = form_urlencoded::parse(form);
    let mut answers = fields.filter(|(name, _)| name == "SAMLResponse");
    let (_, answer) = answers.next()?;
    let answer = Zeroizing::new(answer.into_owned());
    answers.next().is_none().then_some(answer)
}

/// What the address says of somebody for whom nobody waits. It is no name of a fault, so nothing more is told.
const OVER: &str = "over";

async fn back<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(value): Part<String>,
) -> Response {
    leading_nowhere(came_back(&app, &here, &value).await)
}

async fn came_back<S: Storage>(
    app: &App<S>,
    here: &Here,
    value: &str,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    // Until it is known whose it is, nothing is said of any login, and nothing is ended.
    let over = |fault| coming::over(here, fault);
    let Ok(value) = RandomToken::presented(TokenKind::Code, value) else {
        return over(Theirs::Over);
    };
    let value = *value.hash().as_bytes();
    let now = OffsetDateTime::now_utc();
    let returned = app.storage.saml_answer(value, now).await;
    let Some(returned) = returned.map_err(Problem::stored::<S>)? else {
        return over(Theirs::Over);
    };
    let (login, organization) = (returned.begun.login, returned.begun.organization);
    let kept: Kept = app.opened(login, returned.begun.id, returned.begun.sealed)?;
    if here.as_browser(kept.browser).is_none() {
        return over(Theirs::AnotherBrowser);
    }
    let Some(session) = here.session(app).await? else {
        return over(Theirs::Over);
    };
    if session.person != returned.begun.person {
        return over(Theirs::AnotherBrowser);
    }
    let by = app.inside(&session, organization).await?;
    let by = by.ok_or_else(|| Problem::from(&NOT_TO_TRY))?;
    let OutsideLoginToTry { settings, .. } = app.to_try(&by, &login.to_string()).await?;
    let origin = &here.site.issuer;
    let again = outside_tried_at(origin, organization, login);
    let failed = |trouble: Trouble| {
        let why = &trouble.detail;
        tracing::info!(%login, "an outside login was tried, and nothing came of it: {why}");
        not_gone(here, &settings.title, again.clone(), trouble)
    };
    let is_over = || Trouble::said(Theirs::Over.whose(), Theirs::Over.to_string());
    if settings.version != returned.begun.version {
        return failed(is_over());
    }
    let posted: Posted = app.opened(login, returned.id, returned.sealed)?;
    let at = OffsetDateTime::from_unix_timestamp(posted.at).map_err(Problem::failed)?;
    let answer = Arc::new(posted.answer);
    let read = app
        .saml
        .read(here.from, origin, settings.clone(), answer, at);
    let said = match read.await?.and_then(|returned| returned.of(&kept.begun)) {
        Ok(said) => said,
        Err(fault) => return failed(trouble(fault)),
    };
    let counts = SamlCounts {
        assertion: text_print(said.assertion()),
        until: said.remember_until(),
        certificate: said.certificate().fingerprint(),
    };
    let taken = app.storage.take_saml_answer(value, &counts, now).await;
    if !taken.map_err(Problem::stored::<S>)? {
        return failed(is_over());
    }
    let tried = app
        .storage
        .outside_login_tried(&by, login, settings.version, now)
        .await;
    if !tried.map_err(stored_or_missing::<S>)? {
        return failed(is_over());
    }
    show(&TriedPage {
        frame: Frame::of(here),
        came: Some(came(&said, &settings)),
        title: settings.title,
        again: Some(again),
        trouble: None,
    })
}

fn came(said: &Said, login: &OutsideLoginSettings) -> Came {
    let claims = said.claims();
    let signed = said.certificate().fingerprint();
    let never = login.kind.saml().into_iter();
    let never = never.flat_map(|server| &server.certificates);
    let never = never.filter(|one| one.fingerprint != signed && one.last_signed_at.is_none());
    Came {
        name: claims.name.as_ref().map(|name| name.as_they_say().clone()),
        addresses: claims
            .address
            .iter()
            .map(|one| (one.as_they_say().clone(), None))
            .collect(),
        subject: said.who().name().to_owned(),
        by_saml: Some(BySaml {
            kind: said.format().map(|kind| kind.as_they_say().clone()),
            is_address: said.is_known_by_address(),
            signed: shown_fingerprint(&signed),
            never: never
                .map(|one| shown_fingerprint(&one.fingerprint))
                .collect(),
        }),
        here: who_here(login.lets_in),
        next: what_is_next(login),
        who_could_come: who_could_come(&login.kind, None),
    }
}

#[derive(Deserialize)]
struct Why {
    why: Option<String>,
}

/// Why nothing came of an answer. **The address can be anybody's,** so it says one of our own names or nothing, and
/// what that means is told to an admin alone, while something waits at the login.
async fn no<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(login): Part<String>,
    query: Result<Query<Why>, QueryRejection>,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let fault = query
        .ok()
        .and_then(|Query(Why { why })| Fault::named(&why?));
    if let (Some(fault), Ok(login)) = (fault, login.parse())
        && let Some((organization, title)) = tried_by(&app, &here, login).await?
    {
        let again = outside_tried_at(&here.site.issuer, organization, login);
        return not_gone(&here, &title, again, trouble(fault));
    }
    coming::over(&here, Theirs::Over)
}

/// Whose the login is and what it is called, for somebody who may try it, while anybody does.
async fn tried_by<S: Storage>(
    app: &App<S>,
    here: &Here,
    login: OutsideLoginId,
) -> Result<Option<(OrganizationId, String)>, Problem> {
    let Some(session) = here.session(app).await? else {
        return Ok(None);
    };
    let waits = app.storage.saml_waits(login, OffsetDateTime::now_utc());
    let Some(waits) = waits.await.map_err(Problem::stored::<S>)? else {
        return Ok(None);
    };
    let by = app.inside(&session, waits.organization).await?;
    let may = by.is_some_and(|by| by.may(Permission::ChangeOrganization));
    Ok(may.then_some((waits.organization, waits.login.title)))
}

#[cfg(test)]
mod tests {
    use hallkeep_core::OutsideKind;

    use super::*;

    const ORIGIN: &str = "https://login.example.com";

    fn login() -> OutsideLoginSettings {
        let kind = OutsideKind::Saml(TheirSaml::default());
        OutsideLoginSettings::new(OutsideLoginId::new(), kind, OffsetDateTime::now_utc())
    }

    fn from(address: &str) -> Option<CameFrom> {
        Some(CameFrom(address.parse().unwrap()))
    }

    async fn reads(reads: &Arc<Reads>, from: Option<CameFrom>) -> Result<Fault, Problem> {
        let nothing = Arc::new(Zeroizing::new(String::new()));
        let read = reads.read(from, ORIGIN, login(), nothing, OffsetDateTime::now_utc());
        Ok(read.await?.unwrap_err())
    }

    /// Refusal R68: two are read at once, and one network never has both turns. Whoever waits too long is told so.
    #[tokio::test(start_paused = true)]
    async fn one_network_leaves_a_turn_to_others() {
        let all = Arc::new(Reads::default());
        let own = all.turns.wait(network(from("2001:db8::1"))).await.unwrap();
        for same in ["2001:db8::1", "2001:db8::ffff:0:0:1"] {
            let told = reads(&all, from(same)).await;
            assert_eq!(told.unwrap_err(), Problem::from(&BUSY), "{same}");
        }
        for other in [from("2001:db8:0:1::1"), from("192.0.2.1"), None] {
            assert_eq!(reads(&all, other).await.unwrap(), Fault::UnfitIssuer);
        }
        let another = all.turns.wait(network(from("192.0.2.1"))).await.unwrap();
        // The same address, as a socket of IPv6 has it.
        assert_eq!(
            network(from("::ffff:192.0.2.1")),
            network(from("192.0.2.1"))
        );
        let third = reads(&all, from("192.0.2.2")).await;
        assert_eq!(third.unwrap_err(), Problem::from(&BUSY));
        drop((own, another));
        reads(&all, from("192.0.2.2")).await.unwrap();
    }
}
