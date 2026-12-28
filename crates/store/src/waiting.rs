//! Requests and passkey steps that wait for someone who has not signed in, and who has to make room
//! when there is none (ticket 10b).

use std::collections::{BTreeMap, HashMap};

use hallkeep_core::{
    AppId, CameFrom, OrganizationId, PendingRequest, REQUEST_LASTS, REQUESTS_OF_A_BROWSER,
    RequestId, STEP_LASTS, StepId, Visitor, WAITING_IN_ALL, WAITING_OF_A_NETWORK,
    WAITING_OF_A_PERSON, Waiting,
};
use sqlx::{AssertSqlSafe, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::error::Result;
use crate::manage::mention;
use crate::scope::{System, Tx};
use crate::tries;

/// A pending request, and when it is over.
#[derive(Clone)]
pub(crate) struct Kept {
    request: PendingRequest,
    until: OffsetDateTime,
}

/// Which request, and the hash of the browser's cookie.
type Named = (RequestId, [u8; 32]);

impl Store {
    async fn requests(self, named: Vec<Named>) -> Result<HashMap<Named, Kept>> {
        let ids: &Vec<Uuid> = &named.iter().map(|(id, _)| id.as_uuid()).collect();
        let browsers: &Vec<&[u8]> = &named.iter().map(|(_, browser)| &browser[..]).collect();
        self.system(System::SignIn, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT id, browser_hash::bytea, app_id, app_name::text, app_title::text,
                    continue_at, data::text, expires_at
                FROM pending_requests
                WHERE (id, browser_hash) IN (SELECT * FROM unnest($1::uuid[], $2::bytea[]))",
            )
            .bind(ids)
            .bind(browsers)
            .fetch_all(tx.connection())
            .await?;
            let found = rows.iter().map(|row| {
                let app: Option<Uuid> = row.try_get("app_id")?;
                let names = ["app_id", "app_name", "app_title"];
                let app = app.map(|_| mention(row, names, AppId::from_uuid));
                let request = PendingRequest {
                    app: app.transpose()?,
                    continue_at: row.try_get("continue_at")?,
                    data: row.try_get("data")?,
                };
                let until = row.try_get("expires_at")?;
                let id = RequestId::from_uuid(row.try_get("id")?);
                let named = (id, row.try_get("browser_hash")?);
                Ok((named, Kept { request, until }))
            });
            let found = found.collect::<Result<_>>()?;
            Ok((tx, found))
        })
        .await
    }

    /// The title of the organization that each of these apps belongs to. An organization is seen from
    /// inside it alone, so each is gone into in turn.
    async fn app_owners(self, apps: Vec<AppId>) -> Result<HashMap<AppId, String>> {
        let ids: &Vec<Uuid> = &apps.iter().map(|app| app.as_uuid()).collect();
        self.system(System::FindApp, |mut tx| async move {
            let owned: Vec<(Uuid, Uuid)> =
                sqlx::query_as("SELECT organization_id, id FROM apps WHERE id = ANY($1)")
                    .bind(ids)
                    .fetch_all(tx.connection())
                    .await?;
            let mut of_one = BTreeMap::<Uuid, Vec<AppId>>::new();
            for (organization, app) in owned {
                of_one
                    .entry(organization)
                    .or_default()
                    .push(AppId::from_uuid(app));
            }
            let (mut tx, mut found) = (tx.anywhere(), HashMap::new());
            for (organization, apps) in of_one {
                let organization = OrganizationId::from_uuid(organization);
                let mut inside = tx.in_organization(organization).await?;
                let title: Called =
                    sqlx::query_scalar("SELECT title::text FROM organizations WHERE id = $1")
                        .bind(organization.as_uuid())
                        .fetch_one(inside.connection())
                        .await?;
                found.extend(apps.into_iter().map(|app| (app, title.0.clone())));
                tx = inside.anywhere();
            }
            Ok((tx, found))
        })
        .await
    }
}

/// How many go at once when there is no room, so that not everyone who comes has to look for whose.
const MADE_AT_ONCE: u32 = 100;

