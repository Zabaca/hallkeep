//! Whatever the admins of one organization do, everyone signs in as if nothing were happening.
//!
//! These compare times, so they are a program of their own, and go one at a time. Each is ignored,
//! so `cargo test` alone leaves them out: beside other tests they would measure those, and they are poor
//! judges of a line that was broken on purpose, which is what `scripts/mutants` asks. There a machine
//! that is slow for a moment looks like a fault, and each broken line took minutes longer.
//! `scripts/check` runs them after all others: `cargo test -p hallkeep-store --test busy -- --ignored`.
//! Whatever only these would notice has a test beside the code that counts, and measures nothing.

#![cfg(test)]

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use hallkeep_core::{
    Acting, AppChange, AppId, Attempt, CameFrom, ClaimsAsked, CodeIssued, CodeTaken, Connections,
    Decision, EntryFilter, Granted, Key, KeyId, KeyStorage, Management, MayTry, NewCode, NewKey,
    NotAllowed, Page, PendingRequest, PersonId, Ref, Role, SessionId, Sessions, SignedInBy,
    Through, Tries, Try, Waiting, decide_access, decide_again, decide_inside, decide_key,
};
use hallkeep_store::testing::{Fixture, Side, end_membership};
use hallkeep_store::{Error, Result, Store};
use sqlx::{AssertSqlSafe, Executor, PgConnection};
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// How long someone who signs in may wait more than where nothing else happens. On a machine where that
/// takes seconds already, it is a quarter of it: the changes are work for the same machine.
const MORE: Duration = Duration::from_millis(250);
const EACH: Duration = Duration::from_millis(25);
/// How long a page waits for the database.
const PAGE: Duration = Duration::from_secs(3);

/// Someone who signs in, with the cookie of the session they have already.
#[derive(Clone, Copy)]
struct Visitor {
    person: PersonId,
    app: AppId,
    cookie: [u8; 32],
    session: SessionId,
    from: CameFrom,
}

/// Where the one machine is that never stops. A's admin works in the same place.
const STRANGER: CameFrom = CameFrom(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1)));

fn cookie() -> [u8; 32] {
    let halves = [Uuid::now_v7().into_bytes(), Uuid::now_v7().into_bytes()];
    halves.concat().try_into().unwrap()
}

/// The members of both organizations, and the admin of A, who makes changes at the same time.
async fn visitors(fixture: &Fixture) -> [Visitor; 3] {
    let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
    let visitor = async |side: &Side, person, from| {
        let cookie = cookie();
        let session = store.start_session(person, SignedInBy::Passkey, cookie, now);
        Visitor {
            person,
            app: side.app,
            cookie,
            session: session.await.unwrap().unwrap(),
            from,
        }
    };
    let elsewhere = |last| CameFrom([192, 0, 2, last].into());
    let (a, b) = (&fixture.a, &fixture.b);
    [
        visitor(a, a.admin.person, STRANGER).await,
        visitor(a, a.member.person, elsewhere(1)).await,
        visitor(b, b.member.person, elsewhere(2)).await,
    ]
}

/// Gives an app a code for whoever was let in, which answers a request that waited while they signed
/// in. None when their session has ended.
async fn give_code(
    store: &Store,
    granted: Granted,
    now: OffsetDateTime,
) -> Result<Option<[u8; 32]>> {
    let (hash, browser) = (cookie(), cookie());
    let request = PendingRequest {
        app: Some(granted.app().clone()),
        continue_at: "/oauth/continue".to_owned(),
        data: "{}".to_owned(),
    };
    let request = store
        .keep_request(
            hallkeep_core::Visitor {
                browser,
                also: &[],
                from: None,
                person: None,
            },
            &request,
            now,
        )
        .await?;
    let code = NewCode {
        hash,
        expires_at: now + time::Duration::minutes(1),
        redirect_address: "https://wiki.example.com/callback".to_owned(),
        code_challenge: None,
        nonce: None,
        scopes: vec!["openid".to_owned(), "email".to_owned()],
        claims: ClaimsAsked {
            id_token: vec!["email".to_owned()],
            userinfo: Vec::new(),
        },
        answers: Some((request, browser)),
    };
    let issued = store.issue_code(granted, &code, now).await?;
    Ok((issued == CodeIssued::Issued).then_some(hash))
}

