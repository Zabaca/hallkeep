//! Where an app sends someone to sign in, and where they come back to when they have.

use axum::Extension;
use axum::extract::rejection::{QueryRejection, RawFormRejection};
use axum::extract::{Query, RawForm, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::{
    AppId, Attempt, CameAs, CameFrom, CodeIssued, ConnectedApp, Decision, Granted, Missing,
    NewCode, OrganizationId, PendingRequest, PersonId, REQUEST_LASTS, REQUESTS_OF_A_BROWSER,
    Reason, Refused, RequestFault, RequestId, Session, Try, Visitor, decide_access,
};
use hallkeep_keys::{Cookies, RandomToken, TokenKind, new_reference};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::claims::{BY_PASSKEY, how};
use crate::parameters::Parameters;
use crate::problem::{Failed, PageProblem, Wrong};
use crate::redirect::{Back, is_allowed};
use crate::wanted::{LONGEST_VALUE, PARAMETERS, Wanted};
use crate::{App, CODE_LASTS, CONTINUE, Pages, Storage};

/// What someone is asked who has an app through several organizations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choosing {
    /// The app's title.
    pub app: String,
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

/// What an app asked for, as far as it was understood. This is what is kept while the person signs
/// in, and never what was sent, which anyone can make long.
#[derive(Clone, Serialize, Deserialize)]
struct Asked {
    client_id: String,
    address: String,
    state: Option<String>,
    wanted: Wanted,
    #[serde(with = "time::serde::timestamp::microseconds")]
    at: OffsetDateTime,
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
    request: RequestId,
    /// The hash of the cookie it was found with.
    browser: [u8; 32],
    through: Option<OrganizationId>,
    /// Whether they were asked for their address, and go on without it.
    without_address: bool,
}

/// A request of an app that has nothing wrong with it.
struct Turn {
    issuer: String,
    app: ConnectedApp,
    back: Back,
    asked: Asked,
    now: OffsetDateTime,
    returned: Option<Return>,
    from: Option<CameFrom>,
    /// Who is signed in, once that is known.
    person: Option<PersonId>,
}

/// Either a request to go on with, or an answer to the app that something is wrong with it.
type Judged = Result<Turn, Response>;

pub async fn by_get<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    RawQuery(sent): RawQuery,
    headers: HeaderMap,
) -> Response {
    let app = app.from(from);
    let answer = async {
        let sent = sent.unwrap_or_default();
        match app.judge(&headers, sent.as_bytes()).await? {
            Ok(turn) => app.answer(&headers, turn).await,
            Err(wrong) => Ok(wrong),
        }
    };
    app.show(answer.await, &headers)
}

/// A browser does not send our cookies with a form of another site, so nothing can be said here of
/// who it is. The request is kept, and they come with the next one.
pub async fn by_post<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    headers: HeaderMap,
    sent: Result<RawForm, RawFormRejection>,
) -> Response {
    let app = app.from(from);
    let answer = async {
        let Ok(RawForm(sent)) = sent else {
            let wrong = Wrong::unreadable("The request is no form, or a longer one than is read.");
            let reference = app.note(None, &wrong).await?;
            return Err(PageProblem::Unreadable { reference });
        };
        match app.judge(&headers, &sent).await? {
            Ok(turn) => app.send_on(&headers, &turn, CONTINUE).await,
            Err(wrong) => Ok(wrong),
        }
    };
    app.show(answer.await, &headers)
}

/// `HEAD` only looks, so it gets no code and nothing is kept for it. Without this it would be answered
/// as `GET` is, with all that comes of that.
pub fn no_head(allowed: &'static str) -> Response {
    let allow = [(header::ALLOW, allowed)];
    (StatusCode::METHOD_NOT_ALLOWED, allow).into_response()
}

#[derive(Deserialize)]
pub struct GoOn {
    /// Text, so that one that is no id is none.
    request: String,
    through: Option<String>,
    /// `address`, when they go on without it. Whoever writes this by hand has an app told less.
    without: Option<String>,
}

