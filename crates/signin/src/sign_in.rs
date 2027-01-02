//! Signing in with a passkey, going on to where someone was on their way to, and signing out.

use axum::extract::rejection::{FormRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::HeaderValue;
use axum::http::header::SET_COOKIE;
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Extension, Form};
use hallkeep_core::{
    AppId, FirstStep, GoesInto, JustShown, Mention, Next, OrganizationId, PendingRequest, PersonId,
    Proven, RequestId, Session, SetUp, SignInRefusal, SignedInBy, TakesPeople, Try, Visitor,
};
use hallkeep_keys::{TokenKind, new_reference};
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;
use webauthn_rs::prelude::PublicKeyCredential;

use crate::home::{Offered, page_of};
use crate::pages::{Frame, GoingOnPage, SignInPage, Way, show};
use crate::problem::Problem;
use crate::site::{Here, secret_value};
use crate::steps::{Answer, Nothing, Posted, Sent, Step, go};
use crate::{App, Storage};

/// A page about what someone signs in with. It asks for a sign-in from a moment ago, and they come back
/// to it. The name is in addresses, and one that is none of these is passed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    WaysIn,
    Passkey,
    Password,
    SecondStep,
    /// Whether the address is theirs that an organization shows.
    Address,
    /// Signing up to the app as who they are.
    SignUp,
}

impl Own {
    const ALL: [Self; 6] = [
        Self::WaysIn,
        Self::Passkey,
        Self::Password,
        Self::SecondStep,
        Self::Address,
        Self::SignUp,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::WaysIn => "ways-in",
            Self::Passkey => "passkey",
            Self::Password => "password",
            Self::SecondStep => "second-step",
            Self::Address => "address",
            Self::SignUp => "sign-up",
        }
    }

    pub fn path(self) -> &'static str {
        match self {
            Self::WaysIn => "/ways-in",
            Self::Passkey => "/passkeys/new",
            Self::Password => "/ways-in/password",
            Self::SecondStep => "/ways-in/second-step",
            Self::Address => "/address",
            Self::SignUp => "/sign-up",
        }
    }
}

/// What can be asked of a page in its address, and goes along from page to page until they are where
/// they were going. Anything else in it is passed over.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Asked {
    /// The id of a pending request. It is text here, so that one that is no id is none.
    #[serde(default)]
    pub request: Option<String>,
    /// The id of the organization that they chose to open the app through.
    #[serde(default)]
    pub through: Option<String>,
    /// That the app named that organization, so that it opens through no other.
    #[serde(default)]
    pub only: Option<String>,
    /// The page of their own that they go to first.
    #[serde(default)]
    pub then: Option<String>,
    /// That what they are on the way to asks for a new sign-in. Whoever takes it out is asked again.
    #[serde(default)]
    pub again: Option<String>,
    /// That they come from signing out.
    #[serde(default, rename = "signed-out")]
    pub signed_out: Option<String>,
    /// The account elsewhere that somebody new brings as they sign up. It waits in their browser.
    #[serde(default, deserialize_with = "an_id")]
    pub account: Option<Uuid>,
}

/// One that is no id is none.
fn an_id<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Uuid>, D::Error> {
    let text = Option::<String>::deserialize(from)?;
    Ok(text.and_then(|id| id.parse().ok()))
}

impl Asked {
    /// An address that cannot be read, such as one that names two requests, asks for nothing.
    pub fn of(read: Result<Query<Self>, QueryRejection>) -> Self {
        read.map(|Query(asked)| asked).unwrap_or_default()
    }

    /// One that is no id is of no organization, and so not a choice.
    pub fn through(&self) -> Option<OrganizationId> {
        self.through.as_deref().and_then(|id| id.parse().ok())
    }

    /// The organization that the app named, when it named one.
    pub fn named(&self) -> Option<OrganizationId> {
        self.only.as_ref().and_then(|_| self.through())
    }

    /// Whether the app opens to whoever comes in there: it named no other. One that they make it cannot have named.
    pub fn lets_in_through(&self, into: &GoesInto) -> bool {
        let there = into.there().map(|(id, _)| id);
        self.named().is_none_or(|named| there == Some(named))
    }

