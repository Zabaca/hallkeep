//! Coming in by an outside login (ticket 44, part 2a, refusal R60): the way there, what a sign-in that came back
//! leads to, and the page of an account that nobody here is known by.
//!
//! **Nobody is looked for by an address that came from another server.** An account is known by its issuer and its id
//! there, or the page says that it is not, and says the same whatever address came along. Only somebody who has just
//! shown by means of their own who they are connects one, on a page that names both sides.
//!
//! **Nobody takes the place of somebody who is signed in here without a question.** A link from anywhere can lead
//! there and back, and who is known there in this browser is not always who is signed in here.
//!
//! Nothing below [`Came`] knows how the other server speaks.

mod new;

use std::fmt;

use askama::Template;
use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Form, Router};
use hallkeep_core::{
    AppId, AtApp, BEGUN_LASTS, BegunSignIn, ByAccount, Connected, FAULT_BY_SAML, GoesInto,
    JustShown, NobodyCame, OrganizationId, OutsideAccount, OutsideButton, OutsideLogin,
    OutsideLoginId, OutsideWay, PendingRequest, PersonId, Proven, Session, SignInRefusal,
    SignedInBy, Try, UnknownAccount, WhoseLogins,
};
use hallkeep_keys::{Sealed, new_reference, outside_begun_place};
use hallkeep_outside::{Asked as AskedThere, Fault, Returned, Said, Sends, Whose};
use hallkeep_saml::outside::{Fault as FaultBySaml, Said as SaidBySaml};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::means::{FRESH_FOR, fresh_to_change, who_is_fresh};
use crate::outside::{BUSY, Known, NotSaid, Others, browser, said, whole};
use crate::pages::{Frame, show, show_as};
use crate::problem::{Problem, Told};
use crate::sign_in::{Asked, onward, with_cookie};
use crate::site::{Here, Part};
use crate::{App, Storage, outside_saml};

pub const SIGN_IN: &str = "/sign-in";
const ACCOUNT: &str = "/outside/account";

/// Said alike of a login that is off and of one that does not exist.
static NOT_OFFERED: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "outside_login_not_offered",
    title: "Nobody can sign in this way",
    detail: "The login that this leads to is turned off, or is not there any more. Begin again, and sign in another way.",
};

/// Said alike of an account that was connected, one that waited too long, and one of another browser.
pub static ACCOUNT_OVER: Told = Told {
    status: StatusCode::NOT_FOUND,
    code: "outside_account_over",
    title: "This sign-in is over",
    detail: "Nothing was changed. It was finished already, took longer than an hour, or was begun in another browser. The login can also have been changed meanwhile. Begin again.",
};

static SOMEONE_ELSE: Told = Told {
    status: StatusCode::CONFLICT,
    code: "signed_in_as_someone_else",
    title: "Who is signed in here has changed",
    detail: "Nothing was connected. Load the page again and look at whom the account would be connected to.",
};

pub static SOMEBODY_ELSES: Told = Told {
    status: StatusCode::CONFLICT,
    code: "outside_account_taken",
    title: "This account signs somebody else in here",
    detail: "Nothing was changed. An account belongs to one person. If both are you, ask an admin.",
};

/// The same at the customers of an app, where taking it off makes nobody else's of it, and no admin can.
pub static SOMEBODY_ELSES_AT_APP: Told = Told {
    detail: "Nothing was changed. An account stays with whoever connected it first, also after they took it off. If that was you, sign in as you did then. If not, use another account.",
    ..SOMEBODY_ELSES
};

pub fn routes<S: Storage>() -> Router<App<S>> {
    Router::new()
        .route("/outside/account/{id}", get(account::<S>))
        .route("/outside/account/{id}/sign-in", post(sign_in::<S>))
        .route("/outside/account/{id}/connect", post(connect::<S>))
        .route("/outside/account/{id}/stay", post(stay::<S>))
        .merge(new::routes())
}

/// Where somebody was going when they left, and in which browser. An app's request can have a cookie of its own.
#[derive(Clone, Serialize, Deserialize)]
pub struct Going {
    pub browser: [u8; 32],
    asked: Asked,
    /// Whether they wanted to choose the account there, so that they still do where they have to begin again.
    #[serde(default)]
    pub another: bool,
}

impl Going {
    /// The way there again.
    fn again(&self, here: &Here, login: OutsideLoginId) -> String {
        let way = self.asked.at(&way_to(login));
        let and = if way.contains('?') { '&' } else { '?' };
        let another = if self.another {
            format!("{and}another=1")
        } else {
            String::new()
        };
        here.link(&format!("{way}{another}"))
    }

    /// The same, for another account there.
    fn again_by_another(&self, here: &Here, login: OutsideLoginId) -> String {
        let another = Self {
            another: true,
            ..self.clone()
        };
        another.again(here, login)
    }

    fn another_way(&self, here: &Here) -> String {
        here.link(&self.asked.at(SIGN_IN))
    }

    /// Whether they were on the way to an app that asks for a new sign-in.
    pub fn asks_anew(&self) -> bool {
        self.asked.asks_anew().is_some()
    }
}

pub fn way_to(login: OutsideLoginId) -> String {
    format!("/outside/go/{login}")
}

/// The app that they are on the way to, where the login is open to its customers.
#[derive(Clone, Serialize, Deserialize)]
pub struct ToApp {
    app: AppId,
    title: String,
    /// The customer that they go in through, or None where any of theirs will do.
    named: Option<OrganizationId>,
}

impl ToApp {
    async fn of<S: Storage>(
        app: &App<S>,
        there: &Here,
        way: &OutsideWay,
        asked: &Asked,
    ) -> Result<Option<Self>, Problem> {
        let request = app.request(there, asked.request.as_deref()).await?;
        let to = request.and_then(|(_, request)| request.app);
        let to = to.filter(|to| way.for_customers_of(to.id).is_some());
        Ok(to.map(|to| Self {
            app: to.id,
            title: to.title,
            named: asked.through().filter(|named| *named != way.organization),
        }))
    }

    fn at(&self) -> AtApp {
        AtApp {
            app: self.app,
            named: self.named,
        }
    }

    /// As it is called on the way there. Whose login it is says nothing to a customer.
    fn calls(&self, mut way: OutsideWay) -> OutsideWay {
        if let Some(server) = way.for_customers_of(self.app) {
            server.name().clone_into(&mut way.login.settings.title);
            way.place.clone_from(&self.title);
        }
        way
    }
}

/// The login and the place as they are called on this way.
fn called(way: &OutsideWay, to: Option<&ToApp>) -> OutsideWay {
    to.map_or_else(|| way.clone(), |to| to.calls(way.clone()))
}

