//! Work that is done after the answer, and again when it fails (ticket 11).
//!
//! It is queued in the transaction of what it follows from, so there is never one without the
//! other. The same work, by its `key`, does not wait twice. It can be done twice, when a copy of
//! the program stops between doing it and saying so.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::{
    AppId, AskedId, JobId, MembershipId, Mention, OrganizationId, PersonId, StartedBy, Storage,
};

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
    SendCode {
        code: Uuid,
        /// For somebody who signs up. Those have places of their own, so they hold up nobody who signs in.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        signs_up: bool,
    },
    /// Sends the [`crate::Mail`] that is sealed with it through the mail server of whoever runs the
    /// installation (13).
    SendMail,
    /// The same through the organization's own mail server (13). When it has none any more it goes
    /// through the installation's.
    SendOwnMail,
    /// Looks where an admin could give someone what they asked for, and makes a request there (25b). It is
    /// queued whatever the reason was that they were turned away, and nobody has looked yet.
    PassOnAsking { asked: AskedId },
    /// Tells an admin that somebody waits for access (25b). What the letter says is read when it is sent.
    TellWhoWaits { admin: MembershipId },
    /// Tells whoever asked for access what the answer is (26b). It is queued with the answer, by migration 0037
    /// when it is a yes, and read when it is sent.
    TellAnswer {
        asked: AskedId,
        member: MembershipId,
    },
    /// Holds who can open an app against what is known of the accounts there, and queues one of the next two for
    /// each who differs (33). It is of the app that the job names, and asks that app nothing.
    FindAccounts {
        /// Whose name or address is another one. Nothing that is known of an account says that.
        #[serde(default)]
        changed: Vec<MembershipId>,
    },
    /// Has somebody's account in an app be as it should (33). It does not say how that is: what is right is read
    /// when it runs.
    SettleAccount { member: MembershipId },
    /// The same for somebody who should have none, as far as is known when it is queued. It has a line of its own,
    /// so that nobody stays in because an app that takes little is busy with those who wait for an account.
    CloseAccount { member: MembershipId },
    /// Reads the whole list of an app and keeps what would be done there, for somebody to look at (33).
    ReadAccounts {
        /// The person or the agent. None when Hallkeep looks by itself, once the accounts of many were made.
        #[serde(default)]
        asked_by: Option<Uuid>,
    },
}

impl Work {
    /// Whether anybody can cause it by typing an address. Only the letter may tell whether somebody has
    /// that, and no other work and no other letter by when it is done. So these are taken by the clock,
    /// see [`Jobs::take_letters`].
    pub fn is_asked_for_by_anybody(&self) -> bool {
        matches!(self, Self::SendRecovery { .. } | Self::SendCode { .. })
    }

