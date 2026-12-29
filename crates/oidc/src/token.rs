//! Where an app exchanges its code for tokens, and a refresh token for new ones: see `refresh`.

use axum::extract::rejection::RawFormRejection;
use axum::extract::{RawForm, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{
    AppSignIn, AskedAt, Attempt, CameFrom, CodeOf, CodeRow, CodeTaken, ConnectedApp, Granted,
    Missing, Outage, Reason, RequestFault, TOKEN_LASTS, Try, decide_again,
};
use hallkeep_keys::{
    Binding, Keys, RandomToken, TokenHash, TokenKind, TokenType, code_challenge, new_reference,
    token_half_hash,
};
use hallkeep_visits::Failed;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::time::{Instant, sleep_until};
use url::form_urlencoded;
use uuid::Uuid;

use crate::claims::{OFFLINE, tell_in_id_token, through};
use crate::parameters::Parameters;
use crate::problem::{AppProblem, Wrong};
use crate::wanted::elsewhere;
use crate::{App, Pages, Storage};

/// How long after it asked an app that has not shown who it is gets its answer: longer than finding out
/// takes, and not long for someone who sets an app up.
const WRONG_CALLER_WAITS: std::time::Duration = std::time::Duration::from_millis(50);

/// The parameters of a token request.
pub const PARAMETERS: &[&str] = &[
    "grant_type",
    "code",
    "redirect_uri",
    "code_verifier",
    "client_id",
    "client_secret",
    "refresh_token",
    "scope",
];

/// What an app can exchange for tokens.
pub const GRANTS: [&str; 2] = ["authorization_code", "refresh_token"];

/// How an app says who it is, once in the header or once in the form.
#[derive(Debug, PartialEq, Eq)]
pub struct Credentials {
    client_id: String,
    secret: Option<String>,
}

impl Credentials {
    /// `authorization` is every header of that name.
    pub fn read<'a>(
        authorization: impl IntoIterator<Item = &'a HeaderValue>,
        sent: &Parameters,
    ) -> Result<Self, Wrong> {
        let mut authorization = authorization.into_iter();
        let in_form = sent.get("client_id");
        let Some(header) = authorization.next() else {
            let client_id = in_form.ok_or_else(|| {
                not_proven("Send the client_id of the app, and its secret if it has one.")
            })?;
            return Ok(Self {
                client_id: client_id.to_owned(),
                secret: sent.get("client_secret").map(str::to_owned),
            });
        };
        if authorization.next().is_some() || sent.get("client_secret").is_some() {
            return Err(Wrong::unreadable(
                "The app proved itself in two ways. Send its secret in the header Authorization or in the form, and once.",
            ));
        }
        let (client_id, secret) = header.to_str().ok().and_then(basic).ok_or_else(|| {
            not_proven(
                "The header Authorization has to be Basic with the client_id and the secret.",
            )
        })?;
        if in_form.is_some_and(|in_form| in_form != client_id) {
            return Err(Wrong::unreadable(
                "The client_id in the form is another than the one in the header Authorization.",
            ));
        }
        Ok(Self {
            client_id,
            secret: Some(secret).filter(|secret| !secret.is_empty()),
        })
    }
}

/// Both halves are written as in a form before they are joined (RFC 6749, 2.3.1).
fn basic(header: &str) -> Option<(String, String)> {
    let (scheme, value) = header.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let value = String::from_utf8(STANDARD.decode(value.trim()).ok()?).ok()?;
    let (client_id, secret) = value.split_once(':')?;
    let read = |half: &str| {
        // Neither half of one of ours has any of these, and they would end it.
        if half.contains(['&', '=']) {
            return None;
        }
        let pair = form_urlencoded::parse(half.as_bytes()).next();
        Some(pair.map(|(half, _)| half.into_owned()).unwrap_or_default())
    };
    Some((read(client_id)?, read(secret)?))
}

fn not_proven(detail: &str) -> Wrong {
    Wrong::new(RequestFault::AppNotProven, "invalid_client", detail)
}

