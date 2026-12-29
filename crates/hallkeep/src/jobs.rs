//! Does the work that waits, beside whatever else the program does.
//!
//! Several copies of the program can run. The database gives each job to one of them, for two minutes.
//! A copy that stops in the middle has then lost it, and another does it again. So a job is done at
//! least once, and twice only if its copy stopped after doing it and before saying so.
//!
//! What goes to the same place is one line, and the places of this copy are shared out among lines,
//! organizations and kinds of work ([`hallkeep_core::share_out`]). So a place that never answers, or
//! an organization with a hundred of them, holds up nobody else.
//!
//! The letters that anybody can ask for are not among them: see [`beat`].

use std::collections::{HashMap, VecDeque};
use std::fmt::Display;
use std::sync::Arc;
use std::time::{Duration, Instant};

use hallkeep_core::provisioning::{OwnConnection, State, Stopped};
use hallkeep_core::{Doing, Job, Jobs, Met, PassesOn, SessionId, Whose, Work};
use hallkeep_keys::{KeyRing, Keys, KeysNow};
use hallkeep_store::Store;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::task::{Id, JoinError, JoinSet};
use tokio::time::{sleep, timeout};

use crate::mail::{Mailer, NotSent};
use crate::outgoing::Outgoing;
use crate::provisioning::{Accounts, Readings};

mod asking;
pub mod beat;
mod codes;
pub mod letters;
mod recovery;
mod sign_out;

/// How soon work begins that is queued while there is nothing else to do.
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// Less than the two minutes for which a job is this copy's.
const LONGEST: Duration = Duration::from_secs(110);
/// What reads the accounts in an app can take longer, since some send a list of thousands by the dozen. It is held
/// on to while it is under way.
#[derive(Clone, Copy)]
struct Pace {
    holds_every: Duration,
    /// After this long without a word from the database, another copy may have it.
    lost_after: Duration,
    /// Whoever takes longer is too slow for all of it.
    longest: Duration,
}

const PACE: Pace = Pace {
    holds_every: Duration::from_secs(30),
    lost_after: LONGEST,
    longest: Duration::from_secs(10 * 60),
};
/// How long the end waits for what is still under way, such as for the mail server's word on a letter.
const LAST_WORK: Duration = Duration::from_secs(2);
/// How often it is seen whether something that was counted is to be written down.
const NOTES_EVERY: Duration = Duration::from_secs(10);
/// For how long what goes wrong at one place is counted into one line of the log.
const COUNTED_FOR: Duration = Duration::from_secs(60 * 60);

/// Why work could not be done, for whoever looks after the place it goes to. It holds no secret and
/// names nobody.
#[derive(Debug)]
pub struct NotDone {
    pub met: Met,
    pub why: String,
}

impl NotDone {
    /// Nothing else that goes there could be done now either, so all of it waits.
    pub fn silence(why: impl Display) -> Self {
        Self {
            met: Met::Silence,
            why: why.to_string(),
        }
    }

    /// The same, and the place said for how long.
    pub fn busy(why: impl Display, wait: Duration) -> Self {
        let wait = time::Duration::try_from(wait).unwrap_or(time::Duration::DAY);
        Self {
            met: Met::Busy(wait),
            why: why.to_string(),
        }
    }

    /// The place answered that it does not take this one.
    pub fn refusal(why: impl Display) -> Self {
        Self {
            met: Met::Refusal,
            why: why.to_string(),
        }
    }

    /// The place answered that it will never take this one.
    pub fn never(why: impl Display) -> Self {
        Self {
            met: Met::Never,
            why: why.to_string(),
        }
    }

    /// The place answered with a no that can be about this one or about whoever sends.
    pub fn doubt(why: impl Display) -> Self {
        Self {
            met: Met::Doubt,
            why: why.to_string(),
        }
    }

    /// It was handed over, and nobody said whether it was taken.
    pub fn unsure(why: impl Display) -> Self {
        Self {
            met: Met::Unsure,
            why: why.to_string(),
        }
    }

    /// It is over: where it was to go is there no more, or nobody needs it.
    pub fn gone(why: impl Display) -> Self {
        Self {
            met: Met::Gone,
            why: why.to_string(),
        }
    }
}

