//! Noting that people are there, after they were answered.

use std::collections::{HashMap, HashSet, VecDeque};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hallkeep_core::{FrontChecks, Granted, OrganizationId, PersonId, SessionId};
use time::OffsetDateTime;

/// How many are under way or wait, for everyone together.
const MOST: usize = 1000;

type Whom = (SessionId, OrganizationId);
type Note = Pin<Box<dyn Future<Output = ()> + Send>>;

/// What is under way, one for each person. Whoever keeps many browsers busy waits for their own notes, and
/// the others do not. None of it is in the way of an answer, and what waits when the program stops is
/// lost: then they seem to have been away for longer than they were.
#[derive(Clone, Default)]
pub(crate) struct Notes(Arc<Mutex<All>>);

#[derive(Default)]
struct All {
    /// One for each session and organization, or the pictures of one page would fill it.
    whom: HashSet<Whom>,
    /// Those of whom something is under way, and what waits for that.
    lines: HashMap<PersonId, VecDeque<(Whom, Note)>>,
}

impl All {
    /// Room for one more of this person, when it is full. Whoever has more than they would have then loses
    /// their last. When nobody has, this one is left to the next request.
    fn make_room(&mut self, person: PersonId) -> bool {
        let own = self.lines.get(&person).map_or(0, |line| line.len() + 1);
        let longest = self.lines.values_mut().max_by_key(|line| line.len());
        let last = longest
            .filter(|line| line.len() > own)
            .and_then(VecDeque::pop_back);
        last.is_some_and(|(whom, _)| self.whom.remove(&whom))
    }
}

