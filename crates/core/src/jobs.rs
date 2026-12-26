//! Work that is done after the answer, and again when it fails (ticket 11).
//!
//! It is queued in the transaction of what it follows from, so there is never one without the
//! other. The same work, by its `key`, does not wait twice. It can be done twice, when a copy of
//! the program stops between doing it and saying so.

use std::collections::BTreeMap;
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{AppId, JobId, Mention, OrganizationId, PersonId, StartedBy, Storage};

/// What there is to do. The name and the fields are stored, and a secret is never among them: it
/// goes in `sealed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Work {
    /// Tells an app that a sign-in to it has ended (11).
    TellSignedOut(SignedOut),
    /// Writes down the end of the sign-ins of an organization to an app that were over when access
    /// was lost, and queues telling the app (11). Nobody waits for it: what is over is refused
    /// without this.
    EndSignInsToApp {
        app: AppId,
        /// None for an app that is not told.
        told: Option<ToldAt>,
    },
    /// The same for the sign-ins that were begun with a session that was signed out (11). A
    /// [`SessionId`](crate::SessionId) is written only here, where nobody but Hallkeep reads it.
    EndSignInsOfSession { session: Uuid },
    /// Makes a recovery link and sends it to the person (12). It is made when it is sent, so nobody
    /// else has ever seen it.
    SendRecovery {
        /// The admin's organization, and for whom they started it. None when somebody typed an address,
        /// which is sealed with it: nobody has looked yet whether anyone has it.
        started: Option<StartedBy>,
    },
    /// Sends the six digits of a code, which are kept sealed in its own row (12).
    SendCode { code: Uuid },
    /// Sends the [`crate::Mail`] that is sealed with it (13).
    SendMail,
}

impl Work {
    /// Whether nothing may come of it at all, when it could not be done for a day. What Hallkeep does
    /// by itself is always done in the end.
    pub fn can_be_given_up(&self) -> bool {
        match self {
            Self::TellSignedOut(_)
            | Self::SendRecovery { .. }
            | Self::SendCode { .. }
            | Self::SendMail => true,
            Self::EndSignInsToApp { .. } | Self::EndSignInsOfSession { .. } => false,
        }
    }
}

/// Which app is told of an end, and where, as it was known then. The app can be removed before it is
/// told, and its connection with it. As long as it is there, it is told where it wants to be by then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldAt {
    pub app: Mention<AppId>,
    /// The organization that the app belongs to, whose places are used while it is told.
    pub owner: OrganizationId,
    /// The app's `tell_sign_out_address`.
    pub address: String,
    pub client_id: String,
}

/// All that it takes to tell an app of an end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedOut {
    #[serde(flatten)]
    pub told: ToldAt,
    /// What the app knows the person by (`sub`).
    pub subject: Uuid,
    /// What it knows the sign-in by (`sid`).
    pub sign_in: Uuid,
}

/// Whose work it is, which says who loses it when they go. Mail for an organization goes through
/// the organization's own mail server, and any other through the installation's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Organization(OrganizationId),
    Person(PersonId),
    /// Nobody's that is known, such as a letter to an address that no person has.
    Nobody,
}

/// Work to queue.
#[derive(Clone)]
pub struct NewJob {
    /// Made by whoever queues it, because what is sealed is sealed for this id.
    pub id: JobId,
    pub whose: Whose,
    pub app: Option<AppId>,
    /// The same for the same work.
    pub key: String,
    pub work: Work,
    /// Encrypted with the key ring.
    pub sealed: Option<Vec<u8>>,
}

/// Work that was taken to be done.
#[derive(Clone)]
pub struct Job {
    pub id: JobId,
    pub whose: Whose,
    pub app: Option<AppId>,
    pub work: Work,
    pub sealed: Option<Vec<u8>>,
    /// How often it was taken, this time included.
    pub attempts: u32,
    /// How often its place has answered before that it does not take it.
    pub refusals: u32,
    /// When it was queued.
    pub created_at: OffsetDateTime,
    pub line: Line,
}

/// Where a job waits: all that goes to the same place, such as one app, or the mail server of one
/// organization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub name: String,
    /// The name of its [`Work`].
    pub kind: String,
    /// The kind, with the organization that the place belongs to.
    pub share: String,
    /// Whether the place was silent the last time.
    pub is_failing: bool,
}

/// A line in which something can be done now, and since when.
#[derive(Clone, Debug)]
pub struct WaitingLine {
    pub line: Line,
    pub since: OffsetDateTime,
    /// The place was silent a moment ago and is not asked again yet, but for what has become too old
    /// to wait for it and was never tried.
    pub is_last_try: bool,
}

