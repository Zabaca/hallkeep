//! An update runs while another copy still signs people in. Each table that it writes anew is empty for whoever began to
//! read before that and waited meanwhile: an app that asks for new tokens in that moment is told that the sign-in has
//! ended, and somebody who opens one that they have no access (`scripts/rehearse-upgrade`). So no migration does it.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::Row;

use crate::testing::TestDatabase;

/// Those that did before anybody looked. What is merged is never changed, so they stay, and docs/updating.md says what
/// whoever updates from before the last of them will see.
const BEFORE: &[(i64, &str)] = &[
    (4, "pending_requests"),
    (7, "invitations"),
    (7, "passkey_steps"),
    (7, "pending_requests"),
    (7, "recovery_links"),
    (9, "app_organizations"),
    (9, "apps"),
    (9, "jobs"),
    (10, "app_offers"),
    (10, "app_organizations"),
    (15, "approvals"),
    (19, "email_codes"),
    (19, "invitations"),
    (19, "memberships"),
    (19, "person_emails"),
    (19, "recovery_links"),
    (25, "invitations"),
    (25, "memberships"),
    (36, "memberships"),
    (55, "outside_logins"),
    (62, "outside_begun"),
    (69, "apps"),
    (78, "outside_begun"),
    (78, "outside_logins"),
    (79, "outside_logins"),
];

#[tokio::test]
async fn no_migration_writes_a_table_anew_that_was_there() {
    let database = TestDatabase::create().await;
    database
        .run("CREATE SCHEMA hallkeep; GRANT ALL ON SCHEMA hallkeep TO PUBLIC")
        .await;
    let mut db = database.superuser().await;
    let mut files = BTreeMap::<String, i64>::new();
    let mut anew = BTreeSet::new();
    for migration in sqlx::migrate!().iter() {
        sqlx::raw_sql(migration.sql.clone())
            .execute(&mut db)
            .await
            .unwrap();
        let now = sqlx::query(
            "SELECT relname::text, pg_relation_filenode(oid)::bigint FROM pg_class
            WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'",
        )
        .fetch_all(&mut db)
        .await
        .unwrap();
        let now: BTreeMap<String, i64> = now.iter().map(|row| (row.get(0), row.get(1))).collect();
        for (table, file) in &now {
            if files.get(table).is_some_and(|before| before != file) {
                anew.insert((migration.version, table.clone()));
            }
        }
        files = now;
    }
    database.keep(db).await;
    let before = BEFORE
        .iter()
        .map(|(version, table)| (*version, (*table).to_owned()));
    assert_eq!(
        anew,
        before.collect(),
        "a new column of a type with rules of its own (`title`, `sha256`), one that is worked out (`STORED`), one whose \
        default is another for each row, and another type have all rows written anew. Take a plain type and a CHECK \
        beside it, or a table of its own"
    );
}
