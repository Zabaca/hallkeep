//! Where an app sends someone to sign in, and where they come back to when they have.

use axum::extract::rejection::{QueryRejection, RawFormRejection};
use axum::extract::{Query, RawForm, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::{
    CodeIssued, ConnectedApp, Decision, Granted, Missing, NewCode, OrganizationId, PendingRequest,
    PersonId, REQUEST_LASTS, Reason, Refused, RequestFault, RequestId, Session, decide_access,
};
use hallkeep_keys::{Cookies, RandomToken, TokenKind, new_reference};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::claims::with_groups;
use crate::parameters::{LONGEST, Parameters};
use crate::problem::{Failed, PageProblem, Wrong};
use crate::redirect::{Back, is_allowed};
use crate::wanted::{PARAMETERS, Wanted};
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

/// What is kept of a request while the person signs in.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// What the app sent, to be judged again from the start.
    sent: String,
    #[serde(with = "time::serde::timestamp::microseconds")]
    asked_at: OffsetDateTime,
}

/// The kept request that the person came back with.
#[derive(Clone, Copy)]
struct Return {
    request: RequestId,
    /// The hash of the cookie it was found with.
    browser: [u8; 32],
    asked_at: OffsetDateTime,
    through: Option<OrganizationId>,
}

/// A request of an app that has nothing wrong with it.
struct Turn {
    issuer: String,
    app: ConnectedApp,
    back: Back,
    wanted: Wanted,
    /// The same as text, to keep.
    sent: String,
    now: OffsetDateTime,
    returned: Option<Return>,
}

/// Either a request to go on with, or an answer to the app that something is wrong with it.
type Judged = Result<Turn, Response>;

