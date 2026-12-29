//! What many ask at the same moment is asked of the database once.
//!
//! Anyone can open a page, name an app or send a cookie that they made up, as fast as they like, before
//! there is anything to limit them by. If each took a connection, those who sign in would wait behind
//! them. So all that are asked for while one question is under way go into the next one: there is
//! never more than one at a time from each copy of the program. Nothing is remembered: an answer was
//! read after it was asked for.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::{Instant, timeout};

use crate::Store;
use crate::error::{Error, Result};

/// How much longer than for the database itself one waits to be told, or nobody would hear whether it is
/// busy or away.
const TO_BE_TOLD: Duration = Duration::from_millis(500);

/// Who asks for what, and waits to be told.
type Asked<K, V> = Vec<(K, oneshot::Sender<Result<Option<V>>>)>;

/// What is asked of one kind. None when nobody sees to it.
pub(crate) struct Together<K, V>(Mutex<Option<Asked<K, V>>>);

impl<K, V> Default for Together<K, V> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<K, V> Together<K, V> {
    fn lock(&self) -> MutexGuard<'_, Option<Asked<K, V>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether nobody sees to it yet.
    fn ask(&self, key: K, tell: oneshot::Sender<Result<Option<V>>>) -> bool {
        let asked = &mut *self.lock();
        let is_first = asked.is_none();
        asked.get_or_insert_default().push((key, tell));
        is_first
    }

    /// All that is asked for by now. With nothing, nobody sees to it any more.
    fn next(&self) -> Option<Asked<K, V>> {
        let asked = &mut *self.lock();
        let some = asked.take().filter(|some| !some.is_empty())?;
        // So that whoever comes now is not the first.
        *asked = Some(Vec::new());
        Some(some)
    }
}

impl Store {
    /// Finds one, with all others that are asked for at this moment. `look_up` finds many.
    pub(crate) async fn together<K, V, F>(
        &self,
        of: fn(&Self) -> &Together<K, V>,
        key: K,
        look_up: fn(Self, Vec<K>) -> F,
    ) -> Result<Option<V>>
    where
        K: Clone + Eq + Hash + Send + 'static,
        V: Clone + Send + 'static,
        F: Future<Output = Result<HashMap<K, V>>> + Send + 'static,
    {
        let (since, (tell, told)) = (Instant::now(), oneshot::channel());
        if of(self).ask(key, tell) {
            // What it goes on with is not only for the one who came first, and has no turn of theirs.
            let store = Self {
                kept: None,
                ..self.clone()
            };
            // It goes on for the others when the one who came first has gone away.
            tokio::spawn(async move {
                while let Some(asked) = of(&store).next() {
                    let keys = asked.iter().map(|(key, _)| key.clone()).collect();
                    // Apart, so that if it panics there is still someone who sees to the next ones.
                    let found = tokio::spawn(look_up(store.clone(), keys)).await;
                    let found = found.unwrap_or(Err(Error::Busy));
                    for (key, tell) in asked {
                        let found = found.as_ref().map(|found| found.get(&key).cloned());
                        let _ = tell.send(found.map_err(Clone::clone));
                    }
                }
            });
        }
        // The one who came first may be ready to wait for longer than this one is.
        let told = timeout(self.patience + TO_BE_TOLD, told).await;
        told.map_err(|_| self.gives_up(since))?
            .map_err(|_| Error::Busy)?
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use tokio::sync::Semaphore;
    use tokio::task::JoinSet;

    use hallkeep_core::Connections;

    use super::*;
    use crate::testing::{Fixture, hold_line, until};

    static ASKED: AtomicU32 = AtomicU32::new(0);
    static MAY_ANSWER: Semaphore = Semaphore::const_new(0);
    static NUMBERS: LazyLock<Together<u32, u32>> = LazyLock::new(Together::default);

    /// Finds the double of each that is even, fails when 13 is among them, breaks when 17 is, and waits
    /// to be let go on.
    async fn double(_: Store, numbers: Vec<u32>) -> Result<HashMap<u32, u32>> {
        ASKED.fetch_add(1, Ordering::Relaxed);
        MAY_ANSWER.acquire().await.unwrap().forget();
        if numbers.contains(&13) {
            return Err(Error::Reference);
        }
        assert!(!numbers.contains(&17), "on purpose");
        let even = numbers.into_iter().filter(|number| number % 2 == 0);
        Ok(even.map(|number| (number, number * 2)).collect())
    }

    /// A question goes on when the one who asked it first has gone away, and their turn does not.
    #[tokio::test]
    async fn a_question_for_many_keeps_nobodys_turn() {
        static STARTED: Semaphore = Semaphore::const_new(0);
        static NOTHING: LazyLock<Together<u32, u32>> = LazyLock::new(Together::default);
        async fn never_ends(_: Store, _: Vec<u32>) -> Result<HashMap<u32, u32>> {
            STARTED.add_permits(1);
            std::future::pending().await
        }
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (me, line) = (&a.member, a.member.person.as_uuid());
        let asks = store.in_one_turn();
        let profile = asks
            .profile(me.person, me.session, a.organization, a.app, None)
            .await;
        assert!(profile.is_ok());
        let _others = hold_line(store, line).await;
        let first = tokio::spawn(async move { asks.together(|_| &NOTHING, 1, never_ends).await });
        STARTED.acquire().await.unwrap().forget();
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        // There is one, which was theirs.
        hold_line(store, line).await;
    }

    #[tokio::test]
    async fn what_is_asked_at_once_is_one_question_and_each_has_its_own_answer() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let ask = |number| {
            let store = store.clone();
            async move { store.together(|_| &NUMBERS, number, double).await }
        };
        // The one who came first goes away, and is asked for all the same.
        let first = tokio::spawn(ask(2));
        until("the first asks", async || ASKED.load(Ordering::Relaxed) > 0).await;
        first.abort();
        let mut others = JoinSet::new();
        for number in 0..500 {
            let ask = ask(number % 10);
            others.spawn(async move { (number % 10, ask.await) });
        }
        let waiting = || NUMBERS.lock().as_ref().map_or(0, Vec::len);
        until("all others wait", async || waiting() >= 500).await;
        MAY_ANSWER.add_permits(2);
        for (number, found) in others.join_all().await {
            assert_eq!(found, Ok((number % 2 == 0).then_some(number * 2)));
        }
        assert_eq!(ASKED.load(Ordering::Relaxed), 2);
        until("nobody asks", async || NUMBERS.lock().is_none()).await;

        // One that breaks is not in the way of the next.
        MAY_ANSWER.add_permits(2);
        assert_eq!(ask(17).await, Err(Error::Busy));
        assert_eq!(ask(13).await, Err(Error::Reference));
        // Nobody waits for longer than they are ready to.
        let hurried = store.with_patience(Duration::from_millis(50));
        let late = hurried.together(|_| &NUMBERS, 2, double).await;
        assert_eq!(late, Err(Error::Unavailable));
        // The database is not away while others hear from it.
        let someone = async { store.is_set_up().await };
        let late = hurried.together(|_| &NUMBERS, 6, double);
        let (late, someone) = tokio::join!(late, someone);
        assert!(someone.is_ok());
        assert_eq!(late, Err(Error::Busy));
        MAY_ANSWER.add_permits(1);
        MAY_ANSWER.add_permits(1);
        MAY_ANSWER.add_permits(1);
        assert_eq!(ask(4).await, Ok(Some(8)));
    }
}