/// What is sealed until they are back.
#[derive(Serialize, Deserialize)]
struct Left {
    begun: Zeroizing<String>,
    going: Going,
}

/// Who came, as it waits sealed for whoever says that it is theirs.
#[derive(Serialize, Deserialize)]
pub struct Came {
    issuer: String,
    subject: String,
    /// As the other server says it. It is shown and kept, and nothing is found by it.
    address: Option<String>,
    /// By what they tell the account from another of theirs.
    called: String,
    /// The name there, beside an address.
    #[serde(default)]
    name: Option<String>,
    /// The same, whether there is an address or not, to fill in for somebody new.
    #[serde(default)]
    name_there: Option<String>,
    /// The other server gives an address, and does not say that they have shown it there.
    #[serde(default)]
    is_unverified: bool,
    /// The certificate that signed for them, by its fingerprint.
    #[serde(default)]
    signed_by: Option<[u8; 32]>,
    #[serde(default)]
    to: Option<ToApp>,
    going: Going,
    /// Somebody is known by it, and somebody else is signed in here. It waits for a yes, and for nothing else.
    #[serde(default)]
    instead: Option<Instead>,
}

/// A sign-in that holds and waits until whoever is signed in here has said that the other may take their place.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Instead {
    /// See [`CameAs::signed_in_at`].
    #[serde(with = "time::serde::rfc3339::option")]
    signed_in_at: Option<OffsetDateTime>,
    /// No later than somebody can come back from there. Whoever sits down here next does not find it.
    #[serde(with = "time::serde::rfc3339")]
    until: OffsetDateTime,
}

impl Instead {
    fn from(now: OffsetDateTime, signed_in_at: Option<OffsetDateTime>) -> Self {
        Self {
            signed_in_at,
            until: now + BEGUN_LASTS,
        }
    }

    fn is_open(&self, now: OffsetDateTime) -> bool {
        now < self.until
    }
}

/// Who came back, as the other server said it.
#[derive(Clone, Copy)]
pub struct CameAs<'a> {
    pub account: &'a OutsideAccount,
    /// When the server says that they signed in there, where it is one that is asked to do so anew.
    pub signed_in_at: Option<OffsetDateTime>,
    /// Whoever is signed in here has said that this one may take their place.
    pub may_replace: bool,
}

impl Came {
    fn of(said: &Said, going: Going) -> Result<Self, Fault> {
        let claims = said.claims()?;
        let addresses = claims.addresses.iter().map(|one| one.as_they_say());
        let address = addresses.max_by_key(|one| one.is_main);
        let is_unverified = address.is_some_and(|one| !one.they_call_it_verified);
        let address = address.map(|one| one.address.clone());
        let name = claims.name.as_ref().map(|name| name.as_they_say().clone());
        let subject = said.who().subject().to_owned();
        Ok(Self {
            called: address
                .clone()
                .or_else(|| name.clone())
                .unwrap_or_else(|| subject.clone()),
            name: name.clone().filter(|_| address.is_some()),
            name_there: name,
            issuer: said.who().issuer().to_owned(),
            subject,
            address,
            is_unverified,
            signed_by: None,
            to: None,
            going,
            instead: None,
        })
    }

    /// Where the server says who it is, and nothing about them that can be read.
    fn by_id(account: &OutsideAccount, going: Going) -> Self {
        Self {
            called: account.subject.clone(),
            name: None,
            name_there: None,
            issuer: account.issuer.clone(),
            subject: account.subject.clone(),
            address: None,
            is_unverified: false,
            signed_by: account.signed_by,
            to: None,
            going,
            instead: None,
        }
    }

    pub fn by_saml(said: &SaidBySaml, going: Going) -> Self {
        let claims = said.claims();
        let address = claims.address.as_ref().map(|one| one.as_they_say().clone());
        let name = claims.name.as_ref().map(|name| name.as_they_say().clone());
        let subject = said.who().name().to_owned();
        Self {
            called: address
                .clone()
                .or_else(|| name.clone())
                .unwrap_or_else(|| subject.clone()),
            name: name.clone().filter(|_| address.is_some()),
            name_there: name,
            issuer: said.who().issuer().to_owned(),
            subject,
            address,
            // No server can say so by SAML, so nothing is missing where one does not.
            is_unverified: false,
            signed_by: Some(said.certificate().fingerprint()),
            to: None,
            going,
            instead: None,
        }
    }

    fn account(&self, way: &OutsideWay) -> OutsideAccount {
        OutsideAccount {
            issuer: self.issuer.clone(),
            subject: self.subject.clone(),
            by_saml: way.login.settings.kind.saml().is_some(),
            signed_by: self.signed_by,
        }
    }
}

/// Nobody came in.
#[derive(Template)]
#[template(path = "outside_not_in.html")]
struct NotInPage {
    frame: Frame,
    title: String,
    detail: String,
    /// What an admin finds it by.
    reference: Option<String>,
    again: Option<String>,
    /// The page with the other ways to sign in, for whoever came to do that.
    another_way: Option<String>,
}

/// An account that nobody here is known by.
#[derive(Template)]
#[template(path = "outside_unknown.html")]
struct UnknownPage {
    frame: Frame,
    /// Where its buttons lead.
    at: String,
    /// The title of the login.
    login: String,
    place: String,
    called: String,
    name_there: Option<String>,
    is_unverified: bool,
    /// The way there again, for another account.
    another: String,
    /// Where somebody goes whom nobody here has heard of, if any of them gets in.
    new_at: Option<String>,
}

/// Whoever is signed in here is asked before somebody else takes their place. Of who that is, it says no more than the
/// other server does.
#[derive(Template)]
#[template(path = "outside_instead.html")]
struct InsteadPage {
    frame: Frame,
    at: String,
    login: String,
    called: String,
    name_there: Option<String>,
    /// Who is signed in.
    name: String,
    /// Goes back with the button: the yes is to the end of this session alone.
    session: String,
}

/// Both sides, before the account is connected.
#[derive(Template)]
#[template(path = "outside_connect.html")]
struct ConnectPage {
    frame: Frame,
    at: String,
    login: String,
    place: String,
    called: String,
    name_there: Option<String>,
    is_unverified: bool,
    /// Who would be signed in by it.
    name: String,
    /// Goes back with the button, which is good for this session alone.
    session: String,
    /// The organization that the page names, if they belong to it. It goes back with the button too: the account is
    /// connected there or nowhere.
    counts_at: Option<OrganizationId>,
    /// The app at whose customers it counts, where the organization is one of them or none of theirs is.
    app: Option<String>,
}