pub async fn go_on<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    asked: Result<Query<GoOn>, QueryRejection>,
    headers: HeaderMap,
) -> Response {
    let app = app.from(from);
    let answer = async {
        let Query(asked) = asked.map_err(|_| PageProblem::RequestOver)?;
        let (asked, returned) = app.kept(&headers, &asked, CONTINUE).await?;
        match app.judge_again(&headers, asked, returned).await? {
            Ok(turn) => app.answer(&headers, turn).await,
            Err(wrong) => Ok(wrong),
        }
    };
    app.show(answer.await, &headers)
}

pub fn cookies(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    let sent = headers.get_all(header::COOKIE).into_iter();
    sent.filter_map(|value| value.to_str().ok())
}

/// 303, so that a browser does not send a form on (refusal R8). The address can hold a code.
pub fn redirect(to: &str) -> Result<Response, PageProblem> {
    let mut to = HeaderValue::from_str(to).map_err(Failed::new)?;
    to.set_sensitive(true);
    Ok((StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response())
}

pub fn set_cookie(response: &mut Response, cookie: &str) -> Result<(), PageProblem> {
    let mut cookie = HeaderValue::from_str(cookie).map_err(Failed::new)?;
    cookie.set_sensitive(true);
    response.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(())
}

/// Tells the app that nothing came of it.
fn refuse(back: &Back, error: &str, detail: &str) -> Result<Response, PageProblem> {
    redirect(&back.with(&[("error", error), ("error_description", detail)]))
}

/// The names that the standard has for why nothing came of a request that shows nothing.
fn quiet_error(reason: &Reason) -> &'static str {
    match reason {
        Reason::ProofMissing(Missing::SignIn) => "login_required",
        Reason::ProofMissing(_) => "interaction_required",
        Reason::Disabled
        | Reason::AppOff
        | Reason::NotAMember
        | Reason::Ended
        | Reason::NoAccess => "access_denied",
    }
}

pub fn another_address(app: &ConnectedApp, address: &str) -> Wrong {
    let detail = "This redirect_uri is not one of the app's.";
    Wrong::new(RequestFault::RedirectAddress, "invalid_request", detail)
        .instead_of(address, &app.redirect_addresses)
}

impl<S: Storage, P: Pages> App<S, P> {
    pub fn show(&self, answer: Result<Response, PageProblem>, asked: &HeaderMap) -> Response {
        answer.unwrap_or_else(|problem| self.pages.problem(problem, asked))
    }

    /// The app that sent someone, when it may have them sent to this address. Until that is known,
    /// what is wrong is told on a page, and after that to the app (refusal R1).
    async fn whose(
        &self,
        headers: &HeaderMap,
        client_id: Option<&str>,
        address: &str,
        through: Option<OrganizationId>,
    ) -> Result<ConnectedApp, PageProblem> {
        let Some(app) = self.app(client_id).await? else {
            let detail = "No app has this client_id.";
            let wrong = Wrong::new(RequestFault::AppUnknown, "invalid_client", detail)
                .sent_client_id(client_id.unwrap_or_default());
            let reference = self.note(None, &wrong).await?;
            return Err(PageProblem::AppUnknown { reference });
        };
        if !is_allowed(&app, address) {
            let by = self.who_asks(headers, &app, through).await;
            let wrong = another_address(&app, address).by(by);
            let reference = self.note(Some(&app), &wrong).await?;
            let app = app.app.title;
            return Err(PageProblem::RedirectAddress { app, reference });
        }
        Ok(app)
    }

    /// Whose request it was that turned out wrong before it was looked at who came: whoever is signed in
    /// at this browser. It is asked only then, so it costs no other sign-in anything. That it was their
    /// browser does not say that the app sent them: any page can have a link to here.
    async fn who_asks(
        &self,
        headers: &HeaderMap,
        app: &ConnectedApp,
        through: Option<OrganizationId>,
    ) -> Option<CameAs> {
        let now = OffsetDateTime::now_utc();
        // What cannot be read now is told all the same, and only not whose it was.
        let issuer = self.issuer().await.ok()??;
        let session = self.session(headers, &issuer, now).await.ok()??;
        self.came_as(&session, app, through, now).await
    }