    fn request(&self) -> Option<RequestId> {
        self.request.as_deref().and_then(|id| id.parse().ok())
    }

    /// Since when they have to have signed in, where that is asked for.
    pub fn asks_anew(&self) -> Option<OffsetDateTime> {
        self.again.as_ref()?;
        self.request().map(|request| request.made_at())
    }

    /// The same, without asking for a new sign-in.
    pub fn at_any_time(&self) -> Self {
        Self {
            again: None,
            ..self.clone()
        }
    }

    pub fn own(&self) -> Option<Own> {
        let name = self.then.as_deref()?;
        Own::ALL.into_iter().find(|own| own.name() == name)
    }

    /// The same, by way of a page of their own.
    pub fn by_way_of(&self, own: Own) -> Self {
        Self {
            then: Some(own.name().to_owned()),
            ..self.clone()
        }
    }

    /// The same for that page itself.
    pub fn without_own(self) -> Self {
        Self { then: None, ..self }
    }

    /// Whether they were going anywhere. An organization alone is only what a page of their own is about.
    pub fn is_on_the_way(&self) -> bool {
        self.request().is_some() || self.own().is_some()
    }

    /// For the hidden fields of a form. Only what could be read is in it.
    pub fn fields(&self) -> Vec<(&'static str, String)> {
        let request = self.request().map(|id| ("request", id.to_string()));
        let through = self.through().map(|id| ("through", id.to_string()));
        let only = self.named().map(|_| ("only", "1".to_owned()));
        let then = self.own().map(|own| ("then", own.name().to_owned()));
        let account = self.account.map(|id| ("account", id.to_string()));
        let again = self.asks_anew().map(|_| ("again", "1".to_owned()));
        [request, through, only, then, account, again]
            .into_iter()
            .flatten()
            .collect()
    }

    /// A path of this server with all of this in it.
    pub fn at(&self, path: &str) -> String {
        let fields = self.fields();
        let fields: Vec<_> = fields
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        if fields.is_empty() {
            path.to_owned()
        } else {
            format!("{path}?{}", fields.join("&"))
        }
    }
}

/// The way to where someone was going, with the organization that they chose to go through.
pub fn onward(path: &str, request: RequestId, through: Option<OrganizationId>) -> String {
    let through = through.map(|id| format!("&through={id}"));
    let and = if path.contains('?') { '&' } else { '?' };
    format!(
        "{path}{and}request={request}{}",
        through.unwrap_or_default()
    )
}

/// Where someone goes on to.
pub struct Onward {
    pub to: String,
    /// The app that it leads to.
    app: Option<Mention<AppId>>,
}

impl Onward {
    /// To a page of this server.
    pub fn here(to: String) -> Self {
        Self { to, app: None }
    }

    /// On with a pending request.
    pub fn with(
        here: &Here,
        id: RequestId,
        request: PendingRequest,
        through: Option<OrganizationId>,
    ) -> Self {
        Self {
            to: here.link(&onward(&request.continue_at, id, through)),
            app: request.app,
        }
    }

    /// The answer to a form. `form-action` in our policy holds for every address that a form's answer leads to,
    /// and browsers stop at the app's without a word. So a page of ours goes on to an app by itself.
    pub async fn answer<S: Storage>(self, app: &App<S>, here: &Here) -> Result<Response, Problem> {
        let Self { to, app: for_app } = self;
        match for_app {
            None => Ok(Redirect::to(&to).into_response()),
            Some(for_app) => {
                let way = app.named(Some(&for_app)).await?;
                show(&GoingOnPage {
                    frame: Frame::of(here).on(way),
                    app: for_app.title,
                    to,
                })
            }
        }
    }

    /// The same, with the session's cookie.
    pub async fn answer_with<S: Storage>(
        self,
        app: &App<S>,
        here: &Here,
        cookie: HeaderValue,
    ) -> Result<Response, Problem> {
        let mut response = self.answer(app, here).await?;
        response.headers_mut().append(SET_COOKIE, cookie);
        Ok(response)
    }
}

