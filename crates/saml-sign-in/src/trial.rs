//! A test sign-in: someone who looks after an app opens it as themselves, up to the moment at which the app
//! would be told, and sees what that would be (ticket 32f).
//!
//! What the app asks for is held against it, and the person judged, by the same functions as when the app
//! sends them. Then it ends on a page: no answer is made that anybody could bring to the app, no id of a
//! request is used up, nobody gets a name there, and nothing is written down. Only what has to wait for a
//! sign-in is kept, as for any page of ours.
//!
//! It is for whoever may read the log of the organization that the app belongs to. Everyone else gets one
//! page, whether there is such an app or not.

use std::sync::Arc;

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Response;
use hallkeep_core::{
    AppId, CameFrom, Compared, OrganizationId, PendingRequest, Reason, SamlApp, SamlConnection,
    SamlFault, SamlKeys, SamlNaming, SamlSigned, SamlSource, SamlStop, Session, TriedThrough,
    compare, decide_trying, shown_fingerprint,
};
use hallkeep_saml::{AnswerAt, Asked, REQUEST_COUNTS_FOR, Refusal, Sent, WhyNot};
use hallkeep_visits::{By, Failed, GoOn, redirect};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::answer::{Decided, is_name_as_asked};
use crate::keys::open_with_certificate;
use crate::problem::{PageProblem, Wrong};
use crate::visit::sign_in_at;
use crate::{KeptRequest, NoApp, Pages, Storage, TRIED, Visiting, app, from_which};

/// Bytes that are kept while somebody signs in. Nobody has looked at them by then. After signing in, a link
/// with more in it can be opened again.
const LONGEST_KEPT: usize = 8 * 1024;

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    /// The app's title.
    pub app: String,
    /// Its short name, for the command.
    pub name: String,
    /// The first thing that is wrong with what the app sent.
    pub fault: Option<TrialFault>,
    /// Why the person themselves would not get in as things are.
    pub refused: Option<Reason>,
    /// What stands in their way once they were given access.
    pub kept_out: Option<KeptOut>,
    /// None when something is wrong with the request.
    pub told: Option<WouldBeTold>,
    /// Whether this was the app's own request, and not a sign-in that begins here.
    pub is_its_own: bool,
    /// When the app says that it made a request that is too old to be answered. That is not held against it here,
    /// and it is right only if it was tried then.
    pub dated: Option<OffsetDateTime>,
    /// None when what stands in the way is not of one organization.
    pub through: Option<TriedThrough>,
    /// The app wants no page shown, and they would have to choose an organization on one.
    pub is_not_asked: bool,
    /// Whether it asks for a kind of name or a way to sign in that it does not get, and is answered anyway.
    pub is_answered_anyway: bool,
    /// Whether it asks for a way to sign in, and lets nobody in who took another.
    pub asks_for_way: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrialFault {
    /// What the log would call it. None where it holds nothing against the request: it is another app's, or it can
    /// have only one answer.
    pub code: Option<SamlFault>,
    pub detail: String,
    /// What was sent, when it can be shown, and what would have been right.
    pub sent: Option<String>,
    pub allowed: Vec<String>,
    /// For an address: the nearest one that it has.
    pub compared: Option<Compared>,
}

/// Why somebody who has access would not get in all the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptOut {
    /// They did not sign in as the app asks. This says what would do.
    Way(String),
    Stop(SamlStop),
}

/// What the answer would say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WouldBeTold {
    pub address: String,
    /// What they would be called. None where they have no name there yet.
    pub name: Option<String>,
    pub naming: SamlNaming,
    /// Each by its name, with where it comes from. One without a value is left out of the answer.
    pub attributes: Vec<(String, SamlSource, Vec<String>)>,
    /// How they signed in, as the standard calls it. None where that is not what the app asked for.
    pub way: Option<String>,
    pub signed: SamlSigned,
    /// The fingerprint of the certificate that the app needs.
    pub certificate: String,
}

/// What is kept while somebody signs in. All of it came with the link, and none of it was looked up.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wish {
    owner: OrganizationId,
    app: AppId,
    /// What the app sent by redirect, letter for letter: a signature is over these.
    sent: Option<String>,
}

