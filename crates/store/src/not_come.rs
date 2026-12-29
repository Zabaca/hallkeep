//! Whoever a move brought and who has not come yet, and a letter to several of them (ticket 36d-3).
//!
//! Until when the password counts that came with them is behind their own walls. `who_has_not_come` (migration 0070)
//! tells it, and nothing else of a password, to the organization whose move made them, until they come.

use std::collections::{HashMap, HashSet};

use hallkeep_core::{
    Acting, ApprovalFailure, Arrivals, ByName, Event, FIRST_LINK_LASTS, LINK_LASTS, LettersToday,
    LettersWritten, MemberFilter, MembershipId, Named, NewJob, NoLetter, NotCome, NotComeCounts,
    Page, Permission, RecoveryUnderWay, Role, Sorted, Through, ToWrite, Words, has_role_inside,
};
use sqlx::Row;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::called::Called;
use crate::error::Result;
use crate::keys::made_by;
use crate::manage::each;
use crate::scope::{InOrganization, Tx};
use crate::tries::person as of_person;

/// One row of `who_has_not_come`.
type Waits = (Uuid, OffsetDateTime, Option<OffsetDateTime>);

#[derive(sqlx::FromRow)]
struct Known {
    id: Uuid,
    name: Called,
    address: String,
    has_left: bool,
    was_brought: bool,
    has_come: bool,
    roles: Vec<String>,
}

impl Arrivals for Store {
    async fn not_come(
        &self,
        by: &Acting,
        search: Option<&Words>,
        needs_letter: Option<bool>,
        page: &Page<ByName>,
        now: OffsetDateTime,
    ) -> Result<Sorted<NotCome>> {
        self.read(by, |mut tx| async move {
            let waits = tx.who_has_not_come().await?;
            let until: HashMap<_, _> = waits.iter().map(|(id, _, until)| (*id, *until)).collect();
            let among = until
                .iter()
                .filter(|(_, until)| needs_letter.is_none_or(|needs| needs == until.is_none()));
            let among: Vec<Uuid> = among.map(|(id, _)| *id).collect();
            let filter = MemberFilter {
                search: search.cloned(),
                ..MemberFilter::default()
            };
            let people = tx.people(&filter, page, Some(&among)).await?;
            let mut recoveries = if by.may(Permission::StartRecovery) {
                let shown: Vec<_> = people.items.iter().map(|one| one.id).collect();
                tx.recoveries_under_way(&shown, now).await?
            } else {
                HashMap::new()
            };
            let items = people.items.into_iter().map(|member| NotCome {
                password_until: until.get(&member.id.as_uuid()).copied().flatten(),
                recovery: recoveries.remove(&member.id).filter(|one| one.until > now),
                member,
            });
            let found = Sorted {
                items: items.collect(),
                next: people.next,
                total: people.total,
            };
            Ok((tx, found))
        })
        .await
    }

    async fn not_come_counts(&self, by: &Acting, now: OffsetDateTime) -> Result<NotComeCounts> {
        self.read(by, |mut tx| async move {
            let waits = tx.who_has_not_come().await?;
            let many = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
            let need_letter = || waits.iter().filter(|(_, _, until)| until.is_none());
            let mut counts = NotComeCounts {
                people: many(waits.len()),
                need_letter: many(need_letter().count()),
                first_password_ends_at: waits.iter().filter_map(|(_, _, until)| *until).min(),
                need_letter_since: need_letter().map(|(_, since, _)| *since).min(),
                letters: None,
                owners: None,
            };
            if by.may(Permission::StartRecovery) {
                counts.letters = Some(tx.letters_today(self.letters_a_day, now).await?);
            }
            if by.role() == Role::Owner {
                let (back, owners) = tx.owners_who_wait().await?;
                tx = back;
                counts.owners = Some(owners);
            }
            Ok((tx, counts))
        })
        .await
    }