impl<S: Storage> App<S> {
    /// The pending request that is named, if it is this browser's.
    pub async fn request(
        &self,
        here: &Here,
        asked: Option<&str>,
    ) -> Result<Option<(RequestId, PendingRequest)>, Problem> {
        let Some(id) = asked.and_then(|id| id.parse().ok()) else {
            return Ok(None);
        };
        let now = OffsetDateTime::now_utc();
        let found = self.storage.request(id, here.browser(), now).await;
        Ok(found
            .map_err(Problem::stored::<S>)?
            .map(|request| (id, request)))
    }

    /// Keeps where someone comes back to once they have signed in. That page finds `data` in the request.
    pub async fn comes_back(
        &self,
        here: &Here,
        continue_at: &str,
        data: String,
    ) -> Result<RequestId, Problem> {
        self.may_try(here.attempt(Try::SignInBegun, None)).await?;
        let back = PendingRequest {
            app: None,
            continue_at: continue_at.to_owned(),
            data,
        };
        let now = OffsetDateTime::now_utc();
        let visitor = Visitor {
            browser: here.browser(),
            also: &[],
            from: here.from,
            person: here.session(self).await?.map(|session| session.person),
        };
        let kept = self.storage.keep_request(visitor, &back, now);
        kept.await.map_err(Problem::stored::<S>)
    }

    /// Where somebody new gets into the app by signing up. Not where the app names another organization than
    /// the one that they would come into: they would have signed up, and be turned away.
    pub async fn takes_new(
        &self,
        app: AppId,
        asked: &Asked,
    ) -> Result<Option<TakesPeople>, Problem> {
        let takes = self.storage.takes_people(app).await;
        let takes = takes.map_err(Problem::stored::<S>)?;
        Ok(takes.filter(|takes| asked.lets_in_through(&takes.into)))
    }

    /// What a page on the way to `app` shows of it. Nothing where there is no app.
    pub async fn named(&self, app: Option<&Mention<AppId>>) -> Result<Way, Problem> {
        let Some(app) = app else {
            return Ok(Way::default());
        };
        let of = self.storage.of_app(app.id).await;
        let of = of.map_err(Problem::stored::<S>)?;
        Ok(Way::to(&app.title, of))
    }

    /// The same for a page that is on the way somewhere: the app of the request that it is a step of.
    /// Nothing on the way to a page of Hallkeep's own.
    pub async fn on_the_way(&self, here: &Here, asked: &Asked) -> Result<Way, Problem> {
        let app = self.app_asked_for(here, asked).await?;
        self.named(app.as_ref()).await
    }

    /// The same for a page that signs somebody in.
    pub async fn at_sign_in(&self, here: &Here, asked: &Asked) -> Result<Way, Problem> {
        let app = self.app_asked_for(here, asked).await?;
        self.signing_in_to(app.as_ref()).await
    }

    async fn app_asked_for(
        &self,
        here: &Here,
        asked: &Asked,
    ) -> Result<Option<Mention<AppId>>, Problem> {
        if asked.own().is_some() {
            return Ok(None);
        }
        let found = self.request(here, asked.request.as_deref()).await?;
        Ok(found.and_then(|(_, request)| request.app))
    }

    /// The way of a page that signs somebody in to `app`. With no app it looks as the only organization
    /// does. An app of which nothing is said, as its organization has ended, takes no other's look.
    pub async fn signing_in_to(&self, app: Option<&Mention<AppId>>) -> Result<Way, Problem> {
        let mut way = self.named(app).await?;
        if app.is_none() {
            let only = self.storage.only_look().await;
            (way.owner, way.look) = only.map_err(Problem::stored::<S>)?;
        }
        Ok(way)
    }

    /// Where someone goes once they have shown what they were asked for.
    pub async fn goes_to(&self, here: &Here, asked: &Asked) -> Result<Onward, Problem> {
        if let Some(own) = asked.own() {
            let rest = Asked {
                then: None,
                ..asked.clone()
            };
            return Ok(Onward::here(here.link(&rest.at(own.path()))));
        }
        Ok(match self.request(here, asked.request.as_deref()).await? {
            Some((id, request)) => Onward::with(here, id, request, asked.through()),
            None => Onward::here(here.link("/")),
        })
    }

