//! The audit log. An entry is written in the transaction of what it tells of, so there is
//! never one without the other: each `record` is on a transaction, and there is no other way.

use std::collections::BTreeMap;

use hallkeep_core::{
    Actor, ApprovalId, Entry as Shown, EntryActor, EntryFilter, EntryId, Event, KeyId, Listed,
    MembershipId, Named, OrganizationId, Page, Place, PlanId, Thing, Word,
};
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::{Called, if_name_in, written_text};
use crate::error::{Error, Result};
use crate::manage::{listed, missing, rows_of};
use crate::scope::{AsPerson, InOrganization, ROWS_AT_ONCE, System, Tx};

/// How many entries of the log are read in one transaction.
const READ_AT_ONCE: i32 = 5000;

/// How many organizations are asked at once whether they have anything old.
const ASKED_AT_ONCE: usize = 100;

/// Which of these organizations have an entry that is older than they keep it, or something that was made of
/// such an entry. It goes into the scope of each, one after the other, so no wall is opened for it. As in
/// `WHAT_MEMBERS_HAVE` in src/touches.rs, `CASE` asks nothing before that, and each question gives a value and
/// names `o.id`, so it is asked anew for each.
const WHO_HAS_OLD: &str = "SELECT id FROM (
        SELECT o.id, CASE WHEN set_config('hallkeep.organization', o.id::text, true) <> '' THEN
            (SELECT count(*) > 0 FROM (SELECT FROM audit_log
                WHERE organization_id = o.id AND at < o.since ORDER BY at LIMIT 1) one)
            OR (SELECT count(*) > 0 FROM (SELECT FROM departures
                WHERE organization_id = o.id AND at < o.since ORDER BY at LIMIT 1) one)
            OR (SELECT count(*) > 0 FROM (SELECT FROM last_told
                WHERE organization_id = o.id AND greatest(told_at, not_told_at) < o.since LIMIT 1) one)
            OR (SELECT count(*) > 0 FROM (SELECT FROM last_opened
                WHERE organization_id = o.id AND at < o.since LIMIT 1) one)
        END AS has_old
        FROM (SELECT id, audit_kept_since(id) AS since FROM organizations WHERE id = ANY ($1) OFFSET 0) o
    ) each_one WHERE has_old";

impl Tx<InOrganization> {
    /// What a plan does is written down all at once in the end, by [`Tx::write_entries`]: a trip to the
    /// database for each took longer than a large plan may.
    pub async fn record(&mut self, actor: Actor, event: &Event) -> Result<()> {
        self.watched.saw(event);
        self.follow(event).await?;
        let event = &*event.as_logged();
        if self.word.plan.is_some() {
            self.entries.push((actor, event.clone()));
            return Ok(());
        }
        let entry = Entry {
            organization: Some(self.organization()),
            word: self.word,
            ..Entry::by(actor, event)
        };
        entry.write(self.connection()).await
    }

    /// Whoever saves a plan calls this first.
    pub(crate) async fn write_entries(&mut self) -> Result<()> {
        let entries = std::mem::take(&mut self.entries);
        for some in entries.chunk_by(|(one, _), (next, _)| one == next) {
            for some in some.chunks(ROWS_AT_ONCE) {
                self.write_some(some).await?;
            }
        }
        Ok(())
    }

