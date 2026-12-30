//! A sign-in to an app as the log and the rest of the database know it (ticket 18). Nothing is written
//! down for it here: the entries of the log are made where each thing happens, and whether an app came
//! for its tokens is read from its code.
//!
//! All of it is asked inside the walls of the organization that wants to know. A sign-in of somebody
//! else's is not left out here, it is not seen.

use std::collections::{BTreeSet, HashMap, HashSet};

use hallkeep_core::{
    Acting, AgainstTheApp, App, AppFound, AppId, AppSignIns, AppStanding, AppState, AskedAt,
    Attempted, EndedBy, Event, Explains, Failure, Fetched, Member, MembershipId, Mention, Named,
    NotKnown, OrganizationId, Proven, Reason, Ref, RequestFault, SamlSource, SignInFound,
    SignInStep, Thing, Works, is_by_saml,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::called::written;
use crate::error::{Error, Result};
use crate::oidc::SET_AT;
use crate::scope::{InOrganization, System, Tx};

/// The kinds of entry that tell of somebody on the way to an app.
const KINDS: &str = "('app_opened', 'app_refused', 'app_request_refused', 'refresh_replayed',
    'saml_name_refused', 'saml_answer_too_long')";

/// How many entries of a person or about an app are looked at, the newest first. Of what is older nobody
/// says that they cannot get in, and an app that is asked a million times costs no more.
const LOOKED_AT: u32 = 1000;

/// How many sign-ins to an app are looked through at most for the last that it came for. It is nearly
/// always the first of them.
const LOOKED_THROUGH: u32 = 10_000;

/// How many of those are looked at first, for each app.
const A_FEW: u32 = 5;

/// How many of the last tries of each app are looked at that say something of it, and how many of the
/// others beside them. So nobody pushes the ones out by sending any number of the others.
const LAST_TRIES: u32 = 30;

/// So many sign-ins, one after the other, that nothing came of are more than closed tabs.
const IN_A_ROW: u32 = 3;

/// Whether an app came for a sign-in `s` with its code `c`. A sign-in without a code was fetched, since
/// one that was not keeps its code. Once it has ended that is not known: its end uses the code up too.
const WAS_FETCHED: &str =
    "(c.used_at IS NOT NULL AND (s.ended_at IS NULL OR c.used_at < s.ended_at)
    OR c.hash IS NULL AND s.ended_at IS NULL)";

/// A sign-in that no app came for is removed an hour after the time for it (`EXPIRED`), and any other
/// stays for at least a day after its end. So one that is gone sooner than this was never fetched.
const GONE_UNFETCHED: Duration = Duration::hours(23);

impl Explains for Store {
    async fn sign_in_by_reference(
        &self,
        by: &Acting,
        reference: &str,
        now: OffsetDateTime,
    ) -> Result<Option<SignInFound>> {
        self.read_one_moment(by, |mut tx| async move {
            let sql = format!("l.reference = $2 AND l.kind IN {KINDS}");
            let entry = tx.last_entry(&sql, reference, None).await?;
            let Some(entry) = entry else {
                return Ok((tx, None));
            };
            let app = match app_of(&entry.event) {
                Some(app) => Some(tx.app_found(app).await?),
                None => None,
            };
            let person = match entry.who {
                Some(who) => Some(tx.person_here(who).await?),
                None => None,
            };
            let (tx, works) = match &app {
                Some(app) => tx.works(app).await?,
                None => (tx, None),
            };
            let (tx, found) = tx.found(Some(entry), app, person, now).await?;
            Ok((tx, Some(SignInFound { works, ..found })))
        })
        .await
    }

    async fn sign_in_of(
        &self,
        by: &Acting,
        person: MembershipId,
        app: &Ref<AppId>,
        now: OffsetDateTime,
    ) -> Result<SignInFound> {
        self.read_one_moment(by, |mut tx| async move {
            let person = tx.person_here(person).await?;
            let app = tx.app_here(app).await?.name;
            let app = tx.app_found(&app).await?;
            let entry = tx.last_of_person(person.id, app.name.id).await?;
            let of_nobody = match &app.state {
                AppState::Own(_) => tx.last_of_nobody(app.name.id).await?,
                AppState::OfAnother | AppState::Removed(_) | AppState::Gone => None,
            };
            let is_newer = |last: &Read| entry.as_ref().is_none_or(|one| last.at > one.at);
            let of_nobody = of_nobody.filter(is_newer).map(|entry| Attempted {
                at: entry.at,
                reference: entry.reference,
                event: entry.event,
                opened: None,
                fetched: Fetched::NotKnown,
                asked_userinfo: None,
                ended: None,
            });
            let (tx, works) = tx.works(&app).await?;
            let (tx, found) = tx.found(entry, Some(app), Some(person), now).await?;
            let found = SignInFound {
                of_nobody,
                works,
                ..found
            };
            Ok((tx, found))
        })
        .await
    }

    async fn app_standings(
        &self,
        by: &Acting,
        apps: &[AppId],
        now: OffsetDateTime,
    ) -> Result<HashMap<AppId, AppSignIns>> {
        self.read_one_moment(by, |tx| tx.app_standings(apps, now))
            .await
    }
}

/// Something that was tried at an app.
#[derive(Clone, sqlx::FromRow)]
struct Tried {
    app: Uuid,
    at: OffsetDateTime,
    reference: Option<String>,
    sign_in: Option<Uuid>,
    kind: String,
    /// The fault, by its code.
    why: Option<String>,
}

impl Tried {
    /// Whether the app was sent a code. Otherwise it is something that went wrong.
    fn was_let_in(&self) -> bool {
        self.kind == "app_opened"
    }

    /// Whether it says something of an app that ever worked.
    fn counts(&self) -> bool {
        self.was_let_in() || self.against_the_app() != AgainstTheApp::Nothing
    }

    /// What it says against the app. What came without somebody's code can be a stranger's.
    fn against_the_app(&self) -> AgainstTheApp {
        let why = self.why.as_deref().filter(|_| self.sign_in.is_some());
        let why = RequestFault::ALL
            .into_iter()
            .find(|one| Some(one.code()) == why);
        why.map_or(AgainstTheApp::Nothing, RequestFault::against_the_app)
    }
}

/// What is known of an app beside what was tried at it.
#[derive(Clone, Copy, Debug)]
struct Known {
    /// When it was last set in another way, and whether that was after it was added.
    set_at: OffsetDateTime,
    was_changed: bool,
    /// How far back what was tried at it can be read.
    seen_since: OffsetDateTime,
    ever_worked: bool,
    /// The first time since it last worked that it failed with somebody's code.
    went_wrong_at: Option<OffsetDateTime>,
    /// When it last got somebody of the organization in since it was set so, and of another one.
    own: Option<OffsetDateTime>,
    others: Option<OffsetDateTime>,
}

impl Known {
    fn worked_at(&self) -> Option<OffsetDateTime> {
        self.own.max(self.others)
    }

    /// From when on what says nothing against it is looked for, to tell its reference: nothing older is told,
    /// so it is not read either. Of an app that nobody ever got into all of it counts, from the beginning.
    fn others_since(&self) -> Option<OffsetDateTime> {
        let ever_worked = self.ever_worked || self.worked_at().is_some();
        ever_worked.then(|| self.own.map_or(self.set_at, |own| own.max(self.set_at)))
    }

    /// Since when it fails with the codes that it brings.
    fn fails_since(&self) -> Option<OffsetDateTime> {
        let since = self.went_wrong_at.filter(|at| *at > self.set_at)?;
        self.worked_at()
            .is_none_or(|worked| worked < since)
            .then_some(since)
    }

    /// Whether it gets people in, however many did not come back to it: whoever has a page can send
    /// somebody who is signed in to the app's own address, as often as they like.
    fn works(&self) -> Option<Works> {
        if self.fails_since().is_some() {
            return None;
        }
        let own = self.own.map(Works::At);
        own.or(self.others.map(|_| Works::ForOthers))
    }

    /// So many of the last sign-ins that nothing came of that it is not known any more whether it works.
    /// `tries` are the newest, the newest first.
    fn lost_in_a_row(&self, tries: &[Tried], fetched: &HashMap<Uuid, Fetched>) -> Option<NotKnown> {
        let after = self.worked_at().unwrap_or(self.set_at).max(self.set_at);
        let mut lost = HashSet::new();
        let mut since = None;
        for one in tries.iter().take_while(|one| one.at > after) {
            let Some(sign_in) = one.sign_in else {
                continue;
            };
            let is_lost = match (one.was_let_in(), fetched.get(&sign_in)) {
                (true, Some(Fetched::Never)) => true,
                (true, Some(Fetched::NotYet)) => false,
                // One that was fetched and then sent again was found at its fault.
                (true, _) if lost.contains(&sign_in) => true,
                (true, _) => break,
                (false, _) => one.against_the_app() == AgainstTheApp::InARow,
            };
            if is_lost {
                lost.insert(sign_in);
                since = Some(one.at);
            }
        }
        let times = u32::try_from(lost.len()).ok()?;
        since
            .filter(|_| times >= IN_A_ROW)
            .map(|since| NotKnown::Unfinished { times, since })
    }

    /// Why nothing is known of an app that neither works nor failed.
    fn not_known(&self, tries: &[Tried], fetched: &HashMap<Uuid, Fetched>) -> Option<NotKnown> {
        let since_set = || tries.iter().take_while(|one| one.at > self.set_at);
        let let_in = || {
            let let_in = since_set().filter(|one| one.was_let_in());
            let_in.map(|one| one.sign_in.and_then(|sign_in| fetched.get(&sign_in)))
        };
        let came_to_nothing =
            |one: Option<&Fetched>| matches!(one, Some(Fetched::Never | Fetched::NotYet));
        // Of what is not seen it cannot be said that nobody signed in.
        let counted = since_set().filter(|one| one.counts()).count();
        let is_all_seen = self.set_at >= self.seen_since && counted < LAST_TRIES as usize;
        if !let_in().all(came_to_nothing) {
            Some(NotKnown::LongAgo)
        } else if self.was_changed && is_all_seen {
            Some(NotKnown::Changed { at: self.set_at })
        } else if let_in().any(|one| one == Some(&Fetched::NotYet)) {
            None
        } else {
            Some(NotKnown::LongAgo)
        }
    }

    /// Whether somebody was let in and something is still wrong with it, for an app that never worked.
    fn went_wrong(one: &Tried, fetched: &HashMap<Uuid, Fetched>) -> bool {
        let fetched = one.sign_in.and_then(|sign_in| fetched.get(&sign_in));
        !one.was_let_in() || fetched == Some(&Fetched::Never)
    }

    fn sign_ins(&self, tries: &[Tried], fetched: &HashMap<Uuid, Fetched>) -> AppSignIns {
        let is_since = |one: &&Tried| one.at > self.set_at;
        let ever_worked = self.ever_worked || self.worked_at().is_some();
        if !ever_worked {
            let since = tries.iter().take_while(is_since);
            let wrong: Vec<_> = since.filter(|one| Self::went_wrong(one, fetched)).collect();
            let standing = match wrong.last() {
                Some(first) => AppStanding::Stopped { since: first.at },
                None if tries.is_empty() => AppStanding::NeverTried,
                None => AppStanding::NotKnown(self.not_known(tries, fetched)),
            };
            return AppSignIns {
                standing,
                ever_worked,
                reference: wrong.first().and_then(|last| last.reference.clone()),
            };
        }
        let gone_wrong = match self.fails_since() {
            Some(since) => Some((AppStanding::Stopped { since }, AgainstTheApp::AtOnce)),
            // Somebody else can be behind that, as with `works`, so it does not say that the app stopped.
            None => self
                .lost_in_a_row(tries, fetched)
                .map(|why| (AppStanding::NotKnown(Some(why)), AgainstTheApp::InARow)),
        };
        if let Some((standing, with)) = gone_wrong {
            let mut since_set = tries.iter().take_while(is_since);
            let last = since_set.find(|one| one.against_the_app() == with);
            return AppSignIns {
                standing,
                ever_worked,
                reference: last.and_then(|last| last.reference.clone()),
            };
        }
        let not_known = || AppStanding::NotKnown(self.not_known(tries, fetched));
        let standing = self.works().map_or_else(not_known, AppStanding::Works);
        // Of others it is not said when they were there, so neither what came after it.
        let let_in = tries.iter().find(|one| one.was_let_in()).map(|one| one.at);
        let after = match standing {
            AppStanding::NotKnown(_) => let_in,
            _ => self.own,
        };
        let after = after.map_or(self.set_at, |after| after.max(self.set_at));
        let mut later = tries.iter().take_while(|one| one.at > after);
        // One that came with a code is from before somebody got in again, or the app would have stopped.
        let last =
            later.find(|one| one.why.is_some() && one.against_the_app() != AgainstTheApp::AtOnce);
        AppSignIns {
            standing,
            ever_worked,
            reference: last.and_then(|last| last.reference.clone()),
        }
    }
}