/// An outside login on a page, and where its button leads.
pub struct WayOut {
    pub button: OutsideButton,
    pub at: String,
}

/// The outside logins that a page shows.
#[derive(Default)]
pub struct Ways {
    pub lead: Vec<WayOut>,
    /// Those that do not say when somebody signed in there, where that is what is asked for.
    pub without_time: Vec<OutsideButton>,
}

impl<S: Storage> App<S> {
    /// The outside logins that a page shows. `session` is who is signed in already, and for whom that was not enough.
    /// `wanted_by` is the organization that asks for its own login beside all that they have shown by themselves: then
    /// they are that one's, however lately somebody came by them.
    pub async fn outside_ways(
        &self,
        here: &Here,
        asked: &Asked,
        request: Option<&PendingRequest>,
        session: Option<&Session>,
        wanted_by: Option<OrganizationId>,
    ) -> Result<Ways, Problem> {
        // These ask for means of one's own, and no outside login is one.
        let wants_own = |request: &PendingRequest| {
            let to = &request.continue_at;
            to == crate::invitations::BACK || to.starts_with(ACCOUNT)
        };
        if asked.own().is_some() || request.is_some_and(wants_own) {
            return Ok(Ways::default());
        }
        // Whoever has shown something of their own for it does not have to sign in anew there as well.
        let asked = match wanted_by {
            Some(_) => &asked.at_any_time(),
            None => asked,
        };
        let app = request.and_then(|request| request.app.as_ref());
        let of = match (wanted_by.or_else(|| asked.through()), app) {
            (Some(organization), _) => WhoseLogins::Organization(organization),
            (None, Some(app)) => WhoseLogins::App(app.id),
            (None, None) => WhoseLogins::TheOnlyOne,
        };
        let shown = self.storage.outside_buttons(of).await;
        let mut shown = shown.map_err(Problem::stored::<S>)?;
        // Whoever came by one a moment ago is asked for something that it does not prove, until they have shown that.
        let now = OffsetDateTime::now_utc();
        let proofs = session.map_or(&[][..], |session| &session.proofs);
        shown.retain(|button| {
            wanted_by.is_some() || !proofs.iter().any(|proof| {
                let is_it = matches!(proof.proven, Proven::SignIn(SignedInBy::OutsideLogin(by)) if by.id == button.login);
                is_it && match asked.asks_anew() {
                    None => now - proof.at < FRESH_FOR,
                    Some(since) => proof.is_anew && proof.at >= since,
                }
            })
        });
        let anew = asked.asks_anew().is_some();
        let (shown, without_time): (Vec<_>, Vec<_>) = shown
            .into_iter()
            .partition(|button| !anew || button.says_when());
        let way = |button: OutsideButton| WayOut {
            at: here.link(&asked.at(&way_to(button.login))),
            button,
        };
        Ok(Ways {
            lead: shown.into_iter().map(way).collect(),
            without_time,
        })
    }

    pub fn seal(
        &self,
        login: OutsideLoginId,
        id: Uuid,
        what: &impl Serialize,
    ) -> Result<Vec<u8>, Problem> {
        let text = Zeroizing::new(serde_json::to_string(what).map_err(Problem::failed)?);
        let place = outside_begun_place(login, id);
        let sealed = self.ring.seal(&place, text.as_bytes());
        Ok(sealed.map_err(Problem::failed)?.as_bytes().to_vec())
    }

    pub fn unseal<T: DeserializeOwned>(
        &self,
        login: OutsideLoginId,
        id: Uuid,
        sealed: Vec<u8>,
    ) -> Result<T, Problem> {
        let place = outside_begun_place(login, id);
        let opened = self.ring.open(&place, &Sealed::from_bytes(sealed));
        let opened = opened.map_err(Problem::failed)?;
        serde_json::from_slice(opened.expose()).map_err(Problem::failed)
    }

    /// The login, when it is turned on.
    pub async fn way(&self, login: OutsideLoginId) -> Result<Option<OutsideWay>, Problem> {
        let way = self.storage.outside_way(login).await;
        way.map_err(Problem::stored::<S>)
    }

    /// The same, when it is also set up as it was then.
    pub async fn way_as_it_was(&self, login: OutsideLogin) -> Result<Option<OutsideWay>, Problem> {
        let way = self.way(login.id).await?;
        Ok(way.filter(|way| way.proves() == login))
    }
}

fn of_way<'a>(here: &Here, way: &'a OutsideWay) -> Known<'a> {
    Known {
        organization: way.organization,
        settings: &way.login.settings,
        from: here.from,
        is_tried: false,
    }
}

/// It is over, and whose it was is not said: that is not known, or was changed.
pub fn over(here: &Here, fault: Fault) -> Result<Response, Problem> {
    let page = NotInPage {
        frame: Frame::of(here),
        title: "Nothing came of it".to_owned(),
        detail: fault.to_string(),
        reference: None,
        again: None,
        another_way: Some(here.link(SIGN_IN)),
    };
    show_as(StatusCode::BAD_REQUEST, &page)
}

/// In place of [`BUSY`], with the ways on: what else went wrong is told as it is. Without `going` it is not known where
/// they were going.
pub fn busy(
    problem: Problem,
    here: &Here,
    login: OutsideLoginId,
    going: Option<&Going>,
) -> Result<Response, Problem> {
    let (again, another_way) = match going {
        Some(going) => (going.again(here, login), going.another_way(here)),
        None => (here.link(&way_to(login)), here.link(SIGN_IN)),
    };
    let detail = "Your account is fine. Wait a moment, then try again.";
    later(problem, here, detail, again, Some(another_way))
}

/// The same for an admin's try, which begins at `again`.
pub fn busy_try(problem: Problem, here: &Here, again: String) -> Result<Response, Problem> {
    let detail = "Nothing is wrong with the login. Wait a moment, then try again.";
    later(problem, here, detail, again, None)
}

fn later(
    problem: Problem,
    here: &Here,
    detail: &str,
    again: String,
    another_way: Option<String>,
) -> Result<Response, Problem> {
    if problem != Problem::from(&BUSY) {
        return Err(problem);
    }
    let page = NotInPage {
        frame: Frame::of(here),
        title: BUSY.title.to_owned(),
        detail: detail.to_owned(),
        // No admin has anything to look up.
        reference: None,
        again: Some(again),
        another_way,
    };
    show_as(BUSY.status, &page)
}