    async fn write_to_not_come(
        &self,
        by: &Acting,
        to: &[(MembershipId, NewJob)],
        now: OffsetDateTime,
    ) -> Result<LettersWritten> {
        self.change(by, Permission::StartRecovery, |mut tx, _| async move {
            let Through::Session { person, .. } = by.through() else {
                return Err(ApprovalFailure::ForPeople.into());
            };
            // A change holds the organization, so of two who press at once the second sees the letters of the first.
            let ids: Vec<_> = to.iter().map(|(id, _)| *id).collect();
            let known = tx.known_to_write(&ids).await?;
            let under_way = tx.recoveries_under_way(&ids, now).await?;
            let mut left = tx.letters_today(self.letters_a_day, now).await?.left;
            let mut written = LettersWritten::default();
            let mut seen = HashSet::new();
            for (id, job) in to {
                // Whoever is named twice gets one.
                if !seen.insert(*id) {
                    continue;
                }
                let Some((name, address, known)) = known.get(id) else {
                    written.not_sent.push((*id, None, NoLetter::Unknown));
                    continue;
                };
                let known = ToWrite {
                    is_on_its_way: under_way.get(id).is_some_and(|one| one.until > now),
                    sent_to_them: tx.letters_sent(address, now).await?.1,
                    left_today: left,
                    ..*known
                };
                if let Err(why) = known.may_be_sent() {
                    written.not_sent.push((*id, Some(name.clone()), why));
                    continue;
                }
                tx.queue_from(job, &of_person(person)).await?;
                let member = Named {
                    id: *id,
                    name: name.clone(),
                };
                let event = Event::RecoveryStarted {
                    member: member.clone(),
                };
                tx.record(by.actor(), &event).await?;
                written.sent.push(member);
                left -= 1;
            }
            Ok((tx, written))
        })
        .await
    }
}

impl Tx<InOrganization> {
    async fn who_has_not_come(&mut self) -> Result<Vec<Waits>> {
        let waits = sqlx::query_as(
            "SELECT membership_id, brought_at, password_until FROM who_has_not_come()",
        );
        Ok(waits.fetch_all(self.connection()).await?)
    }

    /// Of each of them who is or was here, their name, the address that is shown of them, and what says whether they
    /// may be written to.
    async fn known_to_write(
        &mut self,
        ids: &[MembershipId],
    ) -> Result<HashMap<MembershipId, (String, String, ToWrite)>> {
        let rows: Vec<Known> =
            sqlx::query_as(
                "SELECT m.id, m.name::text, m.address::text, m.ended_at IS NOT NULL AS has_left,
                    coalesce(k.was_made, false) AS was_brought, k.came_at IS NOT NULL AS has_come,
                    ARRAY(SELECT r.key::text FROM membership_roles h
                        JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                        WHERE h.organization_id = m.organization_id AND h.membership_id = m.id) AS roles
                FROM memberships m
                LEFT JOIN known_elsewhere k ON k.organization_id = m.organization_id AND k.membership_id = m.id
                WHERE m.organization_id = $1 AND m.id = ANY ($2)",
            )
            .bind(self.organization())
            .bind(each(ids, |id| id.as_uuid()))
            .fetch_all(self.connection())
            .await?;
        let mut all = HashMap::new();
        for row in rows {
            let roles = row.roles.iter().map(|name| role(name));
            let known = ToWrite {
                was_brought: row.was_brought,
                has_come: row.has_come,
                has_left: row.has_left,
                has_role: has_role_inside(&roles.collect::<std::result::Result<_, _>>()?),
                ..ToWrite::default()
            };
            let one = (row.name.0, row.address, known);
            all.insert(MembershipId::from_uuid(row.id), one);
        }
        Ok(all)
    }

