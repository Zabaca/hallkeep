//! The only way to the database: a transaction that is open for one scope.
//!
//! The scope is held twice. A query takes its organization from the transaction's type and names it
//! in its `WHERE`, and Postgres itself lets no other row through (the walls, in the first migration).
//! Both the scope and the role that the walls bind are set for the transaction alone and by the same
//! message that begins it, so there is no moment without them and nothing to clean up after.

use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use hallkeep_core::{
    Acting, Actor, AppId, Event, Has, NotAllowed, OrganizationId, PersonId, PlanFailure, SessionId,
    Word,
};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::QueryScalar;
use sqlx::{AssertSqlSafe, Executor, PgConnection, Postgres, Row, Transaction};
use tokio::time::{Instant, sleep, timeout, timeout_at};
use uuid::Uuid;

use crate::approvals::Watched;
use crate::error::{Error, Result};
use crate::means::has;
use crate::sessions::{not_disabled, still_open};
use crate::setup::PATIENCE;
use crate::turns::{Caller, Turn, Turns};
use crate::{Lane, Store};

/// When a connection breaks without a word, Postgres does not notice, and what the transaction had
/// locked stays locked. So Postgres ends one that does nothing for this long...
const IDLE: Duration = Duration::from_secs(5);
/// ...and nothing waits for longer than this. What `lock` says is for what another has locked. With
/// `IDLE` it leaves time to try again before the caller has waited for `Store::patience`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    lock: Duration,
    statement: Duration,
    idle: Duration,
}

impl Limits {
    /// No query of ours takes 15 seconds. Whoever asked has given up by then, which Postgres does not
    /// notice while it works.
    pub const USUAL: Self = Self {
        lock: Duration::from_secs(4),
        statement: Duration::from_secs(15),
        idle: IDLE,
    };
    /// Where it is not known yet who asks. There are few connections for signing in, and a statement that
    /// goes wrong holds one for as long as this. Waiting for a lock counts in a statement's time, and
    /// only a lock that is given up is asked for again, so that comes first.
    pub const STRANGER: Self = Self {
        lock: Duration::from_secs(1),
        statement: Duration::from_secs(2),
        idle: IDLE,
    };
    /// A change that hangs lets go of its organization after this, in every copy of the program, so
    /// that what takes something away is waited for no longer than that for each copy.
    const CHANGE: Self = Self {
        lock: Duration::from_secs(2),
        statement: Duration::from_secs(4),
        idle: IDLE,
    };
    /// Every list has an index in its order. What takes longer reads far more than it answers with.
    const LIST: Self = Self {
        lock: Duration::from_secs(1),
        statement: Duration::from_secs(1),
        idle: IDLE,
    };
    /// See [`crate::testing::patient`].
    #[cfg(any(test, feature = "testing"))]
    pub const PATIENT: Self = Self {
        lock: Duration::from_secs(60),
        statement: Duration::from_secs(60),
        idle: Duration::from_secs(60),
    };

    /// For the transaction from here on. Nobody waits for a lock for longer than until then.
    fn sql(self, until: Instant) -> String {
        let left = until.saturating_duration_since(Instant::now());
        // Nothing would mean no limit.
        let lock = left.clamp(Duration::from_millis(100), self.lock);
        let statement = self.statement.as_millis();
        format!(
            "{}; SET LOCAL statement_timeout = {statement}",
            limits(lock, self.idle)
        )
    }
}

/// How long a plan goes on while someone waits for it who takes something away...
const PLAN_ALONE: Duration = Duration::from_millis(500);
/// ...and how long at most.
const PLAN_LONGEST: Duration = Duration::from_secs(8);
const LOOKS_WHO_WAITS: Duration = Duration::from_millis(20);
/// How often it asks the database who waits in another copy of the program.
const LOOKS_ELSEWHERE: Duration = Duration::from_millis(250);
/// How many rows one statement of a plan writes. The database ends a statement before it hears that
/// whoever sent it has given up.
pub(crate) const ROWS_AT_ONCE: usize = 1000;

/// The rows of one organization.
#[derive(Clone, Copy, Debug)]
pub struct InOrganization {
    id: OrganizationId,
    /// See [`Tx::in_one_that_may_have_ended`].
    even_ended: bool,
}

/// One person, their memberships, and what hangs on those that have not ended.
#[derive(Clone, Copy, Debug)]
pub struct AsPerson(PersonId);

/// The same person, with what they have through an organization that has ended and is not removed yet. It is for asking
/// whether they still have an app, and nothing that somebody is shown comes from here.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AsOneWhoStillHas(PersonId);

/// Both of the above, for one person becoming a member of one organization. A membership can be
/// created in no other scope.
#[derive(Clone, Copy, Debug)]
pub struct Joining(OrganizationId, PersonId);

/// Work that has to find the organization or the person first, or that belongs to neither. What each
/// one may see is little, and is written in the walls under the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    /// Making the issuer and the first organization.
    Setup,
    /// What an operator does from the machine itself.
    Operator,
    /// Making a customer of an app. It sees no organization but the one that it makes.
    NewCustomer,
    /// An app by the id it sends.
    FindApp,
    /// A person by a verified address, a passkey or a recovery link.
    FindPerson,
    /// A session by its cookie.
    FindSession,
    /// A code, a refresh token or an app session by what an app sends.
    FindToken,
    /// An agent's key by what the agent sends.
    FindKey,
    /// An invitation by its link.
    FindInvitation,
    /// Whose customer an organization is: the titles of one organization and of one app, and nothing else. See
    /// [`Maker`].
    Maker,
    /// What a browser is in the middle of, before it is known who is there.
    SignIn,
    /// The issuer's signing keys, and the check values of the key ring.
    Signing,
    /// The next job of any organization.
    Jobs,
    /// How often something was tried, whoever it was.
    Tries,
    /// Removing what has expired.
    Upkeep,
    /// Removing all that an organization had which ended long ago (refusal R53).
    Removal,
    /// Whether one person still has an app: see [`AsOneWhoStillHas`]. Without a person it sees nothing.
    StillHas,
}

impl System {
    #[cfg(test)]
    pub(crate) const ALL: &[Self] = &[
        Self::Setup,
        Self::Operator,
        Self::NewCustomer,
        Self::FindApp,
        Self::FindPerson,
        Self::FindSession,
        Self::FindToken,
        Self::FindKey,
        Self::FindInvitation,
        Self::Maker,
        Self::SignIn,
        Self::Signing,
        Self::Jobs,
        Self::Tries,
        Self::Upkeep,
        Self::Removal,
        Self::StillHas,
    ];

    /// Whether somebody can cause it who has not shown who they are. The rest is for the machine itself
    /// and for the program.
    fn is_for_strangers(self) -> bool {
        match self {
            Self::Setup
            | Self::NewCustomer
            | Self::FindApp
            | Self::FindPerson
            | Self::FindSession
            | Self::FindToken
            | Self::FindKey
            | Self::FindInvitation
            | Self::Maker
            | Self::SignIn
            | Self::Tries => true,
            Self::Operator
            | Self::Signing
            | Self::Jobs
            | Self::Upkeep
            | Self::Removal
            | Self::StillHas => false,
        }
    }

    /// Whether who is found in it has shown a secret that is theirs: a session, a token, a key or a link.
    /// Whoever is found by an address that somebody typed has shown nothing yet, and anybody can name an app.
    fn finds_by_a_secret(self) -> bool {
        match self {
            Self::Setup
            | Self::FindSession
            | Self::FindToken
            | Self::FindKey
            | Self::FindInvitation
            | Self::Maker => true,
            Self::Operator
            | Self::NewCustomer
            | Self::FindApp
            | Self::FindPerson
            | Self::SignIn
            | Self::Signing
            | Self::Jobs
            | Self::Tries
            | Self::Upkeep
            | Self::Removal
            | Self::StillHas => false,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Operator => "operator",
            Self::NewCustomer => "new_customer",
            Self::FindApp => "find_app",
            Self::FindPerson => "find_person",
            Self::FindSession => "find_session",
            Self::FindToken => "find_token",
            Self::FindKey => "find_key",
            Self::FindInvitation => "find_invitation",
            Self::Maker => "maker",
            Self::SignIn => "sign_in",
            Self::Signing => "signing",
            Self::Jobs => "jobs",
            Self::Tries => "tries",
            Self::Upkeep => "upkeep",
            Self::Removal => "removal",
            Self::StillHas => "still_has",
        }
    }
}

/// What a transaction is for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Mode {
    /// Changes, where each statement sees what others have saved by then.
    Changes,
    /// Only reading, where all statements see the same moment.
    OneMoment,
}

impl Mode {
    fn begin(self) -> &'static str {
        match self {
            Self::Changes => "BEGIN",
            Self::OneMoment => "BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY",
        }
    }

    /// The moment is that of the first question, also when that has to wait. So it would be from before
    /// `hallkeep restored`, which ends every key and lets nobody read one meanwhile: this waits first, for that alone.
    fn waits(self) -> &'static str {
        match self {
            Self::Changes => "",
            Self::OneMoment => "LOCK TABLE hallkeep.keys IN ACCESS SHARE MODE; ",
        }
    }
}

/// What the walls read. All of it is set each time, so nothing is left of a scope before.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Settings {
    pub organization: Option<Uuid>,
    pub person: Option<Uuid>,
    pub system: Option<System>,
    /// The organization and the app that [`System::Maker`] reads.
    pub maker: Option<(Uuid, Uuid)>,
    /// Whether nobody gets into the organization once it has ended (refusal R53).
    pub refuses_ended: bool,
}

impl Settings {
    /// Without a session or a token there is no person, and the look goes on as one with the id zero.
    fn names_someone(&self) -> bool {
        let ids = [self.organization, self.person];
        ids.iter().flatten().any(|id| !id.is_nil())
    }

