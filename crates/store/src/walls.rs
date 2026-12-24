//! Tests that the walls hold, for every table the database has. They read the list of tables from the
//! database, so a new one is tested, or fails here, without anybody thinking of it.

use hallkeep_core::{OrganizationId, PersonId};
use sqlx::{AssertSqlSafe, Executor, PgConnection, Row};
use uuid::Uuid;

use crate::Store;
use crate::scope::{Settings, System};
use crate::testing::{Fixture, TestDatabase, TestLogin};

/// What each scope may do to each table: read (s), insert (i), update (u), delete (d). A trigger may
/// still refuse it. The scopes are organization A, a member of it, someone whose membership in it has
/// ended, that member joining A (which adds only what neither may do alone), and the system scopes
/// that may do anything at all.
///
/// Every system scope also writes to the audit log, for what concerns no organization.
const WHO_MAY: &str = "
table             | a    | in a | was  | join | system
access            | siud | s    |      |      |
app_organizations | siud | s    |      |      | find_app s
app_sessions      | su   | siu  | su   |      | find_token s
apps              | siud | s    |      |      | find_app s
audit_log         | si   | i    | i    |      | operator si, upkeep si
auth_codes        | su   | siu  | su   |      | find_token s
group_members     | siud | s    |      |      |
groups            | siud | s    |      |      |
invitations       | siud |      |      |      | find_invitation s
issuers           | s    | s    | s    |      | setup si, others s
jobs              | siud |      |      |      | jobs su
key_ring_checks   |      |      |      |      | signing siud
keys              | siud |      |      |      | find_key s
membership_roles  | siud | s    |      |      | operator s
memberships       | su   | s    | s    | i    | operator s
oidc_connections  | siud |      |      |      | find_app s
organizations     | su   | s    |      |      | setup si, operator si, upkeep s
passkeys          |      | siud | siud |      | find_person s
passwords         |      | siud | siud |      |
people            |      | siu  | siu  |      | operator su
person_emails     |      | siud | siud |      | operator s, find_person s
refresh_tokens    | su   | siu  | su   |      | find_token s
roles             | siud | s    |      |      | operator s
second_steps      |      | siud | siud |      |
session_proofs    |      | si   | si   |      |
sessions          |      | siu  | siu  |      | find_session s
signing_keys      |      |      |      |      | signing siud
subjects          | s    | si   | s    |      |
";

#[derive(Debug)]
struct Table {
    name: String,
    /// The columns that say whose a row is, and whose rows to attack.
    organization: Option<&'static str>,
    person: Option<&'static str>,
    /// All that can be written.
    columns: Vec<String>,
    walled: bool,
}

fn organization(id: OrganizationId) -> Settings {
    Settings {
        organization: Some(id.as_uuid()),
        ..Settings::default()
    }
}

fn person(id: PersonId) -> Settings {
    Settings {
        person: Some(id.as_uuid()),
        ..Settings::default()
    }
}

fn joining(organization: OrganizationId, person: PersonId) -> Settings {
    Settings {
        organization: Some(organization.as_uuid()),
        person: Some(person.as_uuid()),
        system: None,
    }
}

fn system(purpose: System) -> Settings {
    Settings {
        system: Some(purpose),
        ..Settings::default()
    }
}

/// Everything that can hold rows, but for the list of migrations.
async fn tables(superuser: &mut PgConnection) -> Vec<Table> {
    let rows = sqlx::query(
        "SELECT c.relname::text AS name, c.relrowsecurity AND c.relforcerowsecurity AS walled,
            array_agg(a.attname::text ORDER BY a.attnum) FILTER (WHERE a.attgenerated = '')
                AS columns
        FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid
        WHERE c.relnamespace = 'hallkeep'::regnamespace AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
            AND a.attnum > 0 AND NOT a.attisdropped AND c.relname <> '_sqlx_migrations'
        GROUP BY c.oid ORDER BY c.relname",
    )
    .fetch_all(superuser)
    .await
    .unwrap();
    let table = |row: sqlx::postgres::PgRow| {
        let name: String = row.get("name");
        let columns: Vec<String> = row.get("columns");
        let has = |column: &'static str| columns.iter().any(|c| c == column).then_some(column);
        Table {
            organization: has("organization_id").or((name == "organizations").then_some("id")),
            person: has("person_id").or((name == "people").then_some("id")),
            walled: row.get("walled"),
            name,
            columns,
        }
    };
    rows.into_iter().map(table).collect()
}

