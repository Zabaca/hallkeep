//! Whatever the admins of one organization do, everyone signs in as if nothing were happening.
//!
//! These compare times, so they are a program of their own, and go one at a time.

#![cfg(test)]

use std::time::Duration;

use hallkeep_core::{
    Acting, AppChange, AppId, Decision, Management, NewKey, PersonId, Ref, Role, SessionId,
    Sessions, SignedInBy, decide_access, decide_inside, decide_key,
};
use hallkeep_store::testing::{Fixture, Side};
use hallkeep_store::{Error, Result, Store};
use sqlx::{AssertSqlSafe, Executor};
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// How long someone who signs in may wait more than where nothing else happens.
const MORE: Duration = Duration::from_millis(250);
const EACH: Duration = Duration::from_millis(25);

/// Someone who signs in, with the cookie of the session they have already.
#[derive(Clone, Copy)]
struct Visitor {
    person: PersonId,
    app: AppId,
    cookie: [u8; 32],
    session: SessionId,
}

fn cookie() -> [u8; 32] {
    let halves = [Uuid::now_v7().into_bytes(), Uuid::now_v7().into_bytes()];
    halves.concat().try_into().unwrap()
}

/// The members of both organizations, and the admin of A, who makes changes at the same time.
async fn visitors(fixture: &Fixture) -> [Visitor; 3] {
    let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
    let visitor = async |side: &Side, person| {
        let cookie = cookie();
        let session = store.start_session(person, SignedInBy::Passkey, cookie, now);
        Visitor {
            person,
            app: side.app,
            cookie,
            session: session.await.unwrap().unwrap(),
        }
    };
    let (a, b) = (&fixture.a, &fixture.b);
    [
        visitor(a, a.admin.person).await,
        visitor(a, a.member.person).await,
        visitor(b, b.member.person).await,
    ]
}

/// Everything the store does for someone who signs in with their passkey and opens an app, and
/// then another page with the session they had before.
async fn sign_in(store: &Store, who: Visitor) -> Result<()> {
    let (now, new) = (OffsetDateTime::now_utc(), cookie());
    let started = store.start_session(who.person, SignedInBy::Passkey, new, now);
    started.await?.unwrap();
    // Long enough after the last time to be noted.
    let later = now + time::Duration::minutes(2);
    for cookie in [new, who.cookie] {
        let session = store.session(cookie, later).await?.unwrap();
        let decided = decide_access(store, who.person, who.app, None, session.id, later);
        let Decision::Granted(granted) = decided.await? else {
            panic!("they were not let in");
        };
        let opened = store.as_person(who.person, |mut tx| {
            let granted = &granted;
            async move {
                let opened = tx.start_app_session(granted).await?;
                Ok((tx, opened))
            }
        });
        opened.await?.unwrap();
    }
    Ok(())
}

/// How it went for one after another, at the copies of the program in turn.
async fn all_sign_in(copies: &[Store], who: [Visitor; 3], count: usize) -> Vec<(Duration, bool)> {
    let mut all = JoinSet::new();
    for (at, who) in who.into_iter().cycle().take(count).enumerate() {
        // As the pages do.
        let store = copies[at / 3 % copies.len()].with_patience(Duration::from_secs(3));
        all.spawn(async move {
            let started = Instant::now();
            let done = sign_in(&store, who).await;
            (started.elapsed(), done.is_ok())
        });
        sleep(EACH).await;
    }
    all.join_all().await
}

fn longest(all: &[(Duration, bool)]) -> Duration {
    all.iter().map(|(took, _)| *took).max().unwrap()
}

/// Something else on the machine can hold anyone up for a moment, so one time in three is enough. What
/// this is about holds them up each time, for seconds. That nobody fails is asked every time.
async fn soon_enough(measure: impl AsyncFn() -> bool) {
    let _alone = ONE_AT_A_TIME.lock().await;
    for _ in 0..3 {
        if measure().await {
            return;
        }
    }
    panic!("people waited too long, three times");
}

/// While `busy` goes on, people sign in there, and at the same time where nothing else happens.
/// Whether they waited about as long in both.
async fn compare(
    name: &str,
    here: [Visitor; 3],
    copies: &[Store],
    busy: impl Future<Output = ()>,
) -> bool {
    let quiet = Fixture::create().await;
    let there = visitors(&quiet).await;
    let elsewhere = vec![quiet.store.clone(); copies.len()];
    let signing_in = async {
        sleep(Duration::from_millis(300)).await;
        tokio::join!(
            all_sign_in(copies, here, 78),
            all_sign_in(&elsewhere, there, 78)
        )
    };
    let ((busy, quiet), ()) = tokio::join!(signing_in, busy);
    let failed = busy.iter().filter(|(_, good)| !good).count();
    let (longest, usual) = (longest(&busy), longest(&quiet));
    println!(
        "{name}, {} copies: {failed} of {} failed, the longest took {longest:?}, and {usual:?} on a quiet server",
        copies.len(),
        busy.len()
    );
    assert!(quiet.iter().all(|(_, good)| *good));
    assert_eq!(failed, 0);
    longest <= usual + MORE
}