    /// Whether nothing may come of it at all, when it could not be done for a day. What Hallkeep does
    /// by itself is always done in the end.
    pub fn can_be_given_up(&self) -> bool {
        match self {
            Self::TellSignedOut(_)
            | Self::SendRecovery { .. }
            | Self::SendCode { .. }
            | Self::SendMail
            | Self::SendOwnMail
            | Self::TellWhoWaits { .. }
            | Self::TellAnswer { .. }
            // Whoever still wants to see it asks again.
            | Self::ReadAccounts { .. } => true,
            Self::EndSignInsToApp { .. }
            | Self::EndSignInsOfSession { .. }
            | Self::PassOnAsking { .. }
            | Self::FindAccounts { .. } => false,
            // They end by themselves after a day, since what is then to be done by hand is kept with the account.
            Self::SettleAccount { .. } | Self::CloseAccount { .. } => false,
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
    pub subject: String,
    /// What it knows the sign-in by (`sid`).
    pub sign_in: Uuid,
}

/// Whose work it is, which says who loses it when they go.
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
    /// How often it was handed over before, and nobody said whether it was taken.
    pub unsure: u32,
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
    /// Whether it sends letters through the mail server of the installation, which takes only so many at once.
    pub is_our_mail: bool,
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

/// What one copy of the program has under way, whose turn it was when, and who was slow.
#[derive(Clone, Debug)]
pub struct Doing {
    /// How many letters go through the mail server of the installation at once, whoever they are from.
    most_letters: usize,
    /// Each with when it was begun.
    lines: Vec<(Line, OffsetDateTime)>,
    /// For each share, the number of the turn in which it last got a place.
    turns: BTreeMap<String, u64>,
    turn: u64,
    /// The shares of which something was not quick, and when that was last seen. Each copy finds it out
    /// for itself, and one that starts anew knows of none.
    slow: BTreeMap<String, OffsetDateTime>,
}

impl Default for Doing {
    fn default() -> Self {
        Self::with_letters(usize::MAX)
    }
}

impl Doing {
    pub fn with_letters(most_letters: usize) -> Self {
        Self {
            most_letters,
            lines: Vec::new(),
            turns: BTreeMap::new(),
            turn: 0,
            slow: BTreeMap::new(),
        }
    }

    pub fn begins(&mut self, line: &Line, now: OffsetDateTime) {
        self.turn = self.turn.saturating_add(1);
        self.turns.insert(line.share.clone(), self.turn);
        self.lines.push((line.clone(), now));
    }

    /// `began` is what [`Doing::begins`] was told.
    pub fn ends(&mut self, line: &Line, began: OffsetDateTime, now: OffsetDateTime) {
        let is_it = |one: &(Line, OffsetDateTime)| one.0.name == line.name && one.1 == began;
        if let Some(at) = self.lines.iter().position(is_it) {
            self.lines.swap_remove(at);
        }
        self.slow.retain(|_, seen| now < *seen + SLOW_FOR);
        if is_late(line, began, now) {
            self.slow.insert(line.share.clone(), now);
        }
    }

    /// The shares that count as slow now.
    fn slow_now(&self, now: OffsetDateTime) -> BTreeSet<&str> {
        let seen = self.slow.iter().filter(|(_, seen)| now < **seen + SLOW_FOR);
        let late = self.lines.iter();
        let late = late.filter(|(line, began)| is_late(line, *began, now));
        seen.map(|(share, _)| share.as_str())
            .chain(late.map(|(line, _)| line.share.as_str()))
            .collect()
    }
}

impl Line {
    /// Whether whoever runs the installation chose the place, and no organization: the mail server that
    /// everybody's codes go through. It is what it is, and never counts as slow.
    fn is_the_installations(&self) -> bool {
        let owner = self.share.strip_prefix(&self.kind);
        owner.is_some_and(|owner| owner.trim().is_empty())
    }
}

/// Whether this has taken longer than whatever is quick.
fn is_late(line: &Line, began: OffsetDateTime, now: OffsetDateTime) -> bool {
    now >= began + QUICK && !line.is_the_installations()
}

/// What is done in this time is quick. What is not gives its place to another and goes on among the
/// slow ones. So however many organizations have an app that takes all the time it is given, each holds
/// a place of the quick ones for no longer than this, and once in [`SLOW_FOR`].
const QUICK: Duration = Duration::SECOND;
/// For how long all that goes to places of one organization counts as slow after one of them was. It
/// goes by the organization, which can make itself a new app whenever it likes.
const SLOW_FOR: Duration = Duration::HOUR;

/// How much one copy of the program does at once for those who are quick. The rest of these say how much
/// of that goes where, so that whatever is slow or silent holds up nobody else.
const QUICK_ONES: usize = 64;
/// And for those who are not. Nearly all of it is waiting for somebody to answer, which costs little.
const SLOW_ONES: usize = 128;
/// Of all together. There can be more slow ones than their places, since some were quick when they began.
const AT_ONCE: usize = 256;
/// To places that failed the last time, of whomever they are. They are among the slow ones.
const FAILING: usize = 16;
/// To places of one organization, whatever number of apps it has.
const EACH_SHARE: usize = 8;
const EACH_LINE: usize = 4;

/// Which lines to take from and how much, when this is under way. Whoever has the least goes first: a
/// kind, then an organization, then a line. Of equals it is the organization whose last turn is the
/// longest ago, so that none waits behind others that always have something, and then the line that has
/// waited longest. A line that fails goes last, and one at a time.
pub fn share_out<'a>(
    waiting: &'a [WaitingLine],
    doing: &Doing,
    now: OffsetDateTime,
) -> Vec<(&'a Line, usize)> {
    let mut numbers = Numbers {
        slow: doing.slow_now(now),
        ..Numbers::default()
    };
    let turn = |one: &WaitingLine| doing.turns.get(&one.line.share).copied();
    let free = waiting.iter();
    let free = free.map(|one| (one, turn(one), numbers.of(&one.line)));
    let mut free: Vec<(&WaitingLine, Option<u64>, Place)> = free.collect();
    let mut held = Held {
        most_letters: doing.most_letters,
        ..Held::default()
    };
    for (line, _) in &doing.lines {
        held.add(&numbers.of(line));
    }
    let mut taken: BTreeMap<&str, (&Line, usize)> = BTreeMap::new();
    for _ in doing.lines.len()..AT_ONCE {
        // Whoever has no room now has none later either, since nothing ends meanwhile.
        free.retain(|(_, _, place)| held.has_room_for(place));
        let next = free.iter().min_by_key(|(one, turn, place)| {
            let [kind, share, own] = held.by(place);
            (
                (
                    place.is_slow,
                    place.is_failing,
                    one.is_last_try,
                    kind,
                    share,
                ),
                (*turn, own, one.since),
            )
        });
        let Some((next, _, place)) = next else {
            break;
        };
        held.add(place);
        let (_, places) = taken.entry(&next.line.name).or_insert((&next.line, 0));
        *places += 1;
    }
    taken.into_values().collect()
}

/// A line as it is counted, with a number in the place of each name: thousands can wait.
struct Place {
    is_slow: bool,
    is_failing: bool,
    is_our_mail: bool,
    /// Of its kind among those who are as quick.
    kind: usize,
    share: usize,
    own: usize,
}

#[derive(Default)]
struct Numbers<'a> {
    slow: BTreeSet<&'a str>,
    kinds: BTreeMap<(&'a str, bool), usize>,
    shares: BTreeMap<&'a str, usize>,
    lines: BTreeMap<&'a str, usize>,
}

impl<'a> Numbers<'a> {
    fn of(&mut self, line: &'a Line) -> Place {
        fn number<K: Ord>(numbers: &mut BTreeMap<K, usize>, name: K) -> usize {
            let next = numbers.len();
            *numbers.entry(name).or_insert(next)
        }
        let is_slow = line.is_failing || self.slow.contains(line.share.as_str());
        Place {
            is_slow,
            is_failing: line.is_failing,
            is_our_mail: line.is_our_mail,
            kind: number(&mut self.kinds, (&line.kind, is_slow)),
            share: number(&mut self.shares, &line.share),
            own: number(&mut self.lines, &line.name),
        }
    }
}

/// How many there are of each number.
#[derive(Default)]
struct Counts(Vec<usize>);

impl Counts {
    fn of(&self, number: usize) -> usize {
        self.0.get(number).copied().unwrap_or(0)
    }

