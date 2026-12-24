//! Who calls, and in which organization: an agent with its key, or a person whose browser holds the
//! session of the console.

use std::time::Instant;

use axum::http::{HeaderMap, Method, header};
use hallkeep_core::{
    Acting, Failure, Mention, OrganizationId, Ref, Session, decide_inside, decide_key,
};
use hallkeep_keys::{Cookies, TokenHash, TokenKind};
use time::OffsetDateTime;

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
    method: &Method,
    headers: &HeaderMap,
    now: OffsetDateTime,
) -> Result<Caller, Problem> {
    if headers.contains_key(header::AUTHORIZATION) {
        return agent(app, headers, now).await;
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
    if !method.is_safe() && !sent_by(issuer, headers) {
        return Err(Problem::new(
            Code::RequestFromElsewhere,
            format!(
                "With the session of the console, a change has to come from a page at {issuer}, and the browser says that this one did not."
            ),
            "Do it in the console. A program uses a key, and sends no cookie.",
        ));
    }
    let hash = *cookie.hash().as_bytes();
    spend(app, &hash)?;
    let session = app.storage.session(hash, now).await.map_err(failed)?;
    let Some(session) = session else {
        return Err(Problem::new(
            Code::SignInMissing,
            "The session that this browser holds is over.",
            "Sign in at Hallkeep's own address, then send this again.",
        ));
    };
    app.limiter.let_in(hash, Instant::now());
    Ok(Caller::Person(session))
}

async fn agent<S: Storage>(
    app: &App<S>,
    headers: &HeaderMap,
    now: OffsetDateTime,
) -> Result<Caller, Problem> {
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
    let hash = *hash.as_bytes();
    spend(app, &hash)?;
    let by = decide_key(&app.storage, hash, now).await.map_err(failed)??;
    if app.limiter.let_in(hash, Instant::now())
        && let Err(error) = app.storage.key_used(&by, hash, now).await
    {
        // The request is good without this.
        tracing::warn!("it could not be noted that a key was used: {error}");
    }
    Ok(Caller::Agent(by))
}

fn spend<S>(app: &App<S>, hash: &[u8; 32]) -> Result<(), Problem> {
    let taken = app.limiter.take(hash, Instant::now());
    taken.map_err(|seconds| Problem {
        retry_after: Some(seconds),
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
                        "This key is for the organization \"{}\" and no other. Use that name in the address.",
                        own.name
                    ),
                    ..Problem::no_organization()
                })
            }
            Self::Person(session) => {
                let own = storage.organizations_of(session.person).await;
                let own = own.map_err(failed)?;
                let found = own.iter().find(|one| is(one));
                let found = found.ok_or_else(Problem::no_organization)?.id;
                let by = decide_inside(storage, session.person, found, session.id, now).await;
                by.map_err(failed)?
                    .map_err(|refused| refused.reason.into())
            }
        }
    }
}

/// Whether the browser says that one of our own pages sent this. All of today's say so with every
/// change, so what says nothing is refused too.
fn sent_by(issuer: &str, headers: &HeaderMap) -> bool {
    let mut origins = headers.get_all(header::ORIGIN).into_iter();
    let same_origin =
        origins.next().is_some_and(|origin| origin == issuer) && origins.next().is_none();
    let mut sites = headers.get_all("sec-fetch-site").into_iter();
    same_origin && sites.all(|site| site == "same-origin")
}
