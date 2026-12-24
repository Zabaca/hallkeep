//! The audit log. An entry is written in the transaction of what it tells of, so there is
//! never one without the other: each `record` is on a transaction, and there is no other way.

use hallkeep_core::{
    Actor, Entry as Shown, EntryActor, EntryFilter, EntryId, Event, Listed, Page, Place,
};
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::manage::{listed, rows_of};
use crate::scope::{AsPerson, InOrganization, System, Tx};

impl Tx<InOrganization> {
    pub async fn record(&mut self, actor: Actor, event: &Event) -> Result<()> {
        let entry = Entry {
            organization: Some(self.organization()),
            ..Entry::by(actor, event)
        };
        entry.write(self.connection()).await
    }

    /// Something that happened to somebody. `member` is None when it is not known who, or they are
    /// no member. `reference` is what they were shown.
    pub(crate) async fn record_for(
        &mut self,
        member: Option<Uuid>,
        reference: &str,
        event: &Event,
    ) -> Result<()> {
        let entry = Entry {
            organization: Some(self.organization()),
            actor_id: member,
            ..Entry::for_somebody(reference, event)
        };
        entry.write(self.connection()).await
    }

    /// The newest first. Whose page something happened in is not told.
    pub(crate) async fn entries(
        &mut self,
        filter: &EntryFilter,
        page: Page<EntryId>,
    ) -> Result<Listed<Shown>> {
        let mut query = select_entries("", self.organization(), filter, page);
        let rows = query.build().fetch_all(self.connection()).await?;
        listed(rows, page.limit, shown)
    }
}

/// Only what is asked for is in the query, so that Postgres reads along the index for it, which has the
/// entries in this order. `before` goes in front, to have the query explained.
fn select_entries(
    before: &str,
    organization: Uuid,
    filter: &EntryFilter,
    page: Page<EntryId>,
) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::new(before);
    query.push(
        "SELECT l.id, l.at, l.kind, l.actor, l.actor_id, l.actor_name, l.reference, l.details::text
        FROM ",
    );
    // What names something is found first, and then each entry, never the other way around.
    let (at, id) = if let Some(about) = filter.about {
        query.push(
            "audit_log_about o CROSS JOIN LATERAL (
                SELECT * FROM audit_log WHERE id = o.entry_id OFFSET 0) l
            WHERE o.about = ",
        );
        query.push_bind(about).push(" AND o.organization_id = ");
        query
            .push_bind(organization)
            .push(" AND l.organization_id = o.organization_id");
        ("o.at", "o.entry_id")
    } else {
        query.push("audit_log l WHERE l.organization_id = ");
        query.push_bind(organization);
        ("l.at", "l.id")
    };
    if let Some(kind) = &filter.kind {
        query.push(" AND l.kind = ").push_bind(kind.clone());
    }
    if let Some(actor) = filter.actor {
        query.push(" AND l.actor_id = ").push_bind(actor);
    }
    if let Some(reference) = &filter.reference {
        query
            .push(" AND l.reference = ")
            .push_bind(reference.clone());
    }
    if let Some(from) = filter.from {
        query.push(format!(" AND {at} >= ")).push_bind(from);
    }
    if let Some(until) = filter.until {
        query.push(format!(" AND {at} < ")).push_bind(until);
    }
    if let Some(after) = page.after.map(EntryId::as_uuid) {
        query.push(format!(
            " AND ({at}, {id}) < ((SELECT at FROM audit_log WHERE organization_id = "
        ));
        query.push_bind(organization).push(" AND id = ");
        query
            .push_bind(after)
            .push("), ")
            .push_bind(after)
            .push(")");
    }
    query.push(format!(" ORDER BY {at} DESC, {id} DESC LIMIT "));
    query.push_bind(rows_of(page));
    query
}

fn shown(row: &PgRow) -> Result<Shown> {
    Ok(Shown {
        id: EntryId::from_uuid(row.try_get("id")?),
        at: row.try_get("at")?,
        kind: row.try_get("kind")?,
        actor: EntryActor {
            kind: row.try_get("actor")?,
            id: row.try_get("actor_id")?,
            name: row.try_get("actor_name")?,
        },
        reference: row.try_get("reference")?,
        details: row.try_get("details")?,
    })
}

impl Tx<AsPerson> {
    /// Something the person did, for the log of the organization they did it in. Without a place it
    /// goes to no organization's log, and only an operator reads it.
    ///
    /// `reference` is what the person was shown to quote.
    pub async fn record(
        &mut self,
        place: Option<Place>,
        reference: Option<&str>,
        event: &Event,
    ) -> Result<()> {
        let entry = Entry {
            organization: place.map(|place| place.organization.as_uuid()),
            person: Some(self.person()),
            actor: "person",
            actor_id: place.map(|place| place.membership.as_uuid()),
            reference,
            event,
        };
        entry.write(self.connection()).await
    }
}

impl Tx<System> {
    /// Something that concerns no organization.
    pub async fn record(&mut self, actor: Actor, event: &Event) -> Result<()> {
        Entry::by(actor, event).write(self.connection()).await
    }