/// Runs a statement on the program's connection for a scope and undoes it. The answer is the number
/// of rows, or the SQLSTATE of the refusal.
async fn attempt(store: &Store, scope: Settings, sql: String) -> Result<u64, String> {
    let mut tx = store.begin(scope).await.unwrap();
    match tx.connection().execute(AssertSqlSafe(sql)).await {
        Ok(done) => Ok(done.rows_affected()),
        Err(error) => Err(error
            .as_database_error()
            .and_then(|e| e.code())
            .unwrap()
            .into_owned()),
    }
}

async fn text(superuser: &mut PgConnection, sql: String) -> Vec<String> {
    sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_all(superuser)
        .await
        .unwrap()
}

/// A statement that writes a copy of a row, given as JSON.
fn insert(table: &Table, row: &str) -> String {
    let (name, columns) = (&table.name, table.columns.join(", "));
    let row = row.replace('\'', "''");
    format!(
        "INSERT INTO {name} ({columns})
        SELECT {columns} FROM jsonb_populate_record(NULL::{name}, '{row}')"
    )
}

/// What Postgres answers when row security, or a right that is missing, stops a statement.
const WALL: &str = "42501";
/// What our own triggers answer.
const TRIGGER: &str = "23001";
/// What a foreign key answers. It stops a person's row from moving to an organization that they are
/// not in, because the key holds the organization, the membership and the person together.
const FOREIGN_KEY: &str = "23503";

/// Every way through the walls that this finds, attacking A's rows from B and one person's rows from
/// another and from both organizations.
async fn breaches(fixture: &Fixture) -> Vec<String> {
    let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
    let mut superuser = fixture.database.superuser().await;
    let mut found = Vec::new();
    for table in tables(&mut superuser).await {
        let name = &table.name;
        if !table.walled {
            found.push(format!("{name}: row security is not enabled and forced"));
        }
        let all = format!("SELECT to_jsonb(t)::text FROM {name} t ORDER BY 1");
        let before = text(&mut superuser, all.clone()).await;
        if before.is_empty() {
            found.push(format!("{name}: the fixture has no row in it"));
        }
        let nothing = Settings::default();
        if attempt(store, nothing, format!("SELECT FROM {name}")).await != Ok(0) {
            found.push(format!("{name}: can be read without a scope"));
        }

        let mut attacks: Vec<(&str, Uuid, Uuid, &str, Settings)> = Vec::new();
        if let Some(column) = table.organization {
            let (theirs, own) = (a.organization.as_uuid(), b.organization.as_uuid());
            let someone = b.member.person;
            attacks.extend([
                (column, theirs, own, "B", organization(b.organization)),
                (column, theirs, own, "a person in B", person(someone)),
                (
                    column,
                    theirs,
                    own,
                    "a person joining B",
                    joining(b.organization, someone),
                ),
            ]);
        }
        if let Some(column) = table.person {
            let (theirs, own) = (a.admin.person.as_uuid(), a.member.person.as_uuid());
            attacks.push((
                column,
                theirs,
                own,
                "another member",
                person(a.member.person),
            ));
            if table.organization.is_none() {
                attacks.push((
                    column,
                    theirs,
                    own,
                    "their own organization",
                    organization(a.organization),
                ));
            }
        }
        for (column, theirs, own, who, scope) in attacks {
            let their_rows = format!("{column} = '{theirs}'");
            let rows = text(
                &mut superuser,
                format!("SELECT to_jsonb(t)::text FROM {name} t WHERE {their_rows}"),
            )
            .await;
            if rows.is_empty() {
                found.push(format!("{name}: the fixture has no row to attack"));
            }
            for (what, sql) in [
                ("read", format!("SELECT FROM {name} WHERE {their_rows}")),
                (
                    "change",
                    format!("UPDATE {name} SET {column} = {column} WHERE {their_rows}"),
                ),
                ("delete", format!("DELETE FROM {name} WHERE {their_rows}")),
                (
                    "give away its rows to",
                    format!("UPDATE {name} SET {column} = '{theirs}' WHERE {column} = '{own}'"),
                ),
            ] {
                let answer = attempt(store, scope, sql).await;
                let refused = match &answer {
                    Ok(rows) => *rows == 0,
                    Err(state) => {
                        let otherwise = [TRIGGER, FOREIGN_KEY].contains(&state.as_str());
                        state == WALL || (what.starts_with("give") && otherwise)
                    }
                };
                if !refused {
                    found.push(format!("{name}: {who} can {what} them ({answer:?})"));
                }
            }
            for row in rows {
                let answer = attempt(store, scope, insert(&table, &row)).await;
                if answer != Err(WALL.to_owned()) {
                    found.push(format!("{name}: {who} can insert for them ({answer:?})"));
                }
            }
        }
        if text(&mut superuser, all).await != before {
            found.push(format!("{name}: its rows are not what they were"));
        }
    }
    found
}