    /// Which organization may be told that someone sent a wrong request: the one that they chose, or the
    /// one that they would come through. That is asked of the decision. Where there are several, it is
    /// the app's own, and otherwise nobody can say which. The app's own is not told of someone who could
    /// come through another one alone.
    async fn came_as(
        &self,
        session: &Session,
        app: &ConnectedApp,
        through: Option<OrganizationId>,
        now: OffsetDateTime,
    ) -> Option<CameAs> {
        let person = session.person;
        let decided = decide_access(&self.storage, person, app.app.id, through, session.id, now);
        let decided = decided.await.map_err(Failed::stored::<S>).ok()?;
        let places: Vec<_> = match &decided {
            Decision::Granted(granted) => vec![granted.place()],
            Decision::Choose(choices) => choices.iter().map(|choice| choice.place).collect(),
            Decision::Refused(refused) => refused.places.clone(),
        };
        let places: Vec<_> = places.iter().map(|place| place.organization).collect();
        let through = match places[..] {
            [only] => only,
            _ if places.contains(&app.owner) => app.owner,
            _ => return None,
        };
        Some(CameAs { person, through })
    }

    /// Reads what an app sent.
    async fn judge(&self, headers: &HeaderMap, sent: &[u8]) -> Result<Judged, PageProblem> {
        let issuer = self.issuer().await?.ok_or(PageProblem::NotSetUp)?;
        let sent = Parameters::read(sent, PARAMETERS);
        let address = sent.get("redirect_uri").unwrap_or_default();
        let client_id = sent.get("client_id");
        let app = self.whose(headers, client_id, address, None).await?;
        // One that is too long is not given back. Not every server takes an address of that length, and
        // the app would not hear what is wrong.
        let state = sent.get("state");
        let state = state.filter(|state| state.len() <= LONGEST_VALUE);
        let back = Back {
            address: address.to_owned(),
            state: state.map(str::to_owned),
            issuer: issuer.to_string(),
        };
        let mut wanted = match Wanted::read(&sent, &app) {
            Ok(wanted) => wanted,
            Err(wrong) => return self.not_even_read(headers, &app, None, &back, wrong).await,
        };
        let now = OffsetDateTime::now_utc();
        if let Some(hint) = wanted.hint.take() {
            match self.named(&hint, &issuer, &app, now)? {
                Some(subject) => wanted.meant.push(subject),
                // Without a word to the person, it cannot be said to be the one who was meant.
                None if wanted.quietly => {
                    let detail =
                        "The id_token_hint is no ID token that this app has from Hallkeep.";
                    let wrong = Wrong::new(RequestFault::Unreadable, "login_required", detail);
                    let wrong = wrong.sent("id_token_hint");
                    return self.not_even_read(headers, &app, None, &back, wrong).await;
                }
                None => {}
            }
        }
        let asked = Asked {
            client_id: app.client_id.clone(),
            address: back.address.clone(),
            state: back.state.clone(),
            wanted,
            at: now,
        };
        Ok(Ok(Turn {
            issuer: issuer.to_string(),
            app,
            back,
            asked,
            now,
            returned: None,
            from: self.from,
            person: None,
        }))
    }

