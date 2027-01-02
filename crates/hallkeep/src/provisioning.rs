//! Looks after the accounts that people have in apps, whenever something changes here (ticket 33).
//!
//! A job says whom to look at, and what should be is read when it runs. So one that was queued long ago, or is
//! done a second time, does what is right by then. Whatever nobody but a person can say is written down for them,
//! and nothing is done.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use hallkeep_core::provisioning::{
    AccountThere, Everybody, Found, MayDelete, OwnConnection, Provisioning, Settled, ShouldBe,
    Side, State, StillUsed, Stopped, ToSettle, Who,
};
use hallkeep_core::{
    AccountDid, AppId, GIVEN_UP_AFTER, Job, MembershipId, OrganizationId, Profile as CoreProfile,
    Work,
};
use hallkeep_keys::{KeyRing, OpenError, Sealed, app_token_place};
use hallkeep_scim::{
    AccountId, Answer, App, AppAccount, Closing, ExternalIds, Fault, List, Listing, Method,
    NotSent, Person, Profile, Request, Sends, Should, Step, Token, Unclear, Waits,
};
use hallkeep_store::Store;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tokio::time::sleep;
use uuid::Uuid;

use crate::jobs::NotDone;

mod leaving;
mod reading;

/// How often it is looked at anew in one job when something changed in the middle of it.
const ROUNDS: usize = 4;
/// How long somebody new waits in here for those who are to be closed out, and how often it is seen whether they
/// are. After that their whole line waits.
const LETS_GO_FIRST: Duration = Duration::from_secs(60);
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// For how long everybody who was read serves for others too. Reading 40,000 takes a tenth of a second, and a
/// change can be about thousands.
const GOOD_FOR: Duration = Duration::from_secs(5);
/// The same for an app's own list, where it cannot be asked for one address. Thousands who get their first account
/// would each read all of it twice.
const LIST_GOOD_FOR: Duration = Duration::from_secs(10 * 60);
/// How many lists are kept, each of up to some ten megabytes. An app that finds no room has its own read each time.
const MOST_LISTS: usize = 8;

/// What was read a while ago, for whoever asks for the same.
pub struct Shared<K, T> {
    of: Mutex<HashMap<K, Arc<Reading<T>>>>,
    good_for: Duration,
    most: usize,
}

type Reading<T> = Mutex<Option<(Instant, Arc<T>)>>;

impl<K: Eq + Hash, T> Shared<K, T> {
    fn new(good_for: Duration, most: usize) -> Self {
        Self {
            of: Mutex::default(),
            good_for,
            most,
        }
    }

    /// As it was at `since` or later. Those who ask at once wait for one reading.
    async fn get<E>(
        &self,
        key: K,
        since: Instant,
        read: impl Future<Output = Result<T, E>>,
    ) -> Result<Arc<T>, E> {
        let own = {
            let mut of = self.of.lock().await;
            of.retain(|_, one| match one.try_lock() {
                Ok(one) => {
                    let is_good = |at: &Instant| at.elapsed() < self.good_for;
                    one.as_ref().is_some_and(|(at, _)| is_good(at))
                }
                Err(_) => true,
            });
            if of.len() >= self.most && !of.contains_key(&key) {
                Arc::default()
            } else {
                of.entry(key).or_default().clone()
            }
        };
        let mut own = own.lock().await;
        if let Some((at, read)) = own.as_ref()
            && *at >= since
        {
            return Ok(read.clone());
        }
        // From before it is read, since what comes while it is may not be in it.
        let at = Instant::now();
        let read = Arc::new(read.await?);
        *own = Some((at, read.clone()));
        Ok(read)
    }
}

/// Everybody here as they were read a moment ago, by app, and the lists of apps. A list is of one address and one
/// token, since with another one it can be another customer's of the same app.
pub struct Readings {
    everybody: Shared<(OrganizationId, AppId), Everybody>,
    lists: Shared<(OrganizationId, AppId, String, Vec<u8>), List>,
}

impl Default for Readings {
    fn default() -> Self {
        Self {
            everybody: Shared::new(GOOD_FOR, usize::MAX),
            lists: Shared::new(LIST_GOOD_FOR, MOST_LISTS),
        }
    }
}

impl Readings {
    async fn everybody(
        &self,
        store: &Store,
        (owner, app): (OrganizationId, AppId),
        since: Instant,
    ) -> Result<Arc<Everybody>, NotDone> {
        let read = async {
            let everybody = Everybody::read(store, owner, app).await;
            everybody.map_err(NotDone::silence)
        };
        self.everybody.get((owner, app), since, read).await
    }
}

/// What it takes to look after accounts in one app.
pub struct Accounts<'a, S> {
    pub store: &'a Store,
    pub ring: &'a KeyRing,
    pub sends: &'a S,
    pub readings: &'a Readings,
    pub owner: OrganizationId,
    pub app: AppId,
}

/// By what a round goes, besides what the app says just now.
#[derive(Clone, Copy)]
struct How {
    /// Whatever a person has said yes to.
    by_a_yes: bool,
    /// The app's list as it was a while ago.
    by_a_list: bool,
    /// Turning off what was to be deleted, since many others were before.
    turns_off: bool,
    /// That it was otherwise each time so far. It is turned off then as well, and does not stay open for that.
    is_never_the_same: bool,
}

/// Why one round came to no end.
enum Stop {
    /// It is not as it was read a moment ago.
    Again,
    /// It is not as it was when a person said yes to it, so they are asked again.
    NotAsAgreed,
    /// As many were deleted in a day as go without a person's word.
    TooMany,
    /// The key ring does not open the app's token.
    TokenLost,
    Fault(Fault),
    NotDone(NotDone),
}

