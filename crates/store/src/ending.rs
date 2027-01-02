//! The end of an organization (refusal R53): its owner or whoever runs Hallkeep ends it, it is shut from that moment,
//! whoever runs Hallkeep can bring it back for 30 days, and then all that it had is removed, table by table.
//!
//! What keeps everybody out is not here. The scope asks for it ([`crate::scope`]), and the walls of whoever looks from
//! outside leave out what has ended (migration 0050).

use std::collections::HashSet;

use hallkeep_core::{
    Acting, AppChange, AppId, EndedOrganization, Event, Mention, OrganizationFailure,
    OrganizationId, Permission, Ref, Role, Through,
};
use sqlx::AssertSqlSafe;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{InOrganization, System, Tx};
use crate::tokens::Ended;

/// How many rows go at once, so that nobody waits for long behind it. Fewer where that takes too long.
const ROWS: i64 = 1000;
/// How many times that in one go of the upkeep, which has other things to do. The rest goes the next time.
const PORTIONS: u32 = 2000;

/// What an organization has, each table before those that its rows point to. With each the columns that say whose a
/// row is. What hangs on a sign-in to an app goes with it.
///
/// A new table has to be put here, and its own migration makes the policies that 0050 made for these: a test finds one
/// that is missing. If one were missing still, Postgres would not let the organization itself go.
const TABLES: &[(&str, &[&str])] = &[
    ("app_sessions", ITS_OWN),
    ("refresh_tokens", ITS_OWN),
    ("auth_codes", ITS_OWN),
    ("front_sessions", ITS_OWN),
    ("session_presence", ITS_OWN),
    ("session_proofs", ITS_OWN),
    ("jobs", ITS_OWN),
    ("access", ITS_OWN),
    ("access_lost", ITS_OWN),
    ("access_requests", ITS_OWN),
    ("app_access_taken", ITS_OWN),
    ("admissions", ITS_OWN),
    ("agent_sign_ins", ITS_OWN),
    ("agreements", ITS_OWN),
    ("app_accounts", ITS_OWN),
    ("accounts_once_known", ITS_OWN),
    ("app_offers", &["organization_id", "served_organization_id"]),
    ("app_person_ids", ITS_OWN),
    ("app_their_ids", ITS_OWN),
    ("approvals", ITS_OWN),
    ("apps_that_worked", ITS_OWN),
    ("created_once", ITS_OWN),
    ("customer_letters", ITS_OWN),
    ("customers_by_sign_up", ITS_OWN),
    ("departure_ticks", ITS_OWN),
    ("departure_apps", ITS_OWN),
    ("departures", ITS_OWN),
    ("domains", ITS_OWN),
    ("group_members", ITS_OWN),
    ("invitation_groups", ITS_OWN),
    ("invitations", ITS_OWN),
    ("kept_hosts", &["kept_for"]),
    ("key_apps", ITS_OWN),
    ("known_elsewhere", ITS_OWN),
    ("last_opened", ITS_OWN),
    ("last_told", ITS_OWN),
    ("leaving_dates", ITS_OWN),
    ("log_to_read", ITS_OWN),
    ("told_addresses", ITS_OWN),
    ("told_to_read", ITS_OWN),
    ("mail_settings", ITS_OWN),
    ("managed", ITS_OWN),
    ("membership_roles", ITS_OWN),
    ("moves", ITS_OWN),
    ("named_in_files", ITS_OWN),
    ("named_in_plans", ITS_OWN),
    ("known_files", ITS_OWN),
    ("not_told", ITS_OWN),
    ("plans", ITS_OWN),
    ("provisioning_steps", ITS_OWN),
    ("provisioning_previews", ITS_OWN),
    ("provisioning", ITS_OWN),
    ("saml_addresses", ITS_OWN),
    ("saml_names", ITS_OWN),
    ("saml_other_accounts", ITS_OWN),
    ("saml_person_ids", ITS_OWN),
    ("saml_requests", ITS_OWN),
    ("saml_apps_staying", ITS_OWN),
    ("saml_connections", ITS_OWN),
    ("saml_app_ids", ITS_OWN),
    ("saml_keys", ITS_OWN),
    ("oidc_connections", ITS_OWN),
    ("front_checks", ITS_OWN),
    ("subjects", ITS_OWN),
    ("outside_begun", ITS_OWN),
    ("outside_secrets", ITS_OWN),
    ("outside_people", ITS_OWN),
    ("taken_accounts", ITS_OWN),
    ("customer_logins", ITS_OWN),
    ("outside_certificates", ITS_OWN),
    ("outside_known_keys", ITS_OWN),
    ("saml_seen", ITS_OWN),
    ("outside_editions", ITS_OWN),
    ("outside_logins", ITS_OWN),
    ("groups", ITS_OWN),
    ("keys", ITS_OWN),
    ("memberships", ITS_OWN),
    ("agents", ITS_OWN),
    // Of the app that people signed up to. Where they went into this one, it goes on without it.
    ("sign_ups", ITS_OWN),
    (
        "app_organizations",
        &["organization_id", "served_organization_id"],
    ),
    ("said_to_be_one", ITS_OWN),
    ("roles", ITS_OWN),
    ("looks", ITS_OWN),
    ("pictures", ITS_OWN),
    ("apps", ITS_OWN),
];
const ITS_OWN: &[&str] = &["organization_id"];