pub async fn by_get<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    RawQuery(sent): RawQuery,
    headers: HeaderMap,
) -> Response {
    let answer = async {
        match app.judge(&sent.unwrap_or_default(), None).await? {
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
    headers: HeaderMap,
    sent: Result<RawForm, RawFormRejection>,
) -> Response {
    let answer = async {
        let RawForm(sent) = sent.map_err(|_| PageProblem::Unreadable)?;
        let sent = std::str::from_utf8(&sent).map_err(|_| PageProblem::Unreadable)?;
        match app.judge(sent, None).await? {
            Ok(turn) => app.send_on(&headers, &turn, CONTINUE).await,
            Err(wrong) => Ok(wrong),
        }
    };
    app.show(answer.await, &headers)
}

#[derive(Deserialize)]
pub struct GoOn {
    /// Text, so that one that is no id is none.
    request: String,
    through: Option<String>,
}

pub async fn go_on<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    asked: Result<Query<GoOn>, QueryRejection>,
    headers: HeaderMap,
) -> Response {
    let answer = async {
        let Query(asked) = asked.map_err(|_| PageProblem::RequestOver)?;
        let (kept, returned) = app.kept(&headers, &asked).await?;
        match app.judge(&kept.sent, Some(returned)).await? {
            Ok(turn) => app.answer(&headers, turn).await,
            Err(wrong) => Ok(wrong),
        }
    };
    app.show(answer.await, &headers)
}

fn cookies(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    let sent = headers.get_all(header::COOKIE).into_iter();
    sent.filter_map(|value| value.to_str().ok())
}

/// 303, so that a browser does not send a form on (refusal R8). The address can hold a code.
fn redirect(to: &str) -> Result<Response, PageProblem> {
    let mut to = HeaderValue::from_str(to).map_err(Failed::new)?;
    to.set_sensitive(true);
    Ok((StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response())
}

fn set_cookie(response: &mut Response, cookie: &str) -> Result<(), PageProblem> {
    let mut cookie = HeaderValue::from_str(cookie).map_err(Failed::new)?;
    cookie.set_sensitive(true);
    response.headers_mut().append(header::SET_COOKIE, cookie);
    Ok(())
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

impl<S: Storage, P: Pages> App<S, P> {
    fn show(&self, answer: Result<Response, PageProblem>, asked: &HeaderMap) -> Response {
        answer.unwrap_or_else(|problem| self.pages.problem(problem, asked))
    }

    /// Reads what an app sent. Until it is known that the address to send the person back to is the
    /// app's own, what is wrong is told on a page, and after that to the app (refusal R1).
    async fn judge(&self, sent: &str, returned: Option<Return>) -> Result<Judged, PageProblem> {
        let issuer = self.issuer().await?.ok_or(PageProblem::NotSetUp)?;
        if sent.len() > LONGEST {
            return Err(PageProblem::Unreadable);
        }
        let sent = Parameters::read(sent, PARAMETERS);
        let client_id = sent.get("client_id");
        let Some(app) = self.app(client_id).await? else {
            let detail = "No app has this client_id.";
            let wrong = Wrong::new(RequestFault::AppUnknown, "invalid_client", detail)
                .sent(client_id.unwrap_or_default());
            let reference = self.note(None, &wrong).await?;
            return Err(PageProblem::AppUnknown { reference });
        };
        let address = sent.get("redirect_uri").unwrap_or_default();
        if !is_allowed(&app, address) {
            let detail = "This redirect_uri is not one of the app's.";
            let wrong = Wrong::new(RequestFault::RedirectAddress, "invalid_request", detail)
                .sent(address)
                .allowed(&app.redirect_addresses);
            let reference = self.note(Some(&app), &wrong).await?;
            let app = app.app.title;
            return Err(PageProblem::RedirectAddress { app, reference });
        }
        let back = Back {
            address: address.to_owned(),
            state: sent.get("state").map(str::to_owned),
            issuer: issuer.to_string(),
        };
        let wanted = match Wanted::read(&sent, &app) {
            Ok(wanted) => wanted,
            Err(wrong) => {
                self.note(Some(&app), &wrong).await?;
                let answer = [
                    ("error", wrong.error),
                    ("error_description", wrong.detail.as_str()),
                ];
                return Ok(Err(redirect(&back.with(&answer))?));
            }
        };
        Ok(Ok(Turn {
            issuer: issuer.to_string(),
            app,
            back,
            wanted,
            sent: sent.text(),
            now: OffsetDateTime::now_utc(),
            returned,
        }))
    }

    /// The kept request that is named, if it is this browser's.
    async fn kept(&self, headers: &HeaderMap, asked: &GoOn) -> Result<(Kept, Return), PageProblem> {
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
        let found = found.filter(|found| found.continue_at == CONTINUE);
        let kept: Kept = serde_json::from_str(&found.ok_or(over)?.data).map_err(Failed::new)?;
        let returned = Return {
            request,
            browser,
            asked_at: kept.asked_at,
            // One that is no id is of no organization, and so not a choice.
            through: asked.through.as_deref().and_then(|id| id.parse().ok()),
        };
        Ok((kept, returned))
    }

    /// Lets the person in to the app, or sends them to what is missing.
    async fn answer(&self, headers: &HeaderMap, turn: Turn) -> Result<Response, PageProblem> {
        let cookie = Cookies::of(&turn.issuer).read(cookies(headers), TokenKind::Session);
        let session = match cookie {
            Some(cookie) => {
                let found = self.storage.session(*cookie.hash().as_bytes(), turn.now);
                found.await.map_err(Failed::stored::<S>)?
            }
            None => None,
        };
        let Some(session) = session else {
            return self.sign_in(headers, &turn).await;
        };
        let asked_at = turn.returned.map(|returned| returned.asked_at);
        // Before they are asked to choose anything, which they would be asked again after signing in.
        let signed_in_at = session.proofs.iter().map(|proof| proof.at).max();
        let recent = |at| turn.wanted.takes(at, asked_at, turn.now);
        if !signed_in_at.is_some_and(recent) {
            return self.sign_in(headers, &turn).await;
        }
        if !self.is_whom_the_app_means(&turn, session.person).await? {
            // Someone who has just signed in for this is not asked over and over.
            let just_now = asked_at.is_some_and(|asked_at| signed_in_at >= Some(asked_at));
            return if just_now {
                turn.refuse(
                    "login_required",
                    "Someone else signed in than the app asked for.",
                )
            } else {
                self.sign_in(headers, &turn).await
            };
        }

        let through = turn.returned.and_then(|returned| returned.through);
        let (app, person) = (turn.app.app.id, session.person);
        let decided = decide_access(&self.storage, person, app, through, session.id, turn.now);
        match decided.await.map_err(Failed::stored::<S>)? {
            // Some of what they proved can be older than the last of it.
            Decision::Granted(granted) if !recent(granted.auth_time()) => {
                self.sign_in(headers, &turn).await
            }
            Decision::Granted(granted) => self.issue(headers, &turn, granted).await,
            Decision::Refused(refused) => self.refuse(headers, &turn, &session, &refused).await,
            Decision::Choose(_) if turn.wanted.quietly => turn.refuse(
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
        person: PersonId,
    ) -> Result<bool, PageProblem> {
        #[derive(Deserialize)]
        struct Hint {
            sub: String,
        }
        let mut meant = Vec::from_iter(turn.wanted.subject.clone());
        if let Some(hint) = &turn.wanted.hint {
            let keys = self.keys(turn.now)?;
            let (issuer, audience) = (&turn.issuer, &turn.app.client_id);
            let hint = keys
                .published
                .check_hint::<Hint>(hint, issuer, audience, turn.now);
            match hint {
                Ok(hint) => meant.push(hint.sub),
                // Without a word to the person, it cannot be said to be the one who was meant.
                Err(_) if turn.wanted.quietly => return Ok(false),
                Err(_) => {}
            }
        }
        if meant.is_empty() {
            return Ok(true);
        }
        let profile = self.storage.profile(person, turn.app.owner).await;
        let subject = profile.map_err(Failed::stored::<S>)?.subject;
        let subject = subject.map(|subject| subject.to_string());
        Ok(meant.into_iter().all(|meant| Some(meant) == subject))
    }

    async fn sign_in(&self, headers: &HeaderMap, turn: &Turn) -> Result<Response, PageProblem> {
        if turn.wanted.quietly {
            return turn.refuse("login_required", "The person has to sign in.");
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
        if !turn.wanted.quietly {
            return self.send_on(headers, turn, "/no-access").await;
        }
        let reference = new_reference().map_err(Failed::new)?;
        let app = &turn.app.app;
        let noted = self
            .storage
            .app_refused(session.person, app, refused, &reference);
        noted.await.map_err(Failed::stored::<S>)?;
        turn.refuse(
            quiet_error(&refused.reason),
            &format!("The app does not open for this person. Reference {reference}."),
        )
    }

    async fn issue(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        granted: Granted,
    ) -> Result<Response, PageProblem> {
        let token = RandomToken::new(TokenKind::Code).map_err(Failed::new)?;
        let wanted = &turn.wanted;
        let mut claims = wanted.claims.clone();
        if turn.app.groups_in_id_token {
            claims.id_token = with_groups(claims.id_token, &wanted.scopes);
        }
        let code = NewCode {
            hash: *token.hash().as_bytes(),
            expires_at: turn.now + CODE_LASTS,
            redirect_address: turn.back.address.clone(),
            code_challenge: wanted.challenge.clone(),
            nonce: wanted.nonce.clone(),
            scopes: wanted.scopes.clone(),
            claims,
            answers: turn
                .returned
                .map(|returned| (returned.request, returned.browser)),
        };
        let issued = self.storage.issue_code(granted, &code, turn.now).await;
        match issued.map_err(Failed::stored::<S>)? {
            CodeIssued::Issued => {}
            CodeIssued::SessionOver => return self.sign_in(headers, turn).await,
            CodeIssued::RequestOver => return Err(PageProblem::RequestOver),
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
    ///
    /// A browser that shows no cookie gets one for this request alone. It may be opening several tabs
    /// at once, and with one cookie for all of them the last would take the others' requests away.
    async fn send_on(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        path: &str,
    ) -> Result<Response, PageProblem> {
        let to = |request| format!("{}{path}?request={request}", turn.issuer);
        if let Some(returned) = turn.returned {
            let through = returned.through.filter(|_| path == "/no-access");
            let through = through.map(|id| format!("&through={id}"));
            let to = to(returned.request);
            return redirect(&format!("{to}{}", through.unwrap_or_default()));
        }
        let ours = Cookies::of(&turn.issuer);
        let known = ours.read(cookies(headers), TokenKind::Browser);
        let new = match &known {
            Some(_) => None,
            None => Some(RandomToken::new(TokenKind::Browser).map_err(Failed::new)?),
        };
        let Some(browser) = known.as_ref().or(new.as_ref()) else {
            return Err(Failed::new("a browser without a cookie got none").into());
        };
        let kept = Kept {
            sent: turn.sent.clone(),
            asked_at: turn.now,
        };
        let request = PendingRequest {
            app: Some(turn.app.app.clone()),
            continue_at: CONTINUE.to_owned(),
            data: serde_json::to_string(&kept).map_err(Failed::new)?,
        };
        let browser = *browser.hash().as_bytes();
        let kept = self.storage.keep_request(browser, &request, turn.now).await;
        let request = kept.map_err(Failed::stored::<S>)?;
        let mut response = redirect(&to(request))?;
        if let Some(new) = &new {
            let (kind, id) = (TokenKind::Browser, request.as_uuid());
            set_cookie(&mut response, &ours.set_for(kind, id, new, REQUEST_LASTS))?;
        }
        Ok(response)
    }
}

impl Turn {
    /// Tells the app that nothing came of it.
    fn refuse(&self, error: &str, detail: &str) -> Result<Response, PageProblem> {
        redirect(
            &self
                .back
                .with(&[("error", error), ("error_description", detail)]),
        )
    }
}
