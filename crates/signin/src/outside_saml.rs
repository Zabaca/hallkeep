//! An organization's own server that speaks SAML, for a try and for a sign-in (ticket 45, part e; refusal R68). What a
//! try is stands in `outside`, and what becomes of somebody who came in `coming`.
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
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hallkeep_core::{
    Acting, Actor, Attempt, BEGUN_LASTS, BegunOutside, BegunSignIn, BegunTry, CameFrom,
    MembershipId, OrganizationId, OutsideAccount, OutsideLoginId, OutsideLoginSettings,
    OutsideLoginToTry, OutsideWay, Permission, PersonId, SamlAnswer, SamlCounts, SignedTry,
    TheirSaml, Try, host_in, outside_saml_answers_at, outside_saml_id, outside_tried_at,
    shown_fingerprint,
};
use hallkeep_keys::{RandomToken, Sealed, TokenKind, outside_begun_place, text_print};
use hallkeep_outside::{
    Fault as Theirs, WHOEVER_RUNS_IT, Whose as WhoseThere, found_at, they_learn, who_could_come,
};
use hallkeep_saml::outside::{
    Begun, Fault, LONGEST_POSTED, Login, Returned, Said, SetUp, Whose, seems_to_answer,
};
use hallkeep_saml::{CLOCKS_APART, Certificate};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use url::form_urlencoded;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::approvals::stored_or_missing;
use crate::coming::Going;
use crate::hashing::network;
use crate::outside::{
    BUSY, BySaml, Came, LastDay, NOT_TO_TRY, TriedPage, Trouble, Unsigned, leading_nowhere,
    not_gone, what_is_next, who_here,
};
use crate::pages::{Frame, GoingOnPage, show, show_as};
use crate::problem::Problem;
use crate::site::{Here, Part};
use crate::when::day;
use crate::{App, Storage, coming};

/// Bytes of a form with an answer in it: what a form makes of `+`, `/` and the ends of lines comes on top.
const LONGEST_FORM: usize = LONGEST_POSTED + 64 * 1024;

/// How many answers are read at once, and how many of them for one site. An honest one takes less than a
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
        let turn = self.turns.wait(site(from)).await;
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

/// Whose turn goes by the same line. One place has a /48 of IPv6 (RFC 6177) and with it 65,536 of the networks that
/// tries are counted by, so a turn for each of those would leave none to others.
fn site(from: Option<CameFrom>) -> Option<IpAddr> {
    network(from).map(|network| match network {
        IpAddr::V6(network) => IpAddr::V6((network.to_bits() >> 80 << 80).into()),
        network => network,
    })
}