/// What a scope may do to a table: some letters of "siud".
async fn may(store: &Store, scope: Settings, table: &Table, rows: &[String]) -> String {
    let (name, column) = (&table.name, &table.columns[0]);
    // A key or a trigger that answers is behind the wall, so the wall let the statement through.
    let through = |answer: Result<u64, String>| match answer {
        Ok(rows) => rows > 0,
        Err(state) => state != WALL,
    };
    let mut may = String::new();
    if through(attempt(store, scope, format!("SELECT FROM {name}")).await) {
        may.push('s');
    }
    for row in rows {
        if through(attempt(store, scope, insert(table, row)).await) {
            may.push('i');
            break;
        }
    }
    let update = format!("UPDATE {name} SET {column} = {column}");
    if through(attempt(store, scope, update).await) {
        may.push('u');
    }
    if through(attempt(store, scope, format!("DELETE FROM {name}")).await) {
        may.push('d');
    }
    may
}

async fn who_may(fixture: &Fixture) -> String {
    let (a, store) = (&fixture.a, &fixture.store);
    let mut superuser = fixture.database.superuser().await;
    let mut lines = String::from("\ntable             | a    | in a | was  | join | system\n");
    for table in tables(&mut superuser).await {
        let name = &table.name;
        let rows = text(
            &mut superuser,
            format!("SELECT to_jsonb(t)::text FROM {name} t"),
        )
        .await;
        let own = may(store, organization(a.organization), &table, &rows).await;
        let member = may(store, person(a.member.person), &table, &rows).await;
        let ended = may(store, person(a.ended.person), &table, &rows).await;
        let both = joining(a.organization, a.member.person);
        let both: String = may(store, both, &table, &rows)
            .await
            .chars()
            .filter(|c| !own.contains(*c) && !member.contains(*c))
            .collect();
        let mut systems = Vec::new();
        for purpose in System::ALL {
            let may = may(store, system(*purpose), &table, &rows).await;
            let every_one_writes = name == "audit_log" && may == "i";
            if !may.is_empty() && !every_one_writes {
                systems.push(format!("{} {may}", purpose.name()));
            }
        }
        let mut systems = systems.join(", ");
        if name == "issuers" {
            // All but one of them, so the list says no more than this.
            let others = System::ALL.len() - 1;
            assert_eq!(systems.matches(" s,").count() + 1, others);
            systems = systems.split(',').next().unwrap().to_owned() + ", others s";
        }
        let line = format!(
            "{name:<17} | {own:<4} | {member:<4} | {ended:<4} | {both:<4} | {}",
            systems
        );
        lines.push_str(line.trim_end());
        lines.push('\n');
    }
    lines
}

#[tokio::test]
async fn no_scope_reaches_the_rows_of_another() {
    let fixture = Fixture::create().await;
    assert_eq!(breaches(&fixture).await, Vec::<String>::new());
}