/// Its id, and then as in [`Known`].
type AboutAnApp = (
    Uuid,
    OffsetDateTime,
    bool,
    OffsetDateTime,
    bool,
    Option<OffsetDateTime>,
);

/// The faults with which an app does not get the tokens of a code.
fn faults_with_a_code() -> Vec<&'static str> {
    let faults = RequestFault::ALL.into_iter();
    let faults = faults.filter(|why| why.step(Some(AskedAt::Token)) == SignInStep::Fetched);
    faults.map(RequestFault::code).collect()
}

/// Whether the organization $1 has one of the faults $2 in its log about a sign-in `o.sid`. Of what is
/// about one of them the oldest is looked at: that comes with its code, and an app can go on asking for
/// ever after.
fn was_faulty() -> String {
    format!(
        "EXISTS (
            SELECT FROM (SELECT entry_id FROM audit_log_about
                WHERE organization_id = $1 AND about = o.sid
                ORDER BY at, entry_id LIMIT {LOOKED_AT}) r
            CROSS JOIN LATERAL (SELECT * FROM audit_log WHERE id = r.entry_id OFFSET 0) l
            WHERE l.organization_id = $1 AND l.kind = 'app_request_refused'
                AND l.details ->> 'why' = ANY ($2)
            OFFSET 0)"
    )
}

/// An entry of the log, read back.
struct Read {
    at: OffsetDateTime,
    reference: Option<String>,
    who: Option<MembershipId>,
    event: Event,
}

impl Read {
    /// None when it was written by a later version, before a way back to this one.
    fn of(row: &PgRow) -> Result<Option<Self>> {
        let kind: String = row.try_get("kind")?;
        let mut details: Value = row.try_get("details")?;
        if let Some(details) = details.as_object_mut() {
            details.insert("kind".to_owned(), kind.into());
        }
        let Ok(event) = serde_json::from_value(written(details)) else {
            return Ok(None);
        };
        let who: Option<Uuid> = row.try_get("actor_id")?;
        Ok(Some(Self {
            at: row.try_get("at")?,
            reference: row.try_get("reference")?,
            who: who.map(MembershipId::from_uuid),
            event,
        }))
    }
}

fn app_of(event: &Event) -> Option<&Mention<AppId>> {
    match event {
        Event::AppOpened { app, .. }
        | Event::AppRefused { app, .. }
        | Event::RefreshReplayed { app, .. }
        | Event::SamlNameRefused { app, .. }
        | Event::SamlAnswerTooLong { app } => Some(app),
        Event::AppRequestRefused { app, .. } => app.as_ref(),
        _ => None,
    }
}

/// The app, when it is the organization's own and uses SAML. Of another's, nobody here is told what people
/// are called there.
fn by_saml(app: &AppFound) -> Option<AppId> {
    match &app.state {
        AppState::Own(own) => own.saml().map(|_| own.id),
        AppState::OfAnother | AppState::Removed(_) | AppState::Gone => None,
    }
}

fn is_told_groups(app: &AppFound) -> bool {
    let AppState::Own(own) = &app.state else {
        return false;
    };
    let mut told = own.saml().into_iter().flat_map(|saml| &saml.attributes);
    told.any(|one| one.from == SamlSource::Groups)
}

fn mention(app: &App) -> Mention<AppId> {
    Mention {
        id: app.id,
        name: app.name.clone(),
        title: app.title.clone(),
    }
}

/// None for an app that is not there.
fn if_there<T>(app: Result<T>) -> Result<Option<T>> {
    match app {
        Ok(app) => Ok(Some(app)),
        Err(Error::Management(Failure::NotFound(Thing::App))) => Ok(None),
        Err(error) => Err(error),
    }
}

/// What the app knows the sign-in by that an entry is about.
fn sign_in_of(event: &Event) -> Option<Uuid> {
    match event {
        Event::AppOpened { sign_in, .. }
        | Event::AppRefused { sign_in, .. }
        | Event::RefreshReplayed { sign_in, .. }
        | Event::AppRequestRefused { sign_in, .. } => *sign_in,
        _ => None,
    }
}

/// A sign-in that an app came for.
#[derive(Clone, sqlx::FromRow)]
struct CameFor {
    /// What the app knows it by.
    sid: Uuid,
    at: OffsetDateTime,
}

impl<S> Tx<S> {
    /// Those of these sign-ins that the app came for, the newest first. `among` is ours and never what somebody sent;
    /// `value` is its $1. The end of a sign-in uses up its code in the same moment.
    async fn came_for(&mut self, among: &str, value: Uuid) -> Result<Vec<CameFor>> {
        // One after the other, so that this ends when there are enough. Without `OFFSET 0` all of them
        // can be joined with whole tables.
        let sql = format!(
            "SELECT s.sid, coalesce(c.used_at, s.created_at) AS at
            FROM ({among}) o
            CROSS JOIN LATERAL (SELECT * FROM app_sessions WHERE id = o.id OFFSET 0) s
            LEFT JOIN LATERAL (
                SELECT * FROM auth_codes WHERE app_session_id = o.id OFFSET 0) c ON true
            WHERE {WAS_FETCHED}
            ORDER BY o.newest DESC LIMIT {LOOKED_AT}"
        );
        let found = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(value)
            .fetch_all(self.connection())
            .await?;
        Ok(found)
    }
}

impl Tx<InOrganization> {
    /// The newest entry that this is true of, about the app if one is named. `which` is what an index
    /// finds. It is ours and never what somebody sent; that is `value`, its $2.
    async fn last_entry(
        &mut self,
        which: &str,
        value: impl ToString,
        app: Option<AppId>,
    ) -> Result<Option<Read>> {
        // Only the newest are looked at, along the index, and only then for the app.
        let sql = format!(
            "SELECT * FROM (
                SELECT l.id, l.at, l.kind, l.actor_id, l.reference, l.details FROM audit_log l
                WHERE l.organization_id = $1 AND {which}
                ORDER BY l.at DESC, l.id DESC LIMIT {LOOKED_AT}) l
            WHERE $3::text IS NULL OR l.details -> 'app' ->> 'id' = $3
            ORDER BY l.at DESC, l.id DESC LIMIT 1"
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(value.to_string())
            .bind(app.map(|app| app.to_string()))
            .fetch_optional(self.connection())
            .await?;
        Ok(row.as_ref().map(Read::of).transpose()?.flatten())
    }

    /// The newest entry about an app that this is true of. `which` is ours and never what somebody sent.
    async fn last_about(&mut self, app: AppId, which: &str) -> Result<Option<Read>> {
        let sql = format!(
            "SELECT l.at, l.kind, l.actor_id, l.reference, l.details
            FROM (SELECT at, entry_id FROM audit_log_about
                WHERE organization_id = $1 AND about = $2
                ORDER BY at DESC, entry_id DESC LIMIT {LOOKED_AT}) o
            CROSS JOIN LATERAL (SELECT * FROM audit_log WHERE id = o.entry_id OFFSET 0) l
            WHERE l.organization_id = $1 AND {which}
            ORDER BY o.at DESC, o.entry_id DESC LIMIT 1"
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(app.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        Ok(row.as_ref().map(Read::of).transpose()?.flatten())
    }

    /// The last that is known of a person on the way to an app. It is looked for among what they did and
    /// among what is about the app, so that neither a person with many sign-ins elsewhere nor an app
    /// with many faults hides it.
    async fn last_of_person(&mut self, person: MembershipId, app: AppId) -> Result<Option<Read>> {
        let theirs = format!("l.actor_id = $2::uuid AND l.kind IN {KINDS}");
        let theirs = self.last_entry(&theirs, person, Some(app)).await?;
        let person = person.as_uuid();
        let about = format!("l.actor_id = '{person}' AND l.kind IN {KINDS}");
        let about = self.last_about(app, &about).await?;
        Ok(theirs.into_iter().chain(about).max_by_key(|entry| entry.at))
    }

    /// An app that an entry names, as it is now.
    async fn app_found(&mut self, app: &Mention<AppId>) -> Result<AppFound> {
        let by_id = Ref::Id(app.id);
        if let Some(own) = if_there(self.app(&by_id).await)? {
            return Ok(AppFound {
                name: mention(&own),
                state: AppState::Own(Box::new(own)),
            });
        }
        if let Some(row) = if_there(self.app_here(&by_id).await)? {
            return Ok(AppFound {
                name: row.name,
                state: AppState::OfAnother,
            });
        }
        // Only the organization that it belonged to has this in its log.
        let removed = self.last_about(app.id, "l.kind = 'app_removed'").await?;
        let state = match removed {
            Some(_) => {
                let of_that_name = Ref::Name(app.name.clone());
                let now = if_there(self.app(&of_that_name).await)?;
                AppState::Removed(now.as_ref().map(mention))
            }
            None => AppState::Gone,
        };
        Ok(AppFound {
            name: app.clone(),
            state,
        })
    }

    async fn found(
        mut self,
        entry: Option<Read>,
        app: Option<AppFound>,
        person: Option<Member>,
        now: OffsetDateTime,
    ) -> Result<(Self, SignInFound)> {
        let is_here = |app: &&AppFound| matches!(app.state, AppState::Own(_) | AppState::OfAnother);
        let opens = match (app.as_ref().filter(is_here), &person) {
            (Some(app), Some(person)) => Some(self.opens_now(app, person, now).await?),
            _ => None,
        };
        let got_in = match (&app, &person) {
            (Some(app), Some(person)) => self.got_in(person.id, app.name.id).await?,
            _ => None,
        };
        let rules = match &person {
            Some(person) => {
                let rules = self.rules(None).await?.rules;
                Some(self.rules_of_member(&rules, person.id).await?)
            }
            None => None,
        };
        let attempt = match entry {
            Some(entry) => Some(self.attempted(entry, now).await?),
            None => None,
        };
        let to_open = match (&app, &person, &opens) {
            (Some(app), Some(person), Some(Ok(_))) => by_saml(app).zip(Some(person.id)),
            _ => None,
        };
        let groups = match (&to_open, app.as_ref().is_some_and(is_told_groups)) {
            (Some((_, person)), true) => self.groups_of(*person).await?,
            _ => BTreeSet::new(),
        };
        let (tx, stops) = match to_open {
            Some((app, person)) => self.stops_at_saml(app, person).await?,
            None => (self, None),
        };
        let (tx, answered) = match app.as_ref().and_then(by_saml) {
            Some(app) => tx.last_answered(app).await?,
            None => (tx, None),
        };
        let found = SignInFound {
            attempt,
            app,
            person: person.map(|person| Named {
                id: person.id,
                name: person.name,
            }),
            opens,
            of_nobody: None,
            works: None,
            got_in,
            rules,
            stops,
            groups,
            answered,
        };
        Ok((tx, found))
    }

    async fn groups_of(&mut self, person: MembershipId) -> Result<BTreeSet<String>> {
        let groups: Vec<String> = sqlx::query_scalar(
            "SELECT g.name::text FROM group_members i
            JOIN groups g ON g.organization_id = i.organization_id AND g.id = i.group_id
            WHERE i.organization_id = $1 AND i.membership_id = $2",
        )
        .bind(self.organization())
        .bind(person.as_uuid())
        .fetch_all(self.connection())
        .await?;
        Ok(groups.into_iter().collect())
    }

    /// When somebody was last sent with an answer to one of the organization's own apps, since how it is
    /// connected was last set. Of its own people the log says when. That it was somebody of another
    /// organization is told without a time, as with `works`.
    ///
    /// Nobody else can undo it: it goes on when they have signed out, and when the app is opened to one more
    /// organization, which says yes at a moment of its own choosing.
    async fn last_answered(mut self, app: AppId) -> Result<(Self, Option<Works>)> {
        let organization = OrganizationId::from_uuid(self.organization());
        let set_at: OffsetDateTime =
            sqlx::query_scalar("SELECT set_at FROM apps WHERE organization_id = $1 AND id = $2")
                .bind(organization.as_uuid())
                .bind(app.as_uuid())
                .fetch_one(self.connection())
                .await?;
        let own = self.last_about(app, "l.kind = 'app_opened'").await?;
        if let Some(own) = own.filter(|own| own.at > set_at) {
            return Ok((self, Some(Works::At(own.at))));
        }
        let mut everywhere = self.enter(System::FindToken).await?;
        // Those that are open and those that are over have an index each. And the app is looked up as one that
        // is not known beforehand: for one that many use, Postgres would else go through the sign-ins to all
        // apps since then, and an app that was set wrongly has none of its own.
        let is_answered: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM (SELECT $1::uuid AS app, $2::timestamptz AS set_at OFFSET 0) a
                CROSS JOIN LATERAL (
                    (SELECT FROM app_sessions
                        WHERE app_id = a.app AND created_at > a.set_at AND ended_at IS NULL LIMIT 1)
                    UNION ALL
                    (SELECT FROM app_sessions
                        WHERE app_id = a.app AND created_at > a.set_at AND ended_at IS NOT NULL LIMIT 1)
                ) s)",
        )
        .bind(app.as_uuid())
        .bind(set_at)
        .fetch_one(everywhere.connection())
        .await?;
        let tx = everywhere.in_organization(organization).await?;
        Ok((tx, is_answered.then_some(Works::ForOthers)))
    }

