//! What waits for a person's word, and the end of an agent (ticket 17).

use hallkeep_core::{
    Acting, Actor, AgentId, Approvals, Event, KeyId, KeysOf, MembershipId, Named, NotAllowed,
    OrganizationId, OwnKey, Permission, PersonId, Role,
};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::manage::role_in;
use crate::scope::{AsPerson, InOrganization, Tx};
use crate::tokens::Ended;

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
        // Each says itself whom it goes back to, also when the one that it was made with has ended. What
        // the same agent made with a key of somebody else is not theirs.
        let rows = sqlx::query(
            "SELECT k.id, k.agent_id, a.name::text AS agent_name, r.key::text AS role
            FROM keys k
            JOIN agents a ON a.organization_id = k.organization_id AND a.id = k.agent_id
            JOIN roles r ON r.organization_id = a.organization_id AND r.id = a.role_id
            WHERE k.organization_id = $1 AND k.ended_at IS NULL AND k.expires_at > $3
                AND ($2::uuid IS NULL OR coalesce(k.made_by_membership, k.goes_back_to) = $2)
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

    /// Ends each of these that has not ended yet, and writes it down.
    async fn end_each(
        &mut self,
        keys: Vec<(KeyId, Named<AgentId>, Role)>,
        by: Actor,
        now: OffsetDateTime,
    ) -> Result<Vec<KeyId>> {
        let mut ended = Vec::with_capacity(keys.len());
        for (key, agent, _) in keys {
            if self.mark_key_ended(key, now).await? {
                self.record(by, &Event::KeyEnded { agent, key }).await?;
                ended.push(key);
            }
        }
        Ok(ended)
    }
}