    /// What the outside login is called that they came by last, as its button calls it. None when it is off by now.
    /// Nobody learns anything new by it: it is the login of this very session.
    async fn came_by(&self, session: &Session) -> Result<Option<String>, Problem> {
        let logins = session
            .proofs
            .iter()
            .filter_map(|proof| match proof.proven {
                Proven::SignIn(SignedInBy::OutsideLogin(by)) => Some((proof.at, by)),
                _ => None,
            });
        let Some((_, by)) = logins.max_by_key(|(at, _)| *at) else {
            return Ok(None);
        };
        // Whose login it is says nothing to a customer.
        if let Some(server) = by.taken_from() {
            return Ok(Some(server.name().to_owned()));
        }
        let way = self.way(by.id).await?;
        Ok(way.map(|way| way.login.settings.title))
    }

    /// Writes a refused sign-in down, and gives the number it is found by.
    pub async fn refused(
        &self,
        person: Option<PersonId>,
        why: SignInRefusal,
    ) -> Result<String, Problem> {
        let reference = new_reference().map_err(Problem::failed)?;
        let noted = self.storage.sign_in_refused(person, why, &reference);
        noted.await.map_err(Problem::stored::<S>)?;
        Ok(reference)
    }

    /// Someone with something that worked is refused for being disabled, or because it was taken away or
    /// replaced in that moment.
    pub async fn no_session(
        &self,
        here: &Here,
        person: PersonId,
        why: SignInRefusal,
    ) -> Result<Problem, Problem> {
        let reference = self.refused(Some(person), why).await?;
        Ok(match why {
            SignInRefusal::PersonDisabled | SignInRefusal::NotAMember => {
                Problem::PersonDisabled { reference }
            }
            _ => self.first_step_over(here).await?,
        })
    }

    /// Goes on with someone whose password or code by mail was right. Whoever has a second step is asked
    /// for it before there is any session, whatever they were on the way to.
    pub async fn first_shown(
        &self,
        here: &Here,
        person: PersonId,
        by: JustShown<SignedInBy>,
        asked: &Asked,
    ) -> Result<Response, Problem> {
        let now = OffsetDateTime::now_utc();
        let has = self.storage.has(person).await;
        if !has.map_err(Problem::stored::<S>)?.second_step {
            return self.all_shown(here, person, by, None, now, asked).await;
        }
        let step = FirstStep {
            person,
            by: by.what,
            proven_at: now,
            version: by.version,
            request: asked.request(),
            through: asked.through(),
        };
        let kept = self.storage.keep_first_step(here.browser(), &step, now);
        let id = kept.await.map_err(Problem::stored::<S>)?;
        let next = asked.at(&format!("/sign-in/second-step/{id}"));
        Ok(Redirect::to(&here.link(&next)).into_response())
    }

    /// Signs someone in who has shown all they were asked for, the first of it at `at`.
    pub async fn all_shown(
        &self,
        here: &Here,
        person: PersonId,
        by: JustShown<SignedInBy>,
        second: Option<hallkeep_core::SecondStep>,
        at: OffsetDateTime,
        asked: &Asked,
    ) -> Result<Response, Problem> {
        let shown = here.shown(self, person, by, second, at);
        let cookie = match shown.await? {
            Ok(cookie) => cookie,
            Err(why) => return Err(self.no_session(here, person, why).await?),
        };
        let onward = self.goes_to(here, asked).await?;
        onward.answer_with(self, here, cookie).await
    }
}

/// Goes on to another page, with the session's cookie. 303, so that the browser does not send the form
/// on (refusal R8).
pub fn with_cookie(to: &str, cookie: HeaderValue) -> Response {
    let mut response = Redirect::to(to).into_response();
    response.headers_mut().append(SET_COOKIE, cookie);
    response
}

pub async fn page<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    asked: Result<Query<Asked>, QueryRejection>,
) -> Result<Response, Problem> {
    shown(&app, &here, Frame::of(&here), Asked::of(asked)).await
}

pub async fn page_again<S: Storage>(
    State(app): State<App<S>>,
    Posted(here, asked, Nothing {}): Posted<Nothing>,
) -> Result<Response, Problem> {
    shown(&app, &here, Frame::without_script(&here), asked).await
}

