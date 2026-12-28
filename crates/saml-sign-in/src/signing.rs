//! Where answers are signed: apart from the web threads, and only a few at once (ticket 32). A signature takes long
//! enough that a crowd of them on a web thread would keep everybody waiting who has anything else on it.
//!
//! Whoever is signed in goes before all who are not, so that no stranger's question takes their turn.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hallkeep_core::PersonId;
use tokio::sync::oneshot;
use tokio::task::spawn_blocking;
use tokio::time::timeout;

/// How long an answer waits for its turn. A request may take twice as long.
const PATIENCE: Duration = Duration::from_secs(10);
/// How many who are signed in have a place at once. A slow machine signs for all of them within [`PATIENCE`].
const PLACES: usize = 500;
/// How many of them one person has: more than anybody opens at once, and few enough to hold up nobody else.
const OF_ONE: usize = 50;
/// How many others wait at once.
const STRANGERS: usize = 500;

/// Too many are before them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Many;

/// Why nothing was signed.
#[derive(Debug)]
pub enum NotSigned {
    Many,
    /// The work broke.
    Broken(tokio::task::JoinError),
}

#[derive(Clone)]
pub struct Signing(Arc<Inner>);

struct Inner {
    at_once: usize,
    line: Mutex<Line>,
}

#[derive(Default)]
struct Line {
    working: usize,
    /// How many places each has who is signed in, from before they stand in the line until they are done.
    places: HashMap<PersonId, usize>,
    signed_in: VecDeque<oneshot::Sender<Turn>>,
    strangers: VecDeque<oneshot::Sender<Turn>>,
}

/// One of the few that sign now. The next one's turn comes when this is dropped.
struct Turn(Option<Arc<Inner>>);

/// The place of somebody who is signed in. Whoever has one gets their turn, so it is taken before their sign-in is
/// saved: after that the same request cannot be sent again.
pub struct Place {
    inner: Arc<Inner>,
    person: PersonId,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// None when it does not come in time, or too many are before them.
    async fn turn(self: &Arc<Self>, is_signed_in: bool) -> Option<Turn> {
        let wait = {
            let line = &mut *self.lock();
            if line.working < self.at_once {
                line.working += 1;
                return Some(Turn(Some(self.clone())));
            }
            let (give, wait) = oneshot::channel();
            if is_signed_in {
                line.signed_in.push_back(give);
            } else {
                // Whoever left is not before anybody.
                line.strangers.retain(|one| !one.is_closed());
                if line.strangers.len() >= STRANGERS {
                    return None;
                }
                line.strangers.push_back(give);
            }
            wait
        };
        timeout(PATIENCE, wait).await.ok()?.ok()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(inner) = self.0.take() else {
            return;
        };
        loop {
            let mut line = inner.lock();
            let next = line.signed_in.pop_front();
            let Some(next) = next.or_else(|| line.strangers.pop_front()) else {
                line.working = line.working.saturating_sub(1);
                return;
            };
            drop(line);
            // Whoever stopped waiting is passed over, and their turn is not lost.
            let Err(mut unwanted) = next.send(Turn(Some(inner.clone()))) else {
                return;
            };
            unwanted.0 = None;
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let places = &mut self.inner.lock().places;
        let left = places
            .get(&self.person)
            .map_or(0, |of_one| of_one.saturating_sub(1));
        if left == 0 {
            places.remove(&self.person);
        } else {
            places.insert(self.person, left);
        }
    }
}

impl Signing {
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

    /// For somebody who is signed in.
    pub fn place(&self, person: PersonId) -> Result<Place, Many> {
        let mut line = self.0.lock();
        if line.places.values().sum::<usize>() >= PLACES {
            return Err(Many);
        }
        let of_one = line.places.entry(person).or_default();
        if *of_one >= OF_ONE {
            return Err(Many);
        }
        *of_one += 1;
        drop(line);
        let inner = self.0.clone();
        Ok(Place { inner, person })
    }

    /// For anybody else, once it was counted that they ask.
    pub async fn for_a_stranger<T: Send + 'static>(
        &self,
        sign: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, NotSigned> {
        let turn = self.0.turn(false).await.ok_or(NotSigned::Many)?;
        work(turn, sign).await
    }
}

impl Place {
    pub async fn sign<T: Send + 'static>(
        self,
        sign: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, NotSigned> {
        let turn = self.inner.turn(true).await.ok_or(NotSigned::Many)?;
        work((turn, self), sign).await
    }
}

/// It goes on also when whoever asked has left, and only then is it the next one's turn.
async fn work<T: Send + 'static>(
    held: impl Send + 'static,
    sign: impl FnOnce() -> T + Send + 'static,
) -> Result<T, NotSigned> {
    let done = spawn_blocking(move || {
        let done = sign();
        drop(held);
        done
    });
    done.await.map_err(NotSigned::Broken)
}

#[cfg(test)]
mod tests {
    use tokio::task::{JoinHandle, yield_now};

    use super::*;

    type Order = Arc<Mutex<Vec<String>>>;