/// Why nobody came in, whichever way the other server speaks.
pub struct Why {
    pub fault: FaultOf,
    /// It is by what stood in an address, where anybody can write anything.
    pub brought_by_browser: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FaultOf {
    OpenId(Fault),
    Saml(FaultBySaml),
    /// By SAML a new sign-in was asked for, and the answer is from one before. The crate for SAML keeps no time of a
    /// request, so it cannot say so: whoever asked holds its time against when they signed in there.
    SamlNotAnew,
}

impl FaultOf {
    fn whose(self) -> Whose {
        match self {
            Self::OpenId(fault) => fault.whose(),
            Self::Saml(fault) => outside_saml::whose(fault),
            Self::SamlNotAnew => Whose::Person,
        }
    }

    /// As it is written down.
    fn name(self) -> String {
        match self {
            Self::OpenId(fault) => fault.name(),
            Self::Saml(fault) => format!("{FAULT_BY_SAML}{}", fault.name()),
            Self::SamlNotAnew => format!("{FAULT_BY_SAML}not_as_asked"),
        }
    }

    /// Somebody was turned away there, which can be the login's fault.
    fn is_turned_away(self) -> bool {
        matches!(
            self,
            Self::OpenId(Fault::TheyRefused) | Self::Saml(FaultBySaml::TheyRefused)
        )
    }
}

impl fmt::Display for FaultOf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenId(fault) => fault.fmt(f),
            Self::Saml(fault) => fault.fmt(f),
            Self::SamlNotAnew => f.write_str(
                "The other server did not sign you in anew, as it was asked to. Sign out there and try again, or sign in here another way.",
            ),
        }
    }
}

impl From<NotSaid> for Why {
    fn from(why: NotSaid) -> Self {
        Self {
            fault: FaultOf::OpenId(why.fault),
            brought_by_browser: why.brought_by_browser,
        }
    }
}

impl From<Fault> for Why {
    fn from(fault: Fault) -> Self {
        NotSaid::from(fault).into()
    }
}

impl From<FaultBySaml> for Why {
    fn from(fault: FaultBySaml) -> Self {
        Self {
            fault: FaultOf::Saml(fault),
            brought_by_browser: false,
        }
    }
}

/// Says whose it is to do something, and writes it down where that is an admin's to know. Without `going` it is not
/// known where they were going.
pub async fn not_in<S: Storage>(
    app: &App<S>,
    here: &Here,
    way: &OutsideWay,
    going: Option<&Going>,
    why: Why,
) -> Result<Response, Problem> {
    let fault = why.fault;
    let (login, place) = (&way.login.settings.title, &way.place);
    let (title, detail) = match (fault.whose(), fault) {
        (Whose::Ours, _) => return Err(Problem::failed(fault)),
        (_, FaultOf::OpenId(Fault::CannotSay | Fault::NoTime)) => (
            format!("{login} does not say when you signed in"),
            format!(
                "What you are opening asks for a new sign-in, and {login} would have to say that you made one. Your account is fine. Sign in another way, or give an admin of {place} the number below."
            ),
        ),
        (_, FaultOf::OpenId(Fault::NotAgreed)) => (
            format!("Nothing was sent from {login}"),
            "You said no there, or closed the page.".to_owned(),
        ),
        (Whose::Person, _) => ("Nothing came of it".to_owned(), fault.to_string()),
        (Whose::Theirs, FaultOf::OpenId(Fault::NoAnswer)) => (
            format!("{login} did not answer"),
            "Your account is fine. Try again in a moment.".to_owned(),
        ),
        (Whose::Theirs, _) => (
            format!("{login} did not answer as it should"),
            "Your account is fine. Try again in a moment, and tell an admin if it stays so."
                .to_owned(),
        ),
        (Whose::Admin, _) => (
            format!("Something is set up wrong between {login} and {place}"),
            "Your account is fine. An admin can mend it.".to_owned(),
        ),
    };
    let reference = if fault.whose() == Whose::Person && !fault.is_turned_away() {
        None
    } else {
        let reference = new_reference().map_err(Problem::failed)?;
        let why = NobodyCame {
            fault: fault.name(),
            brought_by_browser: why.brought_by_browser,
        };
        let failed = app
            .storage
            .outside_login_failed(way.proves(), &why, &reference, here.from)
            .await;
        failed.map_err(Problem::stored::<S>)?;
        Some(reference)
    };
    let page = NotInPage {
        frame: Frame::of(here),
        title,
        detail: match going {
            Some(_) => detail,
            None => format!("{detail} Begin again in the app that you came from."),
        },
        reference,
        again: going.map(|going| going.again(here, way.login.settings.id)),
        another_way: Some(
            going.map_or_else(|| here.link(SIGN_IN), |going| going.another_way(here)),
        ),
    };
    show_as(StatusCode::BAD_REQUEST, &page)
}

#[derive(Deserialize)]
pub struct Another {
    /// Sent by whoever wants to choose the account there again.
    another: Option<String>,
}

/// Sends the browser off to the other server. It is a link and no form: `form-action` in our policy holds for where the
/// answer to a form leads, too.
pub async fn go<S: Storage, O: Sends + Send + 'static>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(others): Extension<std::sync::Arc<Others<O>>>,
    Part(login): Part<String>,
    asked: Result<Query<Asked>, QueryRejection>,
    another: Result<Query<Another>, QueryRejection>,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let offered = match login.parse() {
        Ok(login) => app.way(login).await?,
        Err(_) => None,
    };
    let way = offered.ok_or_else(|| Problem::from(&NOT_OFFERED))?;
    let going = Going {
        browser: here.browser(),
        asked: Asked::of(asked),
        another: another.is_ok_and(|Query(sent)| sent.another.is_some()),
    };
    let to = ToApp::of(&app, &here, &way, &going.asked).await?;
    let called = called(&way, to.as_ref());
    let failed = |fault: Fault| not_in(&app, &here, &called, Some(&going), fault.into());
    if way.login.settings.kind.saml().is_some() {
        return outside_saml::leaves(&app, &here, &way, going.clone()).await;
    }
    let used = match whole(&app, &here, way.organization, &way.login)? {
        Some(Ok(used)) => used,
        Some(Err(fault)) => return failed(fault).await,
        None => return failed(Fault::UnfitClient).await,
    };
    let now = OffsetDateTime::now_utc();
    let login = way.proves();
    let server = match others.server(of_way(&here, &way), &used, now).await {
        Ok(Ok(server)) => server,
        Ok(Err(not)) => return failed(not.fault).await,
        Err(problem) => return busy(problem, &here, login.id, Some(&going)),
    };
    let wants = AskedThere {
        choose: going.another,
        no_longer_ago: going.asked.asks_anew().map(|_| Duration::ZERO),
        ..AskedThere::default()
    };
    let (to, begun) = match used.begin(&server, wants, browser(&here)?, now) {
        Ok(begun) => begun,
        Err(fault) => return failed(fault).await,
    };
    let id = Uuid::now_v7();
    let left = Left {
        begun: begun.text().map_err(Problem::failed)?,
        going: going.clone(),
    };
    let kept = BegunSignIn {
        id,
        state: begun.by().0,
        login,
        sealed: app.seal(login.id, id, &left)?,
    };
    let kept = app
        .storage
        .begin_outside_sign_in(&kept, here.from, now)
        .await;
    kept.map_err(Problem::stored::<S>)?;
    Ok(Redirect::to(to.as_str()).into_response())
}

