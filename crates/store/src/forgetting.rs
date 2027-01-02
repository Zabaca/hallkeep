//! An owner takes out the name and the address of somebody who left long ago, for good (ticket 34). The log
//! and the reports on those who left are changed by one function of the database (migration 0073). The rest
//! is here: the membership and its invitations.
//!
//! What apps call them stays (`saml_person_ids`, `app_person_ids`, `known_elsewhere`, `app_accounts`, and the
//! prints of `saml_names`), else somebody new with the same name would come into their account there. So no
//! name being left is promised nowhere.
//!
//! Only what is about them changes: an address that was theirs once can be somebody else's. So an invitation to
//! them that they never accepted keeps their address, and so does what the log says of it.
//!
//! Text that a person typed, such as a reason, is not looked through.

use hallkeep_core::{
    Acting, AppId, Event, InvitationFilter, InvitationKind, KeptByApp, MembershipId, Mention,
    NameKept, Named, OrganizationFailure, Page, Permission, Role, Through,
};
use sqlx::Row;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::name_in;
use crate::error::Result;
use crate::scope::{InOrganization, Tx};
use crate::settling::not_theirs;

/// What stands where their name stood, and their address. The function of the database writes the same.
pub(crate) const SOMEBODY: &str = "somebody who left";
pub(crate) const NO_ADDRESS: &str = "removed@invalid";