/// Somebody of an organization that was brought back who may be one person with somebody who is new elsewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaybeTwoPeople {
    pub name: String,
    /// What they have here, and somebody else has shown since that they read the mail there.
    pub addresses: Vec<String>,
}

/// Only whoever is there in person: no key has this, whatever its role, and so no app's program either.
fn may_end(by: &Acting, role: Role) -> bool {
    matches!(by.through(), Through::Session { .. } | Through::Machine) && role == Role::Owner
}

impl Store {
    pub(crate) async fn end_by(&self, by: &Acting, name: &str) -> Result<EndedOrganization> {
        self.take_away(
            by,
            Permission::ChangeOrganization,
            |mut tx, taking| async move {
                if !may_end(by, taking.role()) {
                    return Err(OrganizationFailure::EndedByOwner.into());
                }
                let organization = tx.settings(None).await?.organization;
                if organization.name != name {
                    return Err(OrganizationFailure::EndsAnother.into());
                }
                // Each is turned off as always, so that whoever has it elsewhere is signed out of it as well, and
                // their organization reads it in its log.
                let off = AppChange {
                    enabled: Some(false),
                    ..AppChange::default()
                };
                let on = "SELECT id FROM apps WHERE organization_id = $1 AND disabled_at IS NULL ORDER BY id";
                let on: Vec<Uuid> = sqlx::query_scalar(on)
                    .bind(tx.organization())
                    .fetch_all(tx.connection())
                    .await?;
                // The database counts the 30 days, so it says when they begin.
                let now = tx.its_now().await?;
                let mut over = Ended::by_the_database();
                for app in on {
                    let app = Ref::Id(AppId::from_uuid(app));
                    (_, over) = tx
                        .change_app(Some(&taking), by, &app, None, &off, now)
                        .await?;
                }
                let event = Event::OrganizationEnded {
                    organization: organization.clone(),
                };
                tx.record(by.actor(), &event).await?;
                let ended_at = sqlx::query_scalar(
                    "INSERT INTO organization_ends (organization_id, ended_at) VALUES ($1, $2)
                    RETURNING ended_at",
                )
                .bind(tx.organization())
                .bind(now)
                .fetch_one(tx.connection())
                .await?;
                let ended = EndedOrganization {
                    organization,
                    ended_at,
                };
                Ok((tx, ended, over))
            },
        )
        .await
    }