    async fn opens_now(
        &mut self,
        app: &AppFound,
        person: &Member,
        now: OffsetDateTime,
    ) -> Result<Result<BTreeSet<String>, Reason>> {
        let app = self.app_here(&Ref::Id(app.name.id)).await?;
        self.opens(app, person.id, person.ended_at, now).await
    }

    /// The last wrong request of the app that came before anybody was known. One about a sign-in is of
    /// someone, who came through another organization when they are not named.
    async fn last_of_nobody(&mut self, app: AppId) -> Result<Option<Read>> {
        let of_nobody = "l.kind = 'app_request_refused' AND l.actor_id IS NULL
            AND l.details ->> 'sign_in' IS NULL";
        self.last_about(app, of_nobody).await
    }

    /// When one of the organization's own apps last came for tokens and got them, as it is set now.
    async fn works(self, app: &AppFound) -> Result<(Self, Option<Works>)> {
        if !matches!(app.state, AppState::Own(_)) {
            return Ok((self, None));
        }
        let app = app.name.id;
        let (tx, known) = self.known_of(&[app]).await?;
        Ok((tx, known.get(&app).and_then(Known::works)))
    }

    /// Those of these apps that are the organization's own and use OpenID Connect: one that uses SAML never
    /// comes back for anything, so of it nobody knows whether people got in. What an app was set to before says nothing of
    /// whether it would get tokens again. Somebody of any organization that it is open to can have been
    /// the one who got in, and no more of them than that comes out of here. When there was one of the
    /// organization's own, it is their time that is told, also if somebody else came later: that they did
    /// would otherwise show in the moment that they do.
    async fn known_of(mut self, apps: &[AppId]) -> Result<(Self, HashMap<AppId, Known>)> {
        let sql = format!(
            "SELECT a.id, {SET_AT}, {SET_AT} > a.created_at,
                now() - o.audit_retention_days * interval '1 day', w.app_id IS NOT NULL,
                w.went_wrong_at
            FROM apps a JOIN organizations o ON o.id = a.organization_id
            JOIN oidc_connections c ON c.organization_id = a.organization_id AND c.app_id = a.id
            LEFT JOIN apps_that_worked w
                ON w.organization_id = a.organization_id AND w.app_id = a.id
            WHERE a.organization_id = $1 AND a.id = ANY ($2)"
        );
        let ids: Vec<_> = apps.iter().map(|app| app.as_uuid()).collect();
        let own: Vec<AboutAnApp> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(ids)
            .fetch_all(self.connection())
            .await?;
        let own = own.into_iter().map(
            |(app, set_at, was_changed, seen_since, ever_worked, went_wrong_at)| {
                let known = Known {
                    set_at,
                    was_changed,
                    seen_since,
                    ever_worked,
                    went_wrong_at,
                    own: None,
                    others: None,
                };
                (AppId::from_uuid(app), known)
            },
        );
        let mut known: HashMap<_, _> = own.collect();
        let all: Vec<_> = known.iter().map(|(app, one)| (*app, one.set_at)).collect();
        let (tx, came) = self.last_came(&all, true).await?;
        for (app, at) in came {
            known.entry(app).and_modify(|one| one.own = Some(at));
        }
        let of_others: Vec<_> = known
            .iter()
            .filter(|(_, one)| one.works().is_none())
            .map(|(app, one)| (*app, one.set_at))
            .collect();
        let (tx, came) = tx.last_came(&of_others, false).await?;
        for (app, at) in came {
            known.entry(app).and_modify(|one| one.others = Some(at));
        }
        Ok((tx, known))
    }

