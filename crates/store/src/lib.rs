//! Everything Hallkeep keeps in Postgres: the migrations, all the SQL, and the walls that keep one
//! organization's rows from another. It depends on `core`, whose traits it implements, and on no
//! other crate of ours. No other crate writes SQL.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hallkeep_core::{
    AppId, ConnectedApp, Guarded, Installation, Outage, PersonId, RefreshRow, RequestId, Yes,
};
use sqlx::PgPool;
use tokio::sync::Semaphore;
use tokio::time::Instant;
use uuid::Uuid;

use together::Together;
use turns::Turns;

mod access;
mod after_restore;
mod agent_sign_ins;
mod answers;
mod approvals;
mod apps;
mod asking;
mod at_customer;
mod audit;
mod called;
#[cfg(test)]
mod changes;
mod codes;
mod customer_logins;
mod customers;
mod deletions;
mod departures;
mod domains;
mod ending;
mod error;
mod explain;
mod forgetting;
mod front_check;
mod grants;
mod groups;
mod home;
mod invitations;
mod jobs;
mod keys;
mod large;
mod leave_dates;
mod looks;
mod lost_keys;
mod mail;
mod manage;
mod means;
mod moving;
mod not_come;
mod oidc;
mod only_outside;
mod organization;
mod outside_accounts;
mod outside_answers;
#[cfg(test)]
mod outside_believed;
#[cfg(test)]
mod outside_in_use;
#[cfg(test)]
mod outside_logins;
mod outside_new;
mod outside_people;
#[cfg(test)]
mod outside_saml;
mod outside_settings;
mod outside_switch;
mod people;
mod plans;
mod previews;
mod provisioning;
mod restored;
mod roles;
mod saml;
mod saml_keys;
mod scope;
mod sessions;
mod settling;
mod setup;
mod sign_ups;
mod signin;
mod signing;
#[cfg(test)]
mod strangers;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod together;
mod tokens;
mod touches;
mod tries;
mod turns;
mod waiting;
#[cfg(test)]
mod walls;

pub use domains::{DOMAINS_DUE_AT_A_TIME, Due as DueDomain};
pub use ending::MaybeTwoPeople;
pub use error::{Error, Result, Taken};
pub use lost_keys::{Judged, LostSaml, LostSealed, LostThing, SealedValue, SealedWhat, TakeOut};
pub use organization::LockedOut;
pub use people::{Holder, NewOrganization, Standing, Vouched};
pub use restored::{CameBack, Connected, Restored, ToLookAt};
pub use scope::{AsPerson, InOrganization, Joining, System, Tx};
pub use setup::{FEWEST_CONNECTIONS, SetupError, USUAL_CONNECTIONS, migrate};
pub use signin::{Owner, Recovery};
pub use signing::{JudgedKeys, PastKeyRow, SigningKeyChange, SigningKeyRow};