    /// The last letter that somebody here sent each of them, unless it was stopped. How long its link works is that of
    /// whoever has not come yet and has no role inside Hallkeep.
    async fn recoveries_under_way(
        &mut self,
        ids: &[MembershipId],
        now: OffsetDateTime,
    ) -> Result<HashMap<MembershipId, RecoveryUnderWay>> {
        let rows = sqlx::query(
            "SELECT DISTINCT ON (l.details #>> '{member,id}') (l.details #>> '{member,id}')::uuid AS member_id,
                l.at, l.kind, CASE l.actor WHEN 'person' THEN l.actor_id END AS made_by_membership,
                CASE l.actor WHEN 'agent' THEN l.actor_id END AS made_by_agent, l.actor_name AS made_by_name,
                EXISTS (SELECT FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = $1 AND h.membership_id = (l.details #>> '{member,id}')::uuid
                        AND r.key <> 'member') AS has_role
            FROM audit_log l
            WHERE l.organization_id = $1 AND l.kind IN ('recovery_started', 'recovery_stopped')
                AND l.at > $3 AND l.details #>> '{member,id}' = ANY ($2)
            ORDER BY l.details #>> '{member,id}', l.at DESC, l.id DESC",
        )
        .bind(self.organization())
        .bind(each(ids, |id| id.as_uuid().to_string()))
        .bind(now - FIRST_LINK_LASTS)
        .fetch_all(self.connection())
        .await?;
        let mut all = HashMap::new();
        for row in &rows {
            if row.try_get::<&str, _>("kind")? != "recovery_started" {
                continue;
            }
            let lasts: Duration = if row.try_get("has_role")? {
                LINK_LASTS
            } else {
                FIRST_LINK_LASTS
            };
            let started_at: OffsetDateTime = row.try_get("at")?;
            let one = RecoveryUnderWay {
                started_at,
                by: made_by(row)?,
                until: started_at + lasts,
            };
            all.insert(MembershipId::from_uuid(row.try_get("member_id")?), one);
        }
        Ok(all)
    }

    /// How many letters can still go out within this day, invitations and recoveries together.
    async fn letters_today(&mut self, most: i64, now: OffsetDateTime) -> Result<LettersToday> {
        let (sent, _) = self.letters_sent("", now).await?;
        let many = |count: i64| u64::try_from(count).unwrap_or(0);
        Ok(LettersToday {
            left: many(most - sent),
            most: many(most),
        })
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let member = walk.side.member.membership;
    let waits = format!(
        "SET session_replication_role = replica; UPDATE known_elsewhere SET was_made = true, came_at = NULL
        WHERE membership_id = '{member}'"
    );
    walk.fixture.database.run(waits).await;
    let to = [tests::letter_for(walk.side.organization, member)];
    let written = walk.store.write_to_not_come(walk.by, &to, tests::now());
    walk.did("write_to_not_come", written.await).await;
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Brought, Departures, JobId, JustShown, Management, Means, NewKey, NotAllowed,
        OrganizationId, Organizations, PersonId, Sessions, SignedInBy, StartedBy, Whose, Work,
        decide_key,
    };

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::inside;
    use crate::moving::tests::{Moving, becomes, comes};

    pub(super) fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    pub(super) fn letter_for(
        organization: OrganizationId,
        membership: MembershipId,
    ) -> (MembershipId, NewJob) {
        let started = StartedBy {
            organization,
            membership,
            unless_come: true,
        };
        let job = NewJob {
            id: JobId::new(),
            whose: Whose::Nobody,
            app: None,
            key: format!("recovery {}", membership.as_uuid()),
            work: Work::SendRecovery {
                started: Some(started),
            },
            sealed: None,
        };
        (membership, job)
    }

    struct Arriving {
        moving: Moving,
        by: Acting,
    }

    impl Arriving {
        /// So many were brought with a password, and so many without one. An owner looks.
        async fn begin(with: u32, without: u32) -> (Self, Vec<(PersonId, MembershipId)>) {
            let moving = Moving::begin().await;
            let mut all = Vec::new();
            for n in 0..with + without {
                let mut who = comes(&format!("{n}"), &format!("new-{n}@example.com"));
                who.name = format!("Robin {n}");
                if n >= with {
                    who.password = None;
                }
                let Ok(Brought::New(member)) = moving.bring(&who).await else {
                    panic!("nobody is there yet");
                };
                all.push((who.person, member));
            }
            let a = &moving.fixture.a;
            let by = inside(&moving.fixture.store, a, &a.admin).await;
            (Self { moving, by }, all)
        }

        fn store(&self) -> &Store {
            &self.moving.fixture.store
        }

        async fn listed(&self, by: &Acting) -> Vec<NotCome> {
            let page = Page {
                after: None,
                limit: 50,
            };
            let found = self
                .store()
                .not_come(by, None, None, &page, now())
                .await
                .unwrap();
            assert_eq!(found.total, found.items.len() as u64);
            found.items
        }

        async fn names(&self) -> String {
            let listed = self.listed(&self.by).await;
            let names = listed.iter().map(|one| one.member.name.clone());
            names.collect::<Vec<_>>().join(", ")
        }

        async fn write(
            &self,
            store: &Store,
            by: &Acting,
            to: &[MembershipId],
        ) -> Result<LettersWritten> {
            let organization = self.moving.fixture.a.organization;
            let to: Vec<_> = to
                .iter()
                .map(|one| letter_for(organization, *one))
                .collect();
            store.write_to_not_come(by, &to, now()).await
        }

        async fn waiting_letters(&self) -> String {
            let jobs = "SELECT count(*) FROM jobs WHERE kind = 'send_recovery' AND done_at IS NULL";
            self.moving.fixture.database.value(jobs).await
        }
    }

    /// With the password that was brought, and at no organization in particular.
    async fn signs_in(here: &Arriving, person: PersonId) {
        let address = "SELECT address FROM person_emails WHERE person_id";
        let address = format!("{address} = '{}'", person.as_uuid());
        let address = here.moving.fixture.database.value(address).await;
        let store = here.store();
        let shown = JustShown {
            what: SignedInBy::Password,
            version: store.password_of(&address).await.unwrap().version,
            passkey: None,
        };
        let begun = store.start_session(person, shown, [44; 32], now()).await;
        assert!(begun.unwrap().is_ok());
    }

    fn why(written: &LettersWritten) -> Vec<NoLetter> {
        written.not_sent.iter().map(|(_, _, why)| *why).collect()
    }

    #[tokio::test]
    async fn whoever_was_brought_is_listed_until_they_come() {
        let (here, all) = Arriving::begin(2, 1).await;
        let (store, a) = (here.store(), &here.moving.fixture.a);
        // Whoever was a member before the move waits for nothing.
        here.moving.came(&a.member, "before").await;
        let listed = here.listed(&here.by).await;
        assert_eq!(here.names().await, "Robin 0, Robin 1, Robin 2");
        let has_password: Vec<_> = listed
            .iter()
            .map(|one| one.password_until.is_some())
            .collect();
        assert_eq!(has_password, [true, true, false]);
        let counts = store.not_come_counts(&here.by, now()).await.unwrap();
        assert_eq!((counts.people, counts.need_letter), (3, 1));
        assert_eq!(
            counts.first_password_ends_at,
            listed[0].password_until.min(listed[1].password_until)
        );
        assert!(counts.need_letter_since.is_some() && !counts.is_due(now()));
        assert_eq!(counts.owners, Some(Vec::new()));

        let searched = Words(vec!["robin".to_owned(), "1@".to_owned()]);
        let page = Page {
            after: None,
            limit: 1,
        };
        let found = store
            .not_come(&here.by, Some(&searched), None, &page, now())
            .await
            .unwrap();
        assert_eq!((found.total, found.items[0].member.id), (1, all[1].1));
        for (needs, expected) in [(true, 1), (false, 2)] {
            let found = store.not_come(&here.by, None, Some(needs), &page, now());
            let found = found.await.unwrap();
            assert_eq!(found.total, expected);
            assert_eq!(found.items[0].password_until.is_none(), needs);
        }
        let first = store
            .not_come(&here.by, None, None, &page, now())
            .await
            .unwrap();
        assert_eq!((first.total, first.items.len()), (3, 1));
        let next = Page {
            after: first.next,
            limit: 5,
        };
        let rest = store
            .not_come(&here.by, None, None, &next, now())
            .await
            .unwrap();
        assert_eq!(rest.items.len(), 2);

        signs_in(&here, all[0].0).await;
        store
            .end_membership(&here.by, all[1].1, now())
            .await
            .unwrap();
        assert_eq!(here.names().await, "Robin 2");
        let counts = store.not_come_counts(&here.by, now()).await.unwrap();
        assert_eq!((counts.people, counts.first_password_ends_at), (1, None));
    }

    /// Refusal: the day of a password is for the organization whose move brought it, and for nobody once they came.
    /// Nothing says where somebody was who came at another organization, and the hash is told to none.
    #[tokio::test]
    async fn an_organization_learns_nothing_of_where_somebody_came() {
        let (here, all) = Arriving::begin(1, 0).await;
        let (store, fixture) = (here.store(), &here.moving.fixture);
        let (a, b, database) = (&fixture.a, &fixture.b, &fixture.database);
        let (person, member) = all[0];
        let elsewhere = MembershipId::new();
        let joins = format!(
            "SET session_replication_role = replica;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                VALUES ('{elsewhere}', '{}', '{}', 'Robin of B', 'new-0@example.com');
            INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there, name_there, was_made)
                SELECT organization_id, id, person_id, 'authentik', 'b', 'b', false FROM memberships
                WHERE id = '{elsewhere}'",
            b.organization,
            person.as_uuid()
        );
        database.run(joins).await;
        let of_b = inside(store, b, &b.admin).await;
        // B did not bring them, so it is told of nobody, and gets no letter to them this way.
        assert_eq!(here.listed(&of_b).await, []);
        let to = [
            letter_for(b.organization, elsewhere),
            letter_for(b.organization, member),
        ];
        let written = store.write_to_not_come(&of_b, &to, now()).await.unwrap();
        assert_eq!(why(&written), [NoLetter::NotBrought, NoLetter::Unknown]);
        assert_eq!(written.not_sent[1].1, None);
        // Nor is it only the function that says so: the wall gives no row either.
        let behind_the_wall = async |side: OrganizationId| {
            let seen = store.in_organization(side, |mut tx| async move {
                sqlx::query("SELECT set_config('hallkeep.system', 'not_come', true)")
                    .execute(tx.connection())
                    .await?;
                let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM passwords")
                    .fetch_one(tx.connection())
                    .await?;
                Ok((tx, seen))
            });
            seen.await.unwrap()
        };
        assert_eq!(behind_the_wall(a.organization).await, 1);
        assert_eq!(behind_the_wall(b.organization).await, 0);
        // No organization reads a password, not the one that brought it either.
        for side in [a, b] {
            let seen = store.in_organization(side.organization, |mut tx| async move {
                let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM passwords")
                    .fetch_one(tx.connection())
                    .await?;
                let days = tx.who_has_not_come().await?;
                let after: i64 = sqlx::query_scalar("SELECT count(*) FROM passwords")
                    .fetch_one(tx.connection())
                    .await?;
                Ok((tx, (seen, days.len(), after)))
            });
            let brought = usize::from(side.organization == a.organization);
            assert_eq!(seen.await.unwrap(), (0, brought, 0));
        }

        let before = here.listed(&here.by).await;
        assert!(before[0].password_until.is_some());
        // They sign in, and open nothing of the first organization.
        signs_in(&here, person).await;
        assert_eq!(here.listed(&here.by).await, []);
        let stays = "SELECT count(*) FROM passwords WHERE person_id IN (SELECT person_id FROM known_elsewhere)";
        assert_eq!(database.value(stays).await, "1");
        assert_eq!(behind_the_wall(a.organization).await, 0);
        let written = here.write(store, &here.by, &[member]).await.unwrap();
        assert_eq!(
            written.not_sent,
            [(member, Some("Robin 0".to_owned()), NoLetter::Came)]
        );
        assert!(!NoLetter::Came.says().contains("organization"));
        assert_eq!(here.waiting_letters().await, "0");
    }

