//! Access as it was given, to a person or to a group.

use hallkeep_core::{
    AccessId, Acting, AppId, Event, Grant, GrantFilter, GroupId, Holder, Listed, MembershipId,
    Named, OrganizationFailure, Page, Ref, RoleId, Thing,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::called::name_in;
use crate::error::Result;
use crate::manage::{listed, mention, missing, rows_of};
use crate::scope::{InOrganization, Tx};
use crate::tokens::{Ended, Gives};

/// $1 is the organization.
macro_rules! select_grants {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.created_at, p.id AS app_id, p.name::text AS app_name,
                p.title::text AS app_title, p.disabled_at IS NULL AS app_enabled, r.key::text AS role,
                m.id AS person_id, m.name::text AS person_name,
                g.id AS group_id, g.name::text AS group_name, g.title::text AS group_title
            FROM access a JOIN apps p ON p.id = a.app_id
            LEFT JOIN roles r ON r.app_id = a.app_id AND r.id = a.role_id
            LEFT JOIN memberships m
                ON m.organization_id = a.organization_id AND m.id = a.membership_id
            LEFT JOIN groups g ON g.organization_id = a.organization_id AND g.id = a.group_id
            WHERE a.organization_id = $1 ",
            $rest
        )
    };
}

fn read(row: &PgRow) -> Result<Grant> {
    let person: Option<Uuid> = row.try_get("person_id")?;
    let to = match person {
        Some(id) => Holder::Person(Named {
            id: MembershipId::from_uuid(id),
            name: name_in(row, "person_name")?,
        }),
        None => Holder::Group(mention(
            row,
            ["group_id", "group_name", "group_title"],
            GroupId::from_uuid,
        )?),
    };
    Ok(Grant {
        id: AccessId::from_uuid(row.try_get("id")?),
        app: mention(row, ["app_id", "app_name", "app_title"], AppId::from_uuid)?,
        app_enabled: row.try_get("app_enabled")?,
        to,
        role: row.try_get("role")?,
        created_at: row.try_get("created_at")?,
    })
}

impl Tx<InOrganization> {
    pub(crate) async fn grants(
        &mut self,
        filter: &GrantFilter,
        page: Page<AccessId>,
    ) -> Result<Listed<Grant>> {
        let rows = sqlx::query(select_grants!(
            "AND ($2::uuid IS NULL OR a.id > $2) AND ($4::uuid IS NULL OR a.app_id = $4)
            AND ($5::uuid IS NULL OR a.membership_id = $5)
            AND ($6::uuid IS NULL OR a.group_id = $6)
            AND ($7::bool IS NULL OR (a.group_id IS NOT NULL) = $7)
            ORDER BY a.id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(AccessId::as_uuid))
        .bind(rows_of(&page))
        .bind(filter.app.map(AppId::as_uuid))
        .bind(filter.person.map(MembershipId::as_uuid))
        .bind(filter.group.map(GroupId::as_uuid))
        .bind(
            filter
                .given_to
                .as_ref()
                .map(|to| matches!(to, Holder::Group(()))),
        )
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read)
    }

    pub(crate) async fn grant(&mut self, id: AccessId) -> Result<Grant> {
        let row = sqlx::query(select_grants!("AND a.id = $2"))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        read(&row.ok_or(missing(Thing::Access))?)
    }

    /// Lets somebody open an app, by hand or as the answer to their asking.
    pub(crate) async fn give(
        &mut self,
        by: &Acting,
        id: AccessId,
        app: &Ref<AppId>,
        to: &Holder<MembershipId, Ref<GroupId>>,
        role: Option<&Ref<RoleId>>,
    ) -> Result<Grant> {
        let app = self.app_here(app).await?;
        if app.serves.is_empty() {
            return Err(OrganizationFailure::NotOpenHere.into());
        }
        let role = match role {
            Some(role) => Some(self.app_role(app.name.id, role).await?),
            None => None,
        };
        let to = match to {
            Holder::Person(person) => {
                self.person_now(*person).await?;
                Holder::Person(*person)
            }
            Holder::Group(group) => Holder::Group(self.group(group).await?.id),
        };
        self.create_grant(id, app.name.id, &to, role.as_ref().map(|role| role.id))
            .await?;
        let grant = self.grant(id).await?;
        let event = Event::AccessGiven {
            app: app.name,
            to: grant.to.clone(),
            role: role.map(|role| role.name),
            by_app: None,
        };
        self.record(by.actor(), &event).await?;
        Ok(grant)
    }

    pub(crate) async fn create_grant(
        &mut self,
        id: AccessId,
        app: AppId,
        to: &Holder<MembershipId, GroupId>,
        role: Option<RoleId>,
    ) -> Result<()> {
        let (person, group) = match to {
            Holder::Person(person) => (Some(person.as_uuid()), None),
            Holder::Group(group) => (None, Some(group.as_uuid())),
        };
        sqlx::query(
            "INSERT INTO access (organization_id, id, app_id, membership_id, group_id, role_id)
            VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(app.as_uuid())
        .bind(person)
        .bind(group)
        .bind(role.map(RoleId::as_uuid))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// None when it is not there any more.
    pub(crate) async fn delete_grant(&mut self, id: AccessId) -> Result<Option<Ended>> {
        let ended = self.end_what_rests_on(Gives::Grant(id)).await?;
        let removed = sqlx::query("DELETE FROM access WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok((removed.rows_affected() == 1).then_some(ended))
    }
}