/// Where the login owns the tables and there is no role to switch to.
#[tokio::test]
async fn the_walls_hold_for_a_login_that_owns_the_tables() {
    let login = TestLogin::create("").await;
    let database = TestDatabase::create_for(&login).await;
    let store = Store::open(&database.url_as(&login)).await.unwrap();
    let fixture = Fixture::fill(database, store).await;
    let mut tx = fixture.store.begin(Settings::default()).await.unwrap();
    let role: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(tx.connection())
        .await
        .unwrap();
    assert_eq!(role, login.name);
    drop(tx);
    assert_eq!(breaches(&fixture).await, Vec::<String>::new());
}

#[tokio::test]
async fn each_scope_may_do_what_is_listed_and_no_more() {
    let fixture = Fixture::create().await;
    assert_eq!(who_may(&fixture).await, WHO_MAY);
}

/// The tests above have to be able to fail.
#[tokio::test]
async fn a_table_without_walls_is_noticed() {
    let fixture = Fixture::create().await;
    let (a, b) = (
        fixture.a.organization.as_uuid(),
        fixture.b.organization.as_uuid(),
    );
    let mut superuser = fixture.database.superuser().await;
    let walled = "ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY";
    let sql = format!(
        "CREATE TABLE no_policy AS SELECT id AS organization_id FROM organizations;
        CREATE TABLE open_policy AS SELECT id AS organization_id FROM organizations;
        ALTER TABLE open_policy {walled};
        CREATE POLICY everyone ON open_policy USING (true);
        CREATE TABLE only_reads_are_walled AS SELECT id AS organization_id FROM organizations;
        ALTER TABLE only_reads_are_walled {walled};
        CREATE POLICY organization ON only_reads_are_walled
            USING (organization_id = scope_organization()) WITH CHECK (true);
        CREATE TABLE empty (organization_id uuid);
        ALTER TABLE empty {walled};
        CREATE VIEW everything AS SELECT * FROM organizations;
        GRANT ALL ON ALL TABLES IN SCHEMA hallkeep TO hallkeep_app;
        REVOKE UPDATE, DELETE ON audit_log FROM hallkeep_app;
        SELECT '{a}', '{b}'"
    );
    superuser.execute(AssertSqlSafe(sql)).await.unwrap();

    let found = breaches(&fixture).await;
    let about = |table: &str, what: &str| {
        found
            .iter()
            .any(|breach| breach.starts_with(&format!("{table}: ")) && breach.contains(what))
    };
    for table in ["no_policy", "open_policy"] {
        for what in [
            "without a scope",
            "can read",
            "can change",
            "can delete",
            "can insert",
        ] {
            assert!(about(table, what), "{table}, {what}: {found:#?}");
        }
    }
    assert!(about("no_policy", "not enabled and forced"));
    assert!(about("only_reads_are_walled", "can insert"));
    assert!(!about("only_reads_are_walled", "can read"));
    assert!(about("empty", "no row"));
    assert!(about("everything", "not enabled and forced"));
    assert!(found.iter().all(|breach| {
        [
            "no_policy",
            "open_policy",
            "only_reads",
            "empty",
            "everything",
        ]
        .iter()
        .any(|table| breach.starts_with(table))
    }));
}

