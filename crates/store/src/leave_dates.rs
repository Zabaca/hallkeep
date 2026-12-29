//! Somebody leaves on a date (34c). The date is a row of `leaving_dates`, and nothing else changes until the
//! database's clock says that it has come. Then the program ends the membership as it is ended for whoever
//! asks ([`Tx::end`]), in the name of whoever set the date.
//!
//! The clock of the program says nothing here: one that was set back or forward would end people early, or
//! keep them.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{
    Acting, Actor, AgentId, DateBefore, DateToKnow, Event, Failure, LeaveDate, LeaveDates, Maker,
    MembershipId, Named, OrganizationFailure, OrganizationId, Permission, RefusedOne, Role,
    RoleChange, SAID_AHEAD, Standing, Through, highest,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::access::role;
use crate::called::{Called, name_in};
use crate::departures::once_each;
use crate::error::{Error, Result};
use crate::manage::TakingAway;
use crate::roles::EndOf;
use crate::scope::{InOrganization, System, Tx};
use crate::tokens::Ended;
use crate::turns::Caller;

/// How many dates that have come are looked at in one round. What is left is found in the next.
const IN_A_ROUND: i64 = 100;
const OF_ONE_IN_A_ROUND: i64 = 5;
/// An organization that could not be had for so many of its people is left until the next time.
const STUCK_AFTER: u8 = 2;

/// A date as it stands in its row, with whoever set it as they are called now.
macro_rules! select_dates {
    ($($rest:expr),*) => {
        concat!(
            "SELECT d.membership_id, d.leaves_at, d.held_at IS NOT NULL AS is_held, d.is_theirs, d.set_as,
                d.done_at IS NOT NULL AS is_done, d.set_by_membership, d.set_by_agent,
                m.name::text AS name,
                coalesce(
                    (SELECT w.name::text FROM memberships w
                        WHERE w.organization_id = d.organization_id AND w.id = d.set_by_membership),
                    (SELECT w.name::text FROM agents w
                        WHERE w.organization_id = d.organization_id AND w.id = d.set_by_agent)
                ) AS by_name
            FROM leaving_dates d
            JOIN memberships m ON m.organization_id = d.organization_id AND m.id = d.membership_id
            WHERE d.organization_id = $1 ",
            $($rest),*
        )
    };
}

/// The date of one member, held until the change is saved.
struct Dated {
    date: LeaveDate,
    /// The role that whoever set it had then.
    set_as: Role,
}

/// Whoever set a date, from the two columns that say so and what that one is called.
pub(crate) fn set_by(membership: Option<Uuid>, agent: Option<Uuid>, name: Option<String>) -> Maker {
    match (membership, agent, name) {
        (Some(id), _, Some(name)) => Maker::Person(Named {
            id: MembershipId::from_uuid(id),
            name,
        }),
        (_, Some(id), Some(name)) => Maker::Agent(Named {
            id: AgentId::from_uuid(id),
            name,
        }),
        // Neither is set for whoever did it at the machine.
        _ => Maker::Operator,
    }
}

fn date(row: &PgRow) -> Result<LeaveDate> {
    let name: Option<Called> = row.try_get("by_name")?;
    Ok(LeaveDate {
        at: row.try_get("leaves_at")?,
        by: set_by(
            row.try_get("set_by_membership")?,
            row.try_get("set_by_agent")?,
            name.map(|Called(name)| name),
        ),
        is_held: row.try_get("is_held")?,
        is_theirs: row.try_get("is_theirs")?,
    })
}

fn actor(by: &Maker) -> Actor {
    match by {
        Maker::Person(one) => Actor::Person(one.id),
        Maker::Agent(one) => Actor::Agent(one.id),
        Maker::Operator => Actor::Operator,
    }
}

impl Tx<InOrganization> {
    async fn database_now(&mut self) -> Result<OffsetDateTime> {
        let now = sqlx::query_scalar("SELECT now()");
        Ok(now.fetch_one(self.connection()).await?)
    }

    /// The date of this member that has not been done, if they have one.
    async fn dated(&mut self, id: MembershipId) -> Result<Option<Dated>> {
        let row = sqlx::query(select_dates!(
            "AND d.membership_id = $2 AND d.done_at IS NULL FOR UPDATE OF d"
        ))
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let set_as: String = row.try_get("set_as")?;
        Ok(Some(Dated {
            date: date(&row)?,
            set_as: role(&set_as)?,
        }))
    }