/// What one copy of the program has under way, and whose turn it was when.
#[derive(Clone, Debug, Default)]
pub struct Doing {
    lines: Vec<Line>,
    /// For each share, the number of the turn in which it last got a place.
    turns: BTreeMap<String, u64>,
    turn: u64,
}

impl Doing {
    pub fn begins(&mut self, line: &Line) {
        self.turn = self.turn.saturating_add(1);
        self.turns.insert(line.share.clone(), self.turn);
        self.lines.push(line.clone());
    }

    pub fn ends(&mut self, line: &Line) {
        if let Some(at) = self.lines.iter().position(|one| one.name == line.name) {
            self.lines.swap_remove(at);
        }
    }
}

/// How much one copy of the program does at once. The rest of these say how much of that goes where,
/// so that whatever is silent holds up nobody else.
pub const AT_ONCE: usize = 32;
/// Of one kind, so that a letter does not wait behind any number of apps that are told of ends.
const EACH_KIND: usize = 16;
/// To places of one organization, whatever number of apps it has.
const EACH_SHARE: usize = 8;
/// To places that failed the last time, of whomever they are.
const FAILING: usize = 8;
const EACH_LINE: usize = 4;

/// Which lines to take from and how much, when this is under way. Whoever has the least goes first: a
/// kind, then an organization, then a line. Of equals it is the organization whose last turn is the
/// longest ago, so that none waits behind others that always have something, and then the line that has
/// waited longest. A line that fails goes last, and one at a time.
pub fn share_out<'a>(waiting: &'a [WaitingLine], doing: &Doing) -> Vec<(&'a Line, usize)> {
    let mut held = Held::default();
    for line in &doing.lines {
        held.add(line);
    }
    let order = |held: &Held, one: &WaitingLine| {
        let turn = doing.turns.get(&one.line.share).copied();
        let ([kind, share, own], is_failing) = (held.of(&one.line), one.line.is_failing);
        (
            (is_failing, one.is_last_try, kind, share),
            (turn, own, one.since),
        )
    };
    let mut taken: BTreeMap<&str, (&Line, usize)> = BTreeMap::new();
    for _ in doing.lines.len()..AT_ONCE {
        let free = waiting.iter().filter(|one| held.has_room_for(&one.line));
        let Some(next) = free.min_by_key(|one| order(&held, one)) else {
            break;
        };
        held.add(&next.line);
        let (_, places) = taken.entry(&next.line.name).or_insert((&next.line, 0));
        *places += 1;
    }
    taken.into_values().collect()
}

/// How many places are in use, and by whom.
#[derive(Default)]
struct Held {
    failing: usize,
    kinds: BTreeMap<String, usize>,
    shares: BTreeMap<String, usize>,
    lines: BTreeMap<String, usize>,
}

impl Held {
    fn add(&mut self, line: &Line) {
        self.failing += usize::from(line.is_failing);
        for (held, by) in [
            (&mut self.kinds, &line.kind),
            (&mut self.shares, &line.share),
            (&mut self.lines, &line.name),
        ] {
            *held.entry(by.clone()).or_default() += 1;
        }
    }

    /// By its kind, its share and itself.
    fn of(&self, line: &Line) -> [usize; 3] {
        let count = |held: &BTreeMap<String, usize>, by| held.get(by).copied().unwrap_or(0);
        [
            count(&self.kinds, &line.kind),
            count(&self.shares, &line.share),
            count(&self.lines, &line.name),
        ]
    }

    fn has_room_for(&self, line: &Line) -> bool {
        let [kind, share, own] = self.of(line);
        let each_line = if line.is_failing { 1 } else { EACH_LINE };
        kind < EACH_KIND
            && share < EACH_SHARE
            && own < each_line
            && (!line.is_failing || self.failing < FAILING)
    }
}

/// How long after the first silence a place is asked again. Each pause is three times the one before.
const FIRST_PAUSE: Duration = Duration::seconds(10);
/// So this is the longest that a place which works again waits for what it missed.
const LONGEST_PAUSE: Duration = Duration::minutes(15);
/// Unless something waits there that was never tried. It says more of the place than what failed before,
/// which can be at fault itself: an app may answer that it is broken to all that it cannot read.
const LONGEST_PAUSE_FOR_NEW: Duration = Duration::minutes(1);
/// How old work can get when its place is silent. An app that was away for a day has forgotten its
/// sign-ins, or never comes back. It is tried once all the same.
pub const GIVEN_UP_AFTER: Duration = Duration::days(1);
/// When a place that refused something is asked again, from one time to the next: after a minute, an hour,
/// six hours and a day. What answers for an app that is away, such as the proxy before it, may say that
/// there is no such page, or send whoever asks somewhere else.
pub const ASKED_AGAIN_AFTER: [Duration; 4] = [
    Duration::minutes(1),
    Duration::hours(1),
    Duration::hours(5),
    Duration::hours(18),
];

