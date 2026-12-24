//! Apps that sign people in with OpenID Connect: whom a request comes from, and codes from the making
//! to the end.

use hallkeep_core::{
    AppId, AppSessionId, ClaimsAsked, CodeIssued, CodeRow, CodeTaken, ConnectedApp, Connections,
    Event, Granted, Named, NewCode, OrganizationId, PersonId, Profile, RequestId,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{AsPerson, System, Tx};

impl Connections for Store {
    async fn connected_app(&self, client_id: &str) -> Result<Option<ConnectedApp>> {
        self.system(System::FindApp, |mut tx| async move {
            let row = sqlx::query(
                "SELECT a.id, a.title::text, a.organization_id, c.client_id, c.client_secret_hash,
                    c.pkce_required, c.redirect_addresses, c.groups_in_id_token
                FROM oidc_connections c
                JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
                WHERE c.client_id = $1",
            )
            .bind(client_id)
            .fetch_optional(tx.connection())
            .await?;
            let app = row.as_ref().map(connected_app).transpose()?;
            Ok((tx, app))
        })
        .await
    }

    async fn is_origin_of_an_app(&self, origin: &str) -> Result<bool> {
        self.system(System::FindApp, |mut tx| async move {
            let is = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT FROM oidc_connections c
                    JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
                    CROSS JOIN unnest(c.redirect_addresses) AS address
                    WHERE a.disabled_at IS NULL AND (address = $1
                        OR starts_with(address, $1 || '/') OR starts_with(address, $1 || '?')))",
            )
            .bind(origin)
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, is))
        })
        .await
    }

    async fn issue_code(
        &self,
        granted: Granted,
        code: &NewCode,
        now: OffsetDateTime,
    ) -> Result<CodeIssued> {
        let granted = &granted;
        self.as_person(granted.person(), |mut tx| async move {
            // First what can turn out to be over, so that nothing has to be taken back.
            if !tx.holds_session(granted).await? {
                return Ok((tx, CodeIssued::SessionOver));
            }
            if let Some((request, browser)) = &code.answers {
                let mut before = tx.enter(System::SignIn).await?;
                let answered = before.answer_request(*request, browser, now).await?;
                tx = before.as_person(granted.person()).await?;
                if !answered {
                    return Ok((tx, CodeIssued::RequestOver));
                }
            }
            let session = tx.start_app_session(granted).await?;
            let session = session.ok_or(Error::Reference)?;
            tx.create_subject(granted.app_owner()).await?;
            tx.create_code(granted, session, code).await?;
            let event = Event::AppOpened {
                app: granted.app().clone(),
                scopes: code.scopes.clone(),
            };
            tx.record(Some(granted.place()), None, &event).await?;
            Ok((tx, CodeIssued::Issued))
        })
        .await
    }

    async fn take_code(
        &self,
        app: AppId,
        hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<CodeTaken> {
        self.system(System::FindToken, |mut tx| async move {
            let row = sqlx::query(
                "SELECT c.person_id, c.app_id, c.app_session_id, s.sid, c.redirect_address,
                    c.code_challenge, c.nonce, c.scopes, c.id_token_claims, c.userinfo_claims
                FROM auth_codes c JOIN app_sessions s ON s.id = c.app_session_id
                WHERE c.hash = $1",
            )
            .bind(hash.as_slice())
            .fetch_optional(tx.connection())
            .await?;
            // Without a code there is no person either, and none has the id zero.
            let code = row.as_ref().map(code_row).transpose()?;
            let person = code.as_ref().map(|(_, code)| code.person);
            let person = person.unwrap_or(PersonId::from_uuid(Uuid::nil()));
            let mut tx = tx.as_person(person).await?;
            let Some((of, code)) = code else {
                return Ok((tx, CodeTaken::Unknown));
            };
            if of != app {
                return Ok((tx, CodeTaken::OfAnotherApp));
            }
            let taken = if tx.use_auth_code(&hash, now).await?.is_some() {
                CodeTaken::Taken(code)
            } else if !tx.was_used(&hash).await? {
                CodeTaken::Expired
            } else if tx.end_app_session(code.app_session, now).await? {
                CodeTaken::Used
            } else {
                CodeTaken::Over
            };
            Ok((tx, taken))
        })
        .await
    }

    async fn end_app_session(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            tx.end_app_session(app_session, now).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn app_session(&self, sid: Uuid) -> Result<Option<(PersonId, AppSessionId)>> {
        self.system(System::FindToken, |mut tx| async move {
            let found: Option<(Uuid, Uuid)> =
                sqlx::query_as("SELECT person_id, id FROM app_sessions WHERE sid = $1")
                    .bind(sid)
                    .fetch_optional(tx.connection())
                    .await?;
            let ids = |(person, id)| (PersonId::from_uuid(person), AppSessionId::from_uuid(id));
            Ok((tx, found.map(ids)))
        })
        .await
    }

    async fn profile(&self, person: PersonId, owner: OrganizationId) -> Result<Profile> {
        self.as_person(person, |mut tx| async move {
            // The address they showed to be theirs first, so that it stays the same.
            let row = sqlx::query(
                "SELECT p.name::text,
                    (SELECT subject FROM subjects WHERE organization_id = $2 AND person_id = p.id)
                        AS subject,
                    (SELECT address::text FROM person_emails
                        WHERE person_id = p.id AND verified_at IS NOT NULL
                        ORDER BY verified_at, id LIMIT 1) AS address
                FROM people p WHERE p.id = $1",
            )
            .bind(tx.person())
            .bind(owner.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let row = row.ok_or(Error::Reference)?;
            let profile = Profile {
                subject: row.try_get("subject")?,
                name: row.try_get("name")?,
                address: row.try_get("address")?,
            };
            Ok((tx, profile))
        })
        .await
    }

    async fn app_request_refused(
        &self,
        owner: Option<OrganizationId>,
        event: &Event,
        reference: &str,
    ) -> Result<()> {
        let Some(owner) = owner else {
            return self
                .system(System::FindApp, |mut tx| async move {
                    tx.record_for(reference, event).await?;
                    Ok((tx, ()))
                })
                .await;
        };
        self.in_organization(owner, |mut tx| async move {
            tx.record_for(reference, event).await?;
            Ok((tx, ()))
        })
        .await
    }
}

fn connected_app(row: &PgRow) -> Result<ConnectedApp, sqlx::Error> {
    let secret: Option<Vec<u8>> = row.try_get("client_secret_hash")?;
    let secret = secret.map(<[u8; 32]>::try_from).transpose();
    Ok(ConnectedApp {
        app: Named {
            id: AppId::from_uuid(row.try_get("id")?),
            name: row.try_get("title")?,
        },
        owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
        client_id: row.try_get("client_id")?,
        secret: secret.map_err(|_| sqlx::Error::Decode("a hash of another length".into()))?,
        pkce_required: row.try_get("pkce_required")?,
        redirect_addresses: row.try_get("redirect_addresses")?,
        groups_in_id_token: row.try_get("groups_in_id_token")?,
    })
}

/// With the app that it was given to.
fn code_row(row: &PgRow) -> Result<(AppId, CodeRow), sqlx::Error> {
    let code = CodeRow {
        person: PersonId::from_uuid(row.try_get("person_id")?),
        app_session: AppSessionId::from_uuid(row.try_get("app_session_id")?),
        sid: row.try_get("sid")?,
        redirect_address: row.try_get("redirect_address")?,
        code_challenge: row.try_get("code_challenge")?,
        nonce: row.try_get("nonce")?,
        scopes: row.try_get("scopes")?,
        claims: ClaimsAsked {
            id_token: row.try_get("id_token_claims")?,
            userinfo: row.try_get("userinfo_claims")?,
        },
    };
    Ok((AppId::from_uuid(row.try_get("app_id")?), code))
}

impl Tx<System> {
    /// Takes a pending request out, so that of any number of answers one is given. Whether this is
    /// the one.
    async fn answer_request(
        &mut self,
        id: RequestId,
        browser: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<bool> {
        let taken = sqlx::query(
            "DELETE FROM pending_requests
            WHERE id = $1 AND browser_hash = $2 AND expires_at > $3",
        )
        .bind(id.as_uuid())
        .bind(browser.as_slice())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(taken.rows_affected() == 1)
    }
}

impl Tx<AsPerson> {
    /// The id that the owner of an app has for the person, which is made once.
    async fn create_subject(&mut self, owner: OrganizationId) -> Result<()> {
        sqlx::query(
            "INSERT INTO subjects (organization_id, person_id) VALUES ($1, $2)
            ON CONFLICT DO NOTHING",
        )
        .bind(owner.as_uuid())
        .bind(self.person())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn create_code(
        &mut self,
        granted: &Granted,
        app_session: AppSessionId,
        code: &NewCode,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO auth_codes (hash, organization_id, person_id, app_id, app_session_id,
                redirect_address, code_challenge, nonce, scopes, id_token_claims, userinfo_claims,
                expires_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(code.hash.as_slice())
        .bind(granted.place().organization.as_uuid())
        .bind(self.person())
        .bind(granted.app().id.as_uuid())
        .bind(app_session.as_uuid())
        .bind(&code.redirect_address)
        .bind(&code.code_challenge)
        .bind(&code.nonce)
        .bind(&code.scopes)
        .bind(&code.claims.id_token)
        .bind(&code.claims.userinfo)
        .bind(code.expires_at)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whether it was, by now: also by another at the same moment.
    async fn was_used(&mut self, hash: &[u8; 32]) -> Result<bool> {
        let used: Option<bool> = sqlx::query_scalar(
            "SELECT used_at IS NOT NULL FROM auth_codes WHERE person_id = $1 AND hash = $2",
        )
        .bind(self.person())
        .bind(hash.as_slice())
        .fetch_optional(self.connection())
        .await?;
        // One that is gone was removed because its time was over.
        Ok(used.unwrap_or(false))
    }

    /// Whether it had not ended before.
    async fn end_app_session(&mut self, id: AppSessionId, now: OffsetDateTime) -> Result<bool> {
        let ended = sqlx::query(
            "UPDATE app_sessions SET ended_at = $3
            WHERE person_id = $1 AND id = $2 AND ended_at IS NULL",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(ended.rows_affected() == 1)
    }
}