impl From<NotDone> for Stop {
    fn from(why: NotDone) -> Self {
        Self::NotDone(why)
    }
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Different => Self::Again,
            fault => Self::Fault(fault),
        }
    }
}

/// What a later version wrote is nothing that anybody was asked or said yes to here.
fn waits_of(kept: Option<&str>) -> Option<Waits> {
    serde_json::from_str(kept?).ok()
}

/// `before` is what it waited for the last time, with `only_off` where the last yes was to no more than turning it off, and
/// `said` whoever leaves with the account that a yes gave them.
fn is_waiting(
    step: &Step,
    (before, only_off): (Option<&Waits>, bool),
    said: Option<&Person>,
) -> bool {
    let waits = matches!(step, Step::Unclear(_))
        || step.waits_for_a_person()
        || deletes(step)
            && (only_off
                || before.is_some_and(|before| {
                    before.is_for_a_person() && !leaving::was_only_whether_used(before, step)
                }));
    waits && !leaving::is_said(step, said)
}

/// Whether this deletes an account.
fn deletes(step: &Step) -> bool {
    matches!(step, Step::Close { how, .. } if *how == Closing::Delete)
}

/// Whose an account is no more, when that is what somebody has said yes to, and the account.
fn handed_over(step: &Step) -> Option<(MembershipId, &AppAccount)> {
    let (who, account) = match step {
        Step::Unclear(Unclear::SomebodyElses { who, account }) => (who, account),
        Step::Unclear(Unclear::SeveralPeople { who, account }) => match who.as_slice() {
            [only] => (only, account.as_ref()?),
            _ => return None,
        },
        _ => return None,
    };
    match who {
        Who::Member(id) => Some((*id, account)),
        Who::Invited(_) => None,
    }
}

/// The same person, as if the account that somebody was asked about for them had been theirs, or was agreed to be. It
/// is theirs by nothing but that, so whatever is found by it waits for a person, and says what was read then.
fn asked_about(
    person: &Person,
    before: Option<&Waits>,
    is_free: impl Fn(&AccountId) -> bool,
) -> Option<Person> {
    let account = before?.account()?;
    // By now it can be said whose it is.
    let is_nobodys = is_free(&account.id);
    let is_new = person.account.is_none() && person.should != Should::HaveNone && is_nobodys;
    is_new.then(|| Person {
        account: Some(account.id.clone()),
        known_as: Vec::new(),
        ..person.clone()
    })
}

/// Whether nothing is there that is known to be theirs, or has their address, though they should have an account. Then the
/// one that somebody was asked about for them comes first ([`asked_about`]): a second one beside it is nothing that
/// anybody said yes to.
fn has_none(step: &Step) -> bool {
    matches!(
        step,
        Step::Make(_) | Step::Unclear(Unclear::NoFullName | Unclear::LeftOut)
    )
}

/// Whether there still is something to ask about that account. It can say itself by now whose it is, or be gone.
fn is_still_asked(step: &Step) -> bool {
    match step {
        Step::Unclear(Unclear::SomebodyElses { .. } | Unclear::NoFullName | Unclear::LeftOut) => {
            false
        }
        step => step.account().is_some() || matches!(step, Step::Unclear(_)),
    }
}

/// Why nothing more is asked of the whole app. None for what can be about one person.
fn of_the_app(fault: Fault) -> Option<Stopped> {
    match fault {
        Fault::TokenRefused | Fault::UnfitToken => Some(Stopped::TokenRefused),
        Fault::NotAllowed => Some(Stopped::NotAllowed),
        Fault::UnfitAddress => Some(Stopped::AddressRefused),
        Fault::Redirect => Some(Stopped::Redirect),
        Fault::NotScim => Some(Stopped::NotScim),
        _ => None,
    }
}

/// Whether it can come to something later as it is, and whether nobody else gets further meanwhile.
fn later(fault: Fault) -> Option<NotDone> {
    match fault {
        Fault::Busy { wait: Some(wait) } => Some(NotDone::busy(fault, wait)),
        Fault::Busy { wait: None } | Fault::NoAnswer => Some(NotDone::silence(fault)),
        Fault::NotSure | Fault::StillOpen => Some(NotDone::doubt(fault)),
        _ => None,
    }
}

/// Of whoever can open the app and may not be told of yet: nothing is asked of it, and their line says why.
fn not_told(to: &ToSettle) -> Result<Settled, NotDone> {
    let before = waits_of(to.waits.as_deref());
    let step = before.as_ref().and_then(Waits::step).cloned();
    Ok(Settled {
        side: Side::Have,
        account: None,
        waits: Some(kept(&Waits::NotTold { step })?),
    })
}

/// None for somebody whose address may not be told.
fn should(is: &ShouldBe) -> Option<Should> {
    let CoreProfile {
        name,
        given_name,
        family_name,
        address,
        name_there,
        ..
    } = match is {
        ShouldBe::Have(profile) => profile.clone(),
        ShouldBe::HaveNone | ShouldBe::Stays => return Some(Should::HaveNone),
    };
    Some(Should::Have(Profile {
        address: address?,
        user_name: name_there,
        name,
        given_name,
        family_name,
    }))
}

