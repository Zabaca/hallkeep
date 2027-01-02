use hallkeep_core::{
    AppId, AppSessionId, AppSessionRow, Changed, Event, FullySignedIn, Granted, JustShown,
    KnownServer, Method, OrganizationId, OutsideLogin, OutsideLoginId, OwnSession, OwnSessions,
    PersonId, ProofRow, Proven, RulesRow, SecondStep, SeenRow, Session, SessionId, SessionRow,
    Sessions, SignInRefusal, SignedInApp, SignedInBy, ToSignOut, session_ends_at,
};
use sqlx::postgres::PgRow;
use sqlx::{Error as SqlError, PgConnection, Row};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::error::{Error, Result};
use crate::scope::{AsPerson, InOrganization, Question, System, Tx};
use crate::turns::Caller;

/// A session with what was proven in it, in the scope of its person.
async fn session_row(
    connection: &mut PgConnection,
    person: Uuid,
    id: Uuid,
) -> Result<Option<SessionRow>> {
    // Each request to an app behind a front check asks this, so it is one question: a row for each
    // proof, and one if there is none. What an outside login proved is not there once the login is not,
    // or not as it was.
    let rows = sqlx::query(
        "SELECT p.disabled_at, s.revoked_at, s.expires_at, s.last_seen_at,
            s.idle_seconds AS session_idle, n.organizations, n.last_seen, n.idle,
            f.method, f.organization_id, f.outside_login_id, f.outside_edition, f.taken_from, f.passkey_id, f.proven_at,
            f.idle_seconds, f.idle_by, f.idle_by_seconds, f.is_anew
        FROM sessions s JOIN people p ON p.id = s.person_id
        CROSS JOIN LATERAL (
            SELECT array_agg(organization_id) AS organizations,
                array_agg(last_seen_at) AS last_seen, array_agg(idle_seconds) AS idle
            FROM session_presence WHERE person_id = $1 AND session_id = s.id) n
        LEFT JOIN session_proofs f ON f.person_id = $1 AND f.session_id = s.id
            AND (f.method <> 'outside_login' OR CASE WHEN f.taken_from IS NULL
                THEN outside_login_stands(f.outside_login_id, f.outside_edition, f.organization_id)
                ELSE taken_login_server(f.outside_login_id, f.outside_edition, f.organization_id) = f.taken_from END)
        WHERE s.person_id = $1 AND s.id = $2 ORDER BY f.id",
    )
    .bind(person)
    .bind(id)
    .fetch_all(connection)
    .await?;
    let Some(session) = rows.first() else {
        return Ok(None);
    };
    let has_proof = |row: &&PgRow| !matches!(row.try_get("method"), Ok(None::<String>));
    Ok(Some(SessionRow {
        person_disabled_at: session.try_get("disabled_at")?,
        revoked_at: session.try_get("revoked_at")?,
        expires_at: session.try_get("expires_at")?,
        last_seen_at: session.try_get("last_seen_at")?,
        idle: seconds(session.try_get("session_idle")?),
        seen_in: seen_in(session)?,
        proofs: rows
            .iter()
            .filter(has_proof)
            .map(proof)
            .collect::<Result<_, _>>()?,
    }))
}

/// How many of a person's sessions their page lists.
const MOST_LISTED: i64 = 30;

/// How many sign-ins to one app may be open that were begun with the same session.
#[derive(Clone, Copy)]
pub(crate) enum Open {
    /// The app has not exchanged the code. Any page can have a browser begin such, so they make room
    /// only for each other and never cost anybody the sign-in that they work with.
    Begun,
    /// The app knows of it. Some keep one for a browser and some for a tab.
    Exchanged,
}

impl Open {
    pub(crate) const fn at_most(self) -> i64 {
        match self {
            Self::Begun => 50,
            Self::Exchanged => 500,
        }
    }
}