fn wrong_code(why: RequestFault, detail: &str) -> Wrong {
    Wrong::new(why, "invalid_grant", detail)
}

fn code_over() -> Wrong {
    wrong_code(
        RequestFault::CodeOver,
        "The sign-in that this code was for has ended. Begin again with a new sign-in.",
    )
}

/// Holds what the app sends against what the code was made for. PKCE is for both or neither: a
/// verifier for a code without a challenge means that someone took the challenge out on the way.
fn fits(code: &CodeRow, redirect_address: &str, verifier: Option<&str>) -> Result<(), Wrong> {
    if code.redirect_address != redirect_address {
        return Err(wrong_code(
            RequestFault::CodeRedirectAddress,
            "The redirect_uri is another than the one that the code was sent to. Send the same.",
        )
        .instead_of(
            redirect_address,
            std::slice::from_ref(&code.redirect_address),
        ));
    }
    match (&code.code_challenge, verifier) {
        (None, None) => Ok(()),
        (Some(challenge), Some(verifier)) if *challenge == code_challenge(verifier) => Ok(()),
        (Some(_), _) => Err(wrong_code(
            RequestFault::VerifierWrong,
            "The code_verifier does not belong to the code_challenge that the app began with.",
        )),
        (None, Some(_)) => Err(wrong_code(
            RequestFault::VerifierNotExpected,
            "There is a code_verifier, and the app began without a code_challenge.",
        )),
    }
}

pub async fn exchange<S: Storage, P: Pages>(
    State(app): State<App<S, P>>,
    from: Option<Extension<CameFrom>>,
    headers: HeaderMap,
    sent: Result<RawForm, RawFormRejection>,
) -> Result<Response, AppProblem> {
    let app = app.at(AskedAt::Token).from(from);
    let issuer = app.issuer().await?.ok_or(AppProblem::NotSetUp)?;
    let sent = app.read(sent, PARAMETERS).await?;
    let app = match sent.get("grant_type") {
        Some("refresh_token") => app.at(AskedAt::Refresh),
        _ => app,
    };
    let (app, caller) = app.caller(from, &headers, &sent).await?;
    let refuse = |wrong| app.wrong(Some(&caller), wrong);
    match sent.get("grant_type") {
        Some("authorization_code") => {}
        Some("refresh_token") => {
            let tokens = app.refresh(&issuer, &caller, &sent).await?;
            return Ok(Json(tokens).into_response());
        }
        None => {
            let detail = "The parameter grant_type is missing. Send grant_type=authorization_code, or refresh_token.";
            return Err(refuse(Wrong::unreadable(detail)).await);
        }
        Some(other) => {
            let detail = "Hallkeep exchanges codes and refresh tokens. Send grant_type=authorization_code, or refresh_token.";
            let why = RequestFault::NotSupported;
            let wrong = Wrong::new(why, "unsupported_grant_type", detail);
            let wrong = wrong.sent_words(other, elsewhere::GRANTS).allowed(GRANTS);
            return Err(refuse(wrong).await);
        }
    }
    let (Some(code), Some(redirect_address)) = (sent.get("code"), sent.get("redirect_uri")) else {
        let detail = "The parameters code and redirect_uri are both needed.";
        return Err(refuse(Wrong::unreadable(detail)).await);
    };

    // Before the code is used up, so that it still works once there are keys.
    let keys = app.keys(OffsetDateTime::now_utc())?;
    let sent = Sent {
        code,
        redirect_address,
        verifier: sent.get("code_verifier"),
    };
    let code = match app.use_code(&caller, sent.code).await {
        Ok(Ok(code)) => code,
        Ok(Err(wrong)) => return Err(refuse(wrong).await),
        // It was turned away before anything was done, so the same code still works.
        Err(failed) if failed.outage == Some(Outage::Busy) => return Err(failed.into()),
        Err(failed) => return Err(begin_again(failed.into())),
    };
    let tokens = app.tokens(&keys, &issuer, &caller, &sent, &code).await;
    let tokens = tokens.map_err(begin_again)?;
    if !code.is_app_known_to_work {
        let at = OffsetDateTime::now_utc();
        tokio::spawn(note_that_it_worked(app.storage, caller, at));
    }
    Ok(Json(tokens).into_response())
}