    /// Refusal: whoever came, left or was given a role between the marking and the press gets no letter, and is named
    /// with why. Neither does whoever has one on its way.
    #[tokio::test]
    async fn a_letter_goes_only_to_those_who_still_wait_as_it_is_pressed() {
        let (here, all) = Arriving::begin(4, 1).await;
        let (store, a) = (here.store(), &here.moving.fixture.a);
        let marked: Vec<_> = all.iter().map(|(_, member)| *member).collect();
        signs_in(&here, all[0].0).await;
        store
            .end_membership(&here.by, marked[1], now())
            .await
            .unwrap();
        let role = store.give_role(&here.by, marked[2], Role::Auditor).await;
        role.unwrap();
        let written = here.write(store, &here.by, &marked).await.unwrap();
        assert_eq!(
            why(&written),
            [NoLetter::Came, NoLetter::Left, NoLetter::HasRole]
        );
        let sent: Vec<_> = written.sent.iter().map(|one| one.id).collect();
        assert_eq!(sent, marked[3..]);
        assert_eq!(here.waiting_letters().await, "2");

        // The list says that one is on its way, for as long as its link works, and only to who may send one.
        let listed = here.listed(&here.by).await;
        let until = |one: &NotCome| one.recovery.as_ref().map(|one| one.until - one.started_at);
        assert_eq!(
            listed.iter().map(until).collect::<Vec<_>>(),
            [None, Some(FIRST_LINK_LASTS), Some(FIRST_LINK_LASTS)]
        );
        let reads = becomes(a, a.member.membership, "auditor");
        here.moving.fixture.database.run(reads).await;
        let auditor = inside(store, a, &a.member).await;
        assert!(
            here.listed(&auditor)
                .await
                .iter()
                .all(|one| one.recovery.is_none())
        );
        let counts = store.not_come_counts(&auditor, now()).await.unwrap();
        assert_eq!((counts.letters, counts.owners), (None, None));
        let not = Error::from(NotAllowed::Permission);
        assert_eq!(here.write(store, &auditor, &marked).await, Err(not));

        // Once it was stopped, another can go.
        let again = here.write(store, &here.by, &marked[3..]).await.unwrap();
        assert_eq!(why(&again), [NoLetter::OnItsWay; 2]);
        store
            .stop_recovery(&here.by, marked[3], now())
            .await
            .unwrap();
        let again = here.write(store, &here.by, &marked[3..]).await.unwrap();
        assert_eq!(
            (again.sent.len(), why(&again)),
            (1, vec![NoLetter::OnItsWay])
        );
    }

