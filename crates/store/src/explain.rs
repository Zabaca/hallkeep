//! A sign-in to an app as the log and the rest of the database know it (ticket 18). Nothing is written
//! down for it here: the entries of the log are made where each thing happens, and whether an app came
//! for its tokens is read from its code.
//!
//! All of it is asked inside the walls of the organization that wants to know. A sign-in of somebody
//! else's is not left out here, it is not seen.

use std::collections::BTreeSet;

use hallkeep_core::{
    Acting, App, AppFound, AppId, AppState, AskedAt, Attempted, EndedBy, Event, Explains, Failure,
    Fetched, Member, MembershipId, Mention, Named, OrganizationId, Proven, Reason, Ref,
    RequestFault, SignInFound, SignInStep, Thing, Works,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{InOrganization, System, Tx};

/// The kinds of entry that tell of somebody on the way to an app.
const KINDS: &str = "('app_opened', 'app_refused', 'app_request_refused', 'refresh_replayed')";

/// How many entries of a person or about an app are looked at, the newest first. Of what is older nobody
/// says that they cannot get in, and an app that is asked a million times costs no more.
const LOOKED_AT: u32 = 1000;

/// How many sign-ins to an app are looked through at most for the last that it came for. It is nearly
/// always the first of them.
const LOOKED_THROUGH: u32 = 10_000;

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
            let (mut tx, works) = match &app {
                Some(app) => tx.works(app).await?,
                None => (tx, None),
            };
            let found = tx.found(Some(entry), app, person, now).await?;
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
                ended: None,
            });
            let (mut tx, works) = tx.works(&app).await?;
            let found = tx.found(entry, Some(app), Some(person), now).await?;
            let found = SignInFound {
                of_nobody,
                works,
                ..found
            };
            Ok((tx, found))
        })
        .await
    }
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
        let Ok(event) = serde_json::from_value(details) else {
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
        | Event::RefreshReplayed { app, .. } => Some(app),
        Event::AppRequestRefused { app, .. } => app.as_ref(),
        _ => None,
    }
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
    /// Through which they came.
    organization: Uuid,
}