impl Sessions for Store {
    async fn start_session(
        &self,
        person: PersonId,
        by: impl Into<JustShown<SignedInBy>> + Send,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Result<SessionId, SignInRefusal>> {
        let shown = by.into();
        let (by, version, shown) = (shown.what, shown.version, &shown);
        self.as_person(person, |mut tx| async move {
            if !tx.hold_enabled().await? {
                return Ok((tx, Err(SignInRefusal::PersonDisabled)));
            }
            if !tx.still_counts(version).await? {
                return Ok((tx, Err(is_gone(by))));
            }
            let (proven, belongs_to) = (Proven::SignIn(by), tx.belongs_to().await?);
            if !proven.counts_in(&belongs_to) {
                return Ok((tx, Err(SignInRefusal::NotAMember)));
            }
            if !tx.login_stands(proven).await? {
                return Ok((tx, Err(SignInRefusal::OutsideLoginChanged)));
            }
            let new = New {
                opened: Some((by, now)),
                proofs: vec![tx.new_proof(shown, proven, now).await?],
                belongs_to,
                replaces: None,
            };
            let id = tx.create_session(&new, &cookie_hash, now).await?;
            let event = Event::SessionStarted { by };
            tx.record(None, None, &event).await?;
            Ok((tx, Ok(id)))
        })
        .await
    }

    async fn start_session_after(
        &self,
        before: [u8; 32],
        person: PersonId,
        by: impl Into<JustShown<SignedInBy>> + Send,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Result<SessionId, SignInRefusal>> {
        let shown = by.into();
        let find = self.system(System::FindSession, |mut tx| async move {
            let found = tx.find_session(&before).await?;
            Ok((tx, found))
        });
        let before = match find.await? {
            Some((before, whose)) if whose == person => before,
            other => {
                let started = self.start_session(person, shown, cookie_hash, now).await?;
                // Only once there is somebody new.
                if let (Some((before, whose)), Ok(_)) = (other, &started) {
                    self.end_session(whose, before, now).await?;
                }
                return Ok(started);
            }
        };
        let (by, version, shown) = (shown.what, shown.version, &shown);
        self.as_person(person, |mut tx| async move {
            // As when something more is proven: nobody opens an app with the old session meanwhile.
            hold(person).fetch_optional(tx.connection()).await?;
            let enabled = not_disabled(person).fetch_optional(tx.connection()).await?;
            if enabled != Some(true) {
                return Ok((tx, Err(SignInRefusal::PersonDisabled)));
            }
            if !tx.still_counts(version).await? {
                return Ok((tx, Err(is_gone(by))));
            }
            let (proven, belongs_to) = (Proven::SignIn(by), tx.belongs_to().await?);
            if !proven.counts_in(&belongs_to) {
                return Ok((tx, Err(SignInRefusal::NotAMember)));
            }
            if !tx.login_stands(proven).await? {
                return Ok((tx, Err(SignInRefusal::OutsideLoginChanged)));
            }
            // In another tab it may have been replaced already, and then that one is.
            let last = tx.last_session(before).await?;
            let proof = tx.new_proof(shown, proven, now).await?;
            let old = match last {
                Some(last) => tx.open_session(last, now).await?.0,
                None => None,
            };
            let new = New {
                opened: Some((by, now)),
                proofs: match old {
                    Some(old) => old.signed_in_again(proof, &belongs_to, now),
                    None => vec![proof],
                },
                belongs_to,
                replaces: last,
            };
            let id = tx.create_session(&new, &cookie_hash, now).await?;
            if let Some(last) = last {
                tx.move_app_sessions(last, id).await?;
                tx.revoke_session(last, now).await?;
            }
            let event = Event::SessionStarted { by };
            tx.record(None, None, &event).await?;
            Ok((tx, Ok(id)))
        })
        .await
    }

    async fn step_up(
        &self,
        person: PersonId,
        session: SessionId,
        proven: impl Into<JustShown<Proven>> + Send,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<SessionId>> {
        let shown = proven.into();
        let (proven, version, shown) = (shown.what, shown.version, &shown);
        self.as_person(person, |mut tx| async move {
            // Nobody who opens an app with the old session is caught halfway: they are done, or they wait
            // for the new one.
            hold(person).fetch_optional(tx.connection()).await?;
            if !tx.still_counts(version).await? || !tx.login_stands(proven).await? {
                return Ok((tx, None));
            }
            // Of several at once, the others waited there, and now find it revoked.
            let (old, belongs_to) = tx.open_session(session, now).await?;
            let Some(old) = old.filter(|_| proven.counts_in(&belongs_to)) else {
                return Ok((tx, None));
            };
            let proof = tx.new_proof(shown, proven, now).await?;
            let new = New {
                opened: None,
                proofs: old.stepped_up(proof, &belongs_to, now),
                belongs_to,
                replaces: Some(session),
            };
            let new = tx.create_session(&new, &cookie_hash, now).await?;
            tx.move_app_sessions(session, new).await?;
            tx.revoke_session(session, now).await?;
            let event = Event::SessionSteppedUp { with: proven };
            tx.record(None, None, &event).await?;
            Ok((tx, Some(new)))
        })
        .await
    }

    async fn session(&self, cookie_hash: [u8; 32], now: OffsetDateTime) -> Result<Option<Session>> {
        // Anyone can send a cookie that they made up, as fast as they like, and those take no
        // connection each.
        let Some(whose) = self.whose(cookie_hash).await? else {
            return Ok(None);
        };
        let (store, turn) = self
            .for_person(whose, Caller::with_cookie(cookie_hash))
            .await?;
        let found = store.system(System::FindSession, |mut tx| async move {
            let nobody = || {
                (
                    SessionId::from_uuid(Uuid::nil()),
                    PersonId::from_uuid(Uuid::nil()),
                )
            };
            // Without a session there is no person either, and none has the id zero.
            let (id, person) = tx.find_session(&cookie_hash).await?.unwrap_or_else(nobody);
            let mut tx = tx.as_person(person).await?;
            let (Some(row), _) = tx.open_session(id, now).await? else {
                return Ok((tx, None));
            };
            if row.is_to_be_noted(now) {
                tx.note_session(id, now).await?;
            }
            let session = Session {
                id,
                person,
                proofs: row.proofs,
            };
            Ok((tx, Some(session)))
        });
        let found = found.await;
        turn.done();
        found
    }

    async fn to_sign_out(
        &self,
        cookie_hash: [u8; 32],
        now: OffsetDateTime,
    ) -> Result<Option<ToSignOut>> {
        // As in `session`.
        let Some(whose) = self.whose(cookie_hash).await? else {
            return Ok(None);
        };
        let browser = Caller::with_cookie(cookie_hash);
        let (store, turn) = self.for_person(whose, browser).await?;
        let found = store.system(System::FindSession, |mut tx| async move {
            let found = tx.find_session(&cookie_hash).await?;
            // As in `session`: none has the id zero.
            let nobody = PersonId::from_uuid(Uuid::nil());
            let person = found.map_or(nobody, |(_, person)| person);
            let mut tx = tx.as_person(person).await?;
            let Some((session, _)) = found else {
                return Ok((tx, None));
            };
            let is_open = tx.open_session(session, now).await?.0.is_some();
            let is_left = is_open || tx.has_begun_sign_ins(session).await?;
            let found = ToSignOut {
                session,
                person,
                is_open,
            };
            Ok((tx, is_left.then_some(found)))
        });
        let found = found.await;
        turn.done();
        found
    }

    async fn end_session(
        &self,
        person: PersonId,
        session: SessionId,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.as_person(person, |mut tx| async move {
            hold(person).fetch_optional(tx.connection()).await?;
            // Proving something more at the same moment does not leave a session open behind it.
            if let Some(last) = tx.last_session(session).await? {
                tx.revoke_session(last, now).await?;
                tx.record(None, None, &Event::SessionEnded).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn own_sessions(&self, person: PersonId, now: OffsetDateTime) -> Result<OwnSessions> {
        self.as_person(person, |mut tx| async move {
            let sessions = tx.own_sessions(now).await?;
            Ok((tx, sessions))
        })
        .await
    }

    async fn end_own_session(
        &self,
        by: &FullySignedIn,
        which: SessionId,
        now: OffsetDateTime,
    ) -> Result<Changed> {
        let (person, here) = (by.person(), by.session());
        self.as_person(person, |mut tx| async move {
            hold(person).fetch_optional(tx.connection()).await?;
            // Whoever was signed out a moment ago signs nobody else out.
            if tx.last_session(here).await?.is_none() {
                return Ok((tx, Changed::SessionOver));
            }
            let Some(last) = tx.last_session(which).await? else {
                return Ok((tx, Changed::Gone));
            };
            tx.revoke_session(last, now).await?;
            tx.record(None, None, &Event::SessionEnded).await?;
            let version = tx.means_version().await?;
            Ok((tx, Changed::Done(version)))
        })
        .await
    }

    async fn end_other_own_sessions(
        &self,
        by: &FullySignedIn,
        now: OffsetDateTime,
    ) -> Result<Changed> {
        let (person, here) = (by.person(), by.session());
        self.as_person(person, |mut tx| async move {
            hold(person).fetch_optional(tx.connection()).await?;
            // As above. Without it, nothing would be left out, and they would all be ended.
            if tx.last_session(here).await?.is_none() {
                return Ok((tx, Changed::SessionOver));
            }
            tx.end_other_sessions(Some(here), now).await?;
            tx.record(None, None, &Event::SessionEnded).await?;
            let version = tx.means_version().await?;
            Ok((tx, Changed::Done(version)))
        })
        .await
    }
}

impl Tx<System> {
    /// The session with this cookie, over or not, and whose it is.
    async fn find_session(&mut self, cookie: &[u8; 32]) -> Result<Option<(SessionId, PersonId)>> {
        let found: Option<(Uuid, Uuid)> =
            sqlx::query_as("SELECT id, person_id FROM sessions WHERE cookie_hash = $1")
                .bind(cookie.as_slice())
                .fetch_optional(self.connection())
                .await?;
        Ok(found.map(|(id, person)| (SessionId::from_uuid(id), PersonId::from_uuid(person))))
    }
}

/// A session to create.
struct New {
    /// None when more was proven, in the session that this one replaces: that was opened already.
    opened: Option<(SignedInBy, OffsetDateTime)>,
    proofs: Vec<ProofRow>,
    belongs_to: Vec<RulesRow>,
    replaces: Option<SessionId>,
}

/// Why nobody signs in with something that was shown before it was taken away: it is not theirs now.
fn is_gone(by: SignedInBy) -> SignInRefusal {
    match by {
        SignedInBy::Passkey => SignInRefusal::PasskeyUnknown,
        SignedInBy::Password => SignInRefusal::PasswordWrong,
        SignedInBy::EmailCode => SignInRefusal::EmailCodeWrong,
        SignedInBy::OutsideLogin(_) => SignInRefusal::OutsideLoginChanged,
    }
}

/// Whether the person is not disabled, which holds until the transaction ends. See
/// [`Tx::hold_enabled`].
///
/// Before the row there is a queue for each person, because Postgres lets any number share a row past
/// whoever waits to have it alone. Someone with a stolen session could open one app after another, and
/// nobody would get to end it. In the queue, who comes after [`hold`] waits behind it. So nothing that
/// may take long is in it: a change that the person makes only looks at them again when it is saved,
/// see [`Tx::confirm`].
pub(crate) fn enabled(person: PersonId) -> Question<'static> {
    sqlx::query_scalar(
        "SELECT disabled_at IS NULL FROM people, (SELECT
            pg_advisory_xact_lock_shared(hashtextextended($1::uuid::text, 0)) OFFSET 0) AS queue
        WHERE id = $1 FOR SHARE OF people",
    )
    .bind(person.as_uuid())
}

/// The same for a change that is about to be saved, which passes by the queue.
pub(crate) fn not_disabled(person: PersonId) -> Question<'static> {
    sqlx::query_scalar("SELECT disabled_at IS NULL FROM people WHERE id = $1 FOR SHARE")
        .bind(person.as_uuid())
}

/// Whether a session is over, or the one that has taken its place since.
macro_rules! select_last {
    ($lock:literal) => {
        concat!(
            "WITH RECURSIVE line AS (
                SELECT id FROM sessions WHERE person_id = $1 AND id = $2
                UNION
                SELECT s.id FROM sessions s JOIN line ON s.replaces = line.id WHERE s.person_id = $1)
            SELECT revoked_at IS NULL AND expires_at > clock_timestamp() FROM sessions
            WHERE person_id = $1 AND id = (SELECT id FROM line
                WHERE NOT EXISTS (
                    SELECT FROM sessions n WHERE n.person_id = $1 AND n.replaces = line.id)) ",
            $lock
        )
    };
}

/// Whether a session is good still, or the one that has taken its place since. That holds until the
/// transaction ends, because whoever ends it waits. Only for a transaction that has asked whether the
/// person is [`enabled`] or [`not_disabled`] before: that comes first, and nobody replaces a session
/// while it is held. And only about someone who was let in: `core` decides who gets in.
pub(crate) fn still_open(person: PersonId, session: SessionId) -> Question<'static> {
    sqlx::query_scalar(select_last!("FOR SHARE"))
        .bind(person.as_uuid())
        .bind(session.as_uuid())
}

/// The same at this moment, and nothing waits for it.
pub(crate) fn open_now(person: PersonId, session: SessionId) -> Question<'static> {
    sqlx::query_scalar(select_last!(""))
        .bind(person.as_uuid())
        .bind(session.as_uuid())
}

impl Tx<InOrganization> {
    /// A session as it is now, or the one that has taken its place since, for a change that asks how long
    /// ago somebody signed in.
    pub(crate) async fn last_session_row(
        &mut self,
        person: PersonId,
        session: SessionId,
    ) -> Result<Option<SessionRow>> {
        let last = sqlx::query_scalar(
            "WITH RECURSIVE line AS (
                SELECT id FROM sessions WHERE person_id = $1 AND id = $2
                UNION
                SELECT s.id FROM sessions s JOIN line ON s.replaces = line.id WHERE s.person_id = $1)
            SELECT id FROM line WHERE NOT EXISTS (
                SELECT FROM sessions n WHERE n.person_id = $1 AND n.replaces = line.id)",
        );
        self.visit(person).await?;
        let found = async {
            let last: Option<Uuid> = last
                .bind(person.as_uuid())
                .bind(session.as_uuid())
                .fetch_optional(self.connection())
                .await?;
            match last {
                Some(last) => session_row(self.connection(), person.as_uuid(), last).await,
                None => Ok(None),
            }
        };
        let found = found.await;
        let returned = self.come_back().await;
        // What failed first says why.
        let found = found?;
        returned?;
        Ok(found)
    }

    /// The outside logins of this organization by which the person came in this session, also one that says
    /// nothing any more.
    pub(crate) async fn outside_logins_of(
        &mut self,
        person: PersonId,
        session: SessionId,
    ) -> Result<Vec<Uuid>> {
        let logins = sqlx::query_scalar(
            "SELECT DISTINCT outside_login_id FROM session_proofs
            WHERE person_id = $1 AND session_id = $2 AND organization_id = $3
                AND outside_login_id IS NOT NULL",
        )
        .bind(person.as_uuid())
        .bind(session.as_uuid())
        .bind(self.organization());
        self.visit(person).await?;
        let found = logins.fetch_all(self.connection()).await;
        let returned = self.come_back().await;
        // What failed first says why.
        let found = found?;
        returned?;
        Ok(found)
    }
}

impl Tx<AsPerson> {
    /// Writes down that the person signed in to an app. Everything about it is from the decision that
    /// let them in, so that nobody can say it was in another way, at another time or as someone else.
    ///
    /// None when their session has ended since: then they sign in from the start. If it was replaced,
    /// this goes with the one that took its place.
    pub async fn start_app_session(
        &mut self,
        granted: &Granted,
    ) -> Result<Option<(AppSessionId, Uuid)>> {
        if granted.person().as_uuid() != self.person() {
            return Err(Error::Reference);
        }
        // What `decide_again` granted rests on a sign-in to the app that is there already.
        let Some(session) = granted.session() else {
            return Ok(None);
        };
        if !self.hold_enabled().await? {
            return Ok(None);
        }
        let Some(session) = self.last_session(session).await? else {
            return Ok(None);
        };
        let begun = Open::Begun;
        self.keep_newest(begun, begun.at_most() - 1, session, granted.app().id)
            .await?;
        let proven = granted.proofs().iter().map(|proof| method(proof.proven));
        let (methods, outside): (Vec<_>, Vec<_>) = proven.unzip();
        let editions = outside.into_iter().flatten().map(|login| login.edition);
        let id = AppSessionId::new();
        let sid = sqlx::query_scalar(
            "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                session_id, issuer_id, auth_time, methods, outside_editions, asked_userinfo)
            SELECT $1, $2, id, $4, $5, $6, issuer_id, $7, $8, $9, false FROM apps WHERE id = $3
            RETURNING sid",
        )
        .bind(id.as_uuid())
        .bind(granted.place().organization.as_uuid())
        .bind(granted.app().id.as_uuid())
        .bind(granted.place().membership.as_uuid())
        .bind(self.person())
        .bind(session.as_uuid())
        .bind(granted.auth_time())
        .bind(methods)
        .bind(editions.collect::<Vec<_>>())
        .fetch_optional(self.connection())
        .await
        .map_err(Error::of_a_sign_in)?;
        Ok(Some((id, sid.ok_or(Error::Reference)?)))
    }