async fn shown<S: Storage>(
    app: &App<S>,
    here: &Here,
    frame: Frame,
    asked: Asked,
) -> Result<Response, Problem> {
    let request = app.request(here, asked.request.as_deref()).await?;
    let session = here.session(app).await?;
    // Whoever is on the way to something is asked although they are signed in: it was not enough.
    if request.is_none() && asked.own().is_none() && session.is_some() {
        return Ok(Redirect::to(&here.link("/")).into_response());
    }
    let (name, offered) = match &session {
        Some(session) => {
            let means = app.storage.own_means(session.person).await;
            let means = means.map_err(Problem::stored::<S>)?;
            let request = request.as_ref().map(|(_, request)| request);
            let offered = app.offered(session, &means, &asked, request).await?;
            (Some(means.name), offered)
        }
        None => (None, None),
    };
    // Of anybody else nothing is known, so they may have either.
    let offered = offered.unwrap_or(Offered {
        ways: here.site.takes,
        instead: None,
        has_passkey: true,
        has_password: true,
        or_new_passkey: false,
    });
    let ways = offered.ways;
    let request_now = request.as_ref().map(|(_, request)| request);
    let asked = Asked {
        request: request.as_ref().map(|(id, _)| id.to_string()),
        ..asked
    };
    // The app sent them back although they have shown something of their own since it asked. That can be because the
    // one login that counts there is outside, and only then it stands in place of what they have.
    let wanted_by = match (&request, &session) {
        (Some((id, request)), Some(session))
            if request.app.is_some()
                && offered.instead.is_none()
                && session
                    .last_shown(true)
                    .is_some_and(|own| own >= id.made_at()) =>
        {
            app.wants_outside(session, &asked, request, id.made_at())
                .await?
        }
        _ => None,
    };
    let is_shown = wanted_by.is_some();
    let outside = app
        .outside_ways(here, &asked, request_now, session.as_ref(), wanted_by)
        .await?;
    let on_the_way_to = request.and_then(|(_, request)| request.app);
    // Whoever is signed in is offered it on the page that turns them away.
    let takes_new = match &on_the_way_to {
        Some(to) if session.is_none() && app.sends_mail => {
            app.takes_new(to.id, &asked).await?.is_some()
        }
        _ => false,
    };
    let way = app.signing_in_to(on_the_way_to.as_ref()).await?;
    let by_outside = session.as_ref().filter(|one| !one.has_own_sign_in());
    let by_outside = match by_outside.filter(|_| on_the_way_to.is_none()) {
        Some(session) => Some(app.came_by(session).await?),
        None => None,
    };
    show(&SignInPage {
        takes_own: by_outside,
        frame: frame.on(way),
        app: on_the_way_to.map(|app| app.title),
        takes_new,
        preview: false,
        signed_out: asked.signed_out.is_some(),
        name,
        has_passkey: offered.has_passkey,
        has_password: offered.has_password,
        new_passkey: offered
            .or_new_passkey
            .then(|| here.link(&asked.at(page_of(Next::SetUp(SetUp::Passkey))))),
        instead: offered
            .instead
            .map(|next| (next, here.link(&asked.at(page_of(next))))),
        outside: outside.lead,
        without_time: outside.without_time,
        is_shown,
        takes_password: here.site.takes.password && ways.password,
        takes_code: here.site.takes.email_code && ways.email_code && app.sends_mail,
        asked,
    })
}

pub async fn start<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, asked): Sent<Asked>,
) -> Result<Response, Problem> {
    app.may_try(here.attempt(Try::PasskeyAsked, None)).await?;
    let request = app.request(&here, asked.request.as_deref()).await?;
    let (options, state) = here.site.passkeys.ask()?;
    let step = Step::SignIn {
        state,
        request: request.map(|(id, _)| id),
        through: asked.through(),
        then: asked.own().map(|own| own.name().to_owned()),
    };
    app.ask(&here, &step, options).await
}