/// The database, ready for use. It is cheap to clone, and the clones share their connections.
///
/// There is no way to its connections but a transaction for a scope: see [`Store::in_organization`].
#[derive(Clone)]
pub struct Store {
    /// The connections this uses: those for signing in, and for judging access. No list and no change
    /// takes one of them, so that nobody is kept from signing in by what admins do.
    pool: PgPool,
    role: setup::Role,
    /// How long a lost database is waited for.
    patience: Duration,
    /// How many transactions are open, to tell a database that is busy from one that is away.
    open: Arc<AtomicU32>,
    /// The most that were open at once since [`Store::let_go_of_spare_connections`] last looked.
    most: Arc<AtomicU32>,
    /// When the database last began a transaction for anybody here.
    heard: Arc<Mutex<Option<Instant>>>,
    /// How long its transactions wait for what is locked, and for an answer.
    limits: scope::Limits,
    /// For finding out who calls the API, which every request begins with.
    judging: Lane,
    /// For the lists that the API reads.
    reading: Lane,
    /// For changes, of which each organization makes one at a time.
    changing: Lane,
    turns: Arc<Turns>,
    /// Whoever signs up to an organization waits here first, so that one of them at most stands in the line of
    /// its changes.
    signing_up: Arc<Turns>,
    /// The keys of one organization, or one session, are looked up over half of the connections there
    /// are for it, at most.
    callers: Arc<Turns>,
    known: Arc<keys::Known>,
    /// Each organization reads over half of the connections there are for it, at most.
    readers: Arc<Turns>,
    /// What strangers try is counted over half of the connections for signing in, at most.
    counting: Arc<Turns>,
    /// So is what one person asks who is signed in, in however many browsers.
    people: Arc<Turns>,
    /// For noting that people are there: [`setup`] says how many at once.
    noting: Arc<Semaphore>,
    /// The app that asks, if it is one that has shown who it is. It has a line of its own among those of
    /// people.
    asked_by: Option<AppId>,
    /// A person's yes to the one change that this copy of it is for.
    yes: Option<Arc<Yes>>,
    /// Whether Hallkeep has a mail server. Without one a code by mail lets nobody in.
    sends_mail: bool,
    /// The turn that a request has among those of people, if it keeps it: see
    /// [`Connections::in_one_turn`](hallkeep_core::Connections::in_one_turn).
    kept: Option<turns::Kept>,
    memory: Arc<tries::Memory>,
    pages: Arc<Pages>,
    /// How many letters each organization may send in a day through the installation's mail server.
    letters_a_day: i64,
    /// How many letters to people who sign up one app can have without an answer: [`Try::limits_with`].
    sign_up_letters: u32,
    /// How many transactions were begun.
    #[cfg(any(test, feature = "testing"))]
    begun: Arc<AtomicU32>,
}

/// What strangers ask for, with each page and with each secret that they made up. The test
/// `strangers` finds what is asked for them in another way.
#[derive(Default)]
struct Pages {
    keys: Together<[u8; 32], hallkeep_core::KeyRow>,
    installation: Together<(), Installation>,
    /// By their client ids.
    apps: Together<String, ConnectedApp>,
    /// With SAML, by their organizations and what they call themselves.
    saml_apps: Together<(Uuid, String), Vec<hallkeep_core::SamlApp>>,
    /// Those by their own ids.
    saml_apps_by_id: Together<(Uuid, Uuid), hallkeep_core::SamlApp>,
    /// By their organizations. None where what is stored is not whole.
    saml_keys: Together<Uuid, Option<hallkeep_core::SamlKeys>>,
    /// Those of apps.
    origins: Together<String, ()>,
    /// Whose they are, and of which sign-in to an app.
    codes: Together<[u8; 32], oidc::FoundCode>,
    refresh_tokens: Together<[u8; 32], RefreshRow>,
    /// The keys that the tokens of agents stand for.
    agent_tokens: Together<[u8; 32], ([u8; 32], time::OffsetDateTime)>,
    /// The organizations of their codes and refresh tokens.
    agent_codes: Together<[u8; 32], hallkeep_core::OrganizationId>,
    /// By the ids that apps know them by.
    app_sessions: Together<Uuid, oidc::FoundSignIn>,
    requests: Together<(RequestId, [u8; 32]), waiting::Kept>,
    /// Whose apps are, and how they look.
    apps_shown: Together<hallkeep_core::AppId, hallkeep_core::OfApp>,
    /// The look of the only organization.
    only_look: Together<(), (String, hallkeep_core::Look)>,
    outside_buttons: Together<hallkeep_core::WhoseLogins, Vec<hallkeep_core::OutsideButton>>,
    /// The pictures of looks, by their organizations and hashes.
    pictures: Together<(Uuid, String), Arc<[u8]>>,
    /// Apps behind a front check, by their hosts.
    guarded: Together<String, Guarded>,
    /// By their links.
    invitations: Together<[u8; 32], hallkeep_core::OfLink>,
    /// Apps that take people who sign up.
    sign_ups: Together<Uuid, hallkeep_core::TakesPeople>,
    /// The cookies on the hosts of those apps.
    front_cookies: Together<[u8; 32], PersonId>,
    /// Whether setup has been done.
    is_set_up: Together<(), ()>,
}