    /// Ends all but the newest sign-ins of a session to an app that are open in this way.
    async fn keep_newest(
        &mut self,
        open: Open,
        count: i64,
        session: SessionId,
        app: AppId,
    ) -> Result<()> {
        let is_begun = matches!(open, Open::Begun);
        // Their ids are in the order in which they began. One that is held is being ended, or used, and
        // is left to the next time.
        let oldest: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM app_sessions WHERE id = ANY (ARRAY(
                SELECT s.id FROM app_sessions s
                WHERE s.person_id = $1 AND s.session_id = $2 AND s.app_id = $3
                    AND s.ended_at IS NULL AND $5 = EXISTS (
                        SELECT FROM auth_codes c WHERE c.app_session_id = s.id AND c.used_at IS NULL)
                ORDER BY s.id DESC OFFSET $4))
            ORDER BY id FOR NO KEY UPDATE SKIP LOCKED",
        )
        .bind(self.person())
        .bind(session.as_uuid())
        .bind(app.as_uuid())
        .bind(count)
        .bind(is_begun)
        .fetch_all(self.connection())
        .await?;
        if oldest.is_empty() {
            return Ok(());
        }
        // Asked again now that they are held: a code can have been exchanged right before.
        sqlx::query(
            "UPDATE app_sessions s SET ended_at = now()
            WHERE s.person_id = $1 AND s.id = ANY($2) AND s.ended_at IS NULL AND $3 = EXISTS (
                SELECT FROM auth_codes c WHERE c.app_session_id = s.id AND c.used_at IS NULL)",
        )
        .bind(self.person())
        .bind(oldest)
        .bind(is_begun)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// For whoever has just exchanged the code of this sign-in, which counts among those by now.
    pub(crate) async fn make_room_beside(&mut self, id: AppSessionId) -> Result<()> {
        let begun_with: Option<(Option<Uuid>, Uuid)> = sqlx::query_as(
            "SELECT session_id, app_id FROM app_sessions WHERE person_id = $1 AND id = $2",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some((Some(session), app)) = begun_with else {
            return Ok(());
        };
        let (session, app) = (SessionId::from_uuid(session), AppId::from_uuid(app));
        let open = Open::Exchanged;
        self.keep_newest(open, open.at_most(), session, app).await
    }

    /// Whether a sign-in to an app that was begun with this session, which is over by its time, goes on.
    async fn has_begun_sign_ins(&mut self, session: SessionId) -> Result<bool> {
        let has = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT FROM app_sessions s JOIN sessions o ON o.id = s.session_id
                WHERE s.person_id = $1 AND s.session_id = $2 AND s.ended_at IS NULL
                    AND o.revoked_at IS NULL AND NOT sign_in_is_over(s))",
        )
        .bind(self.person())
        .bind(session.as_uuid())
        .fetch_one(self.connection())
        .await?;
        Ok(has)
    }

    /// Whether [`Tx::start_app_session`] can go on from this, which holds until the transaction ends.
    pub(crate) async fn holds_session(&mut self, granted: &Granted) -> Result<Option<SessionId>> {
        let Some(session) = granted.session() else {
            return Ok(None);
        };
        if !self.hold_enabled().await? {
            return Ok(None);
        }
        self.last_session(session).await
    }

    /// Whether they go on to this app in this session without saying whether an address is theirs.
    pub(crate) async fn leaves_address_out(&mut self, id: SessionId, app: AppId) -> Result<bool> {
        let left_out = sqlx::query_scalar(
            "SELECT $3 = ANY (address_left_out) FROM sessions WHERE person_id = $1 AND id = $2",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        Ok(left_out)
    }

    /// Whether the person is not disabled, which holds until the transaction ends. Whoever disables
    /// them, or ends a membership of theirs, waits for it, and then ends what was begun here as well.
    /// It comes before every other lock.
    pub(crate) async fn hold_enabled(&mut self) -> Result<bool> {
        let person = PersonId::from_uuid(self.person());
        let enabled = enabled(person).fetch_optional(self.connection()).await?;
        Ok(enabled.unwrap_or(false))
    }

    /// Whether the outside login that proved this is still there, turned on, and set up as it was then.
    /// Whatever else was proven names none.
    async fn login_stands(&mut self, proven: Proven) -> Result<bool> {
        let Proven::SignIn(SignedInBy::OutsideLogin(login)) = proven else {
            return Ok(true);
        };
        let stands = sqlx::query_scalar(
            "SELECT CASE WHEN $4::text IS NULL THEN outside_login_stands($1, $2, $3)
                ELSE coalesce(taken_login_server($1, $2, $3) = $4, false) END",
        )
        .bind(login.id.as_uuid())
        .bind(login.edition)
        .bind(login.organization().as_uuid())
        .bind(login.taken_from().map(KnownServer::kind));
        Ok(stands.fetch_one(self.connection()).await?)
    }

    /// What they have just shown, by what they showed it.
    async fn new_proof<T>(
        &mut self,
        shown: &JustShown<T>,
        proven: Proven,
        now: OffsetDateTime,
    ) -> Result<ProofRow> {
        // An answer can lie in its tab for minutes, and an app that asked meanwhile is not to be told that they signed
        // in since.
        let at = shown.anew_at.map_or(now, |at| at.min(now));
        let mut proof = ProofRow::new(proven, at);
        proof.is_anew = shown.anew_at.is_some();
        if let Some(passkey) = &shown.passkey {
            proof.passkey = sqlx::query_scalar(
                "SELECT id FROM passkeys WHERE person_id = $1 AND credential_id = $2
                    AND passkey_domain = (SELECT passkey_domain FROM issuers)",
            )
            .bind(self.person())
            .bind(passkey)
            .fetch_optional(self.connection())
            .await?;
        }
        Ok(proof)
    }

    /// The person's session as it is, whether it is over or not.
    pub(crate) async fn session_row(&mut self, id: SessionId) -> Result<Option<SessionRow>> {
        let person = self.person();
        session_row(self.connection(), person, id.as_uuid()).await
    }

    /// The person's sessions of which something is left, the latest first.
    async fn own_sessions(&mut self, now: OffsetDateTime) -> Result<OwnSessions> {
        // One whose time is up is left when an app was opened from it, which may go on still.
        let ids: Vec<(Uuid, OffsetDateTime, Option<String>, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT id, created_at, opened_by, opened_at FROM sessions s WHERE person_id = $1 AND revoked_at IS NULL
                AND (expires_at > $2 OR EXISTS (
                    SELECT FROM app_sessions a
                    WHERE a.person_id = $1 AND a.session_id = s.id AND a.ended_at IS NULL))
            ORDER BY id DESC LIMIT $3",
        )
        .bind(self.person())
        .bind(now)
        .bind(MOST_LISTED + 1)
        .fetch_all(self.connection())
        .await?;
        let has_more = ids.len() as i64 > MOST_LISTED;
        let belongs_to = self.belongs_to().await?;
        let mut sessions = Vec::new();
        for (id, created_at, opened_by, opened_at) in ids.into_iter().take(MOST_LISTED as usize) {
            let id = SessionId::from_uuid(id);
            let Some(row) = self.session_row(id).await? else {
                continue;
            };
            let is_open = row.is_open(&belongs_to, now);
            if !is_open && !self.has_begun_sign_ins(id).await? {
                continue;
            }
            // Nothing is written down of one that an earlier version began. The proofs do not say by what,
            // since they can be of what was set up since. Neither they nor the session itself are older than
            // the sign-in, so the oldest is the nearest to it.
            let signed_in_by = opened_by.as_deref().map(way_in).transpose()?;
            let proven_at = row.proofs.iter().map(|proof| proof.at);
            let signed_in_at =
                opened_at.unwrap_or_else(|| proven_at.fold(created_at, OffsetDateTime::min));
            let seen_in = row.seen_in.iter().map(|seen| seen.last_seen_at);
            sessions.push(OwnSession {
                id,
                signed_in_at,
                signed_in_by,
                last_seen_at: seen_in.fold(row.last_seen_at, OffsetDateTime::max),
                is_open,
                apps: Vec::new(),
            });
        }
        self.add_opened_apps(&mut sessions).await?;
        Ok(OwnSessions { sessions, has_more })
    }

    /// Fills in which apps were opened from each and are still signed in.
    async fn add_opened_apps(&mut self, sessions: &mut [OwnSession]) -> Result<()> {
        let ids: Vec<Uuid> = sessions.iter().map(|one| one.id.as_uuid()).collect();
        // An app that never exchanged its code does not know of the sign-in.
        let opened: Vec<(Uuid, Called, bool)> = sqlx::query_as(
            "SELECT s.session_id, a.title::text, bool_or(outlasts(s))
            FROM app_sessions s JOIN apps a ON a.id = s.app_id
            WHERE s.person_id = $1 AND s.session_id = ANY ($2) AND s.ended_at IS NULL
                AND NOT sign_in_is_over(s) AND NOT EXISTS (
                    SELECT FROM auth_codes c WHERE c.app_session_id = s.id AND c.used_at IS NULL)
            GROUP BY s.session_id, a.id ORDER BY lower(a.title), a.id",
        )
        .bind(self.person())
        .bind(ids)
        .fetch_all(self.connection())
        .await?;
        for (session, Called(title), stays) in opened {
            let mut all = sessions.iter_mut();
            if let Some(one) = all.find(|one| one.id.as_uuid() == session) {
                one.apps.push(SignedInApp { title, stays });
            }
        }
        Ok(())
    }

    /// The person's sign-in to an app as it is, and the app.
    pub(crate) async fn app_session_row(
        &mut self,
        id: AppSessionId,
    ) -> Result<Option<(AppId, AppSessionRow)>> {
        let row = sqlx::query(
            "SELECT s.app_id, s.organization_id, s.session_id, p.disabled_at,
                CASE WHEN sign_in_is_over(s) THEN coalesce(s.ended_at, now()) END AS ended_at,
                s.auth_time, array_remove(s.methods, 'outside_login') AS methods, o.logins, o.editions, o.taken_from
            FROM app_sessions s JOIN people p ON p.id = s.person_id
            CROSS JOIN LATERAL (
                SELECT coalesce(array_agg(e.login_id), '{}') AS logins,
                    coalesce(array_agg(e.edition), '{}') AS editions,
                    coalesce(array_agg(t.server), '{}') AS taken_from
                FROM outside_editions e CROSS JOIN LATERAL (SELECT
                    CASE WHEN outside_login_stands(e.login_id, e.edition, s.organization_id) THEN ''
                        ELSE taken_login_server(e.login_id, e.edition, s.organization_id) END AS server) t
                WHERE e.edition = ANY (s.outside_editions) AND t.server IS NOT NULL) o
            WHERE s.person_id = $1 AND s.id = $2",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let app: Uuid = row.try_get("app_id")?;
        let organization = OrganizationId::from_uuid(row.try_get("organization_id")?);
        let session: Option<Uuid> = row.try_get("session_id")?;
        let methods: Vec<String> = row.try_get("methods")?;
        let own = methods.iter().map(|name| proven(name, None));
        // Those that let them in, all of this organization, as far as they still say anything.
        let logins: Vec<Uuid> = row.try_get("logins")?;
        let editions: Vec<Uuid> = row.try_get("editions")?;
        let taken_from: Vec<String> = row.try_get("taken_from")?;
        let outside = logins.into_iter().zip(editions).zip(taken_from);
        let outside = outside.map(|((id, edition), server)| {
            let login = OutsideLogin::of(organization, OutsideLoginId::from_uuid(id), edition);
            let login = match KnownServer::from_kind(&server) {
                Some(server) => login.taken(server, organization),
                None => login,
            };
            Ok(Proven::SignIn(SignedInBy::OutsideLogin(login)))
        });
        let row = AppSessionRow {
            organization,
            session: session.map(SessionId::from_uuid),
            person_disabled_at: row.try_get("disabled_at")?,
            ended_at: row.try_get("ended_at")?,
            auth_time: row.try_get("auth_time")?,
            methods: own.chain(outside).collect::<Result<_, _>>()?,
        };
        Ok(Some((AppId::from_uuid(app), row)))
    }

    /// Whoever was brought here got in by themselves. From then on a move changes nothing of theirs.
    pub(crate) async fn has_come(&mut self, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE known_elsewhere SET came_at = $2 WHERE person_id = $1 AND came_at IS NULL",
        )
        .bind(self.person())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The session unless it is over, and what that was judged by.
    async fn open_session(
        &mut self,
        id: SessionId,
        now: OffsetDateTime,
    ) -> Result<(Option<SessionRow>, Vec<RulesRow>)> {
        let row = self.session_row(id).await?;
        let belongs_to = self.belongs_to().await?;
        Ok((row.filter(|row| row.is_open(&belongs_to, now)), belongs_to))
    }

    async fn create_session(
        &mut self,
        new: &New,
        cookie_hash: &[u8; 32],
        now: OffsetDateTime,
    ) -> Result<SessionId> {
        let id = SessionId::new();
        let (opened_by, opened_at) = new.opened.unzip();
        sqlx::query(
            "INSERT INTO sessions
                (id, person_id, cookie_hash, created_at, last_seen_at, expires_at, replaces, opened_by,
                    opened_at, address_left_out)
            SELECT $1, $2, $3, $4, $4, $5, $6, coalesce($7, old.opened_by), coalesce($8, old.opened_at),
                coalesce(old.address_left_out, '{}')
            FROM (SELECT) one LEFT JOIN sessions old ON old.person_id = $2 AND old.id = $6",
        )
        .bind(id.as_uuid())
        .bind(self.person())
        .bind(cookie_hash.as_slice())
        .bind(now)
        // Without a sign-in among the proofs it is over as it begins.
        .bind(session_ends_at(&new.proofs, &new.belongs_to).unwrap_or(now))
        .bind(new.replaces.map(SessionId::as_uuid))
        .bind(opened_by.map(|by| method(Proven::SignIn(by)).0))
        .bind(opened_at)
        .execute(self.connection())
        .await?;
        self.has_come(now).await?;
        for proof in &new.proofs {
            let (method, outside) = method(proof.proven);
            let idle_by = proof.idle_by.iter();
            let (idle_by, idle_by_seconds): (Vec<Uuid>, Vec<i32>) = idle_by
                .map(|(by, idle)| (by.as_uuid(), whole_seconds(*idle)))
                .unzip();
            // A login that changes at this very moment leaves no proof, and the wall is not in the way.
            sqlx::query(
                "INSERT INTO session_proofs
                    (id, session_id, person_id, method, organization_id, proven_at, idle_seconds,
                        idle_by, idle_by_seconds, passkey_id, outside_login_id, outside_edition, taken_from, is_anew)
                SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14
                WHERE $4 <> 'outside_login' OR CASE WHEN $13::text IS NULL THEN outside_login_stands($11, $12, $5)
                    ELSE taken_login_server($11, $12, $5) = $13 END",
            )
            .bind(Uuid::now_v7())
            .bind(id.as_uuid())
            .bind(self.person())
            .bind(method)
            .bind(outside.map(|login| login.organization().as_uuid()))
            .bind(proof.at)
            .bind(whole_seconds(proof.idle))
            .bind(idle_by)
            .bind(idle_by_seconds)
            .bind(proof.passkey)
            .bind(outside.map(|login| login.id.as_uuid()))
            .bind(outside.map(|login| login.edition))
            .bind(outside.and_then(|login| login.taken_from()).map(KnownServer::kind))
            .bind(proof.is_anew)
            .execute(self.connection())
            .await?;
        }
        Ok(id)
    }

    /// Whether the session was revoked, which nobody does now until the transaction ends. None when it is
    /// not there. A change that the same person is making holds it in the same way, and is not waited
    /// for.
    async fn lock_session(&mut self, id: SessionId) -> Result<Option<bool>> {
        let revoked = sqlx::query_scalar(
            "SELECT revoked_at IS NOT NULL FROM sessions
            WHERE person_id = $1 AND id = $2 FOR SHARE",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(revoked)
    }

    /// The session, or the one that took its place, and holds it. None when it has ended.
    pub(crate) async fn last_session(&mut self, mut id: SessionId) -> Result<Option<SessionId>> {
        while let Some(revoked) = self.lock_session(id).await? {
            if !revoked {
                return Ok(Some(id));
            }
            let next: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM sessions WHERE person_id = $1 AND replaces = $2",
            )
            .bind(self.person())
            .bind(id.as_uuid())
            .fetch_optional(self.connection())
            .await?;
            let Some(next) = next else { break };
            id = SessionId::from_uuid(next);
        }
        Ok(None)
    }

    /// Notes that the person is there, at a page of Hallkeep itself, and how long they were not. It counts
    /// for each of their organizations. Counted from what the row says by then, so that of two requests at
    /// once neither hides the time away from the other. While someone holds the session, such as a change
    /// this person is making, it is left to the next request.
    async fn note_session(&mut self, id: SessionId, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "WITH noted AS (
                UPDATE sessions SET
                    idle_seconds = greatest(idle_seconds,
                        floor(extract(epoch FROM $3 - last_seen_at))::integer),
                    last_seen_at = greatest(last_seen_at, $3)
                WHERE person_id = $1 AND id = (SELECT id FROM sessions
                    WHERE person_id = $1 AND id = $2 FOR NO KEY UPDATE SKIP LOCKED)
                RETURNING id)
            UPDATE session_presence SET
                idle_seconds = greatest(idle_seconds,
                    floor(extract(epoch FROM $3 - last_seen_at))::integer),
                last_seen_at = greatest(last_seen_at, $3)
            WHERE person_id = $1 AND session_id = ANY (ARRAY(SELECT id FROM noted))",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The same in an app of this organization, for which alone it counts. Only where nobody has noted it
    /// since `last_seen`: of all that read the same, one writes. Whoever notes anything of a session holds
    /// it, so nobody waits here for another.
    pub(crate) async fn note_presence(
        &mut self,
        id: SessionId,
        organization: OrganizationId,
        last_seen: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Result<()> {
        // The first time there, it goes on from what the session says.
        sqlx::query(
            "INSERT INTO session_presence AS n
                (session_id, person_id, organization_id, last_seen_at, idle_seconds)
            SELECT id, person_id, $3, greatest(last_seen_at, $4), greatest(idle_seconds,
                floor(extract(epoch FROM $4 - last_seen_at))::integer)
            FROM sessions
            WHERE person_id = $1 AND id = $2 AND $3 IN (SELECT person_organizations())
            FOR NO KEY UPDATE SKIP LOCKED
            ON CONFLICT (session_id, organization_id) DO UPDATE SET
                idle_seconds = greatest(n.idle_seconds,
                    floor(extract(epoch FROM $4 - n.last_seen_at))::integer),
                last_seen_at = greatest(n.last_seen_at, $4)
            WHERE n.last_seen_at = $5",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .bind(organization.as_uuid())
        .bind(now)
        .bind(last_seen)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn revoke_session(&mut self, id: SessionId, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE sessions SET revoked_at = $3
            WHERE person_id = $1 AND id = $2 AND revoked_at IS NULL",
        )
        .bind(self.person())
        .bind(id.as_uuid())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// What was signed in to with the old session goes on with the new one, which says that it takes
    /// the old one's place. The database allows no other exchange. What has ended stays where it was,
    /// since there is no limit to how much that is.
    async fn move_app_sessions(&mut self, old: SessionId, new: SessionId) -> Result<()> {
        // In the order in which whoever ends several takes them.
        sqlx::query(
            "UPDATE app_sessions SET session_id = $3 WHERE id = ANY (ARRAY(
                SELECT id FROM app_sessions
                WHERE person_id = $1 AND session_id = $2 AND ended_at IS NULL
                ORDER BY app_id, id FOR NO KEY UPDATE))",
        )
        .bind(self.person())
        .bind(old.as_uuid())
        .bind(new.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Takes what an organization's outside login proved out of the person's sessions, now that they
    /// have left it, so that it does not count when they come back. Then ends every session of someone
    /// who belongs nowhere any more.
    ///
    /// Whoever calls this holds the person's row, as [`hold`] does.
    pub(crate) async fn part_with(
        &mut self,
        organization: OrganizationId,
        now: OffsetDateTime,
    ) -> Result<()> {
        sqlx::query("DELETE FROM session_proofs WHERE person_id = $1 AND organization_id = $2")
            .bind(self.person())
            .bind(organization.as_uuid())
            .execute(self.connection())
            .await?;
        sqlx::query(
            "UPDATE sessions SET revoked_at = $2
            WHERE person_id = $1 AND revoked_at IS NULL AND NOT EXISTS (
                SELECT FROM memberships m WHERE m.person_id = $1 AND m.ended_at IS NULL)",
        )
        .bind(self.person())
        .bind(now)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// Keeps others from beginning a session of this person or ending another of their memberships until
/// the transaction ends. Two organizations can part with someone at the same moment, so the second
/// waits until the first is done, and then sees it.
///
/// Whatever ends something of a person's begins with this, so that it waits only for what is under way,
/// and not for all that comes after. See [`enabled`].
pub(crate) fn hold(person: PersonId) -> Question<'static> {
    sqlx::query_scalar(
        "SELECT true FROM people, (SELECT
            pg_advisory_xact_lock(hashtextextended($1::uuid::text, 0)) OFFSET 0) AS queue
        WHERE id = $1 FOR UPDATE OF people",
    )
    .bind(person.as_uuid())
}

fn seconds(idle: i32) -> Duration {
    Duration::seconds(idle.into())
}

/// Three lists of the same length, or none.
fn whole_seconds(idle: Duration) -> i32 {
    i32::try_from(idle.whole_seconds()).unwrap_or(i32::MAX)
}

fn seen_in(row: &PgRow) -> Result<Vec<SeenRow>, SqlError> {
    let organizations: Option<Vec<Uuid>> = row.try_get("organizations")?;
    let last_seen: Option<Vec<OffsetDateTime>> = row.try_get("last_seen")?;
    let idle: Option<Vec<i32>> = row.try_get("idle")?;
    let organizations = organizations.unwrap_or_default().into_iter();
    let seen = last_seen
        .unwrap_or_default()
        .into_iter()
        .zip(idle.unwrap_or_default());
    let seen = organizations.zip(seen);
    let seen = seen.map(|(organization, (last_seen_at, idle))| SeenRow {
        organization: OrganizationId::from_uuid(organization),
        last_seen_at,
        idle: seconds(idle),
    });
    Ok(seen.collect())
}

/// How a proof is stored: its method, and which outside login it was.
fn method(proven: Proven) -> (&'static str, Option<OutsideLogin>) {
    match proven {
        Proven::SignIn(SignedInBy::Passkey) => ("passkey", None),
        Proven::SignIn(SignedInBy::Password) => ("password", None),
        Proven::SignIn(SignedInBy::EmailCode) => ("email_code", None),
        Proven::SignIn(SignedInBy::OutsideLogin(login)) => ("outside_login", Some(login)),
        Proven::SecondStep(SecondStep::Totp) => ("totp", None),
        Proven::SecondStep(SecondStep::RecoveryCode) => ("recovery_code", None),
    }
}

fn proof(row: &PgRow) -> Result<ProofRow, SqlError> {
    let name: String = row.try_get("method")?;
    let outside = if name == "outside_login" {
        let id = OutsideLoginId::from_uuid(row.try_get("outside_login_id")?);
        let organization = OrganizationId::from_uuid(row.try_get("organization_id")?);
        let login = OutsideLogin::of(organization, id, row.try_get("outside_edition")?);
        let server: Option<String> = row.try_get("taken_from")?;
        Some(match server.as_deref().and_then(KnownServer::from_kind) {
            Some(server) => login.taken(server, organization),
            None => login,
        })
    } else {
        None
    };
    let idle_by: Vec<Uuid> = row.try_get("idle_by")?;
    let idle_by_seconds: Vec<i32> = row.try_get("idle_by_seconds")?;
    let idle_by = idle_by.into_iter().map(OrganizationId::from_uuid);
    Ok(ProofRow {
        proven: proven(&name, outside)?,
        passkey: row.try_get("passkey_id")?,
        at: row.try_get("proven_at")?,
        idle: seconds(row.try_get("idle_seconds")?),
        idle_by: idle_by
            .zip(idle_by_seconds.into_iter().map(seconds))
            .collect(),
        is_anew: row.try_get("is_anew")?,
    })
}

/// The reverse of [`method`].
fn proven(name: &str, outside: Option<OutsideLogin>) -> Result<Proven, SqlError> {
    Ok(match (name, outside) {
        ("passkey", None) => Proven::SignIn(SignedInBy::Passkey),
        ("password", None) => Proven::SignIn(SignedInBy::Password),
        ("email_code", None) => Proven::SignIn(SignedInBy::EmailCode),
        ("outside_login", Some(login)) => Proven::SignIn(SignedInBy::OutsideLogin(login)),
        ("totp", None) => Proven::SecondStep(SecondStep::Totp),
        ("recovery_code", None) => Proven::SecondStep(SecondStep::RecoveryCode),
        _ => return Err(SqlError::Decode("a proof that is not known".into())),
    })
}

/// As [`method`] names it.
fn way_in(name: &str) -> Result<Method, SqlError> {
    Ok(match name {
        "passkey" => Method::Passkey,
        "password" => Method::Password,
        "email_code" => Method::EmailCode,
        "outside_login" => Method::OutsideLogin,
        _ => return Err(SqlError::Decode("a way in that is not known".into())),
    })
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        AccessStorage, Decision, Missing, Reason, decide_access, decide_again,
        decide_fully_signed_in,
    };
    use sqlx::Executor;
    use tokio::task::JoinSet;

    use super::*;
    use crate::scope::Mode;
    use crate::testing::{Fixture, nobodys_login};

    const PASSKEY: Proven = Proven::SignIn(SignedInBy::Passkey);
    const PASSWORD: Proven = Proven::SignIn(SignedInBy::Password);
    const TOTP: Proven = Proven::SecondStep(SecondStep::Totp);

    /// Postgres keeps microseconds.
    fn now() -> OffsetDateTime {
        let now = OffsetDateTime::now_utc();
        now.replace_nanosecond(now.microsecond() * 1000).unwrap()
    }

    fn proven(session: &Session) -> Vec<Proven> {
        session.proofs.iter().map(|proof| proof.proven).collect()
    }

    /// The entries for no organization, in order.
    async fn log(fixture: &Fixture, person: PersonId) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(kind || ' ' || details || ' ' || actor, ', ' ORDER BY id), '')
            FROM audit_log WHERE organization_id IS NULL AND actor_id IS NULL AND person_id = '{}'",
            person.as_uuid()
        );
        fixture.database.value(sql).await
    }

    /// Someone who comes back after days and signs out ends what they began with that browser.
    #[tokio::test]
    async fn a_session_that_is_over_by_its_time_is_signed_out_of_while_something_hangs_on_it() {
        let fixture = Fixture::create().await;
        let (store, database) = (&fixture.store, &fixture.database);
        let (member, now) = (&fixture.a.member, now());
        let (person, session) = (member.person, member.session);
        database
            .run(format!(
                "UPDATE sessions SET cookie_hash = decode(repeat('01', 32), 'hex') WHERE id = '{}'",
                session.as_uuid()
            ))
            .await;
        let found = |is_open| {
            Ok(Some(ToSignOut {
                session,
                person,
                is_open,
            }))
        };
        assert_eq!(store.to_sign_out([1; 32], now).await, found(true));
        assert_eq!(store.to_sign_out([2; 32], now).await, Ok(None));

        // By the longest time, and the row's own.
        let later = now + Duration::days(400);
        assert_eq!(store.session([1; 32], later).await, Ok(None));
        assert_eq!(store.to_sign_out([1; 32], later).await, found(false));
        database
            .run("UPDATE sessions SET expires_at = now() - interval '1 day'")
            .await;
        store.remove_expired().await.unwrap();
        assert_eq!(store.session([1; 32], now).await, Ok(None));
        assert_eq!(store.to_sign_out([1; 32], now).await, found(false));

        let is_over = format!(
            "SELECT sign_in_is_over(s) FROM app_sessions s WHERE id = '{}'",
            member.app_session
        );
        assert_eq!(database.value(&is_over).await, "false");
        store.end_session(person, session, now).await.unwrap();
        assert_eq!(database.value(&is_over).await, "true");
        // Once, whether or not that is written down yet.
        assert_eq!(store.to_sign_out([1; 32], now).await, Ok(None));
        fixture.write_ends().await;
        assert_eq!(store.to_sign_out([1; 32], now).await, Ok(None));
    }

    #[tokio::test]
    async fn a_session_that_is_over_and_began_nothing_that_lasts_is_not_signed_out_of() {
        let fixture = Fixture::create().await;
        let (store, member, now) = (&fixture.store, &fixture.a.member, now());
        let start = store.start_session(member.person, SignedInBy::Passkey, [1; 32], now);
        start.await.unwrap().unwrap();
        let later = now + Duration::days(400);
        assert_eq!(store.to_sign_out([1; 32], later).await, Ok(None));

        let lost = format!(
            "UPDATE sessions SET cookie_hash = decode(repeat('02', 32), 'hex') WHERE id = '{}';
            DELETE FROM admissions",
            member.session.as_uuid()
        );
        fixture.database.run(lost).await;
        assert_eq!(store.to_sign_out([2; 32], later).await, Ok(None));
    }

    #[tokio::test]
    async fn each_sign_in_and_each_step_up_makes_another_session() {
        let fixture = Fixture::create().await;
        let (store, member, now) = (&fixture.store, &fixture.a.member, now());
        let person = member.person;
        let start = store.start_session(person, SignedInBy::Password, [1; 32], now);
        let first = start.await.unwrap().unwrap();
        let start = store.start_session(person, SignedInBy::Password, [2; 32], now);
        let unrelated = start.await.unwrap().unwrap();
        assert_ne!(unrelated, first);

        let found = store.session([1; 32], now).await.unwrap().unwrap();
        assert_eq!((found.id, found.person), (first, person));
        assert_eq!(proven(&found), [PASSWORD]);

        let app_session = AppSessionId::new();
        fixture
            .database
            .run(format!(
                "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    session_id, issuer_id, auth_time, methods)
                SELECT '{app_session}', organization_id, app_id, membership_id, person_id,
                    '{}', issuer_id, auth_time, methods
                FROM app_sessions WHERE id = '{}'",
                first.as_uuid(),
                member.app_session
            ))
            .await;
        // An app session goes to the session that takes its session's place, and to no other.
        let elsewhere = store.run(Mode::Changes, AsPerson::new(person), |mut tx| async move {
            tx.move_app_sessions(first, unrelated).await?;
            Ok((tx, ()))
        });
        let state = "23001".to_owned();
        assert_eq!(elsewhere.await, Err(Error::Refused { state }));

        let later = now + Duration::seconds(30);
        let step_up = store.step_up(person, first, TOTP, [3; 32], later);
        let second = step_up.await.unwrap().unwrap();
        assert_ne!(second, first);
        assert_eq!(store.session([1; 32], later).await.unwrap(), None);
        let found = store.session([3; 32], later).await.unwrap().unwrap();
        assert_eq!(found.id, second);
        assert_eq!(proven(&found), [PASSWORD, TOTP]);
        assert_eq!((found.proofs[0].at, found.proofs[1].at), (now, later));
        let moved = format!("SELECT session_id FROM app_sessions WHERE id = '{app_session}'");
        assert_eq!(
            fixture.database.value(moved).await,
            second.as_uuid().to_string()
        );

        assert_eq!(
            log(&fixture, person).await,
            r#"session_started {"by": "password"} person, session_started {"by": "password"} person, session_stepped_up {"with": {"second_step": "totp"}} person"#
        );
    }

    #[tokio::test]
    async fn a_cookie_is_never_used_for_two_sessions() {
        let fixture = Fixture::create().await;
        let (store, person, now) = (&fixture.store, fixture.a.member.person, now());
        let start = store.start_session(person, SignedInBy::Passkey, [1; 32], now);
        let session = start.await.unwrap().unwrap();
        let again = store
            .start_session(person, SignedInBy::Passkey, [1; 32], now)
            .await;
        assert!(matches!(again, Err(Error::Refused { .. })));
        let step_up = store.step_up(person, session, TOTP, [1; 32], now).await;
        assert!(matches!(step_up, Err(Error::Refused { .. })));
        // What failed did not end the session there was.
        assert!(store.session([1; 32], now).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn of_50_step_ups_of_a_session_at_once_one_wins() {
        let fixture = Fixture::create().await;
        let (person, session, now) = (
            fixture.a.member.person,
            fixture.a.member.session,
            OffsetDateTime::now_utc(),
        );
        let mut tries = JoinSet::new();
        for at in 0..50 {
            let store = fixture.store.clone();
            tries.spawn(async move {
                let step_up = store.step_up(person, session, TOTP, [at; 32], now);
                step_up.await.unwrap()
            });
        }
        assert_eq!(tries.join_all().await.into_iter().flatten().count(), 1);
    }

    #[tokio::test]
    async fn a_session_is_only_its_persons_and_ends_when_they_say() {
        let fixture = Fixture::create().await;
        let (store, a, now) = (&fixture.store, &fixture.a, now());
        let (mine, other) = (a.member.person, a.admin.person);
        let start = store.start_session(mine, SignedInBy::Passkey, [1; 32], now);
        let session = start.await.unwrap().unwrap();

        let step_up = store.step_up(other, session, TOTP, [2; 32], now);
        assert_eq!(step_up.await.unwrap(), None);
        store.end_session(other, session, now).await.unwrap();
        assert!(store.session([1; 32], now).await.unwrap().is_some());

        store.end_session(mine, session, now).await.unwrap();
        store.end_session(mine, session, now).await.unwrap();
        assert_eq!(store.session([1; 32], now).await.unwrap(), None);
        let step_up = store.step_up(mine, session, TOTP, [2; 32], now);
        assert_eq!(step_up.await.unwrap(), None);
        assert_eq!(store.session([9; 32], now).await.unwrap(), None);
        assert_eq!(
            log(&fixture, mine).await,
            r#"session_started {"by": "passkey"} person, session_ended {} person"#
        );
        assert_eq!(log(&fixture, other).await, "");
    }

    /// Where someone is signed in, by the ids of the sessions.
    async fn listed(store: &Store, person: PersonId, now: OffsetDateTime) -> Vec<SessionId> {
        let listed = store.own_sessions(person, now).await.unwrap();
        assert!(!listed.has_more);
        listed.sessions.into_iter().map(|one| one.id).collect()
    }

    /// Someone with a browser of their own, and one that came through the outside login of the other
    /// organization: both are theirs to see and to end, and another's is not there for them.
    #[tokio::test]
    async fn a_person_sees_and_ends_their_own_sessions_and_nobody_elses() {
        let fixture = Fixture::create().await;
        let (store, a, b, now) = (&fixture.store, &fixture.a, &fixture.b, now());
        let (person, other) = (fixture.shared, a.admin.person);
        let start = async |person, by, cookie: u8| {
            let start = store.start_session(person, by, [cookie; 32], now);
            start.await.unwrap().unwrap()
        };
        let here = start(person, SignedInBy::Passkey, 1).await;
        let elsewhere = start(person, SignedInBy::OutsideLogin(b.outside), 2).await;
        let theirs = start(other, SignedInBy::Passkey, 3).await;
        let all = listed(store, person, now).await;
        assert_eq!(all[..2], [elsewhere, here]);
        assert!(all.contains(&fixture.shared_session) && !all.contains(&theirs));

        let fully = async |session| {
            let decided = decide_fully_signed_in(store, person, session, now).await;
            decided.unwrap().unwrap()
        };
        let by = fully(here).await;
        for nobodys in [theirs, SessionId::new()] {
            let ended = store.end_own_session(&by, nobodys, now).await.unwrap();
            assert_eq!(ended, Changed::Gone);
        }
        assert!(store.session([3; 32], now).await.unwrap().is_some());

        let ended = store.end_own_session(&by, elsewhere, now).await.unwrap();
        assert!(matches!(ended, Changed::Done(_)), "{ended:?}");
        assert_eq!(store.session([2; 32], now).await.unwrap(), None);
        assert!(store.session([1; 32], now).await.unwrap().is_some());
        assert!(!listed(store, person, now).await.contains(&elsewhere));
        let again = store.end_own_session(&by, elsewhere, now).await.unwrap();
        assert_eq!(again, Changed::Gone);
        assert!(
            log(&fixture, person)
                .await
                .ends_with("session_ended {} person")
        );
    }

    /// Whoever has more sessions than are listed is told so: what is not listed cannot be signed out of by
    /// itself. Each says what they came in by.
    #[tokio::test]
    async fn whoever_has_more_sessions_than_are_listed_is_told_so() {
        let fixture = Fixture::create().await;
        let (store, person, now) = (&fixture.store, fixture.a.member.person, now());
        let start = async |cookie: usize| {
            let cookie = [u8::try_from(cookie).unwrap(); 32];
            let start = store.start_session(person, SignedInBy::EmailCode, cookie, now);
            start.await.unwrap().unwrap()
        };
        let has = async || {
            let listed = store.own_sessions(person, now).await.unwrap();
            (listed.sessions.len(), listed.has_more)
        };
        let all = usize::try_from(super::MOST_LISTED).unwrap();
        for cookie in has().await.0..all {
            start(cookie + 1).await;
        }
        assert_eq!(has().await, (all, false));
        let latest = start(all + 1).await;
        assert_eq!(has().await, (all, true));
        let listed = store.own_sessions(person, now).await.unwrap().sessions;
        let first = (listed[0].id, listed[0].signed_in_by);
        assert_eq!(first, (latest, Some(Method::EmailCode)));
    }

    /// Someone whose stolen browser was just signed out signs nobody out from it.
    #[tokio::test]
    async fn everywhere_else_is_signed_out_from_a_session_that_is_still_open_only() {
        let fixture = Fixture::create().await;
        let (store, person, now) = (&fixture.store, fixture.a.member.person, now());
        let start = async |cookie: u8| {
            let start = store.start_session(person, SignedInBy::Passkey, [cookie; 32], now);
            start.await.unwrap().unwrap()
        };
        let (here, lost) = (start(1).await, start(2).await);
        let fully = async |session| {
            let decided = decide_fully_signed_in(store, person, session, now).await;
            decided.unwrap().unwrap()
        };
        let (mine, theirs) = (fully(here).await, fully(lost).await);
        let ended = store.end_other_own_sessions(&mine, now).await.unwrap();
        assert!(matches!(ended, Changed::Done(_)), "{ended:?}");
        assert_eq!(listed(store, person, now).await, [here]);

        let ended = store.end_other_own_sessions(&theirs, now).await.unwrap();
        assert_eq!(ended, Changed::SessionOver);
        let ended = store.end_own_session(&theirs, here, now).await.unwrap();
        assert_eq!(ended, Changed::SessionOver);
        assert!(store.session([1; 32], now).await.unwrap().is_some());
    }

    /// The apps that were opened from a session are named with it, and so is one that stays signed
    /// in. A session whose time is up is listed while an app that was opened from it goes on.
    #[tokio::test]
    async fn a_session_is_listed_with_the_apps_that_were_opened_from_it() {
        let fixture = Fixture::create().await;
        let (store, a, now) = (&fixture.store, &fixture.a, now());
        let (person, session) = (a.member.person, a.member.session);
        let app_session = a.member.app_session.as_uuid();
        let only = async |at| {
            let mut listed = store.own_sessions(person, at).await.unwrap().sessions;
            assert_eq!(listed.len(), 1);
            listed.remove(0)
        };
        // Its code was never exchanged, so the app knows nothing of it.
        assert_eq!(only(now).await.apps, []);
        let exchanged =
            format!("UPDATE auth_codes SET used_at = now() WHERE app_session_id = '{app_session}'");
        fixture.database.run(exchanged).await;
        let title = format!("SELECT title FROM apps WHERE id = '{}'", a.app.as_uuid());
        let title = fixture.database.value(title).await;
        let app = |stays| SignedInApp {
            title: title.clone(),
            stays,
        };
        let one = only(now).await;
        assert_eq!((one.id, one.is_open), (session, true));
        assert_eq!(one.apps, [app(false)]);

        let stays = format!(
            "SET session_replication_role = replica;
            UPDATE app_sessions SET outlasts_sign_out = true WHERE id = '{app_session}'"
        );
        fixture.database.run(stays).await;
        assert_eq!(only(now).await.apps, [app(true)]);

        let later = now + Duration::days(2);
        let one = only(later).await;
        assert_eq!((one.id, one.is_open), (session, false));
        let ended = format!("UPDATE app_sessions SET ended_at = now() WHERE id = '{app_session}'");
        fixture.database.run(ended).await;
        assert_eq!(listed(store, person, later).await, []);
    }

    /// What one person's page reads does not grow with how many others are signed in.
    #[tokio::test]
    async fn where_someone_is_signed_in_is_found_without_reading_everybody() {
        const OTHERS: usize = 2000;
        for (rows, pages, of_indexes) in [(0, 0, 2), (0, 1, 1), (3, 500, 1), (1000, 5000, 5000)] {
            let mut fixture = Fixture::create().await;
            let others = format!(
                "SET session_replication_role = replica;
                INSERT INTO people (id, name)
                    SELECT md5('person ' || n)::uuid, 'Many' FROM generate_series(1, {OTHERS}) n;
                INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                    SELECT uuidv7(), md5('person ' || n)::uuid, sha256(n::text::bytea),
                        now() + interval '1 day' FROM generate_series(1, {OTHERS}) n"
            );
            fixture.database.run(others).await;
            fixture.count_as(rows, pages, of_indexes).await;
            let case = format!("{rows} rows on {pages} pages, {of_indexes} of indexes");
            let person = fixture.a.member.person;
            let before = fixture.rows_read("sessions").await;
            assert_eq!(
                listed(&fixture.store, person, now()).await.len(),
                1,
                "{case}"
            );
            let read = fixture.rows_read("sessions").await - before;
            assert!(read < 100, "{case}: {read}");
        }
    }

    /// Whoever leaves parts with what the organization proved of them, and nobody else's proofs are read for it.
    #[tokio::test]
    async fn whoever_leaves_parts_with_their_proofs_without_reading_those_of_others() {
        const OTHERS: usize = 2000;
        for (rows, pages, of_indexes) in [(0, 0, 2), (3, 500, 1), (1000, 5000, 5000)] {
            let mut fixture = Fixture::create().await;
            let (organization, person) = (fixture.a.organization, fixture.shared.as_uuid());
            let others = format!(
                "SET session_replication_role = replica;
                INSERT INTO people (id, name)
                    SELECT md5('person ' || n)::uuid, 'Many' FROM generate_series(1, {OTHERS}) n;
                INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
                    SELECT md5('session ' || n)::uuid, md5('person ' || n)::uuid, sha256(n::text::bytea),
                        now() + interval '1 day' FROM generate_series(1, {OTHERS}) n;
                INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at)
                    SELECT uuidv7(), md5('session ' || n)::uuid, md5('person ' || n)::uuid, 'outside_login',
                        '{organization}', now() FROM generate_series(1, {OTHERS}) n"
            );
            fixture.database.run(others).await;
            let theirs = format!(
                "SELECT count(*) FROM session_proofs WHERE person_id = '{person}'
                    AND organization_id = '{organization}'"
            );
            assert_eq!(fixture.database.value(&theirs).await, "1");
            fixture.count_as(rows, pages, of_indexes).await;
            let before = fixture.all_read_of("session_proofs").await;
            let by = hallkeep_core::Acting::operator(organization);
            let who = fixture.a.shared.membership;
            let gone = hallkeep_core::Departures::end_membership(&fixture.store, &by, who, now());
            gone.await.unwrap();
            let read = fixture.all_read_of("session_proofs").await - before;
            assert_eq!(fixture.database.value(&theirs).await, "0");
            assert!(
                read < 100,
                "{rows} rows on {pages} pages, {of_indexes} of indexes: {read}"
            );
        }
    }

    #[tokio::test]
    async fn signing_out_ends_the_session_that_took_this_ones_place() {
        let fixture = Fixture::create().await;
        let (store, person, now) = (&fixture.store, fixture.a.member.person, now());
        let open = format!(
            "SELECT count(*) FROM sessions WHERE person_id = '{}' AND id <> '{}' AND revoked_at IS NULL",
            person.as_uuid(),
            fixture.a.member.session.as_uuid()
        );
        let start = async |cookie| {
            let start = store.start_session(person, SignedInBy::Password, [cookie; 32], now);
            start.await.unwrap().unwrap()
        };
        let first = start(1).await;
        let step_up = store.step_up(person, first, TOTP, [2; 32], now);
        let second = step_up.await.unwrap().unwrap();
        let step_up = store.step_up(person, second, PASSKEY, [3; 32], now);
        step_up.await.unwrap().unwrap();
        assert_eq!(fixture.database.value(&open).await, "1");
        store.end_session(person, first, now).await.unwrap();
        assert_eq!(fixture.database.value(&open).await, "0");
        assert_eq!(
            log(&fixture, person).await.matches("session_ended").count(),
            1
        );

        // At the same moment, whichever comes first.
        for at in 0..20 {
            let session = start(100 + at).await;
            let (step_up, end) = tokio::join!(
                store.step_up(person, session, TOTP, [200 + at; 32], now),
                store.end_session(person, session, now)
            );
            step_up.unwrap();
            end.unwrap();
            assert_eq!(fixture.database.value(&open).await, "0");
        }
    }

    #[tokio::test]
    async fn a_session_is_replaced_once_and_for_good() {
        let fixture = Fixture::create().await;
        let (person, one) = (fixture.a.member.person, fixture.a.member.session);
        let (one, person) = (one.as_uuid(), person.as_uuid());
        let mut superuser = fixture.database.superuser().await;
        let mut run = async |sql: String| {
            let done = superuser.execute(sqlx::AssertSqlSafe(sql)).await;
            done.err().map(|error| {
                let error = error.into_database_error().unwrap();
                let constraint = error.constraint().unwrap_or_default().to_owned();
                (error.code().unwrap().into_owned(), constraint)
            })
        };
        let replacing = |cookie: &str| {
            format!(
                "INSERT INTO sessions (id, person_id, cookie_hash, expires_at, replaces)
                VALUES (gen_random_uuid(), '{person}', decode(repeat('{cookie}', 32), 'hex'),
                    now() + interval '1 day', '{one}')"
            )
        };
        assert_eq!(run(replacing("0a")).await, None);
        let twice = ("23505".to_owned(), "sessions_replaces_key".to_owned());
        assert_eq!(run(replacing("0b")).await, Some(twice));
        for other in ["NULL", "gen_random_uuid()"] {
            let change = format!("UPDATE sessions SET replaces = {other} WHERE replaces = '{one}'");
            assert_eq!(run(change).await, Some(("23001".to_owned(), String::new())));
        }
    }

    /// Whoever opens an app, leaves or loses one is looked up among those who have it open, and nobody else
    /// is read. That goes for a database that counted its rows when they were few or none too.
    #[tokio::test]
    async fn who_has_an_app_open_is_found_without_reading_everybody() {
        const PEOPLE: usize = 1000;
        const APPS: usize = 20;
        const TIMES: usize = 12;
        for (rows, pages, of_indexes) in [(0, 0, 2), (0, 1, 1), (3, 500, 1), (1000, 5000, 5000)] {
            let mut fixture = Fixture::create().await;
            fixture.many_open_many(PEOPLE, APPS).await;
            fixture.count_as(rows, pages, of_indexes).await;
            let (person, membership) = (fixture.a.member.person, fixture.a.member.membership);
            let organization = fixture.a.organization;
            let app = "SELECT app FROM public.opened WHERE n = 1";
            let app = fixture.database.value(app).await.parse().unwrap();
            let app = AppId::from_uuid(app);
            let start = fixture
                .store
                .start_session(person, SignedInBy::Passkey, [1; 32], now());
            let session = start.await.unwrap().unwrap();
            let case = format!("{rows} rows on {pages} pages, {of_indexes} of indexes");

            let before = fixture.all_read_of("admissions").await;
            let store = &fixture.store;
            for _ in 0..TIMES {
                let decision = decide_access(store, person, app, None, session, now()).await;
                let Decision::Granted(granted) = decision.unwrap() else {
                    panic!("{case}: no access");
                };
                let granted = &granted;
                let opens = store.as_person(person, |mut tx| async move {
                    let id = tx.start_app_session(granted).await?;
                    Ok((tx, id))
                });
                assert!(opens.await.unwrap().is_some(), "{case}");
                // So that the next is their first there.
                let ends = store.in_organization(organization, |mut tx| async move {
                    let ends = format!(
                        "SELECT end_admissions_of('{}', '{membership}'), queue_ends_to('{app}', NULL)",
                        person.as_uuid()
                    );
                    sqlx::query(sqlx::AssertSqlSafe(ends)).execute(tx.connection()).await?;
                    let write = "SELECT end_sign_ins_to_app($1, NULL, 100)";
                    let write = sqlx::query(write).bind(app.as_uuid());
                    write.execute(tx.connection()).await?;
                    Ok((tx, ()))
                });
                ends.await.unwrap();
            }
            let read = fixture.all_read_of("admissions").await - before;
            assert!(read < 100 * TIMES, "{case}: {read}");
        }
    }

    #[tokio::test]
    async fn a_sign_in_to_an_app_is_written_as_it_was_granted() {
        let fixture = Fixture::create().await;
        let (store, a, now) = (&fixture.store, &fixture.a, now());
        let person = a.member.person;
        let start = store.start_session(person, SignedInBy::Password, [1; 32], now);
        let first = start.await.unwrap().unwrap();
        let later = now + Duration::seconds(30);
        let step_up = store.step_up(person, first, TOTP, [2; 32], later);
        let second = step_up.await.unwrap().unwrap();
        let grant = async |session| {
            let decision = decide_access(store, person, a.app, None, session, later).await;
            match decision.unwrap() {
                Decision::Granted(granted) => granted,
                other => panic!("{other:?}"),
            }
        };
        let write = async |granted: &Granted, person| {
            let write = store.as_person(person, |mut tx| async move {
                let id = tx.start_app_session(granted).await?.map(|(id, _)| id);
                Ok((tx, id))
            });
            write.await
        };
        let granted = grant(second).await;
        // Meanwhile they proved something more.
        let step_up = store.step_up(person, second, PASSKEY, [3; 32], later);
        let third = step_up.await.unwrap().unwrap();
        let id = write(&granted, person).await.unwrap().unwrap();
        let row = store.app_session_rows(person, id).await.unwrap();
        assert_eq!(
            row.app_session,
            Some(AppSessionRow {
                organization: a.organization,
                session: Some(third),
                person_disabled_at: None,
                ended_at: None,
                auth_time: now,
                methods: vec![PASSWORD, TOTP],
            })
        );
        let what = format!(
            "SELECT ROW(app_id, membership_id, issuer_id) = ROW('{}'::uuid, '{}'::uuid, '{}'::uuid)
            FROM app_sessions WHERE id = '{id}'",
            a.app, a.member.membership, fixture.issuer
        );
        assert_eq!(fixture.database.value(what).await, "true");
        // It holds as what was granted, and that makes no second one.
        let again = decide_again(store, person, id, later)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(again.auth_time(), now);

        // For somebody else it is not.
        let elsewhere = write(&granted, a.admin.person).await;
        assert_eq!(elsewhere, Err(Error::Reference));
        let last = grant(third).await;
        store.end_session(person, third, now).await.unwrap();
        for granted in [&granted, &last] {
            assert_eq!(write(granted, person).await, Ok(None));
        }
        // What was begun with it ended too, though it was begun before they proved something more.
        let ended = decide_again(store, person, id, later).await.unwrap();
        assert_eq!(ended.unwrap_err().reason, Missing::SignIn.into());
        // One whose session is gone lets nobody begin another.
        let id = a.member.app_session;
        let rests_on_no_session =
            format!("UPDATE app_sessions SET session_id = NULL WHERE id = '{id}'");
        fixture.database.run(rests_on_no_session).await;
        let again = decide_again(store, person, id, later)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(write(&again, person).await, Ok(None));
    }

    /// An operator, whose own scope is all that this takes.
    async fn set_disabled(store: &Store, person: PersonId, to: &'static str) {
        let change = store.system(System::Operator, |mut tx| async move {
            let sql = format!("UPDATE people SET disabled_at = {to} WHERE id = $1");
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(person.as_uuid())
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        });
        change.await.unwrap();
    }

    #[tokio::test]
    async fn enabling_someone_brings_back_nothing_they_had_open() {
        let fixture = Fixture::create().await;
        let (store, member, now) = (&fixture.store, &fixture.a.member, now());
        let person = member.person;
        let start = store.start_session(person, SignedInBy::Passkey, [1; 32], now);
        start.await.unwrap().unwrap();

        // One that begins at the same moment is ended as well.
        let mut tx = store.begin(AsPerson::new(person)).await.unwrap();
        assert!(tx.hold_enabled().await.unwrap());
        let new = New {
            opened: None,
            proofs: vec![ProofRow::new(PASSKEY, now)],
            belongs_to: tx.belongs_to().await.unwrap(),
            replaces: None,
        };
        tx.create_session(&new, &[2; 32], now).await.unwrap();
        let begins = async {
            fixture.database.until_one_waits().await;
            tx.commit().await.unwrap();
        };
        tokio::join!(set_disabled(store, person, "now()"), begins);

        set_disabled(store, person, "NULL").await;
        for cookie in [[1; 32], [2; 32]] {
            assert_eq!(store.session(cookie, now).await.unwrap(), None);
        }
        let app = decide_again(store, person, member.app_session, now).await;
        assert_eq!(app.unwrap().unwrap_err().reason, Missing::SignIn.into());
        let start = store.start_session(person, SignedInBy::Passkey, [3; 32], now);
        assert!(start.await.unwrap().is_ok());
        // Nobody else's were ended.
        let admin = &fixture.a.admin;
        let app = decide_again(store, admin.person, admin.app_session, now).await;
        assert!(app.unwrap().is_ok());
    }

    #[tokio::test]
    async fn a_disabled_person_has_no_session() {
        let fixture = Fixture::create().await;
        let (store, person, now) = (&fixture.store, fixture.a.member.person, now());
        let start = store.start_session(person, SignedInBy::Passkey, [1; 32], now);
        let session = start.await.unwrap().unwrap();
        fixture
            .database
            .run("UPDATE people SET disabled_at = now()")
            .await;
        assert_eq!(store.session([1; 32], now).await.unwrap(), None);
        let step_up = store.step_up(person, session, TOTP, [2; 32], now);
        assert_eq!(step_up.await.unwrap(), None);
        for person in [person, PersonId::new()] {
            let start = store.start_session(person, SignedInBy::Passkey, [2; 32], now);
            let refused = Err(SignInRefusal::PersonDisabled);
            assert_eq!(start.await.unwrap(), refused);
        }
    }

    /// Whoever runs an organization's outside login says nothing about those who left, nor about
    /// anyone who never was there.
    #[tokio::test]
    async fn an_outside_login_begins_nothing_for_someone_who_is_no_member() {
        let fixture = Fixture::create().await;
        let (store, a, b, now) = (&fixture.store, &fixture.a, &fixture.b, now());
        let count = "SELECT count(*) || ' ' || (SELECT count(*) FROM audit_log) FROM sessions";
        let before = fixture.database.value(count).await;
        for (person, login) in [
            (a.ended.person, a.outside),
            (a.member.person, b.outside),
            (a.member.person, nobodys_login()),
        ] {
            let by = SignedInBy::OutsideLogin(login);
            let start = store.start_session(person, by, [1; 32], now).await;
            assert_eq!(start.unwrap(), Err(SignInRefusal::NotAMember));
        }
        assert_eq!(fixture.database.value(count).await, before);

        // Nor is it added to a session, which stays as it is.
        let (person, session) = (a.member.person, a.member.session);
        let theirs = Proven::SignIn(SignedInBy::OutsideLogin(b.outside));
        let step_up = store.step_up(person, session, theirs, [2; 32], now);
        assert_eq!(step_up.await.unwrap(), None);
        assert_eq!(fixture.database.value(count).await, before);
        let revoked = format!(
            "SELECT revoked_at IS NULL FROM sessions WHERE id = '{}'",
            session.as_uuid()
        );
        assert_eq!(fixture.database.value(revoked).await, "true");
    }

    #[tokio::test]
    async fn every_kind_of_proof_is_read_back() {
        let fixture = Fixture::create().await;
        let (store, person, now) = (&fixture.store, fixture.a.member.person, now());
        let here = fixture.a.outside;
        let start = store.start_session(person, SignedInBy::Passkey, [0; 32], now);
        let mut session = start.await.unwrap().unwrap();
        let more = [
            PASSWORD,
            Proven::SignIn(SignedInBy::EmailCode),
            Proven::SignIn(SignedInBy::OutsideLogin(here)),
            TOTP,
            Proven::SecondStep(SecondStep::RecoveryCode),
        ];
        for (proven, cookie) in more.into_iter().zip(1..) {
            let step_up = store.step_up(person, session, proven, [cookie; 32], now);
            session = step_up.await.unwrap().unwrap();
        }
        let found = store.session([5; 32], now).await.unwrap().unwrap();
        let mut expected = vec![PASSKEY];
        expected.extend(more);
        assert_eq!(proven(&found), expected);
    }

    /// Someone belongs to a strict organization and to a patient one. Coming back to the patient one
    /// does not make them someone who was never away.
    #[tokio::test]
    async fn time_away_is_not_hidden_from_a_stricter_organization() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        fixture
            .database
            .run(format!(
                r#"UPDATE organizations SET rules = '{{"idle_minutes":60}}' WHERE id = '{}'"#,
                a.organization
            ))
            .await;
        let (person, now) = (fixture.shared, now());
        let hours = |hours| now + Duration::hours(hours);
        let opens = async |app, session, at| {
            let decision = decide_access(store, person, app, None, session, at).await;
            match decision.unwrap() {
                Decision::Granted(_) => true,
                Decision::Refused(refused) => {
                    assert_eq!(refused.reason, Reason::ProofMissing(Missing::SignIn));
                    false
                }
                other => panic!("{other:?}"),
            }
        };
        let start = store.start_session(person, SignedInBy::Passkey, [1; 32], now);
        let session = start.await.unwrap().unwrap();
        assert!(opens(a.app, session, now).await && opens(b.app, session, now).await);

        // Two at once, and one of them is late.
        let (one, two) = tokio::join!(
            store.session([1; 32], hours(2)),
            store.session([1; 32], hours(2) + Duration::MINUTE)
        );
        assert!(one.unwrap().is_some() && two.unwrap().is_some());
        let back = hours(2) + Duration::MINUTE;
        assert!(!opens(a.app, session, back).await);
        assert!(opens(b.app, session, back).await);

        // Nor does proving something else: a second step, or the login of the other organization.
        let step_up = store.step_up(person, session, TOTP, [2; 32], back);
        let session = step_up.await.unwrap().unwrap();
        let theirs = Proven::SignIn(SignedInBy::OutsideLogin(b.outside));
        let step_up = store.step_up(person, session, theirs, [3; 32], back);
        let session = step_up.await.unwrap().unwrap();
        assert!(!opens(b.app, session, hours(30)).await);
        assert!(opens(b.app, session, back).await);
        let decision = decide_access(store, person, a.app, None, session, back).await;
        assert!(matches!(decision.unwrap(), Decision::Refused(_)));

        // A passkey does.
        let step_up = store.step_up(person, session, PASSKEY, [4; 32], back);
        let session = step_up.await.unwrap().unwrap();
        assert!(opens(a.app, session, back).await);
    }

    #[tokio::test]
    async fn a_session_ends_after_the_longest_any_organization_allows() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let rules = |hours: u16, organization| {
            format!(
                r#"UPDATE organizations SET rules = '{{"longest_hours":{hours},"idle_minutes":60000}}' WHERE id = '{organization}';"#
            )
        };
        fixture
            .database
            .run(rules(10, a.organization) + &rules(20, b.organization))
            .await;
        let now = now();
        for (person, hours) in [(a.admin.person, 10), (fixture.shared, 20)] {
            let cookie = [hours; 32];
            let start = store.start_session(person, SignedInBy::Passkey, cookie, now);
            let session = start.await.unwrap().unwrap();
            let end = now + Duration::hours(hours.into());
            let before = end - Duration::SECOND;
            let row = store.session(cookie, before).await.unwrap();
            assert_eq!(row.map(|session| session.id), Some(session));
            assert_eq!(store.session(cookie, end).await.unwrap(), None);
            let stored = format!(
                "SELECT expires_at = created_at + interval '{hours} hours' FROM sessions WHERE id = '{}'",
                session.as_uuid()
            );
            assert_eq!(fixture.database.value(stored).await, "true");
        }
        // The rules of now count, and not those of when they signed in.
        fixture.database.run(rules(5, a.organization)).await;
        let later = now + Duration::hours(6);
        assert_eq!(store.session([10; 32], later).await.unwrap(), None);
    }

    /// Whoever disables someone at the moment they sign in waits for that, and ends it too.
    #[tokio::test]
    async fn nobody_is_disabled_while_a_session_of_theirs_begins() {
        let fixture = Fixture::create().await;
        let (store, person, now) = (&fixture.store, fixture.a.member.person, now());
        let mut tx = store.begin(AsPerson::new(person)).await.unwrap();
        assert!(tx.hold_enabled().await.unwrap());
        let id = person.as_uuid();
        let disable = format!("UPDATE people SET disabled_at = now() WHERE id = '{id}'");
        let begin = async {
            fixture.database.until_one_waits().await;
            let new = New {
                opened: None,
                proofs: vec![ProofRow::new(Proven::SignIn(SignedInBy::Passkey), now)],
                belongs_to: tx.belongs_to().await.unwrap(),
                replaces: None,
            };
            tx.create_session(&new, &[1; 32], now).await.unwrap();
            tx.commit().await.unwrap();
        };
        tokio::join!(fixture.database.run(disable), begin);
        let open = format!(
            "SELECT count(*) FROM sessions WHERE person_id = '{id}' AND revoked_at IS NULL"
        );
        assert_eq!(fixture.database.value(open).await, "0");
    }

    #[tokio::test]
    async fn that_someone_is_there_is_noted_and_never_taken_back() {
        let fixture = Fixture::create().await;
        let (store, person, now) = (&fixture.store, fixture.a.member.person, now());
        let start = store.start_session(person, SignedInBy::Passkey, [1; 32], now);
        let session = start.await.unwrap().unwrap();
        let sql = format!(
            "SELECT extract(epoch FROM last_seen_at - created_at)::integer || ' ' || idle_seconds
            FROM sessions WHERE id = '{}'",
            session.as_uuid()
        );
        for (at, noted) in [
            (59, "0 0"),
            (60, "60 60"),
            (600, "600 540"),
            (700, "700 540"),
            // From a copy of the program whose clock is behind.
            (30, "700 540"),
        ] {
            let found = store.session([1; 32], now + Duration::seconds(at)).await;
            assert!(found.unwrap().is_some());
            assert_eq!(fixture.database.value(&sql).await, noted, "after {at}");
        }
        let mut tx = store.begin(AsPerson::new(person)).await.unwrap();
        let early = now + Duration::seconds(30);
        tx.note_session(session, early).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(fixture.database.value(&sql).await, "700 540");
    }
}
