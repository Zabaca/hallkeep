//! People as their organization knows them, which is by their memberships, and whoever is asking.

use hallkeep_core::{
    Actor, GroupId, Listed, Member, MemberFilter, MembershipId, Mention, Named, OrganizationId,
    Page, Role, Thing, Whoami,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use uuid::Uuid;

use crate::access::role;
use crate::error::Result;
use crate::manage::{listed, mention, missing, rows_of};
use crate::scope::{AsPerson, InOrganization, Tx};

/// $1 is the organization.
macro_rules! select_members {
    ($rest:literal) => {
        concat!(
            "SELECT m.id, m.name::text, m.address::text, m.external_id, m.created_at, m.ended_at,
                ARRAY(
                    SELECT r.key::text FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                ) AS roles,
                (SELECT coalesce(jsonb_agg(jsonb_build_array(g.id, g.name, g.title)
                        ORDER BY g.name), '[]')
                    FROM group_members i
                    JOIN groups g ON g.organization_id = i.organization_id AND g.id = i.group_id
                    WHERE i.organization_id = m.organization_id AND i.membership_id = m.id
                ) AS groups
            FROM memberships m WHERE m.organization_id = $1 ",
            $rest
        )
    };
}

fn read(row: &PgRow) -> Result<Member> {
    let roles: Vec<String> = row.try_get("roles")?;
    let Json(groups): Json<Vec<(Uuid, String, String)>> = row.try_get("groups")?;
    let group = |(id, name, title)| Mention {
        id: GroupId::from_uuid(id),
        name,
        title,
    };
    Ok(Member {
        id: MembershipId::from_uuid(row.try_get("id")?),
        name: row.try_get("name")?,
        address: row.try_get("address")?,
        external_id: row.try_get("external_id")?,
        roles: roles
            .iter()
            .map(|name| role(name))
            .collect::<Result<_, _>>()?,
        groups: groups.into_iter().map(group).collect(),
        created_at: row.try_get("created_at")?,
        ended_at: row.try_get("ended_at")?,
    })
}

const ORGANIZATION: [&str; 3] = ["id", "name", "title"];

impl Tx<InOrganization> {
    pub(crate) async fn people(
        &mut self,
        filter: &MemberFilter,
        page: Page<MembershipId>,
    ) -> Result<Listed<Member>> {
        let rows = sqlx::query(select_members!(
            "AND ($2::uuid IS NULL OR m.id > $2)
            AND ($4::text IS NULL OR lower(m.address COLLATE \"C\") = lower($4 COLLATE \"C\"))
            AND ($5::uuid IS NULL OR EXISTS (SELECT FROM group_members i
                WHERE i.organization_id = $1 AND i.group_id = $5 AND i.membership_id = m.id))
            AND ($6 OR m.ended_at IS NULL)
            ORDER BY m.id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(MembershipId::as_uuid))
        .bind(rows_of(page))
        .bind(&filter.address)
        .bind(filter.group.map(GroupId::as_uuid))
        .bind(filter.ended)
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read)
    }

    /// Also someone whose membership has ended.
    pub(crate) async fn person_here(&mut self, id: MembershipId) -> Result<Member> {
        let row = sqlx::query(select_members!("AND m.id = $2"))
            .bind(self.organization())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        read(&row.ok_or(missing(Thing::Person))?)
    }

    /// Someone whose membership has not ended.
    pub(crate) async fn person_now(&mut self, id: MembershipId) -> Result<Named<MembershipId>> {
        let person = self.person_here(id).await?;
        if person.ended_at.is_some() {
            return Err(missing(Thing::Person));
        }
        Ok(Named {
            id,
            name: person.name,
        })
    }

    /// The highest role of a member. None when their membership has ended.
    pub(crate) async fn role_of_member(&mut self, id: MembershipId) -> Result<Option<Role>> {
        let held: Option<Vec<String>> = sqlx::query_scalar(
            "SELECT ARRAY(
                SELECT r.key::text FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = m.organization_id AND h.membership_id = m.id)
            FROM memberships m
            WHERE m.organization_id = $1 AND m.id = $2 AND m.ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(held) = held else { return Ok(None) };
        let roles: Vec<Role> = held
            .iter()
            .map(|name| role(name))
            .collect::<Result<_, _>>()?;
        Ok(Some(roles.into_iter().max().unwrap_or(Role::Member)))
    }

    pub(crate) async fn whoami(&mut self, actor: Actor) -> Result<Whoami> {
        let organization =
            sqlx::query("SELECT id, name::text, title::text FROM organizations WHERE id = $1")
                .bind(self.organization())
                .fetch_one(self.connection())
                .await?;
        let organization = mention(&organization, ORGANIZATION, OrganizationId::from_uuid)?;
        let (sql, id) = match actor {
            Actor::Person(id) => (
                "SELECT name::text FROM memberships WHERE organization_id = $1 AND id = $2",
                id.as_uuid(),
            ),
            Actor::Agent(id) => (
                "SELECT name::text FROM agents WHERE organization_id = $1 AND id = $2",
                id.as_uuid(),
            ),
            Actor::Operator | Actor::System => {
                return Ok(Whoami {
                    organization,
                    name: "Hallkeep".to_owned(),
                });
            }
        };
        let name = sqlx::query_scalar(sql)
            .bind(self.organization())
            .bind(id)
            .fetch_one(self.connection())
            .await?;
        Ok(Whoami { organization, name })
    }
}

impl Tx<AsPerson> {
    /// Those the person belongs to now.
    pub(crate) async fn organizations(&mut self) -> Result<Vec<Mention<OrganizationId>>> {
        let rows = sqlx::query(
            "SELECT o.id, o.name::text, o.title::text FROM organizations o
            JOIN memberships m ON m.organization_id = o.id
            WHERE m.person_id = $1 AND m.ended_at IS NULL ORDER BY o.name",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        rows.iter()
            .map(|row| mention(row, ORGANIZATION, OrganizationId::from_uuid))
            .collect()
    }
}