/// How work came to nothing, which says whom that concerns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Met {
    /// Nobody is there, or nobody who can take anything now: whatever goes there has to wait.
    Silence,
    /// The place answered, and does not take this one. That says nothing about any other.
    Refusal,
}

/// How long to wait when a place was silent this many times in a row.
pub fn pause_after(failures: u32) -> Duration {
    let times = 3_i32.checked_pow(failures.saturating_sub(1));
    let pause = times.map_or(LONGEST_PAUSE, |times| FIRST_PAUSE * times);
    pause.min(LONGEST_PAUSE)
}

/// The same for what was never tried, which goes before all else.
pub fn pause_for_new_after(failures: u32) -> Duration {
    pause_after(failures).min(LONGEST_PAUSE_FOR_NEW)
}

impl Job {
    /// When its turn comes again after this. None when it is given up.
    ///
    /// After a silence it goes behind all that waits in its line, and only the line has to wait. So each
    /// is tried in its turn, and whatever is first when the place works again finds that out for all.
    pub fn again_at(&self, met: Met, now: OffsetDateTime) -> Option<OffsetDateTime> {
        let (at, is_over) = match met {
            Met::Silence => (now, now >= self.created_at + GIVEN_UP_AFTER),
            Met::Refusal => {
                let before = usize::try_from(self.refusals).unwrap_or(usize::MAX);
                let pause = ASKED_AGAIN_AFTER.get(before).copied();
                (now + pause.unwrap_or(LONGEST_PAUSE), pause.is_none())
            }
        };
        (!is_over || !self.work.can_be_given_up()).then_some(at)
    }
}

/// What came of saying that a job failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotDoneYet {
    /// None when it was given up.
    pub again_at: Option<OffsetDateTime>,
    /// Since when nothing that goes to the same place gets there, or this one is refused.
    pub since: OffsetDateTime,
}

