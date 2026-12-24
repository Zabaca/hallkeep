use hallkeep_core::AppSessionId;
use time::OffsetDateTime;

use crate::error::Result;
use crate::scope::{AsPerson, Tx};

impl Tx<AsPerson> {
    /// Uses up a code that an app sent, and says which app session it was for. None when it was used
    /// before, has expired, or is not this person's. Of any number of tries at once, one gets it.
    ///
    /// Everything that is used once is used like this: one statement that changes the row only if it
    /// is unused, and answers with it. Looking first and changing after would let two through.
    pub async fn use_auth_code(
        &mut self,
        hash: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<AppSessionId>> {
        let session = sqlx::query_scalar(
            "UPDATE auth_codes SET used_at = $3
            WHERE person_id = $1 AND hash = $2 AND used_at IS NULL AND expires_at > $3
            RETURNING app_session_id",
        )
        .bind(self.person())
        .bind(hash.as_slice())
        .bind(now)
        .fetch_optional(self.connection())
        .await?;
        Ok(session.map(AppSessionId::from_uuid))
    }
}
