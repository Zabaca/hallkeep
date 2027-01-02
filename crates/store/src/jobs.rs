//! Work that waits to be done (ticket 11): queued by whoever needs it, and taken by one copy of the
//! program at a time.

use std::collections::{BTreeMap, BTreeSet};

use hallkeep_core::{
    AppId, Doing, Event, GIVEN_UP_AFTER, Job, JobId, Jobs, Line, Mention, Met, NewJob, NotDoneYet,
    OrganizationId, PersonId, SessionId, ToldAt, WaitingLine, Whose, Work, pause_after,
    pause_for_new_after, share_out,
};
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, Row};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::scope::{InOrganization, System, Tx};

/// How long a job that was taken is nobody else's. A copy of the program that stops in the middle
/// holds it up for no longer. Whoever does it takes less, or it is done twice.
const TAKEN_FOR: Duration = Duration::minutes(2);

/// How many sign-ins are ended, or jobs given up, in one transaction. Nothing waits for long behind so
/// many.
const PORTION: i32 = 500;
/// For how long the ends that an app is not told of any more are counted into one entry.
const COUNTED_FOR: Duration = Duration::hours(1);

/// The names of [`Work`], but for the letters that anybody can ask for ([`WAITING_LETTER`]). What a later
/// version queued is left to it.
const KINDS: [&str; 12] = [
    "tell_signed_out",
    "end_sign_ins_to_app",
    "end_sign_ins_of_session",
    "send_mail",
    "send_own_mail",
    "pass_on_asking",
    "tell_who_waits",
    "tell_answer",
    "find_accounts",
    "settle_account",
    "close_account",
    "read_accounts",
];

/// A letter that anybody can ask for, as the indexes have it that they are found by.
const WAITING_LETTER: &str = "j.done_at IS NULL AND j.kind IN ('send_code', 'send_recovery')";
/// How many letters get their turn at once. It is far more than are asked for in a second, and little enough
/// for one statement.
const TURNS_AT_ONCE: i64 = 5000;
/// The turns of letters to people who sign up begin here, so they are behind all others. No other gets as far.
const SIGN_UPS_FROM: i64 = 1 << 40;
/// The four kinds of turns: of letters that were never tried and that were, first for all others and then for people
/// who sign up. `last_turns.tried` says which, and each has its part of the index.
const KINDS_OF_TURNS: [(i32, i64, i64); 4] = [
    (0, 0, SIGN_UPS_FROM),
    (1, 0, SIGN_UPS_FROM),
    (0, SIGN_UPS_FROM, i64::MAX),
    (1, SIGN_UPS_FROM, i64::MAX),
];
/// Held by the copy of the program that gives turns, until it has taken its letters.
const TURNS_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtextextended('turns of letters', 0))";

impl<S> Tx<S> {
    /// Queues work with the change that it follows from. The same work, by its key, waits only
    /// once: what waits already stays as it is.
    pub async fn queue(&mut self, job: &NewJob) -> Result<()> {
        self.queue_from(job, &[]).await
    }

