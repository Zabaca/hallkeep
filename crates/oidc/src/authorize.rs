//! Where an app sends someone to sign in, and where they come back to when they have.

use axum::Extension;
use axum::extract::rejection::{QueryRejection, RawFormRejection};
use axum::extract::{Query, RawForm, RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Response;
use hallkeep_core::{
    CameAs, CameFrom, CodeIssued, ConnectedApp, Decision, Granted, Missing, NewCode,
    OrganizationId, PendingRequest, PersonId, Reason, Refused, RequestFault, Session,
    decide_access,
};
use hallkeep_keys::{Cookies, RandomToken, TokenKind, new_reference};
use hallkeep_visits::{By, Choosing, Failed, GoOn, Return, redirect, set_cookie};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::claims::{BY_PASSKEY, how};
use crate::parameters::Parameters;
use crate::problem::{PageProblem, Wrong};
use crate::redirect::{Back, is_allowed};
use crate::wanted::{LONGEST_VALUE, PARAMETERS, Wanted};
use crate::{App, CODE_LASTS, CONTINUE, Pages, Storage};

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
            Ok(turn) => {
                let signs_up = turn.asked.wanted.signs_up;
                let to = if signs_up { SIGN_UP } else { CONTINUE };
                app.send_on(&headers, &turn, to).await
            }
            Err(wrong) => Ok(wrong),
        }
    };
    app.show(answer.await, &headers)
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
        let (asked, returned) = app.visits().kept(&headers, &asked, CONTINUE).await?;
        match app.judge_again(&headers, asked, returned).await? {
            Ok(turn) => app.answer(&headers, turn).await,
            Err(wrong) => Ok(wrong),
        }
    };
    app.show(answer.await, &headers)
}

/// Where somebody signs up to the app that sent them.
const SIGN_UP: &str = "/sign-up";