/// A letter to somebody whom the mail server does not know is over. One that is refused otherwise, for good,
/// is asked about a few times more, since that can be put right there. One that it did not say it took may have
/// gone, and some answers do not say whom they are about. Anything else is about all that go there.
impl From<NotSent> for NotDone {
    fn from(why: NotSent) -> Self {
        if why.is_final() {
            Self::never(why)
        } else if why.is_refusal() {
            Self::refusal(why)
        } else if why.is_in_doubt() {
            Self::doubt(why)
        } else if why == NotSent::NotConfirmed {
            Self::unsure(why)
        } else {
            Self::silence(why)
        }
    }
}

/// What there is to do it with.
#[allow(dead_code, reason = "tickets 12 and 13 use the rest")]
pub struct With {
    pub store: Store,
    pub ring: Arc<KeyRing>,
    pub keys: KeysNow,
    pub mailer: Mailer,
    pub outgoing: Outgoing,
    pub readings: Readings,
}

/// How many letters go through the mail server of the installation at once, and what for. It is said
/// beforehand and does not change. If one had to wait until others end, whoever has an address here would
/// hear from when their own code comes whether others were written to. The same is true if it followed from
/// what the mail server answers, which only letters to somebody meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Places {
    /// For the letters that go by the clock: codes and recovery links.
    by_clock: usize,
    /// For all others: invitations, and letters to admins.
    others: usize,
}

/// One in so many places of a moment is for letters that failed before.
const ONE_IN: usize = 10;

impl Places {
    pub fn of(at_once: usize) -> Self {
        let others = (at_once / 5).max(1);
        Self {
            by_clock: at_once.saturating_sub(others).max(1),
            others,
        }
    }

    fn all(self) -> usize {
        self.by_clock + self.others
    }

    /// How many letters go at this moment that were never tried, and how many that failed before. A letter
    /// can take two seconds, so half of the places are used at each. Where that is less than ten, the second
    /// kind has its place not at every moment.
    fn at(self, beat: u64) -> (usize, usize) {
        let all = (self.by_clock / 2).max(1);
        let until = |beat: usize| all.saturating_mul(beat) / ONE_IN;
        let beat = usize::try_from(beat).unwrap_or_default() % ONE_IN;
        let again = until(beat + 1) - until(beat);
        (all - again, again)
    }

    /// How many of the new ones are for people who sign up, while others wait: a quarter. Whoever is known here and
    /// has asked for a code to sign in with has the other places, however many strangers sign up.
    fn of_sign_ups(new: usize, beat: u64) -> usize {
        let beat = usize::try_from(beat % 4).unwrap_or_default();
        let until = |beat: usize| new.saturating_mul(beat) / 4;
        until(beat + 1) - until(beat)
    }
}

/// What this copy has begun and not finished.
struct UnderWay {
    /// Each with when it was begun.
    jobs: HashMap<Id, (Job, OffsetDateTime)>,
    doing: Doing,
}

/// What goes wrong at one place, such as an app that takes none of a hundred thousand ends. The first is in
/// the log at once, and how many there were after it when the hour is over.
#[derive(Default)]
struct Told {
    /// By the line that it was in, and whether it was given up.
    of: HashMap<(String, bool), Hour>,
}

struct Hour {
    began: Instant,
    after_the_first: u32,
    job: Job,
}

impl Told {
    /// Whether this is the first, which is to be told. Any other is counted.
    fn is_first(&mut self, job: &Job, given_up: bool, now: Instant) -> bool {
        // Each letter that anybody can ask for has a line of its own, and all go to the same mail server.
        let place = if job.work.is_asked_for_by_anybody() {
            &job.line.share
        } else {
            &job.line.name
        };
        let key = (place.clone(), given_up);
        if let Some(hour) = self.of.get_mut(&key) {
            hour.after_the_first = hour.after_the_first.saturating_add(1);
            return false;
        }
        let hour = Hour {
            began: now,
            after_the_first: 0,
            job: job.clone(),
        };
        self.of.insert(key, hour);
        true
    }

    /// How many more there were in each hour that is over, after which first one, and whether they were
    /// given up.
    fn take_over(&mut self, now: Instant) -> Vec<(Job, bool, u32)> {
        let is_over = |hour: &Hour| now.duration_since(hour.began) >= COUNTED_FOR;
        let over = self.of.extract_if(|_, hour| is_over(hour));
        let over = over.map(|((_, given_up), hour)| (hour.job, given_up, hour.after_the_first));
        over.filter(|(_, _, count)| *count > 0).collect()
    }

