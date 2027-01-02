//! What is left to look at after the database was restored, until an owner says that it is done (ticket 53, refusal
//! R76). Both stand in the organization's own log, the restore and the owner's word, so there is no table for it. It is
//! said for as long as the log keeps the restore, and no longer.

use hallkeep_core::{
    Acting, AfterRestore, CameAlong, Event, OrganizationFailure, Permission, Role, Through,
    ToLookThrough,
};
use time::OffsetDateTime;

use crate::Store;
use crate::error::Result;
use crate::scope::{InOrganization, Tx};

/// What is so now: whether anything signs for SAML, an app has SAML, an outside login is on, an agent has no key that
/// works, and an app waits for a yes to work in its accounts.
type There = (bool, bool, bool, bool, bool);

impl AfterRestore for Store {
    async fn to_look_through(&self, by: &Acting) -> Result<Option<ToLookThrough>> {
        self.read(by, |mut tx| async move {
            let Some((restored_at, known_until, said_until)) = tx.restored_and_not_done().await? else {
                return Ok((tx, None));
            };
            let (signs, saml, outside, agents, accounts): There = sqlx::query_as(
                "SELECT EXISTS (SELECT FROM saml_keys WHERE organization_id = $1 AND signs),
                    EXISTS (SELECT FROM saml_connections WHERE organization_id = $1),
                    EXISTS (SELECT FROM outside_logins WHERE organization_id = $1 AND disabled_at IS NULL),
                    EXISTS (SELECT FROM agents a WHERE a.organization_id = $1 AND a.ended_at IS NULL
                        AND NOT EXISTS (SELECT FROM keys k WHERE k.organization_id = $1 AND k.agent_id = a.id
                            AND k.ended_at IS NULL AND k.expires_at > now())),
                    EXISTS (SELECT FROM provisioning WHERE organization_id = $1 AND agreed_at IS NULL)",
            )
            .bind(tx.organization())
            .fetch_one(tx.connection())
            .await?;
            let is_there = |one: &CameAlong| match one {
                CameAlong::SamlCertificate => signs,
                CameAlong::SamlNames => saml,
                CameAlong::OutsideLogins => outside,
                CameAlong::Agents => agents,
                CameAlong::Accounts => accounts,
                _ => true,
            };
            let found = ToLookThrough {
                restored_at,
                known_until,
                said_until,
                items: CameAlong::ALL.into_iter().filter(is_there).collect(),
            };
            Ok((tx, Some(found)))
        })
        .await
    }

    async fn looked_through(&self, by: &Acting) -> Result<()> {
        self.change(
            by,
            Permission::ChangeOrganization,
            |mut tx, judged| async move {
                let is_there = matches!(by.through(), Through::Session { .. });
                if !is_there || judged.role() != Role::Owner {
                    return Err(OrganizationFailure::RestoreDoneByOwner.into());
                }
                if tx.restored_and_not_done().await?.is_some() {
                    tx.record(by.actor(), &Event::RestoreLookedThrough).await?;
                }
                Ok((tx, ()))
            },
        )
        .await
    }
}

impl Tx<InOrganization> {
    /// When the database was restored, the newest thing that the backup knew of, and when the log lets go of it.
    async fn restored_and_not_done(
        &mut self,
    ) -> Result<Option<(OffsetDateTime, Option<OffsetDateTime>, OffsetDateTime)>> {
        let last: Option<(String, OffsetDateTime, Option<OffsetDateTime>, OffsetDateTime)> = sqlx::query_as(
            "SELECT kind, at, (details ->> 'known_until')::timestamptz, at + (now() - audit_kept_since($1))
            FROM audit_log
            WHERE organization_id = $1 AND kind IN ('database_restored', 'restore_looked_through')
            ORDER BY at DESC, id DESC LIMIT 1",
        )
        .bind(self.organization())
        .fetch_optional(self.connection())
        .await?;
        Ok(last
            .filter(|(kind, ..)| kind == "database_restored")
            .map(|(_, at, known, until)| (at, known, until)))
    }
}

