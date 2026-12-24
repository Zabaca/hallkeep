//! What the decision on who gets in is made from. Nothing is judged here: see the documentation of
//! `core`.

use std::collections::BTreeSet;

use hallkeep_core::{
    AccessRows, AccessStorage, AppId, AppRow, MembershipId, MembershipRow, Named, OrganizationId,
    OrganizationRow, PersonId, Role, Rules, SessionId,
};
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{Error as SqlError, FromRow, Row};
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::scope::{AsPerson, Mode, System, Tx};

impl AccessStorage for Store {
    async fn access_rows(
        &self,
        person: PersonId,
        session: SessionId,
        app: Option<AppId>,
    ) -> Result<AccessRows> {
        self.run(
            Mode::OneMoment,
            AsPerson::new(person),
            |mut tx| async move {
                let session = tx.session_row(session).await?;
                let memberships = tx.membership_rows(app).await?;
                let mut tx = tx.enter(System::FindApp).await?;
                let app = match app {
                    Some(app) => tx.app_row(app, &memberships).await?,
                    None => None,
                };
                let rows = AccessRows {
                    session,
                    memberships,
                    app,
                };
                Ok((tx, rows))
            },
        )
        .await
    }
}

/// A role as it is stored. Only the roles of [`Role`] fit in the table.
pub(crate) fn role(name: &str) -> Result<Role, SqlError> {
    Role::from_name(name).ok_or_else(|| SqlError::Decode("a role that is not known".into()))
}

struct Read<T>(T);

impl FromRow<'_, PgRow> for Read<MembershipRow> {
    fn from_row(row: &PgRow) -> Result<Self, SqlError> {
        let title: Option<String> = row.try_get("title")?;
        let rules: Option<Json<Rules>> = row.try_get("rules")?;
        let inside: Vec<String> = row.try_get("inside")?;
        let groups: Vec<String> = row.try_get("groups")?;
        Ok(Self(MembershipRow {
            id: MembershipId::from_uuid(row.try_get("id")?),
            organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
            ended_at: row.try_get("ended_at")?,
            shown: title
                .zip(rules)
                .map(|(title, Json(rules))| OrganizationRow { title, rules }),
            inside: inside
                .iter()
                .map(|name| role(name))
                .collect::<Result<_, _>>()?,
            groups: groups.into_iter().collect(),
            access: row.try_get("access")?,
        }))
    }
}

impl Tx<AsPerson> {
    /// All of the person's memberships. What an ended one led to is behind the walls.
    async fn membership_rows(&mut self, app: Option<AppId>) -> Result<Vec<MembershipRow>> {
        let rows: Vec<Read<MembershipRow>> = sqlx::query_as(
            "SELECT m.id, m.organization_id, m.ended_at, o.title::text, o.rules,
                ARRAY(
                    SELECT r.key::text FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                        AND r.app_id IS NULL
                ) AS inside,
                ARRAY(
                    SELECT g.name::text FROM group_members i
                    JOIN groups g ON g.organization_id = i.organization_id AND g.id = i.group_id
                    WHERE i.organization_id = m.organization_id AND i.membership_id = m.id
                ) AS groups,
                ARRAY(
                    SELECT r.key::text FROM access a
                    LEFT JOIN roles r ON r.app_id = a.app_id AND r.id = a.role_id
                    WHERE a.organization_id = m.organization_id AND a.app_id = $2
                        AND (a.membership_id = m.id OR a.group_id IN (
                            SELECT i.group_id FROM group_members i
                            WHERE i.organization_id = m.organization_id
                                AND i.membership_id = m.id))
                ) AS access
            FROM memberships m LEFT JOIN organizations o ON o.id = m.organization_id
            WHERE m.person_id = $1 ORDER BY m.id",
        )
        .bind(self.person())
        .bind(app.map(AppId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        Ok(rows.into_iter().map(|Read(row)| row).collect())
    }

    /// The sign-in rules of the organizations the person belongs to now.
    pub(crate) async fn rules(&mut self) -> Result<Vec<Rules>> {
        let rules: Vec<Json<Rules>> = sqlx::query_scalar(
            "SELECT o.rules FROM organizations o
            JOIN memberships m ON m.organization_id = o.id
            WHERE m.person_id = $1 AND m.ended_at IS NULL",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        Ok(rules.into_iter().map(|Json(rules)| rules).collect())
    }
}

impl Tx<System> {
    /// The app, and which of the organizations in `memberships` it is open to.
    async fn app_row(
        &mut self,
        id: AppId,
        memberships: &[MembershipRow],
    ) -> Result<Option<AppRow>> {
        let organizations: Vec<Uuid> = memberships
            .iter()
            .map(|row| row.organization.as_uuid())
            .collect();
        let row = sqlx::query(
            "SELECT organization_id, title::text, disabled_at,
                ARRAY(SELECT s.served_organization_id FROM app_organizations s
                    WHERE s.app_id = a.id AND s.served_organization_id = ANY ($2)) AS serves
            FROM apps a WHERE id = $1",
        )
        .bind(id.as_uuid())
        .bind(organizations)
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let serves: Vec<Uuid> = row.try_get("serves")?;
        Ok(Some(AppRow {
            name: Named {
                id,
                name: row.try_get("title")?,
            },
            owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
            disabled_at: row.try_get("disabled_at")?,
            serves: serves
                .into_iter()
                .map(OrganizationId::from_uuid)
                .collect::<BTreeSet<_>>(),
        }))
    }
}