    /// Of one actor.
    async fn write_some(&mut self, entries: &[(Actor, Event)]) -> Result<()> {
        let Some((actor, first)) = entries.first() else {
            return Ok(());
        };
        let of = Entry::by(*actor, first);
        let ids: Vec<Uuid> = entries.iter().map(|_| Uuid::now_v7()).collect();
        let entries = entries.iter().map(|(_, event)| stored(event));
        let (kinds, details): (Vec<String>, Vec<Value>) =
            entries.collect::<Result<Vec<_>>>()?.into_iter().unzip();
        let word = self.word;
        sqlx::query(
            "INSERT INTO audit_log
                (id, organization_id, actor, actor_id, actor_name, kind, details,
                    key_id, plan_id, approval_id)
            SELECT e.id, $1, $2, $3, coalesce(
                (SELECT name FROM memberships WHERE organization_id = $1 AND id = $3),
                (SELECT name FROM agents WHERE organization_id = $1 AND id = $3)
            ), e.kind, e.details, $7, $8, $9
            FROM unnest($4::uuid[], $5::text[], $6::jsonb[]) AS e (id, kind, details)",
        )
        .bind(self.organization())
        .bind(of.actor)
        .bind(of.actor_id)
        .bind(ids)
        .bind(kinds)
        .bind(details)
        .bind(word.key.map(KeyId::as_uuid))
        .bind(word.plan.map(PlanId::as_uuid))
        .bind(word.approval.map(ApprovalId::as_uuid))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Something that Hallkeep did by itself. `reference` is what the program's own log has for it.
    pub(crate) async fn record_own(&mut self, reference: &str, event: &Event) -> Result<()> {
        let entry = Entry {
            organization: Some(self.organization()),
            reference: Some(reference),
            ..Entry::by(Actor::System, event)
        };
        entry.write(self.connection()).await
    }

    /// Whoever allowed a change says so, in the log of the change itself.
    pub(crate) async fn record_answer(
        &mut self,
        by: Actor,
        approval: ApprovalId,
        event: &Event,
    ) -> Result<()> {
        let entry = Entry {
            organization: Some(self.organization()),
            word: Word {
                approval: Some(approval),
                ..Word::default()
            },
            ..Entry::by(by, event)
        };
        entry.write(self.connection()).await
    }

    /// [`Tx::record_there`] for what gives an app to their people, or takes it from them. That is
    /// weighed with the rest of the change.
    pub(crate) async fn record_elsewhere(
        &mut self,
        what: &[(OrganizationId, Event)],
        gain: bool,
    ) -> Result<()> {
        self.watched.saw_elsewhere(what, gain);
        self.record_there(what).await
    }

    /// Writes in the logs of other organizations what this one did to each, such as closing an app that
    /// its people use, so it comes after what ends something there. However many there are, it is one
    /// statement, or an app that was broken into could not be turned off for all that use it. They are
    /// told that it happened and not who did it, nor by which key: those are this one's.
    pub(crate) async fn record_there(&mut self, what: &[(OrganizationId, Event)]) -> Result<()> {
        if what.is_empty() {
            return Ok(());
        }
        let ids: Vec<Uuid> = what.iter().map(|_| Uuid::now_v7()).collect();
        let others: Vec<Uuid> = what.iter().map(|(there, _)| there.as_uuid()).collect();
        let entries = what.iter().map(|(_, event)| stored(event));
        let (kinds, details): (Vec<String>, Vec<Value>) =
            entries.collect::<Result<Vec<_>>>()?.into_iter().unzip();
        sqlx::query("SELECT record_in_others($1, $2, $3, $4)")
            .bind(others)
            .bind(ids)
            .bind(kinds)
            .bind(details)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Something that happened to somebody. `member` is None when it is not known who, or they are
    /// no member. `reference` is what they were shown.
    pub(crate) async fn record_for(
        &mut self,
        member: Option<Uuid>,
        reference: &str,
        event: &Event,
    ) -> Result<()> {
        let entry = Entry {
            organization: Some(self.organization()),
            actor_id: member,
            ..Entry::for_somebody(reference, event)
        };
        entry.write(self.connection()).await
    }

    /// What [`select_entries`] needs before it. Until Postgres has counted a log it takes it for short, and
    /// would sort all of it or go through it for each entry.
    async fn follow_the_log(&mut self) -> Result<()> {
        self.follow_indexes().await?;
        self.only_by_index().await?;
        // Two indexes in the same order are read side by side, see [`go_through`].
        sqlx::query(
            "SELECT set_config('enable_hashjoin', 'off', true),
                set_config('enable_nestloop', 'off', true)",
        )
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The newest first. Whose page something happened in is not told.
    pub(crate) async fn entries(
        &mut self,
        filter: &EntryFilter,
        page: Page<EntryId>,
    ) -> Result<Listed<Shown>> {
        self.entries_within(STEPS, filter, page).await
    }

    async fn entries_within(
        &mut self,
        steps: i32,
        filter: &EntryFilter,
        page: Page<EntryId>,
    ) -> Result<Listed<Shown>> {
        self.follow_the_log().await?;
        let mut query = select_entries("", self.organization(), filter, page, steps);
        let rows = query.build().fetch_all(self.connection()).await?;
        listed(rows, page.limit, shown)
    }

    pub(crate) async fn entry(&mut self, id: EntryId) -> Result<Shown> {
        let mut query = QueryBuilder::new(SELECT_ENTRY);
        query.push("audit_log l WHERE l.organization_id = ");
        query.push_bind(self.organization()).push(" AND l.id = ");
        query.push_bind(id.as_uuid());
        let row = query.build().fetch_optional(self.connection()).await?;
        shown(&row.ok_or(missing(Thing::Entry))?)
    }
}

impl Store {
    /// Removes the entries whose time is over, in each organization by what it says, and what was made of them,
    /// and tells how many went. Nothing else ever removes one. What goes wrong in one organization is told
    /// after the others had their turn.
    pub async fn remove_old_entries(&self) -> Result<u64> {
        let organizations = self.system(System::Upkeep, |mut tx| async move {
            let all = sqlx::query_scalar("SELECT id FROM organizations ORDER BY id");
            let all: Vec<Uuid> = all.fetch_all(tx.connection()).await?;
            Ok((tx, all))
        });
        let (mut removed, mut failed) = (0, None);
        let mut with_old = Vec::new();
        for some in organizations.await?.chunks(ASKED_AT_ONCE) {
            // Where that cannot be told, each is gone through.
            let found = self.who_has_old(some).await;
            with_old.extend(found.unwrap_or_else(|error| {
                failed = Some(error);
                some.to_vec()
            }));
        }
        for id in with_old {
            let id = OrganizationId::from_uuid(id);
            let entries = self.in_parts(async || {
                self.in_organization(id, |mut tx| async move {
                    let some = tx.purge().await?;
                    Ok((tx, some))
                })
                .await
            });
            match entries.await {
                Ok(some) => removed += some,
                Err(error) => failed = failed.or(Some(error)),
            }
            let made_of_them = self.in_parts(async || {
                self.in_organization(id, |mut tx| async move {
                    let some = tx.forget_departures().await?;
                    Ok((tx, some))
                })
                .await
            });
            failed = failed.or(made_of_them.await.err());
        }
        // What belongs to no organization.
        let of_nobody = self.in_parts(async || {
            self.system(System::Upkeep, |mut tx| async move {
                let some = tx.purge().await?;
                Ok((tx, some))
            })
            .await
        });
        removed += of_nobody.await?;
        failed.map_or(Ok(removed), Err)
    }

    async fn who_has_old(&self, organizations: &[Uuid]) -> Result<Vec<Uuid>> {
        self.system(System::Upkeep, |mut tx| async move {
            tx.only_by_index().await?;
            tx.follow_indexes().await?;
            let found = sqlx::query_scalar(WHO_HAS_OLD)
                .bind(organizations)
                .fetch_all(tx.connection())
                .await?;
            Ok((tx, found))
        })
        .await
    }

    /// Does something again until nothing is left to do, and tells how much it was.
    async fn in_parts(&self, some: impl AsyncFn() -> Result<u64>) -> Result<u64> {
        let mut all = 0;
        loop {
            match some().await? {
                0 => return Ok(all),
                done => all += done,
            }
        }
    }

    /// Reads what there is from before Hallkeep wrote it down by itself, where that is not known yet: what came
    /// of telling apps that somebody was signed out, and from the log when each person last opened each app. In
    /// the log it goes on where it was when the program ended.
    pub async fn read_logs_further(&self) -> Result<()> {
        let mut failed = self.read_told_before().await.err();
        let organizations = self.system(System::Upkeep, |mut tx| async move {
            let all = "SELECT organization_id FROM log_to_read ORDER BY organization_id";
            let all: Vec<Uuid> = sqlx::query_scalar(all).fetch_all(tx.connection()).await?;
            Ok((tx, all))
        });
        for id in organizations.await? {
            let read = self.in_parts(async || {
                self.in_one_that_may_have_ended(
                    OrganizationId::from_uuid(id),
                    |mut tx| async move {
                        let is_more: bool = sqlx::query_scalar("SELECT read_log_further($1)")
                            .bind(READ_AT_ONCE)
                            .fetch_one(tx.connection())
                            .await?;
                        Ok((tx, u64::from(is_more)))
                    },
                )
                .await
            });
            failed = failed.or(read.await.err());
        }
        failed.map_or(Ok(()), Err)
    }

    /// All the work that is done and is kept, once and in parts. Read twice it says the same, so a program that
    /// ends meanwhile begins again.
    async fn read_told_before(&self) -> Result<()> {
        let organizations = self.system(System::Upkeep, |mut tx| async move {
            let all = "SELECT organization_id FROM told_to_read ORDER BY organization_id";
            let all: Vec<Uuid> = sqlx::query_scalar(all).fetch_all(tx.connection()).await?;
            Ok((tx, all))
        });
        let organizations = organizations.await?;
        let mut after = (!organizations.is_empty()).then(Uuid::nil);
        // The others have their turn when it goes wrong in one.
        let mut failed: BTreeMap<Uuid, Error> = BTreeMap::new();
        while let Some(last) = after {
            let part = self.system(System::Upkeep, |mut tx| async move {
                let part = told_after(tx.connection(), last).await?;
                Ok((tx, part))
            });
            let (told, more) = part.await?;
            for (id, told) in &told {
                let id = *id;
                let noted = self.in_one_that_may_have_ended(
                    OrganizationId::from_uuid(id),
                    |mut tx| async move {
                        sqlx::query("SELECT note_told_before($1, $2, $3, $4)")
                            .bind(&told.apps)
                            .bind(&told.sign_ins)
                            .bind(&told.done)
                            .bind(&told.whys)
                            .execute(tx.connection())
                            .await?;
                        Ok((tx, ()))
                    },
                );
                if let Err(error) = noted.await {
                    failed.insert(id, error);
                }
            }
            after = more;
        }
        for id in organizations {
            if failed.contains_key(&id) {
                continue;
            }
            self.in_one_that_may_have_ended(OrganizationId::from_uuid(id), |mut tx| async move {
                sqlx::query("DELETE FROM told_to_read WHERE organization_id = $1")
                    .bind(id)
                    .execute(tx.connection())
                    .await?;
                Ok((tx, ()))
            })
            .await?;
        }
        failed.into_values().next().map_or(Ok(()), Err)
    }
}

/// Of one organization: which app was told of which sign-in, when that was done, and why it was given up if it
/// was.
#[derive(Default)]
struct ToldBefore {
    apps: Vec<Uuid>,
    sign_ins: Vec<Uuid>,
    done: Vec<OffsetDateTime>,
    whys: Vec<Option<String>>,
}

/// What came of telling apps, from some of the work after this one, and the last of it. None at the end. Work
/// that says whose sign-in it is has been noted already.
async fn told_after(
    connection: &mut PgConnection,
    last: Uuid,
) -> Result<(BTreeMap<Uuid, ToldBefore>, Option<Uuid>)> {
    let rows = sqlx::query(
        "SELECT id, key, organization_id, app_id, done_at, last_error, kind = 'tell_signed_out'
                AND membership_id IS NULL AND num_nulls(organization_id, app_id) = 0 AS is_one
        FROM jobs WHERE id > $1 AND done_at IS NOT NULL ORDER BY id LIMIT $2",
    )
    .bind(last)
    .bind(READ_AT_ONCE)
    .fetch_all(connection)
    .await?;
    let mut all: BTreeMap<Uuid, ToldBefore> = BTreeMap::new();
    for row in &rows {
        if !row.try_get("is_one")? {
            continue;
        }
        // What the work needed is forgotten once it is done, but not what it is called.
        let key: &str = row.try_get("key")?;
        let sign_in = key.strip_prefix("signed_out ").map(Uuid::parse_str);
        let Some(Ok(sign_in)) = sign_in else {
            continue;
        };
        let told = all.entry(row.try_get("organization_id")?).or_default();
        told.apps.push(row.try_get("app_id")?);
        told.sign_ins.push(sign_in);
        told.done.push(row.try_get("done_at")?);
        told.whys.push(row.try_get("last_error")?);
    }
    let last = rows.last().map(|row| row.try_get("id")).transpose()?;
    Ok((all, last))
}

impl<S> Tx<S> {
    /// Removes some of the old entries of the scope that it is in. None when there are no others.
    async fn purge(&mut self) -> Result<u64> {
        self.only_by_index().await?;
        // When Postgres counted the log while it was empty, it went through all entries for each. So it may
        // only collect what it wants from an index, and then it goes through them once at most.
        sqlx::query("SELECT set_config('enable_indexscan', 'off', true)")
            .execute(self.connection())
            .await?;
        let gone: i64 = sqlx::query_scalar("SELECT purge_audit_log()")
            .fetch_one(self.connection())
            .await?;
        Ok(gone.unsigned_abs())
    }
}

const SELECT_ENTRY: &str =
    "SELECT l.id, l.at, l.kind, l.actor, l.actor_id, l.actor_name, l.reference,
        l.details::text, l.key_id, l.plan_id, l.approval_id,
        (SELECT jsonb_build_array(m.id, m.name)
            FROM keys k
            CROSS JOIN LATERAL (SELECT coalesce(k.made_by_membership, k.goes_back_to) AS id OFFSET 0) word
            JOIN LATERAL (SELECT * FROM memberships WHERE id = word.id OFFSET 0) m
                ON m.organization_id = k.organization_id
            WHERE k.organization_id = l.organization_id AND k.id = l.key_id) AS on_word_of,
        (SELECT jsonb_build_array(a.actor_id, a.actor_name) FROM audit_log a
            WHERE a.organization_id = l.organization_id AND a.approval_id = l.approval_id
                AND a.kind = 'approval_answered' LIMIT 1) AS allowed_by
    FROM ";

/// How often [`go_around`] goes from one entry to the next before it is left to [`go_through`].
const STEPS: i32 = 10_000;

/// One of the things that a question asks of an entry. For each there is an index with the entries in the
/// order of the log.
enum Asked {
    Names(Uuid),
    By(Uuid),
    Kind(String),
    Reference(String),
}

impl Asked {
    fn all(filter: &EntryFilter) -> Vec<Self> {
        let names = [filter.about, filter.also_about];
        let names = names.into_iter().flatten().map(Self::Names);
        names
            .chain(filter.actor.map(Self::By))
            .chain(filter.kind.clone().map(Self::Kind))
            .chain(filter.reference.clone().map(Self::Reference))
            .collect()
    }

    /// The table of its index, what the entry's id is called there, and the column.
    fn place(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Names(_) => ("audit_log_about", "entry_id", "about"),
            Self::By(_) => ("audit_log", "id", "actor_id"),
            Self::Kind(_) => ("audit_log", "id", "kind"),
            Self::Reference(_) => ("audit_log", "id", "reference"),
        }
    }

    /// Before Postgres has counted the log, it is all the same to it whether it goes along the index for this
    /// or through all entries in their order, looking at each. So [`Asked::order`] asks for an order that only
    /// the index for it has. With `=` in place of `ANY`, Postgres would know that the order by it is no order.
    fn push(&self, query: &mut QueryBuilder<Postgres>) {
        let (_, _, column) = self.place();
        query.push(format!(" AND {column} = ANY ("));
        match self {
            Self::Names(id) | Self::By(id) => query.push_bind(vec![*id]),
            Self::Kind(text) | Self::Reference(text) => query.push_bind(vec![text.clone()]),
        };
        query.push(")");
        if matches!(self, Self::Reference(_)) {
            // Its index has no others, and Postgres takes it only when it is told that none is wanted.
            query.push(" AND reference IS NOT NULL");
        }
    }

    fn push_value(&self, query: &mut QueryBuilder<Postgres>) {
        match self {
            Self::Names(id) | Self::By(id) => query.push_bind(*id),
            Self::Kind(text) | Self::Reference(text) => query.push_bind(text.clone()),
        };
    }

    fn order(&self) -> String {
        let (_, id, column) = self.place();
        format!(" ORDER BY {column}, at DESC, {id} DESC")
    }
}

/// Only what is asked for is in the query, so that Postgres reads along the index for it, which has the
/// entries in this order: see [`Tx::follow_the_log`]. What fits is found there first, and then each entry,
/// never the other way around. `before` goes in front, to have the query explained.
fn select_entries(
    before: &str,
    organization: Uuid,
    filter: &EntryFilter,
    page: Page<EntryId>,
    steps: i32,
) -> QueryBuilder<Postgres> {
    let asked = Asked::all(filter);
    let first = asked.first();
    let all = asked.len().max(1);
    let (table, id, _) = first.map_or(("audit_log", "id", ""), Asked::place);
    let order = first.map_or(" ORDER BY at DESC, id DESC".to_owned(), Asked::order);
    let mut query = QueryBuilder::new(before);
    // `steps` says by turns what is looked for from here, and `fits` how many in a row came to this entry.
    query.push(format!(
        "WITH RECURSIVE found AS (
            (SELECT organization_id, at, {id} AS entry_id, 1 AS steps, 1 AS fits, 0::bigint AS so_far
            FROM {table} WHERE organization_id = "
    ));
    query.push_bind(organization);
    if let Some(first) = first {
        first.push(&mut query);
    }
    push_when(&mut query, ("at", id), organization, filter, &page);
    query.push(order).push(" LIMIT ");
    if all > 1 {
        query.push("1)");
        go_around(&mut query, &asked, filter, &page, steps);
    } else {
        query.push_bind(rows_of(&page)).push(")");
    }
    query.push(") ").push(SELECT_ENTRY);
    query.push(format!(
        "(SELECT organization_id, at, entry_id FROM found WHERE fits = {all}"
    ));
    if all > 1 {
        go_through(&mut query, &asked, organization, filter, &page, steps);
    }
    query.push(
        ") o CROSS JOIN LATERAL (
            SELECT * FROM audit_log WHERE organization_id = o.organization_id AND id = o.entry_id
            OFFSET 0) l
        ORDER BY o.at DESC, o.entry_id DESC LIMIT ",
    );
    query.push_bind(rows_of(&page));
    query
}

/// Only what is of the time that is asked for, and comes after the page before.
fn push_when(
    query: &mut QueryBuilder<Postgres>,
    (at, id): (&str, &str),
    organization: Uuid,
    filter: &EntryFilter,
    page: &Page<EntryId>,
) {
    if let Some(from) = filter.from {
        query.push(format!(" AND {at} >= ")).push_bind(from);
    }
    if let Some(until) = filter.until {
        query.push(format!(" AND {at} < ")).push_bind(until);
    }
    if let Some(after) = page.after.map(EntryId::as_uuid) {
        query.push(format!(
            " AND ({at}, {id}) < ((SELECT at FROM audit_log WHERE organization_id = "
        ));
        query.push_bind(organization).push(" AND id = ");
        query
            .push_bind(after)
            .push("), ")
            .push_bind(after)
            .push(")");
    }
}

/// Goes on in `found` until it has what fits all that is asked, for a page. An app is named in very many
/// entries and somebody did few, or the other way around, and nobody knows beforehand which. So it goes back
/// in time from one that fits the first to the next one that fits the second, from there to the next that fits
/// the third, and around again: it reads no more than one of each for each that fits the rarest. Where it comes
/// to the same entry as often as there are things asked, that fits all.
fn go_around(
    query: &mut QueryBuilder<Postgres>,
    asked: &[Asked],
    filter: &EntryFilter,
    page: &Page<EntryId>,
    steps: i32,
) {
    let all = asked.len();
    query.push(format!(
        " UNION ALL
            SELECT f.organization_id, o.at, o.entry_id, f.steps + 1, s.fits,
                f.so_far + (s.fits = {all})::int
            FROM found f CROSS JOIN LATERAL ("
    ));
    for (turn, one) in asked.iter().enumerate() {
        let (table, id, _) = one.place();
        let or = if turn > 0 { " UNION ALL " } else { "" };
        query.push(format!(
            "{or}(SELECT at, {id} AS entry_id FROM {table}
                WHERE f.steps % {all} = {turn} AND organization_id = f.organization_id
                    AND (at, {id}) <= (f.at, f.entry_id)
                    AND NOT (f.fits = {all} AND {id} = f.entry_id)"
        ));
        one.push(query);
        if let Some(from) = filter.from {
            query.push(" AND at >= ").push_bind(from);
        }
        query.push(one.order()).push(" LIMIT 1)");
    }
    query.push(format!(
        ") o CROSS JOIN LATERAL (SELECT CASE WHEN f.fits < {all} AND o.entry_id = f.entry_id
                THEN f.fits + 1 ELSE 1 END AS fits) s
            WHERE f.steps < {steps} AND f.so_far < "
    ));
    query.push_bind(rows_of(page));
}

/// What [`go_around`] left when it ended after [`STEPS`]: nothing that is asked is rare then, and a step costs
/// far more than an entry that is passed by. So from where it stopped, all entries of one thing are read, and
/// looked at for what else they carry themselves. What an entry names is not in it, so for each of those the
/// entries are read beside these, all in the order of the log.
///
/// Each is read in the order by its thing and then by time, as [`Asked::push`] says. It is one thing only, which
/// the conditions outside say, so Postgres knows that this is the order of time. It would forget that if nothing
/// asked for the thing where they are joined: that is what `num_nulls` is there for.
fn go_through(
    query: &mut QueryBuilder<Postgres>,
    asked: &[Asked],
    organization: Uuid,
    filter: &EntryFilter,
    page: &Page<EntryId>,
    steps: i32,
) {
    let all = asked.len();
    let (named, carried): (Vec<_>, Vec<_>) =
        asked.iter().partition(|one| matches!(one, Asked::Names(_)));
    let mut read: Vec<(&Asked, &[&Asked])> = named.into_iter().map(|one| (one, &[][..])).collect();
    if let Some((first, others)) = carried.split_first() {
        read.push((first, others));
    }
    query.push(
        " UNION ALL
            SELECT f.organization_id, o.at, o.entry_id FROM found f CROSS JOIN LATERAL (
                SELECT a0.at, a0.entry_id FROM ",
    );
    for (at, (one, others)) in read.iter().enumerate() {
        let (table, id, column) = one.place();
        let join = if at > 0 { " JOIN " } else { "" };
        query.push(format!(
            "{join}(SELECT {column} AS asked, at, {id} AS entry_id FROM {table}
                WHERE (at, {id}) <= (f.at, f.entry_id) AND organization_id = "
        ));
        query.push_bind(organization);
        one.push(query);
        for other in *others {
            let (_, _, column) = other.place();
            query.push(format!(" AND {column} = "));
            other.push_value(query);
        }
        if let Some(from) = filter.from {
            query.push(" AND at >= ").push_bind(from);
        }
        query.push(one.order()).push(format!(" OFFSET 0) a{at}"));
        if at > 0 {
            query.push(format!(
                " ON a{at}.at = a0.at AND a{at}.entry_id = a0.entry_id
                    AND num_nulls(a0.asked, a{at}.asked) = 0"
            ));
        }
    }
    query.push(format!(
        " WHERE NOT (f.fits = {all} AND a0.entry_id = f.entry_id)"
    ));
    for (at, (one, _)) in read.iter().enumerate() {
        query.push(format!(" AND a{at}.asked = "));
        one.push_value(query);
    }
    query.push(" ORDER BY a0.asked, a0.at DESC, a0.entry_id DESC LIMIT ");
    query.push_bind(rows_of(page)).push(format!(
        " - f.so_far) o WHERE f.steps = {steps} AND f.so_far < "
    ));
    query.push_bind(rows_of(page));
}

fn shown(row: &PgRow) -> Result<Shown> {
    Ok(Shown {
        id: EntryId::from_uuid(row.try_get("id")?),
        at: row.try_get("at")?,
        kind: row.try_get("kind")?,
        actor: EntryActor {
            kind: row.try_get("actor")?,
            id: row.try_get("actor_id")?,
            name: if_name_in(row, "actor_name")?,
        },
        reference: row.try_get("reference")?,
        details: written_text(row.try_get("details")?),
        word: Word {
            key: row.try_get::<Option<_>, _>("key_id")?.map(KeyId::from_uuid),
            plan: row
                .try_get::<Option<_>, _>("plan_id")?
                .map(PlanId::from_uuid),
            approval: row
                .try_get::<Option<_>, _>("approval_id")?
                .map(ApprovalId::from_uuid),
        },
        on_word_of: named(row, "on_word_of")?,
        allowed_by: named(row, "allowed_by")?,
    })
}

fn named(row: &PgRow, at: &str) -> Result<Option<Named<MembershipId>>> {
    let found: Option<Json<(Uuid, Called)>> = row.try_get(at)?;
    Ok(found.map(|Json((id, Called(name)))| Named {
        id: MembershipId::from_uuid(id),
        name,
    }))
}

impl Tx<AsPerson> {
    /// Something the person did, for the log of the organization they did it in. Without a place it
    /// goes to no organization's log, and only an operator reads it.
    ///
    /// `reference` is what the person was shown to quote.
    pub async fn record(
        &mut self,
        place: Option<Place>,
        reference: Option<&str>,
        event: &Event,
    ) -> Result<()> {
        let entry = Entry {
            organization: place.map(|place| place.organization.as_uuid()),
            person: Some(self.person()),
            actor: "person",
            actor_id: place.map(|place| place.membership.as_uuid()),
            reference,
            word: Word::default(),
            event,
        };
        entry.write(self.connection()).await
    }
}

impl Tx<System> {
    /// Something that concerns no organization.
    pub async fn record(&mut self, actor: Actor, event: &Event) -> Result<()> {
        Entry::by(actor, event).write(self.connection()).await
    }

    /// Something somebody did, when it is not known who. `reference` is what they were shown.
    pub(crate) async fn record_for(&mut self, reference: &str, event: &Event) -> Result<()> {
        Entry::for_somebody(reference, event)
            .write(self.connection())
            .await
    }
}

struct Entry<'a> {
    organization: Option<Uuid>,
    /// Whose page this happened in.
    person: Option<Uuid>,
    actor: &'static str,
    /// A membership or an agent, never a person.
    actor_id: Option<Uuid>,
    reference: Option<&'a str>,
    word: Word,
    event: &'a Event,
}

impl<'a> Entry<'a> {
    fn by(actor: Actor, event: &'a Event) -> Self {
        let (actor, actor_id) = match actor {
            Actor::Person(membership) => ("person", Some(membership.as_uuid())),
            Actor::Agent(agent) => ("agent", Some(agent.as_uuid())),
            Actor::Operator => ("operator", None),
            Actor::System => ("system", None),
        };
        Self {
            organization: None,
            person: None,
            actor,
            actor_id,
            reference: None,
            word: Word::default(),
            event,
        }
    }

    fn for_somebody(reference: &'a str, event: &'a Event) -> Self {
        Self {
            actor: "person",
            reference: Some(reference),
            ..Self::by(Actor::System, event)
        }
    }

    async fn write(self, connection: &mut PgConnection) -> Result<()> {
        let (kind, details) = stored(self.event)?;
        sqlx::query(
            "INSERT INTO audit_log
                (id, organization_id, person_id, actor, actor_id, actor_name, reference, kind, details,
                    key_id, plan_id, approval_id)
            VALUES ($1, $2, $3, $4, $5, coalesce(
                (SELECT name FROM memberships WHERE organization_id = $2 AND id = $5),
                (SELECT name FROM agents WHERE organization_id = $2 AND id = $5)
            ), $6, $7, $8, $9, $10, $11)",
        )
        .bind(Uuid::now_v7())
        .bind(self.organization)
        .bind(self.person)
        .bind(self.actor)
        .bind(self.actor_id)
        .bind(self.reference)
        .bind(kind)
        .bind(details)
        .bind(self.word.key.map(KeyId::as_uuid))
        .bind(self.word.plan.map(PlanId::as_uuid))
        .bind(self.word.approval.map(ApprovalId::as_uuid))
        .execute(connection)
        .await?;
        Ok(())
    }
}

/// The kind has a column of its own, to filter by, and the rest is the details.
pub(crate) fn stored(event: &Event) -> Result<(String, Value)> {
    if let Ok(Value::Object(mut details)) = serde_json::to_value(event)
        && let Some(Value::String(kind)) = details.remove("kind")
    {
        return Ok((kind, Value::Object(details)));
    }
    Err(Error::Refused {
        state: "encode".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Acting, Management, Mention, OrganizationId, Permission, Reason};
    use sqlx::{AssertSqlSafe, Executor};
    use time::OffsetDateTime;

    use super::*;
    use crate::testing::{Fixture, begun};

    /// A page is read along an index, also when Postgres never counted the log, or did when it was short.
    #[tokio::test]
    async fn a_page_is_read_alone_whatever_postgres_counted() {
        const ENTRIES: usize = 20_000;
        for (rows, pages, of_indexes) in [(0, 0, 2), (0, 500, 200), (3, 1, 1)] {
            let mut fixture = Fixture::create().await;
            let a = &fixture.a;
            let (by, begin) = (Acting::operator(a.organization), OffsetDateTime::UNIX_EPOCH);
            let fill = format!(
                "INSERT INTO audit_log (id, organization_id, at, kind, actor)
                SELECT gen_random_uuid(), '{}', 'epoch'::timestamptz + n * interval '1 minute',
                    CASE n % 2 WHEN 0 THEN 'app_changed' ELSE 'group_changed' END, 'system'
                FROM generate_series(1, {ENTRIES}) n",
                a.organization
            );
            fixture.database.run(fill).await;
            fixture.count_as(rows, pages, of_indexes).await;
            let all = EntryFilter::default();
            let of_a_kind = EntryFilter {
                kind: Some("app_changed".to_owned()),
                ..all.clone()
            };
            let long_ago = EntryFilter {
                until: Some(begin + time::Duration::minutes(10_000)),
                ..all.clone()
            };
            for (filter, newest) in [
                (all, None),
                (of_a_kind, Some(20_000)),
                (long_ago, Some(9_999)),
            ] {
                let before = fixture.all_read_of("audit_log").await;
                let page = Page {
                    after: None,
                    limit: 50,
                };
                let found = fixture.store.entries(&by, &filter, page).await.unwrap();
                let read = fixture.all_read_of("audit_log").await - before;
                let case = format!("{filter:?}, {rows} rows on {pages} pages: {read}");
                assert_eq!((found.items.len(), found.more), (50, true), "{case}");
                let newest = newest.map(|minutes| begin + time::Duration::minutes(minutes));
                assert!(newest.is_none_or(|at| found.items[0].at == at), "{case}");
                assert!(read < 200, "{case}");
            }
        }
    }

    /// Whatever is asked together is answered as if each entry were looked at, page after page.
    #[tokio::test]
    async fn what_is_asked_together_is_what_fits_all_of_it() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let mut superuser = fixture.database.superuser().await;
        let [app, group, one, other] = [(); 4].map(|()| Uuid::now_v7());
        let seed = fixture.database.value("SELECT random()").await;
        // Some at the same moment, and the same in the other organization.
        let fill = format!(
            "SELECT setseed({seed});
            INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, reference, details)
            SELECT gen_random_uuid(), o, 'epoch'::timestamptz + (n / 3) * interval '1 minute',
                CASE WHEN random() < 0.1 THEN 'key_made' ELSE 'app_changed' END, 'agent',
                CASE WHEN random() < 0.2 THEN '{one}' ELSE '{other}' END::uuid,
                CASE WHEN random() < 0.3 THEN '7KQ2-M4XD' END,
                jsonb_strip_nulls(jsonb_build_object('app', CASE WHEN random() < 0.8 THEN '{app}' END,
                    'group', CASE WHEN random() < 0.3 THEN '{group}' END))
            FROM generate_series(1, 600) n, unnest(ARRAY['{}', '{}']::uuid[]) o",
            a.organization, fixture.b.organization
        );
        superuser.execute(AssertSqlSafe(fill)).await.unwrap();
        let at = |minute| Some(OffsetDateTime::UNIX_EPOCH + time::Duration::minutes(minute));
        let mut answered = 0;
        for asks in 0_u32..64 {
            let asks = |nth: u32| asks & (1 << nth) != 0;
            let filter = EntryFilter {
                about: asks(0).then_some(app),
                also_about: (asks(0) && asks(1)).then_some(group),
                actor: asks(2).then_some(one),
                kind: asks(3).then(|| "key_made".to_owned()),
                reference: asks(4).then(|| "7KQ2-M4XD".to_owned()),
                from: at(20).filter(|_| asks(5)),
                until: at(150),
            };
            let truth: Vec<Uuid> = sqlx::query_scalar(
                "SELECT id FROM hallkeep.audit_log WHERE organization_id = $1
                    AND ($2 IS NULL OR details->>'app' = $2::text)
                    AND ($3 IS NULL OR details->>'group' = $3::text)
                    AND ($4 IS NULL OR actor_id = $4) AND ($5 IS NULL OR kind = $5)
                    AND ($6 IS NULL OR reference = $6) AND ($7 IS NULL OR at >= $7) AND at < $8
                ORDER BY at DESC, id DESC",
            )
            .bind(a.organization.as_uuid())
            .bind(filter.about)
            .bind(filter.also_about)
            .bind(filter.actor)
            .bind(filter.kind.clone())
            .bind(filter.reference.clone())
            .bind(filter.from)
            .bind(filter.until)
            .fetch_all(&mut superuser)
            .await
            .unwrap();
            // One after the other alone, side by side alone, and the second going on for the first.
            for steps in [STEPS, 1, 9] {
                let (mut said, mut after) = (Vec::new(), None);
                while said.len() <= truth.len() {
                    let page = Page { after, limit: 7 };
                    let organization = InOrganization::from(a.organization);
                    let mut tx = fixture.store.begin(organization).await.unwrap();
                    let found = tx.entries_within(steps, &filter, page).await.unwrap();
                    said.extend(found.items.iter().map(|entry| entry.id.as_uuid()));
                    after = found.items.last().map(|entry| entry.id);
                    if !found.more {
                        break;
                    }
                }
                assert_eq!(said, truth, "seed {seed}, {steps} steps, {filter:?}");
            }
            answered += usize::from(!truth.is_empty());
        }
        assert!(answered > 40, "seed {seed}: {answered}");
    }

    /// What somebody who is seldom in a busy app did there is found without reading all that is said of it.
    #[tokio::test]
    async fn the_seldom_is_found_among_the_busy() {
        let [busy, often, seldom] = [(); 3].map(|()| Uuid::now_v7());
        for (rows, pages, of_indexes) in [(0, 0, 2), (0, 500, 200), (3, 1, 1)] {
            let mut fixture = Fixture::create().await;
            let by = Acting::operator(fixture.a.organization);
            // Three things of theirs, long before all the rest.
            let fill = format!(
                "INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, details)
                SELECT gen_random_uuid(), '{}', 'epoch'::timestamptz + n * interval '1 minute',
                    CASE WHEN n < 4 THEN 'key_made' ELSE 'app_opened' END, 'agent',
                    CASE WHEN n < 4 THEN '{seldom}' ELSE '{often}' END::uuid,
                    jsonb_build_object('app', '{busy}')
                FROM generate_series(1, 10000) n",
                fixture.a.organization
            );
            fixture.database.run(fill).await;
            fixture.count_as(rows, pages, of_indexes).await;
            let of_busy = EntryFilter {
                about: Some(busy),
                ..EntryFilter::default()
            };
            let by_them = EntryFilter {
                actor: Some(seldom),
                ..of_busy.clone()
            };
            let of_that_kind = EntryFilter {
                kind: Some("key_made".to_owned()),
                ..of_busy.clone()
            };
            let of_no_such = EntryFilter {
                kind: Some("app_removed".to_owned()),
                ..of_busy
            };
            for (filter, count) in [(by_them, 3), (of_that_kind, 3), (of_no_such, 0)] {
                let page = Page {
                    after: None,
                    limit: 50,
                };
                let before = fixture.all_read_of("audit_log%").await;
                let found = fixture.store.entries(&by, &filter, page).await.unwrap();
                let read = fixture.all_read_of("audit_log%").await - before;
                let case = format!("{filter:?}, {rows} rows on {pages} pages: {read}");
                assert_eq!(found.items.len(), count, "{case}");
                assert!(read < 100, "{case}");
            }
        }
    }

    /// Two things that are both often and never meet are read side by side, each once and nothing beside them.
    #[tokio::test]
    async fn what_is_often_and_never_meets_is_read_once() {
        const EACH: usize = 5000;
        let [app, robot, other] = [(); 3].map(|()| Uuid::now_v7());
        for (rows, pages, of_indexes) in [(0, 0, 2), (0, 500, 200), (3, 1, 1)] {
            let mut fixture = Fixture::create().await;
            let whose = fixture.a.organization;
            // As much again that is neither.
            let fill = format!(
                "INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, details)
                SELECT gen_random_uuid(), '{whose}', 'epoch'::timestamptz + n * interval '1 minute',
                    (ARRAY['app_opened', 'member_changed', 'key_made', 'key_made'])[n % 4 + 1], 'agent',
                    (ARRAY['{other}', '{robot}', '{other}', '{other}'])[n % 4 + 1]::uuid,
                    CASE n % 4 WHEN 0 THEN jsonb_build_object('app', '{app}') ELSE '{{}}' END
                FROM generate_series(1, 4 * {EACH}) n"
            );
            fixture.database.run(fill).await;
            fixture.count_as(rows, pages, of_indexes).await;
            let changed = || Some("member_changed".to_owned());
            let all = EntryFilter::default;
            for (filter, lists) in [
                (
                    EntryFilter {
                        about: Some(app),
                        actor: Some(robot),
                        ..all()
                    },
                    2,
                ),
                (
                    EntryFilter {
                        about: Some(app),
                        actor: Some(robot),
                        kind: changed(),
                        ..all()
                    },
                    2,
                ),
                (
                    EntryFilter {
                        about: Some(app),
                        also_about: Some(robot),
                        ..all()
                    },
                    1,
                ),
                (
                    EntryFilter {
                        actor: Some(robot),
                        kind: Some("app_opened".to_owned()),
                        ..all()
                    },
                    1,
                ),
            ] {
                let page = Page {
                    after: None,
                    limit: 50,
                };
                let before = fixture.all_read_of("audit_log%").await;
                let mut tx = fixture
                    .store
                    .begin(InOrganization::from(whose))
                    .await
                    .unwrap();
                let found = tx.entries_within(100, &filter, page).await.unwrap();
                let case = format!("{filter:?}, {rows} rows on {pages} pages");
                assert_eq!(found.items.len(), 0, "{case}");
                let mut explained = select_entries("EXPLAIN ", whose.as_uuid(), &filter, page, 100);
                let plan = explained.build_query_scalar::<String>();
                let plan = plan.fetch_all(tx.connection()).await.unwrap().join("\n");
                // What was found for the page is put in order in the end.
                assert_eq!(plan.matches("Sort Key").count(), 1, "{case}: {plan}");
                drop(tx);
                let read = fixture.all_read_of("audit_log%").await - before;
                assert!(read < lists * EACH + 500, "{case}: {read}");
            }
        }
    }

    /// Those with nothing old take no transaction each. Whatever Postgres counted, what is young is gone through
    /// once at most for what is nobody's, and not for each organization.
    #[tokio::test]
    async fn only_who_has_something_old_is_gone_through() {
        for (rows, pages, of_indexes) in [(0, 0, 2), (0, 500, 200), (3, 1, 1)] {
            let mut fixture = Fixture::create().await;
            let fill = format!(
                "INSERT INTO organizations (id, name, title)
                    SELECT gen_random_uuid(), 'number-' || n, 'Number' FROM generate_series(1, 250) n;
                INSERT INTO audit_log (id, organization_id, at, kind, actor)
                    SELECT gen_random_uuid(), '{}', now() - n * interval '1 minute', 'young', 'system'
                    FROM generate_series(1, 10000) n;
                INSERT INTO audit_log (id, organization_id, at, kind, actor)
                    SELECT gen_random_uuid(), '{}', now() - interval '5000 days', 'old', 'system'
                    FROM generate_series(1, 3) n",
                fixture.a.organization, fixture.b.organization
            );
            fixture.database.run(fill).await;
            fixture.count_as(rows, pages, of_indexes).await;
            // One for the list, three for what each has, one for what is nobody's. With something old in one
            // it takes two more for its log and one for the rest of it.
            for (removed, transactions, most) in [(3, 8, 50_000), (0, 5, 15_000)] {
                let read = fixture.all_read_of("audit_log").await;
                let before = begun(&fixture.store);
                assert_eq!(fixture.store.remove_old_entries().await, Ok(removed));
                let took = begun(&fixture.store) - before;
                let read = fixture.all_read_of("audit_log").await - read;
                let case = format!("{rows} rows on {pages} pages");
                assert_eq!(took, transactions, "{case}");
                assert!(read < most, "{case}: {read}");
            }
        }
    }

    /// Each of what goes with time is looked for by itself.
    #[tokio::test]
    async fn whatever_is_old_is_found_where_nothing_else_is() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let of = |side: &crate::testing::Side| {
            format!("'{}', '{}'", side.organization, side.member.membership)
        };
        for (table, columns, values) in [
            ("departures", "at, id, report", "gen_random_uuid(), '{}'"),
            ("last_told", "told_at, app_id", "gen_random_uuid()"),
            ("last_told", "not_told_at, app_id", "gen_random_uuid()"),
            (
                "last_opened",
                "at, app_id, name, title",
                "gen_random_uuid(), 'a', 'A'",
            ),
        ] {
            let insert = |side, days| {
                format!(
                    "INSERT INTO {table} (organization_id, membership_id, {columns})
                    VALUES ({}, now() - interval '{days} days', {values});",
                    of(side)
                )
            };
            // The other organization has a young one.
            let fill = format!(
                "SET session_replication_role = replica; DELETE FROM {table}; {} {}",
                insert(a, 5000),
                insert(b, 1)
            );
            fixture.database.run(fill).await;
            fixture.store.remove_old_entries().await.unwrap();
            let left = format!("SELECT string_agg(organization_id::text, ' ') FROM {table}");
            let left = fixture.database.value(left).await;
            assert_eq!(left, b.organization.to_string(), "{table} by {columns}");
        }
    }