/// Someone nobody knows and someone whose passkey fails go through the same steps, and get the same
/// answer (refusal R13).
pub async fn finish<S: Storage>(
    State(app): State<App<S>>,
    Sent(here, answer): Sent<Answer<PublicKeyCredential>>,
) -> Result<Response, Problem> {
    let id = answer.credential.get_credential_id();
    let attempt = here.attempt(Try::PasskeyAnswered, Some(id));
    app.may_try(attempt).await?;
    let step = app.step(&here, answer.step).await?;
    let Step::SignIn {
        state,
        request,
        through,
        then,
    } = step
    else {
        return Err(Problem::StepOver);
    };
    let credential = &answer.credential;
    // The passkey holds whose it is. What does not is held against the id zero, which nobody has.
    let named = credential.get_user_unique_id();
    let named = named.and_then(|id| Uuid::from_slice(id).ok());
    let person = PersonId::from_uuid(named.unwrap_or_default());
    let known = app.storage.passkey(person, &here.site.domain, id);
    let known = known.await.map_err(Problem::stored::<S>)?;
    let (known, version) = known.unzip();

    let checked = here
        .site
        .passkeys
        .check(credential, state, known.as_deref())?;
    let (Some(was), Some(becomes)) = (&known, checked) else {
        let (whose, why) = match known {
            Some(_) => (Some(person), SignInRefusal::PasskeyFailed),
            None => (None, SignInRefusal::PasskeyUnknown),
        };
        let reference = app.refused(whose, why).await?;
        return Err(Problem::PasskeyRefused { reference });
    };
    let now = OffsetDateTime::now_utc();
    let used = app.storage.passkey_used(person, id, was, &becomes, now);
    if !used.await.map_err(Problem::stored::<S>)? {
        return Err(Problem::StepOver);
    }

    app.storage.it_worked(attempt).await;

    let version = version.unwrap_or_default();
    let by = JustShown::with(SignedInBy::Passkey, version, id);
    let session = match here.start_session(&app, person, by).await? {
        Ok(session) => session,
        Err(why) => return Err(app.no_session(&here, person, why).await?),
    };
    let asked = Asked {
        request: request.map(|id| id.to_string()),
        through: through.map(|id| id.to_string()),
        then,
        ..Asked::default()
    };
    Ok(go(&app.goes_to(&here, &asked).await?.to, Some(session)))
}

#[derive(Deserialize)]
pub struct SignOut {
    form: String,
    /// Where they were going, for someone else to go on with.
    request: Option<String>,
    /// Sent when they came here to sign out, and go on to where the request says without signing in.
    back: Option<String>,
}

pub async fn out<S: Storage>(
    State(app): State<App<S>>,
    Extension(here): Extension<Here>,
    sent: Result<Form<SignOut>, FormRejection>,
) -> Result<Response, Problem> {
    let Form(sent) = sent.map_err(|_| Problem::Unreadable)?;
    let here = here.of_form(&sent.form).ok_or(Problem::PageOver)?;
    here.forget_typed();
    if let Some(found) = here.to_sign_out(&app).await? {
        let now = OffsetDateTime::now_utc();
        let ended = app.storage.end_session(found.person, found.session, now);
        ended.await.map_err(Problem::stored::<S>)?;
    }
    let to = match app.request(&here, sent.request.as_deref()).await? {
        Some((id, request)) if sent.back.is_some() => onward(&request.continue_at, id, None),
        // What one chose says nothing of whoever comes next.
        Some((id, _)) => onward("/sign-in", id, None),
        None => "/sign-in?signed-out".to_owned(),
    };
    let cleared = secret_value(&here.site.cookies.clear(TokenKind::Session))?;
    Ok(with_cookie(&here.link(&to), cleared))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_read_goes_along() {
        let (request, through) = (RequestId::new(), OrganizationId::new());
        let asked = Asked {
            request: Some(request.to_string()),
            through: Some(through.to_string()),
            only: Some("1".to_owned()),
            then: Some("password".to_owned()),
            again: Some("yes".to_owned()),
            signed_out: Some(String::new()),
            account: None,
        };
        let all = format!("/a?request={request}&through={through}&only=1&then=password&again=1");
        assert_eq!(asked.at("/a"), all);
        for made_up in [
            "//evil.example",
            "https://evil.example/ways-in",
            "/ways-in",
            "x&request=1",
            "",
        ] {
            let made_up = || Some(made_up.to_owned());
            let asked = Asked {
                request: made_up(),
                through: made_up(),
                only: made_up(),
                then: made_up(),
                again: made_up(),
                signed_out: None,
                account: None,
            };
            assert_eq!(asked.at("/a"), "/a");
            assert!(asked.fields().is_empty() && asked.own().is_none());
        }
    }
}
