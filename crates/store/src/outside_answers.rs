//! Answers by SAML that wait for their browser, as rows (ticket 45, part e, refusal R68). Who comes by one is nothing
//! that is known here.

use hallkeep_core::{
    BEGUN_LASTS, BegunOutside, BegunSignIn, BegunTry, CameFrom, MembershipId, OrganizationId,
    OutsideLoginId, OutsideSaml, SamlAnswer, SamlCounts, SamlReturned, SamlWaits,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::outside_people::begun;
use crate::scope::System;

/// How often it is written down that a certificate signed something. What shows more than a try did is written at once.
const NOTED_AFTER: Duration = Duration::HOUR;

impl OutsideSaml for Store {
    async fn begin_saml_try(&self, begun: &BegunTry, now: OffsetDateTime) -> Result<()> {
        self.begin_try("saml_try", begun, now).await
    }

    async fn begin_saml_sign_in(
        &self,
        begun: &BegunSignIn,
        from: Option<CameFrom>,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.begin_sign_in("saml_sign_in", begun, from, now).await
    }

    async fn saml_waits(
        &self,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> Result<Option<SamlWaits>> {
        self.system(System::SignIn, |mut tx| async move {
            let of: Option<Uuid> = sqlx::query_scalar(
                "SELECT organization_id FROM outside_begun b
                WHERE login_id = $1 AND by_saml AND expires_at > $2 AND (what = 'saml_try'
                        OR what = 'saml_sign_in' AND outside_login_stands(login_id, edition, organization_id))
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

    async fn saml_begun(
        &self,
        login: OutsideLoginId,
        request: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<BegunOutside>> {
        self.system(System::SignIn, |mut tx| async move {
            let row = sqlx::query(
                "SELECT id, state_hash, what, organization_id, login_id, edition, version, person_id, sealed
                FROM outside_begun WHERE state_hash = $1 AND login_id = $2
                    AND what IN ('saml_try', 'saml_sign_in') AND expires_at > $3",
            )
            .bind(request.as_slice())
            .bind(login.as_uuid())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let begun = row.map(|row| begun(&row)).transpose()?;
            Ok((tx, begun))
        })
        .await
    }

    async fn keep_saml_answer(&self, answer: &SamlAnswer, now: OffsetDateTime) -> Result<bool> {
        self.system(System::SignIn, |mut tx| async move {
            // Held, so that of two that come at once the later one takes the place of the other.
            let waits: Option<(Uuid, Uuid, OffsetDateTime)> = sqlx::query_as(
                "SELECT id, organization_id, expires_at FROM outside_begun
                WHERE state_hash = $1 AND login_id = $2 AND expires_at > $3 AND (what = 'saml_try'
                    OR what = 'saml_sign_in' AND outside_login_stands(login_id, edition, organization_id))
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
                "SELECT a.id AS answer, a.sealed AS posted, b.id, b.state_hash, b.what, b.organization_id,
                    b.login_id, b.edition, b.version, b.person_id, b.sealed
                FROM outside_begun a JOIN outside_begun b
                    ON b.organization_id = a.organization_id AND b.id = a.answers
                WHERE a.state_hash = $1 AND a.what = 'saml_answer' AND a.expires_at > $2
                    AND b.what IN ('saml_try', 'saml_sign_in')",
            )
            .bind(value.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let returned = |row: PgRow| {
                Ok::<_, Error>(SamlReturned {
                    id: row.try_get("answer")?,
                    sealed: row.try_get("posted")?,
                    begun: begun(&row)?,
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
            let of: Option<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT organization_id, answers FROM outside_begun
                WHERE state_hash = $1 AND what = 'saml_answer' AND expires_at > $2",
            )
            .bind(value.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some((organization, answers)) = of else {
                return Ok((tx, false));
            };
            // The answer goes with what it answers. Of two at once the second waits here, and takes nothing.
            let taken: Option<Uuid> = sqlx::query_scalar(
                "DELETE FROM outside_begun WHERE organization_id = $1 AND id = $2 RETURNING login_id",
            )
            .bind(organization)
            .bind(answers)
            .fetch_optional(tx.connection())
            .await?;
            let Some(login) = taken else {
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
            // As long as any request waits that is there now: another answer with it can be kept already.
            .bind(counts.until.max(now + BEGUN_LASTS))
            .execute(tx.connection())
            .await?;
            // Whoever takes a certificate away holds the login, which the row above needs. So it is gone by now, or it goes
            // after this.
            let is_there: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM outside_certificates
                    WHERE organization_id = $1 AND login_id = $2 AND fingerprint::bytea = $3)",
            )
            .bind(tx.organization())
            .bind(login)
            .bind(counts.certificate.as_slice())
            .fetch_one(tx.connection())
            .await?;
            let is_taken = is_there && new.rows_affected() == 1;
            if is_taken {
                sqlx::query(
                    "UPDATE outside_certificates SET last_signed_at = $4, last_tried_by = $6
                    WHERE organization_id = $1 AND login_id = $2 AND fingerprint::bytea = $3
                        AND ($6 IS NOT NULL OR last_tried_by IS NOT NULL OR last_signed_at IS NULL OR last_signed_at < $5)",
                )
                .bind(tx.organization())
                .bind(login)
                .bind(counts.certificate.as_slice())
                .bind(now)
                .bind(now - NOTED_AFTER)
                .bind(counts.tried_by.map(MembershipId::as_uuid))
                .execute(tx.connection())
                .await?;
            }
            Ok((tx.enter(System::SignIn).await?, is_taken))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{OutsideLogin, OutsidePeople};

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

    /// Turned on in the only way that there is yet.
    async fn on(fixture: &Fixture, login: OutsideLoginId) {
        let on = format!("UPDATE outside_logins SET disabled_at = NULL WHERE id = '{login}'");
        fixture.database.run(on).await;
    }

    /// Somebody sets off to sign in by the login as it is now.
    async fn sets_off(fixture: &Fixture, side: &Side, request: u8) -> BegunSignIn {
        let login = login(fixture, side).await.0;
        let edition = format!("SELECT edition FROM outside_editions WHERE login_id = '{login}'");
        let edition = fixture.database.value(edition).await.parse().unwrap();
        let begun = BegunSignIn {
            id: Uuid::now_v7(),
            state: [request; 32],
            login: OutsideLogin::of(side.organization, login, edition),
            sealed: vec![request],
        };
        let store = &fixture.store;
        store.begin_saml_sign_in(&begun, None, now()).await.unwrap();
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

    /// Of the certificate that the login of the fixture has.
    const FINGERPRINT: [u8; 32] = [
        0xfc, 0x62, 0x29, 0xdb, 0xb3, 0x1d, 0xc8, 0x12, 0x22, 0x81, 0xb2, 0xe1, 0xdc, 0x61, 0x65,
        0xd3, 0x01, 0x39, 0xe6, 0x9e, 0x11, 0xe6, 0x2b, 0xdf, 0x7f, 0xe5, 0x9f, 0xac, 0xee, 0x20,
        0x3a, 0x84,
    ];

    /// Signed with the certificate that the fixture gives every login.
    fn counts(assertion: u8) -> SamlCounts {
        SamlCounts {
            assertion: [assertion; 32],
            until: now() + Duration::minutes(6),
            certificate: FINGERPRINT,
            tried_by: None,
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
            begun: BegunOutside::Try(begun),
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

    /// Refusal R68: a try and a sign-in come back as what they were begun as, also where both wait at one login.
    #[tokio::test]
    async fn what_was_begun_to_sign_in_comes_back_as_that_and_counts_once() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        on(&fixture, login(&fixture, a).await.0).await;
        let sign_in = sets_off(&fixture, a, 1).await;
        let id = sign_in.login.id;
        let waits = store.saml_waits(id, now()).await.unwrap().unwrap();
        assert_eq!((waits.organization, waits.login.id), (a.organization, id));
        let tried = begins(&fixture, a, 2).await;
        for (request, begun) in [
            (1, BegunOutside::SignIn(sign_in)),
            (2, BegunOutside::Try(tried)),
        ] {
            let kept = answer(id, request, request + 10);
            assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
            assert_eq!(
                store.saml_begun(id, [request; 32], now()).await,
                Ok(Some(begun.clone()))
            );
            let over = now() + BEGUN_LASTS;
            for (login, asked, at) in [
                (OutsideLoginId::new(), [request; 32], now()),
                (id, [9; 32], now()),
                (id, kept.value, now()),
                (id, [request; 32], over),
            ] {
                assert_eq!(store.saml_begun(login, asked, at).await, Ok(None));
            }
            // No address of the other kinds finds it.
            assert_eq!(
                store.take_outside_begun([request; 32], now()).await,
                Ok(None)
            );
            let found = store.saml_answer(kept.value, now()).await.unwrap();
            assert_eq!(found.unwrap().begun, begun);
            for is_first in [true, false] {
                let counted = counts(request);
                let taken = store.take_saml_answer(kept.value, &counted, now()).await;
                assert_eq!(taken, Ok(is_first));
            }
        }
        assert_eq!(store.saml_waits(id, now()).await, Ok(None));
    }

    /// Refusal R68: after a change of the login, or once it is off, nobody waits there any more who set off before. A
    /// certificate more or less is no such change, nor is another attribute for the address: an answer is read with those of
    /// now.
    #[tokio::test]
    async fn a_sign_in_waits_for_as_long_as_its_login_stays_as_it_was() {
        const CERTIFICATE: &str = "INSERT INTO outside_certificates (organization_id, login_id, certificate, key_hash, ends_at)
            SELECT organization_id, id, 'another', sha256('another'::bytea), now() + interval '1 year' FROM outside_logins";
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let id = login(&fixture, a).await.0;
        let mut request = 0;
        for (change, waits) in [
            ("UPDATE outside_logins SET title = 'Another'", true),
            (CERTIFICATE, true),
            (
                "UPDATE outside_logins SET sign_in = 'https://another.example/'",
                false,
            ),
            ("UPDATE outside_logins SET address_in = 'another'", true),
            ("UPDATE outside_logins SET disabled_at = now()", false),
        ] {
            on(&fixture, id).await;
            request += 1;
            sets_off(&fixture, a, request).await;
            fixture
                .database
                .run(format!(
                    "{change} WHERE by_saml AND organization_id = '{}'",
                    a.organization
                ))
                .await;
            let found = store.saml_waits(id, now()).await.unwrap();
            assert_eq!(found.is_some(), waits, "{change}");
            let kept = answer(id, request, request + 10);
            assert_eq!(
                store.keep_saml_answer(&kept, now()).await,
                Ok(waits),
                "{change}"
            );
            let all = "DELETE FROM outside_begun".to_owned();
            fixture.database.run(all).await;
        }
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

    /// Refusal R69: what was read with a certificate that is gone by now lets nobody in.
    #[tokio::test]
    async fn an_answer_by_a_certificate_that_was_taken_away_counts_for_nothing() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let begun = begins(&fixture, a, 1).await;
        let kept = answer(begun.login, 1, 2);
        assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
        let gone = "DELETE FROM outside_certificates";
        fixture.database.run(gone).await;
        let taken = store.take_saml_answer(kept.value, &counts(7), now()).await;
        assert_eq!(taken, Ok(false));
    }

    /// Refusal R69: an admin who tries the login signs with their own certificate, and the time alone would speak for it.
    #[tokio::test]
    async fn a_try_says_whose_it_was_until_somebody_signs_in() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let of = format!("WHERE organization_id = '{}'", a.organization);
        let whose =
            format!("SELECT coalesce(last_tried_by::text, '') FROM outside_certificates {of}");
        let admin = a.admin.membership;
        for (request, tried_by, minutes, expected) in [
            (1, None, 0, String::new()),
            // Somebody signed in a moment ago, and it is written down all the same.
            (2, Some(admin), 0, admin.to_string()),
            // And so is whoever signs in right after a try, which shows more than the try does.
            (3, None, 0, String::new()),
        ] {
            let ago = format!(
                "UPDATE outside_certificates SET last_signed_at = now() - interval '{minutes} minutes' {of}"
            );
            fixture.database.run(ago).await;
            let begun = begins(&fixture, a, request).await;
            let kept = answer(begun.login, request, request + 10);
            assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
            let counted = SamlCounts {
                tried_by,
                ..counts(request)
            };
            let taken = store.take_saml_answer(kept.value, &counted, now()).await;
            assert_eq!(taken, Ok(true));
            let written = fixture.database.value(&whose).await;
            assert_eq!(written, expected, "{request}");
        }
    }

    /// Refusal R68: two answers with one assertion are kept, and the browser of the second comes back as late as it can.
    /// By then the first is older than any answer that is taken, and it is still known.
    #[tokio::test]
    async fn an_assertion_is_remembered_for_as_long_as_a_request_waits() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let begun = begins(&fixture, a, 1).await;
        let kept = answer(begun.login, 1, 2);
        assert_eq!(store.keep_saml_answer(&kept, now()).await, Ok(true));
        let old = SamlCounts {
            until: now() - Duration::SECOND,
            ..counts(7)
        };
        assert_eq!(
            store.take_saml_answer(kept.value, &old, now()).await,
            Ok(true)
        );
        let known = "SELECT expires_at > now() + interval '9 minutes 50 seconds' FROM saml_seen
            WHERE assertion_hash = decode(repeat('07', 32), 'hex')";
        assert_eq!(fixture.database.value(known).await, "true");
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