/// A request that holds, or a sign-in that begins here.
struct Holds {
    request: KeptRequest,
    dated: Option<OffsetDateTime>,
}

pub async fn begin<S: Storage, P: Pages>(
    State(visiting): State<Visiting<S, P>>,
    from: Option<Extension<CameFrom>>,
    Path((owner, app)): Path<(String, String)>,
    RawQuery(sent): RawQuery,
    headers: HeaderMap,
) -> Response {
    let visiting = visiting.from(from);
    let answer = async {
        let (Ok(owner), Ok(app)) = (owner.parse(), app.parse()) else {
            return Err(PageProblem::NotToTry);
        };
        let sent = sent.filter(|sent| !sent.is_empty());
        let wish = Wish { owner, app, sent };
        visiting.begin_trial(&headers, &wish).await
    };
    visiting.show(answer.await, &headers)
}

/// Where someone comes back to who had to sign in first.
pub async fn go_on<S: Storage, P: Pages>(
    State(visiting): State<Visiting<S, P>>,
    from: Option<Extension<CameFrom>>,
    asked: Result<Query<GoOn>, QueryRejection>,
    headers: HeaderMap,
) -> Response {
    let visiting = visiting.from(from);
    let answer = async {
        let Query(asked) = asked.map_err(|_| PageProblem::RequestOver)?;
        let (wish, _) = visiting.visits().kept(&headers, &asked, TRIED).await?;
        visiting.begin_trial(&headers, &wish).await
    };
    visiting.show(answer.await, &headers)
}

impl TrialFault {
    fn of(wrong: Wrong) -> Self {
        let sent = wrong.sent.unwrap_or_default();
        let is_address = wrong.saml == SamlFault::Address;
        let detail = match wrong.told {
            Some(told) => told.detail,
            None if is_address => {
                "It wants to be answered at an address (AssertionConsumerService) that it does not have here."
                    .to_owned()
            }
            None => format!("It sent {sent}."),
        };
        Self {
            code: Some(wrong.saml),
            detail,
            compared: compare(&sent, &wrong.allowed, false)
                .filter(|_| is_address && sent.contains("://")),
            sent: is_address.then_some(sent),
            allowed: wrong.allowed,
        }
    }

    /// The log has an address in its short form. Whoever tries it has the whole of it anyway.
    fn of_address(at: &AnswerAt, connection: &SamlConnection) -> Self {
        let mut wrong = Wrong::address(at, connection);
        if let AnswerAt::Address(whole) = at {
            wrong.sent = Some(whole.clone());
        }
        Self::of(wrong)
    }

    /// It asks for no page, and for something that nobody does without one.
    fn of_nobody() -> Self {
        Self {
            code: None,
            detail: "It asks for a new sign-in (ForceAuthn) and for an answer without a page (IsPassive) at once. Nobody signs in without a page, so the answer is always that nobody could (NoPassive). The app has to leave out one of the two.".to_owned(),
            sent: None,
            allowed: Vec::new(),
            compared: None,
        }
    }

    /// It names another app than the one that is tried. `other` is the title of the one that it names.
    fn of_another(sent: &str, saved: &SamlApp, other: Option<&str>) -> Self {
        let id = &saved.connection.id;
        let whose = other.map(|title| format!(" The request is from {title}."));
        let whose = whose.unwrap_or_default();
        if sent == id {
            return Self {
                code: None,
                detail: format!(
                    "Another app here has the same id, and the request is to be answered at an address of that one.{whose}"
                ),
                sent: None,
                allowed: Vec::new(),
                compared: None,
            };
        }
        Self {
            code: Some(SamlFault::NoApp),
            detail: format!(
                "The app calls itself something else (Issuer) than it does here.{whose}"
            ),
            sent: Some(sent.to_owned()),
            allowed: vec![id.clone()],
            compared: None,
        }
    }
}

impl<S: Storage, P: Pages> Visiting<S, P> {
    async fn begin_trial(&self, headers: &HeaderMap, wish: &Wish) -> Result<Response, PageProblem> {
        let issuer = self.issuer().await?;
        let now = OffsetDateTime::now_utc();
        match self.visits().session(headers, &issuer, now).await? {
            Some(session) => {
                let trial = self.trial(&session, wish, now).await?;
                Ok(self.pages.tried(trial.ok_or(PageProblem::NotToTry)?))
            }
            None => self.sign_in_to_try(headers, &issuer, wish).await,
        }
    }

