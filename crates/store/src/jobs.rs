//! Work that waits to be done (ticket 11). Queueing is here for whoever needs it. Taking a job and
//! saying what came of it is ticket 11's.

use hallkeep_core::{Job, JobId, Jobs, NewJob, Whose};
use serde_json::Value;
use time::OffsetDateTime;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::Tx;

impl<S> Tx<S> {
    /// Queues work with the change that it follows from. The same work, by its key, waits only
    /// once: what waits already stays as it is.
    pub async fn queue(&mut self, job: &NewJob) -> Result<()> {
        let (organization, person) = match job.whose {
            Whose::Organization(id) => (Some(id.as_uuid()), None),
            Whose::Person(id) => (None, Some(id.as_uuid())),
            Whose::Nobody => (None, None),
        };
        let Ok(Value::Object(mut data)) = serde_json::to_value(&job.work) else {
            return Err(Error::Refused {
                state: "encode".to_owned(),
            });
        };
        let kind = data.remove("kind");
        sqlx::query(
            "INSERT INTO jobs (id, organization_id, person_id, kind, app_id, data, key, sealed)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT DO NOTHING",
        )
        .bind(job.id.as_uuid())
        .bind(organization)
        .bind(person)
        .bind(kind.as_ref().and_then(Value::as_str))
        .bind(job.app.map(hallkeep_core::AppId::as_uuid))
        .bind(Value::Object(data))
        .bind(&job.key)
        .bind(&job.sealed)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// NOTHING IS TAKEN until ticket 11 writes this, so what is queued waits.
impl Jobs for Store {
    async fn take_jobs(&self, _: OffsetDateTime) -> Result<Vec<Job>> {
        Ok(vec![])
    }

    async fn job_done(&self, _: JobId, _: OffsetDateTime) -> Result<()> {
        Ok(())
    }

    async fn job_failed(
        &self,
        _: JobId,
        _: &str,
        _: Option<OffsetDateTime>,
        _: OffsetDateTime,
    ) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Mention, OrganizationId, SignedOut, Work};
    use uuid::Uuid;

    use super::*;
    use crate::scope::InOrganization;
    use crate::testing::Fixture;

    #[tokio::test]
    async fn the_same_work_waits_once_and_never_for_another_organization() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let (subject, sign_in) = (Uuid::from_u128(7), Uuid::from_u128(8));
        let work = Work::TellSignedOut(SignedOut {
            app: Mention {
                id: a.app,
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            address: "https://wiki.example.com/ended".to_owned(),
            client_id: "wiki-1".to_owned(),
            subject,
            sign_in,
        });
        let queue = async |own: OrganizationId, whose: OrganizationId| {
            let job = NewJob {
                id: JobId::new(),
                whose: Whose::Organization(whose),
                app: Some(a.app),
                key: "told".to_owned(),
                work: work.clone(),
                sealed: None,
            };
            let mut tx = fixture.store.begin(InOrganization::from(own)).await?;
            tx.queue(&job).await?;
            tx.commit().await
        };
        assert_eq!(queue(a.organization, a.organization).await, Ok(()));
        assert_eq!(queue(a.organization, a.organization).await, Ok(()));
        let other = queue(b.organization, a.organization).await;
        assert!(matches!(other, Err(Error::Refused { .. })), "{other:?}");
        // It is all there after the app has gone.
        let removed = format!("DELETE FROM apps WHERE id = '{}'", a.app);
        fixture.database.run(removed).await;
        let sql = "SELECT json_agg(data || jsonb_build_object('kind', kind)) FROM jobs
            WHERE key = 'told'";
        let kept = fixture.database.value(sql).await;
        let kept: Vec<Work> = serde_json::from_str(&kept).unwrap();
        assert_eq!(kept, [work]);
    }
}
