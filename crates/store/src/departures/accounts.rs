//! What has become of the accounts of somebody who leaves, in the apps where Hallkeep looks after them (ticket 33).
//! It says done only where the app has shown it. `Waits` of the crate `scim` is written as this reads it.

use std::collections::HashMap;

use hallkeep_core::{AccountNow, AccountState, AppLeft, MembershipId, Part};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use super::{READS_ONE_FOR, Reading};
use crate::error::{Error, Result};
use crate::scope::{InOrganization, Tx};

/// One row for each app of these that was or is looked after.
const ACCOUNTS: &str = "SELECT a.id AS app_id,
    p.app_id IS NOT NULL AS is_connected,
    p.agreed_at IS NOT NULL AS is_agreed,
    p.stopped IS NOT NULL AS is_stopped,
    coalesce(p.closing = 'delete', false) AS deletes,
    coalesce(p.ways ->> 'external_ids' = 'not_kept', false) AS keeps_no_id,
    EXISTS (SELECT FROM accounts_once_known o
        WHERE o.organization_id = $1 AND o.app_id = a.id AND o.membership_id = $2) AS was_known,
    k.membership_id IS NOT NULL AS has_row,
    k.seen ->> 'should' AS should,
    coalesce((k.seen ->> 'wanted')::bigint = k.wanted, false) AS is_current,
    coalesce(jsonb_typeof(k.seen -> 'account') = 'object', false) AS is_there,
    coalesce((k.seen #>> '{account,is_open}')::boolean, false) AS is_open,
    -- One that is known by its number was looked for there: nothing open is found of it.
    coalesce((k.seen ->> 'closed')::boolean, false) OR k.account_id IS NOT NULL AS was_closed,
    k.seen_at,
    k.waits::text AS waits,
    coalesce(k.waits ? 'agreed', false) AS is_said,
    coalesce(k.waits #> '{step,close}' IS NOT NULL OR coalesce(k.waits #>> '{refused,step,close,how}',
        k.waits #>> '{given_up,step,close,how}') = 'delete', false) AS takes_a_yes,
    k.unsure_since IS NOT NULL AS is_unsure,
    coalesce(k.only_off, false) AS said_off,
    coalesce(jsonb_array_length(coalesce(k.waits #> '{step,unclear,several_accounts}',
        k.waits #> '{refused,step,unclear,several_accounts}',
        k.waits #> '{given_up,step,unclear,several_accounts}')), 0) AS several
FROM unnest($3::uuid[]) a (id)
LEFT JOIN provisioning p ON p.organization_id = $1 AND p.app_id = a.id
LEFT JOIN app_accounts k
    ON k.organization_id = $1 AND k.app_id = a.id AND k.membership_id = $2";

impl Tx<InOrganization> {
    /// Says of each app what has become of the member's account there. It is a part of the report of its own.
    pub(super) async fn read_accounts<'a>(
        &mut self,
        on: &mut Reading,
        member: MembershipId,
        apps: impl Iterator<Item = &'a mut AppLeft> + Send,
    ) -> Result<()> {
        const PARTS: [Part; 1] = [Part::Accounts];
        let apps: Vec<_> = apps.collect();
        if apps.is_empty() || !self.begins(on, &PARTS, READS_ONE_FOR, "").await? {
            return Ok(());
        }
        let ids: Vec<Uuid> = apps.iter().map(|app| app.app.id.as_uuid()).collect();
        let read = sqlx::query(ACCOUNTS)
            .bind(self.organization())
            .bind(member.as_uuid())
            .bind(ids)
            .fetch_all(self.connection())
            .await
            .map_err(Error::from)
            .and_then(|rows| rows.iter().map(account).collect::<Result<Vec<_>>>());
        let read: Vec<_> = self.ends(on, &PARTS, read, "").await?;
        let mut read: HashMap<_, _> = read.into_iter().collect();
        for app in apps {
            let (account, several) = read.remove(&app.app.id.as_uuid()).unwrap_or_default();
            app.account = account;
            // What was so as they left stays in the report.
            app.accounts_then = app.accounts_then.max(several);
        }
        Ok(())
    }
}

/// The app, what became of the account there, and how many were theirs where that was more than one.
fn account(row: &PgRow) -> Result<(Uuid, (Option<AccountNow>, u32))> {
    let flag = |column: &str| row.try_get::<bool, _>(column);
    let several: i32 = row.try_get("several")?;
    let app: Uuid = row.try_get("app_id")?;
    let several = u32::try_from(several)
        .ok()
        .filter(|many| *many > 1)
        .unwrap_or_default();
    let was_known = flag("was_known")?;
    let is_looked_after = flag("is_connected")? && flag("is_agreed")?;
    let now = |state| AccountNow {
        state,
        at: None,
        waits: None,
        is_only_off: false,
        keeps_no_id: false,
        is_stopped: false,
        was_looked_after: false,
    };
    if !is_looked_after {
        let by_hand = (was_known && !flag("is_connected")?).then(|| AccountNow {
            was_looked_after: true,
            ..now(AccountState::ByHand)
        });
        return Ok((app, (by_hand, several)));
    }
    let should: Option<&str> = row.try_get("should")?;
    let waits: Option<String> = row.try_get("waits")?;
    let is_stopped = flag("is_stopped")?;
    let state = if should == Some("stays") {
        AccountState::Stays
    } else if !flag("has_row")? {
        if was_known {
            AccountState::NotSure
        } else {
            AccountState::NoneKnown
        }
    } else if should == Some("have_none") && waits.is_some() && !flag("is_said")? {
        if flag("takes_a_yes")? {
            AccountState::Waits
        } else {
            AccountState::NotSure
        }
    } else if should == Some("have_none") && waits.is_none() && flag("is_current")? {
        if flag("is_unsure")? || flag("is_open")? {
            AccountState::NotSure
        } else if flag("is_there")? || flag("was_closed")? {
            AccountState::Closed
        } else {
            AccountState::NoneKnown
        }
    } else if is_stopped {
        AccountState::NotSure
    } else {
        AccountState::BeingClosed
    };
    let account = AccountNow {
        at: (state == AccountState::Closed)
            .then(|| row.try_get("seen_at"))
            .transpose()?,
        waits: waits.filter(|_| matches!(state, AccountState::Waits | AccountState::NotSure)),
        // A yes to turning it off and no more says so however the account is by now.
        is_only_off: flag("deletes")?
            && should == Some("have_none")
            && matches!(state, AccountState::Closed | AccountState::Waits)
            && (flag("said_off")? || flag("is_there")? && !flag("is_open")?),
        keeps_no_id: flag("keeps_no_id")?,
        is_stopped,
        was_looked_after: was_known && !flag("has_row")?,
        ..now(state)
    };
    Ok((app, (Some(account), several)))
}
