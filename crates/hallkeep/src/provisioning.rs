//! Looks after the accounts that people have in apps, whenever something changes here (ticket 33).
//!
//! A job says whom to look at, and what should be is read when it runs. So one that was queued long ago, or is
//! done a second time, does what is right by then. Whatever nobody but a person can say is written down for them,
//! and nothing is done.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use hallkeep_core::provisioning::{
    Everybody, Found, OwnConnection, Provisioning, Settled, ShouldBe, State, Stopped, ToSettle,
};
use hallkeep_core::{
    AppId, GIVEN_UP_AFTER, Job, MembershipId, OrganizationId, Profile as CoreProfile, Work,
};
use hallkeep_keys::{KeyRing, Place, Purpose, Sealed};
use hallkeep_scim::{
    AccountId, Answer, App, AppAccount, ExternalIds, Fault, Method, NotSent, Person, Profile,
    Request, Sends, Should, Step, Token, Unclear, Waits,
};
use hallkeep_store::Store;
use time::OffsetDateTime;
use tokio::sync::Mutex;
use tokio::time::sleep;

use crate::jobs::NotDone;

/// How often it is looked at anew in one job when something changed in the middle of it.
const ROUNDS: usize = 4;
/// How long somebody new waits in here for those who are to be closed out, and how often it is seen whether they
/// are. After that their whole line waits.
const LETS_GO_FIRST: Duration = Duration::from_secs(60);
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// For how long everybody who was read serves for others too. Reading 40,000 takes a tenth of a second, and a
/// change can be about thousands.
const GOOD_FOR: Duration = Duration::from_secs(5);

/// Everybody as they were read a moment ago, by app.
#[derive(Default)]
pub struct Readings {
    of: Mutex<HashMap<(OrganizationId, AppId), Arc<Reading>>>,
}

type Reading = Mutex<Option<(Instant, Arc<Everybody>)>>;

