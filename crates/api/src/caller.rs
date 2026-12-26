//! Who calls, and in which organization: an agent with its key, or a person whose browser holds the
//! session of the console.

use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, header};
use hallkeep_core::{
    Acting, Attempt, CameFrom, Failure, MayTry, Mention, OrganizationId, Ref, Session, Try,
    WithKey, decide_inside, decide_key,
};
use hallkeep_keys::{Cookies, TokenHash, TokenKind, sent_by_own_page};
use time::OffsetDateTime;

use crate::plans::words::quoted;
use crate::problem::{Code, Problem};
use crate::{App, Storage, rules};

/// Someone who was let in, and has not yet been held against anything they asked for.
pub enum Caller {
    /// A key belongs to one organization.
    Agent(Acting),
    /// A person can belong to several.
    Person(Session),
}

const HOW: &str = "Send a key with the header \"Authorization: Bearer hk_key_...\". An admin makes one with \"hallkeep key create\".";

/// Finds out who calls. A request with an `Authorization` is judged by that alone: a browser that
/// adds its cookie to it gains nothing.
pub async fn find<S: Storage>(
    app: &App<S>,
    issuer: &str,
    parts: &Parts,
    now: OffsetDateTime,
) -> Result<Caller, Problem> {
    let (method, headers) = (&parts.method, &parts.headers);
    let from = parts.extensions.get::<CameFrom>().copied();
    // Another part of this program has found out who it is, and nothing that was sent says otherwise.
    if let Some(WithKey(hash)) = parts.extensions.get() {
        return with_key(app, *hash, from, true, now).await;
    }
    if headers.contains_key(header::AUTHORIZATION) {
        return with_key(app, key_in(headers)?, from, false, now).await;
    }
    let sent = headers.get_all(header::COOKIE).into_iter();
    let sent = sent.filter_map(|value| value.to_str().ok());
    let Some(cookie) = Cookies::of(issuer).read(sent, TokenKind::Session) else {
        return Err(Problem::new(
            Code::NotSignedIn,
            "The request has no key, and no session of the console.",
            HOW,
        ));
    };
    let all = |name: &'static str| {
        let all = headers.get_all(name).into_iter();
        all.map(HeaderValue::as_bytes)
    };
    if !method.is_safe() && !sent_by_own_page(issuer, all("origin"), all("sec-fetch-site")) {
        return Err(Problem::new(
            Code::RequestFromElsewhere,
            format!(
                "With the session of the console, a change has to come from a page at {issuer}, and the browser says that this one did not."
            ),
            "Do it in the console. A program uses a key, and sends no cookie.",
        ));
    }
    let hash = *cookie.hash().as_bytes();
    let known = app.callers.knows(&hash);
    if known {
        spend(app, hash, now).await?;
    }
    let session = app.storage.session(hash, now).await.map_err(failed)?;
    let Some(session) = session else {
        app.callers.forget(&hash);
        return Err(Problem::new(
            Code::SignInMissing,
            "The session that this browser holds is over.",
            "Sign in at Hallkeep's own address, then send this again.",
        ));
    };
    app.callers.let_in(hash, now);
    if !known {
        spend(app, hash, now).await?;
    }
    Ok(Caller::Person(session))
}

/// The hash of the key that was sent.
fn key_in(headers: &HeaderMap) -> Result<[u8; 32], Problem> {
    let malformed = |detail: String, fix: &str| Problem::new(Code::KeyMalformed, detail, fix);
    let mut sent = headers.get_all(header::AUTHORIZATION).into_iter();
    let (Some(sent), None) = (sent.next(), sent.next()) else {
        let detail = "The header Authorization was sent more than once.".to_owned();
        return Err(malformed(detail, "Send it once."));
    };
    let bearer = sent.to_str().ok().and_then(|sent| {
        let (scheme, key) = sent.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then(|| key.trim())
    });
    let Some(key) = bearer else {
        let detail = "The header Authorization does not say Bearer and then a key.".to_owned();
        return Err(malformed(detail, HOW));
    };
    let hash = TokenHash::of_presented(TokenKind::Key, key).map_err(|wrong| {
        let fix = "Copy the whole key, as it was shown when it was made. An app's secret or a cookie is no key.";
        malformed(wrong.to_string(), fix)
    })?;
    Ok(*hash.as_bytes())
}