    /// Something somebody did, when it is not known who. `reference` is what they were shown.
    pub(crate) async fn record_for(&mut self, reference: &str, event: &Event) -> Result<()> {
        Entry::for_somebody(reference, event)
            .write(self.connection())
            .await
    }
}

struct Entry<'a> {
    organization: Option<Uuid>,
    /// Whose page this happened in.
    person: Option<Uuid>,
    actor: &'static str,
    /// A membership or an agent, never a person.
    actor_id: Option<Uuid>,
    reference: Option<&'a str>,
    event: &'a Event,
}

impl<'a> Entry<'a> {
    fn by(actor: Actor, event: &'a Event) -> Self {
        let (actor, actor_id) = match actor {
            Actor::Person(membership) => ("person", Some(membership.as_uuid())),
            Actor::Agent(agent) => ("agent", Some(agent.as_uuid())),
            Actor::Operator => ("operator", None),
            Actor::System => ("system", None),
        };
        Self {
            organization: None,
            person: None,
            actor,
            actor_id,
            reference: None,
            event,
        }
    }

    fn for_somebody(reference: &'a str, event: &'a Event) -> Self {
        Self {
            actor: "person",
            reference: Some(reference),
            ..Self::by(Actor::System, event)
        }
    }

    async fn write(self, connection: &mut PgConnection) -> Result<()> {
        let (kind, details) = stored(self.event)?;
        sqlx::query(
            "INSERT INTO audit_log
                (id, organization_id, person_id, actor, actor_id, actor_name, reference, kind, details)
            VALUES ($1, $2, $3, $4, $5, coalesce(
                (SELECT name FROM memberships WHERE organization_id = $2 AND id = $5),
                (SELECT name FROM agents WHERE organization_id = $2 AND id = $5)
            ), $6, $7, $8)",
        )
        .bind(Uuid::now_v7())
        .bind(self.organization)
        .bind(self.person)
        .bind(self.actor)
        .bind(self.actor_id)
        .bind(self.reference)
        .bind(kind)
        .bind(details)
        .execute(connection)
        .await?;
        Ok(())
    }
}