    async fn write_date(
        &mut self,
        id: MembershipId,
        at: OffsetDateTime,
        by: Actor,
        set_as: Role,
        done: bool,
    ) -> Result<()> {
        let is_theirs = self.is_about(by, id);
        let (member, agent) = match by {
            Actor::Person(member) => (Some(member.as_uuid()), None),
            Actor::Agent(agent) => (None, Some(agent.as_uuid())),
            Actor::Operator | Actor::System => (None, None),
        };
        sqlx::query(
            "INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_by_membership,
                set_by_agent, set_as, done_at, is_theirs)
            VALUES ($1, $2, $3, $4, $5, $6, CASE WHEN $7 THEN now() END, $8)
            ON CONFLICT (organization_id, membership_id) DO UPDATE SET leaves_at = excluded.leaves_at,
                set_by_membership = excluded.set_by_membership, set_by_agent = excluded.set_by_agent,
                set_as = excluded.set_as, held_at = NULL, is_theirs = excluded.is_theirs",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(at)
        .bind(member)
        .bind(agent)
        .bind(set_as.as_str())
        .bind(done)
        .bind(is_theirs)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whether the person that the date is about is the one who acts, or who said yes to the agent that does.
    fn is_about(&self, by: Actor, id: MembershipId) -> bool {
        let them = Actor::Person(id);
        by == them || self.watched.allowed_by() == Some(them)
    }

    /// Whether this may change the date that there is. After the hour nobody may. What somebody else decided
    /// about them is not undone by whoever is to leave. A date that was held while nobody else could answer
    /// for it is theirs to answer.
    async fn may_change_date(
        &mut self,
        by: &Acting,
        id: MembershipId,
        was: &LeaveDate,
    ) -> Result<()> {
        // Once the hour is here it is being done, by this copy of the program or another.
        if !was.is_held && was.at <= self.database_now().await? {
            return Err(OrganizationFailure::LeaveDatePassed.into());
        }
        if was.is_theirs || !self.is_about(by.actor(), id) {
            return Ok(());
        }
        if was.is_held && !self.has_other_owner(id).await? {
            return Ok(());
        }
        Err(OrganizationFailure::LeaveDateDecided.into())
    }

    async fn set_date(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        id: MembershipId,
        at: OffsetDateTime,
    ) -> Result<LeaveDate> {
        // Whoever may not change anything learns nothing about who is here. It is refused as an end now
        // would be.
        let own = self.still_may(by, Permission::ManagePeople).await?;
        self.person_now(id).await?;
        let whom = self.judge_change(own, by, id, RoleChange::End).await?;
        if at <= self.database_now().await? {
            return Err(OrganizationFailure::LeaveDatePassed.into());
        }
        let was = self.dated(id).await?;
        let before = was.as_ref().map(|was| DateBefore {
            at: was.date.at,
            by: was.date.by.clone(),
        });
        let same = "SELECT $1::timestamptz = $2::timestamptz";
        if let Some(was) = was {
            self.may_change_date(by, id, &was.date).await?;
            let same = sqlx::query_scalar(same).bind(was.date.at).bind(at);
            // The same instant from somebody else makes it their decision, where it was the person's own.
            if !was.date.is_held
                && was.date.is_theirs == self.is_about(by.actor(), id)
                && same.fetch_one(self.connection()).await?
            {
                return Ok(was.date);
            }
        }
        self.write_date(id, at, by.actor(), own, false).await?;
        let event = Event::LeaveDateSet {
            member: whom.name,
            roles: whom.held,
            at,
            instead_of: before,
        };
        self.record(by.actor(), &event).await?;
        let now = self.dated(id).await?;
        Ok(now.ok_or(Error::Reference)?.date)
    }

    async fn take_back_date(&mut self, by: &Acting, id: MembershipId) -> Result<LeaveDate> {
        let own = self.still_may(by, Permission::ManagePeople).await?;
        self.person_now(id).await?;
        let whom = self.member(id).await?.ok_or(Error::Reference)?;
        // As for their end, but for the last owner: taking a date back leaves them where they are.
        let standing = Standing {
            by: Some(own),
            held: whom.held.clone(),
            other_owner: true,
        };
        standing.allows(RoleChange::End)?;
        let was = self.dated(id).await?;
        let was = was.ok_or(OrganizationFailure::NoLeaveDate)?.date;
        self.may_change_date(by, id, &was).await?;
        sqlx::query("DELETE FROM leaving_dates WHERE organization_id = $1 AND membership_id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        let event = Event::LeaveDateTakenBack {
            member: whom.name,
            roles: whom.held,
            at: was.at,
            set_by: was.by.clone(),
        };
        self.record(by.actor(), &event).await?;
        Ok(was)
    }
}

impl Store {
    /// Ends one member whose date has come. False when there is nothing to do any more.
    async fn end_by_date(&self, organization: OrganizationId, id: MembershipId) -> Result<bool> {
        // As an end goes: before whatever only changes something.
        let caller = Caller::Acting {
            through: Through::Machine,
            role: Role::Owner,
        };
        self.change_in(organization, Some(caller), |mut tx| async move {
            tx.hold().await?;
            // Another copy of the program may have done it meanwhile, or somebody moved or took it back.
            let now = tx.database_now().await?;
            let Some(Dated { date, set_as }) = tx.dated(id).await? else {
                return Ok((tx, false));
            };
            if date.is_held || date.at > now {
                return Ok((tx, false));
            }
            let Some(whom) = tx.member(id).await? else {
                return Ok((tx, false));
            };
            if whom.held.contains(&Role::Owner) && !tx.has_other_owner(id).await? {
                sqlx::query(
                    "UPDATE leaving_dates SET held_at = now()
                    WHERE organization_id = $1 AND membership_id = $2",
                )
                .bind(tx.organization())
                .bind(id.as_uuid())
                .execute(tx.connection())
                .await?;
                let event = Event::LeaveDateHeld {
                    member: whom.name,
                    at: date.at,
                };
                tx.record(Actor::System, &event).await?;
                return Ok((tx, false));
            }
            // What was decided is done, also when whoever set it may do it no longer.
            let was_owner_by_then = highest(&whom.held) > set_as;
            let by = actor(&date.by);
            let of = EndOf {
                actor: by,
                through: Through::Machine,
                due: Some(date.at),
                asked: tokio::time::Instant::now(),
            };
            let (mut tx, _, _) = tx.end(whom, of, now).await?;
            if was_owner_by_then {
                tx.write_date(id, date.at, by, set_as, true).await?;
            }
            Ok((tx, true))
        })
        .await
    }
}

impl LeaveDates for Store {
    async fn set_leave_date(
        &self,
        by: &Acting,
        id: MembershipId,
        at: OffsetDateTime,
    ) -> Result<LeaveDate> {
        self.take_away(by, Permission::ManagePeople, |mut tx, taking| async move {
            let date = tx.set_date(&taking, by, id, at).await?;
            Ok((tx, date, Ended::no_access()))
        })
        .await
    }

