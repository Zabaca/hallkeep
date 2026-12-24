//! The changes of one organization wait for each other here, before any of them takes a connection.
//!
//! The database makes them one at a time as well, because there can be several copies of the program.
//! But whoever waits there holds a connection, and a single slow change with a few behind it would
//! hold them all.
//!
//! What takes something away goes first. Otherwise whoever holds a stolen key could fill the line, and
//! stay in while the admin who ends that key is told to try again.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hallkeep_core::{Acting, Role, Through};
use tokio::runtime::Handle;
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use uuid::Uuid;

use crate::Lane;
use crate::error::{Error, Result};
use crate::setup::ANSWER_WAIT;

/// How many changes of one organization can wait, and how many ends of one key or session. One key may send 100
/// at once.
const MOST: usize = 100;

/// Whose turn it is in each organization that is changing something. Or, in another of these, which of
/// the questions of one caller is answered.
#[derive(Default)]
pub(crate) struct Turns(Mutex<Lines>);

#[derive(Default)]
struct Lines {
    /// Tells those in line apart.
    last: u64,
    of: HashMap<Uuid, Line>,
}

struct Line {
    under_way: u64,
    /// Who takes something away. Each has one turn and then goes behind the others, so that
    /// nobody's many ends hold up someone else's.
    ends: VecDeque<(Ender, VecDeque<Waiting>)>,
    changes: VecDeque<Waiting>,
}

struct Waiting {
    number: u64,
    go: oneshot::Sender<()>,
}

/// Who takes something away, and as what: a higher role goes first. An admin can make any number of
/// keys, and none that comes before an owner's. It is the key or session that counts, not whose it is,
/// so that a stolen one is not in the way of the same agent's new one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Ender {
    through: Through,
    role: Role,
}

impl From<&Acting> for Ender {
    fn from(by: &Acting) -> Self {
        Self {
            through: by.through(),
            role: by.role(),
        }
    }
}

impl Line {
    fn join(&mut self, end: Option<Ender>, new: Waiting) -> Result<()> {
        let waiting = match end {
            None => &mut self.changes,
            Some(end) => match self.ends.iter_mut().find(|(ender, _)| *ender == end) {
                Some((_, waiting)) => waiting,
                None => {
                    self.ends.push_back((end, VecDeque::from([new])));
                    return Ok(());
                }
            },
        };
        if waiting.len() >= MOST {
            return Err(Error::Busy);
        }
        waiting.push_back(new);
        Ok(())
    }

    /// Whose turn it is now, who is not in the line any more then.
    fn next(&mut self) -> Option<Waiting> {
        let highest = self.ends.iter().map(|(ender, _)| ender.role).max();
        let first = self
            .ends
            .iter()
            .position(|(ender, _)| Some(ender.role) == highest);
        let Some((ender, mut waiting)) = first.and_then(|at| self.ends.remove(at)) else {
            return self.changes.pop_front();
        };
        let next = waiting.pop_front();
        if !waiting.is_empty() {
            self.ends.push_back((ender, waiting));
        }
        next
    }

    fn leave(&mut self, number: u64) {
        self.changes.retain(|waiting| waiting.number != number);
        for (_, waiting) in &mut self.ends {
            waiting.retain(|waiting| waiting.number != number);
        }
        self.ends.retain(|(_, waiting)| !waiting.is_empty());
    }
}

impl Turns {
    /// Waits until nobody else has the turn of this organization or caller. `end` says who takes something away, which
    /// waits for no more than what is under way and for other ends. [`Error::Busy`] when too many wait
    /// already, or when it takes too long.
    pub async fn wait(
        self: &Arc<Self>,
        id: Uuid,
        end: Option<Ender>,
        until: Instant,
    ) -> Result<Turn> {
        let (number, wait) = {
            let mut lines = self.lines();
            lines.last += 1;
            let number = lines.last;
            if let Some(line) = lines.of.get_mut(&id) {
                let (go, wait) = oneshot::channel();
                line.join(end, Waiting { number, go })?;
                (number, Some(wait))
            } else {
                let line = Line {
                    under_way: number,
                    ends: VecDeque::new(),
                    changes: VecDeque::new(),
                };
                lines.of.insert(id, line);
                (number, None)
            }
        };
        // From here on, whoever goes away leaves the line.
        let turn = Turn {
            turns: self.clone(),
            of: id,
            number,
            works_over: None,
        };
        if let Some(wait) = wait {
            let went = timeout_at(until, wait).await;
            went.map_err(|_| Error::Busy)?.map_err(|_| Error::Busy)?;
        }
        Ok(turn)
    }

