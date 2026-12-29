//! Accounts that an app is told to delete (ticket 33): how many that were in a day, and what took the app from whoever
//! had one.

use std::collections::{HashMap, HashSet};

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

/// Something in the log that has to do with who can open an app.
struct Entry {
    kind: String,
    group: Option<Uuid>,
    /// The membership that it is about.
    member: Option<Uuid>,
    lost: Lost,
}

/// What the log has of who could open an app, the last first, and how it is now. An entry says what was changed and not
/// what it changed for somebody, and the log does not go back to the beginning.
struct Past {
    entries: Vec<Entry>,
    /// Who is in which group, of those that are there.
    inside: HashSet<(Uuid, Uuid)>,
    /// The groups that are there, each with whether it leads to the app.
    groups: HashMap<Uuid, bool>,
    /// Whether anybody of the organization can open the app.
    is_open: bool,
}

impl Past {
    /// The entries before this one, the last first, and those after it, the first first.
    fn around(&self, at: usize) -> (impl Iterator<Item = &Entry>, impl Iterator<Item = &Entry>) {
        let (after, before) = self.entries.split_at(at);
        (before.iter().skip(1), after.iter().rev())
    }

    /// Whether all that there ever was of this group is in the log.
    fn is_whole(&self, group: Uuid) -> bool {
        let mut entries = self.entries.iter();
        entries.any(|one| one.kind == "group_added" && one.group == Some(group))
    }

    /// Whether a group led to the app right before an entry. None when nothing tells.
    fn led(&self, group: Uuid, at: usize) -> Option<bool> {
        let tells = |one: &&Entry| match one.kind.as_str() {
            "access_given" | "access_taken" => one.group == Some(group),
            kind => matches!(kind, "app_closed_to" | "app_role_removed"),
        };
        let (before, after) = self.around(at);
        let before: Vec<_> = before.filter(tells).map(|one| one.kind.as_str()).collect();
        let many = |kind: &str| before.iter().filter(|one| **one == kind).count();
        match before.first() {
            Some(&"access_given") => Some(true),
            Some(&"app_closed_to") => Some(false),
            // It can lead there by several roles, and each is given and taken by itself.
            Some(&"access_taken") => (self.is_whole(group) && many("app_role_removed") == 0)
                .then(|| many("access_given") > many("access_taken")),
            Some(_) => None,
            None => match (after.filter(tells).next(), self.groups.get(&group)) {
                (Some(next), _) if next.kind == "access_taken" => Some(true),
                (None, Some(leads)) => Some(*leads),
                _ => self.is_whole(group).then_some(false),
            },
        }
    }

    /// Whether somebody was in a group right before an entry. None when nothing tells.
    fn was_in(&self, group: Uuid, member: Uuid, at: usize) -> Option<bool> {
        let tells = |one: &&Entry| {
            one.member == Some(member)
                && match one.kind.as_str() {
                    "group_member_added" | "group_member_removed" => one.group == Some(group),
                    kind => kind == "membership_ended",
                }
        };
        let (mut before, mut after) = self.around(at);
        if let Some(last) = before.find(tells) {
            return Some(last.kind == "group_member_added");
        }
        match after.find(tells) {
            Some(next) => Some(next.kind == "group_member_removed"),
            None if self.groups.contains_key(&group) => {
                Some(self.inside.contains(&(group, member)))
            }
            None => self.is_whole(group).then_some(false),
        }
    }

