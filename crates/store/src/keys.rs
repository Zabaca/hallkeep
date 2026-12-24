use hallkeep_core::{AgentId, KeyId, KeyRow, KeyStorage, OrganizationId, Role};
use sqlx::Row;
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::error::Result;
use crate::scope::{InOrganization, System, Tx};

impl KeyStorage for Store {
    async fn key_row(&self, hash: [u8; 32]) -> Result<Option<KeyRow>> {
        self.system(System::FindKey, |mut tx| async move {
            let organization: Option<Uuid> =
                sqlx::query_scalar("SELECT organization_id FROM keys WHERE hash = $1")
                    .bind(hash.as_slice())
                    .fetch_optional(tx.connection())
                    .await?;
            // Without a key there is no organization either, and none has the id zero.
            let organization = OrganizationId::from_uuid(organization.unwrap_or_default());
            let mut tx = tx.in_organization(organization).await?;
            let key = tx.key_row(hash).await?;
            Ok((tx, key))
        })
        .await
    }
}

impl Tx<InOrganization> {
    async fn key_row(&mut self, hash: [u8; 32]) -> Result<Option<KeyRow>> {
        let organization = self.organization();
        let row = sqlx::query(
            "SELECT k.id, k.expires_at, k.ended_at, k.agent_id, a.ended_at AS agent_ended_at, r.key::text
            FROM keys k
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE k.organization_id = $1 AND k.hash = $2",
        )
        .bind(organization)
        .bind(hash.as_slice())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some(KeyRow {
            id: KeyId::from_uuid(row.try_get("id")?),
            expires_at: row.try_get("expires_at")?,
            ended_at: row.try_get("ended_at")?,
            organization: OrganizationId::from_uuid(organization),
            agent: AgentId::from_uuid(row.try_get("agent_id")?),
            role: role(row.try_get("key")?)?,
            agent_ended_at: row.try_get("agent_ended_at")?,
        }))
    }

    /// The role of the agent that a key belongs to, while both last.
    pub(crate) async fn role_by_key(&mut self, id: KeyId) -> Result<Option<Role>> {
        let name: Option<String> = sqlx::query_scalar(
            "SELECT r.key::text FROM keys k
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE k.organization_id = $1 AND k.id = $2 AND k.ended_at IS NULL
                AND k.expires_at > now() AND a.ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(name.map(|name| role(&name)).transpose()?)
    }
}
