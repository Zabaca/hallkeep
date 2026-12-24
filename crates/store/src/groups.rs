use hallkeep_core::{Group, GroupId, NewGroup};
use sqlx::FromRow;
use sqlx::postgres::PgRow;
use sqlx::{Error as SqlError, Row};

use crate::error::Result;
use crate::scope::{InOrganization, Tx};

struct Read(Group);

impl FromRow<'_, PgRow> for Read {
    fn from_row(row: &PgRow) -> Result<Self, SqlError> {
        Ok(Self(Group {
            id: GroupId::from_uuid(row.try_get("id")?),
            name: row.try_get("name")?,
            title: row.try_get("title")?,
            external_id: row.try_get("external_id")?,
            created_at: row.try_get("created_at")?,
        }))
    }
}

/// Every query names the organization, which it has from the transaction. That is the first of the
/// two refusals, and the walls are the second.
impl Tx<InOrganization> {
    pub async fn create_group(&mut self, new: &NewGroup) -> Result<Group> {
        let Read(group) = sqlx::query_as(
            "INSERT INTO groups (organization_id, id, name, title, external_id)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING id, name, title, external_id, created_at",
        )
        .bind(self.organization())
        .bind(GroupId::new().as_uuid())
        .bind(&new.name)
        .bind(&new.title)
        .bind(&new.external_id)
        .fetch_one(self.connection())
        .await?;
        Ok(group)
    }

    /// None when there is no such group here, also when another organization has it.
    pub async fn group(&mut self, id: GroupId) -> Result<Option<Group>> {
        let group: Option<Read> = sqlx::query_as(
            "SELECT id, name, title, external_id, created_at
            FROM groups WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(group.map(|Read(group)| group))
    }

    pub async fn groups(&mut self) -> Result<Vec<Group>> {
        let groups: Vec<Read> = sqlx::query_as(
            "SELECT id, name, title, external_id, created_at
            FROM groups WHERE organization_id = $1 ORDER BY name",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        Ok(groups.into_iter().map(|Read(group)| group).collect())
    }

    /// Removes the group with the access given to it. False when there is no such group here.
    pub async fn remove_group(&mut self, id: GroupId) -> Result<bool> {
        let removed = sqlx::query("DELETE FROM groups WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(removed.rows_affected() == 1)
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::OrganizationId;

    use super::*;
    use crate::testing::{Fixture, TestDatabase};
    use crate::{Store, setup};

    fn new(name: &str) -> NewGroup {
        NewGroup {
            name: name.to_owned(),
            title: "Sales".to_owned(),
            external_id: Some("crm-7".to_owned()),
        }
    }

    async fn list(store: &Store, id: OrganizationId) -> Vec<Group> {
        store
            .in_organization(id, |mut tx| async move {
                let groups = tx.groups().await?;
                Ok((tx, groups))
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_group_is_created_read_and_removed() {
        let fixture = Fixture::create().await;
        let (a, new) = (fixture.a.organization, &new("sales"));
        let created = fixture
            .store
            .in_organization(a, |mut tx| async move {
                let group = tx.create_group(new).await?;
                Ok((tx, group))
            })
            .await
            .unwrap();
        assert_eq!(created.name, "sales");
        assert_eq!(created.title, "Sales");
        assert_eq!(created.external_id.as_deref(), Some("crm-7"));
        let names: Vec<_> = list(&fixture.store, a).await;
        assert_eq!(names.len(), 2);
        assert_eq!(names[0], created);

        let (found, removed, again) = fixture
            .store
            .in_organization(a, |mut tx| async move {
                let found = tx.group(created.id).await?;
                let removed = tx.remove_group(created.id).await?;
                let again = tx.remove_group(created.id).await?;
                Ok((tx, (found, removed, again)))
            })
            .await
            .unwrap();
        assert_eq!(
            (found.map(|g| g.id), removed, again),
            (Some(names[0].id), true, false)
        );
        assert_eq!(list(&fixture.store, a).await.len(), 1);
    }

    /// The first refusal alone: with a role that no wall holds, the query still finds nothing. That
    /// the walls refuse without the query is in `walls.rs`.
    #[tokio::test]
    async fn a_query_refuses_another_organizations_id_without_the_walls() {
        let fixture = Fixture::create().await;
        let store = Store {
            role: setup::Role::Login,
            ..fixture.store.clone()
        };
        assert!(sees_everything(&store, &fixture.database).await);
        let (a, b) = (&fixture.a, &fixture.b);
        let theirs = b.group;
        let answer = store
            .in_organization(a.organization, |mut tx| async move {
                let found = tx.group(theirs).await?;
                let removed = tx.remove_group(theirs).await?;
                Ok((tx, (found, removed)))
            })
            .await
            .unwrap();
        assert_eq!(answer, (None, false));
        let groups = list(&store, a.organization).await;
        assert_eq!(groups.iter().map(|g| g.id).collect::<Vec<_>>(), [a.group]);
        assert_eq!(list(&store, b.organization).await.len(), 1);
    }

    async fn sees_everything(store: &Store, database: &TestDatabase) -> bool {
        let all = "SELECT count(*) FROM groups";
        let mut tx = store
            .begin(crate::scope::Settings::default())
            .await
            .unwrap();
        let seen: i64 = sqlx::query_scalar(all)
            .fetch_one(tx.connection())
            .await
            .unwrap();
        let there: i64 = sqlx::query_scalar(all)
            .fetch_one(&mut database.superuser().await)
            .await
            .unwrap();
        seen == there
    }
}
