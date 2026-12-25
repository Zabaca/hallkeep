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

use crate::{AppId, JobId, Mention, OrganizationId, PersonId, Storage};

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
    SendRecovery,
    /// Sends the [`crate::Mail`] that is sealed with it (13).
    SendMail,
}

impl Work {
    /// Whether nothing may come of it at all, when it could not be done for a day. What Hallkeep does
    /// by itself is always done in the end.
    pub fn can_be_given_up(&self) -> bool {
        match self {
            Self::TellSignedOut(_) | Self::SendRecovery | Self::SendMail => true,
            Self::EndSignInsToApp { .. } | Self::EndSignInsOfSession { .. } => false,
        }
    }
}

/// Which app is told of an end, and where. The app can be removed before it is told, and its
/// connection with it, so nothing of this is looked up then.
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
    /// Whether what was last sent there failed.
    pub is_failing: bool,
}

/// A line in which something can be done now, and since when.
#[derive(Clone, Debug)]
pub struct WaitingLine {
    pub line: Line,
    pub since: OffsetDateTime,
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

/// Which lines to take from and how much, when this is under way. Whoever has the least goes first:
/// a kind, then an organization, then a line, and of equals the one that has waited longest. A line
/// that fails goes last, and one at a time.
pub fn share_out<'a>(waiting: &'a [WaitingLine], doing: &[&Line]) -> Vec<(&'a Line, usize)> {
    let mut held = Held::default();
    for line in doing {
        held.add(line);
    }
    let mut taken: BTreeMap<&str, (&Line, usize)> = BTreeMap::new();
    while held.all < AT_ONCE {
        let free = waiting.iter().filter(|one| held.has_room_for(&one.line));
        let Some(next) = free.min_by_key(|one| (held.of(&one.line), one.since)) else {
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
    all: usize,
    failing: usize,
    kinds: BTreeMap<String, usize>,
    shares: BTreeMap<String, usize>,
    lines: BTreeMap<String, usize>,
}

impl Held {
    fn add(&mut self, line: &Line) {
        self.all += 1;
        self.failing += usize::from(line.is_failing);
        for (held, by) in [
            (&mut self.kinds, &line.kind),
            (&mut self.shares, &line.share),
            (&mut self.lines, &line.name),
        ] {
            *held.entry(by.clone()).or_default() += 1;
        }
    }

    /// In the order in which it counts who goes first.
    fn of(&self, line: &Line) -> (bool, [usize; 3]) {
        let count = |held: &BTreeMap<String, usize>, by| held.get(by).copied().unwrap_or(0);
        let held = [
            count(&self.kinds, &line.kind),
            count(&self.shares, &line.share),
            count(&self.lines, &line.name),
        ];
        (line.is_failing, held)
    }

    fn has_room_for(&self, line: &Line) -> bool {
        let (is_failing, [kind, share, own]) = self.of(line);
        let each_line = if is_failing { 1 } else { EACH_LINE };
        kind < EACH_KIND
            && share < EACH_SHARE
            && own < each_line
            && (!is_failing || self.failing < FAILING)
    }
}

/// How long after the first failure it is tried again. Each pause is three times the one before.
const FIRST_PAUSE: Duration = Duration::seconds(10);
const LONGEST_PAUSE: Duration = Duration::hours(3);
/// How old work can get. An app that was away for a day has forgotten its sign-ins, or never comes
/// back.
pub const GIVEN_UP_AFTER: Duration = Duration::days(1);

/// How long to wait when something has failed this many times.
pub fn pause_after(failures: u32) -> Duration {
    let times = 3_i32.checked_pow(failures.saturating_sub(1));
    let pause = times.map_or(LONGEST_PAUSE, |times| FIRST_PAUSE * times);
    pause.min(LONGEST_PAUSE)
}

impl Job {
    /// When to try it again after it has failed. None when that would be too late.
    pub fn again_at(&self, now: OffsetDateTime) -> Option<OffsetDateTime> {
        let at = now + pause_after(self.attempts);
        let in_time = at <= self.created_at + GIVEN_UP_AFTER;
        (in_time || !self.work.can_be_given_up()).then_some(at)
    }
}

/// What came of saying that a job failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotDoneYet {
    /// None when it was given up.
    pub again_at: Option<OffsetDateTime>,
    /// Since when nothing that goes to the same place gets there.
    pub since: OffsetDateTime,
}

pub trait Jobs: Storage {
    /// Takes work whose time has come, so that no other copy of the program does it for two minutes.
    /// `doing` says what this copy has not finished. How much is taken from where, [`share_out`]
    /// says.
    fn take_jobs(
        &self,
        doing: &[&Line],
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
    /// The whole line waits for a while, so that each job in it does not find out by itself. What is
    /// too old is given up, with all in the line that is as old. That an app cannot be told that
    /// people signed out is in the log of the organization that it belongs to as soon as a second try
    /// has failed. When it is given up, it is also in the log of each organization whose people they
    /// were.
    ///
    /// None when the job was taken again meanwhile.
    fn job_failed(
        &self,
        job: &Job,
        why: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Option<NotDoneYet>, Self::Error>> + Send;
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
        WaitingLine { line, since }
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
        let taken = share_out(&waiting, &[]);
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
        let taken = share_out(&waiting, &[]);
        assert_eq!(places(&taken, |line| line.kind == "tell"), EACH_KIND);
        assert_eq!(places(&taken, |line| line.kind == "mail"), EACH_LINE);
    }

    #[test]
    fn what_fails_goes_last_and_one_at_a_time() {
        let mut waiting: Vec<_> = (0..40)
            .map(|owner| waits(failing(line("tell", owner, 0)), 0))
            .collect();
        let taken = share_out(&waiting, &[]);
        assert_eq!(taken.len(), FAILING);
        assert!(taken.iter().all(|(_, places)| *places == 1));
        for owner in 50..70 {
            waiting.push(waits(line("tell", owner, 0), 100));
        }
        let taken = share_out(&waiting, &[]);
        assert_eq!(places(&taken, |line| !line.is_failing), EACH_KIND);
    }

    #[test]
    fn what_is_under_way_counts() {
        let own = line("tell", 1, 0);
        let waiting = [waits(own.clone(), 0)];
        for (doing, expected) in [(0, 4), (1, 3), (3, 1), (4, 0), (5, 0)] {
            let doing = vec![&own; doing];
            let taken = share_out(&waiting, &doing);
            assert_eq!(places(&taken, |_| true), expected, "{doing:?}");
        }
        let slow = failing(own.clone());
        let waiting = [waits(slow.clone(), 0)];
        assert_eq!(share_out(&waiting, &[]), [(&slow, 1)]);
        assert!(share_out(&waiting, &[&own]).is_empty());
        // Seven that fail leave room for one more, and eight for none.
        let others: Vec<_> = (2..10)
            .map(|owner| failing(line("mail", owner, 0)))
            .collect();
        let others: Vec<_> = others.iter().collect();
        assert_eq!(share_out(&waiting, &others[..7]).len(), 1);
        assert_eq!(share_out(&waiting, &others).len(), 0);
    }

    #[test]
    fn no_more_is_taken_than_there_are_places() {
        let kinds = ["tell", "mail", "letter"];
        let mut waiting = Vec::new();
        for kind in kinds {
            waiting.extend((0..40).map(|owner| waits(line(kind, owner, 0), 0)));
        }
        let taken = share_out(&waiting, &[]);
        assert_eq!(places(&taken, |_| true), AT_ONCE);
        for kind in kinds {
            assert!(places(&taken, |line| line.kind == kind) >= AT_ONCE / 3);
        }
        assert!(share_out(&[], &[]).is_empty());
    }

    #[test]
    fn of_equals_the_one_that_waited_longest_goes_first() {
        let waiting: Vec<_> = (0..40)
            .map(|owner| waits(line("tell", owner, 0), 40 - i64::try_from(owner).unwrap()))
            .collect();
        let taken = share_out(&waiting, &[]);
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
            created_at: OffsetDateTime::UNIX_EPOCH,
            line: line("mail", 0, 0),
        }
    }

    #[test]
    fn pauses_grow_until_a_day_has_passed() {
        let mut job = job(Work::SendMail);
        let created_at = job.created_at;
        let (mut now, mut pauses) = (created_at, Vec::new());
        loop {
            job.attempts += 1;
            let Some(at) = job.again_at(now) else {
                break;
            };
            pauses.push((at - now).whole_seconds());
            now = at;
        }
        let hours_3 = 3 * 60 * 60;
        assert_eq!(pauses[..7], [10, 30, 90, 270, 810, 2430, 7290]);
        assert!(pauses[7..].iter().all(|pause| *pause == hours_3));
        let day = Duration::days(1);
        assert!(now <= created_at + day && now > created_at + day - LONGEST_PAUSE);
        // However often it was taken by copies that stopped.
        job.attempts = u32::MAX;
        assert_eq!(job.again_at(created_at), Some(created_at + LONGEST_PAUSE));
        assert_eq!(job.again_at(created_at + day), None);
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
            let job = job(work);
            let late = job.created_at + Duration::days(9);
            assert_eq!(job.again_at(late), Some(late + FIRST_PAUSE));
        }
        for work in [Work::SendRecovery, Work::SendMail] {
            assert!(work.can_be_given_up());
        }
    }
}