/// Somebody who set off to sign in is back at the return address of `login`.
pub async fn comes<S: Storage, O: Sends>(
    app: &App<S>,
    here: &Here,
    others: &Others<O>,
    begun: BegunSignIn,
    returned: Returned,
    now: OffsetDateTime,
) -> Result<Response, Problem> {
    let (login, set_off_at) = (begun.login, begun.set_off_at());
    let Some(way) = app.way_as_it_was(login).await? else {
        return over(here, Fault::Over);
    };
    let left: Left = app.unseal(login.id, begun.id, begun.sealed)?;
    let going = left.going;
    let Some(there) = here.as_browser(going.browser) else {
        return over(here, Fault::AnotherBrowser);
    };
    let to = ToApp::of(app, &there, &way, &going.asked).await?;
    let called = called(&way, to.as_ref());
    let failed = |why: NotSaid| not_in(app, here, &called, Some(&going), why.into());
    let Some(Ok(used)) = whole(app, here, way.organization, &way.login)? else {
        return over(here, Fault::Over);
    };
    let said = said(
        &there,
        others,
        of_way(here, &way),
        &used,
        &left.begun,
        returned,
        now,
    )
    .await;
    let said = match said {
        Ok(Ok(said)) => said,
        Ok(Err(why)) => return failed(why).await,
        // This is the browser that set off, so it may be told where that was going.
        Err(problem) => return busy(problem, here, login.id, Some(&going)),
    };
    let account = OutsideAccount {
        issuer: said.who().issuer().to_owned(),
        subject: said.who().subject().to_owned(),
        by_saml: false,
        signed_by: None,
    };
    // Their clock can be behind ours, and they did it after they set off.
    let signed_in_at = said.signed_in_at().map(|at| at.max(set_off_at));
    let came = || Came::of(&said, going.clone());
    let who = CameAs {
        account: &account,
        signed_in_at,
        may_replace: false,
    };
    let (page, is_in) = came_in(app, (here, &there), &way, &going, to, who, came).await?;
    if is_in {
        others.let_in(of_way(here, &way));
    }
    Ok(page)
}

/// Signs in whoever is known by this account, or asks whose it is. `there` is the browser as it set off, whose cookie
/// can be an app's request's own and gone soon. `came` is asked only where nobody is signed in by it at once. With the
/// answer goes whether they are signed in.
pub async fn came_in<S: Storage>(
    app: &App<S>,
    (here, there): (&Here, &Here),
    way: &OutsideWay,
    going: &Going,
    to: Option<ToApp>,
    who: CameAs<'_>,
    came: impl FnOnce() -> Result<Came, Fault>,
) -> Result<(Response, bool), Problem> {
    let CameAs {
        account,
        signed_in_at,
        may_replace,
    } = who;
    let login = way.proves();
    let now = OffsetDateTime::now_utc();
    let of_app = to.as_ref().map(ToApp::at);
    let known = match of_app {
        // What it says to the login's own organization counts for nothing at the customer that they go in through.
        Some(AtApp { named: Some(_), .. }) => None,
        _ => {
            let known = app.storage.person_of_account(login, account, now).await;
            let known = known.map_err(Problem::stored::<S>)?;
            known.map(|(person, version)| (person, version, login))
        }
    };
    let known = match (known, of_app) {
        (None, Some(at)) => {
            let at_app = app.storage.person_at_app(login, account, at, now).await;
            match at_app.map_err(Problem::stored::<S>)? {
                Some(one) => match one.takes {
                    Some(taken) => Some((one.person, one.version, taken)),
                    None => {
                        let page = taken_by_none(here, &called(way, to.as_ref()), going)?;
                        return Ok((page, false));
                    }
                },
                None => None,
            }
        }
        (known, _) => known,
    };
    let Some((person, version, by)) = known else {
        let page = match came() {
            Ok(came) => waits(app, here, login, &Came { to, ..came }).await?,
            Err(fault) => {
                let called = called(way, to.as_ref());
                not_in(app, here, &called, Some(going), fault.into()).await?
            }
        };
        return Ok((page, false));
    };
    let open = there.session(app).await?;
    if !may_replace && open.is_some_and(|open| open.person != person) {
        let came = came().unwrap_or_else(|_| Came::by_id(account, going.clone()));
        let came = Came {
            to,
            instead: Some(Instead::from(now, signed_in_at)),
            ..came
        };
        return Ok((waits(app, here, login, &came).await?, false));
    }
    let is_taken = by.taken_from().is_some();
    // That it was asked for is sealed with what was sent, and nobody comes back without it then. Nobody is sent to Google
    // or GitHub for it: they do not say.
    let by = JustShown {
        anew_at: going.asked.asks_anew().and(signed_in_at),
        ..JustShown::new(SignedInBy::OutsideLogin(by), version)
    };
    let shown = there.shown(app, person, by, None, now).await?;
    let why = match shown {
        Ok(cookie) => {
            // Before they have the cookie, so that nobody is in of whom the log does not say it.
            if let Some(signed) = account.signed_by {
                let noted = app.storage.outside_login_used(login, person, signed);
                noted.await.map_err(Problem::stored::<S>)?;
            }
            let onward = app.goes_to(there, &going.asked).await?;
            // After a form a page of ours goes on, and after the link that they came by nothing has to.
            let on = match may_replace {
                true => onward.answer_with(app, there, cookie).await?,
                false => with_cookie(&onward.to, cookie),
            };
            return Ok((on, true));
        }
        Err(why) => why,
    };
    let page = match why {
        SignInRefusal::OutsideLoginChanged => over(here, Fault::Over)?,
        // They have left the customer in this very moment.
        SignInRefusal::NotAMember if is_taken => over(here, Fault::Over)?,
        SignInRefusal::NotAMember => {
            // Whether it is theirs, and brings them back, is looked at on the page that this leads to.
            if new::invited_to(app, here, way, going).await?.is_some()
                && let Ok(came) = came()
            {
                waits(app, here, login, &came).await?
            } else {
                let reference = noted(app, login, person).await?;
                let detail = format!(
                    "If that is wrong, ask an admin there to invite you, and open the link of that invitation. If you had only this account here, choose \"Join with {}\" there. If you had anything else, such as a passkey, sign in there with that.",
                    way.login.settings.title
                );
                let page = belongs_no_more(here, &way.place, going, detail, Some(reference));
                show_as(StatusCode::FORBIDDEN, &page)?
            }
        }
        why => return Err(app.no_session(here, person, why).await?),
    };
    Ok((page, false))
}

