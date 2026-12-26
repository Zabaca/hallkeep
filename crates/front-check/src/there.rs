//! Noting that people are there, after they were answered.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hallkeep_core::{FrontChecks, Granted, OrganizationId, SessionId};
use time::OffsetDateTime;
use tokio::sync::Semaphore;

/// How many are noted at once. Each takes one of the connections that people sign in over.
const AT_ONCE: usize = 2;
/// How many can wait for that. Whoever finds it full is noted at their next request.
const MOST: usize = 1000;

type Whom = (SessionId, OrganizationId);

/// What is under way. None of it is in the way of an answer, and what waits when the program stops is
/// lost: then they seem to have been away for longer than they were.
#[derive(Clone)]
pub(crate) struct Notes {
    /// One for each session and organization, or the pictures of one page would fill it.
    whom: Arc<Mutex<HashSet<Whom>>>,
    at_once: Arc<Semaphore>,
}

impl Default for Notes {
    fn default() -> Self {
        Self {
            whom: Arc::default(),
            at_once: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }
}

/// A place among them, which is free again when this is dropped, whatever came of the note.
struct Place {
    notes: Notes,
    whom: Whom,
}

impl Notes {
    fn all(&self) -> MutexGuard<'_, HashSet<Whom>> {
        self.whom.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// None when that is under way already, or too much is.
    fn place(&self, whom: Whom) -> Option<Place> {
        let mut all = self.all();
        let is_new = all.len() < MOST && all.insert(whom);
        is_new.then(|| Place {
            notes: self.clone(),
            whom,
        })
    }

    /// Notes it soon, for someone who is let through. When it fails they seem to have been away for
    /// longer than they were, never for less, so it closes the app to nobody at this moment.
    pub fn note<S: FrontChecks + 'static>(
        &self,
        storage: S,
        granted: Granted,
        last_seen: OffsetDateTime,
        now: OffsetDateTime,
    ) {
        let whom = granted.session().zip(Some(granted.organization().id));
        let Some(place) = whom.and_then(|whom| self.place(whom)) else {
            return;
        };
        tokio::spawn(async move {
            let _turn = place.notes.at_once.acquire().await;
            if let Err(error) = storage.note_there(&granted, last_seen, now).await {
                tracing::warn!(
                    code = "presence_not_noted",
                    %error,
                    "it could not be noted that someone is at work in an app: they may have to sign in again too early"
                );
            }
        });
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.notes.all().remove(&self.whom);
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn whom(session: usize, organization: u128) -> Whom {
        let session = u128::try_from(session).unwrap();
        (
            SessionId::from_uuid(Uuid::from_u128(session)),
            OrganizationId::from_uuid(Uuid::from_u128(organization)),
        )
    }

    #[test]
    fn a_flood_does_not_pile_up_and_a_place_is_free_again() {
        let notes = Notes::default();
        let first = notes.place(whom(0, 1));
        assert!(first.is_some());
        // The pictures of one page.
        assert!(notes.place(whom(0, 1)).is_none());
        // The same browser in the app of another organization.
        let mut places = vec![notes.place(whom(0, 2)).unwrap()];
        places.extend((1..MOST - 1).map(|session| notes.place(whom(session, 1)).unwrap()));
        assert!(notes.place(whom(MOST, 1)).is_none());
        drop(first);
        assert!(notes.place(whom(0, 1)).is_some());
        drop(places);
        assert!(notes.all().is_empty());
    }
}
