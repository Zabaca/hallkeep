//! How the apps are connected whose accounts Hallkeep looks after, and what is known of each account (ticket 33).

use hallkeep_core::provisioning::{
    Closing, Connection, ConnectionChange, EverybodyStorage, KnownAccount, OwnConnection,
    ProvisionedApp, Provisioning, ProvisioningFailure, SealedToken, Somebody, State, Stopped,
    ToSeeTo, Who, disconnected, forgotten, is_one_place, tried_again, whose_workspace,
};
use hallkeep_core::{
    Acting, AppId, Event, Failure, InvitationId, MayTry, MembershipId, OrganizationId, Permission,
    Ref, Role,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::{each, mention};
use crate::organization::expected;
use crate::scope::{InOrganization, Tx};
use crate::settling::{known_account, not_theirs};

impl From<ProvisioningFailure> for Error {
    fn from(why: ProvisioningFailure) -> Self {
        Failure::Provisioning(why).into()
    }
}

/// What a later version wrote is nothing that this one can go by.
fn known<T>(read: Option<T>) -> Result<T> {
    read.ok_or_else(|| Failure::Fault.into())
}

pub(crate) fn connection(row: &PgRow) -> Result<Connection> {
    let ways: Value = row.try_get("ways")?;
    Ok(Connection {
        address: row.try_get("address")?,
        ways: known(serde_json::from_value(ways).ok())?,
        closing: known(Closing::from_word(row.try_get("closing")?))?,
        puts_right: row.try_get("puts_right")?,
    })
}

/// The step that waits, also where the app refused it or did not do it for a day.
macro_rules! step_of {
    () => {
        "coalesce(waits -> 'step', waits #> '{refused,step}', waits #> '{given_up,step}')"
    };
}

/// Whether somebody waits for nothing but that it cannot be told whether their account is still used. How `Waits` of the crate
/// `scim` is written, and the same as `was_only_whether_used` of the program, which reads it. Where the app did not turn it off
/// when somebody had said yes to that (`only_off`), a person is asked about deleting it once the rest is said.
macro_rules! waits_only_for_whose {
    () => {
        concat!(
            "coalesce(",
            step_of!(),
            " #>> '{close,how}' = 'deactivate' AND (",
            step_of!(),
            " #>> '{close,account,is_open}')::boolean AND (",
            step_of!(),
            " #>> '{close,by}' = 'external_id' OR ",
            step_of!(),
            " #>> '{close,by}' <> 'address' AND ",
            step_of!(),
            " #> '{close,strange}' = '[]') AND seen ->> 'should' = 'have_none', false)"
        )
    };
}

/// What stands in the place of why it has stopped while nobody knows yet whether a new token is for the same app.
/// It is in `save_connection` as well.
const NEW_TOKEN: &str = "new_token";

fn state(row: &PgRow) -> Result<State> {
    let agreed_at: Option<OffsetDateTime> = row.try_get("agreed_at")?;
    let stopped: Option<String> = row.try_get("stopped")?;
    Ok(match stopped {
        Some(why) if why == NEW_TOKEN => State::NewToken,
        Some(why) => State::Stopped(known(Stopped::from_word(&why))?),
        None if agreed_at.is_some() => State::On,
        None => State::SettingUp,
    })
}

impl Provisioning for Store {
    async fn provisioning(&self, by: &Acting, app: &Ref<AppId>) -> Result<Option<ProvisionedApp>> {
        self.read(by, |mut tx| async move {
            // An app that is not there is told as that.
            let app = tx.own_app(app).await?.id;
            let found = tx.provisioned(app).await?;
            Ok((tx, found))
        })
        .await
    }

    async fn may_try_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        address: &str,
        now: OffsetDateTime,
    ) -> Result<MayTry> {
        self.in_organization(by.organization(), |mut tx| async move {
            let app = tx.own_app(app).await?.id;
            tx.may_about(by, Permission::ManageApps, app).await?;
            tx.is_alone_at(app, address).await?;
            Ok((tx, ()))
        })
        .await?;
        self.may_try_an_app(by.organization(), now).await
    }

    async fn change_provisioning(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &ConnectionChange,
    ) -> Result<ProvisionedApp> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let is = tx.change_connection(by, app, version, change).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn provisioning_to_see_to(&self, by: &Acting) -> Result<Vec<ToSeeTo>> {
        self.read(by, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT a.id, a.name::text AS name, a.title::text AS title, c.stopped,
                    count(k.waits) FILTER (WHERE NOT k.waits ?| ARRAY['agreed', 'not_told']
                        AND k.seen ->> 'should' IS DISTINCT FROM 'stays') AS waiting,
                    count(k.waits) FILTER (WHERE k.waits ?| ARRAY['refused', 'given_up']
                        AND k.seen ->> 'should' IS DISTINCT FROM 'stays') AS not_done
                FROM provisioning c
                JOIN apps a ON a.id = c.app_id
                LEFT JOIN app_accounts k ON k.organization_id = $1 AND k.app_id = c.app_id
                WHERE c.organization_id = $1
                GROUP BY a.id, c.stopped
                HAVING c.stopped IS NOT NULL OR count(k.waits) FILTER (WHERE NOT k.waits ?| ARRAY['agreed', 'not_told']
                    AND k.seen ->> 'should' IS DISTINCT FROM 'stays') > 0
                ORDER BY a.title, a.id",
            )
            .bind(tx.organization())
            .fetch_all(tx.connection())
            .await?;
            let apps = rows.iter().map(to_see_to).collect::<Result<Vec<_>>>()?;
            Ok((tx, apps))
        })
        .await
    }

    async fn try_accounts_again(&self, by: &Acting, app: &Ref<AppId>) -> Result<ProvisionedApp> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let id = tx.hold_app(app).await?;
            tx.hold_connection(id).await?;
            let is = tx.provisioned(id).await?;
            let is = is.ok_or(ProvisioningFailure::NotConnected)?;
            let again = sqlx::query(
                "WITH these AS MATERIALIZED (
                    SELECT membership_id FROM app_accounts
                    WHERE organization_id = $1 AND app_id = $2 AND waits ?| ARRAY['refused', 'given_up']
                    ORDER BY membership_id FOR NO KEY UPDATE)
                UPDATE app_accounts SET wanted = wanted + 1,
                    waits = CASE WHEN waits ? 'refused' THEN jsonb_set(waits, '{refused,again}', 'true')
                        ELSE jsonb_set(waits, '{given_up,again}', 'true') END
                WHERE organization_id = $1 AND app_id = $2
                    AND membership_id = ANY (ARRAY(SELECT membership_id FROM these))",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .execute(tx.connection())
            .await?;
            tx.begin_finds(tx.organization(), Some(id), None).await?;
            let event = Event::AppChanged {
                app: is.app.clone(),
                changes: tried_again(again.rows_affected()),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn say_whose_workspace(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        closes: Option<u32>,
    ) -> Result<ProvisionedApp> {
        self.change(by, Permission::ManageApps, |mut tx, own| async move {
            let id = tx.hold_app(app).await?;
            expected(version, tx.app_version(id).await?)?;
            tx.hold_connection(id).await?;
            let was = tx.provisioned(id).await?;
            let was = was.ok_or(ProvisioningFailure::NotConnected)?;
            // An owner says it for owners too, when it was said for everybody else.
            let by_owner = closes.is_some() && own.reaches(Role::Owner);
            if was.own_workspace == closes.is_some() && (was.said_by_owner || !by_owner) {
                return Ok((tx, was));
            }
            let closed = was.closed_by_word_of(own.role());
            if closes.is_some_and(|closes| closes != closed) {
                return Err(ProvisioningFailure::ClosesOthers(closed).into());
            }
            sqlx::query(
                "UPDATE provisioning SET own_workspace = $3, said_by_owner = $4
                WHERE organization_id = $1 AND app_id = $2",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .bind(closes.is_some())
            .bind(by_owner)
            .execute(tx.connection())
            .await?;
            if closes.is_some() {
                tx.look_at_whoever_waited_for_that(id).await?;
            } else {
                // Whatever was agreed to delete was agreed to as nobody else's.
                tx.take_yeses_back(id).await?;
            }
            tx.begin_finds(tx.organization(), Some(id), None).await?;
            tx.count_app_change(id).await?;
            let is = tx.provisioned(id).await?;
            let is = is.ok_or(ProvisioningFailure::NotConnected)?;
            let event = Event::AppChanged {
                app: is.app.clone(),
                changes: whose_workspace(closes, is.connection.closing, was.own_workspace),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn remove_provisioning(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
    ) -> Result<ProvisionedApp> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let id = tx.hold_app(app).await?;
            expected(version, tx.app_version(id).await?)?;
            let was = tx.forget_connection(id).await?;
            tx.count_app_change(id).await?;
            let gone = std::iter::once(disconnected(&was.connection));
            let event = Event::AppChanged {
                app: was.app.clone(),
                changes: gone.chain(forgotten(was.known)).collect(),
            };
            tx.record(by.actor(), &event).await?;
            Ok((tx, was))
        })
        .await
    }

    async fn connection_of(
        &self,
        owner: OrganizationId,
        app: AppId,
    ) -> Result<Option<OwnConnection>> {
        self.in_organization(owner, |mut tx| async move {
            let found = tx.own_connection(app).await?;
            Ok((tx, found))
        })
        .await
    }

    async fn stop_provisioning(
        &self,
        owner: OrganizationId,
        app: AppId,
        found_with: &OwnConnection,
        why: Stopped,
    ) -> Result<bool> {
        self.in_organization(owner, |mut tx| async move {
            let is = tx.hold_as_found(app, found_with).await?;
            if !matches!(is, Some(State::SettingUp | State::On | State::NewToken)) {
                return Ok((tx, false));
            }
            sqlx::query(
                "UPDATE provisioning SET stopped = $3 WHERE organization_id = $1 AND app_id = $2",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(why.as_str())
            .execute(tx.connection())
            .await?;
            Ok((tx, true))
        })
        .await
    }

    async fn known_accounts(
        &self,
        owner: OrganizationId,
        app: AppId,
        members: &[MembershipId],
    ) -> Result<Vec<KnownAccount>> {
        self.in_organization(owner, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT membership_id, account_id, known_as, other_id, not_theirs FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY ($3)
                ORDER BY membership_id",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(each(members, |one| one.as_uuid()))
            .fetch_all(tx.connection())
            .await?;
            let read = |row: &PgRow| {
                let member = MembershipId::from_uuid(row.try_get("membership_id")?);
                known_account(row, member)
            };
            let found = rows.iter().map(read).collect::<Result<_>>()?;
            Ok((tx, found))
        })
        .await
    }

    async fn note_told(
        &self,
        owner: OrganizationId,
        app: AppId,
        found_with: &OwnConnection,
        member: MembershipId,
        names: &[&str],
        is_unsure: bool,
    ) -> Result<()> {
        self.in_organization(owner, |mut tx| async move {
            tx.hold_connection_at(app, found_with.place).await?;
            sqlx::query(
                "INSERT INTO app_accounts AS k
                    (organization_id, app_id, membership_id, known_as, unsure_since)
                VALUES ($1, $2, $3, last_names($4), CASE WHEN $5 THEN clock_timestamp() END)
                ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET
                    known_as = last_names(k.known_as || excluded.known_as),
                    unsure_since = coalesce(excluded.unsure_since, k.unsure_since)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(member.as_uuid())
            .bind(names)
            .bind(is_unsure)
            .execute(tx.connection())
            .await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn keep_account(
        &self,
        owner: OrganizationId,
        app: AppId,
        found_with: &OwnConnection,
        is: &KnownAccount,
    ) -> Result<Option<MembershipId>> {
        self.in_organization(owner, |mut tx| async move {
            // Of two people who are to have one account at once, the second finds it with the first.
            tx.hold_connection_at(app, found_with.place).await?;
            let id = is.id.as_deref();
            tx.hold_accounts(app, is.member, id).await?;
            let had = tx.take_account(app, is.member, id).await?;
            tx.forget_who_had(app, id).await?;
            sqlx::query(
                "INSERT INTO app_accounts AS k (organization_id, app_id, membership_id, account_id,
                    known_as, other_id, wanted, seen, seen_at)
                VALUES ($1, $2, $3, $4, last_names($5), $6, 1, '{}', clock_timestamp())
                ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET
                    account_id = excluded.account_id, other_id = excluded.other_id,
                    made_id = NULL, made_at = NULL,
                    known_as = last_names(k.known_as || excluded.known_as),
                    not_theirs = jsonb_path_query_array(k.not_theirs, '$[*] ? (@.id != $id)',
                        jsonb_build_object('id', excluded.account_id)),
                    wanted = k.wanted + 1, seen = excluded.seen, seen_at = excluded.seen_at",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(is.member.as_uuid())
            .bind(&is.id)
            .bind(&is.known_as)
            // It is of the account, so without one there is none.
            .bind(is.id.as_ref().and(is.other_id.as_ref()))
            .execute(tx.connection())
            .await?;
            tx.begin_finds(owner.as_uuid(), Some(app), None).await?;
            Ok((tx, had))
        })
        .await
    }
}

/// Whom the app `$2` of the organization `$1` hears by another name than their address, as [`Tx::profile`] gives it.
macro_rules! names_there {
    () => {
        "names AS MATERIALIZED (
            SELECT k.membership_id, k.name_there FROM app_person_ids i
            JOIN known_elsewhere k ON k.organization_id = $1 AND k.person_id = i.person_id
            WHERE i.organization_id = $1 AND i.app_id = $2 AND i.tells_name)"
    };
}
pub(crate) use names_there;

impl EverybodyStorage for Store {
    async fn everybody_rows(&self, owner: OrganizationId, app: AppId) -> Result<Vec<Somebody>> {
        self.in_organization(owner, |mut tx| async move {
            // One statement, so that nobody who joins by an invitation meanwhile is in neither half of it. Whoever
            // has left counts for as long as an account is known as theirs, and a yes takes that from them. In an app
            // that is said to keep no ids they always do, since nothing else tells that one of ours is in an account.
            // Whose an account was when the app was connected before counts too.
            // An invitation to the address of a member is nobody beside them.
            let rows = sqlx::query(concat!(
                "WITH ",
                names_there!(),
                " SELECT m.id, false AS is_invited,
                    CASE WHEN m.ended_at IS NULL THEN m.address::text END AS address,
                    CASE WHEN m.ended_at IS NULL THEN n.name_there END AS called,
                    k.account_id, coalesce(k.known_as, '{}') AS known_as, k.other_id,
                    coalesce(k.not_theirs, '[]') AS not_theirs,
                    coalesce(h.ids, '{}') AS had,
                    -- As `handed_over` of the program reads it.
                    CASE WHEN (k.waits #>> '{agreed,until}')::bigint > extract(epoch FROM now()) THEN coalesce(
                        k.waits #>> '{agreed,step,unclear,somebody_elses,who,member}',
                        k.waits #>> '{agreed,step,unclear,several_people,who,0,member}')::uuid END AS gets_from
                FROM memberships m
                LEFT JOIN app_accounts k ON k.organization_id = m.organization_id
                    AND k.app_id = $2 AND k.membership_id = m.id
                LEFT JOIN names n ON n.membership_id = m.id
                LEFT JOIN (SELECT membership_id, array_agg(account_id) AS ids FROM accounts_once_known
                    WHERE organization_id = $1 AND app_id = $2 GROUP BY membership_id) h
                    ON h.membership_id = m.id
                WHERE m.organization_id = $1 AND (m.ended_at IS NULL OR k.account_id IS NOT NULL
                    OR h.ids IS NOT NULL
                    OR EXISTS (SELECT FROM provisioning c WHERE c.organization_id = $1 AND c.app_id = $2
                        AND c.ways ->> 'external_ids' = 'not_kept'))
                UNION ALL
                SELECT i.id, true, i.address::text, NULL, NULL, '{}', NULL, '[]', '{}', NULL FROM invitations i
                WHERE i.organization_id = $1 AND i.used_at IS NULL AND i.revoked_at IS NULL
                    AND i.expires_at > now()
                    AND NOT EXISTS (SELECT FROM memberships m
                        WHERE m.organization_id = $1 AND m.ended_at IS NULL
                            AND m.address_key = i.address_key)"
            ))
            .bind(tx.organization())
            .bind(app.as_uuid())
            .fetch_all(tx.connection())
            .await?;
            let read = |row: &PgRow| -> Result<Somebody> {
                let id = row.try_get("id")?;
                Ok(Somebody {
                    who: if row.try_get("is_invited")? {
                        Who::Invited(InvitationId::from_uuid(id))
                    } else {
                        Who::Member(MembershipId::from_uuid(id))
                    },
                    address: row.try_get("address")?,
                    called: row.try_get("called")?,
                    account: row.try_get("account_id")?,
                    known_as: row.try_get("known_as")?,
                    other_id: row.try_get("other_id")?,
                    not_theirs: not_theirs(row)?,
                    had: row.try_get("had")?,
                    gets_from: row
                        .try_get::<Option<Uuid>, _>("gets_from")?
                        .map(MembershipId::from_uuid),
                })
            };
            let all = rows.iter().map(read).collect::<Result<_>>()?;
            Ok((tx, all))
        })
        .await
    }
}

fn ways(connection: &Connection) -> Result<Value> {
    known(serde_json::to_value(&connection.ways).ok())
}

impl Tx<InOrganization> {
    /// None when it is not connected.
    pub(crate) async fn own_connection(&mut self, app: AppId) -> Result<Option<OwnConnection>> {
        let row = sqlx::query(
            "SELECT c.address, c.token, c.ways, c.closing, c.puts_right, c.agreed_at, c.stopped,
                c.place, c.own_workspace, c.said_by_owner, a.needs_full_name
            FROM provisioning c
            JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
            WHERE c.organization_id = $1 AND c.app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let read = |row: &PgRow| -> Result<OwnConnection> {
            Ok(OwnConnection {
                connection: connection(row)?,
                token: SealedToken(row.try_get("token")?),
                state: state(row)?,
                needs_full_name: row.try_get("needs_full_name")?,
                place: row.try_get("place")?,
                own_workspace: row.try_get("own_workspace")?,
                said_by_owner: row.try_get("said_by_owner")?,
            })
        };
        row.as_ref().map(read).transpose()
    }

    /// Changes how an app is connected, or connects it, and writes that down. A file does it as the change by itself.
    pub(crate) async fn change_connection(
        &mut self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &ConnectionChange,
    ) -> Result<ProvisionedApp> {
        let id = self.hold_app(app).await?;
        expected(version, self.app_version(id).await?)?;
        let was = self.provisioned(id).await?;
        // The token is for the host, so it is kept where only the path is another.
        let had = self.own_connection(id).await?.map(|had| had.token);
        let (becomes, mut changes) = change.apply(was.as_ref().map(|was| &was.connection))?;
        // Two are never connected at once: every change holds the organization first, in all copies of the program.
        self.is_alone_at(id, &becomes.address).await?;
        let mut known = 0;
        let was_own = was.as_ref().is_some_and(|was| was.own_workspace);
        // Whether nights put right is nothing that anybody was shown.
        let shown = |of: &Connection| Connection {
            puts_right: false,
            ..of.clone()
        };
        let is_another = change.token.is_some()
            || was
                .as_ref()
                .is_some_and(|was| shown(&was.connection) != shown(&becomes));
        if let Some(was) = was {
            if changes.is_empty() {
                return Ok(was);
            }
            // An id from there is somebody else's here.
            if was.connection.is_elsewhere(&becomes) {
                known = self.forget_connection(id).await?.known;
                changes.extend(forgotten(known));
            }
        }
        self.save_connection(id, &becomes, change.token.as_ref().or(had.as_ref()))
            .await?;
        if is_another {
            self.take_yeses_back(id).await?;
        }
        // One that had stopped can go on, and has much to catch up with.
        self.begin_finds(self.organization(), Some(id), None)
            .await?;
        self.count_app_change(id).await?;
        let is = self.provisioned(id).await?;
        let is = is.ok_or(ProvisioningFailure::NotConnected)?;
        if was_own && !is.own_workspace {
            changes.extend(whose_workspace(None, is.connection.closing, true));
        }
        let app = is.app.clone();
        self.record(by.actor(), &Event::AppChanged { app, changes })
            .await?;
        Ok(ProvisionedApp {
            forgotten: known,
            ..is
        })
    }

    /// [`ProvisioningFailure::SamePlace`] when another app of the organization is connected there.
    async fn is_alone_at(&mut self, app: AppId, address: &str) -> Result<()> {
        let others = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text, c.address FROM provisioning c
            JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
            WHERE c.organization_id = $1 AND c.app_id <> $2 ORDER BY c.created_at, a.id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        for other in others {
            if is_one_place(address, other.try_get("address")?) {
                let first = mention(&other, ["id", "name", "title"], AppId::from_uuid)?;
                return Err(ProvisioningFailure::SamePlace(first).into());
            }
        }
        Ok(())
    }

    async fn app_version(&mut self, app: AppId) -> Result<i64> {
        let version =
            sqlx::query_scalar("SELECT version FROM apps WHERE organization_id = $1 AND id = $2")
                .bind(self.organization())
                .bind(app.as_uuid())
                .fetch_one(self.connection())
                .await?;
        Ok(version)
    }

    pub(crate) async fn provisioned(&mut self, app: AppId) -> Result<Option<ProvisionedApp>> {
        let row = sqlx::query(concat!(
            "SELECT a.id, a.name::text, a.title::text, a.version, c.address, c.ways, c.closing,
                c.puts_right, c.agreed_at, c.stopped, c.own_workspace, c.own_workspace AND c.said_by_owner AS said_by_owner,
                k.known, k.waiting, k.being_done, k.only_that
            FROM provisioning c
            CROSS JOIN (SELECT count(*) FILTER (WHERE account_id IS NOT NULL OR known_as <> '{}') AS known,
                    count(*) FILTER (WHERE waits IS NOT NULL AND NOT waits ?| ARRAY['agreed', 'not_told']
                        AND seen ->> 'should' IS DISTINCT FROM 'stays') AS waiting,
                    count(*) FILTER (WHERE waits ? 'agreed') AS being_done,
                    count(*) FILTER (WHERE ",
            waits_only_for_whose!(),
            " AND NOT only_off) AS only_that
                FROM app_accounts WHERE organization_id = $1 AND app_id = $2) k
            JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
            WHERE c.organization_id = $1 AND c.app_id = $2",
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let read = |row: &PgRow| -> Result<ProvisionedApp> {
            let many = |of: &str| -> Result<u32> {
                Ok(u32::try_from(row.try_get::<i64, _>(of)?).unwrap_or(u32::MAX))
            };
            Ok(ProvisionedApp {
                app: mention(row, ["id", "name", "title"], AppId::from_uuid)?,
                version: row.try_get("version")?,
                connection: connection(row)?,
                state: state(row)?,
                known: many("known")?,
                waiting: many("waiting")?,
                being_done: many("being_done")?,
                forgotten: 0,
                own_workspace: row.try_get("own_workspace")?,
                said_by_owner: row.try_get("said_by_owner")?,
                closed_when_said: many("only_that")?,
                of_owners: 0,
            })
        };
        let Some(row) = row else {
            return Ok(None);
        };
        let mut found = read(&row)?;
        if found.said_by_owner {
            found.closed_when_said = 0;
        } else if found.closed_when_said > 0 {
            found.of_owners = self.owners_who_wait_for_that(app).await?;
        }
        if found.own_workspace {
            found.closed_when_said = found.of_owners;
        }
        Ok(Some(found))
    }

    async fn owners_who_wait_for_that(&mut self, app: AppId) -> Result<u32> {
        let whom: Vec<Uuid> = sqlx::query_scalar(concat!(
            "SELECT membership_id FROM app_accounts WHERE organization_id = $1 AND app_id = $2 AND ",
            waits_only_for_whose!(),
            " AND NOT only_off"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let whom: Vec<_> = whom.into_iter().map(MembershipId::from_uuid).collect();
        let roles = self.highest_of_each(&whom).await?;
        let owners = roles.values().filter(|role| **role == Role::Owner);
        Ok(u32::try_from(owners.count()).unwrap_or(u32::MAX))
    }

    /// Whoever waits for nothing but that somebody says whose the workspace is, is looked at once more. What was shown and
    /// has no yes yet was worked out before that.
    async fn look_at_whoever_waited_for_that(&mut self, app: AppId) -> Result<()> {
        sqlx::query(
            "DELETE FROM provisioning_previews
            WHERE organization_id = $1 AND app_id = $2 AND agreed_at IS NULL",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        sqlx::query(concat!(
            "WITH these AS MATERIALIZED (
                SELECT membership_id FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND ",
            waits_only_for_whose!(),
            " ORDER BY membership_id FOR NO KEY UPDATE)
            UPDATE app_accounts SET wanted = wanted + 1
            WHERE organization_id = $1 AND app_id = $2 AND (SELECT count(*) FROM these) > 0 AND ",
            waits_only_for_whose!()
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whoever keeps something of an account does it one after the other, and the connection stays until then.
    /// Gives back at which place it is.
    pub(crate) async fn hold_connection(&mut self, app: AppId) -> Result<Uuid> {
        let held = sqlx::query_scalar(
            "SELECT place FROM provisioning WHERE organization_id = $1 AND app_id = $2
            FOR NO KEY UPDATE",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        held.ok_or_else(|| ProvisioningFailure::NotConnected.into())
    }

    /// For what was found at a place: at another one it is of somebody else.
    pub(crate) async fn hold_connection_at(&mut self, app: AppId, place: Uuid) -> Result<()> {
        if self.hold_connection(app).await? != place {
            return Err(ProvisioningFailure::NotConnected.into());
        }
        Ok(())
    }

    /// Takes the connection away, with all that was known and shown of the accounts there, and gives it as it was. Only whose
    /// each of them was is kept.
    async fn forget_connection(&mut self, app: AppId) -> Result<ProvisionedApp> {
        // Whatever is being kept of an account is counted, or finds nothing to be kept with.
        self.hold_connection(app).await?;
        let was = self.provisioned(app).await?;
        let was = was.ok_or(ProvisioningFailure::NotConnected)?;
        sqlx::query(
            "INSERT INTO accounts_once_known AS o (organization_id, app_id, account_id, membership_id)
            SELECT organization_id, app_id, account_id, membership_id FROM app_accounts
            WHERE organization_id = $1 AND app_id = $2 AND account_id IS NOT NULL
            ORDER BY account_id
            ON CONFLICT (organization_id, app_id, account_id)
                DO UPDATE SET membership_id = excluded.membership_id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        sqlx::query("DELETE FROM provisioning WHERE organization_id = $1 AND app_id = $2")
            .bind(self.organization())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(was)
    }

    /// The token that is there stays when none is given. The yes was to what the app had at its address, and
    /// whatever stopped it can have been put right by another address, token or way. With another token it can be
    /// another app at the same address. When an account is known it is looked for there first, and otherwise nothing can
    /// tell, so it takes another yes. Whose the workspace there is was said of the one address and the
    /// one token, which the database sees to (0087).
    async fn save_connection(
        &mut self,
        app: AppId,
        is: &Connection,
        token: Option<&SealedToken>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO provisioning AS c
                (organization_id, app_id, address, token, ways, closing, puts_right)
            VALUES ($1, $2, $3, coalesce($4, (SELECT token FROM provisioning
                WHERE organization_id = $1 AND app_id = $2)), $5, $6, $7)
            ON CONFLICT (organization_id, app_id) DO UPDATE SET address = excluded.address,
                token = excluded.token, ways = excluded.ways, closing = excluded.closing,
                puts_right = excluded.puts_right,
                agreed_at = CASE WHEN c.address = excluded.address
                    AND (c.token = excluded.token AND c.stopped IS DISTINCT FROM 'new_token'
                        OR EXISTS (SELECT FROM app_accounts k WHERE k.organization_id = $1
                            AND k.app_id = $2 AND k.account_id IS NOT NULL)) THEN c.agreed_at END,
                stopped = CASE
                    WHEN c.address = excluded.address AND c.agreed_at IS NOT NULL
                        AND (c.token <> excluded.token OR c.stopped = 'new_token')
                        AND EXISTS (SELECT FROM app_accounts k WHERE k.organization_id = $1
                            AND k.app_id = $2 AND k.account_id IS NOT NULL) THEN 'new_token'
                    WHEN (c.address, c.token, c.ways)
                        = (excluded.address, excluded.token, excluded.ways) THEN c.stopped END",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(&is.address)
        .bind(token.map(|token| &token.0))
        .bind(ways(is)?)
        .bind(is.closing.as_str())
        .bind(is.puts_right)
        .execute(self.connection())
        .await?;
        // What was shown was worked out with the connection as it was.
        sqlx::query(
            "DELETE FROM provisioning_previews
            WHERE organization_id = $1 AND app_id = $2 AND agreed_at IS NULL",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

fn to_see_to(row: &PgRow) -> Result<ToSeeTo> {
    let many = |column: &str| {
        let count: i64 = row.try_get(column)?;
        Ok::<_, sqlx::Error>(u32::try_from(count).unwrap_or(u32::MAX))
    };
    let stopped: Option<String> = row.try_get("stopped")?;
    Ok(ToSeeTo {
        app: mention(row, ["id", "name", "title"], AppId::from_uuid)?,
        stopped: stopped
            .map(|why| known(Stopped::from_word(&why)))
            .transpose()?,
        waiting: many("waiting")?,
        not_done: many("not_done")?,
    })
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use hallkeep_core::provisioning::{Everybody, ExternalIds, Found, Ways};
    use hallkeep_core::{
        ApprovalFailure, KnownKind, Management as _, NotAllowed, Risk, Role, Thing,
    };
    use sqlx::Executor as _;
    use tokio::sync::Barrier;
    use tokio::task::JoinSet;

    use super::*;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Side, open, patient};

    const HERE: &str = "https://app.example.com/scim/v2";
    const ELSEWHERE: &str = "https://other.example.com/scim/v2";

    fn first() -> ConnectionChange {
        ConnectionChange {
            address: Some(HERE.to_owned()),
            token: Some(SealedToken(vec![1, 2, 3])),
            ways: Some(Ways {
                external_ids: ExternalIds::KeptAsMade,
                plain_json: true,
                ..Ways::default()
            }),
            ..ConnectionChange::default()
        }
    }

    /// Nothing is connected in it, and nothing is known of any account.
    async fn unconnected() -> Fixture {
        let fixture = Fixture::create().await;
        fixture.database.run("DELETE FROM provisioning").await;
        fixture
    }

    async fn admin(fixture: &Fixture, side: &Side) -> Acting {
        inside(&fixture.store, side, &side.admin).await
    }

    fn refused<T>(why: ProvisioningFailure) -> Result<T> {
        Err(why.into())
    }

    fn account(member: MembershipId, id: Option<&str>, known_as: &[&str]) -> KnownAccount {
        KnownAccount {
            member,
            id: id.map(str::to_owned),
            known_as: known_as.iter().map(|&one| one.to_owned()).collect(),
            other_id: None,
            not_theirs: Vec::new(),
        }
    }

    /// The connection as whatever asks the app finds it.
    async fn found(store: &Store, side: &Side) -> OwnConnection {
        let found = store.connection_of(side.organization, side.app).await;
        found.unwrap().unwrap()
    }

    /// One that was there once.
    fn gone() -> OwnConnection {
        OwnConnection {
            connection: first().apply(None).unwrap().0,
            token: SealedToken(vec![1, 2, 3]),
            state: State::On,
            needs_full_name: false,
            place: Uuid::nil(),
            own_workspace: true,
            said_by_owner: true,
        }
    }

    fn moved(address: &str) -> ConnectionChange {
        ConnectionChange {
            address: Some(address.to_owned()),
            token: Some(SealedToken(vec![9])),
            ..ConnectionChange::default()
        }
    }

    pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
        let (store, by, side) = (walk.store, walk.by, walk.side);
        let app = Ref::Id(side.app);
        let change = ConnectionChange {
            closing: Some(Closing::Delete),
            ..ConnectionChange::default()
        };
        let done = store.change_provisioning(by, &app, None, &change).await;
        walk.did("change_provisioning", done).await;
        let done = store.say_whose_workspace(by, &app, None, Some(0)).await;
        walk.did("say_whose_workspace", done).await;
        let done = store.try_accounts_again(by, &app).await;
        walk.did("try_accounts_again", done).await;
        let done = store.remove_provisioning(by, &app, None).await;
        walk.did("remove_provisioning", done).await;
    }

    #[tokio::test]
    async fn an_app_is_connected_changed_and_let_go_again() {
        let fixture = unconnected().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let app = Ref::Id(a.app);
        assert_eq!(store.provisioning(&by, &app).await, Ok(None));
        assert_eq!(store.connection_of(a.organization, a.app).await, Ok(None));
        let none = store.remove_provisioning(&by, &app, None).await;
        assert_eq!(none, refused(ProvisioningFailure::NotConnected));
        let change = ConnectionChange {
            closing: Some(Closing::Delete),
            ..ConnectionChange::default()
        };
        let none = store.change_provisioning(&by, &app, None, &change).await;
        assert_eq!(none, refused(ProvisioningFailure::Missing("address")));
        let gone = Ref::Id(AppId::new());
        let missing = Failure::NotFound(Thing::App);
        let none = store.provisioning(&by, &gone).await;
        assert_eq!(none, Err(missing.clone().into()));
        let none = store.change_provisioning(&by, &gone, None, &first()).await;
        assert_eq!(none, Err(missing.into()));

        let made = store.change_provisioning(&by, &app, None, &first()).await;
        let made = made.unwrap();
        assert_eq!(made.connection.address, HERE);
        assert_eq!(Some(&made.connection.ways), first().ways.as_ref());
        assert_eq!((made.state, made.known), (State::SettingUp, 0));
        let shown = store.provisioning(&by, &app).await;
        assert_eq!(shown, Ok(Some(made.clone())));
        let kept = store.connection_of(a.organization, a.app).await;
        let kept = kept.unwrap().unwrap();
        assert_eq!(kept.connection, made.connection);
        assert_eq!(Some(&kept.token), first().token.as_ref());

        // What is not said stays, the token with it. The same again is no change, and an old version is told.
        for _ in 0..2 {
            let changed = store.change_provisioning(&by, &app, None, &change).await;
            assert_eq!(changed.unwrap().version, made.version + 1);
        }
        let old = Err(Failure::VersionOld(made.version + 1).into());
        let version = Some(made.version);
        let late = store
            .change_provisioning(&by, &app, version, &first())
            .await;
        assert_eq!(late, old);
        let late = store.remove_provisioning(&by, &app, version).await;
        assert_eq!(late, old);
        let now = store.connection_of(a.organization, a.app).await;
        let now = now.unwrap().unwrap();
        assert_eq!(
            (now.connection.closing, now.token),
            (Closing::Delete, kept.token)
        );

        let version = Some(made.version + 1);
        let was = store.remove_provisioning(&by, &app, version).await.unwrap();
        assert_eq!(was.connection, now.connection);
        assert_eq!(store.provisioning(&by, &app).await, Ok(None));
        let log = "SELECT string_agg(details::text, ' ' ORDER BY id) FROM audit_log
            WHERE kind = 'app_changed'";
        let log = fixture.database.value(log).await;
        assert_eq!(log.matches("provisioning.address").count(), 2);
        assert_eq!(log.matches("provisioning.closing").count(), 1);
        assert!(log.contains("given") && !log.contains("010203") && !log.contains("[1, 2, 3]"));
    }

    /// Refusal R40.
    #[tokio::test]
    async fn an_app_of_another_organization_is_neither_seen_nor_changed() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = admin(&fixture, a).await;
        let theirs = Ref::Id(b.app);
        let missing: Error = Failure::NotFound(Thing::App).into();
        let shown = store.provisioning(&by, &theirs).await;
        assert_eq!(shown, Err(missing.clone()));
        let changed = store
            .change_provisioning(&by, &theirs, None, &first())
            .await;
        assert_eq!(changed, Err(missing.clone()));
        let removed = store.remove_provisioning(&by, &theirs, None).await;
        assert_eq!(removed, Err(missing));
        // Nor by whatever works for an organization, with an app or a person of another one.
        let (own, member) = (a.organization, a.member.membership);
        assert_eq!(store.connection_of(own, b.app).await, Ok(None));
        let found = store.connection_of(b.organization, b.app).await;
        let found = found.unwrap().unwrap();
        let stopped = store.stop_provisioning(own, b.app, &found, Stopped::NotScim);
        assert_eq!(stopped.await, Ok(false));
        let none = refused(ProvisioningFailure::NotConnected);
        let nobodys = account(member, None, &[]);
        let kept = store.keep_account(own, b.app, &found, &nobodys).await;
        assert_eq!(kept, none);
        let other = account(b.member.membership, Some("kim"), &[]);
        let here = self::found(store, a).await;
        let kept = store.keep_account(own, a.app, &here, &other).await;
        assert_eq!(kept, Err(Error::Reference));
        let theirs = [b.member.membership];
        let known = store.known_accounts(own, b.app, &theirs).await;
        assert_eq!(known, Ok(Vec::new()));

        // Whoever may only read changes nothing.
        let auditor = inside_as(&fixture, a, Role::Auditor).await;
        let changed = store
            .change_provisioning(&auditor, &Ref::Id(a.app), None, &first())
            .await;
        assert_eq!(changed, Err(NotAllowed::Permission.into()));
    }

    /// The admin, with this role in place of theirs.
    async fn inside_as(fixture: &Fixture, side: &Side, role: Role) -> Acting {
        let sql = format!(
            "SET session_replication_role = replica;
            UPDATE membership_roles SET role_id = (SELECT id FROM roles WHERE key = '{}'
                AND app_id IS NULL AND organization_id = '{}') WHERE membership_id = '{}'",
            role.as_str(),
            side.organization,
            side.admin.membership
        );
        fixture.database.run(sql).await;
        inside(&fixture.store, side, &side.admin).await
    }

    /// Refusals R26 and R40: with another host the token is given again, and an agent asks a person.
    #[tokio::test]
    async fn an_agent_asks_before_it_decides_over_accounts() {
        let fixture = unconnected().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, _) = agent(store, a, "ops", [1; 32]).await;
        let app = Ref::Id(a.app);
        // Connecting does nothing yet, and a new token for the same host is what an agent is there for.
        store
            .change_provisioning(&by, &app, None, &first())
            .await
            .unwrap();
        let given = ConnectionChange {
            token: Some(SealedToken(vec![4])),
            ..ConnectionChange::default()
        };
        store
            .change_provisioning(&by, &app, None, &given)
            .await
            .unwrap();
        let before = store.connection_of(a.organization, a.app).await;

        let moved = ConnectionChange {
            address: Some(ELSEWHERE.to_owned()),
            ..ConnectionChange::default()
        };
        let without = store.change_provisioning(&by, &app, None, &moved).await;
        assert_eq!(without, refused(ProvisioningFailure::TokenAgain));
        let change = ConnectionChange::default();
        for change in [
            ConnectionChange {
                token: Some(SealedToken(vec![5])),
                ..moved
            },
            ConnectionChange {
                closing: Some(Closing::Delete),
                ..change.clone()
            },
            ConnectionChange {
                puts_right: Some(true),
                ..change.clone()
            },
            ConnectionChange {
                ways: Some(Ways::default()),
                ..change
            },
        ] {
            let asked = store.change_provisioning(&by, &app, None, &change).await;
            let Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) = asked
            else {
                panic!("{asked:?}")
            };
            assert!(asked.risks.iter().eq([&Risk::ChangesAppAccounts]));
            assert!(asked.known.iter().any(|one| one.kind == KnownKind::App));
            assert!(!format!("{asked:?}").contains("[5]"));
        }
        let after = store.connection_of(a.organization, a.app).await;
        assert_eq!(after, before);

        // Removing takes each yes with it, as soon as an account is known. Somebody more is no other question.
        let at = found(store, a).await;
        let members = [a.member.membership, a.admin.membership];
        let mut asked = Vec::new();
        for (member, id) in members.into_iter().zip(["7", "8"]) {
            let is = account(member, Some(id), &[]);
            store
                .keep_account(a.organization, a.app, &at, &is)
                .await
                .unwrap();
            let waits = store.remove_provisioning(&by, &app, None).await;
            let Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(waits)))) = waits
            else {
                panic!("{waits:?}")
            };
            assert!(waits.risks.iter().eq([&Risk::ChangesAppAccounts]));
            asked.push(waits.seen.clone());
        }
        assert_eq!(asked[0], asked[1]);
        assert_eq!(found(store, a).await, at);
        for member in members {
            let none = account(member, None, &[]);
            store
                .keep_account(a.organization, a.app, &at, &none)
                .await
                .unwrap();
        }
        assert!(store.remove_provisioning(&by, &app, None).await.is_ok());

        // The app was told an address, and nobody knows yet whether it has an account with it.
        let connected = store.change_provisioning(&by, &app, None, &first()).await;
        connected.unwrap();
        let at = found(store, a).await;
        let robin = a.member.membership;
        let told = store.note_told(a.organization, a.app, &at, robin, &["a@example.com"], false);
        told.await.unwrap();
        let waits = store.remove_provisioning(&by, &app, None).await;
        let waits = waits.map(|was| was.known);
        assert!(
            matches!(
                waits,
                Err(Error::Management(Failure::Approval(
                    ApprovalFailure::Waits(_)
                )))
            ),
            "{waits:?}"
        );
    }

    /// Refusal R40. Whose an account was outlives each connection, and goes with the app. It is ids and nothing else, and
    /// what is known later comes in its place.
    #[tokio::test]
    async fn whose_accounts_were_is_kept_until_the_app_goes() {
        let fixture = unconnected().await;
        let (store, a) = (&fixture.store, &fixture.a);
        fixture
            .database
            .run("DELETE FROM accounts_once_known")
            .await;
        let by = admin(&fixture, a).await;
        let app = Ref::Id(a.app);
        let [robin, kim] = [&a.member, &a.ended].map(|one| one.membership);
        let had = async || {
            let all = store.everybody_rows(a.organization, a.app).await.unwrap();
            let all = all.into_iter().filter(|one| !one.had.is_empty());
            let mut all: Vec<_> = all.map(|one| (one.who, one.had)).collect();
            all.sort();
            all
        };
        let knows = async |who, id: &str| {
            let at = found(store, a).await;
            let is = account(who, Some(id), &["office@example.com"]);
            let kept = store.keep_account(a.organization, a.app, &at, &is).await;
            kept.unwrap();
        };
        let connects = async |change: ConnectionChange| {
            let done = store.change_provisioning(&by, &app, None, &change).await;
            done.unwrap();
        };
        connects(first()).await;
        knows(robin, "7").await;
        knows(kim, "8").await;
        assert_eq!(had().await, []);
        let one = |who: MembershipId, id: &str| (Who::Member(who), vec![id.to_owned()]);
        let both = |mut all: Vec<_>| {
            all.sort();
            all
        };
        connects(moved(ELSEWHERE)).await;
        assert_eq!(had().await, both(vec![one(robin, "7"), one(kim, "8")]));
        // A connection of which nothing is known takes nothing away.
        store.remove_provisioning(&by, &app, None).await.unwrap();
        connects(first()).await;
        assert_eq!(had().await, both(vec![one(robin, "7"), one(kim, "8")]));
        // Somebody has said since that it is Robin's.
        knows(robin, "8").await;
        assert_eq!(had().await, [one(robin, "7")]);
        // Found again it is as it was, and when it is gone nobody had it.
        for (found, still) in [
            (Found::There("7"), vec![one(robin, "7")]),
            (Found::Gone, Vec::new()),
        ] {
            let was = store.to_settle(a.organization, a.app, robin).await;
            let was = was.unwrap().unwrap();
            let kept = store.keep_found(a.organization, a.app, &was, found).await;
            assert!(kept.unwrap());
            assert_eq!(had().await, still);
        }
        knows(robin, "8").await;
        store.remove_provisioning(&by, &app, None).await.unwrap();
        let there = "SELECT string_agg(to_jsonb(o)::text, ' ') FROM accounts_once_known o";
        let there = fixture.database.value(there).await;
        assert!(!there.contains("office"), "{there}");
        store.remove_app(&by, &app, None).await.unwrap();
        let left = "SELECT count(*) FROM accounts_once_known";
        assert_eq!(fixture.database.value(left).await, "0");
    }

    #[tokio::test]
    async fn a_connection_stops_until_somebody_changes_it() {
        let fixture = unconnected().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let app = Ref::Id(a.app);
        let change = async |change: ConnectionChange| {
            let changed = store.change_provisioning(&by, &app, None, &change).await;
            changed.unwrap().state
        };
        let found = async || {
            let found = store.connection_of(a.organization, a.app).await;
            found.unwrap().unwrap()
        };
        let stop = async |found: &OwnConnection| {
            let why = Stopped::TokenRefused;
            let stopped = store.stop_provisioning(a.organization, a.app, found, why);
            stopped.await.unwrap()
        };
        assert_eq!(change(first()).await, State::SettingUp);
        let agreed = "UPDATE provisioning SET agreed_at = now()";
        fixture.database.run(agreed).await;
        let before = found().await;
        assert_eq!(before.state, State::On);

        // Somebody has given another token, or changed what else it was asked with, since it was refused.
        let other = ConnectionChange {
            token: Some(SealedToken(vec![4])),
            ..ConnectionChange::default()
        };
        assert_eq!(change(other).await, State::SettingUp);
        fixture.database.run(agreed).await;
        assert!(!stop(&before).await);
        let is = found().await;
        assert_eq!(is.state, State::On);
        for wrong in [
            Connection {
                address: ELSEWHERE.to_owned(),
                ..is.connection.clone()
            },
            Connection {
                ways: Ways::default(),
                ..is.connection.clone()
            },
        ] {
            let wrong = OwnConnection {
                connection: wrong,
                ..is.clone()
            };
            assert!(!stop(&wrong).await);
        }

        // Each of what it can have stopped for lets it go on, and nothing else does. With another token it is set up
        // again, since nobody is known in there by whom it could be told that it is the same one.
        let goes_on = [
            ConnectionChange {
                token: Some(SealedToken(vec![5])),
                ..ConnectionChange::default()
            },
            ConnectionChange {
                ways: Some(Ways::default()),
                ..ConnectionChange::default()
            },
        ];
        for again in goes_on {
            assert!(stop(&found().await).await);
            assert!(!stop(&found().await).await);
            let stopped = State::Stopped(Stopped::TokenRefused);
            let nights = |puts_right| ConnectionChange {
                puts_right: Some(puts_right),
                ..ConnectionChange::default()
            };
            assert_eq!(change(nights(true)).await, stopped);
            assert_eq!(change(nights(false)).await, stopped);
            let is_another = again.token.is_some();
            let becomes = if is_another {
                State::SettingUp
            } else {
                State::On
            };
            assert_eq!(change(again).await, becomes);
            fixture.database.run(agreed).await;
        }
        // With another address it is another app, or another part of it, to which nobody has said yes.
        assert!(stop(&found().await).await);
        let moved = ConnectionChange {
            address: Some(format!("{HERE}/two")),
            ..ConnectionChange::default()
        };
        assert_eq!(change(moved).await, State::SettingUp);

        // What a later version wrote is taken for nothing that is known here.
        let sql = "UPDATE provisioning SET stopped = 'of_tomorrow'";
        fixture.database.run(sql).await;
        let shown = store.provisioning(&by, &app).await;
        assert_eq!(shown, Err(Failure::Fault.into()));
    }

    /// Refusal R40. An account that is just as much somebody else's is nobody's to change, so nobody is missing
    /// among those it is held against: not whoever lacks the app, and not whoever is only invited.
    #[tokio::test]
    async fn everybody_is_who_belongs_here_and_who_is_invited() {
        let fixture = unconnected().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        for side in [a, b] {
            let by = admin(&fixture, side).await;
            let app = Ref::Id(side.app);
            let change = first();
            let made = store.change_provisioning(&by, &app, None, &change);
            made.await.unwrap();
        }
        let (own, app) = (a.organization, a.app);
        let [admin, member, shared, ended] =
            [&a.admin, &a.member, &a.shared, &a.ended].map(|one| one.membership);
        let rows = async |owner, app| {
            let mut all = store.everybody_rows(owner, app).await.unwrap();
            all.sort_by_key(|one| one.who);
            all
        };
        let members = async || {
            let all = rows(own, app).await;
            let ids = all.into_iter().filter_map(|one| match one.who {
                Who::Member(id) => Some(id),
                Who::Invited(_) => None,
            });
            ids.collect::<Vec<_>>()
        };
        let sorted = |mut ids: Vec<MembershipId>| {
            ids.sort();
            ids
        };
        // Nobody can open the app any more, and all of them are there.
        fixture.database.run("DELETE FROM access").await;
        assert_eq!(members().await, sorted(vec![admin, member, shared]));

        // An invitation counts until it is used, taken back or over.
        let addresses = async || {
            let all = rows(own, app).await;
            let invited = all
                .into_iter()
                .filter(|one| matches!(one.who, Who::Invited(_)));
            invited.map(|one| one.address.unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(addresses().await, ["invited@example.com"]);
        for over in ["used_at", "revoked_at"] {
            let sql = format!(
                "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at,
                    created_at, {over})
                SELECT gen_random_uuid(), organization_id, '{over}@example.com', role_id,
                    sha256(('{over}' || id)::bytea), expires_at, created_at, now() FROM invitations
                WHERE address = 'invited@example.com'"
            );
            fixture.database.run(&sql).await;
        }
        let sql = "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at,
                created_at)
            SELECT gen_random_uuid(), organization_id, 'late@example.com', role_id,
                sha256(('late' || id)::bytea), now() - interval '1 hour', now() - interval '1 day'
            FROM invitations WHERE address = 'invited@example.com'";
        fixture.database.run(sql).await;
        assert_eq!(addresses().await, ["invited@example.com"]);

        // One that is to somebody who works here already is not somebody else, who would keep them from it.
        let sql = format!(
            "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at)
            SELECT gen_random_uuid(), i.organization_id, upper(m.address), i.role_id,
                sha256(('again' || i.id)::bytea), i.expires_at
            FROM invitations i JOIN memberships m ON m.organization_id = i.organization_id
            WHERE i.address = 'invited@example.com' AND m.id = '{member}'"
        );
        fixture.database.run(&sql).await;
        assert_eq!(addresses().await, ["invited@example.com"]);

        // Whoever has left is among them for as long as an account is known as theirs.
        let at = found(store, a).await;
        let keep = async |is: &KnownAccount| store.keep_account(own, app, &at, is).await.unwrap();
        keep(&account(ended, None, &["ended@example.com"])).await;
        assert_eq!(members().await, sorted(vec![admin, member, shared]));
        let kept = KnownAccount {
            other_id: Some("other-system-7".to_owned()),
            ..account(ended, Some("7"), &["ended@example.com"])
        };
        keep(&kept).await;
        assert_eq!(members().await, sorted(vec![admin, member, shared, ended]));
        let all = rows(own, app).await;
        let left = all.iter().find(|one| one.who == Who::Member(ended));
        let left = left.unwrap();
        assert_eq!(left.address, None);
        assert_eq!(
            (left.account.as_deref(), left.other_id.as_deref()),
            (Some("7"), Some("other-system-7"))
        );
        assert_eq!(left.known_as, ["ended@example.com"]);
        assert!(!format!("{left:?}").contains("example.com"));
        assert_eq!(keep(&account(member, Some("7"), &[])).await, Some(ended));
        assert_eq!(members().await, sorted(vec![admin, member, shared]));

        // What leads to somebody, and only to them. What is known of an account in one app is of that app.
        let everybody = Everybody::read(store, own, app).await.unwrap();
        fn who<'a>(found: impl Iterator<Item = &'a Somebody>) -> Vec<Who> {
            found.map(|one| one.who).collect()
        }
        assert_eq!(who(everybody.with_account("7")), [Who::Member(member)]);
        assert_eq!(who(everybody.with_account("8")), []);
        let id = admin.as_uuid().to_string().to_uppercase();
        assert_eq!(who(everybody.with_id(&id)), [Who::Member(admin)]);
        assert_eq!(who(everybody.with_id("other-system-7")), []);
        let invited = who(everybody.with_address("invited@example.com"));
        assert!(matches!(invited[..], [Who::Invited(_)]));
        assert_eq!(format!("{everybody:?}"), "Everybody(4)");

        // The name that the app hears at sign-in, where it hears one, and nobody's once they have left.
        assert_eq!(who(everybody.with_name("member there")), []);
        let tells = "SET session_replication_role = replica;
            UPDATE app_person_ids SET tells_name = true";
        fixture.database.run(tells).await;
        let named = async || {
            let everybody = Everybody::read(store, own, app).await.unwrap();
            who(everybody.with_name("member there"))
        };
        assert_eq!(named().await, [Who::Member(member)]);
        let ended = format!(
            "UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            member.as_uuid()
        );
        fixture
            .database
            .run(&format!("SET session_replication_role = replica; {ended}"))
            .await;
        assert!(
            rows(own, app)
                .await
                .iter()
                .any(|one| one.who == Who::Member(member))
        );
        assert_eq!(named().await, []);

        // Nobody of another organization, and nothing of another one's app.
        let theirs = rows(b.organization, b.app).await;
        assert!(theirs.iter().all(|one| one.account.is_none()));
        assert!(
            theirs
                .iter()
                .all(|one| !all.iter().any(|own| own.who == one.who))
        );
        assert!(
            rows(own, b.app)
                .await
                .iter()
                .all(|one| one.account.is_none())
        );
    }

    /// Refusal R40. An app can give an id out again, so the one who left has none from the same moment on.
    #[tokio::test]
    async fn an_account_is_one_persons_and_whoever_takes_it_over_takes_its_id() {
        let fixture = unconnected().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let (own, app) = (a.organization, a.app);
        let (robin, kim) = (a.member.membership, a.admin.membership);
        let sevens = account(robin, Some("7"), &[]);
        let none = store.keep_account(own, app, &gone(), &sevens).await;
        assert_eq!(none, refused(ProvisioningFailure::NotConnected));
        store
            .change_provisioning(&by, &Ref::Id(app), None, &first())
            .await
            .unwrap();
        let at = found(store, a).await;
        let keep = async |is: &KnownAccount| store.keep_account(own, app, &at, is).await;
        let known = async || store.known_accounts(own, app, &[robin, kim]).await.unwrap();
        assert_eq!(known().await, []);

        let robins = KnownAccount {
            other_id: Some("from-elsewhere".to_owned()),
            ..account(robin, Some("7"), &["robin@example.com", "robin"])
        };
        assert_eq!(keep(&robins).await, Ok(None));
        assert_eq!(keep(&robins).await, Ok(None));
        assert_eq!(known().await, std::slice::from_ref(&robins));
        // Another letter is another id.
        assert_eq!(keep(&account(kim, Some("A"), &[])).await, Ok(None));
        assert_eq!(keep(&account(robin, Some("a"), &[])).await, Ok(None));
        assert_eq!(keep(&robins).await, Ok(None));

        let kims = account(kim, Some("7"), &["kim@example.com"]);
        assert_eq!(keep(&kims).await, Ok(Some(robin)));
        let now = store.known_accounts(own, app, &[robin]).await.unwrap();
        // What the app was told of Robin stays known, and nothing of the account is Robin's.
        let left = account(robin, None, &["robin@example.com", "robin"]);
        assert_eq!(now, [left]);
        let now = store.known_accounts(own, app, &[kim]).await.unwrap();
        assert_eq!(now, [kims]);
        let shown = store.provisioning(&by, &Ref::Id(app)).await.unwrap();
        assert_eq!(shown.unwrap().known, 2);

        // Many at once: one of them has it in the end, and nobody is refused.
        let barrier = Arc::new(Barrier::new(10));
        let mut all = JoinSet::new();
        for n in 0..10 {
            let (store, barrier, at) = (store.clone(), barrier.clone(), at.clone());
            let who = if n % 2 == 0 { robin } else { kim };
            all.spawn(async move {
                barrier.wait().await;
                let is = account(who, Some("9"), &[]);
                store.keep_account(own, app, &at, &is).await
            });
        }
        while let Some(done) = all.join_next().await {
            assert!(done.unwrap().is_ok());
        }
        let has = known().await;
        let has = has.iter().filter(|one| one.id.as_deref() == Some("9"));
        assert_eq!(has.count(), 1);

        // It was seen that there is none any more.
        for who in [robin, kim] {
            let gone = KnownAccount {
                other_id: Some("9".to_owned()),
                ..account(who, None, &[])
            };
            assert_eq!(keep(&gone).await, Ok(None));
        }
        let all = known().await;
        assert!(
            all.iter()
                .all(|one| one.id.is_none() && one.other_id.is_none())
        );
        let was = store.remove_provisioning(&by, &Ref::Id(app), None).await;
        assert_eq!(was.unwrap().known, 2);
        assert_eq!(known().await, []);
    }

    /// Refusal R40. An id at one host is somebody else's at another, so nothing that is known goes along, and what
    /// was found there before is not kept here.
    #[tokio::test]
    async fn what_is_known_of_an_account_stays_at_the_host_where_it_is() {
        let fixture = unconnected().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let (own, app, reference) = (a.organization, a.app, Ref::Id(a.app));
        let (robin, kim) = (a.member.membership, a.admin.membership);
        let change = async |change: ConnectionChange| {
            let changed = store.change_provisioning(&by, &reference, None, &change);
            changed.await.unwrap()
        };
        let counts = "SELECT (SELECT count(*) FROM app_accounts) || ' '
            || (SELECT count(*) FROM provisioning_previews)";
        let count = async || fixture.database.value(counts).await;
        change(first()).await;
        let at = found(store, a).await;
        let robins = account(robin, Some("1"), &["robin@example.com", "robin"]);
        store.keep_account(own, app, &at, &robins).await.unwrap();
        let shown = format!(
            "INSERT INTO provisioning_previews (organization_id, app_id, id, print, counts, agreed_by, agreed_at)
            SELECT '{own}', '{app}', gen_random_uuid(), sha256('a'::bytea), '{{}}', one.by,
                CASE WHEN one.by IS NOT NULL THEN now() END
            FROM (VALUES (NULL), ('{kim}'::uuid)) one (by)"
        );
        fixture.database.run(&shown).await;

        // Another token, another way and the same place written otherwise are the same accounts.
        for same in [
            ConnectionChange {
                token: Some(SealedToken(vec![4])),
                ..ConnectionChange::default()
            },
            ConnectionChange {
                ways: Some(Ways::default()),
                ..ConnectionChange::default()
            },
            moved(&format!("{HERE}/")),
        ] {
            let is = change(same).await;
            assert_eq!((is.known, is.forgotten), (1, 0));
        }
        // One that was made with the token of before is kept.
        let kims = account(kim, Some("2"), &["kim@example.com"]);
        assert_eq!(store.keep_account(own, app, &at, &kims).await, Ok(None));
        // What was shown was worked out with the connection as it was, and so was what somebody has said yes to.
        assert_eq!(count().await, "2 0");

        // Another path is another customer's, and the token is the host's.
        let token = |at: Option<OwnConnection>| at.unwrap().token.0;
        let had = token(store.connection_of(own, app).await.unwrap());
        let is = change(moved(&format!("{HERE}/two"))).await;
        assert_eq!((is.state, is.known, is.forgotten), (State::SettingUp, 0, 2));
        assert_eq!(token(store.connection_of(own, app).await.unwrap()), had);
        assert_eq!(count().await, "0 0");
        let shown = store.provisioning(&by, &reference).await.unwrap().unwrap();
        assert_eq!((shown.forgotten, shown.version), (0, is.version));
        let log = "SELECT details::text FROM audit_log WHERE kind = 'app_changed'
            ORDER BY id DESC LIMIT 1";
        let told = |log: String| log.contains(r#""provisioning.known""#) && log.contains(r#""2""#);
        assert!(told(fixture.database.value(log).await));

        // Whatever began at the host before ends now, and after it was removed and connected again.
        let none = || refused(ProvisioningFailure::NotConnected);
        let late = async |at: &OwnConnection| {
            assert_eq!(store.keep_account(own, app, at, &kims).await, none());
            let told = store.note_told(own, app, at, kim, &["kim@example.com"], false);
            assert_eq!(told.await, none().map(drop));
            assert_eq!(count().await, "0 0");
        };
        late(&at).await;
        change(moved(HERE)).await;
        late(&at).await;
        let at = found(store, a).await;
        assert_eq!(store.keep_account(own, app, &at, &robins).await, Ok(None));
        let was = store.remove_provisioning(&by, &reference, None).await;
        assert_eq!(was.unwrap().known, 1);
        change(first()).await;
        late(&at).await;
    }

    /// Each address that an app was told is known before it is told, also by another copy, and it is the oldest
    /// that is forgotten when there are very many.
    #[tokio::test]
    async fn what_an_app_was_told_stays_known() {
        let fixture = unconnected().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let (own, app, robin) = (a.organization, a.app, a.member.membership);
        let none = store
            .note_told(own, app, &gone(), robin, &["a"], false)
            .await;
        assert_eq!(none, refused(ProvisioningFailure::NotConnected));
        store
            .change_provisioning(&by, &Ref::Id(app), None, &first())
            .await
            .unwrap();
        let at = found(store, a).await;
        let other = open(&fixture.database.url()).await;
        for address in ["old@example.com", "new@example.com", "old@example.com"] {
            store
                .note_told(own, app, &at, robin, &[address], false)
                .await
                .unwrap();
        }
        let known = async || {
            let known = other.known_accounts(own, app, &[robin]).await.unwrap();
            known.into_iter().next().unwrap()
        };
        let twice = account(robin, None, &["new@example.com", "old@example.com"]);
        assert_eq!(known().await, twice);
        let many: Vec<_> = (0..199).map(|n| format!("{n}@example.com")).collect();
        let is = KnownAccount {
            known_as: many.clone(),
            ..account(robin, Some("7"), &[])
        };
        store.keep_account(own, app, &at, &is).await.unwrap();
        let known = known().await;
        assert_eq!(known.known_as.len(), 200);
        assert_eq!(known.known_as[0], "old@example.com");
        assert_eq!(known.known_as[1..], many);
    }

    /// Refusal R40. A second app at the place of another one is not connected, and is told which that is. Of two at once
    /// one is. That another organization is there is said to nobody.
    #[tokio::test]
    async fn one_place_has_one_app_of_an_organization() {
        let fixture = Fixture::create().await;
        let (a, store) = (&fixture.a, &fixture.store);
        let second = AppId::new();
        // The other organization is there.
        let place = "https://wiki.example.com/scim";
        let sql = format!(
            "SET session_replication_role = replica; DELETE FROM provisioning WHERE organization_id = '{0}';
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{second}', '{0}', issuer_id, 'second', 'Second' FROM apps WHERE id = '{1}';
            UPDATE provisioning SET address = '{place}'",
            a.organization, a.app
        );
        fixture.database.run(sql).await;
        let by = inside(store, a, &a.admin).await;
        let to = |address: &str| ConnectionChange {
            address: Some(address.to_owned()),
            token: Some(SealedToken(vec![1])),
            ..ConnectionChange::default()
        };
        let connect_by = async |store: &Store, app: AppId, address: &str| {
            let (app, change) = (Ref::Id(app), to(address));
            let done = store.change_provisioning(&by, &app, None, &change).await;
            done.map(|is| is.app.name)
        };
        let connect = async |app, address| connect_by(store, app, address).await;
        // Two copies of the program, each of which gets as far as it can before either has saved anything.
        let copies = [
            patient(store),
            patient(&open(&fixture.database.url()).await),
        ];
        let mut holds = fixture.database.superuser().await;
        let hold = "BEGIN; LOCK TABLE jobs IN EXCLUSIVE MODE";
        holds.execute(hold).await.unwrap();
        let (one, other, ()) = tokio::join!(
            connect_by(&copies[0], a.app, place),
            connect_by(&copies[1], second, place),
            async {
                fixture.database.until_waiting(2, || false).await;
                holds.execute("ROLLBACK").await.unwrap();
            }
        );
        assert_eq!([&one, &other].iter().filter(|one| one.is_ok()).count(), 1);
        let (first, late) = if one.is_ok() {
            (a.app, second)
        } else {
            (second, a.app)
        };
        let first_name = one.clone().or(other.clone()).unwrap();
        for refused in [
            one.and(other),
            connect(late, "https://WIKI.example.com:443/scim/").await,
            connect(late, "https://wiki.example.com.//%73cim").await,
        ] {
            let Err(Error::Management(Failure::Provisioning(ProvisioningFailure::SamePlace(at)))) =
                refused
            else {
                panic!("{refused:?}")
            };
            assert_eq!((at.id, at.name.as_str()), (first, first_name.as_str()));
        }
        let now = OffsetDateTime::now_utc();
        let tried = store.may_try_app(&by, &Ref::Id(late), place, now).await;
        assert!(matches!(
            tried,
            Err(Error::Management(Failure::Provisioning(
                ProvisioningFailure::SamePlace(_)
            )))
        ));
        // It can be changed where it is, and the second one goes anywhere else, and not back.
        connect(first, place).await.unwrap();
        connect(late, "https://wiki.example.com/other")
            .await
            .unwrap();
        connect(late, place).await.unwrap_err();
        assert_eq!(
            store.may_try_app(&by, &Ref::Id(first), place, now).await,
            Ok(MayTry::Now)
        );
    }
}
