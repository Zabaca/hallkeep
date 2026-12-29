//! A test sign-in: someone who looks after an app opens it as themselves, up to the moment at which the
//! app would be told, and sees what that would be.
//!
//! What the app asks for is read, and the person judged, by the same functions as when the app sends
//! them. Then it ends on a page: no code or token is made, no admission and no sign-in to the app, nothing is written
//! down, and nobody is sent to the app. Only a request that has to wait for a sign-in is kept, as for
//! any page of ours.
//!
//! It is for whoever may read the log of the organization that the app belongs to. Everyone else gets one
//! answer, whether there is such an app or not.

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, RawQuery, State};
use axum::http::HeaderMap;
use axum::response::Response;
use hallkeep_core::{
    CameFrom, Compared, ConnectedApp, PendingRequest, Reason, RequestFault, Session, TriedThrough,
    compare, decide_trying,
};
use hallkeep_visits::{By, Failed, GoOn, redirect};
use serde_json::Value;
use time::OffsetDateTime;
use url::form_urlencoded;

use crate::authorize::another_address;
use crate::claims::{how, tell, tell_in_id_token};
use crate::parameters::Parameters;
use crate::problem::{PageProblem, Wrong};
use crate::redirect::is_allowed;
use crate::wanted::{HINT, Wanted};
use crate::{App, Pages, Storage, TRIED};

/// Says that the other parameters are what the app sent, and that what is not there was missing. Without
/// it, a request with nothing but the client_id would be taken for one to be made up.
const AS_SENT: &str = "as_sent";

/// Those of an authorization request, because what is wrong with any of them is wrong with the request,
/// and the one of our own.
const PARAMETERS: &[&str] = &[
    AS_SENT,
    "client_id",
    "redirect_uri",
    "response_type",
    "response_mode",
    "scope",
    "state",
    "nonce",
    "code_challenge",
    "code_challenge_method",
    "prompt",
    "max_age",
    "id_token_hint",
    "organization",
    "login_hint",
    "acr_values",
    "claims",
    "request",
    "request_uri",
    "registration",
];

/// How many bytes are kept while someone signs in.
const LONGEST_KEPT: usize = 4096;

/// What an app that has no more than its settings would ask for.
const USUAL_SCOPES: &str = "openid profile email groups roles";
/// The challenge of RFC 7636, appendix B. No code comes of it.
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    /// The app's title.
    pub app: String,
    /// Its short name, for the command.
    pub name: String,
    /// The first thing that is wrong with what the app asks for.
    pub fault: Option<TrialFault>,
    /// Why the person themselves would not get in as things are.
    pub refused: Option<Reason>,
    /// Where the app would be told.
    pub address: Option<String>,
    /// What it would be told of them, in the ID token and then from userinfo. Empty when it asks for
    /// something wrong.
    pub id_token: Vec<(String, String)>,
    pub userinfo: Vec<(String, String)>,
    /// Whether it asks for an email address, and they have not shown one to be theirs.
    pub is_without_address: bool,
    /// Whether this was the app's own request, and not one made from how it is set.
    pub is_its_own: bool,
    /// The request names an organization, and what is said is of that one.
    pub is_named: bool,
    /// None when the named one is not theirs.
    pub through: Option<TriedThrough>,
    /// The app wants no page shown, and they would have to choose an organization on one.
    pub is_not_asked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrialFault {
    pub why: RequestFault,
    /// In the words that the app would be told.
    pub detail: String,
    /// What it sent, when that can be shown, and what would have been right.
    pub sent: Option<String>,
    pub allowed: Vec<String>,
    /// For an address: the nearest one that it has.
    pub compared: Option<Compared>,
}

impl TrialFault {
    fn of(wrong: Wrong, app: &ConnectedApp) -> Self {
        let (sent, allowed) = wrong.beside();
        let compared = match (wrong.why, sent) {
            (RequestFault::RedirectAddress, Some(sent)) => {
                compare(sent, allowed, app.secret.is_none())
            }
            _ => None,
        };
        Self {
            why: wrong.why,
            sent: sent.map(str::to_owned),
            allowed: allowed.to_vec(),
            compared,
            detail: wrong.detail,
        }
    }
}

pub async fn begin<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    RawQuery(sent): RawQuery,
    headers: HeaderMap,
) -> Response {
    let sent = Parameters::read(sent.unwrap_or_default().as_bytes(), PARAMETERS);
    let app = app.from(from);
    app.show(app.begin_trial(&headers, sent).await, &headers)
}