pub trait Jobs: Storage {
    /// Takes work whose time has come, so that no other copy of the program does it for two minutes.
    /// `doing` says what this copy has not finished. How much is taken from where, [`share_out`]
    /// says.
    fn take_jobs(
        &self,
        doing: &Doing,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Job>, Self::Error>> + Send;

    /// Nothing comes of this, nor of [`Jobs::job_failed`], when the job was taken again meanwhile.
    fn job_done(
        &self,
        job: &Job,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// `why` holds no secret, and says no more than whoever looks after the place may know.
    ///
    /// After a silence the whole line waits for a while, so that each job in it does not find out by
    /// itself. What is too old is given up, with all in the line that is as old and was tried. A refusal
    /// is the job's own, which is tried some more times in a day and then given up; the line goes on.
    ///
    /// That an app cannot be told that people signed out is in the log of the organization that it
    /// belongs to as soon as it was silent twice. When it is given up, that is counted, see
    /// [`Jobs::note_given_up`].
    ///
    /// None when the job was taken again meanwhile.
    fn job_failed(
        &self,
        job: &Job,
        met: Met,
        why: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<NotDoneYet>, Self::Error>> + Send;

    /// Writes that apps were not told of ends in the logs of the organizations that they belong to, and of
    /// those whose people signed out: one entry for an app and an hour, with how many it were. An app can
    /// refuse a hundred thousand.
    fn note_given_up(
        &self,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: &str, owner: usize, place: usize) -> Line {
        Line {
            name: format!("{kind} {owner} {place}"),
            kind: kind.to_owned(),
            share: format!("{kind} {owner}"),
            is_failing: false,
        }
    }

    fn failing(line: Line) -> Line {
        Line {
            is_failing: true,
            ..line
        }
    }

    fn waits(line: Line, since: i64) -> WaitingLine {
        let since = OffsetDateTime::UNIX_EPOCH + Duration::seconds(since);
        WaitingLine {
            line,
            since,
            is_last_try: false,
        }
    }

    fn nothing() -> Doing {
        Doing::default()
    }

    fn doing<'a>(lines: impl IntoIterator<Item = &'a Line>) -> Doing {
        let mut doing = nothing();
        for line in lines {
            doing.begins(line);
        }
        doing
    }

    /// How many places a line, a share or a kind got.
    fn places(taken: &[(&Line, usize)], of: impl Fn(&Line) -> bool) -> usize {
        let of = taken.iter().filter(|(line, _)| of(line));
        of.map(|(_, places)| places).sum()
    }

    #[test]
    fn one_organization_leaves_room_for_every_other() {
        let mut waiting: Vec<_> = (0..40).map(|app| waits(line("tell", 1, app), 0)).collect();
        waiting.push(waits(line("tell", 2, 0), 100));
        let taken = share_out(&waiting, &nothing());
        assert_eq!(places(&taken, |line| line.share == "tell 1"), EACH_SHARE);
        assert_eq!(places(&taken, |line| line.share == "tell 2"), EACH_LINE);
        // One each before any has two.
        assert!(
            taken
                .iter()
                .all(|(line, n)| *n == 1 || line.share == "tell 2")
        );
    }

    #[test]
    fn one_kind_leaves_room_for_every_other() {
        let mut waiting: Vec<_> = (0..40)
            .map(|owner| waits(line("tell", owner, 0), 0))
            .collect();
        waiting.push(waits(line("mail", 7, 0), 100));
        let taken = share_out(&waiting, &nothing());
        assert_eq!(places(&taken, |line| line.kind == "tell"), EACH_KIND);
        assert_eq!(places(&taken, |line| line.kind == "mail"), EACH_LINE);
    }

    #[test]
    fn what_fails_goes_last_and_one_at_a_time() {
        let mut waiting: Vec<_> = (0..40)
            .map(|owner| waits(failing(line("tell", owner, 0)), 0))
            .collect();
        let taken = share_out(&waiting, &nothing());
        assert_eq!(taken.len(), FAILING);
        assert!(taken.iter().all(|(_, places)| *places == 1));
        for owner in 50..70 {
            waiting.push(waits(line("tell", owner, 0), 100));
        }
        let taken = share_out(&waiting, &nothing());
        assert_eq!(places(&taken, |line| !line.is_failing), EACH_KIND);
    }

    #[test]
    fn what_is_under_way_counts() {
        let own = line("tell", 1, 0);
        let waiting = [waits(own.clone(), 0)];
        for (count, expected) in [(0, 4), (1, 3), (3, 1), (4, 0), (5, 0)] {
            let mut doing = doing(vec![&own; count]);
            let taken = share_out(&waiting, &doing);
            assert_eq!(places(&taken, |_| true), expected, "{count}");
            for _ in 0..count {
                doing.ends(&own);
            }
            assert_eq!(places(&share_out(&waiting, &doing), |_| true), 4);
        }
        let slow = failing(own.clone());
        let waiting = [waits(slow.clone(), 0)];
        assert_eq!(share_out(&waiting, &nothing()), [(&slow, 1)]);
        assert!(share_out(&waiting, &doing([&own])).is_empty());
        // Seven that fail leave room for one more, and eight for none.
        let others: Vec<_> = (2..10)
            .map(|owner| failing(line("mail", owner, 0)))
            .collect();
        assert_eq!(share_out(&waiting, &doing(&others[..7])).len(), 1);
        assert_eq!(share_out(&waiting, &doing(&others)).len(), 0);
    }

    #[test]
    fn no_more_is_taken_than_there_are_places() {
        let kinds = ["tell", "mail", "letter"];
        let mut waiting = Vec::new();
        for kind in kinds {
            waiting.extend((0..40).map(|owner| waits(line(kind, owner, 0), 0)));
        }
        let taken = share_out(&waiting, &nothing());
        assert_eq!(places(&taken, |_| true), AT_ONCE);
        for kind in kinds {
            assert!(places(&taken, |line| line.kind == kind) >= AT_ONCE / 3);
        }
        assert!(share_out(&[], &nothing()).is_empty());
    }

    /// Twenty organizations have more to do than there are places, all of it older and all of it slow.
    #[test]
    fn organizations_take_turns() {
        let mut waiting = Vec::new();
        for owner in 0..20 {
            waiting.extend((0..20).map(|app| waits(line("tell", owner, app), 0)));
        }
        let mut doing = nothing();
        for line in share_out(&waiting, &nothing()) {
            doing.begins(line.0);
        }
        assert_eq!(doing.lines.len(), EACH_KIND);
        waiting.push(waits(line("tell", 99, 0), 100));
        // One is finished at a time, and one begun. The four that had none yet are first.
        for turn in 0..5 {
            let slow = doing.lines[0].clone();
            doing.ends(&slow);
            let taken = share_out(&waiting, &doing);
            assert_eq!(places(&taken, |_| true), 1);
            assert_eq!(taken[0].0.share == "tell 99", turn == 4, "{turn}");
            doing.begins(&taken[0].0.clone());
        }
    }

    /// What was never tried and is too old to wait goes to a silent place behind all others.
    #[test]
    fn a_last_try_takes_no_turn_from_a_place_that_is_asked_again() {
        let last = |owner| WaitingLine {
            is_last_try: true,
            ..waits(failing(line("tell", owner, 0)), 0)
        };
        let mut waiting: Vec<_> = (0..20).map(last).collect();
        assert_eq!(share_out(&waiting, &nothing()).len(), FAILING);
        waiting.extend((50..55).map(|owner| waits(failing(line("tell", owner, 0)), 100)));
        let taken = share_out(&waiting, &nothing());
        assert_eq!(taken.len(), FAILING);
        let again = |line: &Line| (50..55).any(|owner| line.share == format!("tell {owner}"));
        assert_eq!(places(&taken, again), 5);
    }

    #[test]
    fn of_equals_the_one_that_waited_longest_goes_first() {
        let waiting: Vec<_> = (0..40)
            .map(|owner| waits(line("tell", owner, 0), 40 - i64::try_from(owner).unwrap()))
            .collect();
        let taken = share_out(&waiting, &nothing());
        assert_eq!(taken.len(), EACH_KIND);
        assert!((24..40).all(|owner| places(&taken, |one| *one == line("tell", owner, 0)) == 1));
    }

    fn job(work: Work) -> Job {
        Job {
            id: JobId::new(),
            whose: Whose::Nobody,
            app: None,
            work,
            sealed: None,
            attempts: 0,
            refusals: 0,
            created_at: OffsetDateTime::UNIX_EPOCH,
            line: line("mail", 0, 0),
        }
    }

    #[test]
    fn pauses_grow_to_a_quarter_of_an_hour() {
        let pauses = (1..8).map(|failures| pause_after(failures).whole_seconds());
        let expected = [10, 30, 90, 270, 810, 900, 900];
        assert_eq!(pauses.collect::<Vec<_>>(), expected);
        assert_eq!(pause_after(u32::MAX), LONGEST_PAUSE);
        assert_eq!(pause_after(0), FIRST_PAUSE);
        let for_new = (1..6).map(|failures| pause_for_new_after(failures).whole_seconds());
        assert_eq!(for_new.collect::<Vec<_>>(), [10, 30, 60, 60, 60]);
    }

    #[test]
    fn work_is_given_up_after_a_day_of_silence_or_of_refusals() {
        let mut job = job(Work::SendMail);
        let day = job.created_at + GIVEN_UP_AFTER;
        let before = day - Duration::SECOND;
        // However often it was taken by copies that stopped.
        job.attempts = u32::MAX;
        assert_eq!(job.again_at(Met::Silence, before), Some(before));
        assert_eq!(job.again_at(Met::Silence, day), None);
        // A place that answers late has answered.
        for start in [job.created_at, day] {
            let mut at = start;
            for (refusals, hours) in [(0, 0), (1, 1), (2, 6), (3, 24)] {
                job.refusals = refusals;
                at = job.again_at(Met::Refusal, at).unwrap();
                assert_eq!(at - start, Duration::hours(hours) + Duration::minutes(1));
            }
            for refusals in [4, 5, u32::MAX] {
                job.refusals = refusals;
                assert_eq!(job.again_at(Met::Refusal, at), None);
            }
        }
        assert_eq!(job.again_at(Met::Silence, before), Some(before));
    }

    #[test]
    fn what_hallkeep_does_by_itself_is_never_given_up() {
        let session = crate::SessionId::new().as_uuid();
        for work in [
            Work::EndSignInsOfSession { session },
            Work::EndSignInsToApp {
                app: AppId::new(),
                told: None,
            },
        ] {
            let mut job = job(work);
            job.refusals = 9;
            let late = job.created_at + Duration::days(9);
            assert_eq!(job.again_at(Met::Silence, late), Some(late));
            assert!(job.again_at(Met::Refusal, late).is_some_and(|at| at > late));
        }
        for work in [Work::SendRecovery { started: None }, Work::SendMail] {
            assert!(work.can_be_given_up());
        }
    }
}