/// Keys are checked behind the walls, so what they compare must not cross organizations.
#[tokio::test]
async fn keys_do_not_reach_across_organizations() {
    let database = TestDatabase::create().await;
    Store::open(&database.url()).await.unwrap();
    let mut superuser = database.superuser().await;

    // Unique in the installation, although an organization owns the row: ids and hashes that
    // Hallkeep makes, which nobody runs into. For `app_organizations_pkey` that takes naming another
    // organization's app and one it is open to, both by their ids.
    let unique = text(
        &mut superuser,
        "SELECT i.indexrelid::regclass::text FROM pg_index i
        JOIN pg_attribute o ON o.attrelid = i.indrelid AND o.attname = 'organization_id'
        WHERE i.indisunique AND NOT o.attnum = ANY (i.indkey)
            AND pg_get_indexdef(i.indexrelid) NOT LIKE '% (id)'
        ORDER BY 1"
            .to_owned(),
    )
    .await;
    let expected = [
        "app_organizations_pkey",
        "app_sessions_sid_key",
        "auth_codes_pkey",
        "invitations_token_hash_key",
        "keys_hash_key",
        "oidc_connections_client_id_key",
        "refresh_tokens_pkey",
        "roles_app_id_id_key",
    ];
    assert_eq!(unique, expected);

    // A foreign key between two tables that organizations own holds the organization. The exception
    // is a role in an app: the app is the owner's, and `access` is where the member belongs. That
    // the app is open to them is another key of the same table.
    let foreign = text(
        &mut superuser,
        "SELECT c.conname::text FROM pg_constraint c
        JOIN pg_attribute o ON o.attrelid = c.conrelid AND o.attname = 'organization_id'
        JOIN pg_attribute p ON p.attrelid = c.confrelid AND p.attname = 'organization_id'
        WHERE c.contype = 'f' AND NOT o.attnum = ANY (c.conkey) ORDER BY 1"
            .to_owned(),
    )
    .await;
    assert_eq!(foreign, ["access_app_id_role_id_fkey"]);

    // The numbers of a sequence would count what other organizations do. A function with raised
    // rights is a door in the wall, and there is one.
    let doors = text(
        &mut superuser,
        "SELECT relname::text FROM pg_class
        WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'S'
        UNION ALL SELECT proname::text FROM pg_proc
        WHERE pronamespace = 'hallkeep'::regnamespace AND prosecdef"
            .to_owned(),
    )
    .await;
    assert_eq!(doors, ["purge_audit_log"]);
}

#[tokio::test]
async fn an_app_opened_to_an_organization_shows_it_the_app_and_nothing_else() {
    let fixture = Fixture::create().await;
    let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
    let (app, theirs) = (a.app.as_uuid(), a.organization.as_uuid());
    let grant = |membership: Uuid| {
        format!(
            "INSERT INTO access (id, organization_id, app_id, role_id, membership_id)
            VALUES (gen_random_uuid(), '{}', '{app}', '{}', '{membership}')",
            b.organization, a.app_role
        )
    };
    let in_b = organization(b.organization);
    let member = b.member.membership.as_uuid();
    let closed = attempt(store, in_b, grant(member)).await;
    assert_eq!(closed, Err(FOREIGN_KEY.to_owned()));

    fixture
        .open_app(a.app, a.organization, b.organization)
        .await;

    for scope in [in_b, person(b.member.person)] {
        for (table, column, rows) in [
            ("apps", "id", 1),
            ("app_organizations", "app_id", 1),
            ("oidc_connections", "app_id", 0),
            ("access", "app_id", 0),
            ("app_sessions", "app_id", 0),
        ] {
            let sql = format!("SELECT FROM {table} WHERE {column} = '{app}'");
            assert_eq!(attempt(store, scope, sql).await, Ok(rows), "{table}");
        }
        for table in [
            "organizations WHERE id",
            "groups WHERE organization_id",
            "memberships WHERE organization_id",
        ] {
            let sql = format!("SELECT FROM {table} = '{theirs}'");
            assert_eq!(attempt(store, scope, sql).await, Ok(0), "{table}");
        }
    }
    let role = format!("SELECT FROM roles WHERE id = '{}'", a.app_role);
    assert_eq!(attempt(store, in_b, role.clone()).await, Ok(1));
    // They hold no role in it yet.
    assert_eq!(attempt(store, person(b.member.person), role).await, Ok(0));

    // B's people are B's to let in, and B changes nothing about the app.
    assert_eq!(attempt(store, in_b, grant(member)).await, Ok(1));
    let somebody_of_a = attempt(store, in_b, grant(a.member.membership.as_uuid())).await;
    assert_eq!(somebody_of_a, Err(FOREIGN_KEY.to_owned()));
    for sql in [
        format!("UPDATE apps SET title = 'Mine' WHERE id = '{app}'"),
        format!("DELETE FROM apps WHERE id = '{app}'"),
        format!("DELETE FROM app_organizations WHERE app_id = '{app}'"),
        format!(
            "UPDATE roles SET title = 'Mine' WHERE id = '{}'",
            a.app_role
        ),
    ] {
        assert_eq!(attempt(store, in_b, sql.clone()).await, Ok(0), "{sql}");
    }

    // The owner sees that it is open to B, and not who in B may use it. Closing it ends that.
    let mut superuser = fixture.database.superuser().await;
    superuser
        .execute(AssertSqlSafe(grant(member)))
        .await
        .unwrap();
    let in_a = organization(a.organization);
    let theirs = format!("SELECT FROM access WHERE membership_id = '{member}'");
    assert_eq!(attempt(store, in_a, theirs.clone()).await, Ok(0));
    let mut tx = store.begin(in_a).await.unwrap();
    let close = format!(
        "DELETE FROM app_organizations WHERE app_id = '{app}' AND served_organization_id = '{}'",
        b.organization
    );
    let closed = tx.connection().execute(AssertSqlSafe(close)).await.unwrap();
    assert_eq!(closed.rows_affected(), 1);
    tx.commit().await.unwrap();
    assert_eq!(attempt(store, in_b, theirs).await, Ok(0));
}

