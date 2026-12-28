//! Reads the whole list of accounts in an app and works out what would be done there, for somebody to look at.

use std::collections::HashMap;
use std::time::Duration;

use hallkeep_core::provisioning::{
    Everybody, Kind, Line, NewPreview, OwnConnection, Side, State, Stopped, ToRead,
};
use hallkeep_core::{Job, MembershipId};
use hallkeep_scim::{App, Fault, Listing, Person, Profile, Sends, Should};
use serde_json::json;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use uuid::Uuid;

use super::{Accounts, Stop, later, now, of_the_app, person};
use crate::jobs::NotDone;

/// How long the reading of one list waits in all because the app asks to. After that it is begun anew, later.
const WAITS_FOR: Duration = Duration::from_secs(5 * 60);
/// When it does not say for how long.
const A_WHILE: Duration = Duration::from_secs(10);

/// None for somebody of whom the app may not be told.
fn told(one: &ToRead) -> Option<Person> {
    let should = match (one.side, &one.address) {
        (Side::HaveNone, _) => Should::HaveNone,
        (Side::Have, None) => return None,
        (Side::Have, Some(address)) => Should::Have(Profile {
            address: address.clone(),
            name: one.name.clone(),
            given_name: one.given_name.clone(),
            family_name: one.family_name.clone(),
        }),
    };
    Some(person(&one.known, should))
}

/// What was read, with nobody left out: neither whoever may not be told of nor an account that is in no step.
fn worked_out(
    app: &App,
    people: &[ToRead],
    everybody: &Everybody,
    listing: &Listing,
    (state, asked_by): (State, Option<Uuid>),
) -> Result<NewPreview, NotDone> {
    let by_id: HashMap<MembershipId, &ToRead> =
        people.iter().map(|one| (one.known.member, one)).collect();
    let all: Vec<_> = people.iter().filter_map(told).collect();
    let preview = app.preview(&all, everybody, listing);
    let preview = preview.ok_or_else(|| NotDone::doubt(Fault::NotSure))?;
    let mut lines = Vec::with_capacity(people.len() + preview.not_known.len());
    for (id, step) in &preview.steps {
        let one = by_id.get(id);
        // As settling does it.
        let is_waiting = step.waits_for_a_person() || one.is_some_and(|one| one.is_asked);
        let kind = match step.kind() {
            Kind::Delete if state == State::On && !is_waiting => Kind::DeleteAtOnce,
            kind => kind,
        };
        lines.push(Line {
            member: one.map(|one| (*id, one.side)),
            kind,
            step: Some(serde_json::to_string(step).map_err(NotDone::silence)?),
        });
    }
    for one in people.iter().filter(|one| told(one).is_none()) {
        lines.push(Line {
            member: Some((one.known.member, one.side)),
            kind: Kind::NotTold,
            step: None,
        });
    }
    for account in &preview.not_known {
        let of = App::of_whom(account, everybody);
        lines.push(Line {
            member: None,
            kind: if of.is_empty() {
                Kind::OfNobody
            } else {
                Kind::OfOthers
            },
            step: Some(json!({ "account": account, "of": of }).to_string()),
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
                let new = new.await.map_err(NotDone::silence)??;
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
            Err(Stop::Again | Stop::NotAsAgreed) => Err(NotDone::doubt(Fault::Different)),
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
        let all: Vec<_> = people
            .iter()
            .map(|one| person(&one.known, Should::HaveNone))
            .collect();
        app.ask_for(self.sends, &all, listing, now()).await?;
        Ok(people)
    }
}