    /// Statements that hold until the transaction ends. A UUID and a name from [`System`] cannot
    /// hold a quote.
    pub(crate) fn sql(self) -> String {
        let uuid = |id: Option<Uuid>| id.map(|id| id.to_string()).unwrap_or_default();
        // A count need not wait for the disk. A crash of Postgres forgets those of the last moment.
        let saved = match self.system {
            Some(System::Tries) => "; SET LOCAL synchronous_commit = off",
            _ => "",
        };
        let (maker, made_for) = self.maker.unzip();
        format!(
            "SET LOCAL hallkeep.organization = '{}'; SET LOCAL hallkeep.person = '{}'; SET LOCAL hallkeep.system = '{}'; SET LOCAL hallkeep.maker = '{}'; SET LOCAL hallkeep.made_for = '{}'{saved}",
            uuid(self.organization),
            uuid(self.person),
            self.system.map(System::name).unwrap_or_default(),
            uuid(maker),
            uuid(made_for),
        )
    }

    /// The same, for whoever comes in by it: nobody comes into an organization that has ended.
    fn enter_sql(self) -> String {
        let sql = self.sql();
        match self.organization.filter(|_| self.refuses_ended) {
            Some(id) => format!("{sql}; SELECT hallkeep.refuse_ended_organization('{id}')"),
            None => sql,
        }
    }
}

/// The organization and the app that another organization was made for, as its customer. Who may read that
/// organization reads what these two are called, and nothing else of them.
#[derive(Clone, Copy, Debug)]
pub struct Maker(pub OrganizationId, pub AppId);

impl From<Maker> for Settings {
    fn from(scope: Maker) -> Self {
        Self {
            system: Some(System::Maker),
            maker: Some((scope.0.as_uuid(), scope.1.as_uuid())),
            ..Self::default()
        }
    }
}

impl From<InOrganization> for Settings {
    fn from(scope: InOrganization) -> Self {
        Self {
            organization: Some(scope.id.as_uuid()),
            refuses_ended: !scope.even_ended,
            ..Self::default()
        }
    }
}

impl From<AsPerson> for Settings {
    fn from(scope: AsPerson) -> Self {
        Self {
            person: Some(scope.0.as_uuid()),
            ..Self::default()
        }
    }
}

impl From<AsOneWhoStillHas> for Settings {
    fn from(scope: AsOneWhoStillHas) -> Self {
        Self {
            person: Some(scope.0.as_uuid()),
            system: Some(System::StillHas),
            ..Self::default()
        }
    }
}

impl From<Joining> for Settings {
    fn from(scope: Joining) -> Self {
        Self {
            organization: Some(scope.0.as_uuid()),
            person: Some(scope.1.as_uuid()),
            system: None,
            maker: None,
            refuses_ended: true,
        }
    }
}

impl From<System> for Settings {
    fn from(system: System) -> Self {
        Self {
            system: Some(system),
            ..Self::default()
        }
    }
}

/// A transaction open for the scope `S`. The queries of the store are its methods, each on the
/// scopes it makes sense in.
pub struct Tx<S> {
    inner: Transaction<'static, Postgres>,
    scope: S,
    open: Open,
    /// The person on whose word this change is made: with a session of theirs, or by a key that goes back
    /// to them. See [`Tx::confirm`].
    by: Option<(PersonId, Option<SessionId>)>,
    /// The same for whoever allowed it, when an agent makes it.
    allowed_by: Option<(PersonId, Option<SessionId>)>,
    /// On what word it is made, for every entry of the audit log that it writes.
    pub(crate) word: Word,
    /// As in [`Store`].
    pub(crate) sends_mail: bool,
    /// Where it is not known yet who asks: in what they are being looked for, and until when they wait.
    unknown: Option<(System, Instant)>,
    /// What a plan did so far. It is written down in the end: see [`Tx::record`].
    pub(crate) entries: Vec<(Actor, Event)>,
    /// What it did so far, to judge in the end whether it has to wait for a person's word.
    pub(crate) watched: Watched,
    /// See [`Tx::give_up`].
    is_given_up: bool,
    /// The organization whose apps are told to look who can open them, once this is saved.
    pub(crate) followed: Option<Uuid>,
}

/// Counts as an open transaction until it is dropped.
struct Open(Arc<AtomicU32>);

