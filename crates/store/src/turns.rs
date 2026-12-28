//! The changes of one organization wait for each other here, before any of them takes a connection. So
//! does what its admins and agents read, of which a few things go on at once.
//!
//! The database makes the changes one at a time as well, because there can be several copies of the
//! program. But whoever waits there holds a connection, and a single slow change with a few behind it
//! would hold them all.
//!
//! What takes something away goes first. Otherwise whoever holds a stolen key could fill the line, and
//! stay in while the admin who ends that key is told to try again.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hallkeep_core::{ASKS, Acting, KeyId, PersonId, Role, Through};
use tokio::runtime::Handle;
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep, timeout, timeout_at};
use uuid::Uuid;

use crate::Lane;
use crate::error::{Error, Result};
use crate::setup::{ANSWER_WAIT, PATIENCE};

/// How many changes of one organization can wait.
const MOST: usize = 100;
/// How much of one key or session, that goes in turn: all that it may ask for at once, and what it may
/// ask for more while the first of that waits, which is for half the patience at most.
const MOST_OF_A_CALLER: usize = {
    let more = PATIENCE.as_millis() / 2 / ASKS.every.unsigned_abs().as_millis();
    ASKS.at_once as usize + more as usize
};
/// The same for one network, which can be an office whose people all come at once.
const MOST_OF_A_NETWORK: usize = 500;
/// Ends go before changes for this long, and then one change goes first. Otherwise a key that ends
/// things without a pause would keep everyone else from changing anything.
const ENDS_ALONE: Duration = Duration::from_millis(500);

/// Whose turn it is in each organization, or in another of these, with each caller.
pub(crate) struct Turns {
    /// How many have their turn at once in one organization.
    at_once: usize,
    lines: Mutex<Lines>,
}

#[derive(Default)]
struct Lines {
    /// Tells those in line apart.
    last: u64,
    of: HashMap<Uuid, Line>,
}

struct Line {
    under_way: Vec<u64>,
    /// Who takes something away, or reads. Each has one turn and then goes behind the others, so that
    /// nobody's many hold up someone else's.
    callers: VecDeque<(Caller, VecDeque<Waiting>)>,
    changes: VecDeque<Waiting>,
    /// When the last change was over, or the line began.
    changed: Instant,
}

struct Waiting {
    number: u64,
    go: oneshot::Sender<()>,
}

/// Who asks, and as what: a higher role goes first, and of the same role a person before a key. An
/// admin can make many keys, and none that comes before an owner's, or before another admin who is
/// signed in. It is the key or session that counts, not whose it is, so that a stolen one is not in the
/// way of the same agent's new one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caller {
    Acting {
        through: Through,
        role: Role,
    },
    /// Whoever applies a plan that takes something away waits for each who takes one thing away. A plan
    /// takes many times as long, and could be made for that.
    Applying {
        through: Through,
        role: Role,
    },
    /// Someone who tries something where they signed in before.
    Person(PersonId),
    /// One of the browsers or apps in which a person is signed in, by its session.
    SignedIn(Uuid),
    /// Whoever sent a key that is being looked up. Those are looked up before more are counted.
    Unknown,
    /// Anybody from one network, by its hash.
    Network([u8; 32]),
}

impl From<&Acting> for Caller {
    fn from(by: &Acting) -> Self {
        Self::Acting {
            through: by.through(),
            role: by.role(),
        }
    }
}

impl Caller {
    pub fn with_cookie(hash: [u8; 32]) -> Self {
        let (half, _) = hash.split_at(16);
        Self::SignedIn(Uuid::from_slice(half).unwrap_or_default())
    }

    pub fn key(id: KeyId, role: Role) -> Self {
        Self::Acting {
            through: Through::Key(id),
            role,
        }
    }

    pub fn of_plan(by: &Acting) -> Self {
        Self::Applying {
            through: by.through(),
            role: by.role(),
        }
    }

    fn is_plan(self) -> bool {
        matches!(self, Self::Applying { .. })
    }

    fn rank(self) -> (bool, Option<Role>, bool) {
        let (role, in_person) = match self {
            Self::Acting { through, role } | Self::Applying { through, role } => {
                (Some(role), !matches!(through, Through::Key(_)))
            }
            Self::Person(_) | Self::SignedIn(_) | Self::Unknown => (None, true),
            Self::Network(_) => (None, false),
        };
        (!self.is_plan(), role, in_person)
    }
}