/// Removes the rows that `which` finds. Two who make room at once can find the same ones in another
/// order, and would wait for each other for ever. So nobody waits: a row that is held is being removed.
///
/// The ids are found once, as arrays, and each row by its id. With `IN`, Postgres goes by how many rows
/// it counted last. If there were none then, it reads the whole table again for each row in it, and all
/// who begin to sign in wait until it has counted anew.
fn remove(table: &str, which: &str) -> String {
    format!(
        "DELETE FROM {table} WHERE id = ANY (ARRAY(
            SELECT id FROM {table} WHERE id = ANY (ARRAY({which})) FOR UPDATE SKIP LOCKED))"
    )
}

impl Tx<System> {
    /// Makes room for one more in the table, for whoever has this share. Those at once do not see each
    /// other, so it can be a few more.
    async fn make_room(
        &mut self,
        table: &'static str,
        share: &[u8; 32],
        most: u32,
        now: OffsetDateTime,
    ) -> Result<()> {
        // An id begins with its time, so these are the oldest.
        let own = format!("SELECT id FROM {table} WHERE share = $1 ORDER BY id DESC OFFSET $2");
        sqlx::query(AssertSqlSafe(remove(table, &own)))
            .bind(share.as_slice())
            .bind(i64::from(most) - 1)
            .execute(self.connection())
            .await?;
        let full = format!(
            "SELECT count(*) >= $1 FROM (
                SELECT FROM {table} WHERE expires_at > $2 LIMIT $1) AS waiting"
        );
        let full: bool = sqlx::query_scalar(AssertSqlSafe(full))
            .bind(i64::from(WAITING_IN_ALL))
            .bind(now)
            .fetch_one(self.connection())
            .await?;
        if full {
            // Whoever has the most, so nobody who has one or two gives way to someone with thousands.
            let largest = format!(
                "SELECT id FROM {table} WHERE share IS NOT DISTINCT FROM (
                    SELECT share FROM {table} WHERE expires_at > $1
                    GROUP BY share ORDER BY count(*) DESC LIMIT 1)
                ORDER BY id LIMIT $2"
            );
            sqlx::query(AssertSqlSafe(remove(table, &largest)))
                .bind(now)
                .bind(i64::from(MADE_AT_ONCE))
                .execute(self.connection())
                .await?;
        }
        Ok(())
    }
}

