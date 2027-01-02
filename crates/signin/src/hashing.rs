//! Where passwords are hashed: apart from the web threads, and only a few at once (ticket 12).
//!
//! Hashing takes long on purpose, so it is the cheapest way there is to keep Hallkeep busy. What waits
//! for it stands in a line, in which a browser that knows its person goes before all others, and the
//! others take turns by network. So whoever sends thousands waits behind themselves, and someone
//! elsewhere is next. Of one person there is one hash at a time, whichever page it is for.
//!
//! How long an answer takes tells nothing of what was looked at (refusal R13), and that takes three
//! things:
//!
//! - Every try makes one hash of our own kind, also for nobody and for someone whose hash came from
//!   elsewhere. So those who wait behind it wait as long whoever it was about.
//! - A hash from elsewhere costs what whoever made it chose. It is looked at after that, in a line of
//!   its own, and on Linux only with what others leave of the processor, so it holds up nobody else.
//! - Whatever is not right is said to be so at a moment that is set when the try comes, by how many
//!   came before it from there. What was not looked at by then gets the same answer, and is looked at
//!   all the same: the next try finds a hash of our own.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use axum::http::StatusCode;
use hallkeep_core::{Attempt, CameFrom, PersonId, Try};
use hallkeep_keys::{Checked, LibraryFailed, Password, is_from_elsewhere};
use tokio::sync::{OwnedMutexGuard, oneshot};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep_until, timeout, timeout_at};

use crate::problem::{Problem, Told};
use crate::site::Here;
use crate::{App, Storage};

/// How long someone waits for their turn before they are told that it is too much.
const PATIENCE: Duration = Duration::from_secs(10);
/// The same of a hash from elsewhere, for which nobody waits that long.
const LONG_PATIENCE: Duration = Duration::from_secs(60);
/// How many wait at most. The last one gives way to one that is before it.
const MOST: usize = 2000;

/// A password that was not right is said to be so this long after it came. A hash from elsewhere has to
/// be looked at by then, on a slow processor and behind another one, or its person is turned away.
const SOONEST: Duration = Duration::from_secs(2);
/// And no sooner than this after the one before it from the same network, in which two places look at
/// two hashes that take a second each.
const EACH: Duration = Duration::from_millis(500);
/// Nobody waits longer than this for an answer. Those who come when so many are before them are told
/// that there are too many, whatever they typed.
const LATEST: Duration = Duration::from_secs(10);
/// The end of the time in which a hash from elsewhere is waited for comes this long before the answer,
/// for the refusal to be written down.
const TO_WRITE: Duration = Duration::from_millis(200);
/// How many networks are remembered before those are forgotten that nobody waits in.
const MANY: usize = 10_000;

pub const BUSY: Told = Told {
    status: StatusCode::SERVICE_UNAVAILABLE,
    code: "passwords_busy",
    title: "Too many people are signing in at once",
    detail: "Hallkeep cannot say yet whether your password is right. Check what you typed, and try again in a minute. Or use your passkey.",
};

/// Whose turn it is. Persons go before networks, and those of a kind take turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    /// In a browser that knows them, or changing what is theirs.
    Person(PersonId),
    Network(Option<IpAddr>),
}

/// Who sets a password.
#[derive(Clone, Copy)]
pub enum Sets {
    Person(PersonId),
    /// Somebody who is about to join by the link with this hash. Whoever has one waits among strangers.
    Link([u8; 32]),
}

#[derive(Clone)]
pub struct Hashing {
    ours: Places,
    /// For hashes that came from elsewhere.
    elsewhere: Places,
    /// When the last one from each network is told that it was not right.
    answers: Arc<Mutex<HashMap<Option<IpAddr>, Instant>>>,
}

/// A line, and the few that work at once.
#[derive(Clone)]
struct Places(Arc<Inner>);

struct Inner {
    at_once: usize,
    /// Whether what works here gives way to everything else.
    gives_way: bool,
    line: Mutex<Line>,
}

/// Whether they are a stranger, their turn among those like them, and the order in which they came.
type Place = (bool, u64, u64);