impl<S> Tx<S> {
    /// Those of these sign-ins that the app came for, the newest first. `among` is ours and never what somebody sent;
    /// `value` is its $1. The end of a sign-in uses up its code in the same moment.
    async fn came_for(&mut self, among: &str, value: Uuid) -> Result<Vec<CameFor>> {
        // One after the other, so that this ends when there are enough. Without `OFFSET 0` all of them
        // can be joined with whole tables.
        let sql = format!(
            "SELECT s.sid, coalesce(c.used_at, s.created_at) AS at, s.organization_id AS organization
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
        &mut self,
        entry: Option<Read>,
        app: Option<AppFound>,
        person: Option<Member>,
        now: OffsetDateTime,
    ) -> Result<SignInFound> {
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
            Some(_) => Some(self.rules(None).await?.rules),
            None => None,
        };
        let attempt = match entry {
            Some(entry) => Some(self.attempted(entry, now).await?),
            None => None,
        };
        Ok(SignInFound {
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
        })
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

    /// When one of the organization's own apps last came for tokens and got them, as it is set now: what
    /// it was set to before says nothing of whether it would get them again. Somebody of any
    /// organization that it is open to can have been the one, and no more of them than that comes out of
    /// here. When there was one of the organization's own, it is their time that is told, also if somebody
    /// else came later: that they did would otherwise show in the moment that they do.
    async fn works(self, app: &AppFound) -> Result<(Self, Option<Works>)> {
        if !matches!(app.state, AppState::Own(_)) {
            return Ok((self, None));
        }
        let app = app.name.id;
        // A used code tells it, and goes an hour or more after it was given. Those for which nobody came
        // go no sooner, with their sign-in. So the sign-ins from before that which nobody ended are looked
        // for as well, and what somebody opens and never fetches hides nothing.
        let by_code = format!(
            "SELECT app_session_id AS id, used_at AS newest FROM auth_codes
            WHERE app_id = $1 AND used_at IS NOT NULL
            ORDER BY used_at DESC LIMIT {LOOKED_THROUGH}"
        );
        let by_sign_in = format!(
            "SELECT id, created_at AS newest FROM app_sessions
            WHERE app_id = $1 AND ended_at IS NULL AND created_at < now() - interval '1 hour'
            ORDER BY created_at DESC LIMIT {LOOKED_THROUGH}"
        );
        let organization = OrganizationId::from_uuid(self.organization());
        let mut everywhere = self.enter(System::FindToken).await?;
        let mut came = everywhere.came_for(&by_code, app.as_uuid()).await?;
        came.extend(everywhere.came_for(&by_sign_in, app.as_uuid()).await?);
        let mut tx = everywhere.in_organization(organization).await?;
        came.sort_by_key(|one| std::cmp::Reverse(one.at));
        let (own, of_others): (Vec<_>, Vec<_>) = came
            .into_iter()
            .partition(|one| one.organization == organization.as_uuid());
        // What was wrong with a request of the app is in this log, whoever it was about.
        let mut own = tx.first_without_fault(own).await?;
        let mut of_others = tx.first_without_fault(of_others).await?;
        for kind in ["app_changed", "app_secret_made"] {
            if let Some(changed) = tx.last_entry("l.kind = $2", kind, Some(app)).await? {
                own = own.filter(|at| *at > changed.at);
                of_others = of_others.filter(|at| *at > changed.at);
            }
        }
        let works = own.map(Works::At);
        Ok((tx, works.or(of_others.map(|_| Works::ForOthers))))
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
        let faults = RequestFault::ALL.into_iter();
        let faults = faults.filter(|why| why.step(Some(AskedAt::Token)) == SignInStep::Fetched);
        let faults: Vec<_> = faults.map(RequestFault::code).collect();
        // One after the other, so that this ends at the first that fits. Of what is about one of them the
        // oldest is looked at: that comes with its code, and an app can go on asking for ever after.
        let sql = format!(
            "SELECT o.at FROM unnest($2::uuid[], $3::timestamptz[]) WITH ORDINALITY o (sid, at, n)
            WHERE NOT EXISTS (
                SELECT FROM (SELECT entry_id FROM audit_log_about
                    WHERE organization_id = $1 AND about = o.sid
                    ORDER BY at, entry_id LIMIT {LOOKED_AT}) r
                CROSS JOIN LATERAL (SELECT * FROM audit_log WHERE id = r.entry_id OFFSET 0) l
                WHERE l.organization_id = $1 AND l.kind = 'app_request_refused'
                    AND l.details ->> 'why' = ANY($4)
                OFFSET 0)
            ORDER BY o.n LIMIT 1"
        );
        let (sids, at): (Vec<_>, Vec<_>) = among.iter().map(|one| (one.sid, one.at)).unzip();
        let first = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(sids)
            .bind(at)
            .bind(faults)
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
            (Some(sign_in), Some((at, _))) => self.fetched(sign_in, *at, now).await?,
            _ => Fetched::NotKnown,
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
            fetched,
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

    async fn fetched(
        &mut self,
        sign_in: Uuid,
        opened_at: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Result<Fetched> {
        let sql = format!(
            "SELECT {WAS_FETCHED}, coalesce(c.used_at IS NULL AND c.expires_at > $3, false),
                c.hash IS NULL
            FROM app_sessions s LEFT JOIN auth_codes c ON c.app_session_id = s.id
            WHERE s.organization_id = $1 AND s.sid = $2"
        );
        let row: Option<(bool, bool, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(sign_in)
            .bind(now)
            .fetch_optional(self.connection())
            .await?;
        Ok(match row {
            Some((true, _, _)) => Fetched::Yes,
            Some((_, true, _)) => Fetched::NotYet,
            Some((_, _, true)) => Fetched::NotKnown,
            Some(_) => Fetched::Never,
            None if now - opened_at < GONE_UNFETCHED => Fetched::Never,
            None => Fetched::NotKnown,
        })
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
            UPDATE audit_log SET at = date_trunc('second', now()) WHERE reference IN ('MINE', 'LAST');
            UPDATE audit_log_about r SET at = l.at FROM audit_log l
            WHERE l.id = r.entry_id AND l.reference IN ('MINE', 'LAST')";
        fixture.database.run(at_once).await;
        let found = of(me, a.app).await.unwrap();
        assert_eq!(reference(found.attempt).as_deref(), Some("MINE"));
        assert_ne!(reference(found.of_nobody).as_deref(), Some("LAST"));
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
            let opened =
                format!(r#"{{"app": {wiki}, "scopes": [], "without": [], "sign_in": "{sid}"}}"#);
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
            let organization = a.organization.as_uuid();
            let among: Vec<_> = sids
                .map(|(sid, n)| CameFor {
                    sid: *sid,
                    at: start - Duration::hours(n),
                    organization,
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
        let changed = async |at: OffsetDateTime| {
            let sql = format!(
                r#"INSERT INTO audit_log (id, organization_id, actor, kind, details, at)
                VALUES (gen_random_uuid(), '{own}', 'person', 'app_changed',
                    '{{"app": {{"id": "{app}", "name": "wiki", "title": "Wiki"}}, "changes": []}}',
                    to_timestamp({}))"#,
                at.unix_timestamp()
            );
            fixture.database.run(sql).await;
        };
        changed(ago(75)).await;
        assert_eq!(works(a).await, Some(Works::At(ago(70))));
        // In the same moment it is not known which was first, so it does not count.
        changed(ago(70)).await;
        assert_eq!(works(a).await, Some(Works::ForOthers));
        changed(ago(30)).await;
        assert_eq!(works(a).await, None);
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
            without: Vec::new(),
            sign_in: None,
            with: with.clone(),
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
                let fetched = tx.fetched(sid, now - opened_ago, now).await?;
                Ok((tx, fetched))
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