    /// Fills the line of an organization with changes. As long as this goes on they stay there, and what
    /// is under way ends only when someone waits who goes first.
    #[cfg(test)]
    pub fn keep_full(self: &Arc<Self>, id: Uuid) -> impl Future<Output = ()> {
        const FAR: u64 = 1 << 32;
        let turns = self.clone();
        let (changes, there): (VecDeque<_>, Vec<_>) = (1..=2 * MOST as u64)
            .map(|number| {
                let (go, wait) = oneshot::channel();
                let number = FAR + number;
                (Waiting { number, go }, wait)
            })
            .unzip();
        let line = Line {
            under_way: FAR,
            ends: VecDeque::new(),
            changes,
        };
        assert!(self.lines().of.insert(id, line).is_none());
        async move {
            loop {
                sleep(Duration::from_millis(1)).await;
                let done = turns.lines().of.get(&id).and_then(|line| {
                    let done = line.under_way >= FAR && !line.ends.is_empty();
                    done.then_some(line.under_way)
                });
                if let Some(number) = done {
                    drop(Turn {
                        turns: turns.clone(),
                        of: id,
                        number,
                        works_over: None,
                    });
                }
                assert!(!there.is_empty());
            }
        }
    }

    fn lines(&self) -> MutexGuard<'_, Lines> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A place in the line, until it is dropped.
pub(crate) struct Turn {
    turns: Arc<Turns>,
    of: Uuid,
    number: u64,
    works_over: Option<Lane>,
}

impl Turn {
    /// The change begins, over one of these connections.
    pub fn begin(&mut self, lane: &Lane) {
        self.works_over = Some(lane.clone());
    }

    /// Whether someone waits for this who takes something away.
    pub fn holds_up_an_end(&self) -> bool {
        let lines = self.turns.lines();
        let line = lines.of.get(&self.of);
        line.is_some_and(|line| !line.ends.is_empty())
    }