/// The first time that an app gets the tokens of a sign-in, ever or after it failed. Nobody waits for it, and where it fails the next
/// sign-in does it.
async fn note_that_it_worked<S: Storage>(storage: S, caller: ConnectedApp, at: OffsetDateTime) {
    let noted = storage.app_worked(caller.app.id, caller.owner, at).await;
    if let Err(error) = noted {
        tracing::warn!(code = "app_worked_not_noted", app = %caller.app.id, %error, "That somebody got into this app could not be written down. The next sign-in to it tries again.");
    }
}

/// A code, with what is held against it.
struct Sent<'a> {
    code: &'a str,
    redirect_address: &'a str,
    verifier: Option<&'a str>,
}

/// What an app hears when the database went away while its code was being used up. With the same code
/// it would be told that it used one twice, and that ends the sign-in. So it is not told to try
/// again, and not with 503 either, after which some programs do so by themselves.
fn begin_again(problem: AppProblem) -> AppProblem {
    match problem {
        AppProblem::Failed(Failed {
            outage: Some(_),
            reference,
        }) => AppProblem::Wrong {
            status: StatusCode::BAD_REQUEST,
            error: "invalid_grant",
            detail: "Hallkeep could not finish this, and the code may be used up. Begin again with a new sign-in.".to_owned(),
            reference,
            authenticate: None,
        },
        other => other,
    }
}

/// What an app is given tokens for.
pub struct Given<'a> {
    pub app: &'a ConnectedApp,
    /// With no more scopes and claims than this answer is for.
    pub sign_in: &'a AppSignIn,
    /// What the app sent when it began. A refresh has none.
    pub nonce: Option<&'a str>,
    /// Its next refresh token, for an app that has them.
    pub refresh: Option<&'a RandomToken>,
}

/// The access token and the ID token hold for the same person, app and sign-in, and only as long as
/// each other.
pub fn tokens(
    keys: &Keys,
    issuer: &str,
    given: &Given<'_>,
    granted: &Granted,
    now: OffsetDateTime,
) -> Result<Value, Failed> {
    let Given { app, sign_in, .. } = given;
    let subject = sign_in
        .profile
        .subject
        .as_ref()
        .ok_or_else(|| Failed::new("someone signed in to an app that has no id for them"))?;
    let sign = |token_type, claims: &Value| {
        let binding = Binding {
            token_type,
            issuer,
            audience: &app.client_id,
        };
        let signed = keys.signer.sign(&binding, claims, now, TOKEN_LASTS);
        signed.map_err(Failed::new)
    };
    let scope = sign_in.scopes.join(" ");
    let access = json!({
        "sub": subject,
        "client_id": app.client_id,
        "scope": scope,
        "sid": sign_in.of.sid,
        "organization": through(granted.tells()),
        "jti": Uuid::now_v7(),
        // For userinfo, which is asked with nothing but this.
        "userinfo_claims": sign_in.claims.userinfo,
    });
    let access = sign(TokenType::Access, &access)?;

    let names = &sign_in.claims.id_token;
    let mut id = tell_in_id_token(names, granted.tells(), &sign_in.profile);
    id.insert("sid".to_owned(), json!(sign_in.of.sid));
    id.insert("at_hash".to_owned(), token_half_hash(&access).into());
    if let Some(nonce) = given.nonce {
        id.insert("nonce".to_owned(), nonce.into());
    }
    let id = sign(TokenType::Id, &Value::Object(id))?;
    let mut answer = json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": TOKEN_LASTS.whole_seconds(),
        "id_token": id,
        "scope": scope,
    });
    if let (Some(refresh), Value::Object(answer)) = (given.refresh, &mut answer) {
        answer.insert("refresh_token".to_owned(), refresh.expose().into());
    }
    Ok(answer)
}