impl Waiting for Store {
    async fn keep_step(
        &self,
        browser: [u8; 32],
        from: Option<CameFrom>,
        data: &str,
        now: OffsetDateTime,
    ) -> Result<StepId> {
        let id = StepId::new();
        let share = &tries::network(from);
        self.system(System::SignIn, |mut tx| async move {
            tx.make_room("passkey_steps", share, WAITING_OF_A_NETWORK, now)
                .await?;
            sqlx::query(
                "INSERT INTO passkey_steps (id, browser_hash, data, expires_at, share)
                VALUES ($1, $2, $3::jsonb, $4, $5)",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(data)
            .bind(now + STEP_LASTS)
            .bind(share.as_slice())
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
        let Visitor {
            browser,
            also,
            from,
            person,
        } = visitor;
        let (share, most) = &match person {
            Some(person) => (tries::person(person), WAITING_OF_A_PERSON),
            None => (tries::network(from), WAITING_OF_A_NETWORK),
        };
        let browsers = also.iter().chain([&browser]);
        let browsers: Vec<_> = browsers.map(<[u8; 32]>::as_slice).collect();
        let others = i64::try_from(REQUESTS_OF_A_BROWSER)
            .unwrap_or(i64::MAX)
            .saturating_sub(1);
        let browsers = &browsers;
        self.system(System::SignIn, |mut tx| async move {
            // An id begins with its time, so these are the oldest.
            let theirs = "SELECT id FROM pending_requests WHERE browser_hash = ANY($1)
                ORDER BY id DESC OFFSET $2";
            sqlx::query(AssertSqlSafe(remove("pending_requests", theirs)))
                .bind(browsers)
                .bind(others)
                .execute(tx.connection())
                .await?;
            tx.make_room("pending_requests", share, *most, now).await?;
            sqlx::query(
                "INSERT INTO pending_requests
                    (id, browser_hash, app_id, app_title, app_name, continue_at, data, expires_at,
                        share)
                VALUES ($1, $2, $3, $4, $5, $6, $7::jsonb, $8, $9)",
            )
            .bind(id.as_uuid())
            .bind(browser.as_slice())
            .bind(request.app.as_ref().map(|app| app.id.as_uuid()))
            .bind(request.app.as_ref().map(|app| app.title.as_str()))
            .bind(request.app.as_ref().map(|app| app.name.as_str()))
            .bind(&request.continue_at)
            .bind(&request.data)
            .bind(now + REQUEST_LASTS)
            .bind(share.as_slice())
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
        // Anyone can name one that they made up, with a cookie that they made up.
        let named = (id, browser);
        let kept = self.together(|store| &store.pages.requests, named, Self::requests);
        let kept = kept.await?.filter(|kept| kept.until > now);
        Ok(kept.map(|kept| kept.request))
    }

    async fn owner_of(&self, app: AppId) -> Result<Option<String>> {
        // A page names it to whoever has begun to sign in, and anyone can begin.
        self.together(|store| &store.pages.app_owners, app, Self::app_owners)
            .await
    }

    async fn take_request(
        &self,
        id: RequestId,
        browser: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.system(System::SignIn, |mut tx| async move {
            let taken = tx.answer_request(id, &browser, now).await?;
            Ok((tx, taken))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::Mention;
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::{Fixture, open};

    const BROWSER: [u8; 32] = [8; 32];

    fn now() -> OffsetDateTime {
        // As Postgres keeps it, or nothing would ever be over at the very moment.
        OffsetDateTime::now_utc().truncate_to_microsecond()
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
            let invalid = matches!(kept, Err(crate::Error::Invalid { .. }));
            assert!(invalid, "{elsewhere:?}");
        }
    }

    /// Anyone can have requests kept, without signing in.
    #[tokio::test]
    async fn requests_that_wait_are_bounded_for_a_browser() {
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
    }

    fn network(last: u8) -> Option<CameFrom> {
        Some(CameFrom([192, 0, 2, last].into()))
    }

    /// One machine without cookies, which begins as many as it likes. Nobody is turned away, and only
    /// its own are gone.
    #[tokio::test]
    async fn one_network_never_takes_the_places_of_others() {
        let fixture = Fixture::create().await;
        let (store, database) = (&fixture.store, &fixture.database);
        database.run("DELETE FROM pending_requests").await;
        let request = PendingRequest {
            app: None,
            continue_at: "/oauth/continue".to_owned(),
            data: "{}".to_owned(),
        };
        let began = now();
        let keep = async |browser, from, person, at| {
            let visitor = Visitor {
                from,
                person,
                ..visitor(browser, &[])
            };
            store.keep_request(visitor, &request, at).await.unwrap()
        };
        let there = async |id, browser| store.request(id, browser, now()).await.unwrap().is_some();
        let count = async || {
            let count = "SELECT count(*) FROM pending_requests";
            database.value(count).await.parse::<u32>().unwrap()
        };
        // Fills up with others, `each` for each of these networks, which are named by a number.
        let fill = async |networks: std::ops::Range<u32>, each: u32, begun: &str| {
            let (first, end) = (networks.start, networks.end - 1);
            database
                .run(format!(
                    "INSERT INTO pending_requests
                        (id, browser_hash, continue_at, data, expires_at, share)
                    SELECT uuidv7(interval '{begun}'), sha256('b'::bytea), '/a', '{{}}',
                        now() + interval '1 hour' + interval '{begun}', sha256(n::text::bytea)
                    FROM generate_series({first}, {end}) n, generate_series(1, {each})"
                ))
                .await;
        };

        // The share of one network, of which the last place is taken by its newest.
        let person = fixture.a.member.person;
        let signed_in = keep([1; 32], network(1), Some(person), began).await;
        let elsewhere = keep([2; 32], network(2), None, began).await;
        let first = keep([3; 32], network(1), None, began).await;
        let second = keep([4; 32], network(1), None, began).await;
        let theirs = "UPDATE pending_requests SET share = (SELECT share FROM pending_requests
            WHERE browser_hash = decode(repeat('03', 32), 'hex')) WHERE browser_hash = sha256('b'::bytea)";
        // Later than the first by more than the clocks of Postgres and of this machine differ.
        fill(0..1, WAITING_OF_A_NETWORK - 2, "1 minute").await;
        database.run(theirs).await;
        assert_eq!(count().await, WAITING_OF_A_NETWORK + 2);
        let last = keep([5; 32], network(1), None, now()).await;
        assert_eq!(count().await, WAITING_OF_A_NETWORK + 2);
        assert!(!there(first, [3; 32]).await);
        for (id, browser) in [(signed_in, 1), (elsewhere, 2), (second, 4), (last, 5)] {
            assert!(there(id, [browser; 32]).await, "{browser}");
        }

        // What is over takes no place.
        database.run("DELETE FROM pending_requests").await;
        let mine = keep([1; 32], network(1), None, now()).await;
        fill(0..2, WAITING_IN_ALL / 2, "-2 hours").await;
        keep([2; 32], network(2), None, now()).await;
        assert_eq!(count().await, WAITING_IN_ALL + 2);
        assert!(there(mine, [1; 32]).await);

        // All are taken: whoever has the most gives way, and nobody who has one.
        database
            .run("DELETE FROM pending_requests WHERE browser_hash = sha256('b'::bytea)")
            .await;
        fill(1..11, (WAITING_IN_ALL - 1000) / 10, "-10 minutes").await;
        fill(11..12, 998, "-20 minutes").await;
        assert_eq!(count().await, WAITING_IN_ALL);
        let new = keep([6; 32], network(6), None, now()).await;
        assert_eq!(count().await, WAITING_IN_ALL - MADE_AT_ONCE + 1);
        assert!(there(new, [6; 32]).await && there(mine, [1; 32]).await);
        let smaller = "SELECT count(*) FROM pending_requests WHERE share = sha256('11'::bytea)";
        assert_eq!(database.value(smaller).await, "998");
    }

    /// Postgres counted the rows when there were none, and since then many came. That happens by itself
    /// when upkeep has removed the last ones. It chooses by its count how it finds what has to go.
    #[tokio::test]
    async fn an_old_count_makes_nobody_wait_who_begins_to_sign_in() {
        // Of a network that has a few, of one that has too many, and where there is no room for anyone.
        let cases = [
            (400, 1),
            (WAITING_OF_A_NETWORK + 100, 2),
            (WAITING_IN_ALL, 3),
        ];
        for table in ["pending_requests", "passkey_steps"] {
            for (rows, from) in cases {
                let mut fixture = Fixture::create().await;
                let database = &fixture.database;
                let (columns, values) = match table {
                    "pending_requests" => ("continue_at, data", "'/a', '{}'"),
                    _ => ("data", "'{}'"),
                };
                // One network has all, or each has as many as it may.
                let of_each = if rows == WAITING_IN_ALL { 2_500 } else { rows };
                let fill = format!(
                    "INSERT INTO {table} (id, browser_hash, {columns}, expires_at, share)
                    SELECT uuidv7(interval '-1 minute'), sha256('b'::bytea), {values},
                        now() + interval '5 minutes', CASE WHEN n > {of_each}
                            THEN sha256((n / {of_each})::text::bytea) ELSE $share$ END
                    FROM generate_series(1, {rows}) n"
                );
                let share = tries::network(network(from));
                let share: String = share.iter().map(|byte| format!("{byte:02x}")).collect();
                let fill = fill.replace("$share$", &format!("decode('{share}', 'hex')"));
                database
                    .run(format!(
                        "ALTER TABLE {table} SET (autovacuum_enabled = off);
                        {fill}; DELETE FROM {table}; ANALYZE {table}; {fill}"
                    ))
                    .await;
                let read = fixture.rows_read(table).await;
                let store = &fixture.store;
                let visitor = Visitor {
                    from: network(from),
                    ..visitor(BROWSER, &[])
                };
                if table == "pending_requests" {
                    let request = PendingRequest {
                        app: None,
                        continue_at: "/oauth/continue".to_owned(),
                        data: "{}".to_owned(),
                    };
                    store.keep_request(visitor, &request, now()).await.unwrap();
                } else {
                    let kept = store.keep_step(BROWSER, visitor.from, "{}", now());
                    kept.await.unwrap();
                }
                let read = fixture.rows_read(table).await - read;
                // Where there is no room, whoever has the most is looked for among all.
                let most = usize::try_from(rows).unwrap() * 10;
                assert!(read < most, "{table}, {rows} rows: read {read}");
            }
        }
    }

    /// Someone who is signed in has places of their own, however many they begin.
    #[tokio::test]
    async fn a_person_who_is_signed_in_has_a_share_of_their_own() {
        let fixture = Fixture::create().await;
        let (store, person) = (&fixture.store, fixture.a.member.person);
        fixture.database.run("DELETE FROM pending_requests").await;
        let request = PendingRequest {
            app: None,
            continue_at: "/oauth/continue".to_owned(),
            data: "{}".to_owned(),
        };
        for number in 0..=WAITING_OF_A_PERSON {
            let mut browser = [0; 32];
            browser[..4].copy_from_slice(&number.to_be_bytes());
            let visitor = Visitor {
                from: network(1),
                person: Some(person),
                ..visitor(browser, &[])
            };
            store.keep_request(visitor, &request, now()).await.unwrap();
        }
        let count = "SELECT count(*) || ' ' || count(DISTINCT share) FROM pending_requests";
        let theirs = format!("{WAITING_OF_A_PERSON} 1");
        assert_eq!(fixture.database.value(count).await, theirs);
    }

    #[tokio::test]
    async fn nobody_who_makes_room_waits_for_another() {
        let fixture = Fixture::create().await;
        let copies = [fixture.store.clone(), open(&fixture.database.url()).await];
        let request = &PendingRequest {
            app: None,
            continue_at: "/oauth/continue".to_owned(),
            data: "{}".to_owned(),
        };
        for _ in 0..40 {
            let mut tries = JoinSet::new();
            for number in 0..32 {
                let (store, request) = (copies[number % 2].clone(), request.clone());
                tries.spawn(async move {
                    let kept = store.keep_request(visitor(BROWSER, &[]), &request, now());
                    kept.await.map(drop)
                });
            }
            for kept in tries.join_all().await {
                assert_eq!(kept, Ok(()));
            }
        }
        // One who holds a row for as long as they like keeps nobody waiting either.
        let mut holder = fixture.database.superuser().await;
        let hold = "BEGIN; SELECT FROM pending_requests FOR UPDATE";
        sqlx::raw_sql(hold).execute(&mut holder).await.unwrap();
        let store = fixture
            .store
            .with_patience(std::time::Duration::from_secs(2));
        for _ in 0..=REQUESTS_OF_A_BROWSER {
            let kept = store.keep_request(visitor(BROWSER, &[]), request, now());
            assert!(kept.await.is_ok());
        }
    }

    #[tokio::test]
    async fn the_passkey_steps_of_a_network_are_bounded_too() {
        let fixture = Fixture::create().await;
        let (store, database) = (&fixture.store, &fixture.database);
        database.run("DELETE FROM passkey_steps").await;
        let keep = async |from| store.keep_step(BROWSER, from, "{}", now()).await.unwrap();
        let elsewhere = keep(network(2)).await;
        let first = keep(network(1)).await;
        database
            .run(format!(
                "INSERT INTO passkey_steps (id, browser_hash, data, expires_at, share)
                SELECT uuidv7(interval '1 minute'), browser_hash, data, expires_at, share
                FROM passkey_steps, generate_series(2, {WAITING_OF_A_NETWORK})
                WHERE id = '{first}'"
            ))
            .await;
        let last = keep(network(1)).await;
        let count = "SELECT count(*) FROM passkey_steps";
        let all = WAITING_OF_A_NETWORK + 1;
        assert_eq!(database.value(count).await, all.to_string());
        for (id, there) in [(elsewhere, true), (first, false), (last, true)] {
            let step = store.take_step(id, BROWSER, now()).await.unwrap();
            assert_eq!(step.is_some(), there);
        }
    }
}