/// Connections for one kind of work.
#[derive(Clone)]
struct Lane {
    pool: PgPool,
    open: Arc<AtomicU32>,
    most: Arc<AtomicU32>,
}

/// So many connections of each kind are left open, however little is asked.
const KEPT: u32 = 2;

impl Lane {
    /// Whether a connection is neither idle nor used by a transaction: the one of someone who gave up,
    /// until its answer has come, or one that is just being taken.
    fn has_one_left_behind(&self) -> bool {
        let size = usize::try_from(self.pool.size()).unwrap_or(usize::MAX);
        let open = usize::try_from(self.open.load(Ordering::Relaxed)).unwrap_or(usize::MAX);
        size.saturating_sub(self.pool.num_idle()) > open
    }

    async fn let_go_of_spare(&self) {
        let now = self.open.load(Ordering::Relaxed);
        let kept = self.most.swap(now, Ordering::Relaxed).max(KEPT);
        while self.pool.size() > kept
            && let Some(spare) = self.pool.try_acquire()
        {
            // It is closed as far as this is concerned, whether or not the database heard of it.
            let _ = spare.close().await;
        }
    }
}

impl hallkeep_core::Storage for Store {
    type Error = Error;

    fn outage(error: &Error) -> Option<Outage> {
        match error {
            Error::Unavailable | Error::Full | Error::Interrupted => Some(Outage::Away),
            // It ended at this moment. Whoever comes again is told what everybody is told who finds nothing there.
            Error::Ended => Some(Outage::Busy),
            Error::Busy | Error::TooLong => Some(Outage::Busy),
            _ => None,
        }
    }
}

impl Store {
    /// The same database, for whoever waits less long for it when it is lost.
    pub fn with_patience(&self, patience: Duration) -> Self {
        Self {
            patience,
            ..self.clone()
        }
    }

    /// The same, for a Hallkeep that has a mail server or has none. Until it is said there is none.
    pub fn with_mail(&self, sends_mail: bool) -> Self {
        Self {
            sends_mail,
            ..self.clone()
        }
    }

    /// The same, with as many letters a day for each organization as whoever runs it says.
    pub fn with_letters_a_day(&self, letters_a_day: i64) -> Self {
        Self {
            letters_a_day,
            ..self.clone()
        }
    }

    /// The same, with as many letters to people who sign up as whoever runs it says.
    pub fn with_sign_up_letters(&self, sign_up_letters: u32) -> Self {
        Self {
            sign_up_letters,
            ..self.clone()
        }
    }

    /// Closes the connections that nothing needed at once since this was last asked, down to two of each kind.
    ///
    /// Each holds what Postgres keeps of every statement that it has run, which is megabytes. The pool hands
    /// them out in turn, and what Hallkeep looks for by itself asks every second, so none is ever idle long
    /// enough for the library to close it.
    pub async fn let_go_of_spare_connections(&self) {
        let own = self.own_lane();
        for lane in [&own, &self.judging, &self.reading, &self.changing] {
            lane.let_go_of_spare().await;
        }
    }

    /// Why someone gives up who has waited since then. The database is away only where nobody here has heard
    /// from it meanwhile. Otherwise it is there, and there is too much to do.
    fn gives_up(&self, since: Instant) -> Error {
        let heard = *self.heard.lock().unwrap_or_else(PoisonError::into_inner);
        if heard.is_some_and(|heard| heard >= since) {
            Error::Busy
        } else {
            Error::Unavailable
        }
    }

    fn has_heard(&self) {
        *self.heard.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    /// The connections that this uses.
    fn own_lane(&self) -> Lane {
        Lane {
            pool: self.pool.clone(),
            open: self.open.clone(),
            most: self.most.clone(),
        }
    }

    /// The same, over the connections of another kind of work.
    fn over(&self, lane: &Lane, limits: scope::Limits) -> Self {
        let Lane { pool, open, most } = lane.clone();
        #[cfg(any(test, feature = "testing"))]
        let limits = match self.limits {
            scope::Limits::PATIENT => scope::Limits::PATIENT,
            _ => limits,
        };
        Self {
            pool,
            open,
            most,
            limits,
            ..self.clone()
        }
    }
}