/// Whose turn it is to have an answer read, where one site alone cannot have them all.
struct Turns {
    all: Arc<Semaphore>,
    /// Those of each site that somebody has or waits for now.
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
    /// The login as it stands on the page.
    version: i64,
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
        version: login.version,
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
    seen: Option<i64>,
) -> Result<Response, Problem> {
    // Somebody set another address since the page was shown, and nobody read where that leads.
    if seen != Some(login.version) {
        return page(app, here, by.organization(), login);
    }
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

/// Sends somebody off who comes to sign in. With `another`, and for an app that asks for a new sign-in, they are asked
/// there who they are, whoever is signed in (`ForceAuthn`).
pub async fn leaves<S: Storage>(
    app: &App<S>,
    here: &Here,
    way: &OutsideWay,
    going: Going,
) -> Result<Response, Problem> {
    let now = OffsetDateTime::now_utc();
    let ready = app.saml.login(&here.site.issuer, &way.login.settings);
    let again = going.another || going.asks_anew();
    let (begun, to) = match ready.and_then(|ready| ready.begin(now, again)) {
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
    let nobody_waits = || on_to(format!("/outside/saml/{login}/no"));
    // To the second, as it is kept.
    let now = OffsetDateTime::now_utc().replace_nanosecond(0);
    let now = now.map_err(Problem::failed)?;
    let waits = app.storage.saml_waits(login, now).await;
    let Some(waits) = waits.map_err(Problem::stored::<S>)? else {
        return Ok(nobody_waits());
    };
    let form = Bytes::from_request(request, &app).await;
    let form = form.map_err(|why| match why.into_response().status() {
        StatusCode::PAYLOAD_TOO_LARGE => Problem::TooLong,
        _ => Problem::Unreadable,
    })?;
    let posted = Arc::new(posted(form).ok_or(Problem::Unreadable)?);
    let read = app
        .saml
        .read(from, &origin, waits.login, posted.clone(), now);
    let returned = match read.await {
        Ok(Ok(returned)) => returned,
        Err(problem) if problem != Problem::from(&BUSY) => return Err(problem),
        not => {
            let fault = match not {
                Ok(Err(fault)) => {
                    if fault.whose() == Whose::Ours {
                        tracing::error!(%login, "an answer by SAML could not be read: {fault}");
                    }
                    fault.name()
                }
                // This page cannot say where they were going: a browser shows no cookie here.
                _ => NO_TURN.to_owned(),
            };
            let refused = Refused {
                fault,
                request: seems_to_answer(&posted).map(|request| text_print(&request)),
                at: now.unix_timestamp(),
            };
            let sealed = URL_SAFE_NO_PAD.encode(app.seal(login, OF_NO_ROW, &refused)?);
            return Ok(on_to(format!("/outside/saml/{login}/no?why={sealed}")));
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
        false => nobody_waits(),
    })
}

/// The one answer in a form. Of two, each program could take another. **The form ends here:** while an answer waits for
/// its turn it is kept once, and never longer than what the room for bodies counts for it (refusal R55).
#[expect(clippy::needless_pass_by_value, reason = "nobody keeps the form")]
fn posted(form: Bytes) -> Option<Zeroizing<String>> {
    let fields = form_urlencoded::parse(&form);
    let mut answers = fields.filter(|(name, _)| name == "SAMLResponse");
    let (_, answer) = answers.next()?;
    // What was put together a letter at a time can have twice the room that it needs.
    let answer = Zeroizing::new((*answer).to_owned());
    answers.next().is_none().then_some(answer)
}

/// Why an answer was refused, as it goes on in the address: sealed, so that nobody writes one.
#[derive(Serialize, Deserialize)]
struct Refused {
    fault: String,
    /// The SHA-256 of the request that it says it is to. Whoever posted it wrote that.
    request: Option<[u8; 32]>,
    at: i64,
}

/// In place of a fault, for an answer that was not read because many others were.
const NO_TURN: &str = "no_turn";

/// What a refusal is sealed for, beside what waits.
const OF_NO_ROW: Uuid = Uuid::nil();

impl Refused {
    /// None for what is not one of this login, or not of now. Without a fault it had no turn.
    fn read<S: Storage>(
        app: &App<S>,
        login: OutsideLoginId,
        why: &str,
        now: OffsetDateTime,
    ) -> Option<(Option<Fault>, Option<[u8; 32]>)> {
        let sealed = Sealed::from_bytes(URL_SAFE_NO_PAD.decode(why).ok()?);
        let place = outside_begun_place(login, OF_NO_ROW);
        let opened = app.ring.open(&place, &sealed).ok()?;
        let refused: Self = serde_json::from_slice(opened.expose()).ok()?;
        let at = OffsetDateTime::from_unix_timestamp(refused.at).ok()?;
        let fault = match refused.fault.as_str() {
            NO_TURN => None,
            fault => Some(Fault::named(fault)?),
        };
        (now - at < BEGUN_LASTS).then_some((fault, refused.request))
    }
}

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
        tried_by: Option<MembershipId>,
        now: OffsetDateTime,
    ) -> Result<bool, Problem> {
        let counts = SamlCounts {
            assertion: text_print(said.assertion()),
            until: said.remember_until(),
            certificate: said.certificate().fingerprint(),
            tried_by,
        };
        let taken = app.storage.take_saml_answer(self.value, &counts, now).await;
        taken.map_err(Problem::stored::<S>)
    }
}

/// Somebody who set off to sign in, in the browser in which they did.
struct Leaver {
    way: OutsideWay,
    begun: Begun,
    going: Going,
    there: Here,
}