/// Writes down that somebody was not let in, and gives the number to ask by. Whoever can do something about it is an
/// admin there, so it is that organization's log that has it.
async fn noted<S: Storage>(
    app: &App<S>,
    login: OutsideLogin,
    person: PersonId,
) -> Result<String, Problem> {
    let reference = new_reference().map_err(Problem::failed)?;
    let noted = app.storage.outside_login_refused(login, person, &reference);
    noted.await.map_err(Problem::stored::<S>)?;
    Ok(reference)
}

/// What brings back somebody whom the account alone does not, also with an invitation.
fn without_the_account<S: Storage>(app: &App<S>, here: &Here, login: &str) -> String {
    let or_by_code = if app.sends_mail && here.site.takes.email_code {
        " or by a code to your email address"
    } else {
        ""
    };
    format!(
        "If that is wrong, ask an admin there to invite you at the address that you had there, and open the link of that invitation. If you had anything else, such as a passkey, sign in there with that{or_by_code}. If you cannot, you can join there as somebody new. An app may not know you from before then, and this account does not sign you in: use another {login} account, or something of your own where they take that. If they take nothing else, an admin there can change that."
    )
}

/// For whoever is known by the account at customers of the app that do not take it, or not where they go in.
fn taken_by_none(here: &Here, way: &OutsideWay, going: &Going) -> Result<Response, Problem> {
    let (login, place) = (&way.login.settings.title, &way.place);
    let page = NotInPage {
        frame: Frame::of(here),
        title: format!("{login} does not sign you in there"),
        detail: format!(
            "You are known by this account. But the organization that you open {place} through does not let its people in by {login}, or you do not belong to it any more. Sign in another way, or ask an admin there."
        ),
        reference: None,
        again: None,
        another_way: Some(going.another_way(here)),
    };
    show_as(StatusCode::FORBIDDEN, &page)
}

/// For whoever belonged there, and does not any more.
fn belongs_no_more(
    here: &Here,
    place: &str,
    going: &Going,
    detail: String,
    reference: Option<String>,
) -> NotInPage {
    NotInPage {
        frame: Frame::of(here),
        title: format!("You do not belong to {place} any more"),
        detail,
        reference,
        again: None,
        another_way: Some(going.another_way(here)),
    }
}

/// Keeps an account that nobody here is known by, and leads on to the page about it: this address has a code in it.
async fn waits<S: Storage>(
    app: &App<S>,
    here: &Here,
    login: OutsideLogin,
    came: &Came,
) -> Result<Response, Problem> {
    let id = Uuid::now_v7();
    let unknown = UnknownAccount {
        id,
        browser: here.browser(),
        login,
        sealed: app.seal(login.id, id, came)?,
    };
    let now = OffsetDateTime::now_utc();
    let kept = app.storage.keep_unknown_account(&unknown, here.from, now);
    kept.await.map_err(Problem::stored::<S>)?;
    Ok(Redirect::to(&here.link(&format!("{ACCOUNT}/{id}"))).into_response())
}

/// An account that waits in this browser.
struct Waiting {
    here: Here,
    unknown: UnknownAccount,
    came: Came,
    way: OutsideWay,
}

/// One that nobody here is known by. What waits for a yes alone is none.
async fn waiting<S: Storage>(app: &App<S>, here: Here, id: &str) -> Result<Waiting, Problem> {
    let is = any_waiting(app, here, id).await?;
    match is.came.instead {
        None => Ok(is),
        Some(_) => Err((&ACCOUNT_OVER).into()),
    }
}

/// One that waits for a yes to take the place of whoever is signed in.
async fn waiting_instead<S: Storage>(
    app: &App<S>,
    here: Here,
    id: &str,
) -> Result<(Waiting, Instead), Problem> {
    let is = any_waiting(app, here, id).await?;
    match is.came.instead {
        Some(instead) => Ok((is, instead)),
        None => Err((&ACCOUNT_OVER).into()),
    }
}

async fn any_waiting<S: Storage>(app: &App<S>, here: Here, id: &str) -> Result<Waiting, Problem> {
    app.may_try(here.attempt(Try::SignInBegun, None)).await?;
    let is_over = || Problem::from(&ACCOUNT_OVER);
    let id = Uuid::try_parse(id).map_err(|_| is_over())?;
    let found = app.storage.unknown_account(id, OffsetDateTime::now_utc());
    let found = found.await.map_err(Problem::stored::<S>)?;
    let unknown = found.ok_or_else(is_over)?;
    let here = here.as_browser(unknown.browser).ok_or_else(is_over)?;
    let way = app.way_as_it_was(unknown.login).await?;
    let way = way.ok_or_else(is_over)?;
    let mut came: Came = app.unseal(unknown.login.id, id, unknown.sealed.clone())?;
    // It can have been closed since.
    came.to = came.to.filter(|to| way.for_customers_of(to.app).is_some());
    let now = OffsetDateTime::now_utc();
    if came.instead.is_some_and(|instead| !instead.is_open(now)) {
        return Err(is_over());
    }
    Ok(Waiting {
        here,
        unknown,
        came,
        way,
    })
}

/// Where an account counts for somebody, once it is connected.
enum Counts {
    /// At the organization that has set up the login.
    AtItsOwn,
    /// At a customer of the app, as it is called.
    AtCustomer(String, OrganizationId),
    Nowhere,
}

impl Waiting {
    fn path(&self) -> String {
        format!("{ACCOUNT}/{}", self.unknown.id)
    }

    fn called(&self) -> OutsideWay {
        called(&self.way, self.came.to.as_ref())
    }

    async fn counts_for<S: Storage>(
        &self,
        app: &App<S>,
        person: PersonId,
    ) -> Result<Counts, Problem> {
        let stored = Problem::stored::<S>;
        let to = self.came.to.as_ref();
        if to.is_none_or(|to| to.named.is_none()) {
            let means = app.storage.own_means(person).await.map_err(stored)?;
            let mut belongs_to = means.belongs_to.iter();
            if belongs_to.any(|row| row.organization == self.way.organization) {
                return Ok(Counts::AtItsOwn);
            }
        }
        let Some(to) = to else {
            return Ok(Counts::Nowhere);
        };
        let customer = app
            .storage
            .customer_of(person, self.unknown.login, to.at())
            .await
            .map_err(stored)?;
        Ok(match customer {
            Some((title, taken)) => Counts::AtCustomer(title, taken.organization()),
            None => Counts::Nowhere,
        })
    }