    /// Judges a kept request as if the app had just sent it: how the app is set can have changed
    /// since.
    async fn judge_again(
        &self,
        headers: &HeaderMap,
        asked: Asked,
        returned: Return,
    ) -> Result<Judged, PageProblem> {
        let issuer = self.issuer().await?.ok_or(PageProblem::NotSetUp)?;
        let client_id = Some(asked.client_id.as_str());
        let through = returned.through;
        let app = self
            .whose(headers, client_id, &asked.address, through)
            .await?;
        let back = Back {
            address: asked.address.clone(),
            state: asked.state.clone(),
            issuer: issuer.to_string(),
        };
        if let Err(wrong) = asked.wanted.fits(&app) {
            return self
                .not_even_read(headers, &app, through, &back, wrong)
                .await;
        }
        Ok(Ok(Turn {
            issuer: issuer.to_string(),
            app,
            back,
            asked,
            now: OffsetDateTime::now_utc(),
            returned: Some(returned),
            // Nothing more is kept for it.
            from: None,
            person: None,
        }))
    }

    /// Whom an ID token names that this app was given, which may have expired.
    fn named(
        &self,
        hint: &str,
        issuer: &str,
        app: &ConnectedApp,
        now: OffsetDateTime,
    ) -> Result<Option<String>, Failed> {
        #[derive(Deserialize)]
        struct Hint {
            sub: String,
        }
        let keys = self.keys(now)?;
        let hint = keys.known.check_hint::<Hint>(hint, issuer, now).ok();
        let hint = hint.filter(|(audience, _)| *audience == app.client_id);
        Ok(hint.map(|(_, hint)| hint.sub))
    }

    /// Tells the app what is wrong with what it sent, before anything else was looked at.
    async fn not_even_read(
        &self,
        headers: &HeaderMap,
        app: &ConnectedApp,
        through: Option<OrganizationId>,
        back: &Back,
        wrong: Wrong,
    ) -> Result<Judged, PageProblem> {
        let wrong = wrong.by(self.who_asks(headers, app, through).await);
        self.tell_app(app, back, &wrong).await.map(Err)
    }

    /// Writes down what is wrong and tells it to the app, with the number it is found by.
    async fn tell_app(
        &self,
        app: &ConnectedApp,
        back: &Back,
        wrong: &Wrong,
    ) -> Result<Response, PageProblem> {
        let reference = self.note_told(Some(app), wrong).await?;
        let detail = format!("{} Reference {reference}.", wrong.detail);
        refuse(back, wrong.error, &detail)
    }

