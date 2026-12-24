//! The changes of one organization wait for each other here, before any of them takes a connection.
//!
//! The database makes them one at a time as well, because there can be several copies of the program.
//! But whoever waits there holds a connection, and a single slow change with a few behind it would
//! hold them all.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hallkeep_core::OrganizationId;
use tokio::runtime::Handle;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::{Instant, sleep, timeout_at};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::setup::ANSWER_WAIT;

/// How many changes of one organization can wait or be under way. One key may send 100 at once.
const MOST: usize = 100;

/// Whose turn it is in each organization that is changing something.
#[derive(Default)]
pub(crate) struct Turns(Mutex<HashMap<Uuid, Line>>);

struct Line {
    /// Who waits and who has the turn.
    there: usize,
    turn: Arc<Semaphore>,
}

impl Turns {
    /// Waits until nobody else changes this organization. [`Error::Busy`] when too many wait already,
    /// or when it takes too long.
    pub async fn wait(self: &Arc<Self>, id: OrganizationId, until: Instant) -> Result<Turn> {
        let id = id.as_uuid();
        let line = {
            let mut lines = self.lines();
            let line = lines.entry(id).or_insert_with(|| Line {
                there: 0,
                turn: Arc::new(Semaphore::new(1)),
            });
            if line.there >= MOST {
                return Err(Error::Busy);
            }
            line.there += 1;
            line.turn.clone()
        };
        // From here on, whoever goes away leaves the line.
        let mut turn = Turn {
            turns: self.clone(),
            organization: id,
            has: None,
            done: false,
        };
        match timeout_at(until, line.acquire_owned()).await {
            Ok(Ok(has)) => turn.has = Some(has),
            Ok(Err(_)) | Err(_) => return Err(Error::Busy),
        }
        Ok(turn)
    }

