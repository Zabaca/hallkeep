//! How many connections the installation's mail server takes at once, found out beside the letters.
//!
//! A server that has enough turns the next connection away, and that letter comes many seconds late. A letter
//! for nobody makes no connection. So whoever has three codes sent to themselves, and asks for one for somebody
//! else in the same second, would see by a late one of their own that the fourth was written to somebody
//! (refusal R13). Two things keep that from telling:
//!
//! - While a moment needs more connections than the server was ever seen to take at once, it is a trial: a letter
//!   for nobody makes a connection too, and all are kept for equally long. The server then meets the same number,
//!   whoever is known. After it no letter for nobody makes one, so nobody can have thousands made by asking.
//! - When one is turned away, no more letters go at once than were held. More are tried later, which is a trial.
//!
//! It is of this copy alone. One that starts anew begins with what whoever runs it has set.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// One for codes and recovery links, and one for all other letters.
const FEWEST: usize = 2;
/// How long after fewer were held more are tried, at first. Each trial that fails doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

pub struct AtOnce {
    /// What whoever runs the installation has set, and never more.
    set: usize,
    now: Mutex<Now>,
}

struct Now {
    /// How many letters may be on their way.
    may: usize,
    /// The most that the server was seen to take, since it last turned one away.
    shown: usize,
    /// Connections that it took and that are open.
    held: usize,
    /// The most of those in this moment and in the two before it.
    lately: [usize; 3],
    /// Whether it turned one away in this moment, and in the one before.
    turned_away: [bool; 2],
    /// Letters on their way that do not go by the clock.
    others: usize,
    /// When more are tried, and how long after the next failure.
    more_at: Option<Instant>,
    wait: Duration,
}

/// A connection that the mail server took, until it is closed.
pub struct Held(Arc<AtOnce>);

/// A letter on its way that does not go by the clock.
pub struct Other(Arc<AtOnce>);

impl AtOnce {
    pub fn new(set: usize) -> Self {
        Self {
            set,
            now: Mutex::new(Now {
                may: set,
                shown: 0,
                held: 0,
                lately: [0; 3],
                turned_away: [false; 2],
                others: 0,
                more_at: None,
                wait: FIRST_WAIT,
            }),
        }
    }

    pub fn may(&self) -> usize {
        self.now().may
    }

    /// Whether so many letters by the clock are a trial, with the others that are on their way.
    pub fn is_trial(&self, by_clock: usize) -> bool {
        let now = self.now();
        by_clock.saturating_add(now.others) > now.shown
    }

    pub fn another(self: &Arc<Self>) -> Other {
        self.now().others += 1;
        Other(self.clone())
    }

    pub fn took(self: &Arc<Self>) -> Held {
        let mut now = self.now();
        now.held += 1;
        let held = now.held;
        now.shown = now.shown.max(held);
        now.lately[0] = now.lately[0].max(held);
        Held(self.clone())
    }

    pub fn turned_away(&self) {
        self.now().turned_away[0] = true;
    }

    /// Looks what came of the letters, once each second. What was turned away is judged a moment later, when it
    /// is known how many of the others were taken.
    pub fn look(&self, at: Instant) {
        let mut now = self.now();
        let before = now.may;
        now.look(at, self.set);
        let at_once = now.may;
        drop(now);
        if at_once < before {
            tracing::warn!(
                at_once,
                before,
                "The mail server turned a letter of Hallkeep's away while it took others, so fewer go at once from here on. It may take only so many connections. If it goes on, set HALLKEEP_LETTERS_AT_ONCE to what it allows, divided by the number of copies."
            );
        } else if at_once > before {
            tracing::info!(
                at_once,
                before,
                "More letters may go at once again, as far as the mail server takes them."
            );
        }
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Now {
    fn look(&mut self, at: Instant, set: usize) {
        let most = self.lately.into_iter().max().unwrap_or_default();
        let [just_now, before] = self.turned_away;
        self.turned_away = [false, just_now];
        let [this, last, _] = self.lately;
        self.lately = [self.held, this, last];
        // One that takes none at all has another reason.
        if before && most > 0 {
            self.shown = self.shown.min(most);
            let may = most.clamp(FEWEST, self.may);
            self.more_at = Some(at + self.wait);
            if may < self.may {
                self.may = may;
                self.wait = (2 * self.wait).min(LONGEST_WAIT);
            }
        } else if let Some(more_at) = self.more_at
            && at >= more_at
            && !just_now
            && self.shown >= self.may
        {
            // By half, and only when so many were needed.
            self.may = (self.may + self.may / 2).min(set);
            self.more_at = (self.may < set).then(|| at + self.wait);
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.now().held -= 1;
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        self.0.now().others -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server that takes so many, and a copy that sends so many in each second for so long. Gives how many
    /// were turned away.
    fn seconds(
        all: &Arc<AtOnce>,
        takes: usize,
        wants: usize,
        at: &mut Instant,
        many: u32,
    ) -> usize {
        let mut away = 0;
        for _ in 0..many {
            let sent = wants.min(all.may());
            let held: Vec<_> = (0..sent.min(takes)).map(|_| all.took()).collect();
            if sent > takes {
                away += sent - takes;
                all.turned_away();
            }
            drop(held);
            *at += Duration::from_secs(1);
            all.look(*at);
        }
        away
    }

    #[tokio::test]
    async fn no_more_go_than_the_server_was_seen_to_take() {
        let all = Arc::new(AtOnce::new(50));
        let mut at = Instant::now();
        assert!(all.is_trial(1), "nothing is known of it yet");
        assert_eq!(seconds(&all, 3, 4, &mut at, 1), 1);
        assert_eq!(all.may(), 50, "the others may still be on their way");
        seconds(&all, 3, 0, &mut at, 1);
        assert_eq!(all.may(), 3);
        // As long as no more go than were taken, no letter for nobody makes a connection.
        assert!(!all.is_trial(3) && all.is_trial(4));
        let other = all.another();
        assert!(all.is_trial(3));
        drop(other);
        assert_eq!(seconds(&all, 3, 50, &mut at, 30), 0);
    }

    #[tokio::test]
    async fn more_are_tried_ever_more_rarely_and_only_when_they_are_needed() {
        let mut at = Instant::now();
        let all = Arc::new(AtOnce::new(50));
        seconds(&all, 3, 4, &mut at, 2);
        assert_eq!(seconds(&all, 3, 2, &mut at, 7200), 0);
        assert_eq!(all.may(), 4, "one trial waits until it is needed");
        // In a flood that lasts a day, each time at most two seconds long.
        let away = seconds(&all, 3, 50, &mut at, 86_400);
        assert!((5..=24).contains(&away), "{away}");
        assert!(all.may() <= 4);
    }

    #[tokio::test]
    async fn it_is_back_at_what_was_set_when_the_server_takes_that() {
        let mut at = Instant::now();
        let all = Arc::new(AtOnce::new(50));
        // It was just stopping.
        seconds(&all, 1, 2, &mut at, 2);
        assert_eq!(all.may(), 2);
        assert_eq!(seconds(&all, 1000, 50, &mut at, 30 * 60), 0);
        assert_eq!(all.may(), 50);
        assert!(!all.is_trial(50));
    }

    #[tokio::test]
    async fn a_server_that_takes_nothing_says_nothing_of_how_many() {
        let mut at = Instant::now();
        let all = Arc::new(AtOnce::new(50));
        seconds(&all, 0, 50, &mut at, 10);
        assert_eq!(all.may(), 50);
    }
}