#[derive(Default)]
struct Line {
    working: usize,
    came: u64,
    /// The turn that is had now.
    now: u64,
    /// The last turn that each has taken.
    taken: HashMap<Who, u64>,
    waiting: BTreeMap<Place, oneshot::Sender<Turn>>,
    /// Held by the one hash that each person has under way or in the line.
    persons: HashMap<PersonId, Weak<tokio::sync::Mutex<()>>>,
}

/// One of the few that work now. The next one's turn comes when this is dropped.
struct Turn(Option<Arc<Inner>>);

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(inner) = self.0.take() else {
            return;
        };
        loop {
            let mut line = inner.lock();
            let Some(((_, turn, _), next)) = line.waiting.pop_first() else {
                line.working = line.working.saturating_sub(1);
                line.now = 0;
                line.taken.clear();
                return;
            };
            line.now = line.now.max(turn);
            drop(line);
            // Whoever stopped waiting is passed over, and their turn is not lost.
            let Err(mut unwanted) = next.send(Turn(Some(inner.clone()))) else {
                return;
            };
            unwanted.0 = None;
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Where someone comes from. IPv6 gives each customer the second half of the address to themselves.
pub fn network(from: Option<CameFrom>) -> Option<IpAddr> {
    from.map(|CameFrom(address)| match address.to_canonical() {
        IpAddr::V6(address) => IpAddr::V6((address.to_bits() >> 64 << 64).into()),
        address => address,
    })
}

impl Places {
    fn new(at_once: usize, gives_way: bool) -> Self {
        Self(Arc::new(Inner {
            at_once,
            gives_way,
            line: Mutex::default(),
        }))
    }

    /// Waits until nothing else is hashed for them. A network waits for nobody here.
    async fn alone(&self, who: Who) -> Option<OwnedMutexGuard<()>> {
        let Who::Person(person) = who else {
            return None;
        };
        let own = {
            let persons = &mut self.0.lock().persons;
            let there = persons.get(&person).and_then(Weak::upgrade);
            there.unwrap_or_else(|| {
                persons.retain(|_, own| own.strong_count() > 0);
                let own = Arc::default();
                persons.insert(person, Arc::downgrade(&own));
                own
            })
        };
        Some(own.lock_owned().await)
    }

    /// None when it does not come in time, or too many are before them.
    async fn turn(&self, who: Who, patience: Duration) -> Option<Turn> {
        let wait = {
            let mut line = self.0.lock();
            if line.working < self.0.at_once {
                line.working += 1;
                return Some(Turn(Some(self.0.clone())));
            }
            let now = line.now;
            let taken = line.taken.entry(who).or_insert(now);
            *taken = (*taken).max(now) + 1;
            let turn = *taken;
            line.came += 1;
            let place = (matches!(who, Who::Network(_)), turn, line.came);
            let (give, wait) = oneshot::channel();
            line.waiting.insert(place, give);
            if line.waiting.len() > MOST {
                line.waiting.pop_last();
            }
            wait
        };
        timeout(patience, wait).await.ok()?.ok()
    }

    /// Does this when its turn has come, away from the web threads. It goes on also when whoever asked
    /// has left, and only then is it the next one's turn.
    async fn work<T: Send + 'static>(
        &self,
        who: Who,
        patience: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Problem> {
        let until = Instant::now() + patience;
        let busy = || Problem::from(&BUSY);
        let alone = timeout_at(until, self.alone(who)).await;
        let alone = alone.map_err(|_| busy())?;
        let turn = self.turn(who, until.duration_since(Instant::now())).await;
        let turn = turn.ok_or_else(busy)?;
        let work = move || {
            let done = work();
            drop((turn, alone));
            done
        };
        if self.0.gives_way {
            giving_way(work).await
        } else {
            spawn_blocking(work).await.map_err(Problem::failed)
        }
    }
}

/// In a thread of its own, since one that gave way once does so for good.
async fn giving_way<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Problem> {
    let (tell, told) = oneshot::channel();
    let work = move || {
        // Without it the work is done all the same. For Linux this names the thread, and elsewhere
        // the whole program.
        #[cfg(target_os = "linux")]
        let _ = rustix::process::setpriority_process(None, 19);
        let _ = tell.send(work());
    };
    let thread = std::thread::Builder::new().name("elsewhere".to_owned());
    thread.spawn(work).map_err(Problem::failed)?;
    told.await.map_err(Problem::failed)
}

/// When someone whose password was not right is told so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    at: Instant,
    /// Whether so many came before it from there that nobody is told more than that.
    pub is_cut: bool,
}

