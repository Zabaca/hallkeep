//! The way from an app with SAML to the sign-in pages and back, and from our own page of apps to one.
//!
//! What an app sends is held against it as it is set up. While the person signs in the request is kept, and
//! what is told of them is read when they are back. The answer is posted by a page of ours: nothing else can
//! send a form to another site.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use hallkeep_core::{
    AppId, AskedAt, CameAs, CameFrom, Decision, Event, Granted, Mention, Missing, NotKept, OfApp,
    OrganizationId, PendingRequest, PersonId, Reason, Refused, SamlApp, SamlKeys, SamlOpened,
    SamlOpening, Session, decide_access, outside_saml_answers_at, outside_saml_id,
    saml_signs_in_at,
};
use hallkeep_keys::{Cookies, TokenKind, new_answer_id, new_reference};
use hallkeep_saml::outside::Ours;
use hallkeep_saml::{AnswerAt, Asked, Ids, NoAnswer, Posted, Refusal, Sent, Signer, WhyNot};
use hallkeep_visits::{By, Choosing, Failed, GoOn, Return, redirect, set_cookie};
use time::OffsetDateTime;
use tokio::time::timeout;
use url::form_urlencoded;

use crate::answer::{Decided, is_name_as_asked};
use crate::problem::{PageProblem, Wrong};
use crate::ways::is_possible;
use crate::{
    CONTINUE, KeptRequest, Pages, Posting, Storage, Visiting, app, from_which, metadata, open,
};

/// How long an app that asked quietly waits to hear that there was no room for its question.
const EXCUSED_WITHIN: Duration = Duration::from_secs(2);

/// A request of an app, or a sign-in that began here, with nothing wrong with it.
struct Turn {
    issuer: Arc<str>,
    keys: SamlKeys,
    app: SamlApp,
    request: KeptRequest,
    now: OffsetDateTime,
    returned: Option<Return>,
}

/// An id in an address. Whatever is none is nobody's.
fn id_in(text: &str) -> Option<OrganizationId> {
    text.parse().ok()
}

/// What the login of an organization says of itself to apps.
pub async fn describe<S: Storage, P: Pages>(
    State(visiting): State<Visiting<S, P>>,
    Path(organization): Path<String>,
    headers: HeaderMap,
) -> Response {
    let answer = async {
        let keys = visiting.keys(id_in(&organization)).await?;
        let made = metadata(&visiting.ring, &keys, &sign_in_at(&keys));
        let (document, left_out) = made.map_err(Failed::new)?;
        if let Some(why) = left_out {
            tracing::warn!("the metadata of an organization has one certificate less: {why}");
        }
        Ok(metadata_of(document))
    };
    visiting.show(answer.await, &headers)
}

fn metadata_of(document: String) -> Response {
    const KIND: HeaderValue = HeaderValue::from_static("application/samlmetadata+xml");
    ([(header::CONTENT_TYPE, KIND)], document).into_response()
}

/// What an organization's own login server has to know of us, for one outside login. There is nothing in it but the
/// address that was asked for, so nobody learns whether there is such a login, and no row is read for it.
pub async fn describe_us<S: Storage, P: Pages>(
    State(visiting): State<Visiting<S, P>>,
    Path(login): Path<String>,
    headers: HeaderMap,
) -> Response {
    let answer = async {
        let login = login.parse().map_err(|_| PageProblem::NotFound)?;
        let issuer = visiting.issuer().await?;
        let ours = Ours {
            id: &outside_saml_id(&issuer, login),
            back_to: &outside_saml_answers_at(&issuer, login),
        };
        Ok(metadata_of(ours.write().map_err(Failed::new)?))
    };
    visiting.show(answer.await, &headers)
}

/// Where apps send people, as the metadata says it.
pub fn sign_in_at(keys: &SamlKeys) -> String {
    saml_signs_in_at(keys.id())
}

