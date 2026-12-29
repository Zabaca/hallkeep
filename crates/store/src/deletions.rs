//! Accounts that an app is told to delete (ticket 33): how many that were in a day, and what took the app from whoever
//! had one.

use std::collections::HashMap;

use hallkeep_core::provisioning::{Lost, MayDelete, ToSettle, deletions_in_a_day};
use hallkeep_core::{Actor, AppId, EntryId, Event, Named, OrganizationId};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::Store;
use crate::called::{if_name_in, name_in};
use crate::error::Result;
use crate::scope::{InOrganization, Tx};

impl Store {
    /// Writes down that the app is about to be told to delete this account. Nothing is written when nobody has said yes to
    /// that by name or in a preview and as many were deleted without such a word in the last 24 hours as
    /// [`deletions_in_a_day`] says, nor when something is otherwise by now than `was` has it. Who comes first has the room,
    /// one after the other.
    ///
    /// It counts what was sent and not what was done, since nobody may hear of that. The same account counts once.
    pub async fn may_delete(
        &self,
        owner: OrganizationId,
        app: AppId,
        was: &ToSettle,
        account: &str,
        is_agreed: bool,
    ) -> Result<MayDelete> {
        self.in_organization(owner, |mut tx| async move {
            tx.hold_connection_at(app, was.with.place).await?;
            let member = was.known.member;
            // It can have waited for the ones before.
            let (mut tx, now) = tx.read_to_settle(app, member).await?;
            let is = tx.provisioned(app).await?;
            let Some(is) = is.filter(|_| now.is_some_and(|now| was.is_still(&now))) else {
                return Ok((tx, MayDelete::Changed));
            };
            let name = sqlx::query("SELECT name::text FROM memberships WHERE organization_id = $1 AND id = $2")
                .bind(tx.organization())
                .bind(member.as_uuid())
                .fetch_one(tx.connection())
                .await?;
            let (is_sent, sent, accounts, account): (bool, i64, i64, String) = sqlx::query_as(
                "WITH this AS MATERIALIZED (SELECT encode(sha256(convert_to($3, 'UTF8')), 'hex') AS account),
                sent AS MATERIALIZED (
                    SELECT details ->> 'account' AS account, (details ->> 'agreed')::boolean AS is_agreed
                    FROM audit_log WHERE organization_id = $1 AND kind = 'account_deletion_sent'
                        AND at > now() - interval '24 hours' AND details -> 'app' ->> 'id' = $2::uuid::text)
                SELECT EXISTS (SELECT FROM sent JOIN this USING (account) WHERE is_agreed = $4),
                    (SELECT count(DISTINCT sent.account) FROM sent, this WHERE NOT is_agreed AND sent.account <> this.account),
                    (SELECT count(*) FROM (SELECT account FROM sent UNION
                        SELECT encode(sha256(convert_to(account_id, 'UTF8')), 'hex') FROM app_accounts
                        WHERE organization_id = $1 AND app_id = $2 AND account_id IS NOT NULL) AS every),
                    (SELECT account FROM this)",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(account)
            .bind(is_agreed)
            .fetch_one(tx.connection())
            .await?;
            let count = |many: i64| u64::try_from(many).unwrap_or(u64::MAX);
            if !is_agreed && count(sent) >= deletions_in_a_day(count(accounts)) {
                return Ok((tx, MayDelete::NoRoom));
            }
            if !is_sent {
                let event = Event::AccountDeletionSent {
                    app: is.app,
                    member: Named {
                        id: member,
                        name: name_in(&name, "name")?,
                    },
                    account,
                    agreed: is_agreed,
                };
                tx.record(Actor::System, &event).await?;
            }
            Ok((tx, MayDelete::Now))
        })
        .await
    }
}

impl Tx<InOrganization> {
    /// The last thing in the log that took this app from each of these people. Of a group it is said only when the log has
    /// that they were in it until then, and that it led to the app. What nobody can tell is left out, and not guessed.
    pub(crate) async fn what_took(
        &mut self,
        app: AppId,
        members: &[Uuid],
    ) -> Result<HashMap<Uuid, Lost>> {
        let rows = sqlx::query(
            "WITH led AS MATERIALIZED (
                SELECT DISTINCT l.details -> 'to' -> 'group' ->> 'id' AS id
                FROM audit_log_about a JOIN audit_log l ON l.id = a.entry_id
                WHERE a.organization_id = $1 AND a.about = $2 AND l.kind = 'access_given'),
            who AS MATERIALIZED (
                SELECT m.id, m.ended_at, ARRAY(
                    SELECT id FROM (
                        SELECT DISTINCT ON (led.id) led.id, l.kind FROM audit_log_about a
                        JOIN audit_log l ON l.id = a.entry_id JOIN led ON led.id = l.details -> 'group' ->> 'id'
                        WHERE a.organization_id = $1 AND a.about = m.id
                            AND l.kind IN ('group_member_added', 'group_member_removed')
                        ORDER BY led.id, a.at DESC, a.entry_id DESC) AS last
                    WHERE kind = 'group_member_added') AS groups
                FROM memberships m JOIN app_accounts k ON k.organization_id = $1 AND k.app_id = $2
                    AND k.membership_id = m.id
                WHERE m.organization_id = $1 AND m.id = ANY ($3) AND k.seen ->> 'should' = 'have_none')
            SELECT who.id AS member, took.* FROM who CROSS JOIN LATERAL (
                SELECT l.id, l.at, l.kind, l.actor_name::text,
                    coalesce(l.details #>> '{group,title}', l.details #>> '{group,name}',
                        l.details #>> '{from,group,title}', l.details #>> '{from,group,name}') AS group_title
                FROM audit_log_about a JOIN audit_log l ON l.id = a.entry_id
                WHERE a.organization_id = $1 AND a.about = ANY (ARRAY[who.id, $2] || who.groups::uuid[])
                    AND CASE l.kind
                        WHEN 'membership_ended' THEN l.details -> 'member' ->> 'id' = who.id::text
                        WHEN 'group_member_removed' THEN l.details -> 'member' ->> 'id' = who.id::text
                            AND l.details -> 'group' ->> 'id' IN (SELECT id FROM led)
                        WHEN 'group_removed' THEN l.details -> 'group' ->> 'id' = ANY (who.groups)
                        WHEN 'access_taken' THEN l.details -> 'app' ->> 'id' = $2::text
                            AND (l.details -> 'from' -> 'person' ->> 'id' = who.id::text
                                OR l.details -> 'from' -> 'group' ->> 'id' = ANY (who.groups))
                        ELSE false END
                ORDER BY a.at DESC, a.entry_id DESC LIMIT 1) took",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(members)
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| -> Result<(Uuid, Lost)> {
            let lost = Lost {
                entry: EntryId::from_uuid(row.try_get("id")?),
                at: row.try_get("at")?,
                kind: row.try_get("kind")?,
                group: if_name_in(row, "group_title")?,
                by: if_name_in(row, "actor_name")?,
            };
            Ok((row.try_get("member")?, lost))
        };
        rows.iter().map(read).collect()
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::provisioning::ShouldBe;
    use hallkeep_core::{Holder, Management as _, MembershipId, NewGroup, Ref};
    use sqlx::{AssertSqlSafe, Executor as _};
    use time::OffsetDateTime;
    use tokio::task::JoinSet;

    use super::MayDelete;
    use crate::manage::tests::inside;
    use crate::testing::{Fixture, end_membership};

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
                let may = store.may_delete(owner, app, &was, &id, false).await;
                (id, may.unwrap() == MayDelete::Now)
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
        assert_eq!(again(first, false).await, Ok(MayDelete::Now));
        assert_eq!(again(none, false).await, Ok(MayDelete::NoRoom));
        // A yes has no such limit, and takes nobody's room.
        assert_eq!(again(none, true).await, Ok(MayDelete::Now));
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

    /// Refusal R40. Somebody gets the app again while their deletion waits for its turn to be counted. No job has seen that
    /// yet.
    #[tokio::test]
    async fn nobody_is_deleted_who_got_the_app_again_while_it_was_counted() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (owner, app, member) = (a.organization, a.app, a.member.membership);
        let ready = format!(
            "UPDATE provisioning SET agreed_at = now(), stopped = NULL; DELETE FROM access WHERE organization_id = '{owner}';
            INSERT INTO app_accounts (organization_id, app_id, membership_id) VALUES ('{owner}', '{app}', '{member}')
            ON CONFLICT DO NOTHING"
        );
        fixture.database.run(&ready).await;
        let was = store.to_settle(owner, app, member).await.unwrap().unwrap();
        assert_eq!(was.should, ShouldBe::HaveNone);
        let mut other = fixture.database.superuser().await;
        let begin = "BEGIN; SELECT FROM provisioning FOR UPDATE";
        other.execute(AssertSqlSafe(begin)).await.unwrap();
        let (deleting, seen) = (store.clone(), was.clone());
        let may =
            tokio::spawn(async move { deleting.may_delete(owner, app, &seen, "7", true).await });
        fixture.database.until_one_waits().await;
        let back = format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{owner}', '{app}', '{member}'); COMMIT"
        );
        other.execute(AssertSqlSafe(back)).await.unwrap();
        assert_eq!(may.await.unwrap(), Ok(MayDelete::Changed));
        let log = "SELECT count(*) FROM audit_log WHERE kind = 'account_deletion_sent'";
        assert_eq!(fixture.database.value(log).await, "0");
    }