/// Its share of [`crate::changes::every_change`], as an owner.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let was = format!(
        "INSERT INTO audit_log (id, organization_id, kind, actor)
            VALUES (gen_random_uuid(), '{}', 'database_restored', 'operator');
        SET session_replication_role = replica;
        UPDATE membership_roles SET role_id = '{}' WHERE membership_id = '{}'",
        walk.side.organization,
        walk.side.roles.owner.as_uuid(),
        walk.side.admin.membership
    );
    walk.prepare(was).await;
    let done = walk.store.looked_through(walk.by).await;
    walk.did("looked_through", done).await;
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Management, NewKey, Organizations, decide_key};
    use time::Duration;

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::inside;
    use crate::testing::Fixture;

    /// Refusal R76: an admin, an agent with an owner's key and whoever runs Hallkeep do not say that it is done, and an
    /// owner says it for their own organization alone.
    #[tokio::test]
    async fn only_an_owner_who_is_there_says_that_it_is_done() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (at_a, at_b) = (
            Acting::operator(a.organization),
            Acting::operator(b.organization),
        );
        assert_eq!(store.to_look_through(&at_a).await.unwrap(), None);
        let now = OffsetDateTime::now_utc();
        for side in [a, b] {
            let was = format!(
                "INSERT INTO audit_log (id, organization_id, kind, actor, at, details)
                VALUES (gen_random_uuid(), '{}', 'database_restored', 'operator', now() - interval '1 hour',
                    '{{\"known_until\": \"1970-01-01T00:00:00Z\"}}')",
                side.organization
            );
            fixture.database.run(was).await;
        }
        let found = store.to_look_through(&at_a).await.unwrap().unwrap();
        assert_eq!(found.known_until, Some(OffsetDateTime::UNIX_EPOCH));
        assert_eq!(found.items[0], CameAlong::People);
        let days = "SELECT audit_retention_days FROM organizations WHERE id = ";
        let days = fixture
            .database
            .value(format!("{days}'{}'", a.organization));
        let days: i64 = days.await.parse().unwrap();
        assert_eq!(found.said_until - found.restored_at, Duration::days(days));

        let by_owner = || Err(Error::from(OrganizationFailure::RestoreDoneByOwner));
        let key = NewKey {
            agent: "owners-agent".to_owned(),
            role: Some(Role::Owner),
            read_only: false,
            apps: None,
            expires_at: now + Duration::DAY,
            hash: [9; 32],
            may_end_sooner: true,
        };
        store.add_key(&at_a, &key, None, now).await.unwrap();
        let agent = decide_key(store, [9; 32], now).await.unwrap().unwrap();
        fixture.agents_need_no_approval().await;
        let admin = inside(store, a, &a.admin).await;
        for by in [&agent, &admin, &at_a] {
            assert_eq!(store.looked_through(by).await, by_owner());
        }
        assert!(store.to_look_through(&at_a).await.unwrap().is_some());

        let given = store.give_role(&at_a, a.shared.membership, Role::Owner);
        given.await.unwrap();
        let owner = inside(store, a, &a.shared).await;

        // Agents are on the list while one of them has no key that works, and one that ran out is none.
        let agents = async || {
            let found = store.to_look_through(&at_a).await.unwrap().unwrap();
            found.items.contains(&CameAlong::Agents)
        };
        let all = format!(
            "SET session_replication_role = replica;
            UPDATE agents SET ended_at = now() WHERE organization_id = '{0}' AND name <> 'owners-agent';
            UPDATE keys SET ended_at = NULL, expires_at = now() + interval '1 day' WHERE organization_id = '{0}'",
            a.organization
        );
        fixture.database.run(all).await;
        assert!(!agents().await);
        let ran_out = "SET session_replication_role = replica;
            UPDATE keys SET created_at = now() - interval '2 days', expires_at = now() - interval '1 day'";
        fixture.database.run(ran_out).await;
        assert!(agents().await);
        // Twice, as from two open pages.
        for _ in 0..2 {
            store.looked_through(&owner).await.unwrap();
        }
        assert_eq!(store.to_look_through(&at_a).await.unwrap(), None);
        assert!(store.to_look_through(&at_b).await.unwrap().is_some());
        let said = "SELECT count(*) FROM audit_log WHERE kind = 'restore_looked_through'";
        assert_eq!(fixture.database.value(said).await, "1");
    }
}