    fn counts_at(&self, counts: &Counts) -> Option<OrganizationId> {
        match counts {
            Counts::AtItsOwn => Some(self.way.organization),
            Counts::AtCustomer(_, customer) => Some(*customer),
            Counts::Nowhere => None,
        }
    }

    /// Where somebody goes who is new, and brings the account where they are taken in with it.
    async fn new_at<S: Storage>(&self, app: &App<S>) -> Result<Option<String>, Problem> {
        if let Some(to) = &self.came.to {
            let asked = crate::sign_up::only_the_way(&self.came.going.asked);
            let takes = app.storage.takes_people(to.app).await;
            let takes = takes.map_err(Problem::stored::<S>)?;
            let takes = takes.filter(|takes| app.sends_mail && asked.lets_in_through(&takes.into));
            if let Some(takes) = takes {
                let login = self.unknown.login;
                let brings = takes_it(app, &takes.into, login).await?;
                let asked = Asked {
                    account: brings.then_some(self.unknown.id),
                    ..asked
                };
                return Ok(Some(
                    self.here.link(&format!("{}&new", asked.at("/sign-up"))),
                ));
            }
            if to.named.is_some() {
                return Ok(None);
            }
        }
        let new = new::takes_new(app, &self.way);
        Ok(new.then(|| self.here.link(&format!("{}/new", self.path()))))
    }

    /// The browser as it set off. The cookie that an app's request had can be gone by now.
    fn there(&self) -> Here {
        let there = self.here.as_browser(self.came.going.browser);
        there.unwrap_or_else(|| self.here.clone())
    }

    /// Asks whoever is signed in. Once nobody is there is nothing to ask, and they go there again.
    async fn asks_whoever_is_in<S: Storage>(&self, app: &App<S>) -> Result<Response, Problem> {
        let Some(session) = self.here.session(app).await? else {
            let again = self.came.going.again(&self.here, self.unknown.login.id);
            return Ok(Redirect::to(&again).into_response());
        };
        let means = app.storage.own_means(session.person).await;
        let means = means.map_err(Problem::stored::<S>)?;
        show(&InsteadPage {
            frame: Frame::of(&self.here),
            at: self.here.link(&self.path()),
            login: self.called().login.settings.title,
            called: self.came.called.clone(),
            name_there: self.came.name.clone(),
            name: means.name,
            session: session.id.as_uuid().to_string(),
        })
    }

    /// Uses it up. Of two at once, one has it.
    async fn take<S: Storage>(&self, app: &App<S>) -> Result<(), Problem> {
        let now = OffsetDateTime::now_utc();
        let taken = app.storage.take_unknown_account(&self.unknown, now).await;
        if taken.map_err(Problem::stored::<S>)? {
            Ok(())
        } else {
            Err((&ACCOUNT_OVER).into())
        }
    }

    /// Sends them to show who they are, and back.
    async fn first_shows<S: Storage>(&self, app: &App<S>, path: &str) -> Result<Response, Problem> {
        let back = self.path();
        let id = app.comes_back(&self.here, &back, "{}".to_owned()).await?;
        let to = onward(path, id, None);
        Ok(Redirect::to(&self.here.link(&to)).into_response())
    }
}

/// Whoever has just shown by means of their own who they are is asked whether it is theirs. To everybody else the page
/// says that nobody is known by it, and nothing was looked up to say so.
async fn account<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<String>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    let is = any_waiting(&app, here, &id).await?;
    if is.came.instead.is_some() {
        return is.asks_whoever_is_in(&app).await;
    }
    let fresh = who_is_fresh(&app, &is.here).await?;
    // Whoever opened a link and went there from its page has said that they are new, until they come back from a
    // sign-in: that names the request by which they do.
    let has_signed_in = fresh.is_ok() && Asked::of(asked).request.is_some();
    let invited = new::invited_way(&app, &is).await?;
    if let Some(to) = invited.as_ref().filter(|_| !has_signed_in) {
        return Ok(Redirect::to(to).into_response());
    }
    let (frame, at) = (Frame::of(&is.here), is.here.link(&is.path()));
    let called = is.called();
    let (login, place) = (called.login.settings.title, called.place);
    let Ok((session, _)) = fresh else {
        let another = is
            .came
            .going
            .again_by_another(&is.here, is.unknown.login.id);
        let new_at = is.new_at(&app).await?;
        return show(&UnknownPage {
            frame,
            at,
            login,
            place,
            called: is.came.called,
            name_there: is.came.name,
            is_unverified: is.came.is_unverified,
            another,
            new_at,
        });
    };
    let means = app.storage.own_means(session.person).await;
    let means = means.map_err(Problem::stored::<S>)?;
    let counts = is.counts_for(&app, session.person).await?;
    let counts_at = is.counts_at(&counts);
    if counts_at.is_none() && invited.is_some() {
        // The invitation is theirs to take as who they are.
        let onward = app.goes_to(&is.there(), &is.came.going.asked).await?;
        return Ok(Redirect::to(&onward.to).into_response());
    }
    let (place, of_app) = match counts {
        // Its people know it by the names that it has there.
        Counts::AtItsOwn => (is.way.place.clone(), None),
        Counts::AtCustomer(title, _) => (title, Some(place)),
        Counts::Nowhere => (place, is.came.to.as_ref().map(|to| to.title.clone())),
    };
    show(&ConnectPage {
        frame,
        at,
        login,
        place,
        app: of_app,
        called: is.came.called,
        name_there: is.came.name,
        is_unverified: is.came.is_unverified,
        counts_at,
        name: means.name,
        session: session.id.as_uuid().to_string(),
    })
}

/// Whether somebody new can bring an account of this login there. One that they make begins with rules that take it.
async fn takes_it<S: Storage>(
    app: &App<S>,
    into: &GoesInto,
    login: OutsideLogin,
) -> Result<bool, Problem> {
    let Some((there, _)) = into.there() else {
        return Ok(true);
    };
    let takes = app.storage.customer_takes(there, login).await;
    takes.map_err(Problem::stored::<S>)
}

/// An account that somebody new brings as they sign up to an app.
pub struct Brought {
    unknown: UnknownAccount,
    account: OutsideAccount,
    address: Option<String>,
    pub name: Option<String>,
    pub called: String,
    pub login: String,
}