    /// Refusal: no letter goes to whoever came while it waited to be sent.
    #[tokio::test]
    async fn whoever_comes_before_their_letter_goes_out_gets_none() {
        let (here, all) = Arriving::begin(1, 0).await;
        let store = here.store();
        let organization = here.moving.fixture.a.organization;
        for (unless_come, then) in [(true, false), (false, true)] {
            let started = StartedBy {
                organization,
                membership: all[0].1,
                unless_come,
            };
            let to = async || {
                let to = store.to_recover(None, Some(started), JobId::new(), now());
                to.await.unwrap()
            };
            if unless_come {
                assert_eq!(to().await.unwrap().lasts, FIRST_LINK_LASTS);
                signs_in(&here, all[0].0).await;
            }
            assert_eq!(to().await.is_some(), then);
        }
    }

    /// Refusal: no agent writes to several, not one of an owner either, and neither does the machine.
    #[tokio::test]
    async fn no_agent_writes_to_several() {
        let (here, all) = Arriving::begin(1, 0).await;
        let (store, organization) = (here.store(), here.moving.fixture.a.organization);
        let key = NewKey {
            agent: "owners-agent".to_owned(),
            role: Some(Role::Owner),
            read_only: false,
            apps: None,
            expires_at: now() + Duration::DAY,
            hash: [9; 32],
            may_end_sooner: true,
        };
        let operator = Acting::operator(organization);
        store.add_key(&operator, &key, None, now()).await.unwrap();
        let agent = decide_key(store, [9; 32], now()).await.unwrap().unwrap();
        for by in [&agent, &operator] {
            let refused = Error::from(ApprovalFailure::ForPeople);
            assert_eq!(here.write(store, by, &[all[0].1]).await, Err(refused));
        }
        assert_eq!(here.waiting_letters().await, "0");
    }