    fn say_what_was_counted(&mut self) {
        for (first, given_up, count) in self.take_over(Instant::now()) {
            let (what, app) = what(&first.work);
            let (first, kind) = (first.id.to_string(), &first.line.kind);
            if given_up {
                tracing::error!(first, kind, app, count, "{what}, and more were given up.");
            } else {
                tracing::warn!(first, kind, app, count, "{what}, and more are tried again.");
            }
        }
    }
}

/// Writes down what was counted, here and in the logs of the organizations.
async fn note(store: &Store, told: &mut Told) {
    told.say_what_was_counted();
    if let Err(error) = store.note_given_up(OffsetDateTime::now_utc()).await {
        tracing::error!(code = error.code(), "{error}");
    }
}

/// All work but the letters that go by the clock.
pub struct Others {
    with: Arc<With>,
    tasks: JoinSet<Result<(), NotDone>>,
    under_way: UnderWay,
    /// What came of those that are not written down yet. The end can come in the middle of it.
    ended: VecDeque<(Job, Result<(), NotDone>)>,
    told: Told,
}

impl Others {
    pub fn new(with: Arc<With>, places: Places) -> Self {
        Self {
            with,
            tasks: JoinSet::new(),
            under_way: UnderWay {
                jobs: HashMap::new(),
                doing: Doing::with_letters(places.others),
            },
            ended: VecDeque::new(),
            told: Told::default(),
        }
    }

    pub async fn keep_doing(&mut self) {
        let mut noted: Option<Instant> = None;
        loop {
            if noted.is_none_or(|noted| noted.elapsed() >= NOTES_EVERY) {
                note(&self.with.store, &mut self.told).await;
                noted = Some(Instant::now());
            }
            for job in take(&self.with, &self.under_way.doing).await {
                let (with, own) = (self.with.clone(), job.clone());
                let task = self.tasks.spawn(async move { do_one(&with, &own).await });
                let now = OffsetDateTime::now_utc();
                self.under_way.doing.begins(&job.line, now);
                self.under_way.jobs.insert(task.id(), (job, now));
            }
            tokio::select! {
                Some(one) = self.tasks.join_next_with_id() => self.note_end(one),
                () = sleep(LOOKS_EVERY) => {}
            }
            // Those that ended with it, so that the database is asked once for all of them.
            while let Some(one) = self.tasks.try_join_next_with_id() {
                self.note_end(one);
            }
            self.write_down().await;
        }
    }

    /// For the end: nothing is done a second time, such as a letter to an admin, because it was not written down
    /// that it was done.
    pub async fn write_down_what_was_done(&mut self) {
        let last = async {
            while let Some(one) = self.tasks.join_next_with_id().await {
                self.note_end(one);
            }
        };
        let _ = timeout(LAST_WORK, last).await;
        self.write_down().await;
    }

    fn note_end(&mut self, one: Result<(Id, Result<(), NotDone>), JoinError>) {
        let (id, done) = one.unwrap_or_else(|error| (error.id(), Err(ended::by_a_fault())));
        if let Some((job, began)) = self.under_way.jobs.remove(&id) {
            let now = OffsetDateTime::now_utc();
            self.under_way.doing.ends(&job.line, began, now);
            self.ended.push_back((job, done));
        }
    }

    /// When it cannot be said what came of one, the job comes back by itself in two minutes.
    async fn write_down(&mut self) {
        while let Some((job, done)) = self.ended.front() {
            let (store, now) = (&self.with.store, OffsetDateTime::now_utc());
            match done {
                Ok(()) => {
                    if let Err(error) = store.job_done(job, now).await {
                        tracing::error!(code = error.code(), "{error}");
                    }
                }
                Err(why) => say_failed(store, job, why, now, &mut self.told).await,
            }
            self.ended.pop_front();
        }
    }
}

/// Nothing while this copy has no signing keys to use, as one that started before setup has none for some seconds.
/// It could tell no app anything, and would only use up what another copy can do.
fn can_work(with: &With) -> bool {
    Keys::now(&with.keys, OffsetDateTime::now_utc()).is_ok()
}

async fn take(with: &With, doing: &Doing) -> Vec<Job> {
    if !can_work(with) {
        return Vec::new();
    }
    let taken = with.store.take_jobs(doing, OffsetDateTime::now_utc()).await;
    taken.unwrap_or_else(|error| {
        tracing::error!(code = error.code(), "{error}");
        Vec::new()
    })
}