impl<S: Storage, P: Pages> App<S, P> {
    /// The form that a program sent, if all of it can be read.
    pub async fn read(
        &self,
        sent: Result<RawForm, RawFormRejection>,
        known: &[&'static str],
    ) -> Result<Parameters, AppProblem> {
        let Ok(RawForm(sent)) = sent else {
            let detail = "The request has to be a form of at most 16 KiB, as application/x-www-form-urlencoded.";
            return Err(self.wrong(None, Wrong::unreadable(detail)).await);
        };
        let sent = Parameters::read(&sent, known);
        match sent.whole() {
            Ok(()) => Ok(sent),
            Err(wrong) => Err(self.wrong(None, wrong).await),
        }
    }

    /// Writes down what was wrong, and says it to the app.
    pub async fn wrong(&self, app: Option<&ConnectedApp>, wrong: Wrong) -> AppProblem {
        // Anyone can make up a token for an app that has no secret, as fast as they like, and there is
        // nothing to say of one that belongs to nobody but that. An app that has one has shown it by
        // now, and whoever looks after it is told.
        let is_made_up = matches!(
            wrong.why,
            RequestFault::CodeUnknown | RequestFault::RefreshUnknown
        ) && app.is_none_or(|app| app.secret.is_none());
        let reference = if is_made_up {
            None
        } else {
            match self.note_told(app, &wrong).await {
                Ok(reference) => Some(reference),
                Err(failed) => return failed.into(),
            }
        };
        let unknown = wrong.error == "invalid_client";
        AppProblem::Wrong {
            status: if unknown {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::BAD_REQUEST
            },
            error: wrong.error,
            detail: wrong.detail,
            reference,
            authenticate: unknown.then(|| HeaderValue::from_static("Basic realm=\"Hallkeep\"")),
        }
    }

    /// The app that calls, once it has shown that it is that app, and what to ask for it with. Whether
    /// there is one with this client id is not told, nor how long it took to find out: the entry in the
    /// log takes longer for an app that there is.
    pub async fn caller(
        &self,
        from: Option<Extension<CameFrom>>,
        headers: &HeaderMap,
        sent: &Parameters,
    ) -> Result<(Self, ConnectedApp), AppProblem> {
        let answers_at = Instant::now() + WRONG_CALLER_WAITS;
        let caller = self.find_caller(from, headers, sent).await;
        if caller.is_err() {
            sleep_until(answers_at).await;
        }
        caller.map(|caller| {
            let mut asks = self.asked_by(&caller);
            asks.storage = asks.storage.in_one_turn();
            (asks, caller)
        })
    }

    async fn find_caller(
        &self,
        from: Option<Extension<CameFrom>>,
        headers: &HeaderMap,
        sent: &Parameters,
    ) -> Result<ConnectedApp, AppProblem> {
        // One answer for all of it, also for an app without a secret that sent one, or it would say
        // which apps there are.
        const WRONG: &str = "The client_id or the secret of the app is wrong. Copy both again from where the app was added. An app that was added without a secret sends its client_id alone.";
        let authorization = headers.get_all(header::AUTHORIZATION);
        let credentials = match Credentials::read(authorization, sent) {
            Ok(credentials) => credentials,
            Err(wrong) => {
                // Said by the app alone, and good enough for whose log it is in.
                let app = self.app(sent.get("client_id")).await?;
                return Err(self.wrong(app.as_ref(), wrong).await);
            }
        };
        let app = self.app(Some(&credentials.client_id)).await?;
        let hash = |secret: &str| {
            let hash = TokenHash::of_presented(TokenKind::AppSecret, secret);
            hash.ok().map(|hash| *hash.as_bytes())
        };
        let shown = credentials.secret.as_deref();
        let wrong = match &app {
            None => {
                let wrong = Wrong::new(RequestFault::AppUnknown, "invalid_client", WRONG);
                wrong.sent_client_id(&credentials.client_id)
            }
            // In words of ours, and nothing of the secret itself.
            Some(there) => match (there.secret, shown) {
                (None, None) => return Ok(there.clone()),
                (Some(known), Some(sent)) if hash(sent) == Some(known) => return Ok(there.clone()),
                (Some(_), None) => not_proven(WRONG).sent("no secret"),
                (Some(_), Some(_)) => not_proven(WRONG).sent("a wrong secret"),
                (None, Some(_)) => not_proven(WRONG).sent("a secret, and the app has none"),
            },
        };
        let attempt = Attempt {
            what: Try::AppSecret,
            about: Some(credentials.client_id.as_bytes()),
            from: from.map(|Extension(from)| from),
            at: app.as_ref().map(|app| (app.owner, app.app.id)),
            session: None,
        };
        // Only now, so that the right secret is never held back.
        if shown.is_some()
            && let Some(wait) = self.visits().has_to_wait(attempt).await?
        {
            return Err(AppProblem::TooManyTries(wait));
        }
        let behind = match &app {
            Some(app) => self.sign_in_behind(app, sent).await?,
            None => None,
        };
        let wrong = match behind {
            Some(of) => wrong.about(of),
            None => wrong,
        };
        Err(self.wrong(app.as_ref(), wrong).await)
    }

    /// The sign-in that an app came for which has not shown who it is. Only whoever has a code or a
    /// refresh token of the app can name one, and nothing is used up or told of it: without this, a
    /// wrong secret would be nobody's, and the person would seem to have been let in.
    async fn sign_in_behind(
        &self,
        app: &ConnectedApp,
        sent: &Parameters,
    ) -> Result<Option<CodeOf>, Failed> {
        let hash = |kind, name| {
            let hash = TokenHash::of_presented(kind, sent.get(name)?).ok()?;
            Some(*hash.as_bytes())
        };
        if let Some(code) = hash(TokenKind::Code, "code") {
            let of = self.storage.code_of(app.app.id, code).await;
            return of.map_err(Failed::stored::<S>);
        }
        let Some(token) = hash(TokenKind::Refresh, "refresh_token") else {
            return Ok(None);
        };
        let row = self.storage.refresh_token(token).await;
        let row = row.map_err(Failed::stored::<S>)?;
        Ok(row.filter(|row| row.app == app.app.id).map(|row| row.of))
    }

    async fn tokens(
        &self,
        keys: &Keys,
        issuer: &str,
        caller: &ConnectedApp,
        sent: &Sent<'_>,
        code: &CodeRow,
    ) -> Result<Value, AppProblem> {
        let refuse = |wrong| self.wrong(Some(caller), wrong);
        let sign_in = &code.sign_in;
        if let Err(wrong) = fits(code, sent.redirect_address, sent.verifier) {
            self.end(sign_in).await?;
            return Err(refuse(wrong.about(sign_in.of)).await);
        }
        let wants_refresh = sign_in.scopes.iter().any(|scope| scope == OFFLINE);
        let refresh = if wants_refresh && caller.offline_access {
            let Some(first) = self.first_refresh(sign_in).await? else {
                return Err(refuse(code_over().about(sign_in.of)).await);
            };
            Some(first)
        } else {
            None
        };

        let given = Given {
            app: caller,
            sign_in,
            nonce: code.nonce.as_deref(),
            refresh: refresh.as_ref(),
        };
        let (granted, now) = self.may_still_open(caller, sign_in, code_over).await?;
        Ok(tokens(keys, issuer, &given, &granted, now)?)
    }

    /// The last thing before an app is given tokens: from here on nothing is read, see the crate's
    /// documentation. `over` is what is wrong when the sign-in ended in that moment.
    pub async fn may_still_open(
        &self,
        caller: &ConnectedApp,
        sign_in: &AppSignIn,
        over: fn() -> Wrong,
    ) -> Result<(Granted, OffsetDateTime), AppProblem> {
        let now = OffsetDateTime::now_utc();
        let person = sign_in.of.person;
        let decided = decide_again(&self.storage, person, sign_in.app_session, now).await;
        match decided.map_err(Failed::stored::<S>)? {
            Ok(granted) if granted.app().id == caller.app.id => Ok((granted, now)),
            Ok(_) => Err(Failed::new("a sign-in to one app led to another").into()),
            // About no place it is not too old for one, but over.
            Err(refused)
                if refused.places.is_empty()
                    && refused.reason == Reason::ProofMissing(Missing::SignIn) =>
            {
                Err(self.wrong(Some(caller), over().about(sign_in.of)).await)
            }
            Err(refused) => {
                let reference = new_reference().map_err(Failed::new)?;
                let sid = Some(sign_in.of.sid);
                let noted = self
                    .storage
                    .app_refused(person, &caller.app, &refused, sid, None, &reference)
                    .await;
                let reference = self.visits().noted(noted, reference);
                Err(AppProblem::Wrong {
                    status: StatusCode::BAD_REQUEST,
                    error: "invalid_grant",
                    detail: "This person may not open the app any more.".to_owned(),
                    reference: Some(reference),
                    authenticate: None,
                })
            }
        }
    }

    /// Uses the code up, or says what is wrong with it.
    async fn use_code(
        &self,
        caller: &ConnectedApp,
        code: &str,
    ) -> Result<Result<Box<CodeRow>, Wrong>, Failed> {
        // The same for one of another app, which is not to learn that there is one.
        const UNKNOWN: &str = "There is no such code for this app. Begin again with a new sign-in.";
        let Ok(hash) = TokenHash::of_presented(TokenKind::Code, code) else {
            return Ok(Err(wrong_code(RequestFault::CodeUnknown, UNKNOWN)));
        };
        let (app, now) = (caller.app.id, OffsetDateTime::now_utc());
        let taken = self
            .storage
            .take_code(app, caller.owner, *hash.as_bytes(), now)
            .await;
        let (of, why, detail) = match taken.map_err(Failed::stored::<S>)? {
            CodeTaken::Taken(code) => return Ok(Ok(code)),
            CodeTaken::Unknown => {
                return Ok(Err(wrong_code(RequestFault::CodeUnknown, UNKNOWN)));
            }
            CodeTaken::OfAnotherApp(of) => {
                let wrong = wrong_code(RequestFault::CodeOfAnotherApp, UNKNOWN);
                // Another organization's people are not this app's owner's to know of.
                let theirs = of.organization != caller.owner;
                return Ok(Err(if theirs { wrong } else { wrong.about(of) }));
            }
            CodeTaken::Expired(of) => (
                of,
                RequestFault::CodeExpired,
                "The code is older than a minute. Exchange it as soon as it comes.",
            ),
            CodeTaken::Used(of) => (
                of,
                RequestFault::CodeUsed,
                "The code was used before, so the sign-in that came of it has ended. Exchange a code once.",
            ),
            CodeTaken::Over(of) => return Ok(Err(code_over().about(of))),
        };
        Ok(Err(wrong_code(why, detail).about(of)))
    }

    async fn end(&self, sign_in: &AppSignIn) -> Result<(), Failed> {
        let now = OffsetDateTime::now_utc();
        let ended = self
            .storage
            .end_app_session(sign_in.of.person, sign_in.app_session, now);
        ended.await.map_err(Failed::stored::<S>)
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{AppSessionId, ClaimsAsked, CodeOf, OrganizationId, PersonId, Profile};
    use proptest::prelude::*;

    use super::*;

    fn read(headers: &[&str], form: &str) -> Result<Credentials, &'static str> {
        let headers: Vec<_> = headers
            .iter()
            .map(|value| HeaderValue::from_str(value).unwrap())
            .collect();
        let sent = Parameters::read(form.as_bytes(), PARAMETERS);
        Credentials::read(&headers, &sent).map_err(|wrong| wrong.error)
    }

    fn header(pair: &str) -> String {
        format!("Basic {}", STANDARD.encode(pair))
    }

    fn known(client_id: &str, secret: Option<&str>) -> Result<Credentials, &'static str> {
        Ok(Credentials {
            client_id: client_id.to_owned(),
            secret: secret.map(str::to_owned),
        })
    }