    /// The change has ended, well or not, and its connection is free.
    pub fn done(mut self) {
        self.works_over = None;
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // Whoever gave up in the middle of a change left its connection behind, which may still wait
        // for an answer. Until that is let go of, the next would take another one, and so on through
        // all there are.
        if let Some(lane) = self.works_over.take()
            && let Ok(runtime) = Handle::try_current()
        {
            let rest = Self {
                turns: self.turns.clone(),
                of: self.of,
                number: self.number,
                works_over: None,
            };
            runtime.spawn(async move {
                let let_go = async {
                    while lane.has_one_left_behind() {
                        sleep(Duration::from_millis(5)).await;
                    }
                };
                let _ = timeout(ANSWER_WAIT, let_go).await;
                drop(rest);
            });
            return;
        }
        let mut lines = self.turns.lines();
        let Some(line) = lines.of.get_mut(&self.of) else {
            return;
        };
        if line.under_way != self.number {
            line.leave(self.number);
            return;
        }
        while let Some(next) = line.next() {
            line.under_way = next.number;
            // Not when they went away at this moment.
            if next.go.send(()).is_ok() {
                return;
            }
        }
        lines.of.remove(&self.of);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use hallkeep_core::{
        AppChange, KeyId, KeyStorage, Management, Ref, Sessions, SignedInBy, decide_inside,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use time::OffsetDateTime;
    use tokio::task::JoinSet;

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
        assert!(store.turns.lines().of.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn only_so_many_wait_and_only_so_long() {
        let turns = Arc::new(Turns::default());
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        let soon = || Instant::now() + Duration::from_millis(300);
        let first = turns.wait(a, None, soon()).await.unwrap();
        let mut waiting = JoinSet::new();
        for _ in 0..MOST {
            let (turns, until) = (turns.clone(), soon());
            waiting.spawn(async move { turns.wait(a, None, until).await.map(Turn::done) });
        }
        while turns
            .lines()
            .of
            .values()
            .any(|line| line.changes.len() < MOST)
        {
            tokio::task::yield_now().await;
        }
        // One more is told at once, and another organization has a line of its own.
        let started = Instant::now();
        assert_eq!(turns.wait(a, None, soon()).await.err(), Some(Error::Busy));
        turns.wait(b, None, soon()).await.unwrap().done();
        assert_eq!(started.elapsed(), Duration::ZERO);
        for waited in waiting.join_all().await {
            assert_eq!(waited, Err(Error::Busy));
        }
        assert!(started.elapsed() >= Duration::from_millis(300));
        // Whoever went away does not count any more.
        assert!(turns.lines().of[&a].changes.is_empty());
        first.done();
        turns.wait(a, None, soon()).await.unwrap().done();
        assert!(turns.lines().of.is_empty());
    }

    /// Whoever goes away does not hold up the next for longer than their connection does.
    #[tokio::test]
    async fn the_next_waits_only_until_the_answer_came_that_nobody_waits_for() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let mut holder = fixture.database.superuser().await;
        let hold = format!("BEGIN; SELECT FROM apps WHERE id = '{}' FOR UPDATE", a.app);
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        let (other, now) = (titled("Other"), OffsetDateTime::now_utc());
        let change = store.change_app(&by, &app, None, &other, now);
        let given_up = timeout(Duration::from_millis(500), change).await;
        assert!(given_up.is_err());
        holder.execute("ROLLBACK").await.unwrap();
        let started = Instant::now();
        let change = store.change_app(&by, &app, None, &other, now).await;
        assert!(change.is_ok());
        assert!(started.elapsed() < ANSWER_WAIT / 2);
    }

    #[tokio::test]
    async fn ends_go_first_and_each_caller_in_turn() {
        let turns = Arc::new(Turns::default());
        let id = Uuid::now_v7();
        let far = Instant::now() + Duration::from_secs(60);
        let agent = |role| Ender {
            through: Through::Key(KeyId::new()),
            role,
        };
        let (thief, admin, owner) = (agent(Role::Admin), agent(Role::Admin), agent(Role::Owner));
        let first = turns.wait(id, None, far).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut all = JoinSet::new();
        for (there, (name, end)) in [
            ("change", None),
            ("thief", Some(thief)),
            ("thief", Some(thief)),
            ("thief", Some(thief)),
            ("change", None),
            ("admin", Some(admin)),
            ("admin", Some(admin)),
            ("owner", Some(owner)),
        ]
        .into_iter()
        .enumerate()
        {
            let (line, order) = (turns.clone(), order.clone());
            all.spawn(async move {
                let turn = line.wait(id, end, far).await.unwrap();
                order.lock().unwrap().push(name);
                turn.done();
            });
            let waiting = |line: &Line| {
                line.changes.len() + line.ends.iter().map(|(_, ends)| ends.len()).sum::<usize>()
            };
            while turns.lines().of.values().any(|line| waiting(line) <= there) {
                tokio::task::yield_now().await;
            }
        }
        // One who goes away is nobody's to wait for.
        let gone = turns.wait(id, Some(owner), Instant::now()).await;
        assert_eq!(gone.err(), Some(Error::Busy));
        assert!(
            turns.lines().of[&id]
                .ends
                .iter()
                .all(|(_, ends)| !ends.is_empty())
        );
        assert_eq!(turns.lines().of[&id].ends.len(), 3);
        // Nor one who goes away at the moment that their turn comes.
        let (go, _) = oneshot::channel();
        let gone = Waiting { number: 0, go };
        let join = |line: &mut Line| line.join(Some(agent(Role::Owner)), gone);
        assert_eq!(turns.lines().of.get_mut(&id).map(join), Some(Ok(())));
        first.done();
        all.join_all().await;
        let order = order.lock().unwrap().join(" ");
        assert_eq!(order, "owner thief admin thief admin thief change change");
        assert!(turns.lines().of.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_has_more_than_so_many_ends_waiting() {
        let turns = Arc::new(Turns::default());
        let id = Uuid::now_v7();
        let far = Instant::now() + Duration::from_secs(1);
        let [thief, admin] = [(); 2].map(|()| {
            Some(Ender {
                through: Through::Key(KeyId::new()),
                role: Role::Admin,
            })
        });
        let first = turns.wait(id, None, far).await.unwrap();
        let mut all = JoinSet::new();
        for _ in 0..=MOST {
            let turns = turns.clone();
            all.spawn(async move { turns.wait(id, thief, far).await.map(Turn::done) });
        }
        // Only the one too many is told before there is a turn.
        assert_eq!(all.join_next().await.unwrap().unwrap(), Err(Error::Busy));
        assert!(Instant::now() < far);
        let (admins, ()) = tokio::join!(turns.wait(id, admin, far), async { first.done() });
        admins.unwrap().done();
        for done in all.join_all().await {
            assert_eq!(done, Ok(()));
        }
    }

    /// The rest of the time is for the change, when its turn comes.
    #[tokio::test]
    async fn a_change_waits_for_its_turn_half_of_the_time_it_has() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_patience(Duration::from_secs(4));
        let organization = fixture.a.organization;
        let far = Instant::now() + Duration::from_secs(60);
        let first = store
            .turns
            .wait(organization.as_uuid(), None, far)
            .await
            .unwrap();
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

    /// A change that hangs begins again, as long as nobody waits for it to end something.
    #[tokio::test]
    async fn a_change_that_hangs_begins_again() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let mut holder = fixture.database.superuser().await;
        let hold = format!("BEGIN; SELECT FROM apps WHERE id = '{}' FOR UPDATE", a.app);
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        let (other, now) = (titled("Other"), OffsetDateTime::now_utc());
        let release = async {
            // A lock is waited for 4 seconds.
            sleep(Duration::from_millis(4500)).await;
            holder.execute("ROLLBACK").await.unwrap();
        };
        let change = store.change_app(&by, &app, None, &other, now);
        let (changed, ()) = tokio::join!(change, release);
        assert!(changed.is_ok(), "{changed:?}");
    }

    /// Whoever asks a lot is answered one thing at a time, and nobody else waits for that.
    #[tokio::test]
    async fn nobodys_questions_hold_up_someone_elses() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_patience(Duration::from_secs(1));
        let (a, now) = (&fixture.a, OffsetDateTime::now_utc());
        let started = store.start_session(a.admin.person, SignedInBy::Passkey, [1; 32], now);
        started.await.unwrap().unwrap();
        let session = store.session([1; 32], now).await.unwrap().unwrap();
        let inside = async |session| {
            let by = decide_inside(&store, a.admin.person, a.organization, session, now).await;
            by.unwrap().unwrap()
        };
        let (thief, admin) = (inside(session.id).await, inside(a.admin.session).await);

        let (_, _asks) = store.reader(session.id.as_uuid()).await.unwrap();
        let started = Instant::now();
        assert_eq!(store.whoami(&thief).await.err(), Some(Error::Busy));
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(500) && took < Duration::from_secs(1));
        let own = store.organizations_of(&session).await;
        assert_eq!(own.err(), Some(Error::Busy));
        assert!(store.whoami(&admin).await.is_ok());

        let (_, _asks) = store.reader(Uuid::from_bytes([2; 16])).await.unwrap();
        assert_eq!(store.key_row([2; 32]).await.err(), Some(Error::Busy));
        assert_eq!(store.key_row([3; 32]).await, Ok(None));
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

        let (reading, changing) = (store.over(&store.reading), store.over(&store.changing));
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