    /// The same for a letter that anybody can ask for, with a hash of where that was: see
    /// [`Jobs::take_letters`].
    pub(crate) async fn queue_from(&mut self, job: &NewJob, asked_from: &[u8]) -> Result<()> {
        let (organization, person) = match job.whose {
            Whose::Organization(id) => (Some(id.as_uuid()), None),
            Whose::Person(id) => (None, Some(id.as_uuid())),
            Whose::Nobody => (None, None),
        };
        let Ok(Value::Object(mut data)) = serde_json::to_value(&job.work) else {
            return Err(Error::Refused {
                state: "encode".to_owned(),
            });
        };
        let kind = data.remove("kind");
        sqlx::query(
            "INSERT INTO jobs (id, organization_id, person_id, kind, app_id, data, key, sealed, came_from)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT DO NOTHING",
        )
        .bind(job.id.as_uuid())
        .bind(organization)
        .bind(person)
        .bind(kind.as_ref().and_then(Value::as_str))
        .bind(job.app.map(AppId::as_uuid))
        .bind(Value::Object(data))
        .bind(&job.key)
        .bind(&job.sealed)
        .bind(asked_from)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

impl Store {
    /// Holds on to a job for as long as whatever is taken now, for work that can take longer. The answer is no when
    /// it is another copy's by now.
    pub async fn hold_job(&self, job: &Job, now: OffsetDateTime) -> Result<bool> {
        self.system(System::Jobs, |mut tx| async move {
            let held = sqlx::query(
                "UPDATE jobs SET next_at = $3 WHERE id = $1 AND attempts = $2 AND done_at IS NULL",
            )
            .bind(job.id.as_uuid())
            .bind(attempts(job))
            .bind(now + TAKEN_FOR)
            .execute(tx.connection())
            .await?;
            Ok((tx, held.rows_affected() == 1))
        })
        .await
    }

    /// Writes down the end of every sign-in of an organization to an app that is over because access
    /// to it was lost, and queues telling the app. See `Work::EndSignInsToApp`.
    pub async fn end_sign_ins_to_app(
        &self,
        organization: OrganizationId,
        app: AppId,
        told: Option<&ToldAt>,
    ) -> Result<()> {
        let mut is_more = true;
        while is_more {
            is_more = self
                .in_one_that_may_have_ended(organization, |mut tx| async move {
                    let is_more = sqlx::query_scalar("SELECT end_sign_ins_to_app($1, $2, $3)")
                        .bind(app.as_uuid())
                        .bind(told.map(Json))
                        .bind(PORTION)
                        .fetch_one(tx.connection())
                        .await?;
                    Ok((tx, is_more))
                })
                .await?;
        }
        Ok(())
    }

    /// Where an app is told by now. None for one that does not want to be told any more.
    pub async fn told_now(&self, known: &ToldAt) -> Result<Option<ToldAt>> {
        self.system(System::Jobs, |mut tx| async move {
            let told: Option<Json<ToldAt>> = sqlx::query_scalar("SELECT told_now($1, $2)")
                .bind(known.app.id.as_uuid())
                .bind(Json(known))
                .fetch_one(tx.connection())
                .await?;
            Ok((tx, told.map(|told| told.0)))
        })
        .await
    }

    /// The same for the sign-ins that were begun with a session that was signed out. See
    /// `Work::EndSignInsOfSession`.
    pub async fn end_sign_ins_of_session(
        &self,
        person: PersonId,
        session: SessionId,
    ) -> Result<()> {
        let mut is_more = true;
        while is_more {
            is_more = self
                .as_person(person, |mut tx| async move {
                    let is_more = sqlx::query_scalar("SELECT end_sign_ins_of_session($1, $2)")
                        .bind(session.as_uuid())
                        .bind(PORTION)
                        .fetch_one(tx.connection())
                        .await?;
                    Ok((tx, is_more))
                })
                .await?;
        }
        Ok(())
    }
}

impl Jobs for Store {
    async fn take_jobs(&self, doing: &Doing, now: OffsetDateTime) -> Result<Vec<Job>> {
        self.system(System::Jobs, |mut tx| async move {
            let waiting = tx.waiting_lines(now).await?;
            let mut lines = share_out(&waiting, doing, now);
            // A last try is no turn of its line's: it says nothing of how long the pause is to be.
            let last_try = waiting.iter().filter(|one| one.is_last_try);
            let last_try: BTreeSet<_> = last_try.map(|one| one.line.name.as_str()).collect();
            let needs_turn =
                |line: &Line| line.is_failing && !last_try.contains(line.name.as_str());
            let failing = lines.iter().filter(|(line, _)| needs_turn(line));
            let failing: Vec<_> = failing.map(|(line, _)| line.name.as_str()).collect();
            let turns = tx.take_turns(&failing, now).await?;
            lines.retain(|(line, _)| !needs_turn(line) || turns.contains(&line.name));
            let rows = tx.take_from(&lines, now).await?;
            let line = |name: &str| {
                let line = lines.iter().find(|(line, _)| line.name == name);
                line.map(|(line, _)| (*line).clone())
            };
            let jobs = tx.read_jobs(&rows, line, now).await?;
            Ok((tx, jobs))
        })
        .await
    }

    async fn take_letters(
        &self,
        new: usize,
        of_sign_ups: usize,
        again: usize,
        now: OffsetDateTime,
    ) -> Result<Vec<Job>> {
        self.system(System::Jobs, |mut tx| async move {
            let rows = tx.take_in_turn(new, of_sign_ups, again, now).await?;
            let line = |name: &str| {
                let kind = name.split(' ').next().unwrap_or_default().to_owned();
                Some(Line {
                    name: name.to_owned(),
                    share: format!("{kind} "),
                    kind,
                    is_failing: false,
                    is_our_mail: true,
                })
            };
            let jobs = tx.read_jobs(&rows, line, now).await?;
            Ok((tx, jobs))
        })
        .await
    }

    async fn letters_done(
        &self,
        done: &[Job],
        links: &[[u8; 32]],
        now: OffsetDateTime,
    ) -> Result<()> {
        let ids: &Vec<_> = &done.iter().map(|job| job.id.as_uuid()).collect();
        let taken: &Vec<_> = &done.iter().map(attempts).collect();
        let lines: &Vec<_> = &done.iter().map(|job| job.line.name.as_str()).collect();
        let links: &Vec<_> = &links.iter().map(|link| link.as_slice()).collect();
        self.system(System::Jobs, |mut tx| async move {
            sqlx::query(
                "UPDATE jobs SET done_at = $3, last_error = NULL
                WHERE id = ANY ($1) AND attempts = ($2::integer[])[array_position($1, id)]
                    AND done_at IS NULL",
            )
            .bind(ids)
            .bind(taken)
            .bind(now)
            .execute(tx.connection())
            .await?;
            sqlx::query("DELETE FROM silent_lines WHERE line = ANY ($1)")
                .bind(lines)
                .execute(tx.connection())
                .await?;
            // Those that the same job sent before end here: whoever asked once has one link that works.
            // They come first, as where a recovery ends all links of a person, or each could wait for the other.
            sqlx::query(
                "UPDATE recovery_links SET used_at = $2 WHERE used_at IS NULL AND token_hash = ANY (ARRAY(
                    SELECT before.token_hash FROM recovery_links sent
                    JOIN recovery_links before ON before.person_id = sent.person_id
                    WHERE sent.token_hash = ANY ($1) AND before.job_id = sent.job_id
                        AND before.token_hash <> sent.token_hash))",
            )
            .bind(links)
            .bind(now)
            .execute(tx.connection())
            .await?;
            sqlx::query("UPDATE recovery_links SET sent_at = $2 WHERE token_hash = ANY ($1)")
                .bind(links)
                .bind(now)
                .execute(tx.connection())
                .await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn job_done(&self, job: &Job, now: OffsetDateTime) -> Result<()> {
        self.system(System::Jobs, |mut tx| async move {
            sqlx::query(
                "UPDATE jobs SET done_at = $3, last_error = NULL
                WHERE id = $1 AND attempts = $2 AND done_at IS NULL",
            )
            .bind(job.id.as_uuid())
            .bind(attempts(job))
            .bind(now)
            .execute(tx.connection())
            .await?;
            tx.note_answer(&job.line).await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn job_failed(
        &self,
        job: &Job,
        met: Met,
        why: &str,
        now: OffsetDateTime,
    ) -> Result<Option<NotDoneYet>> {
        self.system(System::Jobs, |mut tx| async move {
            let mut again_at = job.again_at(met, now);
            if let (Met::Unsure, Some(_), Whose::Organization(id)) = (met, again_at, job.whose) {
                let there = tx.in_one_that_may_have_ended(id).await?;
                let (there, has_room) = there
                    .has_room_for_copy(job.id, self.letters_a_day, now)
                    .await?;
                if !has_room {
                    again_at = None;
                }
                tx = there.enter(System::Jobs).await?;
            }
            let not_done = tx.not_done(job.id, attempts(job), Some(met), why, again_at, now);
            let Some(refused_at) = not_done.await? else {
                return Ok((tx, None));
            };
            let mut lost = Vec::new();
            if let (None, Whose::Organization(own)) = (again_at, job.whose) {
                lost.push(own);
            }
            let (since, failures) = match met {
                Met::Silence | Met::Busy(_) => {
                    let silence = tx.note_silence(&job.line, now).await?;
                    if let Met::Busy(wait) = met {
                        tx.wait_until(&job.line, now + wait).await?;
                        again_at = again_at.map(|at| at.max(now + wait));
                    }
                    let because = "UPDATE silent_lines SET why = $2 WHERE line = $1";
                    let because = sqlx::query(because).bind(&job.line.name).bind(why);
                    because.execute(tx.connection()).await?;
                    if matches!(job.work, Work::ReadAccounts { .. }) {
                        tx.say_why_it_waits(&job.line, why).await?;
                    }
                    again_at = again_at.map(|at| at.max(silence.until));
                    if job.work.is_asked_for_by_anybody() {
                        // These are not taken by their line, which is this one alone.
                        tx.put_off(job.id, again_at).await?;
                    }
                    if job.work.can_be_given_up() {
                        lost.extend(tx.give_up_old(&job.line, why, now).await?);
                    }
                    (silence.since, silence.failures)
                }
                Met::Refusal | Met::Doubt | Met::Never => {
                    tx.note_answer(&job.line).await?;
                    (refused_at.unwrap_or(now), None)
                }
                Met::Unsure | Met::Gone => {
                    tx.note_answer(&job.line).await?;
                    (now, None)
                }
            };
            if let Work::TellSignedOut(end) = &job.work {
                for (organization, count) in counts(&lost, end.told.owner) {
                    let lost = Lost {
                        job: job.id,
                        app: &end.told.app,
                        why,
                        since,
                        count,
                    };
                    let organization = OrganizationId::from_uuid(organization);
                    let mut there = tx.in_one_that_may_have_ended(organization).await?;
                    there.count_lost(&lost, now).await?;
                    tx = there.enter(System::Jobs).await?;
                }
                // The second silence in a row is the first that is no accident.
                if failures == Some(2) {
                    let event = Event::SignOutNotTold {
                        app: end.told.app.clone(),
                        why: why.to_owned(),
                        since,
                        given_up: 0,
                    };
                    let mut there = tx.in_one_that_may_have_ended(end.told.owner).await?;
                    there.record_own(&job.id.to_string(), &event).await?;
                    tx = there.enter(System::Jobs).await?;
                }
            }
            Ok((tx, Some(NotDoneYet { again_at, since })))
        })
        .await
    }

    async fn note_given_up(&self, now: OffsetDateTime) -> Result<()> {
        // One limit for what is found and for what is written down, or one could hide what is wrong with
        // the other. What is more than a portion is for the next time, seconds later.
        let begun_by = now - COUNTED_FOR;
        self.system(System::Jobs, |mut tx| async move {
            for (organization, app) in tx.counted(begun_by).await? {
                let mut there = tx.in_one_that_may_have_ended(organization).await?;
                there.note_lost(app, begun_by).await?;
                tx = there.enter(System::Jobs).await?;
            }
            Ok((tx, ()))
        })
        .await
    }
}

/// What is known of a line whose place was silent.
struct Silence {
    since: OffsetDateTime,
    /// How often in a row that was found. None when it is not counted: of several that were under way
    /// at once, only one is.
    failures: Option<u32>,
    /// Nothing that was tried is taken from the line before this.
    until: OffsetDateTime,
}

/// By this it is seen whether another copy has taken it since.
pub(crate) fn attempts(job: &Job) -> i32 {
    i32::try_from(job.attempts).unwrap_or(i32::MAX)
}

impl Tx<System> {
    /// The lines in which something can be done now. It goes from each line to the next in each kind, and
    /// reads one job of each, however many wait. That is the one that would be taken: what was never tried is before
    /// all else.
    async fn waiting_lines(&mut self, now: OffsetDateTime) -> Result<Vec<WaitingLine>> {
        // The names of a kind's lines lie between these. They are put together here, because behind the walls
        // Postgres reads an index only for a comparison that it knows to tell nothing of hidden rows.
        let before = KINDS.map(|kind| format!("{kind} "));
        let behind = KINDS.map(|kind| format!("{kind}!"));
        self.follow_indexes().await?;
        let rows = sqlx::query(
            "WITH RECURSIVE lines AS (
                SELECT own.behind, (SELECT j.line FROM jobs j WHERE j.done_at IS NULL
                    AND j.line > own.before AND j.line < own.behind
                    ORDER BY j.line LIMIT 1) AS line
                FROM unnest($2::text[], $4::text[]) AS own (before, behind)
                UNION ALL
                SELECT lines.behind, (SELECT j.line FROM jobs j WHERE j.done_at IS NULL
                    AND j.line > lines.line AND j.line < lines.behind
                    ORDER BY j.line LIMIT 1)
                FROM lines WHERE lines.line IS NOT NULL)
            SELECT lines.line, first.kind, first.share, first.next_at, s.line IS NOT NULL AS failing,
                first.kind IN ('send_mail', 'tell_answer')
                    OR first.kind = 'tell_who_waits' AND NOT EXISTS (
                    SELECT FROM mail_settings m WHERE m.organization_id = first.organization_id)
                    AS is_our_mail,
                first.tried = 0 AND coalesce(s.new_at > $1, false) AS is_last_try
            FROM lines
            CROSS JOIN LATERAL (
                SELECT due.* FROM (VALUES (0), (1)) AS own (tried)
                CROSS JOIN LATERAL (
                    SELECT j.kind, j.share, j.organization_id, j.next_at, j.tried, j.created_at
                    FROM jobs j
                    WHERE j.done_at IS NULL AND j.line = lines.line AND j.tried = own.tried
                        AND j.next_at <= $1
                    ORDER BY j.next_at, j.id LIMIT 1) due
                LIMIT 1) first
            LEFT JOIN silent_lines s ON s.line = lines.line
            WHERE s.line IS NULL OR s.next_at <= $1
                OR (first.tried = 0 AND (s.new_at <= $1 OR first.created_at <= $3))",
        )
        .bind(now)
        .bind(before.as_slice())
        .bind(now - GIVEN_UP_AFTER)
        .bind(behind.as_slice())
        .fetch_all(self.connection())
        .await?;
        let waiting = |row: &PgRow| {
            Ok(WaitingLine {
                line: Line {
                    name: row.try_get("line")?,
                    kind: row.try_get("kind")?,
                    share: row.try_get("share")?,
                    is_failing: row.try_get("failing")?,
                    is_our_mail: row.try_get("is_our_mail")?,
                },
                since: row.try_get("next_at")?,
                is_last_try: row.try_get("is_last_try")?,
            })
        };
        rows.iter().map(waiting).collect()
    }

    /// Which of these lines, that were silent the last time, are this copy's to try. Nobody else does until
    /// it has said what came of it, or for as long as a job can be taken.
    async fn take_turns(&mut self, lines: &[&str], now: OffsetDateTime) -> Result<Vec<String>> {
        let turns = sqlx::query_scalar(
            "UPDATE silent_lines SET next_at = $2 + $3, new_at = $2 + $3, trying = true
            WHERE line = ANY (ARRAY(
                SELECT line FROM silent_lines WHERE line = ANY($1) AND new_at <= $2
                ORDER BY line FOR UPDATE SKIP LOCKED))
            RETURNING line",
        )
        .bind(lines)
        .bind(now)
        .bind(TAKEN_FOR)
        .fetch_all(self.connection())
        .await?;
        Ok(turns)
    }

    /// Takes as many jobs from each line as is said beside it. One that another copy takes at this
    /// moment is passed over, so nobody waits, and one gets it.
    async fn take_from(
        &mut self,
        lines: &[(&Line, usize)],
        now: OffsetDateTime,
    ) -> Result<Vec<PgRow>> {
        let names: Vec<_> = lines.iter().map(|(line, _)| line.name.as_str()).collect();
        let places = lines.iter().map(|(_, places)| i64::try_from(*places));
        let places: Vec<_> = places.map(|places| places.unwrap_or(i64::MAX)).collect();
        // There is an array here and no join for the same reason as in `follow_indexes`.
        self.follow_indexes().await?;
        let rows = sqlx::query(
            "UPDATE jobs SET attempts = attempts + 1, next_at = $1 + $4 WHERE id = ANY (ARRAY(
                SELECT due.id FROM unnest($2::text[], $3::bigint[]) AS own (line, places)
                CROSS JOIN LATERAL (
                    SELECT one.id FROM (VALUES (0), (1)) AS which (tried)
                    CROSS JOIN LATERAL (SELECT j.id FROM jobs j
                        WHERE j.done_at IS NULL AND j.line = own.line AND j.tried = which.tried
                            AND j.next_at <= $1
                        ORDER BY j.next_at, j.id LIMIT own.places
                        FOR NO KEY UPDATE SKIP LOCKED) one
                    LIMIT own.places) due))
            RETURNING id, organization_id, person_id, kind, app_id, data, sealed, attempts,
                refusals, unsure, created_at, line",
        )
        .bind(now)
        .bind(names)
        .bind(places)
        .bind(TAKEN_FOR)
        .fetch_all(self.connection())
        .await?;
        Ok(rows)
    }

    /// Takes so many letters that anybody can ask for: see [`Jobs::take_letters`].
    async fn take_in_turn(
        &mut self,
        new: usize,
        of_sign_ups: usize,
        again: usize,
        now: OffsetDateTime,
    ) -> Result<Vec<PgRow>> {
        self.follow_indexes().await?;
        self.give_turns(now).await?;
        // A copy of an older version takes them by their line, so one with a turn can be on its way.
        let sql = format!(
            "UPDATE jobs SET attempts = attempts + 1, next_at = $1 + $3, turn = NULL
            WHERE id = ANY (ARRAY(
                SELECT j.id FROM jobs j
                WHERE {WAITING_LETTER} AND j.turn IS NOT NULL AND j.tried = $4 AND j.next_at <= $1
                    AND j.turn >= $5 AND j.turn < $6
                ORDER BY j.turn, j.next_at, j.id LIMIT $2 FOR NO KEY UPDATE SKIP LOCKED))
            RETURNING id, organization_id, person_id, kind, app_id, data, sealed, attempts,
                refusals, unsure, created_at, line"
        );
        let mut rows = Vec::new();
        let [others, others_again, sign_ups, sign_ups_again] = KINDS_OF_TURNS;
        let all = new.saturating_add(again);
        for ((tried, from, until), most) in [
            (others, new.saturating_sub(of_sign_ups)),
            (sign_ups, new),
            // What nobody who signs up has taken.
            (others, new),
            (others_again, all),
            (sign_ups_again, all),
        ] {
            let left = most.saturating_sub(rows.len());
            if left == 0 {
                continue;
            }
            let taken = sqlx::query(AssertSqlSafe(sql.clone()))
                .bind(now)
                .bind(i64::try_from(left).unwrap_or(i64::MAX))
                .bind(TAKEN_FOR)
                .bind(tried)
                .bind(from)
                .bind(until);
            rows.extend(taken.fetch_all(self.connection()).await?);
        }
        // One that nobody answered the last time is being tried, so that its next pause is longer.
        let lines = rows.iter().map(|row| row.try_get("line"));
        let lines = lines.collect::<Result<Vec<String>, _>>()?;
        sqlx::query("UPDATE silent_lines SET trying = true WHERE line = ANY ($1)")
            .bind(lines)
            .execute(self.connection())
            .await?;
        Ok(rows)
    }

    /// Gives a turn to each letter whose time has come: the one after the last that the same place was given,
    /// and none before the turn that goes out now. So whoever comes later waits for one letter of each other
    /// place at most. It is done here and not where a letter is asked for: there it would be one thing more
    /// that takes its time, and many asks at once would get the same turn.
    async fn give_turns(&mut self, now: OffsetDateTime) -> Result<()> {
        // Postgres takes what comes out of a step for a row or two, and would go through all of it for each.
        sqlx::query("SELECT set_config('enable_nestloop', 'off', true)")
            .execute(self.connection())
            .await?;
        sqlx::query(TURNS_LOCK).execute(self.connection()).await?;
        let (tried, from): (Vec<_>, Vec<_>) =
            KINDS_OF_TURNS.iter().map(|one| (one.0, one.1)).unzip();
        let until: Vec<_> = KINDS_OF_TURNS.iter().map(|one| one.2).collect();
        // What is left of each kind of turns when nothing waits is over as well.
        let first = format!(
            "SELECT (SELECT j.turn FROM jobs j
                WHERE {WAITING_LETTER} AND j.turn IS NOT NULL AND j.tried = own.tried
                    AND j.turn >= own.since AND j.turn < own.until
                ORDER BY j.turn LIMIT 1)
            FROM unnest($1::integer[], $2::bigint[], $3::bigint[]) WITH ORDINALITY
                AS own (tried, since, until, kind) ORDER BY own.kind"
        );
        let first: Vec<Option<i64>> = sqlx::query_scalar(AssertSqlSafe(first))
            .bind(&tried)
            .bind(&from)
            .bind(&until)
            .fetch_all(self.connection())
            .await?;
        sqlx::query(
            "DELETE FROM last_turns WHERE turn < coalesce(($1::bigint[])[tried + 1], turn + 1)",
        )
        .bind(&first)
        .execute(self.connection())
        .await?;
        let give = format!(
            "WITH new AS MATERIALIZED (
                SELECT j.id, j.came_from, j.next_at,
                    j.tried + CASE WHEN j.data @> '{{\"signs_up\": true}}' THEN 2 ELSE 0 END AS kind FROM jobs j
                WHERE {WAITING_LETTER} AND j.turn IS NULL AND j.next_at <= $1
                ORDER BY j.next_at, j.id LIMIT $3 FOR NO KEY UPDATE SKIP LOCKED),
            given AS MATERIALIZED (
                SELECT new.id, new.kind, new.came_from,
                    greatest(last.turn + 1, ($2::bigint[])[new.kind + 1], ($4::bigint[])[new.kind + 1] + 1) - 1
                        + row_number() OVER (
                            PARTITION BY new.kind, new.came_from ORDER BY new.next_at, new.id) AS turn
                FROM new LEFT JOIN last_turns last
                    ON last.tried = new.kind AND last.came_from = new.came_from),
            kept AS (
                INSERT INTO last_turns (tried, came_from, turn)
                SELECT kind, came_from, max(turn) FROM given GROUP BY kind, came_from
                ON CONFLICT (tried, came_from) DO UPDATE SET turn = excluded.turn)
            UPDATE jobs SET turn = given.turn FROM given
            WHERE jobs.id = given.id AND jobs.id = ANY (ARRAY(SELECT id FROM given))"
        );
        sqlx::query(AssertSqlSafe(give))
            .bind(now)
            .bind(&first)
            .bind(TURNS_AT_ONCE)
            .bind(&from)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// What was taken. One that this version cannot read is given up.
    async fn read_jobs(
        &mut self,
        rows: &[PgRow],
        line: impl Fn(&str) -> Option<Line>,
        now: OffsetDateTime,
    ) -> Result<Vec<Job>> {
        let mut jobs = Vec::with_capacity(rows.len());
        for row in rows {
            let id = JobId::from_uuid(row.try_get("id")?);
            if let (Some(work), Some(line)) = (work(row)?, line(row.try_get("line")?)) {
                jobs.push(job(row, id, work, line)?);
                continue;
            }
            let unreadable = "What there is to do cannot be read.";
            tracing::error!(
                code = "job_unreadable",
                job = %id.as_uuid(),
                "Work that waited cannot be read, so it is given up. Run the version of Hallkeep that queued it, or a later one."
            );
            self.not_done(id, row.try_get("attempts")?, None, unreadable, None, now)
                .await?;
        }
        Ok(jobs)
    }

    async fn put_off(&mut self, id: JobId, until: Option<OffsetDateTime>) -> Result<()> {
        sqlx::query("UPDATE jobs SET next_at = coalesce($2, next_at) WHERE id = $1")
            .bind(id.as_uuid())
            .bind(until)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Without a time to try it again, it is given up. Says since when it is refused, if it is, and
    /// nothing when another copy of the program has taken it since.
    async fn not_done(
        &mut self,
        id: JobId,
        attempts: i32,
        met: Option<Met>,
        why: &str,
        again_at: Option<OffsetDateTime>,
        now: OffsetDateTime,
    ) -> Result<Option<Option<OffsetDateTime>>> {
        let refused_at = sqlx::query_scalar(
            "UPDATE jobs SET next_at = coalesce($3, next_at), last_error = $4,
                done_at = CASE WHEN $3 IS NULL THEN $5 END,
                refused_at = CASE WHEN $6 OR $8 THEN coalesce(refused_at, $5) ELSE refused_at END,
                refusals = refusals + $6::integer, unsure = unsure + $7::integer
            WHERE id = $1 AND attempts = $2 AND done_at IS NULL
            RETURNING refused_at",
        )
        .bind(id.as_uuid())
        .bind(attempts)
        .bind(again_at)
        .bind(why)
        .bind(now)
        .bind(matches!(met, Some(Met::Refusal | Met::Never)))
        .bind(met == Some(Met::Unsure))
        .bind(met == Some(Met::Doubt))
        .fetch_optional(self.connection())
        .await?;
        Ok(refused_at)
    }

    /// Somebody is there, whoever asked and whatever they said, so nothing in the line has to wait.
    async fn note_answer(&mut self, line: &Line) -> Result<()> {
        sqlx::query("DELETE FROM silent_lines WHERE line = $1")
            .bind(&line.name)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Has the whole line wait.
    async fn note_silence(&mut self, line: &Line, now: OffsetDateTime) -> Result<Silence> {
        let until = now + pause_after(1);
        let first = sqlx::query(
            "INSERT INTO silent_lines (line, since, next_at, new_at) VALUES ($1, $2, $3, $4)
            ON CONFLICT DO NOTHING",
        )
        .bind(&line.name)
        .bind(now)
        .bind(until)
        .bind(now + pause_for_new_after(1))
        .execute(self.connection())
        .await?;
        if first.rows_affected() == 1 {
            return Ok(Silence {
                since: now,
                failures: Some(1),
                until,
            });
        }
        let row: Option<(OffsetDateTime, i32, bool, OffsetDateTime)> = sqlx::query_as(
            "SELECT since, failures, trying, next_at FROM silent_lines WHERE line = $1 FOR UPDATE",
        )
        .bind(&line.name)
        .fetch_optional(self.connection())
        .await?;
        // Somebody may have answered since.
        let Some((since, failures, trying, until)) = row else {
            return Ok(Silence {
                since: now,
                failures: None,
                until: now,
            });
        };
        if !trying {
            return Ok(Silence {
                since,
                failures: None,
                until,
            });
        }
        let failures = failures.saturating_add(1);
        let until = now + pause_after(failures.unsigned_abs());
        sqlx::query(
            "UPDATE silent_lines SET failures = $2, next_at = $3, new_at = $4, trying = false
            WHERE line = $1",
        )
        .bind(&line.name)
        .bind(failures)
        .bind(until)
        .bind(now + pause_for_new_after(failures.unsigned_abs()))
        .execute(self.connection())
        .await?;
        Ok(Silence {
            since,
            failures: Some(failures.unsigned_abs()),
            until,
        })
    }

    /// A look that somebody asked for waits for the same app as that of the night, and one of the two is tried for both. So
    /// whoever reads about theirs reads why that one came to nothing.
    ///
    /// Where the asked one is failing at this very moment it is passed over, since that says why by itself, and the two would
    /// wait for each other: each holds its own job and wants the line next.
    async fn say_why_it_waits(&mut self, line: &Line, why: &str) -> Result<()> {
        sqlx::query(
            "UPDATE jobs SET last_error = $2 WHERE id = ANY (ARRAY(
                SELECT id FROM jobs WHERE line = $1 AND key = line AND done_at IS NULL
                    AND attempts > 0 FOR NO KEY UPDATE SKIP LOCKED))",
        )
        .bind(&line.name)
        .bind(why)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Brings the next try forward of the look at an app's accounts that somebody asked for and that waits for it. It is
    /// one try and no more: how often it failed stays, so what it waits after that is as long as before. What the app
    /// asked for stays too.
    ///
    /// After a silence only the line waits, and what was never tried waits no longer than a minute, or for as long as the app
    /// asked for (`new_at`). So this goes by that. What failed by itself is brought forward once a minute.
    pub(crate) async fn try_look_soon(&mut self, app: AppId) -> Result<()> {
        // One whose time is near can be under way, and is left alone.
        // Whether it was tried is told by `attempts`, since an ask takes its `last_error` away.
        let look: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id, line FROM jobs WHERE line = 'read_accounts ' || $1::uuid AND key = line
                AND done_at IS NULL AND attempts > 0
                AND (next_at <= now() OR next_at > now() + $2)
                AND coalesce((data ->> 'asked_again')::float8 <= extract(epoch FROM now() - $3), true)
            FOR NO KEY UPDATE",
        )
        .bind(app.as_uuid())
        .bind(TAKEN_FOR + Duration::MINUTE)
        .bind(pause_for_new_after(u32::MAX))
        .fetch_optional(self.connection())
        .await?;
        let Some((id, line)) = look else {
            return Ok(());
        };
        sqlx::query(
            "WITH line AS (
                UPDATE silent_lines SET next_at = least(next_at, new_at) WHERE line = $2 RETURNING new_at)
            UPDATE jobs SET next_at = least(next_at, now()),
                last_error = CASE WHEN EXISTS (SELECT FROM line WHERE new_at > now() + $3) THEN last_error END,
                data = data || jsonb_build_object('asked_again', extract(epoch FROM now()))
            WHERE id = $1",
        )
        .bind(id)
        .bind(line)
        .bind(pause_for_new_after(u32::MAX))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The whole line waits at least until then.
    async fn wait_until(&mut self, line: &Line, until: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "UPDATE silent_lines SET next_at = greatest(next_at, $2), new_at = greatest(new_at, $2)
            WHERE line = $1",
        )
        .bind(&line.name)
        .bind(until)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Gives up what waits in a line where nobody answers, is too old and was tried before: each would
    /// only find that out by itself, one after another. Says whose each was.
    async fn give_up_old(
        &mut self,
        line: &Line,
        why: &str,
        now: OffsetDateTime,
    ) -> Result<Vec<OrganizationId>> {
        let whose: Vec<Option<Uuid>> = sqlx::query_scalar(
            "UPDATE jobs SET done_at = $2, last_error = $3 WHERE id = ANY (ARRAY(
                SELECT id FROM jobs WHERE line = $1 AND done_at IS NULL AND created_at <= $4
                    AND tried = 1 AND next_at <= $2
                ORDER BY next_at, id LIMIT $5 FOR NO KEY UPDATE SKIP LOCKED))
            RETURNING organization_id",
        )
        .bind(&line.name)
        .bind(now)
        .bind(why)
        .bind(now - GIVEN_UP_AFTER)
        .bind(PORTION)
        .fetch_all(self.connection())
        .await?;
        let whose = whose.into_iter().flatten();
        Ok(whose.map(OrganizationId::from_uuid).collect())
    }