/// Where someone comes back to who had to sign in first.
pub async fn go_on<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    asked: Result<Query<GoOn>, QueryRejection>,
    headers: HeaderMap,
) -> Response {
    let app = app.from(from);
    let answer = async {
        let Query(asked) = asked.map_err(|_| PageProblem::RequestOver)?;
        let (kept, _) = app.visits().kept::<String>(&headers, &asked, TRIED).await?;
        let sent = Parameters::read(kept.as_bytes(), PARAMETERS);
        app.begin_trial(&headers, sent).await
    };
    app.show(answer.await, &headers)
}

/// What an app would ask for by how it is set, when nothing but the app was named.
fn by_its_settings(sent: Parameters, app: &ConnectedApp) -> Parameters {
    let address = app.redirect_addresses.first().map_or("", String::as_str);
    sent.or("redirect_uri", address)
        .or("response_type", "code")
        .or("scope", USUAL_SCOPES)
        .or("code_challenge", CHALLENGE)
        .or("code_challenge_method", "S256")
}

/// The first thing that is wrong, in the order in which it is looked at when the app sends someone.
fn read(sent: &Parameters, app: &ConnectedApp) -> Result<(Wanted, String), Wrong> {
    let address = sent.get("redirect_uri").unwrap_or_default();
    if !is_allowed(app, address) {
        return Err(another_address(app, address));
    }
    Ok((Wanted::read(sent, app)?, address.to_owned()))
}

/// What is kept of it, or None when that is too long. A parameter that could not be read is kept as one
/// that still cannot be: twice. An ID token says who somebody is and is not looked at here, so of that
/// it is kept only that there was one.
fn written(sent: &Parameters) -> Option<String> {
    let mut query = form_urlencoded::Serializer::new(String::new());
    let mut left_out = 0;
    for name in PARAMETERS {
        match sent.get(name) {
            Some(hint) if *name == HINT => {
                left_out = hint.len();
                query.append_pair(name, "left out");
            }
            Some(value) => {
                query.append_pair(name, value);
            }
            None => {}
        }
    }
    for name in sent.faulty() {
        query.append_pair(name, "twice").append_pair(name, "twice");
    }
    let query = query.finish();
    // One that is itself too long is not passed over either.
    (query.len() + left_out <= LONGEST_KEPT).then_some(query)
}

/// As someone reads it, by its name.
fn listed(told: serde_json::Map<String, Value>) -> Vec<(String, String)> {
    let text = |value: Value| match value {
        Value::String(text) => text,
        other => other.to_string(),
    };
    told.into_iter()
        .map(|(name, value)| (name, text(value)))
        .collect()
}

impl<S: Storage, P: Pages> App<S, P> {
    async fn begin_trial(
        &self,
        headers: &HeaderMap,
        sent: Parameters,
    ) -> Result<Response, PageProblem> {
        let issuer = self.issuer().await?.ok_or(PageProblem::NotSetUp)?;
        let now = OffsetDateTime::now_utc();
        match self.visits().session(headers, &issuer, now).await? {
            Some(session) => {
                let trial = self.trial(&session, sent, now).await?;
                Ok(self.pages.tried(trial.ok_or(PageProblem::NotToTry)?))
            }
            None => self.sign_in_to_try(headers, &issuer, &sent).await,
        }
    }

    /// Nothing is looked up for someone who is not known, so nothing can be told from this.
    async fn sign_in_to_try(
        &self,
        headers: &HeaderMap,
        issuer: &str,
        sent: &Parameters,
    ) -> Result<Response, PageProblem> {
        // Few apps send as much. After signing in, the link can be opened again.
        let Some(query) = written(sent) else {
            return Ok(redirect(&format!("{issuer}/sign-in"))?);
        };
        let request = PendingRequest {
            app: None,
            continue_at: TRIED.to_owned(),
            data: serde_json::to_string(&query).map_err(Failed::new)?,
        };
        let by = By {
            headers,
            issuer,
            from: self.from,
            person: None,
            // Whose it is would have to be looked up.
            at: None,
        };
        let to = |request| format!("{issuer}/sign-in?request={request}");
        Ok(self.visits().keep_and_send(&by, &request, to).await?)
    }

