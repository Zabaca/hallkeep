//! Telling an app that a sign-in to it has ended (OpenID Connect Back-Channel Logout).

use hallkeep_core::{SignIns, SignedOut};
use hallkeep_keys::{Binding, TokenType};
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::jobs::{NotDone, With};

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
    let installation = with.store.installation().await;
    let installation = installation
        .map_err(NotDone::because)?
        .ok_or_else(|| NotDone("Hallkeep is not set up yet.".to_owned()))?;
    let keys = with.keys.borrow().clone();
    let keys = keys.ok_or_else(|| NotDone("There is no signing key yet.".to_owned()))?;
    let binding = Binding {
        token_type: TokenType::SignedOut,
        issuer: &installation.issuer,
        audience: &end.told.client_id,
    };
    let now = OffsetDateTime::now_utc();
    let token = keys.signer.sign(&binding, &claims(end), now, HOLDS);
    let token = token.map_err(NotDone::because)?;
    // A signed token has nothing in it that a form writes in another way.
    let form = format!("logout_token={token}");
    let sent = with.outgoing.send_form(&end.told.address, form).await;
    sent.map_err(NotDone::because)
}