    /// The change by which they lost the app, which is the last that took one of their ways to it. When it cannot be told
    /// of one whether it did, it is not known.
    fn took_from(&self, member: Uuid, has_left: bool) -> Option<&Entry> {
        if has_left || !self.is_open {
            return self.entries.iter().find(|one| {
                let kind = one.kind.as_str();
                has_left && kind == "membership_ended" && one.member == Some(member)
                    || !has_left && kind == "app_closed_to"
            });
        }
        for (at, one) in self.entries.iter().enumerate() {
            let is_theirs = one.member == Some(member);
            let is_one = match (one.kind.as_str(), one.group) {
                ("access_taken", None) => Some(is_theirs),
                ("access_taken", Some(group)) => self.was_in(group, member, at),
                ("group_member_removed", Some(group)) if is_theirs => self.led(group, at),
                ("group_removed", Some(group)) => {
                    match (self.was_in(group, member, at), self.led(group, at)) {
                        (Some(false), _) | (_, Some(false)) => Some(false),
                        (was_in, led) => was_in.and(led),
                    }
                }
                // For whom it did is in no entry.
                ("app_closed_to" | "app_role_removed", _) => None,
                ("membership_ended", _) if is_theirs => None,
                _ => Some(false),
            };
            if is_one? {
                return Some(one);
            }
        }
        None
    }
}

