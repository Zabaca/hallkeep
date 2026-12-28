//! Refresh tokens: how an app keeps someone signed in for as long as their organization allows. Each
//! is used once and gives the next. What comes of one that is sent twice is decided where it is
//! stored: [`Tokens::refresh`](hallkeep_core::Tokens::refresh).
//!
//! Hallkeep may be away while an app refreshes. It then hears 503, as it would of anything else, and
//! may send the same token again: if that was used up already, it gets the answer that it missed.

use axum::http::StatusCode;
use hallkeep_core::{
    AppSignIn, CameAs, ClaimsAsked, CodeOf, ConnectedApp, Event, Refreshed, RequestFault,
};
use hallkeep_keys::{RandomToken, TokenKind, new_reference, new_salt};
use hallkeep_visits::Failed;
use serde_json::Value;
use time::OffsetDateTime;

use crate::claims::within;
use crate::parameters::Parameters;
use crate::problem::{AppProblem, Wrong};
use crate::token::{Given, tokens};
use crate::wanted::elsewhere;
use crate::{App, Pages, Storage};

fn wrong_token(why: RequestFault, detail: &str) -> Wrong {
    Wrong::new(why, "invalid_grant", detail)
}

fn refresh_over() -> Wrong {
    wrong_token(
        RequestFault::RefreshOver,
        "The sign-in that this refresh token was for has ended. Send the person to sign in again.",
    )
}

/// What of the scopes that the app was given it wants this time. All of them when it does not say.
/// `openid` stays, because every sign-in here is one of OpenID Connect.
fn narrowed(given: &[String], asked: Option<&str>) -> Result<Vec<String>, Wrong> {
    let Some(asked) = asked else {
        return Ok(given.to_vec());
    };
    let asked: Vec<&str> = asked.split(' ').filter(|one| !one.is_empty()).collect();
    if let Some(more) = asked
        .iter()
        .find(|one| !given.iter().any(|has| has == *one))
    {
        let detail = "The parameter scope asks for more than the app was given when the person signed in. Send the same or fewer, or leave it out.";
        let wrong = Wrong::new(RequestFault::RefreshScope, "invalid_scope", detail);
        return Err(wrong.sent_words(more, elsewhere::SCOPES).allowed(given));
    }
    let stays = |one: &&String| *one == "openid" || asked.contains(&one.as_str());
    Ok(given.iter().filter(stays).cloned().collect())
}

/// The sign-in with fewer scopes, for this one answer.
fn with_scopes(sign_in: AppSignIn, scopes: Vec<String>) -> AppSignIn {
    let left = |names: &[String]| within(names, &sign_in.scopes, &scopes);
    AppSignIn {
        claims: ClaimsAsked {
            id_token: left(&sign_in.claims.id_token),
            userinfo: left(&sign_in.claims.userinfo),
        },
        scopes,
        ..sign_in
    }
}

impl<S: Storage, P: Pages> App<S, P> {
    /// The first refresh token of a sign-in. None when that has ended since.
    pub async fn first_refresh(&self, sign_in: &AppSignIn) -> Result<Option<RandomToken>, Failed> {
        let first = RandomToken::new(TokenKind::Refresh).map_err(Failed::new)?;
        let (hash, now) = (*first.hash().as_bytes(), OffsetDateTime::now_utc());
        let given = self.storage.give_refresh_token(sign_in, hash, now).await;
        Ok(given.map_err(Failed::stored::<S>)?.then_some(first))
    }

