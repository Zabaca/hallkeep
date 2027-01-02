//! Reads the whole list of accounts in an app and works out what would be done there, for somebody to look at.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use hallkeep_core::provisioning::{
    Everybody, Kind, Line, NewPreview, OwnConnection, Side, State, StillUsed, Stopped, ToRead,
};
use hallkeep_core::{Job, MembershipId};
use hallkeep_scim::{AccountId, App, Fault, Listing, Person, Profile, Sends, Should, Step, Waits};
use serde_json::json;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use uuid::Uuid;

use super::{
    Accounts, Stop, Touched, asked_about, beside, has_none, is_still_asked, is_waiting, later,
    leaving, now, of_the_app, person, turned_off_if, waits_of,
};
use crate::jobs::NotDone;

/// How long the reading of one list waits in all because the app asks to. After that it is begun anew, later.
const WAITS_FOR: Duration = Duration::from_secs(5 * 60);
/// When it does not say for how long.
const A_WHILE: Duration = Duration::from_secs(10);

/// None for somebody of whom the app may not be told.
fn told(one: &ToRead) -> Option<Person> {
    let should = match (one.side, &one.address) {
        (Side::HaveNone | Side::Stays, _) => Should::HaveNone,
        (Side::Have, None) => return None,
        (Side::Have, Some(address)) => Should::Have(Profile {
            address: address.clone(),
            user_name: one.name_there.clone(),
            name: one.name.clone(),
            given_name: one.given_name.clone(),
            family_name: one.family_name.clone(),
        }),
    };
    Some(person(&one.known, should))
}

/// What was read, with nobody left out: neither whoever may not be told of nor an account that is in no step.
///
/// A step says what is done when it is their turn. So it is worked out here for those who should have no account as it is
/// then.
fn worked_out(
    app: &App,
    people: &[ToRead],
    everybody: &Everybody,
    listing: &Listing,
    (state, asked_by): (State, Option<Uuid>),
) -> Result<NewPreview, NotDone> {
    let by_id: HashMap<MembershipId, &ToRead> =
        people.iter().map(|one| (one.known.member, one)).collect();
    let before: HashMap<MembershipId, Waits> = people
        .iter()
        .filter_map(|one| Some((one.known.member, waits_of(one.waits.as_deref())?)))
        .collect();
    let is_free = |id: &AccountId| leaving::is_nobodys(id, everybody);
    let mut said = HashMap::new();
    let (mut asked, mut asked_here) = (Vec::new(), Vec::new());
    let mut all: Vec<_> = people.iter().filter_map(told).collect();
    for person in &mut all {
        let before = before.get(&person.id);
        person.turned_off = before.and_then(leaving::turned_off);
        if let Some(theirs) = leaving::after_their_yes(person, before, now(), is_free) {
            person.clone_from(&theirs);
            said.insert(person.id, theirs);
        }
        let had = by_id.get(&person.id).map_or(&[][..], |one| &one.had);
        asked.extend(leaving::asked(person, before, had, is_free));
        asked_here.extend(asked_about(person, before, is_free));
    }
    let unsure = || NotDone::doubt(Fault::NotSure);
    let preview = app.preview(&all, everybody, listing).ok_or_else(unsure)?;

    let mut others: HashMap<MembershipId, Vec<(AccountId, Step)>> = HashMap::new();
    let mut ids = HashSet::new();
    let steps = app.steps_alone(&asked, everybody, listing);
    for (person, step) in asked.iter().zip(steps) {
        let shown = by_id.get(&person.id).map_or("", |one| &one.shown);
        let step = leaving::has_something(step, person, shown);
        if let Some(id) = person.account.clone().filter(|_| leaving::is_open(&step)) {
            ids.insert(id.clone());
            others.entry(person.id).or_default().push((id, step));
        }
    }
    let known: HashMap<_, _> = all
        .iter()
        .map(|one| (one.id, one.account.as_ref()))
        .collect();
    let steps = preview.steps.iter().filter_map(|(id, step)| {
        let others = others.get(id)?;
        let known = known.get(id).copied().flatten();
        Some((*id, leaving::beside_others(step, known, others)))
    });
    let mut steps: HashMap<_, _> = steps.collect();
    let is_asked: HashSet<_> = steps.keys().copied().collect();
    let have_none = preview.steps.iter().filter(|(_, step)| has_none(step));
    let have_none: HashSet<_> = have_none.map(|(id, _)| *id).collect();
    asked_here.retain(|person| have_none.contains(&person.id));
    let there = app.steps_alone(&asked_here, everybody, listing);
    for (person, step) in asked_here.into_iter().zip(there) {
        if is_still_asked(&step) {
            ids.extend(person.account);
            steps.insert(person.id, step);
        }
    }
    let preview = app.with_steps(preview, steps, &ids).ok_or_else(unsure)?;
    let mut lines = Vec::with_capacity(people.len() + preview.not_known.len());
    for (id, step) in &preview.steps {
        let one = by_id.get(id);
        let before_it = (before.get(id), one.is_some_and(|one| one.only_off));
        let is_waiting = is_asked.contains(id) || is_waiting(step, before_it, said.get(id));
        let is_unsure = matches!(before_it.0, Some(Waits::MayBeThere(_)));
        let kind = match step.kind() {
            // Somebody is still to look in the app, since one may be there that its list does not lead to.
            Kind::Fits if is_unsure && one.is_some_and(|one| one.side == Side::HaveNone) => {
                Kind::Asks
            }
            Kind::Delete if state == State::On && !is_waiting => Kind::DeleteAtOnce,
            kind => kind,
        };
        lines.push(Line {
            member: one.map(|one| (*id, one.side)),
            kind,
            step: Some(serde_json::to_string(step).map_err(NotDone::silence)?),
            used: StillUsed::No,
            not_theirs: one.map_or_else(Vec::new, |one| one.known.not_theirs.clone()),
        });
    }
    // An account that is known as theirs stays as it was, and it is theirs still.
    let not_told = || people.iter().filter(|one| told(one).is_none());
    let theirs: HashSet<&str> = not_told()
        .filter_map(|one| one.known.id.as_deref())
        .collect();
    let (own, not_known): (Vec<_>, Vec<_>) = preview
        .not_known
        .iter()
        .partition(|account| theirs.contains(account.id.as_str()));
    let own: HashMap<_, _> = own.into_iter().map(|one| (one.id.as_str(), one)).collect();
    for one in not_told() {
        let own = one.known.id.as_deref().and_then(|id| own.get(id));
        lines.push(Line {
            member: Some((one.known.member, one.side)),
            kind: Kind::NotTold,
            step: own.map(|account| json!({ "account": account }).to_string()),
            used: StillUsed::No,
            not_theirs: one.known.not_theirs.clone(),
        });
    }
    for account in not_known {
        let of = App::of_whom(account, everybody);
        lines.push(Line {
            member: None,
            kind: if of.is_empty() {
                Kind::OfNobody
            } else {
                Kind::OfOthers
            },
            step: Some(json!({ "account": account, "of": of }).to_string()),
            used: StillUsed::No,
            not_theirs: Vec::new(),
        });
    }
    let left_out = preview.left_out.iter();
    Ok(NewPreview {
        print: *preview.print.as_bytes(),
        asked_by,
        unread: u32::try_from(preview.unread).unwrap_or(u32::MAX),
        left_out: left_out.map(|id| id.as_str().to_owned()).collect(),
        lines,
    })
}