impl Tx<InOrganization> {
    /// Refuses where their name may not be taken out by this one now. True where it is out already.
    async fn name_may_go(&mut self, by: &Acting, role: Role, id: MembershipId) -> Result<bool> {
        // Only whoever is there in person: no key has this, whatever its role.
        let in_person = matches!(by.through(), Through::Session { .. } | Through::Machine);
        if !in_person || role != Role::Owner {
            return Err(OrganizationFailure::NameRemovedByOwner.into());
        }
        let is = sqlx::query(
            "SELECT address::text,
                ended_at IS NOT NULL AND last_ended_at < now() - interval '30 days' AS is_long_gone,
                ended_at IS NOT NULL AND name_removed_at >= last_ended_at AS is_done
            FROM memberships WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if is.try_get::<Option<bool>, _>("is_done")? == Some(true) {
            return Ok(true);
        }
        if is.try_get::<Option<bool>, _>("is_long_gone")? != Some(true) {
            return Err(OrganizationFailure::NotLeftLongEnough.into());
        }
        // Closing an account goes by what is known of them: it is not closed while anything is still to be done,
        // or a person has to say yes first.
        let is_open: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM app_accounts k
                    WHERE k.organization_id = $1 AND k.membership_id = $2
                        AND (k.waits IS NOT NULL OR k.unsure_since IS NOT NULL
                            OR (k.account_id IS NOT NULL OR k.known_as <> '{}')
                                AND (k.seen ->> 'should' IS DISTINCT FROM 'have_none'
                                    OR (k.seen ->> 'wanted')::bigint IS DISTINCT FROM k.wanted)))
                OR EXISTS (SELECT FROM jobs WHERE organization_id = $1 AND membership_id = $2
                    AND done_at IS NULL AND kind IN ('close_account', 'settle_account'))",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if is_open {
            return Err(OrganizationFailure::AccountStillOpen.into());
        }
        let address: String = is.try_get("address")?;
        let open = InvitationFilter {
            state: Some(InvitationKind::Open),
            address: Some(address),
        };
        let first = Page {
            after: None,
            limit: 1,
        };
        let now = OffsetDateTime::now_utc();
        if !self.invitations(&open, &first, now).await?.items.is_empty() {
            return Err(OrganizationFailure::InvitedAgain.into());
        }
        Ok(false)
    }

    /// That an account is not theirs stays, or it would be taken for theirs again and closed. Of what pointed to them in it
    /// only those names stay that are known as theirs in the app anyway.
    async fn forget_in_what_is_not_theirs(&mut self, id: MembershipId) -> Result<()> {
        let rows = sqlx::query(
            "SELECT app_id, known_as, not_theirs FROM app_accounts
            WHERE organization_id = $1 AND membership_id = $2 AND not_theirs <> '[]' ORDER BY app_id FOR NO KEY UPDATE",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        for row in &rows {
            let known_as: Vec<String> = row.try_get("known_as")?;
            let mut all = not_theirs(row)?;
            for one in &mut all {
                one.forget_names(id, &known_as);
            }
            sqlx::query(
                "UPDATE app_accounts SET not_theirs = $4
                WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3",
            )
            .bind(self.organization())
            .bind(row.try_get::<Uuid, _>("app_id")?)
            .bind(id.as_uuid())
            .bind(Json(all))
            .execute(self.connection())
            .await?;
        }
        Ok(())
    }

    /// What stays of what they were called once their name is taken out. Ids that were made at random, or are
    /// a number, say nothing of a person and are not named.
    async fn kept_of(&mut self, id: MembershipId) -> Result<NameKept> {
        // With each app, what it calls them: `NULL` where only a print of a name is kept.
        let rows = sqlx::query(
            "SELECT a.id, a.name::text AS name, a.title::text AS title, k.called, k.is_given
            FROM apps a
            JOIN memberships m ON m.organization_id = $1 AND m.id = $2
            JOIN LATERAL (
                SELECT unnest(c.known_as || ARRAY[c.other_id, c.account_id]::text[]
                        || ARRAY(SELECT one ->> 'id' FROM jsonb_array_elements(c.not_theirs) one)) AS called,
                    false AS is_given
                FROM app_accounts c
                WHERE c.organization_id = $1 AND c.app_id = a.id AND c.membership_id = $2
                UNION ALL SELECT account_id, false FROM accounts_once_known
                    WHERE organization_id = $1 AND app_id = a.id AND membership_id = $2
                UNION ALL SELECT called, true FROM saml_person_ids
                    WHERE organization_id = $1 AND app_id = a.id AND membership_id = $2
                UNION ALL SELECT called, false FROM app_person_ids
                    WHERE organization_id = $1 AND app_id = a.id AND person_id = m.person_id
                UNION ALL (SELECT NULL, false FROM saml_names
                    WHERE organization_id = $1 AND app_id = a.id AND person_id = m.person_id LIMIT 1)
            ) k ON true
            WHERE a.organization_id = $1
            ORDER BY a.title, a.id, k.called",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let mut apps: Vec<KeptByApp> = Vec::new();
        for row in &rows {
            let called: Option<String> = row.try_get("called")?;
            // Nothing is in the account that the row would name.
            let is_print = called.is_none() && !row.try_get::<bool, _>("is_given")?;
            let called = called.filter(|one| !says_nothing(one));
            if called.is_none() && !is_print {
                continue;
            }
            let app = AppId::from_uuid(row.try_get("id")?);
            if apps.last().is_none_or(|one| one.app.id != app) {
                apps.push(KeptByApp {
                    app: Mention {
                        id: app,
                        name: row.try_get("name")?,
                        title: name_in(row, "title")?,
                    },
                    names: Vec::new(),
                    has_given_id: false,
                });
            }
            if let (Some(one), Some(called)) = (apps.last_mut(), called) {
                one.has_given_id |= row.try_get::<bool, _>("is_given")?;
                if !one.names.contains(&called) {
                    one.names.push(called);
                }
            }
        }
        let elsewhere: Option<String> = sqlx::query_scalar(
            "SELECT name_there FROM known_elsewhere WHERE organization_id = $1 AND membership_id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        Ok(NameKept { apps, elsewhere })
    }
}

/// Whether an id was made at random, or is a number.
fn says_nothing(id: &str) -> bool {
    uuid::Uuid::try_parse(id).is_ok()
        || id.bytes().all(|byte| byte.is_ascii_digit())
        || (id.len() >= 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

impl Store {
    /// Who goes on knowing them by what they were called, once their name is taken out.
    pub(crate) async fn keeps_names_of(&self, by: &Acting, id: MembershipId) -> Result<NameKept> {
        self.read_one_moment(by, |mut tx| async move {
            tx.person_here(id).await?;
            let kept = tx.kept_of(id).await?;
            Ok((tx, kept))
        })
        .await
    }

    /// What would refuse the removal of somebody's name, without the removal. True where it is out already. A
    /// fresh sign-in is not asked about: this is for whoever is at the machine.
    pub async fn name_can_go(&self, by: &Acting, id: MembershipId) -> Result<bool> {
        self.read_one_moment(by, |mut tx| async move {
            tx.person_here(id).await?;
            let is_done = tx.name_may_go(by, by.role(), id).await?;
            Ok((tx, is_done))
        })
        .await
    }

    pub(crate) async fn forget(&self, by: &Acting, id: MembershipId) -> Result<()> {
        self.change(by, Permission::ManagePeople, |mut tx, judged| async move {
            tx.person_here(id).await?;
            sqlx::query("SELECT FROM memberships WHERE organization_id = $1 AND id = $2 FOR NO KEY UPDATE")
                .bind(tx.organization())
                .bind(id.as_uuid())
                .execute(tx.connection())
                .await?;
            if tx.name_may_go(by, judged.role(), id).await? {
                return Ok((tx, ()));
            }
            // It cannot be undone, so whoever is signed in shows that it is them now.
            if let Through::Session { person, session } = by.through() {
                let now = OffsetDateTime::now_utc();
                tx.signed_in_lately(person, session, now).await??;
            }
            // The log and the reports. It reads the address, so it comes before the membership loses it.
            sqlx::query("SELECT forget_in_the_log($1, $2)")
                .bind(tx.organization())
                .bind(id.as_uuid())
                .execute(tx.connection())
                .await?;
            // Those that made them a member, and those that asked them back after they left. An address that was
            // theirs can be somebody else's: no other goes.
            sqlx::query(
                "UPDATE invitations i SET address = $2, name = $3 FROM memberships m
                WHERE i.organization_id = $1 AND m.organization_id = $1 AND m.id = $4
                    AND (i.id::text IN (SELECT details ->> 'invitation' FROM audit_log
                            WHERE organization_id = $1 AND kind = 'invitation_accepted'
                                AND details -> 'member' ->> 'id' = $4::text)
                        OR i.used_at IS NULL AND i.created_at > m.last_ended_at
                            AND i.address_key = lower(m.address::text COLLATE \"C\")
                            AND NOT EXISTS (SELECT FROM memberships o WHERE o.organization_id = $1
                                AND o.id <> m.id AND lower(o.address::text COLLATE \"C\") = i.address_key))",
            )
            .bind(tx.organization())
            .bind(NO_ADDRESS)
            .bind(SOMEBODY)
            .bind(id.as_uuid())
            .execute(tx.connection())
            .await?;
            tx.forget_in_what_is_not_theirs(id).await?;
            sqlx::query(
                "UPDATE memberships SET name = $3, address = $4, given_name = NULL, family_name = NULL,
                    external_id = NULL, name_removed_at = clock_timestamp(), version = version + 1
                WHERE organization_id = $1 AND id = $2",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .bind(SOMEBODY)
            .bind(NO_ADDRESS)
            .execute(tx.connection())
            .await?;
            let member = Named {
                id,
                name: SOMEBODY.to_owned(),
            };
            let kept = tx.kept_of(id).await?;
            let stays = !kept.apps.is_empty() || kept.elsewhere.is_some();
            tx.record(by.actor(), &Event::NameRemoved { member, stays })
                .await?;
            Ok((tx, ()))
        })
        .await
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    use hallkeep_core::Departures;

    // Whoever makes the changes is an owner for this one, and the member left a month ago with no account.
    let member = walk.side.member.membership;
    let gone = format!(
        "SET session_replication_role = replica;
        UPDATE membership_roles SET role_id = '{}' WHERE membership_id = '{}';
        UPDATE memberships SET ended_at = now() - interval '31 days',
            last_ended_at = now() - interval '31 days' WHERE id = '{member}';
        DELETE FROM app_accounts WHERE membership_id = '{member}';
        DELETE FROM jobs WHERE membership_id = '{member}'",
        walk.side.roles.owner.as_uuid(),
        walk.side.admin.membership
    );
    walk.prepare(gone).await;
    let done = walk.store.remove_name(walk.by, member).await;
    walk.did("forget", done).await;
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Acting, Departures, Invitations, Management, MemberChange, MembershipId,
        OrganizationFailure, Organizations,
    };
    use hallkeep_core::{
        ApprovalFailure, CameAs, Connected, Connections, Mention, Ref, ReportLine, RequestFault,
        SamlApps, Ticking,
    };
    use serde_json::{Value, json};
    use sqlx::AssertSqlSafe;
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::{agent, inside};
    use crate::outside_people::tests::connects;
    use crate::testing::{Fixture, Member, Side, TestDatabase, TestLogin, open};

    const NAMES: [&str; 2] = ["Zyx Quill", "Zyx Vexley"];
    const ADDRESSES: [&str; 2] = ["zyx.quill@example.com", "zyx.vexley@example.com"];

    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn operator(side: &Side) -> Acting {
        Acting::operator(side.organization)
    }

    fn refused(failure: OrganizationFailure) -> Result<()> {
        Err(failure.into())
    }

    /// As if this many days had passed since they left.
    async fn gone_for(fixture: &Fixture, id: MembershipId, days: u32) {
        let sql = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() - interval '{days} days',
                last_ended_at = now() - interval '{days} days' WHERE id = '{id}';
            UPDATE audit_log SET at = at - interval '{days} days' WHERE details -> 'member' ->> 'id' = '{id}';
            UPDATE departures SET at = at - interval '{days} days' WHERE membership_id = '{id}'"
        );
        fixture.database.run(sql).await;
    }

    async fn renamed(fixture: &Fixture, id: MembershipId, to: usize) {
        let change = MemberChange {
            name: Some(NAMES[to].to_owned()),
            address: Some(ADDRESSES[to].to_owned()),
            ..MemberChange::default()
        };
        let by = operator(&fixture.a);
        let changed = fixture.store.change_person(&by, id, None, &change).await;
        changed.unwrap();
    }

    /// What apps call them.
    const KEPT: [&str; 4] = [
        "app_accounts",
        "app_person_ids",
        "known_elsewhere",
        "saml_person_ids",
    ];

    /// All rows of these tables, as text.
    async fn rows_of(fixture: &Fixture, table: &str, which: &str) -> String {
        let sql = format!(
            "SELECT coalesce(string_agg(r::text, chr(10) ORDER BY r::text), '') FROM hallkeep.{table} r
            WHERE {which}"
        );
        fixture.database.value(&sql).await
    }

    async fn what_apps_call_them(fixture: &Fixture) -> Vec<String> {
        let mut all = Vec::new();
        for table in KEPT {
            all.push(rows_of(fixture, table, "true").await);
        }
        all
    }

    /// Refusal R40. That an account is not theirs is still so when their name is taken out, and what pointed to them in it goes,
    /// but for what is known as theirs in the app all the same.
    #[tokio::test]
    async fn that_an_account_is_not_theirs_outlasts_their_name() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (who, by) = (a.member.membership, operator(a));
        store.end_membership(&by, who, now()).await.unwrap();
        gone_for(&fixture, who, 31).await;
        let said = format!(
            "UPDATE app_accounts SET account_id = NULL, known_as = '{{R.Vega}}', wanted = 1, seen_at = now(),
                seen = '{{ \"should\": \"have_none\", \"wanted\": 1 }}', not_theirs = jsonb_build_array(jsonb_build_object(
                    'id', '7', 'pointed', jsonb_build_array('member-a@example.com', 'r.vega', '{who}')))
            WHERE membership_id = '{who}'; DELETE FROM jobs"
        );
        fixture.database.run(said).await;
        store.remove_name(&by, who).await.unwrap();
        let left = format!(
            "SELECT not_theirs = jsonb_build_array(jsonb_build_object('id', '7', 'pointed',
                jsonb_build_array('r.vega', '{who}'))) OR not_theirs = jsonb_build_array(jsonb_build_object('id', '7',
                'pointed', jsonb_build_array('{who}', 'r.vega')))
            FROM app_accounts WHERE membership_id = '{who}'"
        );
        assert_eq!(fixture.database.value(&left).await, "true");

        // Where the app's own ids are addresses, one of an account that is said not to be theirs, or that was theirs once, is
        // among what stays, and one that says nothing is not.
        let ids = format!(
            "SET session_replication_role = replica; DELETE FROM accounts_once_known;
            INSERT INTO accounts_once_known (organization_id, app_id, membership_id, account_id)
                VALUES ('{0}', '{1}', '{who}', '{2}'), ('{0}', '{1}', '{who}', '8');
            UPDATE app_accounts SET not_theirs = '[{{ \"id\": \"{3}\", \"pointed\": [] }}, {{ \"id\": \"7\", \"pointed\": [] }}]'
                WHERE membership_id = '{who}'",
            a.organization, a.app, ADDRESSES[0], ADDRESSES[1]
        );
        fixture.database.run(ids).await;
        let kept = store.name_kept(&by, who).await.unwrap();
        let names = &kept.apps[0].names;
        assert!(
            ADDRESSES
                .iter()
                .all(|one| names.iter().any(|name| name == one)),
            "{names:?}"
        );
        assert!(
            !names.iter().any(|name| ["7", "8"].contains(&name.as_str())),
            "{names:?}"
        );
    }

    /// Every other row of the organization that still says what they were called, as text.
    async fn still_say(fixture: &Fixture) -> Vec<String> {
        let tables =
            "SELECT string_agg(table_name, ' ' ORDER BY table_name) FROM information_schema.columns
            WHERE table_schema = 'hallkeep' AND column_name = 'organization_id'";
        let tables = fixture.database.value(tables).await;
        let mut found = Vec::new();
        for table in tables.split(' ').filter(|table| !KEPT.contains(table)) {
            for word in NAMES.iter().chain(&ADDRESSES) {
                let sql = format!(
                    "SELECT coalesce(string_agg(r::text, chr(10)), '') FROM hallkeep.{table} r
                    WHERE organization_id = '{}' AND strpos(lower(r::text), lower('{word}')) > 0",
                    fixture.a.organization
                );
                let rows = fixture.database.value(&sql).await;
                found.extend(rows.lines().map(|row| format!("{table}: {row}")));
            }
        }
        found
    }

    /// What the walls let the program's own role do with this statement.
    async fn as_the_program(fixture: &Fixture, sql: String) -> Result<()> {
        let organization = fixture.a.organization;
        fixture
            .store
            .in_organization(organization, |mut tx| {
                let sql = sql.clone();
                async move {
                    sqlx::raw_sql(AssertSqlSafe(sql))
                        .execute(tx.connection())
                        .await?;
                    Ok((tx, ()))
                }
            })
            .await
    }

    #[tokio::test]
    async fn nothing_that_the_organization_keeps_says_what_they_were_called_but_where_they_did_for_others()
     {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (who, by) = (a.member.membership, operator(a));
        renamed(&fixture, who, 0).await;
        renamed(&fixture, who, 1).await;
        // Their own page, something that they did for another, the invitation that made them a member, and the account
        // elsewhere by which they came.
        let written = format!(
            "INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, actor_name, person_id, details)
            VALUES
                (gen_random_uuid(), '{org}', now() - interval '1 hour', 'passkey_added', 'person', '{who}',
                    '{name}', '{person}', '{{}}'),
                (gen_random_uuid(), '{org}', now() - interval '1 hour', 'group_member_added', 'person', '{who}',
                    '{name}', NULL, '{{\"member\": {{\"id\": \"{other}\", \"name\": \"Robin\"}}}}'),
                (gen_random_uuid(), '{org}', now() - interval '40 days', 'invitation_made', 'operator', NULL,
                    NULL, NULL, '{{\"invitation\": \"{id}\", \"address\": \"{address}\"}}'),
                (gen_random_uuid(), '{org}', now() - interval '40 days', 'invitation_accepted', 'person', '{who}',
                    '{name}', NULL, '{{\"invitation\": \"{id}\", \"member\": {{\"id\": \"{who}\"}}}}');
            SET session_replication_role = replica;
            UPDATE known_elsewhere SET id_there = '{address}', name_there = '{name}' WHERE membership_id = '{who}';
            UPDATE outside_people SET address = '{address}'
                WHERE person_id = '{person}' AND organization_id = '{org}'",
            org = a.organization,
            person = a.member.person.as_uuid(),
            other = a.admin.membership,
            name = NAMES[1],
            address = ADDRESSES[0],
            id = Uuid::now_v7(),
        );
        fixture.database.run(written).await;
        // A date of leaving that they set themselves, and one that they set for somebody else.
        let dated = format!(
            "INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, actor_name, details)
            SELECT gen_random_uuid(), '{org}', now() - interval '1 hour', 'leave_date_set', 'person', '{who}',
                '{name}', jsonb_build_object('member', jsonb_build_object('id', about, 'name', called),
                    'set_by', jsonb_build_object('kind', 'person', 'id', '{who}', 'name', '{name}'))
            FROM (VALUES ('{who}', '{name}'), ('{other}', 'Robin')) AS one (about, called)",
            org = a.organization,
            other = a.admin.membership,
            name = NAMES[1],
        );
        fixture.database.run(dated).await;
        // They leave by themselves, so the report names them as whoever ended it too.
        store.give_role(&by, who, Role::Admin).await.unwrap();
        let own = inside(store, a, &a.member).await;
        store.end_membership(&own, who, now()).await.unwrap();
        gone_for(&fixture, who, 31).await;
        // The account that the fixture has for them is closed by hand, say, and its connection removed.
        fixture
            .database
            .run("DELETE FROM app_accounts; DELETE FROM jobs")
            .await;
        assert!(still_say(&fixture).await.len() > 5);
        let accounts = format!(
            "SELECT string_agg(subject || ' ' || coalesce(address, 'none'), ', ') FROM outside_people
            WHERE person_id = '{}' AND organization_id = '{}'",
            a.member.person.as_uuid(),
            a.organization
        );
        let account = fixture.database.value(&accounts).await;
        assert!(account.ends_with(ADDRESSES[0]), "{account}");
        // Another organization has its own say about the same person.
        let elsewhere = format!(
            "INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_name, person_id, details)
            VALUES (gen_random_uuid(), '{org}', now() - interval '40 days', 'passkey_added', 'person', '{name}',
                '{person}', '{{\"address\": \"{address}\"}}')",
            org = fixture.b.organization,
            person = a.member.person.as_uuid(),
            name = NAMES[1],
            address = ADDRESSES[1],
        );
        fixture.database.run(elsewhere).await;
        let other = format!("organization_id = '{}'", fixture.b.organization);
        let there = rows_of(&fixture, "audit_log", &other).await;
        let called = what_apps_call_them(&fixture).await;
        assert!(called.iter().any(|rows| rows.contains(NAMES[1])));
        let kept = store.name_kept(&by, who).await.unwrap();
        assert_eq!(kept.elsewhere.as_deref(), Some(NAMES[1]));
        let [wiki] = &kept.apps[..] else {
            panic!("{kept:?}")
        };
        assert_eq!(wiki.app.title, "Wiki");
        assert!(
            wiki.names.iter().any(|name| name == "called before"),
            "{wiki:?}"
        );
        assert!(wiki.has_given_id);

        store.remove_name(&by, who).await.unwrap();
        // By its id there the account stays theirs, and is nobody new.
        assert_eq!(
            fixture.database.value(&accounts).await,
            account.replace(ADDRESSES[0], "none")
        );
        assert_eq!(what_apps_call_them(&fixture).await, called);
        assert_eq!(rows_of(&fixture, "audit_log", &other).await, there);
        let left = still_say(&fixture).await;
        // What they did for others says their name, and that alone: a member put into a group, and the date on
        // which another was to leave. The entry about their own date says it nowhere.
        let for_others =
            |row: &&String| row.contains("group_member_added") || row.contains("\"\"Robin\"\"");
        let kept: Vec<_> = left.iter().filter(|row| !for_others(row)).collect();
        assert_eq!(kept, Vec::<&String>::new(), "{left:#?}");
        assert!(
            left.iter().any(|row| row.contains("leave_date_set")),
            "{left:#?}"
        );
        let mine = "SELECT count(*) FROM audit_log WHERE kind = 'leave_date_set' AND details::text LIKE '%Zyx%'";
        assert_eq!(fixture.database.value(mine).await, "1");
        let person = store.person(&by, who).await.unwrap();
        assert_eq!(
            (person.name.as_str(), person.address.as_str()),
            (SOMEBODY, NO_ADDRESS)
        );
        assert!(person.name_removed_at.is_some());
        // The log says once that it was done. A second time changes nothing.
        store.remove_name(&by, who).await.unwrap();
        // It says that names stayed, and not what they are.
        let said =
            "SELECT string_agg(details::text, ';') FROM audit_log WHERE kind = 'name_removed'";
        let said = fixture.database.value(said).await;
        assert!(
            said.contains("\"stays\": true") && !said.contains("Zyx"),
            "{said}"
        );
    }

    /// The leaver had the address of somebody else for a while, as an owner can give it to them.
    #[tokio::test]
    async fn an_address_that_is_somebody_elses_stays_where_the_entry_is_not_about_them() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (who, by) = (a.member.membership, operator(a));
        renamed(&fixture, who, 1).await;
        let [hers, unused, theirs] = [(); 3].map(|()| Uuid::now_v7());
        let (org, other) = (a.organization, a.admin.membership);
        let changed = |member: MembershipId, from: &str| {
            json!({ "member": { "id": member, "name": "x" },
                "changes": [{ "field": "address", "from": from, "to": "kim@example.com" }] })
        };
        // It names them, as whoever set something, and is about somebody else.
        let mut named = changed(other, "mallory@example.net");
        named["set_by"] = json!({ "kind": "person", "id": who, "name": NAMES[1] });
        let entries = [
            (
                "theirs",
                "member_changed",
                changed(who, "mallory@example.net"),
            ),
            ("another", "member_changed", named),
            (
                "hers",
                "invitation_made",
                json!({ "invitation": hers, "address": "mallory@example.net" }),
            ),
            (
                "unused",
                "invitation_made",
                json!({ "invitation": unused, "address": ADDRESSES[1] }),
            ),
            (
                "made",
                "invitation_made",
                json!({ "invitation": theirs, "address": ADDRESSES[1] }),
            ),
            (
                "accepted",
                "invitation_accepted",
                json!({ "invitation": theirs, "member": { "id": who } }),
            ),
        ];
        for (reference, kind, details) in entries {
            let sql = format!(
                "INSERT INTO audit_log (id, organization_id, at, kind, actor, reference, details)
                VALUES (gen_random_uuid(), '{org}', now() - interval '40 days', '{kind}', 'operator',
                    '{reference}', '{details}')"
            );
            fixture.database.run(sql).await;
        }
        for (id, address, hash) in [
            (hers, "mallory@example.net", "ab"),
            (theirs, ADDRESSES[1], "cd"),
        ] {
            let sql = format!(
                "INSERT INTO invitations (id, organization_id, address, name, role_id, token_hash, expires_at,
                    revoked_at)
                VALUES ('{id}', '{org}', '{address}', 'Zyx Vexley', '{}', decode(repeat('{hash}', 32), 'hex'),
                    now() + interval '1 day', now())",
                a.roles.member.as_uuid()
            );
            fixture.database.run(sql).await;
        }
        store.end_membership(&by, who, now()).await.unwrap();
        gone_for(&fixture, who, 31).await;
        fixture
            .database
            .run("DELETE FROM app_accounts; DELETE FROM jobs")
            .await;
        store.remove_name(&by, who).await.unwrap();
        let has = async |reference: &str, address: &str| {
            let sql = format!(
                "SELECT count(*) FROM audit_log WHERE reference = '{reference}'
                    AND strpos(details::text, '{address}') > 0"
            );
            fixture.database.value(&sql).await == "1"
        };
        assert!(has("hers", "mallory@example.net").await);
        assert!(has("another", "mallory@example.net").await);
        // What is about them: what names them as the member, and the invitation that they accepted.
        assert!(!has("theirs", "mallory@example.net").await);
        assert!(!has("made", ADDRESSES[1]).await);
        // Not reached: an invitation to them that they never accepted.
        assert!(has("unused", ADDRESSES[1]).await);
        let rows = "SELECT string_agg(address || ' ' || name, ', ' ORDER BY address::text) FROM invitations";
        assert_eq!(
            fixture.database.value(rows).await,
            format!("mallory@example.net Zyx Vexley, {NO_ADDRESS} {SOMEBODY}")
        );
    }

    async fn left_long_ago(fixture: &Fixture) -> MembershipId {
        let who = fixture.a.member.membership;
        let by = operator(&fixture.a);
        fixture.store.end_membership(&by, who, now()).await.unwrap();
        gone_for(fixture, who, 31).await;
        fixture
            .database
            .run("DELETE FROM app_accounts; DELETE FROM jobs")
            .await;
        who
    }

    /// An entry that the walls have no say in.
    async fn wrote(fixture: &Fixture, days_ago: u32, reference: &str, kind: &str, details: &Value) {
        let sql = format!(
            "INSERT INTO audit_log (id, organization_id, at, kind, actor, reference, details)
            VALUES (gen_random_uuid(), '{}', now() - interval '{days_ago} days', '{kind}', 'operator',
                '{reference}', '{details}')",
            fixture.a.organization
        );
        fixture.database.run(sql).await;
    }

    async fn still_has(fixture: &Fixture, reference: &str, word: &str) -> bool {
        let sql = format!(
            "SELECT count(*) FROM audit_log WHERE reference = '{reference}'
                AND strpos(details::text, '{word}') > 0"
        );
        fixture.database.value(&sql).await != "0"
    }

    /// An account of another server has an address that they never had as a member. It goes from what the log says of
    /// their own accounts and from the account, and stays where it is somebody else's.
    #[tokio::test]
    async fn the_address_of_an_account_elsewhere_goes_with_the_name() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        fixture.database.run("DELETE FROM outside_people").await;
        for (member, subject) in [(&a.member, "one"), (&a.admin, "two")] {
            let done = connects(store, member, a.outside, subject).await;
            assert_eq!(done, Connected::Done);
        }
        let taken_off = store.as_person(a.member.person, |mut tx| async move {
            tx.take_accounts_off().await?;
            Ok::<_, Error>((tx, ()))
        });
        taken_off.await.unwrap();
        let says = |of: &Member| {
            format!(
                "SELECT string_agg(kind || ' ' || (details ->> 'address'), ', ' ORDER BY id) FROM audit_log
                WHERE actor_id = '{}' AND details ? 'address'",
                of.membership
            )
        };
        let has = |of: &Member| {
            format!(
                "SELECT coalesce(address, 'none') || ' ' || subject FROM outside_people WHERE person_id = '{}'
                    AND organization_id = '{}'",
                of.person.as_uuid(),
                a.organization
            )
        };
        let before = fixture.database.value(says(&a.admin)).await;
        assert!(before.contains("robin@example.com"), "{before}");
        let who = left_long_ago(&fixture).await;
        store.remove_name(&operator(a), who).await.unwrap();
        assert_eq!(
            fixture.database.value(says(&a.member)).await,
            "outside_login_connected removed@invalid, outside_login_disconnected removed@invalid"
        );
        assert_eq!(fixture.database.value(has(&a.member)).await, "none one");
        assert_eq!(fixture.database.value(says(&a.admin)).await, before);
        assert_eq!(
            fixture.database.value(has(&a.admin)).await,
            "robin@example.com two"
        );
        // The first half does nothing by itself.
        let half = format!(
            "SELECT forget_what_they_were_called('{}', '{who}')",
            a.organization
        );
        assert!(as_the_program(&fixture, half).await.is_err());
    }

    /// Asked back after they had left, by hand and by an agent, and they did not come. A report of another lists
    /// that invitation.
    #[tokio::test]
    async fn what_was_written_after_they_left_about_asking_them_back_loses_their_address() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        renamed(&fixture, a.member.membership, 1).await;
        let who = left_long_ago(&fixture).await;
        let [asked, taken] = [(); 2].map(|()| Uuid::now_v7());
        let back = json!({ "invitation": asked, "address": ADDRESSES[1] });
        wrote(&fixture, 2, "made", "invitation_made", &back).await;
        wrote(&fixture, 1, "ended", "invitation_ended", &back).await;
        let approval =
            json!({ "approval": Uuid::now_v7(), "what": "invites", "address": ADDRESSES[1] });
        wrote(&fixture, 1, "approval", "approval_asked", &approval).await;
        // Somebody else accepted an invitation to the same address since: that one is theirs.
        let other = json!({ "invitation": taken, "address": ADDRESSES[1] });
        wrote(&fixture, 3, "theirs", "invitation_made", &other).await;
        let accepted = json!({ "invitation": taken, "member": { "id": a.admin.membership } });
        wrote(&fixture, 3, "accepted", "invitation_accepted", &accepted).await;
        let row = format!(
            "INSERT INTO invitations (id, organization_id, address, name, role_id, token_hash, expires_at,
                revoked_at)
            VALUES ('{asked}', '{}', '{}', 'Zyx Vexley', '{}', decode(repeat('ab', 32), 'hex'),
                now() + interval '1 day', now())",
            a.organization,
            ADDRESSES[1],
            a.roles.member.as_uuid()
        );
        fixture.database.run(row).await;
        store
            .end_membership(&by, a.shared.membership, now())
            .await
            .unwrap();
        let listed = format!(
            "SET session_replication_role = replica;
            UPDATE departures SET report = jsonb_set(report, '{{invitations}}',
                    '[{{\"id\": \"{asked}\", \"address\": \"{}\"}}]')
                WHERE membership_id = '{}'",
            ADDRESSES[1], a.shared.membership
        );
        fixture.database.run(listed).await;

        store.remove_name(&by, who).await.unwrap();
        for reference in ["made", "ended", "approval"] {
            assert!(
                !still_has(&fixture, reference, ADDRESSES[1]).await,
                "{reference}"
            );
        }
        assert!(still_has(&fixture, "theirs", ADDRESSES[1]).await);
        assert_eq!(
            still_say(&fixture)
                .await
                .iter()
                .filter(|row| !row.contains(&taken.to_string()))
                .count(),
            0
        );
    }

    /// An agent asked to invite them, a person said yes, they came, and left later: the common way in where
    /// agents work. What was asked and answered has their address.
    #[tokio::test]
    async fn the_asking_of_an_agent_to_invite_them_loses_their_address() {
        use hallkeep_core::{Accepted, ApprovalId, Approvals, Failure, Invitations, ToAsk, Yes};

        use crate::invitations::tests::{new, person};
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        let robot = crate::manage::tests::agent(store, a, "caller", [5; 32])
            .await
            .0;
        fixture
            .database
            .run("UPDATE organizations SET agents_need_approval = true")
            .await;
        let mut invites = new(ADDRESSES[1], [9; 32]);
        invites.name = Some(NAMES[1].to_owned());
        // The agent gives them the link itself, where no mail is set up.
        invites.link.handed = true;
        let asked = match store.invite(&robot, &invites, None, now()).await {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
            other => panic!("{other:?}"),
        };
        let to_ask = ToAsk {
            id: ApprovalId::new(),
            asked: asked.clone(),
            request: b"sealed".to_vec(),
            request_hash: [1; 32],
            link_hash: None,
        };
        let approval = store.ask(&robot, &to_ask, now()).await.unwrap();
        let yes = Yes {
            approval: approval.id,
            by: inside(store, a, &a.admin).await,
            seen: asked.seen,
        };
        let store_with_yes = store.with_yes(yes);
        let invited = store_with_yes.invite(&robot, &invites, None, now());
        invited.await.unwrap();
        let mut comes = person();
        comes.name = NAMES[1].to_owned();
        let joined = store.join_as_new([9; 32], &comes, now()).await.unwrap();
        assert!(matches!(joined, Accepted::Joined), "{joined:?}");
        let who = format!(
            "SELECT id FROM memberships WHERE organization_id = '{}' AND person_id = '{}'",
            a.organization,
            comes.id.as_uuid()
        );
        let who = fixture.database.value(&who).await;
        let who = MembershipId::from_uuid(who.parse().unwrap());
        // All of it was long ago, and what waited and was answered is gone by itself.
        store.end_membership(&by, who, now()).await.unwrap();
        fixture
            .database
            .run(
                "SET session_replication_role = replica;
                UPDATE audit_log SET at = at - interval '40 days';
                DELETE FROM approvals; DELETE FROM app_accounts; DELETE FROM jobs",
            )
            .await;
        gone_for(&fixture, who, 31).await;
        store.remove_name(&by, who).await.unwrap();
        assert_eq!(still_say(&fixture).await, Vec::<String>::new());
    }

    /// An invitation that nobody accepted, from before they left, can have been for somebody else who had the
    /// address then.
    #[tokio::test]
    async fn an_invitation_from_before_they_left_that_nobody_accepted_keeps_its_address() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        renamed(&fixture, a.member.membership, 1).await;
        let who = left_long_ago(&fixture).await;
        let id = Uuid::now_v7();
        let row = format!(
            "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, created_at, expires_at,
                revoked_at)
            VALUES ('{id}', '{}', '{}', '{}', decode(repeat('ab', 32), 'hex'),
                now() - interval '60 days', now() - interval '53 days', now() - interval '55 days')",
            a.organization,
            ADDRESSES[1],
            a.roles.member.as_uuid()
        );
        fixture.database.run(row).await;
        store.remove_name(&by, who).await.unwrap();
        let kept = format!("SELECT address::text FROM invitations WHERE id = '{id}'");
        assert_eq!(fixture.database.value(kept).await, ADDRESSES[1]);
    }

    /// One that was used is of whoever used it, who can have gone on to another address since.
    #[tokio::test]
    async fn an_invitation_to_their_address_that_somebody_used_keeps_it() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        renamed(&fixture, a.member.membership, 1).await;
        let who = left_long_ago(&fixture).await;
        let id = Uuid::now_v7();
        let row = format!(
            "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at, used_at)
            VALUES ('{id}', '{}', '{}', '{}', decode(repeat('ab', 32), 'hex'), now() + interval '1 day', now())",
            a.organization,
            ADDRESSES[1],
            a.roles.member.as_uuid()
        );
        fixture.database.run(row).await;
        store.remove_name(&operator(a), who).await.unwrap();
        let kept = format!("SELECT address::text FROM invitations WHERE id = '{id}'");
        assert_eq!(fixture.database.value(kept).await, ADDRESSES[1]);
    }

    /// A report on another's leaving lists invitations by their address. Their name goes from it, and an address of
    /// an invitation that is not theirs stays.
    #[tokio::test]
    async fn the_report_on_another_keeps_an_address_that_may_not_be_theirs() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        renamed(&fixture, a.member.membership, 1).await;
        let who = left_long_ago(&fixture).await;
        let ended = store.end_membership(&by, a.shared.membership, now());
        ended.await.unwrap();
        let listed = format!(
            "SET session_replication_role = replica;
            UPDATE departures SET report = jsonb_set(report, '{{invitations}}', '[{{\"id\": \"{}\",
                    \"address\": \"{}\", \"for\": {{\"id\": \"{who}\", \"name\": \"{}\"}}}}]')
                WHERE membership_id = '{}'",
            Uuid::now_v7(),
            ADDRESSES[1],
            NAMES[1],
            a.shared.membership
        );
        fixture.database.run(listed).await;
        store.remove_name(&by, who).await.unwrap();
        let is = format!(
            "SELECT concat_ws(' to ', report #>> '{{invitations,0,for,name}}', report #>> '{{invitations,0,address}}')
            FROM departures WHERE membership_id = '{}'",
            a.shared.membership
        );
        let expected = format!("{SOMEBODY} to {}", ADDRESSES[1]);
        assert_eq!(fixture.database.value(is).await, expected);
    }

    /// An agent asked to invite that address before they left, a person said yes, and it was not they who came
    /// by it. Only what was asked about an invitation that they accepted is theirs.
    #[tokio::test]
    async fn the_asking_about_an_invitation_that_they_never_accepted_keeps_its_address() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        renamed(&fixture, a.member.membership, 1).await;
        let who = left_long_ago(&fixture).await;
        let approval = Uuid::now_v7();
        let asked = json!({ "approval": approval, "what": "invites", "address": ADDRESSES[1] });
        wrote(&fixture, 60, "asked", "approval_asked", &asked).await;
        let made = json!({ "invitation": Uuid::now_v7(), "address": ADDRESSES[1] });
        wrote(&fixture, 59, "made", "invitation_made", &made).await;
        let yes = format!(
            "SET session_replication_role = replica;
            UPDATE audit_log SET approval_id = '{approval}' WHERE reference = 'made'"
        );
        fixture.database.run(yes).await;
        store.remove_name(&operator(a), who).await.unwrap();
        for reference in ["asked", "made"] {
            assert!(
                still_has(&fixture, reference, ADDRESSES[1]).await,
                "{reference}"
            );
        }
    }

    /// Where somebody who is here has the address now, what was written about it since may be about them.
    #[tokio::test]
    async fn an_address_that_somebody_here_has_now_is_not_taken_from_what_was_written_since() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        renamed(&fixture, a.member.membership, 1).await;
        let who = left_long_ago(&fixture).await;
        let given = format!(
            "SET session_replication_role = replica; UPDATE memberships SET address = '{}' WHERE id = '{}'",
            ADDRESSES[1], a.shared.membership
        );
        fixture.database.run(given).await;
        let approval =
            json!({ "approval": Uuid::now_v7(), "what": "invites", "address": ADDRESSES[1] });
        wrote(&fixture, 1, "approval", "approval_asked", &approval).await;
        store.remove_name(&by, who).await.unwrap();
        assert!(still_has(&fixture, "approval", ADDRESSES[1]).await);
    }

    /// An app sent something wrong while they were on their way into it, an old code say. The log has their name
    /// as who did that, and they did nothing for anybody.
    #[tokio::test]
    async fn a_wrong_request_of_an_app_on_their_way_into_it_names_them_no_more() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        renamed(&fixture, a.member.membership, 1).await;
        let event = Event::AppRequestRefused {
            app: Some(Mention {
                id: a.app,
                name: "wiki".to_owned(),
                title: "Wiki".to_owned(),
            }),
            why: RequestFault::CodeUsed,
            sign_in: None,
            sent: None,
            allowed: Vec::new(),
            asked_at: None,
            told_app: None,
            saml: None,
        };
        let came = CameAs {
            person: a.member.person,
            through: a.organization,
        };
        store
            .app_request_refused(Some(a.organization), Some(came), &event, "abc", None)
            .await
            .unwrap();
        let who = left_long_ago(&fixture).await;
        store.remove_name(&operator(a), who).await.unwrap();
        assert_eq!(still_say(&fixture).await, Vec::<String>::new());
    }

    /// The page says to take the id that an app has of them away once their account there is gone, which can be
    /// after their name went.
    #[tokio::test]
    async fn an_id_that_is_taken_away_afterwards_is_not_written_down_again() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        renamed(&fixture, a.member.membership, 1).await;
        let who = a.member.membership;
        let called = format!(
            "SET session_replication_role = replica;
            UPDATE saml_person_ids SET called = '{}' WHERE membership_id = '{who}'",
            ADDRESSES[1]
        );
        fixture.database.run(called).await;
        left_long_ago(&fixture).await;
        store.remove_name(&by, who).await.unwrap();
        let app = format!("SELECT app_id FROM saml_person_ids WHERE membership_id = '{who}'");
        let app = fixture.database.value(&app).await.parse().unwrap();
        let app = Ref::Id(AppId::from_uuid(app));
        store
            .set_saml_person_id(&by, &app, who, None, &[], None)
            .await
            .unwrap();
        assert_eq!(still_say(&fixture).await, Vec::<String>::new());
    }

    /// Two owners at the same moment: it is done once, and said once.
    #[tokio::test]
    async fn two_at_once_take_a_name_out_once() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let who = left_long_ago(&fixture).await;
        let by = operator(a);
        let (one, two) = tokio::join!(store.remove_name(&by, who), store.remove_name(&by, who));
        assert_eq!((one, two), (Ok(()), Ok(())));
        let said = "SELECT count(*) FROM audit_log WHERE kind = 'name_removed'";
        assert_eq!(fixture.database.value(said).await, "1");
    }

    #[test]
    fn ids_that_were_made_at_random_say_nothing_of_a_person() {
        for id in [
            "0193e0a2-7b1c-7c3e-9f52-6a1d2b3c4d5e",
            "1204",
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        ] {
            assert!(says_nothing(id), "{id}");
        }
        for id in ["robin", "robin@example.com", "cafe", "before 0193e0a2"] {
            assert!(!says_nothing(id), "{id}");
        }
    }

    #[tokio::test]
    async fn only_an_owner_takes_out_a_name_and_only_of_somebody_long_gone() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (who, by) = (a.member.membership, operator(a));
        let here = store.remove_name(&by, who).await;
        assert_eq!(
            here,
            Err(Error::from(OrganizationFailure::NotLeftLongEnough))
        );
        store.end_membership(&by, who, now()).await.unwrap();
        gone_for(&fixture, who, 29).await;
        let soon = store.remove_name(&by, who).await;
        assert_eq!(
            soon,
            Err(Error::from(OrganizationFailure::NotLeftLongEnough))
        );
        gone_for(&fixture, who, 31).await;
        // Somebody who is back, however long ago they once left.
        let back = format!(
            "SET session_replication_role = replica; UPDATE memberships SET ended_at = NULL WHERE id = '{who}'"
        );
        fixture.database.run(back).await;
        let said = store.remove_name(&by, who).await;
        assert_eq!(said, refused(OrganizationFailure::NotLeftLongEnough));
        let asked = format!("SELECT forget_in_the_log('{}', '{who}')", a.organization);
        assert!(as_the_program(&fixture, asked).await.is_err());
        gone_for(&fixture, who, 31).await;
        let admin = inside(store, a, &a.admin).await;
        let (key, _) = agent(store, a, "ops", [1; 32]).await;
        for one in [&admin, &key] {
            let said = store.remove_name(one, who).await;
            assert_eq!(said, refused(OrganizationFailure::NameRemovedByOwner));
        }
        let other = operator(&fixture.b);
        assert!(store.remove_name(&other, who).await.is_err());

        // An account that was never closed, one that is to be closed now, and an invitation that can be
        // accepted.
        let open = store.remove_name(&by, who).await;
        assert_eq!(open, refused(OrganizationFailure::AccountStillOpen));
        fixture.database.run("DELETE FROM app_accounts").await;
        let job = format!(
            "INSERT INTO jobs (id, organization_id, kind, key, membership_id)
            VALUES (gen_random_uuid(), '{}', 'close_account', 'x', '{who}')",
            a.organization
        );
        fixture.database.run(job).await;
        let open = store.remove_name(&by, who).await;
        assert_eq!(open, refused(OrganizationFailure::AccountStillOpen));
        fixture.database.run("DELETE FROM jobs").await;
        let before = still_say(&fixture).await;
        let invited = format!(
            "INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at)
            SELECT gen_random_uuid(), organization_id, address, '{role}', decode(repeat('ab', 32), 'hex'),
                now() + interval '1 day'
            FROM memberships WHERE id = '{who}'",
            role = a.roles.member.as_uuid()
        );
        fixture.database.run(invited).await;
        let again = store.remove_name(&by, who).await;
        assert_eq!(again, refused(OrganizationFailure::InvitedAgain));
        assert_eq!(still_say(&fixture).await, before);
        fixture.database.run("DELETE FROM invitations").await;
        // It cannot be undone: whoever is signed in shows that it is them now.
        store
            .give_role(&by, a.admin.membership, Role::Owner)
            .await
            .unwrap();
        let owner = inside(store, a, &a.admin).await;
        let ago = "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '20 minutes'";
        fixture.database.run(ago).await;
        let said = store.remove_name(&owner, who).await;
        assert_eq!(said, Err(Error::from(ApprovalFailure::SignInAgain)));
        let ago =
            "SET session_replication_role = replica; UPDATE session_proofs SET proven_at = now()";
        fixture.database.run(ago).await;
        store.remove_name(&owner, who).await.unwrap();
    }

    /// A print of an address can be guessed, so which addresses apps were told of them through this organization goes
    /// with the name. What was told through another stays, and so does everybody else's.
    #[tokio::test]
    async fn what_apps_were_told_of_them_here_is_forgotten() {
        forgets_what_was_told(Fixture::create().await).await;
        // Also where the login owns the tables and no policy is passed over.
        let login = TestLogin::create("").await;
        let database = TestDatabase::create_for(&login).await;
        let store = open(&database.url_as(&login)).await;
        forgets_what_was_told(Fixture::fill(database, store).await).await;
    }

    async fn forgets_what_was_told(fixture: Fixture) {
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let who = a.shared.membership;
        let told = async |of: String| {
            let sql = format!("SELECT count(*) FROM told_addresses WHERE {of}");
            fixture.database.value(sql).await
        };
        let theirs = format!("membership_id = '{who}'");
        let others = format!("membership_id <> '{who}'");
        let elsewhere = format!("membership_id = '{}'", b.shared.membership);
        assert_ne!(told(theirs.clone()).await, "0");
        assert_ne!(told(elsewhere.clone()).await, "0");
        let kept = told(others.clone()).await;
        let before_beside = told(format!("{others} AND NOT {elsewhere}")).await;
        let was = format!(
            "CREATE TABLE was AS SELECT app_id, address FROM told_addresses WHERE {theirs}"
        );
        fixture.database.run(&was).await;

        let by = operator(a);
        store.end_membership(&by, who, now()).await.unwrap();
        let ended = "DELETE FROM app_accounts; DELETE FROM jobs";
        fixture.database.run(ended).await;
        // By saying why, the program removes nothing of somebody who has not been gone that long.
        let all =
            "SELECT set_config('hallkeep.system', 'forgetting', true); DELETE FROM told_addresses";
        as_the_program(&fixture, all.to_owned()).await.unwrap();
        assert_ne!(told(theirs.clone()).await, "0");
        assert_eq!(told(others.clone()).await, kept);

        gone_for(&fixture, who, 31).await;
        store.remove_name(&by, who).await.unwrap();
        assert_eq!(told(theirs).await, "0");
        // Where they still belong it is kept, or an account that they use there would be closed as somebody else's.
        let lost = "SELECT count(*) FROM was WHERE (app_id, address) NOT IN
            (SELECT app_id, address FROM told_addresses WHERE "
            .to_owned();
        let lost = lost + &elsewhere + ")";
        assert_eq!(fixture.database.value(lost).await, "0");
        // With nobody else, and in no third organization.
        let beside = format!("{others} AND NOT {elsewhere}");
        assert_eq!(told(beside.clone()).await, before_beside);

        // Their name taken out there too, nothing is left of it anywhere.
        let there = operator(b);
        store
            .end_membership(&there, b.shared.membership, now())
            .await
            .unwrap();
        fixture.database.run(ended).await;
        gone_for(&fixture, b.shared.membership, 31).await;
        store
            .remove_name(&there, b.shared.membership)
            .await
            .unwrap();
        assert_eq!(told(elsewhere).await, "0");
        assert_eq!(told(beside).await, before_beside);
    }

    /// The log and the reports are changed by nothing else.
    #[tokio::test]
    async fn the_log_is_not_changed_by_anything_else() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let who = a.member.membership;
        store
            .end_membership(&operator(a), a.shared.membership, now())
            .await
            .unwrap();
        for table in [
            "audit_log SET actor_name = 'x'",
            "departures SET report = '{}'",
        ] {
            let sql =
                format!("SELECT set_config('hallkeep.system', 'forgetting', true); UPDATE {table}");
            assert!(as_the_program(&fixture, sql).await.is_err(), "{table}");
            // Nor by whoever owns the table, but for the names.
            let owner = format!("UPDATE {table}");
            let mut db = fixture.database.superuser().await;
            let done = sqlx::raw_sql(AssertSqlSafe(owner)).execute(&mut db).await;
            assert!(done.is_err(), "{table}");
        }
        // Where it may, it changes the name and what was said, and no other field.
        let forgetting = "SELECT set_config('hallkeep.system', 'forgetting', false)";
        for field in [
            "audit_log SET kind = 'x'",
            "audit_log SET details = '{}', at = now()",
            "audit_log SET actor_id = NULL",
            "departures SET at = now()",
        ] {
            let mut db = fixture.database.superuser().await;
            sqlx::raw_sql(forgetting).execute(&mut db).await.unwrap();
            let sql = format!("UPDATE {field}");
            let done = sqlx::raw_sql(AssertSqlSafe(sql)).execute(&mut db).await;
            assert!(done.is_err(), "{field}");
        }
        // The function asks by itself: for somebody who is here, who has not been gone 30 days, and of another
        // organization, also about somebody who left it long ago.
        let other = fixture.b.member.membership;
        store
            .end_membership(&operator(&fixture.b), other, now())
            .await
            .unwrap();
        gone_for(&fixture, other, 31).await;
        gone_for(&fixture, a.shared.membership, 29).await;
        for (organization, member) in [
            (a.organization, who),
            (a.organization, a.shared.membership),
            (fixture.b.organization, other),
        ] {
            let sql = format!("SELECT forget_in_the_log('{organization}', '{member}')");
            assert!(
                as_the_program(&fixture, sql).await.is_err(),
                "{organization}"
            );
        }
    }

    /// A line that was ticked stays in the log by its id alone. An address that the report says beside it
    /// would outlast the taking out of the name.
    #[tokio::test]
    async fn a_ticked_line_leaves_no_address_in_the_log() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = operator(a);
        renamed(&fixture, a.member.membership, 1).await;
        let who = left_long_ago(&fixture).await;
        let asked = Uuid::now_v7();
        let back = json!({ "invitation": asked, "address": ADDRESSES[1] });
        wrote(&fixture, 2, "made", "invitation_made", &back).await;
        let invitation = format!(
            "INSERT INTO invitations (id, organization_id, address, name, role_id, token_hash, expires_at, revoked_at)
            VALUES ('{asked}', '{}', '{}', 'Zyx Vexley', '{}', decode(repeat('ab', 32), 'hex'),
                now() + interval '1 day', now())",
            a.organization,
            ADDRESSES[1],
            a.roles.member.as_uuid()
        );
        fixture.database.run(invitation).await;
        // Another who left had written it, so their report lists it.
        let other = a.shared.membership;
        store.end_membership(&by, other, now()).await.unwrap();
        let listed = format!(
            "SET session_replication_role = replica;
            UPDATE departures SET report = jsonb_set(report, '{{invitations}}',
                '[{{\"id\": \"{asked}\", \"address\": \"{}\"}}]')
            WHERE membership_id = '{other}'",
            ADDRESSES[1]
        );
        fixture.database.run(listed).await;
        let line = ReportLine::read(&format!("invitation:{asked}")).unwrap();
        let ticked = store.tick(&by, other, &line, true).await;
        assert!(matches!(ticked, Ok(Ticking::Is(Some(_)))), "{ticked:?}");
        store.remove_name(&by, who).await.unwrap();
        assert_eq!(still_say(&fixture).await, Vec::<String>::new());
    }
}