impl Readings {
    /// Everybody as they were at `since` or later. Those who ask at once wait for one reading.
    async fn everybody(
        &self,
        store: &Store,
        (owner, app): (OrganizationId, AppId),
        since: Instant,
    ) -> Result<Arc<Everybody>, NotDone> {
        let own = {
            let mut of = self.of.lock().await;
            of.retain(|_, one| match one.try_lock() {
                Ok(one) => one.as_ref().is_some_and(|(at, _)| at.elapsed() < GOOD_FOR),
                Err(_) => true,
            });
            of.entry((owner, app)).or_default().clone()
        };
        let mut own = own.lock().await;
        if let Some((at, everybody)) = own.as_ref()
            && *at >= since
        {
            return Ok(everybody.clone());
        }
        // From before it is read, since what comes while it is may not be in it.
        let at = Instant::now();
        let everybody = Everybody::read(store, owner, app).await;
        let everybody = Arc::new(everybody.map_err(NotDone::silence)?);
        *own = Some((at, everybody.clone()));
        Ok(everybody)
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

/// Why one round came to no end.
enum Stop {
    /// It is not as it was read a moment ago.
    Again,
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

fn is_waiting(step: &Step) -> bool {
    matches!(step, Step::Unclear(_)) || step.waits_for_a_person()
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

/// None for somebody whose address may not be told.
fn should(is: &ShouldBe) -> Option<Should> {
    let CoreProfile {
        name,
        given_name,
        family_name,
        address,
        ..
    } = match is {
        ShouldBe::Have(profile) => profile.clone(),
        ShouldBe::HaveNone => return Some(Should::HaveNone),
    };
    Some(Should::Have(Profile {
        address: address?,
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
                Err(Stop::Again) => return Err(NotDone::doubt(Fault::Different)),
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
        for _ in 0..ROUNDS {
            let to = self.store.to_settle(self.owner, self.app, member).await;
            let Some(to) = to.map_err(NotDone::silence)? else {
                return Ok(());
            };
            if lets_go_first && matches!(to.should, ShouldBe::Have(_)) {
                self.let_closing_go_first(job).await?;
                lets_go_first = false;
                continue;
            }
            let is_over = match self.once(&to).await {
                Ok(settled) => self.end(job, &to, settled.as_ref()).await?,
                Err(Stop::Again) => false,
                Err(Stop::NotDone(why)) => return Err(why),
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

    /// What comes of a fault. The answer is no when it is to be looked at anew.
    async fn met(&self, job: &Job, to: &ToSettle, fault: Fault) -> Result<bool, NotDone> {
        if let Some(later) = later(fault) {
            // Whoever left or came back since the job was taken has a day from then.
            let closes = matches!(job.work, Work::CloseAccount { .. });
            let is_as_taken = closes == matches!(to.should, ShouldBe::HaveNone);
            if !is_as_taken || now() < job.created_at + GIVEN_UP_AFTER {
                return Err(later);
            }
            let settled = Settled {
                side: to.should.side(),
                account: None,
                waits: Some(kept(&Waits::GivenUp(fault.to_string()))?),
            };
            let and_all = matches!(fault, Fault::NoAnswer | Fault::Busy { .. });
            let of = (self.owner, self.app);
            let given_up = self
                .store
                .give_up_settling(job, of, to, &settled, and_all, now());
            return given_up.await.map_err(NotDone::silence);
        }
        if let Some(why) = self.of_the_app(&to.with, fault).await? {
            // What is left undone is found when it goes on.
            return Ok(self.stop(&to.with, why).await? && self.end(job, to, None).await?);
        }
        let settled = Settled {
            side: to.should.side(),
            account: None,
            waits: Some(kept(&Waits::Refused(fault.to_string()))?),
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

    /// The app as it is connected.
    fn reached(&self, with: &OwnConnection) -> Result<App, Stop> {
        let place = Place {
            purpose: Purpose::AppToken,
            owner: self.owner.as_uuid(),
            row: self.app.as_uuid(),
        };
        let sealed = Sealed::from_bytes(with.token.0.clone());
        let token = self.ring.open(&place, &sealed).map_err(NotDone::silence)?;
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

    /// Looks once, and does what is to be done. None when there is nothing to say of them now: the app is not
    /// asked, or may not be told who they are.
    async fn once(&self, to: &ToSettle) -> Result<Option<Settled>, Stop> {
        let Some(should) = should(&to.should).filter(|_| to.with.state == State::On) else {
            return Ok(None);
        };
        let person = person(&to.known, should);
        let app = self.reached(&to.with)?;
        let of = (self.owner, self.app);
        let everybody = |since| self.readings.everybody(self.store, of, since);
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
        let step = app.look_up(self.sends, &person, &among, now()).await?;
        if is_waiting(&step) {
            return settled(step.account(), Some(Waits::Step(step.clone())));
        }
        if step == Step::Nothing {
            let waits = self.may_be_there(&app, &person, to, &among).await?;
            return settled(None, waits);
        }
        // Somebody can have come, or taken an address, while the app was asked.
        let step = app.beside(&person, &step, &*everybody(Instant::now()).await?);
        if is_waiting(&step) {
            return settled(step.account(), Some(Waits::Step(step.clone())));
        }
        let tells = match (&step, &person.should) {
            (Step::Make(_) | Step::Change { .. }, Should::Have(profile)) => {
                Some(profile.address.as_str())
            }
            _ => None,
        };
        let sends = AsRead {
            accounts: self,
            to,
            tells,
            stopped: OnceLock::new(),
        };
        let taken = app.take(&sends, &person, &step, now()).await;
        if let Some(stopped) = sends.stopped.into_inner() {
            return Err(stopped);
        }
        let taken = taken?;
        let found = match (&step, &taken.account) {
            (Step::Make(_), Some(account)) => Some(Found::Made(account.id.as_str())),
            (_, Some(account)) => Some(Found::There(account.id.as_str())),
            // One that is only closed can be opened again.
            (Step::Close { .. }, None) if is_deleted(to) => Some(Found::Gone),
            _ => None,
        };
        if let Some(found) = found {
            let kept = self.store.keep_found(self.owner, self.app, to, found).await;
            if !kept.map_err(NotDone::silence)? {
                return Err(Stop::Again);
            }
        }
        if person.should == Should::HaveNone && to.can_come_late() {
            return Err(can_come_late().into());
        }
        settled(taken.account.as_ref(), None)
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
                name: String::new(),
                given_name: None,
                family_name: None,
            }),
            account: None,
            ..person.clone()
        };
        let several = match app.look_up(self.sends, &looked_for, among, now()).await? {
            Step::Make(_) | Step::Unclear(Unclear::NoFullName) => return Ok(None),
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

/// The way to an app for one step. Many questions can lie between what was read here and the moment when something is
/// written there, each of half a minute, and what is deleted does not come back. So it is read once more right before
/// each request that is more than a question. Only then it is noted what the app is told, and that it is to make an
/// account.
struct AsRead<'a, S> {
    accounts: &'a Accounts<'a, S>,
    to: &'a ToSettle,
    /// The address that it is told.
    tells: Option<&'a str>,
    /// Why nothing was sent.
    stopped: OnceLock<Stop>,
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
        if let Some(address) = self.tells {
            let makes = method == Method::Post;
            let noted = store.note_address_told(owner, app, &self.to.with, member, address, makes);
            noted.await.map_err(NotDone::silence)?;
        }
        Ok(())
    }
}

impl<S: Sends> Sends for AsRead<'_, S> {
    async fn send(&self, request: Request) -> Result<Answer, NotSent> {
        if request.method != Method::Get
            && let Err(stopped) = self.may_write(request.method).await
        {
            // Whoever takes the step looks here before anything that is made of the answer.
            _ = self.stopped.set(stopped);
            return Err(NotSent::Address);
        }
        self.accounts.sends.send(request).await
    }
}

fn can_come_late() -> NotDone {
    NotDone::doubt(
        "The app did not say whether it made an account, and can still make it. It is looked for once more.",
    )
}

fn is_deleted(to: &ToSettle) -> bool {
    to.with.connection.closing == hallkeep_core::provisioning::Closing::Delete
}

fn kept(waits: &Waits) -> Result<String, NotDone> {
    serde_json::to_string(waits).map_err(NotDone::silence)
}

#[cfg(test)]
mod tests;
