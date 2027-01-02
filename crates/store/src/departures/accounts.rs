//! What has become of the accounts of somebody who leaves, in the apps where Hallkeep looks after them (ticket 33).
//! It says done only where the app has shown it. `Waits` of the crate `scim` is written as this reads it.

use std::collections::HashMap;

use hallkeep_core::provisioning::Stopped;
use hallkeep_core::{AccountNow, AccountState, AppLeft, MembershipId, Part, Role};
use sqlx::AssertSqlSafe;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{READS_ONE_FOR, Reading};
use crate::error::Result;
use crate::scope::{InOrganization, Tx};

/// One row for each of these apps that was or is looked after, as one value. `$1` is the organization and `$2` the
/// membership.
pub(super) fn accounts_sql(apps: &str) -> String {
    format!(
        "SELECT coalesce(jsonb_agg(one), '[]') FROM ({}) one",
        format_args!(
            "SELECT a.id AS app_id,
    p.app_id IS NOT NULL AS is_connected,
    p.agreed_at IS NOT NULL AS is_agreed,
    p.stopped,
    coalesce(p.closing = 'delete', false) AS deletes,
    coalesce(p.ways ->> 'external_ids' = 'not_kept', false) AS keeps_no_id,
    EXISTS (SELECT FROM accounts_once_known o
        WHERE o.organization_id = $1 AND o.app_id = a.id AND o.membership_id = $2) AS was_known,
    coalesce(p.own_workspace, false) AS is_own,
    coalesce(p.said_by_owner, false) AS said_by_owner,
    k.membership_id IS NOT NULL AS has_row,
    k.seen ->> 'should' AS should,
    coalesce((k.seen ->> 'wanted')::bigint = k.wanted, false) AS is_current,
    coalesce(jsonb_typeof(k.seen -> 'account') = 'object', false) AS is_there,
    coalesce((k.seen #>> '{{account,is_open}}')::boolean, false) AS is_open,
    -- One that is known by its number was looked for there: nothing open is found of it.
    coalesce((k.seen ->> 'closed')::boolean, false) OR k.account_id IS NOT NULL AS was_closed,
    k.seen_at,
    k.waits::text AS waits,
    coalesce(k.waits ? 'agreed', false) AS is_said,
    coalesce(k.waits #> '{{step,close}}' IS NOT NULL OR coalesce(k.waits #>> '{{refused,step,close,how}}',
        k.waits #>> '{{given_up,step,close,how}}') = 'delete', false) AS takes_a_yes,
    k.unsure_since IS NOT NULL AS is_unsure,
    coalesce(k.only_off, false) AS said_off,
    coalesce(k.waits #> '{{step,unclear,several_accounts}}',
        k.waits #> '{{refused,step,unclear,several_accounts}}',
        k.waits #> '{{given_up,step,unclear,several_accounts}}', '[]') AS several,
    CASE WHEN k.unsure_since IS NOT NULL OR k.waits ? 'may_be_there'
        THEN k.known_as[cardinality(k.known_as)]::text END AS sought
FROM unnest({apps}) a (id)
LEFT JOIN provisioning p ON p.organization_id = $1 AND p.app_id = a.id
LEFT JOIN app_accounts k
    ON k.organization_id = $1 AND k.app_id = a.id AND k.membership_id = $2
WHERE p.app_id IS NOT NULL OR EXISTS (SELECT FROM accounts_once_known o
    WHERE o.organization_id = $1 AND o.app_id = a.id AND o.membership_id = $2)"
        )
    )
}

/// What is kept of somebody's account in one app, as far as the report goes by it.
#[derive(Default, serde::Deserialize)]
pub(super) struct AccountRow {
    app_id: Uuid,
    is_connected: bool,
    is_agreed: bool,
    /// A word of a later version is a reason that is not known here.
    stopped: Option<String>,
    deletes: bool,
    keeps_no_id: bool,
    was_known: bool,
    is_own: bool,
    said_by_owner: bool,
    has_row: bool,
    should: Option<String>,
    is_current: bool,
    is_there: bool,
    is_open: bool,
    was_closed: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    seen_at: Option<OffsetDateTime>,
    waits: Option<String>,
    is_said: bool,
    takes_a_yes: bool,
    is_unsure: bool,
    said_off: bool,
    /// The app's ids for them, where more than one is theirs.
    several: Vec<String>,
    /// The address that an account would have that was to be made, when nobody heard whether it was.
    sought: Option<String>,
}

/// Says of each app what these rows say of the account there. `had` is the highest role of whoever leaves.
pub(super) fn say<'a>(
    rows: Vec<AccountRow>,
    apps: impl Iterator<Item = &'a mut AppLeft>,
    had: Role,
) {
    let read = rows.into_iter().map(|row| (row.app_id, row));
    let mut read: HashMap<_, _> = read.collect();
    for app in apps {
        let row = read.remove(&app.app.id.as_uuid());
        app.account = row.as_ref().and_then(|row| account(row, had));
        // What was so as they left stays in the report.
        let several = row.map(|row| row.several.len()).filter(|many| *many > 1);
        let several = u32::try_from(several.unwrap_or_default()).unwrap_or(u32::MAX);
        app.accounts_then = app.accounts_then.max(several);
    }
}

impl Tx<InOrganization> {
    /// Says of each app what has become of the member's account there. It is a part of the report of its own.
    pub(super) async fn read_accounts<'a>(
        &mut self,
        on: &mut Reading,
        member: MembershipId,
        had: Role,
        apps: impl Iterator<Item = &'a mut AppLeft> + Send,
    ) -> Result<()> {
        const PARTS: [Part; 1] = [Part::Accounts];
        let apps: Vec<_> = apps.collect();
        if apps.is_empty() || !self.begins(on, &PARTS, READS_ONE_FOR, "").await? {
            return Ok(());
        }
        let ids: Vec<Uuid> = apps.iter().map(|app| app.app.id.as_uuid()).collect();
        let sql = accounts_sql("$3::uuid[]");
        let read = sqlx::query_scalar::<_, Json<Vec<AccountRow>>>(AssertSqlSafe(sql))
            .bind(self.organization())
            .bind(member.as_uuid())
            .bind(ids)
            .fetch_one(self.connection())
            .await;
        let read = self.ends(on, &PARTS, read.map_err(Into::into), "").await?;
        say(read.0, apps.into_iter(), had);
        Ok(())
    }
}

/// What became of the account there. None where nothing is done in the app by Hallkeep, and nothing was.
fn account(row: &AccountRow, had: Role) -> Option<AccountNow> {
    let now = |state| AccountNow {
        state,
        at: None,
        waits: None,
        is_only_off: false,
        keeps_no_id: false,
        is_stopped: false,
        stopped_by: None,
        was_open: false,
        was_looked_after: false,
        ids: Vec::new(),
        sought: None,
        asks_first: false,
    };
    if !(row.is_connected && row.is_agreed) {
        return row.was_known.then(|| AccountNow {
            was_looked_after: true,
            ..now(AccountState::ByHand)
        });
    }
    let should = row.should.as_deref();
    let state = if should == Some("stays") {
        AccountState::Stays
    } else if !row.has_row {
        if row.was_known {
            AccountState::NotSure
        } else {
            AccountState::NoneKnown
        }
    } else if should == Some("have_none") && row.waits.is_some() && !row.is_said {
        if row.takes_a_yes {
            AccountState::Waits
        } else {
            AccountState::NotSure
        }
    } else if should == Some("have_none") && row.waits.is_none() && row.is_current {
        if row.is_unsure || row.is_open {
            AccountState::NotSure
        } else if row.is_there || row.was_closed {
            AccountState::Closed
        } else {
            AccountState::NoneKnown
        }
    } else if row.stopped.is_some() {
        AccountState::NotSure
    } else {
        AccountState::BeingClosed
    };
    // Of whoever loses the app at a workspace that nobody has spoken for, a person is asked. For an owner only an owner's
    // word counts. It is asked at the first look since they left.
    let asks = !row.is_own || (had == Role::Owner && !row.said_by_owner);
    let asks_first =
        asks && state == AccountState::BeingClosed && !row.is_said && should != Some("have_none");
    let state = if asks_first {
        AccountState::Waits
    } else {
        state
    };
    // A yes to turning it off and no more says so however the account is by now.
    let is_only_off = row.deletes
        && should == Some("have_none")
        && matches!(state, AccountState::Closed | AccountState::Waits)
        && (row.said_off || row.is_there && !row.is_open);
    let waits = row
        .waits
        .clone()
        .filter(|_| matches!(state, AccountState::Waits | AccountState::NotSure));
    Some(AccountNow {
        at: row.seen_at.filter(|_| state == AccountState::Closed),
        waits,
        is_only_off,
        keeps_no_id: row.keeps_no_id,
        is_stopped: row.stopped.is_some(),
        stopped_by: row.stopped.as_deref().and_then(Stopped::from_word),
        was_open: row.is_open,
        // What is found where the app is connected now says nothing of one that they had at another address.
        was_looked_after: row.was_known && (!row.has_row || state == AccountState::NoneKnown),
        ids: row.several.clone(),
        asks_first,
        sought: row
            .sought
            .clone()
            .filter(|_| state == AccountState::NotSure),
        ..now(state)
    })
}
