//! An owner takes out the name and the address of somebody who left long ago, for good (ticket 34). The log
//! and the reports on those who left are changed by one function of the database (migration 0073). The rest
//! is here: the membership and its invitations.
//!
//! What apps call them stays (`saml_person_ids`, `app_person_ids`, `known_elsewhere`, `app_accounts`, and the
//! prints of `saml_names`), else somebody new with the same name would come into their account there. So no
//! name being left is promised nowhere.
//!
//! Text that a person typed, such as a reason, is not looked through.

use hallkeep_core::{
    Acting, AppId, Event, InvitationFilter, InvitationKind, KeptByApp, MembershipId, Mention,
    NameKept, Named, OrganizationFailure, Page, Permission, Role, Through,
};
use sqlx::Row;
use time::OffsetDateTime;

use crate::Store;
use crate::called::name_in;
use crate::error::Result;
use crate::scope::{InOrganization, Tx};

/// What stands where their name stood, and their address. The function of the database writes the same.
pub(crate) const SOMEBODY: &str = "somebody who left";
pub(crate) const NO_ADDRESS: &str = "removed@invalid";

impl Tx<InOrganization> {
    /// What stays of what they were called once their name is taken out. Ids that were made at random, or are
    /// a number, say nothing of a person and are not named.
    async fn kept_of(&mut self, id: MembershipId) -> Result<NameKept> {
        // With each app, what it calls them: `NULL` where only a print of a name is kept.
        let rows = sqlx::query(
            "SELECT a.id, a.name::text AS name, a.title::text AS title, k.called, k.is_given
            FROM apps a
            JOIN memberships m ON m.organization_id = $1 AND m.id = $2
            JOIN LATERAL (
                SELECT unnest(c.known_as || ARRAY[c.other_id, c.account_id]::text[]) AS called,
                    false AS is_given
                FROM app_accounts c
                WHERE c.organization_id = $1 AND c.app_id = a.id AND c.membership_id = $2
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

    pub(crate) async fn forget(&self, by: &Acting, id: MembershipId) -> Result<()> {
        self.change(by, Permission::ManagePeople, |mut tx, judged| async move {
            tx.person_here(id).await?;
            // Only whoever is there in person: no key has this, whatever its role.
            let in_person = matches!(by.through(), Through::Session { .. } | Through::Machine);
            if !in_person || judged.role() != Role::Owner {
                return Err(OrganizationFailure::NameRemovedByOwner.into());
            }
            let is = sqlx::query(
                "SELECT address::text,
                    ended_at IS NOT NULL AND last_ended_at < now() - interval '30 days' AS is_long_gone,
                    ended_at IS NOT NULL AND name_removed_at >= last_ended_at AS is_done
                FROM memberships WHERE organization_id = $1 AND id = $2 FOR NO KEY UPDATE",
            )
            .bind(tx.organization())
            .bind(id.as_uuid())
            .fetch_one(tx.connection())
            .await?;
            if is.try_get::<Option<bool>, _>("is_done")? == Some(true) {
                return Ok((tx, ()));
            }
            if is.try_get::<Option<bool>, _>("is_long_gone")? != Some(true) {
                return Err(OrganizationFailure::NotLeftLongEnough.into());
            }
            // Closing an account goes by what is known of them: it is not closed while anything is still to be
            // done, or a person has to say yes first.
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
            .bind(tx.organization())
            .bind(id.as_uuid())
            .fetch_one(tx.connection())
            .await?;
            if is_open {
                return Err(OrganizationFailure::AccountStillOpen.into());
            }
            let address: String = is.try_get("address")?;
            let open = InvitationFilter {
                state: Some(InvitationKind::Open),
                address: Some(address.clone()),
            };
            let first = Page {
                after: None,
                limit: 1,
            };
            let now = OffsetDateTime::now_utc();
            if !tx.invitations(&open, &first, now).await?.items.is_empty() {
                return Err(OrganizationFailure::InvitedAgain.into());
            }
            // The log and the reports. It reads the address, so it comes before the membership loses it.
            sqlx::query("SELECT forget_in_the_log($1, $2)")
                .bind(tx.organization())
                .bind(id.as_uuid())
                .execute(tx.connection())
                .await?;
            // The address can be somebody else's by now: what they accepted since is theirs.
            sqlx::query(
                "UPDATE invitations i SET address = $4, name = $3 FROM memberships m
                WHERE i.organization_id = $1 AND i.address_key = lower($2 COLLATE \"C\")
                    AND m.organization_id = $1 AND m.id = $5
                    AND (i.used_at IS NULL OR i.created_at <= m.last_ended_at)",
            )
            .bind(tx.organization())
            .bind(&address)
            .bind(SOMEBODY)
            .bind(NO_ADDRESS)
            .bind(id.as_uuid())
            .execute(tx.connection())
            .await?;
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
    use sqlx::AssertSqlSafe;
    use time::OffsetDateTime;

    use super::*;
    use crate::error::Error;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Side};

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
        // Their own page, something that they did for another, and an invitation to them before they were here.
        let written = format!(
            "INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, actor_name, person_id, details)
            VALUES
                (gen_random_uuid(), '{org}', now() - interval '1 hour', 'passkey_added', 'person', '{who}',
                    '{name}', '{person}', '{{}}'),
                (gen_random_uuid(), '{org}', now() - interval '1 hour', 'group_member_added', 'person', '{who}',
                    '{name}', NULL, '{{\"member\": {{\"id\": \"{other}\", \"name\": \"Robin\"}}}}'),
                (gen_random_uuid(), '{org}', now() - interval '40 days', 'invitation_made', 'operator', NULL,
                    NULL, NULL, '{{\"address\": \"{address}\", \"role\": \"member\"}}');
            SET session_replication_role = replica;
            UPDATE known_elsewhere SET id_there = '{address}', name_there = '{name}' WHERE membership_id = '{who}'",
            org = a.organization,
            person = a.member.person.as_uuid(),
            other = a.admin.membership,
            name = NAMES[1],
            address = ADDRESSES[0],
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
        // Somebody else has the address since, and accepted an invitation to it. One that was never
        // accepted was theirs.
        fixture.database.run("DELETE FROM invitations").await;
        let since = format!(
            "INSERT INTO invitations (id, organization_id, address, name, role_id, token_hash, expires_at,
                used_at, revoked_at)
            SELECT gen_random_uuid(), m.organization_id, m.address, one.name, '{role}',
                decode(repeat(one.hash, 32), 'hex'), now() + interval '1 day', one.used_at, one.revoked_at
            FROM memberships m, (VALUES ('Somebody New', 'cd', now(), NULL::timestamptz),
                ('Zyx Quill', 'ef', NULL, now())) AS one (name, hash, used_at, revoked_at)
            WHERE m.id = '{who}'",
            role = a.roles.member.as_uuid()
        );
        fixture.database.run(since).await;
        store.remove_name(&by, who).await.unwrap();
        let names = "SELECT string_agg(name::text, ', ' ORDER BY name::text) FROM invitations";
        let names = fixture.database.value(names).await;
        assert_eq!(names, format!("Somebody New, {SOMEBODY}"));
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
        for (organization, member) in [(a.organization, who), (fixture.b.organization, who)] {
            let sql = format!("SELECT forget_in_the_log('{organization}', '{member}')");
            assert!(
                as_the_program(&fixture, sql).await.is_err(),
                "{organization}"
            );
        }
    }
}