    async fn set_leave_dates(
        &self,
        by: &Acting,
        ids: &[MembershipId],
        at: OffsetDateTime,
    ) -> Result<Vec<(Named<MembershipId>, LeaveDate)>> {
        let ids = &once_each(ids);
        self.take_away(by, Permission::ManagePeople, |mut tx, taking| async move {
            let (mut dates, mut refused) = (Vec::new(), Vec::new());
            for &id in ids {
                let set = tx.set_date(&taking, by, id, at).await;
                let whom = tx.member(id).await?.map(|whom| whom.name);
                match (set, whom) {
                    (Ok(date), Some(whom)) => dates.push((whom, date)),
                    (Ok(_), None) => return Err(Error::Reference),
                    (Err(error @ (Error::NotAllowed(_) | Error::Management(_))), whom) => {
                        let why = error.into();
                        let name = whom.map(|whom| whom.name);
                        refused.push(RefusedOne { id, name, why });
                    }
                    (Err(error), _) => return Err(error),
                }
            }
            if !refused.is_empty() {
                return Err(Failure::NotAll(refused).into());
            }
            Ok((tx, dates, Ended::no_access()))
        })
        .await
    }

    async fn take_back_leave_date(&self, by: &Acting, id: MembershipId) -> Result<LeaveDate> {
        self.change(by, Permission::ManagePeople, |mut tx, _| async move {
            let was = tx.take_back_date(by, id).await?;
            Ok((tx, was))
        })
        .await
    }

    async fn dates_to_know(&self, by: &Acting) -> Result<Vec<DateToKnow>> {
        self.read(by, |mut tx| async move {
            let rows = sqlx::query(select_dates!(
                "AND (d.done_at IS NULL AND (d.held_at IS NOT NULL OR d.leaves_at <= now() + $2)
                    OR d.done_at > now() - $2)
                ORDER BY d.leaves_at, d.membership_id LIMIT 100"
            ))
            .bind(tx.organization())
            .bind(SAID_AHEAD)
            .fetch_all(tx.connection())
            .await?;
            let dates = rows.iter().map(|row| {
                Ok(DateToKnow {
                    member: Named {
                        id: MembershipId::from_uuid(row.try_get("membership_id")?),
                        name: name_in(row, "name")?,
                    },
                    date: date(row)?,
                    was_owner_by_then: row.try_get("is_done")?,
                })
            });
            let dates = dates.collect::<Result<Vec<_>>>()?;
            Ok((tx, dates))
        })
        .await
    }

    async fn due_to_leave(&self) -> Result<usize> {
        let due: i64 = self
            .system(System::Jobs, |mut tx| async move {
                let due = sqlx::query_scalar("SELECT count(*) FROM leaving_dates")
                    .fetch_one(tx.connection())
                    .await?;
                Ok::<_, Error>((tx, due))
            })
            .await?;
        Ok(usize::try_from(due).unwrap_or(0))
    }