pub async fn by_redirect<S: Storage, P: Pages>(
    State(visiting): State<Visiting<S, P>>,
    from: Option<Extension<CameFrom>>,
    Path(organization): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let visiting = visiting.from(from);
    let answer = async {
        let keys = visiting.keys(id_in(&organization)).await?;
        let query = query.unwrap_or_default();
        let sent = Sent::Redirect { query: &query };
        let turn = visiting.judge(&headers, keys, Ok(sent)).await?;
        visiting.answer(&headers, &turn).await
    };
    visiting.show(answer.await, &headers)
}

/// A browser does not send our cookies with a form of another site, so nothing can be said here of who it is.
/// The request is kept, and they come with the next one.
pub async fn by_post<S: Storage, P: Pages>(
    State(visiting): State<Visiting<S, P>>,
    from: Option<Extension<CameFrom>>,
    Path(organization): Path<String>,
    headers: HeaderMap,
    sent: Result<Bytes, BytesRejection>,
) -> Response {
    let visiting = visiting.from(from);
    let answer = async {
        let keys = visiting.keys(id_in(&organization)).await?;
        let fields = sent.map_err(|_| Refusal::TooLong);
        let fields = fields.and_then(|sent| Fields::read(&sent));
        let sent = fields
            .as_ref()
            .map_err(|why| *why)
            .map(|fields| Sent::Post {
                request: &fields.request,
                relay_state: fields.relay_state.as_deref(),
            });
        let turn = visiting.judge(&headers, keys, sent).await?;
        let sent_on = visiting.send_on(&headers, &turn, CONTINUE).await;
        visiting.or_excused(&turn, sent_on).await
    };
    visiting.show(answer.await, &headers)
}

