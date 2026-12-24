//! Whatever the admins of one organization do, everyone signs in as if nothing were happening.
//!
//! These compare times, so they are a program of their own, and go one at a time.

#![cfg(test)]

use std::time::Duration;

use hallkeep_core::{
    Acting, AppChange, AppId, Decision, Key, KeyId, Management, NewKey, Page, PersonId, Ref, Role,
    SessionId, Sessions, SignedInBy, Through, decide_access, decide_inside, decide_key,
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

/// Ten keys of A do what they can over all copies, and take things away too, which goes first as well.
/// Meanwhile the admin ends one after the other, and waits for one end of each of the others at most.
/// Whether each was ended within a second.
async fn floods_are_ended(count: usize) -> bool {
    let fixture = Fixture::create().await;
    let (a, copies) = (&fixture.a, copies(&fixture, count).await);
    let mut hashes = Vec::new();
    for number in 0..11 {
        hashes.push(key(&fixture, number).await);
    }
    let all = Page {
        after: None,
        limit: 100,
    };
    let admin = async |store: &Store| inside(store, a, a.admin.person, a.admin.session).await;
    let keys = fixture.store.keys(&admin(&fixture.store).await, all).await;
    let keys = keys.unwrap().items;
    let keys = (0..11).map(|number| {
        let agent = format!("agent-{number}");
        let key = keys.iter().find(|key| key.agent.name == agent);
        key.unwrap().clone()
    });
    let mut keys: Vec<_> = keys.collect();
    let end = async |store: &Store, key: &Key| {
        let started = Instant::now();
        let now = OffsetDateTime::now_utc();
        let ended = store.end_key(&admin(store).await, key.id, now).await;
        assert!(ended.is_ok(), "{ended:?}");
        started.elapsed()
    };
    let usual = end(&fixture.store, &keys.pop().unwrap()).await;

    let mut flood = JoinSet::new();
    for number in 0..800 {
        let (store, app) = (copies[number % copies.len()].clone(), Ref::Id(a.app));
        let hash = hashes[number / 4 % 10];
        flood.spawn(async move {
            let mut told_to_wait = 0;
            for round in 0.. {
                let now = OffsetDateTime::now_utc();
                let by = match decide_key(&store, hash, now).await {
                    Ok(Ok(by)) => by,
                    Ok(Err(_)) => break,
                    Err(_) => continue,
                };
                let done = if number % 4 < 2 {
                    store.end_key(&by, KeyId::new(), now).await.map(drop)
                } else {
                    let change = titled(format!("Title {number} {round}"));
                    let done = store.change_app(&by, &app, None, &change, now);
                    done.await.map(drop)
                };
                if done == Err(Error::Busy) {
                    told_to_wait += 1;
                    sleep(Duration::from_millis(20)).await;
                }
            }
            told_to_wait
        });
    }
    sleep(Duration::from_secs(1)).await;
    let mut longest = Duration::ZERO;
    let mut saved = Vec::new();
    for (key, store) in keys.iter().zip(copies.iter().cycle()) {
        longest = longest.max(end(store, key).await);
        let by_it = format!(
            "SELECT count(*) FROM audit_log WHERE actor_id = '{}'",
            key.agent.id
        );
        saved.push((fixture.database.value(&by_it).await, by_it));
    }
    let told_to_wait: usize = flood.join_all().await.into_iter().sum();
    println!(
        "10 keys that flood, {count} copies: the longest end took {longest:?}, and {usual:?} on a quiet server; {told_to_wait} times one was told to wait"
    );
    assert!(told_to_wait > 0);
    for (then, by_it) in saved {
        assert_eq!(fixture.database.value(by_it).await, then);
    }
    longest < Duration::from_secs(1)
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_that_flood_are_ended_at_once() {
    soon_enough(async || floods_are_ended(1).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_that_flood_two_copies_are_ended_at_once() {
    soon_enough(async || floods_are_ended(2).await).await;
}

/// Someone with a stolen session opens apps without a pause, over two copies. Whether it is over within
/// a second.
async fn used_session_is_over(how: &str) -> bool {
    let fixture = Fixture::create().await;
    let (a, copies) = (&fixture.a, copies(&fixture, 2).await);
    let thief = visitors(&fixture).await[1];
    let mut flood = JoinSet::new();
    for number in 0..40 {
        let store = copies[number % 2].clone();
        flood.spawn(async move {
            let now = OffsetDateTime::now_utc();
            let decided = decide_access(&store, thief.person, thief.app, None, thief.session, now);
            let Ok(Decision::Granted(granted)) = decided.await else {
                panic!("they were not let in");
            };
            loop {
                let opened = store.as_person(thief.person, |mut tx| {
                    let granted = &granted;
                    async move {
                        let opened = tx.start_app_session(granted).await?;
                        Ok((tx, opened))
                    }
                });
                if opened.await == Ok(None) {
                    break;
                }
            }
        });
    }
    sleep(Duration::from_millis(500)).await;
    let store = Store::open(&fixture.database.url()).await.unwrap();
    let by = inside(&store, a, a.admin.person, a.admin.session).await;
    let (now, started) = (OffsetDateTime::now_utc(), Instant::now());
    let ended = if how == "signing out" {
        store.end_session(thief.person, thief.session, now).await
    } else {
        let ended = store.in_organization(a.organization, |tx| {
            let by = &by;
            async move {
                let tx = tx.end_membership(by, a.member.membership, now).await?;
                Ok((tx, ()))
            }
        });
        ended.await
    };
    let took = started.elapsed();
    println!("{how} while the session opens apps without a pause: {took:?}");
    assert_eq!(ended, Ok(()));
    // Each of them finds that it is over.
    flood.join_all().await;
    took < Duration::from_secs(1)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_is_over_however_much_it_is_used() {
    for how in ["signing out", "ending the membership"] {
        soon_enough(async || used_session_is_over(how).await).await;
    }
}

/// The longest that an end can take: a change hangs in each copy, one behind the other in the database,
/// and more come after them.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_is_ended_when_the_changes_under_way_give_up() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let fixture = Fixture::create().await;
    let (a, copies) = (&fixture.a, copies(&fixture, 2).await);
    let hash = key(&fixture, 0).await;
    let now = OffsetDateTime::now_utc();
    let thief = decide_key(&copies[0], hash, now).await.unwrap().unwrap();
    let Through::Key(id) = thief.through() else {
        panic!("not a key");
    };
    let mut holder = fixture.database.superuser().await;
    let hold = format!("BEGIN; SELECT FROM apps WHERE id = '{}' FOR UPDATE", a.app);
    holder.execute(AssertSqlSafe(hold)).await.unwrap();
    let mut changes = JoinSet::new();
    for number in 0..200 {
        let (store, by, app) = (copies[number % 2].clone(), thief.clone(), Ref::Id(a.app));
        changes.spawn(async move {
            let change = titled(format!("Title {number}"));
            let done = store.change_app(&by, &app, None, &change, now);
            done.await.map(drop)
        });
    }
    sleep(Duration::from_millis(300)).await;
    let started = Instant::now();
    let by = inside(&copies[0], a, a.admin.person, a.admin.session).await;
    let ended = copies[0].end_key(&by, id, now).await;
    let took = started.elapsed();
    println!("behind a change that hangs in each of two copies, an end took {took:?}");
    assert!(ended.is_ok(), "{ended:?}");
    assert!(took < Duration::from_secs(10));
    for done in changes.join_all().await {
        assert!(done.is_err());
    }
}
