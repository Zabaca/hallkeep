//! How much one key or session may ask, which the storage counts over all copies of the program.
//!
//! What is kept here makes that cheap: those of one caller that come at once are asked for together,
//! and a caller who has to wait is told so without asking. Only callers who were let in once are kept,
//! so nobody can fill the memory with keys that do not exist.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hallkeep_core::{Asking, Given};
use time::{Duration, OffsetDateTime};

/// How often it is noted that a key was used, so that not every request writes.
const NOTED_EVERY: Duration = Duration::minutes(5);
/// After this long, a caller who asked for nothing is not kept any more.
const FORGOTTEN_AFTER: Duration = Duration::minutes(10);

#[derive(Default)]
pub struct Limiter(Mutex<HashMap<[u8; 32], Caller>>);

struct Caller {
    at: OffsetDateTime,
    noted_at: OffsetDateTime,
    /// Nothing is let through before this.
    held_until: OffsetDateTime,
    asking: Arc<Together>,
}

/// The requests of one caller that wait to be let through. The first asks for all of them.
#[derive(Default)]
struct Together {
    waiting: AtomicU32,
    /// How many more were given than have gone through.
    left: tokio::sync::Mutex<u32>,
}

/// One of those that wait, until it is dropped: whoever asked may go away.
struct Waits<'a>(&'a AtomicU32);

impl<'a> Waits<'a> {
    fn new(waiting: &'a AtomicU32) -> Self {
        waiting.fetch_add(1, Ordering::Relaxed);
        Self(waiting)
    }
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// This caller has asked for too much.
#[derive(Debug, PartialEq, Eq)]
pub struct TooMuch;

impl Limiter {
    fn callers(&self) -> MutexGuard<'_, HashMap<[u8; 32], Caller>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether this caller was let in here before, and can be counted before anything is looked up.
    pub fn knows(&self, hash: &[u8; 32]) -> bool {
        self.callers().contains_key(hash)
    }

    /// Whoever this was is let in no more, and is not counted as a caller.
    pub fn forget(&self, hash: &[u8; 32]) {
        self.callers().remove(hash);
    }

    fn is_held(&self, hash: &[u8; 32], now: OffsetDateTime) -> bool {
        let callers = self.callers();
        callers
            .get(hash)
            .is_some_and(|caller| now < caller.held_until)
    }

    /// Someone was let in. Says whether to note that their key was used.
    pub fn let_in(&self, hash: [u8; 32], now: OffsetDateTime) -> bool {
        let mut callers = self.callers();
        if let Some(caller) = callers.get_mut(&hash) {
            caller.at = now;
            let due = now - caller.noted_at >= NOTED_EVERY;
            if due {
                caller.noted_at = now;
            }
            return due;
        }
        callers.retain(|_, caller| now - caller.at < FORGOTTEN_AFTER);
        let caller = Caller {
            at: now,
            noted_at: now,
            // Not `now`: one that came before this one may be let in after it.
            held_until: OffsetDateTime::UNIX_EPOCH,
            asking: Arc::default(),
        };
        callers.insert(hash, caller);
        true
    }

    /// Takes one request of what a caller who was let in may ask.
    pub async fn take<S: Asking>(
        &self,
        storage: &S,
        hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Result<(), TooMuch>, S::Error> {
        let asking = self.callers().get(&hash).map(|one| one.asking.clone());
        let asking = asking.unwrap_or_default();
        let waits = Waits::new(&asking.waiting);
        let mut left = asking.left.lock().await;
        if *left == 0 {
            // Another that came with this one may have been told to wait.
            if self.is_held(&hash, now) {
                return Ok(Err(TooMuch));
            }
            let most = asking.waiting.load(Ordering::Relaxed);
            match storage.take_requests(hash, most, now).await? {
                Given::Requests(given) => *left = given,
                Given::After(wait) => {
                    if let Some(caller) = self.callers().get_mut(&hash) {
                        caller.held_until = now + wait;
                    }
                    return Ok(Err(TooMuch));
                }
            }
        }
        *left = left.saturating_sub(1);
        // Before the next one goes on, which counts those that wait.
        drop(waits);
        Ok(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::Storage;
    use time::macros::datetime;

    use super::*;

    /// Gives what is left, and holds what was asked of it.
    #[derive(Default)]
    struct Counts {
        left: Mutex<u32>,
        asked: Mutex<Vec<u32>>,
    }

    impl Storage for Counts {
        type Error = std::fmt::Error;

        fn outage(_: &Self::Error) -> Option<hallkeep_core::Outage> {
            None
        }
    }

    impl Asking for Counts {
        async fn take_requests(
            &self,
            _: [u8; 32],
            most: u32,
            _: OffsetDateTime,
        ) -> Result<Given, Self::Error> {
            // The others come while the first asks.
            tokio::task::yield_now().await;
            self.asked.lock().unwrap().push(most);
            let mut left = self.left.lock().unwrap();
            let given = most.min(*left);
            *left -= given;
            Ok(match given {
                0 => Given::After(Duration::milliseconds(100)),
                given => Given::Requests(given),
            })
        }
    }

    #[tokio::test]
    async fn requests_that_come_at_once_are_asked_for_together() {
        let (limiter, start) = (
            Arc::new(Limiter::default()),
            datetime!(2026-07-01 12:00 UTC),
        );
        let (key, storage) = ([1; 32], Arc::new(Counts::default()));
        *storage.left.lock().unwrap() = 21;
        limiter.let_in(key, start);
        // Some began before the one that was let in first.
        let at = start - Duration::MILLISECOND;
        let mut all = tokio::task::JoinSet::new();
        for _ in 0..30 {
            let (limiter, storage) = (limiter.clone(), storage.clone());
            all.spawn(async move { limiter.take(&*storage, key, at).await });
        }
        let all = all.join_all().await;
        let good = all.iter().filter(|one| **one == Ok(Ok(()))).count();
        assert_eq!(good, 21);
        // The first, then all that wait, and one that is told for the rest to wait.
        assert_eq!(*storage.asked.lock().unwrap(), [1, 29, 9]);

        *storage.left.lock().unwrap() = 1;
        let (soon, later) = (Duration::milliseconds(99), Duration::milliseconds(100));
        assert!(limiter.is_held(&key, at + soon));
        let held = limiter.take(&*storage, key, at + soon).await;
        assert_eq!(held, Ok(Err(TooMuch)));
        assert!(!limiter.is_held(&key, at + later));
        assert_eq!(limiter.take(&*storage, key, at + later).await, Ok(Ok(())));
        assert_eq!(*storage.asked.lock().unwrap(), [1, 29, 9, 1]);
        assert!(!limiter.is_held(&[2; 32], start));
    }

    #[test]
    fn that_a_key_was_used_is_noted_now_and_then() {
        let (limiter, start) = (Limiter::default(), datetime!(2026-07-01 12:00 UTC));
        let key = [1; 32];
        let after = |seconds| start + Duration::seconds(seconds);
        assert!(!limiter.knows(&key));
        assert!(limiter.let_in(key, start));
        assert!(limiter.knows(&key));
        assert!(!limiter.let_in(key, after(299)));
        assert!(limiter.let_in(key, after(300)));
        assert!(!limiter.let_in(key, after(301)));
        // Whoever comes later clears away those who have gone.
        assert!(limiter.let_in([2; 32], after(301 + 600)));
        assert_eq!(limiter.callers().len(), 1);
        limiter.forget(&[2; 32]);
        assert!(!limiter.knows(&[2; 32]));
    }
}
