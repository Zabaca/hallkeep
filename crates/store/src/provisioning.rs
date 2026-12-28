//! How the apps are connected whose accounts Hallkeep looks after, and what is known of each account (ticket 33).

use hallkeep_core::provisioning::{
    Closing, Connection, ConnectionChange, EverybodyStorage, KnownAccount, OwnConnection,
    ProvisionedApp, Provisioning, ProvisioningFailure, SealedToken, Somebody, State, Stopped, Who,
    disconnected,
};
use hallkeep_core::{
    Acting, AppId, Event, Failure, InvitationId, MembershipId, OrganizationId, Permission, Ref,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::{each, mention};
use crate::organization::expected;
use crate::scope::{InOrganization, Tx};

impl From<ProvisioningFailure> for Error {
    fn from(why: ProvisioningFailure) -> Self {
        Failure::Provisioning(why).into()
    }
}

/// What a later version wrote is nothing that this one can go by.
fn known<T>(read: Option<T>) -> Result<T> {
    read.ok_or_else(|| Failure::Fault.into())
}

fn connection(row: &PgRow) -> Result<Connection> {
    let ways: Value = row.try_get("ways")?;
    Ok(Connection {
        address: row.try_get("address")?,
        ways: known(serde_json::from_value(ways).ok())?,
        closing: known(Closing::from_word(row.try_get("closing")?))?,
        puts_right: row.try_get("puts_right")?,
    })
}

fn state(row: &PgRow) -> Result<State> {
    let agreed_at: Option<OffsetDateTime> = row.try_get("agreed_at")?;
    let stopped: Option<String> = row.try_get("stopped")?;
    Ok(match stopped {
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

    async fn change_provisioning(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &ConnectionChange,
    ) -> Result<ProvisionedApp> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let id = tx.hold_app(app).await?;
            expected(version, tx.app_version(id).await?)?;
            let was = tx.provisioned(id).await?;
            let (becomes, changes) = change.apply(was.as_ref().map(|was| &was.connection))?;
            if let (true, Some(was)) = (changes.is_empty(), was) {
                return Ok((tx, was));
            }
            tx.save_connection(id, &becomes, change.token.as_ref())
                .await?;
            tx.count_app_change(id).await?;
            let is = tx.provisioned(id).await?;
            let is = is.ok_or(ProvisioningFailure::NotConnected)?;
            let app = is.app.clone();
            tx.record(by.actor(), &Event::AppChanged { app, changes })
                .await?;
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
            // Whatever is being kept of an account is counted, or finds nothing to be kept with.
            tx.hold_connection(id).await?;
            let was = tx.provisioned(id).await?;
            let was = was.ok_or(ProvisioningFailure::NotConnected)?;
            sqlx::query("DELETE FROM provisioning WHERE organization_id = $1 AND app_id = $2")
                .bind(tx.organization())
                .bind(id.as_uuid())
                .execute(tx.connection())
                .await?;
            tx.count_app_change(id).await?;
            let event = Event::AppChanged {
                app: was.app.clone(),
                changes: vec![disconnected(&was.connection)],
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
            let row = sqlx::query(
                "SELECT c.address, c.token, c.ways, c.closing, c.puts_right, c.agreed_at, c.stopped,
                    a.needs_full_name
                FROM provisioning c
                JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
                WHERE c.organization_id = $1 AND c.app_id = $2",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            let read = |row: &PgRow| -> Result<OwnConnection> {
                Ok(OwnConnection {
                    connection: connection(row)?,
                    token: SealedToken(row.try_get("token")?),
                    state: state(row)?,
                    needs_full_name: row.try_get("needs_full_name")?,
                })
            };
            let found = row.as_ref().map(read).transpose()?;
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
        let ways = &ways(&found_with.connection)?;
        self.in_organization(owner, |mut tx| async move {
            // Each token that is given is sealed anew, so the same one is the same time that it was given.
            let stopped = sqlx::query(
                "UPDATE provisioning SET stopped = $6 WHERE organization_id = $1 AND app_id = $2
                    AND address = $3 AND token = $4 AND ways = $5 AND stopped IS NULL",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(&found_with.connection.address)
            .bind(&found_with.token.0)
            .bind(ways)
            .bind(why.as_str())
            .execute(tx.connection())
            .await?;
            Ok((tx, stopped.rows_affected() == 1))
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
                "SELECT membership_id, account_id, known_as, other_id FROM app_accounts
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = ANY ($3)
                ORDER BY membership_id",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(each(members, |one| one.as_uuid()))
            .fetch_all(tx.connection())
            .await?;
            let read = |row: &PgRow| -> Result<KnownAccount> {
                Ok(KnownAccount {
                    member: MembershipId::from_uuid(row.try_get("membership_id")?),
                    id: row.try_get("account_id")?,
                    known_as: row.try_get("known_as")?,
                    other_id: row.try_get("other_id")?,
                })
            };
            let found = rows.iter().map(read).collect::<Result<_>>()?;
            Ok((tx, found))
        })
        .await
    }

    async fn note_address_told(
        &self,
        owner: OrganizationId,
        app: AppId,
        member: MembershipId,
        address: &str,
    ) -> Result<()> {
        self.in_organization(owner, |mut tx| async move {
            tx.hold_connection(app).await?;
            sqlx::query(
                "INSERT INTO app_accounts AS k (organization_id, app_id, membership_id, known_as)
                VALUES ($1, $2, $3, ARRAY[$4])
                ON CONFLICT (organization_id, app_id, membership_id)
                    DO UPDATE SET known_as = last_names(k.known_as || excluded.known_as)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(member.as_uuid())
            .bind(address)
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
        is: &KnownAccount,
    ) -> Result<Option<MembershipId>> {
        self.in_organization(owner, |mut tx| async move {
            // Of two people who are to have one account at once, the second finds it with the first.
            tx.hold_connection(app).await?;
            let had = sqlx::query_scalar(
                "UPDATE app_accounts SET account_id = NULL, other_id = NULL
                WHERE organization_id = $1 AND app_id = $2 AND account_id = $3
                    AND membership_id <> $4 RETURNING membership_id",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(&is.id)
            .bind(is.member.as_uuid())
            .fetch_optional(tx.connection())
            .await?;
            sqlx::query(
                "INSERT INTO app_accounts AS k
                    (organization_id, app_id, membership_id, account_id, known_as, other_id)
                VALUES ($1, $2, $3, $4, last_names($5), $6)
                ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET
                    account_id = excluded.account_id, other_id = excluded.other_id,
                    known_as = last_names(k.known_as || excluded.known_as)",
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
            Ok((tx, had.map(MembershipId::from_uuid)))
        })
        .await
    }
}

impl EverybodyStorage for Store {
    async fn everybody_rows(&self, owner: OrganizationId, app: AppId) -> Result<Vec<Somebody>> {
        self.in_organization(owner, |mut tx| async move {
            // One statement, so that nobody who joins by an invitation meanwhile is in neither half of it. Whoever
            // has left counts for as long as an account is known as theirs, and a yes takes that from them. An
            // invitation to the address of a member is nobody beside them.
            let rows = sqlx::query(
                "SELECT m.id, false AS is_invited,
                    CASE WHEN m.ended_at IS NULL THEN m.address::text END AS address,
                    k.account_id, coalesce(k.known_as, '{}') AS known_as, k.other_id
                FROM memberships m
                LEFT JOIN app_accounts k ON k.organization_id = m.organization_id
                    AND k.app_id = $2 AND k.membership_id = m.id
                WHERE m.organization_id = $1 AND (m.ended_at IS NULL OR k.account_id IS NOT NULL)
                UNION ALL
                SELECT i.id, true, i.address::text, NULL, '{}', NULL FROM invitations i
                WHERE i.organization_id = $1 AND i.used_at IS NULL AND i.revoked_at IS NULL
                    AND i.expires_at > now()
                    AND NOT EXISTS (SELECT FROM memberships m
                        WHERE m.organization_id = $1 AND m.ended_at IS NULL
                            AND m.address_key = i.address_key)",
            )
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
                    account: row.try_get("account_id")?,
                    known_as: row.try_get("known_as")?,
                    other_id: row.try_get("other_id")?,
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
    async fn app_version(&mut self, app: AppId) -> Result<i64> {
        let version =
            sqlx::query_scalar("SELECT version FROM apps WHERE organization_id = $1 AND id = $2")
                .bind(self.organization())
                .bind(app.as_uuid())
                .fetch_one(self.connection())
                .await?;
        Ok(version)
    }

    async fn provisioned(&mut self, app: AppId) -> Result<Option<ProvisionedApp>> {
        let row = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text, a.version, c.address, c.ways, c.closing,
                c.puts_right, c.agreed_at, c.stopped,
                (SELECT count(*) FROM app_accounts k WHERE k.organization_id = $1
                    AND k.app_id = $2 AND k.account_id IS NOT NULL) AS known
            FROM provisioning c
            JOIN apps a ON a.organization_id = c.organization_id AND a.id = c.app_id
            WHERE c.organization_id = $1 AND c.app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let read = |row: &PgRow| -> Result<ProvisionedApp> {
            let known: i64 = row.try_get("known")?;
            Ok(ProvisionedApp {
                app: mention(row, ["id", "name", "title"], AppId::from_uuid)?,
                version: row.try_get("version")?,
                connection: connection(row)?,
                state: state(row)?,
                known: u32::try_from(known).unwrap_or(u32::MAX),
            })
        };
        row.as_ref().map(read).transpose()
    }

    /// Whoever keeps something of an account does it one after the other, and the connection stays until then.
    async fn hold_connection(&mut self, app: AppId) -> Result<()> {
        let held = sqlx::query(
            "SELECT FROM provisioning WHERE organization_id = $1 AND app_id = $2 FOR NO KEY UPDATE",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        held.map(drop)
            .ok_or_else(|| ProvisioningFailure::NotConnected.into())
    }

    /// The token that is there stays when none is given. The yes was to what the app had at its address, and
    /// whatever stopped it can have been put right by another address, token or way.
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
                agreed_at = CASE WHEN c.address = excluded.address THEN c.agreed_at END,
                stopped = CASE WHEN (c.address, c.token, c.ways)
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
        Ok(())
    }
}

#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use hallkeep_core::provisioning::{Everybody, ExternalIds, Ways};
    use hallkeep_core::{ApprovalFailure, KnownKind, NotAllowed, Risk, Role, Thing};
    use tokio::sync::Barrier;
    use tokio::task::JoinSet;

    use super::*;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Side, open};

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
        let kept = store.keep_account(own, b.app, &nobodys).await;
        assert_eq!(kept, none);
        let other = account(b.member.membership, Some("kim"), &[]);
        let kept = store.keep_account(own, a.app, &other).await;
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
        assert_eq!(change(other).await, State::On);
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

        // Each of what it can have stopped for lets it go on, and nothing else does.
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
            assert_eq!(change(again).await, State::On);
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
        let keep = async |is: &KnownAccount| store.keep_account(own, app, is).await.unwrap();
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
        let keep = async |is: &KnownAccount| store.keep_account(own, app, is).await;
        let none = keep(&account(robin, Some("7"), &[])).await;
        assert_eq!(none, refused(ProvisioningFailure::NotConnected));
        store
            .change_provisioning(&by, &Ref::Id(app), None, &first())
            .await
            .unwrap();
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
        assert_eq!(shown.unwrap().known, 1);

        // Many at once: one of them has it in the end, and nobody is refused.
        let barrier = Arc::new(Barrier::new(10));
        let mut all = JoinSet::new();
        for n in 0..10 {
            let (store, barrier) = (store.clone(), barrier.clone());
            let who = if n % 2 == 0 { robin } else { kim };
            all.spawn(async move {
                barrier.wait().await;
                let is = account(who, Some("9"), &[]);
                store.keep_account(own, app, &is).await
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
        assert_eq!(was.unwrap().known, 0);
        assert_eq!(known().await, []);
    }

    /// Each address that an app was told is known before it is told, also by another copy, and it is the oldest
    /// that is forgotten when there are very many.
    #[tokio::test]
    async fn what_an_app_was_told_stays_known() {
        let fixture = unconnected().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let (own, app, robin) = (a.organization, a.app, a.member.membership);
        let none = store.note_address_told(own, app, robin, "a").await;
        assert_eq!(none, refused(ProvisioningFailure::NotConnected));
        store
            .change_provisioning(&by, &Ref::Id(app), None, &first())
            .await
            .unwrap();
        let other = open(&fixture.database.url()).await;
        for address in ["old@example.com", "new@example.com", "old@example.com"] {
            store
                .note_address_told(own, app, robin, address)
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
        store.keep_account(own, app, &is).await.unwrap();
        let known = known().await;
        assert_eq!(known.known_as.len(), 200);
        assert_eq!(known.known_as[0], "old@example.com");
        assert_eq!(known.known_as[1..], many);
    }
}