/// An admin who could do this would read, through the walls, what follows from the membership.
#[tokio::test]
async fn an_organization_cannot_make_someone_its_member_by_itself() {
    let fixture = Fixture::create().await;
    let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
    let stranger = a.member.person;
    let join = format!(
        "INSERT INTO memberships (id, organization_id, person_id, name, address)
        VALUES (gen_random_uuid(), '{}', '{}', 'x', 'x@example.com')",
        b.organization,
        stranger.as_uuid()
    );
    let in_b = organization(b.organization);
    let refused = Err(WALL.to_owned());
    assert_eq!(attempt(store, in_b, join.clone()).await, refused);
    assert_eq!(
        attempt(store, person(stranger), join.clone()).await,
        refused
    );
    let turned = format!(
        "UPDATE memberships SET person_id = '{}' WHERE id = '{}'",
        stranger.as_uuid(),
        b.member.membership
    );
    assert_eq!(attempt(store, in_b, turned).await, Err(TRIGGER.to_owned()));
    let together = joining(b.organization, stranger);
    assert_eq!(attempt(store, together, join).await, Ok(1));
}

/// (what is tried, in which scope, by what it is refused)
#[tokio::test]
async fn rules_hold_whatever_the_program_does() {
    const UNIQUE: &str = "23505";
    const CHECK: &str = "23514";
    let fixture = Fixture::create().await;
    let a = &fixture.a;
    let org = organization(a.organization);
    let me = person(a.member.person);
    let (id, member) = (a.organization, a.member.membership);
    let (group, app, app_role) = (a.group, a.app, a.app_role);
    let myself = a.member.person.as_uuid();
    let new = "gen_random_uuid()";
    let cases: Vec<(&str, Settings, String, &str)> = vec![
        ("a second active signing key", system(System::Signing), format!("INSERT INTO signing_keys SELECT {new}, issuer_id, algorithm, state, since, public_key, private_key FROM signing_keys"), UNIQUE),
        ("a changed issuer", system(System::Setup), "UPDATE issuers SET origin = 'https://other.example.com'".into(), ""),
        ("access for a member and a group at once", org, format!("INSERT INTO access (id, organization_id, app_id, membership_id, group_id) VALUES ({new}, '{id}', '{app}', '{member}', '{group}')"), CHECK),
        ("access for nobody", org, format!("INSERT INTO access (id, organization_id, app_id) VALUES ({new}, '{id}', '{app}')"), CHECK),
        ("the same access twice", org, format!("INSERT INTO access (id, organization_id, app_id, role_id, group_id) VALUES ({new}, '{id}', '{app}', '{app_role}', '{group}')"), UNIQUE),
        ("a role in an app held as a role inside Hallkeep", org, format!("INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ('{id}', '{member}', '{app_role}')"), FOREIGN_KEY),
        ("the same, by saying it is not inside", org, format!("INSERT INTO membership_roles (organization_id, membership_id, role_id, inside) VALUES ('{id}', '{member}', '{app_role}', false)"), CHECK),
        ("a key with a role in an app", org, format!("UPDATE keys SET role_id = '{app_role}'"), FOREIGN_KEY),
        ("a role inside Hallkeep that Hallkeep does not know", org, format!("INSERT INTO roles (id, organization_id, key, title) VALUES ({new}, '{id}', 'boss', 'Boss')"), CHECK),
        ("a second role owner", org, format!("INSERT INTO roles (id, organization_id, key, title) VALUES ({new}, '{id}', 'owner', 'Owner')"), UNIQUE),
        ("an app with neither a secret nor PKCE", org, "UPDATE oidc_connections SET client_secret_hash = NULL, pkce_required = false".into(), CHECK),
        ("an audit log kept for a day", org, "UPDATE organizations SET audit_retention_days = 1".into(), CHECK),
        ("a name with a slash", org, format!("UPDATE groups SET name = 'a/b' WHERE id = '{group}'"), CHECK),
        ("an address already verified, in other letters", me, format!("INSERT INTO person_emails (id, person_id, address, verified_at) VALUES ({new}, '{myself}', 'ADMIN-A@example.com', now())"), UNIQUE),
        ("a disabled person enabling themself", me, "UPDATE people SET disabled_at = NULL WHERE disabled_at IS NOT NULL".into(), TRIGGER),
        ("a proof from an outside login that names no organization", me, "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at) SELECT gen_random_uuid(), id, person_id, 'outside_login', now() FROM sessions".into(), CHECK),
        ("another id for a person in an app", me, "INSERT INTO subjects (organization_id, person_id) SELECT organization_id, person_id FROM subjects".into(), UNIQUE),
        ("a proof that is changed", me, "UPDATE session_proofs SET proven_at = now()".into(), ""),
    ];
    let mut superuser = fixture.database.superuser().await;
    superuser
        .execute(AssertSqlSafe(format!(
            "UPDATE people SET disabled_at = now() WHERE id = '{myself}'"
        )))
        .await
        .unwrap();
    for (what, scope, sql, refusal) in cases {
        let answer = attempt(&fixture.store, scope, sql).await;
        let expected = if refusal.is_empty() {
            Ok(0)
        } else {
            Err(refusal.to_owned())
        };
        assert_eq!(answer, expected, "{what}");
    }

    // An address that is not verified reserves nothing.
    let unverified = format!(
        "INSERT INTO person_emails (id, person_id, address)
        VALUES ({new}, '{myself}', 'admin-a@example.com')"
    );
    assert_eq!(attempt(&fixture.store, me, unverified).await, Ok(1));

    // These hold for a superuser too.
    for sql in [
        "UPDATE issuers SET passkey_domain = 'other.example.com'",
        "DELETE FROM issuers",
        "UPDATE subjects SET subject = gen_random_uuid()",
        "DELETE FROM memberships",
        "DELETE FROM organizations",
        "UPDATE audit_log SET kind = 'nothing'",
        "DELETE FROM audit_log",
        "TRUNCATE audit_log",
    ] {
        let error = superuser.execute(sql).await.unwrap_err();
        let state = error.as_database_error().unwrap().code().unwrap();
        assert_eq!(state, TRIGGER, "{sql}: {error}");
    }
}

