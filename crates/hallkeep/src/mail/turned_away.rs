//! Whoever runs Hallkeep is told when the mail server has enough connections, and nothing else comes of it.
//!
//! How many letters go at once never follows from what the server answers. Only a letter to somebody meets it, so
//! a number that did would change because of who is known, and one's own letters would show it to others (refusal
//! R13; ticket 10b says how that was tried).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use super::{FEWEST_LETTERS_AT_ONCE, NotSent};

/// How long after the first was turned away it is known how many of the others were taken.
const SETTLED: Duration = Duration::from_secs(2);
/// How often it is said.
const SAID_EVERY: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub struct TurnedAway {
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// Letters that the server is ready for or has been given, and the most of them at once.
    open: usize,
    most: usize,
    /// When the first was turned away that nothing was said of, and whether the server said why.
    first: Option<(Instant, bool)>,
    said: Option<Instant>,
}

/// A letter that the server took on, until its connection is closed.
pub struct Open(Arc<TurnedAway>);

impl Drop for Open {
    fn drop(&mut self) {
        self.0.now().open -= 1;
    }
}

impl TurnedAway {
    pub fn took_on(self: &Arc<Self>) -> Open {
        let mut now = self.now();
        now.open += 1;
        now.most = now.most.max(now.open);
        Open(self.clone())
    }

    pub fn note(&self, why: NotSent, at: Instant) {
        let mut now = self.now();
        let was_said = now
            .said
            .is_some_and(|said| at.duration_since(said) < SAID_EVERY);
        if !why.may_be_too_many() || was_said {
            return;
        }
        let is_sure = matches!(why, NotSent::TooMany(_));
        let first = now.first.get_or_insert((at, is_sure));
        first.1 |= is_sure;
    }

    /// `set` is how many letters may go at once.
    pub fn say(&self, set: usize, at: Instant) {
        let Some((took, is_sure)) = self.to_be_said(at) else {
            return;
        };
        let advice = advice(set, took, is_sure);
        tracing::warn!(
            set,
            "{advice} Until then, how long letters take can tell a stranger whether an address is known here."
        );
    }

    /// The most that it took on at once, when there is something to say, and whether the server said why.
    fn to_be_said(&self, at: Instant) -> Option<(usize, bool)> {
        let mut now = self.now();
        let (first, is_sure) = now.first?;
        if at.duration_since(first) < SETTLED {
            return None;
        }
        now.first = None;
        // Without a word of why, one that takes none at all has another reason.
        if !is_sure && now.most == 0 {
            return None;
        }
        now.said = Some(at);
        let open = now.open;
        Some((std::mem::replace(&mut now.most, open), is_sure))
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A number is named only when the server said that this is why. One that is about to stop answers 421 too, and
/// then few were taken because few were sent.
fn advice(set: usize, took: usize, is_sure: bool) -> String {
    let cannot_be_fewer = set <= FEWEST_LETTERS_AT_ONCE;
    if !is_sure {
        let then = if cannot_be_fewer {
            "If it had, have it allow more from Hallkeep: fewer cannot be set."
        } else {
            "Set HALLKEEP_LETTERS_AT_ONCE to what your mail server allows, divided by the number of copies."
        };
        return format!(
            "The mail server turned letters away with 421. It may have had enough connections, or it was about to stop. {then}"
        );
    }
    let why = "The mail server turned letters away because it had enough connections.";
    if cannot_be_fewer {
        return format!("{why} Have it allow more from Hallkeep: fewer cannot be set.");
    }
    let good = took.clamp(FEWEST_LETTERS_AT_ONCE, set - 1);
    format!(
        "{why} It took {took}. Set HALLKEEP_LETTERS_AT_ONCE to {good}, or to what your mail server allows, divided by the number of copies."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_said_once_an_hour_with_how_many_were_taken() {
        let away = Arc::new(TurnedAway::default());
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(away.to_be_said(at(0)), None);
        away.note(NotSent::TooMany(421), at(0));
        let open = [(); 3].map(|()| away.took_on());
        assert_eq!(
            away.to_be_said(at(1)),
            None,
            "others are still on their way"
        );
        drop(open);
        assert_eq!(away.to_be_said(at(2)), Some((3, true)));
        for seconds in 3..3600 {
            away.note(NotSent::TooMany(432), at(seconds));
            assert_eq!(away.to_be_said(at(seconds)), None, "{seconds}");
        }
        let _one = away.took_on();
        away.note(NotSent::TooMany(432), at(3602));
        assert_eq!(away.to_be_said(at(3604)), Some((1, true)));
    }

    #[test]
    fn a_server_that_gives_no_reason_and_takes_none_has_another() {
        let away = Arc::new(TurnedAway::default());
        let start = Instant::now();
        let later = start + SETTLED;
        away.note(NotSent::TurnedAway(554), start);
        assert_eq!(away.to_be_said(later), None);
        away.note(NotSent::TurnedAway(421), start);
        assert_eq!(away.to_be_said(later), None);
        drop(away.took_on());
        away.note(NotSent::TurnedAway(421), start);
        assert_eq!(away.to_be_said(later), Some((1, false)));
    }

    #[test]
    fn a_number_is_named_only_when_the_server_said_why() {
        assert!(advice(10, 3, true).contains("HALLKEEP_LETTERS_AT_ONCE to 3, or"));
        assert!(advice(10, 0, true).contains("HALLKEEP_LETTERS_AT_ONCE to 2, or"));
        let unsure = advice(10, 1, false);
        assert!(unsure.contains("may have") && unsure.contains("to what your mail server allows"));
        assert!(
            !unsure
                .replace("421", "")
                .contains(|letter: char| letter.is_ascii_digit())
        );
        for is_sure in [true, false] {
            assert!(
                !advice(2, 1, is_sure).contains("Set "),
                "nobody can set fewer"
            );
        }
    }
}