impl Open {
    fn new(count: &Arc<AtomicU32>, most: &AtomicU32) -> Self {
        let now = count.fetch_add(1, Ordering::Relaxed) + 1;
        most.fetch_max(now, Ordering::Relaxed);
        Self(count.clone())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl<S> Tx<S> {
    pub(crate) fn connection(&mut self) -> &mut PgConnection {
        &mut self.inner
    }

    /// Postgres cannot tell how many rows a policy lets through and takes it for one, and so would rather
    /// read all there is and sort it than follow the index, which has the order. From here on it does not,
    /// nor does it sort what another index has in half of the order, which is a switch of its own.
    pub(crate) async fn follow_indexes(&mut self) -> Result<()> {
        sqlx::query(
            "SELECT set_config('enable_sort', 'off', true),
                set_config('enable_incremental_sort', 'off', true)",
        )
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// For a statement that asks for a few rows of a table again and again: when Postgres counted the table
    /// while it was short, or never did, it would read all of it each time.
    pub(crate) async fn only_by_index(&mut self) -> Result<()> {
        sqlx::query("SELECT set_config('enable_seqscan', 'off', true)")
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Goes on in an organization, in the same transaction. Finding which one comes first for a key
    /// or an invitation, and a change and its audit entry have to be saved together.
    pub async fn in_organization(self, id: OrganizationId) -> Result<Tx<InOrganization>> {
        self.enter(InOrganization::new(id)).await
    }

    /// The same also when the organization has ended. It is for what was still to be done when it did, such as
    /// telling apps who was signed out, for what is written in its log about somebody who was refused, and for whoever
    /// brings it back. Nothing that somebody asks for is done by this: a test holds the list of who uses it.
    pub(crate) async fn in_one_that_may_have_ended(
        self,
        id: OrganizationId,
    ) -> Result<Tx<InOrganization>> {
        self.enter(InOrganization {
            id,
            even_ended: true,
        })
        .await
    }

    /// Goes on as a person, in the same transaction.
    pub async fn as_person(self, id: PersonId) -> Result<Tx<AsPerson>> {
        self.enter(AsPerson(id)).await
    }

    /// The same, to ask whether they still have an app.
    pub(crate) async fn for_who_still_has(self, id: PersonId) -> Result<Tx<AsOneWhoStillHas>> {
        self.enter(AsOneWhoStillHas(id)).await
    }

    /// Goes on with a person joining an organization, in the same transaction.
    pub async fn joining(
        self,
        organization: OrganizationId,
        person: PersonId,
    ) -> Result<Tx<Joining>> {
        self.enter(Joining(organization, person)).await
    }

    /// For work that goes through one scope after another, which can be none.
    pub(crate) fn anywhere(self) -> Tx<Anywhere> {
        Tx {
            inner: self.inner,
            scope: Anywhere,
            open: self.open,
            unknown: self.unknown,
            by: self.by,
            allowed_by: self.allowed_by,
            word: self.word,
            sends_mail: self.sends_mail,
            entries: self.entries,
            watched: self.watched,
            is_given_up: self.is_given_up,
            followed: self.followed,
        }
    }

    pub(crate) async fn enter<N: Copy + Into<Settings>>(mut self, scope: N) -> Result<Tx<N>> {
        let settings: Settings = scope.into();
        let mut sql = settings.enter_sql();
        if let Some((found_in, until)) = self.unknown {
            if let Some(system) = settings.system {
                self.unknown = Some((system, until));
            } else if found_in.finds_by_a_secret() && settings.names_someone() {
                // From here on they have the time that anybody has who is known.
                self.unknown = None;
                sql = format!("{}; {sql}", Limits::USUAL.sql(until));
            }
        }
        self.inner.execute(AssertSqlSafe(sql)).await?;
        Ok(Tx {
            inner: self.inner,
            scope,
            open: self.open,
            unknown: self.unknown,
            by: self.by,
            allowed_by: self.allowed_by,
            word: self.word,
            sends_mail: self.sends_mail,
            entries: self.entries,
            watched: self.watched,
            is_given_up: self.is_given_up,
            followed: self.followed,
        })
    }

    /// Looks a last time at the session of whoever makes this change, and at whether they are disabled.
    /// From here until the change is saved, whoever ends one of the two waits, so nothing is saved by
    /// a session that is over. Before this they do not wait: a change may hang for seconds, and nobody
    /// is kept from signing in or out by one.
    ///
    /// The scope is that person's afterwards.
    pub(crate) async fn confirm(&mut self) -> Result<()> {
        for (person, session) in [self.by.take(), self.allowed_by.take()]
            .into_iter()
            .flatten()
        {
            self.confirm_one(person, session).await?;
        }
        Ok(())
    }

    async fn confirm_one(&mut self, person: PersonId, session: Option<SessionId>) -> Result<()> {
        let settings: Settings = AsPerson(person).into();
        self.inner.execute(AssertSqlSafe(settings.sql())).await?;
        // The person first: nobody replaces a session while their row is held.
        let session = session.map(|session| still_open(person, session));
        for question in std::iter::once(not_disabled(person)).chain(session) {
            if question.fetch_optional(&mut *self.inner).await? != Some(true) {
                return Err(NotAllowed::Permission.into());
            }
        }
        Ok(())
    }

    /// Nothing of this is saved, though it is no error: whoever asked is told why.
    pub(crate) fn give_up(mut self) -> Tx<Anywhere> {
        self.is_given_up = true;
        self.anywhere()
    }

    pub(crate) async fn commit(mut self) -> Result<()> {
        if self.is_given_up {
            return Ok(self.inner.rollback().await?);
        }
        self.confirm().await?;
        // Postgres answers COMMIT after a failed statement by rolling back, without an error. So a
        // failure that the work passed over is noticed here, and is not taken for a saved change.
        self.inner.execute("SELECT").await?;
        self.inner
            .commit()
            .await
            .map_err(|error| Error::from(error).while_saving())
    }
}

#[cfg(test)]
impl From<OrganizationId> for InOrganization {
    fn from(id: OrganizationId) -> Self {
        Self::new(id)
    }
}

impl InOrganization {
    pub(crate) fn new(id: OrganizationId) -> Self {
        Self {
            id,
            even_ended: false,
        }
    }
}

impl AsPerson {
    pub(crate) fn new(id: PersonId) -> Self {
        Self(id)
    }
}

/// Between two scopes. Nothing can be asked here.
pub(crate) struct Anywhere;

/// A query that answers yes or no.
pub(crate) type Question<'q> = QueryScalar<'q, Postgres, bool, PgArguments>;

impl Tx<InOrganization> {
    pub(crate) fn organization(&self) -> Uuid {
        self.scope.id.as_uuid()
    }

    /// For plans in other copies of the program, which make room for this. They cannot see its turn.
    async fn takes_away_here(&mut self) -> Result<()> {
        sqlx::query(
            "SELECT pg_advisory_xact_lock_shared(hashtextextended('ends in ' || $1::uuid::text, 0))",
        )
        .bind(self.organization())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// This person may not be disabled when all of this is saved, and the session has to be open still.
    pub(crate) fn is_by(&mut self, person: PersonId, session: Option<SessionId>) {
        self.by = Some((person, session));
    }

    /// Whoever this was by until now has allowed it, and someone else makes it. Both have to be good still
    /// when it is saved.
    pub(crate) fn was_allowed(&mut self) {
        self.allowed_by = self.by.take();
    }

    /// Whoever makes this change: they are there, or made the key that acts. None for a key from the machine
    /// itself. What nobody may do for themselves asks [`Tx::is_on_the_word_of`], which knows who allowed it.
    pub(crate) fn made_by(&self) -> Option<PersonId> {
        self.by.map(|(person, _)| person)
    }

    /// Whether this change is made on the word of this person: they are there, or made the key that acts, or
    /// allowed what an agent asked for.
    pub(crate) fn is_on_the_word_of(&self, person: PersonId) -> bool {
        let words = [self.by, self.allowed_by].into_iter().flatten();
        words.into_iter().any(|(word, _)| word == person)
    }

    /// [`Tx::confirm`] for what is about to end sign-ins to apps or to change a membership, which can be those of
    /// whoever makes this change. Signing out takes the person first and then their sign-ins, saying that an
    /// address is theirs the person and then their membership, and so does this.
    pub(crate) async fn confirm_before_ends(&mut self) -> Result<()> {
        self.confirm().await?;
        let back: Settings = self.scope.into();
        self.inner.execute(AssertSqlSafe(back.sql())).await?;
        Ok(())
    }

    /// Goes into a person's own scope for something that the organization cannot see. Whoever calls this
    /// comes back by [`Tx::come_back`], also when that fails.
    pub(crate) async fn visit(&mut self, id: PersonId) -> Result<()> {
        let there: Settings = AsPerson(id).into();
        self.inner.execute(AssertSqlSafe(there.sql())).await?;
        Ok(())
    }

    pub(crate) async fn come_back(&mut self) -> Result<()> {
        let back: Settings = self.scope.into();
        self.inner.execute(AssertSqlSafe(back.sql())).await?;
        Ok(())
    }

    /// Asks something in a person's own scope, and comes back to the organization, which cannot see
    /// their sessions or whether they are disabled. Without a row the answer is no.
    pub(crate) async fn ask_as(&mut self, id: PersonId, question: Question<'_>) -> Result<bool> {
        let there: Settings = AsPerson(id).into();
        let back: Settings = self.scope.into();
        self.inner.execute(AssertSqlSafe(there.sql())).await?;
        let answer = question.fetch_optional(&mut *self.inner).await;
        let returned = self.inner.execute(AssertSqlSafe(back.sql())).await;
        // What failed first says why. The way back fails after it in any case.
        let answer = answer?.unwrap_or(false);
        returned?;
        Ok(answer)
    }

    /// The statements that lead into the scope of a person and back, for whoever sends them along with others.
    pub(crate) fn there_and_back(&self, id: PersonId) -> (String, String) {
        let there: Settings = AsPerson(id).into();
        let back: Settings = self.scope.into();
        (there.sql(), back.sql())
    }
}

impl Tx<InOrganization> {
    /// What somebody has to sign in with, asked in their own scope as in [`Tx::ask_as`]. An organization
    /// may not see it, so it shows in nothing but what is decided by it.
    pub(crate) async fn has_as(&mut self, id: PersonId) -> Result<Has> {
        let there: Settings = AsPerson(id).into();
        let back: Settings = self.scope.into();
        self.inner.execute(AssertSqlSafe(there.sql())).await?;
        let found = has(&mut self.inner, id, self.sends_mail).await;
        let returned = self.inner.execute(AssertSqlSafe(back.sql())).await;
        let found = found?;
        returned?;
        Ok(found)
    }

    /// Which of these people are not disabled, asked in the scope of each and in one trip.
    pub(crate) async fn enabled(
        &mut self,
        people: &BTreeSet<PersonId>,
    ) -> Result<BTreeSet<PersonId>> {
        if people.is_empty() {
            return Ok(BTreeSet::new());
        }
        let question =
            |id: Uuid| format!("SELECT id FROM people WHERE id = '{id}' AND disabled_at IS NULL");
        let found = self.of_each(people, question).await?;
        let found = found.iter().map(|row| row.try_get("id"));
        Ok(found
            .map(|id| Ok(PersonId::from_uuid(id?)))
            .collect::<Result<_, sqlx::Error>>()?)
    }

    /// The addresses that each of these people has shown to be theirs, in one trip as well. That is theirs
    /// to say and not an organization's, so it is asked of members here and told of the address that is
    /// known here.
    pub(crate) async fn shown_addresses(
        &mut self,
        people: &BTreeSet<PersonId>,
    ) -> Result<HashMap<PersonId, Vec<String>>> {
        let mut shown: HashMap<PersonId, Vec<String>> = HashMap::new();
        if people.is_empty() {
            return Ok(shown);
        }
        let question = |id: Uuid| {
            format!(
                "SELECT person_id, address::text AS address FROM person_emails
                WHERE person_id = '{id}' AND verified_at IS NOT NULL"
            )
        };
        for row in self.of_each(people, question).await? {
            let person = PersonId::from_uuid(row.try_get("person_id")?);
            shown
                .entry(person)
                .or_default()
                .push(row.try_get("address")?);
        }
        Ok(shown)
    }

    /// Asks the same in the scope of each person, and comes back, all in one trip.
    async fn of_each(
        &mut self,
        people: &BTreeSet<PersonId>,
        question: impl Fn(Uuid) -> String,
    ) -> Result<Vec<PgRow>> {
        let mut asked = String::new();
        for person in people {
            let there: Settings = AsPerson(*person).into();
            // A UUID cannot hold a quote.
            asked += &format!("{}; {}; ", there.sql(), question(person.as_uuid()));
        }
        let back: Settings = self.scope.into();
        asked += &back.sql();
        let found = sqlx::raw_sql(AssertSqlSafe(asked));
        Ok(found.fetch_all(&mut *self.inner).await?)
    }
}

impl<S: Copy> Tx<S> {
    /// Asks the same in the scope of each organization, and comes back, all in one trip. One that has ended has no
    /// answer. It is not refused as at the door, or all others in the same trip would have none either.
    pub(crate) async fn of_each_organization(
        &mut self,
        organizations: &BTreeSet<Uuid>,
        question: impl Fn(Uuid) -> String,
    ) -> Result<Vec<PgRow>>
    where
        S: Into<Settings>,
    {
        let mut asked = String::new();
        for id in organizations {
            let there: Settings = InOrganization::new(OrganizationId::from_uuid(*id)).into();
            // A UUID cannot hold a quote.
            asked += &format!(
                "{}; SELECT asked.* FROM ({}) asked WHERE NOT EXISTS (SELECT FROM organization_ends
                    WHERE organization_id = '{id}' AND taken_back_at IS NULL); ",
                there.sql(),
                question(*id)
            );
        }
        let back: Settings = self.scope.into();
        asked += &back.sql();
        let found = sqlx::raw_sql(AssertSqlSafe(asked));
        Ok(found.fetch_all(&mut *self.inner).await?)
    }
}

impl Tx<Joining> {
    pub(crate) fn both(&self) -> (Uuid, Uuid) {
        (self.scope.0.as_uuid(), self.scope.1.as_uuid())
    }
}

impl Tx<AsOneWhoStillHas> {
    pub(crate) fn person(&self) -> Uuid {
        self.scope.0.as_uuid()
    }
}

impl Tx<AsPerson> {
    pub(crate) fn person(&self) -> Uuid {
        self.scope.0.as_uuid()
    }
}

/// Every one of these runs `work` in a transaction and saves what it did if it returns the
/// transaction with its answer. If it returns an error, nothing was done.
///
/// When the database goes away, `work` is run again from the start, for up to ten seconds. That is
/// safe for the database, because nothing was saved, so `work` must do nothing outside it, such as
/// sending mail. Only a connection lost while saving is not tried again ([`Error::Interrupted`]).
///
/// ```no_run
/// # use hallkeep_core::{Actor, Event, OrganizationId};
/// # use hallkeep_store::{Result, Store};
/// async fn note(store: &Store, id: OrganizationId, event: &Event) -> Result<()> {
///     store
///         .in_organization(id, |mut tx| async move {
///             tx.record(Actor::System, event).await?;
///             Ok((tx, ()))
///         })
///         .await
/// }
/// ```
impl Store {
    pub async fn in_organization<T, E, W, F>(&self, id: OrganizationId, work: W) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        self.run(Mode::Changes, InOrganization::new(id), work).await
    }

    /// See [`Tx::in_one_that_may_have_ended`].
    pub(crate) async fn in_one_that_may_have_ended<T, E, W, F>(
        &self,
        id: OrganizationId,
        work: W,
    ) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        let scope = InOrganization {
            id,
            even_ended: true,
        };
        self.run(Mode::Changes, scope, work).await
    }

    /// Only reads, and all of it as it was at one moment. For an answer that is put together from several
    /// statements, and would otherwise say what was true at no time.
    pub(crate) async fn at_one_moment<T, E, W, F>(&self, id: OrganizationId, work: W) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        self.run(Mode::OneMoment, InOrganization::new(id), work)
            .await
    }

    pub async fn as_person<T, E, W, F>(&self, id: PersonId, work: W) -> Result<T>
    where
        W: Fn(Tx<AsPerson>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        self.run(Mode::Changes, AsPerson(id), work).await
    }

    pub async fn joining<T, E, W, F>(
        &self,
        organization: OrganizationId,
        person: PersonId,
        work: W,
    ) -> Result<T>
    where
        W: Fn(Tx<Joining>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        self.run(Mode::Changes, Joining(organization, person), work)
            .await
    }

    pub async fn system<T, E, W, F>(&self, purpose: System, work: W) -> Result<T>
    where
        W: Fn(Tx<System>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        self.run(Mode::Changes, purpose, work).await
    }

    /// A change in an organization, which begins when those before it are done, and takes no
    /// connection until then. Half of the time that is waited for the database goes to that at most,
    /// so that whoever has their turn can still try again. `end` says who takes something away, which
    /// goes before what only changes something, and waits longer for what is in its way.
    pub(crate) async fn change_in<T, E, W, F>(
        &self,
        id: OrganizationId,
        end: Option<Caller>,
        work: W,
    ) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        self.leave_line();
        let now = Instant::now();
        let turn = self.turn_to_change(id, end, now).await?;
        let limits = end.map_or(Limits::CHANGE, |_| Limits::USUAL);
        let store = self.over(&self.changing, limits);
        let deadline = now + self.patience;
        // What hangs does not begin again while someone waits who goes first.
        let goes_on = || end.is_some() || !turn.holds_up_an_end();
        let scope = InOrganization::new(id);
        let work = |mut tx: Tx<InOrganization>| {
            let work = &work;
            async move {
                if end.is_some() {
                    tx.takes_away_here().await?;
                }
                work(tx).await
            }
        };
        let done = store.run_until(deadline, goes_on, Mode::Changes, scope, work);
        let done = done.await;
        turn.done();
        done
    }