/// The kind has a column of its own, to filter by, and the rest is the details.
fn stored(event: &Event) -> Result<(String, Value)> {
    if let Ok(Value::Object(mut details)) = serde_json::to_value(event)
        && let Some(Value::String(kind)) = details.remove("kind")
    {
        return Ok((kind, Value::Object(details)));
    }
    Err(Error::Refused {
        state: "encode".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Mention, OrganizationId, Reason};
    use sqlx::{AssertSqlSafe, Executor};
    use time::OffsetDateTime;

    use super::*;
    use crate::testing::Fixture;

    /// Whatever the log is asked for, Postgres reads as many entries as it answers with, wherever they
    /// are in it.
    #[tokio::test]
    async fn no_question_reads_the_whole_log() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let [often, once, one_actor, nobody] = [(); 4].map(|()| Uuid::now_v7());
        let mut superuser = fixture.database.superuser().await;
        let fill = format!(
            r#"INSERT INTO audit_log (id, organization_id, at, kind, actor, reference, actor_id, details)
            SELECT gen_random_uuid(), '{}', '2026-01-01'::timestamptz + n * interval '1 minute',
                CASE n WHEN 10 THEN 'key_made' ELSE 'app_opened' END, 'agent',
                CASE n WHEN 10 THEN '7KQ2-M4XD' END,
                CASE n WHEN 10 THEN '{one_actor}' ELSE '{often}' END::uuid,
                CASE n WHEN 10 THEN '{{"a": [{{"id": "{once}"}}]}}'
                    ELSE '{{"app": {{"id": "{often}"}}}}' END::jsonb
            FROM generate_series(1, 5000) n;
            ANALYZE audit_log; ANALYZE audit_log_about"#,
            a.organization
        );
        superuser.execute(AssertSqlSafe(fill)).await.unwrap();
        let at = |minute| {
            let begin = OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap();
            Some(begin + time::Duration::minutes(minute))
        };
        let all = EntryFilter::default;
        let kind = |kind: &str| Some(kind.to_owned());
        let page = |after: Option<Uuid>| Page {
            after: after.map(EntryId::from_uuid),
            limit: 10,
        };
        let ask = async |filter: &EntryFilter, page| {
            let mut tx = fixture
                .store
                .begin(InOrganization::from(a.organization))
                .await
                .unwrap();
            let mut explained =
                select_entries("EXPLAIN (ANALYZE) ", a.organization.as_uuid(), filter, page);
            let plan = explained.build_query_scalar::<String>();
            let plan = plan.fetch_all(tx.connection()).await.unwrap().join("\n");
            assert!(
                !plan.contains("Seq Scan") && !plan.contains("Sort"),
                "{plan}"
            );
            let passed_by = plan.lines().filter(|line| line.contains("Rows Removed"));
            let passed_by =
                passed_by.filter_map(|line| line.rsplit(' ').next()?.parse::<u32>().ok());
            assert!(passed_by.sum::<u32>() < 20, "{plan}");
            tx.entries(filter, page).await.unwrap()
        };
        for (filter, count, first) in [
            (
                EntryFilter {
                    kind: kind("app_opened"),
                    ..all()
                },
                10,
                at(5000),
            ),
            (
                EntryFilter {
                    kind: kind("key_made"),
                    ..all()
                },
                1,
                at(10),
            ),
            (
                EntryFilter {
                    kind: kind("app_removed"),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    actor: Some(often),
                    ..all()
                },
                10,
                at(5000),
            ),
            (
                EntryFilter {
                    actor: Some(one_actor),
                    ..all()
                },
                1,
                at(10),
            ),
            (
                EntryFilter {
                    actor: Some(nobody),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    about: Some(often),
                    ..all()
                },
                10,
                at(5000),
            ),
            (
                EntryFilter {
                    about: Some(once),
                    ..all()
                },
                1,
                at(10),
            ),
            (
                EntryFilter {
                    about: Some(nobody),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    reference: Some("7KQ2-M4XD".to_owned()),
                    ..all()
                },
                1,
                at(10),
            ),
            (
                EntryFilter {
                    reference: Some("7KQ2-M4XE".to_owned()),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    from: at(4998),
                    kind: kind("app_opened"),
                    ..all()
                },
                3,
                at(5000),
            ),
            (
                EntryFilter {
                    from: at(20),
                    until: at(30),
                    ..all()
                },
                10,
                at(29),
            ),
            (
                EntryFilter {
                    from: at(20),
                    until: at(22),
                    ..all()
                },
                2,
                at(21),
            ),
            (
                EntryFilter {
                    about: Some(often),
                    from: at(20),
                    until: at(22),
                    ..all()
                },
                2,
                at(21),
            ),
            (
                EntryFilter {
                    about: Some(once),
                    from: at(11),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    about: Some(once),
                    kind: kind("key_made"),
                    actor: Some(one_actor),
                    ..all()
                },
                1,
                at(10),
            ),
        ] {
            let found = ask(&filter, page(None)).await;
            let times: Vec<_> = found.items.iter().map(|entry| entry.at).collect();
            assert_eq!(
                (times.len(), times.first().copied()),
                (count, first),
                "{filter:?}"
            );
            assert!(times.is_sorted_by(|one, next| one > next), "{filter:?}");
        }

        // The next page begins after the last entry of this one, also among those of one moment.
        let same = format!(
            r#"INSERT INTO audit_log (id, organization_id, at, kind, actor, details)
            SELECT gen_random_uuid(), '{}', '2027-01-01', 'app_changed', 'system',
                '{{"app": {{"id": "{nobody}"}}}}' FROM generate_series(1, 25)"#,
            a.organization
        );
        superuser.execute(AssertSqlSafe(same)).await.unwrap();
        for filter in [
            EntryFilter {
                about: Some(nobody),
                ..all()
            },
            EntryFilter {
                kind: kind("app_changed"),
                ..all()
            },
        ] {
            let (mut seen, mut after) = (Vec::new(), None);
            loop {
                let found = ask(&filter, page(after)).await;
                seen.extend(found.items.iter().map(|entry| entry.id.as_uuid()));
                after = seen.last().copied();
                if !found.more {
                    break;
                }
            }
            assert_eq!(seen.len(), 25);
            assert!(seen.is_sorted_by(|one, next| one > next));
        }
    }

    #[tokio::test]
    async fn an_entry_goes_to_the_log_of_its_organization_with_its_change_or_not_at_all() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let event = &Event::AppRefused {
            app: Mention {
                id: a.app,
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            reason: Reason::NoAccess,
        };
        let place = |organization: OrganizationId| Place {
            organization,
            membership: a.member.membership,
        };
        let record = async |organization, fail: bool| {
            let done = fixture
                .store
                .as_person(a.member.person, |mut tx| async move {
                    tx.record(Some(place(organization)), Some("K7Q2"), event)
                        .await?;
                    if fail {
                        return Err(Error::Reference);
                    }
                    Ok((tx, ()))
                });
            done.await
        };
        assert_eq!(record(a.organization, false).await, Ok(()));
        assert_eq!(record(a.organization, true).await, Err(Error::Reference));
        let elsewhere = record(b.organization, false).await;
        assert!(matches!(elsewhere, Err(Error::Refused { .. })));

        let sql = "SELECT string_agg(concat_ws(' ', organization_id, person_id, actor, actor_id,
            actor_name, reference, details), ',') FROM audit_log WHERE kind = 'app_refused'";
        let expected = format!(
            r#"{} {} person {} member K7Q2 {{"app": {{"id": "{}", "name": "wiki", "title": "Wiki"}}, "reason": "no_access"}}"#,
            a.organization,
            a.member.person.as_uuid(),
            a.member.membership,
            a.app
        );
        assert_eq!(fixture.database.value(sql).await, expected);
    }
}
