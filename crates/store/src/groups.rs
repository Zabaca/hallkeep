//! Groups, and who is in them.

use hallkeep_core::{
    Group, GroupId, Listed, MembershipId, NewGroup, OrganizationFailure, Page, Ref, Thing, Words,
};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::called::name_in;
use crate::error::{Error, Result, Taken};
use crate::manage::{each, id_and_name, listed, missing, rows_of};
use crate::scope::{InOrganization, Tx};
use crate::tokens::{Ended, Gives};

fn read(row: &PgRow) -> Result<Group> {
    Ok(Group {
        id: GroupId::from_uuid(row.try_get("id")?),
        name: row.try_get("name")?,
        title: name_in(row, "title")?,
        external_id: row.try_get("external_id")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
    })
}

/// The other thing about a group that is there only once.
fn outside_id(error: sqlx::Error) -> Error {
    match error.into() {
        Error::Taken(Taken::ExternalId) => OrganizationFailure::ExternalIdTaken.into(),
        other => other,
    }
}

/// Every query names the organization, which it has from the transaction. That is the first of the
/// two refusals, and the walls are the second.
impl Tx<InOrganization> {
    pub(crate) async fn create_group(&mut self, id: GroupId, new: &NewGroup) -> Result<Group> {
        self.create_groups(&[(id, new)]).await?;
        self.group(&Ref::Id(id)).await
    }

    pub(crate) async fn create_groups(&mut self, new: &[(GroupId, &NewGroup)]) -> Result<()> {
        sqlx::query(
            "INSERT INTO groups (organization_id, id, name, title, external_id)
            SELECT $1, new.* FROM unnest($2::uuid[], $3::text[], $4::text[], $5::text[]) AS new",
        )
        .bind(self.organization())
        .bind(each(new, |(id, _)| id.as_uuid()))
        .bind(each(new, |(_, new)| new.name.clone()))
        .bind(each(new, |(_, new)| new.title.clone()))
        .bind(each(new, |(_, new)| new.external_id.clone()))
        .execute(self.connection())
        .await
        .map_err(outside_id)?;
        Ok(())
    }

    /// Not found when there is no such group here, also when another organization has it.
    pub(crate) async fn group(&mut self, group: &Ref<GroupId>) -> Result<Group> {
        let (id, name) = id_and_name(group, GroupId::as_uuid);
        let row = sqlx::query(
            "SELECT id, name::text, title::text, external_id, version, created_at
            FROM groups WHERE organization_id = $1 AND (id = $2 OR name = $3)",
        )
        .bind(self.organization())
        .bind(id)
        .bind(name)
        .fetch_optional(self.connection())
        .await?;
        read(&row.ok_or(missing(Thing::Group))?)
    }

    pub(crate) async fn groups(
        &mut self,
        search: Option<&Words>,
        page: Page<GroupId>,
    ) -> Result<Listed<Group>> {
        let rows = sqlx::query(
            "SELECT id, name::text, title::text, external_id, version, created_at FROM groups
            WHERE organization_id = $1 AND ($2::uuid IS NULL OR id > $2)
                AND NOT EXISTS (SELECT FROM unnest($4::text[]) word
                    WHERE strpos(lower(name || ' ' || title), lower(word)) = 0)
            ORDER BY id LIMIT $3",
        )
        .bind(self.organization())
        .bind(page.after.map(GroupId::as_uuid))
        .bind(rows_of(&page))
        .bind(search.map(|words| &words.0))
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read)
    }

    /// Saves what the group is called, here and elsewhere.
    pub(crate) async fn save_group(&mut self, group: &Group) -> Result<()> {
        sqlx::query(
            "UPDATE groups SET name = $3, title = $4, external_id = $5, version = version + 1
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(group.id.as_uuid())
        .bind(&group.name)
        .bind(&group.title)
        .bind(&group.external_id)
        .execute(self.connection())
        .await
        .map_err(outside_id)?;
        Ok(())
    }

    pub(crate) async fn add_group_member(
        &mut self,
        group: GroupId,
        member: MembershipId,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO group_members (organization_id, group_id, membership_id)
            VALUES ($1, $2, $3)",
        )
        .bind(self.organization())
        .bind(group.as_uuid())
        .bind(member.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// None when they were not in it.
    pub(crate) async fn remove_group_member(
        &mut self,
        group: GroupId,
        member: MembershipId,
    ) -> Result<Option<Ended>> {
        let ended = self.end_what_rests_on(Gives::GroupMember(group, member));
        let ended = ended.await?;
        let removed = sqlx::query(
            "DELETE FROM group_members
            WHERE organization_id = $1 AND group_id = $2 AND membership_id = $3",
        )
        .bind(self.organization())
        .bind(group.as_uuid())
        .bind(member.as_uuid())
        .execute(self.connection())
        .await?;
        Ok((removed.rows_affected() == 1).then_some(ended))
    }

    /// Removes the group with the access given to it. None when there is no such group here.
    pub(crate) async fn remove_group(&mut self, id: GroupId) -> Result<Option<Ended>> {
        let ended = self.end_what_rests_on(Gives::Group(id)).await?;
        let removed = sqlx::query("DELETE FROM groups WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok((removed.rows_affected() == 1).then_some(ended))
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::OrganizationId;

    use super::*;
    use crate::testing::{Fixture, TestDatabase};
    use crate::{Store, setup};

    const ALL: Page<GroupId> = Page {
        after: None,
        limit: 100,
    };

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
                let groups = tx.groups(None, ALL).await?;
                Ok((tx, groups.items))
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
                let group = tx.create_group(GroupId::new(), new).await?;
                Ok((tx, group))
            })
            .await
            .unwrap();
        assert_eq!(created.name, "sales");
        assert_eq!(created.title, "Sales");
        assert_eq!(created.external_id.as_deref(), Some("crm-7"));
        let names: Vec<_> = list(&fixture.store, a).await;
        assert_eq!(names.len(), 2);
        assert_eq!(names[1], created);

        let by_name = &Ref::Name("sales".to_owned());
        let (found, removed, again) = fixture
            .store
            .in_organization(a, |mut tx| async move {
                let found = tx.group(by_name).await?;
                let removed = tx.remove_group(created.id).await?.is_some();
                let again = tx.remove_group(created.id).await?.is_some();
                Ok((tx, (found, removed, again)))
            })
            .await
            .unwrap();
        assert_eq!((found, removed, again), (names[1].clone(), true, false));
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
                let found = tx.group(&Ref::Id(theirs)).await;
                let removed = tx.remove_group(theirs).await?.is_some();
                Ok((tx, (found, removed)))
            })
            .await
            .unwrap();
        assert_eq!(answer, (Err(missing(Thing::Group)), false));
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