    /// Which organizations have a count that was begun by then, and for which app.
    async fn counted(&mut self, begun_by: OffsetDateTime) -> Result<Vec<(OrganizationId, AppId)>> {
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT organization_id, app_id FROM not_told WHERE given_up_at <= $1
            ORDER BY organization_id, app_id LIMIT $2",
        )
        .bind(begun_by)
        .bind(PORTION)
        .fetch_all(self.connection())
        .await?;
        let row = |(id, app)| (OrganizationId::from_uuid(id), AppId::from_uuid(app));
        Ok(rows.into_iter().map(row).collect())
    }
}

/// Ends that an app is not told of any more.
struct Lost<'a> {
    /// Of the first of them.
    job: JobId,
    app: &'a Mention<AppId>,
    why: &'a str,
    since: OffsetDateTime,
    count: i32,
}

impl Tx<InOrganization> {
    async fn count_lost(&mut self, lost: &Lost<'_>, now: OffsetDateTime) -> Result<()> {
        sqlx::query(
            "INSERT INTO not_told AS n
                (organization_id, app_id, app, job_id, why, since, given_up_at, count)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            ON CONFLICT (organization_id, app_id) DO UPDATE SET count = n.count + EXCLUDED.count",
        )
        .bind(self.organization())
        .bind(lost.app.id.as_uuid())
        .bind(Json(lost.app))
        .bind(lost.job.as_uuid())
        .bind(lost.why)
        .bind(lost.since)
        .bind(now)
        .bind(lost.count)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Writes a count down, unless another copy of the program just did.
    async fn note_lost(&mut self, app: AppId, begun_by: OffsetDateTime) -> Result<()> {
        let row = sqlx::query(
            "DELETE FROM not_told WHERE organization_id = $1 AND app_id = $2 AND given_up_at <= $3
            RETURNING app, job_id, why, since, count",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(begun_by)
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else {
            return Ok(());
        };
        let app: Json<Mention<AppId>> = row.try_get("app")?;
        let event = Event::SignOutNotTold {
            app: app.0,
            why: row.try_get("why")?,
            since: row.try_get("since")?,
            given_up: row.try_get::<i32, _>("count")?.unsigned_abs(),
        };
        let first = JobId::from_uuid(row.try_get("job_id")?);
        self.record_own(&first.to_string(), &event).await
    }
}

/// How many each organization lost, in an order that is the same for all that count, so that no two wait
/// for each other. The one that the app belongs to has the count of all.
fn counts(lost: &[OrganizationId], owner: OrganizationId) -> BTreeMap<Uuid, i32> {
    let mut counts = BTreeMap::new();
    if lost.is_empty() {
        return counts;
    }
    for organization in lost {
        *counts.entry(organization.as_uuid()).or_insert(0) += 1;
    }
    let all = i32::try_from(lost.len()).unwrap_or(i32::MAX);
    counts.insert(owner.as_uuid(), all);
    counts
}

/// None when this version cannot read it.
fn work(row: &PgRow) -> Result<Option<Work>, sqlx::Error> {
    let mut data: Value = row.try_get("data")?;
    let kind: String = row.try_get("kind")?;
    if let Value::Object(data) = &mut data {
        data.insert("kind".to_owned(), kind.into());
    }
    Ok(serde_json::from_value(data).ok())
}

fn job(row: &PgRow, id: JobId, work: Work, line: Line) -> Result<Job, sqlx::Error> {
    let attempts: i32 = row.try_get("attempts")?;
    let whose = match (row.try_get("organization_id")?, row.try_get("person_id")?) {
        (Some(id), _) => Whose::Organization(OrganizationId::from_uuid(id)),
        (None, Some(id)) => Whose::Person(PersonId::from_uuid(id)),
        (None, None) => Whose::Nobody,
    };
    Ok(Job {
        id,
        whose,
        app: row.try_get::<Option<_>, _>("app_id")?.map(AppId::from_uuid),
        work,
        sealed: row.try_get("sealed")?,
        attempts: attempts.unsigned_abs(),
        refusals: row.try_get::<i32, _>("refusals")?.unsigned_abs(),
        unsure: row.try_get::<i32, _>("unsure")?.unsigned_abs(),
        created_at: row.try_get("created_at")?,
        line,
    })
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use hallkeep_core::{ASKED_AGAIN_AFTER, AskedId, CameFrom, Means, MembershipId, SignedOut};

    use super::*;
    use hallkeep_core::{Acting, Management, Ref};

    use crate::testing::Fixture;
    use crate::tries::site;

    /// Work waits from when the database says it was queued, and its clock can be a little ahead.
    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc() + Duration::seconds(5)
    }

    fn nothing() -> Doing {
        Doing::default()
    }

    fn doing(jobs: &[Job]) -> Doing {
        let mut doing = nothing();
        for job in jobs {
            doing.begins(&job.line, now());
        }
        doing
    }

    /// The database keeps no nanoseconds.
    fn is_at(one: OffsetDateTime, other: OffsetDateTime) -> bool {
        (one - other).abs() < Duration::MILLISECOND
    }

    fn told_at(app: AppId, owner: OrganizationId) -> ToldAt {
        ToldAt {
            app: Mention {
                id: app,
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            },
            owner,
            address: "https://wiki.example.com/ended".to_owned(),
            client_id: "wiki-1".to_owned(),
        }
    }

    fn tell(app: AppId, owner: OrganizationId) -> Work {
        Work::TellSignedOut(SignedOut {
            told: told_at(app, owner),
            subject: Uuid::from_u128(7).to_string(),
            sign_in: Uuid::from_u128(8),
        })
    }

    async fn queue(fixture: &Fixture, own: OrganizationId, job: &NewJob) -> Result<()> {
        let mut tx = fixture.store.begin(InOrganization::from(own)).await?;
        tx.queue(job).await?;
        tx.commit().await
    }

    fn new(whose: OrganizationId, app: Option<AppId>, key: &str, work: Work) -> NewJob {
        NewJob {
            id: JobId::new(),
            whose: Whose::Organization(whose),
            app,
            key: key.to_owned(),
            work,
            sealed: None,
        }
    }

    /// Queues telling an app of the end of a sign-in of someone in `whose`.
    async fn queue_telling(
        fixture: &Fixture,
        whose: OrganizationId,
        (app, owner): (AppId, OrganizationId),
        key: &str,
    ) -> JobId {
        let job = new(whose, Some(app), key, tell(app, owner));
        queue(fixture, whose, &job).await.unwrap();
        job.id
    }

    /// As many apps of `owner` as `apps`, each with as many ends that it has to be told of as `each`.
    async fn queue_many(fixture: &Fixture, owner: OrganizationId, apps: usize, each: usize) {
        let data = serde_json::to_value(tell(AppId::new(), owner)).unwrap();
        fixture
            .database
            .run(format!(
                "INSERT INTO jobs (id, organization_id, kind, app_id, data, key)
                SELECT gen_random_uuid(), '{}', 'tell_signed_out', app, '{data}'::jsonb - 'kind',
                    app || ' ' || number
                FROM (SELECT gen_random_uuid() AS app FROM generate_series(1, {apps})) apps,
                    generate_series(1, {each}) AS number",
                owner.as_uuid()
            ))
            .await;
    }

    #[tokio::test]
    async fn the_same_work_waits_once_and_never_for_another_organization() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let work = tell(a.app, a.organization);
        let told = || new(a.organization, Some(a.app), "told", work.clone());
        assert_eq!(queue(&fixture, a.organization, &told()).await, Ok(()));
        assert_eq!(queue(&fixture, a.organization, &told()).await, Ok(()));
        let other = queue(&fixture, b.organization, &told()).await;
        assert!(matches!(other, Err(Error::Refused { .. })), "{other:?}");
        // It is all there after the app has gone.
        let removed = format!("DELETE FROM apps WHERE id = '{}'", a.app);
        fixture.database.run(removed).await;
        let jobs = fixture.store.take_jobs(&nothing(), now()).await.unwrap();
        let jobs: Vec<_> = jobs.iter().filter(|job| job.work == work).collect();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].app, Some(a.app));
        assert_eq!(jobs[0].whose, Whose::Organization(a.organization));
        assert_eq!((jobs[0].attempts, &jobs[0].sealed), (1, &None));
    }

    #[tokio::test]
    async fn of_several_copies_at_once_one_gets_each_job() {
        let fixture = Fixture::create().await;
        queue_many(&fixture, fixture.a.organization, 1, 40).await;
        queue_many(&fixture, fixture.b.organization, 1, 1).await;
        let mut taken = BTreeSet::new();
        let mut count = 0;
        loop {
            let nothing = nothing();
            let take = || fixture.store.take_jobs(&nothing, now());
            let (one, two, three, four) = tokio::join!(take(), take(), take(), take());
            let round: Vec<_> = [one, two, three, four]
                .into_iter()
                .flat_map(Result::unwrap)
                .collect();
            if round.is_empty() {
                break;
            }
            count += round.len();
            assert!(count < 1_000, "the same are given again and again");
            taken.extend(round.iter().map(|job| job.id.as_uuid()));
        }
        // What this version does not know, the fixture's, is left alone.
        assert_eq!((count, taken.len()), (41, 41));
    }

    #[tokio::test]
    async fn silent_apps_of_one_organization_hold_up_no_other_and_no_other_work() {
        for (apps, each) in [(40, 8), (100, 20)] {
            let fixture = Fixture::create().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            queue_many(&fixture, a.organization, apps, each).await;
            // None of these ever answers.
            let silent = store.take_jobs(&nothing(), now()).await.unwrap();
            assert_eq!(silent.len(), 8);
            let doing = doing(&silent);
            assert!(store.take_jobs(&doing, now()).await.unwrap().is_empty());

            let mine =
                queue_telling(&fixture, b.organization, (b.app, b.organization), "one").await;
            let letter = new(a.organization, None, "letter", Work::SendMail);
            queue(&fixture, a.organization, &letter).await.unwrap();
            let next = store.take_jobs(&doing, now()).await.unwrap();
            let next: BTreeSet<_> = next.iter().map(|job| job.id.as_uuid()).collect();
            assert_eq!(next, BTreeSet::from([mine.as_uuid(), letter.id.as_uuid()]));

            // Also when they have failed, and their turn comes again.
            for job in &silent {
                store
                    .job_failed(job, Met::Silence, "It is silent.", now())
                    .await
                    .unwrap();
            }
            let later = now() + pause_after(1);
            let mine =
                queue_telling(&fixture, b.organization, (b.app, b.organization), "two").await;
            let next = store.take_jobs(&nothing(), later).await.unwrap();
            assert!(next.iter().any(|job| job.id == mine), "{apps} apps");
        }
    }

    #[tokio::test]
    async fn each_place_is_a_line_of_its_own() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        for side in [&fixture.a, &fixture.b] {
            for number in 0..6 {
                let job = new(
                    side.organization,
                    None,
                    &format!("mail {number}"),
                    Work::SendMail,
                );
                queue(&fixture, side.organization, &job).await.unwrap();
                let told = (side.app, side.organization);
                queue_telling(&fixture, side.organization, told, &format!("told {number}")).await;
            }
        }
        let taken = store.take_jobs(&nothing(), now()).await.unwrap();
        assert_eq!(taken.len(), 16);
        for side in [&fixture.a, &fixture.b] {
            let of = Whose::Organization(side.organization);
            for app in [None, Some(side.app)] {
                let own: Vec<_> = taken
                    .iter()
                    .filter(|job| (job.whose, job.app) == (of, app))
                    .collect();
                assert_eq!(own.len(), 4);
                assert!(own.iter().all(|job| job.line == own[0].line));
            }
        }
    }

    #[tokio::test]
    async fn to_ask_for_work_does_not_take_longer_the_more_waits() {
        let mut fixture = Fixture::create().await;
        let store = &fixture.store;
        queue_many(&fixture, fixture.a.organization, 100, 1000).await;
        fixture.database.run("ANALYZE jobs").await;
        for _ in 0..10 {
            let taken = store.take_jobs(&nothing(), now()).await.unwrap();
            assert_eq!(taken.len(), 8);
        }
        // Counted, since time says more of the machine.
        let read = fixture.rows_read("jobs").await;
        // To take one line's place is to read a thousand, when all of it is read.
        assert!((80..5000).contains(&read), "{read}");
    }

    #[tokio::test]
    async fn a_place_that_fails_is_tried_by_one_job_at_a_time_until_something_gets_there() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        for number in 0..9 {
            let told = (a.app, a.organization);
            queue_telling(&fixture, a.organization, told, &format!("told {number}")).await;
        }
        let start = now();
        let take = async |after| store.take_jobs(&nothing(), start + after).await.unwrap();
        let first = take(Duration::ZERO).await;
        assert_eq!(first.len(), 4);
        for job in &first {
            // Four that were under way at once count as one failure.
            let failed = store
                .job_failed(job, Met::Silence, "It is silent.", start)
                .await
                .unwrap();
            let failed = failed.unwrap();
            assert!(is_at(failed.again_at.unwrap(), start + pause_after(1)));
            assert!(is_at(failed.since, start));
        }
        let mut at = pause_after(1);
        // Five of them were never tried, and from then on all of them were.
        for failures in 2..9 {
            assert!(take(at - Duration::SECOND).await.is_empty(), "{failures}");
            let (one, two) = tokio::join!(take(at), take(at));
            let taken = [one, two].concat_jobs();
            assert_eq!(taken.len(), 1, "{failures}");
            assert!(take(at + TAKEN_FOR - Duration::SECOND).await.is_empty());
            let failed = store.job_failed(&taken[0], Met::Silence, "It is silent.", start + at);
            let failed = failed.await.unwrap().unwrap();
            assert!(is_at(failed.since, start));
            assert_eq!(taken[0].attempts == 1, failures < 7, "{failures}");
            at += if failures < 6 {
                pause_for_new_after(failures)
            } else {
                pause_after(failures)
            };
        }
        let one = take(at).await;
        assert_eq!(one.len(), 1);
        store.job_done(&one[0], start + at).await.unwrap();
        assert_eq!(take(at).await.len(), 4);
        let silent = "SELECT count(*) FROM silent_lines WHERE line LIKE 'tell_signed_out%'";
        assert_eq!(fixture.database.value(silent).await, "0");
    }

    /// Those whose time has not come take no place from one whose time has.
    #[tokio::test]
    async fn places_that_wait_after_a_failure_are_passed_over() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        queue_many(&fixture, a.organization, 9, 1).await;
        let own = (a.app, a.organization);
        let last = queue_telling(&fixture, a.organization, own, "last").await;
        let sql = format!(
            "INSERT INTO silent_lines (line, since, next_at, new_at)
                SELECT line, now(), at, at FROM jobs, LATERAL (SELECT now()
                    + CASE WHEN id = '{0}' THEN interval '0' ELSE interval '1 hour' END) x (at)
                WHERE kind = 'tell_signed_out';
            UPDATE jobs SET next_at = now() - interval '1 hour' WHERE id <> '{0}'",
            last.as_uuid()
        );
        fixture.database.run(sql).await;
        let taken = store.take_jobs(&nothing(), now()).await.unwrap();
        let taken: Vec<_> = taken.iter().map(|job| job.id).collect();
        assert_eq!(taken, [last]);
    }

    /// Two answers in one, which is all that a test needs of them.
    trait Both {
        fn concat_jobs(self) -> Vec<Job>;
    }

    impl Both for [Vec<Job>; 2] {
        fn concat_jobs(self) -> Vec<Job> {
            self.into_iter().flatten().collect()
        }
    }

    #[tokio::test]
    async fn work_that_nobody_finished_is_taken_again_and_only_the_last_says_what_came_of_it() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let id = queue_telling(&fixture, a.organization, (a.app, a.organization), "told").await;
        let state = async || {
            let state = format!(
                "SELECT concat_ws(' ', done_at IS NOT NULL, attempts, last_error, data = '{{}}')
                FROM jobs WHERE id = '{}'",
                id.as_uuid()
            );
            fixture.database.value(state).await
        };
        let start = now();
        let take = async |after| store.take_jobs(&nothing(), start + after).await.unwrap();
        // This copy of the program stops in the middle.
        let first = take(Duration::ZERO).await.remove(0);
        assert!(take(TAKEN_FOR - Duration::SECOND).await.is_empty());
        let second = take(TAKEN_FOR).await.remove(0);
        assert_eq!((second.id, second.attempts), (first.id, 2));
        // It was only slow, and says so when another has begun.
        store.job_done(&first, start).await.unwrap();
        assert_eq!(
            store.job_failed(&first, Met::Silence, "late", start).await,
            Ok(None)
        );
        let day = Duration::DAY;
        assert_eq!(
            store
                .job_failed(&first, Met::Silence, "late", start + day)
                .await,
            Ok(None)
        );
        assert_eq!(state().await, "f 2 f");
        assert!(take(TAKEN_FOR).await.is_empty());

        let failed = store
            .job_failed(&second, Met::Silence, "busy", start)
            .await
            .unwrap();
        assert_eq!(failed.unwrap().again_at, Some(start + pause_after(1)));
        assert_eq!(state().await, "f 2 busy f");
        assert!(take(pause_after(1) - Duration::SECOND).await.is_empty());
        let third = take(pause_after(1)).await.remove(0);
        store.job_done(&third, start).await.unwrap();
        assert_eq!(state().await, "t 3 t");
        assert!(take(Duration::DAY).await.is_empty());
        let not_told = "SELECT count(*) FROM audit_log WHERE kind = 'sign_out_not_told'";
        assert_eq!(fixture.database.value(not_told).await, "0");
    }

    /// The entries of an organization about apps that were not told.
    async fn not_told(fixture: &Fixture, organization: OrganizationId) -> String {
        let log = format!(
            "SELECT coalesce(string_agg(concat_ws(' ', actor, details #>> '{{app,title}}',
                details ->> 'why', details -> 'given_up'), ', ' ORDER BY at, id), '')
            FROM audit_log WHERE kind = 'sign_out_not_told' AND organization_id = '{}'",
            organization.as_uuid()
        );
        fixture.database.value(log).await
    }

    #[tokio::test]
    async fn an_app_that_cannot_be_told_is_in_the_log_of_its_organization_and_when_given_up_in_theirs()
     {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        // An app of A's, where people of B's came in too.
        for (whose, key) in [(a, "one"), (b, "two"), (b, "three")] {
            queue_telling(&fixture, whose.organization, (a.app, a.organization), key).await;
        }
        let start = now();
        let taken = store.take_jobs(&nothing(), start).await.unwrap();
        assert_eq!(taken.len(), 3);
        for job in &taken {
            store
                .job_failed(job, Met::Silence, "It is silent.", start)
                .await
                .unwrap();
        }
        assert_eq!(not_told(&fixture, a.organization).await, "");
        let mut at = start + pause_after(1);
        for failures in 2..4 {
            let taken = store.take_jobs(&nothing(), at).await.unwrap().remove(0);
            store
                .job_failed(&taken, Met::Silence, "It is silent.", at)
                .await
                .unwrap();
            // Once, and not at each failure after it.
            assert_eq!(
                not_told(&fixture, a.organization).await,
                "system Wiki It is silent. 0"
            );
            at += pause_after(failures);
        }
        assert_eq!(not_told(&fixture, b.organization).await, "");

        let late = start + GIVEN_UP_AFTER + Duration::MINUTE;
        let taken = store.take_jobs(&nothing(), late).await.unwrap();
        assert_eq!(taken.len(), 1);
        let failed = store
            .job_failed(&taken[0], Met::Silence, "It is silent.", late)
            .await;
        assert_eq!(failed.unwrap().unwrap().again_at, None);
        // With it all the others that are as old, and each organization reads of it once, when the hour is
        // over in which there can be more.
        let hour = late + COUNTED_FOR;
        store.note_given_up(hour - Duration::SECOND).await.unwrap();
        assert_eq!(not_told(&fixture, b.organization).await, "");
        let (one, two) = tokio::join!(store.note_given_up(hour), store.note_given_up(hour));
        assert_eq!((one, two), (Ok(()), Ok(())));
        assert_eq!(
            not_told(&fixture, a.organization).await,
            "system Wiki It is silent. 0, system Wiki It is silent. 3"
        );
        assert_eq!(
            not_told(&fixture, b.organization).await,
            "system Wiki It is silent. 2"
        );
        let reference = format!(
            "SELECT count(*) FROM audit_log WHERE kind = 'sign_out_not_told'
                AND details -> 'given_up' <> '0' AND reference = '{}'",
            taken[0].id
        );
        assert_eq!(fixture.database.value(reference).await, "2");
        let given_up = "SELECT count(*) FROM jobs WHERE kind = 'tell_signed_out'
            AND done_at IS NOT NULL AND last_error = 'It is silent.'";
        assert_eq!(fixture.database.value(given_up).await, "3");
    }

    /// Whatever one app answers about the sign-ins that it does not know, it is told of those that it
    /// does.
    #[tokio::test]
    async fn a_refusal_holds_up_nothing_and_is_asked_again_for_a_day() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let told = (a.app, a.organization);
        let start = now();
        for number in 0..20 {
            queue_telling(&fixture, a.organization, told, &format!("refused {number}")).await;
        }
        let good = queue_telling(&fixture, a.organization, told, "good").await;
        let mut at = start;
        let mut is_told = None;
        let mut asked = 0;
        while at < start + Duration::hours(25) {
            let taken = store.take_jobs(&nothing(), at).await.unwrap();
            if taken.is_empty() {
                at += Duration::minutes(1);
            }
            for job in taken {
                at += Duration::SECOND;
                if job.id == good {
                    store.job_done(&job, at).await.unwrap();
                    is_told = Some(at - start);
                    continue;
                }
                asked += 1;
                let failed = store.job_failed(&job, Met::Refusal, "400", at).await;
                let failed = failed.unwrap().unwrap();
                let pause = ASKED_AGAIN_AFTER.get(usize::try_from(job.attempts).unwrap() - 1);
                assert_eq!(failed.again_at, pause.map(|pause| at + *pause));
                if pause.is_none() {
                    assert!(at - failed.since >= Duration::DAY);
                }
            }
        }
        let is_told = is_told.unwrap();
        assert!(is_told < Duration::minutes(1), "{is_told}");
        assert_eq!(asked, 100);
        store.note_given_up(at + COUNTED_FOR).await.unwrap();
        // Each was a person who is signed in there still, for all that anybody knows.
        let log = not_told(&fixture, a.organization).await;
        assert_eq!(log, "system Wiki 400 20");
        let waits = "SELECT count(*) FROM jobs WHERE kind = 'tell_signed_out' AND done_at IS NULL";
        assert_eq!(fixture.database.value(waits).await, "0");
    }

    /// Also one that was tried before, when nobody was there for a while.
    #[tokio::test]
    async fn a_letter_waits_behind_none_that_the_mail_server_refuses() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let letter = async |key: &str| {
            let job = new(a.organization, None, key, Work::SendMail);
            queue(&fixture, a.organization, &job).await.unwrap();
            job.id
        };
        for number in 0..40 {
            letter(&format!("refused {number}")).await;
        }
        let good = letter("good").await;
        let start = now();
        for job in store.take_jobs(&nothing(), start).await.unwrap() {
            let failed = store.job_failed(&job, Met::Silence, "Nobody.", start);
            failed.await.unwrap();
        }
        // As if all had met that.
        let tried = "UPDATE jobs SET attempts = 1 WHERE kind = 'send_mail'";
        fixture.database.run(tried).await;
        let mut at = start + pause_after(1);
        let mut refused = 0;
        'all: loop {
            assert!(refused <= 40, "it waited for others to be asked again");
            for job in store.take_jobs(&nothing(), at).await.unwrap() {
                at += Duration::milliseconds(100);
                if job.id == good {
                    store.job_done(&job, at).await.unwrap();
                    break 'all;
                }
                refused += 1;
                let failed = store.job_failed(&job, Met::Doubt, "554", at).await;
                let failed = failed.unwrap().unwrap();
                assert!(is_at(failed.again_at.unwrap(), at + pause_after(2)));
                assert!(is_at(failed.since, at));
            }
        }
        assert!(at < start + Duration::seconds(20), "{}", at - start);
    }

    #[tokio::test]
    async fn what_a_place_will_never_take_is_over_at_once_and_counts_as_refused() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let job = new(a.organization, None, "nobody", Work::SendMail);
        queue(&fixture, a.organization, &job).await.unwrap();
        for job in store.take_jobs(&nothing(), now()).await.unwrap() {
            let failed = store.job_failed(&job, Met::Never, "550", now()).await;
            assert_eq!(failed.unwrap().unwrap().again_at, None);
        }
        let over = "SELECT concat_ws(' ', done_at IS NOT NULL, refusals) FROM jobs
            WHERE kind = 'send_mail' AND key = 'nobody'";
        assert_eq!(fixture.database.value(over).await, "t 1");
    }

    /// Since when a letter is refused goes by the first refusal, whatever else it met before.
    #[tokio::test]
    async fn what_is_refused_is_so_since_the_first_time() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let job = new(a.organization, None, "one", Work::SendMail);
        queue(&fixture, a.organization, &job).await.unwrap();
        let mut at = now();
        let mut first = None;
        for met in [Met::Unsure, Met::Doubt, Met::Doubt] {
            let job = store.take_jobs(&nothing(), at).await.unwrap().remove(0);
            let failed = store.job_failed(&job, met, "554", at).await;
            let failed = failed.unwrap().unwrap();
            if met == Met::Doubt {
                let first = *first.get_or_insert(at);
                assert!(is_at(failed.since, first), "{} {at}", failed.since);
            }
            at = failed.again_at.unwrap();
        }
    }

    /// Nobody waits for the pause that the last address earned, and nothing goes there any more.
    #[tokio::test]
    async fn an_address_that_is_put_right_is_told_at_once_of_all_that_waited() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let told = (a.app, a.organization);
        let tell_at = async |address: &str| {
            let sql = format!(
                "UPDATE oidc_connections SET tell_sign_out_address = {address} WHERE app_id = '{}'",
                a.app
            );
            fixture.database.run(sql).await;
        };
        tell_at("'https://old.example.com/ended'").await;
        for number in 0..20 {
            queue_telling(&fixture, a.organization, told, &format!("early {number}")).await;
        }
        let mut at = now();
        let end = at + Duration::hours(2);
        while at < end {
            for job in store.take_jobs(&nothing(), at).await.unwrap() {
                let silent = store.job_failed(&job, Met::Silence, "It is silent.", at);
                silent.await.unwrap();
            }
            at += Duration::minutes(1);
        }
        queue_telling(&fixture, a.organization, told, "late").await;
        // Something else about the app says nothing of where it is.
        let other = "UPDATE oidc_connections SET pkce_required = pkce_required";
        fixture.database.run(other).await;
        let silent = "SELECT count(*) FROM silent_lines WHERE line LIKE 'tell_signed_out%'";
        assert_eq!(fixture.database.value(silent).await, "1");

        tell_at("'https://wiki.example.com/new'").await;
        let mut count = 0;
        for _ in 0..6 {
            for job in store.take_jobs(&nothing(), at).await.unwrap() {
                let Work::TellSignedOut(end) = &job.work else {
                    panic!("nothing else waits");
                };
                let now_at = store.told_now(&end.told).await.unwrap().unwrap();
                assert_eq!(now_at.address, "https://wiki.example.com/new");
                assert_eq!(now_at.owner, a.organization);
                store.job_done(&job, at).await.unwrap();
                count += 1;
            }
            at += Duration::SECOND;
        }
        assert_eq!(count, 21);
    }

    /// The end is told where the app wanted it last, which can be somewhere else than when it was queued.
    #[tokio::test]
    async fn an_app_that_was_removed_is_told_where_it_said_last() {
        for last in [Some("https://wiki.example.com/new"), None] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let known = told_at(a.app, a.organization);
            let address = last.map_or("NULL".to_owned(), |last| format!("'{last}'"));
            let moved = format!(
                "UPDATE oidc_connections SET tell_sign_out_address = {address} WHERE app_id = '{}'",
                a.app
            );
            fixture.database.run(moved).await;
            let is_there = store.told_now(&known).await.unwrap();
            assert_eq!(is_there.map(|told| told.address).as_deref(), last);
            let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
            store.remove_app(&by, &app, None).await.unwrap();
            let is_gone = store.told_now(&known).await.unwrap();
            assert_eq!(is_gone.map(|told| told.address).as_deref(), last);
            // When that is forgotten too, there is only what was known.
            store.remove_expired().await.unwrap();
            assert_ne!(store.told_now(&known).await, Ok(Some(known.clone())));
            let long = "UPDATE removed_apps SET removed_at = now() - interval '31 days'";
            fixture.database.run(long).await;
            store.remove_expired().await.unwrap();
            assert_eq!(store.told_now(&known).await, Ok(Some(known)));
        }
    }

    /// While an app is away, the proxy before it may say that there is no such page. That is no answer of
    /// the app's.
    #[tokio::test]
    async fn an_app_that_was_away_behind_its_proxy_is_told_when_it_is_back() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        queue_telling(&fixture, a.organization, (a.app, a.organization), "told").await;
        let start = now();
        let back = start + Duration::minutes(70);
        let mut at = start;
        loop {
            for job in store.take_jobs(&nothing(), at).await.unwrap() {
                if at >= back {
                    assert!(at < start + Duration::hours(7), "{}", at - start);
                    return;
                }
                let refused = store.job_failed(&job, Met::Refusal, "404", at).await;
                assert!(refused.unwrap().unwrap().again_at.is_some());
            }
            at += Duration::minutes(1);
            assert!(at < start + Duration::DAY);
        }
    }

    /// Also when Postgres counted the jobs when there were none: it then gave up all of a line at once.
    #[tokio::test]
    async fn only_so_many_are_given_up_at_once() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        fixture.database.run("DELETE FROM jobs").await;
        queue_many(&fixture, a.organization, 1, 1_300).await;
        let old = "UPDATE jobs SET attempts = 1, created_at = now() - interval '30 days',
            next_at = now() - interval '1 hour'";
        fixture.database.run(old).await;
        let jobs = store.take_jobs(&nothing(), now()).await.unwrap();
        fixture.count_as(0, 500, 200).await;
        let line = &jobs[0].line;
        let given_up = store.system(System::Jobs, |mut tx| async move {
            let whose = tx.give_up_old(line, "It is silent.", now()).await?;
            Ok((tx, whose.len()))
        });
        assert_eq!(given_up.await, Ok(PORTION as usize));
        let done = "SELECT count(*) FROM jobs WHERE done_at IS NOT NULL";
        assert_eq!(fixture.database.value(done).await, PORTION.to_string());
    }

    /// An app that answers to some ends that it is broken, each time, is asked about each other one within
    /// minutes. It does not matter whether those were tried before or only wait before it.
    #[tokio::test]
    async fn what_an_app_always_fails_at_holds_up_no_other_end_for_long() {
        for (bad, were_tried) in [(20, false), (60, false), (20, true)] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let told = (a.app, a.organization);
            for number in 0..bad {
                queue_telling(&fixture, a.organization, told, &format!("bad {number}")).await;
            }
            let mut at = now();
            let mut good = None;
            let mut since = at;
            if !were_tried {
                good = Some(queue_telling(&fixture, a.organization, told, "good").await);
            }
            'time: loop {
                for job in store.take_jobs(&nothing(), at).await.unwrap() {
                    if Some(job.id) == good {
                        break 'time;
                    }
                    let silent = store.job_failed(&job, Met::Silence, "500", at);
                    silent.await.unwrap();
                }
                at += Duration::seconds(10);
                if good.is_none() && at - since > Duration::hours(3) {
                    let id = queue_telling(&fixture, a.organization, told, "good").await;
                    // Queued just now, as far as this test's time goes.
                    let queued = "UPDATE jobs SET next_at = $1, created_at = $1 WHERE id = $2";
                    let queued = sqlx::query(queued).bind(at).bind(id.as_uuid());
                    let mut database = fixture.database.superuser().await;
                    queued.execute(&mut database).await.unwrap();
                    (good, since) = (Some(id), at);
                }
                assert!(at - since < Duration::hours(4), "{bad}, {were_tried}");
            }
            let most = if were_tried { 1 } else { bad };
            let waited = at - since;
            assert!(
                waited <= Duration::minutes(most),
                "{bad}, {were_tried}: {waited}"
            );
        }
    }

    #[tokio::test]
    async fn an_app_that_takes_no_end_at_all_is_one_entry_for_an_hour() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        for number in 0..120 {
            let whose = if number % 3 == 0 { a } else { b };
            let told = (a.app, a.organization);
            queue_telling(
                &fixture,
                whose.organization,
                told,
                &format!("told {number}"),
            )
            .await;
        }
        fixture.database.run("UPDATE jobs SET refusals = 4").await;
        let start = now();
        let mut at = start;
        // Half of them in the first hour.
        let mut of_b = [0; 2];
        for given_up in 1..=120 {
            let job = store.take_jobs(&nothing(), at).await.unwrap().remove(0);
            if job.whose == Whose::Organization(b.organization) {
                of_b[usize::from(given_up > 60)] += 1;
            }
            let refused = store.job_failed(&job, Met::Refusal, "400", at).await;
            assert_eq!(refused.unwrap().unwrap().again_at, None);
            fixture
                .database
                .run("UPDATE jobs SET next_at = created_at, attempts = 0 WHERE done_at IS NULL")
                .await;
            at += if given_up == 60 {
                Duration::hours(1)
            } else {
                Duration::SECOND
            };
            store.note_given_up(at).await.unwrap();
        }
        store.note_given_up(at + COUNTED_FOR).await.unwrap();
        let log = not_told(&fixture, a.organization).await;
        assert_eq!(log, "system Wiki 400 60, system Wiki 400 60");
        let log = not_told(&fixture, b.organization).await;
        let [first, second] = of_b;
        assert_eq!(
            log,
            format!("system Wiki 400 {first}, system Wiki 400 {second}")
        );
        assert_eq!(first + second, 80);
    }

    #[tokio::test]
    async fn an_app_that_was_silent_for_hours_is_told_within_a_quarter_of_one() {
        for hours in [3, 4, 9] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let told = (a.app, a.organization);
            for number in 0..20 {
                queue_telling(&fixture, a.organization, told, &format!("told {number}")).await;
            }
            let start = now();
            let well = start + Duration::hours(hours);
            let (mut at, mut done) = (start, Vec::new());
            while done.len() < 20 && at < well + Duration::hours(1) {
                for job in store.take_jobs(&nothing(), at).await.unwrap() {
                    if at < well {
                        let silent = store.job_failed(&job, Met::Silence, "It is silent.", at);
                        silent.await.unwrap();
                    } else {
                        store.job_done(&job, at).await.unwrap();
                        done.push(at - well);
                    }
                }
                at += Duration::seconds(10);
            }
            assert_eq!(done.len(), 20, "{hours}");
            let (first, last) = (done[0], done[19]);
            assert!(first <= Duration::minutes(15), "{hours}: {first}");
            // From then on nothing waits for anything: one finds out, and then four at a time.
            assert_eq!(last - first, Duration::seconds(50));
        }
    }

    /// More waits for an app that is gone for good than it can be asked in a day.
    #[tokio::test]
    async fn nothing_is_given_up_before_it_was_tried() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        queue_many(&fixture, a.organization, 1, 200).await;
        let start = now();
        let day = start + GIVEN_UP_AFTER;
        let count = async |which: &str| {
            let sql =
                format!("SELECT count(*) FROM jobs WHERE kind = 'tell_signed_out' AND {which}");
            fixture.database.value(sql).await.parse::<i32>().unwrap()
        };
        let mut at = start;
        while at < day {
            for job in store.take_jobs(&nothing(), at).await.unwrap() {
                let silent = store.job_failed(&job, Met::Silence, "It is silent.", at);
                silent.await.unwrap();
            }
            at += Duration::minutes(15);
        }
        assert_eq!(count("done_at IS NOT NULL").await, 0);
        let untried = count("attempts = 0").await;
        assert!((50..150).contains(&untried), "{untried}");
        // What is left is tried without a pause, one at a time, and what was tried goes with the first.
        let mut last_tries = 0;
        while count("done_at IS NULL").await > 0 {
            let taken = store.take_jobs(&nothing(), at).await.unwrap();
            assert_eq!(taken.len(), 1);
            let silent = store.job_failed(&taken[0], Met::Silence, "It is silent.", at);
            assert_eq!(silent.await.unwrap().unwrap().again_at, None);
            last_tries += 1;
            assert!(last_tries < 1_000, "they are tried for ever");
            at += Duration::SECOND;
        }
        assert!(
            (untried..=untried + 1).contains(&last_tries),
            "{last_tries}"
        );
        assert_eq!(count("attempts = 0").await, 0);
    }

    /// Many organizations, each with apps that never answer, or with one that takes nearly all the time it
    /// has. In between somebody signs out of an app that is well.
    #[tokio::test]
    async fn silent_and_slow_apps_of_many_organizations_hold_up_no_other() {
        let (silent, slow) = (Duration::seconds(10), Duration::milliseconds(9500));
        for (others, apps, answers_after, is_silent, most) in [
            (20, 20, silent, true, 2),
            (20, 1, slow, false, 2),
            (200, 4, silent, true, 10),
            (200, 1, slow, false, 10),
        ] {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let data = serde_json::to_value(tell(AppId::new(), a.organization)).unwrap();
            let many = format!(
                "INSERT INTO jobs (id, organization_id, kind, app_id, data, key)
                SELECT gen_random_uuid(), '{}', 'tell_signed_out', md5(owner || ' ' || app)::uuid,
                    ('{data}'::jsonb - 'kind') || jsonb_build_object('owner', md5(owner::text)::uuid),
                    concat_ws(' ', owner, app, number)
                FROM generate_series(1, {others}) owner, generate_series(1, {apps}) app,
                    generate_series(1, 40 / {apps} + 5) number",
                a.organization
            );
            fixture.database.run(many).await;
            let start = now();
            let good =
                queue_telling(&fixture, a.organization, (a.app, a.organization), "good").await;
            let mut doing = nothing();
            let mut under_way: Vec<(OffsetDateTime, Job)> = Vec::new();
            let mut waited = Duration::ZERO;
            'time: loop {
                let at = start + waited;
                for (until, job) in std::mem::take(&mut under_way) {
                    if until > at {
                        under_way.push((until, job));
                        continue;
                    }
                    doing.ends(&job.line, until - answers_after, at);
                    if is_silent {
                        let silent = store.job_failed(&job, Met::Silence, "It is silent.", at);
                        silent.await.unwrap();
                    } else {
                        store.job_done(&job, at).await.unwrap();
                    }
                }
                for job in store.take_jobs(&doing, at).await.unwrap() {
                    if job.id == good {
                        break 'time;
                    }
                    doing.begins(&job.line, at);
                    under_way.push((at + answers_after, job));
                }
                waited += Duration::SECOND;
                assert!(waited < Duration::minutes(5), "silent: {is_silent}");
            }
            println!("{others} organizations with {apps} apps, silent {is_silent}: {waited}");
            assert!(
                waited <= Duration::seconds(most),
                "{others} with {apps}: {waited}, silent: {is_silent}"
            );
        }
    }

    /// There is no app that all of it goes to, so what one person cannot be sent holds up nobody else.
    #[tokio::test]
    async fn what_goes_to_a_person_or_to_nobody_known_is_a_line_of_its_own() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        for (key, person) in [
            ("one", Some(fixture.a.member.person)),
            ("two", Some(fixture.a.admin.person)),
            ("three", None),
            ("four", None),
        ] {
            let job = NewJob {
                id: JobId::new(),
                whose: person.map_or(Whose::Nobody, Whose::Person),
                app: None,
                key: key.to_owned(),
                work: Work::SendMail,
                sealed: None,
            };
            let mut tx = store.begin(System::Jobs).await.unwrap();
            tx.queue(&job).await.unwrap();
            tx.commit().await.unwrap();
        }
        let taken = store.take_jobs(&nothing(), now()).await.unwrap();
        let lines: BTreeSet<_> = taken.iter().map(|job| &job.line.name).collect();
        assert_eq!((taken.len(), lines.len()), (4, 4));
    }

    #[tokio::test]
    async fn work_that_cannot_be_read_is_given_up_and_holds_up_nothing() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        for key in ["one", "two"] {
            queue_telling(&fixture, a.organization, (a.app, a.organization), key).await;
        }
        let spoil = "UPDATE jobs SET data = '{}' WHERE key = 'one'";
        fixture.database.run(spoil).await;
        assert_eq!(store.take_jobs(&nothing(), now()).await.unwrap().len(), 1);
        let given_up = "SELECT concat_ws(' ', key, last_error) FROM jobs WHERE done_at IS NOT NULL";
        assert_eq!(
            fixture.database.value(given_up).await,
            "one What there is to do cannot be read."
        );
    }

    /// Asks for a recovery link from a network, each time for another address.
    async fn ask_from(store: &Store, network: u8, count: usize) -> Vec<JobId> {
        ask_at(store, IpAddr::from([198, 51, 100, network]), count).await
    }

    async fn ask_at(store: &Store, address: IpAddr, count: usize) -> Vec<JobId> {
        let from = Some(CameFrom(address));
        let mut asked = Vec::new();
        for _ in 0..count {
            let id = JobId::new();
            let job = NewJob {
                id,
                whose: Whose::Nobody,
                app: None,
                key: id.to_string(),
                work: Work::SendRecovery { started: None },
                sealed: None,
            };
            store.ask_recovery(&job, from).await.unwrap();
            asked.push(id);
        }
        asked
    }

    fn ids(jobs: &[Job]) -> BTreeSet<JobId> {
        jobs.iter().map(|job| job.id).collect()
    }

    #[tokio::test]
    async fn letters_that_anybody_can_ask_for_go_out_in_turn_by_network() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let flood = ask_from(store, 1, 30).await;
        let (second, third) = (ask_from(store, 2, 2).await, ask_from(store, 3, 1).await);
        // Nothing else takes them.
        assert!(store.take_jobs(&nothing(), now()).await.unwrap().is_empty());

        let first = store.take_letters(4, 0, 0, now()).await.unwrap();
        let expected = [flood[0], second[0], third[0], flood[1]];
        assert_eq!(ids(&first), BTreeSet::from(expected));
        let next = store.take_letters(4, 0, 0, now()).await.unwrap();
        let expected = [flood[2], second[1], flood[3], flood[4]];
        assert_eq!(ids(&next), BTreeSet::from(expected));
        // Whoever is there has all the places.
        let rest = store.take_letters(10, 0, 0, now()).await.unwrap();
        assert_eq!(ids(&rest), flood[5..15].iter().copied().collect());
    }

    /// Asks for a letter to somebody who signs up, from a network.
    async fn sign_up_from(store: &Store, network: u8, count: usize) -> Vec<JobId> {
        let from = &site(Some(CameFrom(IpAddr::from([198, 51, 100, network]))));
        let mut asked = Vec::new();
        for _ in 0..count {
            let id = JobId::new();
            let job = &NewJob {
                id,
                whose: Whose::Nobody,
                app: None,
                key: id.to_string(),
                work: Work::SendCode {
                    code: id.as_uuid(),
                    signs_up: true,
                },
                sealed: None,
            };
            let queued = store.system(System::SignIn, |mut tx| async move {
                tx.queue_from(job, from).await?;
                Ok((tx, ()))
            });
            queued.await.unwrap();
            asked.push(id);
        }
        asked
    }

    /// Refusal: however many sign up, whoever is known here and signs in with a code has the places that are theirs.
    #[tokio::test]
    async fn letters_to_people_who_sign_up_take_no_place_from_those_who_sign_in() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let mut flood = Vec::new();
        for network in 0..40 {
            flood.extend(sign_up_from(store, network, 3).await);
        }
        let own = ask_from(store, 200, 1).await;
        let four = |of_sign_ups| store.take_letters(4, of_sign_ups, 0, now());
        let first = ids(&four(1).await.unwrap());
        assert!(first.contains(&own[0]), "it waited");
        assert_eq!(first.len(), 4, "what nobody else wants is theirs");
        assert_eq!(first.iter().filter(|one| flood.contains(one)).count(), 3);

        // The other way round they go on, one in each four, and by turns.
        ask_from(store, 201, 30).await;
        let late = sign_up_from(store, 202, 1).await;
        let mut seen = Vec::new();
        for _ in 0..6 {
            let taken = ids(&four(1).await.unwrap());
            seen.push(
                taken
                    .iter()
                    .filter(|one| flood.contains(one) || late.contains(one))
                    .count(),
            );
        }
        assert_eq!(seen, [1; 6]);
        // Whoever comes later goes before the second letter of each network that was there, of which 80 wait.
        let next = ids(&store.take_letters(60, 0, 0, now()).await.unwrap());
        assert!(next.contains(&late[0]));
    }

    /// In which second a letter is taken, when so many are taken in each.
    async fn second_of(store: &Store, own: JobId, most: usize) -> usize {
        for second in 1..=100 {
            if ids(&store.take_letters(most, 0, 0, now()).await.unwrap()).contains(&own) {
                return second;
            }
        }
        panic!("It is not taken.");
    }

    /// A network that had its turn goes behind all that did not, however many wait: whoever comes later
    /// waits for one letter of each at most.
    #[tokio::test]
    async fn whoever_comes_later_waits_for_one_letter_of_each_network_at_most() {
        for (networks, most, longest) in
            [(24, 25, 1), (26, 25, 2), (60, 25, 3), (3, 1, 4), (1, 1, 2)]
        {
            let fixture = Fixture::create().await;
            let store = &fixture.store;
            for network in 0..networks {
                ask_from(store, network, 4).await;
            }
            // Before anything went out, and in the middle of it.
            for network in [200, 201] {
                let own = ask_from(store, network, 1).await[0];
                let second = second_of(store, own, most).await;
                assert!(
                    second <= longest,
                    "{networks} networks, {most} a second: {second}"
                );
            }
        }
    }

    /// The same while each network asks for more every second, for a first letter and for the second that
    /// its own network waits for.
    #[tokio::test]
    async fn a_flood_that_goes_on_keeps_nobody_waiting() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        for network in 0..6 {
            ask_from(store, network, 5).await;
        }
        let mut own = Vec::new();
        for second in 0..20 {
            if second == 5 {
                own = ask_from(store, 200, 2).await;
            }
            for network in 0..6 {
                ask_from(store, network, 1).await;
            }
            let taken = ids(&store.take_letters(2, 0, 0, now()).await.unwrap());
            own.retain(|one| !taken.contains(one));
            // Seven networks, two letters a second: a round is over in four.
            assert!(second < 5 + 4 || own.len() < 2, "second {second}");
            assert!(second < 5 + 8 || own.is_empty(), "second {second}");
        }
    }

    /// Whoever has one address of IPv6 often has 65,536 networks of it.
    #[tokio::test]
    async fn all_networks_of_one_site_have_one_turn() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let address = |site, network| IpAddr::from([0x2001, 0xdb8, site, network, 0, 0, 0, 1u16]);
        for network in 0..30 {
            ask_at(store, address(1, network), 1).await;
        }
        let own = ask_at(store, address(2, 0), 1).await[0];
        assert_eq!(second_of(store, own, 2).await, 1);
    }

    /// Letters that failed, all of whose time has come, go out in turn as well.
    #[tokio::test]
    async fn letters_that_failed_go_out_in_turn_by_network() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        for network in [1, 2, 3] {
            ask_from(store, network, 10).await;
        }
        let own = ask_from(store, 200, 1).await[0];
        for job in store.take_letters(31, 0, 0, now()).await.unwrap() {
            let failed = store.job_failed(&job, Met::Refusal, "Why.", now()).await;
            assert!(failed.unwrap().unwrap().again_at.is_some());
        }
        let later = now() + Duration::hours(1);
        let mut taken = BTreeSet::new();
        for _ in 0..2 {
            taken.extend(ids(&store.take_letters(2, 0, 0, later).await.unwrap()));
        }
        assert!(taken.contains(&own));
    }

    /// A letter to an address that nobody has never fails. So one that failed, which somebody has, takes no
    /// place from a new one, or a mail server that takes nothing would have the others say who is known.
    #[tokio::test]
    async fn a_letter_that_failed_goes_behind_all_that_were_never_tried() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let failed = ask_from(store, 1, 2).await;
        for job in store.take_letters(2, 0, 0, now()).await.unwrap() {
            let again = store.job_failed(&job, Met::Silence, "Why.", now()).await;
            let again = again.unwrap().unwrap().again_at.unwrap();
            assert!(is_at(again, now() + Duration::seconds(10)) || again > now());
        }
        let later = now() + Duration::hours(1);
        let new = ask_from(store, 2, 3).await;
        let taken = store.take_letters(4, 0, 0, later).await.unwrap();
        assert_eq!(
            ids(&taken).intersection(&new.into_iter().collect()).count(),
            3
        );
        assert_eq!(
            ids(&taken)
                .intersection(&failed.into_iter().collect())
                .count(),
            1
        );
    }

    /// They have places of their own while new ones never end, and take none from those.
    #[tokio::test]
    async fn letters_that_failed_go_out_while_others_never_end() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        let failed: BTreeSet<_> = ask_from(store, 1, 3).await.into_iter().collect();
        for job in store.take_letters(3, 0, 0, now()).await.unwrap() {
            let again = store.job_failed(&job, Met::Doubt, "Why.", now()).await;
            assert!(again.unwrap().unwrap().again_at.is_some());
        }
        let new: BTreeSet<_> = ask_from(store, 2, 30).await.into_iter().collect();
        let mut left = failed.len();
        // As many new ones go whether a letter that failed waits or none does.
        for (at, again) in [
            (now(), 0),
            (now() + Duration::MINUTE, 2),
            (now() + Duration::MINUTE, 1),
        ] {
            let taken = ids(&store.take_letters(5, 0, 2, at).await.unwrap());
            assert_eq!(taken.intersection(&new).count(), 5);
            assert_eq!(taken.intersection(&failed).count(), again);
            left -= again;
        }
        assert_eq!(left, 0);
    }

    /// Which letters count among those that the mail server of the installation takes at once.
    #[tokio::test]
    async fn a_line_says_whether_it_goes_through_our_mail_server() {
        let fixture = Fixture::create().await;
        let (a, b) = (fixture.a.organization, fixture.b.organization);
        fixture
            .database
            .run("DELETE FROM mail_settings; DELETE FROM jobs")
            .await;
        let own = format!(
            "INSERT INTO mail_settings (organization_id, host, port, sender)
            VALUES ('{}', 'mail.example.com', 587, 'login@example.com')",
            b.as_uuid()
        );
        fixture.database.run(own).await;
        let admin = MembershipId::new();
        for own in [a, b] {
            for work in [
                Work::SendMail,
                Work::SendOwnMail,
                Work::TellWhoWaits { admin },
                Work::TellAnswer {
                    asked: AskedId::new(),
                    member: admin,
                },
            ] {
                let key = format!("{work:?}");
                queue(&fixture, own, &new(own, None, &key, work))
                    .await
                    .unwrap();
            }
        }
        let jobs = fixture.store.take_jobs(&nothing(), now()).await.unwrap();
        let ours = |of: OrganizationId| -> BTreeSet<_> {
            let own = jobs
                .iter()
                .filter(|job| job.whose == Whose::Organization(of));
            let own = own.filter(|job| job.line.is_our_mail);
            own.map(|job| job.line.kind.as_str()).collect()
        };
        assert_eq!(jobs.len(), 8);
        assert_eq!(
            ours(a),
            BTreeSet::from(["send_mail", "tell_answer", "tell_who_waits"])
        );
        assert_eq!(ours(b), BTreeSet::from(["send_mail", "tell_answer"]));
    }

    #[tokio::test]
    async fn a_letter_waits_longer_each_time_that_nobody_answers() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        ask_from(store, 1, 1).await;
        let mut at = now();
        for pause in [10, 30, 90] {
            let job = store.take_letters(1, 0, 0, at).await.unwrap().remove(0);
            let failed = store.job_failed(&job, Met::Silence, "Why.", at).await;
            let again = at + Duration::seconds(pause);
            assert!(is_at(failed.unwrap().unwrap().again_at.unwrap(), again));
            let early = again - Duration::SECOND;
            assert!(store.take_letters(1, 0, 0, early).await.unwrap().is_empty());
            at = again;
        }
        let job = store.take_letters(1, 0, 0, at).await.unwrap().remove(0);
        store.letters_done(&[job], &[], at).await.unwrap();
        let left = "SELECT count(*) FROM silent_lines WHERE line LIKE 'send_recovery%'";
        assert_eq!(fixture.database.value(left).await, "0");
        let later = at + Duration::DAY;
        assert!(store.take_letters(1, 0, 0, later).await.unwrap().is_empty());
    }

    /// Several copies of the program take at the same moment. None gets what another has, and none goes
    /// without while there are some left.
    #[tokio::test]
    async fn copies_that_take_letters_at_once_take_different_ones() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        ask_from(store, 1, 40).await;
        for _ in 0..3 {
            let (one, other) = tokio::join!(
                store.take_letters(5, 0, 0, now()),
                store.take_letters(5, 0, 0, now())
            );
            let (one, other) = (ids(&one.unwrap()), ids(&other.unwrap()));
            assert_eq!((one.len(), other.len()), (5, 5));
            assert!(one.is_disjoint(&other));
        }
    }

    /// One that was taken again meanwhile is another copy's.
    #[tokio::test]
    async fn only_whoever_has_a_letter_says_that_it_is_done() {
        let fixture = Fixture::create().await;
        let store = &fixture.store;
        ask_from(store, 1, 2).await;
        let first = store.take_letters(2, 0, 0, now()).await.unwrap();
        let later = now() + Duration::minutes(3);
        assert_eq!(store.take_letters(1, 0, 0, later).await.unwrap().len(), 1);
        store.letters_done(&first, &[], later).await.unwrap();
        let open = "SELECT count(*) FROM jobs WHERE done_at IS NULL AND kind = 'send_recovery'";
        assert_eq!(fixture.database.value(open).await, "1");
    }

    /// Whatever Postgres counted last. Each letter is read when it gets its turn and when it is taken, and
    /// all others are left alone.
    #[tokio::test]
    async fn to_take_letters_reads_no_more_the_more_wait() {
        let mut fixture = Fixture::create().await;
        let fill = "INSERT INTO jobs (id, kind, data, key, came_from)
            SELECT gen_random_uuid(), 'send_recovery', '{\"started\": null}', n || ' ' || m,
                sha256(m::text::bytea) FROM generate_series(1, 500) n, generate_series(1, 20) m";
        fixture.database.run(fill).await;
        let without_turn = "SELECT count(*) FROM jobs
            WHERE turn IS NULL AND attempts = 0 AND key LIKE '% %' AND kind = 'send_recovery'";
        for left in ["5000", "0"] {
            assert!(
                fixture
                    .store
                    .take_letters(0, 0, 0, now())
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(fixture.database.value(without_turn).await, left);
        }
        for (rows, pages) in [(0, 0), (1_000_000, 50_000)] {
            fixture.count_as(rows, pages, pages).await;
            ask_from(&fixture.store, 1, 10).await;
            let before = fixture.rows_read("jobs").await;
            assert_eq!(
                fixture
                    .store
                    .take_letters(25, 0, 0, now())
                    .await
                    .unwrap()
                    .len(),
                25
            );
            let read = fixture.rows_read("jobs").await - before;
            assert!(read < 200, "{rows} rows counted: read {read}");
            let before = fixture.rows_read("jobs").await;
            assert!(
                fixture
                    .store
                    .take_jobs(&nothing(), now())
                    .await
                    .unwrap()
                    .is_empty()
            );
            let read = fixture.rows_read("jobs").await - before;
            assert!(read < 50, "{rows} rows counted: read {read} for nothing");
        }
    }

    #[test]
    fn every_kind_of_work_is_known() {
        let (app, session) = (AppId::new(), SessionId::new().as_uuid());
        for work in [
            tell(app, OrganizationId::new()),
            Work::EndSignInsToApp { app, told: None },
            Work::EndSignInsOfSession { session },
            Work::SendRecovery { started: None },
            Work::SendCode {
                code: Uuid::nil(),
                signs_up: false,
            },
            Work::SendMail,
            Work::SendOwnMail,
            Work::PassOnAsking {
                asked: AskedId::new(),
            },
            Work::TellWhoWaits {
                admin: MembershipId::new(),
            },
            Work::TellAnswer {
                asked: AskedId::new(),
                member: MembershipId::new(),
            },
            Work::FindAccounts {
                changed: Vec::new(),
            },
            Work::SettleAccount {
                member: MembershipId::new(),
            },
            Work::CloseAccount {
                member: MembershipId::new(),
            },
        ] {
            // So that a new one is added here as well.
            match work {
                Work::TellSignedOut(_)
                | Work::EndSignInsToApp { .. }
                | Work::EndSignInsOfSession { .. }
                | Work::SendRecovery { .. }
                | Work::SendCode { .. }
                | Work::SendMail
                | Work::SendOwnMail
                | Work::PassOnAsking { .. }
                | Work::TellWhoWaits { .. }
                | Work::TellAnswer { .. }
                | Work::FindAccounts { .. }
                | Work::SettleAccount { .. }
                | Work::CloseAccount { .. }
                | Work::ReadAccounts { .. } => {}
            }
            let stored = serde_json::to_value(&work).unwrap();
            let kind = stored["kind"].as_str().unwrap();
            // Each is taken in one of the two ways.
            let is_letter = WAITING_LETTER.contains(&format!("'{kind}'"));
            assert_eq!(is_letter, work.is_asked_for_by_anybody());
            assert_ne!(is_letter, KINDS.contains(&kind));
        }
    }
}