    async fn end_who_is_due(&self) -> Result<usize> {
        // Whoever could not be ended is asked for no more until nobody else is left, or the first few whose end
        // does not work would keep all who are due after them.
        let (mut tried, mut failed): (Vec<Uuid>, Option<Error>) = (Vec::new(), None);
        // How often an organization could not be had. That can be one person's doing, and not twice over.
        let (mut ended, mut waited): (usize, BTreeMap<Uuid, u8>) = (0, BTreeMap::new());
        loop {
            let left: &Vec<Uuid> = &tried;
            let stuck: &Vec<Uuid> = &waited
                .iter()
                .filter(|(_, times)| **times >= STUCK_AFTER)
                .map(|(id, _)| *id)
                .collect();
            let due: Vec<(Uuid, Uuid)> = self
                .system(System::Jobs, |mut tx| async move {
                    // The walls show this scope what has come, and nothing else. Some of each
                    // organization in turn, so that the many of one do not keep those of another here.
                    let due = sqlx::query_as(
                        "SELECT organization_id, membership_id FROM (
                            SELECT organization_id, membership_id, leaves_at, row_number() OVER (
                                PARTITION BY organization_id ORDER BY leaves_at, membership_id) AS turn
                            FROM leaving_dates WHERE membership_id <> ALL ($3) AND organization_id <> ALL ($4)) AS due
                        WHERE turn <= $1 ORDER BY turn, leaves_at, membership_id LIMIT $2",
                    )
                    .bind(OF_ONE_IN_A_ROUND)
                    .bind(IN_A_ROUND)
                    .bind(left)
                    .bind(stuck)
                    .fetch_all(tx.connection())
                    .await?;
                    Ok::<_, Error>((tx, due))
                })
                .await?;
            if due.is_empty() {
                // What failed is said once nothing else can be done.
                return failed.filter(|_| ended == 0).map_or(Ok(ended), Err);
            }
            // An organization that is stuck holds up no other.
            let mut stuck = BTreeSet::new();
            for (organization, member) in due {
                if stuck.contains(&organization) {
                    continue;
                }
                let of = OrganizationId::from_uuid(organization);
                match self.end_by_date(of, MembershipId::from_uuid(member)).await {
                    Ok(true) => ended += 1,
                    // Another copy did it, or it was moved. Or the organization ended since the list was
                    // read, and its dates with it.
                    // Not again in this call, or a date that is left where nobody can be ended turns without a pause.
                    Ok(false) | Err(Error::Ended) => tried.push(member),
                    Err(error) => {
                        // An organization that cannot be had is left for this round, whether somebody holds it
                        // (`Unavailable`), too many wait for it or it takes too long.
                        if matches!(
                            error,
                            Error::Busy | Error::TooLong | Error::Unavailable | Error::Interrupted
                        ) {
                            stuck.insert(organization);
                            *waited.entry(organization).or_default() += 1;
                        }
                        tried.push(member);
                        failed = Some(error);
                    }
                }
            }
            // The list is read again until nobody is left, so that what is stuck costs its time once for many.
            if ended >= usize::try_from(IN_A_ROUND).unwrap_or(100) {
                return Ok(ended);
            }
        }
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, member) = (walk.store, walk.by, walk.side.member.membership);
    let at = OffsetDateTime::now_utc() + time::Duration::days(1);
    let done = store.set_leave_date(by, member, at).await;
    walk.did("set_leave_date", done).await;
    let done = store.take_back_leave_date(by, member).await;
    walk.did("take_back_leave_date", done).await;
    let shared = walk.side.shared.membership;
    let done = store.set_leave_dates(by, &[shared], at).await;
    walk.did("set_leave_dates", done).await;
    // A date that has come, which the program ends by itself.
    let due = format!(
        "DELETE FROM leaving_dates;
        INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_by_membership, set_as)
        VALUES ('{}', '{member}', now(), '{}', 'admin')",
        walk.side.organization, walk.side.admin.membership,
    );
    walk.prepare(due).await;
    let done = store.end_by_date(walk.side.organization, member).await;
    walk.did("end_by_date", done).await;
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Departures, Failure, Management, NotAllowed, Organizations, Reported, Thing,
    };
    use sqlx::{AssertSqlSafe, Connection, Executor};

    use super::*;
    use crate::manage::tests::inside;
    use crate::testing::{Fixture, open};

    /// To the microsecond, which is what the database keeps.
    fn now() -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        now - time::Duration::nanoseconds(i64::from(now.nanosecond() % 1000))
    }

    /// Without the date that the fixture has for the tests of the walls.
    async fn fixture() -> Fixture {
        let fixture = Fixture::create().await;
        fixture.database.run("DELETE FROM leaving_dates").await;
        fixture
    }

    fn in_days(days: i64) -> OffsetDateTime {
        now() + time::Duration::days(days)
    }

    /// The hour has come and gone, as when the program was off meanwhile.
    async fn come(fixture: &Fixture, id: MembershipId, ago: &str) {
        let sql = format!(
            "UPDATE leaving_dates SET leaves_at = now() - interval '{ago}' WHERE membership_id = '{id}'"
        );
        fixture.database.run(sql).await;
    }

    async fn dates(fixture: &Fixture) -> String {
        let count = "SELECT count(*)::text FROM leaving_dates";
        fixture.database.value(count).await
    }

    async fn entries(fixture: &Fixture, kind: &str) -> String {
        let count = format!("SELECT count(*)::text FROM audit_log WHERE kind = '{kind}'");
        fixture.database.value(count).await
    }

    async fn is_here(fixture: &Fixture, id: MembershipId) -> bool {
        let here = format!("SELECT (ended_at IS NULL)::text FROM memberships WHERE id = '{id}'");
        fixture.database.value(here).await == "true"
    }

    fn refused<T>(why: impl Into<Error>) -> Result<T> {
        Err(why.into())
    }

    #[tokio::test]
    async fn whoever_is_due_is_ended_in_the_name_of_whoever_set_the_date() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let me = a.member.membership;
        let at = in_days(3);
        let set = store.set_leave_date(&admin, me, at).await.unwrap();
        assert_eq!((set.at, set.is_held), (at, false));
        // Nothing has changed, and the hour is not here.
        assert_eq!(store.end_who_is_due().await, Ok(0));
        assert!(is_here(&fixture, me).await);
        let shown = store.person(&admin, me).await.unwrap();
        assert_eq!(shown.leaving, Some(set.clone()));

        // The program was off when it came.
        come(&fixture, me, "2 days").await;
        let begun = now() - time::Duration::seconds(5);
        assert_eq!(store.end_who_is_due().await, Ok(1));
        assert!(!is_here(&fixture, me).await);
        assert_eq!(dates(&fixture).await, "0");
        let Reported::Of(report) = store.departure(&admin, me, now()).await.unwrap() else {
            panic!("there is a report");
        };
        let left = report.left.unwrap();
        assert!(matches!(left.by, Maker::Person(by) if by.id == a.admin.membership));
        // By the database's clock, and two days after it was due.
        assert!(left.at >= begun, "{}", left.at);
        let due = left.due.unwrap();
        assert!((left.at - due - time::Duration::days(2)).abs() < time::Duration::minutes(1));
        let said = "SELECT actor || ' ' || (details ->> 'on_date' IS NOT NULL)::text
            FROM audit_log WHERE kind = 'membership_ended'";
        assert_eq!(fixture.database.value(said).await, "person true");
        assert_eq!(store.end_who_is_due().await, Ok(0));
    }

    /// Both see it as due, and one of them does it.
    #[tokio::test]
    async fn two_copies_at_the_hour_end_somebody_once() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let other = open(&fixture.database.url()).await;
        let admin = inside(store, a, &a.admin).await;
        let me = a.member.membership;
        store.set_leave_date(&admin, me, in_days(1)).await.unwrap();
        come(&fixture, me, "1 second").await;
        let held = format!(
            "BEGIN; SELECT FROM organizations WHERE id = '{}' FOR UPDATE",
            a.organization
        );
        let mut holder = fixture.database.superuser().await;
        holder.execute(AssertSqlSafe(held)).await.unwrap();
        let (first, second, ()) =
            tokio::join!(store.end_who_is_due(), other.end_who_is_due(), async {
                fixture.database.until_waiting(2, || false).await;
                holder.execute("COMMIT").await.unwrap();
            });
        assert_eq!(first.unwrap() + second.unwrap(), 1);
        assert_eq!(entries(&fixture, "membership_ended").await, "1");
        let reports = "SELECT count(*)::text FROM departures WHERE membership_id = ";
        let reports = format!("{reports}'{me}'");
        assert_eq!(fixture.database.value(reports).await, "1");
        holder.close().await.unwrap();
    }

    /// Asked before the hour, it counts, though the hour passes while it waits. After the hour nothing is
    /// taken back.
    #[tokio::test]
    async fn a_date_is_taken_back_until_the_hour_and_not_after() {
        let fixture = fixture().await;
        let (store, a) = (&crate::testing::patient(&fixture.store), &fixture.a);
        let other = open(&fixture.database.url()).await;
        let admin = inside(store, a, &a.admin).await;
        let me = a.member.membership;
        store.set_leave_date(&admin, me, in_days(1)).await.unwrap();
        come(&fixture, me, "-2 seconds").await;
        let held = format!(
            "BEGIN; SELECT FROM organizations WHERE id = '{}' FOR UPDATE",
            a.organization
        );
        let mut holder = fixture.database.superuser().await;
        holder.execute(AssertSqlSafe(held.clone())).await.unwrap();
        let (taken, ended, ()) = tokio::join!(
            store.take_back_leave_date(&admin, me),
            async {
                // After the take-back is in line, and after the hour.
                fixture.database.until_waiting(1, || false).await;
                tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
                other.end_who_is_due().await
            },
            async {
                fixture.database.until_waiting(2, || false).await;
                holder.execute("COMMIT").await.unwrap();
            }
        );
        assert!(taken.is_ok(), "{taken:?}");
        assert_eq!(ended, Ok(0));
        assert!(is_here(&fixture, me).await);

        store.set_leave_date(&admin, me, in_days(1)).await.unwrap();
        come(&fixture, me, "1 second").await;
        let late = store.take_back_leave_date(&admin, me).await;
        assert_eq!(late, refused(OrganizationFailure::LeaveDatePassed));
        assert_eq!(store.end_who_is_due().await, Ok(1));
        let gone = store.take_back_leave_date(&admin, me).await;
        assert_eq!(gone, refused(Failure::NotFound(Thing::Person)));
        holder.close().await.unwrap();
    }

    #[tokio::test]
    async fn a_date_is_refused_as_the_end_would_be_and_nothing_is_written() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        store
            .give_role(&operator, a.shared.membership, Role::Owner)
            .await
            .unwrap();
        let admin = inside(store, a, &a.admin).await;
        let owner = inside(store, a, &a.shared).await;
        let was = entries(&fixture, "leave_date_set").await;
        let at = in_days(1);
        let (theirs, me) = (a.shared.membership, a.member.membership);
        let set = async |by: &Acting, who, at| store.set_leave_date(by, who, at).await;
        assert_eq!(
            set(&admin, theirs, at).await,
            refused(NotAllowed::AboveOwnRole)
        );
        assert_eq!(
            set(&owner, theirs, at).await,
            refused(NotAllowed::LastOwner)
        );
        assert_eq!(
            set(&operator, theirs, at).await,
            refused(NotAllowed::LastOwner)
        );
        let passed = refused(OrganizationFailure::LeaveDatePassed);
        assert_eq!(
            set(&admin, me, now() - time::Duration::seconds(1)).await,
            passed
        );
        let missing = refused(Failure::NotFound(Thing::Person));
        for gone in [a.ended.membership, fixture.b.member.membership] {
            assert_eq!(set(&admin, gone, at).await, missing);
        }
        assert_eq!(dates(&fixture).await, "0");
        assert_eq!(entries(&fixture, "leave_date_set").await, was);
        let none = store.take_back_leave_date(&admin, me).await;
        assert_eq!(none, refused(OrganizationFailure::NoLeaveDate));
        // An owner's date is an owner's to take back.
        set(&operator, a.admin.membership, at).await.unwrap();
        store
            .give_role(&operator, a.admin.membership, Role::Owner)
            .await
            .unwrap();
        store.give_role(&operator, me, Role::Admin).await.unwrap();
        let lower = inside(store, a, &a.member).await;
        let back = store.take_back_leave_date(&lower, a.admin.membership).await;
        assert_eq!(back, refused(NotAllowed::AboveOwnRole));
        assert_eq!(dates(&fixture).await, "1");
    }

    #[tokio::test]
    async fn a_date_for_a_list_is_set_for_all_or_for_nobody() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let (me, shared) = (a.member.membership, a.shared.membership);
        let (nobody, at) = (MembershipId::new(), in_days(1));
        let said = store.set_leave_dates(&admin, &[me, nobody], at).await;
        let Err(Error::Management(Failure::NotAll(refused))) = said else {
            panic!("{said:?}");
        };
        let of: Vec<_> = refused.iter().map(|one| (one.id, &one.why)).collect();
        assert_eq!(of, [(nobody, &Failure::NotFound(Thing::Person))]);
        assert_eq!(dates(&fixture).await, "0");
        assert_eq!(entries(&fixture, "leave_date_set").await, "0");

        let set = store.set_leave_dates(&admin, &[me, shared, me], at).await;
        let of: Vec<_> = set
            .unwrap()
            .iter()
            .map(|one| (one.0.id, one.1.at))
            .collect();
        assert_eq!(of, [(me, at), (shared, at)]);
        assert_eq!(entries(&fixture, "leave_date_set").await, "2");
        assert!(is_here(&fixture, me).await);
    }

    #[tokio::test]
    async fn the_last_owner_stays_and_owners_are_told() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let (first, second) = (a.admin.membership, a.shared.membership);
        for owner in [first, second] {
            store
                .give_role(&operator, owner, Role::Owner)
                .await
                .unwrap();
        }
        let by = inside(store, a, &a.admin).await;
        store.set_leave_date(&by, second, in_days(1)).await.unwrap();
        store
            .take_role(&operator, first, Role::Owner)
            .await
            .unwrap();
        come(&fixture, second, "1 second").await;
        assert_eq!(store.end_who_is_due().await, Ok(0));
        assert!(is_here(&fixture, second).await);
        assert_eq!(store.end_who_is_due().await, Ok(0));
        assert_eq!(entries(&fixture, "leave_date_held").await, "1");
        let owner = inside(store, a, &a.shared).await;
        let known = store.dates_to_know(&owner).await.unwrap();
        assert_eq!(known.len(), 1);
        assert!(known[0].date.is_held);
        // The only owner takes it away, though nobody could end them.
        store.take_back_leave_date(&owner, second).await.unwrap();
        assert_eq!(dates(&fixture).await, "0");
    }

    #[tokio::test]
    async fn what_was_decided_is_done_and_a_higher_role_since_is_told() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        store
            .give_role(&operator, a.shared.membership, Role::Owner)
            .await
            .unwrap();
        let admin = inside(store, a, &a.admin).await;
        let me = a.member.membership;
        store.set_leave_date(&admin, me, in_days(1)).await.unwrap();
        // Since then they were made an owner, and whoever set the date may not manage people any more.
        store.give_role(&operator, me, Role::Owner).await.unwrap();
        store
            .take_role(&operator, a.admin.membership, Role::Admin)
            .await
            .unwrap();
        come(&fixture, me, "1 second").await;
        assert_eq!(store.end_who_is_due().await, Ok(1));
        let owner = inside(store, a, &a.shared).await;
        let known = store.dates_to_know(&owner).await.unwrap();
        assert_eq!(known.len(), 1);
        assert!(known[0].was_owner_by_then);
        assert_eq!(known[0].member.id, me);
        // Whoever comes back has no date, and nothing is told of the one before. Only joining brings somebody
        // back, so the trigger that says so is off here and the others are not.
        let back = format!(
            "ALTER TABLE memberships DISABLE TRIGGER begins_again_by_joining;
            UPDATE memberships SET ended_at = NULL, back_since = now() WHERE id = '{me}';
            ALTER TABLE memberships ENABLE TRIGGER begins_again_by_joining"
        );
        fixture.database.run(back).await;
        assert_eq!(dates(&fixture).await, "0");
    }

    #[tokio::test]
    async fn a_date_is_moved_and_goes_when_the_membership_ends_by_hand() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        let me = a.member.membership;
        let (first, second) = (in_days(1), in_days(2));
        for at in [first, second, second] {
            store.set_leave_date(&admin, me, at).await.unwrap();
        }
        assert_eq!(dates(&fixture).await, "1");
        assert_eq!(entries(&fixture, "leave_date_set").await, "2");
        let shown = store.person(&admin, me).await.unwrap();
        assert_eq!(shown.leaving.unwrap().at, second);
        store.end_membership(&admin, me, now()).await.unwrap();
        assert_eq!(dates(&fixture).await, "0");
        let Reported::Of(report) = store.departure(&admin, me, now()).await.unwrap() else {
            panic!("there is a report");
        };
        assert_eq!(report.left.unwrap().due, None);
    }

    /// The program looks for what has come and sees nothing else.
    #[tokio::test]
    async fn the_program_sees_of_the_dates_what_has_come() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let admin = inside(store, a, &a.admin).await;
        store
            .set_leave_date(&admin, a.member.membership, in_days(1))
            .await
            .unwrap();
        let count = async || {
            store
                .system(System::Jobs, |mut tx| async move {
                    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM leaving_dates")
                        .fetch_one(tx.connection())
                        .await?;
                    Ok::<_, Error>((tx, count))
                })
                .await
        };
        assert_eq!(count().await, Ok(0));
        come(&fixture, a.member.membership, "1 second").await;
        assert_eq!(count().await, Ok(1));
    }

    #[tokio::test]
    async fn a_date_ends_with_its_organization_and_one_brought_back_has_none() {
        let fixture = fixture().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        for side in [a, b] {
            let admin = inside(store, side, &side.admin).await;
            let me = side.member.membership;
            store.set_leave_date(&admin, me, in_days(1)).await.unwrap();
        }
        let operator = Acting::operator(a.organization);
        let name = format!(
            "SELECT name FROM organizations WHERE id = '{}'",
            a.organization
        );
        let name = fixture.database.value(name).await;
        store.end_organization(&operator, &name).await.unwrap();
        // The other one keeps its date.
        assert_eq!(dates(&fixture).await, "1");
        // Also one that the program had read as due before the organization ended.
        assert_eq!(
            store.end_by_date(a.organization, a.member.membership).await,
            refused(Error::Ended)
        );
        assert!(store.bring_back(&operator).await.unwrap().is_some());
        assert_eq!(dates(&fixture).await, "1");
        come(&fixture, b.member.membership, "1 second").await;
        assert_eq!(store.end_who_is_due().await, Ok(1));
        assert!(is_here(&fixture, a.member.membership).await);
    }

    /// What an owner decided about an admin is not theirs to undo, and after the hour nobody undoes anything.
    #[tokio::test]
    async fn nobody_takes_back_or_moves_what_somebody_else_decided_about_them() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let owns = store.give_role(&operator, a.shared.membership, Role::Owner);
        owns.await.unwrap();
        let owner = inside(store, a, &a.shared).await;
        let leaver = inside(store, a, &a.admin).await;
        let me = a.admin.membership;
        let set = store.set_leave_date(&owner, me, in_days(1)).await.unwrap();
        assert!(!set.is_theirs);
        let decided = refused(OrganizationFailure::LeaveDateDecided);
        assert_eq!(store.take_back_leave_date(&leaver, me).await, decided);
        for at in [set.at, in_days(700)] {
            assert_eq!(store.set_leave_date(&leaver, me, at).await, decided);
        }
        come(&fixture, me, "1 second").await;
        let passed = refused(OrganizationFailure::LeaveDatePassed);
        for by in [&leaver, &owner] {
            assert_eq!(store.set_leave_date(by, me, in_days(9)).await, passed);
            assert_eq!(store.take_back_leave_date(by, me).await, passed);
        }
        assert_eq!(dates(&fixture).await, "1");
    }

    /// Their own date they move and take back, until somebody else makes it theirs, also with the same time.
    #[tokio::test]
    async fn whoever_set_their_own_date_takes_it_back_until_somebody_else_decides() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let owns = store.give_role(&operator, a.shared.membership, Role::Owner);
        owns.await.unwrap();
        let owner = inside(store, a, &a.shared).await;
        let leaver = inside(store, a, &a.admin).await;
        let me = a.admin.membership;
        let set = store.set_leave_date(&leaver, me, in_days(1)).await.unwrap();
        assert!(set.is_theirs);
        let moved = store.set_leave_date(&leaver, me, in_days(2)).await.unwrap();
        store.take_back_leave_date(&leaver, me).await.unwrap();
        store.set_leave_date(&leaver, me, moved.at).await.unwrap();
        let same = store.set_leave_date(&owner, me, moved.at).await.unwrap();
        assert!(!same.is_theirs);
        let decided = refused(OrganizationFailure::LeaveDateDecided);
        assert_eq!(store.take_back_leave_date(&leaver, me).await, decided);
    }

    /// Some of each organization in turn: the many of one do not keep somebody of another here.
    #[tokio::test]
    async fn the_many_of_one_organization_do_not_keep_those_of_another_here() {
        let fixture = fixture().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let many = format!(
            "SET session_replication_role = replica;
            CREATE TEMP TABLE new AS
                SELECT uuidv7() AS person, uuidv7() AS member, n FROM generate_series(1, 20) n;
            INSERT INTO people (id, name) SELECT person, 'P ' || n FROM new;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT member, '{}', person, 'P ' || n, 'p' || n || '@example.com' FROM new;
            INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_as)
                SELECT '{}', member, now() - interval '1 hour', 'owner' FROM new;
            INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_as)
                VALUES ('{}', '{}', now(), 'owner')",
            a.organization, a.organization, b.organization, b.member.membership
        );
        fixture.database.run(many).await;
        assert_eq!(store.end_who_is_due().await, Ok(21));
        // The one of the other had their turn after the first of the many.
        let before = format!(
            "SELECT count(*)::text FROM memberships WHERE organization_id = '{}' AND ended_at < (
                SELECT ended_at FROM memberships WHERE id = '{}')
                AND name LIKE 'P %'",
            a.organization, b.member.membership
        );
        assert_eq!(fixture.database.value(before).await, "1");
    }

    /// So many more of `organization`, all due a minute ago. Gives them in the order of their dates.
    async fn many_due(
        fixture: &Fixture,
        organization: OrganizationId,
        many: usize,
        tag: &str,
    ) -> Vec<String> {
        let more = format!(
            "SET session_replication_role = replica;
            CREATE TEMP TABLE new AS
                SELECT uuidv7() AS person, uuidv7() AS member, n FROM generate_series(1, {many}) n;
            INSERT INTO people (id, name) SELECT person, '{tag} ' || n FROM new;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT member, '{organization}', person, '{tag} ' || n, '{tag}' || n || '@example.com' FROM new;
            INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_as)
                SELECT '{organization}', member, now() - interval '1 minute' + n * interval '1 millisecond',
                    'owner' FROM new;
            DROP TABLE new"
        );
        fixture.database.run(more).await;
        let all = format!(
            "SELECT string_agg(membership_id::text, ',' ORDER BY leaves_at) FROM leaving_dates
            WHERE organization_id = '{organization}'"
        );
        let all = fixture.database.value(all).await;
        all.split(',').map(str::to_owned).collect()
    }

    async fn due_of(fixture: &Fixture, organization: OrganizationId) -> String {
        let count = format!(
            "SELECT count(*)::text FROM leaving_dates WHERE organization_id = '{organization}'"
        );
        fixture.database.value(count).await
    }

    /// Those whose end does not work keep nobody else from theirs, of their own organization either.
    #[tokio::test]
    async fn who_cannot_be_ended_keeps_nobody_else_here() {
        let fails = "RAISE EXCEPTION 'odd' USING ERRCODE = 'P0001'";
        for (failing, how) in [(5, fails), (1, "PERFORM pg_sleep(60)")] {
            let fixture = fixture().await;
            let (a, b) = (fixture.a.organization, fixture.b.organization);
            let ours = many_due(&fixture, a, 12, "a").await;
            many_due(&fixture, b, 3, "b").await;
            let list: Vec<_> = ours[..failing]
                .iter()
                .map(|one| format!("'{one}'"))
                .collect();
            let trigger = format!(
                "CREATE FUNCTION public.odd() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
                    IF NEW.id IN ({}) AND NEW.ended_at IS NOT NULL THEN {how}; END IF;
                    RETURN NEW; END $$;
                CREATE TRIGGER odd BEFORE UPDATE ON memberships FOR EACH ROW
                    EXECUTE FUNCTION public.odd()",
                list.join(",")
            );
            fixture.database.run(trigger).await;
            let store = open(&fixture.database.url()).await;
            let within = std::time::Duration::from_secs(60);
            let ended = tokio::time::timeout(within, store.end_who_is_due()).await;
            assert_eq!(ended, Ok(Ok(15 - failing)), "{how}");
            assert_eq!(due_of(&fixture, a).await, failing.to_string(), "{how}");
            assert_eq!(due_of(&fixture, b).await, "0", "{how}");
            // What is left is said to have failed.
            let again = tokio::time::timeout(within, store.end_who_is_due()).await;
            assert!(matches!(again, Ok(Err(_))), "{how}: {again:?}");
        }
    }

    /// An organization that somebody holds is waited for twice in a call, not once for each of its people.
    #[tokio::test]
    async fn one_that_is_held_is_waited_for_twice_at_most() {
        let fixture = fixture().await;
        let (a, b) = (fixture.a.organization, fixture.b.organization);
        many_due(&fixture, a, 20, "a").await;
        many_due(&fixture, b, 20, "b").await;
        let mut holder = fixture.database.superuser().await;
        let held = format!("BEGIN; SELECT FROM organizations WHERE id = '{a}' FOR UPDATE");
        holder.execute(AssertSqlSafe(held)).await.unwrap();
        let patience = std::time::Duration::from_secs(2);
        let store = open(&fixture.database.url()).await.with_patience(patience);
        let began = std::time::Instant::now();
        assert_eq!(store.end_who_is_due().await, Ok(20));
        // Twenty waits would be twenty times the patience.
        assert!(began.elapsed() < patience * 10, "{:?}", began.elapsed());
        assert_eq!(due_of(&fixture, a).await, "20");
        assert_eq!(due_of(&fixture, b).await, "0");
        holder.close().await.unwrap();
    }

    /// Should a date stand where nobody can be ended, a call comes to an end all the same.
    #[tokio::test]
    async fn a_date_that_ends_nobody_is_not_asked_for_again_in_the_same_call() {
        let fixture = fixture().await;
        let a = &fixture.a;
        let left = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() WHERE id = '{1}';
            INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_as)
                VALUES ('{0}', '{1}', now(), 'owner')",
            a.organization, a.member.membership
        );
        fixture.database.run(left).await;
        let done = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            fixture.store.end_who_is_due(),
        )
        .await;
        assert_eq!(done, Ok(Ok(0)));
    }

    /// Another copy was first at all that a round found. That none is left is not said before it is so.
    #[tokio::test]
    async fn a_round_that_another_copy_did_is_not_the_end_of_the_dates() {
        let fixture = fixture().await;
        let (store, a) = (&crate::testing::patient(&fixture.store), &fixture.a);
        let people = [&a.member, &a.admin, &a.shared];
        let ids = people.map(|one| one.membership);
        let operator = Acting::operator(a.organization);
        for (n, id) in ids.into_iter().enumerate() {
            store
                .set_leave_date(&operator, id, in_days(1))
                .await
                .unwrap();
            come(&fixture, id, &format!("{} minutes", 3 - n)).await;
        }
        let more = format!(
            "SET session_replication_role = replica;
            CREATE TEMP TABLE new AS
                SELECT uuidv7() AS person, uuidv7() AS member, n FROM generate_series(1, 3) n;
            INSERT INTO people (id, name) SELECT person, 'P ' || n FROM new;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT member, '{0}', person, 'P ' || n, 'p' || n || '@example.com' FROM new;
            INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_as)
                SELECT '{0}', member, now(), 'owner' FROM new",
            a.organization
        );
        fixture.database.run(more).await;
        let held = format!(
            "BEGIN; SELECT FROM organizations WHERE id = '{}' FOR UPDATE",
            a.organization
        );
        let mut holder = fixture.database.superuser().await;
        holder.execute(AssertSqlSafe(held)).await.unwrap();
        let (ended, ()) = tokio::join!(store.end_who_is_due(), async {
            fixture.database.until_waiting(1, || false).await;
            // As the other copy leaves them: the first five have no date any more.
            let first = "DELETE FROM leaving_dates WHERE membership_id IN (
                SELECT membership_id FROM leaving_dates ORDER BY leaves_at, membership_id LIMIT 5);
                COMMIT";
            holder.execute(first).await.unwrap();
        });
        assert_eq!(ended, Ok(1));
        assert_eq!(dates(&fixture).await, "0");
        holder.close().await.unwrap();
    }

    /// A date that was moved, or held, since the list of those due was read ends nobody.
    #[tokio::test]
    async fn a_date_that_moved_since_it_was_found_ends_nobody() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        let me = a.member.membership;
        store
            .set_leave_date(&operator, me, in_days(1))
            .await
            .unwrap();
        let ends = store.end_by_date(a.organization, me).await;
        assert!(!ends.unwrap());
        come(&fixture, me, "1 second").await;
        let held = "UPDATE leaving_dates SET held_at = now()";
        fixture.database.run(held).await;
        let ends = store.end_by_date(a.organization, me).await;
        assert!(!ends.unwrap());
        assert!(is_here(&fixture, me).await);
        assert_eq!(entries(&fixture, "leave_date_held").await, "0");
    }

    /// Two copies work through the dates side by side. Neither says that none is left while some are due.
    #[tokio::test]
    async fn neither_of_two_copies_is_done_while_somebody_is_due() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let other = open(&fixture.database.url()).await;
        let many = format!(
            "SET session_replication_role = replica;
            CREATE TEMP TABLE new AS
                SELECT uuidv7() AS person, uuidv7() AS member, n FROM generate_series(1, 30) n;
            INSERT INTO people (id, name) SELECT person, 'P ' || n FROM new;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT member, '{0}', person, 'P ' || n, 'p' || n || '@example.com' FROM new;
            INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_as)
                SELECT '{0}', member, now(), 'owner' FROM new",
            a.organization
        );
        fixture.database.run(many).await;
        let works = async |one: &Store| {
            let mut ended = 0;
            for _ in 0..100 {
                let done = one.end_who_is_due().await.unwrap();
                if done == 0 {
                    assert_eq!(dates(&fixture).await, "0");
                    return ended;
                }
                ended += done;
            }
            panic!("it does not come to an end");
        };
        let (first, second) = tokio::join!(works(store), works(&other));
        assert_eq!(first + second, 30);
        assert_eq!(store.due_to_leave().await, Ok(0));
    }

    #[tokio::test]
    async fn how_many_are_still_due_counts_no_date_that_is_held_or_to_come() {
        let fixture = fixture().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let operator = Acting::operator(a.organization);
        for id in [a.member.membership, a.admin.membership, a.shared.membership] {
            store
                .set_leave_date(&operator, id, in_days(1))
                .await
                .unwrap();
        }
        come(&fixture, a.member.membership, "1 second").await;
        come(&fixture, a.admin.membership, "1 second").await;
        let held = format!(
            "UPDATE leaving_dates SET held_at = now() WHERE membership_id = '{}'",
            a.admin.membership
        );
        fixture.database.run(held).await;
        assert_eq!(store.due_to_leave().await, Ok(1));
    }
}