    /// Whoever is asked about many who lost an app at once is told which change that was, and of nobody more than the log
    /// has.
    #[tokio::test]
    async fn what_took_an_app_from_somebody_is_what_the_log_says() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = &inside(store, a, &a.admin).await;
        let app = Ref::Id(a.app);
        let group = async |name: &str, leads: bool| {
            let new = NewGroup {
                name: name.to_owned(),
                title: name.to_uppercase(),
                external_id: None,
            };
            let made = store
                .add_group(by, &new, None, OffsetDateTime::now_utc())
                .await;
            let group = Ref::Id(made.unwrap().into_inner().id);
            if leads {
                store
                    .grant(
                        by,
                        &app,
                        &Holder::Group(group.clone()),
                        None,
                        None,
                        OffsetDateTime::now_utc(),
                    )
                    .await
                    .unwrap();
            }
            group
        };
        let sales = group("sales", true).await;
        let office = group("office", true).await;
        let choir = group("choir", false).await;
        let (robin, kim, sam) = (a.member.membership, a.shared.membership, a.admin.membership);
        // Sam is only in one that never led there.
        for (who, groups) in [
            (robin, vec![&sales, &choir]),
            (kim, vec![&office, &choir]),
            (sam, vec![&choir]),
        ] {
            for group in groups {
                store.add_to_group(by, group, who).await.unwrap();
            }
        }
        let known = format!(
            "INSERT INTO app_accounts (organization_id, app_id, membership_id, seen, seen_at)
            SELECT '{org}', '{app}', id, '{{ \"should\": \"have_none\" }}', now() FROM memberships
            WHERE organization_id = '{org}' ON CONFLICT (organization_id, app_id, membership_id)
                DO UPDATE SET seen = excluded.seen, seen_at = now()",
            org = a.organization,
            app = a.app
        );
        fixture.database.run(&known).await;
        let took = async || {
            let ids = [robin, kim, sam].map(MembershipId::as_uuid);
            let app = a.app;
            let all = store.in_organization(a.organization, |mut tx| async move {
                let all = tx.what_took(app, &ids).await?;
                Ok((tx, all))
            });
            let all = all.await.unwrap();
            [robin, kim, sam].map(|who| {
                let lost = all.get(&who.as_uuid())?;
                Some((lost.kind.clone(), lost.group.clone()))
            })
        };
        let of =
            |kind: &str, group: Option<&str>| Some((kind.to_owned(), group.map(str::to_owned)));
        assert_eq!(took().await, [None, None, None]);
        // Kim was out of it before the group went, which is nothing to them.
        store.remove_from_group(by, &office, kim).await.unwrap();
        store.remove_group(by, &office).await.unwrap();
        store.remove_group(by, &sales).await.unwrap();
        // One that never led there.
        store.remove_group(by, &choir).await.unwrap();
        let expected = [
            of("group_removed", Some("SALES")),
            of("group_member_removed", Some("OFFICE")),
            None,
        ];
        assert_eq!(took().await, expected);
        end_membership(store, by, robin).await.unwrap();
        assert_eq!(took().await[0], of("membership_ended", None));
    }
}