    /// When Postgres cannot say who has something old, that is told, and what is old goes all the same.
    #[tokio::test]
    async fn what_is_old_goes_also_when_nobody_can_say_where_it_is() {
        let fixture = Fixture::create().await;
        let fill = "INSERT INTO audit_log (id, organization_id, at, kind, actor)
                SELECT gen_random_uuid(), id, now() - interval '5000 days', 'old', 'system' FROM organizations;
            CREATE FUNCTION fails() RETURNS boolean LANGUAGE plpgsql AS
                $$ BEGIN RAISE EXCEPTION 'broken' USING ERRCODE = '57014'; END $$;
            CREATE POLICY broken ON audit_log AS RESTRICTIVE FOR SELECT
                USING (CASE WHEN scope_purpose() = 'upkeep' THEN fails() ELSE true END)";
        fixture.database.run(fill).await;
        let done = fixture.store.remove_old_entries().await;
        assert_eq!(done, Err(Error::TooLong));
        let old = "SELECT count(*) FROM audit_log WHERE kind = 'old'";
        assert_eq!(fixture.database.value(old).await, "0");
    }

    /// Whatever the log is asked for, Postgres reads as many entries as it answers with, wherever they
    /// are in it.
    #[tokio::test]
    async fn no_question_reads_the_whole_log() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let [often, once, one_actor, nobody] = [(); 4].map(|()| Uuid::now_v7());
        let mut superuser = fixture.database.superuser().await;
        let fill = format!(
            r#"INSERT INTO audit_log (id, organization_id, at, kind, actor, reference, actor_id, details)
            SELECT gen_random_uuid(), '{}', '2026-01-01'::timestamptz + n * interval '1 minute',
                CASE n WHEN 10 THEN 'key_made' ELSE 'app_opened' END, 'agent',
                CASE n WHEN 10 THEN '7KQ2-M4XD' END,
                CASE n WHEN 10 THEN '{one_actor}' ELSE '{often}' END::uuid,
                CASE n WHEN 10 THEN '{{"a": [{{"id": "{once}"}}]}}'
                    ELSE '{{"app": {{"id": "{often}"}}}}' END::jsonb
            FROM generate_series(1, 5000) n;
            ANALYZE audit_log; ANALYZE audit_log_about"#,
            a.organization
        );
        superuser.execute(AssertSqlSafe(fill)).await.unwrap();
        let at = |minute| {
            let begin = OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap();
            Some(begin + time::Duration::minutes(minute))
        };
        let all = EntryFilter::default;
        let kind = |kind: &str| Some(kind.to_owned());
        let page = |after: Option<Uuid>| Page {
            after: after.map(EntryId::from_uuid),
            limit: 10,
        };
        let ask = async |filter: &EntryFilter, page| {
            let mut tx = fixture
                .store
                .begin(InOrganization::from(a.organization))
                .await
                .unwrap();
            tx.follow_the_log().await.unwrap();
            let mut explained = select_entries(
                "EXPLAIN (ANALYZE) ",
                a.organization.as_uuid(),
                filter,
                page,
                STEPS,
            );
            let plan = explained.build_query_scalar::<String>();
            let plan = plan.fetch_all(tx.connection()).await.unwrap().join("\n");
            // What was found for the page may be put in order in the end, and nothing else.
            let sorts = plan.matches("Sort Key").count();
            assert!(!plan.contains("Seq Scan") && sorts <= 1, "{plan}");
            let passed_by = plan.lines().filter(|line| line.contains("Rows Removed"));
            let passed_by =
                passed_by.filter_map(|line| line.rsplit(' ').next()?.parse::<u32>().ok());
            assert!(passed_by.sum::<u32>() < 20, "{plan}");
            tx.entries(filter, page).await.unwrap()
        };
        for (filter, count, first) in [
            (
                EntryFilter {
                    kind: kind("app_opened"),
                    ..all()
                },
                10,
                at(5000),
            ),
            (
                EntryFilter {
                    kind: kind("key_made"),
                    ..all()
                },
                1,
                at(10),
            ),
            (
                EntryFilter {
                    kind: kind("app_removed"),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    actor: Some(often),
                    ..all()
                },
                10,
                at(5000),
            ),
            (
                EntryFilter {
                    actor: Some(one_actor),
                    ..all()
                },
                1,
                at(10),
            ),
            (
                EntryFilter {
                    actor: Some(nobody),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    about: Some(often),
                    ..all()
                },
                10,
                at(5000),
            ),
            (
                EntryFilter {
                    about: Some(once),
                    ..all()
                },
                1,
                at(10),
            ),
            (
                EntryFilter {
                    about: Some(nobody),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    reference: Some("7KQ2-M4XD".to_owned()),
                    ..all()
                },
                1,
                at(10),
            ),
            (
                EntryFilter {
                    reference: Some("7KQ2-M4XE".to_owned()),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    from: at(4998),
                    kind: kind("app_opened"),
                    ..all()
                },
                3,
                at(5000),
            ),
            (
                EntryFilter {
                    from: at(20),
                    until: at(30),
                    ..all()
                },
                10,
                at(29),
            ),
            (
                EntryFilter {
                    from: at(20),
                    until: at(22),
                    ..all()
                },
                2,
                at(21),
            ),
            (
                EntryFilter {
                    about: Some(often),
                    from: at(20),
                    until: at(22),
                    ..all()
                },
                2,
                at(21),
            ),
            (
                EntryFilter {
                    about: Some(once),
                    from: at(11),
                    ..all()
                },
                0,
                None,
            ),
            (
                EntryFilter {
                    about: Some(once),
                    kind: kind("key_made"),
                    actor: Some(one_actor),
                    ..all()
                },
                1,
                at(10),
            ),
        ] {
            let found = ask(&filter, page(None)).await;
            let times: Vec<_> = found.items.iter().map(|entry| entry.at).collect();
            assert_eq!(
                (times.len(), times.first().copied()),
                (count, first),
                "{filter:?}"
            );
            assert!(times.is_sorted_by(|one, next| one > next), "{filter:?}");
        }

