//! Where passwords are hashed: apart from the web threads, and only a few at once (ticket 12).
//!
//! Hashing takes long on purpose, so it is the cheapest way there is to keep Hallkeep busy. What waits
//! for it stands in a line, in which a browser that knows its person goes before all others, and the
//! networks of the others take turns. So whoever sends thousands waits behind themselves, and someone
//! elsewhere is next.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::http::StatusCode;
use hallkeep_core::{Attempt, CameFrom, Means};
use hallkeep_keys::{Checked, Password};
use tokio::sync::oneshot;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep_until, timeout};

use crate::problem::{Problem, Told};
use crate::site::Here;
use crate::{App, Storage};

/// How long someone waits for their turn before they are told that it is too much.
const PATIENCE: Duration = Duration::from_secs(10);
/// How many wait at most. The last one gives way to one that is before it.
const MOST: usize = 2000;
/// A password that was wrong is said to be so no sooner than this after it was looked at. A hash that
/// came from elsewhere takes another time than ours, which would tell that its person exists. The
/// slowest that is taken is done by then.
const SOONEST: Duration = Duration::from_secs(1);

const BUSY: Told = Told {
    status: StatusCode::SERVICE_UNAVAILABLE,
    code: "passwords_busy",
    title: "Too many people are signing in at once",
    detail: "Nothing is wrong with your password, and it was not looked at yet. Try again in a minute, or use your passkey.",
};

#[derive(Clone)]
pub struct Hashing(Arc<Inner>);

struct Inner {
    at_once: usize,
    line: Mutex<Line>,
}

/// Whether they are a stranger, the turn of their network, and the order in which they came.
type Place = (bool, u64, u64);

#[derive(Default)]
struct Line {
    working: usize,
    came: u64,
    /// The turn that is had now.
    now: u64,
    /// The last turn that each network has taken.
    taken: HashMap<(bool, Option<IpAddr>), u64>,
    waiting: BTreeMap<Place, oneshot::Sender<Turn>>,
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
fn network(from: Option<CameFrom>) -> Option<IpAddr> {
    from.map(|CameFrom(address)| match address.to_canonical() {
        IpAddr::V6(address) => IpAddr::V6((address.to_bits() >> 64 << 64).into()),
        address => address,
    })
}

impl Hashing {
    /// Four at once take 76 MiB, and an office of 500 is through in a few seconds.
    pub fn new() -> Self {
        let threads = std::thread::available_parallelism().map_or(2, usize::from);
        Self::with(threads.clamp(1, 4))
    }

    fn with(at_once: usize) -> Self {
        Self(Arc::new(Inner {
            at_once,
            line: Mutex::default(),
        }))
    }