impl Tx<InOrganization> {
    /// What took this app from each of these people, as far as the log can tell. Whom it is not certain of is left out.
    pub(crate) async fn what_took(
        &mut self,
        app: AppId,
        members: &[Uuid],
    ) -> Result<HashMap<Uuid, Lost>> {
        let gone: Vec<(Uuid, bool)> = sqlx::query_as(
            "SELECT m.id, m.ended_at IS NOT NULL FROM memberships m
            JOIN app_accounts k ON k.organization_id = $1 AND k.app_id = $2 AND k.membership_id = m.id
            WHERE m.organization_id = $1 AND m.id = ANY ($3) AND k.seen ->> 'should' = 'have_none'",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(members)
        .fetch_all(self.connection())
        .await?;
        if gone.is_empty() {
            return Ok(HashMap::new());
        }
        let members: Vec<_> = gone.iter().map(|(id, _)| *id).collect();
        let rows = sqlx::query(
            "WITH near AS MATERIALIZED (
                SELECT DISTINCT l.id, l.at, l.kind, l.actor_name, l.details,
                    coalesce(l.details #>> '{group,id}', l.details #>> '{to,group,id}',
                        l.details #>> '{from,group,id}')::uuid AS in_group,
                    coalesce(l.details #>> '{member,id}', l.details #>> '{to,person,id}',
                        l.details #>> '{from,person,id}')::uuid AS member
                FROM audit_log_about a JOIN audit_log l ON l.id = a.entry_id
                WHERE a.organization_id = $1 AND (
                    a.about = $2 AND (l.kind IN ('access_given', 'access_taken', 'app_role_removed')
                        OR l.kind = 'app_closed_to' AND l.details #>> '{organization,id}' = $1::text)
                    OR a.about = ANY ($3)
                        AND l.kind IN ('group_member_added', 'group_member_removed', 'membership_ended'))),
            of_groups AS (
                SELECT DISTINCT l.id, l.at, l.kind, l.actor_name, l.details, a.about AS in_group, NULL::uuid AS member
                FROM audit_log_about a JOIN audit_log l ON l.id = a.entry_id
                WHERE a.organization_id = $1 AND l.kind IN ('group_added', 'group_removed')
                    AND a.about IN (SELECT in_group FROM near
                        -- What led there can be older than the log.
                        UNION SELECT (details #>> '{group,id}')::uuid FROM audit_log
                            WHERE organization_id = $1 AND kind = 'group_removed'))
            SELECT id, at, kind, actor_name::text, in_group, member,
                coalesce(details #>> '{group,title}', details #>> '{group,name}',
                    details #>> '{from,group,title}', details #>> '{from,group,name}') AS group_title
            FROM (SELECT * FROM near WHERE member IS NULL OR member = ANY ($3)
                UNION ALL SELECT * FROM of_groups) AS entries
            ORDER BY at DESC, id DESC",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(&members)
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| -> Result<Entry> {
            Ok(Entry {
                kind: row.try_get("kind")?,
                group: row.try_get("in_group")?,
                member: row.try_get("member")?,
                lost: Lost {
                    entry: EntryId::from_uuid(row.try_get("id")?),
                    at: row.try_get("at")?,
                    kind: row.try_get("kind")?,
                    group: if_name_in(row, "group_title")?,
                    by: if_name_in(row, "actor_name")?,
                },
            })
        };
        let entries = rows.iter().map(read).collect::<Result<Vec<_>>>()?;
        let named: Vec<_> = entries.iter().filter_map(|one| one.group).collect();
        let groups: Vec<(Uuid, bool)> = sqlx::query_as(
            "SELECT id, EXISTS (SELECT FROM access a
                WHERE a.organization_id = $1 AND a.app_id = $2 AND a.group_id = g.id)
            FROM groups g WHERE organization_id = $1 AND id = ANY ($3)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(&named)
        .fetch_all(self.connection())
        .await?;
        let inside: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT group_id, membership_id FROM group_members
            WHERE organization_id = $1 AND group_id = ANY ($2) AND membership_id = ANY ($3)",
        )
        .bind(self.organization())
        .bind(&named)
        .bind(&members)
        .fetch_all(self.connection())
        .await?;
        let is_open: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM app_organizations WHERE app_id = $2 AND served_organization_id = $1)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let past = Past {
            entries,
            inside: inside.into_iter().collect(),
            groups: groups.into_iter().collect(),
            is_open,
        };
        let took = gone.into_iter().filter_map(|(member, has_left)| {
            let took = past.took_from(member, has_left)?;
            Some((member, took.lost.clone()))
        });
        Ok(took.collect())
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::provisioning::ShouldBe;
    use hallkeep_core::{
        Holder, Management as _, MembershipId, NewAppRole, NewGroup, Organizations as _, Ref,
    };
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

    /// Whoever is asked about it is not told of a change that took nothing from them. Where the log cannot tell, nothing is
    /// said.
    #[tokio::test]
    async fn no_older_change_is_said_to_have_taken_an_app() {
        type Expected = Option<(&'static str, Option<&'static str>)>;
        let office: Expected = Some(("group_member_removed", Some("OFFICE")));
        let cases: [(&[&str], Expected); 14] = [
            (
                &["out office", "out sales"],
                Some(("group_member_removed", Some("SALES"))),
            ),
            (&["out office", "closed"], Some(("app_closed_to", None))),
            // One that led nowhere any more.
            (
                &["not office", "not sales", "out office"],
                Some(("access_taken", Some("SALES"))),
            ),
            (
                &["not office", "not sales", "gone office"],
                Some(("access_taken", Some("SALES"))),
            ),
            // They were not in it any more.
            (&["out sales", "out office", "not sales"], office),
            (&["out sales", "out office", "gone sales"], office),
            (&["out office", "role"], None),
            (&["out office", "closed", "open"], None),
            // One of two that a group had leads there as before.
            (
                &["out office", "also sales", "not sales", "out sales"],
                Some(("group_member_removed", Some("SALES"))),
            ),
            (
                &["out office", "also sales", "role", "not sales", "out sales"],
                None,
            ),
            // What came before the log begins.
            (
                &["log", "out sales", "not sales"],
                Some(("group_member_removed", Some("SALES"))),
            ),
            (
                &["out office", "log", "out sales"],
                Some(("group_member_removed", Some("SALES"))),
            ),
            (
                &["out office", "not sales", "log"],
                Some(("access_taken", Some("SALES"))),
            ),
            (&["out office", "gone sales", "forget sales"], None),
        ];
        for (steps, expected) in cases {
            let fixture = Fixture::create().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let by = &inside(store, a, &a.admin).await;
            let (app, robin, now) = (
                Ref::Id(a.app),
                a.member.membership,
                OffsetDateTime::now_utc(),
            );
            let run = async |sql: &str| {
                let sql = format!("SET session_replication_role = replica; {sql}");
                fixture.database.run(&sql).await;
            };
            run("DELETE FROM access; DELETE FROM group_members").await;
            let role = NewAppRole {
                name: "drafter".to_owned(),
                title: "Drafter".to_owned(),
            };
            let role = store.add_app_role(by, &app, &role, None, now).await;
            let role = Ref::Id(role.unwrap().into_inner().id);
            let mut groups = Vec::new();
            for name in ["office", "sales"] {
                let new = NewGroup {
                    name: name.to_owned(),
                    title: name.to_uppercase(),
                    external_id: None,
                };
                let made = store.add_group(by, &new, None, now).await;
                let group = Ref::Id(made.unwrap().into_inner().id);
                let to = Holder::Group(group.clone());
                // Only the role leads by this one, where it is about the role.
                let with =
                    Some(&role).filter(|_| name == "sales" && steps == ["out office", "role"]);
                let given = store.grant(by, &app, &to, with, None, now).await;
                store.add_to_group(by, &group, robin).await.unwrap();
                groups.push((name, group, given.unwrap().into_inner().id));
            }
            for step in steps {
                let (what, name) = step.split_once(' ').unwrap_or((step, "sales"));
                let (_, group, grant) = groups.iter().find(|(one, ..)| *one == name).unwrap();
                match what {
                    "out" => _ = store.remove_from_group(by, group, robin).await.unwrap(),
                    "not" => _ = store.remove_grant(by, *grant).await.unwrap(),
                    "gone" => _ = store.remove_group(by, group).await.unwrap(),
                    "also" => {
                        let to = Holder::Group(group.clone());
                        let also = store.grant(by, &app, &to, Some(&role), None, now);
                        also.await.unwrap();
                    }
                    "closed" => _ = store.close_app(by, &app, a.organization).await.unwrap(),
                    "role" => _ = store.remove_app_role(by, &app, &role, None).await.unwrap(),
                    "open" => {
                        run(&format!(
                            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                            VALUES ('{0}', '{1}', '{0}')",
                            a.organization, a.app
                        ))
                        .await;
                    }
                    // All but the last entry.
                    "log" => {
                        run("CREATE TEMP TABLE old AS SELECT id FROM audit_log ORDER BY at DESC, id DESC OFFSET 1;
                            DELETE FROM audit_log_about WHERE entry_id IN (SELECT id FROM old);
                            DELETE FROM audit_log WHERE id IN (SELECT id FROM old)")
                        .await;
                    }
                    _ => {
                        let group = "(SELECT details #>> '{group,id}' FROM audit_log WHERE kind = 'group_removed')";
                        run(&format!(
                            "CREATE TEMP TABLE old AS SELECT id FROM audit_log WHERE kind <> 'group_removed'
                                AND (details #>> '{{group,id}}' = {group} OR details #>> '{{to,group,id}}' = {group});
                            DELETE FROM audit_log_about WHERE entry_id IN (SELECT id FROM old);
                            DELETE FROM audit_log WHERE id IN (SELECT id FROM old)"
                        ))
                        .await;
                    }
                }
            }
            run(&format!(
                "INSERT INTO app_accounts (organization_id, app_id, membership_id, seen, seen_at)
                VALUES ('{}', '{}', '{robin}', '{{ \"should\": \"have_none\" }}', now())
                ON CONFLICT (organization_id, app_id, membership_id) DO UPDATE SET seen = excluded.seen, seen_at = now()",
                a.organization, a.app
            ))
            .await;
            let (app, ids) = (a.app, [robin.as_uuid()]);
            let all = store.in_organization(a.organization, |mut tx| async move {
                let all = tx.what_took(app, &ids).await?;
                Ok((tx, all))
            });
            let mut all = all.await.unwrap();
            let lost = all.remove(&robin.as_uuid());
            let lost = lost
                .as_ref()
                .map(|one| (one.kind.as_str(), one.group.as_deref()));
            assert_eq!(lost, expected, "{steps:?}");
        }
    }
}