/// From the page of somebody's apps. Nobody asked for it, so the app has to be one that takes that.
pub async fn begin_here<S: Storage, P: Pages>(
    State(visiting): State<Visiting<S, P>>,
    from: Option<Extension<CameFrom>>,
    Path((organization, app)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let visiting = visiting.from(from);
    let answer = async {
        let keys = visiting.keys(id_in(&organization)).await?;
        let app: AppId = app.parse().map_err(|_| PageProblem::NotFound)?;
        let app = visiting.to_open(keys.organization(), app).await?;
        let app = app.ok_or(PageProblem::NotFound)?;
        let now = OffsetDateTime::now_utc();
        let turn = Turn {
            issuer: visiting.issuer().await?,
            keys,
            request: KeptRequest::begun_here(&app, now),
            app,
            now,
            returned: None,
        };
        visiting.answer(&headers, &turn).await
    };
    visiting.show(answer.await, &headers)
}

pub async fn go_on<S: Storage, P: Pages>(
    State(visiting): State<Visiting<S, P>>,
    from: Option<Extension<CameFrom>>,
    asked: Result<Query<GoOn>, QueryRejection>,
    headers: HeaderMap,
) -> Response {
    let visiting = visiting.from(from);
    let answer = async {
        let Query(asked) = asked.map_err(|_| PageProblem::RequestOver)?;
        let (request, returned) = visiting.visits().kept(&headers, &asked, CONTINUE).await?;
        let turn = visiting.judge_again(&headers, request, returned).await?;
        visiting.answer(&headers, &turn).await
    };
    visiting.show(answer.await, &headers)
}

/// The two fields of a request that comes as a form.
struct Fields {
    request: String,
    relay_state: Option<String>,
}

impl Fields {
    /// One that is there twice is not read: the app that signed the one could have meant the other.
    fn read(sent: &[u8]) -> Result<Self, Refusal> {
        let (mut request, mut relay_state) = (None, None);
        for (name, value) in form_urlencoded::parse(sent) {
            let field = match &*name {
                "SAMLRequest" => &mut request,
                "RelayState" => &mut relay_state,
                _ => continue,
            };
            // What is no UTF-8 would go back as something else.
            if field.is_some() || value.contains(char::REPLACEMENT_CHARACTER) {
                return Err(Refusal::Unreadable);
            }
            *field = Some(value.into_owned());
        }
        Ok(Self {
            request: request.ok_or(Refusal::Unreadable)?,
            relay_state,
        })
    }
}

impl<S: Storage, P: Pages> Visiting<S, P> {
    pub(crate) fn show(
        &self,
        answer: Result<Response, PageProblem>,
        asked: &HeaderMap,
    ) -> Response {
        answer.unwrap_or_else(|problem| self.pages.problem(problem, asked))
    }

    pub(crate) async fn issuer(&self) -> Result<Arc<str>, PageProblem> {
        let issuer = self.visits().issuer().await?;
        issuer.ok_or(PageProblem::NotSetUp)
    }

    /// What the organization signs with. Without it there is nothing at any of its addresses, and nothing is
    /// written down.
    async fn keys(&self, organization: Option<OrganizationId>) -> Result<SamlKeys, PageProblem> {
        let organization = organization.ok_or(PageProblem::NotFound)?;
        let keys = self.storage.saml_signing(organization).await;
        let keys = keys.map_err(Failed::stored::<S>)?;
        keys.ok_or(PageProblem::NotFound)
    }

    pub(crate) async fn to_open(
        &self,
        owner: OrganizationId,
        app: AppId,
    ) -> Result<Option<SamlApp>, Failed> {
        let app = self.storage.saml_app_to_open(owner, app).await;
        app.map_err(Failed::stored::<S>)
    }

    /// Reads what an app sent, and holds it against the app. Until that is done nothing is said to the app
    /// (refusal R49): anybody can write a request, and have somebody's browser bring it.
    async fn judge(
        &self,
        headers: &HeaderMap,
        keys: SamlKeys,
        sent: Result<Sent<'_>, Refusal>,
    ) -> Result<Turn, PageProblem> {
        let owner = keys.organization();
        let issuer = self.issuer().await?;
        let asked = match sent.and_then(Asked::read) {
            Ok(asked) => asked,
            Err(why) => {
                let reference = self.note(owner, None, Wrong::refused(why), None).await?;
                return Err(PageProblem::Request { reference });
            }
        };
        let at = asked.answer_at().clone();
        let apps = self.storage.saml_apps_called(owner, asked.issuer()).await;
        let apps = apps.map_err(Failed::stored::<S>)?;
        let found = match from_which(&apps, &at) {
            Ok(found) => found,
            Err(why) => {
                let wrong = Wrong::no_app(why, &at);
                let reference = self.note(owner, None, wrong, None).await?;
                return Err(match why {
                    crate::NoApp::Unknown => PageProblem::AppUnknown { reference },
                    crate::NoApp::NotRegistered => PageProblem::Address {
                        app: None,
                        reference,
                    },
                    crate::NoApp::Several => PageProblem::Request { reference },
                });
            }
        };
        let now = OffsetDateTime::now_utc();
        let set_up = app(&found.connection).map_err(Failed::new)?;
        let request = match asked.of(&set_up, &sign_in_at(&keys), now) {
            Ok(request) => KeptRequest::of(found, request, now),
            Err(why) => return Err(self.does_not_hold(headers, found, None, &at, why).await?),
        };
        Ok(Turn {
            issuer,
            keys,
            app: found.clone(),
            request,
            now,
            returned: None,
        })
    }

    /// Holds a kept request against the app again: how it is set up can have changed since.
    async fn judge_again(
        &self,
        headers: &HeaderMap,
        request: KeptRequest,
        returned: Return,
    ) -> Result<Turn, PageProblem> {
        let keys = self.keys(Some(request.owner)).await?;
        let found = self.to_open(request.owner, request.app).await?;
        // It was removed, or got another connection. Whoever opens it again is told by that one.
        let found = found.ok_or(PageProblem::RequestOver)?;
        let set_up = app(&found.connection).map_err(Failed::new)?;
        let through = returned.through;
        let at = request
            .address
            .clone()
            .map_or(AnswerAt::First, AnswerAt::Address);
        let is_unproven = found.connection.checks_requests && !request.proven;
        let refusal = if is_unproven && request.id.is_some() {
            Some(Refusal::NotSigned)
        } else {
            request.to(&set_up).err()
        };
        if let Some(why) = refusal {
            return Err(self
                .does_not_hold(headers, &found, through, &at, why)
                .await?);
        }
        Ok(Turn {
            issuer: self.issuer().await?,
            keys,
            app: found,
            request,
            now: OffsetDateTime::now_utc(),
            returned: Some(returned),
        })
    }

    /// Writes down why a request does not hold against its app, for the page that says so.
    async fn does_not_hold(
        &self,
        headers: &HeaderMap,
        app: &SamlApp,
        through: Option<OrganizationId>,
        at: &AnswerAt,
        why: Refusal,
    ) -> Result<PageProblem, Failed> {
        let wrong = match why {
            Refusal::NotRegistered | Refusal::NoAddress => Wrong::address(at, &app.connection),
            why => Wrong::refused(why),
        };
        let by = self.visits();
        let by = by.who_asks(headers, app.app.id, app.owner, through).await;
        let reference = self.note(app.owner, Some(&app.app), wrong, by).await?;
        Ok(match why {
            Refusal::NotRegistered | Refusal::NoAddress => PageProblem::Address {
                app: Some(app.app.title.clone()),
                reference,
            },
            // Somebody went back to it, or had it in a tab. It helps to begin again.
            Refusal::TooOld => PageProblem::RequestOver,
            _ => PageProblem::Request { reference },
        })
    }

    async fn note(
        &self,
        owner: OrganizationId,
        app: Option<&Mention<AppId>>,
        wrong: Wrong,
        by: Option<CameAs>,
    ) -> Result<String, Failed> {
        let reference = new_reference().map_err(Failed::new)?;
        let event = Event::AppRequestRefused {
            app: app.cloned(),
            why: wrong.why,
            sign_in: None,
            sent: wrong.sent,
            allowed: wrong.allowed,
            asked_at: Some(AskedAt::SignIn),
            told_app: wrong.told,
            saml: Some(wrong.saml),
        };
        let noted = &self.storage;
        let noted = noted.app_request_refused(Some(owner), by, &event, &reference, self.from);
        let noted = noted.await;
        Ok(self.visits().noted(noted, reference))
    }

    async fn answer(&self, headers: &HeaderMap, turn: &Turn) -> Result<Response, PageProblem> {
        let answer = self.let_in(headers, turn).await;
        self.or_excused(turn, answer).await
    }

    /// An app that asked quietly may have nobody there to read a page of ours. Where there was no room for its question
    /// it is told in its own words that nobody was signed in without one, whoever is there: the same as of nobody, so it
    /// learns nothing of them. There are only so many of these, and then it is the page.
    async fn or_excused(
        &self,
        turn: &Turn,
        answer: Result<Response, PageProblem>,
    ) -> Result<Response, PageProblem> {
        use PageProblem::{ManySignIn, TooManyTries};
        let is_no_room = matches!(answer, Err(ManySignIn | TooManyTries { .. }));
        if !is_no_room || !turn.request.quietly || !self.signing.may_excuse() {
            return answer;
        }
        let excuse = self.no_answer_if_there(turn, WhyNot::NotSignedIn, None);
        match timeout(EXCUSED_WITHIN, excuse).await {
            Ok(Ok(excused)) => Ok(excused),
            _ => answer,
        }
    }

    /// Lets the person in to the app, or sends them to what is missing.
    async fn let_in(&self, headers: &HeaderMap, turn: &Turn) -> Result<Response, PageProblem> {
        let request = &turn.request;
        let visits = self.visits();
        let Some(session) = visits.session(headers, &turn.issuer, turn.now).await? else {
            return self.sign_in(headers, turn, None).await;
        };
        let someone = Some(session.person);
        let is_back = turn.returned.is_some();
        let signed_in_at = session.last_shown(request.again);
        // Before they are asked to choose anything, which they would be asked again after signing in.
        if !signed_in_at.is_some_and(|at| request.takes(at, is_back)) {
            return self.sign_in(headers, turn, someone).await;
        }
        // Someone who has just signed in for this is not asked over and over.
        let just_now = is_back && signed_in_at >= Some(request.at);
        let through = turn.returned.and_then(|returned| returned.through);

        let (app, person) = (turn.app.app.id, session.person);
        let decided = decide_access(&self.storage, person, app, through, session.id, turn.now);
        match decided.await.map_err(Failed::stored::<S>)? {
            // Some of what they proved can be older than the last of it.
            Decision::Granted(granted) if !request.takes(granted.auth_time(), is_back) => {
                self.sign_in(headers, turn, someone).await
            }
            Decision::Granted(granted)
                if !session
                    .last_shown_to(granted.place().organization, request.again)
                    .is_some_and(|at| request.takes(at, is_back)) =>
            {
                self.sign_in(headers, turn, someone).await
            }
            Decision::Granted(granted) => {
                let by = CameAs {
                    person,
                    through: granted.place().organization,
                };
                let connection = &turn.app.connection;
                // Only the app's own wishes are left aside then. Who gets in was decided above.
                let anyway = connection.answers_anyway;
                if !anyway && !is_name_as_asked(connection, request) {
                    return self.is_not_as_asked(turn, WhyNot::AnotherName, by).await;
                }
                if !anyway && !Decided::of(&granted, connection).is_as_asked(request) {
                    let can_be = request.wants.way.as_ref().is_some_and(is_possible);
                    if !just_now && !request.quietly && can_be {
                        return self.sign_in(headers, turn, someone).await;
                    }
                    return self.is_not_as_asked(turn, WhyNot::AnotherWay, by).await;
                }
                self.open(headers, turn, granted, session.has_own_sign_in())
                    .await
            }
            Decision::Refused(refused) => self.refuse(headers, turn, &session, &refused).await,
            Decision::Choose(_) if request.quietly => {
                self.no_answer(turn, WhyNot::NotSignedIn, someone).await
            }
            Decision::Choose(choices) => {
                let Some(returned) = turn.returned else {
                    return self.send_on(headers, turn, CONTINUE).await;
                };
                let (issuer, id) = (&turn.issuer, returned.request);
                let title = turn.app.app.title.clone();
                let go_on = format!("{issuer}{CONTINUE}?request={id}");
                let of = self.of_app(turn).await?;
                let choosing = Choosing::of(issuer.to_string(), title, of, choices, &go_on);
                Ok(self.pages.choose(choosing))
            }
        }
    }

    fn by<'a>(&self, headers: &'a HeaderMap, turn: &'a Turn) -> By<'a> {
        By {
            headers,
            issuer: &turn.issuer,
            from: self.from,
            person: None,
            at: Some((turn.app.owner, turn.app.app.id)),
        }
    }

    async fn is_not_as_asked(
        &self,
        turn: &Turn,
        why: WhyNot,
        by: CameAs,
    ) -> Result<Response, PageProblem> {
        let (app, person) = (&turn.app, by.person);
        let wrong = Wrong::not_as_asked(why, &turn.request, &app.connection);
        self.note(app.owner, Some(&app.app), wrong, Some(by))
            .await?;
        self.no_answer(turn, why, Some(person)).await
    }

    /// `person` is who is signed in, if anybody is.
    async fn sign_in(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        person: Option<PersonId>,
    ) -> Result<Response, PageProblem> {
        if turn.request.quietly {
            if person.is_none() {
                // Anybody can ask this, and it is work.
                self.visits()
                    .may_ask_quietly(&self.by(headers, turn))
                    .await?;
            }
            return self.no_answer(turn, WhyNot::NotSignedIn, person).await;
        }
        self.send_on(headers, turn, "/sign-in").await
    }

    /// The page that they are sent to decides again, and writes down why it was refused. Without a page it is
    /// written down here.
    async fn refuse(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        session: &Session,
        refused: &Refused,
    ) -> Result<Response, PageProblem> {
        if refused.reason == Reason::ProofMissing(Missing::SignIn) {
            return self.sign_in(headers, turn, Some(session.person)).await;
        }
        if !turn.request.quietly {
            return self.send_on(headers, turn, "/no-access").await;
        }
        let reference = new_reference().map_err(Failed::new)?;
        let (person, app) = (session.person, &turn.app.app);
        let noted = self
            .storage
            .app_refused(person, app, refused, None, None, &reference);
        let noted = noted.await;
        self.visits().noted(noted, reference);
        let why = match refused.reason {
            Reason::ProofMissing(_) => WhyNot::NotSignedIn,
            _ => WhyNot::Denied,
        };
        self.no_answer(turn, why, Some(person)).await
    }

    /// Writes down that they open it, and answers. Whatever can fail before that is done before.
    async fn open(
        &self,
        headers: &HeaderMap,
        turn: &Turn,
        granted: Granted,
        has_own_sign_in: bool,
    ) -> Result<Response, PageProblem> {
        let request = &turn.request;
        let of = self.of_app(turn).await?;
        let signer = self.signer(turn)?;
        let connection = &turn.app.connection;
        let decided = Arc::new(Decided::of(&granted, connection));
        let person = granted.person();
        let reference = new_reference().map_err(Failed::new)?;
        let is_too_much = decided.can_be_too_much(&turn.app.connection) && {
            let (decided, signer) = (decided.clone(), signer.clone());
            let (app, request, now) = (turn.app.clone(), request.clone(), turn.now);
            let tried = move || decided.is_too_much(&app, &request, &signer, now);
            let place = self.signing.place(turn.app.owner, person)?;
            let tried = place.sign(tried).await?;
            tried.map_err(Failed::new)?
        };
        if is_too_much {
            let noted = self
                .storage
                .saml_answer_too_long(&granted, &reference)
                .await;
            let reference = self.visits().noted(noted, reference);
            if request.quietly {
                return self.no_answer(turn, WhyNot::Failed, Some(person)).await;
            }
            return Err(PageProblem::TooMuchToSay { reference });
        }
        let ids = Ids {
            answer: new_answer_id().map_err(Failed::new)?,
            assertion: new_answer_id().map_err(Failed::new)?,
        };
        let mut not_kept = Vec::new();
        if request.wants.conditions {
            not_kept.push(NotKept::Limits);
        }
        if request.wants.attributes.is_some() {
            not_kept.push(NotKept::AttributeSet);
        }
        if !decided.is_as_asked(request) {
            not_kept.push(NotKept::Way);
        }
        if !is_name_as_asked(connection, request) {
            not_kept.push(NotKept::Name);
        }
        let opening = SamlOpening {
            answers: turn
                .returned
                .map(|returned| (returned.request, returned.browser)),
            request: request.id.as_deref(),
            address: request.address.as_deref(),
            reference: &reference,
            // What an address says of them is not for whoever runs an outside login that signed them in.
            may_ask: !request.quietly && has_own_sign_in,
            not_kept: &not_kept,
        };
        let through = granted.place().organization;
        // Before it is saved, so that nobody is told afterwards that there are too many.
        let place = self.signing.place(turn.app.owner, person)?;
        let opened = self.storage.open_by_saml(granted, opening, turn.now).await;
        let sign_in = match opened.map_err(Failed::stored::<S>)? {
            SamlOpened::Opened(sign_in) => sign_in,
            SamlOpened::SessionOver => return self.sign_in(headers, turn, None).await,
            SamlOpened::RequestOver | SamlOpened::SentAgain => {
                return Err(PageProblem::RequestOver);
            }
            // Named also where there is one alone, so that the page asks for the one that this was about.
            SamlOpened::AddressNotSaid => {
                return self
                    .send_through(headers, turn, "/address", Some(through))
                    .await;
            }
            SamlOpened::NoAddress
            | SamlOpened::AnothersName
            | SamlOpened::Changed
            | SamlOpened::AddressGone
                if request.quietly =>
            {
                let why = WhyNot::Denied;
                return self.no_answer_if_there(turn, why, Some(person)).await;
            }
            // It was changed in this moment, and is looked at again.
            SamlOpened::AddressGone => return Err(PageProblem::RequestOver),
            SamlOpened::NoAddress => return Err(PageProblem::NoAddress),
            SamlOpened::AnothersName => {
                return Err(PageProblem::AnothersName { reference });
            }
            // The page decides again, and finds what was taken away.
            SamlOpened::Changed => return self.send_on(headers, turn, "/no-access").await,
        };
        let (request, now) = (request.clone(), turn.now);
        let sign = move || {
            let who = (sign_in.name.as_str(), &sign_in.profile);
            decided.answer(&sign_in.app, &request, who, ids, &signer, now)
        };
        let posted = place.sign(sign).await?.map_err(Failed::new)?;
        let mut response = self.post(turn, of, &posted);
        if let Some(returned) = turn.returned {
            let request = returned.request.as_uuid();
            let ours = Cookies::of(&turn.issuer);
            set_cookie(&mut response, &ours.clear_for(TokenKind::Browser, request))?;
        }
        Ok(response)
    }

    /// Something was taken away since the request was held against the app, and the address can be what was.
    async fn no_answer_if_there(
        &self,
        turn: &Turn,
        why: WhyNot,
        person: Option<PersonId>,
    ) -> Result<Response, PageProblem> {
        let app = self.to_open(turn.app.owner, turn.app.app.id).await?;
        let turn = &Turn {
            issuer: turn.issuer.clone(),
            keys: turn.keys.clone(),
            app: app.ok_or(PageProblem::RequestOver)?,
            request: turn.request.clone(),
            now: turn.now,
            returned: None,
        };
        self.no_answer(turn, why, person).await
    }

    fn signer(&self, turn: &Turn) -> Result<Signer, Failed> {
        open(&self.ring, &turn.keys, turn.app.app.id).map_err(Failed::new)
    }

    /// Tells the app that nothing came of it, and no more than the standard has words for.
    async fn no_answer(
        &self,
        turn: &Turn,
        why: WhyNot,
        person: Option<PersonId>,
    ) -> Result<Response, PageProblem> {
        let of = self.of_app(turn).await?;
        let set_up = app(&turn.app.connection).map_err(Failed::new)?;
        if turn.request.to(&set_up).is_err() {
            return Err(PageProblem::RequestOver);
        }
        let (signer, request, now) = (self.signer(turn)?, turn.request.clone(), turn.now);
        let id = new_answer_id().map_err(Failed::new)?;
        let sign = move || {
            let answer = NoAnswer {
                to: request.to(&set_up)?,
                answers: request.id.as_deref(),
                id,
                now,
                why,
            };
            answer.sign(&signer)
        };
        let (signing, owner) = (&self.signing, turn.app.owner);
        let posted = match person {
            Some(person) => signing.place(owner, person)?.sign(sign).await,
            None => signing.for_a_stranger(owner, self.from, sign).await,
        };
        let posted = posted?.map_err(Failed::new)?;
        Ok(self.post(turn, of, &posted))
    }

    /// Whose the app is and how it looks, for a page of ours. It is asked before the sign-in is
    /// saved, since the same request cannot be sent again after that.
    async fn of_app(&self, turn: &Turn) -> Result<Option<OfApp>, Failed> {
        let of = self.storage.of_app(turn.app.app.id).await;
        of.map_err(Failed::stored::<S>)
    }

    fn post(&self, turn: &Turn, of: Option<OfApp>, posted: &Posted) -> Response {
        self.pages.post(Posting {
            issuer: turn.issuer.to_string(),
            app: turn.app.app.title.clone(),
            of,
            address: posted.address().to_owned(),
            answer: posted.field(),
            relay_state: turn.request.relay_state.clone(),
        })
    }

    /// Sends the person to a page of ours with the request that they came with, which is kept unless it is
    /// already.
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
        // The sign-in page has to have an outside login's server say when, or its word does not count.
        let again = if path == "/sign-in" && turn.request.again {
            "&again=1"
        } else {
            ""
        };
        let to = |request| format!("{}{path}?request={request}{through}{again}", turn.issuer);
        if let Some(returned) = turn.returned {
            return Ok(redirect(&to(returned.request))?);
        }
        let data = match turn.request.data() {
            Ok(data) => data,
            Err(why) => {
                let at = AnswerAt::First;
                let app = &turn.app;
                return Err(self.does_not_hold(headers, app, None, &at, why).await?);
            }
        };
        let request = PendingRequest {
            app: Some(turn.app.app.clone()),
            continue_at: CONTINUE.to_owned(),
            data,
        };
        let by = self.by(headers, turn);
        Ok(self.visits().keep_and_send(&by, &request, to).await?)
    }
}