/// Until it is known whose it is, nothing is said of any login.
async fn who_left<S: Storage>(
    app: &App<S>,
    here: &Here,
    begun: BegunSignIn,
) -> Result<Result<Leaver, Theirs>, Problem> {
    let login = begun.login;
    let Some(way) = app.way_as_it_was(login).await? else {
        return Ok(Err(Theirs::Over));
    };
    let Left { begun, going } = app.unseal(login.id, begun.id, begun.sealed)?;
    let there = here.as_browser(going.browser);
    Ok(there.ok_or(Theirs::AnotherBrowser).map(|there| Leaver {
        way,
        begun,
        going,
        there,
    }))
}

/// Somebody who set off to try a login, in the browser in which they did, and may still try it.
struct Trier {
    by: Acting,
    login: OutsideLoginSettings,
    begun: Begun,
}

async fn who_tries<S: Storage>(
    app: &App<S>,
    here: &Here,
    begun: BegunTry,
) -> Result<Result<Trier, Theirs>, Problem> {
    let kept: Kept = app.unseal(begun.login, begun.id, begun.sealed)?;
    if here.as_browser(kept.browser).is_none() {
        return Ok(Err(Theirs::AnotherBrowser));
    }
    let Some(session) = here.session(app).await? else {
        return Ok(Err(Theirs::Over));
    };
    if session.person != begun.person {
        return Ok(Err(Theirs::AnotherBrowser));
    }
    let by = app.inside(&session, begun.organization).await?;
    let by = by.ok_or_else(|| Problem::from(&NOT_TO_TRY))?;
    let OutsideLoginToTry { settings, .. } = app.to_try(&by, &begun.login.to_string()).await?;
    Ok(Ok(Trier {
        by,
        login: settings,
        begun: kept.begun,
    }))
}

async fn signs_in<S: Storage>(
    app: &App<S>,
    here: &Here,
    begun: BegunSignIn,
    mut posted: Answer,
    now: OffsetDateTime,
) -> Result<Response, Problem> {
    let set_off_at = begun.set_off_at();
    let Leaver {
        way,
        begun,
        going,
        there,
    } = match who_left(app, here, begun).await? {
        Ok(who) => who,
        Err(fault) => return coming::over(here, fault),
    };
    let read = posted.read(app, here, &way.login.settings, &begun);
    let said = match read.await {
        Ok(Ok(said)) => said,
        Ok(Err(fault)) => {
            return coming::not_in(app, here, &way, Some(&going), fault.into()).await;
        }
        Err(problem) => return coming::busy(problem, here, way.login.settings.id, Some(&going)),
    };
    // Not every server heeds `ForceAuthn`. Whoever was asked anew has signed in there since they set off.
    let is_old = said.signed_in_at() < set_off_at - CLOCKS_APART;
    if is_old && going.asks_anew() {
        let why = coming::Why {
            fault: coming::FaultOf::SamlNotAnew,
            brought_by_browser: false,
        };
        return coming::not_in(app, here, &way, Some(&going), why).await;
    }
    // Before anybody is signed in. If the program ends in between, they sign in once more.
    if !posted.counts(app, &said, None, now).await? {
        return coming::over(here, Theirs::Over);
    }
    let account = OutsideAccount {
        issuer: said.who().issuer().to_owned(),
        subject: said.who().name().to_owned(),
        by_saml: true,
        signed_by: Some(said.certificate().fingerprint()),
    };
    let came = || Ok(coming::Came::by_saml(&said, going.clone()));
    // Their clock can be behind ours, and they did it after they set off.
    let signed_in_at = Some(said.signed_in_at().max(set_off_at));
    let who = coming::CameAs {
        account: &account,
        signed_in_at,
        may_replace: false,
    };
    let came_in = coming::came_in(app, (here, &there), &way, &going, None, who, came);
    Ok(came_in.await?.0)
}

