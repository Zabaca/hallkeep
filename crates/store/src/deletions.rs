//! Accounts that an app is told to delete (ticket 33): how many that were in a day, and what took the app from whoever
//! had one.

use hallkeep_core::provisioning::{ToSettle, deletions_in_a_day};
use hallkeep_core::{Actor, AppId, Event, Named, OrganizationId};

use crate::Store;
use crate::called::name_in;
use crate::error::Result;

impl Store {
    /// Writes down that the app is about to be told to delete this account. The answer is no, and nothing is written,
    /// when nobody has said yes to that by name or in a preview and as many were deleted without such a word in the last
    /// 24 hours as [`deletions_in_a_day`] says. Who comes first has the room, one after the other.
    ///
    /// It counts what was sent and not what was done, since nobody may hear of that. The same account counts once.
    pub async fn may_delete(
        &self,
        owner: OrganizationId,
        app: AppId,
        was: &ToSettle,
        account: &str,
        is_agreed: bool,
    ) -> Result<bool> {
        self.in_organization(owner, |mut tx| async move {
            tx.hold_connection_at(app, was.with.place).await?;
            let is = tx.provisioned(app).await?;
            let Some(is) = is else {
                return Ok((tx, false));
            };
            let member = was.known.member;
            let name = sqlx::query("SELECT name::text FROM memberships WHERE organization_id = $1 AND id = $2")
                .bind(tx.organization())
                .bind(member.as_uuid())
                .fetch_one(tx.connection())
                .await?;
            let (is_sent, sent, accounts): (bool, i64, i64) = sqlx::query_as(
                "WITH sent AS MATERIALIZED (
                    SELECT details ->> 'account' AS account, (details ->> 'agreed')::boolean AS is_agreed
                    FROM audit_log WHERE organization_id = $1 AND kind = 'account_deletion_sent'
                        AND at > now() - interval '24 hours' AND details -> 'app' ->> 'id' = $2::uuid::text)
                SELECT EXISTS (SELECT FROM sent WHERE account = $3 AND is_agreed = $4),
                    (SELECT count(DISTINCT account) FROM sent WHERE NOT is_agreed AND account <> $3),
                    (SELECT count(*) FROM (SELECT account FROM sent UNION
                        SELECT account_id FROM app_accounts
                        WHERE organization_id = $1 AND app_id = $2 AND account_id IS NOT NULL) AS every)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(account)
            .bind(is_agreed)
            .fetch_one(tx.connection())
            .await?;
            let count = |many: i64| u64::try_from(many).unwrap_or(u64::MAX);
            if !is_agreed && count(sent) >= deletions_in_a_day(count(accounts)) {
                return Ok((tx, false));
            }
            if !is_sent {
                let event = Event::AccountDeletionSent {
                    app: is.app,
                    member: Named {
                        id: member,
                        name: name_in(&name, "name")?,
                    },
                    account: account.to_owned(),
                    agreed: is_agreed,
                };
                tx.record(Actor::System, &event).await?;
            }
            Ok((tx, true))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use tokio::task::JoinSet;

    use super::*;
    use crate::testing::Fixture;

    /// Refusal R40. Many copies of the program ask at once, each for another account. As many may delete theirs as go
    /// without a word, and no more, and each of those is in the log once.
    #[tokio::test]
    async fn no_more_are_deleted_than_have_room_however_many_ask_at_once() {
        let fixture = Fixture::create().await;
        let (owner, app) = (fixture.a.organization, fixture.a.app);
        let run = "UPDATE provisioning SET agreed_at = now(), stopped = NULL";
        fixture.database.run(run).await;
        let member = fixture.a.member.membership;
        let known = format!(
            "INSERT INTO app_accounts (organization_id, app_id, membership_id) VALUES ('{owner}', '{app}', '{member}')
            ON CONFLICT DO NOTHING"
        );
        fixture.database.run(&known).await;
        let mut asked = JoinSet::new();
        for n in 0..12 {
            let store = fixture.store.clone();
            asked.spawn(async move {
                let was = store.to_settle(owner, app, member).await.unwrap().unwrap();
                let id = n.to_string();
                let may = store
                    .may_delete(owner, app, &was, &id, false)
                    .await
                    .unwrap();
                (id, may)
            });
        }
        let asked = asked.join_all().await;
        let (may, may_not): (Vec<_>, Vec<_>) = asked.into_iter().partition(|(_, may)| *may);
        assert_eq!((may.len(), may_not.len()), (3, 9));
        let was = fixture
            .store
            .to_settle(owner, app, member)
            .await
            .unwrap()
            .unwrap();
        let (first, none) = (may[0].0.as_str(), may_not[0].0.as_str());
        let store = &fixture.store;
        let was = &was;
        let again =
            async |id: &str, is_agreed| store.may_delete(owner, app, was, id, is_agreed).await;
        assert_eq!(again(first, false).await, Ok(true));
        assert_eq!(again(none, false).await, Ok(false));
        // A yes has no such limit, and takes nobody's room.
        assert_eq!(again(none, true).await, Ok(true));
        let log = "SELECT string_agg(details ->> 'agreed', ' ' ORDER BY id) FROM audit_log
            WHERE kind = 'account_deletion_sent'";
        assert_eq!(fixture.database.value(log).await, "false false false true");
        let other = fixture.b.organization;
        assert!(
            fixture
                .store
                .may_delete(other, app, was, "7", false)
                .await
                .is_err()
        );
    }
}