impl Line {
    fn join(&mut self, caller: Option<Caller>, new: Waiting) -> Result<()> {
        let waiting = match caller {
            None => &mut self.changes,
            Some(caller) => match self.callers.iter_mut().find(|(one, _)| *one == caller) {
                Some((_, waiting)) => waiting,
                None => {
                    self.callers.push_back((caller, VecDeque::from([new])));
                    return Ok(());
                }
            },
        };
        let most = match caller {
            None => MOST,
            Some(Caller::Network(_)) => MOST_OF_A_NETWORK,
            Some(_) => MOST_OF_A_CALLER,
        };
        if waiting.len() >= most {
            return Err(Error::Busy);
        }
        waiting.push_back(new);
        Ok(())
    }

    /// Whose turn it is now, who is not in the line any more then.
    fn next(&mut self) -> Option<Waiting> {
        if self.changed.elapsed() >= ENDS_ALONE
            && let Some(change) = self.changes.pop_front()
        {
            return Some(change);
        }
        let highest = self.callers.iter().map(|(caller, _)| caller.rank()).max();
        let first = self
            .callers
            .iter()
            .position(|(caller, _)| Some(caller.rank()) == highest);
        let Some((caller, mut waiting)) = first.and_then(|at| self.callers.remove(at)) else {
            return self.changes.pop_front();
        };
        let next = waiting.pop_front();
        if !waiting.is_empty() {
            self.callers.push_back((caller, waiting));
        }
        next
    }

    fn leave(&mut self, number: u64) {
        self.changes.retain(|waiting| waiting.number != number);
        for (_, waiting) in &mut self.callers {
            waiting.retain(|waiting| waiting.number != number);
        }
        self.callers.retain(|(_, waiting)| !waiting.is_empty());
    }
}

impl Default for Turns {
    fn default() -> Self {
        Self::with(1)
    }
}

impl Turns {
    /// So many have their turn at once in each organization.
    pub fn with(at_once: usize) -> Self {
        Self {
            at_once,
            lines: Mutex::default(),
        }
    }

    /// Waits for a turn in this organization, or of this caller. `caller` says who takes something
    /// away, which waits for no more than what is under way and for others who do, or who reads.
    /// Without it, this is a change. [`Error::Busy`] when too many wait already, or when it takes too
    /// long.
    pub async fn wait(
        self: &Arc<Self>,
        id: Uuid,
        caller: Option<Caller>,
        until: Instant,
    ) -> Result<Turn> {
        let (number, wait) = {
            let mut lines = self.lines();
            lines.last += 1;
            let number = lines.last;
            let line = lines.of.entry(id).or_insert_with(|| Line {
                under_way: Vec::new(),
                callers: VecDeque::new(),
                changes: VecDeque::new(),
                changed: Instant::now(),
            });
            // Whoever waits is given a turn as soon as there is one, so nobody is passed by here.
            if line.under_way.len() < self.at_once {
                line.under_way.push(number);
                (number, None)
            } else {
                let (go, wait) = oneshot::channel();
                line.join(caller, Waiting { number, go })?;
                (number, Some(wait))
            }
        };
        // From here on, whoever goes away leaves the line.
        let mut turn = Turn {
            turns: self.clone(),
            of: id,
            number,
            is_change: caller.is_none(),
            works_over: None,
            kept: None,
            waited: Duration::ZERO,
        };
        if let Some(wait) = wait {
            let since = Instant::now();
            let went = timeout_at(until, wait).await;
            went.map_err(|_| Error::Busy)?.map_err(|_| Error::Busy)?;
            turn.waited = since.elapsed();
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
            under_way: vec![FAR],
            callers: VecDeque::new(),
            changes,
            changed: Instant::now(),
        };
        assert!(self.lines().of.insert(id, line).is_none());
        async move {
            loop {
                sleep(Duration::from_millis(1)).await;
                let done = turns.lines().of.get(&id).and_then(|line| {
                    let number = line.under_way.first().copied();
                    number.filter(|number| *number >= FAR && !line.callers.is_empty())
                });
                if let Some(number) = done {
                    drop(Turn {
                        turns: turns.clone(),
                        of: id,
                        number,
                        is_change: true,
                        works_over: None,
                        kept: None,
                        waited: Duration::ZERO,
                    });
                }
                assert!(!there.is_empty());
            }
        }
    }

