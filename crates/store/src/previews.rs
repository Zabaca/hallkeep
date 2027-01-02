//! What would be done with the accounts in an app, as it was read there, and a person's yes to it (ticket 33).
//!
//! A yes does nothing in the app. It writes beside each person what was agreed for them and has everybody looked at.
//! Whoever settles an account does by it what would wait for a person otherwise.

use std::collections::{BTreeMap, HashSet};

use hallkeep_core::provisioning::{
    AGREED_FOR, Ended, Kind, Line, Look, NewPreview, NotTheirs, OwnConnection, Part, Preview,
    Previews, ProvisioningFailure, SHOWN_FOR, ShownLine, Side, State, StillUsed, ToRead, UnderWay,
};
use hallkeep_core::{
    Acting, Actor, AppId, Event, Job, MembershipId, Named, NotAllowed, OrganizationId, Permission,
    PreviewId, Ref, SaidNotTheirs, pause_for_new_after,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::answers::{named, named_in};
use crate::called::{if_name_in, name_in, name_part_in};
use crate::error::{Error, Result};
use crate::jobs::attempts;
use crate::manage::each;
use crate::provisioning::names_there;
use crate::scope::{InOrganization, ROWS_AT_ONCE, System, Tx};
use crate::settling::known_account;

fn number(count: i64) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Whether the accounts that are said not to be the person's of the line `s` are others than when it was worked out.
macro_rules! denied_since {
    ($app:literal) => {
        concat!(
            "coalesce((SELECT n.not_theirs FROM app_accounts n WHERE n.organization_id = $1 AND n.app_id = ",
            $app,
            " AND n.membership_id = s.membership_id), '[]') <> coalesce(s.step -> 'not_theirs', '[]')"
        )
    };
}

/// Whether somebody had said of an account in the line `s` that it is not theirs. A line is marked by it, and they are
/// counted by it.
macro_rules! is_denied {
    () => {
        "jsonb_path_exists(s.step, '$.step.**.id ? (@ == $.not_theirs[*].id)')"
    };
}

/// The same of a line that is not kept yet.
fn is_denied(line: &Line) -> Result<bool> {
    fn has(step: &Value, all: &[NotTheirs]) -> bool {
        match step {
            Value::Object(step) => step.iter().any(|(key, value)| {
                let is_one = key == "id" && all.iter().any(|one| *value == one.id.as_str());
                is_one || has(value, all)
            }),
            Value::Array(steps) => steps.iter().any(|step| has(step, all)),
            _ => false,
        }
    }
    let Some(step) = line.step.as_deref().filter(|_| !line.not_theirs.is_empty()) else {
        return Ok(false);
    };
    let step = serde_json::from_str(step).map_err(|_| Error::Refused {
        state: "step".to_owned(),
    })?;
    Ok(has(&step, &line.not_theirs))
}

impl Tx<InOrganization> {
    /// Everybody who can open the app, and whoever is known to have an account there or to have had one when the app was
    /// connected before, all at once. The address is the one that they said is theirs, and whether they have shown
    /// that is not looked at here ([`Self::only_shown`]).
    async fn whom_to_read(&mut self, app: AppId) -> Result<Vec<ToRead>> {
        let rows = sqlx::query(concat!(
            "WITH ",
            names_there!(),
            ", may AS MATERIALIZED (
                SELECT g.membership_id AS id FROM access g
                WHERE g.organization_id = $1 AND g.app_id = $2 AND g.membership_id IS NOT NULL
                UNION
                SELECT i.membership_id FROM access g JOIN group_members i
                    ON i.organization_id = $1 AND i.group_id = g.group_id
                WHERE g.organization_id = $1 AND g.app_id = $2)
            SELECT m.id, m.name::text, m.given_name::text, m.family_name::text,
                CASE WHEN m.address_said THEN m.address::text END AS address,
                n.name_there,
                m.ended_at IS NULL AND may.id IS NOT NULL AND EXISTS (SELECT FROM app_organizations s
                    WHERE s.app_id = $2 AND s.served_organization_id = $1) AS has,
                k.account_id, coalesce(k.known_as, '{}') AS known_as, k.other_id,
                coalesce(k.not_theirs, '[]') AS not_theirs, k.waits::text AS waits, k.only_off IS TRUE AS only_off,
                coalesce(h.ids, '{}') AS had, m.address::text AS shown
            FROM memberships m
            LEFT JOIN may ON may.id = m.id
            LEFT JOIN app_accounts k
                ON k.organization_id = $1 AND k.app_id = $2 AND k.membership_id = m.id
            LEFT JOIN names n ON n.membership_id = m.id
            LEFT JOIN (SELECT membership_id, array_agg(account_id ORDER BY account_id) AS ids
                FROM accounts_once_known WHERE organization_id = $1 AND app_id = $2 GROUP BY membership_id) h
                ON h.membership_id = m.id
            WHERE m.organization_id = $1
                AND (may.id IS NOT NULL AND m.ended_at IS NULL OR k.membership_id IS NOT NULL OR h.ids IS NOT NULL)
            ORDER BY m.id"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| -> Result<ToRead> {
            let side = if row.try_get("has")? {
                Side::Have
            } else {
                Side::HaveNone
            };
            Ok(ToRead {
                known: known_account(row, MembershipId::from_uuid(row.try_get("id")?))?,
                had: row.try_get("had")?,
                shown: row.try_get("shown")?,
                side,
                name: name_in(row, "name")?,
                given_name: name_part_in(row, "given_name")?,
                family_name: name_part_in(row, "family_name")?,
                address: row.try_get("address")?,
                name_there: row.try_get("name_there")?,
                waits: row.try_get("waits")?,
                only_off: row.try_get("only_off")?,
            })
        };
        rows.iter().map(read).collect()
    }

    /// Without the address of whoever has not shown that it is theirs, as [`Tx::profile`] leaves it out: else the page
    /// offers an account that the job then does not make. It is looked at only for those who said to this
    /// organization that it is theirs. Of anybody else the answer must not hang on it (refusal R43).
    async fn only_shown(self, mut all: Vec<ToRead>) -> Result<(Self, Vec<ToRead>)> {
        let organization = OrganizationId::from_uuid(self.organization());
        let said = all.iter().filter(|one| one.address.is_some());
        let members: Vec<Uuid> = said.map(|one| one.known.member.as_uuid()).collect();
        let mut own = self;
        let whose: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
            "SELECT id, person_id, address::text FROM memberships
            WHERE organization_id = $1 AND id = ANY ($2) AND address_said",
        )
        .bind(own.organization())
        .bind(&members)
        .fetch_all(own.connection())
        .await?;
        let mut finding = own.enter(System::FindPerson).await?;
        let shown: Vec<Uuid> = sqlx::query_scalar(
            "SELECT one.member FROM unnest($1::uuid[], $2::uuid[], $3::text[]) one (member, person, address)
            WHERE EXISTS (SELECT FROM person_emails e WHERE e.person_id = one.person AND e.verified_at IS NOT NULL
                AND e.address_key = lower(one.address COLLATE \"C\"))",
        )
        .bind(each(&whose, |(member, ..)| *member))
        .bind(each(&whose, |(_, person, _)| *person))
        .bind(whose.iter().map(|(.., address)| address.as_str()).collect::<Vec<_>>())
        .fetch_all(finding.connection())
        .await?;
        let shown: HashSet<Uuid> = shown.into_iter().collect();
        for one in &mut all {
            if !shown.contains(&one.known.member.as_uuid()) {
                one.address = None;
            }
        }
        Ok((finding.in_organization(organization).await?, all))
    }

    /// Whatever was read of an app, and every yes to it, is of the connection as it was then. With another one there is
    /// none, and what was agreed and is not done yet is a question again. Whoever waits is looked at once more: with this one
    /// it can be something that waits for nobody, such as turning off what was to be deleted.
    pub(crate) async fn take_yeses_back(&mut self, app: AppId) -> Result<()> {
        // Nor is it said of this one that its list could not be read.
        sqlx::query(
            "UPDATE jobs SET last_error = NULL WHERE organization_id = $1 AND app_id = $2
                AND kind = 'read_accounts' AND last_error IS NOT NULL AND done_at IS NOT NULL",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        // Whoever keeps something of an account holds this first.
        sqlx::query(
            "SELECT FROM provisioning WHERE organization_id = $1 AND app_id = $2 FOR NO KEY UPDATE",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        sqlx::query("DELETE FROM provisioning_previews WHERE organization_id = $1 AND app_id = $2")
            .bind(self.organization())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        sqlx::query(
            "WITH these AS MATERIALIZED (
                SELECT membership_id FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND waits IS NOT NULL
                ORDER BY membership_id FOR NO KEY UPDATE)
            UPDATE app_accounts SET wanted = wanted + 1,
                waits_since = CASE WHEN waits ? 'agreed' THEN now() ELSE waits_since END,
                waits = CASE WHEN waits ? 'agreed'
                    THEN jsonb_build_object('step', waits #> '{agreed,step}') ELSE waits END
            WHERE organization_id = $1 AND app_id = $2 AND waits IS NOT NULL
                AND (SELECT count(*) FROM these) > 0",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    async fn put_right(&mut self, app: AppId, id: PreviewId) -> Result<()> {
        sqlx::query(
            "WITH these AS MATERIALIZED (
                SELECT k.membership_id FROM app_accounts k
                JOIN provisioning_steps s ON s.organization_id = $1 AND s.preview_id = $3
                    AND s.membership_id = k.membership_id AND s.step ->> 'kind' = ANY ($4)
                WHERE k.organization_id = $1 AND k.app_id = $2
                ORDER BY k.membership_id FOR NO KEY UPDATE OF k)
            UPDATE app_accounts k SET wanted = k.wanted + 1 FROM these
            WHERE k.organization_id = $1 AND k.app_id = $2 AND k.membership_id = these.membership_id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id.as_uuid())
        .bind(words(Kind::is_put_right))
        .execute(self.connection())
        .await?;
        self.begin_finds(self.organization(), Some(app), None).await
    }

    /// Whoever is asked about is looked at once more, so that no question outlives what somebody has done in the app. Of
    /// those who should have an account, what the app refused is not tried again by itself.
    async fn ask_again(&mut self, app: AppId) -> Result<()> {
        let asked = sqlx::query(
            "WITH these AS MATERIALIZED (
                SELECT membership_id FROM app_accounts WHERE organization_id = $1 AND app_id = $2
                    AND (waits ?| ARRAY['step', 'may_be_there']
                        OR waits ?| ARRAY['refused', 'given_up'] AND seen ->> 'should' = 'have_none')
                ORDER BY membership_id FOR NO KEY UPDATE)
            UPDATE app_accounts k SET wanted = k.wanted + 1 FROM these
            WHERE k.organization_id = $1 AND k.app_id = $2 AND k.membership_id = these.membership_id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        if asked.rows_affected() > 0 {
            self.begin_finds(self.organization(), Some(app), None)
                .await?;
        }
        Ok(())
    }

    async fn keep_lines(&mut self, id: PreviewId, new: &NewPreview) -> Result<()> {
        // Whoever waits for somebody comes first, and each kind is together. Of each, what was said to be not theirs comes
        // first: whoever says yes to many reads the first names.
        let lines = new.lines.iter();
        let lines = lines.map(|line| Ok((line.kind, !is_denied(line)?, line)));
        let mut lines = lines.collect::<Result<Vec<_>>>()?;
        lines.sort_by_key(|(kind, is_last, _)| (*kind, *is_last));
        let lines: Vec<_> = lines.into_iter().map(|(.., line)| line).collect();
        for (at, some) in lines.chunks(ROWS_AT_ONCE).enumerate() {
            let first = i64::try_from(at * ROWS_AT_ONCE).map_err(|_| Error::Busy)?;
            sqlx::query(
                "INSERT INTO provisioning_steps (organization_id, preview_id, place, membership_id, step)
                SELECT $1, $2, ($3 + n - 1)::integer, member,
                    jsonb_build_object('kind', kind, 'should', should, 'step', step::jsonb,
                        'used', used, 'not_theirs', not_theirs)
                FROM unnest($4::uuid[], $5::text[], $6::text[], $7::text[], $8::text[], $9::jsonb[]) WITH ORDINALITY
                    AS each (member, kind, should, step, used, not_theirs, n)",
            )
            .bind(self.organization())
            .bind(id.as_uuid())
            .bind(first)
            .bind(each(some, |line| line.member.map(|(id, _)| id.as_uuid())))
            .bind(each(some, |line| line.kind.as_str()))
            .bind(each(some, |line| line.member.map(|(_, side)| side.as_str())))
            .bind(each(some, |line| line.step.as_deref()))
            .bind(each(some, |line| line.used.as_str()))
            .bind(each(some, |line| Json(&line.not_theirs)))
            .execute(self.connection())
            .await?;
        }
        Ok(())
    }

    /// Whether those who can open the app, and those whose account there is known, are the ones that the preview is of.
    async fn is_of_those_there(&mut self, app: AppId, id: PreviewId) -> Result<bool> {
        let there = self.whom_to_read(app).await?;
        let shown: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT membership_id, step ->> 'should' FROM provisioning_steps
            WHERE organization_id = $1 AND preview_id = $2 AND membership_id IS NOT NULL
            ORDER BY membership_id",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let there = there
            .iter()
            .map(|one| (one.known.member.as_uuid(), one.side.as_str()));
        let shown = shown.iter().map(|(id, side)| (*id, side.as_str()));
        Ok(there.eq(shown))
    }

    /// Whether somebody has said of an account since the preview was worked out that it is not theirs for whom one of these
    /// lines is, or has taken that back. Whoever holds the connection finds the last word on it.
    /// The first people by name of whom somebody had said that an account in their line is not theirs.
    async fn first_denied(
        &mut self,
        id: PreviewId,
        covered: &[&str],
    ) -> Result<Vec<Named<MembershipId>>> {
        let rows = sqlx::query(concat!(
            "SELECT s.membership_id, m.name::text AS name FROM provisioning_steps s
            JOIN memberships m ON m.organization_id = $1 AND m.id = s.membership_id
            WHERE s.organization_id = $1 AND s.preview_id = $2 AND s.step ->> 'kind' = ANY ($3)
                AND s.step -> 'not_theirs' <> '[]' AND ",
            is_denied!(),
            " ORDER BY s.place LIMIT $4"
        ))
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(covered)
        .bind(i64::from(SaidNotTheirs::NAMED))
        .fetch_all(self.connection())
        .await?;
        let named = |row: &PgRow| {
            let id = MembershipId::from_uuid(row.try_get("membership_id")?);
            Ok(Named {
                id,
                name: name_in(row, "name")?,
            })
        };
        rows.iter().map(named).collect()
    }

    async fn is_denied_since(
        &mut self,
        app: AppId,
        id: PreviewId,
        covered: &[&str],
    ) -> Result<bool> {
        Ok(sqlx::query_scalar(concat!(
            "SELECT EXISTS (SELECT FROM provisioning_steps s
                WHERE s.organization_id = $1 AND s.preview_id = $3 AND s.step ->> 'kind' = ANY ($4) AND ",
            denied_since!("$2"),
            ")"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id.as_uuid())
        .bind(covered)
        .fetch_one(self.connection())
        .await?)
    }

    /// Writes beside each person of these kinds what was agreed for them, and beside those of the others what they
    /// wait with. Those of the smaller membership first, as everybody here locks them.
    ///
    /// Whoever should have no account, and has to be looked at or seems to have none, goes on waiting with what they wait
    /// with. It says which account that is, and the step need not. Whose question was answered since is asked nothing by it.
    async fn agree_for_each(
        &mut self,
        app: AppId,
        id: PreviewId,
        [covered, waiting]: [&[&str]; 2],
        by: Uuid,
        now: OffsetDateTime,
    ) -> Result<()> {
        let mut last = Some(Uuid::nil());
        while let Some(after) = last {
            last = sqlx::query_scalar(
                concat!("WITH these AS MATERIALIZED (
                    SELECT membership_id, step -> 'step' AS step, step -> 'should' AS should,
                        step ->> 'kind' = ANY ($4) AS is_covered,
                        step ->> 'should' = 'have_none' AND step ->> 'kind' IN ('asks', 'fits') AS goes_on
                    FROM provisioning_steps s
                    WHERE organization_id = $1 AND preview_id = $2 AND membership_id > $3
                        AND (step ->> 'kind' = ANY ($4) OR step ->> 'kind' = ANY ($5))
                        AND NOT (", denied_since!("$9"), ")
                    ORDER BY membership_id LIMIT $6),
                -- With the end of these and not with each: a table that was just filled is thought to be
                -- empty, and then each row of the preview is held against each of these.
                agreed AS (
                    UPDATE provisioning_steps SET agreed_by = $7, agreed_at = $8
                    WHERE organization_id = $1 AND preview_id = $2 AND membership_id > $3
                        AND membership_id <= (SELECT membership_id FROM these
                            ORDER BY membership_id DESC LIMIT 1)
                        AND step ->> 'kind' = ANY ($4)),
                -- How `Waits` of the crate `scim` is written, which reads this.
                beside AS (
                    INSERT INTO app_accounts AS k
                        (organization_id, app_id, membership_id, wanted, seen, seen_at, waits, waits_since)
                    SELECT $1, $9, membership_id, 1, jsonb_build_object('should', should), $8, CASE WHEN is_covered
                        THEN jsonb_build_object('agreed', jsonb_build_object('step', step, 'until', $10::bigint))
                        ELSE jsonb_build_object('step', step) END, $8
                    FROM these ORDER BY membership_id
                    ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET
                        wanted = k.wanted + 1,
                        -- What a yes would mean hangs on it, and nobody has looked at some of them yet.
                        seen = coalesce(k.seen, excluded.seen), seen_at = coalesce(k.seen_at, excluded.seen_at),
                        -- A yes is to what somebody has read, also where it was said before that it is not theirs.
                        not_theirs = CASE WHEN excluded.waits ? 'agreed' THEN jsonb_path_query_array(k.not_theirs,
                            '$[*] ? (!(@.id == $ids[*]))', jsonb_build_object('ids',
                                jsonb_path_query_array(excluded.waits, '$.**.id'))) ELSE k.not_theirs END,
                        (waits, waits_since) = (SELECT CASE WHEN goes_on THEN k.waits ELSE excluded.waits END,
                                CASE WHEN goes_on THEN k.waits_since ELSE excluded.waits_since END
                            FROM (SELECT k.waits IS NOT NULL AND k.membership_id IN
                                (SELECT membership_id FROM these WHERE goes_on) AS goes_on) one))
                SELECT membership_id FROM these ORDER BY membership_id DESC LIMIT 1"),
            )
            .bind(self.organization())
            .bind(id.as_uuid())
            .bind(after)
            .bind(covered)
            .bind(waiting)
            .bind(i64::try_from(ROWS_AT_ONCE).unwrap_or(i64::MAX))
            .bind(by)
            .bind(now)
            .bind(app.as_uuid())
            .bind((now + AGREED_FOR).unix_timestamp())
            .fetch_optional(self.connection())
            .await?;
        }
        Ok(())
    }
}

/// When somebody said yes to the deletions of the preview `v`. It is one yes to all of them, so any of them says it.
macro_rules! deletions_agreed_at {
    () => {
        "CASE WHEN v.counts ? 'delete' THEN (SELECT s.agreed_at FROM provisioning_steps s
            WHERE s.organization_id = v.organization_id AND s.preview_id = v.id AND s.step ->> 'kind' = 'delete'
            LIMIT 1) END AS deletions_agreed_at"
    };
}

/// Of how many of each kind in the preview `v` somebody had said that an account in it is not theirs. Hardly any line has
/// one of which that was said, and only those are looked into.
macro_rules! denied_in {
    () => {
        concat!(
            "(SELECT coalesce(jsonb_object_agg(kind, many), '{}') FROM (
                SELECT s.step ->> 'kind' AS kind, count(*) AS many FROM provisioning_steps s
                WHERE s.organization_id = v.organization_id AND s.preview_id = v.id
                    AND s.step -> 'not_theirs' <> '[]' AND ",
            is_denied!(),
            " GROUP BY 1) each) AS denied"
        )
    };
}

fn preview(row: &PgRow) -> Result<Preview> {
    let by: Option<Uuid> = row.try_get("agreed_by")?;
    let at: Option<OffsetDateTime> = row.try_get("agreed_at")?;
    let Json(counts): Json<BTreeMap<Kind, u32>> = row.try_get("counts")?;
    let Json(denied): Json<BTreeMap<Kind, u32>> = row.try_get("denied")?;
    let unread: i32 = row.try_get("unread")?;
    let left_out: i32 = row.try_get("left_out")?;
    Ok(Preview {
        id: PreviewId::from_uuid(row.try_get("id")?),
        asked_by: row.try_get("asked_by")?,
        made_at: row.try_get("made_at")?,
        counts,
        denied,
        unread: number(unread.into()),
        left_out: number(left_out.into()),
        agreed: by.zip(at),
        deletions_agreed_at: row.try_get("deletions_agreed_at")?,
    })
}

impl Previews for Store {
    async fn ask_for_preview(&self, by: &Acting, app: &Ref<AppId>) -> Result<()> {
        self.in_organization(by.organization(), |mut tx| async move {
            let app = tx.own_app(app).await?.id;
            tx.may_about(by, Permission::ManageApps, app).await?;
            let with = tx.own_connection(app).await?;
            match with.ok_or(ProvisioningFailure::NotConnected)?.state {
                State::Stopped(why) => return Err(ProvisioningFailure::HasStopped(why).into()),
                State::SettingUp | State::On | State::NewToken => {}
            }
            // After one that was given up within a minute, the new one waits for what is left of it.
            let queued = sqlx::query(
                "INSERT INTO jobs (id, organization_id, kind, app_id, data, key, next_at)
                SELECT gen_random_uuid(), $1, 'read_accounts', $2, jsonb_build_object('asked_by', $3::uuid),
                    concat_ws(' ', 'read_accounts', $2::uuid), greatest(now(), max(j.done_at) + $4)
                FROM jobs j WHERE j.organization_id = $1 AND j.app_id = $2 AND j.kind = 'read_accounts'
                    AND j.last_error IS NOT NULL AND j.done_at > now() - $4
                ON CONFLICT DO NOTHING",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(asker(by.actor()))
            .bind(pause_for_new_after(u32::MAX))
            .execute(tx.connection())
            .await?;
            if queued.rows_affected() == 0 {
                let own = tx.organization();
                let mut all = tx.enter(System::Jobs).await?;
                all.try_look_soon(app).await?;
                tx = all.in_organization(OrganizationId::from_uuid(own)).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn last_look(&self, by: &Acting, app: &Ref<AppId>) -> Result<Look> {
        self.read(by, |mut tx| async move {
            let app = tx.own_app(app).await?.id;
            let last = sqlx::query(
                concat!("SELECT id, asked_by, made_at, counts, unread, cardinality(left_out) AS left_out,
                    agreed_by, agreed_at, ", denied_in!(), ", ", deletions_agreed_at!(), "
                FROM provisioning_previews v
                WHERE organization_id = $1 AND app_id = $2 AND expires_at > now()
                ORDER BY made_at DESC, id DESC LIMIT 1"),
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let under_way: Option<(OffsetDateTime, Option<String>)> = sqlx::query_as(
                "SELECT created_at, last_error FROM jobs
                WHERE organization_id = $1 AND line = 'read_accounts ' || $2::uuid AND done_at IS NULL
                    AND data ->> 'asked_by' IS NOT NULL",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            // A look from after it is kept for as long as this is said.
            let ended: Option<(OffsetDateTime, String)> = sqlx::query_as(
                "SELECT j.done_at, j.last_error FROM jobs j
                WHERE j.organization_id = $1 AND j.app_id = $2 AND j.kind = 'read_accounts'
                    AND j.last_error IS NOT NULL AND j.done_at > now() - interval '7 days'
                    AND j.key = concat_ws(' ', 'read_accounts', $2::uuid)
                    AND NOT EXISTS (SELECT FROM provisioning_previews v
                        WHERE v.organization_id = $1 AND v.app_id = $2 AND v.made_at >= j.done_at)
                ORDER BY j.done_at DESC LIMIT 1",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let ended = ended.filter(|_| under_way.is_none());
            let look = Look {
                ended: ended.map(|(at, why)| Ended { at, why }),
                last: last.as_ref().map(preview).transpose()?,
                under_way: under_way.map(|(since, trouble)| UnderWay { since, trouble }),
            };
            Ok((tx, look))
        })
        .await
    }

    async fn preview_lines(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        id: PreviewId,
        kind: Option<Kind>,
        from: u32,
        limit: u16,
    ) -> Result<Vec<ShownLine>> {
        let is_agent = matches!(by.actor(), Actor::Agent(_));
        self.read(by, |mut tx| async move {
            let app = tx.own_app(app).await?.id;
            let rows = sqlx::query(concat!(
                "SELECT s.place, s.membership_id, m.name::text AS name, m.address::text AS address, s.step ->> 'kind' AS kind, ",
                named_in!("s.step, '$.**.member'"),
                " AS others,
                    s.step ->> 'used' AS used,
                    ",
                is_denied!(),
                " AS is_denied,
                    CASE WHEN NOT $6 THEN nullif(s.step -> 'step', 'null')::text END AS step
                FROM provisioning_steps s
                JOIN provisioning_previews v ON v.organization_id = s.organization_id AND v.id = s.preview_id
                LEFT JOIN memberships m ON m.organization_id = s.organization_id AND m.id = s.membership_id
                WHERE s.organization_id = $1 AND v.app_id = $2 AND s.preview_id = $3 AND s.place >= $4
                    AND v.expires_at > now() AND NOT ($6 AND s.membership_id IS NULL)
                    AND ($7::text IS NULL OR s.step ->> 'kind' = $7)
                ORDER BY s.place LIMIT $5",
            ))
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(id.as_uuid())
            .bind(i64::from(from))
            .bind(i64::from(limit))
            .bind(is_agent)
            .bind(kind.map(Kind::as_str))
            .fetch_all(tx.connection())
            .await?;
            let read = |row: &PgRow| -> Result<ShownLine> {
                let place: i32 = row.try_get("place")?;
                let member: Option<Uuid> = row.try_get("membership_id")?;
                let member = member.map(MembershipId::from_uuid);
                let member = member.zip(if_name_in(row, "name")?);
                let member = member.map(|(id, name)| Named { id, name });
                let mut others = named(row, "others")?;
                others.retain(|one| Some(one) != member.as_ref());
                let kind = Kind::from_word(row.try_get("kind")?);
                let used: Option<String> = row.try_get("used")?;
                Ok(ShownLine {
                    place: number(place.into()),
                    member,
                    address: row.try_get("address")?,
                    others,
                    // A later version has others. Whoever does not know what it is has to look.
                    kind: kind.unwrap_or(Kind::Asks),
                    used: used.map_or(StillUsed::No, |used| {
                        // What a later version says is not known here.
                        StillUsed::from_word(&used).unwrap_or(StillUsed::Unsure)
                    }),
                    is_denied: row.try_get("is_denied")?,
                    step: row.try_get("step")?,
                })
            };
            let lines = rows.iter().map(read).collect::<Result<_>>()?;
            Ok((tx, lines))
        })
        .await
    }

    async fn agree_to_preview(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        id: PreviewId,
        part: Part,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.hold_app(app).await?;
            tx.hold_connection(app).await?;
            let is = tx.provisioned(app).await?;
            let is = is.ok_or(ProvisioningFailure::NotConnected)?;
            if let State::Stopped(why) = is.state {
                return Err(ProvisioningFailure::HasStopped(why).into());
            }
            let old = || Error::from(ProvisioningFailure::PreviewOld);
            let shown = sqlx::query(
                concat!("SELECT id, asked_by, made_at, counts, unread, cardinality(left_out) AS left_out,
                    agreed_by, agreed_at, ", denied_in!(), ", ", deletions_agreed_at!(), "
                FROM provisioning_previews v
                WHERE organization_id = $1 AND app_id = $2 AND id = $3 AND made_at > $4
                    AND NOT EXISTS (SELECT FROM provisioning_steps s WHERE s.organization_id = $1
                        AND s.preview_id = $3 AND s.agreed_at IS NOT NULL AND s.step ->> 'kind' = ANY ($5))"),
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(id.as_uuid())
            .bind(now - SHOWN_FOR)
            .bind(words(|kind| part.covers(kind)))
            .fetch_optional(tx.connection())
            .await?;
            let shown = preview(&shown.ok_or_else(old)?)?;
            let mut counts = shown.counts;
            counts.retain(|kind, _| part.covers(*kind));
            let (is_right, waiting) = match part {
                Part::Usual => {
                    let is_first = shown.agreed.is_none() && is.state != State::NewToken;
                    let is_right = is_first && tx.is_of_those_there(app, id).await?;
                    (is_right, words(|kind| matches!(kind, Kind::Asks | Kind::Delete)))
                }
                // Whoever came back since has an account that stays, which is seen when it is their turn.
                Part::Deletions => {
                    let is_right = shown.agreed.is_some() && is.state == State::On;
                    (is_right && !counts.is_empty(), Vec::new())
                }
            };
            let covered = words(|kind| part.covers(kind));
            if !is_right || tx.is_denied_since(app, id, &covered).await? {
                return Err(old());
            }
            let whose = asker(by.actor()).ok_or(NotAllowed::Permission)?;
            let many = shown.denied.iter().filter(|(kind, _)| part.covers(**kind));
            let not_theirs = SaidNotTheirs {
                many: many.map(|(_, many)| many).sum(),
                first: tx.first_denied(id, &covered).await?,
            };
            if part == Part::Usual {
                sqlx::query(
                    "UPDATE provisioning_previews SET agreed_by = $3, agreed_at = $4
                    WHERE organization_id = $1 AND id = $2",
                )
                .bind(tx.organization())
                .bind(id.as_uuid())
                .bind(whose)
                .bind(now)
                .execute(tx.connection())
                .await?;
                sqlx::query(
                    "UPDATE provisioning SET agreed_at = coalesce(agreed_at, $3)
                    WHERE organization_id = $1 AND app_id = $2",
                )
                .bind(tx.organization())
                .bind(app.as_uuid())
                .bind(now)
                .execute(tx.connection())
                .await?;
            }
            tx.agree_for_each(app, id, [&covered, &waiting], whose, now)
                .await?;
            tx.begin_finds(tx.organization(), Some(app), None).await?;
            let event = Event::AccountsAgreed {
                app: is.app,
                preview: id,
                part,
                counts,
                not_theirs,
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, ()))
        })
        .await
    }
}

impl Store {
    /// Who is looked for in an app's list. What it is read for is of this moment, so this comes after the list.
    pub async fn who_is_to_read(&self, owner: OrganizationId, app: AppId) -> Result<Vec<ToRead>> {
        self.in_organization(owner, |mut tx| async move {
            let found = tx.whom_to_read(app).await?;
            tx.only_shown(found).await
        })
        .await
    }

    /// Whether a look that nobody asked for has to wait, since accounts are still being made by a list that was read
    /// before. Then the job is as if it had not been taken, until later.
    pub async fn look_comes_too_early(
        &self,
        job: &Job,
        owner: OrganizationId,
        app: AppId,
    ) -> Result<bool> {
        self.in_organization(owner, |mut tx| async move {
            let waits = sqlx::query(
                "UPDATE jobs SET attempts = 0, next_at = now() + interval '10 minutes'
                WHERE organization_id = $1 AND id = $3 AND attempts = $4 AND done_at IS NULL
                    AND EXISTS (SELECT FROM jobs WHERE organization_id = $1
                        AND line = 'settle_account ' || $2::uuid AND done_at IS NULL AND attempts <= 1)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(job.id.as_uuid())
            .bind(attempts(job))
            .execute(tx.connection())
            .await?;
            Ok((tx, waits.rows_affected() == 1))
        })
        .await
    }

    /// Queues one more look at the app's list, for when those have their accounts who are made one by a list that is
    /// read now. Whatever somebody made by hand meanwhile is found by it.
    pub async fn look_again_later(&self, owner: OrganizationId, app: AppId) -> Result<()> {
        self.in_organization(owner, |mut tx| async move {
            sqlx::query(
                "INSERT INTO jobs (id, organization_id, kind, app_id, key, next_at)
                VALUES (gen_random_uuid(), $1, 'read_accounts', $2,
                    concat_ws(' ', 'read_accounts', $2::uuid, 'by itself'), now() + interval '10 minutes')
                ON CONFLICT DO NOTHING",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }

    /// Keeps what was worked out, in the place of what nobody said yes to before. The answer is no when the app is
    /// connected otherwise by now, so that it has to be read anew.
    ///
    /// Of a look that nobody asked for it has put right what waits for nobody, where somebody has turned that on. Each is
    /// looked at by itself first, as after any change here.
    pub async fn keep_preview(
        &self,
        (owner, app): (OrganizationId, AppId),
        with: &OwnConnection,
        new: &NewPreview,
    ) -> Result<bool> {
        let mut counts: BTreeMap<Kind, u32> = BTreeMap::new();
        for line in &new.lines {
            *counts.entry(line.kind).or_default() += 1;
        }
        let counts = &counts;
        self.in_organization(owner, |mut tx| async move {
            let held = tx.hold_as_found(app, with).await?;
            let is = tx.own_connection(app).await?;
            let puts_right = is.as_ref().is_some_and(|is| is.connection.puts_right);
            let is_as_read = is.is_some_and(|is| {
                (is.connection.closing, is.needs_full_name)
                    == (with.connection.closing, with.needs_full_name)
            });
            if !matches!(held, Some(State::SettingUp | State::On)) || !is_as_read {
                return Ok((tx, false));
            }
            // One that is read by itself takes none away that somebody may be looking at.
            sqlx::query(
                "DELETE FROM provisioning_previews WHERE organization_id = $1 AND app_id = $2
                    AND agreed_at IS NULL AND (asked_by IS NULL OR $3)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(new.asked_by.is_some())
            .execute(tx.connection())
            .await?;
            let id = PreviewId::new();
            sqlx::query(
                "INSERT INTO provisioning_previews
                    (organization_id, app_id, id, print, asked_by, counts, unread, left_out)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(id.as_uuid())
            .bind(new.print.as_slice())
            .bind(new.asked_by)
            .bind(Json(counts))
            .bind(i32::try_from(new.unread).unwrap_or(i32::MAX))
            .bind(&new.left_out)
            .execute(tx.connection())
            .await?;
            tx.keep_lines(id, new).await?;
            if puts_right && new.asked_by.is_none() && held == Some(State::On) {
                tx.put_right(app, id).await?;
            }
            if new.asked_by.is_none() && held == Some(State::On) {
                tx.ask_again(app).await?;
            }
            Ok((tx, true))
        })
        .await
    }
}

/// None for whoever runs the machine, who is nobody of the organization.
fn asker(by: Actor) -> Option<Uuid> {
    match by {
        Actor::Person(id) => Some(id.as_uuid()),
        Actor::Agent(id) => Some(id.as_uuid()),
        Actor::Operator | Actor::System => None,
    }
}

fn words(which: impl Fn(Kind) -> bool) -> Vec<&'static str> {
    let kinds = Kind::ALL.iter().copied().filter(|kind| which(*kind));
    kinds.map(Kind::as_str).collect()
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests;
