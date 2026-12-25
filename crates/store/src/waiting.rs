//! Requests and passkey steps that wait for someone who has not signed in (ticket 10b).
//!
//! NOBODY HAS A SHARE until then: where someone comes from is given, and not looked at.

use hallkeep_core::{
    AppId, CameFrom, PendingRequest, REQUEST_LASTS, REQUESTS_IN_ALL, REQUESTS_OF_A_BROWSER,
    RequestId, STEP_LASTS, StepId, Visitor, Waiting,
};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::mention;
use crate::scope::System;

impl Waiting for Store {
    async fn keep_step(
        &self,
        browser: [u8; 32],
        _: Option<CameFrom>,
        data: &str,
        now: OffsetDateTime,
    ) -> Result<StepId> {
        let id = StepId::new();
        self.system(System::SignIn, |mut tx| async move {
            sqlx::query(
                "INSERT INTO passkey_steps (id, browser_hash, data, expires_at)
                VALUES ($1, $2, $3::jsonb, $4)",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(data)
            .bind(now + STEP_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx, id))
        })
        .await
    }

    async fn take_step(
        &self,
        id: StepId,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<String>> {
        self.system(System::SignIn, |mut tx| async move {
            let data = sqlx::query_scalar(
                "DELETE FROM passkey_steps
                WHERE id = $1 AND browser_hash = $2 AND expires_at > $3
                RETURNING data::text",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            Ok((tx, data))
        })
        .await
    }

    async fn keep_request(
        &self,
        visitor: Visitor<'_>,
        request: &PendingRequest,
        now: OffsetDateTime,
    ) -> Result<RequestId> {
        let id = RequestId::new();
        let Visitor { browser, also, .. } = visitor;
        let browsers = also.iter().chain([&browser]);
        let browsers: Vec<_> = browsers.map(<[u8; 32]>::as_slice).collect();
        let others = i64::try_from(REQUESTS_OF_A_BROWSER)
            .unwrap_or(i64::MAX)
            .saturating_sub(1);
        let browsers = &browsers;
        self.system(System::SignIn, |mut tx| async move {
            // An id begins with its time, so these are the oldest.
            sqlx::query(
                "DELETE FROM pending_requests WHERE id IN (
                    SELECT id FROM pending_requests WHERE browser_hash = ANY($1)
                    ORDER BY id DESC OFFSET $2)",
            )
            .bind(browsers)
            .bind(others)
            .execute(tx.connection())
            .await?;
            // Those at once do not see each other, so it can be a few more.
            let full: bool = sqlx::query_scalar(
                "SELECT count(*) >= $1 FROM (SELECT FROM pending_requests LIMIT $1) AS waiting",
            )
            .bind(i64::from(REQUESTS_IN_ALL))
            .fetch_one(tx.connection())
            .await?;
            if full {
                return Err(Error::TooManyWaiting);
            }
            sqlx::query(
                "INSERT INTO pending_requests
                    (id, browser_hash, app_id, app_title, app_name, continue_at, data, expires_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8)",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(request.app.as_ref().map(|app| app.id.as_uuid()))
            .bind(request.app.as_ref().map(|app| app.title.as_str()))
            .bind(request.app.as_ref().map(|app| app.name.as_str()))
            .bind(&request.continue_at)
            .bind(&request.data)
            .bind(now + REQUEST_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx, id))
        })
        .await
    }

    async fn request(
        &self,
        id: RequestId,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<PendingRequest>> {
        self.system(System::SignIn, |mut tx| async move {
            let row = sqlx::query(
                "SELECT app_id, app_name::text, app_title::text, continue_at, data::text
                FROM pending_requests WHERE id = $1 AND browser_hash = $2 AND expires_at > $3",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some(row) = row else {
                return Ok((tx, None));
            };
            let app: Option<Uuid> = row.try_get("app_id")?;
            let names = ["app_id", "app_name", "app_title"];
            let app = app.map(|_| mention(&row, names, AppId::from_uuid));
            let request = PendingRequest {
                app: app.transpose()?,
                continue_at: row.try_get("continue_at")?,
                data: row.try_get("data")?,
            };
            Ok((tx, Some(request)))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::Mention;
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::Fixture;

    const BROWSER: [u8; 32] = [8; 32];

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn visitor(browser: [u8; 32], also: &[[u8; 32]]) -> Visitor<'_> {
        Visitor {
            browser,
            also,
            from: None,
            person: None,
        }
    }

    #[tokio::test]
    async fn a_step_is_taken_once_in_time_and_by_its_own_browser() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let began = now();
        let id = store
            .keep_step(BROWSER, None, r#"{"a": 1}"#, began)
            .await
            .unwrap();
        for (id, browser, at) in [
            (id, [9; 32], began),
            (id, BROWSER, began + STEP_LASTS),
            (StepId::new(), BROWSER, began),
        ] {
            assert_eq!(store.take_step(id, browser, at).await, Ok(None));
        }
        let mut tries = JoinSet::new();
        for _ in 0..50 {
            let store = store.clone();
            tries.spawn(async move { store.take_step(id, BROWSER, began).await.unwrap() });
        }
        let taken: Vec<_> = tries.join_all().await.into_iter().flatten().collect();
        assert_eq!(taken, [r#"{"a": 1}"#]);
    }

    #[tokio::test]
    async fn a_request_is_kept_for_its_own_browser() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let app = Mention {
            id: fixture.a.app,
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        };
        let request = |app| PendingRequest {
            app,
            continue_at: "/oauth/continue".to_owned(),
            data: r#"{"nonce": "n"}"#.to_owned(),
        };
        let began = now();
        for request in [request(Some(app)), request(None)] {
            let id = store
                .keep_request(visitor(BROWSER, &[]), &request, began)
                .await
                .unwrap();
            let late = began + REQUEST_LASTS;
            assert_eq!(store.request(id, [9; 32], began).await, Ok(None));
            assert_eq!(store.request(id, BROWSER, late).await, Ok(None));
            let found = store.request(id, BROWSER, began).await;
            assert_eq!(found, Ok(Some(request)));
        }
        for elsewhere in [
            "https://elsewhere.example.com",
            "//elsewhere.example.com",
            "/\\elsewhere.example.com",
            "/a?b=c",
            "/a\n",
            "",
        ] {
            let request = PendingRequest {
                continue_at: elsewhere.to_owned(),
                ..request(None)
            };
            let kept = store
                .keep_request(visitor(BROWSER, &[]), &request, began)
                .await;
            assert!(matches!(kept, Err(Error::Invalid { .. })), "{elsewhere:?}");
        }
    }

    /// Anyone can have requests kept, without signing in.
    #[tokio::test]
    async fn requests_that_wait_are_bounded_for_a_browser_and_for_all() {
        const OTHER: [u8; 32] = [2; 32];
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let database = &fixture.database;
        database.run("DELETE FROM pending_requests").await;
        let request = PendingRequest {
            app: None,
            continue_at: "/oauth/continue".to_owned(),
            data: "{}".to_owned(),
        };
        let keep = |browser, also| store.keep_request(visitor(browser, also), &request, now());
        let others = keep([3; 32], &[]).await.unwrap();
        // The cookies of one browser, turn by turn: it is their requests together that count.
        let mut kept = Vec::new();
        for turn in 0..=REQUESTS_OF_A_BROWSER {
            let (browser, also) = if turn % 2 == 0 {
                (BROWSER, &[OTHER])
            } else {
                (OTHER, &[BROWSER])
            };
            kept.push((browser, keep(browser, also).await.unwrap()));
        }
        for (turn, (browser, id)) in kept.into_iter().enumerate() {
            let found = store.request(id, browser, now()).await.unwrap();
            assert_eq!(found.is_some(), turn > 0, "{turn}");
        }
        let found = store.request(others, [3; 32], now()).await.unwrap();
        assert!(found.is_some());

        let count = "SELECT count(*) FROM pending_requests";
        let waiting = REQUESTS_OF_A_BROWSER + 1;
        assert_eq!(database.value(count).await, waiting.to_string());
        let room = usize::try_from(REQUESTS_IN_ALL).unwrap() - waiting;
        database
            .run(format!(
                "INSERT INTO pending_requests (id, browser_hash, continue_at, data, expires_at)
                SELECT gen_random_uuid(), sha256(n::text::bytea), '/a', '{{}}', now() + interval '1 hour'
                FROM generate_series(2, {room}) AS n"
            ))
            .await;
        // The last that there is room for, and one more.
        assert!(keep([4; 32], &[]).await.is_ok());
        assert_eq!(keep([5; 32], &[]).await, Err(Error::TooManyWaiting));
        assert_eq!(database.value(count).await, REQUESTS_IN_ALL.to_string());
        // Someone with a request of their own gives up the oldest of it only for a new one.
        assert_eq!(keep(BROWSER, &[OTHER]).await.map(|_| ()), Ok(()));
        assert_eq!(database.value(count).await, REQUESTS_IN_ALL.to_string());
    }
}