impl Answer {
    /// Waits for it, in no one's way.
    pub async fn is_due(&self) {
        sleep_until(self.at).await;
    }

    /// Until when a hash from elsewhere is waited for.
    fn has_to_know_by(&self) -> Instant {
        self.at - TO_WRITE
    }
}

impl Hashing {
    /// Four at once take 76 MiB, and an office of 500 is through in a few seconds.
    pub fn new() -> Self {
        let threads = std::thread::available_parallelism().map_or(2, usize::from);
        Self {
            ours: Places::new(threads.clamp(1, 4), false),
            elsewhere: Places::new((threads / 2).clamp(1, 2), true),
            answers: Arc::default(),
        }
    }

    fn answers(&self) -> MutexGuard<'_, HashMap<Option<IpAddr>, Instant>> {
        self.answers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sets the moment for a try that came now. It depends on nothing but the others from there.
    pub fn answer(&self, from: Option<CameFrom>, came: Instant) -> Answer {
        let mut answers = self.answers();
        if answers.len() >= MANY {
            answers.retain(|_, last| *last > came);
        }
        let last = answers.entry(network(from)).or_insert(came);
        let latest = came + LATEST;
        let at = (*last + EACH).max(came + SOONEST).min(latest);
        *last = at;
        Answer {
            at,
            is_cut: at == latest,
        }
    }

    /// Makes one hash of ours, whoever's address it is and whatever hash they have, so that those who wait
    /// behind it learn nothing of that. One from elsewhere comes back: it was not looked at.
    async fn look(
        &self,
        who: Who,
        password: &Arc<Password>,
        hash: Option<String>,
    ) -> Result<(Checked, Option<String>), Problem> {
        let (ours, elsewhere) = match hash {
            Some(hash) if is_from_elsewhere(&hash) => (None, Some(hash)),
            ours => (ours, None),
        };
        let password = password.clone();
        let look = move || password.check(ours.as_deref());
        Ok((self.ours.work(who, PATIENCE, look).await?, elsewhere))
    }

    /// One of them was right, so those who come after it do not wait for it.
    pub fn was_right(&self, from: Option<CameFrom>) {
        if let Some(last) = self.answers().get_mut(&network(from)) {
            *last = last.checked_sub(EACH).unwrap_or(*last);
        }
    }
}

impl<S: Storage> App<S> {
    /// Whether this is the password of that person, and when to say so if it is not. The try came at
    /// `came`, and has to be counted before.
    pub async fn is_their_password(
        &self,
        attempt: &Attempt<'_>,
        came: Instant,
        password: Password,
        person: Option<PersonId>,
        hash: Option<String>,
    ) -> Result<(bool, Answer), Problem> {
        let known = self.storage.who_is_known_there(attempt);
        let known = known.await.map_err(Problem::stored::<S>)?;
        let who = known.map_or(Who::Network(network(attempt.from)), Who::Person);
        let password = Arc::new(password);
        // Not before, so that those who wait in the line are due in the order in which they stand there.
        let answer = self.hashing.answer(attempt.from, came);
        let (checked, elsewhere) = self.hashing.look(who, &password, hash).await?;
        let Some((person, hash)) = person.zip(elsewhere) else {
            return Ok((checked == Checked::Right, answer));
        };
        // Apart, so that it goes on when the answer is given.
        let looking = tokio::spawn(self.clone().look_elsewhere(who, password, person, hash));
        match timeout_at(answer.has_to_know_by(), looking).await {
            Ok(looked) => Ok((looked.map_err(Problem::failed)?, answer)),
            Err(_) => {
                tracing::warn!(
                    "a password whose hash came from elsewhere was not looked at in time, so its person was turned away. It is looked at now, and their next try is not held up by it."
                );
                Ok((false, answer))
            }
        }
    }