    /// Whether someone waits for this organization who takes something away in it, in any copy of the
    /// program.
    async fn an_end_waits(&self, id: OrganizationId) -> Result<bool> {
        let store = self.over(&self.judging, Limits::LIST);
        let looks = store.at_one_moment(id, |mut tx| async move {
            let waits = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_locks here JOIN pg_locks waits USING (pid)
                    WHERE here.locktype = 'advisory' AND here.granted AND NOT waits.granted
                        AND here.database = (SELECT oid FROM pg_database WHERE datname = current_database())
                        AND here.objsubid = 1 AND here.mode = 'ShareLock'
                        AND here.classid::bigint << 32 | here.objid::bigint
                            = hashtextextended('ends in ' || $1::uuid::text, 0))",
            )
            .bind(tx.organization())
            .fetch_one(tx.connection())
            .await?;
            Ok((tx, waits))
        });
        looks.await
    }

    /// Before the change by which somebody signs up. Anybody can bring that about, and many at once, so of each
    /// organization one at a time gets as far as [`Store::change_in`], and its admins wait for that one alone.
    pub(crate) async fn turn_to_sign_up(&self, id: OrganizationId) -> Result<Turn> {
        self.leave_line();
        let until = Instant::now() + self.patience / 2;
        self.signing_up.wait(id.as_uuid(), None, until).await
    }

    async fn turn_to_change(
        &self,
        id: OrganizationId,
        end: Option<Caller>,
        now: Instant,
    ) -> Result<Turn> {
        let until = now + self.patience / 2;
        let mut turn = self.turns.wait(id.as_uuid(), end, until).await?;
        turn.begin(&self.changing);
        Ok(turn)
    }

    /// A plan. It does many things, so it is given up when someone waits for it who takes one thing away,
    /// such as the key that it is applied with. Nothing of it is done then, and it can be applied again.
    pub(crate) async fn plan_in<T, W, F>(&self, by: &Acting, takes_away: bool, work: W) -> Result<T>
    where
        W: Fn(Tx<InOrganization>) -> F,
        F: Future<Output = Result<(Tx<InOrganization>, T)>>,
    {
        let now = Instant::now();
        let (id, caller) = (by.organization(), takes_away.then(|| Caller::of_plan(by)));
        let turn = self.turn_to_change(id, caller, now).await?;
        let store = self.over(&self.changing, Limits::CHANGE);
        // Another try waits for nobody longer than the first would: `makes_room` ends both.
        let (deadline, goes_on) = (now + self.patience, || true);
        // Once it is being saved, nobody could say any more whether it was.
        let is_saved = AtomicBool::new(false);
        let work = |tx| {
            is_saved.store(false, Ordering::Relaxed);
            let working = work(tx);
            let is_saved = &is_saved;
            async move {
                let done = working.await?;
                is_saved.store(true, Ordering::Relaxed);
                Ok(done)
            }
        };
        let done = store.run_until(
            deadline,
            goes_on,
            Mode::Changes,
            InOrganization::new(id),
            work,
        );
        let makes_room = async {
            let began = Instant::now();
            let mut looked = began;
            loop {
                sleep(LOOKS_WHO_WAITS).await;
                if is_saved.load(Ordering::Relaxed) {
                    continue;
                }
                if began.elapsed() >= PLAN_LONGEST {
                    return PlanFailure::TooLong.into();
                }
                if began.elapsed() < PLAN_ALONE {
                    continue;
                }
                if turn.holds_up_a_single_end() {
                    return Error::Busy;
                }
                if looked.elapsed() >= LOOKS_ELSEWHERE {
                    let waits = timeout(LOOKS_ELSEWHERE, self.an_end_waits(id)).await;
                    // Being saved by now, it is over in a moment.
                    if matches!(waits, Ok(Ok(true))) && !is_saved.load(Ordering::Relaxed) {
                        return Error::Busy;
                    }
                    looked = Instant::now();
                }
            }
        };
        let done = tokio::select! {
            done = done => done,
            // Without `done`, whoever is next waits until the connection of this one is let go of.
            why = makes_room => return Err(why),
        };
        turn.done();
        done
    }

    /// For finding out who calls. No list and no change takes one of these connections, and the keys
    /// of one organization, which `id` says, take half of them at most. So whoever ends a key gets as
    /// far as asking for it, whatever that key is asking for. A session has a line of its own.
    pub(crate) async fn judge(&self, id: Uuid, caller: Option<Caller>) -> Result<(Self, Turn)> {
        self.turn(&self.callers, id, caller, &self.judging, Limits::USUAL)
            .await
    }

    /// For what is asked for someone who is signed in, with each page and with each request to an app.
    /// Whoever never stops asking leaves half of the connections to those who sign in. Their browsers go
    /// in turn, so that one that was stolen does not keep the person out of the others. They wait twice
    /// as long as for a connection, since half of them serve this line, so that nobody is turned away
    /// here whom a slow server would let in.
    ///
    /// What an app asks with its secret about someone waits in the line of that app, whoever it is about:
    /// see [`Connections::asked_by`](hallkeep_core::Connections::asked_by). Otherwise one app could keep
    /// a person out of the apps of others.
    ///
    /// All who use an app wait in that one line, so it is waited in for longer still. A person's is never
    /// waited in for longer than the API has for an answer.
    ///
    /// A request that keeps its turn has it already in its second step.
    pub(crate) async fn for_person(
        &self,
        person: PersonId,
        browser: Caller,
    ) -> Result<(Self, Turn)> {
        let (line, wait) = match self.asked_by {
            Some(app) => (app.as_uuid(), self.patience * 4),
            None => (person.as_uuid(), (self.patience * 2).min(PATIENCE)),
        };
        let mut turn = match self.kept.as_ref().and_then(|kept| kept.take(line)) {
            Some(turn) => turn,
            None => {
                let until = Instant::now() + wait;
                self.people.wait(line, Some(browser), until).await?
            }
        };
        turn.keep_in(self.kept.as_ref());
        let lane = self.own_lane();
        turn.begin(&lane);
        Ok((self.over(&lane, self.limits), turn))
    }

    /// For what somebody in an organization reads. The others there who read go in turn, see
    /// [`Caller`], and leave half of the connections to other organizations.
    pub(crate) async fn reader(&self, by: &Acting) -> Result<(Self, Turn)> {
        let (id, caller) = (by.organization().as_uuid(), Some(by.into()));
        self.turn(&self.readers, id, caller, &self.reading, Limits::LIST)
            .await
    }

    /// Before waiting in another line, so that nobody waits for someone who waits.
    fn leave_line(&self) {
        if let Some(kept) = &self.kept {
            kept.give_back();
        }
    }

    async fn turn(
        &self,
        turns: &Arc<Turns>,
        id: Uuid,
        caller: Option<Caller>,
        lane: &Lane,
        limits: Limits,
    ) -> Result<(Self, Turn)> {
        self.leave_line();
        let until = Instant::now() + self.patience / 2;
        let mut turn = turns.wait(id, caller, until).await?;
        turn.begin(lane);
        Ok((self.over(lane, limits), turn))
    }

    pub(crate) async fn run<S, T, E, W, F>(&self, mode: Mode, scope: S, work: W) -> Result<T>
    where
        S: Copy + Into<Settings>,
        W: Fn(Tx<S>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        let deadline = Instant::now() + self.patience;
        self.run_until(deadline, || true, mode, scope, work).await
    }

    async fn run_until<S, T, E, W, F>(
        &self,
        deadline: Instant,
        goes_on: impl Fn() -> bool,
        mode: Mode,
        scope: S,
        work: W,
    ) -> Result<T>
    where
        S: Copy + Into<Settings>,
        W: Fn(Tx<S>) -> F,
        F: Future<Output = Result<(Tx<E>, T)>>,
    {
        // Somebody unknown has little time for a statement, and a slow moment takes that up as well. So
        // it is tried once more, while most connections are free: what always takes too long would hold one
        // for twice as long. Whoever turns out to be known on the way has the usual time from there, which
        // is over once and not twice, since nobody waits for longer.
        let settings: Settings = scope.into();
        let mut may_take_long_once = self.limits_for(&settings) == Limits::STRANGER;
        loop {
            let attempt = async {
                let tx = self.begin_by(deadline, mode, scope).await?;
                let (tx, answer) = work(tx).await?;
                // What only read has nothing to save, and nobody waits for the end of it.
                if matches!(mode, Mode::Changes) {
                    tx.commit().await?;
                }
                Ok(answer)
            };
            let result = attempt.await;
            let over = Instant::now() >= deadline || !goes_on();
            let again = match result {
                Err(Error::Unavailable) => true,
                Err(Error::TooLong) => {
                    std::mem::take(&mut may_take_long_once) && self.has_most_connections_free()
                }
                _ => false,
            };
            if !again || over {
                return result;
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    #[cfg(test)]
    pub(crate) async fn begin<S: Copy + Into<Settings>>(&self, scope: S) -> Result<Tx<S>> {
        let deadline = Instant::now() + self.patience;
        self.begin_by(deadline, Mode::Changes, scope).await
    }

    fn has_most_connections_free(&self) -> bool {
        let open = self.open.load(Ordering::Relaxed);
        open.saturating_mul(2) < self.pool.options().get_max_connections()
    }

    fn limits_for(&self, settings: &Settings) -> Limits {
        let is_unknown = settings.system.is_some_and(System::is_for_strangers);
        match self.limits {
            Limits::USUAL if is_unknown => Limits::STRANGER,
            limits => limits,
        }
    }

    async fn begin_by<S: Copy + Into<Settings>>(
        &self,
        deadline: Instant,
        mode: Mode,
        scope: S,
    ) -> Result<Tx<S>> {
        #[cfg(any(test, feature = "testing"))]
        self.begun.fetch_add(1, Ordering::Relaxed);
        let settings: Settings = scope.into();
        let limits = self.limits_for(&settings);
        let unknown = settings.system.filter(|_| limits == Limits::STRANGER);
        let statement = format!(
            "{}; {}; {}; {}{}",
            mode.begin(),
            self.role.set_local(),
            limits.sql(deadline),
            mode.waits(),
            settings.enter_sql()
        );
        let since = Instant::now();
        let begun = timeout_at(deadline, self.pool.begin_with(AssertSqlSafe(statement))).await;
        let inner = match begun {
            Ok(Ok(inner)) => inner,
            Err(_) | Ok(Err(sqlx::Error::PoolTimedOut)) => {
                let open = self.open.load(Ordering::Relaxed);
                return Err(if open >= self.pool.options().get_max_connections() {
                    Error::Busy
                } else {
                    self.gives_up(since)
                });
            }
            Ok(Err(error)) => return Err(error.into()),
        };
        self.has_heard();
        Ok(Tx {
            inner,
            scope,
            open: Open::new(&self.open, &self.most),
            unknown: unknown.map(|system| (system, deadline)),
            by: None,
            allowed_by: None,
            word: Word::default(),
            sends_mail: self.sends_mail,
            entries: Vec::new(),
            watched: Watched::default(),
            is_given_up: false,
            followed: None,
        })
    }
}

/// How long a transaction waits for a lock, and how long it may do nothing.
pub(crate) fn limits(lock_wait: Duration, idle: Duration) -> String {
    format!(
        "SET LOCAL lock_timeout = {}; SET LOCAL idle_in_transaction_session_timeout = {}",
        lock_wait.as_millis(),
        idle.as_millis()
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
    use std::sync::{Arc, Mutex};

    use hallkeep_core::{
        AppChange, GroupId, Management, NewGroup, Organizations, Page, Ref, RoleId,
    };
    use sqlx::Row;
    use sqlx::postgres::PgConnectOptions;
    use time::OffsetDateTime;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::task::JoinSet;

    use super::*;
    use crate::Taken;
    use crate::testing::{Fixture, open, within_a_minute};

    fn new_group(name: &str) -> NewGroup {
        NewGroup {
            name: name.to_owned(),
            title: "Title".to_owned(),
            external_id: None,
        }
    }

    /// The pool hands its connections out in turn, so one that asks every second keeps all of them open.
    #[tokio::test]
    async fn what_was_not_needed_at_once_is_closed_down_to_two() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_connections(20);
        let mut held = Vec::new();
        for _ in 0..5 {
            held.push(store.begin(System::Upkeep).await.unwrap());
        }
        for tx in held {
            tx.commit().await.unwrap();
        }
        let all_back = async || {
            while store.pool.num_idle() < 5 {
                tokio::task::yield_now().await;
            }
        };
        within_a_minute("they come back", all_back()).await;

        // All five were open at once since it was last looked.
        store.let_go_of_spare_connections().await;
        assert_eq!(store.pool.size(), 5);
        // One after the other since, which is what Hallkeep asks of itself.
        for _ in 0..10 {
            let tx = store.begin(System::Upkeep).await.unwrap();
            tx.commit().await.unwrap();
        }
        within_a_minute("they come back", all_back()).await;
        store.let_go_of_spare_connections().await;
        assert_eq!(store.pool.size(), 2);
        let tx = store.begin(System::Upkeep).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Where one index has the first half of an order and another has all of it, Postgres sorts the second half
    /// by itself, and reads all there is for that. Told to follow the indexes, it does not.
    #[tokio::test]
    async fn an_index_with_half_of_the_order_is_not_followed() {
        let fixture = Fixture::create().await;
        let fill = "CREATE TABLE public.rows AS
                SELECT n / 4000 AS half, gen_random_uuid() AS other, repeat('x', 200) AS more
                FROM generate_series(1, 20000) n;
            CREATE INDEX of_half ON public.rows (half);
            CREATE INDEX of_all ON public.rows (half, other);
            ANALYZE public.rows;
            GRANT SELECT ON public.rows TO PUBLIC";
        fixture.database.run(fill).await;
        let mut tx = fixture
            .store
            .begin(InOrganization::new(fixture.a.organization))
            .await
            .unwrap();
        // The second half is in no order in the table, so the index with all of it is the dearer one here. And sorting all of it is
        // turned off by itself first.
        sqlx::query("SELECT set_config('random_page_cost', '1000', true), set_config('enable_sort', 'off', true)")
            .execute(tx.connection())
            .await
            .unwrap();
        for follows in [false, true] {
            if follows {
                tx.follow_indexes().await.unwrap();
            }
            let plan = "EXPLAIN SELECT more FROM public.rows WHERE half = ANY (ARRAY[2])
                ORDER BY half, other LIMIT 500";
            let plan: Vec<String> = sqlx::query_scalar(plan)
                .fetch_all(tx.connection())
                .await
                .unwrap();
            let plan = plan.join("\n");
            assert_eq!(plan.contains("Incremental Sort"), !follows, "{plan}");
            assert_eq!(plan.contains("of_all"), follows, "{plan}");
        }
    }

    /// A store on the same database with one connection, so that every transaction gets the same.
    async fn one_connection(url: &str) -> Store {
        Store::open_with(url.parse().unwrap(), Duration::from_secs(10), 1)
            .await
            .unwrap()
    }

    /// A store with two connections that gives up early, but not on a slow server while it opens.
    async fn impatient(fixture: &Fixture, patience: Duration) -> Store {
        let options = fixture.database.url().parse().unwrap();
        let mut store = Store::open_with(options, Duration::from_secs(10), 2)
            .await
            .unwrap();
        store.patience = patience;
        store
    }

    async fn state(connection: &mut PgConnection) -> [String; 5] {
        let row = sqlx::query(
            "SELECT current_user::text, coalesce(current_setting('hallkeep.organization', true), ''),
                coalesce(current_setting('hallkeep.person', true), ''),
                coalesce(current_setting('hallkeep.system', true), ''), pg_backend_pid()::text",
        )
        .fetch_one(connection)
        .await
        .unwrap();
        [0, 1, 2, 3, 4].map(|at| row.get(at))
    }

    /// The test database's login is a superuser, as in most setups.
    #[tokio::test]
    async fn a_connection_comes_back_without_scope_or_raised_role() {
        let fixture = Fixture::create().await;
        let store = one_connection(&fixture.database.url()).await;
        let a = fixture.a.organization;
        let backend = state(&mut store.pool.acquire().await.unwrap()).await[4].clone();
        let clean = ["hallkeep_app", "", "", "", &backend].map(str::to_owned);

        for end in ["saved", "failed", "dropped", "cancelled", "session"] {
            let mut tx = store.begin(InOrganization::new(a)).await.unwrap();
            let inside = state(tx.connection()).await;
            assert_eq!(inside[..2], ["hallkeep_app".to_owned(), a.to_string()]);
            match end {
                "saved" => tx.commit().await.unwrap(),
                "failed" => {
                    tx.connection().execute("SELECT 1 / 0").await.unwrap_err();
                    tx.commit().await.unwrap_err();
                }
                "dropped" => drop(tx),
                "cancelled" => {
                    let slow = tx.connection().execute("SELECT pg_sleep(0.3)");
                    let cut = tokio::time::timeout(Duration::from_millis(50), slow).await;
                    assert!(cut.is_err());
                    drop(tx);
                }
                // The worst a statement could do: leave its marks on the connection itself.
                _ => {
                    let marks = format!(
                        "SET ROLE NONE; SET hallkeep.organization = '{a}';
                        SET hallkeep.system = 'operator'; SET search_path = public"
                    );
                    tx.connection().execute(AssertSqlSafe(marks)).await.unwrap();
                    tx.commit().await.unwrap();
                    let mut next = store.begin(AsPerson(fixture.shared)).await.unwrap();
                    let shared = fixture.shared.as_uuid().to_string();
                    assert_eq!(
                        state(next.connection()).await,
                        ["hallkeep_app", "", &shared, "", &backend]
                    );
                    let own = next.connection().execute("SELECT FROM people").await;
                    assert_eq!(own.unwrap().rows_affected(), 1);
                    continue;
                }
            }
            let left = state(&mut store.pool.acquire().await.unwrap()).await;
            assert_eq!(left, clean, "{end}");
        }
    }

    #[tokio::test]
    async fn a_statement_outside_a_transaction_finds_nothing() {
        let fixture = Fixture::create().await;
        let rows = fixture.store.pool.execute("SELECT FROM organizations");
        assert_eq!(rows.await.unwrap().rows_affected(), 0);
    }

    /// From finding whom a request is about to acting as them, with one thing saved at the end.
    #[tokio::test]
    async fn a_transaction_moves_from_one_scope_to_the_next() {
        let fixture = Fixture::create().await;
        let (a, b) = (fixture.a.organization, fixture.b.organization);
        let shared = fixture.shared;
        let seen = fixture
            .store
            .system(System::FindKey, |mut tx| async move {
                let mut seen = vec![state(tx.connection()).await];
                let mut tx = tx.in_organization(a).await?;
                seen.push(state(tx.connection()).await);
                let mut tx = tx.as_person(shared).await?;
                seen.push(state(tx.connection()).await);
                let mut tx = tx.joining(b, shared).await?;
                seen.push(state(tx.connection()).await);
                Ok((tx, seen))
            })
            .await
            .unwrap();
        let (a, b, shared) = (a.to_string(), b.to_string(), shared.as_uuid().to_string());
        let scopes: Vec<_> = seen.iter().map(|state| &state[1..4]).collect();
        assert_eq!(
            scopes,
            [
                ["", "", "find_key"],
                [&a, "", ""],
                ["", &shared, ""],
                [&b, &shared, ""]
            ]
        );
    }

    #[tokio::test]
    async fn an_error_undoes_everything() {
        let fixture = Fixture::create().await;
        let id = fixture.a.organization;
        let new = &new_group("sales");
        // The second failure is passed over, and saving must not claim that it went well.
        for pass_over in [false, true] {
            let result = fixture
                .store
                .in_organization(id, |mut tx| async move {
                    tx.create_group(GroupId::new(), new).await?;
                    let again = tx.create_group(GroupId::new(), new).await;
                    assert_eq!(again, Err(Error::Taken(Taken::Name)));
                    if !pass_over {
                        again?;
                    }
                    Ok((tx, ()))
                })
                .await;
            let expected = if pass_over {
                Error::Refused {
                    state: "25P02".to_owned(),
                }
            } else {
                Error::Taken(Taken::Name)
            };
            assert_eq!(result, Err(expected));
            let groups = fixture
                .store
                .in_organization(id, |mut tx| async move {
                    let all = Page {
                        after: None,
                        limit: 100,
                    };
                    let groups = tx.groups(None, all).await?;
                    Ok((tx, groups))
                })
                .await
                .unwrap();
            assert_eq!(groups.items.len(), 1);
        }
    }

    /// Two copies of the program, as two stores.
    #[tokio::test]
    async fn of_50_uses_of_a_code_at_once_one_wins() {
        let fixture = Fixture::create().await;
        let other = open(&fixture.database.url()).await;
        let (person, code) = (fixture.a.member.person, fixture.a.member.code);
        let now = OffsetDateTime::now_utc();
        let mut tries = JoinSet::new();
        for at in 0..50 {
            let store = if at % 2 == 0 { &fixture.store } else { &other }.clone();
            tries.spawn(async move {
                store
                    .as_person(person, |mut tx| async move {
                        let session = tx.use_auth_code(&code, now).await?;
                        Ok((tx, session))
                    })
                    .await
                    .unwrap()
            });
        }
        let won: Vec<_> = tries.join_all().await.into_iter().flatten().collect();
        assert_eq!(won, [fixture.a.member.app_session]);
    }

    #[tokio::test]
    async fn a_code_is_refused_late_and_to_another_person() {
        let fixture = Fixture::create().await;
        let code = fixture.a.member.code;
        let use_as = async |person, after| {
            let now = OffsetDateTime::now_utc() + after;
            fixture
                .store
                .as_person(person, |mut tx| async move {
                    let session = tx.use_auth_code(&code, now).await?;
                    Ok((tx, session))
                })
                .await
                .unwrap()
        };
        let (me, other) = (fixture.a.member.person, fixture.a.admin.person);
        assert_eq!(use_as(other, Duration::ZERO).await, None);
        assert_eq!(use_as(me, Duration::from_secs(2 * 3600)).await, None);
        let session = Some(fixture.a.member.app_session);
        assert_eq!(use_as(me, Duration::ZERO).await, session);
    }

    /// Other organizations, each with someone who was given access to an app with a role of it.
    async fn used_by(fixture: &Fixture, role: RoleId, count: u32) {
        let (owner, app) = (fixture.a.organization, fixture.a.app);
        let id = |what: &str| format!("md5('{what}' || n)::uuid");
        let (there, person, member) = (id("there"), id("person"), id("member"));
        let each = format!("FROM generate_series(1, {count}) n");
        let sql = format!(
            "INSERT INTO roles (id, organization_id, app_id, key, title)
                VALUES ('{role}', '{owner}', '{app}', 'writer', 'Writer');
            INSERT INTO organizations (id, name, title) SELECT {there}, 'there-' || n, 'There' {each};
            INSERT INTO people (id, name) SELECT {person}, 'Someone' {each};
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT {member}, {there}, {person}, 'Someone', n || '@example.com' {each};
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT '{owner}', '{app}', {there} {each};
            INSERT INTO access (id, organization_id, app_id, membership_id, role_id)
                SELECT gen_random_uuid(), {there}, '{app}', {member}, '{role}' {each}"
        );
        fixture.database.run(sql).await;
    }

    /// An app that was broken into is turned off, however many organizations use it and however far away
    /// Postgres is. Each trip there counts, so there are as many for a few of them as for very many.
    #[tokio::test]
    async fn what_very_many_organizations_lose_takes_no_more_trips_than_for_a_few() {
        let mut trips = Vec::new();
        for count in [2, 1000] {
            let fixture = Fixture::create().await;
            let role = RoleId::new();
            used_by(&fixture, role, count).await;
            let server = fixture.database.url().parse().unwrap();
            let proxy = Proxy::start(&server).await;
            let store = proxy.store(&fixture, Duration::from_secs(10)).await;
            let by = Acting::operator(fixture.a.organization);
            let app = Ref::Id(fixture.a.app);
            let told = async |kind: &str| {
                let count = format!(
                    "SELECT count(DISTINCT organization_id) FROM audit_log
                    WHERE kind = '{kind}' AND actor = 'system' AND organization_id <> '{}'",
                    fixture.a.organization
                );
                fixture.database.value(count).await
            };
            let begun = proxy.trips.load(SeqCst);
            let off = AppChange {
                enabled: Some(false),
                ..AppChange::default()
            };
            let off = store.change_app(&by, &app, None, &off, OffsetDateTime::now_utc());
            assert!(!off.await.unwrap().enabled);
            let turned_off = proxy.trips.load(SeqCst);
            assert_eq!(told("app_changed").await, count.to_string());
            let role = Ref::Id(role);
            store.remove_app_role(&by, &app, &role, None).await.unwrap();
            let role_removed = proxy.trips.load(SeqCst);
            assert_eq!(told("app_role_removed").await, count.to_string());
            store.remove_app(&by, &app, None).await.unwrap();
            let removed = proxy.trips.load(SeqCst);
            assert_eq!(told("app_closed_to").await, count.to_string());
            trips.push([
                turned_off - begun,
                role_removed - turned_off,
                removed - role_removed,
            ]);
        }
        assert_eq!(trips[0], trips[1]);
        assert!(trips[0].iter().all(|trips| (5..40).contains(trips)));
    }

    /// What is asked in each organization in turn leaves the transaction in the scope that it was in,
    /// and not in that of whichever organization came last.
    #[tokio::test]
    async fn after_asking_in_each_organization_the_scope_is_as_before() {
        let fixture = Fixture::create().await;
        let others = "WITH made AS (
                INSERT INTO organizations (id, name, title)
                VALUES (gen_random_uuid(), 'one', 'One'), (gen_random_uuid(), 'two', 'Two') RETURNING id)
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT gen_random_uuid(), made.id, i.id, 'wiki', 'Wiki' FROM made, issuers i";
        fixture.database.run(others).await;
        let found = fixture.store.system(System::FindApp, |mut tx| async move {
            const APPS: &str = "SELECT organization_id FROM apps ORDER BY id";
            let before: Vec<Uuid> = sqlx::query_scalar(APPS).fetch_all(tx.connection()).await?;
            let asked = before.iter().copied().collect();
            let question = |id| format!("SELECT FROM organizations WHERE id = '{id}'");
            tx.of_each_organization(&asked, question).await?;
            let after: Vec<Uuid> = sqlx::query_scalar(APPS).fetch_all(tx.connection()).await?;
            Ok((tx, (before, after)))
        });
        let (before, after) = found.await.unwrap();
        assert!(before.len() >= 2);
        assert_eq!(before, after);
    }

    /// Whoever has begun to sign in is told whose the app is, and strangers ask at one moment about apps of
    /// any number of organizations. Each trip to Postgres counts, so there are as many for two of them
    /// as for very many, and each app gets the title of its own.
    #[tokio::test]
    async fn the_owners_of_apps_of_many_organizations_take_no_more_trips_than_of_two() {
        let mut trips = Vec::new();
        for count in [2, 400] {
            let fixture = Fixture::create().await;
            let others = format!(
                "WITH made AS (
                    INSERT INTO organizations (id, name, title)
                    SELECT gen_random_uuid(), 'many-' || n, 'Organization ' || n
                    FROM generate_series(1, {count}) n RETURNING id, title)
                INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT gen_random_uuid(), made.id, i.id, 'wiki', made.title FROM made, issuers i"
            );
            fixture.database.run(others).await;
            let apps: Vec<(Uuid, String)> = sqlx::query_as(
                "SELECT a.id, o.title::text FROM hallkeep.apps a
                JOIN hallkeep.organizations o ON o.id = a.organization_id
                WHERE o.name LIKE 'many-%'",
            )
            .fetch_all(fixture.database.pool())
            .await
            .unwrap();
            assert_eq!(apps.len(), count);
            let server = fixture.database.url().parse().unwrap();
            let proxy = Proxy::start(&server).await;
            let store = proxy.store(&fixture, Duration::from_secs(10)).await;
            let asked = apps
                .iter()
                .map(|(app, _)| hallkeep_core::AppId::from_uuid(*app));
            let begun = proxy.trips.load(SeqCst);
            let found = store.apps_shown(asked.collect()).await.unwrap();
            trips.push(proxy.trips.load(SeqCst) - begun);
            assert_eq!(found.len(), count);
            for (app, title) in apps {
                assert_eq!(found[&hallkeep_core::AppId::from_uuid(app)].owner, title);
            }
        }
        assert_eq!(trips[0], trips[1]);
    }

    /// Stands between the program and Postgres, and can be taken away.
    struct Proxy {
        up: Arc<AtomicBool>,
        /// The connection is cut after a message with this in it has gone to Postgres.
        cut_after: Arc<Mutex<Option<&'static str>>>,
        /// Whether Postgres is left thinking that a connection that was cut is still there.
        silently: Arc<AtomicBool>,
        /// Nothing gets through any more, and nobody is told, on any connection there is now.
        hung: Arc<AtomicBool>,
        /// How often the program asked Postgres something and waited for the answer.
        trips: Arc<AtomicU32>,
        port: u16,
    }

    impl Proxy {
        async fn start(server: &PgConnectOptions) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let proxy = Self {
                up: Arc::new(AtomicBool::new(true)),
                cut_after: Arc::default(),
                silently: Arc::default(),
                hung: Arc::default(),
                trips: Arc::default(),
                port: listener.local_addr().unwrap().port(),
            };
            let target = (server.get_host().to_owned(), server.get_port());
            let (up, cut_after) = (proxy.up.clone(), proxy.cut_after.clone());
            let silently = proxy.silently.clone();
            let hung = proxy.hung.clone();
            let trips = proxy.trips.clone();
            tokio::spawn(async move {
                while let Ok((client, _)) = listener.accept().await {
                    if up.load(SeqCst) {
                        let server = TcpStream::connect(target.clone()).await.unwrap();
                        let (up, cut_after) = (up.clone(), cut_after.clone());
                        let (silently, trips) = (silently.clone(), trips.clone());
                        let carried = carry(client, server, up, cut_after, silently, trips);
                        let hung = hung.clone();
                        tokio::spawn(async move {
                            let hangs = async {
                                while !hung.load(SeqCst) {
                                    sleep(Duration::from_millis(5)).await;
                                }
                            };
                            tokio::pin!(carried);
                            tokio::select! {
                                () = &mut carried => {}
                                // Both ends stay open for longer than any test takes.
                                () = hangs => sleep(Duration::from_secs(600)).await,
                            }
                        });
                    }
                }
            });
            proxy
        }

        async fn store(&self, fixture: &Fixture, patience: Duration) -> Store {
            let options: PgConnectOptions = fixture.database.url().parse().unwrap();
            let options = options.host("127.0.0.1").port(self.port);
            Store::open_with(options, patience, 2).await.unwrap()
        }
    }

    async fn carry(
        mut client: TcpStream,
        mut server: TcpStream,
        up: Arc<AtomicBool>,
        cut_after: Arc<Mutex<Option<&'static str>>>,
        silently: Arc<AtomicBool>,
        trips: Arc<AtomicU32>,
    ) {
        // What is long comes in several parts, and is one question.
        let mut answered = true;
        let (mut from_client, mut from_server) = ([0; 8192], [0; 8192]);
        while up.load(SeqCst) {
            tokio::select! {
                read = client.read(&mut from_client) => {
                    let Ok(read @ 1..) = read else { return };
                    trips.fetch_add(u32::from(std::mem::take(&mut answered)), SeqCst);
                    server.write_all(&from_client[..read]).await.unwrap();
                    let message = String::from_utf8_lossy(&from_client[..read]).into_owned();
                    let cut = cut_after.lock().unwrap().take_if(|text| message.contains(*text));
                    if cut.is_some() {
                        // Postgres has it, and its answer never arrives.
                        let _ = server.read(&mut from_server).await.unwrap();
                        drop(client);
                        if silently.load(SeqCst) {
                            // Longer than any test takes.
                            sleep(Duration::from_secs(600)).await;
                        }
                        return;
                    }
                }
                read = server.read(&mut from_server) => {
                    let Ok(read @ 1..) = read else { return };
                    answered = true;
                    if client.write_all(&from_server[..read]).await.is_err() { return }
                }
                () = sleep(Duration::from_millis(20)) => {}
            }
        }
    }

    async fn create(store: &Store, fixture: &Fixture, name: &str) -> (Result<()>, u32) {
        let (runs, new) = (&AtomicU32::new(0), &new_group(name));
        let result = store
            .in_organization(fixture.a.organization, |mut tx| async move {
                runs.fetch_add(1, SeqCst);
                tx.create_group(GroupId::new(), new).await?;
                Ok((tx, ()))
            })
            .await;
        (result, runs.load(SeqCst))
    }

    async fn count(fixture: &Fixture, name: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM hallkeep.groups WHERE name = $1")
            .bind(name)
            .fetch_one(fixture.database.pool())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_lost_database_is_waited_for() {
        let fixture = Fixture::create().await;
        let server = fixture.database.url().parse().unwrap();
        let proxy = Proxy::start(&server).await;
        let store = proxy.store(&fixture, Duration::from_secs(10)).await;
        assert_eq!(create(&store, &fixture, "before").await, (Ok(()), 1));

        proxy.up.store(false, SeqCst);
        let up = proxy.up.clone();
        tokio::spawn(async move {
            sleep(Duration::from_secs(2)).await;
            up.store(true, SeqCst);
        });
        let started = Instant::now();
        assert_eq!(create(&store, &fixture, "during").await, (Ok(()), 1));
        assert!(started.elapsed() >= Duration::from_millis(1900));

        // Lost in the middle: nothing was saved, so all of it is done again, once.
        *proxy.cut_after.lock().unwrap() = Some("INSERT INTO groups");
        assert_eq!(create(&store, &fixture, "middle").await, (Ok(()), 2));
        assert_eq!(count(&fixture, "middle").await, 1);

        // Lost while saving: it was done, and the program cannot know, so it does not do it again.
        *proxy.cut_after.lock().unwrap() = Some("COMMIT");
        let (result, runs) = create(&store, &fixture, "saving").await;
        assert_eq!((result, runs), (Err(Error::Interrupted), 1));
        assert_eq!(count(&fixture, "saving").await, 1);
    }

    /// The first try is still open for Postgres, and holds the name that the second one wants.
    #[tokio::test]
    async fn a_connection_that_broke_silently_does_not_block_the_next_try() {
        let fixture = Fixture::create().await;
        let server = fixture.database.url().parse().unwrap();
        let proxy = Proxy::start(&server).await;
        let store = proxy.store(&fixture, Duration::from_secs(10)).await;
        proxy.silently.store(true, SeqCst);
        *proxy.cut_after.lock().unwrap() = Some("INSERT INTO groups");
        let started = Instant::now();
        let (result, runs) = create(&store, &fixture, "sales").await;
        assert_eq!(result, Ok(()));
        assert!(runs >= 2, "{runs}");
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(count(&fixture, "sales").await, 1);
    }

    /// Whoever gives up on a request does not leave its connection behind, or a few of them would use
    /// up all there are.
    #[tokio::test]
    async fn connections_that_hang_are_let_go_of() {
        let fixture = Fixture::create().await;
        let server = fixture.database.url().parse().unwrap();
        let proxy = Proxy::start(&server).await;
        let store = proxy.store(&fixture, Duration::from_secs(10)).await;
        // Both connections are open, one in the middle of a query and one waiting to be used.
        let idle = store.begin(System::Upkeep).await.unwrap();
        let mut busy = store.begin(System::Upkeep).await.unwrap();
        idle.commit().await.unwrap();
        let slow = async move { busy.connection().execute("SELECT pg_sleep(600)").await };
        let slow = tokio::spawn(tokio::time::timeout(Duration::from_millis(500), slow));
        sleep(Duration::from_millis(200)).await;
        proxy.hung.store(true, SeqCst);
        assert!(slow.await.unwrap().is_err());
        proxy.hung.store(false, SeqCst);

        let started = Instant::now();
        let (one, two) = tokio::join!(
            create(&store, &fixture, "one"),
            create(&store, &fixture, "two")
        );
        assert_eq!((one.0, two.0), (Ok(()), Ok(())));
        let waited = started.elapsed();
        assert!(waited < Duration::from_secs(6), "{waited:?}");
    }

    /// Whoever takes something away waits longer for a change than that waits for anything, or both would
    /// give up at the same moment.
    #[tokio::test]
    async fn a_change_gives_up_a_lock_before_an_end_does() {
        let fixture = Fixture::create().await;
        let organization = fixture.a.organization;
        let by = Acting::operator(organization);
        let mut found = Vec::new();
        for end in [None, Some((&by).into())] {
            let limits = fixture
                .store
                .change_in(organization, end, |mut tx| async move {
                    let sql =
                        "SELECT current_setting('lock_timeout') || ' ' || current_setting('statement_timeout')";
                    let limits: String = sqlx::query_scalar(sql).fetch_one(tx.connection()).await?;
                    Ok((tx, limits))
                });
            found.push(limits.await.unwrap());
        }
        assert_eq!(found, ["2s 4s", "4s 15s"]);
    }

    /// There are eight connections for signing in, and with 15 seconds for each a stranger who finds a
    /// slow question would hold them all.
    #[tokio::test]
    async fn what_a_stranger_can_cause_is_given_up_sooner() {
        let fixture = Fixture::create().await;
        for system in System::ALL {
            let limits = fixture.store.system(*system, |mut tx| async move {
                let sql = "SELECT current_setting('lock_timeout') || ' ' || current_setting('statement_timeout')";
                let limits: String = sqlx::query_scalar(sql).fetch_one(tx.connection()).await?;
                Ok((tx, limits))
            });
            let expected = match system {
                System::Operator
                | System::Signing
                | System::Jobs
                | System::Upkeep
                | System::Removal
                | System::StillHas => "4s 15s",
                _ => "1s 2s",
            };
            assert_eq!(limits.await.as_deref(), Ok(expected), "{system:?}");
        }
    }

    /// Whoever has shown a secret has the usual time. With one that nobody has, by an address that somebody
    /// typed, or at an app that anybody can name, it stays short.
    #[tokio::test]
    async fn whoever_turns_out_to_be_known_has_the_usual_time() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let nobody = PersonId::from_uuid(Uuid::nil());
        let sql =
            "SELECT current_setting('lock_timeout') || ' ' || current_setting('statement_timeout')";
        for system in System::ALL {
            let short = match system {
                System::NewCustomer
                | System::FindApp
                | System::FindPerson
                | System::SignIn
                | System::Tries => "1s 2s",
                _ => "4s 15s",
            };
            let without = match system {
                System::Operator
                | System::Signing
                | System::Jobs
                | System::Upkeep
                | System::Removal
                | System::StillHas => "4s 15s",
                _ => "1s 2s",
            };
            for (person, expected) in [(a.member.person, short), (nobody, without)] {
                let limits = store.system(*system, |tx| async move {
                    let mut tx = tx.as_person(person).await?;
                    let limits: String = sqlx::query_scalar(sql).fetch_one(tx.connection()).await?;
                    Ok((tx, limits))
                });
                assert_eq!(limits.await.as_deref(), Ok(expected), "{system:?}");
            }
        }
        // A front check begins with the app, and finds the person by their cookie after that.
        let limits = store.system(System::FindApp, |tx| async move {
            let tx = tx.enter(System::FindToken).await?.anywhere();
            let mut tx = tx.in_organization(a.organization).await?;
            let limits: String = sqlx::query_scalar(sql).fetch_one(tx.connection()).await?;
            Ok((tx, limits))
        });
        assert_eq!(limits.await.as_deref(), Ok("4s 15s"));
    }

    /// A few that always take too long would hold twice as many connections otherwise.
    #[tokio::test]
    async fn what_took_too_long_is_not_tried_again_while_half_of_the_connections_are_taken() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let half = store.pool.options().get_max_connections().div_ceil(2);
        let mut taken = Vec::new();
        for _ in 0..half {
            taken.push(store.begin(System::Jobs).await.unwrap());
        }
        let runs = &AtomicU32::new(0);
        let slow = store.system(System::FindApp, |mut tx| async move {
            runs.fetch_add(1, SeqCst);
            let slow = "SET LOCAL statement_timeout = 50; SELECT pg_sleep(600)";
            tx.connection().execute(slow).await?;
            Ok((tx, ()))
        });
        assert_eq!((slow.await, runs.load(SeqCst)), (Err(Error::TooLong), 1));
    }

    #[tokio::test]
    async fn a_query_that_goes_on_is_ended_and_not_tried_again() {
        let fixture = Fixture::create().await;
        let runs = &AtomicU32::new(0);
        let result = fixture
            .store
            .system(System::Upkeep, |mut tx| async move {
                runs.fetch_add(1, SeqCst);
                let limit: String = sqlx::query_scalar("SHOW statement_timeout")
                    .fetch_one(tx.connection())
                    .await?;
                assert_eq!(limit, "15s");
                let slow = "SET LOCAL statement_timeout = 50; SELECT pg_sleep(600)";
                tx.connection().execute(slow).await?;
                Ok((tx, ()))
            })
            .await;
        assert_eq!((result, runs.load(SeqCst)), (Err(Error::TooLong), 1));
    }

    /// A slow moment does not turn a visitor away, and a slow question does not hold a connection for
    /// long either.
    #[tokio::test]
    async fn what_a_stranger_can_cause_is_tried_once_more_when_it_took_too_long() {
        let fixture = Fixture::create().await;
        for (slow, came, tries) in [(1, Ok(()), 2), (9, Err(Error::TooLong), 2)] {
            let runs = &AtomicU32::new(0);
            let result = fixture.store.system(System::FindApp, |mut tx| async move {
                if runs.fetch_add(1, SeqCst) < slow {
                    let slow = "SET LOCAL statement_timeout = 50; SELECT pg_sleep(600)";
                    tx.connection().execute(slow).await?;
                }
                Ok((tx, ()))
            });
            assert_eq!((result.await, runs.load(SeqCst)), (came, tries));
        }
    }

    /// Something else holds the name for longer than the caller is to wait.
    #[tokio::test]
    async fn a_lock_is_not_waited_for_longer_than_anything_else() {
        let fixture = Fixture::create().await;
        let store = impatient(&fixture, Duration::from_secs(1)).await;
        let mut holder = fixture.database.superuser().await;
        let hold = format!(
            "BEGIN; INSERT INTO groups (id, organization_id, name, title)
            VALUES (gen_random_uuid(), '{}', 'sales', 'Sales')",
            fixture.a.organization
        );
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let started = Instant::now();
        let (result, _) = create(&store, &fixture, "sales").await;
        assert_eq!(result, Err(Error::Unavailable));
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[tokio::test]
    async fn a_store_with_every_connection_in_use_says_that_it_is_busy() {
        let fixture = Fixture::create().await;
        let store = impatient(&fixture, Duration::from_millis(500)).await;
        let first = store.begin(System::Upkeep).await.unwrap();
        let second = store.begin(System::Upkeep).await.unwrap();
        let (result, runs) = create(&store, &fixture, "sales").await;
        assert_eq!((result, runs), (Err(Error::Busy), 0));
        // It is not the one that moved on to another scope that is free again.
        let second = second
            .in_organization(fixture.a.organization)
            .await
            .unwrap();
        assert_eq!(create(&store, &fixture, "sales").await.0, Err(Error::Busy));
        second.commit().await.unwrap();
        assert_eq!(create(&store, &fixture, "sales").await.0, Ok(()));
        drop(first);
    }

    #[tokio::test]
    async fn a_database_that_stays_away_is_given_up_on() {
        let fixture = Fixture::create().await;
        let server = fixture.database.url().parse().unwrap();
        let proxy = Proxy::start(&server).await;
        let mut store = proxy.store(&fixture, Duration::from_secs(10)).await;
        // As many as there are connections, and over: they do not make it busy.
        // Each has an end here, where the store would try for ever.
        for name in ["one", "two"] {
            let done = within_a_minute(name, create(&store, &fixture, name)).await;
            assert_eq!(done.0, Ok(()));
        }
        proxy.up.store(false, SeqCst);
        // Only now, since a slow server may take longer than that for what comes before.
        store.patience = Duration::from_secs(1);
        let started = Instant::now();
        let never = create(&store, &fixture, "never");
        let (result, runs) = within_a_minute("never", never).await;
        assert_eq!((result, runs), (Err(Error::Unavailable), 0));
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(500), "{waited:?}");
        // The connections themselves would wait for ten.
        assert!(waited < Duration::from_secs(5), "{waited:?}");
    }

    /// Refusal: nobody is told that the database is away, and to look after Postgres, while others here hear from it.
    #[tokio::test]
    async fn a_database_that_others_hear_from_is_not_away() {
        let fixture = Fixture::create().await;
        let server = fixture.database.url().parse().unwrap();
        let proxy = Proxy::start(&server).await;
        let mut store = proxy.store(&fixture, Duration::from_secs(10)).await;
        assert_eq!(create(&store, &fixture, "one").await.0, Ok(()));
        proxy.hung.store(true, SeqCst);
        store.patience = Duration::from_secs(1);
        let (alone, _) = create(&store, &fixture, "never").await;
        assert_eq!(alone, Err(Error::Unavailable));
        // As another's transaction does that begins meanwhile.
        let another = async { store.has_heard() };
        let ((beside, _), ()) = tokio::join!(create(&store, &fixture, "never"), another);
        assert_eq!(beside, Err(Error::Busy));
    }

    /// Postgres itself ends the connections, as when it is restarted.
    #[tokio::test]
    async fn connections_that_postgres_ended_are_not_noticed_outside() {
        let fixture = Fixture::create().await;
        assert_eq!(create(&fixture.store, &fixture, "before").await.0, Ok(()));
        sqlx::query(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
            WHERE datname = current_database() AND pid <> pg_backend_pid()",
        )
        .execute(&mut fixture.database.superuser().await)
        .await
        .unwrap();
        assert_eq!(create(&fixture.store, &fixture, "after").await, (Ok(()), 1));
    }
}