async fn tries<S: Storage>(
    app: &App<S>,
    here: &Here,
    begun: BegunTry,
    mut posted: Answer,
    now: OffsetDateTime,
) -> Result<Response, Problem> {
    let (login, version) = (begun.login, begun.version);
    let Trier {
        by,
        login: settings,
        begun,
    } = match who_tries(app, here, begun).await? {
        Ok(who) => who,
        Err(fault) => return coming::over(here, fault),
    };
    let again = outside_tried_at(&here.site.issuer, by.organization(), login);
    let failed = |trouble: Trouble| {
        let why = &trouble.detail;
        tracing::info!(%login, "an outside login was tried, and nothing came of it: {why}");
        not_gone(here, &settings.title, again.clone(), trouble)
    };
    let is_over = || Trouble::said(Theirs::Over.whose(), Theirs::Over.to_string());
    if settings.version != version {
        return failed(is_over());
    }
    let said = match posted.read(app, here, &settings, &begun).await {
        Ok(Ok(said)) => said,
        Ok(Err(fault)) => return failed(trouble(fault)),
        Err(problem) => return coming::busy_try(problem, here, again),
    };
    let member = match by.actor() {
        Actor::Person(member) => Some(member),
        _ => None,
    };
    if !posted.counts(app, &said, member, now).await? {
        return failed(is_over());
    }
    let what = SignedTry {
        with: said.certificate().fingerprint(),
        name_is_address: said.is_known_by_address(),
    };
    let tried = app
        .storage
        .outside_login_tried(&by, login, settings.version, Some(what), now)
        .await;
    if !tried.map_err(stored_or_missing::<S>)? {
        return failed(is_over());
    }
    show(&TriedPage {
        frame: Frame::of(here),
        came: Some(came(&said, &settings, now)),
        title: settings.title,
        again: Some(again),
        trouble: None,
    })
}

fn came(said: &Said, login: &OutsideLoginSettings, now: OffsetDateTime) -> Came {
    let claims = said.claims();
    let signed = said.certificate().fingerprint();
    let certificates = login.kind.saml().map(|server| &server.certificates[..]);
    let certificates = certificates.unwrap_or_default();
    let by = certificates.iter().find(|one| one.fingerprint == signed);
    let key = by.map(|one| one.key);
    let others = certificates.iter().filter(|one| one.fingerprint != signed);
    let others = others.map(|one| Unsigned {
        fingerprint: shown_fingerprint(&one.fingerprint),
        has_the_key: Some(one.key) == key,
        last: one.last_signed_at.as_ref().map(day),
        tried_by: one.last_tried_by.as_ref().map(|who| who.name.clone()),
        until: LastDay::of(&one.ends_at, now),
    });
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
            signed_until: by.map(|one| LastDay::of(&one.ends_at, now)),
            others: others.collect(),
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

/// Why nothing came of an answer. Anybody can post one, and lead somebody else here with it. **So whoever set off with
/// the request that it names is told why, and nobody else:** a reason can say what to change in the settings. Of an
/// answer that names none it is told only where that asks for no such change.
async fn no<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(login): Part<String>,
    query: Result<Query<Why>, QueryRejection>,
) -> Response {
    let why = query.ok().and_then(|Query(Why { why })| why);
    leading_nowhere(why_not(&app, here, &login, why).await)
}

