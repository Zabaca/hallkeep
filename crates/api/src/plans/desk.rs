//! Reading a file and working out what it does keep a processor busy, and whoever may read an
//! organization may ask for that with any file. So it is done apart from the threads that answer
//! requests, a few at a time, and never two for one caller. Nothing else waits here: signing in does not,
//! and neither does what takes something away.
//!
//! Whoever has a place here goes on to wait in the lines of the store, and nobody comes here from one of
//! those. So the two never wait for each other.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hallkeep_core::{Acting, OrganizationId, Through};
use time::OffsetDateTime;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use uuid::Uuid;

use crate::mail::Times;
use crate::problem::{Code, Problem};

/// How many files are worked on at once in one copy of the program...
const MADE_AT_ONCE: usize = 2;
/// ...and how many plans are applied, which mostly wait for the database. Those have places of their
/// own, so that nobody who may only read keeps them from someone who may change something.
const APPLIED_AT_ONCE: usize = 4;
/// ...and how many pictures are drawn anew. The reader takes one at a time.
const DRAWN_AT_ONCE: usize = 1;
/// How many pictures an organization may send in an hour. Each is read and drawn anew.
const PICTURES_AN_HOUR: usize = 30;
/// How many requests of one caller are here at once, with the one that has its turn.
const OF_ONE_CALLER: usize = 5;
/// The same for an organization, of which one has its turn as well.
const OF_ORGANIZATION: usize = 20;
/// How long one waits. The work itself has to be done within what is left of the time for an answer.
const WAITS: Duration = Duration::from_secs(5);

/// For all requests about configuration files.
pub struct Desks {
    pub making: Desk,
    pub applying: Desk,
    pub drawing: Desk,
    pictures: Times,
}

impl Desks {
    /// Counts one more picture that an organization sends, or says when it can send one again.
    pub fn one_more_picture(&self, of: OrganizationId, now: OffsetDateTime) -> Result<(), Problem> {
        let in_an_hour = (PICTURES_AN_HOUR, time::Duration::HOUR);
        let counted = self.pictures.one_more(of, now, in_an_hour);
        counted.map_err(|wait| Problem {
            retry_after: Some(wait.whole_seconds().max(1).unsigned_abs()),
            ..Problem::new(
                Code::TooManyRequests,
                format!(
                    "{PICTURES_AN_HOUR} pictures were sent within an hour. Nothing was changed."
                ),
                "Wait, then send it again.",
            )
        })
    }
}

impl Default for Desks {
    fn default() -> Self {
        Self {
            making: Desk::with(MADE_AT_ONCE),
            applying: Desk::with(APPLIED_AT_ONCE),
            drawing: Desk::with(DRAWN_AT_ONCE),
            pictures: Times::default(),
        }
    }
}

/// So many places to work at, with a line for each caller and for each organization before them.
pub struct Desk {
    places: Arc<Semaphore>,
    lines: Arc<Mutex<HashMap<Of, Line>>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Of {
    Caller(Uuid),
    Organization(Uuid),
}

struct Line {
    turn: Arc<Semaphore>,
    /// With the one that has its turn.
    there: usize,
}

/// Waits for its turn in a line.
struct Waiting {
    turn: Arc<Semaphore>,
    in_line: InLine,
}

/// A caller who has one of the few places in their own line, and may send what they want to have worked
/// on. See [`Desk::line`].
pub struct Sender(Waiting);

/// Someone in a line, until this is dropped.
struct InLine {
    of: Of,
    lines: Arc<Mutex<HashMap<Of, Line>>>,
}

/// A place at a desk. It is given back when this is dropped, so it goes along with the work.
pub struct Place {
    _place: OwnedSemaphorePermit,
    _turns: [(OwnedSemaphorePermit, InLine); 2],
}

fn locked(lines: &Mutex<HashMap<Of, Line>>) -> MutexGuard<'_, HashMap<Of, Line>> {
    lines.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for InLine {
    fn drop(&mut self) {
        let mut lines = locked(&self.lines);
        if let Some(line) = lines.get_mut(&self.of) {
            line.there -= 1;
            if line.there == 0 {
                lines.remove(&self.of);
            }
        }
    }
}

impl Desk {
    fn with(places: usize) -> Self {
        Self {
            places: Arc::new(Semaphore::new(places)),
            lines: Arc::default(),
        }
    }

    /// The end of the caller's own line. Refused when too many of theirs are in it already. What they
    /// send can be large, so it is read by those alone who are in the line.
    pub fn line(&self, by: &Acting) -> Result<Sender, Problem> {
        // As in the lines of the store, it is the key that counts and not whose it is, so that a stolen one
        // is not in the way of the same agent's new one.
        let caller = match by.through() {
            Through::Key(id) => id.as_uuid(),
            Through::Session { person, .. } => person.as_uuid(),
            Through::Machine => by.organization().as_uuid(),
        };
        let line = self.enter(Of::Caller(caller), OF_ONE_CALLER);
        line.map(Sender).ok_or_else(busy)
    }

    /// Waits for a place. Refused when too many of the same wait already, or when it takes too long.
    pub async fn place(&self, by: &Acting) -> Result<Place, Problem> {
        self.place_for(self.line(by)?, by).await
    }