    /// The kept request that is named, if it is this browser's and goes on at `at`.
    pub async fn kept<T: DeserializeOwned>(
        &self,
        headers: &HeaderMap,
        asked: &GoOn,
        at: &str,
    ) -> Result<(T, Return), PageProblem> {
        let issuer = self.issuer().await?.ok_or(PageProblem::NotSetUp)?;
        let over = PageProblem::RequestOver;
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
            without_address: asked.without.as_deref() == Some("address"),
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

    /// Lets the person in to the app, or sends them to what is missing.
    async fn answer(&self, headers: &HeaderMap, mut turn: Turn) -> Result<Response, PageProblem> {
        let Some(session) = self.session(headers, &turn.issuer, turn.now).await? else {
            return self.sign_in(headers, &turn).await;
        };
        turn.person = Some(session.person);
        let wanted = &turn.asked.wanted;
        let asked_at = turn.returned.map(|_| turn.asked.at);
        // Before they are asked to choose anything, which they would be asked again after signing in.
        let signed_in_at = session.proofs.iter().map(|proof| proof.at).max();
        let recent = |at| wanted.takes(at, asked_at, turn.now);
        if !signed_in_at.is_some_and(recent) {
            return self.sign_in(headers, &turn).await;
        }
        // Someone who has just signed in for this is not asked over and over.
        let just_now = asked_at.is_some_and(|asked_at| signed_in_at >= Some(asked_at));
        let through = turn.returned.and_then(|returned| returned.through);
        if !self.is_whom_the_app_means(&turn, &session).await? {
            if !just_now {
                return self.sign_in(headers, &turn).await;
            }
            let detail = "Someone else signed in than the app asked for.";
            let wrong = Wrong::new(RequestFault::SomeoneElse, "login_required", detail);
            let by = self.came_as(&session, &turn.app, through, turn.now).await;
            let wrong = wrong.by(by);
            return self.tell_app(&turn.app, &turn.back, &wrong).await;
        }

        let (app, person) = (turn.app.app.id, session.person);
        let decided = decide_access(&self.storage, person, app, through, session.id, turn.now);
        match decided.await.map_err(Failed::stored::<S>)? {
            // Some of what they proved can be older than the last of it.
            Decision::Granted(granted) if !recent(granted.auth_time()) => {
                self.sign_in(headers, &turn).await
            }
            Decision::Granted(granted) => {
                let (_, way) = how(granted.proofs());
                if wanted.takes_way(way) {
                    // What an address says of them is not for whoever runs an outside login that signed them in.
                    let may_ask = !wanted.quietly
                        && session.has_own_sign_in()
                        && !turn
                            .returned
                            .is_some_and(|returned| returned.without_address);
                    return self.issue(headers, &turn, granted, may_ask).await;
                }
                // It is asked for where it can help: a passkey does for all that there is.
                if !just_now && !wanted.quietly && wanted.takes_way(Some(BY_PASSKEY)) {
                    return self.sign_in(headers, &turn).await;
                }
                let through = granted.place().organization;
                let person = session.person;
                let wrong = wanted.another_way().by(Some(CameAs { person, through }));
                self.tell_app(&turn.app, &turn.back, &wrong).await
            }
            Decision::Refused(refused) => self.refuse(headers, &turn, &session, &refused).await,
            Decision::Choose(_) if wanted.quietly => refuse(
                &turn.back,
                "interaction_required",
                "The person has to choose one of their organizations.",
            ),
            Decision::Choose(choices) => {
                let Some(returned) = turn.returned else {
                    return self.send_on(headers, &turn, CONTINUE).await;
                };
                let (issuer, request) = (&turn.issuer, returned.request);
                let choices = choices.into_iter().map(|choice| Choose {
                    address: format!(
                        "{issuer}{CONTINUE}?request={request}&through={}",
                        choice.place.organization
                    ),
                    title: choice.title,
                });
                Ok(self.pages.choose(Choosing {
                    app: turn.app.app.title.clone(),
                    choices: choices.collect(),
                }))
            }
        }
    }

    /// Whether the person is the one that the app named, if it named any.
    async fn is_whom_the_app_means(
        &self,
        turn: &Turn,
        session: &Session,
    ) -> Result<bool, PageProblem> {
        let meant = &turn.asked.wanted.meant;
        if meant.is_empty() {
            return Ok(true);
        }
        let (person, owner) = (session.person, turn.app.owner);
        let profile = self.storage.profile(person, session.id, owner, None).await;
        let subject = profile.map_err(Failed::stored::<S>)?.subject;
        let subject = subject.map(|subject| subject.to_string());
        Ok(meant.iter().all(|meant| Some(meant) == subject.as_ref()))
    }

    async fn sign_in(&self, headers: &HeaderMap, turn: &Turn) -> Result<Response, PageProblem> {
        if turn.asked.wanted.quietly {
            return refuse(&turn.back, "login_required", "The person has to sign in.");
        }
        self.send_on(headers, turn, "/sign-in").await
    }

    /// The page that they are sent to decides again, and writes down why it was refused. Without a
    /// page it is written down here.
    async fn refuse(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        session: &Session,
        refused: &Refused,
    ) -> Result<Response, PageProblem> {
        if refused.reason == Reason::ProofMissing(Missing::SignIn) {
            return self.sign_in(headers, turn).await;
        }
        if !turn.asked.wanted.quietly {
            return self.send_on(headers, turn, "/no-access").await;
        }
        let reference = new_reference().map_err(Failed::new)?;
        let app = &turn.app.app;
        let noted = self
            .storage
            .app_refused(session.person, app, refused, None, None, &reference)
            .await;
        let reference = self.noted(noted, reference);
        refuse(
            &turn.back,
            quiet_error(&refused.reason),
            &format!("The app does not open for this person. Reference {reference}."),
        )
    }

    async fn issue(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        granted: Granted,
        may_ask: bool,
    ) -> Result<Response, PageProblem> {
        let token = RandomToken::new(TokenKind::Code).map_err(Failed::new)?;
        let wanted = &turn.asked.wanted;
        let code = NewCode {
            hash: *token.hash().as_bytes(),
            expires_at: turn.now + CODE_LASTS,
            redirect_address: turn.back.address.clone(),
            code_challenge: wanted.challenge.clone(),
            nonce: wanted.nonce.clone(),
            scopes: wanted.scopes.clone(),
            claims: wanted.claims_for(&turn.app),
            answers: turn
                .returned
                .map(|returned| (returned.request, returned.browser)),
            may_ask,
        };
        let through = granted.place().organization;
        let issued = self.storage.issue_code(granted, &code, turn.now).await;
        match issued.map_err(Failed::stored::<S>)? {
            CodeIssued::Issued => {}
            CodeIssued::SessionOver => return self.sign_in(headers, turn).await,
            CodeIssued::RequestOver => return Err(PageProblem::RequestOver),
            // Named also where there is one alone, so that the page asks for the one that this was about.
            CodeIssued::AddressNotSaid => {
                return self
                    .send_through(headers, turn, "/address", Some(through))
                    .await;
            }
            // The page decides again, and finds what was taken away.
            CodeIssued::Changed if !wanted.quietly => {
                return self.send_on(headers, turn, "/no-access").await;
            }
            CodeIssued::Changed => {
                let detail = "The app does not open for this person any more.";
                return refuse(&turn.back, "access_denied", detail);
            }
        }
        let mut response = redirect(&turn.back.with(&[("code", token.expose())]))?;
        if let Some(returned) = turn.returned {
            let request = returned.request.as_uuid();
            let ours = Cookies::of(&turn.issuer);
            set_cookie(&mut response, &ours.clear_for(TokenKind::Browser, request))?;
        }
        Ok(response)
    }

    /// Sends the person to a page of ours with the request that they came with, which is kept unless
    /// it is already.
    async fn send_on(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        path: &str,
    ) -> Result<Response, PageProblem> {
        let through = turn.returned.and_then(|returned| returned.through);
        self.send_through(headers, turn, path, through).await
    }

    /// The same, with the organization that they open the app through.
    async fn send_through(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        path: &str,
        through: Option<OrganizationId>,
    ) -> Result<Response, PageProblem> {
        let through = through.map(|id| format!("&through={id}"));
        let through = through.unwrap_or_default();
        let to = |request| format!("{}{path}?request={request}{through}", turn.issuer);
        if let Some(returned) = turn.returned {
            return redirect(&to(returned.request));
        }
        let request = PendingRequest {
            app: Some(turn.app.app.clone()),
            continue_at: CONTINUE.to_owned(),
            data: serde_json::to_string(&turn.asked).map_err(Failed::new)?,
        };
        let by = By {
            headers,
            issuer: &turn.issuer,
            from: turn.from,
            person: turn.person,
            at: Some((turn.app.owner, turn.app.app.id)),
        };
        self.keep_and_send(&by, &request, to).await
    }

    /// Keeps a request for this browser alone, and sends the person to the page that `to` makes of
    /// its id.
    pub async fn keep_and_send(
        &self,
        by: &By<'_>,
        request: &PendingRequest,
        to: impl Fn(RequestId) -> String,
    ) -> Result<Response, PageProblem> {
        let ours = Cookies::of(by.issuer);
        let session = ours.read(cookies(by.headers), TokenKind::Session);
        let attempt = Attempt {
            what: Try::SignInBegun,
            about: None,
            from: by.from,
            at: by.at,
            session: session.map(|cookie| *cookie.hash().as_bytes()),
        };
        if let Some(wait) = self.has_to_wait(attempt).await? {
            return Err(PageProblem::TooManyTries { wait });
        }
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
}