        // The next page begins after the last entry of this one, also among those of one moment.
        let same = format!(
            r#"INSERT INTO audit_log (id, organization_id, at, kind, actor, details)
            SELECT gen_random_uuid(), '{}', '2027-01-01', 'app_changed', 'system',
                '{{"app": {{"id": "{nobody}"}}}}' FROM generate_series(1, 25)"#,
            a.organization
        );
        superuser.execute(AssertSqlSafe(same)).await.unwrap();
        for filter in [
            EntryFilter {
                about: Some(nobody),
                ..all()
            },
            EntryFilter {
                kind: kind("app_changed"),
                ..all()
            },
        ] {
            let (mut seen, mut after) = (Vec::new(), None);
            loop {
                let found = ask(&filter, page(after)).await;
                seen.extend(found.items.iter().map(|entry| entry.id.as_uuid()));
                after = seen.last().copied();
                if !found.more {
                    break;
                }
                assert!(seen.len() < 1_000, "the list never ends");
            }
            assert_eq!(seen.len(), 25);
            assert!(seen.is_sorted_by(|one, next| one > next));
        }
    }

    /// What names two things is found by the one that is named less often, whichever is given first.
    #[tokio::test]
    async fn what_names_both_of_two_is_read_by_the_rarer() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let [app, group, person, nobody] = [(); 4].map(|()| Uuid::now_v7());
        let mut superuser = fixture.database.superuser().await;
        // The app in 5,000 entries and the group in as many others, by turns. The person in 50, of which
        // 25 name the app too, five each at one moment.
        let fill = format!(
            r#"INSERT INTO audit_log (id, organization_id, at, kind, actor, details)
            SELECT gen_random_uuid(), '{0}', '2026-01-01'::timestamptz + n * interval '1 minute',
                'app_changed', 'system', jsonb_build_object('one', CASE n % 2 WHEN 0 THEN '{app}' ELSE '{group}' END)
            FROM generate_series(1, 10000) n;
            INSERT INTO audit_log (id, organization_id, at, kind, actor, details)
            SELECT gen_random_uuid(), '{0}', '2026-01-02'::timestamptz + n / 5 * interval '1 day',
                CASE WHEN n % 2 = 0 THEN 'access_given' ELSE 'access_removed' END, 'system',
                jsonb_build_object('one', '{person}', 'other', CASE WHEN n < 25 THEN '{app}' END)
            FROM generate_series(0, 49) n;
            ANALYZE audit_log; ANALYZE audit_log_about"#,
            a.organization
        );
        superuser.execute(AssertSqlSafe(fill)).await.unwrap();
        // All pages of what fits, and how often the busiest part of a question was done.
        let ask = async |filter: &EntryFilter, limit: u16| {
            let (mut seen, mut after, mut most) = (Vec::new(), None, 0);
            for _ in 0..1_000 {
                let page = Page { after, limit };
                let scope = InOrganization::from(a.organization);
                let mut tx = fixture.store.begin(scope).await.unwrap();
                tx.follow_the_log().await.unwrap();
                let whose = a.organization.as_uuid();
                let mut explained =
                    select_entries("EXPLAIN (ANALYZE) ", whose, filter, page, STEPS);
                let plan = explained.build_query_scalar::<String>();
                let plan = plan.fetch_all(tx.connection()).await.unwrap().join("\n");
                assert!(!plan.contains("Seq Scan"), "{plan}");
                let times = plan.split("loops=").skip(1);
                let times = times.filter_map(|at| at.split(')').next()?.parse::<usize>().ok());
                most = most.max(times.max().unwrap());
                let found = tx.entries(filter, page).await.unwrap();
                seen.extend(
                    found
                        .items
                        .iter()
                        .map(|entry| (entry.at, entry.id.as_uuid())),
                );
                after = found.items.last().map(|entry| entry.id);
                if !found.more {
                    assert!(seen.is_sorted_by(|one, next| one > next));
                    return (seen.len(), most);
                }
            }
            panic!("the list never ends");
        };
        let day = |day| {
            let begin = OffsetDateTime::from_unix_timestamp(1_767_225_600).unwrap();
            Some(begin + time::Duration::days(day))
        };
        let both = |one, other| EntryFilter {
            about: Some(one),
            also_about: Some(other),
            ..EntryFilter::default()
        };
        for (one, other) in [(app, person), (person, app)] {
            for limit in [3, 200] {
                let (count, most) = ask(&both(one, other), limit).await;
                assert_eq!(count, 25);
                assert!(most <= 102, "{most} at {limit}");
            }
            let given = EntryFilter {
                kind: Some("access_given".to_owned()),
                ..both(one, other)
            };
            assert_eq!(ask(&given, 3).await.0, 13);
            let lately = EntryFilter {
                from: day(2),
                until: day(4),
                ..both(one, other)
            };
            assert_eq!(ask(&lately, 3).await.0, 10);
            assert_eq!(ask(&both(one, nobody), 3).await, (0, 1));
            assert_eq!(ask(&both(nobody, other), 3).await.0, 0);
            assert_eq!(ask(&both(group, person), 3).await.0, 0);
        }
    }

    #[tokio::test]
    async fn an_entry_says_on_what_word_a_change_was_made() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, key) = crate::manage::tests::agent(store, a, "ops", [9; 32]).await;
        let (plan, approval) = (PlanId::new(), ApprovalId::new());
        let event = Event::PlanApplied {
            plan,
            file: "logins.toml".to_owned(),
        };
        let applied = store.change(&by, Permission::ManageApps, |mut tx, _| {
            let (by, event) = (&by, &event);
            async move {
                tx.word.plan = Some(plan);
                tx.word.approval = Some(approval);
                tx.record(by.actor(), event).await?;
                for _ in 0..2 {
                    tx.record(Actor::System, event).await?;
                }
                tx.write_entries().await?;
                Ok((tx, ()))
            }
        });
        assert_eq!(applied.await, Ok(()));
        let filter = EntryFilter {
            kind: Some("plan_applied".to_owned()),
            ..EntryFilter::default()
        };
        let page = Page {
            after: None,
            limit: 9,
        };
        let entries = store.entries(&by, &filter, page).await.unwrap().items;
        // Each by whoever did it, although a plan writes them together.
        let actors: Vec<_> = entries
            .iter()
            .map(|entry| entry.actor.kind.as_str())
            .collect();
        assert_eq!(actors, ["system", "system", "agent"]);
        let word = Word {
            key: Some(key),
            plan: Some(plan),
            approval: Some(approval),
        };
        assert!(entries.iter().all(|entry| entry.word == word));
    }

    #[tokio::test]
    async fn an_entry_goes_to_the_log_of_its_organization_with_its_change_or_not_at_all() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let event = &Event::AppRefused {
            app: Mention {
                id: a.app,
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            reason: Reason::NoAccess,
            sign_in: None,
        };
        let place = |organization: OrganizationId| Place {
            organization,
            membership: a.member.membership,
        };
        let record = async |organization, fail: bool| {
            let done = fixture
                .store
                .as_person(a.member.person, |mut tx| async move {
                    tx.record(Some(place(organization)), Some("K7Q2"), event)
                        .await?;
                    if fail {
                        return Err(Error::Reference);
                    }
                    Ok((tx, ()))
                });
            done.await
        };
        assert_eq!(record(a.organization, false).await, Ok(()));
        assert_eq!(record(a.organization, true).await, Err(Error::Reference));
        let elsewhere = record(b.organization, false).await;
        assert!(matches!(elsewhere, Err(Error::Refused { .. })));

        let sql = "SELECT string_agg(concat_ws(' ', organization_id, person_id, actor, actor_id,
            actor_name, reference, details), ',') FROM audit_log WHERE kind = 'app_refused'";
        let expected = format!(
            r#"{} {} person {} member K7Q2 {{"app": {{"id": "{}", "name": "wiki", "title": "Wiki"}}, "reason": "no_access"}}"#,
            a.organization,
            a.member.person.as_uuid(),
            a.member.membership,
            a.app
        );
        assert_eq!(fixture.database.value(sql).await, expected);
    }
}
