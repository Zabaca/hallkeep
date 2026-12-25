//! Telling an app that a sign-in to it has ended (OpenID Connect Back-Channel Logout).

use hallkeep_core::{SignIns, SignedOut};
use hallkeep_keys::{Binding, TokenType};
use hyper::StatusCode;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::jobs::{NotDone, With};
use crate::outgoing::NotTaken;

/// How long an app may take what it is told for new. It is signed anew each time.
const HOLDS: Duration = Duration::minutes(2);

/// What an app is told: that this sign-in of this person has ended.
fn claims(end: &SignedOut) -> Value {
    json!({
        "sub": end.subject,
        "sid": end.sign_in,
        "jti": Uuid::now_v7(),
        "events": {"http://schemas.openid.net/event/backchannel-logout": {}},
    })
}

pub async fn tell(with: &With, end: &SignedOut) -> Result<(), NotDone> {
    let told = with.store.told_now(&end.told).await;
    let Some(told) = told.map_err(NotDone::silence)? else {
        return Ok(());
    };
    let installation = with.store.installation().await;
    let installation = installation
        .map_err(NotDone::silence)?
        .ok_or_else(|| NotDone::silence("Hallkeep is not set up yet."))?;
    let keys = with.keys.borrow().clone();
    let keys = keys.ok_or_else(|| NotDone::silence("There is no signing key yet."))?;
    let binding = Binding {
        token_type: TokenType::SignedOut,
        issuer: &installation.issuer,
        audience: &told.client_id,
    };
    let now = OffsetDateTime::now_utc();
    let token = keys.signer.sign(&binding, &claims(end), now, HOLDS);
    let token = token.map_err(NotDone::silence)?;
    // A signed token has nothing in it that a form writes in another way.
    let form = format!("logout_token={token}");
    let sent = with.outgoing.send_form(&told.address, form).await;
    sent.map_err(|why| {
        if is_there(why) {
            NotDone::refusal(why)
        } else {
            NotDone::silence(why)
        }
    })
}

/// Whether the app itself answered, and so would take another. An app that says that something is wrong
/// with it, that it is asked too much, or that this was too slow or too early for it, would not.
fn is_there(why: NotTaken) -> bool {
    match why {
        NotTaken::Refused(status) => {
            let is_later = [
                StatusCode::REQUEST_TIMEOUT,
                StatusCode::TOO_EARLY,
                StatusCode::TOO_MANY_REQUESTS,
            ];
            !status.is_server_error() && !is_later.contains(&status)
        }
        NotTaken::Redirect(_) | NotTaken::TooMuch => true,
        NotTaken::Address | NotTaken::NotPublic | NotTaken::TooSlow | NotTaken::NotReached => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_answers_is_there_whatever_it_says_about_one_sign_in() {
        for status in [400, 401, 403, 404, 410, 422, 201] {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(is_there(NotTaken::Refused(status)), "{status}");
        }
        for status in [408, 425, 429, 500, 502, 503, 504] {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(!is_there(NotTaken::Refused(status)), "{status}");
        }
        assert!(is_there(NotTaken::Redirect(StatusCode::FOUND)));
        assert!(is_there(NotTaken::TooMuch));
        for silent in [
            NotTaken::Address,
            NotTaken::NotPublic,
            NotTaken::TooSlow,
            NotTaken::NotReached,
        ] {
            assert!(!is_there(silent), "{silent}");
        }
    }
}