    /// How many changes wait in an organization, but for those that take something away.
    #[cfg(any(test, feature = "testing"))]
    pub fn changes_waiting(&self, id: Uuid) -> usize {
        self.lines()
            .of
            .get(&id)
            .map_or(0, |line| line.changes.len())
    }

    /// How many wait in this line and have no turn yet.
    #[cfg(any(test, feature = "testing"))]
    pub fn waiting(&self, id: Uuid) -> usize {
        let lines = self.lines();
        let line = lines.of.get(&id);
        line.map_or(0, |line| line.callers.iter().map(|one| one.1.len()).sum())
    }

    /// How many who apply a plan that takes something away wait in an organization.
    #[cfg(test)]
    pub fn plans_waiting(&self, id: Uuid) -> usize {
        let lines = self.lines();
        let callers = lines.of.get(&id).into_iter().flat_map(|line| &line.callers);
        callers.filter(|(caller, _)| caller.is_plan()).count()
    }

    fn lines(&self) -> MutexGuard<'_, Lines> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A place in the line, until it is dropped.
pub(crate) struct Turn {
    turns: Arc<Turns>,
    of: Uuid,
    number: u64,
    is_change: bool,
    works_over: Option<Lane>,
    /// Where it goes when this step is done, for the next.
    kept: Option<Kept>,
    waited: Duration,
}

/// Where one request keeps its turn between a step and the next, so that it waits for one once. What it
/// did in the first step would be lost if there were no time left for the second.
#[derive(Clone, Default)]
pub(crate) struct Kept(Arc<Mutex<Option<Turn>>>);

impl Kept {
    /// The turn of the step before, if that was in this line.
    pub fn take(&self, line: Uuid) -> Option<Turn> {
        let mut turn = self.put(None).filter(|turn| turn.of == line)?;
        turn.waited = Duration::ZERO;
        Some(turn)
    }

    /// Whoever goes to wait in another line leaves this one, so that nobody waits for someone who
    /// waits.
    pub fn give_back(&self) {
        drop(self.put(None));
    }

    fn put(&self, turn: Option<Turn>) -> Option<Turn> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut kept, turn)
    }
}

impl Turn {
    /// How long it was waited for in this step. Nothing if there was one at once.
    pub fn waited(&self) -> Duration {
        self.waited
    }

    /// It is not given back after this step, but kept there for the next.
    pub fn keep_in(&mut self, kept: Option<&Kept>) {
        self.kept = kept.cloned();
    }

    /// The change begins, over one of these connections.
    pub fn begin(&mut self, lane: &Lane) {
        self.works_over = Some(lane.clone());
    }

    /// Whether someone waits for this change who takes something away.
    pub fn holds_up_an_end(&self) -> bool {
        let lines = self.turns.lines();
        let line = lines.of.get(&self.of);
        line.is_some_and(|line| !line.callers.is_empty())
    }

    /// Whether someone waits for this who takes one thing away.
    pub fn holds_up_a_single_end(&self) -> bool {
        let lines = self.turns.lines();
        let line = lines.of.get(&self.of);
        line.is_some_and(|line| line.callers.iter().any(|(caller, _)| !caller.is_plan()))
    }

    /// The change has ended, well or not, and its connection is free.
    pub fn done(mut self) {
        self.works_over = None;
        if let Some(kept) = self.kept.take() {
            kept.put(Some(self));
        }
    }