/// Everything the store does for someone who signs in with their passkey and opens an app, which
/// exchanges its code and asks who they are, and then opens it once more with the session they have in
/// another browser. This browser had a session too, which ends.
async fn sign_in(store: &Store, who: Visitor) -> Result<()> {
    let (now, new) = (OffsetDateTime::now_utc(), cookie());
    for what in [Try::SignInBegun, Try::PasskeyAsked, Try::PasskeyAnswered] {
        let attempt = Attempt {
            what,
            about: None,
            from: Some(who.from),
            at: None,
            session: Some(who.cookie),
        };
        assert_eq!(store.may_try(attempt, now).await?, MayTry::Now);
        if what == Try::PasskeyAnswered {
            store.it_worked(attempt).await;
        }
    }
    let start = |cookie| store.start_session(who.person, SignedInBy::Passkey, cookie, now);
    let before = start(cookie()).await?.unwrap();
    start(new).await?.unwrap();
    store.end_session(who.person, before, now).await?;
    // Long enough after the last time to be noted.
    let later = now + time::Duration::minutes(2);
    for cookie in [new, who.cookie] {
        let session = store.session(cookie, later).await?.unwrap();
        let decided = decide_access(store, who.person, who.app, None, session.id, later);
        let Decision::Granted(granted) = decided.await? else {
            panic!("they were not let in");
        };
        let owner = granted.app_owner();
        let code = give_code(store, granted, later).await?.unwrap();
        let CodeTaken::Taken(code) = store.take_code(who.app, owner, code, later).await? else {
            panic!("the code was not taken");
        };
        // For the tokens, and when the app asks with them.
        let found = store.app_session(code.sign_in.of.sid, owner).await?;
        let found = found.unwrap();
        assert_eq!(
            (found.person, found.app_session),
            (who.person, code.sign_in.app_session)
        );
        for _ in 0..2 {
            let again = decide_again(store, who.person, found.app_session, later).await?;
            assert!(again.is_ok());
        }
    }
    Ok(())
}