impl<S: Sends> Accounts<'_, S> {
    /// Keeps what would be done. When the list cannot be read of an app that is being set up, it stops and says why.
    /// One that is looked after already goes on, as long as only its list is at fault, and the list is read again later.
    pub async fn read(&self, job: &Job, asked_by: Option<Uuid>) -> Result<(), NotDone> {
        let Some(with) = self.connection().await? else {
            return Ok(());
        };
        match with.state {
            State::Stopped(_) => return Ok(()),
            State::NewToken => {
                return Err(NotDone::doubt(
                    "It is not known yet whether the new token is for the same app.",
                ));
            }
            State::SettingUp | State::On => {}
        }
        if asked_by.is_none() {
            let early = self.store.look_comes_too_early(job, self.owner, self.app);
            if with.state != State::On || early.await.map_err(NotDone::silence)? {
                return Ok(());
            }
        }
        match self.all_there(&with).await {
            Ok((app, listing, people)) => {
                let everybody = Everybody::read(self.store, self.owner, self.app).await;
                let everybody = everybody.map_err(NotDone::silence)?;
                // For thousands it takes a second, in which nothing else would go on beside it.
                let new = spawn_blocking(move || {
                    worked_out(&app, &people, &everybody, &listing, (with.state, asked_by))
                });
                let mut new = new.await.map_err(NotDone::silence)??;
                self.mark_what_stays(&mut new).await?;
                let kept = self
                    .store
                    .keep_preview((self.owner, self.app), &with, &new)
                    .await;
                if kept.map_err(NotDone::silence)? {
                    return Ok(());
                }
                Err(NotDone::doubt(
                    "The app was connected otherwise while its list was read.",
                ))
            }
            Err(Stop::NotDone(why)) => Err(why),
            Err(Stop::TokenLost) => self.stop(&with, Stopped::TokenLost).await.map(drop),
            Err(Stop::Again | Stop::NotAsAgreed | Stop::TooMany) => {
                Err(NotDone::doubt(Fault::Different))
            }
            Err(Stop::Fault(fault)) => {
                if let Some(later) = later(fault) {
                    return Err(later);
                }
                let why = if with.state == State::On {
                    // One bad page is only that, and those who leave are closed out meanwhile.
                    let why = self.of_the_app(&with, fault).await?;
                    why.ok_or_else(|| NotDone::doubt(fault))?
                } else if fault == Fault::Endless {
                    Stopped::TooSlow
                } else {
                    of_the_app(fault).unwrap_or(Stopped::NotScim)
                };
                self.stop(&with, why).await.map(drop)
            }
        }
    }

    /// Of those who should have none, only whoever has an open account is asked about.
    async fn mark_what_stays(&self, new: &mut NewPreview) -> Result<(), NotDone> {
        let is_out = |line: &Line| {
            let member = line.member.filter(|(_, side)| *side == Side::HaveNone);
            member.filter(|_| line.kind.is_of_an_open_one())
        };
        let out: Vec<_> = new.lines.iter().filter_map(is_out).collect();
        let out: Vec<_> = out.into_iter().map(|(id, _)| id).collect();
        let still_have = self.store.who_still_has(self.owner, self.app, &out).await;
        let still_have = still_have.map_err(NotDone::silence)?;
        for line in &mut new.lines {
            let Some((id, _)) = is_out(line) else {
                continue;
            };
            if still_have.contains(&id) {
                line.kind = Kind::Stays;
            } else {
                self.mark_whose_it_can_be(id, line).await?;
            }
        }
        Ok(())
    }

    /// An account that can be somebody else's is not closed before a person has said so, and not deleted. One that somebody
    /// else still uses is left as it is, also after a yes. It is said of what a person is asked about already too: they may
    /// be about to close it in the app.
    async fn mark_whose_it_can_be(&self, id: MembershipId, line: &mut Line) -> Result<(), NotDone> {
        let step = line.step.as_deref().map(serde_json::from_str::<Step>);
        let Some(step) = step.transpose().map_err(NotDone::silence)? else {
            return Ok(());
        };
        let Some(account) = step.asks_about() else {
            return Ok(());
        };
        let is_used = self
            .still_used(&Touched::of_whoever_left(id, account, beside(&step)))
            .await?;
        if is_used == StillUsed::Yes || matches!(step, Step::Unclear(_)) {
            line.kind = Kind::Asks;
            line.used = is_used;
            return Ok(());
        }
        let (now, is_unsure) = turned_off_if(is_used, step.clone());
        if now != step {
            line.step = Some(serde_json::to_string(&now).map_err(NotDone::silence)?);
            line.kind = now.kind();
        }
        if is_unsure {
            line.kind = Kind::Asks;
            line.used = is_used;
        }
        Ok(())
    }

    /// The whole list, with the accounts that are known and that it leaves out, and whom it is read for.
    async fn all_there(&self, with: &OwnConnection) -> Result<(App, Listing, Vec<ToRead>), Stop> {
        let app = self.reached(with)?;
        let mut listing = Listing::new();
        let mut room = WAITS_FOR;
        loop {
            match self.read_through(&app, &mut listing).await {
                // It goes on where it stopped. An app that has said nothing yet, and not for how long either, is
                // away, and is asked again when the job comes back.
                Err(Stop::Fault(Fault::Busy { wait }))
                    if (wait.is_some() || listing.has_begun())
                        && wait.unwrap_or(A_WHILE) <= room =>
                {
                    let wait = wait.unwrap_or(A_WHILE).max(Duration::from_secs(1));
                    room = room.saturating_sub(wait);
                    sleep(wait).await;
                }
                Ok(people) => return Ok((app, listing, people)),
                Err(why) => return Err(why),
            }
        }
    }

    async fn read_through(&self, app: &App, listing: &mut Listing) -> Result<Vec<ToRead>, Stop> {
        app.read_on(self.sends, listing, now()).await?;
        // It can take minutes until here.
        let people = self.store.who_is_to_read(self.owner, self.app).await;
        let people = people.map_err(NotDone::silence)?;
        let mut all = Vec::with_capacity(people.len());
        for one in &people {
            let known = person(&one.known, Should::HaveNone);
            let before = waits_of(one.waits.as_deref());
            let theirs = told(one).unwrap_or_else(|| known.clone());
            all.extend(leaving::asked(&theirs, before.as_ref(), &one.had, |_| true));
            all.extend(asked_about(&theirs, before.as_ref(), |_| true));
            all.push(known);
        }
        app.ask_for(self.sends, &all, listing, now()).await?;
        Ok(people)
    }
}