    /// None when it is not theirs to try, or there is no such app.
    async fn trial(
        &self,
        session: &Session,
        sent: Parameters,
        now: OffsetDateTime,
    ) -> Result<Option<Trial>, Failed> {
        let Some(app) = self.app(sent.get("client_id")).await? else {
            return Ok(None);
        };
        // One that is no id is a fault of the request, which reading it finds.
        let named = sent.get("organization").and_then(|id| id.parse().ok());
        let tried = decide_trying(
            &self.storage,
            session.person,
            app.app.id,
            named,
            session.id,
            now,
        );
        let Some(tried) = tried.await.map_err(Failed::stored::<S>)? else {
            return Ok(None);
        };
        let is_its_own = !sent.is_only("client_id");
        let sent = if is_its_own {
            sent
        } else {
            by_its_settings(sent, &app)
        };
        let wanted = read(&sent, &app).and_then(|(wanted, address)| {
            let way = tried.tells.as_ref().map(|tells| how(&tells.proofs).1);
            if way.is_none_or(|way| wanted.takes_way(way)) {
                Ok((wanted, address))
            } else {
                Err(wanted.another_way())
            }
        });
        let mut trial = Trial {
            app: app.app.title.clone(),
            name: app.app.name.clone(),
            fault: None,
            refused: tried.now.err(),
            is_named: named.is_some(),
            through: tried.through,
            is_not_asked: false,
            address: None,
            id_token: Vec::new(),
            userinfo: Vec::new(),
            is_without_address: false,
            is_its_own,
        };
        match wanted {
            Err(wrong) => trial.fault = Some(TrialFault::of(wrong, &app)),
            Ok((wanted, address)) => {
                let choices = trial.through.as_ref().map(|through| &through.choices);
                trial.is_not_asked =
                    wanted.quietly && choices.is_some_and(|choices| !choices.is_empty());
                // Through a named organization that is none of theirs, or one whose rules they have not met, the
                // app would be told nothing.
                let Some(tells) = &tried.tells else {
                    return Ok(Some(trial));
                };
                let (person, session) = (session.person, session.id);
                let through = tells.organization.id;
                let profile =
                    self.storage
                        .profile(person, session, app.owner, app.app.id, Some(through));
                let profile = profile.await;
                let profile = profile.map_err(Failed::stored::<S>)?;
                let claims = wanted.claims_for(&app);
                let mut asks_for = claims.id_token.iter().chain(&claims.userinfo);
                trial.is_without_address =
                    profile.address.is_none() && asks_for.any(|name| name == "email");
                trial.address = Some(address);
                trial.id_token = listed(tell_in_id_token(&claims.id_token, tells, &profile));
                trial.userinfo = listed(tell(&claims.userinfo, tells, &profile));
            }
        }
        Ok(Some(trial))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::wanted;

    /// One that is left out here would be passed over, and the request seem to be right.
    #[test]
    fn whatever_an_app_can_send_is_tried() {
        let tried: BTreeSet<_> = PARAMETERS.iter().filter(|one| **one != AS_SENT).collect();
        assert_eq!(tried, wanted::PARAMETERS.iter().collect());
    }

    #[test]
    fn an_id_token_is_not_kept() {
        let kept = |length: usize| {
            let sent = format!("client_id=a&id_token_hint={}", "x".repeat(length));
            written(&Parameters::read(sent.as_bytes(), PARAMETERS))
        };
        let kept_of = "client_id=a&id_token_hint=left+out";
        assert_eq!(kept(100).as_deref(), Some(kept_of));
        let longest = LONGEST_KEPT - kept_of.len();
        assert!(kept(longest).is_some());
        assert_eq!(kept(longest + 1), None);
    }

    #[test]
    fn what_was_wrong_is_wrong_after_signing_in() {
        for sent in [
            "client_id=a&as_sent=true",
            "client_id=a&state=b&state=b",
            "client_id=a&response_mode=query&response_mode=query&nonce=%00",
            "client_id=a&scope=openid+email&redirect_uri=https%3A%2F%2Fa.example.com%2F%3Fb%3D%26",
        ] {
            let read = |sent: &str| Parameters::read(sent.as_bytes(), PARAMETERS);
            let (before, after) = (read(sent), read(&written(&read(sent)).unwrap()));
            assert_eq!(before.whole().is_ok(), after.whole().is_ok(), "{sent}");
            for name in PARAMETERS {
                assert_eq!(before.get(name), after.get(name), "{sent}");
            }
        }
    }
}
