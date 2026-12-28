//! How much work may go into one file. Whoever may read an organization may plan any file, so without
//! an end to it one such file would take the time of everyone who signs in.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// So many things are looked at for one file at most: everyone whom each app is open to counts once
/// for each way in which it is.
const MOST_STEPS: usize = 40_000_000;
/// So many bytes are kept for one file at once, beside the file and the organization themselves.
/// Everything that can grow by more than those two is counted.
const MOST_KEPT: usize = 128 * 1024 * 1024;
/// After so many the clock is looked at.
const LOOKS_AFTER: usize = 1024;

/// What is left of the work that may go into something. It counts, and says when that is enough.
#[derive(Debug)]
pub struct Effort {
    spent: usize,
    most: usize,
    kept: usize,
    /// The most that was kept at any moment.
    kept_once: usize,
    most_kept: usize,
    looks_at: usize,
    until: Option<Instant>,
    given_up: Arc<AtomicBool>,
    is_over: bool,
}

/// Whoever waits for the work holds this. When they go away, it stops.
#[derive(Debug)]
pub struct Waits(Arc<AtomicBool>);

impl Drop for Waits {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Effort {
    /// For work that nobody else waits for, such as on one's own machine.
    pub fn unlimited() -> Self {
        Self {
            spent: 0,
            most: usize::MAX,
            kept: 0,
            kept_once: 0,
            most_kept: usize::MAX,
            looks_at: usize::MAX,
            until: None,
            given_up: Arc::default(),
            is_over: false,
        }
    }

    /// So much time from now on, for as long as someone waits.
    pub fn within(longest: Duration) -> (Self, Waits) {
        let effort = Self {
            most: MOST_STEPS,
            most_kept: MOST_KEPT,
            looks_at: 0,
            until: Instant::now().checked_add(longest),
            ..Self::unlimited()
        };
        let waits = Waits(effort.given_up.clone());
        (effort, waits)
    }

    /// Spends so many steps, and says whether to go on.
    pub fn spend(&mut self, steps: usize) -> bool {
        self.spent = self.spent.saturating_add(steps);
        if self.spent >= self.looks_at && !self.is_over {
            self.looks_at = self.spent.saturating_add(LOOKS_AFTER);
            self.is_over = self.spent > self.most
                || self.until.is_some_and(|until| Instant::now() >= until)
                || self.given_up.load(Ordering::Relaxed);
        }
        !self.is_over
    }

    /// Says that so many bytes more are kept from now on, and whether to go on.
    pub fn keep(&mut self, bytes: usize) -> bool {
        self.kept = self.kept.saturating_add(bytes);
        self.kept_once = self.kept_once.max(self.kept);
        self.is_over |= self.kept > self.most_kept;
        !self.is_over
    }

    /// How many bytes are kept now, for [`Effort::keep_only`].
    pub fn kept(&self) -> usize {
        self.kept
    }

    /// Says that what was kept since is not any more.
    pub fn keep_only(&mut self, bytes: usize) {
        self.kept = self.kept.min(bytes);
    }

    /// The most bytes that were kept at any moment.
    pub fn kept_once(&self) -> usize {
        self.kept_once
    }

    /// Whether only its time was over, so that the same work can be done at another moment.
    pub fn ran_out_of_time(&self) -> bool {
        self.is_over && self.spent <= self.most && self.kept_once <= self.most_kept
    }

    /// Whether it was stopped. What came of it until then is worth nothing.
    pub fn is_over(&self) -> bool {
        self.is_over
    }

    pub fn spent(&self) -> usize {
        self.spent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_ends_at_its_time_or_its_steps_or_when_nobody_waits() {
        let long = Duration::from_secs(3600);
        let (mut effort, waits) = Effort::within(long);
        assert!(effort.spend(1) && effort.spend(LOOKS_AFTER));
        drop(waits);
        assert!(!effort.spend(LOOKS_AFTER) && effort.is_over());
        assert!(!effort.spend(0), "it does not begin again");

        let (mut effort, _waits) = Effort::within(long);
        assert!(effort.spend(MOST_STEPS));
        assert!(!effort.ran_out_of_time());
        assert!(!effort.spend(LOOKS_AFTER));
        assert!(!effort.ran_out_of_time(), "it is too much at any time");

        let (mut effort, _waits) = Effort::within(Duration::ZERO);
        assert!(!effort.spend(1) && effort.ran_out_of_time());

        // What was let go of makes room.
        let (mut effort, _waits) = Effort::within(long);
        assert!(effort.keep(1) && effort.keep(MOST_KEPT - 1));
        effort.keep_only(1);
        assert!(effort.keep(MOST_KEPT - 1) && effort.kept_once() == MOST_KEPT);
        assert!(!effort.keep(1) && effort.is_over() && !effort.ran_out_of_time());
        effort.keep_only(0);
        assert!(
            !effort.keep(1) && !effort.spend(1),
            "it does not begin again"
        );

        let mut effort = Effort::unlimited();
        assert!(effort.keep(2 * MOST_KEPT));
        assert!(effort.spend(MOST_STEPS) && effort.spend(MOST_STEPS) && !effort.is_over());
        assert_eq!(effort.spent(), 2 * MOST_STEPS);
    }
}
