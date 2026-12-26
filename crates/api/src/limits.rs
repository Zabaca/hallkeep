//! Which keys and sessions were let in a while ago. What they may ask is counted over all copies of the
//! program, by the storage.
//!
//! Only callers who were let in once are kept here, so nobody can fill the memory with keys that do
//! not exist.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use time::{Duration, OffsetDateTime};

/// How often it is noted that a key was used, so that not every request writes.
const NOTED_EVERY: Duration = Duration::minutes(5);
/// After this long, a caller who asked for nothing is not kept any more.
const FORGOTTEN_AFTER: Duration = Duration::minutes(10);

#[derive(Default)]
pub struct Callers(Mutex<HashMap<[u8; 32], Caller>>);

struct Caller {
    at: OffsetDateTime,
    noted_at: OffsetDateTime,
}

impl Callers {
    fn all(&self) -> MutexGuard<'_, HashMap<[u8; 32], Caller>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether this caller was let in here before, and can be counted before anything is looked up.
    pub fn knows(&self, hash: &[u8; 32]) -> bool {
        self.all().contains_key(hash)
    }

    /// Whoever this was is let in no more, and is not counted as a caller.
    pub fn forget(&self, hash: &[u8; 32]) {
        self.all().remove(hash);
    }

    /// Someone was let in. Says whether to note that their key was used.
    pub fn let_in(&self, hash: [u8; 32], now: OffsetDateTime) -> bool {
        let mut callers = self.all();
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
        };
        callers.insert(hash, caller);
        true
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    #[test]
    fn that_a_key_was_used_is_noted_now_and_then() {
        let (callers, start) = (Callers::default(), datetime!(2026-07-01 12:00 UTC));
        let key = [1; 32];
        let after = |seconds| start + Duration::seconds(seconds);
        assert!(!callers.knows(&key));
        assert!(callers.let_in(key, start));
        assert!(callers.knows(&key));
        assert!(!callers.let_in(key, after(299)));
        assert!(callers.let_in(key, after(300)));
        assert!(!callers.let_in(key, after(301)));
        // Whoever comes later clears away those who have gone.
        assert!(callers.let_in([2; 32], after(301 + 600)));
        assert_eq!(callers.all().len(), 1);
        callers.forget(&[2; 32]);
        assert!(!callers.knows(&[2; 32]));
    }
}
