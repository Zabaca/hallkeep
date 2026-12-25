//! What waits for a person's word, and the end of an agent (ticket 17).

use hallkeep_core::{
    Acting, AgentId, Approvals, Event, KeyId, KeysOf, Named, NotAllowed, Permission, Role,
};
use sqlx::Row;
use time::OffsetDateTime;

use crate::Store;
use crate::error::Result;
use crate::manage::role_in;
use crate::scope::{InOrganization, Tx};

impl Tx<InOrganization> {
    /// The keys that work, with their agents and the roles of those.
    async fn keys_of(
        &mut self,
        whose: KeysOf,
        now: OffsetDateTime,
    ) -> Result<Vec<(KeyId, Named<AgentId>, Role)>> {
        let person = match whose {
            KeysOf::Organization => None,
            KeysOf::Person(id) => {
                // So that one that is not there is not taken for one without keys. Who has left may
                // have made some.
                self.person_here(id).await?;
                Some(id.as_uuid())
            }
        };
        // One that has ended still says who made those that came from it.
        let rows = sqlx::query(
            "WITH RECURSIVE theirs AS (
                SELECT id, agent_id FROM keys
                WHERE organization_id = $1 AND ($2::uuid IS NULL OR made_by_membership = $2)
                UNION
                SELECT k.id, k.agent_id FROM keys k JOIN theirs t ON k.made_by_agent = t.agent_id
                WHERE k.organization_id = $1)
            SELECT k.id, k.agent_id, a.name::text AS agent_name, r.key::text AS role
            FROM keys k JOIN theirs USING (id)
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE k.organization_id = $1 AND k.ended_at IS NULL AND k.expires_at > $3
            ORDER BY k.id",
        )
        .bind(self.organization())
        .bind(person)
        .bind(now)
        .fetch_all(self.connection())
        .await?;
        let keys = rows.iter().map(|row| {
            let agent = Named {
                id: AgentId::from_uuid(row.try_get("agent_id")?),
                name: row.try_get("agent_name")?,
            };
            let key = KeyId::from_uuid(row.try_get("id")?);
            Ok((key, agent, role_in(row, "role")?))
        });
        keys.collect()
    }
}

impl Approvals for Store {
    async fn end_keys(
        &self,
        by: &Acting,
        whose: KeysOf,
        now: OffsetDateTime,
    ) -> Result<Vec<KeyId>> {
        self.take_away(by, Permission::ManageAgents, |mut tx, own| async move {
            let keys = tx.keys_of(whose, now).await?;
            if keys.iter().any(|(_, _, role)| !own.reaches(*role)) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            let mut ended = Vec::with_capacity(keys.len());
            for (key, agent, _) in keys {
                if tx.mark_key_ended(key, now).await? {
                    let event = Event::KeyEnded { agent, key };
                    tx.record(by.actor(), &event).await?;
                    ended.push(key);
                }
            }
            Ok((tx, ended))
        })
        .await
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let now = OffsetDateTime::now_utc();
    let ended = walk.store.end_keys(walk.by, KeysOf::Organization, now);
    walk.did("end_keys", ended.await).await;
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Made, Management, MembershipId, NewKey, decide_key};

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::inside;
    use crate::testing::Fixture;

    #[tokio::test]
    async fn all_keys_of_a_person_or_an_organization_end_in_one_step() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let now = OffsetDateTime::now_utc();
        let owner = Acting::operator(a.organization);
        let admin = inside(store, a, &a.admin).await;
        let make = async |by: &Acting, agent: &str, number: u8| {
            let key = NewKey {
                agent: agent.to_owned(),
                role: Some(Role::Admin),
                expires_at: now + time::Duration::DAY,
                hash: [number; 32],
                may_end_sooner: false,
            };
            match store.add_key(by, &key, None, now).await.unwrap() {
                Made::Now(key) | Made::Before(key) => key.id,
            }
        };
        let with = async |number: u8| {
            let acting = decide_key(store, [number; 32], now).await.unwrap();
            acting.map_err(|refused| refused.to_string())
        };
        // The admin's, one made with it, and one made with that.
        let first = make(&admin, "one", 101).await;
        let second = make(&with(101).await.unwrap(), "two", 102).await;
        store.end_key(&owner, first, now).await.unwrap();
        let third = make(&with(102).await.unwrap(), "three", 103).await;
        let another = make(&owner, "four", 104).await;

        let nobody = store.end_keys(&owner, KeysOf::Person(MembershipId::new()), now);
        assert!(nobody.await.is_err());
        let theirs = KeysOf::Person(a.admin.membership);
        let ended = store.end_keys(&owner, theirs, now).await;
        assert_eq!(ended, Ok(vec![second, third]));
        assert!(with(102).await.is_err() && with(103).await.is_err());
        assert_eq!(store.end_keys(&owner, theirs, now).await, Ok(vec![]));

        // Nothing ends when one is above whoever asks.
        let above = "UPDATE agents SET role_id = (SELECT id FROM roles r
            WHERE r.organization_id = agents.organization_id AND app_id IS NULL AND key = 'owner')
            WHERE name = 'four'";
        fixture.database.run(above).await;
        let refused = store.end_keys(&admin, KeysOf::Organization, now).await;
        assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::AboveOwnRole)));
        assert!(with(104).await.is_ok());
        // Also the one that asks.
        let by = with(104).await.unwrap();
        let ended = store
            .end_keys(&by, KeysOf::Organization, now)
            .await
            .unwrap();
        assert!(ended.contains(&another) && ended.len() == 2, "{ended:?}");
        assert!(with(104).await.is_err());
        let refused = store.end_keys(&by, KeysOf::Organization, now).await;
        assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::Permission)));

        let working = "SELECT count(*) FROM keys WHERE ended_at IS NULL AND organization_id = ";
        let working = async |id| fixture.database.value(format!("{working}'{id}'")).await;
        assert_eq!(working(a.organization).await, "0");
        assert_eq!(working(b.organization).await, "1");
        let noted = "SELECT count(*) FROM audit_log WHERE kind = 'key_ended'";
        assert_eq!(fixture.database.value(noted).await, "5");
    }
}