    fn lines(&self) -> MutexGuard<'_, HashMap<Uuid, Line>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A place in the line, until it is dropped.
pub(crate) struct Turn {
    turns: Arc<Turns>,
    organization: Uuid,
    has: Option<OwnedSemaphorePermit>,
    done: bool,
}

impl Turn {
    /// The change has ended, well or not, and its connection is free.
    pub fn done(mut self) {
        self.done = true;
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // Whoever gave up in the middle of a change left its connection behind, which may still wait
        // for an answer. Until that is let go of, the next would take another one, and so on through
        // all there are.
        if !self.done
            && let Some(has) = self.has.take()
            && let Ok(runtime) = Handle::try_current()
        {
            let rest = Self {
                turns: self.turns.clone(),
                organization: self.organization,
                has: Some(has),
                done: true,
            };
            runtime.spawn(async move {
                sleep(ANSWER_WAIT).await;
                drop(rest);
            });
            return;
        }
        let mut lines = self.turns.lines();
        if let Some(line) = lines.get_mut(&self.organization) {
            line.there -= 1;
            if line.there == 0 {
                lines.remove(&self.organization);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use hallkeep_core::{Acting, AppChange, KeyStorage, Management, Ref, Sessions, SignedInBy};
    use sqlx::{AssertSqlSafe, Executor};
    use time::OffsetDateTime;
    use tokio::task::JoinSet;
    use tokio::time::timeout;

    use super::*;
    use crate::testing::{Fixture, Side};
    use crate::{Store, System};

    fn titled(title: &str) -> AppChange {
        AppChange {
            title: Some(title.to_owned()),
            ..AppChange::default()
        }
    }

    /// Whoever goes away in the middle of a change leaves its connection waiting for an answer. If the
    /// next took another one, a single organization would soon have them all.
    #[tokio::test]
    async fn changes_that_are_given_up_on_take_no_more_than_one_connection() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let now = OffsetDateTime::now_utc();
        let mut holder = fixture.database.superuser().await;
        let hold = format!("BEGIN; SELECT FROM apps WHERE id = '{}' FOR UPDATE", a.app);
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let change = async |side: &Side| {
            let (by, app) = (Acting::operator(side.organization), Ref::Id(side.app));
            let change = titled("Other");
            store
                .change_app(&by, &app, None, &change, now)
                .await
                .map(drop)
        };
        for _ in 0..10 {
            let given_up = timeout(Duration::from_millis(100), change(a)).await;
            assert!(given_up.is_err());
        }
        assert_eq!(store.changing.pool.size(), 1);
        assert_eq!(change(b).await, Ok(()));
        // It goes on in A too, once there is nothing in the way.
        holder.execute("ROLLBACK").await.unwrap();
        assert_eq!(change(a).await, Ok(()));
        assert!(store.turns.lines().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn only_so_many_wait_and_only_so_long() {
        let turns = Arc::new(Turns::default());
        let (a, b) = (OrganizationId::new(), OrganizationId::new());
        let soon = || Instant::now() + Duration::from_millis(300);
        let first = turns.wait(a, soon()).await.unwrap();
        let mut waiting = JoinSet::new();
        for _ in 1..MOST {
            let (turns, until) = (turns.clone(), soon());
            waiting.spawn(async move { turns.wait(a, until).await.map(Turn::done) });
        }
        while turns.lines().values().any(|line| line.there < MOST) {
            tokio::task::yield_now().await;
        }
        // One more is told at once, and another organization has a line of its own.
        let started = Instant::now();
        assert_eq!(turns.wait(a, soon()).await.err(), Some(Error::Busy));
        turns.wait(b, soon()).await.unwrap().done();
        assert_eq!(started.elapsed(), Duration::ZERO);
        for waited in waiting.join_all().await {
            assert_eq!(waited, Err(Error::Busy));
        }
        assert!(started.elapsed() >= Duration::from_millis(300));
        first.done();
        turns.wait(a, soon()).await.unwrap().done();
        assert!(turns.lines().is_empty());
    }

    /// The rest of the time is for the change, when its turn comes.
    #[tokio::test]
    async fn a_change_waits_for_its_turn_half_of_the_time_it_has() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_patience(Duration::from_secs(4));
        let organization = fixture.a.organization;
        let far = Instant::now() + Duration::from_secs(60);
        let first = store.turns.wait(organization, far).await.unwrap();
        let (by, app) = (Acting::operator(organization), Ref::Id(fixture.a.app));
        let (change, now) = (titled("Other"), OffsetDateTime::now_utc());
        let started = Instant::now();
        let waited = store.change_app(&by, &app, None, &change, now).await;
        let took = started.elapsed();
        assert_eq!(waited.err(), Some(Error::Busy));
        assert!(took >= Duration::from_secs(2) && took < Duration::from_secs(4));
        first.done();
        let changed = store.change_app(&by, &app, None, &change, now).await;
        assert!(changed.is_ok());
    }

    /// Each kind of work has connections that no other takes.
    #[tokio::test]
    async fn what_admins_do_leaves_the_connections_for_signing_in() {
        let fixture = Fixture::create().await;
        let sizes = |store: &Store| {
            let pools = [&store.pool, &store.reading.pool, &store.changing.pool];
            pools.map(|pool| pool.options().get_max_connections())
        };
        let usual = Store::open(&fixture.database.url()).await.unwrap();
        assert_eq!(sizes(&usual), [10, 5, 5]);
        assert_eq!(sizes(&usual.with_connections(20)), [10, 5, 5]);
        let store = usual.with_connections(8);
        assert_eq!(sizes(&store), [4, 2, 2]);
        let store = store.with_patience(Duration::from_millis(500));
        let (person, now) = (fixture.a.admin.person, OffsetDateTime::now_utc());
        let started = store.start_session(person, SignedInBy::Passkey, [1; 32], now);
        started.await.unwrap().unwrap();
        let session = store.session([1; 32], now).await.unwrap().unwrap();
        let by = Acting::operator(fixture.a.organization);
        let (app, title) = (Ref::Id(fixture.a.app), titled("Other"));

        let (reading, changing) = (store.for_reading(), store.over(&store.changing));
        let mut taken = Vec::new();
        for _ in 0..2 {
            taken.push(reading.begin(System::Upkeep).await.unwrap());
        }
        assert_eq!(store.whoami(&by).await.err(), Some(Error::Busy));
        assert_eq!(store.key_row([1; 32]).await.err(), Some(Error::Busy));
        let own = store.organizations_of(&session).await;
        assert_eq!(own.err(), Some(Error::Busy));
        let changed = store.change_app(&by, &app, None, &title, now).await;
        assert!(changed.is_ok());
        for _ in 0..2 {
            taken.push(changing.begin(System::Upkeep).await.unwrap());
        }
        let changed = store.change_app(&by, &app, None, &title, now).await;
        assert_eq!(changed.err(), Some(Error::Busy));
        // Or a database that is away would be called busy.
        assert_eq!(store.open.load(Ordering::Relaxed), 0);
        let started = store.start_session(person, SignedInBy::Passkey, [2; 32], now);
        assert!(started.await.unwrap().is_some());
        assert!(store.session([2; 32], now).await.unwrap().is_some());
    }
}