impl Notes {
    fn all(&self) -> MutexGuard<'_, All> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes it soon, for someone who is let through. When it fails they seem to have been away for
    /// longer than they were, never for less, so it closes the app to nobody at this moment.
    pub fn note<S: FrontChecks + 'static>(
        &self,
        storage: S,
        granted: Granted,
        last_seen: OffsetDateTime,
        now: OffsetDateTime,
    ) {
        let Some(session) = granted.session() else {
            return;
        };
        let whom = (session, granted.organization().id);
        self.take_in(granted.person(), whom, async move {
            if let Err(error) = storage.note_there(&granted, last_seen, now).await {
                tracing::warn!(
                    code = "presence_not_noted",
                    %error,
                    "it could not be noted that someone is at work in an app: they may have to sign in again too early"
                );
            }
        });
    }

    fn take_in(
        &self,
        person: PersonId,
        whom: Whom,
        note: impl Future<Output = ()> + Send + 'static,
    ) {
        let mut all = self.all();
        if all.whom.contains(&whom) || (all.whom.len() >= MOST && !all.make_room(person)) {
            return;
        }
        all.whom.insert(whom);
        let first = (whom, Box::pin(note) as Note);
        if let Some(line) = all.lines.get_mut(&person) {
            line.push_back(first);
            return;
        }
        all.lines.insert(person, VecDeque::new());
        drop(all);
        tokio::spawn(self.clone().work_off(person, first));
    }

    /// One after the other, until none of this person waits.
    async fn work_off(self, person: PersonId, first: (Whom, Note)) {
        let mut next = Some(first);
        while let Some((whom, note)) = next {
            // In a task of its own, so that whatever becomes of it the next one has its turn.
            drop(tokio::spawn(note).await);
            let mut all = self.all();
            all.whom.remove(&whom);
            next = all.lines.get_mut(&person).and_then(VecDeque::pop_front);
            if next.is_none() {
                all.lines.remove(&person);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::Semaphore;
    use uuid::Uuid;

    use super::*;

    fn person(number: u128) -> PersonId {
        PersonId::from_uuid(Uuid::from_u128(number))
    }

    fn whom(session: usize, organization: u128) -> Whom {
        let session = u128::try_from(session).unwrap();
        (
            SessionId::from_uuid(Uuid::from_u128(session)),
            OrganizationId::from_uuid(Uuid::from_u128(organization)),
        )
    }

    /// Notes that are done when the test says so, and who was noted.
    #[derive(Clone)]
    struct Slow {
        notes: Notes,
        may_end: Arc<Semaphore>,
        done: Arc<Mutex<Vec<Whom>>>,
    }

    impl Slow {
        fn new() -> Self {
            Self {
                notes: Notes::default(),
                may_end: Arc::new(Semaphore::new(0)),
                done: Arc::default(),
            }
        }

        fn note(&self, person: PersonId, whom: Whom) {
            let slow = self.clone();
            self.notes.take_in(person, whom, async move {
                slow.may_end.acquire().await.unwrap().forget();
                slow.done.lock().unwrap().push(whom);
            });
        }

        /// The same for someone in whose way nothing is.
        fn note_at_once(&self, person: PersonId, whom: Whom) {
            let done = self.done.clone();
            self.notes.take_in(person, whom, async move {
                done.lock().unwrap().push(whom);
            });
        }

        async fn until_done(&self, count: usize) -> Vec<Whom> {
            for _ in 0..5000 {
                let done = self.done.lock().unwrap().clone();
                if done.len() >= count {
                    return done;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            panic!("not noted");
        }

        fn count(&self) -> usize {
            self.notes.all().whom.len()
        }
    }

    #[tokio::test]
    async fn one_page_is_noted_once_and_a_place_is_free_again() {
        let slow = Slow::new();
        let robin = person(1);
        // The pictures of one page, and the same browser in the app of another organization.
        for _ in 0..50 {
            slow.note(robin, whom(0, 1));
            slow.note(robin, whom(0, 2));
        }
        assert_eq!(slow.count(), 2);
        slow.may_end.add_permits(2);
        assert_eq!(slow.until_done(2).await, [whom(0, 1), whom(0, 2)]);
        slow.may_end.add_permits(1);
        slow.note(robin, whom(0, 1));
        slow.until_done(3).await;
        // The last of them clears up after it says that it is done.
        for _ in 0..5000 {
            if slow.count() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let all = slow.notes.all();
        assert!(all.whom.is_empty() && all.lines.is_empty());
    }

    /// Refusal R22. Sam keeps thousands of browsers busy, and none of their notes ever ends. Whoever is at
    /// work is noted all the same, or they would be asked to sign in again for what Sam does.
    #[tokio::test]
    async fn whoever_floods_it_loses_their_own_notes_and_nobody_elses() {
        let slow = Slow::new();
        let (sam, kim) = (person(1), person(2));
        for session in 0..3 * MOST {
            slow.note(sam, whom(session, 1));
        }
        assert_eq!(slow.count(), MOST);
        for at_work in 0..100 {
            slow.note_at_once(person(100 + at_work), whom(5 * MOST, at_work));
            slow.until_done(usize::try_from(at_work).unwrap() + 1).await;
            slow.note(sam, whom(6 * MOST, at_work));
        }
        // Another one who does the same gets as many as Sam, and takes no more from them.
        for session in 0..3 * MOST {
            slow.note(kim, whom(session, 2));
        }
        assert_eq!(slow.count(), MOST);
        let lines: Vec<_> = {
            let all = slow.notes.all();
            [sam, kim].iter().map(|who| all.lines[who].len()).collect()
        };
        assert!(
            lines.iter().all(|line| line.abs_diff(MOST / 2) <= 2),
            "{lines:?}"
        );
        slow.note_at_once(person(3), whom(0, 3));
        slow.until_done(101).await;
    }

    /// Whoever would have as many as the one with the most takes nothing from them, or two who flood would
    /// take from each other without end.
    #[tokio::test]
    async fn nobody_loses_a_note_to_someone_who_would_have_as_many() {
        let slow = Slow::new();
        let [sam, kim, robin] = [1, 2, 3].map(person);
        let half = MOST / 2;
        for session in 0..half {
            slow.note(sam, whom(session, 1));
        }
        for session in 0..half - 1 {
            slow.note(kim, whom(session, 2));
        }
        slow.note(robin, whom(0, 3));
        assert_eq!(slow.count(), MOST);
        let last_of_sam = whom(half - 1, 1);
        slow.note(kim, whom(MOST, 2));
        let is_there = |whom| slow.notes.all().whom.contains(&whom);
        assert!(is_there(last_of_sam) && !is_there(whom(MOST, 2)));
        // Someone with fewer does.
        slow.note(robin, whom(MOST, 3));
        assert!(!is_there(last_of_sam) && is_there(whom(MOST, 3)));
        assert_eq!(slow.count(), MOST);
    }

    #[tokio::test]
    async fn a_note_that_goes_wrong_keeps_the_next_one_from_nothing() {
        let slow = Slow::new();
        let robin = person(1);
        let wrong = async { panic!("on purpose") };
        slow.notes.take_in(robin, whom(0, 1), wrong);
        slow.note_at_once(robin, whom(0, 2));
        assert_eq!(slow.until_done(1).await, [whom(0, 2)]);
    }
}