async fn with_key<S: Storage>(
    app: &App<S>,
    hash: [u8; 32],
    from: Option<CameFrom>,
    is_counted: bool,
    now: OffsetDateTime,
) -> Result<Caller, Problem> {
    let known = app.callers.knows(&hash);
    if known && !is_counted {
        spend(app, hash, now).await?;
    }
    // Before anything is counted, so that a key that works is never held back by those that do not.
    let by = match decide_key(&app.storage, hash, now).await.map_err(failed)? {
        Ok(by) => by,
        Err(refused) => {
            app.callers.forget(&hash);
            let attempt = Attempt {
                what: Try::UnknownKey,
                about: Some(&hash),
                from,
                at: None,
                session: None,
            };
            let may_try = app.storage.may_try(attempt, now).await.map_err(failed)?;
            let MayTry::After(wait) = may_try else {
                return Err(refused.into());
            };
            return Err(Problem {
                retry_after: Some(wait.whole_seconds().max(1).unsigned_abs()),
                ..Problem::new(
                    Code::TooManyRequests,
                    "This key does not work, and too many that do not were sent from the same place.",
                    "Send a key that works, which is let in at once. An admin makes one with \"hallkeep key create\".",
                )
            });
        }
    };
    let to_note = app.callers.let_in(hash, now);
    if !known && !is_counted {
        spend(app, hash, now).await?;
    }
    if to_note && let Err(error) = app.storage.key_used(&by, hash, now).await {
        // The request is good without this.
        tracing::warn!("it could not be noted that a key was used: {error}");
    }
    Ok(Caller::Agent(by))
}

/// Only of someone who was let in, so keys that do not exist are not counted one by one.
async fn spend<S: Storage>(
    app: &App<S>,
    hash: [u8; 32],
    now: OffsetDateTime,
) -> Result<(), Problem> {
    let may_ask = app.storage.may_ask(hash, now).await.map_err(failed)?;
    let MayTry::After(wait) = may_ask else {
        return Ok(());
    };
    Err(Problem {
        retry_after: Some(wait.whole_seconds().max(1).unsigned_abs()),
        ..Problem::new(
            Code::TooManyRequests,
            "This caller asks for more than 10 things a second, after 100 at once.",
            "Wait a second, then go on more slowly. Nothing was changed by this request.",
        )
    })
}

pub fn failed(error: impl Into<Failure>) -> Problem {
    Problem::from(error.into())
}

impl Caller {
    /// The caller in the organization that the address names. One they do not belong to is not there
    /// for them, whether it exists or not.
    pub async fn inside<S: Storage>(
        self,
        storage: &S,
        organization: &str,
        now: OffsetDateTime,
    ) -> Result<Acting, Problem> {
        let named = rules::reference(organization, OrganizationId::from_uuid);
        let is = |one: &Mention<OrganizationId>| match &named {
            Some(Ref::Id(id)) => one.id == *id,
            Some(Ref::Name(name)) => one.name == *name,
            None => false,
        };
        match self {
            Self::Agent(by) => {
                if named == Some(Ref::Id(by.organization())) {
                    return Ok(by);
                }
                let own = storage.whoami(&by).await.map_err(failed)?.organization;
                if is(&own) {
                    return Ok(by);
                }
                Err(Problem {
                    fix: format!(
                        "This key is for the organization {} and no other. Use that name in the address.",
                        quoted(&own.name)
                    ),
                    ..Problem::no_organization()
                })
            }
            Self::Person(session) => {
                let own = storage.organizations_of(&session).await;
                let own = own.map_err(failed)?;
                let found = own.iter().find(|one| is(one));
                let found = found.ok_or_else(Problem::no_organization)?.id;
                let by = decide_inside(storage, session.person, found, session.id, now).await;
                by.map_err(failed)?.map_err(|refused| refused.reason.into())
            }
        }
    }
}