/// A person's own keys, wherever they belong.
impl Tx<AsPerson> {
    /// Their memberships that have not ended, with the titles of the organizations, in the order in which
    /// these are held.
    pub(crate) async fn own_places(
        &mut self,
    ) -> Result<Vec<(OrganizationId, MembershipId, String)>> {
        let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT m.organization_id, m.id, o.title::text FROM memberships m
            JOIN organizations o ON o.id = m.organization_id
            WHERE m.person_id = $1 AND m.ended_at IS NULL ORDER BY m.organization_id",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let place = |(organization, membership, title)| {
            let organization = OrganizationId::from_uuid(organization);
            (organization, MembershipId::from_uuid(membership), title)
        };
        Ok(rows.into_iter().map(place).collect())
    }

    /// Waits for the change that is being made in each of their organizations, and lets no other begin.
    /// It comes before the person is held, as in every change. So no key is made while theirs are ended.
    pub(crate) async fn hold_places(mut self) -> Result<Self> {
        let person = PersonId::from_uuid(self.person());
        let places = self.own_places().await?;
        let mut tx = self.anywhere();
        for (organization, _, _) in places {
            let mut there = tx.in_organization(organization).await?;
            there.hold().await?;
            tx = there.anywhere();
        }
        tx.as_person(person).await
    }

    /// The keys that go back to them, with the agents and the organizations. With `end` they end here,
    /// and each organization has it in its log.
    pub(crate) async fn own_keys(
        mut self,
        end: bool,
        now: OffsetDateTime,
    ) -> Result<(Self, Vec<OwnKey>)> {
        let person = PersonId::from_uuid(self.person());
        let places = self.own_places().await?;
        let (mut tx, mut found) = (self.anywhere(), Vec::new());
        for (organization, membership, place) in places {
            let mut there = tx.in_organization(organization).await?;
            let keys = there.keys_of(KeysOf::Person(membership), now).await?;
            found.extend(keys.iter().map(|(_, agent, _)| OwnKey {
                agent: agent.name.clone(),
                place: place.clone(),
            }));
            if end {
                let by = Actor::Person(membership);
                there.end_each(keys, by, now).await?;
            }
            tx = there.anywhere();
        }
        Ok((tx.as_person(person).await?, found))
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
            let ended = tx.end_each(keys, by.actor(), now).await?;
            Ok((tx, ended, Ended::no_access()))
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
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use hallkeep_core::{Failure, Made, Management, MembershipId, NewKey, decide_key};
    use tokio::task::JoinSet;
    use tokio::time::timeout;

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::inside;
    use crate::testing::{Fixture, until};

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
        // The admin's, one made with it, and one made with that. The first agent has another key, from
        // someone else, and what it makes with that is not the admin's.
        let first = make(&admin, "one", 101).await;
        let second = make(&with(101).await.unwrap(), "two", 102).await;
        store.end_key(&owner, first, now).await.unwrap();
        let third = make(&with(102).await.unwrap(), "three", 103).await;
        let another = make(&owner, "four", 104).await;
        make(&owner, "one", 105).await;
        make(&with(105).await.unwrap(), "five", 106).await;

        let nobody = store.end_keys(&owner, KeysOf::Person(MembershipId::new()), now);
        assert!(nobody.await.is_err());
        let theirs = KeysOf::Person(a.admin.membership);
        let ended = store.end_keys(&owner, theirs, now).await;
        assert_eq!(ended, Ok(vec![second, third]));
        assert!(with(102).await.is_err() && with(103).await.is_err());
        assert!(with(105).await.is_ok() && with(106).await.is_ok());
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
        assert!(ended.contains(&another) && ended.len() == 4, "{ended:?}");
        assert!(with(104).await.is_err());
        let refused = store.end_keys(&by, KeysOf::Organization, now).await;
        assert_eq!(refused, Err(Error::NotAllowed(NotAllowed::Permission)));

        let working = "SELECT count(*) FROM keys WHERE ended_at IS NULL AND organization_id = ";
        let working = async |id| fixture.database.value(format!("{working}'{id}'")).await;
        assert_eq!(working(a.organization).await, "0");
        assert_eq!(working(b.organization).await, "1");
        let noted = "SELECT count(*) FROM audit_log WHERE kind = 'key_ended'";
        assert_eq!(fixture.database.value(noted).await, "7");
    }

    /// Whoever has stolen a key makes others with it, and more with those, while an owner ends them all.
    #[tokio::test]
    async fn no_new_key_slips_past_the_end_of_all() {
        const THIEVES: u8 = 8;
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc();
        let owner = Acting::operator(a.organization);
        let key = move |thief: u8, number: u8| {
            let mut hash = [200; 32];
            [hash[0], hash[1]] = [thief, number];
            NewKey {
                agent: format!("thief-{thief}-{number}"),
                role: Some(Role::Admin),
                expires_at: now + time::Duration::DAY,
                hash,
                may_end_sooner: false,
            }
        };
        let made = Arc::new(AtomicUsize::new(0));
        let mut thieves = JoinSet::new();
        for thief in 0..THIEVES {
            let stolen = key(thief, 0);
            store.add_key(&owner, &stolen, None, now).await.unwrap();
            let (store, made) = (store.clone(), made.clone());
            thieves.spawn(async move {
                let mut with = stolen.hash;
                let mut number = 1;
                loop {
                    let by = match decide_key(&store, with, now).await {
                        Ok(Ok(by)) => by,
                        Ok(Err(_)) => return,
                        // A slow server says that.
                        Err(Error::Busy) => continue,
                        Err(error) => panic!("{error}"),
                    };
                    let new = key(thief, number);
                    match store.add_key(&by, &new, None, now).await {
                        Ok(_) => made.fetch_add(1, Ordering::Relaxed),
                        Err(Error::NotAllowed(_)) => return,
                        // There are as many as there can be, when the end begins late.
                        Err(Error::Busy | Error::Management(Failure::TooManyKeys)) => continue,
                        Err(error) => panic!("{error}"),
                    };
                    with = new.hash;
                    number += 1;
                }
            });
        }
        until("they made ten keys", async || {
            made.load(Ordering::Relaxed) >= 10
        })
        .await;
        assert!(
            thieves.try_join_next().is_none(),
            "one gave up before the end"
        );
        let ended = store.end_keys(&owner, KeysOf::Organization, now).await;
        assert!(ended.unwrap().len() >= 10 + usize::from(THIEVES));
        // None of them stops before they are refused.
        let refused = timeout(Duration::from_secs(60), thieves.join_all()).await;
        assert!(refused.is_ok(), "someone still has a key that works");
        let working = format!(
            "SELECT count(*) FROM keys WHERE ended_at IS NULL AND organization_id = '{}'",
            a.organization
        );
        assert_eq!(fixture.database.value(working).await, "0");
    }
}