fn person(known: &hallkeep_core::provisioning::KnownAccount, should: Should) -> Person {
    Person {
        id: known.member,
        // What can be no id leads to no account.
        account: known.id.clone().and_then(|id| AccountId::try_from(id).ok()),
        known_as: known.known_as.clone(),
        other_id: known.other_id.clone(),
        turned_off: None,
        not_theirs: known.not_theirs.clone(),
        should,
    }
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

impl<S: Sends> Accounts<'_, S> {
    /// Finds who should have an account and has none, or the other way round. After a new token it is seen first
    /// whether this is the same app.
    pub async fn find(&self, job: &Job, changed: &[MembershipId]) -> Result<(), NotDone> {
        let with = self.connection().await?;
        if let Some(with) = with.filter(|with| with.state == State::NewToken) {
            match self.is_the_same(&with).await {
                Ok(is_the_same) => {
                    let tried =
                        self.store
                            .token_was_tried(self.owner, self.app, &with, is_the_same);
                    tried.await.map_err(NotDone::silence)?;
                }
                Err(Stop::Fault(fault)) => {
                    if let Some(later) = later(fault) {
                        return Err(later);
                    }
                    let why = of_the_app(fault).unwrap_or(Stopped::NotScim);
                    self.stop(&with, why).await?;
                }
                Err(Stop::TokenLost) => {
                    self.stop(&with, Stopped::TokenLost).await?;
                }
                Err(Stop::Again | Stop::NotAsAgreed | Stop::TooMany) => {
                    return Err(NotDone::doubt(Fault::Different));
                }
                Err(Stop::NotDone(why)) => return Err(why),
            }
        }
        let found = self
            .store
            .find_accounts(job, self.owner, self.app, changed, now());
        found.await.map_err(NotDone::silence)
    }

    pub async fn connection(&self) -> Result<Option<OwnConnection>, NotDone> {
        let with = self.store.connection_of(self.owner, self.app).await;
        with.map_err(NotDone::silence)
    }

    /// Whether one of the accounts that are known is there.
    async fn is_the_same(&self, with: &OwnConnection) -> Result<bool, Stop> {
        let app = self.reached(with)?;
        let known = self.store.accounts_seen_last(self.owner, self.app).await;
        for one in known.map_err(NotDone::silence)? {
            let one = person(&one, Should::HaveNone);
            if app.still_has(self.sends, &one, now()).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Says whether that is so now: when somebody has changed the connection since, it is not.
    pub async fn stop(&self, with: &OwnConnection, why: Stopped) -> Result<bool, NotDone> {
        let stopped = self
            .store
            .stop_provisioning(self.owner, self.app, with, why);
        stopped.await.map_err(NotDone::silence)
    }

    /// Has somebody's account be as it should.
    pub async fn settle(
        &self,
        job: &Job,
        member: MembershipId,
        lets_go_first: bool,
    ) -> Result<(), NotDone> {
        let mut lets_go_first = lets_go_first;
        let mut how = How {
            by_a_yes: true,
            by_a_list: job.attempts <= 1,
            turns_off: false,
            is_never_the_same: false,
        };
        for round in 1..=ROUNDS {
            let to = self.store.to_settle(self.owner, self.app, member).await;
            let Some(to) = to.map_err(NotDone::silence)? else {
                return Ok(());
            };
            if lets_go_first && matches!(to.should, ShouldBe::Have(_)) {
                self.let_closing_go_first(job).await?;
                lets_go_first = false;
                continue;
            }
            // All that it holds between two requests is a lot for the stack.
            let done = Box::pin(self.once(&to, how)).await;
            how.by_a_list = false;
            let is_over = match done {
                Ok(settled) => self.end(job, &to, settled.as_ref()).await?,
                Err(Stop::Again) => {
                    how.is_never_the_same = round + 2 >= ROUNDS;
                    false
                }
                Err(Stop::NotAsAgreed) => {
                    how.by_a_yes = false;
                    false
                }
                Err(Stop::TooMany) => {
                    how.turns_off = true;
                    false
                }
                Err(Stop::NotDone(why)) => return Err(why),
                Err(Stop::TokenLost) => self.stops(job, &to, Stopped::TokenLost).await?,
                Err(Stop::Fault(fault)) => self.met(job, &to, fault).await?,
            };
            if is_over {
                return Ok(());
            }
        }
        Err(NotDone::doubt(Fault::Different))
    }

    async fn end(
        &self,
        job: &Job,
        to: &ToSettle,
        settled: Option<&Settled>,
    ) -> Result<bool, NotDone> {
        let of = (self.owner, self.app);
        let ended = self.store.end_settling(job, of, to, settled, now());
        ended.await.map_err(NotDone::silence)
    }

    /// Whoever takes long to answer has room for few, and those who are to be out come before those who are to
    /// be in.
    async fn let_closing_go_first(&self, job: &Job) -> Result<(), NotDone> {
        let began = Instant::now();
        loop {
            let waits = self
                .store
                .closing_goes_first(job, self.owner, self.app)
                .await;
            if !waits.map_err(NotDone::silence)? {
                return Ok(());
            }
            if began.elapsed() >= LETS_GO_FIRST {
                return Err(NotDone::silence(
                    "Accounts of people who should have none are closed first, and that is not done yet.",
                ));
            }
            sleep(LOOKS_EVERY).await;
        }
    }

    /// Stops the whole app, and ends the work on this one person. What is left undone is found when it goes on.
    async fn stops(&self, job: &Job, to: &ToSettle, why: Stopped) -> Result<bool, NotDone> {
        Ok(self.stop(&to.with, why).await? && self.end(job, to, None).await?)
    }

    /// What comes of a fault. The answer is no when it is to be looked at anew.
    async fn met(&self, job: &Job, to: &ToSettle, fault: Fault) -> Result<bool, NotDone> {
        if let Some(later) = later(fault) {
            // Whoever left or came back since the job was taken has a day from then.
            let closes = matches!(job.work, Work::CloseAccount { .. });
            let is_as_taken = closes != matches!(to.should, ShouldBe::Have(_));
            if !is_as_taken || now() < job.created_at + GIVEN_UP_AFTER {
                return Err(later);
            }
            let settled = Settled {
                side: to.should.side(),
                account: None,
                waits: Some(kept(&Waits::GivenUp(fault.into()))?),
            };
            let and_all = matches!(fault, Fault::NoAnswer | Fault::Busy { .. });
            let of = (self.owner, self.app);
            let given_up = self
                .store
                .give_up_settling(job, of, to, &settled, and_all, now());
            return given_up.await.map_err(NotDone::silence);
        }
        if let Some(why) = self.of_the_app(&to.with, fault).await? {
            return self.stops(job, to, why).await;
        }
        let settled = Settled {
            side: to.should.side(),
            account: None,
            waits: Some(kept(&Waits::Refused(fault.into()))?),
        };
        self.end(job, to, Some(&settled)).await
    }

    /// Whether the whole app is to blame. But for the token, an app can answer the same about one person whom
    /// nobody may change, so it is asked for something that is about nobody.
    async fn of_the_app(
        &self,
        with: &OwnConnection,
        fault: Fault,
    ) -> Result<Option<Stopped>, NotDone> {
        let Some(why) = of_the_app(fault) else {
            return Ok(None);
        };
        if why == Stopped::TokenRefused {
            return Ok(Some(why));
        }
        let app = match self.reached(with) {
            Ok(app) => app,
            Err(Stop::NotDone(why)) => return Err(why),
            Err(_) => return Ok(Some(why)),
        };
        match app.check(self.sends, now()).await {
            Ok(()) => Ok(None),
            Err(fault) => match later(fault) {
                Some(later) => Err(later),
                None => Ok(of_the_app(fault)),
            },
        }
    }

    /// The app as it is connected. A token that was changed where it is kept is lost, and stops the app. One that needs
    /// a ring key which this copy lacks is not: a database that has the key starts no copy without it, so this copy is
    /// behind the others, as in a rotation done out of order, and they can open it. Whoever runs Hallkeep reads in its
    /// log why.
    fn reached(&self, with: &OwnConnection) -> Result<App, Stop> {
        let place = app_token_place(self.owner, self.app);
        let sealed = Sealed::from_bytes(with.token.0.clone());
        let token = self.ring.open(&place, &sealed).map_err(|error| {
            let app = self.app.as_uuid();
            tracing::error!(code = error.code(), %app, "The token of an app does not open. {error}");
            match error {
                OpenError::Damaged => Stop::TokenLost,
                OpenError::MissingKey { .. } => Stop::from(NotDone::silence(error)),
            }
        })?;
        let token = std::str::from_utf8(token.expose()).map_err(|_| Fault::UnfitToken)?;
        let is = &with.connection;
        Ok(App::new(
            &is.address,
            Token::new(token)?,
            is.ways.clone(),
            is.closing,
            with.needs_full_name,
        )?)
    }

    /// The app's list as it was in the last minutes. Whoever is made an account by it can have got one by hand since,
    /// so it is looked at once more when all of them have theirs.
    async fn list(&self, with: &OwnConnection, app: &App) -> Result<Arc<List>, Stop> {
        let is = &with.connection;
        let key = (
            self.owner,
            self.app,
            is.address.clone(),
            with.token.0.clone(),
        );
        let read = async {
            let mut listing = Listing::new();
            app.read_on(self.sends, &mut listing, now()).await?;
            let later = self.store.look_again_later(self.owner, self.app).await;
            later.map_err(NotDone::silence)?;
            Ok(List::of(listing).ok_or(Fault::NotSure)?)
        };
        let began = Instant::now();
        let since = began.checked_sub(LIST_GOOD_FOR).unwrap_or(began);
        self.readings.lists.get(key, since, read).await
    }

    /// Looks once, and does what is to be done. None when there is nothing to say of them now, since the app is not
    /// asked.
    ///
    /// Each step is on the heap. Beside each other they would be on the stack under whatever one of them asks, and each
    /// new one would add to that. In a debug build that was a quarter of what a thread has.
    async fn once(&self, to: &ToSettle, how: How) -> Result<Option<Settled>, Stop> {
        if to.with.state != State::On {
            return Ok(None);
        }
        let Some(should) = should(&to.should) else {
            return Ok(Some(not_told(to)?));
        };
        let mut person = person(&to.known, should);
        let mut app = self.reached(&to.with)?;
        // Only for whoever never had anything to do with the app.
        let is_new = person.should != Should::HaveNone
            && (&person.account, person.known_as.as_slice()) == (&None, &[]);
        if how.by_a_list && is_new && app.asks_for_whole_list() {
            let list = Box::pin(self.list(&to.with, &app)).await?;
            app = app.with_list(list);
        }
        let before = waits_of(to.waits.as_deref());
        let before = before.as_ref();
        person.turned_off = before.and_then(leaving::turned_off);
        let agreed = before.filter(|_| how.by_a_yes);
        let agreed = agreed.and_then(|waits| waits.agreed(to.read_at));
        let of = (self.owner, self.app);
        let everybody = |since| Box::pin(self.readings.everybody(self.store, of, since));
        let settled = |account: Option<&AppAccount>, waits: Option<Waits>| {
            Ok(Some(Settled {
                side: to.should.side(),
                account: account
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(NotDone::silence)?,
                waits: waits.as_ref().map(kept).transpose()?,
            }))
        };

        let began = Instant::now();
        let among = everybody(began.checked_sub(GOOD_FOR).unwrap_or(began)).await?;
        let is_free = |id: &AccountId| leaving::is_nobodys(id, &among);
        let said = leaving::after_their_yes(&person, before, to.read_at, is_free);
        if let Some(theirs) = &said {
            person.clone_from(theirs);
        }
        let asked = leaving::asked(&person, before, &to.had, is_free);
        let mut found = Box::pin(app.look_up(self.sends, &person, &among, now())).await?;
        if to.known.id.is_none() && said.is_some() && !leaving::is_open(&found) {
            found = Step::Nothing;
        }
        // Another address leads to it no more.
        if has_none(&found)
            && let Some(asked) = asked_about(&person, before, is_free)
        {
            let there = Box::pin(app.look_up(self.sends, &asked, &among, now())).await?;
            if is_still_asked(&there) {
                (found, person) = (there, asked);
            }
        }
        // Of an account that cannot be told from that of whoever had their address before.
        let mut is_unsure;
        (found, is_unsure) = Box::pin(self.or_turned_off(person.id, found)).await?;
        if let Some(off) = agreed.and_then(|yes| leaving::only_turned_off(yes, &found)) {
            (found, is_unsure) = (off, true);
        }
        let mut others = Vec::new();
        for one in &asked {
            let step = Box::pin(app.look_at(self.sends, one, &among, now())).await?;
            let step = leaving::has_something(step, one, &to.shown);
            let (step, _) = Box::pin(self.or_turned_off(one.id, step)).await?;
            if let Some(id) = one.account.clone().filter(|_| leaving::is_open(&step)) {
                others.push((id, step));
            }
        }
        // Whatever can be done without a word is done first, and then it is looked at once more.
        let is_asked = !others.is_empty()
            && (found == Step::Nothing
                || is_unsure
                || is_waiting(&found, (before, to.only_off), said.as_ref()));
        if is_asked {
            let is_only = found == Step::Nothing && others.len() == 1;
            found = leaving::beside_others(&found, person.account.as_ref(), &others);
            let only = asked
                .into_iter()
                .find(|one| is_only && others.first().map(|(id, _)| id) == one.account.as_ref());
            person = only.unwrap_or(person);
            (found, is_unsure) = Box::pin(self.or_turned_off(person.id, found)).await?;
        }
        if is_unsure {
            app = app.turning_off();
        }
        if to.should == ShouldBe::Stays {
            // Where nothing is open and nothing can come, there is nothing that stays.
            let is_there = found != Step::Nothing || to.unsure_since.is_some();
            return Ok(Some(Settled {
                side: if is_there {
                    Side::Stays
                } else {
                    Side::HaveNone
                },
                account: found
                    .account()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(NotDone::silence)?,
                waits: None,
            }));
        }
        if matches!(found, Step::Nothing | Step::NotTheirs(_)) {
            let waits = Box::pin(self.may_be_there(&app, &person, to, &among)).await?;
            return settled(None, waits);
        }
        // Everybody as they are now, and the account as it was read, are asked about in there.
        if let (Some(Step::Unclear(Unclear::AnotherId(seen))), Step::Unclear(Unclear::AnotherId(_))) =
            (agreed, &found)
            && person.should != Should::HaveNone
        {
            let everybody = everybody(Instant::now()).await?;
            let taken = self.take_over(&app, to, &person, seen, &everybody, None);
            return settled(Some(&Box::pin(taken).await?), None);
        }
        if let Some((from, seen)) = agreed.and_then(handed_over)
            && person.should != Should::HaveNone
        {
            let everybody = everybody(Instant::now()).await?;
            if everybody.have_one_address(person.id.into(), from.into()) {
                return Err(Stop::NotAsAgreed);
            }
            let everybody = everybody.without(from.into());
            let taken = self.take_over(&app, to, &person, seen, &everybody, Some(from));
            return settled(Some(&Box::pin(taken).await?), None);
        }
        // Somebody can have come, or taken an address, while the app was asked.
        let is_waiting = |step: &Step| {
            is_asked || is_unsure || is_waiting(step, (before, to.only_off), said.as_ref())
        };
        let agreed = agreed.filter(|_| is_waiting(&found));
        // It is turned off for now, and once more when somebody has turned it on again.
        let turns_off = |step: &Step| {
            let is_open = step.account().is_some_and(|account| account.is_open);
            let is_held = how.turns_off || how.is_never_the_same || person.turned_off.is_some();
            deletes(step) && is_held && is_open && !step.waits_for_a_person()
        };
        let step = if agreed.is_none() && is_waiting(&found) && !turns_off(&found) {
            found
        } else {
            let everybody = everybody(Instant::now()).await?;
            if everybody.gives_away(person.id) {
                return Err(NotDone::doubt(
                    "Somebody has said that this account is another person's now. It is left as it is until that is done.",
                )
                .into());
            }
            let agreed = agreed.filter(|yes| app.is_agreed(&person, yes, &found, &everybody));
            agreed
                .cloned()
                .unwrap_or_else(|| app.beside(&person, &found, &everybody))
        };
        let is_agreed = agreed == Some(&step);
        let turns_off = !is_agreed && turns_off(&step);
        if is_waiting(&step) && !is_agreed && !turns_off {
            let is_known = to.known.id.as_deref() == person.account.as_ref().map(AccountId::as_str);
            let waits = if person.should == Should::HaveNone {
                leaving::question(step.clone(), before, is_known)
            } else {
                Waits::Step(step.clone())
            };
            return settled(step.account(), Some(waits));
        }
        let tells = match (&step, &person.should) {
            (Step::Make(_) | Step::Change { .. }, Should::Have(profile)) => Some(profile),
            _ => None,
        };
        // Of whoever can open the app, the account is theirs, unless it takes a yes to say so.
        let touches = step
            .account()
            .filter(|_| is_agreed || person.should == Should::HaveNone)
            .map(|account| match person.should {
                Should::HaveNone => Touched::of_whoever_left(person.id, account, beside(&step)),
                Should::Have(_) => Touched::new(person.id, account, beside(&step)),
            });
        if let Some(touched) = &touches
            && Box::pin(self.still_used(touched)).await? == StillUsed::Yes
        {
            if is_agreed {
                return Err(Stop::NotAsAgreed);
            }
            let is_known = to.known.id.as_deref() == person.account.as_ref().map(AccountId::as_str);
            let waits = leaving::question(step.clone(), before, is_known);
            return settled(step.account(), Some(waits));
        }
        let sends = AsRead {
            accounts: self,
            to,
            tells,
            touches,
            deletes: step.account().map(|account| (&account.id, is_agreed)),
            closes: matches!(step, Step::Close { .. }),
            stopped: OnceLock::new(),
            wrote: AtomicBool::new(false),
        };
        let mut question = None;
        let mut is_new = false;
        let mut is_off = false;
        let taken = if turns_off {
            let asks =
                Box::pin(self.turn_off(&app, &sends, &person, &step, &among, &mut is_off)).await;
            asks.map(|asks| {
                question = Some(asks).filter(|asks| *asks != Step::Nothing);
                None
            })
        } else {
            match Box::pin(app.take(&sends, &person, &step, now())).await {
                Err(Fault::Different) if is_agreed => Err(Stop::NotAsAgreed),
                taken => taken.map_err(Stop::from).map(|taken| {
                    is_new = taken.is_new;
                    taken.account
                }),
            }
        };
        // Also when the step went wrong after it, or is this copy's no more. But an app can say yes and do nothing: that an
        // account is closed is written only where the app was read after and showed it.
        let is_closing = matches!(step, Step::Close { .. });
        let is_shown = !is_closing || is_off || !turns_off && taken.is_ok();
        if sends.wrote.into_inner() && is_shown {
            let did = match &step {
                _ if turns_off => AccountDid::TurnedOff,
                Step::Make(_) if is_new => AccountDid::Made,
                Step::Close { .. } if deletes(&step) => AccountDid::Deleted,
                Step::Close { .. } => AccountDid::TurnedOff,
                _ => AccountDid::Changed,
            };
            self.log_written(person.id, did).await?;
        }
        if let Some(stopped) = sends.stopped.into_inner() {
            return Err(stopped);
        }
        if let (Err(Stop::Again), Step::Close { account, .. }) = (&taken, &step)
            && how.is_never_the_same
            && person.account.is_none()
        {
            // Only a list says that it is theirs. When its number is known it is looked at by itself, and asked about.
            let found = Found::There(account.id.as_str());
            let kept = Box::pin(self.store.keep_found(self.owner, self.app, to, found)).await;
            kept.map_err(NotDone::silence)?;
        }
        let taken = taken?;
        let seen = step
            .account()
            .filter(|_| is_agreed || leaving::is_said(&step, said.as_ref()));
        let names = seen.map(|seen| person.after_a_yes_to(seen).known_as);
        let found = match (&step, &taken) {
            (Step::Make(_), Some(account)) if is_new => Some(Found::Made(account.id.as_str())),
            (_, Some(account)) if let Some(names) = &names => {
                Some(Found::Agreed(account.id.as_str(), names))
            }
            (_, Some(account)) => Some(Found::There(account.id.as_str())),
            // One that is only closed can be opened again.
            (Step::Close { .. }, None) if deletes(&step) && question.is_none() => Some(Found::Gone),
            (Step::Close { account, .. }, None) if let Some(names) = &names => {
                Some(Found::Agreed(account.id.as_str(), names))
            }
            _ => None,
        };
        if let Some(found) = found {
            let kept = Box::pin(self.store.keep_found(self.owner, self.app, to, found)).await;
            if !kept.map_err(NotDone::silence)? {
                return Err(Stop::Again);
            }
        }
        if person.should == Should::HaveNone && to.can_come_late() {
            return Err(can_come_late().into());
        }
        if !is_asked && !others.is_empty() {
            return Err(Stop::Again);
        }
        settled(
            taken.as_ref().or(question.as_ref().and_then(Step::account)),
            question.clone().map(Waits::Step),
        )
    }

    async fn log_written(&self, member: MembershipId, did: AccountDid) -> Result<(), NotDone> {
        let of = (self.owner, self.app);
        let logged = self.store.log_account_written(of.0, of.1, member, did);
        logged.await.map_err(NotDone::silence)
    }

    /// Turns an account off that was to be deleted, and gives what a person is asked after that: whether it is, or
    /// nothing when it is gone. Where the app takes no turning off, it is asked of the open one.
    async fn turn_off(
        &self,
        app: &App,
        sends: &AsRead<'_, S>,
        person: &Person,
        step: &Step,
        among: &Everybody,
        is_off: &mut bool,
    ) -> Result<Step, Stop> {
        let mut off = step.clone();
        if let Step::Close { how, .. } = &mut off {
            *how = Closing::Deactivate;
        }
        let taken = app.turning_off().take(sends, person, &off, now()).await;
        if sends.stopped.get().is_some() {
            return Err(Stop::Again);
        }
        match taken {
            Ok(_) => {
                *is_off = true;
                let account = step.account().map(|account| account.id.clone());
                let turned_off = Person {
                    account: account.clone(),
                    turned_off: account,
                    ..person.clone()
                };
                Ok(app.look_at(self.sends, &turned_off, among, now()).await?)
            }
            Err(fault) if later(fault).is_some() || fault == Fault::Different => Err(fault.into()),
            Err(fault) => match self.of_the_app(&sends.to.with, fault).await? {
                Some(_) => Err(fault.into()),
                None => Ok(step.clone()),
            },
        }
    }

    /// Whether somebody has the app without this organization whose account it is, or whose address is in it.
    async fn still_used(&self, touched: &Touched) -> Result<StillUsed, NotDone> {
        let of = (self.owner, self.app);
        let account = AccountThere {
            id: Some(touched.id.as_str()),
            addresses: &touched.addresses,
        };
        let is_used = self
            .store
            .still_used(of.0, of.1, touched.own, &touched.others, &account)
            .await;
        is_used.map_err(NotDone::silence)
    }

    /// The step, and whether the account that it closes may be that of somebody who had this person's address before and
    /// still has the app without this organization. Then it is only turned off, and by a person's word. Of one that is
    /// closed already there is nothing to do.
    async fn or_turned_off(&self, own: MembershipId, step: Step) -> Result<(Step, bool), NotDone> {
        let Step::Close { account, .. } = &step else {
            return Ok((step, false));
        };
        let touched = Touched::of_whoever_left(own, account, beside(&step));
        let is_used = self.still_used(&touched).await?;
        Ok(turned_off_if(is_used, step))
    }

    /// Has an account be theirs that has an id from somewhere else, or that was known as somebody else's until now, as
    /// somebody has said yes to it.
    async fn take_over(
        &self,
        app: &App,
        to: &ToSettle,
        person: &Person,
        seen: &AppAccount,
        everybody: &Everybody,
        from: Option<MembershipId>,
    ) -> Result<AppAccount, Stop> {
        let tells = match &person.should {
            Should::Have(profile) => Some(profile),
            Should::HaveNone => None,
        };
        // Whose it is until now, and whose id of ours is in it.
        let id = seen.external_id.as_deref();
        let id = id.and_then(|id| Uuid::try_parse(id).ok());
        let takes_from = from.into_iter().chain(id.map(MembershipId::from_uuid));
        let takes_from = takes_from.filter(|one| *one != person.id).collect();
        let touched = Touched::new(person.id, seen, takes_from);
        if self.still_used(&touched).await? == StillUsed::Yes {
            return Err(Stop::NotAsAgreed);
        }
        let sends = AsRead {
            accounts: self,
            to,
            tells,
            touches: Some(touched),
            deletes: None,
            closes: false,
            stopped: OnceLock::new(),
            wrote: AtomicBool::new(false),
        };
        let taken = match from {
            Some(_) => app.hand_over(&sends, person, seen, everybody, now()).await,
            None => app.take_over(&sends, person, seen, everybody, now()).await,
        };
        if sends.wrote.into_inner() {
            self.log_written(person.id, AccountDid::Changed).await?;
        }
        if let Some(stopped) = sends.stopped.into_inner() {
            return Err(stopped);
        }
        let taken = match taken {
            Err(Fault::Different) => return Err(Stop::NotAsAgreed),
            taken => taken?,
        };
        let theirs = person.after_a_yes_to(seen);
        let id = taken.id.as_str();
        let stays = app.ways().external_ids == ExternalIds::KeptAsMade;
        let other = theirs.other_id.as_deref().filter(|_| stays);
        let found = match (from, other) {
            (Some(from), other) => Found::HandedOver(id, &theirs.known_as, other, from),
            (None, Some(other)) => Found::AgreedWith(id, &theirs.known_as, other),
            (None, None) => Found::Agreed(id, &theirs.known_as),
        };
        let kept = self.store.keep_found(self.owner, self.app, to, found).await;
        if !kept.map_err(NotDone::silence)? {
            return Err(Stop::Again);
        }
        Ok(taken)
    }

    /// For somebody who should have none, and of whom none was found that is open. When one was to be made and
    /// nobody heard whether it was, it can still come. Where no id of ours would say that it is theirs, it is looked
    /// for by the address that the app was told then.
    async fn may_be_there(
        &self,
        app: &App,
        person: &Person,
        to: &ToSettle,
        among: &Everybody,
    ) -> Result<Option<Waits>, Stop> {
        if to.unsure_since.is_none() {
            return Ok(None);
        }
        if to.with.connection.ways.external_ids == ExternalIds::NotKept
            && let Some(waits) = self.has_their_address(app, person, among).await?
        {
            return Ok(Some(waits));
        }
        if to.can_come_late() {
            return Err(can_come_late().into());
        }
        let noted = self.store.was_not_made(self.owner, self.app, to).await;
        noted.map_err(NotDone::silence)?;
        Ok(None)
    }

    /// What is open by the address that the app was told last. None when nothing is: a closed one asks for nothing,
    /// and the account that is known is among those by now.
    async fn has_their_address(
        &self,
        app: &App,
        person: &Person,
        among: &Everybody,
    ) -> Result<Option<Waits>, Stop> {
        let Some(address) = person.known_as.last() else {
            return Ok(Some(Waits::MayBeThere(None)));
        };
        let looked_for = Person {
            should: Should::Have(Profile {
                address: address.clone(),
                user_name: None,
                name: String::new(),
                given_name: None,
                family_name: None,
            }),
            account: None,
            ..person.clone()
        };
        let several = match app.look_up(self.sends, &looked_for, among, now()).await? {
            Step::Make(_) | Step::NotTheirs(_) | Step::Unclear(Unclear::NoFullName) => {
                return Ok(None);
            }
            Step::Unclear(Unclear::SeveralAccounts(ids)) => ids,
            step => {
                let one = step.account().cloned();
                let is_closed = one.as_ref().is_some_and(|one| !one.is_open);
                return Ok((!is_closed).then_some(Waits::MayBeThere(one)));
            }
        };
        for id in several {
            let had = Person {
                account: Some(id),
                ..person.clone()
            };
            let step = app.look_up(self.sends, &had, among, now()).await?;
            if step != Step::Nothing {
                return Ok(Some(Waits::MayBeThere(step.account().cloned())));
            }
        }
        Ok(None)
    }
}

/// What [`Accounts::or_turned_off`] gives, where it is known whether somebody still uses the account that is closed.
fn turned_off_if(is_used: StillUsed, mut step: Step) -> (Step, bool) {
    let Step::Close { account, how, .. } = &mut step else {
        return (step, false);
    };
    if !is_used.is_unsure() {
        return (step, false);
    }
    if !account.is_open {
        return (Step::Nothing, false);
    }
    *how = Closing::Deactivate;
    (step, true)
}

/// An account that is closed, or is somebody's from now on, and who else has to do with it.
struct Touched {
    /// Whose it is to be, or was.
    own: MembershipId,
    /// Whose it is until now, and others here whose address is in it. Whoever left is among them.
    others: Vec<MembershipId>,
    id: AccountId,
    /// All that is in it, by which it can be somebody's who is not here.
    addresses: Vec<String>,
}

impl Touched {
    /// The same for whoever is to have none, who can use it elsewhere themselves.
    fn of_whoever_left(
        own: MembershipId,
        account: &AppAccount,
        mut others: Vec<MembershipId>,
    ) -> Self {
        others.push(own);
        Self::new(own, account, others)
    }

    fn new(own: MembershipId, account: &AppAccount, others: Vec<MembershipId>) -> Self {
        let addresses = account.addresses.iter().chain([&account.user_name]);
        Self {
            own,
            others,
            id: account.id.clone(),
            addresses: addresses.cloned().collect(),
        }
    }
}

/// Members whom the organization shows with an address in the account that this is about, or who are known to have it.
fn beside(step: &Step) -> Vec<MembershipId> {
    let have = match step {
        Step::Unclear(Unclear::SomebodyElses { who, .. }) => std::slice::from_ref(who),
        Step::Unclear(Unclear::SeveralPeople { who, .. }) => who,
        _ => &[],
    };
    let all = step.strange().iter().flat_map(|one| &one.of).chain(have);
    all.filter_map(|who| match who {
        Who::Member(id) => Some(*id),
        Who::Invited(_) => None,
    })
    .collect()
}

/// The way to an app for one step. Many questions can lie between what was read here and the moment when something is
/// written there, each of half a minute, and what is deleted does not come back. So it is read once more right before
/// each request that is more than a question. Only then it is noted what the app is told, and that it is to make an
/// account, and the log has what goes out.
struct AsRead<'a, S> {
    accounts: &'a Accounts<'a, S>,
    to: &'a ToSettle,
    /// Who it is told that they are.
    tells: Option<&'a Profile>,
    /// The account that nobody else may still use.
    touches: Option<Touched>,
    /// The account that it may be told to delete, and whether a person has said yes to that.
    deletes: Option<(&'a AccountId, bool)>,
    /// Whether whatever else is written turns the account off.
    closes: bool,
    /// Why nothing was sent.
    stopped: OnceLock<Stop>,
    /// Whether the app has taken anything that would change what it has.
    wrote: AtomicBool,
}

impl<S: Sends> AsRead<'_, S> {
    async fn may_write(&self, method: Method) -> Result<(), Stop> {
        let Accounts {
            store, owner, app, ..
        } = *self.accounts;
        let member = self.to.known.member;
        let now = store.to_settle(owner, app, member).await;
        let now = now.map_err(NotDone::silence)?;
        if !now.is_some_and(|now| self.to.is_still(&now)) {
            return Err(Stop::Again);
        }
        if let Some(touched) = &self.touches {
            let may = match self.accounts.still_used(touched).await? {
                StillUsed::No => true,
                // Turned off by a yes, or given to them by one.
                StillUsed::Perhaps | StillUsed::Unsure => {
                    method != Method::Delete && self.deletes.is_none_or(|(_, is_agreed)| is_agreed)
                }
                StillUsed::Yes => false,
            };
            if !may {
                return Err(Stop::NotAsAgreed);
            }
        }
        if method == Method::Delete {
            // None goes out that is not written down.
            let (account, is_agreed) = self.deletes.ok_or(Stop::TooMany)?;
            let may = store.may_delete(owner, app, self.to, account.as_str(), is_agreed);
            match may.await.map_err(NotDone::silence)? {
                MayDelete::Now => {}
                MayDelete::NoRoom => return Err(Stop::TooMany),
                MayDelete::Changed => return Err(Stop::Again),
            }
        } else {
            let did = match method {
                _ if self.closes => AccountDid::TurnedOff,
                Method::Post => AccountDid::Made,
                _ => AccountDid::Changed,
            };
            let logged = store.log_account_write(owner, app, member, did);
            logged.await.map_err(NotDone::silence)?;
        }
        // Last, or an account could be said to come that nobody asked for.
        if let Some(profile) = self.tells {
            let makes = method == Method::Post;
            // The address last, since whatever is looked for later is looked for by that.
            let names = profile.user_name.iter().chain([&profile.address]);
            let names: Vec<_> = names.map(String::as_str).collect();
            let noted = store.note_told(owner, app, &self.to.with, member, &names, makes);
            noted.await.map_err(NotDone::silence)?;
        }
        Ok(())
    }
}

impl<S: Sends> Sends for AsRead<'_, S> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        let writes = request.method != Method::Get;
        if writes && let Err(stopped) = Box::pin(self.may_write(request.method)).await {
            // Whoever takes the step looks here before anything that is made of the answer.
            _ = self.stopped.set(stopped);
            return Err(NotSent::Address);
        }
        let answer = Box::pin(self.accounts.sends.send(request)).await;
        if writes && matches!(&answer, Ok(answer) if (200..300).contains(&answer.status)) {
            self.wrote.store(true, Ordering::Relaxed);
        }
        answer
    }
}

fn can_come_late() -> NotDone {
    NotDone::doubt(
        "The app did not say whether it made an account, and can still make it. It is looked for once more.",
    )
}

fn kept(waits: &Waits) -> Result<String, NotDone> {
    serde_json::to_string(waits).map_err(NotDone::silence)
}

#[cfg(test)]
mod tests;
