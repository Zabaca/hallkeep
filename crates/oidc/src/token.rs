//! Where an app exchanges its code for tokens.

use axum::extract::rejection::RawFormRejection;
use axum::extract::{RawForm, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hallkeep_core::{
    Attempt, CameFrom, CodeRow, CodeTaken, ConnectedApp, Granted, RequestFault, Try, decide_again,
};
use hallkeep_keys::{
    Binding, Keys, TokenHash, TokenKind, TokenType, code_challenge, new_reference, token_half_hash,
};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use tokio::time::{Instant, sleep_until};
use url::form_urlencoded;
use uuid::Uuid;

use crate::claims::{how, tell};
use crate::parameters::Parameters;
use crate::problem::{AppProblem, Failed, Wrong};
use crate::{App, Pages, Storage, TOKEN_LASTS};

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
];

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

/// Holds what the app sends against what the code was made for. PKCE is for both or neither: a
/// verifier for a code without a challenge means that someone took the challenge out on the way.
fn fits(code: &CodeRow, redirect_address: &str, verifier: Option<&str>) -> Result<(), Wrong> {
    if code.redirect_address != redirect_address {
        return Err(wrong_code(
            RequestFault::CodeRedirectAddress,
            "The redirect_uri is another than the one that the code was sent to. Send the same.",
        )
        .sent(redirect_address)
        .allowed([&code.redirect_address]));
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
    let issuer = app.issuer().await?.ok_or(AppProblem::NotSetUp)?;
    let Ok(RawForm(sent)) = sent else {
        let detail =
            "The request has to be a form of at most 16 KiB, as application/x-www-form-urlencoded.";
        return Err(app.wrong(None, Wrong::unreadable(detail)).await);
    };
    let sent = Parameters::read(&sent, PARAMETERS);
    if let Err(wrong) = sent.whole() {
        return Err(app.wrong(None, wrong).await);
    }
    let caller = app.caller(from, &headers, &sent).await?;
    let refuse = |wrong| app.wrong(Some(&caller), wrong);
    match sent.get("grant_type") {
        Some("authorization_code") => {}
        None => {
            let detail = "The parameter grant_type is missing. Send grant_type=authorization_code.";
            return Err(refuse(Wrong::unreadable(detail)).await);
        }
        Some(other) => {
            let detail = "Hallkeep only exchanges codes. Send grant_type=authorization_code.";
            let why = RequestFault::NotSupported;
            let wrong = Wrong::new(why, "unsupported_grant_type", detail);
            let wrong = wrong.sent(other).allowed(["authorization_code"]);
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
    let tokens = app.tokens(&keys, &issuer, &caller, &sent).await;
    let tokens = tokens.map_err(begin_again)?;
    Ok(Json(tokens).into_response())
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

/// Both tokens hold for the same person, app and sign-in, and only as long as each other.
fn tokens(
    keys: &Keys,
    issuer: &str,
    app: &ConnectedApp,
    code: &CodeRow,
    granted: &Granted,
    now: OffsetDateTime,
) -> Result<Value, Failed> {
    let subject = code
        .profile
        .subject
        .ok_or_else(|| Failed::new("someone has a code and no id for the app"))?;
    let sign = |token_type, claims: &Value| {
        let binding = Binding {
            token_type,
            issuer,
            audience: &app.client_id,
        };
        let signed = keys.signer.sign(&binding, claims, now, TOKEN_LASTS);
        signed.map_err(Failed::new)
    };
    let scope = code.scopes.join(" ");
    let access = json!({
        "sub": subject,
        "client_id": app.client_id,
        "scope": scope,
        "sid": code.of.sid,
        "jti": Uuid::now_v7(),
        // For userinfo, which is asked with nothing but this.
        "userinfo_claims": code.claims.userinfo,
    });
    let access = sign(TokenType::Access, &access)?;

    let (amr, acr) = how(granted.proofs());
    let mut id: Map<String, Value> = tell(&code.claims.id_token, granted, &code.profile);
    id.insert("sub".to_owned(), json!(subject));
    id.insert("sid".to_owned(), json!(code.of.sid));
    let auth_time = granted.auth_time().unix_timestamp();
    id.insert("auth_time".to_owned(), auth_time.into());
    id.insert("at_hash".to_owned(), token_half_hash(&access).into());
    if !amr.is_empty() {
        id.insert("amr".to_owned(), json!(amr));
    }
    if let Some(acr) = acr {
        id.insert("acr".to_owned(), acr.into());
    }
    if let Some(nonce) = &code.nonce {
        id.insert("nonce".to_owned(), nonce.clone().into());
    }
    let id = sign(TokenType::Id, &Value::Object(id))?;
    Ok(json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": TOKEN_LASTS.whole_seconds(),
        "id_token": id,
        "scope": scope,
    }))
}

impl<S: Storage, P: Pages> App<S, P> {
    /// Writes down what was wrong, and says it to the app.
    async fn wrong(&self, app: Option<&ConnectedApp>, wrong: Wrong) -> AppProblem {
        let reference = match self.note(app, &wrong).await {
            Ok(reference) => reference,
            Err(failed) => return failed.into(),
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
            reference: Some(reference),
            authenticate: unknown.then(|| HeaderValue::from_static("Basic realm=\"Hallkeep\"")),
        }
    }

    /// The app that calls, once it has shown that it is that app. Whether there is one
    /// with this client id is not told, nor how long it took to find out: the entry in the log takes
    /// longer for an app that there is.
    async fn caller(
        &self,
        from: Option<Extension<CameFrom>>,
        headers: &HeaderMap,
        sent: &Parameters,
    ) -> Result<ConnectedApp, AppProblem> {
        let answers_at = Instant::now() + WRONG_CALLER_WAITS;
        let caller = self.find_caller(from, headers, sent).await;
        if caller.is_err() {
            sleep_until(answers_at).await;
        }
        caller
    }

    async fn find_caller(
        &self,
        from: Option<Extension<CameFrom>>,
        headers: &HeaderMap,
        sent: &Parameters,
    ) -> Result<ConnectedApp, AppProblem> {
        const WRONG: &str = "The client_id or the secret of the app is wrong. Copy both again from where the app was added.";
        let authorization = headers.get_all(header::AUTHORIZATION);
        let credentials = match Credentials::read(authorization, sent) {
            Ok(credentials) => credentials,
            Err(wrong) => return Err(self.wrong(None, wrong).await),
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
                wrong.sent(&credentials.client_id)
            }
            Some(there) => match (there.secret, shown) {
                (None, None) => return Ok(there.clone()),
                (Some(known), Some(sent)) if hash(sent) == Some(known) => return Ok(there.clone()),
                (None, Some(_)) => not_proven(
                    "This app was added as one without a secret. Send its client_id alone.",
                ),
                (Some(_), _) => not_proven(WRONG),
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
            && let Some(wait) = self.has_to_wait(attempt).await?
        {
            return Err(AppProblem::TooManyTries(wait));
        }
        Err(self.wrong(app.as_ref(), wrong).await)
    }

    async fn tokens(
        &self,
        keys: &Keys,
        issuer: &str,
        caller: &ConnectedApp,
        sent: &Sent<'_>,
    ) -> Result<Value, AppProblem> {
        let refuse = |wrong| self.wrong(Some(caller), wrong);
        let code = match self.use_code(caller, sent.code).await? {
            Ok(code) => code,
            Err(wrong) => return Err(refuse(wrong).await),
        };
        if let Err(wrong) = fits(&code, sent.redirect_address, sent.verifier) {
            self.end(&code).await?;
            return Err(refuse(wrong.about(code.of, caller)).await);
        }

        // From here on nothing is read: see the crate's documentation.
        let now = OffsetDateTime::now_utc();
        let person = code.of.person;
        let decided = decide_again(&self.storage, person, code.app_session, now).await;
        match decided.map_err(Failed::stored::<S>)? {
            Ok(granted) if granted.app().id == caller.app.id => {
                Ok(tokens(keys, issuer, caller, &code, &granted, now)?)
            }
            Ok(_) => Err(Failed::new("a code of one app led to another").into()),
            Err(refused) => {
                let reference = new_reference().map_err(Failed::new)?;
                let noted = self
                    .storage
                    .app_refused(person, &caller.app, &refused, &reference);
                noted.await.map_err(Failed::stored::<S>)?;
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
                return Ok(Err(if theirs {
                    wrong
                } else {
                    wrong.about(of, caller)
                }));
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
            CodeTaken::Over(of) => (
                of,
                RequestFault::CodeOver,
                "The sign-in that this code was for has ended. Begin again with a new sign-in.",
            ),
        };
        Ok(Err(wrong_code(why, detail).about(of, caller)))
    }

    async fn end(&self, code: &CodeRow) -> Result<(), Failed> {
        let now = OffsetDateTime::now_utc();
        let ended = self
            .storage
            .end_app_session(code.of.person, code.app_session, now);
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
            of: CodeOf {
                person: PersonId::new(),
                organization: OrganizationId::new(),
                sid: Uuid::now_v7(),
            },
            app_session: AppSessionId::new(),
            profile: Profile {
                subject: None,
                name: String::new(),
                address: None,
            },
            redirect_address: ADDRESS.to_owned(),
            code_challenge: challenge.map(str::to_owned),
            nonce: None,
            scopes: Vec::new(),
            claims: ClaimsAsked::default(),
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
