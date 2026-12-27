//! The letters that anybody can ask for by typing an address: codes and recovery links (ticket 12).
//!
//! Whether somebody has the address is seen here. Only the letter may tell, and whoever has an address of
//! their own sees when their own letters come. So all that others can notice goes by the clock and not by
//! what is found out:
//!
//! - Once a second, at moments that are set beforehand, the same number is taken, whatever has ended since.
//! - What came of a letter is written down at the second moment after it was taken, together with all that
//!   were taken with it.
//! - Where nobody has the address, the same is looked up, sealed, written down and put into a letter, which
//!   is thrown away then.
//!
//! What still tells: a mail server that takes longer than two seconds with so many letters at once that
//! none are taken any more, and one that takes none, since those letters are tried again. A letter for
//! nobody makes no connection to the mail server. Somebody could have it turn Hallkeep away by asking for
//! thousands of addresses that are not there.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::{Job, Jobs, Work};
use time::OffsetDateTime;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::{MissedTickBehavior, interval, timeout};

use super::{LONGEST, NotDone, Told, With, can_work, codes, ended, recovery, say_failed};

const BEAT: Duration = Duration::from_secs(1);
/// How many moments after it was taken it is written down what came of a letter.
const WRITTEN_AFTER: u64 = 2;

/// What came of a letter: a recovery link that somebody may have now, and whether it went out.
pub struct Sent {
    pub link: Option<[u8; 32]>,
    pub done: Result<(), NotDone>,
}

impl From<Result<(), NotDone>> for Sent {
    fn from(done: Result<(), NotDone>) -> Self {
        Self { link: None, done }
    }
}

pub struct Letters {
    with: Arc<With>,
    /// How many are under way at once when the mail server takes no longer than two seconds.
    at_once: usize,
    beat: u64,
    tasks: JoinSet<Sent>,
    /// Each with the moment at which it was taken.
    under_way: HashMap<Id, (Job, u64)>,
    /// What came of those that are not written down yet.
    ended: Vec<(Job, u64, Sent)>,
    told: Told,
}

impl Letters {
    pub fn new(with: Arc<With>, at_once: usize) -> Self {
        Self {
            with,
            at_once,
            beat: 0,
            tasks: JoinSet::new(),
            under_way: HashMap::new(),
            ended: Vec::new(),
            told: Told::default(),
        }
    }

    pub async fn keep_sending(&mut self) {
        let mut beats = interval(BEAT);
        // One that comes late is left out, and does not move the others.
        beats.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            beats.tick().await;
            self.beat += 1;
            self.take().await;
            self.look_what_ended();
            self.write_down(self.beat.saturating_sub(WRITTEN_AFTER))
                .await;
            self.told.say_what_was_counted();
        }
    }

    /// For the end: nobody is sent a second letter because what came of the first was not written down yet.
    pub async fn write_down_what_was_sent(&mut self) {
        self.look_what_ended();
        self.write_down(self.beat).await;
    }

    /// How many is not to hang on how many are under way, since only those to somebody can be. Without any
    /// end to it, a mail server that never answers would fill the memory.
    async fn take(&mut self) {
        let long_ago = self.beat.saturating_sub(WRITTEN_AFTER);
        let are_late = self
            .under_way
            .values()
            .filter(|(_, taken)| *taken <= long_ago);
        if are_late.count() >= self.at_once || !can_work(&self.with) {
            return;
        }
        let most = self.at_once / 2;
        let taken = self
            .with
            .store
            .take_letters(most, OffsetDateTime::now_utc());
        let taken = taken.await.unwrap_or_else(|error| {
            tracing::error!(code = error.code(), "{error}");
            Vec::new()
        });
        for job in taken {
            let (with, own) = (self.with.clone(), job.clone());
            let task = self.tasks.spawn(async move { send(&with, &own).await });
            self.under_way.insert(task.id(), (job, self.beat));
        }
    }

    fn look_what_ended(&mut self) {
        while let Some(one) = self.tasks.try_join_next_with_id() {
            let (id, sent) = one.unwrap_or_else(|error: JoinError| {
                (error.id(), Sent::from(Err(ended::by_a_fault())))
            });
            if let Some((job, taken)) = self.under_way.remove(&id) {
                self.ended.push((job, taken, sent));
            }
        }
    }

    /// Of all that were taken by then. What cannot be written down comes back by itself in two minutes.
    async fn write_down(&mut self, taken_by: u64) {
        let is_due = |one: &mut (Job, u64, Sent)| one.1 <= taken_by;
        let due: Vec<_> = self.ended.extract_if(.., is_due).collect();
        if due.is_empty() {
            return;
        }
        let now = OffsetDateTime::now_utc();
        let links: Vec<_> = due.iter().filter_map(|(_, _, sent)| sent.link).collect();
        let mut done = Vec::new();
        let mut failed = Vec::new();
        for (job, _, sent) in due {
            match sent.done {
                Ok(()) => done.push(job),
                Err(why) => failed.push((job, why)),
            }
        }
        if let Err(error) = self.with.store.letters_done(&done, &links, now).await {
            tracing::error!(code = error.code(), "{error}");
        }
        for (job, why) in failed {
            say_failed(&self.with.store, &job, why, now, &mut self.told).await;
        }
    }
}

async fn send(with: &With, job: &Job) -> Sent {
    let sent = async {
        match &job.work {
            Work::SendRecovery { started } => recovery::send(with, job, *started).await,
            Work::SendCode { code } => codes::send(with, *code).await.into(),
            _ => Sent::from(Err(NotDone::silence("It is no letter that is taken here."))),
        }
    };
    timeout(LONGEST, sent)
        .await
        .unwrap_or_else(|_| Sent::from(Err(ended::too_late())))
}