    /// Nothing is looked up for someone who is not known, so nothing can be told from this.
    async fn sign_in_to_try(
        &self,
        headers: &HeaderMap,
        issuer: &str,
        wish: &Wish,
    ) -> Result<Response, PageProblem> {
        let data = serde_json::to_string(wish).map_err(Failed::new)?;
        if data.len() > LONGEST_KEPT {
            return Ok(redirect(&format!("{issuer}/sign-in"))?);
        }
        let request = PendingRequest {
            app: None,
            continue_at: TRIED.to_owned(),
            data,
        };
        let by = By {
            headers,
            issuer,
            from: self.from,
            person: None,
            // Whether there is such an app would have to be looked up.
            at: None,
        };
        let to = |request| format!("{issuer}/sign-in?request={request}");
        Ok(self.visits().keep_and_send(&by, &request, to).await?)
    }

    /// None when it is not theirs to try, or there is no such app. Whoever they are is judged before anything
    /// of the request is read.
    async fn trial(
        &self,
        session: &Session,
        wish: &Wish,
        now: OffsetDateTime,
    ) -> Result<Option<Trial>, PageProblem> {
        let Some(app) = self.to_open(wish.owner, wish.app).await? else {
            return Ok(None);
        };
        let (person, id) = (session.person, app.app.id);
        let tried = decide_trying(&self.storage, person, id, None, session.id, now).await;
        let Some(tried) = tried.map_err(Failed::stored::<S>)? else {
            return Ok(None);
        };
        let keys = self.storage.saml_signing(app.owner).await;
        let Some(keys) = keys.map_err(Failed::stored::<S>)? else {
            return Ok(None);
        };
        let mut trial = Trial {
            app: app.app.title.clone(),
            name: app.app.name.clone(),
            fault: None,
            refused: tried.now.as_ref().err().cloned(),
            kept_out: None,
            told: None,
            is_its_own: wish.sent.is_some(),
            dated: None,
            through: tried.through.clone(),
            is_not_asked: false,
            is_answered_anyway: false,
            asks_for_way: false,
        };
        let held = match &wish.sent {
            Some(sent) => self.held(&app, &keys, sent, now).await?,
            None => Ok(Holds {
                request: KeptRequest::begun_here(&app, now),
                dated: None,
            }),
        };
        let Holds { request, dated } = match held {
            Ok(held) => held,
            Err(fault) => {
                trial.fault = Some(fault);
                return Ok(Some(trial));
            }
        };
        trial.dated = dated;

        // In the order in which it is looked at when the app sends someone.
        if request.quietly && !request.takes(now, false) {
            trial.fault = Some(TrialFault::of_nobody());
            return Ok(Some(trial));
        }
        let choices = trial.through.as_ref().map(|through| &through.choices);
        trial.is_not_asked = request.quietly && choices.is_some_and(|choices| !choices.is_empty());
        let connection = &app.connection;
        let through = tried.tells.as_ref().map(|tells| tells.organization.id);
        let (Some(through), Some(decided)) = (through, Decided::tried(tried, connection)) else {
            // They come through another organization, whose rules they have not met.
            return Ok(Some(trial));
        };
        let is_name = is_name_as_asked(connection, &request);
        let is_way = decided.is_as_asked(&request);
        trial.is_answered_anyway = connection.answers_anyway && !(is_name && is_way);
        trial.asks_for_way = !connection.answers_anyway && request.wants.way.is_some();
        if !connection.answers_anyway && !is_name {
            let wrong = Wrong::not_as_asked(WhyNot::AnotherName, &request, connection);
            trial.fault = Some(TrialFault::of(wrong));
            return Ok(Some(trial));
        }
        if !connection.answers_anyway && !is_way {
            let wrong = Wrong::not_as_asked(WhyNot::AnotherWay, &request, connection);
            let is_theirs = wrong.saml == SamlFault::WayNotMet;
            let fault = TrialFault::of(wrong);
            if !is_theirs {
                trial.fault = Some(fault);
                return Ok(Some(trial));
            }
            trial.kept_out = Some(KeptOut::Way(fault.detail));
        }

        let would = self
            .storage
            .saml_would_tell(person, session.id, app.owner, id, through)
            .await;
        let Some(would) = would.map_err(Failed::stored::<S>)? else {
            return Ok(None);
        };
        let opened = open_with_certificate(&self.ring, &keys, app.app.id);
        let (signer, signs) = opened.map_err(Failed::new)?;
        // It has a made-up name and was over long ago, but the groups, the roles and the key are the real ones. An
        // app that does not look at the clock would take it, so it never leaves the function that measures it.
        let long_ago = OffsetDateTime::UNIX_EPOCH;
        let decided = Arc::new(decided);
        let is_too_much = decided.can_be_too_much(connection) && {
            let place = self.signing.place(app.owner, person)?;
            let (decided, app, request) = (decided.clone(), app.clone(), request.clone());
            let tried = move || decided.is_too_much(&app, &request, &signer, long_ago);
            let tried = place.sign(tried).await?;
            tried.map_err(Failed::new)?
        };
        let stop = is_too_much.then_some(SamlStop::ToldTooMuch).or(would.stop);
        trial.kept_out = trial.kept_out.or(stop.map(KeptOut::Stop));
        let set_up = crate::app(connection).map_err(Failed::new)?;
        let to = request.to(&set_up).map_err(Failed::new)?;
        let attributes = decided.attributes(connection, &would.profile);
        let attributes = connection.attributes.iter().zip(attributes);
        trial.told = Some(WouldBeTold {
            address: to.address().to_owned(),
            name: would.name,
            naming: connection.naming.clone(),
            attributes: attributes
                .map(|(set, told)| (set.name.clone(), set.from, told.told()))
                .collect(),
            way: decided.class(&request),
            signed: connection.signed,
            certificate: shown_fingerprint(&signs.fingerprint()),
        });
        Ok(Some(trial))
    }