    /// When each of these apps last came for the tokens of a sign-in and got them, since it was last
    /// changed. `own` is whether it is about those who came through this organization, or through others.
    async fn last_came(
        self,
        apps: &[(AppId, OffsetDateTime)],
        own: bool,
    ) -> Result<(Self, HashMap<AppId, OffsetDateTime>)> {
        // A used code tells it, and goes an hour or more after it was given. Those for which nobody came
        // go no sooner, with their sign-in. So the sign-ins from before that which nobody ended are looked
        // for as well, and what somebody opens and never fetches hides nothing.
        let each = |among: &str| {
            format!(
                "(SELECT s.sid, t.at FROM ({among} LIMIT {LOOKED_THROUGH}) o
                CROSS JOIN LATERAL (SELECT * FROM app_sessions WHERE id = o.id OFFSET 0) s
                LEFT JOIN LATERAL (
                    SELECT * FROM auth_codes WHERE app_session_id = o.id OFFSET 0) c ON true
                CROSS JOIN LATERAL (SELECT coalesce(c.used_at, s.created_at) AS at) t
                WHERE {WAS_FETCHED} AND (o.organization_id = $3) = $4
                    AND t.at > a.changed
                ORDER BY o.newest DESC LIMIT $5)"
            )
        };
        let by_code = each(
            "SELECT app_session_id AS id, organization_id, used_at AS newest FROM auth_codes
            WHERE app_id = a.app AND used_at IS NOT NULL
                AND used_at > a.changed
            ORDER BY used_at DESC",
        );
        let by_sign_in = each(
            "SELECT id, organization_id, created_at AS newest FROM app_sessions
            WHERE app_id = a.app AND ended_at IS NULL AND created_at < now() - interval '1 hour'
                AND created_at > a.an_hour_before
            ORDER BY created_at DESC",
        );
        let sql = format!(
            "SELECT a.app, f.sid, f.at FROM (
                SELECT app, changed, changed - interval '1 hour' AS an_hour_before
                FROM unnest($1::uuid[], $2::timestamptz[]) a (app, changed) OFFSET 0) a
            CROSS JOIN LATERAL (
                SELECT * FROM ({by_code} UNION ALL {by_sign_in}) b ORDER BY at DESC LIMIT $5) f"
        );
        let organization = OrganizationId::from_uuid(self.organization());
        let mut found = HashMap::new();
        let mut left = apps.to_vec();
        let mut tx = self;
        // It is nearly always the first of them. Only where all of those went wrong are more looked at.
        for most in [A_FEW, LOOKED_AT] {
            if left.is_empty() {
                break;
            }
            let (ids, changed): (Vec<_>, Vec<_>) =
                left.iter().map(|(app, at)| (app.as_uuid(), *at)).unzip();
            let mut everywhere = tx.enter(System::FindToken).await?;
            let came: Vec<(Uuid, Uuid, OffsetDateTime)> =
                sqlx::query_as(sqlx::AssertSqlSafe(sql.clone()))
                    .bind(ids)
                    .bind(changed)
                    .bind(organization.as_uuid())
                    .bind(own)
                    .bind(i64::from(most))
                    .fetch_all(everywhere.connection())
                    .await?;
            tx = everywhere.in_organization(organization).await?;
            // What was wrong with a request of the app is in this log, whoever it was about.
            let faulty = tx.faulty(came.iter().map(|(_, sid, _)| *sid)).await?;
            left.retain(|(app, _)| {
                let of_it = || came.iter().filter(|(of, ..)| *of == app.as_uuid());
                let good = of_it().filter(|(_, sid, _)| !faulty.contains(sid));
                match good.map(|(_, _, at)| *at).max() {
                    Some(at) => {
                        found.insert(*app, at);
                        false
                    }
                    None => of_it().count() >= most as usize,
                }
            });
        }
        Ok((tx, found))
    }

    /// Those of these sign-ins whose tokens the app did not get, since something was wrong with its code.
    async fn faulty(&mut self, sids: impl Iterator<Item = Uuid>) -> Result<HashSet<Uuid>> {
        let sql = format!(
            "SELECT o.sid FROM unnest($3::uuid[]) o (sid) WHERE {}",
            was_faulty()
        );
        let faulty: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(faults_with_a_code())
            .bind(sids.collect::<Vec<_>>())
            .fetch_all(self.connection())
            .await?;
        Ok(faulty.into_iter().collect())
    }

    /// The newest of what was tried at each of these apps, the newest first: what says something of the app,
    /// and what does not since then.
    async fn last_tries(
        &mut self,
        apps: &[(AppId, Option<OffsetDateTime>)],
    ) -> Result<HashMap<AppId, Vec<Tried>>> {
        // The time is compared as it is: with any function around it the wall would keep it from the index,
        // and all that was ever tried at an app would be read.
        let part = |since: &str, which: &str| {
            format!(
                "(SELECT l.at, l.reference, l.id, (l.details ->> 'sign_in')::uuid AS sign_in, l.kind,
                    CASE l.kind WHEN 'app_request_refused' THEN l.details ->> 'why' END AS why
                FROM (SELECT at, entry_id FROM audit_log_about
                    WHERE organization_id = $1 AND about = a.app {since}
                    ORDER BY at DESC, entry_id DESC LIMIT {LOOKED_AT}) o
                CROSS JOIN LATERAL (SELECT * FROM audit_log WHERE id = o.entry_id OFFSET 0) l
                CROSS JOIN LATERAL (SELECT l.kind = 'app_opened' OR l.kind = 'app_request_refused'
                    AND l.details ->> 'asked_at' = 'token' AND l.details ->> 'sign_in' IS NOT NULL
                    AND l.details ->> 'why' = ANY ($4) AS counts) c
                WHERE l.organization_id = $1 AND {which}
                ORDER BY o.at DESC, o.entry_id DESC LIMIT {LAST_TRIES})"
            )
        };
        let sql = format!(
            "SELECT a.app, l.at, l.reference, l.sign_in, l.kind, l.why
            FROM unnest($2::uuid[], $3::timestamptz[]) WITH ORDINALITY a (app, since, n)
            CROSS JOIN LATERAL ({} UNION ALL {}) l
            ORDER BY a.n, l.at DESC, l.id DESC",
            part("", "c.counts"),
            part(
                "AND at > a.since",
                "NOT c.counts AND (l.kind = 'app_refused' OR l.kind = 'app_request_refused'
                        AND l.details ->> 'asked_at' IN ('sign_in', 'token'))"
            ),
        );
        let (ids, since): (Vec<_>, Vec<_>) = apps
            .iter()
            .map(|(app, since)| (app.as_uuid(), since.unwrap_or(OffsetDateTime::UNIX_EPOCH)))
            .unzip();
        let faults = RequestFault::ALL.into_iter();
        let faults = faults.filter(|why| why.against_the_app() != AgainstTheApp::Nothing);
        let rows: Vec<Tried> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(ids)
            .bind(since)
            .bind(faults.map(RequestFault::code).collect::<Vec<_>>())
            .fetch_all(self.connection())
            .await?;
        let mut tries: HashMap<_, Vec<_>> = HashMap::new();
        for one in rows {
            tries
                .entry(AppId::from_uuid(one.app))
                .or_default()
                .push(one);
        }
        Ok(tries)
    }

    async fn app_standings(
        self,
        apps: &[AppId],
        now: OffsetDateTime,
    ) -> Result<(Self, HashMap<AppId, AppSignIns>)> {
        let (mut tx, mut known) = self.known_of(apps).await?;
        let since: Vec<_> = known
            .iter()
            .map(|(app, one)| (*app, one.others_since()))
            .collect();
        // Until Postgres has counted the log it would sort all that is about each app, twice.
        tx.follow_indexes().await?;
        let tries = tx.last_tries(&since).await?;
        let let_in = tries.values().flatten().filter(|one| one.was_let_in());
        let let_in: Vec<_> = let_in
            .filter_map(|one| Some((one.sign_in?, one.at)))
            .collect();
        let fetched = tx.fetched(&let_in, now).await?;
        let of = |app: &AppId| tries.get(app).map_or(&[][..], Vec::as_slice);
        // Where nobody of the organization got back, somebody of another one may have.
        let lost = known
            .iter()
            .filter(|(app, one)| one.lost_in_a_row(of(app), &fetched).is_some());
        let lost: Vec<_> = lost.map(|(app, one)| (*app, one.set_at)).collect();
        let (mut tx, came) = tx.last_came(&lost, false).await?;
        for (app, at) in came {
            known.entry(app).and_modify(|one| one.others = Some(at));
        }
        let quiet = known.iter().filter(|(_, one)| one.works().is_none());
        let quiet: Vec<_> = quiet.map(|(app, _)| *app).collect();
        for (app, at) in tx.seen_since(&quiet).await? {
            let further = |one: &mut Known| one.seen_since = one.seen_since.max(at);
            known.entry(app).and_modify(further);
        }
        let sign_ins = known
            .iter()
            .map(|(app, one)| (*app, one.sign_ins(of(app), &fetched)));
        Ok((tx, sign_ins.collect()))
    }

    /// Of those of these apps about which there is more in the log than is looked at, how far back that is.
    async fn seen_since(&mut self, apps: &[AppId]) -> Result<Vec<(AppId, OffsetDateTime)>> {
        let sql = format!(
            "SELECT a.app, l.at FROM unnest($2::uuid[]) a (app)
            CROSS JOIN LATERAL (
                SELECT at FROM audit_log_about WHERE organization_id = $1 AND about = a.app
                ORDER BY at DESC, entry_id DESC OFFSET {LOOKED_AT} - 1 LIMIT 1) l"
        );
        let apps: Vec<_> = apps.iter().map(|app| app.as_uuid()).collect();
        let seen: Vec<(Uuid, OffsetDateTime)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(apps)
            .fetch_all(self.connection())
            .await?;
        let seen = seen.into_iter();
        Ok(seen.map(|(app, at)| (AppId::from_uuid(app), at)).collect())
    }

    /// When an app last came for the tokens of a sign-in of this person to it and got them.
    async fn got_in(&mut self, person: MembershipId, app: AppId) -> Result<Option<OffsetDateTime>> {
        let (app, organization) = (app.as_uuid(), self.organization());
        // Their ids are in the order in which they were made.
        let theirs = format!(
            "SELECT id, id AS newest FROM app_sessions
            WHERE organization_id = '{organization}' AND app_id = '{app}'
                AND person_id = (SELECT person_id FROM memberships WHERE id = $1)
            ORDER BY id DESC LIMIT {LOOKED_AT}"
        );
        let theirs = self.came_for(&theirs, person.as_uuid()).await?;
        self.first_without_fault(theirs).await
    }

    /// The first of these sign-ins that the app got its tokens for. A code that was used and then found
    /// to be wrong in another way ended the sign-in, and is in the log.
    async fn first_without_fault(&mut self, among: Vec<CameFor>) -> Result<Option<OffsetDateTime>> {
        // One after the other, so that this ends at the first that fits.
        let sql = format!(
            "SELECT o.at FROM unnest($3::uuid[], $4::timestamptz[]) WITH ORDINALITY o (sid, at, n)
            WHERE NOT {}
            ORDER BY o.n LIMIT 1",
            was_faulty()
        );
        let (sids, at): (Vec<_>, Vec<_>) = among.iter().map(|one| (one.sid, one.at)).unzip();
        let first = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(faults_with_a_code())
            .bind(sids)
            .bind(at)
            .fetch_optional(self.connection())
            .await?;
        Ok(first)
    }

    async fn attempted(&mut self, entry: Read, now: OffsetDateTime) -> Result<Attempted> {
        let sign_in = sign_in_of(&entry.event);
        let opened = match (&entry.event, sign_in) {
            (Event::AppOpened { with, .. }, _) => Some((entry.at, with.clone())),
            (_, Some(sign_in)) => self.opened(sign_in).await?,
            _ => None,
        };
        let fetched = match (sign_in, &opened) {
            (Some(sign_in), Some((at, _))) if !is_by_saml(&entry.event) => {
                let mut fetched = self.fetched(&[(sign_in, *at)], now).await?;
                fetched.remove(&sign_in)
            }
            _ => None,
        };
        let asked_userinfo = match sign_in {
            Some(sign_in) => self.asked_userinfo(sign_in).await?,
            None => None,
        };
        let was_over = matches!(
            entry.event,
            Event::AppRequestRefused {
                why: RequestFault::CodeOver | RequestFault::RefreshOver,
                ..
            }
        );
        let ended = match sign_in.filter(|_| was_over) {
            Some(sign_in) => {
                let opened_at = opened.as_ref().map(|(at, _)| *at);
                self.ended(&entry, sign_in, opened_at).await?
            }
            None => None,
        };
        Ok(Attempted {
            at: entry.at,
            reference: entry.reference,
            event: entry.event,
            opened,
            fetched: fetched.unwrap_or(Fetched::NotKnown),
            asked_userinfo,
            ended,
        })
    }

    /// What had ended a sign-in before the app came with this. What the log has about the sign-in itself
    /// is sure, and comes first. Otherwise it is looked at what was taken from the person or from the app
    /// since the sign-in began. What came after its end was not it: they can have signed out of Hallkeep
    /// before, which this log does not say. When it ended is known for a day.
    async fn ended(
        &mut self,
        came: &Read,
        sign_in: Uuid,
        opened_at: Option<OffsetDateTime>,
    ) -> Result<Option<(OffsetDateTime, EndedBy)>> {
        let faults = RequestFault::ALL.into_iter();
        let faults = faults.filter(|why| why.ends_the_sign_in());
        let faults: Vec<_> = faults.map(RequestFault::code).collect();
        // The oldest first: an app can go on asking for what is over.
        let row = sqlx::query(
            "SELECT l.at, l.kind, l.actor_id, l.reference, l.details
            FROM (SELECT at, entry_id FROM audit_log_about
                WHERE organization_id = $1 AND about = $2
                ORDER BY at, entry_id LIMIT $4) o
            CROSS JOIN LATERAL (SELECT * FROM audit_log WHERE id = o.entry_id OFFSET 0) l
            WHERE l.organization_id = $1 AND (l.kind IN ('refresh_replayed', 'app_signed_out')
                OR l.kind = 'app_request_refused' AND l.details ->> 'why' = ANY ($3))
            ORDER BY o.at, o.entry_id LIMIT 1",
        )
        .bind(self.organization())
        .bind(sign_in)
        .bind(faults)
        .bind(i64::from(LOOKED_AT))
        .fetch_optional(self.connection())
        .await?;
        let of_it = row.as_ref().map(Read::of).transpose()?.flatten();
        let by = |entry: Read| EndedBy::of(&entry.event).map(|by| (entry.at, by));
        if let Some(ended) = of_it.and_then(by) {
            return Ok(Some(ended));
        }
        let Some(opened_at) = opened_at else {
            return Ok(None);
        };
        let rows = sqlx::query(
            "SELECT l.at, l.kind, l.actor_id, l.reference, l.details
            FROM unnest(ARRAY['app_changed', 'membership_ended', 'access_taken']) k (kind)
            CROSS JOIN LATERAL (
                SELECT * FROM audit_log
                WHERE organization_id = $1 AND kind = k.kind AND at > $2 AND at < $3
                    AND at <= coalesce((SELECT ended_at FROM app_sessions
                        WHERE organization_id = $1 AND sid = $7), $3)
                ORDER BY at, id LIMIT $6) l
            WHERE CASE l.kind
                WHEN 'app_changed' THEN l.details #>> '{app,id}' = $4
                WHEN 'membership_ended' THEN l.details #>> '{member,id}' = $5
                ELSE l.details #>> '{app,id}' = $4 AND l.details #>> '{from,person,id}' = $5
            END",
        )
        .bind(self.organization())
        .bind(opened_at)
        .bind(came.at)
        .bind(app_of(&came.event).map(|app| app.id.to_string()))
        .bind(came.who.map(|who| who.to_string()))
        .bind(i64::from(LOOKED_AT))
        .bind(sign_in)
        .fetch_all(self.connection())
        .await?;
        let read = rows.iter().map(Read::of).collect::<Result<Vec<_>>>()?;
        let ended = read.into_iter().flatten().filter_map(by);
        // After one that ends every sign-in there was nothing left to end.
        Ok(ended.min_by_key(|(at, by)| (*by == EndedBy::AccessTaken, *at)))
    }

    /// When a sign-in to an app began, and what the person had proven.
    async fn opened(&mut self, sign_in: Uuid) -> Result<Option<(OffsetDateTime, Vec<Proven>)>> {
        // What names an id is found first, as in the list of entries. A sign-in begins with its code, so
        // when that is not among the first entries about it, it is too old to be there.
        let row = sqlx::query(
            "SELECT l.at, l.kind, l.actor_id, l.reference, l.details
            FROM (SELECT * FROM audit_log_about WHERE organization_id = $1 AND about = $2
                ORDER BY at, entry_id LIMIT 10) o
            CROSS JOIN LATERAL (SELECT * FROM audit_log WHERE id = o.entry_id OFFSET 0) l
            WHERE l.organization_id = $1 AND l.kind = 'app_opened'
            ORDER BY o.at, o.entry_id LIMIT 1",
        )
        .bind(self.organization())
        .bind(sign_in)
        .fetch_optional(self.connection())
        .await?;
        let entry = row.as_ref().map(Read::of).transpose()?.flatten();
        Ok(entry.and_then(|entry| match entry.event {
            Event::AppOpened { with, .. } => Some((entry.at, with)),
            _ => None,
        }))
    }

    /// None for a sign-in that is gone, too.
    async fn asked_userinfo(&mut self, sign_in: Uuid) -> Result<Option<bool>> {
        let asked: Option<Option<bool>> = sqlx::query_scalar(
            "SELECT asked_userinfo FROM app_sessions WHERE organization_id = $1 AND sid = $2",
        )
        .bind(self.organization())
        .bind(sign_in)
        .fetch_optional(self.connection())
        .await?;
        Ok(asked.flatten())
    }

    /// Whether the app came for each of these sign-ins, which began then.
    async fn fetched(
        &mut self,
        sign_ins: &[(Uuid, OffsetDateTime)],
        now: OffsetDateTime,
    ) -> Result<HashMap<Uuid, Fetched>> {
        let sql = format!(
            "SELECT s.sid, {WAS_FETCHED}, coalesce(c.used_at IS NULL AND c.expires_at > $3, false),
                c.hash IS NULL
            FROM app_sessions s LEFT JOIN auth_codes c ON c.app_session_id = s.id
            WHERE s.organization_id = $1 AND s.sid = ANY ($2)"
        );
        let sids: Vec<_> = sign_ins.iter().map(|(sid, _)| *sid).collect();
        let rows: Vec<(Uuid, bool, bool, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(sids)
            .bind(now)
            .fetch_all(self.connection())
            .await?;
        let there: HashMap<_, _> = rows
            .into_iter()
            .map(|(sid, fetched, not_yet, has_no_code)| {
                let fetched = match (fetched, not_yet, has_no_code) {
                    (true, _, _) => Fetched::Yes,
                    (_, true, _) => Fetched::NotYet,
                    (_, _, true) => Fetched::NotKnown,
                    _ => Fetched::Never,
                };
                (sid, fetched)
            })
            .collect();
        let of = |(sid, opened_at): &(Uuid, OffsetDateTime)| {
            let fetched = match there.get(sid) {
                Some(fetched) => *fetched,
                None if now - *opened_at < GONE_UNFETCHED => Fetched::Never,
                None => Fetched::NotKnown,
            };
            (*sid, fetched)
        };
        Ok(sign_ins.iter().map(of).collect())
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{CameAs, Cause, Connections, Management, Place, SignedInBy};

    use super::*;
    use crate::testing::Fixture;

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn wiki(app: AppId) -> Mention<AppId> {
        Mention {
            id: app,
            name: "wiki".to_owned(),
            title: "Wiki".to_owned(),
        }
    }

    fn wrong(app: Option<AppId>, sign_in: Option<Uuid>) -> Event {
        Event::AppRequestRefused {
            app: app.map(wiki),
            why: RequestFault::RedirectAddress,
            sign_in,
            sent: Some("https://other.example.com".to_owned()),
            allowed: Vec::new(),
            asked_at: Some(AskedAt::SignIn),
            told_app: None,
            saml: None,
        }
    }

    fn cause(found: &SignInFound) -> Option<&'static str> {
        let attempt = found.attempt.as_ref()?;
        Some(Cause::of(&attempt.event, attempt.fetched)?.code())
    }

    /// It can cost more than most of what is asked, and is in the way of nobody else.
    #[tokio::test]
    async fn an_explanation_waits_with_what_its_organization_reads() {
        let fixture = Fixture::create().await;
        let store = fixture.store.with_connections(20);
        // Whoever is to be answered waits as long as a busy machine takes.
        let hurried = store.with_patience(std::time::Duration::from_millis(400));
        let [a, b] = [&fixture.a, &fixture.b].map(|side| Acting::operator(side.organization));
        let (_, _first) = store.reader(&a).await.unwrap();
        let (_, second) = store.reader(&a).await.unwrap();
        let app = Ref::Id(fixture.a.app);
        let by_reference =
            async |store: &Store, by| store.sign_in_by_reference(by, "NEVER", now()).await;
        let person = fixture.a.member.membership;
        let of = async |store: &Store| store.sign_in_of(&a, person, &app, now()).await;
        assert_eq!(by_reference(&hurried, &a).await, Err(Error::Busy));
        assert_eq!(of(&hurried).await.err(), Some(Error::Busy));
        assert_eq!(by_reference(&store, &b).await, Ok(None));
        second.done();
        assert_eq!(by_reference(&store, &a).await, Ok(None));
        assert!(of(&store).await.is_ok());
    }

    /// Whoever has a reference learns from it only what is their own organization's.
    #[tokio::test]
    async fn a_reference_is_found_only_where_it_belongs() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let (in_a, in_b) = (
            Acting::operator(a.organization),
            Acting::operator(b.organization),
        );
        let note = async |owner, came_as, event: &Event, reference| {
            let noted = store.app_request_refused(owner, came_as, event, reference, None);
            noted.await.unwrap();
        };
        let owner = Some(a.organization);
        note(owner, None, &wrong(Some(a.app), None), "OURS").await;
        note(None, None, &wrong(None, None), "NOBODYS").await;
        // Someone who belongs to both opens A's app through B.
        let shared = Some(CameAs {
            person: fixture.shared,
            through: b.organization,
        });
        let sign_in = Some(Uuid::now_v7());
        note(owner, shared, &wrong(Some(a.app), sign_in), "BOTH").await;

        let ask = async |by, reference| {
            let found = store.sign_in_by_reference(by, reference, now()).await;
            found.unwrap()
        };
        let ours = ask(&in_a, "OURS").await.unwrap();
        assert_eq!(cause(&ours), Some("redirect_address"));
        assert!(matches!(ours.app.unwrap().state, AppState::Own(_)));
        assert_eq!((ours.person, ours.opens), (None, None));
        for (by, reference) in [
            (&in_b, "OURS"),
            (&in_a, "NOBODYS"),
            (&in_b, "NOBODYS"),
            (&in_a, "NEVER"),
            (&in_a, ""),
            (&in_a, "%"),
        ] {
            assert_eq!(ask(by, reference).await, None, "{reference}");
        }
        // The owner reads what its app sent, and not who that was, whom it knows as well.
        let owners = ask(&in_a, "BOTH").await.unwrap();
        assert_eq!(owners.person, None);
        let sent = |found: &SignInFound| match &found.attempt.as_ref().unwrap().event {
            Event::AppRequestRefused { sent, .. } => sent.clone(),
            _ => panic!("another event"),
        };
        assert!(sent(&owners).is_some());
        let theirs = ask(&in_b, "BOTH").await.unwrap();
        assert_eq!(theirs.person.as_ref().unwrap().id, b.shared.membership);
        assert_eq!(sent(&theirs), None);
        // It is not open to B, so B is told nothing about it as it is now.
        assert_eq!(theirs.app.unwrap().state, AppState::Gone);
        assert_eq!(theirs.opens, None);
    }

    /// What somebody does elsewhere is not in what is found of them here.
    #[tokio::test]
    async fn a_person_and_an_app_lead_to_what_was_done_here() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let by = Acting::operator(a.organization);
        let of = async |person, app| {
            let app = Ref::Id(app);
            store.sign_in_of(&by, person, &app, now()).await
        };
        let missing = |thing| Err(Error::Management(Failure::NotFound(thing)));
        assert_eq!(of(b.member.membership, a.app).await, missing(Thing::Person));
        assert_eq!(of(a.member.membership, b.app).await, missing(Thing::App));

        let me = a.member.membership;
        let before = of(me, a.app).await.unwrap();
        assert!(before.opens.unwrap().is_ok());
        assert_eq!(before.of_nobody, None);
        let owner = Some(a.organization);
        let came_as = Some(CameAs {
            person: a.member.person,
            through: a.organization,
        });
        let event = wrong(Some(a.app), Some(Uuid::now_v7()));
        for (came_as, reference) in [(came_as, "MINE"), (None, "FIRST"), (None, "LAST")] {
            let event = match came_as {
                Some(_) => &event,
                None => &wrong(Some(a.app), None),
            };
            let noted = store.app_request_refused(owner, came_as, event, reference, None);
            noted.await.unwrap();
        }
        let after = of(me, a.app).await.unwrap();
        let reference = |one: Option<Attempted>| one.and_then(|one| one.reference);
        assert_eq!(reference(after.attempt).as_deref(), Some("MINE"));
        assert_eq!(reference(after.of_nobody).as_deref(), Some("LAST"));
        // Of two in the same moment it is theirs that tells of them.
        let at_once = "SET session_replication_role = replica;
            UPDATE audit_log SET at = now() WHERE reference IN ('MINE', 'LAST');
            UPDATE audit_log_about r SET at = l.at FROM audit_log l
            WHERE l.id = r.entry_id AND l.reference IN ('MINE', 'LAST')";
        fixture.database.run(at_once).await;
        let found = of(me, a.app).await.unwrap();
        assert_eq!(reference(found.attempt).as_deref(), Some("MINE"));
        assert_eq!(found.of_nobody, None);
        // A colleague's is not theirs, and neither is another app's.
        let colleague = of(a.admin.membership, a.app).await.unwrap();
        assert_ne!(reference(colleague.attempt).as_deref(), Some("MINE"));

        let end = format!("UPDATE memberships SET ended_at = now() WHERE id = '{me}'");
        fixture.database.run(end).await;
        let ended = of(me, a.app).await.unwrap();
        assert_eq!(ended.opens, Some(Err(Reason::Ended)));
    }

    /// Neither what a person does elsewhere nor what is wrong with an app hides the last that is known.
    #[tokio::test]
    async fn a_thousand_other_entries_hide_nothing() {
        let fixture = Fixture::create().await;
        let (a, store) = (&fixture.a, &fixture.store);
        let (by, owner) = (Acting::operator(a.organization), Some(a.organization));
        let me = a.member.membership;
        let came_as = Some(CameAs {
            person: a.member.person,
            through: a.organization,
        });
        for (came_as, event, reference) in [
            (came_as, wrong(Some(a.app), Some(Uuid::now_v7())), "MINE"),
            (None, wrong(Some(a.app), None), "NOBODYS"),
        ] {
            let noted = store.app_request_refused(owner, came_as, &event, reference, None);
            noted.await.unwrap();
        }
        // Of a person with another app, and then of nobody with this one.
        let others = async |app: AppId, actor: &str| {
            let sql = format!(
                "INSERT INTO audit_log (id, organization_id, actor, actor_id, kind, details, at)
                SELECT gen_random_uuid(), '{}', 'person', {actor}, 'app_request_refused',
                    jsonb_build_object('app', jsonb_build_object('id', '{app}', 'name', 'crm',
                        'title', 'Crm'), 'why', 'scope', 'sign_in', NULL, 'sent', NULL, 'allowed',
                        '[]'::jsonb), now() + n * interval '1 millisecond'
                FROM generate_series(1, {LOOKED_AT}) n",
                a.organization
            );
            fixture.database.run(sql).await;
        };
        let reference = |one: &Option<Attempted>| one.as_ref()?.reference.clone();
        let found = async || {
            let found = store.sign_in_of(&by, me, &Ref::Id(a.app), now()).await;
            found.unwrap()
        };
        others(AppId::new(), &format!("'{me}'")).await;
        let mine = found().await;
        assert_eq!(reference(&mine.attempt).as_deref(), Some("MINE"));
        assert_eq!(reference(&mine.of_nobody).as_deref(), Some("NOBODYS"));
        others(a.app, "NULL").await;
        assert_eq!(reference(&found().await.attempt).as_deref(), None);
        let theirs = "DELETE FROM audit_log WHERE actor_id IS NOT NULL AND reference IS NULL";
        let theirs = format!("SET session_replication_role = replica; {theirs}");
        fixture.database.run(theirs).await;
        let mine = found().await;
        assert_eq!(reference(&mine.attempt).as_deref(), Some("MINE"));
        assert!(mine.of_nobody.is_some());
    }

    /// Only what is about this sign-in, this person and this app counts, only from the time that it lasted,
    /// and only from this organization's log.
    #[tokio::test]
    async fn what_ended_a_sign_in_is_read_from_the_log() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let (me, other) = (a.member.membership, a.admin.membership);
        let app = |id: AppId| format!(r#"{{"id": "{id}", "name": "wiki", "title": "Wiki"}}"#);
        let (wiki, crm) = (app(a.app), app(AppId::new()));
        let write = async |side: &crate::testing::Side, kind: &str, details: &str, ago: u32| {
            let sql = format!(
                "INSERT INTO audit_log (id, organization_id, actor, actor_id, kind, details, at,
                    reference)
                VALUES (gen_random_uuid(), '{}', 'person', '{}', '{kind}', '{details}',
                    now() - interval '{ago} minutes',
                    CASE WHEN '{kind}' = 'app_request_refused' THEN 'R{ago}' END)",
                side.organization, side.member.membership,
            );
            fixture.database.run(sql).await;
        };
        let member = |id: MembershipId| format!(r#"{{"id": "{id}", "name": "Robin"}}"#);
        let ended = |id| format!(r#"{{"member": {}, "roles": []}}"#, member(id));
        let taken = |app: &str, from: &str| format!(r#"{{"app": {app}, "from": {from}}}"#);
        let person = |id| format!(r#"{{"person": {}}}"#, member(id));
        let set = |field: &str, to: bool| {
            let change = format!(r#"{{"field": "{field}", "from": "{}", "to": "{to}"}}"#, !to);
            format!(r#"{{"app": {wiki}, "changes": [{change}]}}"#)
        };
        let replayed = |sid: Uuid| format!(r#"{{"app": {wiki}, "sign_in": "{sid}"}}"#);
        let fault = |sid: Uuid, why: &str| {
            format!(
                r#"{{"app": {wiki}, "why": "{why}", "sign_in": "{sid}", "sent": null, "allowed": []}}"#
            )
        };
        let (group, elsewhere) = (format!(r#"{{"group": {crm}}}"#), Uuid::now_v7());
        // How many minutes ago each was. The sign-in began 50 minutes ago and was over 10 minutes ago.
        for (entries, expected) in [
            (vec![], None),
            (
                vec![("membership_ended", ended(me), 20)],
                Some(EndedBy::MembershipEnded),
            ),
            (vec![("membership_ended", ended(other), 20)], None),
            (vec![("membership_ended", ended(me), 60)], None),
            (vec![("membership_ended", ended(me), 5)], None),
            (
                vec![("access_taken", taken(&wiki, &person(me)), 20)],
                Some(EndedBy::AccessTaken),
            ),
            (vec![("access_taken", taken(&crm, &person(me)), 20)], None),
            (
                vec![("access_taken", taken(&wiki, &person(other)), 20)],
                None,
            ),
            (vec![("access_taken", taken(&wiki, &group), 20)], None),
            (
                vec![("app_changed", set("enabled", false), 20)],
                Some(EndedBy::AppOff),
            ),
            // Access that was taken may not have been all that let them in.
            (
                vec![
                    ("access_taken", taken(&wiki, &person(me)), 30),
                    ("app_changed", set("enabled", false), 20),
                    ("membership_ended", ended(me), 15),
                ],
                Some(EndedBy::AppOff),
            ),
            (vec![("app_changed", set("enabled", true), 20)], None),
            (vec![("app_changed", set("public", false), 20)], None),
            (vec![("refresh_replayed", replayed(elsewhere), 20)], None),
            (
                vec![("app_signed_out", format!(r#"{{"app": {wiki}}}"#), 20)],
                None,
            ),
        ] {
            let sid = Uuid::now_v7();
            let opened = format!(r#"{{"app": {wiki}, "scopes": [], "sign_in": "{sid}"}}"#);
            write(a, "app_opened", &opened, 50).await;
            for (kind, details, ago) in &entries {
                write(a, kind, details, *ago).await;
            }
            // Another organization has all of it in its log.
            write(b, "refresh_replayed", &replayed(sid), 20).await;
            write(a, "app_request_refused", &fault(sid, "refresh_over"), 10).await;
            let by = Acting::operator(a.organization);
            let found = async || {
                let found = store.sign_in_by_reference(&by, "R10", now()).await;
                let ended = found.unwrap().unwrap().attempt.unwrap().ended;
                ended.map(|(_, by)| by)
            };
            assert_eq!(found().await, expected, "{entries:?}");
            // What names the sign-in is sure, however often the app came since.
            write(a, "app_request_refused", &fault(sid, "refresh_scope"), 40).await;
            write(a, "app_request_refused", &fault(sid, "verifier_wrong"), 30).await;
            let since = format!(
                "INSERT INTO audit_log (id, organization_id, actor, kind, details, at)
                SELECT gen_random_uuid(), '{}', 'person', 'app_request_refused', '{}',
                    now() - interval '9 minutes' FROM generate_series(1, {LOOKED_AT})",
                a.organization,
                fault(sid, "refresh_over")
            );
            fixture.database.run(since).await;
            let sure = EndedBy::Code(RequestFault::VerifierWrong);
            assert_eq!(found().await, Some(sure), "{entries:?}");
            let clear = "SET session_replication_role = replica; DELETE FROM audit_log";
            fixture.database.run(clear.to_owned()).await;
        }
    }

    /// An app can go on asking for ever for what is over. What was wrong with its code comes before that.
    #[tokio::test]
    async fn of_what_is_about_a_sign_in_the_oldest_is_looked_at() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let write = async |sid: Uuid, why: &str, in_a: bool, after: u32, times: u32| {
            let organization = if in_a { a } else { b }.organization;
            let sql = format!(
                "INSERT INTO audit_log (id, organization_id, actor, kind, details, at)
                SELECT gen_random_uuid(), '{organization}', 'person', 'app_request_refused',
                    jsonb_build_object('why', '{why}', 'sign_in', '{sid}'),
                    now() + {after} * interval '1 minute' FROM generate_series(1, {times})"
            );
            fixture.database.run(sql).await;
        };
        let [good, wrong, elsewhere, too_late] = [(); 4].map(|()| Uuid::now_v7());
        write(good, "refresh_over", true, 1, 5).await;
        write(wrong, "verifier_wrong", true, 1, 1).await;
        write(wrong, "refresh_over", true, 2, LOOKED_AT).await;
        write(elsewhere, "verifier_wrong", false, 1, 1).await;
        write(too_late, "refresh_over", true, 1, LOOKED_AT).await;
        write(too_late, "verifier_wrong", true, 2, 1).await;
        let start = OffsetDateTime::from_unix_timestamp(1_900_000_000).unwrap();
        let first = async |sids: &[Uuid]| {
            let sids = sids.iter().zip(1..);
            let among: Vec<_> = sids
                .map(|(sid, n)| CameFor {
                    sid: *sid,
                    at: start - Duration::hours(n),
                })
                .collect();
            let found = fixture.store.in_organization(a.organization, |mut tx| {
                let among = among.clone();
                async move {
                    let first = tx.first_without_fault(among).await?;
                    Ok((tx, first))
                }
            });
            found.await.unwrap().map(|at| (start - at).whole_hours())
        };
        assert_eq!(first(&[]).await, None);
        assert_eq!(first(&[wrong]).await, None);
        assert_eq!(first(&[good, wrong]).await, Some(1));
        assert_eq!(first(&[wrong, good, elsewhere]).await, Some(2));
        assert_eq!(first(&[wrong, elsewhere]).await, Some(2));
        assert_eq!(first(&[wrong, wrong, too_late]).await, Some(3));
    }

    /// The one that an app belongs to knows that it works, whoever it was that got in, and of the others'
    /// people not when. Another one, to which it is open, is told nothing of it.
    #[tokio::test]
    async fn when_an_app_last_worked_is_its_owners_to_know() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let (app, own, other) = (a.app, a.organization, b.organization);
        fixture
            .database
            .run(format!(
                "SET session_replication_role = replica;
                INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{own}', '{app}', '{other}');
                UPDATE app_organizations SET created_at = '2026-01-01' WHERE app_id = '{app}';
                UPDATE oidc_connections SET set_at = '2026-01-01' WHERE app_id = '{app}';
                UPDATE front_checks SET set_at = '2026-01-01' WHERE app_id = '{app}';
                UPDATE apps SET set_at = '2026-01-01' WHERE id = '{app}';
                DELETE FROM auth_codes WHERE app_id = '{app}';
                UPDATE app_sessions SET ended_at = now() WHERE app_id = '{app}'"
            ))
            .await;
        // In whole seconds, as they are written here.
        let start = OffsetDateTime::from_unix_timestamp(now().unix_timestamp()).unwrap();
        let ago = |hours| start - Duration::hours(hours);
        let came = async |through: OrganizationId, at: OffsetDateTime| {
            let sql = format!(
                "SET session_replication_role = replica;
                INSERT INTO app_sessions SELECT (jsonb_populate_record(s, jsonb_build_object(
                    'id', gen_random_uuid(), 'sid', gen_random_uuid(), 'ended_at', NULL,
                    'organization_id', '{through}', 'created_at', to_timestamp({})))).*
                FROM app_sessions s WHERE app_id = '{app}' LIMIT 1",
                at.unix_timestamp()
            );
            fixture.database.run(sql).await;
        };
        let works = async |side: &crate::testing::Side| {
            let by = Acting::operator(side.organization);
            let (person, app) = (side.member.membership, Ref::Id(app));
            let found = store.sign_in_of(&by, person, &app, now()).await.unwrap();
            let is_own = matches!(found.app.unwrap().state, AppState::Own(_));
            assert_eq!(is_own, side.organization == own);
            found.works
        };
        assert_eq!(works(a).await, None);
        came(other, ago(90)).await;
        assert_eq!(works(a).await, Some(Works::ForOthers));
        // One of their own has a time, and it stays when somebody else comes later.
        came(own, ago(80)).await;
        assert_eq!(works(a).await, Some(Works::At(ago(80))));
        came(other, ago(30)).await;
        assert_eq!(works(a).await, Some(Works::At(ago(80))));
        came(own, ago(70)).await;
        assert_eq!(works(a).await, Some(Works::At(ago(70))));
        assert_eq!(works(b).await, None);

        // Whether it was set in another way since is looked at by the time itself.
        let set = async |at: OffsetDateTime| {
            let sql = format!(
                "SET session_replication_role = replica;
                UPDATE apps SET set_at = to_timestamp({}) WHERE id = '{app}'",
                at.unix_timestamp()
            );
            fixture.database.run(sql).await;
        };
        set(ago(75)).await;
        assert_eq!(works(a).await, Some(Works::At(ago(70))));
        // In the same moment it is not known which was first, so it does not count.
        set(ago(70)).await;
        assert_eq!(works(a).await, Some(Works::ForOthers));
        set(ago(30)).await;
        assert_eq!(works(a).await, None);
    }

    /// Only what signing in rests on, whoever changes it, and however much else is changed after that.
    #[tokio::test]
    async fn an_app_is_set_anew_by_what_signing_in_rests_on() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let (app, own) = (a.app, a.organization);
        let set_at = async || {
            let known = store.in_organization(own, |tx| async move {
                let (tx, known) = tx.known_of(&[app]).await?;
                Ok((tx, known[&app].set_at))
            });
            known.await.unwrap()
        };
        for (table, change, counts) in [
            (
                "apps",
                "title = 'Handbook', launch_address = 'https://a.example.com/'",
                false,
            ),
            ("apps", "version = version + 1, name = 'handbook'", false),
            ("apps", "disabled_at = now()", true),
            ("apps", "disabled_at = NULL", true),
            (
                "oidc_connections",
                "logout_addresses = '{https://a.example.com/bye}'",
                false,
            ),
            (
                "oidc_connections",
                "groups_in_id_token = NOT groups_in_id_token",
                false,
            ),
            (
                "oidc_connections",
                "profile_in_id_token = NOT profile_in_id_token",
                false,
            ),
            (
                "oidc_connections",
                "redirect_addresses = '{https://a.example.com/new}'",
                true,
            ),
            (
                "oidc_connections",
                "redirect_addresses = '{https://a.example.com/new}'",
                false,
            ),
            (
                "oidc_connections",
                "client_secret_hash = pg_catalog.sha256('another')",
                true,
            ),
            (
                "oidc_connections",
                "pkce_required = NOT pkce_required",
                true,
            ),
            ("front_checks", "host = 'other.example.com'", true),
            (
                "front_checks",
                "proxy_key_hash = pg_catalog.sha256('another')",
                true,
            ),
            ("front_checks", "proxy_networks = '{192.0.2.0/24}'", true),
            (
                "front_checks",
                "refuse_sent_headers = NOT refuse_sent_headers",
                true,
            ),
            ("front_checks", "host_since = now()", false),
        ] {
            let before = set_at().await;
            let which = if table == "apps" { "id" } else { "app_id" };
            let sql = format!("UPDATE {table} SET {change} WHERE {which} = '{app}'");
            fixture.database.run(sql).await;
            assert_eq!(set_at().await > before, counts, "{table}: {change}");
        }
        let before = set_at().await;
        let opened = format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id, created_at)
            VALUES ('{own}', '{app}', '{}', clock_timestamp())",
            b.organization
        );
        fixture.database.run(opened).await;
        let opened = set_at().await;
        assert!(opened > before);
        let of_another = format!(
            "INSERT INTO audit_log (id, organization_id, actor, kind, details)
            SELECT gen_random_uuid(), '{own}', 'person', 'app_changed', jsonb_build_object('app',
                jsonb_build_object('id', gen_random_uuid(), 'name', 'x', 'title', 'X'))
            FROM generate_series(1, {LOOKED_AT})"
        );
        fixture.database.run(of_another).await;
        assert_eq!(set_at().await, opened);
        // Without its front check too, also when it is whoever runs the installation who ends that.
        let host = format!("SELECT host FROM front_checks WHERE app_id = '{app}'");
        let host = fixture.database.value(host).await;
        store
            .free_host(&Acting::operator(own), &host, None)
            .await
            .unwrap();
        assert!(set_at().await > opened);
    }

    /// The latest that counts says it, and what a stranger can send does not count.
    #[test]
    fn the_latest_that_counts_says_how_an_app_stands() {
        let start = OffsetDateTime::from_unix_timestamp(1_900_000_000).unwrap();
        // Minutes ago. Each sign-in is named by the minute at which it began.
        let at = |n: u32| start - Duration::minutes(i64::from(n));
        let named = |n: u32| Uuid::from_u128(u128::from(n));
        let entry = |n, sign_in: Option<u32>, kind: &str, why: Option<RequestFault>| Tried {
            app: Uuid::nil(),
            at: at(n),
            reference: (kind != "app_opened").then(|| format!("R{n}")),
            sign_in: sign_in.map(named),
            kind: kind.to_owned(),
            why: why.map(|why| why.code().to_owned()),
        };
        let let_in = |n| entry(n, Some(n), "app_opened", None);
        let of_nobody = |n| entry(n, None, "app_request_refused", Some(RequestFault::Scope));
        let not_given = |n| entry(n, None, "app_refused", None);
        let fault = |n, began, why| entry(n, Some(began), "app_request_refused", Some(why));
        let twice = |n, began| fault(n, began, RequestFault::CodeUsed);
        let never = |n| (named(n), Fetched::Never);
        let known = Known {
            set_at: at(1000),
            was_changed: true,
            seen_since: at(2000),
            ever_worked: true,
            went_wrong_at: None,
            own: None,
            others: None,
        };
        let new = Known {
            ever_worked: false,
            was_changed: false,
            ..known
        };
        let changed = AppStanding::NotKnown(Some(NotKnown::Changed { at: at(1000) }));
        let long_ago = AppStanding::NotKnown(Some(NotKnown::LongAgo));
        let unfinished = |times, n| {
            AppStanding::NotKnown(Some(NotKnown::Unfinished {
                times,
                since: at(n),
            }))
        };
        let worked = |n| Known {
            own: Some(at(n)),
            ..known
        };
        let failed = |one: Known, n| Known {
            went_wrong_at: Some(at(n)),
            ..one
        };
        let for_others = Known {
            others: Some(at(50)),
            ..known
        };
        let (works, others) = (|n| AppStanding::Works(Works::At(at(n))), Works::ForOthers);
        let stopped = |n| AppStanding::Stopped { since: at(n) };
        for (one, since) in [
            (new, None),
            (known, Some(at(1000))),
            (for_others, Some(at(1000))),
            (worked(5), Some(at(5))),
            (worked(2000), Some(at(1000))),
        ] {
            assert_eq!(one.others_since(), since, "{one:?}");
        }
        let row = || vec![let_in(1), let_in(2), let_in(3)];
        let lost = [never(1), never(2), never(3)];
        for (what, one, tries, fetched, standing, reference) in [
            (
                "nobody came",
                new,
                vec![],
                vec![],
                AppStanding::NeverTried,
                None,
            ),
            (
                "anything counts at first",
                new,
                vec![of_nobody(1), not_given(2)],
                vec![],
                stopped(2),
                Some(1),
            ),
            (
                "one that never came back",
                new,
                vec![let_in(1)],
                vec![never(1)],
                stopped(1),
                None,
            ),
            (
                "somebody is on the way",
                new,
                vec![let_in(1)],
                vec![(named(1), Fetched::NotYet)],
                AppStanding::NotKnown(None),
                None,
            ),
            (
                "before it was set so",
                Known {
                    was_changed: true,
                    ..new
                },
                vec![of_nobody(1000)],
                vec![],
                changed,
                None,
            ),
            (
                "somebody in the moment it was set so",
                known,
                vec![let_in(1000)],
                vec![],
                changed,
                None,
            ),
            (
                "never changed",
                Known {
                    was_changed: false,
                    ..known
                },
                vec![],
                vec![],
                long_ago,
                None,
            ),
            (
                "the log goes back to it",
                Known {
                    seen_since: at(1000),
                    ..known
                },
                vec![],
                vec![],
                changed,
                None,
            ),
            (
                "and not so far",
                Known {
                    seen_since: at(999),
                    ..known
                },
                vec![],
                vec![],
                long_ago,
                None,
            ),
            (
                "a closed tab since",
                known,
                vec![let_in(1)],
                vec![never(1)],
                changed,
                None,
            ),
            (
                "however many strangers",
                known,
                (1..=LAST_TRIES).map(of_nobody).collect(),
                vec![],
                changed,
                Some(1),
            ),
            (
                "as many that count as are looked at",
                known,
                (1..=LAST_TRIES).map(|n| twice(n, 50)).collect(),
                vec![],
                long_ago,
                Some(1),
            ),
            (
                "one less",
                known,
                (1..LAST_TRIES).map(|n| twice(n, 50)).collect(),
                vec![],
                changed,
                Some(1),
            ),
            ("nothing since", known, vec![], vec![], changed, None),
            (
                "a stranger",
                known,
                vec![of_nobody(1), let_in(2)],
                vec![],
                long_ago,
                Some(1),
            ),
            (
                "before somebody was let in",
                known,
                vec![let_in(1), of_nobody(2)],
                vec![],
                long_ago,
                None,
            ),
            (
                "no access",
                known,
                vec![not_given(1)],
                vec![],
                changed,
                None,
            ),
            (
                "it works",
                worked(5),
                vec![let_in(5), of_nobody(6)],
                vec![],
                works(5),
                None,
            ),
            (
                "a stranger after that",
                worked(5),
                vec![of_nobody(1), let_in(5)],
                vec![],
                works(5),
                Some(1),
            ),
            (
                "a stranger in the same moment",
                worked(5),
                vec![of_nobody(5), let_in(5)],
                vec![],
                works(5),
                None,
            ),
            (
                "only for others",
                for_others,
                vec![of_nobody(60)],
                vec![],
                AppStanding::Works(others),
                Some(60),
            ),
            (
                "a wrong secret",
                failed(worked(9), 4),
                vec![
                    of_nobody(1),
                    fault(2, 3, RequestFault::AppNotProven),
                    fault(4, 4, RequestFault::AppNotProven),
                ],
                vec![],
                stopped(4),
                Some(2),
            ),
            (
                "a success after it",
                failed(worked(3), 4),
                vec![fault(4, 4, RequestFault::VerifierWrong)],
                vec![],
                works(3),
                None,
            ),
            (
                "a failure from before it was set so",
                failed(known, 1000),
                vec![],
                vec![],
                changed,
                None,
            ),
            (
                "one after it was",
                failed(known, 999),
                vec![],
                vec![],
                stopped(999),
                None,
            ),
            (
                "in the same moment",
                failed(worked(4), 4),
                vec![],
                vec![],
                works(4),
                None,
            ),
            (
                "three, with the one that worked",
                worked(3),
                row(),
                lost.to_vec(),
                works(3),
                None,
            ),
            (
                "two closed tabs",
                worked(9),
                row()[..2].to_vec(),
                lost.to_vec(),
                works(9),
                None,
            ),
            (
                "three",
                worked(9),
                row(),
                lost.to_vec(),
                unfinished(3, 3),
                None,
            ),
            (
                "three from before it worked",
                worked(1),
                row(),
                lost.to_vec(),
                works(1),
                None,
            ),
            (
                "somebody between them",
                worked(9),
                [row(), vec![let_in(4)]].concat(),
                vec![never(1), never(2), never(4)],
                works(9),
                None,
            ),
            (
                "one loaded three times",
                worked(9),
                vec![twice(1, 5), twice(2, 5), twice(3, 5), let_in(5)],
                vec![(named(5), Fetched::Yes)],
                works(9),
                Some(1),
            ),
            (
                "three loaded twice",
                worked(9),
                [(1, 2), (3, 4), (5, 6)]
                    .into_iter()
                    .flat_map(|(again, began)| [twice(again, began), let_in(began)])
                    .collect(),
                [2, 4, 6].map(|n| (named(n), Fetched::Yes)).to_vec(),
                unfinished(3, 6),
                Some(1),
            ),
            (
                "the person signed out",
                worked(9),
                vec![
                    fault(1, 4, RequestFault::CodeOver),
                    fault(2, 5, RequestFault::CodeOver),
                    fault(3, 6, RequestFault::CodeOver),
                ],
                vec![],
                works(9),
                Some(1),
            ),
        ] {
            let fetched: HashMap<_, _> = fetched.into_iter().collect();
            let expected = AppSignIns {
                standing,
                ever_worked: one.ever_worked || one.worked_at().is_some(),
                reference: reference.map(|n: u32| format!("R{n}")),
            };
            assert_eq!(one.sign_ins(&tries, &fetched), expected, "{what}");
        }
        // Whoever has a page can have a sign-in begin and never end. No command is printed for that.
        assert_eq!(worked(9).works(), Some(Works::At(at(9))));
        assert_eq!(failed(worked(9), 4).works(), None);
    }

    /// An app that was set anew has no use for the sign-ins from before that, however many are still open, and
    /// of its log no more is read than is looked at. Whatever Postgres has counted.
    #[tokio::test]
    async fn of_an_app_that_was_set_anew_no_older_sign_in_is_read() {
        // Where nothing was counted, it takes this many entries until Postgres would rather sort them.
        for counts in [None, Some((0, 0, 2)), Some((0, 500, 200)), Some((3, 1, 1))] {
            let mut fixture = Fixture::create().await;
            let own = fixture.a.organization;
            let app = "SELECT app_id FROM app_sessions WHERE organization_id = ";
            let app = fixture.database.value(format!("{app}'{own}' LIMIT 1"));
            let app = app.await;
            let fill = format!(
                r#"SET session_replication_role = replica;
                INSERT INTO app_sessions SELECT (jsonb_populate_record(s, jsonb_build_object(
                        'id', gen_random_uuid(), 'sid', gen_random_uuid(), 'ended_at', NULL,
                        'created_at', now() - interval '2 days' - n * interval '1 minute'))).*
                    FROM app_sessions s, generate_series(1, 5000) n
                    WHERE s.id = (SELECT id FROM app_sessions WHERE app_id = '{app}' LIMIT 1);
                DELETE FROM auth_codes WHERE app_id = '{app}';
                UPDATE app_sessions SET created_at = now() - interval '2 days'
                    WHERE app_id = '{app}' AND created_at > now() - interval '2 days';
                UPDATE apps SET set_at = now() - interval '1 day' WHERE id = '{app}';
                SET session_replication_role = DEFAULT;
                INSERT INTO audit_log (id, organization_id, actor, kind, at, details)
                    SELECT gen_random_uuid(), '{own}', 'system', 'app_changed',
                        now() - n * interval '1 second', '{{"app": "{app}"}}'
                    FROM generate_series(1, 60000) n"#
            );
            fixture.database.run(fill).await;
            if let Some((rows, pages, of_indexes)) = counts {
                fixture.count_as(rows, pages, of_indexes).await;
            }
            let by = Acting::operator(own);
            let app = AppId::from_uuid(app.parse().unwrap());
            let sessions = fixture.all_read_of("app_sessions").await;
            let about = fixture.all_read_of("audit_log_about").await;
            let stands = fixture.store.app_standings(&by, &[app], now()).await;
            assert_eq!(stands.unwrap().len(), 1);
            let sessions = fixture.all_read_of("app_sessions").await - sessions;
            let about = fixture.all_read_of("audit_log_about").await - about;
            let case = format!("counted as {counts:?}: {sessions}, {about}");
            assert!(sessions < 100, "{case}");
            // For what counts, for what does not, and for how far back that is.
            assert!(about < 3 * LOOKED_AT as usize + 100, "{case}");
        }
    }

    /// All of an organization's apps at once, each by itself, and none of another's.
    #[tokio::test]
    async fn how_apps_stand_is_read_for_many_and_told_to_their_owner() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let own = a.organization;
        let ids = [(); 8].map(|()| AppId::new());
        let [
            _never,
            garbage,
            works,
            fails,
            cured,
            forgotten,
            flooded,
            renewing,
        ] = ids;
        let [good, of_fails, of_cured] = [(); 3].map(|()| Uuid::now_v7());
        let came = |app: AppId, sid: Uuid, hours: u32| {
            format!(
                "INSERT INTO app_sessions SELECT (jsonb_populate_record(s, jsonb_build_object(
                    'id', gen_random_uuid(), 'sid', '{sid}', 'app_id', '{app}', 'ended_at', NULL,
                    'created_at', date_trunc('second', now()) - {hours} * interval '1 hour'))).*
                FROM app_sessions s WHERE organization_id = '{own}' LIMIT 1;"
            )
        };
        let wrote = |app: AppId, kind: &str, reference: &str, ago: &str, more: &str| {
            format!(
                r#"INSERT INTO audit_log (id, organization_id, actor, kind, reference, at, details)
                SELECT gen_random_uuid(), '{own}', 'person', '{kind}', nullif('{reference}', ''),
                    now() - {ago},
                    '{{"app": {{"id": "{app}", "name": "x", "title": "X"}}{more}}}'"#
            )
        };
        let why = |why: &str, sign_in: &str| {
            format!(r#", "why": "{why}", "asked_at": "token", "sign_in": {sign_in}"#)
        };
        let mut rows = "SET session_replication_role = replica;".to_owned();
        for (n, app) in ids.iter().enumerate() {
            rows += &format!(
                "INSERT INTO apps (id, organization_id, issuer_id, name, title, created_at, set_at)
                SELECT '{app}', '{own}', issuer_id, 'app-{n}', 'App',
                    now() - interval '90 days', now() - interval '60 days'
                FROM apps LIMIT 1;
                INSERT INTO oidc_connections (organization_id, app_id, client_id,
                    client_secret_hash, redirect_addresses, set_at)
                SELECT '{own}', '{app}', 'app-{n}', client_secret_hash, redirect_addresses,
                    now() - interval '60 days'
                FROM oidc_connections LIMIT 1;"
            );
        }
        let mut log = "SET session_replication_role = DEFAULT;".to_owned();
        log += &wrote(
            garbage,
            "app_request_refused",
            "G1",
            "interval '3 days'",
            &why("scope", "null"),
        );
        log += ";";
        log += &wrote(garbage, "app_refused", "G2", "interval '2 days'", "");
        log += ";";
        // As many as are looked at first, so that the one before them is found in the second look.
        for n in 1..=A_FEW {
            let sid = Uuid::now_v7();
            rows += &came(works, sid, n + 1);
            let faulty = why("code_used", &format!("\"{sid}\""));
            log += &wrote(
                works,
                "app_request_refused",
                "W1",
                "interval '1 day'",
                &faulty,
            );
            log += ";";
        }
        for (app, sid) in [(works, good), (fails, of_fails), (cured, of_cured)] {
            rows += &came(app, sid, 20);
        }
        for app in [forgotten, flooded] {
            let sid = format!(r#", "sign_in": "{}""#, Uuid::now_v7());
            log += &wrote(app, "app_opened", "", "interval '30 days'", &sid);
            log += ";";
        }
        // Strangers can send any number of requests.
        log += &wrote(
            flooded,
            "app_request_refused",
            "S",
            "n * interval '1 minute'",
            &why("scope", "null"),
        );
        log += &format!(" FROM generate_series(1, {LOOKED_AT}) n;");
        // Of these nothing is on the way in, and nothing before them is seen.
        let renews = why("refresh_over", "null").replace("token", "refresh");
        log += &wrote(
            renewing,
            "app_request_refused",
            "N",
            "n * interval '1 minute'",
            &renews,
        );
        log += &format!(" FROM generate_series(1, {LOOKED_AT}) n;");
        fixture.database.run(rows + &log).await;
        for app in [works, fails, cured, forgotten, flooded, renewing] {
            store.app_worked(app, own, now()).await.unwrap();
        }
        let secret = RequestFault::AppNotProven;
        for (app, sid, why, reference) in [
            (fails, of_fails, secret, "F1"),
            (fails, of_fails, secret, "F2"),
            (cured, of_cured, secret, "C1"),
            // A page that was loaded a second time.
            (works, Uuid::now_v7(), RequestFault::CodeUsed, "W2"),
        ] {
            let event = Event::AppRequestRefused {
                app: Some(wiki(app)),
                why,
                sign_in: Some(sid),
                sent: None,
                allowed: Vec::new(),
                asked_at: Some(AskedAt::Token),
                told_app: None,
                saml: None,
            };
            let noted = store.app_request_refused(Some(own), None, &event, reference, None);
            noted.await.unwrap();
        }
        let later = now() + Duration::minutes(1);
        store.app_worked(cured, own, later).await.unwrap();

        let mut apps = ids.to_vec();
        apps.extend([b.app, AppId::new()]);
        let of = async |side: &crate::testing::Side| {
            let by = Acting::operator(side.organization);
            store.app_standings(&by, &apps, now()).await.unwrap()
        };
        let found = of(a).await;
        assert_eq!(found.len(), ids.len());
        let hours = |at: OffsetDateTime| (now() - at).whole_hours();
        let said = |app: &AppId| {
            let one = &found[app];
            let (standing, since) = match one.standing {
                AppStanding::NeverTried => ("never tried", None),
                AppStanding::Works(Works::At(at)) => ("works", Some(hours(at))),
                AppStanding::Works(Works::ForOthers) => ("works for others", None),
                AppStanding::Stopped { since } => ("stopped", Some(hours(since))),
                AppStanding::NotKnown(why) => match why {
                    Some(NotKnown::Changed { at }) => ("changed", Some(hours(at))),
                    Some(NotKnown::LongAgo) => ("long ago", None),
                    _ => panic!("{why:?}"),
                },
            };
            (standing, since, one.ever_worked, one.reference.as_deref())
        };
        assert_eq!(
            ids.each_ref().map(said),
            [
                ("never tried", None, false, None),
                ("stopped", Some(72), false, Some("G2")),
                ("works", Some(20), true, Some("W2")),
                ("stopped", Some(0), true, Some("F2")),
                ("changed", Some(24 * 60), true, None),
                ("long ago", None, true, None),
                ("long ago", None, true, Some("S")),
                ("long ago", None, true, None),
            ]
        );
        let theirs = of(b).await;
        assert_eq!(theirs.keys().collect::<Vec<_>>(), [&b.app]);
        // An explanation says the same of each.
        for (app, sign_ins) in found {
            let by = Acting::operator(own);
            let person = a.member.membership;
            let found = store.sign_in_of(&by, person, &Ref::Id(app), now()).await;
            let works = match sign_ins.standing {
                AppStanding::Works(works) => Some(works),
                _ => None,
            };
            assert_eq!(found.unwrap().works, works);
        }
    }

    /// However much a stranger sends, it takes the place of nothing that counts. What went wrong is cleared
    /// only by what went well after it, and is told anew after a change.
    #[tokio::test]
    async fn what_a_stranger_sends_and_what_was_before_hide_nothing() {
        let fixture = Fixture::create().await;
        let (a, store) = (&fixture.a, &fixture.store);
        let (app, own) = (a.app, a.organization);
        let by = Acting::operator(own);
        let run = async |sql: &str| {
            let sql = sql
                .replace("$app", &app.to_string())
                .replace("$own", &own.to_string());
            fixture.database.run(sql).await;
        };
        let stands = async || {
            let found = store.app_standings(&by, &[app], now()).await;
            found.unwrap().remove(&app).unwrap()
        };
        let strangers = async || {
            run(
                "INSERT INTO audit_log (id, organization_id, actor, kind, reference, details)
                SELECT gen_random_uuid(), '$own', 'person', 'app_request_refused', 'S',
                    '{\"app\": {\"id\": \"$app\", \"name\": \"x\", \"title\": \"X\"},
                        \"why\": \"scope\", \"asked_at\": \"sign_in\", \"sign_in\": null}'
                FROM generate_series(1, 100)",
            )
            .await;
        };
        run("SET session_replication_role = replica;
            DELETE FROM audit_log; DELETE FROM auth_codes; DELETE FROM app_sessions;
            UPDATE apps SET set_at = '2026-01-01', created_at = '2026-01-01';
            UPDATE oidc_connections SET set_at = '2026-01-01';
            UPDATE front_checks SET set_at = '2026-01-01';
            UPDATE app_organizations SET created_at = '2026-01-01'")
        .await;
        store.app_worked(app, own, now()).await.unwrap();
        // The app came for none of these.
        for _ in 0..3 {
            run(
                "INSERT INTO audit_log (id, organization_id, actor, kind, details)
                SELECT gen_random_uuid(), '$own', 'person', 'app_opened', jsonb_build_object(
                    'app', '{\"id\": \"$app\", \"name\": \"x\", \"title\": \"X\"}'::jsonb,
                    'sign_in', gen_random_uuid())",
            )
            .await;
        }
        strangers().await;
        let unfinished = stands().await.standing;
        let AppStanding::NotKnown(Some(NotKnown::Unfinished { times: 3, .. })) = unfinished else {
            panic!("{unfinished:?}");
        };

        let failed = async |reference: &str| {
            let event = Event::AppRequestRefused {
                app: Some(wiki(app)),
                why: RequestFault::AppNotProven,
                sign_in: Some(Uuid::now_v7()),
                sent: None,
                allowed: Vec::new(),
                asked_at: Some(AskedAt::Token),
                told_app: None,
                saml: None,
            };
            let noted = store.app_request_refused(Some(own), None, &event, reference, None);
            noted.await.unwrap();
            strangers().await;
            let found = stands().await;
            assert_eq!(found.reference.as_deref(), Some(reference));
            match found.standing {
                AppStanding::Stopped { since } => since,
                other => panic!("{other:?}"),
            }
        };
        let first = failed("F1").await;
        assert_eq!(failed("F2").await, first);
        // Somebody who got in before is written down later: each is noted after the answer.
        store
            .app_worked(app, own, first - Duration::SECOND)
            .await
            .unwrap();
        assert_eq!(
            stands().await.standing,
            AppStanding::Stopped { since: first }
        );
        run("UPDATE apps SET set_at = clock_timestamp()").await;
        assert!(matches!(stands().await.standing, AppStanding::NotKnown(_)));
        assert!(failed("F3").await > first);
        store
            .app_worked(app, own, now() + Duration::MINUTE)
            .await
            .unwrap();
        assert!(matches!(stands().await.standing, AppStanding::NotKnown(_)));
    }

    /// Its own organization knows that it was removed. Another one, to which it was open, knows only that
    /// it is not there any more.
    #[tokio::test]
    async fn an_app_that_is_gone_is_told_as_far_as_it_is_known() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        let came_as = Some(CameAs {
            person: fixture.shared,
            through: b.organization,
        });
        let event = wrong(Some(a.app), Some(Uuid::now_v7()));
        let noted = store.app_request_refused(Some(a.organization), came_as, &event, "BOTH", None);
        noted.await.unwrap();
        let state = async |organization| {
            let by = Acting::operator(organization);
            let found = store.sign_in_by_reference(&by, "BOTH", now()).await;
            found.unwrap().unwrap().app.unwrap().state
        };
        assert!(matches!(state(a.organization).await, AppState::Own(_)));
        let by = Acting::operator(a.organization);
        let app = Ref::Id(a.app);
        store.remove_app(&by, &app, None).await.unwrap();
        assert_eq!(state(a.organization).await, AppState::Removed(None));
        assert_eq!(state(b.organization).await, AppState::Gone);
        // Another one that has its name now.
        let other = AppId::new();
        let again = format!(
            "INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT '{other}', '{own}', issuer_id, 'wiki', 'Wiki' FROM apps LIMIT 1;
            INSERT INTO oidc_connections (organization_id, app_id, client_id, client_secret_hash,
                redirect_addresses)
            SELECT '{own}', '{other}', 'other', client_secret_hash, redirect_addresses
            FROM oidc_connections LIMIT 1",
            own = a.organization
        );
        fixture.database.run(again).await;
        let AppState::Removed(Some(now)) = state(a.organization).await else {
            panic!("there is one of that name");
        };
        assert_eq!(now.id, other);
    }

    /// Entries from before a sign-in was named in them are in the log for as long as it is kept.
    #[tokio::test]
    async fn an_old_entry_says_when_it_was_and_no_more() {
        let fixture = Fixture::create().await;
        let (a, store) = (&fixture.a, &fixture.store);
        let with = vec![Proven::SignIn(SignedInBy::Passkey)];
        let opened = &Event::AppOpened {
            app: wiki(a.app),
            scopes: Vec::new(),
            email: None,
            sign_in: None,
            with: with.clone(),
            not_kept: Vec::new(),
            login: None,
        };
        let place = Place {
            organization: a.organization,
            membership: a.member.membership,
        };
        let noted = store.as_person(a.member.person, |mut tx| async move {
            tx.record(Some(place), Some("OLD"), opened).await?;
            Ok((tx, ()))
        });
        noted.await.unwrap();
        let by = Acting::operator(a.organization);
        let found = store.sign_in_by_reference(&by, "OLD", now()).await.unwrap();
        let attempt = found.unwrap().attempt.unwrap();
        assert_eq!(attempt.opened, Some((attempt.at, with)));
        assert_eq!(attempt.fetched, Fetched::NotKnown);
    }

    #[tokio::test]
    async fn whether_an_app_came_for_its_tokens_is_read_from_its_code() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let sid = "SELECT sid FROM app_sessions s JOIN auth_codes c ON c.app_session_id = s.id
            WHERE c.person_id = ";
        let sid = format!("{sid} '{}' LIMIT 1", a.member.person.as_uuid());
        let sid: Uuid = fixture.database.value(sid).await.parse().unwrap();
        let ask = async |opened_ago: Duration| {
            let (store, now) = (&fixture.store, now());
            let asked = store.in_organization(a.organization, |mut tx| async move {
                let fetched = tx.fetched(&[(sid, now - opened_ago)], now).await?;
                Ok((tx, fetched[&sid]))
            });
            asked.await.unwrap()
        };
        let run = async |change: &str, which: &str| {
            let of = format!("(SELECT id FROM app_sessions WHERE sid = '{sid}')");
            let sql = format!("UPDATE {change} WHERE {which} = {of}");
            let mut superuser = fixture.database.superuser().await;
            use sqlx::Executor;
            superuser
                .execute("SET session_replication_role = replica")
                .await
                .unwrap();
            superuser.execute(sqlx::AssertSqlSafe(sql)).await.unwrap();
        };
        let ago = Duration::minutes(5);
        for (code, sign_in, fetched) in [
            (
                "used_at = NULL, expires_at = now() + interval '1 minute'",
                "ended_at = NULL",
                Fetched::NotYet,
            ),
            (
                "expires_at = now() - interval '1 second'",
                "ended_at = NULL",
                Fetched::Never,
            ),
            (
                "used_at = now() - interval '1 minute'",
                "ended_at = NULL",
                Fetched::Yes,
            ),
            (
                "used_at = now() - interval '1 minute'",
                "ended_at = now()",
                Fetched::Yes,
            ),
            // Its end is what used it up.
            (
                "used_at = '2026-01-01'",
                "ended_at = '2026-01-01'",
                Fetched::Never,
            ),
        ] {
            run(&format!("auth_codes SET {code}"), "app_session_id").await;
            run(&format!("app_sessions SET {sign_in}"), "id").await;
            assert_eq!(ask(ago).await, fetched, "{code} {sign_in}");
        }
        // The code goes before the sign-in does.
        run(
            "auth_codes SET expires_at = now() - interval '2 hours'",
            "app_session_id",
        )
        .await;
        let of = format!("(SELECT id FROM app_sessions WHERE sid = '{sid}')");
        let no_code = format!("DELETE FROM auth_codes WHERE app_session_id = {of}");
        fixture.database.run(no_code).await;
        assert_eq!(ask(ago).await, Fetched::NotKnown);
        run("app_sessions SET ended_at = NULL", "id").await;
        assert_eq!(ask(ago).await, Fetched::Yes);
        let gone = format!("DELETE FROM app_sessions WHERE sid = '{sid}'");
        fixture.database.run(gone).await;
        assert_eq!(ask(ago).await, Fetched::Never);
        assert_eq!(ask(GONE_UNFETCHED).await, Fetched::NotKnown);
    }
}
