//! An organization's own server that speaks SAML, for a try and for a sign-in (ticket 45, part e; refusal R68). What a
//! try is stands in `outside`, and what becomes of somebody who came in `coming`.
//!
//! The answer is posted by a page of the other server's, for which a browser shows no cookie. **So whoever posts one
//! is nobody:** they get no cookie, end nothing that waits, and nothing is read for them while nobody waits. An
//! answer that holds is kept, and the browser goes on to an address of its own, where its cookie comes along.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use askama::Template;
use axum::body::Bytes;
use axum::extract::rejection::QueryRejection;
use axum::extract::{DefaultBodyLimit, FromRequest, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Router};
use hallkeep_core::{
    Acting, Attempt, BegunOutside, BegunSignIn, BegunTry, CameFrom, OrganizationId, OutsideAccount,
    OutsideLoginId, OutsideLoginSettings, OutsideLoginToTry, OutsideWay, Permission, PersonId,
    SamlAnswer, SamlCounts, TheirSaml, Try, host_in, outside_saml_answers_at, outside_saml_id,
    outside_tried_at, shown_fingerprint,
};
use hallkeep_keys::{RandomToken, TokenKind, text_print};
use hallkeep_outside::{
    Fault as Theirs, WHOEVER_RUNS_IT, Whose as WhoseThere, found_at, they_learn, who_could_come,
};
use hallkeep_saml::Certificate;
use hallkeep_saml::outside::{Begun, Fault, LONGEST_POSTED, Login, Returned, Said, SetUp, Whose};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use url::form_urlencoded;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::approvals::stored_or_missing;
use crate::coming::Going;
use crate::outside::{
    BUSY, BySaml, Came, NOT_TO_TRY, TriedPage, Trouble, Turns, leading_nowhere, not_gone, who_here,
};
use crate::pages::{Frame, GoingOnPage, show, show_as};
use crate::problem::Problem;
use crate::site::{Here, Part};
use crate::{App, Storage, coming};

/// Bytes of a form with an answer in it: what a form makes of `+`, `/` and the ends of lines comes on top.
const LONGEST_FORM: usize = LONGEST_POSTED + 64 * 1024;

/// How many answers are read at once, and how many of them for one network. An honest one takes less than a
/// thousandth of a second, and the worst some megabytes.
const AT_ONCE: usize = 2;
const AT_ONCE_FOR_ONE: usize = 1;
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
pub struct Reads {
    ready: Mutex<HashMap<OutsideLoginId, (i64, Arc<Login>)>>,
    turns: Turns<Option<IpAddr>>,
}