/// How it went for one after another, at the copies of the program in turn.
async fn all_sign_in(copies: &[Store], who: [Visitor; 3], count: usize) -> Vec<(Duration, bool)> {
    let mut all = JoinSet::new();
    for (at, who) in who.into_iter().cycle().take(count).enumerate() {
        // As the pages do.
        let store = copies[at / 3 % copies.len()].with_patience(PAGE);
        all.spawn(async move {
            let started = Instant::now();
            let done = sign_in(&store, who).await;
            if let Err(why) = &done {
                println!("turned away after {:?}: {why:?}", started.elapsed());
            }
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
    if quiet.iter().any(|(_, good)| !good) {
        println!("this machine is too slow at the moment to say anything");
        return false;
    }
    assert_eq!(failed, 0);
    longest <= usual + MORE.max(usual / 4)
}

async fn copies(fixture: &Fixture, count: usize) -> Vec<Store> {
    let mut copies = vec![fixture.store.clone()];
    while copies.len() < count {
        copies.push(Store::open(&fixture.database.url()).await.unwrap());
    }
    copies
}

fn first<I>(limit: u16) -> Page<I> {
    Page { after: None, limit }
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
        read_only: false,
        apps: None,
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

/// Looks again and again, for much longer than anything takes on a slow machine.
async fn until(what: &str, is_so: impl AsyncFn() -> bool) {
    let started = Instant::now();
    while !is_so().await {
        assert!(started.elapsed().as_secs() < 60, "never came: {what}");
        sleep(Duration::from_millis(10)).await;
    }
}

/// Until so many statements wait for what another has locked.
async fn until_waiting(fixture: &Fixture, count: usize) {
    let waiting = format!(
        "SELECT count(*) >= {count} FROM pg_stat_activity
        WHERE datname = current_database() AND wait_event_type = 'Lock'"
    );
    let is_so = async || fixture.database.value(&waiting).await == "true";
    until("changes that hang", is_so).await;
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
#[ignore = "it measures times"]
async fn a_stuck_change_keeps_nobody_from_signing_in() {
    soon_enough(async || one_is_stuck(1).await).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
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
#[ignore = "it measures times"]
async fn a_flood_of_changes_keeps_nobody_from_signing_in() {
    soon_enough(async || many_change(1).await).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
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
    let admin = async |store: &Store| inside(store, a, a.admin.person, a.admin.session).await;
    let keys = fixture
        .store
        .keys(&admin(&fixture.store).await, first(100))
        .await;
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

    let told_to_wait = Arc::new(AtomicUsize::new(0));
    let mut flood = JoinSet::new();
    for number in 0..800 {
        let told_to_wait = told_to_wait.clone();
        let (store, app) = (copies[number % copies.len()].clone(), Ref::Id(a.app));
        let hash = hashes[number / 4 % 10];
        flood.spawn(async move {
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
                    told_to_wait.fetch_add(1, Ordering::Relaxed);
                    sleep(Duration::from_millis(20)).await;
                }
            }
        });
    }
    sleep(Duration::from_secs(1)).await;
    until("more than there is room for", async || {
        told_to_wait.load(Ordering::Relaxed) > 0
    })
    .await;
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
    flood.join_all().await;
    let told_to_wait = told_to_wait.load(Ordering::Relaxed);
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
#[ignore = "it measures times"]
async fn keys_that_flood_are_ended_at_once() {
    soon_enough(async || floods_are_ended(1).await).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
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
            let (person, app, session) = (thief.person, thief.app, thief.session);
            loop {
                let now = OffsetDateTime::now_utc();
                let decided = decide_access(&store, person, app, None, session, now).await;
                let Decision::Granted(granted) = decided.unwrap() else {
                    break;
                };
                if give_code(&store, granted, now).await == Ok(None) {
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
        end_membership(&store, &by, a.member.membership).await
    };
    let took = started.elapsed();
    println!("{how} while the session opens apps without a pause: {took:?}");
    assert_eq!(ended, Ok(()));
    // Each of them finds that it is over.
    flood.join_all().await;
    took < Duration::from_secs(1)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn a_session_is_over_however_much_it_is_used() {
    for how in ["signing out", "ending the membership"] {
        soon_enough(async || used_session_is_over(how).await).await;
    }
}

/// The longest that an end can take: a change hangs in each copy, one behind the other in the database,
/// and more come after them. Each gives up a lock after 2 seconds.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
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
    until_waiting(&fixture, 2).await;
    let started = Instant::now();
    let by = inside(&copies[0], a, a.admin.person, a.admin.session).await;
    let ended = copies[0].end_key(&by, id, now).await;
    let took = started.elapsed();
    println!("behind a change that hangs in each of two copies, an end took {took:?}");
    assert!(ended.is_ok(), "{ended:?}");
    assert!(took < Duration::from_secs(6));
    for done in changes.join_all().await {
        assert!(done.is_err());
    }
}

/// Does this, and sees that nobody waits in the database for a change that hangs because of this
/// connection. The program lets such a change go after a while and begins again, so how long somebody
/// waited would say little.
async fn nobody_waits_behind<T>(
    fixture: &Fixture,
    holder: &mut PgConnection,
    done: impl Future<Output = T>,
) -> T {
    let own = sqlx::query_scalar("SELECT pg_backend_pid()");
    let own: i32 = own.fetch_one(holder).await.unwrap();
    let mut looks = fixture.database.superuser().await;
    let watch = async {
        loop {
            let behind: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_stat_activity a, unnest(pg_blocking_pids(a.pid)) b
                WHERE a.datname = current_database() AND $1 = ANY (pg_blocking_pids(b)))",
            )
            .bind(own)
            .fetch_one(&mut looks)
            .await
            .unwrap();
            assert!(!behind, "somebody waits for the change that hangs");
            sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        done = done => done,
        () = watch => unreachable!("it goes on until the other is done"),
    }
}

/// Twelve browsers of A's admin sign in, each with a session it had before, while a change that they are
/// making hangs. Right after them someone signs in to B.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn whoever_makes_a_change_that_hangs_signs_in_and_out_meanwhile() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let fixture = Fixture::create().await;
    let (a, store, now) = (&fixture.a, &fixture.store, OffsetDateTime::now_utc());
    let [admin, _, b] = visitors(&fixture).await;
    // The change hangs until the test lets go of the row, and whoever signs in is done before that, however
    // long either takes on a slow machine. Those who waited for it would give up first.
    let (pages, hangs) = [30, 120]
        .map(|seconds| store.with_patience(Duration::from_secs(seconds)))
        .into();
    let start = async |store: &Store| {
        let started = store.start_session(admin.person, SignedInBy::Passkey, cookie(), now);
        started.await.unwrap().unwrap()
    };
    let mut before = Vec::new();
    for _ in 0..12 {
        before.push(start(store).await);
    }
    let mut holder = fixture.database.superuser().await;
    let hold = format!("BEGIN; SELECT FROM apps WHERE id = '{}' FOR UPDATE", a.app);
    holder.execute(AssertSqlSafe(hold)).await.unwrap();
    let mut changes = Vec::new();
    for session in [a.admin.session, admin.session] {
        let (by, store, app) = (
            inside(store, a, admin.person, session).await,
            hangs.clone(),
            Ref::Id(a.app),
        );
        changes.push(tokio::spawn(async move {
            let change = titled("Other".to_owned());
            let done = store.change_app(&by, &app, None, &change, now);
            done.await.map(drop)
        }));
        until_waiting(&fixture, 1).await;
    }

    let mut browsers = JoinSet::new();
    for before in before {
        let pages = pages.clone();
        browsers.spawn(async move {
            let new = pages.start_session(admin.person, SignedInBy::Passkey, cookie(), now);
            assert!(new.await?.is_ok());
            pages.end_session(admin.person, before, now).await
        });
    }
    let all = async { tokio::join!(sign_in(&pages, b), browsers.join_all()) };
    let (other, own) = nobody_waits_behind(&fixture, &mut holder, all).await;
    assert_eq!(other, Ok(()));
    assert!(own.iter().all(Result::is_ok), "{own:?}");
    assert!(changes.iter().all(|change| !change.is_finished()));

    // Nor is the very session waited for that the change is made with, and then nothing is saved.
    until_waiting(&fixture, 1).await;
    let ends = pages.end_session(admin.person, a.admin.session, now);
    let ended = nobody_waits_behind(&fixture, &mut holder, ends).await;
    assert_eq!(ended, Ok(()));
    assert!(!changes[1].is_finished());
    holder.execute("ROLLBACK").await.unwrap();
    let refused = Err(Error::NotAllowed(NotAllowed::Permission));
    let mut done = Vec::new();
    for change in changes {
        done.push(change.await.unwrap());
    }
    assert_eq!(done, [refused, Ok(())]);
    let by_them = "SELECT count(*) FROM audit_log WHERE kind = 'app_changed'";
    assert_eq!(fixture.database.value(by_them).await, "1");
}

/// As many keys as an organization can have, for 20 agents.
async fn all_keys(fixture: &Fixture) -> Vec<[u8; 32]> {
    let rows = format!(
        "INSERT INTO agents (id, organization_id, name, role_id)
        SELECT gen_random_uuid(), r.organization_id, 'thief-' || n, r.id
        FROM generate_series(0, 19) n, roles r
        WHERE r.organization_id = '{}' AND r.app_id IS NULL AND r.key = 'admin';
        INSERT INTO keys (id, organization_id, agent_id, hash, expires_at)
        SELECT gen_random_uuid(), a.organization_id, a.id,
            decode(rpad(lpad(to_hex(k + 10 * substr(a.name, 7)::int), 2, '0'), 64, '0'), 'hex'),
            now() + interval '1 day'
        FROM agents a, generate_series(1, 10) k WHERE a.name LIKE 'thief-%'",
        fixture.a.organization
    );
    let mut superuser = fixture.database.superuser().await;
    superuser.execute(AssertSqlSafe(rows)).await.unwrap();
    let hash = |number| {
        let mut hash = [0; 32];
        hash[0] = number;
        hash
    };
    (1..=200).map(hash).collect()
}

/// As many keys as there can be take things away without a pause, over all copies, which goes before
/// what others change. Meanwhile an admin who is signed in ends one of them and changes an app, and an
/// agent of theirs ends another. The admin does not wait. The agent is behind one end of each of the
/// others and no more, which on a slow machine can be longer than one waits.
async fn ends_without_a_pause(count: usize) -> bool {
    let fixture = Fixture::create().await;
    let (a, copies) = (&fixture.a, copies(&fixture, count).await);
    let mut hashes = all_keys(&fixture).await;
    let now = OffsetDateTime::now_utc();
    let agent = decide_key(&copies[0], hashes.pop().unwrap(), now).await;
    let agent = agent.unwrap().unwrap();
    let admin = inside(&copies[0], a, a.admin.person, a.admin.session).await;
    let ids = copies[0].keys(&admin, first(200)).await.unwrap().items;
    // The agent's own is not to be ended before it ends another.
    let ends = |key: &&Key| key.role == Role::Admin && agent.through() != Through::Key(key.id);
    let ids: Vec<_> = ids.iter().filter(ends).collect();
    let mut thieves = Vec::new();
    for hash in hashes {
        thieves.push(decide_key(&copies[0], hash, now).await.unwrap().unwrap());
    }
    // Those that had their turn in the copy that the agent asks.
    let turns = Arc::new(AtomicUsize::new(0));
    let mut flood = JoinSet::new();
    for number in 0..800 {
        let store = copies[number % copies.len()].clone();
        let by = thieves[number % thieves.len()].clone();
        let turns = (number % copies.len() == 0).then(|| turns.clone());
        flood.spawn(async move {
            let mut count = 0;
            loop {
                match store.end_key(&by, KeyId::new(), now).await {
                    Err(Error::Busy) => {}
                    Ok(_) | Err(Error::Management(_)) => {
                        if let Some(turns) = &turns {
                            turns.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Err(_) => return count,
                }
                count += 1;
            }
        });
    }
    sleep(Duration::from_secs(1)).await;
    let started = Instant::now();
    assert!(copies[0].end_key(&admin, ids[0].id, now).await.is_ok());
    let ended = started.elapsed();
    let (app, change) = (Ref::Id(a.app), titled("Other".to_owned()));
    let started = Instant::now();
    let changed = copies[0].change_app(&admin, &app, None, &change, now).await;
    assert!(changed.is_ok(), "{changed:?}");
    let changed = started.elapsed();
    let (started, before) = (Instant::now(), turns.load(Ordering::Relaxed));
    let done = copies[0].end_key(&agent, ids[1].id, now).await;
    assert!(matches!(done, Ok(_) | Err(Error::Busy)), "{done:?}");
    let (by_agent, turns) = (started.elapsed(), turns.load(Ordering::Relaxed) - before);
    // Each has four that wait or more, and some were counted a moment late.
    assert!(turns < 2 * thieves.len(), "{turns} went before the agent");
    let everyone = "UPDATE keys SET ended_at = now() WHERE ended_at IS NULL";
    fixture.database.run(everyone).await;
    let ends: usize = flood.join_all().await.into_iter().sum();
    println!(
        "199 keys that take things away {ends} times, {count} copies: an admin's end took {ended:?}, their agent's {by_agent:?} behind {turns} others ({}), and a change {changed:?}",
        if done.is_ok() {
            "done"
        } else {
            "told to try again"
        }
    );
    ended < Duration::from_secs(1)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn as_many_keys_as_there_can_be_that_take_things_away_are_ended_at_once() {
    for count in [1, 2] {
        soon_enough(async || ends_without_a_pause(count).await).await;
    }
}

/// As many keys as there can be ask the log about something that is not there, without a pause. The
/// admin finds them in the list and ends one, all within a second, and nobody in B waits.
async fn keys_that_read_are_ended() -> bool {
    let fixture = Fixture::create().await;
    let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
    let rows = format!(
        "INSERT INTO audit_log (id, organization_id, kind, actor, actor_id, details)
        SELECT gen_random_uuid(), '{organization}', 'app_opened', 'agent', '{app}',
            jsonb_build_object('app', jsonb_build_object('id', '{app}'))
        FROM generate_series(1, 200000)",
        organization = a.organization,
        app = a.app,
    );
    let mut superuser = fixture.database.superuser().await;
    superuser.execute(AssertSqlSafe(rows)).await.unwrap();
    let hashes = all_keys(&fixture).await;
    let other = {
        let by = inside(store, b, b.admin.person, b.admin.session).await;
        let new = NewKey {
            agent: "reader".to_owned(),
            role: Some(Role::Auditor),
            read_only: false,
            apps: None,
            expires_at: OffsetDateTime::now_utc() + time::Duration::DAY,
            may_end_sooner: false,
            hash: [9; 32],
        };
        let made = store.add_key(&by, &new, None, OffsetDateTime::now_utc());
        made.await.unwrap();
        new.hash
    };
    let read = async |store: &Store, hash| {
        let by = decide_key(store, hash, OffsetDateTime::now_utc()).await?;
        let Ok(by) = by else { return Ok(false) };
        let filter = EntryFilter {
            about: Some(Uuid::now_v7()),
            ..EntryFilter::default()
        };
        store.entries(&by, &filter, first(100)).await?;
        Ok::<_, Error>(true)
    };
    let mut flood = JoinSet::new();
    let over = Arc::new(AtomicBool::new(false));
    for hash in hashes {
        let (store, over) = (store.clone(), over.clone());
        flood.spawn(async move {
            let mut count = 0;
            while !over.load(Ordering::Relaxed) && read(&store, hash).await != Ok(false) {
                count += 1;
            }
            count
        });
    }
    sleep(Duration::from_secs(1)).await;
    let mut slowest = Duration::ZERO;
    for _ in 0..20 {
        let started = Instant::now();
        assert_eq!(read(store, other).await, Ok(true));
        slowest = slowest.max(started.elapsed());
        sleep(EACH).await;
    }

    let [admin, ..] = visitors(&fixture).await;
    let (started, now) = (Instant::now(), OffsetDateTime::now_utc());
    let session = store.session(admin.cookie, now).await.unwrap().unwrap();
    let own = store.organizations_of(&session).await.unwrap();
    assert!(own.iter().any(|one| one.id == a.organization));
    let by = inside(store, a, admin.person, session.id).await;
    let keys = store.keys(&by, first(200)).await.unwrap().items;
    let ended = store.end_key(&by, keys.last().unwrap().id, now).await;
    let took = started.elapsed();
    assert!(ended.is_ok(), "{ended:?}");
    over.store(true, Ordering::Relaxed);
    let asked: usize = flood.join_all().await.into_iter().sum();
    println!(
        "200 keys asked the log {asked} times: ending one took {took:?}, and a list in B {slowest:?}"
    );
    took < Duration::from_secs(1) && slowest < MORE
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn as_many_keys_as_there_can_be_that_read_are_ended_at_once() {
    soon_enough(async || keys_that_read_are_ended().await).await;
}

/// After an update of Hallkeep all agents come back at once, to a copy that knows none of their keys,
/// while someone sends it made-up ones.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn as_many_keys_as_there_can_be_are_found_by_a_new_copy_at_once() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let fixture = Fixture::create().await;
    let mut asked = JoinSet::new();
    for hash in all_keys(&fixture).await {
        for sent in [hash, cookie(), cookie(), cookie()] {
            let store = fixture.store.clone();
            asked.spawn(async move { (sent == hash, store.key_row(sent).await) });
        }
    }
    for (is_there, found) in asked.join_all().await {
        assert_eq!(found.map(|key| key.is_some()), Ok(is_there));
    }
}

/// One thing that a stranger can have Hallkeep do, as each way in does it. Says whether it was done.
async fn stranger_tries(store: &Store, turn: usize, from: CameFrom) -> Result<bool> {
    let (now, made_up) = (OffsetDateTime::now_utc(), cookie());
    let what = [
        Try::SignInBegun,
        Try::PasskeyAsked,
        Try::UnknownKey,
        Try::Password,
        Try::PasskeyAnswered,
    ][turn % 5];
    let about: Option<&[u8]> = match what {
        Try::UnknownKey => Some(&made_up),
        Try::Password => Some(b"admin@example.com"),
        _ => None,
    };
    let attempt = Attempt {
        what,
        about,
        from: Some(from),
        at: None,
        // As if they had been here before.
        session: turn.is_multiple_of(2).then_some(made_up),
    };
    // What is a secret of ours is looked at first.
    if what == Try::UnknownKey {
        assert_eq!(store.key_row(made_up).await?, None);
    }
    if store.may_try(attempt, now).await? != MayTry::Now {
        return Ok(false);
    }
    match what {
        Try::SignInBegun => {
            let request = PendingRequest {
                app: None,
                continue_at: "/console".to_owned(),
                data: "{}".to_owned(),
            };
            let visitor = hallkeep_core::Visitor {
                browser: made_up,
                also: &[],
                from: Some(from),
                person: None,
            };
            store.keep_request(visitor, &request, now).await?;
        }
        Try::PasskeyAsked => {
            store.keep_step(made_up, Some(from), "{}", now).await?;
        }
        _ => {}
    }
    Ok(true)
}

/// Keys that were stolen in A, and the session of its admin.
struct Stolen<'a> {
    a: &'a Side,
    admin: [u8; 32],
    keys: Vec<KeyId>,
}

impl<'a> Stolen<'a> {
    async fn of(fixture: &'a Fixture, admin: Visitor, count: u8) -> Self {
        let mut keys = Vec::new();
        for number in 0..count {
            let row = fixture.store.key_row(key(fixture, number).await).await;
            keys.push(row.unwrap().unwrap().id);
        }
        Self {
            a: &fixture.a,
            admin: admin.cookie,
            keys,
        }
    }

    /// What an admin does in the console to end one: their session, their organization, the list, the
    /// end. Says how long that took.
    async fn end_one(&mut self, store: &Store) -> Duration {
        let (started, now) = (Instant::now(), OffsetDateTime::now_utc());
        let session = store.session(self.admin, now).await.unwrap().unwrap();
        let by = inside(store, self.a, session.person, session.id).await;
        store.keys(&by, first(200)).await.unwrap();
        let key = self.keys.pop().unwrap();
        store.end_key(&by, key, now).await.unwrap();
        started.elapsed()
    }
}

/// Whether an end was answered in under a second. A small machine on which others sign in takes longer
/// for each thing it does, and then it may take about as long as at the same moment on a quiet server.
fn in_time(took: Duration, usual: Duration) -> bool {
    took < Duration::from_secs(1) || took <= usual + MORE
}

/// Refusal R25: one machine tries all there is, for as long as it likes, over two copies. Meanwhile
/// others sign in and open apps, one of them at the same address, and an admin ends a stolen key.
async fn one_machine_tries_everything() -> bool {
    let (fixture, quiet) = (Fixture::create().await, Fixture::create().await);
    let copies = copies(&fixture, 2).await;
    let here = visitors(&fixture).await;
    let mut stolen = Stolen::of(&fixture, here[0], 1).await;
    let mut elsewhere = Stolen::of(&quiet, visitors(&quiet).await[0], 1).await;
    let over = Arc::new(AtomicBool::new(false));
    let (done, refused) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let mut flood = JoinSet::new();
    for number in 0..600 {
        let store = copies[number % 2].clone();
        let (over, done, refused) = (over.clone(), done.clone(), refused.clone());
        flood.spawn(async move {
            let mut turn = number;
            while !over.load(Ordering::Relaxed) {
                turn += 1;
                match stranger_tries(&store, turn, STRANGER).await {
                    Ok(true) => done.fetch_add(1, Ordering::Relaxed),
                    _ => refused.fetch_add(1, Ordering::Relaxed),
                };
                // The way there and back.
                sleep(Duration::from_millis(5)).await;
            }
        });
    }
    let mut ends = (Duration::ZERO, Duration::ZERO);
    let busy = async {
        sleep(Duration::from_millis(1500)).await;
        ends = tokio::join!(stolen.end_one(&copies[1]), elsewhere.end_one(&quiet.store));
    };
    let good = compare("one machine that tries everything", here, &copies, busy).await;
    over.store(true, Ordering::Relaxed);
    flood.join_all().await;
    let (took, usual) = ends;
    let count = async |table: &str| {
        let count = format!("SELECT count(*) FROM {table}");
        fixture.database.value(count).await
    };
    println!(
        "it did {done:?} things and was refused {refused:?} times; an admin's end took {took:?}, and {usual:?} on a quiet server; {} rows of tries, {} requests and {} steps are kept",
        count("tries").await,
        count("pending_requests").await,
        count("passkey_steps").await,
    );
    good && in_time(took, usual)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn one_machine_that_never_stops_trying_is_in_nobodys_way() {
    soon_enough(async || one_machine_tries_everything().await).await;
}

/// Someone who may sign in, and who opens pages and apps from many browsers without a pause.
async fn one_who_is_signed_in_never_stops() -> bool {
    let fixture = Fixture::create().await;
    let here = visitors(&fixture).await;
    let copies = copies(&fixture, 2).await;
    let them = &fixture.a.shared;
    let mut cookies = Vec::new();
    // The last is in a browser of theirs that does nothing of the kind.
    for _ in 0..11 {
        let (cookie, now) = (cookie(), OffsetDateTime::now_utc());
        let started = copies[0].start_session(them.person, SignedInBy::Passkey, cookie, now);
        started.await.unwrap().unwrap();
        cookies.push(cookie);
    }
    let (person, app, done) = (them.person, fixture.a.app, Arc::new(AtomicBool::new(false)));
    let asked = Arc::new(AtomicUsize::new(0));
    let mut all = JoinSet::new();
    for turn in 0..1000 {
        let store = copies[turn % 2].with_patience(PAGE);
        let (cookie, done, asked) = (cookies[turn % 10], done.clone(), asked.clone());
        all.spawn(async move {
            while !done.load(Ordering::Relaxed) {
                let now = OffsetDateTime::now_utc();
                match store.session(cookie, now).await {
                    Ok(Some(session)) => {
                        asked.fetch_add(1, Ordering::Relaxed);
                        let decided = decide_access(&store, person, app, None, session.id, now);
                        if let Ok(Decision::Granted(granted)) = decided.await {
                            let _ = give_code(&store, granted, now).await;
                        }
                    }
                    Ok(None) => panic!("the session is over"),
                    // Someone who is told that it is busy asks again at once.
                    Err(_) => sleep(Duration::from_millis(1)).await,
                }
            }
        });
    }
    // The longest that an app takes to open, 20 times, for someone who would wait for longer than a page.
    let opens = async |store: &Store, person, app, cookie| {
        let (page, mut longest) = (store.with_patience(4 * PAGE), Duration::ZERO);
        for _ in 0..20 {
            sleep(Duration::from_millis(100)).await;
            let (started, now) = (Instant::now(), OffsetDateTime::now_utc());
            let session = page.session(cookie, now).await.unwrap().unwrap();
            let decided = decide_access(&page, person, app, None, session.id, now);
            assert!(matches!(decided.await, Ok(Decision::Granted(_))));
            longest = longest.max(started.elapsed());
        }
        longest
    };
    let quiet = Fixture::create().await;
    let there = visitors(&quiet).await[0];
    let (mut longest, mut usual) = (Duration::ZERO, Duration::ZERO);
    let own = async {
        (longest, usual) = tokio::join!(
            opens(&copies[0], person, app, cookies[10]),
            opens(&quiet.store, there.person, there.app, there.cookie)
        );
    };
    let good = compare("one who is signed in", here, &copies, own).await;
    done.store(true, Ordering::Relaxed);
    all.join_all().await;
    println!(
        "they were let in {} times; in another browser of theirs an app opens in {longest:?} at most, and in {usual:?} on a quiet server",
        asked.load(Ordering::Relaxed)
    );
    // It waits behind their ten others, two at a time. Within the time of a page is enough, and a machine
    // on which everything is slow may take so many times as long as it does for anybody.
    good && (longest < PAGE || longest <= 5 * usual)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn someone_signed_in_who_never_stops_asking_is_in_nobodys_way() {
    soon_enough(one_who_is_signed_in_never_stops).await;
}

/// Refusal R25: 30,000 made-up keys at once, from one machine or from many.
async fn made_up_keys(networks: usize) -> bool {
    let (fixture, quiet) = (Fixture::create().await, Fixture::create().await);
    let copies = copies(&fixture, 2).await;
    let mut stolen = Stolen::of(&fixture, visitors(&fixture).await[0], 5).await;
    let mut elsewhere = Stolen::of(&quiet, visitors(&quiet).await[0], 5).await;
    let started = Instant::now();
    let mut flood = JoinSet::new();
    for number in 0..30_000 {
        let store = copies[number % 2].clone();
        let network = u32::try_from(number % networks).unwrap();
        let from = CameFrom(Ipv4Addr::from_bits(0x0a00_0000 + network).into());
        // 2 is a key.
        flood.spawn(async move { stranger_tries(&store, 2, from).await });
    }
    let (mut longest, mut usual) = (Duration::ZERO, Duration::ZERO);
    for number in 0..5 {
        let (took, there) = tokio::join!(
            stolen.end_one(&copies[number % 2]),
            elsewhere.end_one(&quiet.store)
        );
        (longest, usual) = (longest.max(took), usual.max(there));
        sleep(EACH).await;
    }
    let done = flood.join_all().await;
    let counted = done.iter().filter(|one| **one == Ok(true)).count();
    println!(
        "30,000 made-up keys from {networks} networks: {counted} were counted, all were answered in {:?}, and of 5 ends the longest took {longest:?}, and {usual:?} on a quiet server",
        started.elapsed()
    );
    in_time(longest, usual)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn made_up_keys_do_not_hold_up_an_admins_end() {
    for networks in [1, 3000] {
        soon_enough(async || made_up_keys(networks).await).await;
    }
}

/// 500 people behind one address, new to their browsers, who all come at the same moment, each on the
/// way to two apps, and are asked for their passkey twice. Nobody is refused.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "it measures times"]
async fn an_office_behind_one_address_signs_in_at_once() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let fixture = Fixture::create().await;
    let copies = copies(&fixture, 2).await;
    let started = Instant::now();
    let mut office = JoinSet::new();
    for person in 0..500 {
        let store = copies[person % 2].with_patience(PAGE);
        office.spawn(async move {
            let (started, address) = (Instant::now(), format!("person{person}@example.com"));
            for (what, times) in [
                (Try::SignInBegun, 2),
                (Try::PasskeyAsked, 2),
                (Try::PasskeyAnswered, 1),
                (Try::Password, 1),
            ] {
                for _ in 0..times {
                    let about = (what == Try::Password).then_some(address.as_bytes());
                    let attempt = Attempt {
                        what,
                        about,
                        from: Some(STRANGER),
                        at: None,
                        session: None,
                    };
                    let now = OffsetDateTime::now_utc();
                    let may = store.may_try(attempt, now).await;
                    assert_eq!(may, Ok(MayTry::Now), "{what:?} of {person}");
                    if [Try::PasskeyAnswered, Try::Password].contains(&what) {
                        store.it_worked(attempt).await;
                    }
                }
            }
            started.elapsed()
        });
    }
    let longest = office.join_all().await.into_iter().max().unwrap();
    println!(
        "500 people from one address, 6 tries each over 2 copies: {:?}, and {longest:?} for the slowest",
        started.elapsed()
    );
}