    /// How many other organizations have an app of this one that is on, and would lose it with its end.
    pub async fn who_loses_apps_with(&self, by: &Acting) -> Result<usize> {
        self.read(by, |mut tx| async move {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(DISTINCT o.served_organization_id) FROM app_organizations o
                JOIN apps a ON a.id = o.app_id AND a.disabled_at IS NULL
                WHERE o.organization_id = $1 AND o.served_organization_id <> $1",
            )
            .bind(tx.organization())
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, usize::try_from(count).unwrap_or_default()))
        })
        .await
    }

    /// Those that have ended and are there still, for whoever is at the machine itself.
    pub async fn ended_organizations(&self) -> Result<Vec<EndedOrganization>> {
        self.system(System::Operator, |mut tx| async move {
            let ends: Vec<(Uuid, OffsetDateTime)> = sqlx::query_as(
                "SELECT organization_id, ended_at FROM organization_ends WHERE taken_back_at IS NULL
                ORDER BY ended_at, organization_id",
            )
            .fetch_all(tx.connection())
            .await?;
            let (mut tx, mut all) = (tx.anywhere(), Vec::new());
            for (id, ended_at) in ends {
                let id = OrganizationId::from_uuid(id);
                let mut there = tx.in_one_that_may_have_ended(id).await?;
                all.push(EndedOrganization {
                    organization: there.settings(None).await?.organization,
                    ended_at,
                });
                tx = there.anywhere();
            }
            Ok((tx, all))
        })
        .await
    }

    /// Takes the end of an organization back, by the word of whoever is at the machine. Its apps that were on are on
    /// again. Nobody is signed in to one by what they had before. None when it has not ended, or too long ago.
    pub async fn bring_back(&self, by: &Acting) -> Result<Option<Mention<OrganizationId>>> {
        let id = by.organization();
        if by.through() != Through::Machine {
            return Err(OrganizationFailure::EndedByOwner.into());
        }
        self.system(System::Operator, |mut tx| async move {
            let ended_at: Option<OffsetDateTime> = sqlx::query_scalar(
                "UPDATE organization_ends SET taken_back_at = now()
                WHERE organization_id = $1 AND taken_back_at IS NULL
                    AND ended_at > now() - interval '30 days' RETURNING ended_at",
            )
            .bind(id.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let Some(ended_at) = ended_at else {
                return Ok((tx.anywhere(), None));
            };
            let mut tx = tx.in_organization(id).await?;
            tx.hold().await?;
            let organization = tx.settings(None).await?.organization;
            let event = Event::OrganizationBroughtBack {
                organization: organization.clone(),
            };
            tx.record(by.actor(), &event).await?;
            tx.turn_on_again(by, ended_at).await?;
            Ok((tx.anywhere(), Some(organization)))
        })
        .await
    }

    /// Who of an organization that is back has an address of which somebody else has shown since its end that they
    /// read the mail there. Often both are one person, who belonged nowhere else and began anew elsewhere. But
    /// whether the one here ever read that mail is not known: what was only typed looks the same as what was lost.
    ///
    /// Only for whoever is at the machine, who can read whose an address is already. It tells of people elsewhere, so
    /// nothing that an organization asks for may call it: a test holds that.
    pub async fn who_may_be_two_people(
        &self,
        id: OrganizationId,
        ended_at: OffsetDateTime,
    ) -> Result<Vec<MaybeTwoPeople>> {
        self.system(System::Operator, |mut tx| async move {
            let all: Vec<(String, Vec<String>)> = sqlx::query_as(
                "SELECT m.name::text, array_agg(e.address::text ORDER BY e.address_key)
                FROM memberships m JOIN person_emails e ON e.person_id = m.person_id
                WHERE m.organization_id = $1 AND m.ended_at IS NULL AND e.given_up_at IS NULL
                    AND EXISTS (SELECT FROM person_emails o WHERE o.address_key = e.address_key
                        AND o.person_id <> e.person_id AND o.verified_at >= $2)
                GROUP BY m.id, m.name ORDER BY m.name, m.id",
            )
            .bind(id.as_uuid())
            .bind(ended_at)
            .fetch_all(tx.connection())
            .await?;
            let all = all.into_iter();
            let all = all.map(|(name, addresses)| MaybeTwoPeople { name, addresses });
            Ok((tx, all.collect()))
        })
        .await
    }

    /// Removes what organizations had that ended more than 30 days ago, and says which are gone now. What goes wrong
    /// in one is told after the others had their turn.
    pub async fn remove_ended(&self) -> Result<Vec<OrganizationId>> {
        self.remove_ended_within(PORTIONS).await
    }

    async fn remove_ended_within(&self, mut portions: u32) -> Result<Vec<OrganizationId>> {
        let over = self.system(System::Removal, |mut tx| async move {
            let over: Vec<Uuid> = sqlx::query_scalar(
                "SELECT organization_id FROM organization_ends
                WHERE taken_back_at IS NULL AND is_to_be_removed(organization_id) ORDER BY ended_at",
            )
            .fetch_all(tx.connection())
            .await?;
            Ok((tx, over))
        });
        let (mut gone, mut failed) = (Vec::new(), None);
        for id in over.await? {
            match self.remove_one(id, &mut portions).await {
                Ok(true) => gone.push(OrganizationId::from_uuid(id)),
                Ok(false) => break,
                Err(error) => _ = failed.get_or_insert(error),
            }
        }
        match failed {
            // What is gone already is not said again, so it is said here.
            Some(error) => {
                for id in &gone {
                    tracing::info!(organization = %id, "an organization that had ended was removed");
                }
                Err(error)
            }
            None => Ok(gone),
        }
    }

    /// Whether all of it is gone. It is not once `portions` are used up.
    async fn remove_one(&self, id: Uuid, portions: &mut u32) -> Result<bool> {
        let forget = "UPDATE memberships SET changed_by_membership = NULL, changed_by_agent = NULL
            WHERE ctid = ANY (ARRAY(SELECT ctid FROM memberships WHERE organization_id = $1
                AND num_nonnulls(changed_by_membership, changed_by_agent) > 0 LIMIT $2))";
        let log = "SELECT remove_audit_log_of_ended($1, $2)";
        let tables = TABLES.iter().map(|(table, whose)| {
            let is_its: Vec<_> = whose.iter().map(|one| format!("{one} = $1")).collect();
            format!(
                "DELETE FROM {table} WHERE ctid = ANY (ARRAY(
                    SELECT ctid FROM {table} WHERE {} LIMIT $2))",
                is_its.join(" OR ")
            )
        });
        let organization = "DELETE FROM organizations WHERE id = $1 AND $2 > 0".to_owned();
        for sql in std::iter::once(forget.to_owned())
            .chain(tables)
            .chain([log.to_owned(), organization])
        {
            let mut rows = ROWS;
            loop {
                let Some(left) = portions.checked_sub(1) else {
                    return Ok(false);
                };
                *portions = left;
                let sql = &sql;
                let is_log = sql == log;
                let some = self.system(System::Removal, |mut tx| async move {
                    // Two copies take turns, each with a look of its own afterwards. Otherwise one finds the rows
                    // gone that it chose, takes that for the end of the table, and fails at a later one.
                    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('removes ' || $1::uuid::text, 0))")
                        .bind(id)
                        .execute(tx.connection())
                        .await?;
                    let some = if is_log {
                        let some: i64 = sqlx::query_scalar(AssertSqlSafe(sql.clone()))
                            .bind(id)
                            .bind(rows)
                            .fetch_one(tx.connection())
                            .await?;
                        some.unsigned_abs()
                    } else {
                        let done = sqlx::query(AssertSqlSafe(sql.clone()))
                            .bind(id)
                            .bind(rows)
                            .execute(tx.connection())
                            .await?;
                        done.rows_affected()
                    };
                    Ok((tx, some))
                });
                match some.await {
                    Ok(0) => break,
                    Ok(_) => (),
                    // Rather slowly than never.
                    Err(Error::TooLong) if rows > 1 => rows /= 10,
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(true)
    }
}