    /// Refusal: no more letters go out than there can be within a day, also when two people press at once at two
    /// copies of the program, and nobody gets two.
    #[tokio::test]
    async fn no_more_letters_go_out_than_there_can_be_in_a_day() {
        let (here, all) = Arriving::begin(0, 6).await;
        let store = here.store().with_letters_a_day(4);
        let marked: Vec<_> = all.iter().map(|(_, member)| *member).collect();
        let today = async || {
            let counts = store.not_come_counts(&here.by, now()).await.unwrap();
            counts.letters.unwrap()
        };
        let before = today().await;
        assert_eq!(before.most, 4);
        // What the fixture sent counts as well.
        let left = usize::try_from(before.left).unwrap();
        let a = &here.moving.fixture.a;
        let admin = becomes(a, a.member.membership, "admin");
        here.moving.fixture.database.run(admin).await;
        let admin = inside(&store, a, &a.member).await;
        // They press at two copies of the program, and the first is still at it when the second begins.
        let copy = crate::testing::open(&here.moving.fixture.database.url()).await;
        let copy = copy.with_letters_a_day(4);
        let slow = "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS
                $$ BEGIN PERFORM pg_sleep(0.3); RETURN NEW; END $$;
            CREATE TRIGGER slow BEFORE INSERT ON jobs FOR EACH ROW EXECUTE FUNCTION slow()";
        here.moving.fixture.database.run(slow).await;
        assert!(left > 1, "{left}");
        // Each writes to others than the other does, so nothing but the number keeps one of them from it.
        let (one, two) = marked.split_at(3);
        let (one, two) = tokio::join!(
            here.write(&store, &here.by, one),
            here.write(&copy, &admin, two)
        );
        let (one, two) = (one.unwrap(), two.unwrap());
        assert_eq!(one.sent.len() + two.sent.len(), left);
        let none = [why(&one), why(&two)].concat();
        assert_eq!(none, vec![NoLetter::TooManyToday; 6 - left]);
        // The same people once more, by two at once.
        let (one, two) = tokio::join!(
            here.write(&store, &here.by, &marked),
            here.write(&copy, &admin, &marked)
        );
        for again in [one.unwrap(), two.unwrap()] {
            assert_eq!(again.sent, []);
            let on_its_way = why(&again).into_iter();
            let on_its_way = on_its_way.filter(|why| *why == NoLetter::OnItsWay);
            assert_eq!(on_its_way.count(), left);
        }
        assert_eq!(here.waiting_letters().await, left.to_string());
        assert_eq!(today().await.left, 0);
        let logged = "SELECT count(*) FROM audit_log WHERE kind = 'recovery_started' AND actor_id IS NOT NULL
            AND at > now() - interval '1 minute' AND details #>> '{member,name}' LIKE 'Robin %'";
        let logged = here.moving.fixture.database.value(logged).await;
        assert_eq!(logged, left.to_string());
    }

