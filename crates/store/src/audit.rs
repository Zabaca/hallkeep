//! Writing the audit log. An entry is written in the transaction of what it tells of, so there is
//! never one without the other: each `record` is on a transaction, and there is no other way.

use hallkeep_core::{Actor, Event, Place};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::scope::{AsPerson, InOrganization, System, Tx};

impl Tx<InOrganization> {
    pub async fn record(&mut self, actor: Actor, event: &Event) -> Result<()> {
        let entry = Entry {
            organization: Some(self.organization()),
            ..Entry::by(actor, event)
        };
        entry.write(self.connection()).await
    }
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
        let entry = Entry {
            actor: "person",
            reference: Some(reference),
            ..Entry::by(Actor::System, event)
        };
        entry.write(self.connection()).await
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
    use hallkeep_core::{Named, OrganizationId, Reason};

    use super::*;
    use crate::testing::Fixture;

    #[tokio::test]
    async fn an_entry_goes_to_the_log_of_its_organization_with_its_change_or_not_at_all() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let event = &Event::AppRefused {
            app: Named {
                id: a.app,
                name: "Wiki".to_owned(),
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
            r#"{} {} person {} member K7Q2 {{"app": {{"id": "{}", "name": "Wiki"}}, "reason": "no_access"}}"#,
            a.organization,
            a.member.person.as_uuid(),
            a.member.membership,
            a.app
        );
        assert_eq!(fixture.database.value(sql).await, expected);
    }
}