#[tokio::test]
async fn once_a_membership_or_sign_in_has_ended_no_code_can_be_made_for_it() {
    let fixture = Fixture::create().await;
    let a = &fixture.a;
    let code = |app_session| {
        format!(
            "INSERT INTO auth_codes (hash, organization_id, person_id, app_id, app_session_id, redirect_address, scopes, expires_at)
            SELECT decode(repeat('ab', 32), 'hex'), organization_id, person_id, app_id, id, 'https://wiki.example.com', '{{}}', now()
            FROM app_sessions WHERE id = '{app_session}'"
        )
    };
    let mut superuser = fixture.database.superuser().await;
    let mut answers = Vec::new();
    for member in [&a.member, &a.ended, &a.member] {
        answers.push(
            attempt(
                &fixture.store,
                person(member.person),
                code(member.app_session),
            )
            .await,
        );
        let end = format!(
            "UPDATE app_sessions SET ended_at = now() WHERE id = '{}'",
            a.member.app_session
        );
        superuser.execute(AssertSqlSafe(end)).await.unwrap();
    }
    let refused = Err(WALL.to_owned());
    assert_eq!(answers, [Ok(1), refused.clone(), refused]);
}

#[tokio::test]
async fn only_old_entries_of_ones_own_audit_log_can_go() {
    let login = TestLogin::create("").await;
    let owned = TestDatabase::create_for(&login).await;
    let store = Store::open(&owned.url_as(&login)).await.unwrap();
    // Where the program may use a role of its own, and where it owns the tables itself.
    for fixture in [Fixture::create().await, Fixture::fill(owned, store).await] {
        let (a, b) = (fixture.a.organization, fixture.b.organization);
        let mut superuser = fixture.database.superuser().await;
        let old = format!(
            "UPDATE organizations SET audit_retention_days = 30 WHERE id = '{a}';
            INSERT INTO audit_log (id, organization_id, at, kind, actor)
            SELECT gen_random_uuid(), o, now() - make_interval(days => d), 'old', 'system'
            FROM unnest(ARRAY['{a}', '{b}', NULL]::uuid[]) o, unnest(ARRAY[29, 31, 399, 401]) d"
        );
        superuser.execute(AssertSqlSafe(old)).await.unwrap();

        let mut gone = Vec::new();
        for scope in [
            Settings::default(),
            person(fixture.a.admin.person),
            system(System::Operator),
            organization(a),
            system(System::Upkeep),
        ] {
            let mut tx = fixture.store.begin(scope).await.unwrap();
            let rows: i64 = sqlx::query_scalar("SELECT purge_audit_log()")
                .fetch_one(tx.connection())
                .await
                .unwrap();
            gone.push(rows);
            tx.commit().await.unwrap();
        }
        assert_eq!(gone, [0, 0, 0, 3, 1]);
        let left = text(
            &mut superuser,
            format!(
                "SELECT count(*) FILTER (WHERE organization_id = '{a}') || ' '
                    || count(*) FILTER (WHERE organization_id = '{b}') || ' '
                    || count(*) FILTER (WHERE organization_id IS NULL)
                FROM audit_log WHERE kind = 'old'"
            ),
        )
        .await;
        assert_eq!(left, ["1 4 3"]);

        let emptied = attempt(
            &fixture.store,
            organization(b),
            "DELETE FROM audit_log".into(),
        );
        assert!(matches!(emptied.await, Err(state) if state == WALL || state == TRIGGER));
    }
}