/// What looks after the accounts in an app.
async fn look_after(with: &With, job: &Job) -> Result<(), NotDone> {
    let (Some(app), Whose::Organization(owner)) = (job.app, job.whose) else {
        return Err(NotDone::silence("It does not say in which app."));
    };
    let accounts = Accounts {
        store: &with.store,
        ring: &with.ring,
        sends: &with.outgoing,
        readings: &with.readings,
        owner,
        app,
    };
    let asked_with = accounts.connection().await?;
    let work = async {
        match &job.work {
            Work::FindAccounts { changed } => accounts.find(job, changed).await,
            Work::SettleAccount { member } => accounts.settle(job, *member, true).await,
            Work::CloseAccount { member } => accounts.settle(job, *member, false).await,
            Work::ReadAccounts { asked_by } => accounts.read(job, *asked_by).await,
            _ => Err(NotDone::silence("It is about no account.")),
        }
    };
    match hold(&with.store, job, PACE, work).await {
        Ok(done) => done,
        Err(LetGo::Lost) => Err(ended::too_late()),
        Err(LetGo::TooLong) => {
            // One that is looked after does not need its whole list for each account.
            let is_list = |with: &OwnConnection| {
                with.state == State::On && matches!(job.work, Work::ReadAccounts { .. })
            };
            if let Some(asked_with) = asked_with.filter(|with| !is_list(with)) {
                accounts.stop(&asked_with, Stopped::TooSlow).await?;
            }
            Err(NotDone::silence(
                "The app takes longer to answer than there is time for.",
            ))
        }
    }
}

/// Why work on a job was given up in the middle of it.
#[derive(Debug, PartialEq, Eq)]
enum LetGo {
    /// It is another copy's by now, or that cannot be told.
    Lost,
    TooLong,
}

/// Holds on to a job until the work is done.
async fn hold<T>(
    store: &Store,
    job: &Job,
    pace: Pace,
    work: impl Future<Output = T>,
) -> Result<T, LetGo> {
    let hold_on = async || {
        loop {
            sleep(pace.holds_every).await;
            match store.hold_job(job, OffsetDateTime::now_utc()).await {
                Ok(held) => return held,
                Err(error) => tracing::warn!(code = error.code(), "{error}"),
            }
        }
    };
    let until_lost = async { while let Ok(true) = timeout(pace.lost_after, hold_on()).await {} };
    tokio::select! {
        done = work => Ok(done),
        () = until_lost => Err(LetGo::Lost),
        () = sleep(pace.longest) => Err(LetGo::TooLong),
    }
}

async fn do_one(with: &With, job: &Job) -> Result<(), NotDone> {
    if matches!(
        job.work,
        Work::FindAccounts { .. }
            | Work::SettleAccount { .. }
            | Work::CloseAccount { .. }
            | Work::ReadAccounts { .. }
    ) {
        return look_after(with, job).await;
    }
    let done = async {
        match (&job.work, job.whose) {
            (Work::TellSignedOut(end), _) => sign_out::tell(with, end).await,
            (Work::EndSignInsToApp { app, told }, Whose::Organization(id)) => {
                let ended = with.store.end_sign_ins_to_app(id, *app, told.as_ref());
                ended.await.map_err(NotDone::silence)
            }
            (Work::EndSignInsOfSession { session }, Whose::Person(person)) => {
                let session = SessionId::from_uuid(*session);
                let ended = with.store.end_sign_ins_of_session(person, session);
                ended.await.map_err(NotDone::silence)
            }
            (Work::EndSignInsToApp { .. } | Work::EndSignInsOfSession { .. }, _) => {
                Err(NotDone::silence("It does not say whose sign-ins ended."))
            }
            (Work::PassOnAsking { asked }, Whose::Person(person)) => {
                let now = OffsetDateTime::now_utc();
                let passed_on = with.store.pass_on_asking(person, *asked, now);
                passed_on.await.map_err(NotDone::silence)
            }
            (Work::PassOnAsking { .. }, _) => Err(NotDone::silence("It does not say who asked.")),
            (Work::TellWhoWaits { admin }, Whose::Organization(id)) => {
                asking::tell(with, id, *admin).await
            }
            (Work::TellWhoWaits { .. }, _) => {
                Err(NotDone::silence("It does not say where somebody waits."))
            }
            (Work::TellAnswer { asked, member }, Whose::Organization(id)) => {
                asking::tell_answer(with, id, *member, *asked).await
            }
            (Work::TellAnswer { .. }, _) => {
                Err(NotDone::silence("It does not say where it was answered."))
            }
            (Work::SendRecovery { .. } | Work::SendCode { .. }, _) => {
                Err(NotDone::silence("It is taken by the clock."))
            }
            (
                Work::FindAccounts { .. }
                | Work::SettleAccount { .. }
                | Work::CloseAccount { .. }
                | Work::ReadAccounts { .. },
                _,
            ) => Err(NotDone::silence("It is held on to.")),
            (Work::SendMail, _) => letters::send(with, job).await,
            (Work::SendOwnMail, Whose::Organization(id)) => letters::send_own(with, job, id).await,
            (Work::SendOwnMail, _) => Err(NotDone::silence("It does not say whose letter it is.")),
        }
    };
    timeout(LONGEST, done)
        .await
        .map_err(|_| ended::too_late())?
}

