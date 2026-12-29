//! Answers by SAML that wait for their browser, as rows (ticket 45, part e, refusal R68). Who comes by one is nothing
//! that is known here.

use hallkeep_core::{
    BegunTry, OrganizationId, OutsideLoginId, OutsideSaml, PersonId, SamlAnswer, SamlCounts,
    SamlReturned, SamlWaits,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::System;

/// How often it is written down that a certificate signed something.
const NOTED_AFTER: Duration = Duration::HOUR;

impl OutsideSaml for Store {
    async fn begin_saml_try(&self, begun: &BegunTry, now: OffsetDateTime) -> Result<()> {
        self.begin_try("saml_try", begun, now).await
    }

    async fn saml_waits(
        &self,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> Result<Option<SamlWaits>> {
        self.system(System::SignIn, |mut tx| async move {
            let of: Option<Uuid> = sqlx::query_scalar(
                "SELECT organization_id FROM outside_begun b
                WHERE login_id = $1 AND by_saml AND what = 'saml_try' AND expires_at > $2
                    AND NOT EXISTS (SELECT FROM organization_ends e
                        WHERE e.organization_id = b.organization_id AND e.taken_back_at IS NULL)
                LIMIT 1",
            )
            .bind(login.as_uuid())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some(organization) = of.map(OrganizationId::from_uuid) else {
                return Ok((tx, None));
            };
            let mut tx = tx.in_organization(organization).await?;
            // It goes with its login, so that is there.
            let login = tx.outside_login(login).await?;
            let waits = SamlWaits {
                organization,
                login,
            };
            Ok((tx.enter(System::SignIn).await?, Some(waits)))
        })
        .await
    }

    async fn keep_saml_answer(&self, answer: &SamlAnswer, now: OffsetDateTime) -> Result<bool> {
        self.system(System::SignIn, |mut tx| async move {
            // Held, so that of two that come at once the later one takes the place of the other.
            let waits: Option<(Uuid, Uuid, OffsetDateTime)> = sqlx::query_as(
                "SELECT id, organization_id, expires_at FROM outside_begun
                WHERE state_hash = $1 AND login_id = $2 AND what = 'saml_try' AND expires_at > $3
                FOR UPDATE",
            )
            .bind(answer.request.as_slice())
            .bind(answer.login.as_uuid())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some((waits, organization, until)) = waits else {
                return Ok((tx, false));
            };
            sqlx::query("DELETE FROM outside_begun WHERE organization_id = $1 AND answers = $2")
                .bind(organization)
                .bind(waits)
                .execute(tx.connection())
                .await?;
            let organization = OrganizationId::from_uuid(organization);
            let mut tx = tx.in_organization(organization).await?;
            sqlx::query(
                "INSERT INTO outside_begun (id, state_hash, what, organization_id, login_id, answers,
                    sealed, expires_at)
                VALUES ($1, $2, 'saml_answer', $3, $4, $5, $6, $7)",
            )
            .bind(answer.id)
            .bind(answer.value.as_slice())
            .bind(tx.organization())
            .bind(answer.login.as_uuid())
            .bind(waits)
            .bind(&answer.sealed)
            .bind(until)
            .execute(tx.connection())
            .await?;
            Ok((tx.enter(System::SignIn).await?, true))
        })
        .await
    }

    async fn saml_answer(
        &self,
        value: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<SamlReturned>> {
        self.system(System::SignIn, |mut tx| async move {
            let row = sqlx::query(
                "SELECT a.id AS answer, a.sealed AS posted, b.id, b.state_hash::bytea, b.organization_id,
                    b.login_id, b.version, b.person_id, b.sealed
                FROM outside_begun a JOIN outside_begun b
                    ON b.organization_id = a.organization_id AND b.id = a.answers
                WHERE a.state_hash = $1 AND a.what = 'saml_answer' AND a.expires_at > $2
                    AND b.what = 'saml_try'",
            )
            .bind(value.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let returned = |row: PgRow| {
                Ok::<_, Error>(SamlReturned {
                    id: row.try_get("answer")?,
                    sealed: row.try_get("posted")?,
                    begun: BegunTry {
                        id: row.try_get("id")?,
                        state: row.try_get("state_hash")?,
                        organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
                        login: OutsideLoginId::from_uuid(row.try_get("login_id")?),
                        version: row.try_get("version")?,
                        person: PersonId::from_uuid(row.try_get("person_id")?),
                        sealed: row.try_get("sealed")?,
                    },
                })
            };
            let returned = row.map(returned).transpose()?;
            Ok((tx, returned))
        })
        .await
    }

    async fn take_saml_answer(
        &self,
        value: [u8; 32],
        counts: &SamlCounts,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.system(System::SignIn, |mut tx| async move {
            // The answer goes with what it answers.
            let taken: Option<(Uuid, Uuid)> = sqlx::query_as(
                "DELETE FROM outside_begun b USING outside_begun a
                WHERE a.state_hash = $1 AND a.what = 'saml_answer' AND a.expires_at > $2
                    AND b.organization_id = a.organization_id AND b.id = a.answers
                RETURNING b.organization_id, b.login_id",
            )
            .bind(value.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some((organization, login)) = taken else {
                return Ok((tx, false));
            };
            let organization = OrganizationId::from_uuid(organization);
            let mut tx = tx.in_organization(organization).await?;
            let new = sqlx::query(
                "INSERT INTO saml_seen (organization_id, login_id, assertion_hash, expires_at)
                VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
            )
            .bind(tx.organization())
            .bind(login)
            .bind(counts.assertion.as_slice())
            .bind(counts.until)
            .execute(tx.connection())
            .await?;
            let is_new = new.rows_affected() == 1;
            if is_new {
                sqlx::query(
                    "UPDATE outside_certificates SET last_signed_at = $4
                    WHERE organization_id = $1 AND login_id = $2 AND fingerprint::bytea = $3
                        AND (last_signed_at IS NULL OR last_signed_at < $5)",
                )
                .bind(tx.organization())
                .bind(login)
                .bind(counts.certificate.as_slice())
                .bind(now)
                .bind(now - NOTED_AFTER)
                .execute(tx.connection())
                .await?;
            }
            Ok((tx.enter(System::SignIn).await?, is_new))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::digest::{SHA256, digest};
    use hallkeep_core::BEGUN_LASTS;

    use super::*;
    use crate::testing::{Fixture, Side};

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    /// The login by SAML of this side, with the version that it has.
    async fn login(fixture: &Fixture, side: &Side) -> (OutsideLoginId, i64) {
        let of = format!(
            "FROM outside_logins WHERE by_saml AND organization_id = '{}'",
            side.organization
        );
        let id = fixture.database.value(format!("SELECT id {of}")).await;
        let version = fixture.database.value(format!("SELECT version {of}")).await;
        (id.parse().unwrap(), version.parse().unwrap())
    }

    async fn begins(fixture: &Fixture, side: &Side, request: u8) -> BegunTry {
        let (login, version) = login(fixture, side).await;
        let begun = BegunTry {
            id: Uuid::now_v7(),
            state: [request; 32],
            organization: side.organization,
            login,
            version,
            person: side.admin.person,
            sealed: vec![request],
        };
        fixture.store.begin_saml_try(&begun, now()).await.unwrap();
        begun
    }

    fn answer(login: OutsideLoginId, request: u8, value: u8) -> SamlAnswer {
        SamlAnswer {
            id: Uuid::now_v7(),
            value: [value; 32],
            login,
            request: [request; 32],
            sealed: vec![value],
        }
    }

    /// Signed with the certificate that the fixture gives every login.
    fn counts(assertion: u8) -> SamlCounts {
        let certificate = digest(&SHA256, b"certificate");
        SamlCounts {
            assertion: [assertion; 32],
            until: now() + Duration::minutes(6),
            certificate: certificate.as_ref().try_into().unwrap(),
        }
    }

    #[tokio::test]
    async fn an_answer_is_kept_for_a_request_that_waits_at_its_login_and_counts_once() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (of_a, of_b) = (login(&fixture, a).await.0, login(&fixture, b).await.0);
        assert_eq!(store.saml_waits(of_a, now()).await, Ok(None));
        let begun = begins(&fixture, a, 1).await;
        let waits = store.saml_waits(of_a, now()).await.unwrap().unwrap();
        assert_eq!((waits.organization, waits.login.id), (a.organization, of_a));
        assert_eq!(waits.login.kind.saml().unwrap().certificates.len(), 1);
        assert_eq!(store.saml_waits(of_b, now()).await, Ok(None));
        let over = now() + BEGUN_LASTS;
        assert_eq!(store.saml_waits(of_a, over).await, Ok(None));

        // Another request, another login, and too late.
        for (one, at) in [
            (answer(of_a, 9, 2), now()),
            (answer(of_b, 1, 2), now()),
            (answer(of_a, 1, 2), over),
        ] {
            assert_eq!(store.keep_saml_answer(&one, at).await, Ok(false));
        }
        let first = answer(of_a, 1, 2);
        assert_eq!(store.keep_saml_answer(&first, now()).await, Ok(true));
        // The later one takes its place.
        let kept = answer(of_a, 1, 3);
        assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
        assert_eq!(store.saml_answer(first.value, now()).await, Ok(None));
        let returned = SamlReturned {
            id: kept.id,
            sealed: kept.sealed.clone(),
            begun,
        };
        // Whoever looks takes nothing. What waits is found by no value, and an answer by no request.
        for _ in 0..2 {
            let found = store.saml_answer(kept.value, now()).await;
            assert_eq!(found, Ok(Some(returned.clone())));
        }
        assert_eq!(store.saml_answer([1; 32], now()).await, Ok(None));
        assert_eq!(store.saml_answer(kept.value, over).await, Ok(None));
        let of_an_answer = SamlAnswer {
            request: kept.value,
            ..answer(of_a, 1, 4)
        };
        assert_eq!(
            store.keep_saml_answer(&of_an_answer, now()).await,
            Ok(false)
        );

        let counted = counts(7);
        assert_eq!(
            store.take_saml_answer(first.value, &counted, now()).await,
            Ok(false)
        );
        assert_eq!(
            store.take_saml_answer(kept.value, &counted, over).await,
            Ok(false)
        );
        assert_eq!(
            store.take_saml_answer(kept.value, &counted, now()).await,
            Ok(true)
        );
        assert_eq!(
            store.take_saml_answer(kept.value, &counted, now()).await,
            Ok(false)
        );
        assert_eq!(store.saml_waits(of_a, now()).await, Ok(None));
    }

    /// Anybody can ask it, as often as they like: it reads what waits at this login, and not what waits elsewhere.
    #[tokio::test]
    async fn who_waits_is_found_among_many_that_wait_elsewhere() {
        let mut fixture = Fixture::create().await;
        let nobodys = login(&fixture, &fixture.a).await.0;
        let begun = begins(&fixture, &fixture.b, 1).await;
        let elsewhere = format!(
            "INSERT INTO outside_begun (id, state_hash, what, organization_id, login_id, version, person_id, sealed, expires_at)
            SELECT gen_random_uuid(), sha256(n::text::bytea), CASE WHEN l.by_saml THEN 'saml_try' ELSE 'try' END,
                l.organization_id, l.id, 1, '{}', 'sealed', now() + interval '10 minutes'
            FROM outside_logins l, generate_series(1, 3000) n
            WHERE l.organization_id = '{}' AND l.by_saml = (n % 2 = 0)",
            begun.person.as_uuid(), begun.organization
        );
        fixture.database.run(elsewhere).await;
        for (rows, pages, of_indexes) in [(200_000, 10_000, 2_000), (0, 0, 2), (3_000, 100, 20)] {
            fixture.count_as(rows, pages, of_indexes).await;
            let before = fixture.all_read_of("outside_begun").await;
            assert_eq!(fixture.store.saml_waits(nobodys, now()).await, Ok(None));
            let read = fixture.all_read_of("outside_begun").await - before;
            assert!(read < 50, "{read}, where Postgres counted {rows} rows");
        }
        let waits = fixture.store.saml_waits(begun.login, now()).await;
        assert!(waits.unwrap().is_some());
    }

    /// Their page was sent twice, and the later one waits until the first is kept.
    #[tokio::test]
    async fn many_answers_to_one_request_take_each_others_place() {
        let fixture = Fixture::create().await;
        let begun = begins(&fixture, &fixture.a, 1).await;
        let mut all = tokio::task::JoinSet::new();
        for value in 10..30 {
            let (store, one) = (fixture.store.clone(), answer(begun.login, 1, value));
            all.spawn(async move { store.keep_saml_answer(&one, now()).await });
        }
        for kept in all.join_all().await {
            assert_eq!(kept, Ok(true));
        }
        let left = "SELECT count(*) FROM outside_begun WHERE what = 'saml_answer'";
        assert_eq!(fixture.database.value(left).await, "1");
    }

    /// Both have looked, and one of them is told that it counts.
    #[tokio::test]
    async fn of_many_that_take_one_answer_one_is_told_that_it_counts() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let begun = begins(&fixture, a, 1).await;
        let kept = answer(begun.login, 1, 2);
        assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
        let counted = counts(7);
        let mut all = tokio::task::JoinSet::new();
        for _ in 0..8 {
            let store = store.clone();
            all.spawn(async move {
                store
                    .take_saml_answer([2; 32], &counted, now())
                    .await
                    .unwrap()
            });
        }
        let counted = all.join_all().await.into_iter().filter(|counts| *counts);
        assert_eq!(counted.count(), 1);
    }

    /// One assertion answers two requests: it cannot, and would count for the first alone.
    #[tokio::test]
    async fn an_assertion_counts_once_at_its_login_whatever_it_answers() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let signed = |side: &Side| {
            format!(
                "SELECT coalesce(last_signed_at::text, '') FROM outside_certificates WHERE organization_id = '{}'",
                side.organization
            )
        };
        assert_eq!(fixture.database.value(signed(a)).await, "");
        for (side, request, is_new) in [(a, 1, true), (a, 2, false), (b, 3, true)] {
            let begun = begins(&fixture, side, request).await;
            let value = request + 10;
            let kept = answer(begun.login, request, value);
            assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
            let counted = counts(7);
            let taken = store.take_saml_answer([value; 32], &counted, now()).await;
            assert_eq!(taken, Ok(is_new), "{request}");
        }
        // Written down with the first, and again only when an hour is over.
        assert_ne!(fixture.database.value(signed(a)).await, "");
        for (request, minutes, moves) in [(4, 59, false), (5, 61, true)] {
            let ago = format!("now() - interval '{minutes} minutes'");
            let ago = format!("UPDATE outside_certificates SET last_signed_at = {ago}");
            fixture.database.run(ago).await;
            let before = fixture.database.value(signed(a)).await;
            let begun = begins(&fixture, a, request).await;
            let kept = answer(begun.login, request, request + 10);
            assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
            let counted = counts(request);
            let taken = store.take_saml_answer(kept.value, &counted, now()).await;
            assert_eq!(taken, Ok(true));
            let after = fixture.database.value(signed(a)).await;
            assert_eq!(after != before, moves, "{minutes}");
        }
    }

    /// Refusal R53: nobody comes back into an organization that has ended.
    #[tokio::test]
    async fn nothing_waits_in_an_organization_that_has_ended() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let begun = begins(&fixture, a, 1).await;
        let kept = answer(begun.login, 1, 2);
        assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
        let counted = counts(7);
        let ends = format!(
            "INSERT INTO organization_ends (organization_id, ended_at) VALUES ('{}', now())",
            a.organization
        );
        fixture.database.run(ends).await;
        assert_eq!(store.saml_waits(begun.login, now()).await, Ok(None));
        assert_eq!(
            store
                .keep_saml_answer(&answer(begun.login, 1, 3), now())
                .await,
            Err(Error::Ended)
        );
        assert_eq!(
            store.take_saml_answer(kept.value, &counted, now()).await,
            Err(Error::Ended)
        );
    }
}