impl Default for Reads {
    fn default() -> Self {
        Self {
            ready: Mutex::default(),
            turns: Turns::new(AT_ONCE, AT_ONCE_FOR_ONE),
        }
    }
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

/// Where somebody comes from. Whoever has one network of IPv6 has all addresses in it.
fn network(from: Option<CameFrom>) -> Option<IpAddr> {
    from.map(|CameFrom(address)| match address.to_canonical() {
        IpAddr::V4(address) => address.into(),
        IpAddr::V6(address) => IpAddr::V6((address.to_bits() >> 64 << 64).into()),
    })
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

/// In the words of the other crate, which the pages go by.
pub fn whose(fault: Fault) -> WhoseThere {
    match fault.whose() {
        Whose::Admin => WhoseThere::Admin,
        Whose::Theirs => WhoseThere::Theirs,
        Whose::Person => WhoseThere::Person,
        Whose::Ours => WhoseThere::Ours,
    }
}

fn trouble(fault: Fault) -> Trouble {
    Trouble::said(whose(fault), fault.to_string())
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

/// The same of a sign-in.
#[derive(Serialize, Deserialize)]
struct Left {
    begun: Begun,
    going: Going,
}

/// An answer that held when it was posted.
#[derive(Serialize, Deserialize)]
struct Posted {
    answer: Zeroizing<String>,
    /// When that was, in seconds: it is held against the clock as of then.
    at: i64,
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
        sealed: app.seal(login.id, row, &kept)?,
    };
    let kept = app.storage.begin_saml_try(&kept, now).await;
    kept.map_err(stored_or_missing::<S>)?;
    show(&GoingOnPage {
        frame: Frame::of(here),
        app: login.title,
        to,
    })
}

/// Sends somebody off who comes to sign in. With `another` they are asked there who they are, whoever is signed in.
pub async fn leaves<S: Storage>(
    app: &App<S>,
    here: &Here,
    way: &OutsideWay,
    going: Going,
    another: bool,
) -> Result<Response, Problem> {
    let now = OffsetDateTime::now_utc();
    let ready = app.saml.login(&here.site.issuer, &way.login.settings);
    let (begun, to) = match ready.and_then(|ready| ready.begin(now, another)) {
        Ok(begun) => begun,
        Err(fault) => return coming::not_in(app, here, way, Some(&going), fault.into()).await,
    };
    let (id, login) = (Uuid::now_v7(), way.proves());
    let kept = BegunSignIn {
        id,
        state: text_print(begun.request()),
        login,
        sealed: app.seal(login.id, id, &Left { begun, going })?,
    };
    let kept = app.storage.begin_saml_sign_in(&kept, here.from, now).await;
    kept.map_err(Problem::stored::<S>)?;
    Ok(Redirect::to(&to).into_response())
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
        sealed: app.seal(login, row, &kept)?,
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
    let posted = Answer {
        row: returned.id,
        sealed: returned.sealed,
        value,
    };
    match returned.begun {
        BegunOutside::Try(begun) => tries(app, here, begun, posted, now).await,
        BegunOutside::SignIn(begun) => signs_in(app, here, begun, posted, now).await,
    }
}

/// An answer that is kept.
struct Answer {
    row: Uuid,
    sealed: Vec<u8>,
    value: [u8; 32],
}

impl Answer {
    /// Reads it once more, as of when it was posted, with the certificates of now.
    async fn read<S: Storage>(
        &mut self,
        app: &App<S>,
        here: &Here,
        login: &OutsideLoginSettings,
        begun: &Begun,
    ) -> Result<Result<Said, Fault>, Problem> {
        let posted: Posted = app.unseal(login.id, self.row, std::mem::take(&mut self.sealed))?;
        let at = OffsetDateTime::from_unix_timestamp(posted.at).map_err(Problem::failed)?;
        let (answer, origin) = (Arc::new(posted.answer), &here.site.issuer);
        let read = app.saml.read(here.from, origin, login.clone(), answer, at);
        Ok(read.await?.and_then(|returned| returned.of(begun)))
    }

    /// Whether it counts, which it does once.
    async fn counts<S: Storage>(
        &self,
        app: &App<S>,
        said: &Said,
        now: OffsetDateTime,
    ) -> Result<bool, Problem> {
        let counts = SamlCounts {
            assertion: text_print(said.assertion()),
            until: said.remember_until(),
            certificate: said.certificate().fingerprint(),
        };
        let taken = app.storage.take_saml_answer(self.value, &counts, now).await;
        taken.map_err(Problem::stored::<S>)
    }
}

async fn signs_in<S: Storage>(
    app: &App<S>,
    here: &Here,
    begun: BegunSignIn,
    mut posted: Answer,
    now: OffsetDateTime,
) -> Result<Response, Problem> {
    let login = begun.login;
    let Some(way) = app.way_as_it_was(login).await? else {
        return coming::over(here, Theirs::Over);
    };
    let left: Left = app.unseal(login.id, begun.id, begun.sealed)?;
    let going = left.going;
    let Some(there) = here.as_browser(going.browser) else {
        return coming::over(here, Theirs::AnotherBrowser);
    };
    let read = posted.read(app, here, &way.login.settings, &left.begun);
    let said = match read.await? {
        Ok(said) => said,
        Err(fault) => return coming::not_in(app, here, &way, Some(&going), fault.into()).await,
    };
    // Before anybody is signed in. If the program ends in between, they sign in once more.
    if !posted.counts(app, &said, now).await? {
        return coming::over(here, Theirs::Over);
    }
    let account = OutsideAccount {
        issuer: said.who().issuer().to_owned(),
        subject: said.who().name().to_owned(),
        by_saml: true,
    };
    let came = || Ok(coming::Came::by_saml(&said, going.clone()));
    coming::came_in(app, (here, &there), &way, &going, &account, came).await
}

async fn tries<S: Storage>(
    app: &App<S>,
    here: &Here,
    begun: BegunTry,
    mut posted: Answer,
    now: OffsetDateTime,
) -> Result<Response, Problem> {
    let over = |fault| coming::over(here, fault);
    let (login, organization) = (begun.login, begun.organization);
    let kept: Kept = app.unseal(login, begun.id, begun.sealed)?;
    if here.as_browser(kept.browser).is_none() {
        return over(Theirs::AnotherBrowser);
    }
    let Some(session) = here.session(app).await? else {
        return over(Theirs::Over);
    };
    if session.person != begun.person {
        return over(Theirs::AnotherBrowser);
    }
    let by = app.inside(&session, organization).await?;
    let by = by.ok_or_else(|| Problem::from(&NOT_TO_TRY))?;
    let OutsideLoginToTry { settings, .. } = app.to_try(&by, &login.to_string()).await?;
    let again = outside_tried_at(&here.site.issuer, organization, login);
    let failed = |trouble: Trouble| {
        let why = &trouble.detail;
        tracing::info!(%login, "an outside login was tried, and nothing came of it: {why}");
        not_gone(here, &settings.title, again.clone(), trouble)
    };
    let is_over = || Trouble::said(Theirs::Over.whose(), Theirs::Over.to_string());
    if settings.version != begun.version {
        return failed(is_over());
    }
    let said = match posted.read(app, here, &settings, &kept.begun).await? {
        Ok(said) => said,
        Err(fault) => return failed(trouble(fault)),
    };
    if !posted.counts(app, &said, now).await? {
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
        who_could_come: who_could_come(&login.kind, None),
    }
}

#[derive(Deserialize)]
struct Why {
    why: Option<String>,
}

/// Somebody whom the other server sent on its own, or who took too long, is asked to begin here. Nothing of what came
/// is used.
#[derive(Template)]
#[template(path = "outside_one_step.html")]
struct OneStepPage {
    frame: Frame,
    /// The title of the login.
    login: String,
    place: String,
    on: String,
    another_way: String,
}

/// Why nothing came of an answer. **The address can be anybody's,** so it says one of our own names or nothing. What
/// that means is told to an admin alone, while somebody waits at the login. Others are told of a login that is on
/// whose it is to mend.
async fn no<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(login): Part<String>,
    query: Result<Query<Why>, QueryRejection>,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let over = || coming::over(&here, Theirs::Over);
    let why = query.ok().and_then(|Query(Why { why })| why);
    let fault = why.as_deref().and_then(Fault::named);
    let Ok(login) = login.parse::<OutsideLoginId>() else {
        return over();
    };
    if fault.is_none() && why.as_deref() != Some(OVER) {
        return over();
    }
    let waits = app.storage.saml_waits(login, OffsetDateTime::now_utc());
    let waits = waits.await.map_err(Problem::stored::<S>)?;
    if let (Some(fault), Some(waits)) = (fault, &waits)
        && is_admin(&app, &here, waits.organization).await?
    {
        let again = outside_tried_at(&here.site.issuer, waits.organization, login);
        return not_gone(&here, &waits.login.title, again, trouble(fault));
    }
    let Some(way) = app.way(login).await? else {
        return over();
    };
    match fault.filter(|_| waits.is_some()) {
        None | Some(Fault::AnotherRequest) => show_as(
            StatusCode::BAD_REQUEST,
            &OneStepPage {
                frame: Frame::of(&here),
                login: way.login.settings.title,
                place: way.place,
                on: here.link(&coming::way_to(login)),
                another_way: here.link(coming::SIGN_IN),
            },
        ),
        // Whoever runs Hallkeep has it in the program's log, from when the answer was there.
        Some(fault) if fault.whose() == Whose::Ours => over(),
        Some(fault) => {
            let why = coming::Why {
                brought_by_browser: true,
                ..fault.into()
            };
            coming::not_in(&app, &here, &way, None, why).await
        }
    }
}

/// Whether whoever is here may try a login of this organization.
async fn is_admin<S: Storage>(
    app: &App<S>,
    here: &Here,
    of: OrganizationId,
) -> Result<bool, Problem> {
    let Some(session) = here.session(app).await? else {
        return Ok(false);
    };
    let by = app.inside(&session, of).await?;
    Ok(by.is_some_and(|by| by.may(Permission::ChangeOrganization)))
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