impl<S> Tx<S> {
    /// Which of these have ended. Every scope may ask this, about an id that it has.
    pub(crate) async fn ended_among(&mut self, organizations: &[Uuid]) -> Result<HashSet<Uuid>> {
        let ended: Vec<Uuid> = sqlx::query_scalar(
            "SELECT organization_id FROM organization_ends
            WHERE organization_id = ANY ($1) AND taken_back_at IS NULL",
        )
        .bind(organizations)
        .fetch_all(self.connection())
        .await?;
        Ok(ended.into_iter().collect())
    }
}

impl Tx<InOrganization> {
    /// When this began, by the database's clock.
    async fn its_now(&mut self) -> Result<OffsetDateTime> {
        let now = sqlx::query_scalar("SELECT now()");
        Ok(now.fetch_one(self.connection()).await?)
    }

    /// The apps that were turned off by its end, and none that somebody had turned off before.
    async fn turn_on_again(&mut self, by: &Acting, ended_at: OffsetDateTime) -> Result<()> {
        let now = self.its_now().await?;
        let on = AppChange {
            enabled: Some(true),
            ..AppChange::default()
        };
        let off = "SELECT id FROM apps WHERE organization_id = $1 AND disabled_at = $2 ORDER BY id";
        let off: Vec<Uuid> = sqlx::query_scalar(off)
            .bind(self.organization())
            .bind(ended_at)
            .fetch_all(self.connection())
            .await?;
        for app in off {
            let app = Ref::Id(AppId::from_uuid(app));
            let (_, _over) = self.change_app(None, by, &app, None, &on, now).await?;
        }
        Ok(())
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let becomes = "SET session_replication_role = replica;
        UPDATE membership_roles SET role_id = ";
    let becomes = format!(
        "{becomes}'{}' WHERE membership_id = '{}'",
        walk.side.roles.owner.as_uuid(),
        walk.side.admin.membership
    );
    walk.prepare(becomes).await;
    let name = "SELECT name FROM organizations WHERE id = ";
    let name = format!("{name}'{}'", walk.side.organization);
    let name = walk.fixture.database.value(name).await;
    let done = walk.store.end_by(walk.by, &name);
    let done = done.await;
    walk.did("end_by", done).await;
}

#[cfg(test)]
mod tests;
