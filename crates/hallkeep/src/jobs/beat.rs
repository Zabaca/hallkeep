//! The letters that anybody can ask for by typing an address: codes and recovery links (ticket 12).
//!
//! Whether somebody has the address is seen here. Only the letter may tell, and whoever has an address of
//! their own sees when their own letters come. So all that others can notice goes by the clock and not by
//! what is found out:
//!
//! - Once a second, at moments that are set beforehand, the same number is taken, whatever has ended since.
//!   Letters that failed before have places of their own ([`Places`]), and so have all other letters.
//! - What came of a letter is written down at the second moment after it was taken, together with all that
//!   were taken with it.
//! - Where nobody has the address, the same is looked up, sealed, written down and put into a letter, which
//!   is thrown away then.
//!
//! What still tells: a mail server that takes longer than two seconds with so many letters at once that
//! none are taken any more, which one or two are enough for when 2 or 3 are set; and one that turns letters
//! away, since those are tried again: they wait for each other, and one for nobody is not among them. A new
//! letter never waits for them. A letter for nobody makes no connection to the mail server. Somebody could have
//! it turn Hallkeep away by asking for thousands of addresses that are not there.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use hallkeep_core::{Job, Jobs, Work};
use time::OffsetDateTime;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::{MissedTickBehavior, interval, timeout};

use super::{
    LAST_WORK, LONGEST, NotDone, Places, Told, With, can_work, codes, ended, recovery, say_failed,
};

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
    places: Places,
    beat: u64,
    tasks: JoinSet<Sent>,
    /// Each with the moment at which it was taken.
    under_way: HashMap<Id, (Job, u64)>,
    /// What came of those that are not written down yet.
    ended: Vec<(Job, u64, Sent)>,
    /// What went out and is just being written down, with the links. The end can come in the middle of it.
    writing: (Vec<Job>, Vec<[u8; 32]>),
    told: Told,
}

impl Letters {
    pub fn new(with: Arc<With>, places: Places) -> Self {
        Self {
            with,
            places,
            beat: 0,
            tasks: JoinSet::new(),
            under_way: HashMap::new(),
            ended: Vec::new(),
            writing: Default::default(),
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
            // First, or one that has ended since the last moment would count as late.
            self.look_what_ended();
            self.take().await;
            self.write_down(self.beat.saturating_sub(WRITTEN_AFTER))
                .await;
            self.told.say_what_was_counted();
            self.with.mailer.say_if_turned_away(self.places.all());
        }
    }

    /// For the end: nobody is sent a second letter because what came of the first was not written down yet.
    pub async fn write_down_what_was_sent(&mut self) {
        let last = async {
            while let Some(one) = self.tasks.join_next_with_id().await {
                Self::note(&mut self.under_way, &mut self.ended, one);
            }
        };
        let _ = timeout(LAST_WORK, last).await;
        self.write_down_the_sent().await;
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
        if are_late.count() >= self.places.by_clock || !can_work(&self.with) {
            return;
        }
        let (new, again) = self.places.at(self.beat);
        let of_sign_ups = Places::of_sign_ups(new, self.beat);
        let now = OffsetDateTime::now_utc();
        let taken = self.with.store.take_letters(new, of_sign_ups, again, now);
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
            Self::note(&mut self.under_way, &mut self.ended, one);
        }
    }

    fn note(
        under_way: &mut HashMap<Id, (Job, u64)>,
        ended: &mut Vec<(Job, u64, Sent)>,
        one: Result<(Id, Sent), JoinError>,
    ) {
        let (id, sent) =
            one.unwrap_or_else(|error| (error.id(), Sent::from(Err(ended::by_a_fault()))));
        if let Some((job, taken)) = under_way.remove(&id) {
            ended.push((job, taken, sent));
        }
    }

    /// Of all that were taken by then.
    async fn write_down(&mut self, taken_by: u64) {
        let is_due = |one: &mut (Job, u64, Sent)| one.1 <= taken_by;
        let due: Vec<_> = self.ended.extract_if(.., is_due).collect();
        if due.is_empty() {
            return self.write_down_the_sent().await;
        }
        let now = OffsetDateTime::now_utc();
        let mut failed = Vec::new();
        for (job, _, sent) in due {
            self.writing.1.extend(sent.link);
            match sent.done {
                Ok(()) => self.writing.0.push(job),
                Err(why) => failed.push((job, why)),
            }
        }
        self.write_down_the_sent().await;
        for (job, why) in failed {
            say_failed(&self.with.store, &job, &why, now, &mut self.told).await;
        }
    }

    async fn write_down_the_sent(&mut self) {
        let (done, links) = &self.writing;
        if done.is_empty() && links.is_empty() {
            return;
        }
        let now = OffsetDateTime::now_utc();
        let written = self.with.store.letters_done(done, links, now).await;
        if let Err(error) = &written {
            tracing::error!(code = error.code(), "{error}");
        }
        // Once more at the next moment, or each of them would be sent a second letter in two minutes. But
        // not for ever.
        if written.is_ok() || self.writing.0.len() > 4 * self.places.by_clock {
            self.writing = Default::default();
        }
    }
}

async fn send(with: &With, job: &Job) -> Sent {
    let sent = async {
        match &job.work {
            Work::SendRecovery { started } => recovery::send(with, job, *started).await,
            Work::SendCode { code, .. } => codes::send(with, *code).await.into(),
            _ => Sent::from(Err(NotDone::silence("It is no letter that is taken here."))),
        }
    };
    timeout(LONGEST, sent)
        .await
        .unwrap_or_else(|_| Sent::from(Err(ended::too_late())))
}