    /// The same for someone who is in their line already.
    pub async fn place_for(&self, sender: Sender, by: &Acting) -> Result<Place, Problem> {
        let organization = Of::Organization(by.organization().as_uuid());
        let place = async {
            // The own line first, so that nobody's many are in the way of others.
            let caller = sender.0.turn().await?;
            let organization = self.enter(organization, OF_ORGANIZATION)?;
            let turns = [caller, organization.turn().await?];
            let place = self.places.clone().acquire_owned().await.ok()?;
            Some(Place {
                _place: place,
                _turns: turns,
            })
        };
        let place = timeout(WAITS, place).await.ok().flatten();
        place.ok_or_else(busy)
    }

    fn enter(&self, of: Of, most: usize) -> Option<Waiting> {
        let mut lines = locked(&self.lines);
        let line = lines.entry(of).or_insert_with(|| Line {
            turn: Arc::new(Semaphore::new(1)),
            there: 0,
        });
        if line.there >= most {
            return None;
        }
        line.there += 1;
        let lines = self.lines.clone();
        Some(Waiting {
            turn: line.turn.clone(),
            in_line: InLine { of, lines },
        })
    }
}

impl Waiting {
    async fn turn(self) -> Option<(OwnedSemaphorePermit, InLine)> {
        Some((self.turn.acquire_owned().await.ok()?, self.in_line))
    }
}

fn busy() -> Problem {
    Problem {
        retry_after: Some(5),
        ..Problem::new(
            Code::PlansBusy,
            "Hallkeep works on a few configuration files at a time, and on one for each caller and each organization. Nothing was done.",
            "Wait for the answer to one before you send another, and try again in a moment.",
        )
    }
}

/// Does something apart from the threads that answer requests. The place is kept until that is done,
/// also when whoever asked went away.
pub async fn apart<T: Send + 'static>(
    place: Place,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<(Place, T), Problem> {
    let done = spawn_blocking(move || {
        let done = work();
        (place, done)
    });
    done.await.map_err(Problem::failed)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use hallkeep_core::OrganizationId;
    use tokio::task::yield_now;

    use super::*;

    fn someone() -> Acting {
        Acting::operator(OrganizationId::new())
    }

    /// Whether they get a place without waiting.
    async fn at_once(desk: &Desk, by: &Acting) -> Option<Place> {
        tokio::select! {
            biased;
            place = desk.place(by) => place.ok(),
            () = async { for _ in 0..10 { yield_now().await } } => None,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_few_work_at_once_and_one_for_each_caller() {
        let desk = Desk::with(2);
        let (one, two, three) = (someone(), someone(), someone());
        let first = at_once(&desk, &one).await.unwrap();
        assert!(at_once(&desk, &one).await.is_none(), "one for each");
        let second = at_once(&desk, &two).await.unwrap();
        assert!(at_once(&desk, &three).await.is_none(), "two in all");
        // Whoever waits is told after a while.
        let told = desk.place(&three).await.err().unwrap();
        assert_eq!((told.code, told.retry_after), (Code::PlansBusy, Some(5)));
        drop(first);
        let third = at_once(&desk, &three).await.unwrap();
        drop((second, third));
        assert!(locked(&desk.lines).is_empty(), "nobody is left in a line");
        assert!(at_once(&desk, &one).await.is_some());
    }

    /// More than so many of one caller are refused at once, and do not keep the others from their turn.
    #[tokio::test(start_paused = true)]
    async fn nobodys_many_are_in_the_way_of_others() {
        let desk = Desk::with(2);
        let (many, other) = (someone(), someone());
        let mut waiting = Vec::new();
        for _ in 0..OF_ONE_CALLER {
            waiting.push(Box::pin(desk.place(&many)));
        }
        let mut places = Vec::new();
        for one in &mut waiting {
            tokio::select! {
                biased;
                place = one => places.push(place.unwrap()),
                () = yield_now() => {}
            }
        }
        assert_eq!(places.len(), 1);
        let began = tokio::time::Instant::now();
        assert!(desk.place(&many).await.is_err());
        assert_eq!(began.elapsed(), Duration::ZERO);
        assert!(at_once(&desk, &other).await.is_some());
    }

    /// The thread that answers requests goes on answering them, and a place is taken for as long as the
    /// work goes on and not only for as long as someone waits for it.
    #[tokio::test]
    async fn others_are_answered_while_as_many_work_as_can() {
        let desk = Desk::with(2);
        let (mut ends, mut works) = (Vec::new(), Vec::new());
        for _ in 0..2 {
            let place = desk.place(&someone()).await.unwrap();
            let (end, ended) = mpsc::channel::<()>();
            let work = apart(place, move || ended.recv());
            ends.push(end);
            works.push(tokio::spawn(work));
            yield_now().await;
        }
        // This test has one thread, so it would not come this far.
        works.iter().for_each(tokio::task::JoinHandle::abort);
        for work in works {
            assert!(work.await.is_err_and(|error| error.is_cancelled()));
        }
        assert_eq!(desk.places.available_permits(), 0);
        ends.clear();
        assert!(desk.place(&someone()).await.is_ok());
    }
}
