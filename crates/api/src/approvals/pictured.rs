//! The picture that a change which waits would set, so that whoever answers for it sees it. What is
//! kept of the request is the file as the agent sent it, which is drawn anew here as a yes would draw
//! it.

use hallkeep_core::{Acting, Approval, ApprovalState};
use hallkeep_keys::Sealed;
use time::OffsetDateTime;

use super::{Request, place};
use crate::looks::drawn;
use crate::{App, Storage};

/// None for all but a change of a picture that still waits.
pub async fn asked<S: Storage>(app: &App<S>, by: &Acting, approval: &Approval) -> Option<Vec<u8>> {
    if approval.state != ApprovalState::Waits {
        return None;
    }
    let now = OffsetDateTime::now_utc();
    let found = app.storage.request_that_waits(by, approval.id, now).await;
    let (sealed, _) = found.ok()?;
    let sealed = Sealed::from_bytes(sealed);
    let text = app
        .ring
        .open(&place(by, approval.id.as_uuid()), &sealed)
        .ok()?;
    let request: Request = serde_json::from_slice(text.expose()).ok()?;
    let sent = request.body.get("picture")?.as_str()?;
    let drawn = drawn(&app.desks, by, sent).await.ok()?;
    Some(drawn.png().to_vec())
}