    /// Refusal R3.
    pub async fn refresh(
        &self,
        issuer: &str,
        caller: &ConnectedApp,
        sent: &Parameters,
    ) -> Result<Value, AppProblem> {
        // The same for one of another app, which is not to learn that there is one.
        const UNKNOWN: &str =
            "There is no such refresh token for this app. Begin again with a new sign-in.";
        let refuse = |wrong| self.wrong(Some(caller), wrong);
        if !caller.offline_access {
            let detail = "This app is not set to have refresh tokens. Turn on offline access for it, or send the person to sign in again.";
            let why = RequestFault::RefreshNotAllowed;
            return Err(refuse(Wrong::new(why, "unauthorized_client", detail)).await);
        }
        let Some(token) = sent.get("refresh_token") else {
            let detail = "The parameter refresh_token is missing.";
            return Err(refuse(Wrong::unreadable(detail)).await);
        };
        let Ok(token) = RandomToken::presented(TokenKind::Refresh, token) else {
            return Err(refuse(wrong_token(RequestFault::RefreshUnknown, UNKNOWN)).await);
        };
        let hash = *token.hash().as_bytes();
        let scope = sent.get("scope");
        // Before the token is used up, so that the app can ask again for what it may have.
        if scope.is_some() {
            let row = self.storage.refresh_token(hash).await;
            let row = row.map_err(Failed::stored::<S>)?;
            if let Some(row) = row.filter(|row| row.app == caller.app.id)
                && let Err(wrong) = narrowed(&row.scopes, scope)
            {
                return Err(refuse(wrong.about(row.of)).await);
            }
        }

        let keys = self.keys(OffsetDateTime::now_utc())?;
        let salt = new_salt().map_err(Failed::new)?;
        let next = |salt: &[u8; 32]| *token.next_refresh(salt).hash().as_bytes();
        let (app, owner, now) = (caller.app.id, caller.owner, OffsetDateTime::now_utc());
        let refreshed = self
            .storage
            .refresh(app, owner, hash, next, salt, now)
            .await;
        let (sign_in, salt) = match refreshed.map_err(Failed::stored::<S>)? {
            Refreshed::Given(sign_in, salt) => (*sign_in, salt),
            Refreshed::Replayed(of) => {
                return Err(self.replayed(caller, of).await?);
            }
            Refreshed::Unknown => {
                return Err(refuse(wrong_token(RequestFault::RefreshUnknown, UNKNOWN)).await);
            }
            Refreshed::OfAnotherApp(of) => {
                let wrong = wrong_token(RequestFault::RefreshOfAnotherApp, UNKNOWN);
                // Another organization's people are not this app's owner's to know of.
                let wrong = if of.organization == caller.owner {
                    wrong.about(of)
                } else {
                    wrong
                };
                return Err(refuse(wrong).await);
            }
            Refreshed::Expired(of) => {
                let detail = "The person signed in longer ago than their organization allows. Send them to sign in again.";
                let wrong = wrong_token(RequestFault::RefreshExpired, detail);
                return Err(refuse(wrong.about(of)).await);
            }
            Refreshed::Over(of) => {
                return Err(refuse(refresh_over().about(of)).await);
            }
        };
        let scopes = match narrowed(&sign_in.scopes, scope) {
            Ok(scopes) => scopes,
            Err(wrong) => return Err(refuse(wrong.about(sign_in.of)).await),
        };
        let sign_in = with_scopes(sign_in, scopes);
        let next = token.next_refresh(&salt);
        let given = Given {
            app: caller,
            sign_in: &sign_in,
            nonce: None,
            refresh: Some(&next),
        };
        let (granted, now) = self.may_still_open(caller, &sign_in, refresh_over).await?;
        Ok(tokens(&keys, issuer, &given, &granted, now)?)
    }

    /// Says that a token was used twice. It has an entry of its own in the log, because it may have been
    /// stolen.
    async fn replayed(&self, caller: &ConnectedApp, of: CodeOf) -> Result<AppProblem, Failed> {
        let reference = new_reference().map_err(Failed::new)?;
        let event = Event::RefreshReplayed {
            app: caller.app.clone(),
            sign_in: Some(of.sid),
        };
        let came_as = Some(CameAs {
            person: of.person,
            through: of.organization,
        });
        let owner = Some(caller.owner);
        let noted = self
            .storage
            .app_request_refused(owner, came_as, &event, &reference, self.from)
            .await;
        let reference = self.visits().noted(noted, reference);
        Ok(AppProblem::Wrong {
            status: StatusCode::BAD_REQUEST,
            error: "invalid_grant",
            detail: "This refresh token was used before, so somebody else may have it, and the sign-in has ended. Send the person to sign in again, and keep the refresh token of the last answer.".to_owned(),
            reference: Some(reference),
            authenticate: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{AppSessionId, OrganizationId, PersonId, Profile};
    use uuid::Uuid;

    use super::*;

    fn owned(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    /// Refusal R3.
    #[test]
    fn a_refresh_gives_no_more_than_the_sign_in_did() {
        let given = owned(&["openid", "email", "groups", "offline_access"]);
        for (asked, left) in [
            (None, &["openid", "email", "groups", "offline_access"][..]),
            (Some("openid email"), &["openid", "email"]),
            (Some("groups"), &["openid", "groups"]),
            (Some(" "), &["openid"]),
        ] {
            assert_eq!(narrowed(&given, asked).unwrap(), owned(left), "{asked:?}");
        }
        for more in ["roles", "openid roles", "email Groups", "openid,email"] {
            let wrong = narrowed(&given, Some(more)).unwrap_err();
            assert_eq!(wrong.error, "invalid_scope", "{more}");
            assert_eq!(wrong.why, RequestFault::RefreshScope);
        }
    }

    #[test]
    fn fewer_scopes_tell_less() {
        let sign_in = AppSignIn {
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
            scopes: owned(&["openid", "email", "groups"]),
            claims: ClaimsAsked {
                id_token: owned(&["groups"]),
                userinfo: owned(&["email", "email_verified", "groups"]),
            },
        };
        let fewer = with_scopes(sign_in, owned(&["openid", "email"]));
        assert_eq!(fewer.scopes, owned(&["openid", "email"]));
        assert_eq!(fewer.claims.id_token, owned(&[]));
        assert_eq!(fewer.claims.userinfo, owned(&["email", "email_verified"]));
    }
}