    /// None when it does not come in time, or too many are before them.
    async fn turn(
        &self,
        is_known: bool,
        from: Option<CameFrom>,
        patience: Duration,
    ) -> Option<Turn> {
        let wait = {
            let mut line = self.0.lock();
            if line.working < self.0.at_once {
                line.working += 1;
                return Some(Turn(Some(self.0.clone())));
            }
            let (is_stranger, now) = (!is_known, line.now);
            let taken = line.taken.entry((is_stranger, network(from)));
            let taken = taken.or_insert(now);
            *taken = (*taken).max(now) + 1;
            let turn = *taken;
            line.came += 1;
            let place = (is_stranger, turn, line.came);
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
        is_known: bool,
        from: Option<CameFrom>,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Problem> {
        let turn = self.turn(is_known, from, PATIENCE).await;
        let turn = turn.ok_or(Problem::Told {
            told: &BUSY,
            reference: None,
        })?;
        let done = spawn_blocking(move || {
            let done = work();
            drop(turn);
            done
        });
        done.await.map_err(Problem::failed)
    }
}

/// What came of looking at a password.
pub struct Looked {
    pub checked: Checked,
    /// A hash to keep in place of the one that was there, when that was from elsewhere.
    pub anew: Option<String>,
    began: Instant,
}

impl Looked {
    /// Waits until whoever was wrong may be told so, in no one's way.
    pub async fn until_told(&self) {
        sleep_until(self.began + SOONEST).await;
    }
}

impl<S: Storage> App<S> {
    /// Holds a password against a hash. The try has to be counted before.
    pub async fn look_at_password(
        &self,
        attempt: &Attempt<'_>,
        password: Password,
        hash: Option<String>,
    ) -> Result<Looked, Problem> {
        let known = Means::is_known_there(&self.storage, attempt);
        let known = known.await.map_err(Problem::stored::<S>)?;
        let look = move || {
            let began = Instant::now();
            let checked = password.check(hash.as_deref());
            let anew = match checked {
                Checked::RightAndOld => password.hash().ok(),
                Checked::Wrong | Checked::Right | Checked::Unreadable => None,
            };
            Looked {
                checked,
                anew,
                began,
            }
        };
        self.hashing.work(known, attempt.from, look).await
    }

    /// The hash of a new password, for someone who has shown who they are.
    pub async fn hash_password(&self, here: &Here, password: Password) -> Result<String, Problem> {
        let hash = move || password.hash();
        let hash = self.hashing.work(true, here.from, hash).await?;
        hash.map_err(Problem::failed)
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

    /// Waits in the line, and says its name when its turn has come.
    async fn waits(
        hashing: &Hashing,
        order: &Arc<Mutex<Vec<String>>>,
        name: String,
        is_known: bool,
        network: u8,
    ) -> JoinHandle<()> {
        let (hashing, order) = (hashing.clone(), order.clone());
        let waiting = tokio::spawn(async move {
            let turn = hashing.turn(is_known, from(network), LONG).await;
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
        let hashing = Hashing::with(1);
        let order = Arc::default();
        let first = hashing.turn(false, from(1), LONG).await.unwrap();
        let mut all = Vec::new();
        for at in 0..50 {
            let name = format!("flood {at}");
            all.push(waits(&hashing, &order, name, false, 1).await);
        }
        all.push(waits(&hashing, &order, "another".to_owned(), false, 2).await);
        all.push(waits(&hashing, &order, "known".to_owned(), true, 1).await);
        drop(first);
        for one in all {
            one.await.unwrap();
        }
        let order = order.lock().unwrap();
        assert_eq!(order[..4], ["known", "flood 0", "another", "flood 1"]);
        assert_eq!(order.len(), 52);
        let line = hashing.0.lock();
        assert!(line.working == 0 && line.taken.is_empty() && line.waiting.is_empty());
    }

    #[tokio::test]
    async fn whoever_left_costs_nobody_their_turn() {
        let hashing = Hashing::with(1);
        let first = hashing.turn(false, from(1), LONG).await.unwrap();
        let order = Arc::default();
        let gone = waits(&hashing, &order, "gone".to_owned(), false, 1).await;
        let late = hashing.turn(false, from(2), Duration::from_millis(1)).await;
        assert!(late.is_none());
        let stays = waits(&hashing, &order, "stays".to_owned(), false, 3).await;
        gone.abort();
        assert!(gone.await.is_err());
        drop(first);
        stays.await.unwrap();
        assert_eq!(*order.lock().unwrap(), ["stays"]);
        assert!(hashing.turn(false, None, LONG).await.is_some());
    }

    #[tokio::test]
    async fn the_line_has_an_end_and_someone_known_still_gets_in_it() {
        let hashing = Hashing::with(1);
        let first = hashing.turn(false, from(1), LONG).await.unwrap();
        let order = Arc::default();
        let mut flood = Vec::new();
        for at in 0..MOST {
            flood.push(waits(&hashing, &order, format!("{at}"), false, 1).await);
        }
        assert!(hashing.turn(false, from(1), LONG).await.is_none());
        let known = waits(&hashing, &order, "known".to_owned(), true, 1).await;
        assert_eq!(hashing.0.lock().waiting.len(), MOST);
        drop(first);
        known.await.unwrap();
        assert_eq!(order.lock().unwrap()[0], "known");
    }

    #[tokio::test]
    async fn no_more_work_at_once_than_there_are_places() {
        let hashing = Hashing::with(2);
        let (one, two) = tokio::join!(
            hashing.turn(false, None, LONG),
            hashing.turn(false, None, LONG)
        );
        let short = Duration::from_millis(1);
        assert!(hashing.turn(true, None, short).await.is_none());
        drop(one);
        assert!(hashing.turn(false, None, short).await.is_some());
        drop(two);
    }

    #[test]
    fn a_customer_with_ipv6_is_one_network() {
        let of = |text: &str| network(Some(CameFrom(text.parse().unwrap())));
        assert_eq!(of("2001:db8:1:2::1"), of("2001:db8:1:2:ffff::9"));
        assert_ne!(of("2001:db8:1:2::1"), of("2001:db8:1:3::1"));
        assert_eq!(of("::ffff:192.0.2.1"), of("192.0.2.1"));
    }
}
