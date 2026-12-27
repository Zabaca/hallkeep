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
//! In a trial a letter comes a moment later than without one, so whether there is one must not hang on who is
//! known either. Only connections of trials count for it, each until the time that was set beforehand. How long a
//! letter to somebody really takes does not count, nor do letters that do not go by the clock.
//!
//! It is of this copy alone. One that starts anew begins with what whoever runs it has set.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// One for codes and recovery links, and one for all other letters.
const FEWEST: usize = 2;
/// How long after fewer were held more are tried. Each time that this fails doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(30);
const LONGEST_WAIT: Duration = Duration::from_secs(24 * 60 * 60);
/// After so many trials in a row that showed nothing there are none for a while. Otherwise anybody could have
/// connections and logins made without end at a server that takes no letter.
const IN_VAIN: u32 = 3;
const FIRST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);

pub struct AtOnce {
    /// What whoever runs the installation has set, and never more.
    set: usize,
    now: Mutex<Now>,
}

struct Now {
    /// How many letters may be on their way.
    may: usize,
    /// The most that the server was seen to take in a trial, since it last turned one away.
    shown: usize,
    /// The trials that are not judged yet.
    trials: Vec<Moment>,
    /// How many in a row showed nothing, and until when there are no more.
    in_vain: u32,
    paused_until: Option<Instant>,
    pause: Duration,
    /// Connections that it took and that are open.
    held: usize,
    /// The most of those in this moment and in the two before it.
    lately: [usize; 3],
    /// Whether it turned one away in this moment that was of no trial, and in the one before.
    turned_away: [bool; 2],
    /// When more are tried, and how long after the next time that this failed.
    more_at: Option<Instant>,
    wait: Duration,
    /// Whether more were tried since fewer were held.
    has_climbed: bool,
}

/// The connections of one moment that is a trial.
struct Moment {
    /// Until when they are kept, which no other moment has.
    until: Instant,
    begun: usize,
    taken: usize,
    refused: usize,
    /// How many of trials the server had at once, with those of the moment before.
    most: usize,
}

/// A connection that the mail server took, until it is closed.
pub struct Held(Arc<AtOnce>);

impl AtOnce {
    pub fn new(set: usize) -> Self {
        Self {
            set,
            now: Mutex::new(Now {
                may: set,
                shown: 0,
                trials: Vec::new(),
                in_vain: 0,
                paused_until: None,
                pause: FIRST_PAUSE,
                held: 0,
                lately: [0; 3],
                turned_away: [false; 2],
                more_at: None,
                wait: FIRST_WAIT,
                has_climbed: false,
            }),
        }
    }

    pub fn may(&self) -> usize {
        self.now().may
    }

    /// Whether it is to be tried if the server takes so many.
    pub fn is_trial(&self, letters: usize, at: Instant) -> bool {
        let now = self.now();
        letters > now.shown && !now.is_paused(at)
    }

    /// A connection of a trial is about to be made, that is kept until then.
    pub fn tries(&self, until: Instant) {
        self.now().change(until, |moment| moment.begun += 1);
    }

    /// The server took it, with whoever the letter is from. `trial` is until when it is kept.
    pub fn took(self: &Arc<Self>, trial: Option<Instant>, at: Instant) -> Held {
        let mut now = self.now();
        if let Some(until) = trial {
            now.change(until, |moment| moment.taken += 1);
            let most = now.count_most(until, at);
            now.shown = now.shown.max(most);
        }
        now.held += 1;
        now.lately[0] = now.lately[0].max(now.held);
        Held(self.clone())
    }

    /// The server did not take it. In a trial it does not matter what it said: some only hang up.
    pub fn refused(&self, trial: Option<Instant>, is_too_many: bool, at: Instant) {
        let mut now = self.now();
        if let Some(until) = trial {
            now.change(until, |moment| moment.refused += 1);
            now.count_most(until, at);
        } else if is_too_many {
            now.turned_away[0] = true;
        }
    }