    #[test]
    fn an_app_says_who_it_is_in_one_way() {
        let good = header("wiki:a%2Bb+c");
        assert_eq!(read(&[&good], ""), known("wiki", Some("a+b c")));
        assert_eq!(
            read(&[&good], "client_id=wiki"),
            known("wiki", Some("a+b c"))
        );
        assert_eq!(read(&[&header("wiki:")], ""), known("wiki", None));
        assert_eq!(read(&[], "client_id=wiki"), known("wiki", None));
        assert_eq!(
            read(&[], "client_id=wiki&client_secret=a%2Bb"),
            known("wiki", Some("a+b"))
        );
        for (headers, form, error) in [
            (&[][..], "", "invalid_client"),
            (&[], "client_secret=a", "invalid_client"),
            (&[good.as_str(), &good], "", "invalid_request"),
            (&[&good], "client_secret=a", "invalid_request"),
            (&[&good], "client_id=other", "invalid_request"),
            (&["Bearer abc"], "client_id=wiki", "invalid_client"),
            (&["Basic"], "", "invalid_client"),
            (&["Basic ***"], "", "invalid_client"),
            (&[&header("wiki")], "", "invalid_client"),
            (&[&header("wiki:a&b")], "", "invalid_client"),
        ] {
            assert_eq!(read(headers, form), Err(error), "{headers:?} {form}");
        }
    }