    /// The same after the last step of a request, whose turn is over even if it was kept until now.
    pub fn over(mut self) {
        self.kept = None;
        self.done();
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
                is_change: self.is_change,
                works_over: None,
                kept: None,
                waited: self.waited,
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
        let Some(at) = line.under_way.iter().position(|one| *one == self.number) else {
            line.leave(self.number);
            return;
        };
        line.under_way.remove(at);
        if self.is_change {
            line.changed = Instant::now();
        }
        while let Some(next) = line.next() {
            // Not when they went away at this moment.
            if next.go.send(()).is_ok() {
                line.under_way.push(next.number);
                return;
            }
        }
        if line.under_way.is_empty() {
            lines.of.remove(&self.of);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use hallkeep_core::{
        AppChange, Connections, KeyStorage, Management, NewKey, Page, Ref, SessionId, Sessions,
        SignedInBy, decide_access, decide_inside, decide_key,
    };
    use sqlx::{AssertSqlSafe, Executor};
    use time::OffsetDateTime;
    use tokio::task::JoinSet;

    use super::*;
    use crate::keys::UNKNOWN_KEYS;
    use crate::scope::Limits;
    use crate::testing::{Fixture, Side};
    use crate::{Store, System};

    fn titled(title: &str) -> AppChange {
        AppChange {
            title: Some(title.to_owned()),
            ..AppChange::default()
        }
    }

    /// Lets the others go on until each line is so. It takes them a few steps, or for ever.
    async fn until_there(turns: &Turns, is_so: impl Fn(&Line) -> bool) {
        for _ in 0..10_000 {
            if turns.lines().of.values().all(&is_so) {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("they never came into the line");
    }

    /// The next step did not wait for what the one before waited for.
    #[tokio::test]
    async fn a_turn_that_is_kept_is_waited_for_once() {
        let turns = Arc::new(Turns::default());
        let (line, caller) = (Uuid::now_v7(), Some(Caller::Unknown));
        let until = Instant::now() + Duration::from_secs(60);
        let first = turns.wait(line, caller, until).await.unwrap();
        let waits = async {
            let mut turn = turns.wait(line, caller, until).await.unwrap();
            let kept = Kept::default();
            assert!(turn.waited() > Duration::ZERO);
            turn.keep_in(Some(&kept));
            turn.done();
            assert_eq!(kept.take(line).unwrap().waited(), Duration::ZERO);
        };
        let release = async {
            until_there(&turns, |line| !line.callers.is_empty()).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
            drop(first);
        };
        tokio::join!(waits, release);
    }

    /// As much as it may ask for until the first of it has waited too long, and not one more: what is
    /// too much has to end somewhere.
    #[test]
    fn there_is_room_for_all_that_a_caller_may_ask() {
        let mut may = ASKS.at_once as usize;
        let mut at = ASKS.every;
        while at <= PATIENCE / 2 {
            may += 1;
            at += ASKS.every;
        }
        assert_eq!(MOST_OF_A_CALLER, may);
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
        until_there(&turns, |line| line.changes.len() >= MOST).await;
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
        let agent = |role| Caller::Acting {
            through: Through::Key(KeyId::new()),
            role,
        };
        let (thief, admin, owner) = (agent(Role::Admin), agent(Role::Admin), agent(Role::Owner));
        let signed_in = Caller::Acting {
            through: Through::Session {
                person: PersonId::new(),
                session: SessionId::new(),
            },
            role: Role::Admin,
        };
        let first = turns.wait(id, None, far).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut all = JoinSet::new();
        let plan = Caller::Applying {
            through: Through::Key(KeyId::new()),
            role: Role::Owner,
        };
        for (there, (name, end)) in [
            ("change", None),
            ("plan", Some(plan)),
            ("thief", Some(thief)),
            ("thief", Some(thief)),
            ("thief", Some(thief)),
            ("change", None),
            ("admin", Some(admin)),
            ("admin", Some(admin)),
            ("person", Some(signed_in)),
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
                line.changes.len()
                    + line
                        .callers
                        .iter()
                        .map(|(_, ends)| ends.len())
                        .sum::<usize>()
            };
            until_there(&turns, |line| waiting(line) > there).await;
        }
        // One who goes away is nobody's to wait for.
        let gone = turns.wait(id, Some(owner), Instant::now()).await;
        assert_eq!(gone.err(), Some(Error::Busy));
        assert!(
            turns.lines().of[&id]
                .callers
                .iter()
                .all(|(_, ends)| !ends.is_empty())
        );
        assert_eq!(turns.lines().of[&id].callers.len(), 5);
        // Nor one who goes away at the moment that their turn comes.
        let (go, _) = oneshot::channel();
        let gone = Waiting { number: 0, go };
        let join = |line: &mut Line| line.join(Some(agent(Role::Owner)), gone);
        assert_eq!(turns.lines().of.get_mut(&id).map(join), Some(Ok(())));
        first.done();
        all.join_all().await;
        let order = order.lock().unwrap().join(" ");
        assert_eq!(
            order,
            "owner person thief admin thief admin thief plan change change"
        );
        assert!(turns.lines().of.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_has_more_than_so_many_ends_waiting() {
        let turns = Arc::new(Turns::default());
        let id = Uuid::now_v7();
        let far = Instant::now() + Duration::from_secs(1);
        let [thief, admin] = [(); 2].map(|()| {
            Some(Caller::Acting {
                through: Through::Key(KeyId::new()),
                role: Role::Admin,
            })
        });
        let first = turns.wait(id, None, far).await.unwrap();
        let mut all = JoinSet::new();
        for _ in 0..=MOST_OF_A_CALLER {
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

    /// Half of the connections serve one line, so it takes longer than one for all of them, and longest
    /// where all who use an app wait. A slow server lets them in late, and does not turn them away.
    #[tokio::test]
    async fn a_person_waits_longer_for_their_turn_than_for_a_connection_and_an_app_longest() {
        let fixture = Fixture::create().await;
        let page = fixture.store.with_patience(Duration::from_secs(4));
        // No connection is asked for from here on, so the time that passes need not be real.
        tokio::time::pause();
        let person = fixture.a.admin.person;
        // The API has 15 seconds for a whole answer.
        let api = fixture.store.with_patience(Duration::from_secs(10));
        for (store, seconds) in [(page.asked_by(fixture.a.app), 16), (page, 8), (api, 10)] {
            let one_more = || store.for_person(person, Caller::SignedIn(Uuid::now_v7()));
            let mut others = Vec::new();
            for _ in 0..store.people.at_once {
                others.push(one_more().await.unwrap());
            }
            let started = Instant::now();
            assert_eq!(one_more().await.err(), Some(Error::Busy));
            assert_eq!(started.elapsed().as_secs(), seconds);
            let release = async {
                sleep(Duration::from_secs(seconds - 1)).await;
                drop(others);
            };
            let (turn, ()) = tokio::join!(one_more(), release);
            assert!(turn.is_ok());
        }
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

    /// But not while someone waits who takes something away: the change gives way to them.
    #[tokio::test]
    async fn a_change_that_hangs_lets_an_end_go_first() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let mut holder = fixture.database.superuser().await;
        let hold = format!("BEGIN; SELECT FROM apps WHERE id = '{}' FOR UPDATE", a.app);
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        let (other, now) = (titled("Other"), OffsetDateTime::now_utc());
        let page = Page {
            after: None,
            limit: 1,
        };
        let key = store.keys(&by, page).await.unwrap().items[0].id;
        let end = async {
            fixture.database.until_one_waits().await;
            store.end_key(&by, key, now).await.map(drop)
        };
        let change = store.change_app(&by, &app, None, &other, now);
        let (changed, ended) = tokio::join!(change, end);
        assert_eq!(ended, Ok(()));
        assert!(changed.is_err());
    }

    /// Whoever asks a lot is looked up one time after another, and nobody else waits for that.
    #[tokio::test]
    async fn nobodys_questions_hold_up_someone_elses() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        // Only for what waits in vain.
        let hurried = store.with_patience(Duration::from_secs(1));
        let (a, now) = (&fixture.a, OffsetDateTime::now_utc());
        let started = store.start_session(a.admin.person, SignedInBy::Passkey, [1; 32], now);
        started.await.unwrap().unwrap();
        let session = store.session([1; 32], now).await.unwrap().unwrap();
        let inside = async |store: &Store, session| {
            decide_inside(store, a.admin.person, a.organization, session, now).await
        };
        let thief = inside(store, session.id).await.unwrap().unwrap();
        let admin = inside(store, a.admin.session).await.unwrap().unwrap();

        let one = session.id.as_uuid();
        let (_, _asks) = store.judge(one, None).await.unwrap();
        let (_, _asks_more) = store.judge(one, None).await.unwrap();
        // They ask the database for nothing before their turn, so the time that passes need not be real.
        tokio::time::pause();
        let started = Instant::now();
        assert_eq!(hurried.whoami(&thief).await.err(), Some(Error::Busy));
        assert_eq!(started.elapsed().as_millis(), 500);
        let own = hurried.organizations_of(&session).await;
        assert_eq!(own.err(), Some(Error::Busy));
        let again = inside(&hurried, session.id).await;
        assert_eq!(again.err(), Some(Error::Busy));
        tokio::time::resume();
        assert!(store.whoami(&admin).await.is_ok());
        assert!(inside(store, a.admin.session).await.is_ok());
        // Nor do they, when they open an app.
        let opened = decide_access(store, a.admin.person, a.app, None, session.id, now);
        assert!(opened.await.is_ok());

        // Keys that nobody knows wait for each other, and nobody else waits for them.
        let unknown = Some(Caller::Unknown);
        let (_, first) = store.judge(UNKNOWN_KEYS, unknown).await.unwrap();
        let (_, _second) = store.judge(UNKNOWN_KEYS, unknown).await.unwrap();
        assert_eq!(hurried.key_row([2; 32]).await.err(), Some(Error::Busy));
        assert!(store.whoami(&admin).await.is_ok());
        first.done();
        assert_eq!(store.key_row([3; 32]).await, Ok(None));
    }

    /// Nobody in B waits for the keys of A, nor does a session of A's admin.
    #[tokio::test]
    async fn the_keys_of_an_organization_are_looked_up_over_half_of_the_connections() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        // Only for what waits in vain: a slow server takes longer than that for what does not.
        let hurried = store.with_patience(Duration::from_millis(400));
        let (a, b, now) = (&fixture.a, &fixture.b, OffsetDateTime::now_utc());
        for (side, hash) in [(a, 1), (a, 2), (b, 3)] {
            let new = NewKey {
                agent: format!("agent-{hash}"),
                role: Some(Role::Admin),
                read_only: false,
                apps: None,
                expires_at: now + time::Duration::DAY,
                may_end_sooner: false,
                hash: [hash; 32],
            };
            let by = Acting::operator(side.organization);
            store.add_key(&by, &new, None, now).await.unwrap();
        }
        let look_up = async |hash| decide_key(store, [hash; 32], now).await;
        let thief = look_up(1).await.unwrap().unwrap();
        let (id, caller) = (a.organization.as_uuid(), Some((&thief).into()));
        let (_, first) = store.judge(id, caller).await.unwrap();
        let (_, _second) = store.judge(id, caller).await.unwrap();
        // The first time, it is not known whose a key is.
        assert!(look_up(2).await.is_ok());
        let known = decide_key(&hurried, [2; 32], now).await;
        assert_eq!(known.err(), Some(Error::Busy));
        assert_eq!(hurried.whoami(&thief).await.err(), Some(Error::Busy));
        for _ in 0..2 {
            assert!(look_up(3).await.is_ok());
        }
        let inside = decide_inside(store, a.admin.person, a.organization, a.admin.session, now);
        assert!(store.whoami(&inside.await.unwrap().unwrap()).await.is_ok());
        first.done();
        assert!(look_up(2).await.is_ok());
    }

    /// The other half is for other organizations.
    #[tokio::test]
    async fn an_organization_reads_over_half_of_the_connections() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_connections(20);
        let hurried = store.with_patience(Duration::from_millis(400));
        let [a, b] = [&fixture.a, &fixture.b].map(|side| Acting::operator(side.organization));
        let page = Page {
            after: None,
            limit: 1,
        };
        let (_, first) = store.reader(&a).await.unwrap();
        let (_, _second) = store.reader(&a).await.unwrap();
        let waits = hurried.groups(&a, None, page).await;
        assert_eq!(waits.err(), Some(Error::Busy));
        assert!(store.groups(&b, None, page).await.is_ok());
        first.done();
        assert!(store.groups(&a, None, page).await.is_ok());
    }

    /// Each kind of work has connections that no other takes.
    #[tokio::test]
    async fn what_admins_do_leaves_the_connections_for_signing_in() {
        let fixture = Fixture::create().await;
        let sizes = |store: &Store| {
            let lanes = [&store.judging, &store.reading, &store.changing];
            let [judging, reading, changing] = lanes.map(|lane| &lane.pool);
            let pools = [&store.pool, judging, reading, changing];
            pools.map(|pool| pool.options().get_max_connections())
        };
        let usual = &fixture.store;
        assert_eq!(sizes(usual), [8, 4, 4, 4]);
        assert_eq!(sizes(&usual.with_connections(20)), [8, 4, 4, 4]);
        let store = usual.with_connections(8);
        assert_eq!(sizes(&store), [3, 1, 2, 2]);
        for sends_mail in [true, false] {
            let store = usual.with_mail(sends_mail).with_connections(8);
            assert_eq!(store.sends_mail, sends_mail);
        }
        // Only for what waits in vain.
        let hurried = store.with_patience(Duration::from_millis(500));
        let (person, now) = (fixture.a.admin.person, OffsetDateTime::now_utc());
        let started = store.start_session(person, SignedInBy::Passkey, [1; 32], now);
        started.await.unwrap().unwrap();
        let session = store.session([1; 32], now).await.unwrap().unwrap();
        let by = Acting::operator(fixture.a.organization);
        let (app, title) = (Ref::Id(fixture.a.app), titled("Other"));
        let page = Page {
            after: None,
            limit: 1,
        };

        let [judging, reading, changing] = [&store.judging, &store.reading, &store.changing]
            .map(|lane| store.over(lane, Limits::USUAL));
        let mut taken = Vec::new();
        for _ in 0..2 {
            taken.push(reading.begin(System::Upkeep).await.unwrap());
        }
        let read = hurried.groups(&by, None, page).await;
        assert_eq!(read.err(), Some(Error::Busy));
        assert!(store.organizations_of(&session).await.is_ok());
        let changed = store.change_app(&by, &app, None, &title, now).await;
        assert!(changed.is_ok());
        for _ in 0..2 {
            taken.push(changing.begin(System::Upkeep).await.unwrap());
        }
        let changed = hurried.change_app(&by, &app, None, &title, now).await;
        assert_eq!(changed.err(), Some(Error::Busy));
        // Whoever calls is found out all the same.
        assert!(store.whoami(&by).await.is_ok());
        assert_eq!(store.key_row([1; 32]).await, Ok(None));
        taken.push(judging.begin(System::Upkeep).await.unwrap());
        assert_eq!(hurried.whoami(&by).await.err(), Some(Error::Busy));
        let known = hurried.key_row([1; 32]).await;
        assert_eq!(known.err(), Some(Error::Busy));
        let own = hurried.organizations_of(&session).await;
        assert_eq!(own.err(), Some(Error::Busy));
        // Or a database that is away would be called busy.
        assert_eq!(store.open.load(Ordering::Relaxed), 0);
        let started = store.start_session(person, SignedInBy::Passkey, [2; 32], now);
        assert!(started.await.unwrap().is_ok());
        assert!(store.session([2; 32], now).await.unwrap().is_some());
    }

    /// Ends that never stop go first, and half a second of them is followed by one change.
    #[tokio::test(start_paused = true)]
    async fn a_change_goes_between_ends_that_never_stop() {
        let turns = Arc::new(Turns::default());
        let id = Uuid::now_v7();
        let far = Instant::now() + Duration::from_secs(60);
        let thief = Caller::Acting {
            through: Through::Key(KeyId::new()),
            role: Role::Admin,
        };
        let begun = Instant::now();
        let first = turns.wait(id, Some(thief), far).await.unwrap();
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut all = JoinSet::new();
        for (name, end, count) in [("change", None, 2), ("end", Some(thief), 12)] {
            for _ in 0..count {
                let (line, order) = (turns.clone(), order.clone());
                all.spawn(async move {
                    let turn = line.wait(id, end, far).await.unwrap();
                    order
                        .lock()
                        .unwrap()
                        .push((name, begun.elapsed().as_millis()));
                    sleep(Duration::from_millis(100)).await;
                    turn.done();
                });
                tokio::task::yield_now().await;
            }
        }
        sleep(Duration::from_millis(100)).await;
        first.done();
        all.join_all().await;
        let order = order.lock().unwrap();
        let changes = order.iter().filter(|(name, _)| *name == "change");
        let changes: Vec<_> = changes.map(|(_, at)| *at).collect();
        assert_eq!(changes, [500, 1100]);
    }
}