    /// Holds what the app sent against it, as when it comes at the app's address for signing in. Nothing is
    /// written down of what does not hold.
    async fn held(
        &self,
        saved: &SamlApp,
        keys: &SamlKeys,
        sent: &str,
        now: OffsetDateTime,
    ) -> Result<Result<Holds, TrialFault>, Failed> {
        let refused = |wrong| Ok(Err(TrialFault::of(wrong)));
        let asked = match Asked::read(Sent::Redirect { query: sent }) {
            Ok(asked) => asked,
            Err(why) => return refused(Wrong::refused(why)),
        };
        let at = asked.answer_at().clone();
        let apps = self.storage.saml_apps_called(saved.owner, asked.issuer());
        let apps = apps.await.map_err(Failed::stored::<S>)?;
        let connection = &saved.connection;
        match from_which(&apps, &at) {
            Ok(found) if found.app.id == saved.app.id => {}
            Ok(other) => {
                let title = Some(other.app.title.as_str());
                let fault = TrialFault::of_another(asked.issuer(), saved, title);
                return Ok(Err(fault));
            }
            Err(_) if asked.issuer() != connection.id => {
                return Ok(Err(TrialFault::of_another(asked.issuer(), saved, None)));
            }
            Err(NoApp::NotRegistered) => {
                return Ok(Err(TrialFault::of_address(&at, connection)));
            }
            Err(why) => return refused(Wrong::no_app(why, &at)),
        }
        let sent_at = asked.sent_at();
        let dated = sent_at.filter(|sent_at| now - *sent_at > REQUEST_COUNTS_FOR);
        let as_if = dated.unwrap_or(now);
        let set_up = app(connection).map_err(Failed::new)?;
        let held = asked.of(&set_up, &sign_in_at(keys), as_if);
        Ok(match held {
            Ok(request) => Ok(Holds {
                request: KeptRequest::of(saved, request, now),
                dated,
            }),
            Err(Refusal::NotRegistered | Refusal::NoAddress) => {
                Err(TrialFault::of_address(&at, connection))
            }
            Err(why) => Err(TrialFault::of(Wrong::refused(why))),
        })
    }
}
