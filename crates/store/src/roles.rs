//! Who holds which role inside Hallkeep, and the end of a membership. Every change is judged by
//! `core` from rows read in its own transaction, while no other such change can happen in the
//! organization. So of two owners who remove each other at once, one is refused.

use std::collections::BTreeSet;

use hallkeep_core::{
    Acting, Actor, Event, MembershipId, Named, NotAllowed, PersonId, Role, RoleChange, Standing,
};
use sqlx::Row;
use time::OffsetDateTime;

use crate::access::role;
use crate::error::{Error, Result};
use crate::scope::{InOrganization, Tx};

/// The member that a change is about.
struct Whom {
    name: Named<MembershipId>,
    person: PersonId,
    held: BTreeSet<Role>,
}

impl Tx<InOrganization> {
    pub async fn give_role(
        &mut self,
        by: &Acting,
        to: MembershipId,
        role: Role,
        now: OffsetDateTime,
    ) -> Result<()> {
        let whom = self.may_change(by, to, RoleChange::Give(role), now).await?;
        let given = sqlx::query(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            SELECT organization_id, $2, id FROM roles
            WHERE organization_id = $1 AND app_id IS NULL AND key = $3",
        )
        .bind(self.organization())
        .bind(to.as_uuid())
        .bind(role.as_str())
        .execute(self.connection())
        .await?;
        let to = whom.name;
        self.done(given.rows_affected(), by, &Event::RoleGiven { to, role })
            .await
    }

    pub async fn take_role(
        &mut self,
        by: &Acting,
        from: MembershipId,
        role: Role,
        now: OffsetDateTime,
    ) -> Result<()> {
        let whom = self
            .may_change(by, from, RoleChange::Take(role), now)
            .await?;
        let taken = sqlx::query(
            "DELETE FROM membership_roles h USING roles r
            WHERE h.organization_id = $1 AND h.membership_id = $2
                AND r.organization_id = $1 AND r.id = h.role_id AND r.key = $3",
        )
        .bind(self.organization())
        .bind(from.as_uuid())
        .bind(role.as_str())
        .execute(self.connection())
        .await?;
        let from = whom.name;
        self.done(taken.rows_affected(), by, &Event::RoleTaken { from, role })
            .await
    }

    /// Ends a membership with all that rests on it: the sign-ins to apps, their codes and refresh
    /// tokens, and the sessions of someone who belongs to no other organization. The organization is
    /// not told whether there were others.
    ///
    /// Roles, groups and access go too, so that someone who comes back begins with nothing.
    pub async fn end_membership(
        mut self,
        by: &Acting,
        id: MembershipId,
        now: OffsetDateTime,
    ) -> Result<Self> {
        let whom = self.may_change(by, id, RoleChange::End, now).await?;
        for sql in [
            "UPDATE memberships SET ended_at = $3 WHERE organization_id = $1 AND id = $2",
            "UPDATE app_sessions SET ended_at = $3
            WHERE organization_id = $1 AND membership_id = $2 AND ended_at IS NULL",
            "UPDATE auth_codes SET used_at = $3
            WHERE organization_id = $1 AND used_at IS NULL AND app_session_id IN (
                SELECT id FROM app_sessions WHERE organization_id = $1 AND membership_id = $2)",
            "UPDATE refresh_tokens SET revoked_at = $3
            WHERE organization_id = $1 AND revoked_at IS NULL AND app_session_id IN (
                SELECT id FROM app_sessions WHERE organization_id = $1 AND membership_id = $2)",
        ] {
            sqlx::query(sql)
                .bind(self.organization())
                .bind(id.as_uuid())
                .bind(now)
                .execute(self.connection())
                .await?;
        }
        for sql in [
            "DELETE FROM membership_roles WHERE organization_id = $1 AND membership_id = $2",
            "DELETE FROM group_members WHERE organization_id = $1 AND membership_id = $2",
            "DELETE FROM access WHERE organization_id = $1 AND membership_id = $2",
        ] {
            sqlx::query(sql)
                .bind(self.organization())
                .bind(id.as_uuid())
                .execute(self.connection())
                .await?;
        }
        let event = Event::MembershipEnded {
            member: whom.name,
            roles: whom.held,
        };
        self.record(by.actor(), &event).await?;

        let mut tx = self.as_person(whom.person).await?;
        tx.end_sessions_without_membership(now).await?;
        tx.in_organization(by.organization()).await
    }

    /// Holds back every other change of this kind in the organization, reads who stands where, and
    /// lets `core` judge.
    async fn may_change(
        &mut self,
        by: &Acting,
        id: MembershipId,
        change: RoleChange,
        now: OffsetDateTime,
    ) -> Result<Whom> {
        let organization = self.organization();
        if by.organization().as_uuid() != organization {
            return Err(NotAllowed::Permission.into());
        }
        sqlx::query("SELECT FROM organizations WHERE id = $1 FOR NO KEY UPDATE")
            .bind(organization)
            .execute(self.connection())
            .await?;

        let by = match by.actor() {
            Actor::Person(id) => self.member(id).await?.map(|by| {
                let highest = by.held.last().copied();
                highest.unwrap_or(Role::Member)
            }),
            Actor::Agent(id) => {
                let key = self.key_row(id).await?;
                key.and_then(|key| key.role_at(now))
            }
            Actor::Operator => Some(by.role()),
            Actor::System => None,
        };
        // Whoever may not change anything learns nothing about who is here.
        let standing = Standing {
            by,
            held: BTreeSet::new(),
            other_owner: true,
        };
        standing.allows(RoleChange::Give(Role::Member))?;

        let whom = self.member(id).await?.ok_or(Error::Reference)?;
        let other_owner = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                JOIN memberships m
                    ON m.organization_id = h.organization_id AND m.id = h.membership_id
                WHERE h.organization_id = $1 AND h.membership_id <> $2
                    AND r.key = 'owner' AND m.ended_at IS NULL)",
        )
        .bind(organization)
        .bind(id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let standing = Standing {
            held: whom.held.clone(),
            other_owner,
            ..standing
        };
        standing.allows(change)?;
        Ok(whom)
    }

    /// Someone whose membership here has not ended.
    async fn member(&mut self, id: MembershipId) -> Result<Option<Whom>> {
        let row = sqlx::query(
            "SELECT m.name::text, m.person_id, ARRAY(
                SELECT r.key::text FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = m.organization_id AND h.membership_id = m.id) AS held
            FROM memberships m
            WHERE m.organization_id = $1 AND m.id = $2 AND m.ended_at IS NULL",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let held: Vec<String> = row.try_get("held")?;
        Ok(Some(Whom {
            name: Named {
                id,
                name: row.try_get("name")?,
            },
            person: PersonId::from_uuid(row.try_get("person_id")?),
            held: held
                .iter()
                .map(|name| role(name))
                .collect::<Result<_, _>>()?,
        }))
    }

    async fn done(&mut self, rows: u64, by: &Acting, event: &Event) -> Result<()> {
        if rows == 0 {
            return Err(Error::Reference);
        }
        self.record(by.actor(), event).await
    }
}
