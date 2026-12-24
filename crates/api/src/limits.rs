//! How much one key or session may ask of one copy of the program.
//!
//! Only callers who were let in once are kept here, so nobody can fill the memory with keys that do
//! not exist.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many requests may come at once.
const AT_ONCE: f64 = 100.0;
/// How many may come in each second after that.
const EACH_SECOND: f64 = 10.0;
/// How often it is noted that a key was used, so that not every request writes.
const NOTED_EVERY: Duration = Duration::from_secs(5 * 60);
/// After this long, a caller who asked for nothing has all of [`AT_ONCE`] again.
const FORGOTTEN_AFTER: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct Limiter(Mutex<HashMap<[u8; 32], Caller>>);

struct Caller {
    left: f64,
    at: Instant,
    noted_at: Instant,
}

impl Caller {
    /// How many are left now.
    fn refill(&mut self, now: Instant) -> f64 {
        let since = now.saturating_duration_since(self.at).as_secs_f64();
        self.left = (self.left + since * EACH_SECOND).min(AT_ONCE);
        self.at = now;
        self.left
    }
}

impl Limiter {
    fn callers(&self) -> MutexGuard<'_, HashMap<[u8; 32], Caller>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Before anything is looked up. Says after how many seconds to try again.
    pub fn take(&self, hash: &[u8; 32], now: Instant) -> Result<(), u64> {
        let mut callers = self.callers();
        let Some(caller) = callers.get_mut(hash) else {
            return Ok(());
        };
        if caller.refill(now) < 1.0 {
            return Err(1);
        }
        caller.left -= 1.0;
        Ok(())
    }

    /// Someone was let in. Says whether to note that their key was used.
    pub fn let_in(&self, hash: [u8; 32], now: Instant) -> bool {
        let mut callers = self.callers();
        if let Some(caller) = callers.get_mut(&hash) {
            let due = now.saturating_duration_since(caller.noted_at) >= NOTED_EVERY;
            if due {
                caller.noted_at = now;
            }
            return due;
        }
        callers.retain(|_, caller| now.saturating_duration_since(caller.at) < FORGOTTEN_AFTER);
        let caller = Caller {
            left: AT_ONCE - 1.0,
            at: now,
            noted_at: now,
        };
        callers.insert(hash, caller);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caller_has_so_many_requests_and_gets_more_with_time() {
        let limiter = Limiter::default();
        let (key, other, start) = ([1; 32], [2; 32], Instant::now());
        let after = |seconds| start + Duration::from_secs(seconds);
        // One that was never let in is not counted, and so not remembered.
        for _ in 0..200 {
            assert_eq!(limiter.take(&key, start), Ok(()));
        }
        assert!(limiter.callers().is_empty());

        assert!(limiter.let_in(key, start));
        for _ in 0..99 {
            assert_eq!(limiter.take(&key, start), Ok(()));
        }
        assert_eq!(limiter.take(&key, start), Err(1));
        assert_eq!(limiter.take(&other, start), Ok(()));
        for _ in 0..10 {
            assert_eq!(limiter.take(&key, after(1)), Ok(()));
        }
        assert_eq!(limiter.take(&key, after(1)), Err(1));
        for _ in 0..100 {
            assert_eq!(limiter.take(&key, after(3600)), Ok(()));
        }
        assert_eq!(limiter.take(&key, after(3600)), Err(1));
    }

    #[test]
    fn that_a_key_was_used_is_noted_now_and_then() {
        let limiter = Limiter::default();
        let (key, start) = ([1; 32], Instant::now());
        let after = |seconds| start + Duration::from_secs(seconds);
        assert!(limiter.let_in(key, start));
        assert!(!limiter.let_in(key, after(299)));
        assert!(limiter.let_in(key, after(300)));
        assert!(!limiter.let_in(key, after(301)));
        assert_eq!(limiter.take(&key, after(301)), Ok(()));
        // Whoever comes later clears away those who have gone.
        assert!(limiter.let_in([2; 32], after(302 + 600)));
        assert_eq!(limiter.callers().len(), 1);
    }
}