    async fn look_elsewhere(
        self,
        who: Who,
        password: Arc<Password>,
        person: PersonId,
        hash: String,
    ) -> bool {
        let was = hash.clone();
        let look = move || {
            let checked = password.check(Some(&hash));
            let is_right = checked == Checked::RightAndOld;
            (checked, is_right.then(|| password.hash()))
        };
        let looked = self.hashing.elsewhere.work(who, LONG_PATIENCE, look).await;
        let Ok((checked, anew)) = looked else {
            return false;
        };
        if checked == Checked::Unreadable {
            tracing::error!(
                "the hash of a password cannot be read or takes too long to check, so its person cannot sign in with it. They can get back in by a recovery and set another."
            );
        }
        if let Some(Ok(anew)) = &anew {
            let kept = self.storage.hash_password_again(person, &was, anew).await;
            // They are right all the same, and it is made anew the next time.
            if let Err(error) = kept {
                tracing::warn!("a password keeps its hash from elsewhere: {error}");
            }
        }
        checked == Checked::RightAndOld
    }

    /// The hash of a new password, for someone who has shown who they are or has a link that works. Each
    /// is counted, whatever becomes of it: they are work that no wrong password holds back.
    pub async fn hash_password(
        &self,
        here: &Here,
        sets: Sets,
        password: Password,
    ) -> Result<String, Problem> {
        let (about, who) = match sets {
            Sets::Person(person) => (person.as_uuid().as_bytes().to_vec(), Who::Person(person)),
            Sets::Link(link) => (link.to_vec(), Who::Network(network(here.from))),
        };
        self.may_try(here.attempt(Try::PasswordSet, Some(&about)))
            .await?;
        let hash = move || -> Result<String, LibraryFailed> { password.hash() };
        let hash = self.hashing.ours.work(who, PATIENCE, hash);
        hash.await?.map_err(Problem::failed)
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use tokio::task::{JoinHandle, yield_now};

    use super::*;

    const LONG: Duration = Duration::from_secs(60);

    fn from(last: u8) -> Option<CameFrom> {
        Some(CameFrom(IpAddr::V4(Ipv4Addr::new(192, 0, 2, last))))
    }

    fn at(last: u8) -> Who {
        Who::Network(network(from(last)))
    }

    fn known() -> Who {
        Who::Person(PersonId::new())
    }

    /// Waits in the line, and says its name when its turn has come.
    async fn waits(
        places: &Places,
        order: &Arc<Mutex<Vec<String>>>,
        name: String,
        who: Who,
    ) -> JoinHandle<()> {
        let (places, order) = (places.clone(), order.clone());
        let waiting = tokio::spawn(async move {
            let turn = places.turn(who, LONG).await;
            if turn.is_some() {
                order.lock().unwrap().push(name);
            }
            drop(turn);
        });
        yield_now().await;
        waiting
    }

    #[tokio::test]
    async fn one_who_sends_thousands_waits_behind_themselves() {
        let places = Places::new(1, false);
        let order = Arc::default();
        let first = places.turn(at(1), LONG).await.unwrap();
        let mut all = Vec::new();
        for n in 0..50 {
            let name = format!("flood {n}");
            all.push(waits(&places, &order, name, at(1)).await);
        }
        all.push(waits(&places, &order, "another".to_owned(), at(2)).await);
        all.push(waits(&places, &order, "known".to_owned(), known()).await);
        drop(first);
        for one in all {
            one.await.unwrap();
        }
        let order = order.lock().unwrap();
        assert_eq!(order[..4], ["known", "flood 0", "another", "flood 1"]);
        assert_eq!(order.len(), 52);
        let line = places.0.lock();
        assert!(line.working == 0 && line.taken.is_empty() && line.waiting.is_empty());
    }

    #[tokio::test]
    async fn whoever_left_costs_nobody_their_turn() {
        let places = Places::new(1, false);
        let first = places.turn(at(1), LONG).await.unwrap();
        let order = Arc::default();
        let gone = waits(&places, &order, "gone".to_owned(), at(1)).await;
        let late = places.turn(at(2), Duration::from_millis(1)).await;
        assert!(late.is_none());
        let stays = waits(&places, &order, "stays".to_owned(), at(3)).await;
        gone.abort();
        assert!(gone.await.is_err());
        drop(first);
        stays.await.unwrap();
        assert_eq!(*order.lock().unwrap(), ["stays"]);
        assert!(places.turn(Who::Network(None), LONG).await.is_some());
    }

    #[tokio::test]
    async fn the_line_has_an_end_and_someone_known_still_gets_in_it() {
        let places = Places::new(1, false);
        let first = places.turn(at(1), LONG).await.unwrap();
        let order = Arc::default();
        let mut flood = Vec::new();
        for n in 0..MOST {
            flood.push(waits(&places, &order, format!("{n}"), at(1)).await);
        }
        assert!(places.turn(at(1), LONG).await.is_none());
        let known = waits(&places, &order, "known".to_owned(), known()).await;
        assert_eq!(places.0.lock().waiting.len(), MOST);
        drop(first);
        known.await.unwrap();
        assert_eq!(order.lock().unwrap()[0], "known");
    }

    #[tokio::test]
    async fn no_more_work_at_once_than_there_are_places() {
        let places = Places::new(2, false);
        let (one, two) = tokio::join!(places.turn(at(1), LONG), places.turn(at(1), LONG));
        let short = Duration::from_millis(1);
        assert!(places.turn(known(), short).await.is_none());
        drop(one);
        assert!(places.turn(at(1), short).await.is_some());
        drop(two);
    }

    /// Someone who never stops changing their password would otherwise go before everyone who signs in.
    #[tokio::test]
    async fn of_one_person_there_is_one_at_a_time() {
        let places = Places::new(2, false);
        let (me, busy) = (known(), Arc::new(Mutex::new((0, 0))));
        let mut all = Vec::new();
        for _ in 0..20 {
            let (places, busy) = (places.clone(), busy.clone());
            all.push(tokio::spawn(async move {
                let count = busy.clone();
                let work = move || {
                    let mut count = count.lock().unwrap();
                    count.0 += 1;
                    count.1 = count.1.max(count.0);
                    drop(count);
                    std::thread::sleep(Duration::from_millis(5));
                };
                places.work(me, LONG, work).await.unwrap();
                busy.lock().unwrap().0 -= 1;
            }));
        }
        for _ in 0..5 {
            yield_now().await;
        }
        // The other place is free all the time.
        assert_eq!(places.0.lock().working, 1);
        assert!(places.0.lock().waiting.is_empty());
        let other = places.turn(at(1), Duration::ZERO).await;
        assert!(other.is_some());
        drop(other);
        for one in all {
            one.await.unwrap();
        }
        assert_eq!(places.0.lock().working, 0);
        places.work(known(), LONG, || ()).await.unwrap();
        assert_eq!(places.0.lock().persons.len(), 1);
        // Whoever comes meanwhile does not make them forgotten who are being seen to.
        let first = places.alone(me).await;
        let other = places.alone(known()).await;
        assert!(first.is_some() && other.is_some());
        let again = timeout(Duration::from_millis(50), places.alone(me)).await;
        assert!(again.is_err());
        drop(first);
        assert!(places.alone(me).await.is_some());
    }

    /// Refusal R13: nothing of what was looked at is in it, since it is set before.
    #[test]
    fn an_answer_is_due_by_how_many_came_before_it_from_there() {
        let (hashing, now) = (Hashing::new(), Instant::now());
        let due = |from, came| {
            let answer = hashing.answer(from, now + came);
            (answer.at - now, answer.is_cut)
        };
        let ms = Duration::from_millis;
        assert_eq!(due(from(1), ms(0)), (ms(2000), false));
        for n in 1..16 {
            assert_eq!(due(from(1), ms(0)), (ms(2000 + 500 * n), false));
        }
        for _ in 0..50 {
            assert_eq!(due(from(1), ms(0)), (LATEST, true));
        }
        assert_eq!(due(from(1), ms(100)), (LATEST + ms(100), true));
        // There is time left to write down who was refused.
        let answer = hashing.answer(None, now);
        assert_eq!(answer.at - answer.has_to_know_by(), TO_WRITE);
        hashing.was_right(None);
        // Nobody elsewhere waits for that.
        assert_eq!(due(from(2), ms(0)), (ms(2000), false));
        assert_eq!(due(None, ms(0)), (ms(2000), false));
        // Whoever was right leaves room, and what is over is over.
        assert_eq!(due(from(2), ms(100)), (ms(2500), false));
        hashing.was_right(from(2));
        assert_eq!(due(from(2), ms(200)), (ms(2500), false));
        assert_eq!(due(from(2), ms(5000)), (ms(7000), false));
        // Those that nobody waits in are forgotten, so that no stranger fills the memory.
        for n in 0..u32::try_from(MANY).unwrap() {
            let from = CameFrom(IpAddr::V4(Ipv4Addr::from(n)));
            hashing.answer(Some(from), now + LONG);
        }
        hashing.answer(from(3), now + LONG + ms(2000));
        assert_eq!(hashing.answers().len(), 1);
    }

    /// Refusal R13. By the clock, and by the fastest of a few, which a busy machine does not make slower.
    #[tokio::test]
    async fn one_hash_of_ours_is_made_whatever_hash_they_have() {
        let hashing = Hashing::new();
        let password = Arc::new(Password::typed("eight red kites here".to_owned()));
        let from_elsewhere =
            "$2b$04$abcdefghijklmnopqrstuuFsSgr9ZbM9vXKgCdCqsTe4Q3AjbnfCW".to_owned();
        let hashes = [None, Some(password.hash().unwrap()), Some(from_elsewhere)];
        // The three in turns, so that all meet the same machine.
        let mut took = [Duration::MAX; 3];
        for _ in 0..16 {
            for (fastest, hash) in took.iter_mut().zip(&hashes) {
                let began = Instant::now();
                let looked = hashing.look(at(1), &password, hash.clone()).await;
                *fastest = began.elapsed().min(*fastest);
                let (checked, elsewhere) = looked.unwrap();
                let is_ours = hash.as_deref().is_some_and(|hash| !is_from_elsewhere(hash));
                assert_eq!(checked == Checked::Right, is_ours);
                assert_eq!(elsewhere, hash.clone().filter(|_| !is_ours));
            }
        }
        let (least, most) = (took.iter().min().unwrap(), took.iter().max().unwrap());
        assert!(*most < *least * 3, "{took:?}");
    }

    #[tokio::test]
    async fn what_gives_way_is_done_and_ends_its_turn() {
        let places = Places::new(1, true);
        let name = || std::thread::current().name().map(str::to_owned);
        let done = places.work(at(1), LONG, name).await.unwrap();
        assert_eq!(done.as_deref(), Some("elsewhere"));
        // Also when it comes to nothing, which would otherwise keep all others out.
        let failed = places.work(at(1), LONG, || panic!("on purpose")).await;
        let failed: Result<(), Problem> = failed;
        assert!(matches!(failed, Err(Problem::Failed { .. })));
        assert_eq!(places.0.lock().working, 0);
    }

    #[test]
    fn a_customer_with_ipv6_is_one_network() {
        let of = |text: &str| network(Some(CameFrom(text.parse().unwrap())));
        assert_eq!(of("2001:db8:1:2::1"), of("2001:db8:1:2:ffff::9"));
        assert_ne!(of("2001:db8:1:2::1"), of("2001:db8:1:3::1"));
        assert_eq!(of("::ffff:192.0.2.1"), of("192.0.2.1"));
    }
}