    const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    const ADDRESS: &str = "https://wiki.example.com/callback";

    fn code(challenge: Option<&str>) -> CodeRow {
        CodeRow {
            sign_in: AppSignIn {
                of: CodeOf {
                    person: PersonId::new(),
                    organization: OrganizationId::new(),
                    sid: Uuid::now_v7(),
                },
                app_session: AppSessionId::new(),
                profile: Profile {
                    subject: None,
                    name: String::new(),
                    given_name: None,
                    family_name: None,
                    address: None,
                    name_there: None,
                },
                scopes: Vec::new(),
                claims: ClaimsAsked::default(),
            },
            redirect_address: ADDRESS.to_owned(),
            code_challenge: challenge.map(str::to_owned),
            is_app_known_to_work: true,
            nonce: None,
        }
    }

    /// Refusals R4 and R5.
    #[test]
    fn a_code_fits_only_what_it_was_made_for() {
        let challenge = code_challenge(VERIFIER);
        let (with, without) = (code(Some(&challenge)), code(None));
        let why = |code, address, verifier| fits(code, address, verifier).map_err(|w| w.why);
        assert_eq!(why(&with, ADDRESS, Some(VERIFIER)), Ok(()));
        assert_eq!(why(&without, ADDRESS, None), Ok(()));
        for (code, address, verifier, expected) in [
            (
                &with,
                "https://wiki.example.com/other",
                Some(VERIFIER),
                RequestFault::CodeRedirectAddress,
            ),
            (&with, ADDRESS, None, RequestFault::VerifierWrong),
            (
                &with,
                ADDRESS,
                Some(&VERIFIER.to_lowercase()),
                RequestFault::VerifierWrong,
            ),
            (
                &with,
                ADDRESS,
                Some(&challenge),
                RequestFault::VerifierWrong,
            ),
            (
                &without,
                ADDRESS,
                Some(VERIFIER),
                RequestFault::VerifierNotExpected,
            ),
        ] {
            assert_eq!(why(code, address, verifier), Err(expected));
        }
    }

    proptest! {
        /// Whatever is in the two, they come out as they went in.
        #[test]
        fn what_an_app_writes_in_the_header_is_read_back(id in "\\PC{1,20}", secret in "\\PC{1,20}") {
            let write = |half: &str| form_urlencoded::byte_serialize(half.as_bytes()).collect::<String>();
            let pair = header(&format!("{}:{}", write(&id), write(&secret)));
            prop_assert_eq!(read(&[&pair], ""), known(&id, Some(&secret)));
        }
    }
}