#[tokio::test]
async fn a_purpose_finds_only_what_it_is_for() {
    let fixture = Fixture::create().await;
    let store = &fixture.store;
    let mut superuser = fixture.database.superuser().await;
    let expired = ["sessions", "auth_codes", "refresh_tokens"];
    for table in expired {
        let sql = format!("DELETE FROM {table}");
        assert_eq!(attempt(store, system(System::Upkeep), sql).await, Ok(0));
        // One of them is a second past its end.
        let sql = format!(
            "UPDATE {table} SET expires_at = now() - interval '1 second'
            WHERE ctid = (SELECT min(ctid) FROM {table})"
        );
        superuser.execute(AssertSqlSafe(sql)).await.unwrap();
        for sql in [
            format!("SELECT FROM {table}"),
            format!("DELETE FROM {table}"),
        ] {
            assert_eq!(attempt(store, system(System::Upkeep), sql).await, Ok(1));
        }
    }

    // An address that its owner has not confirmed leads to nobody.
    let find = |address: &str| format!("SELECT FROM person_emails WHERE address = '{address}'");
    let finding = system(System::FindPerson);
    assert_eq!(
        attempt(store, finding, find("shared@example.com")).await,
        Ok(1)
    );
    superuser
        .execute("UPDATE person_emails SET verified_at = NULL")
        .await
        .unwrap();
    assert_eq!(
        attempt(store, finding, find("shared@example.com")).await,
        Ok(0)
    );
}