    /// Signs its name when its turn has come.
    async fn waits(signing: &Signing, order: &Order, name: String, known: bool) -> JoinHandle<()> {
        let (signing, order) = (signing.clone(), order.clone());
        let waiting = tokio::spawn(async move {
            let sign = move || order.lock().unwrap().push(name);
            let signed = if known {
                signing.place(PersonId::new()).unwrap().sign(sign).await
            } else {
                signing.for_a_stranger(sign).await
            };
            signed.unwrap();
        });
        yield_now().await;
        waiting
    }

    /// Refusal: no stranger takes the turn of somebody who is signed in, however many came before.
    #[tokio::test]
    async fn whoever_is_signed_in_goes_before_all_strangers() {
        let (signing, order) = (Signing::with(1), Order::default());
        let first = signing.0.turn(false).await.unwrap();
        let mut all = Vec::new();
        for n in 0..50 {
            all.push(waits(&signing, &order, format!("stranger {n}"), false).await);
        }
        for n in 0..3 {
            all.push(waits(&signing, &order, format!("known {n}"), true).await);
        }
        assert!(order.lock().unwrap().is_empty(), "one at a time");
        drop(first);
        for one in all {
            one.await.unwrap();
        }
        let order = order.lock().unwrap();
        assert_eq!(order[..4], ["known 0", "known 1", "known 2", "stranger 0"]);
        assert_eq!(order.len(), 53);
        let line = signing.0.lock();
        assert!(line.working == 0 && line.places.is_empty());
    }

    /// Refusal: a line that is full of strangers ends for them, and not for whoever is signed in.
    #[tokio::test(start_paused = true)]
    async fn each_line_has_an_end_of_its_own() {
        let (signing, order) = (Signing::with(1), Order::default());
        let first = signing.0.turn(false).await.unwrap();
        let mut strangers = Vec::new();
        for n in 0..STRANGERS {
            strangers.push(waits(&signing, &order, n.to_string(), false).await);
        }
        let one_more = signing.for_a_stranger(|| ()).await;
        assert!(matches!(one_more, Err(NotSigned::Many)));
        // One who left makes room.
        strangers.pop().unwrap().abort();
        yield_now().await;
        strangers.push(waits(&signing, &order, "late".to_owned(), false).await);

        let mut places: Vec<_> = (0..PLACES)
            .map(|_| signing.place(PersonId::new()).unwrap())
            .collect();
        assert_eq!(signing.place(PersonId::new()).err(), Some(Many));
        places.pop();
        let known = waits(&signing, &order, "known".to_owned(), true).await;
        drop((first, places));
        known.await.unwrap();
        assert_eq!(order.lock().unwrap()[0], "known");
        for one in strangers {
            one.await.unwrap();
        }
        // Nobody waits for ever.
        let _held = signing.0.turn(true).await.unwrap();
        let late = signing.place(PersonId::new()).unwrap().sign(|| ()).await;
        assert!(matches!(late, Err(NotSigned::Many)));
        assert!(signing.0.lock().places.is_empty());
    }

    /// Refusal: a signature keeps nobody waiting who has something else on the same web thread. There is one here, and
    /// this one is not done before something else was.
    #[tokio::test]
    async fn the_web_thread_goes_on_while_something_is_signed() {
        let signing = Signing::with(1);
        let (tell, told) = std::sync::mpsc::channel();
        let signed = signing.place(PersonId::new()).unwrap();
        let signed = signed.sign(move || told.recv_timeout(Duration::from_secs(20)));
        let (signed, ()) = tokio::join!(signed, async { tell.send(()).unwrap() });
        assert_eq!(signed.unwrap(), Ok(()));
    }

    /// Refusal: one who is signed in and never stops asking leaves the places of all others.
    #[tokio::test]
    async fn one_person_does_not_have_every_place() {
        let (signing, me) = (Signing::with(1), PersonId::new());
        let mut own: Vec<_> = (0..OF_ONE).map(|_| signing.place(me).unwrap()).collect();
        assert_eq!(signing.place(me).err(), Some(Many));
        assert!(signing.place(PersonId::new()).is_ok());
        own.pop();
        assert!(signing.place(me).is_ok());
    }

    #[tokio::test]
    async fn work_that_breaks_and_whoever_left_cost_nobody_their_turn() {
        let (signing, order) = (Signing::with(1), Order::default());
        let broken = signing
            .place(PersonId::new())
            .unwrap()
            .sign(|| panic!("on purpose"));
        let broken: Result<(), _> = broken.await;
        assert!(matches!(broken, Err(NotSigned::Broken(_))));
        let first = signing.0.turn(true).await.unwrap();
        let gone = waits(&signing, &order, "gone".to_owned(), true).await;
        let stays = waits(&signing, &order, "stays".to_owned(), false).await;
        gone.abort();
        assert!(gone.await.is_err());
        drop(first);
        stays.await.unwrap();
        assert_eq!(*order.lock().unwrap(), ["stays"]);
        let line = signing.0.lock();
        assert!(line.working == 0 && line.places.is_empty());
    }
}