    /// Looks what came of the letters, once each second. What was turned away is judged a moment later, when it
    /// is known how many of the others were taken. `most` is how many new letters can have under way as it is now.
    pub fn look(&self, at: Instant, most: usize) {
        let mut now = self.now();
        let before = now.may;
        now.look(at, most, self.set);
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
    fn is_paused(&self, at: Instant) -> bool {
        self.paused_until.is_some_and(|until| at < until)
    }

    fn change(&mut self, until: Instant, change: impl FnOnce(&mut Moment)) {
        if let Some(moment) = self.trials.iter_mut().find(|one| one.until == until) {
            return change(moment);
        }
        let mut moment = Moment {
            until,
            begun: 0,
            taken: 0,
            refused: 0,
            most: 0,
        };
        change(&mut moment);
        self.trials.push(moment);
    }

    /// Those of trials that the server has now, by when they are given back and not by when they are.
    fn count_most(&mut self, until: Instant, at: Instant) -> usize {
        let open = self.trials.iter().filter(|one| one.until > at);
        let open = open.map(|one| one.taken).sum();
        self.change(until, |moment| moment.most = moment.most.max(open));
        open
    }

    fn look(&mut self, at: Instant, most: usize, set: usize) {
        for moment in self
            .trials
            .extract_if(.., |one| one.until <= at)
            .collect::<Vec<_>>()
        {
            self.judge(&moment, at);
        }
        let taken = self.lately.into_iter().max().unwrap_or_default();
        let [just_now, before] = self.turned_away;
        self.turned_away = [false, just_now];
        let [this, last, _] = self.lately;
        self.lately = [self.held, this, last];
        // One that takes none at all has another reason.
        if before && taken > 0 {
            self.lower_to(taken, at);
        }
        // By half, and only when all that can go were needed, or when no trial shows that.
        let is_needed = self.shown >= most || self.is_paused(at);
        if is_needed && !just_now && self.more_at.is_some_and(|more_at| at >= more_at) {
            self.may = (self.may + self.may / 2).min(set);
            self.more_at = (self.may < set).then(|| at + self.wait);
            self.has_climbed = true;
        }
    }

    fn judge(&mut self, moment: &Moment, at: Instant) {
        let is_lower = moment.refused > 0 && moment.most > 0 && self.lower_to(moment.most, at);
        if is_lower || moment.taken == moment.begun {
            self.in_vain = 0;
            self.pause = FIRST_PAUSE;
            return;
        }
        self.in_vain += 1;
        if self.in_vain >= IN_VAIN {
            self.paused_until = Some(at + self.pause);
            self.pause = (2 * self.pause).min(LONGEST_PAUSE);
        }
    }

    /// Whether so many are fewer than before.
    fn lower_to(&mut self, taken: usize, at: Instant) -> bool {
        self.shown = self.shown.min(taken);
        let may = taken.clamp(FEWEST, self.may);
        let is_lower = may < self.may;
        if is_lower && self.has_climbed {
            self.wait = (2 * self.wait).min(LONGEST_WAIT);
            self.has_climbed = false;
        }
        self.may = may;
        self.more_at = Some(at + self.wait);
        is_lower
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.now().held -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::Places;

    /// A copy that sends letters by the clock to a server that takes so many.
    struct Copy {
        all: Arc<AtOnce>,
        takes: usize,
        at: Instant,
        beat: u64,
        /// Of the moment before: how many letters, and the connections if they are kept.
        before: usize,
        kept: Vec<Held>,
        /// Connections made for letters of which none is to somebody.
        made: usize,
    }

    impl Copy {
        fn with(takes: usize) -> Self {
            Self {
                all: Arc::new(AtOnce::new(50)),
                takes,
                at: Instant::now(),
                beat: 0,
                before: 0,
                kept: Vec::new(),
                made: 0,
            }
        }

        fn may(&self) -> usize {
            self.all.may()
        }

        /// So many seconds in each of which as many letters for nobody wait. Gives how many were turned away.
        fn seconds(&mut self, many: u32, wants: usize) -> usize {
            let mut away = 0;
            for _ in 0..many {
                let most = Places::of(self.may()).of_new_ones();
                self.all.look(self.at, most);
                let (new, _) = Places::of(self.may()).at(self.beat);
                let sent = wants.min(new);
                let mut kept = Vec::new();
                if self.all.is_trial(sent + self.before, self.at) {
                    let until = self.at + Duration::from_millis(1800);
                    let begins = self.at + Duration::from_millis(300);
                    self.made += sent;
                    for _ in 0..sent {
                        self.all.tries(until);
                        if self.kept.len() + kept.len() < self.takes {
                            kept.push(self.all.took(Some(until), begins));
                        } else {
                            self.all.refused(Some(until), true, begins);
                            away += 1;
                        }
                    }
                }
                self.before = sent;
                self.kept = kept;
                self.beat += 1;
                self.at += Duration::from_secs(1);
            }
            away
        }

        fn is_trial(&self, letters: usize) -> bool {
            self.all.is_trial(letters, self.at)
        }
    }

    #[tokio::test]
    async fn no_more_go_than_the_server_was_seen_to_take() {
        let mut copy = Copy::with(3);
        assert!(copy.is_trial(1), "nothing is known of it yet");
        // One, and then all of the next moment, while the three are kept.
        assert_eq!(copy.seconds(2, 4), 1 + 4);
        assert_eq!(copy.may(), 50, "the others may still be on their way");
        copy.seconds(1, 0);
        assert_eq!(copy.may(), 3);
        // As long as no more go than were taken, no letter for nobody makes a connection.
        assert!(!copy.is_trial(3) && copy.is_trial(4));
        copy.seconds(2, 0);
        copy.made = 0;
        assert_eq!(copy.seconds(20, 50), 0);
        assert_eq!(copy.made, 0);
    }

    /// Refusal R13: outside of a trial only one to somebody has a connection, and how long they take is to be
    /// seen in none.
    #[tokio::test]
    async fn what_makes_a_trial_hangs_on_trials_alone() {
        let mut copy = Copy::with(50);
        copy.seconds(3, 1);
        let letters: Vec<_> = (0..5).map(|_| copy.all.took(None, copy.at)).collect();
        assert!(!copy.is_trial(1) && !copy.is_trial(2) && copy.is_trial(3));
        // One of a trial that goes on after its time counts no more.
        let until = copy.at + Duration::from_millis(1800);
        copy.all.tries(until);
        let slow = copy.all.took(Some(until), copy.at);
        copy.at += Duration::from_secs(2);
        copy.all.tries(until + Duration::from_secs(2));
        let next = copy.all.took(Some(until + Duration::from_secs(2)), copy.at);
        assert!(!copy.is_trial(2) && copy.is_trial(3));
        drop((letters, slow, next));
    }

    #[tokio::test]
    async fn more_are_tried_ever_more_rarely_and_only_when_they_are_needed() {
        let mut copy = Copy::with(3);
        copy.seconds(3, 4);
        assert_eq!(copy.seconds(7200, 1), 0);
        assert_eq!(copy.may(), 9, "the trial waits until so many are needed");
        // A flood that lasts a day.
        let away = copy.seconds(86_400, 50);
        assert!((5..=60).contains(&away), "{away}");
        // And another one.
        let later = copy.seconds(86_400, 50);
        assert!(later <= 6, "{later}");
        assert!(copy.made < 300, "{}", copy.made);
    }

    #[tokio::test]
    async fn it_is_back_at_what_was_set_when_the_server_takes_that() {
        // It was just stopping.
        let mut copy = Copy::with(1);
        copy.seconds(4, 2);
        assert_eq!(copy.may(), 2);
        copy.takes = 1000;
        assert_eq!(copy.seconds(7 * 60, 50), 0);
        assert_eq!(copy.may(), 50);
        assert!(!copy.is_trial(36));
    }

    /// It says nothing of how many, and hears little of letters for nobody.
    #[tokio::test]
    async fn a_server_that_takes_nothing_is_asked_ever_more_rarely() {
        let mut copy = Copy::with(0);
        copy.seconds(60 * 60, 50);
        assert_eq!(copy.may(), 50);
        assert!((60..=200).contains(&copy.made), "{}", copy.made);
        let made = copy.made;
        copy.seconds(24 * 60 * 60, 50);
        // Two moments each time, since the first is judged when the second has begun.
        assert!(copy.made - made <= 24 * 2 * 18, "{}", copy.made - made);
        // It takes letters again.
        copy.takes = 1000;
        copy.seconds(60 * 60 + 10, 50);
        assert!(!copy.is_trial(36));
    }

    /// Where fewer went at once and no trial can show that the server takes more, time does.
    #[tokio::test]
    async fn the_number_climbs_also_while_nothing_is_tried() {
        let mut copy = Copy::with(3);
        copy.seconds(3, 4);
        assert_eq!(copy.may(), 3);
        copy.takes = 0;
        copy.seconds(60 * 60, 50);
        assert_eq!(copy.may(), 50);
    }
}
