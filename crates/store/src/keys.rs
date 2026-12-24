use hallkeep_core::{KeyId, KeyRow, KeyStorage, OrganizationId};
use sqlx::Row;
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::error::Result;
use crate::scope::{InOrganization, System, Tx};

impl KeyStorage for Store {
    async fn key_row(&self, hash: [u8; 32]) -> Result<Option<KeyRow>> {
        self.system(System::FindKey, |mut tx| async move {
            let found: Option<(Uuid, Uuid)> =
                sqlx::query_as("SELECT id, organization_id FROM keys WHERE hash = $1")
                    .bind(hash.as_slice())
                    .fetch_optional(tx.connection())
                    .await?;
            // Without a key there is no organization either, and none has the id zero.
            let (id, organization) = found.unwrap_or_default();
            let organization = OrganizationId::from_uuid(organization);
            let mut tx = tx.in_organization(organization).await?;
            let key = tx.key_row(KeyId::from_uuid(id)).await?;
            Ok((tx, key))
        })
        .await
    }
}

impl Tx<InOrganization> {
    pub(crate) async fn key_row(&mut self, id: KeyId) -> Result<Option<KeyRow>> {
        let organization = self.organization();
        let row = sqlx::query(
            "SELECT r.key::text, k.expires_at, k.ended_at FROM keys k
            JOIN roles r ON r.organization_id = k.organization_id AND r.id = k.role_id
            WHERE k.organization_id = $1 AND k.id = $2",
        )
        .bind(organization)
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some(KeyRow {
            id,
            organization: OrganizationId::from_uuid(organization),
            role: role(row.try_get("key")?)?,
            expires_at: row.try_get("expires_at")?,
            ended_at: row.try_get("ended_at")?,
        }))
    }
}