    /// Whoever is named twice gets one letter, and a day's letters to one person are counted.
    #[tokio::test]
    async fn one_person_gets_one_letter_and_only_so_many_in_a_day() {
        let (here, all) = Arriving::begin(0, 1).await;
        let (store, member) = (here.store(), all[0].1);
        for _ in 0..hallkeep_core::LETTERS_TO_ONE_IN_A_DAY {
            let written = here
                .write(store, &here.by, &[member, member])
                .await
                .unwrap();
            assert_eq!((written.sent.len(), written.not_sent.len()), (1, 0));
            store.stop_recovery(&here.by, member, now()).await.unwrap();
        }
        let written = here.write(store, &here.by, &[member]).await.unwrap();
        assert_eq!(why(&written), [NoLetter::TooManyToThem]);
    }

    /// Refusal: that no other owner counts is told to owners alone.
    #[tokio::test]
    async fn an_owner_whose_password_stays_is_named_to_owners() {
        let (here, all) = Arriving::begin(1, 0).await;
        let (store, fixture) = (here.store(), &here.moving.fixture);
        let a = &fixture.a;
        store
            .give_role(&here.by, all[0].1, Role::Owner)
            .await
            .unwrap();
        fixture
            .database
            .run(becomes(a, a.member.membership, "admin"))
            .await;
        let admin = inside(store, a, &a.member).await;
        let rules =
            r#"UPDATE organizations SET rules = '{"methods": ["password"], "second_step": false}'"#;
        fixture.database.run(rules).await;
        // The owner who looks has not said that their address is theirs.
        let not_said =
            "SET session_replication_role = replica; UPDATE memberships SET address_said = false";
        fixture.database.run(not_said).await;
        let owners = async |by: &Acting| store.not_come_counts(by, now()).await.unwrap().owners;
        let named = owners(&here.by).await.unwrap();
        assert_eq!(named, store.owners_who_wait(a.organization).await.unwrap());
        assert_eq!(named.len(), 1);
        assert_eq!(owners(&admin).await, None);
        // Nor does the list say it, once the day is over and the password is there still.
        let over = "UPDATE passwords SET unused_until = now() - interval '1 second' WHERE unused_until IS NOT NULL";
        fixture.database.run(over).await;
        let listed = here.listed(&admin).await;
        assert_eq!(listed[0].password_until, None);
    }
}