impl Brought {
    /// It has to wait in this browser, for somebody on the way to an app to whose customers its login is open.
    pub async fn of<S: Storage>(
        app: &App<S>,
        here: &Here,
        asked: &Asked,
    ) -> Result<Option<Self>, Problem> {
        let Some(id) = asked.account else {
            return Ok(None);
        };
        let is = waiting(app, here.clone(), &id.to_string()).await?;
        if is.came.to.is_none() {
            return Err((&ACCOUNT_OVER).into());
        }
        Ok(Some(Self {
            login: is.called().login.settings.title,
            account: is.came.account(&is.way),
            address: is.came.address,
            name: is.came.name_there,
            called: is.came.called,
            unknown: is.unknown,
        }))
    }

    pub async fn is_taken<S: Storage>(
        &self,
        app: &App<S>,
        into: &GoesInto,
    ) -> Result<bool, Problem> {
        takes_it(app, into, self.unknown.login).await
    }

    pub fn address(&self) -> String {
        self.address.clone().unwrap_or_default()
    }

    pub fn brings(&self) -> ByAccount<'_> {
        ByAccount {
            unknown: &self.unknown,
            account: &self.account,
            address: self.address.as_deref(),
        }
    }
}

/// Where somebody goes who has shown that they are known, and came with an account.
pub fn account_at(id: Uuid) -> String {
    format!("{ACCOUNT}/{id}")
}

#[derive(Deserialize)]
pub struct Pressed {
    form: String,
    #[serde(default)]
    session: String,
    #[serde(default)]
    place: String,
}

/// For somebody who signs in here already, also as somebody else than who is signed in now.
async fn sign_in<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<String>,
    sent: Result<Form<Pressed>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let is = waiting(&app, here, &id).await?;
    let path = match who_is_fresh(&app, &is.here).await? {
        Ok(_) => SIGN_IN,
        Err(missing) => missing.page()?,
    };
    is.first_shows(&app, path).await
}

async fn connect<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<String>,
    sent: Result<Form<Pressed>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let is = waiting(&app, here, &id).await?;
    let session = is.here.session(&app).await?;
    let is_same = |session: Session| session.id.as_uuid().to_string() == sent.session;
    if !session.is_some_and(is_same) {
        return Err((&SOMEONE_ELSE).into());
    }
    let full = match fresh_to_change(&app, &is.here).await {
        Err(Problem::SignInAgain) => return is.first_shows(&app, SIGN_IN).await,
        fresh => fresh?,
    };
    let (account, address) = (is.came.account(&is.way), is.came.address.as_deref());
    let now = OffsetDateTime::now_utc();
    let counts = is.counts_for(&app, full.person()).await?;
    // Their yes was to one organization. Where it counts at another by now, or at none, the page says so.
    if is
        .counts_at(&counts)
        .is_none_or(|at| at.to_string() != sent.place)
    {
        return Ok(Redirect::to(&is.here.link(&is.path())).into_response());
    }
    let mut elses = &SOMEBODY_ELSES;
    let connected = match (counts, &is.came.to) {
        (Counts::AtCustomer(_, customer), Some(to)) => {
            elses = &SOMEBODY_ELSES_AT_APP;
            let at = AtApp {
                named: Some(customer),
                ..to.at()
            };
            let new = ByAccount {
                unknown: &is.unknown,
                account: &account,
                address,
            };
            app.storage.connect_at_customer(&full, new, at, now).await
        }
        _ => {
            app.storage
                .connect_account(&full, &is.unknown, &account, address, now)
                .await
        }
    };
    match connected.map_err(Problem::stored::<S>)? {
        Connected::Done => {}
        Connected::Over => return Err((&ACCOUNT_OVER).into()),
        // The page says so now.
        Connected::NotAMember => return Ok(Redirect::to(&is.here.link(&is.path())).into_response()),
        Connected::SomebodyElses => return Err(elses.into()),
        Connected::SessionOver => return is.first_shows(&app, SIGN_IN).await,
    }
    let there = is.there();
    let onward = app.goes_to(&there, &is.came.going.asked).await?;
    onward.answer(&app, &there).await
}

/// The yes: whoever is signed in is signed out, and the one who came is in.
pub async fn instead<S: Storage, O: Sends + Send + 'static>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Extension(others): Extension<std::sync::Arc<Others<O>>>,
    Part(id): Part<String>,
    sent: Result<Form<Pressed>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let (is, Instead { signed_in_at, .. }) = waiting_instead(&app, here, &id).await?;
    let session = is.here.session(&app).await?;
    let is_same = |session: Session| session.id.as_uuid().to_string() == sent.session;
    if !session.is_some_and(is_same) {
        // The page says who it is now.
        return Ok(Redirect::to(&is.here.link(&is.path())).into_response());
    }
    is.take(&app).await?;
    let there = is.there();
    let account = is.came.account(&is.way);
    let who = CameAs {
        account: &account,
        signed_in_at,
        may_replace: true,
    };
    let came = Came {
        instead: None,
        ..is.came
    };
    let (going, to) = (came.going.clone(), came.to.clone());
    let browsers = (&is.here, &there);
    let came_in = came_in(&app, browsers, &is.way, &going, to, who, || Ok(came));
    let (page, is_in) = came_in.await?;
    // A server by SAML has no turns.
    if is_in && is.way.login.settings.kind.saml().is_none() {
        others.let_in(of_way(&is.here, &is.way));
    }
    Ok(page)
}

/// The no: whoever is signed in goes on as they are, to where they were going.
async fn stay<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    Part(id): Part<String>,
    sent: Result<Form<Pressed>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    let (is, _) = waiting_instead(&app, here, &id).await?;
    is.take(&app).await?;
    let there = is.there();
    let onward = app.goes_to(&there, &is.came.going.asked).await?;
    onward.answer(&app, &there).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Refusal R60: whoever sits down at a browser later does not find a sign-in there that waits for a yes.
    #[test]
    fn a_question_is_open_no_longer_than_a_way_back() {
        let now = OffsetDateTime::now_utc();
        let instead = Instead::from(now, None);
        assert!(instead.is_open(now + BEGUN_LASTS - Duration::SECOND));
        assert!(!instead.is_open(now + BEGUN_LASTS));
    }

    /// It is theirs to mend, and the page says how. So it gets no number, and no admin reads of it.
    #[test]
    fn an_answer_by_saml_from_an_old_sign_in_is_for_whoever_came_to_mend() {
        let fault = FaultOf::SamlNotAnew;
        assert!(fault.whose() == Whose::Person && !fault.is_turned_away());
        assert_eq!(
            fault.to_string(),
            "The other server did not sign you in anew, as it was asked to. Sign out there and try again, or sign in here another way."
        );
    }
}