async fn copies(fixture: &Fixture, count: usize) -> Vec<Store> {
    let mut copies = vec![fixture.store.clone()];
    while copies.len() < count {
        copies.push(Store::open(&fixture.database.url()).await.unwrap());
    }
    copies
}

fn titled(title: String) -> AppChange {
    AppChange {
        title: Some(title),
        ..AppChange::default()
    }
}

async fn inside(store: &Store, side: &Side, person: PersonId, session: SessionId) -> Acting {
    let now = OffsetDateTime::now_utc();
    let by = decide_inside(store, person, side.organization, session, now).await;
    by.unwrap().unwrap()
}

async fn key(fixture: &Fixture, number: u8) -> [u8; 32] {
    let now = OffsetDateTime::now_utc();
    let new = NewKey {
        agent: format!("agent-{number}"),
        role: Some(Role::Admin),
        expires_at: now + time::Duration::DAY,
        may_end_sooner: false,
        hash: [number + 1; 32],
    };
    let (store, a) = (&fixture.store, &fixture.a);
    let by = inside(store, a, a.admin.person, a.admin.session).await;
    let made = store.add_key(&by, &new, None, now).await;
    made.unwrap();
    new.hash
}

/// One change in A waits for a row that is not let go of, and 50 more come after it.
async fn one_is_stuck(count: usize) -> bool {
    let fixture = Fixture::create().await;
    let (a, copies) = (&fixture.a, copies(&fixture, count).await);
    let app = Ref::Id(a.app);
    let (visitors, hash) = (visitors(&fixture).await, key(&fixture, 0).await);
    let now = OffsetDateTime::now_utc();
    let by_key = decide_key(&fixture.store, hash, now)
        .await
        .unwrap()
        .unwrap();
    let busy = async {
        let mut holder = fixture.database.superuser().await;
        // As another change of it would. Nobody who signs in needs this lock.
        let hold = format!(
            "BEGIN; SELECT FROM apps WHERE id = '{}' FOR NO KEY UPDATE",
            a.app
        );
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let mut changes = JoinSet::new();
        for store in &copies {
            for number in 0..51 {
                // The first is by the admin, with the session that they go on with.
                let by = if number == 0 {
                    inside(store, a, visitors[0].person, visitors[0].session).await
                } else {
                    by_key.clone()
                };
                let (store, app) = (store.clone(), app.clone());
                changes.spawn(async move {
                    let change = titled(format!("Title {number}"));
                    store
                        .change_app(&by, &app, None, &change, now)
                        .await
                        .map(drop)
                });
                if number == 0 {
                    sleep(Duration::from_millis(50)).await;
                }
            }
        }
        sleep(Duration::from_millis(2600)).await;
        holder.execute("ROLLBACK").await.unwrap();
        let done = changes.join_all().await;
        assert!(done.contains(&Ok(())));
        for done in done {
            assert!(matches!(done, Ok(()) | Err(Error::Busy)), "{done:?}");
        }
    };
    compare(
        "one stuck change with 50 behind it",
        visitors,
        &copies,
        busy,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stuck_change_keeps_nobody_from_signing_in() {
    soon_enough(async || one_is_stuck(1).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stuck_changes_in_two_copies_keep_nobody_from_signing_in() {
    soon_enough(async || one_is_stuck(2).await).await;
}

/// Ten keys of A send 100 changes each, all at once.
async fn many_change(count: usize) -> bool {
    let fixture = Fixture::create().await;
    let copies = copies(&fixture, count).await;
    let mut keys = Vec::new();
    for number in 0..10 {
        keys.push(key(&fixture, number).await);
    }
    let app = Ref::Id(fixture.a.app);
    let busy = async {
        sleep(Duration::from_millis(400)).await;
        let mut changes = JoinSet::new();
        for number in 0..1000 {
            let store = copies[number % copies.len()].clone();
            let (hash, app) = (keys[number % 10], app.clone());
            changes.spawn(async move {
                let now = OffsetDateTime::now_utc();
                let by = decide_key(&store, hash, now).await?.unwrap();
                let change = titled(format!("Title {number}"));
                store
                    .change_app(&by, &app, None, &change, now)
                    .await
                    .map(drop)
            });
        }
        let done = changes.join_all().await;
        let saved = done.iter().filter(|done| done.is_ok()).count();
        println!("{saved} of 1000 changes were saved");
        assert!(saved >= 10, "{saved}");
        for done in done {
            assert!(matches!(done, Ok(()) | Err(Error::Busy)), "{done:?}");
        }
    };
    let visitors = visitors(&fixture).await;
    compare("10 keys with 100 changes each", visitors, &copies, busy).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_changes_keeps_nobody_from_signing_in() {
    soon_enough(async || many_change(1).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_changes_in_two_copies_keeps_nobody_from_signing_in() {
    soon_enough(async || many_change(2).await).await;
}