/// Tells the app that nothing came of it.
fn refuse(back: &Back, error: &str, detail: &str) -> Result<Response, PageProblem> {
    Ok(redirect(
        &back.with(&[("error", error), ("error_description", detail)]),
    )?)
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

impl Turn {
    /// The one organization that the app is opened through, when somebody has said which: the app's own
    /// word goes before what stands in the address of a page of ours, which the person can write.
    fn through(&self) -> Option<OrganizationId> {
        let named = self.asked.wanted.organization;
        named.or(self.returned.and_then(|returned| returned.through))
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
            let by = self
                .visits()
                .who_asks(headers, app.app.id, app.owner, through)
                .await;
            let wrong = another_address(&app, address).by(by);
            let reference = self.note(Some(&app), &wrong).await?;
            let app = app.app.title;
            return Err(PageProblem::RedirectAddress { app, reference });
        }
        Ok(app)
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
        let through = asked.wanted.organization.or(returned.through);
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
        let wrong = wrong.by(self
            .visits()
            .who_asks(headers, app.app.id, app.owner, through)
            .await);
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

    /// Lets the person in to the app, or sends them to what is missing.
    async fn answer(&self, headers: &HeaderMap, mut turn: Turn) -> Result<Response, PageProblem> {
        // That page knows who is signed in, and says so to them. They come back from it as from a sign-in.
        if turn.asked.wanted.signs_up && turn.returned.is_none() {
            return self.send_on(headers, &turn, SIGN_UP).await;
        }
        let Some(session) = self
            .visits()
            .session(headers, &turn.issuer, turn.now)
            .await?
        else {
            return self.sign_in(headers, &turn).await;
        };
        turn.person = Some(session.person);
        let wanted = &turn.asked.wanted;
        let asked_at = turn.returned.map(|_| turn.asked.at);
        // Before they are asked to choose anything, which they would be asked again after signing in.
        let signed_in_at = session.last_shown(wanted.is_about_when());
        let recent = |at| wanted.takes(at, asked_at, turn.now);
        if !signed_in_at.is_some_and(recent) {
            return self.sign_in(headers, &turn).await;
        }
        // Someone who has just signed in for this is not asked over and over.
        let just_now = asked_at.is_some_and(|asked_at| signed_in_at >= Some(asked_at));
        let through = turn.through();
        if !self.is_whom_the_app_means(&turn, &session).await? {
            if !just_now {
                return self.sign_in(headers, &turn).await;
            }
            let detail = "Someone else signed in than the app asked for.";
            let wrong = Wrong::new(RequestFault::SomeoneElse, "login_required", detail);
            let by = self
                .visits()
                .came_as(&session, turn.app.app.id, turn.app.owner, through, turn.now)
                .await;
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
            Decision::Granted(granted)
                if !session
                    .last_shown_to(granted.place().organization, wanted.is_about_when())
                    .is_some_and(recent) =>
            {
                self.sign_in(headers, &turn).await
            }
            Decision::Granted(granted) => {
                let (_, way) = how(granted.proofs());
                if wanted.takes_way(way) {
                    // What an address says of them is not for whoever runs an outside login that signed them in.
                    let may_ask = !wanted.quietly && session.has_own_sign_in();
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
            Decision::Choose(mut choices) => {
                let Some(returned) = turn.returned else {
                    return self.send_on(headers, &turn, CONTINUE).await;
                };
                // What they last came through is first. They are asked all the same.
                let last = self.storage.last_chosen(person, app).await;
                let last = last.map_err(Failed::stored::<S>)?;
                choices.sort_by_key(|choice| Some(choice.place.organization) != last);
                let (issuer, request) = (&turn.issuer, returned.request);
                let title = turn.app.app.title.clone();
                let go_on = format!("{issuer}{CONTINUE}?request={request}");
                let of = self.storage.of_app(app).await;
                let of = of.map_err(Failed::stored::<S>)?;
                let choosing = Choosing::of(issuer.to_string(), title, of, choices, &go_on);
                Ok(self.pages.choose(choosing))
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
        let app = turn.app.app.id;
        let profile = self.storage.profile(person, session.id, owner, app, None);
        let profile = profile.await;
        let subject = profile.map_err(Failed::stored::<S>)?.subject;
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
        // The app can name any organization. That somebody has left one is not to be told from their never
        // having been in it, by the answer or by how long it takes. So the same is written, and not in its log.
        let left_the_named =
            turn.asked.wanted.organization.is_some() && refused.reason == Reason::Ended;
        let never_there = left_the_named.then(|| Refused {
            reason: Reason::NotAMember,
            places: Vec::new(),
            app_owner: Some(turn.app.owner),
        });
        let refused = never_there.as_ref().unwrap_or(refused);
        let reference = new_reference().map_err(Failed::new)?;
        let app = &turn.app.app;
        let noted = self
            .storage
            .app_refused(session.person, app, refused, None, None, &reference)
            .await;
        let reference = self.visits().noted(noted, reference);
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
        self.send_through(headers, turn, path, turn.through()).await
    }

    /// The same, with the organization that they open the app through.
    async fn send_through(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        path: &str,
        through: Option<OrganizationId>,
    ) -> Result<Response, PageProblem> {
        // The page is told when the app named it, so that it offers no other way.
        let only = turn.asked.wanted.organization.map_or("", |_| "&only=1");
        let through = through.map(|id| format!("&through={id}{only}"));
        let through = through.unwrap_or_default();
        // The sign-in page has to have an outside login's server say when, or its word does not count.
        let is_anew = path == "/sign-in" && turn.asked.wanted.is_about_when();
        let again = if is_anew { "&again=1" } else { "" };
        let to = |request| format!("{}{path}?request={request}{through}{again}", turn.issuer);
        if let Some(returned) = turn.returned {
            return Ok(redirect(&to(returned.request))?);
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
        Ok(self.visits().keep_and_send(&by, &request, to).await?)
    }
}