async fn why_not<S: Storage>(
    app: &App<S>,
    here: Here,
    login: &str,
    why: Option<String>,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let over = |fault| coming::over(&here, fault);
    let Ok(login) = login.parse::<OutsideLoginId>() else {
        return over(Theirs::Over);
    };
    let now = OffsetDateTime::now_utc();
    let refused = why.and_then(|why| Refused::read(app, login, &why, now));
    // The browser says so, whatever the other server said.
    let brought = |fault: Fault| coming::Why {
        brought_by_browser: true,
        ..fault.into()
    };
    let begun = match refused {
        Some((_, Some(request))) => app.storage.saml_begun(login, request, now).await,
        _ => Ok(None),
    };
    match (refused, begun.map_err(Problem::stored::<S>)?) {
        (Some((fault, _)), Some(BegunOutside::Try(begun))) => {
            return match who_tries(app, &here, begun).await? {
                Ok(Trier { by, login, .. }) => {
                    let again = outside_tried_at(&here.site.issuer, by.organization(), login.id);
                    match fault {
                        Some(fault) => not_gone(&here, &login.title, again, trouble(fault)),
                        None => coming::busy_try((&BUSY).into(), &here, again),
                    }
                }
                Err(fault) => over(fault),
            };
        }
        (Some((fault, _)), Some(BegunOutside::SignIn(begun))) => {
            return match who_left(app, &here, begun).await? {
                Ok(Leaver { way, going, .. }) => match fault {
                    Some(fault) => {
                        coming::not_in(app, &here, &way, Some(&going), brought(fault)).await
                    }
                    None => coming::busy((&BUSY).into(), &here, login, Some(&going)),
                },
                Err(fault) => over(fault),
            };
        }
        _ => {}
    }
    let of_none = refused.filter(|(_, named)| named.is_none());
    let had_no_turn = of_none.is_some_and(|(fault, _)| fault.is_none());
    let told = of_none.and_then(|(fault, _)| fault);
    let told = told.filter(|fault| fault.whose() == Whose::Theirs);
    if let Some(way) = app.way(login).await? {
        if had_no_turn {
            return coming::busy((&BUSY).into(), &here, login, None);
        }
        if let Some(fault) = told {
            return coming::not_in(app, &here, &way, None, brought(fault)).await;
        }
        let page = OneStepPage {
            frame: Frame::of(&here),
            login: way.login.settings.title,
            place: way.place,
            on: here.link(&coming::way_to(login)),
            another_way: here.link(coming::SIGN_IN),
        };
        return show_as(StatusCode::BAD_REQUEST, &page);
    }
    let waits = app.storage.saml_waits(login, now).await;
    if let Some(waits) = waits.map_err(Problem::stored::<S>)?
        && (had_no_turn || told.is_some())
        && is_admin(app, &here, waits.organization).await?
    {
        let again = outside_tried_at(&here.site.issuer, waits.organization, login);
        return match told {
            Some(fault) => not_gone(&here, &waits.login.title, again, trouble(fault)),
            None => coming::busy_try((&BUSY).into(), &here, again),
        };
    }
    over(Theirs::Over)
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

    /// Refusal R55: while it waits for its turn, an answer has the room that is counted for it and no more.
    #[test]
    fn an_answer_that_waits_is_no_longer_than_its_form() {
        for (sent, answer) in [
            ("QUJD".repeat(5_000), "QUJD".repeat(5_000)),
            ("%2B%2F+a".repeat(5_000), "+/ a".repeat(5_000)),
        ] {
            let form = Bytes::from(format!("SAMLResponse={sent}"));
            let length = form.len();
            let kept = posted(form).unwrap();
            assert_eq!(*kept, answer);
            assert!(kept.capacity() <= length, "{} of {length}", kept.capacity());
        }
        assert!(posted("SAMLResponse=a&SAMLResponse=b".into()).is_none());
    }

    /// Refusal R68: two are read at once, and one site never has both turns. Whoever waits too long is told so.
    #[tokio::test(start_paused = true)]
    async fn one_site_leaves_a_turn_to_others() {
        let all = Arc::new(Reads::default());
        let own = all.turns.wait(site(from("2001:db8::1"))).await.unwrap();
        for same in ["2001:db8::1", "2001:db8::ffff:0:0:1", "2001:db8:0:ffff::1"] {
            let told = reads(&all, from(same)).await;
            assert_eq!(told.unwrap_err(), Problem::from(&BUSY), "{same}");
        }
        for other in [from("2001:db8:1::1"), from("192.0.2.1"), None] {
            assert_eq!(reads(&all, other).await.unwrap(), Fault::UnfitIssuer);
        }
        let another = all.turns.wait(site(from("192.0.2.1"))).await.unwrap();
        // The same address, as a socket of IPv6 has it.
        assert_eq!(site(from("::ffff:192.0.2.1")), site(from("192.0.2.1")));
        let third = reads(&all, from("192.0.2.2")).await;
        assert_eq!(third.unwrap_err(), Problem::from(&BUSY));
        drop((own, another));
        reads(&all, from("192.0.2.2")).await.unwrap();
    }
}