    fn add(&mut self, number: usize) {
        if self.0.len() <= number {
            self.0.resize(number + 1, 0);
        }
        if let Some(count) = self.0.get_mut(number) {
            *count += 1;
        }
    }
}

/// How many places are in use, and by whom.
#[derive(Default)]
struct Held {
    quick: usize,
    slow: usize,
    failing: usize,
    letters: usize,
    most_letters: usize,
    kinds: Counts,
    shares: Counts,
    lines: Counts,
}

impl Held {
    fn add(&mut self, place: &Place) {
        self.quick += usize::from(!place.is_slow);
        self.slow += usize::from(place.is_slow);
        self.failing += usize::from(place.is_failing);
        self.letters += usize::from(place.is_our_mail);
        self.kinds.add(place.kind);
        self.shares.add(place.share);
        self.lines.add(place.own);
    }

    /// By its kind, its share and itself.
    fn by(&self, place: &Place) -> [usize; 3] {
        [
            self.kinds.of(place.kind),
            self.shares.of(place.share),
            self.lines.of(place.own),
        ]
    }

    fn has_room_for(&self, place: &Place) -> bool {
        let [kind, share, own] = self.by(place);
        let (all, most) = if place.is_slow {
            (self.slow, SLOW_ONES)
        } else {
            (self.quick, QUICK_ONES)
        };
        let each_line = if place.is_failing { 1 } else { EACH_LINE };
        all < most
            // Half, so that a letter does not wait behind any number of apps that are told of ends.
            && kind < most / 2
            && share < EACH_SHARE
            && own < each_line
            && (!place.is_failing || self.failing < FAILING)
            && (!place.is_our_mail || self.letters < self.most_letters)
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

/// When a letter is sent again that a mail server was given and did not say that it took, from one time to
/// the next. It may have arrived, and what is wrong is often so for each that goes there, so whoever it is
/// for could get one every few minutes.
pub const SENT_AGAIN_AFTER: [Duration; 2] = [Duration::hours(2), Duration::hours(6)];

/// How long after it was queued whatever is in doubt is still asked again soon, and how seldom after that.
/// A mail server that refuses all letters of an installation is asked about 20 times in a day for each, and
/// not a hundred times, which could cost the installation its good name there.
const SOON: Duration = Duration::HOUR;
const LATER: Duration = Duration::hours(2);

/// How work came to nothing, which says whom that concerns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Met {
    /// Nobody is there, or nobody who can take anything now: whatever goes there has to wait.
    Silence,
    /// The same, and the place said for how long.
    Busy(Duration),
    /// The place answered, and does not take this one. That says nothing about any other.
    Refusal,
    /// The place answered, and its no can be about this one or about whoever sends. What is next in the line
    /// finds that out by itself, so nothing waits for it.
    Doubt,
    /// The place answered that it will never take this one, such as a letter to a mailbox that it does not
    /// have. So it is over.
    Never,
    /// It was handed over, and nobody said whether it was taken. It may be done.
    Unsure,
    /// There is no such place any more, or nothing to do there, so this one is over.
    Gone,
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
            Met::Silence | Met::Busy(_) => (now, now >= self.created_at + GIVEN_UP_AFTER),
            // The line goes on, so this one has the pause that the line has after a silence, at first.
            Met::Doubt => {
                let is_soon = now < self.created_at + SOON;
                let pause = if is_soon {
                    pause_after(self.attempts)
                } else {
                    LATER
                };
                (now + pause, now >= self.created_at + GIVEN_UP_AFTER)
            }
            Met::Refusal => {
                let before = usize::try_from(self.refusals).unwrap_or(usize::MAX);
                let pause = ASKED_AGAIN_AFTER.get(before).copied();
                (now + pause.unwrap_or(LONGEST_PAUSE), pause.is_none())
            }
            Met::Unsure => {
                let before = usize::try_from(self.unsure).unwrap_or(usize::MAX);
                let pause = SENT_AGAIN_AFTER.get(before).copied();
                (now + pause.unwrap_or(LONGEST_PAUSE), pause.is_none())
            }
            Met::Never | Met::Gone => return None,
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

    /// The same for the letters that anybody can ask for, which [`Jobs::take_jobs`] leaves alone: so many
    /// that were never tried, and so many that failed before. Those get the places that the new ones leave
    /// too, but never the other way round: one to an address that nobody has never fails, so a new one that
    /// went sooner or later by what failed would say who is known. Of those that wait it is one from each network
    /// or person in turn, and whoever had theirs goes behind all that did not.
    ///
    /// Of the new ones, `of_sign_ups` are for people who sign up, while there are others. Each kind has what the
    /// other leaves, so a flood of one never takes the places of the other.
    fn take_letters(
        &self,
        new: usize,
        of_sign_ups: usize,
        again: usize,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Job>, Self::Error>> + Send;

    /// Writes down that these are done, and which recovery links went out or may have, with those that did
    /// not come to an end: in the same statements, whatever became of each.
    fn letters_done(
        &self,
        done: &[Job],
        links: &[[u8; 32]],
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Nothing comes of this, nor of [`Jobs::job_failed`], when the job was taken again meanwhile.
    fn job_done(
        &self,
        job: &Job,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// `why` holds no secret, and says no more than whoever looks after the place may know.
    ///
    /// After a silence the whole line waits for a while, so that each job in it does not find out by
    /// itself, and never for less than the place asked for. What is too old is given up, with all in the line that is as old and was tried. A refusal
    /// is the job's own, which is tried some more times in a day and then given up; the line goes on. So it
    /// does when nobody said whether a letter was taken: that one is sent twice more at most, and only while
    /// there is room for a copy among the letters that its organization may send in a day.
    ///
    /// After a doubt the line goes on too, and only this one waits, each time longer. A mail server that
    /// refuses all that Hallkeep sends is asked with each letter, and one good letter waits behind none that
    /// is refused.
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
            is_our_mail: false,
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

    const NOW: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn nothing() -> Doing {
        Doing::default()
    }

    /// What is taken when all that is under way has just begun.
    fn share_out<'a>(waiting: &'a [WaitingLine], doing: &Doing) -> Vec<(&'a Line, usize)> {
        super::share_out(waiting, doing, NOW)
    }

    fn doing<'a>(lines: impl IntoIterator<Item = &'a Line>) -> Doing {
        let mut doing = nothing();
        for line in lines {
            doing.begins(line, NOW);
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
        assert_eq!(places(&taken, |line| line.kind == "tell"), QUICK_ONES / 2);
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
        for owner in 50..90 {
            waiting.push(waits(line("tell", owner, 0), 100));
        }
        let taken = share_out(&waiting, &nothing());
        assert_eq!(places(&taken, |line| !line.is_failing), QUICK_ONES / 2);
        assert_eq!(places(&taken, |line| line.is_failing), FAILING);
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
                doing.ends(&own, NOW, NOW);
            }
            assert_eq!(places(&share_out(&waiting, &doing), |_| true), 4);
        }
        let slow = failing(own.clone());
        let waiting = [waits(slow.clone(), 0)];
        assert_eq!(share_out(&waiting, &nothing()), [(&slow, 1)]);
        assert!(share_out(&waiting, &doing([&own])).is_empty());
        // One place less than there are leaves room for one more.
        let others: Vec<_> = (2..2 + FAILING)
            .map(|owner| failing(line("mail", owner, 0)))
            .collect();
        assert_eq!(share_out(&waiting, &doing(&others[1..])).len(), 1);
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
        assert_eq!(places(&taken, |_| true), QUICK_ONES);
        for kind in kinds {
            assert!(places(&taken, |line| line.kind == kind) >= QUICK_ONES / 3);
        }
        assert!(share_out(&[], &nothing()).is_empty());
    }

    /// Whoever they are from and however slow they are. All other work goes on.
    #[test]
    fn letters_take_no_more_places_than_they_have() {
        let ours = |kind, owner| Line {
            is_our_mail: true,
            ..line(kind, owner, 0)
        };
        let mut waiting: Vec<_> = (0..40).map(|owner| waits(ours("mail", owner), 0)).collect();
        waiting.extend((0..40).map(|owner| waits(ours("admins", owner), 0)));
        waiting.extend((0..40).map(|owner| waits(line("tell", owner, 0), 0)));
        waiting.extend((0..40).map(|owner| waits(line("own mail", owner, 0), 0)));
        let mut doing = Doing::with_letters(10);
        for (now, expected) in [(NOW, 10), (NOW + QUICK, 0)] {
            let taken = super::share_out(&waiting, &doing, now);
            assert_eq!(places(&taken, |line| line.is_our_mail), expected);
            assert!(places(&taken, |line| line.kind == "tell") >= 20);
            assert!(places(&taken, |line| line.kind == "own mail") >= 20);
            for (line, places) in taken {
                // Only the letters go on.
                for _ in 0..if line.is_our_mail { places } else { 0 } {
                    doing.begins(line, now);
                }
            }
        }
    }

    #[test]
    fn whoever_is_slow_has_only_so_many_places_too() {
        let mut waiting = Vec::new();
        for kind in ["tell", "mail", "other"] {
            waiting.extend((0..100).map(|owner| waits(line(kind, owner, 0), 0)));
        }
        let mut doing = nothing();
        for one in &waiting {
            doing.slow.insert(one.line.share.clone(), NOW);
        }
        let taken = share_out(&waiting, &doing);
        assert_eq!(places(&taken, |_| true), SLOW_ONES);
    }

    /// More organizations have something to do than there are places, and all of it is older.
    #[test]
    fn organizations_take_turns() {
        const OTHERS: usize = QUICK_ONES / 2 + 4;
        let mut waiting = Vec::new();
        for owner in 0..OTHERS {
            waiting.extend((0..20).map(|app| waits(line("tell", owner, app), 0)));
        }
        let mut doing = nothing();
        for line in share_out(&waiting, &nothing()) {
            doing.begins(line.0, NOW);
        }
        assert_eq!(doing.lines.len(), QUICK_ONES / 2);
        waiting.push(waits(line("tell", 99, 0), 100));
        // One is finished at a time, and one begun. The four that had none yet are first.
        for turn in 0..5 {
            let (first, began) = doing.lines[0].clone();
            doing.ends(&first, began, NOW);
            let taken = share_out(&waiting, &doing);
            assert_eq!(places(&taken, |_| true), 1);
            assert_eq!(taken[0].0.share == "tell 99", turn == 4, "{turn}");
            doing.begins(&taken[0].0.clone(), NOW);
        }
    }

    #[test]
    fn whoever_is_not_quick_gives_their_place_to_another() {
        let waiting: Vec<_> = (0..500)
            .map(|owner| waits(line("tell", owner, 0), 0))
            .collect();
        let mut doing = nothing();
        let begin = |doing: &mut Doing, now| {
            let taken = super::share_out(&waiting, doing, now);
            for (line, places) in &taken {
                for _ in 0..*places {
                    doing.begins(line, now);
                }
            }
            places(&taken, |_| true)
        };
        assert_eq!(begin(&mut doing, NOW), QUICK_ONES / 2);
        let before = NOW + QUICK - Duration::MILLISECOND;
        assert_eq!(begin(&mut doing, before), 0);
        // They go on, now with the slow ones, and whoever waits is served all the same.
        let mut now = NOW + QUICK;
        assert!(begin(&mut doing, now) >= QUICK_ONES / 2);
        for _ in 0..10 {
            now += QUICK;
            begin(&mut doing, now);
        }
        // But not without an end.
        assert_eq!(doing.lines.len(), AT_ONCE);
    }

    #[test]
    fn an_organization_with_something_slow_waits_with_the_slow_for_an_hour() {
        let own = line("tell", 1, 0);
        let is_slow = |doing: &Doing, now| doing.slow_now(now).contains("tell 1");
        let mut doing = nothing();
        doing.begins(&own, NOW);
        let almost = NOW + QUICK - Duration::MILLISECOND;
        assert!(!is_slow(&doing, almost));
        assert!(is_slow(&doing, NOW + QUICK));
        // Whoever was quick after all is not remembered.
        let mut quick = doing.clone();
        quick.ends(&own, NOW, almost);
        assert!(quick.lines.is_empty());
        assert!(!is_slow(&quick, NOW + QUICK));

        let ended = NOW + QUICK;
        doing.ends(&own, NOW, ended);
        assert!(doing.lines.is_empty());
        assert!(is_slow(&doing, ended + SLOW_FOR - Duration::SECOND));
        assert!(!is_slow(&doing, ended + SLOW_FOR));
        // All of its apps, also one that it has just made, wait for each other and for nobody quick.
        let now = ended + Duration::SECOND;
        let mut waiting: Vec<_> = (1..9).map(|app| waits(line("tell", 1, app), 0)).collect();
        waiting.extend((2..99).map(|owner| waits(line("tell", owner, 0), 100)));
        let taken = super::share_out(&waiting, &doing, now);
        assert_eq!(
            places(&taken, |line| line.share != "tell 1"),
            QUICK_ONES / 2
        );
        assert_eq!(places(&taken, |line| line.share == "tell 1"), EACH_SHARE);
        // And it is forgotten in the end.
        let later = ended + SLOW_FOR;
        doing.begins(&own, later);
        doing.ends(&own, later, later);
        assert!(doing.slow.is_empty());
    }

    #[test]
    fn what_ends_is_the_one_that_was_begun_then() {
        let (one, other) = (line("tell", 1, 0), line("tell", 2, 0));
        let before = NOW - Duration::SECOND;
        let mut doing = nothing();
        // Another at the same time, and the same at another time.
        doing.begins(&other, NOW);
        doing.begins(&one, before);
        doing.begins(&one, NOW);
        doing.ends(&one, NOW, NOW);
        assert_eq!(doing.lines, [(other, NOW), (one, before)]);
    }

    #[test]
    fn who_is_slow_stays_so_when_others_end() {
        let (slow, quick) = (line("tell", 1, 0), line("tell", 2, 0));
        let mut doing = nothing();
        doing.ends(&slow, NOW - QUICK, NOW);
        let later = NOW + Duration::SECOND;
        doing.ends(&quick, later, later);
        assert!(doing.slow_now(later).contains("tell 1"));
        let forgotten = NOW + SLOW_FOR;
        doing.ends(&quick, forgotten, forgotten);
        assert!(doing.slow.is_empty());
    }

    /// What everybody's codes go through does not wait with the servers that organizations chose.
    #[test]
    fn the_installations_own_mail_server_never_counts_as_slow() {
        let own = Line {
            name: "send_mail 0193e0a2".to_owned(),
            kind: "send_mail".to_owned(),
            share: "send_mail ".to_owned(),
            is_failing: false,
            is_our_mail: false,
        };
        let mut doing = nothing();
        doing.begins(&own, NOW);
        let later = NOW + Duration::MINUTE;
        assert!(doing.slow_now(later).is_empty());
        doing.ends(&own, NOW, later);
        assert!(doing.slow_now(later).is_empty());
    }

    /// How long an app that answers at once waits when so many other organizations each have more to do than
    /// can be done, all of it older. Each of their apps takes nearly all the time that it is given.
    fn wait_behind(others: usize, apps: usize, is_known: bool) -> Duration {
        let mut waiting: Vec<_> = (0..others)
            .flat_map(|owner| (0..apps).map(move |app| waits(line("tell", owner, app), 0)))
            .collect();
        waiting.push(waits(line("tell", others, 0), 1));
        let mut doing = nothing();
        if is_known {
            for one in &waiting[..others * apps] {
                doing.slow.insert(one.line.share.clone(), NOW);
            }
        }
        let mut now = NOW;
        loop {
            for (line, began) in doing.lines.clone() {
                if now >= began + Duration::seconds(10) {
                    doing.ends(&line, began, now);
                }
            }
            for (line, places) in super::share_out(&waiting, &doing, now) {
                if line == &waiting[others * apps].line {
                    return now - NOW;
                }
                for _ in 0..places {
                    doing.begins(line, now);
                }
            }
            now += Duration::SECOND;
            assert!(now < NOW + Duration::DAY, "it never has its turn");
        }
    }

    #[test]
    fn slow_apps_of_many_organizations_hold_up_no_other() {
        for (others, apps, first, then) in [
            (20, 1, 0, 0),
            (20, 20, 1, 0),
            (200, 1, 6, 0),
            (200, 20, 9, 0),
        ] {
            let waits = |is_known| wait_behind(others, apps, is_known).whole_seconds();
            let told = (waits(false), waits(true));
            assert!(
                told.0 <= first && told.1 <= then,
                "{others} {apps}: {told:?}"
            );
        }
    }

    /// What was never tried and is too old to wait goes to a silent place behind all others.
    #[test]
    fn a_last_try_takes_no_turn_from_a_place_that_is_asked_again() {
        let last = |owner| WaitingLine {
            is_last_try: true,
            ..waits(failing(line("tell", owner, 0)), 0)
        };
        let mut waiting: Vec<_> = (0..40).map(last).collect();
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
        assert_eq!(taken.len(), QUICK_ONES / 2);
        assert!((8..40).all(|owner| places(&taken, |one| *one == line("tell", owner, 0)) == 1));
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
            unsure: 0,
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
        assert_eq!(job.again_at(Met::Gone, before), None);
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
    fn whatever_is_in_doubt_waits_for_itself_and_is_given_up_after_a_day() {
        let mut job = job(Work::SendMail);
        let start = job.created_at;
        let hour = start + Duration::HOUR;
        let day = start + GIVEN_UP_AFTER;
        for (attempts, seconds) in [(1, 10), (2, 30), (4, 270), (u32::MAX, 900)] {
            job.attempts = attempts;
            let before = hour - Duration::SECOND;
            let again = before + Duration::seconds(seconds);
            assert_eq!(job.again_at(Met::Doubt, before), Some(again));
            let last = day - Duration::SECOND;
            for at in [hour, last] {
                assert_eq!(job.again_at(Met::Doubt, at), Some(at + Duration::hours(2)));
            }
            assert_eq!(job.again_at(Met::Doubt, day), None);
        }
        // From when it was queued to when it is given up.
        job.attempts = 1;
        let mut at = start;
        while let Some(again) = job.again_at(Met::Doubt, at) {
            job.attempts += 1;
            assert!(job.attempts < 1_000, "it is never given up");
            at = again;
        }
        assert_eq!(job.attempts, 21);
        assert_eq!(job.again_at(Met::Never, start), None);
    }

    #[test]
    fn a_letter_that_may_have_arrived_is_sent_twice_more_hours_apart() {
        let mut job = job(Work::SendMail);
        // However late, and whatever else went wrong with it.
        job.refusals = u32::MAX;
        let late = job.created_at + Duration::days(9);
        for (unsure, again) in [
            (0, Some(late + Duration::hours(2))),
            (1, Some(late + Duration::hours(6))),
            (2, None),
            (u32::MAX, None),
        ] {
            job.unsure = unsure;
            assert_eq!(job.again_at(Met::Unsure, late), again, "{unsure}");
        }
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