/// How work ends that did not come to an end by itself.
mod ended {
    use super::NotDone;

    pub fn too_late() -> NotDone {
        NotDone::silence("It took nearly two minutes, and was stopped.")
    }

    pub fn by_a_fault() -> NotDone {
        NotDone::silence("Something went wrong in Hallkeep while it did this. Its log says more.")
    }
}

async fn say_failed(
    store: &Store,
    job: &Job,
    NotDone { met, why }: &NotDone,
    now: OffsetDateTime,
    told: &mut Told,
) {
    let not_done = match store.job_failed(job, *met, why, now).await {
        Ok(Some(not_done)) => not_done,
        // Another copy has it, and will say what comes of it.
        Ok(None) => return,
        Err(error) => {
            tracing::error!(code = error.code(), "{error}");
            return;
        }
    };
    let given_up = not_done.again_at.is_none();
    if !told.is_first(job, given_up, Instant::now()) {
        return;
    }
    let since = not_done.since.format(&Rfc3339).unwrap_or_default();
    let (what, app) = what(&job.work);
    let (id, kind) = (job.id.to_string(), &job.line.kind);
    if given_up {
        tracing::error!(id, kind, app, since, "{what}, and it was given up. {why}");
    } else {
        tracing::warn!(id, kind, app, since, "{what}, and it is tried again. {why}");
    }
}

