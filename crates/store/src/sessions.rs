use hallkeep_core::{
    Event, OrganizationId, PersonId, ProofRow, Proven, Rules, SecondStep, Session, SessionId,
    SessionRow, Sessions, SignedInBy, session_ends_at,
};
use sqlx::postgres::PgRow;
use sqlx::{Error as SqlError, Row};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::scope::{AsPerson, System, Tx};

impl Sessions for Store {
    async fn start_session(
        &self,
        person: PersonId,
        by: SignedInBy,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<SessionId>> {
        self.as_person(person, |mut tx| async move {
            if !tx.is_enabled().await? {
                return Ok((tx, None));
            }
            let proofs = [ProofRow::new(Proven::SignIn(by), now)];
            let id = tx.create_session(&proofs, &cookie_hash, now).await?;
            let event = Event::SessionStarted { by };
            tx.record(None, None, &event).await?;
            Ok((tx, Some(id)))
        })
        .await
    }

    async fn step_up(
        &self,
        person: PersonId,
        session: SessionId,
        proven: Proven,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<SessionId>> {
        self.as_person(person, |mut tx| async move {
            // Of several at once, the others wait here and then find it revoked.
            tx.lock_session(session).await?;
            let Some(old) = tx.open_session(session, now).await? else {
                return Ok((tx, None));
            };
            let proofs = old.stepped_up(proven, now);
            let new = tx.create_session(&proofs, &cookie_hash, now).await?;
            tx.move_app_sessions(session, new).await?;
            tx.revoke_session(session, now).await?;
            let event = Event::SessionSteppedUp { with: proven };
            tx.record(None, None, &event).await?;
            Ok((tx, Some(new)))
        })
        .await
    }

    async fn session(&self, cookie_hash: [u8; 32], now: OffsetDateTime) -> Result<Option<Session>> {
        self.system(System::FindSession, |mut tx| async move {
            let found: Option<(Uuid, Uuid)> =
                sqlx::query_as("SELECT id, person_id FROM sessions WHERE cookie_hash = $1")
                    .bind(cookie_hash.as_slice())
                    .fetch_optional(tx.connection())
                    .await?;
            // Without a session there is no person either, and none has the id zero.
            let (id, person) = found.unwrap_or_default();
            let (id, person) = (SessionId::from_uuid(id), PersonId::from_uuid(person));
            let mut tx = tx.as_person(person).await?;
            let Some(row) = tx.open_session(id, now).await? else {
                return Ok((tx, None));
            };
            if row.is_to_be_noted(now) {
                tx.note_session(id, now).await?;
            }
            let session = Session {
                id,
                person,
                proofs: row.proofs,
            };
            Ok((tx, Some(session)))
        })
        .await
    }

    async fn end_session(
        &self,
        person: PersonId,
        session: SessionId,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            if tx.revoke_session(session, now).await? {
                tx.record(None, None, &Event::SessionEnded).await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

impl Tx<AsPerson> {
    async fn is_enabled(&mut self) -> Result<bool> {
        let enabled = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM people WHERE id = $1 AND disabled_at IS NULL)",
        )
        .bind(self.person())
        .fetch_one(self.connection())
        .await?;
        Ok(enabled)
    }

    /// The person's session as it is, whether it is over or not.
    pub(crate) async fn session_row(&mut self, id: SessionId) -> Result<Option<SessionRow>> {
        let session = sqlx::query(
            "SELECT p.disabled_at, s.revoked_at, s.expires_at, s.last_seen_at, s.idle_seconds
            FROM sessions s JOIN people p ON p.id = s.person_id
            WHERE s.person_id = $1 AND s.id = $2",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(session) = session else {
            return Ok(None);
        };
        let proofs = sqlx::query(
            "SELECT method, organization_id, proven_at, idle_seconds FROM session_proofs
            WHERE person_id = $1 AND session_id = $2 ORDER BY id",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        Ok(Some(SessionRow {
            person_disabled_at: session.try_get("disabled_at")?,
            revoked_at: session.try_get("revoked_at")?,
            expires_at: session.try_get("expires_at")?,
            last_seen_at: session.try_get("last_seen_at")?,
            idle: idle(&session)?,
            proofs: proofs.iter().map(proof).collect::<Result<_, _>>()?,
        }))
    }

    async fn open_session(
        &mut self,
        id: SessionId,
        now: OffsetDateTime,
    ) -> Result<Option<SessionRow>> {
        let row = self.session_row(id).await?;
        let rules = self.rules().await?;
        Ok(row.filter(|row| row.is_open(&rules, now)))
    }

    async fn create_session(
        &mut self,
        proofs: &[ProofRow],
        cookie_hash: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<SessionId> {
        let rules: Vec<Rules> = self.rules().await?;
        let id = SessionId::new();
        sqlx::query(
            "INSERT INTO sessions
                (id, person_id, cookie_hash, created_at, last_seen_at, expires_at)
            VALUES ($1, $2, $3, $4, $4, $5)",
        )
        .bind(id.as_uuid())
        .bind(self.person())
        .bind(cookie_hash.as_slice())
        .bind(now)
        // Without a sign-in among the proofs it is over as it begins.
        .bind(session_ends_at(proofs, &rules).unwrap_or(now))
        .execute(self.connection())
        .await?;
        for proof in proofs {
            let (method, organization) = method(proof.proven);
            sqlx::query(
                "INSERT INTO session_proofs
                    (id, session_id, person_id, method, organization_id, proven_at, idle_seconds)
                VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(Uuid::now_v7())
            .bind(id.as_uuid())
            .bind(self.person())
            .bind(method)
            .bind(organization.map(OrganizationId::as_uuid))
            .bind(proof.at)
            .bind(i32::try_from(proof.idle.whole_seconds()).unwrap_or(i32::MAX))
            .execute(self.connection())
            .await?;
        }
        Ok(id)
    }

    async fn lock_session(&mut self, id: SessionId) -> Result<()> {
        sqlx::query("SELECT FROM sessions WHERE person_id = $1 AND id = $2 FOR UPDATE")
            .bind(self.person())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Notes that the person is there, and how long they were not. Counted from what the row says by
    /// then, so that of two requests at once neither hides the time away from the other.
    async fn note_session(&mut self, id: SessionId, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE sessions SET
                idle_seconds = greatest(idle_seconds,
                    floor(extract(epoch FROM $3 - last_seen_at))::integer),
                last_seen_at = greatest(last_seen_at, $3)
            WHERE person_id = $1 AND id = $2",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// False when it was over already, or is not the person's.
    async fn revoke_session(&mut self, id: SessionId, now: OffsetDateTime) -> Result<bool> {
        let revoked = sqlx::query(
            "UPDATE sessions SET revoked_at = $3
            WHERE person_id = $1 AND id = $2 AND revoked_at IS NULL",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(revoked.rows_affected() == 1)
    }

    /// What was signed in to with the old session goes on with the new one.
    async fn move_app_sessions(&mut self, old: SessionId, new: SessionId) -> Result<()> {
        sqlx::query(
            "UPDATE app_sessions SET session_id = $3 WHERE person_id = $1 AND session_id = $2",
        )
        .bind(self.person())
        .bind(old.as_uuid())
        .bind(new.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Ends every session of someone who belongs nowhere any more. Two organizations can part with a
    /// person at the same moment, so the second waits until the first is done, and then sees it.
    pub(crate) async fn end_sessions_without_membership(
        &mut self,
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query("SELECT FROM people WHERE id = $1 FOR UPDATE")
            .bind(self.person())
            .execute(self.connection())
            .await?;
        sqlx::query(
            "UPDATE sessions SET revoked_at = $2
            WHERE person_id = $1 AND revoked_at IS NULL AND NOT EXISTS (
                SELECT FROM memberships m WHERE m.person_id = $1 AND m.ended_at IS NULL)",
        )
        .bind(self.person())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

fn idle(row: &PgRow) -> Result<Duration, SqlError> {
    let seconds: i32 = row.try_get("idle_seconds")?;
    Ok(Duration::seconds(seconds.into()))
}

/// How a proof is stored: its method, and for an outside login the organization it belongs to.
fn method(proven: Proven) -> (&'static str, Option<OrganizationId>) {
    match proven {
        Proven::SignIn(SignedInBy::Passkey) => ("passkey", None),
        Proven::SignIn(SignedInBy::Password) => ("password", None),
        Proven::SignIn(SignedInBy::EmailCode) => ("email_code", None),
        Proven::SignIn(SignedInBy::OutsideLogin(of)) => ("outside_login", Some(of)),
        Proven::SecondStep(SecondStep::Totp) => ("totp", None),
        Proven::SecondStep(SecondStep::RecoveryCode) => ("recovery_code", None),
    }
}

fn proof(row: &PgRow) -> Result<ProofRow, SqlError> {
    let name: String = row.try_get("method")?;
    let organization: Option<Uuid> = row.try_get("organization_id")?;
    let proven = match (name.as_str(), organization.map(OrganizationId::from_uuid)) {
        ("passkey", None) => Proven::SignIn(SignedInBy::Passkey),
        ("password", None) => Proven::SignIn(SignedInBy::Password),
        ("email_code", None) => Proven::SignIn(SignedInBy::EmailCode),
        ("outside_login", Some(of)) => Proven::SignIn(SignedInBy::OutsideLogin(of)),
        ("totp", None) => Proven::SecondStep(SecondStep::Totp),
        ("recovery_code", None) => Proven::SecondStep(SecondStep::RecoveryCode),
        _ => return Err(SqlError::Decode("a proof that is not known".into())),
    };
    Ok(ProofRow {
        proven,
        at: row.try_get("proven_at")?,
        idle: idle(row)?,
    })
}