/// What could not be done, and for which app.
fn what(work: &Work) -> (&'static str, Option<&str>) {
    match work {
        Work::TellSignedOut(end) => (
            "An app could not be told that someone signed out",
            Some(&end.told.app.name),
        ),
        Work::EndSignInsToApp { .. } | Work::EndSignInsOfSession { .. } => (
            "The end of sign-ins, which work no more, could not be written down",
            None,
        ),
        Work::SendRecovery { .. } => ("A recovery link could not be sent", None),
        Work::SendCode { .. } => ("A code could not be sent", None),
        Work::PassOnAsking { .. } => ("What somebody asked for could not be passed on", None),
        Work::TellWhoWaits { .. } => (
            "An admin could not be told that somebody waits for access",
            None,
        ),
        Work::TellAnswer { .. } => (
            "Whoever asked for access could not be told the answer",
            None,
        ),
        Work::FindAccounts { .. } => (
            "Who should have an account in an app could not be found",
            None,
        ),
        Work::SettleAccount { .. } => {
            ("An account in an app could not be brought up to date", None)
        }
        Work::CloseAccount { .. } => ("An account in an app could not be closed", None),
        Work::ReadAccounts { .. } => ("The list of accounts in an app could not be read", None),
        Work::SendMail | Work::SendOwnMail => ("A letter could not be sent", None),
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{JobId, Line};
    use hallkeep_store::testing::Fixture;

    use super::*;

    /// Work that can take longer than any other keeps its job from the other copies, and ends when it has lost it.
    #[tokio::test]
    async fn a_job_is_held_for_as_long_as_the_work_on_it_goes_on() {
        let fixture = Fixture::create().await;
        let (store, database) = (&fixture.store, &fixture.database);
        let queued = format!(
            "DELETE FROM jobs; INSERT INTO jobs (id, organization_id, kind, app_id, key)
                VALUES (gen_random_uuid(), '{}', 'find_accounts', '{}', 'one')",
            fixture.a.organization, fixture.a.app
        );
        database.run(queued).await;
        let take = async || {
            let soon = OffsetDateTime::now_utc() + time::Duration::seconds(5);
            store.take_jobs(&Doing::default(), soon).await.unwrap()
        };
        let job = &take().await[0];
        let quick = Pace {
            holds_every: Duration::from_millis(20),
            lost_after: Duration::from_secs(60),
            longest: Duration::from_secs(120),
        };
        let held = "SELECT (next_at > now() + interval '1 minute')::text FROM jobs";
        // It had run out, and is held again in a moment.
        database.run("UPDATE jobs SET next_at = now()").await;
        let until_held = async {
            while database.value(held).await != "true" {
                sleep(Duration::from_millis(5)).await;
            }
            take().await.len()
        };
        assert_eq!(hold(store, job, quick, until_held).await, Ok(0));

        let longest = Duration::from_millis(100);
        let short = Pace { longest, ..quick };
        let never = std::future::pending::<()>;
        assert_eq!(hold(store, job, short, never()).await, Err(LetGo::TooLong));
        let lost_after = Duration::from_millis(100);
        let silent = Pace {
            holds_every: Duration::from_secs(60),
            lost_after,
            ..quick
        };
        assert_eq!(hold(store, job, silent, never()).await, Err(LetGo::Lost));
        database.run("UPDATE jobs SET next_at = now()").await;
        assert_eq!(take().await.len(), 1);
        assert_eq!(hold(store, job, quick, never()).await, Err(LetGo::Lost));
        // Nobody else takes it before this copy has let go of it.
        assert!(PACE.lost_after + PACE.holds_every < Duration::from_secs(150));
        assert!(PACE.lost_after < Duration::from_secs(120));
    }

    fn job(place: &str) -> Job {
        Job {
            id: JobId::new(),
            whose: Whose::Nobody,
            app: None,
            work: Work::SendMail,
            sealed: None,
            attempts: 1,
            refusals: 0,
            unsure: 0,
            created_at: OffsetDateTime::UNIX_EPOCH,
            line: Line {
                name: place.to_owned(),
                kind: "send_mail".to_owned(),
                share: place.to_owned(),
                is_failing: false,
                is_our_mail: false,
            },
        }
    }

    #[test]
    fn letters_have_no_more_places_than_the_mail_server_gives() {
        for at_once in 2..=1000 {
            let places = Places::of(at_once);
            let mut again_in_ten = 0;
            for beat in 1..=10 {
                let (new, again) = places.at(beat);
                again_in_ten += again;
                // What goes at one moment, and with that of the one before where there are enough.
                assert!(new + again + places.others <= at_once, "{at_once}");
                assert!(at_once < 3 || 2 * (new + again) + places.others <= at_once + 1);
            }
            assert!(again_in_ten >= 1 && places.others >= 1, "{at_once}");
        }
        assert_eq!(
            Places::of(50),
            Places {
                by_clock: 40,
                others: 10
            }
        );
        assert_eq!(Places::of(50).at(7), (18, 2));
        // With one place each second, every tenth is for a letter that failed before.
        let places = Places::of(2);
        let again = (0..20).filter(|beat| places.at(*beat) == (0, 1)).count();
        assert_eq!(again, 2);
    }

    #[test]
    fn a_quarter_of_the_places_is_for_people_who_sign_up() {
        for new in 0..=500 {
            let four: Vec<_> = (8..12).map(|beat| Places::of_sign_ups(new, beat)).collect();
            assert_eq!(four.iter().sum::<usize>(), new, "{new}");
            assert!(four.iter().all(|one| one * 4 <= new + 3), "{new}: {four:?}");
        }
    }

    #[test]
    fn what_goes_wrong_at_one_place_is_two_lines_for_an_hour() {
        let mut told = Told::default();
        let start = Instant::now();
        let (first, other) = (job("one"), job("two"));
        assert!(told.is_first(&first, false, start));
        for second in 0..1000 {
            let at = start + Duration::from_secs(second);
            assert!(!told.is_first(&job("one"), false, at));
        }
        // Another place, and what became of it, are told of by themselves.
        assert!(told.is_first(&other, false, start));
        assert!(told.is_first(&first, true, start));
        assert!(told.take_over(start + COUNTED_FOR / 2).is_empty());
        let over = told.take_over(start + COUNTED_FOR);
        let over = over
            .iter()
            .map(|(job, given_up, n)| (job.id, *given_up, *n));
        assert_eq!(over.collect::<Vec<_>>(), [(first.id, false, 1000)]);
        assert!(told.of.is_empty());
        assert!(told.is_first(&first, false, start + COUNTED_FOR));
    }
}
