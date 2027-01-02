//! Tests that the walls hold, for every table the database has. They read the list of tables from the
//! database, so a new one is tested, or fails here, without anybody thinking of it.

use std::cell::Cell;

use hallkeep_core::{OrganizationId, PersonId};
use sqlx::{AssertSqlSafe, Executor, PgConnection, Row};
use uuid::Uuid;

use crate::Store;
use crate::scope::{Settings, System};
use crate::setup;
use crate::testing::{Fixture, Member, Side, TestDatabase, TestLogin, open, patient};

/// What each scope may do to each table: read (s), insert (i), update (u), delete (d). A trigger may
/// still refuse it. The scopes are organization A, a member of it, someone whose membership in it has
/// ended, that member joining A (which adds only what neither may do alone), and the system scopes
/// that may do anything at all.
///
/// The end of an organization is in no row here, since it would shut the others: `ending` shows who writes and
/// reads it. Every scope reads which organizations have ended, by id.
///
/// Every system scope also writes to the audit log, for what concerns no organization. And `new_customer`
/// reads the organization that it has just made and opens an app to it, which no row here is about: see
/// `customers::nobody_says_that_an_organization_was_made_for_an_app_but_by_making_it`.
///
/// A login that is opened to customers says something at those alone, and none of these is one: what they and their
/// people see of it, and that an account is connected there alone, is in `customer_logins`.
const WHO_MAY: &str = "
table             | a    | in a | was  | join | system
access            | siud | s    |      |      |
access_lost       | si   |      |      |      |
access_requests   | siud | s    |      |      |
accounts_once_known | siud |      |      |      |
admissions        |      | s    | s    |      |
agent_sign_ins    | siu  |      |      |      | find_key s
agents            | siud |      |      |      |
agreements        | si   |      |      |      |
app_access_taken  | siud |      |      |      |
app_accounts      | siud |      |      |      |
app_offers        | siud |      |      |      |
app_organizations | siud | s    |      |      | find_app s
app_person_ids    | sid  | s    | s    |      |
app_sessions      | su   | siu  | su   |      | find_token s, upkeep sd
app_their_ids     | siud |      |      |      |
approvals         | siu  |      |      |      | find_invitation s
apps              | siud | s    |      |      | find_app s
apps_that_worked  | siu  |      |      |      | find_token s
asked_access      |      | siud | siud |      |
audit_log         | si   | i    | i    |      | operator si, upkeep si
audit_log_about   | si   | i    | i    |      |
auth_codes        | su   | siu  | su   |      | find_token s
created_once      | siud |      |      |      |
customer_letters  | siud |      |      |      |
customer_logins   | sid  |      |      |      |
customers_by_sign_up | si   |      |      |      | sign_in s
departure_apps    | si   |      |      |      |
departure_ticks   | sid  |      |      |      |
departures        | si   |      |      |      |
domains           | siud |      |      |      | find_app s, jobs s
email_codes       |      |      |      |      | sign_in siu
first_steps       |      |      |      |      | sign_in sid
front_checks      | siud |      |      |      | find_app s
front_sessions    | s    | si   | s    |      | find_token s, upkeep s
group_members     | siud | s    |      |      |
groups            | siud | s    |      |      |
invitation_groups | siud |      |      |      |
invitations       | siud |      |      |      | find_invitation s
issuers           | s    | s    | s    |      | setup si, others s
jobs              | siud | i    | i    |      | jobs siu
kept_hosts        |      |      |      |      | operator sid, upkeep s
key_apps          | siud |      |      |      |
key_ring_checks   |      |      |      |      | signing siud
keys              | siud |      |      |      | find_key s
known_elsewhere   | siu  | su   | su   |      |
known_files       | siud |      |      |      |
last_chosen       |      | siud | siud |      |
last_opened       | s    |      |      |      |
last_told         | s    |      |      |      |
last_turns        |      |      |      |      | jobs siud
leaving_dates     | siud |      |      |      | jobs s
log_to_read       | s    |      |      |      | upkeep s
looks             | siud | s    |      |      |
mail_settings     | siud |      |      |      | jobs s
managed           | siud |      |      |      |
membership_roles  | siud | s    |      |      | operator s
memberships       | su   | s    | s    | i    | operator s
moves             | siud |      |      |      |
named_in_files    | siud |      |      |      |
named_in_plans    | siud |      |      |      |
not_told          | siud |      |      |      | jobs s
offers_taken_back | sid  |      |      |      |
oidc_connections  | siud |      |      |      | find_app s
organization_ends |      |      |      |      | operator s
organizations     | su   | s    |      |      | setup si, operator si, new_customer i, upkeep s
outside_begun     | i    |      |      |      | sign_in sd
outside_certificates | siud |      |      |      |
outside_editions  | sid  | s    |      |      | sign_in s
outside_known_keys | si   |      |      |      |
outside_logins    | siud |      |      |      |
outside_people    |      | siu  | s    | d    | find_person s
outside_secrets   | siud |      |      |      |
passkey_steps     |      |      |      |      | sign_in sid
passkeys          |      | siud | siud |      | find_person s
passwords         |      | siud | siud |      | upkeep s
pending_requests  |      |      |      |      | sign_in siud
people            |      | siu  | siu  |      | operator su
person_emails     |      | siud | siud |      | operator su, find_person s
pictures          | siud |      |      |      |
plans             | siud |      |      |      |
provisioning      | siud |      |      |      |
provisioning_previews | siud |      |      |      |
provisioning_steps | siud |      |      |      |
recovery_links    |      | su   | su   |      | operator i, find_person s, jobs siu
refresh_tokens    | su   | siu  | su   |      | find_token s, upkeep s
removed_apps      |      |      |      |      | upkeep sd
roles             | siud | s    |      |      | operator s
said_to_be_one    | siud |      |      |      |
saml_addresses    | siud |      |      |      | find_app s
saml_app_ids      | siu  |      |      |      |
saml_apps_staying | siud |      |      |      |
saml_connections  | siud |      |      |      | find_app s
saml_keys         | siud |      |      |      |
saml_names        | si   |      |      |      |
saml_other_accounts | sid  |      |      |      |
saml_person_ids   | siud |      |      |      |
saml_requests     | si   |      |      |      |
saml_seen         | i    |      |      |      |
second_steps      |      | siud | siud |      |
session_presence  |      | siu  | su   |      |
session_proofs    |      | sid  | sid  |      |
sessions          |      | siu  | siu  |      | find_session s
setup_links       |      |      |      |      | setup siu
sign_ups          | siud |      |      |      | find_app s
signing_keys      |      |      |      |      | signing siud
silent_lines      |      |      |      |      | jobs siud
subjects          | s    | si   | s    |      |
taken_accounts    |      | su   | su   |      | find_person s
told_addresses    |      | si   | s    |      | find_person s
told_to_read      | sd   |      |      |      | upkeep s
tries             |      |      |      |      | tries siud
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

fn still_has(id: PersonId) -> Settings {
    Settings {
        system: Some(System::StillHas),
        ..person(id)
    }
}

fn joining(organization: OrganizationId, person: PersonId) -> Settings {
    Settings {
        organization: Some(organization.as_uuid()),
        person: Some(person.as_uuid()),
        ..Settings::default()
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
/// What a foreign key answers. It is no wall: whether it stops a row depends on which others exist.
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
                    "a person in B, asked whether they still have an app,",
                    still_has(someone),
                ),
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
            attacks.push((
                column,
                theirs,
                own,
                "another member, asked whether they still have an app,",
                still_has(a.member.person),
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
                    Err(state) => state == WALL || (what.starts_with("give") && state == TRIGGER),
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
        found.extend(own_rows_elsewhere(fixture, &table, &mut superuser).await);
        if text(&mut superuser, all).await != before {
            found.push(format!("{name}: its rows are not what they were"));
        }
    }
    fixture.database.keep(superuser).await;
    found
}

/// The other half of `breaches`: rows that are the attacker's own in everything and only name
/// organization A. A copy of A's row is refused for its person already, which would hide that nobody
/// looks at its organization.
async fn own_rows_elsewhere(
    fixture: &Fixture,
    table: &Table,
    superuser: &mut PgConnection,
) -> Vec<String> {
    let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
    let name = &table.name;
    let mut found = Vec::new();
    if table.organization != Some("organization_id") {
        return found;
    }
    let theirs = a.organization.as_uuid();
    let named = format!("to_jsonb(t) || jsonb_build_object('organization_id', '{theirs}'");

    // (who, their scope, the rows they try to write)
    let mut attacks: Vec<(String, Settings, String)> = vec![(
        "B".to_owned(),
        organization(b.organization),
        format!(
            "SELECT ({named}))::text FROM {name} t WHERE organization_id = '{}'",
            b.organization
        ),
    )];
    for purpose in System::ALL {
        let rows = format!("SELECT ({named}))::text FROM {name} t");
        attacks.push((purpose.name().to_owned(), system(*purpose), rows));
    }
    if table.person.is_some() {
        for (who, someone) in [
            ("a person in B", b.member.person),
            ("someone who was in A", a.ended.person),
        ] {
            // Their refusal after the membership ended belongs in A's log.
            if name == "audit_log" && someone == a.ended.person {
                continue;
            }
            let id = someone.as_uuid();
            let rows = format!("SELECT ({named}, 'person_id', '{id}'))::text FROM {name} t");
            attacks.push((who.to_owned(), person(someone), rows.clone()));
            // Someone who was in A and joins B, or who joins B a second time.
            let scope = joining(b.organization, someone);
            attacks.push((format!("{who}, joining B,"), scope, rows));

            for scope in [person(someone), scope] {
                let sql = format!(
                    "UPDATE {name} SET organization_id = '{theirs}'
                    WHERE person_id = '{id}' AND organization_id IS DISTINCT FROM '{theirs}'"
                );
                let answer = attempt(store, scope, sql).await;
                let refused = [Ok(0), Err(WALL.to_owned()), Err(TRIGGER.to_owned())];
                if !refused.contains(&answer) {
                    found.push(format!(
                        "{name}: {who} can move their row to A ({answer:?})"
                    ));
                }
            }
        }
    }
    for (who, scope, rows) in attacks {
        for row in text(superuser, rows).await {
            let answer = attempt(store, scope, insert(table, &row)).await;
            if answer != Err(WALL.to_owned()) {
                found.push(format!(
                    "{name}: {who} can insert their own row in A ({answer:?})"
                ));
                break;
            }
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

/// Everybody typed their password too in each session, which is all that they may take out of one. Each password
/// was brought here and its day is over, or upkeep would find none. Each date of leaving has come, or the program
/// would find none.
async fn show_passwords(fixture: &Fixture) {
    let typed = "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
        SELECT gen_random_uuid(), id, person_id, 'password', now() FROM sessions;
        UPDATE passwords SET unused_until = now() - interval '1 day';
        UPDATE leaving_dates SET leaves_at = now()";
    fixture.database.run(typed).await;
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
    show_passwords(&fixture).await;
    assert_eq!(breaches(&fixture).await, Vec::<String>::new());
}

/// Five organizations with 40 people, each of whom belongs to some of them or did, and one who belongs to
/// none. By chance, and the same each time. What an ended membership had is still there, which the program
/// does not leave: the walls have to hide it by themselves.
const MIXED: &str = "
SET session_replication_role = replica;
SELECT setseed(0.28);
CREATE TABLE public.o AS SELECT n, gen_random_uuid() AS id FROM generate_series(1, 5) n;
INSERT INTO organizations (id, name, title) SELECT id, 'mixed' || n, 'O' FROM public.o;
CREATE TABLE public.p AS SELECT n, gen_random_uuid() AS id FROM generate_series(1, 41) n;
INSERT INTO people (id, name) SELECT id, 'P' FROM public.p;
CREATE TABLE public.m AS SELECT gen_random_uuid() AS id, o.id AS o, p.id AS p,
    CASE WHEN random() < 0.3 THEN now() END AS ended
    FROM public.o, public.p WHERE p.n <= 40 AND random() < 0.4;
INSERT INTO memberships (id, organization_id, person_id, name, address, ended_at)
    SELECT id, o, p, 'M', 'mixed@example.com', ended FROM public.m;
CREATE TABLE public.g AS SELECT gen_random_uuid() AS id, o.id AS o, k AS n
    FROM public.o, generate_series(1, 4) k;
INSERT INTO groups (id, organization_id, name, title) SELECT id, o, 'g' || n, 'G' FROM public.g;
INSERT INTO group_members (organization_id, group_id, membership_id)
    SELECT g.o, g.id, m.id FROM public.g JOIN public.m USING (o) WHERE random() < 0.4;
INSERT INTO apps (id, organization_id, issuer_id, name, title, disabled_at)
    SELECT gen_random_uuid(), o.id, (SELECT id FROM issuers), 'app' || k, 'A',
        CASE WHEN k = 1 THEN now() END
    FROM public.o, generate_series(1, 3) k;
INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
    SELECT a.organization_id, a.id, o.id FROM apps a, public.o
    WHERE a.name LIKE 'app_' AND (a.organization_id = o.id OR random() < 0.4);
INSERT INTO roles (id, organization_id, key, title)
    SELECT gen_random_uuid(), id, k, 'R'
    FROM public.o, unnest('{owner,admin,member}'::text[]) k;
INSERT INTO roles (id, organization_id, app_id, key, title)
    SELECT gen_random_uuid(), organization_id, id, 'in-app' || n, 'R'
    FROM apps, generate_series(1, 4) n WHERE name LIKE 'app_';
INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT m.o, m.id, r.id FROM public.m JOIN roles r ON r.organization_id = m.o AND r.app_id IS NULL
    WHERE random() < 0.4;
INSERT INTO access (id, organization_id, app_id, role_id, group_id, membership_id)
    SELECT gen_random_uuid(), s.served_organization_id, s.app_id, r.id, way.g, way.m
    FROM (SELECT o, id AS g, NULL::uuid AS m FROM public.g UNION ALL SELECT o, NULL, id FROM public.m) way
    JOIN app_organizations s ON s.served_organization_id = way.o
    LEFT JOIN roles r ON r.app_id = s.app_id AND random() < 0.5
    WHERE random() < 0.1;
INSERT INTO admissions (id, organization_id, app_id, membership_id, person_id, ground, ended_at)
    SELECT gen_random_uuid(), m.o, s.app_id, m.id, m.p,
        CASE WHEN random() < 0.2 THEN gen_random_uuid() ELSE
            coalesce(ground(s.app_id, m.o), gen_random_uuid()) END,
        CASE WHEN random() < 0.2 THEN now() END
    FROM public.m JOIN app_organizations s ON s.served_organization_id = m.o;
INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id, session_id, issuer_id,
        auth_time, methods, admission_id, ended_at)
    SELECT gen_random_uuid(), organization_id, app_id, membership_id, person_id, gen_random_uuid(),
        (SELECT id FROM issuers), now(), '{passkey}', id, CASE WHEN random() < 0.2 THEN now() END
    FROM admissions, generate_series(1, 2) WHERE organization_id IN (SELECT id FROM public.o)";

/// What each function of the walls gives for a person is what a plain join finds behind the walls. They are
/// written so that Postgres reads little, and the policies are only as right as they are.
#[tokio::test]
async fn what_a_person_reaches_is_what_a_plain_join_finds() {
    let fixture = Fixture::create().await;
    fixture.database.run(MIXED).await;
    let member = "FROM memberships m WHERE m.person_id = p.id AND m.ended_at IS NULL";
    let joined = "memberships m ON m.ended_at IS NULL AND m.person_id = p.id AND m.id =";
    let open = "memberships m ON m.ended_at IS NULL AND m.person_id = p.id
        AND m.organization_id = o.served_organization_id";
    let plain = [
        ("person_memberships", format!("SELECT m.id {member}")),
        ("person_organizations", format!("SELECT m.organization_id {member}")),
        (
            "person_groups",
            format!("SELECT i.group_id FROM group_members i JOIN {joined} i.membership_id"),
        ),
        (
            "person_apps",
            format!("SELECT o.app_id FROM app_organizations o JOIN {open}"),
        ),
        (
            "person_app_owners",
            format!("SELECT o.organization_id FROM app_organizations o JOIN {open}"),
        ),
        (
            "person_app_session",
            format!(
                "SELECT s.id FROM app_sessions s JOIN {joined} s.membership_id
                JOIN admissions d ON d.id = s.admission_id AND d.ended_at IS NULL
                JOIN apps a ON a.id = d.app_id AND a.disabled_at IS NULL
                JOIN app_organizations o ON o.app_id = d.app_id
                    AND o.served_organization_id = d.organization_id
                WHERE s.ended_at IS NULL AND d.ground = md5(a.open_id::text || o.open_id::text)::uuid"
            ),
        ),
        (
            "person_roles",
            format!(
                "SELECT h.role_id FROM membership_roles h JOIN {joined} h.membership_id
                UNION SELECT x.role_id FROM access x JOIN {joined} x.membership_id
                    WHERE x.role_id IS NOT NULL
                UNION SELECT x.role_id FROM access x JOIN group_members i ON i.group_id = x.group_id
                    JOIN {joined} i.membership_id WHERE x.role_id IS NOT NULL"
            ),
        ),
    ];
    let there = "SELECT string_agg(proname, ' ' ORDER BY proname) FROM pg_proc
        WHERE proname LIKE 'person\\_%' AND pronamespace = 'hallkeep'::regnamespace";
    let mut names: Vec<_> = plain.iter().map(|(name, _)| *name).collect();
    names.sort_unstable();
    assert_eq!(fixture.database.value(there).await, names.join(" "));

    let by_itself = Store {
        role: setup::Role::Login,
        ..fixture.store.clone()
    };
    let mut superuser = fixture.database.superuser().await;
    let people = "SELECT id FROM people ORDER BY id";
    let people: Vec<Uuid> = sqlx::query_scalar(people)
        .fetch_all(&mut superuser)
        .await
        .unwrap();
    for (name, plain) in plain {
        let mut reach = 0;
        for one in &people {
            let sorted = |of: String| {
                format!("SELECT ARRAY(SELECT DISTINCT x FROM ({of}) AS found (x) ORDER BY x)")
            };
            let behind = sorted(plain.clone()) + " FROM people p WHERE p.id = $1";
            let behind: Vec<Uuid> = sqlx::query_scalar(AssertSqlSafe(behind))
                .bind(one)
                .fetch_one(&mut superuser)
                .await
                .unwrap();
            // The one that answers for one sign-in to an app is asked about each that it is let see.
            let given = sorted(match name {
                "person_app_session" => {
                    "SELECT id FROM app_sessions WHERE person_app_session(id)".to_owned()
                }
                _ => format!("SELECT {name}()"),
            });
            let scope = person(PersonId::from_uuid(*one));
            // Behind the walls, and by itself: there the walls of the tables it reads hide what it forgets.
            for store in [&fixture.store, &by_itself] {
                let mut tx = store.begin(scope).await.unwrap();
                let given = sqlx::query_scalar(AssertSqlSafe(given.clone()));
                let given: Vec<Uuid> = given.fetch_one(tx.connection()).await.unwrap();
                assert_eq!(given, behind, "{name} of {one}");
            }
            reach += usize::from(!behind.is_empty());
        }
        assert!((20..people.len()).contains(&reach), "{name}: {reach}");
    }
}

/// Asks as every person, organization and purpose, and as two of them at once, for every app, and tries to
/// change, remove and make some. What came of it is in `public.answers`, and nothing else stays. Keys and
/// triggers are off, so that only the walls answer.
const ASK_ALL: &str = "
CREATE TABLE IF NOT EXISTS public.answers (walls text, scope text, asked text, answer text);
CREATE OR REPLACE FUNCTION public.ask(walls text, scope text, what text, sql text) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    answer text;
BEGIN
    BEGIN
        SET LOCAL ROLE hallkeep_app;
        EXECUTE sql INTO answer;
        RAISE EXCEPTION USING ERRCODE = 'ZZ000', MESSAGE = coalesce(answer, 'nothing');
    EXCEPTION
        WHEN SQLSTATE 'ZZ000' THEN answer := SQLERRM;
        WHEN OTHERS THEN answer := SQLSTATE;
    END;
    INSERT INTO public.answers VALUES (walls, scope, what, answer);
END $$;
CREATE OR REPLACE FUNCTION public.ask_all(walls text) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    s record;
    other uuid;
    another uuid;
    ids text := 'SELECT string_agg(id::text, '' '' ORDER BY id) FROM ';
BEGIN
    SET LOCAL session_replication_role = replica;
    FOR s IN
        SELECT p.id AS person, o.id AS organization, purpose
        FROM (SELECT id FROM people UNION ALL SELECT NULL) p,
            (SELECT id FROM organizations UNION ALL SELECT NULL) o,
            unnest('{NULL,find_app,ending,upkeep}'::text[]) purpose
        -- The program names no more than two of them at once.
        WHERE num_nonnulls(p.id, o.id, purpose) < 3
    LOOP
        PERFORM set_config('hallkeep.person', coalesce(s.person::text, ''), true),
            set_config('hallkeep.organization', coalesce(s.organization::text, ''), true),
            set_config('hallkeep.system', coalesce(s.purpose, ''), true);
        PERFORM public.ask(walls, s::text, 'reads', ids || 'apps'),
            public.ask(walls, s::text, 'reads to change', ids || '(SELECT id FROM apps FOR SHARE) a'),
            public.ask(walls, s::text, 'changes', 'WITH c AS (UPDATE apps SET title = ''T'' WHERE id IS NOT NULL
                RETURNING id) ' || ids || 'c'),
            public.ask(walls, s::text, 'removes', 'WITH c AS (DELETE FROM apps WHERE id IS NOT NULL
                RETURNING id) ' || ids || 'c'),
            public.ask(walls, s::text, 'roles in apps', ids || 'roles r WHERE EXISTS (
                SELECT FROM apps a WHERE a.id = r.app_id)');
        CONTINUE WHEN s.purpose IS NOT NULL;
        another := (SELECT m.person_id FROM memberships m WHERE m.ended_at IS NULL
            AND m.person_id IS DISTINCT FROM s.person ORDER BY m.id LIMIT 1);
        FOR other IN SELECT id FROM organizations LOOP
            PERFORM public.ask(walls, s::text, 'makes in ' || other, format('WITH c AS (
                    INSERT INTO apps (id, organization_id, issuer_id, name, title)
                    VALUES (gen_random_uuid(), %L, (SELECT id FROM issuers), ''new'', ''N'') RETURNING name)
                    SELECT name FROM c', other)),
                public.ask(walls, s::text, 'is known to ' || other, format('WITH c AS (
                    INSERT INTO subjects (organization_id, person_id) VALUES (%L, %L)
                    ON CONFLICT DO NOTHING RETURNING 1) SELECT 1', other, s.person)),
                public.ask(walls, s::text, 'makes another known to ' || other, format('WITH c AS (
                    INSERT INTO subjects (organization_id, person_id) VALUES (%L, %L)
                    ON CONFLICT DO NOTHING RETURNING 1) SELECT 1', other, another));
        END LOOP;
    END LOOP;
END $$";

/// Apps are closed again and opened, people leave and come back.
const MOVES_ON: &str = "
SET session_replication_role = replica;
SELECT setseed(0.43);
DELETE FROM app_organizations WHERE random() < 0.3;
INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
    SELECT a.organization_id, a.id, o.id FROM apps a, organizations o WHERE random() < 0.2
    ON CONFLICT DO NOTHING;
UPDATE memberships SET ended_at = CASE WHEN ended_at IS NULL THEN now() END WHERE random() < 0.3;
UPDATE people SET disabled_at = now() WHERE random() < 0.1;
DELETE FROM apps WHERE random() < 0.1";

/// Refusal: 0043 says otherwise how the apps of a person are found, and lets through exactly what 0001 did.
/// Whoever writes these walls anew holds them against the plain words here.
#[tokio::test]
async fn the_walls_on_apps_let_through_what_plain_words_do() {
    const AS_IN_0001: &str = "
        DROP POLICY person ON apps;
        CREATE POLICY person ON apps FOR SELECT USING (id IN (
            SELECT app_id FROM app_organizations
            WHERE served_organization_id IN (SELECT person_organizations())));
        DROP POLICY person_creates ON subjects;
        CREATE POLICY person_creates ON subjects FOR INSERT WITH CHECK (
            person_id = scope_person() AND organization_id IN (
                SELECT organization_id FROM app_organizations
                WHERE served_organization_id IN (SELECT person_organizations())))";
    const AS_THEY_ARE: &str = "
        ALTER POLICY person ON apps USING (id IN (SELECT person_apps()));
        ALTER POLICY person_creates ON subjects WITH CHECK (person_id = scope_person()
            AND organization_id IN (SELECT person_app_owners()))";
    let fixture = Fixture::create().await;
    let database = &fixture.database;
    let words =
        "SELECT string_agg(concat_ws(' ', cmd, permissive, qual, with_check), ' ' ORDER BY tablename) FROM pg_policies
        WHERE (tablename, policyname) IN (('apps', 'person'), ('subjects', 'person_creates'))";
    let there = database.value(words).await;
    database.run(MIXED).await;
    database.run(ASK_ALL).await;
    for _ in 0..2 {
        database
            .run("TRUNCATE public.answers; SELECT public.ask_all('new')")
            .await;
        database.run(AS_IN_0001).await;
        database.run("SELECT public.ask_all('old')").await;
        database.run(AS_THEY_ARE).await;
        assert_eq!(database.value(words).await, there);
        let others = "SELECT coalesce(string_agg(concat_ws(': ', walls, scope, asked, answer), E'\n'), '')
            FROM (SELECT * FROM (SELECT min(walls) AS walls, scope, asked, answer FROM public.answers
                GROUP BY scope, asked, answer HAVING count(*) <> 2) o ORDER BY scope, asked LIMIT 20) o";
        assert_eq!(database.value(others).await, "");
        // Each question has had both answers, or the same answers say nothing. Nobody speaks for another.
        let seldom = "SELECT string_agg(concat_ws(' ', what, yes, no), ', ') FROM (
            SELECT regexp_replace(asked, '[0-9a-f-]{36}', '') AS what,
                count(*) FILTER (WHERE answer NOT IN ('nothing', '42501')) AS yes,
                count(*) FILTER (WHERE answer IN ('nothing', '42501')) AS no
            FROM public.answers GROUP BY 1) s
            WHERE CASE WHEN what LIKE 'makes another%' THEN yes > 0 ELSE least(yes, no) < 20 END";
        assert_eq!(
            database
                .value(format!("SELECT coalesce(({seldom}), '')"))
                .await,
            ""
        );
        database.run(MOVES_ON).await;
    }
}

/// Each time somebody opens an app the walls are asked about it, however many apps there are elsewhere.
#[tokio::test]
async fn a_look_at_one_app_reads_no_openings_of_others() {
    const OTHERS: usize = 2_000;
    for (rows, pages, of_indexes) in [(0, 0, 2), (3, 500, 1), (1_000, 5_000, 5_000)] {
        let mut fixture = Fixture::create().await;
        let many = format!(
            "SET session_replication_role = replica;
            INSERT INTO organizations (id, name, title)
                SELECT md5('org ' || n)::uuid, 'many' || n, 'M' FROM generate_series(1, {OTHERS}) n;
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT md5('app ' || n)::uuid, md5('org ' || n)::uuid, (SELECT id FROM issuers), 'app', 'A'
                FROM generate_series(1, {OTHERS}) n;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT md5('org ' || n)::uuid, md5('app ' || n)::uuid, md5('org ' || n)::uuid
                FROM generate_series(1, {OTHERS}) n"
        );
        fixture.database.run(many).await;
        fixture.count_as(rows, pages, of_indexes).await;
        let member = &fixture.a.member;
        let (scope, app) = (person(member.person), fixture.a.app.as_uuid());
        let known = format!(
            "INSERT INTO subjects (organization_id, person_id) VALUES ('{}', '{}') ON CONFLICT DO NOTHING",
            fixture.a.organization,
            member.person.as_uuid()
        );
        for (sql, done) in [
            (format!("SELECT FROM apps WHERE id = '{app}'"), 1..2),
            (known, 0..2),
        ] {
            let before = fixture.all_read_of("app_organizations").await;
            let answer = attempt(&fixture.store, scope, sql.clone()).await.unwrap();
            assert!(done.contains(&answer), "{sql}: {answer}");
            let read = fixture.all_read_of("app_organizations").await - before;
            assert!(
                read < 50,
                "{sql}, {rows} rows on {pages} pages, {of_indexes} of indexes: {read}"
            );
        }
    }
}

/// Where the login owns the tables and there is no role to switch to.
#[tokio::test]
async fn the_walls_hold_for_a_login_that_owns_the_tables() {
    let login = TestLogin::create("").await;
    let database = TestDatabase::create_for(&login).await;
    let store = open(&database.url_as(&login)).await;
    let fixture = Fixture::fill(database, store).await;
    show_passwords(&fixture).await;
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
    show_passwords(&fixture).await;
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
        REVOKE UPDATE, DELETE ON audit_log, audit_log_about FROM hallkeep_app;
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

/// Each of these policies names the person and the organization, and is cut down to the person.
#[tokio::test]
async fn a_policy_that_forgets_the_organization_is_noticed() {
    let fixture = Fixture::create().await;
    let mut superuser = fixture.database.superuser().await;
    for (policy, table) in [
        ("person_writes", "audit_log"),
        ("person_creates", "session_presence"),
        ("person_creates", "session_proofs"),
        ("person_creates", "app_sessions"),
        ("person_creates", "auth_codes"),
        ("person_creates", "refresh_tokens"),
        ("person_creates", "front_sessions"),
        ("person_creates", "subjects"),
        ("person_creates", "jobs"),
    ] {
        let cut = format!(
            "BEGIN; ALTER POLICY {policy} ON {table} WITH CHECK (person_id = scope_person()); COMMIT"
        );
        superuser.execute(AssertSqlSafe(cut)).await.unwrap();
        let found = breaches(&fixture).await;
        let says = format!("{table}: a person in B can insert their own row in A");
        assert!(
            found.iter().any(|breach| breach.starts_with(&says)),
            "{table}: {found:#?}"
        );
    }
}

/// `one_way` is a trigger that each table with something for it to hold needs.
#[tokio::test]
async fn what_happened_stays_so_on_every_table() {
    let database = TestDatabase::create().await;
    open(&database.url()).await;
    let without = text(
        &mut database.superuser().await,
        "SELECT DISTINCT c.relname::text FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid
        WHERE c.relnamespace = 'hallkeep'::regnamespace AND c.relkind = 'r'
            AND a.attname IN ('organization_id', 'person_id', 'membership_id', 'app_session_id',
                'expires_at', 'used_at', 'revoked_at', 'ended_at', 'done_at')
            AND NOT EXISTS (SELECT FROM pg_trigger g WHERE g.tgrelid = c.oid AND g.tgname = 'one_way')
        ORDER BY 1"
            .to_owned(),
    )
    .await;
    // Nothing in these ever changes.
    assert_eq!(
        without,
        [
            "app_person_ids",
            "audit_log",
            "audit_log_about",
            "departures",
            "subjects",
            "told_addresses"
        ]
    );
}

#[tokio::test]
async fn what_was_used_or_ended_is_not_taken_back() {
    let fixture = Fixture::create().await;
    let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
    let mut superuser = fixture.database.superuser().await;
    // For the one whose membership ended, that did some of it already.
    let past = "UPDATE auth_codes SET used_at = coalesce(used_at, now());
        UPDATE sessions SET revoked_at = now();
        UPDATE refresh_tokens SET used_at = now(), revoked_at = coalesce(revoked_at, now());
        UPDATE app_sessions SET ended_at = coalesce(ended_at, now());
        UPDATE keys SET ended_at = now();
        UPDATE agents SET ended_at = now(); UPDATE jobs SET done_at = now()";
    superuser.execute(past).await.unwrap();

    let ended = person(a.ended.person);
    let org = organization(a.organization);
    let (elsewhere, someone) = (b.organization, b.member.person.as_uuid());
    let refused = Err(TRIGGER.to_owned());
    for (scope, table, change) in [
        (ended, "auth_codes", "used_at = NULL".to_owned()),
        (
            ended,
            "auth_codes",
            "used_at = used_at + interval '1 hour'".into(),
        ),
        (
            ended,
            "auth_codes",
            "expires_at = expires_at + interval '1 second'".into(),
        ),
        (
            ended,
            "auth_codes",
            "app_session_id = gen_random_uuid()".into(),
        ),
        // Then a second use would not be recognised, or go to another address.
        (ended, "auth_codes", "hash = pg_catalog.sha256('x')".into()),
        (ended, "auth_codes", "scopes = '{openid,groups}'".into()),
        (ended, "auth_codes", "redirect_address = 'x'".into()),
        (
            ended,
            "refresh_tokens",
            "hash = pg_catalog.sha256('x')".into(),
        ),
        (ended, "refresh_tokens", "scopes = '{openid,groups}'".into()),
        (ended, "refresh_tokens", "used_at = NULL".into()),
        (ended, "refresh_tokens", "revoked_at = NULL".into()),
        (ended, "refresh_tokens", "expires_at = 'infinity'".into()),
        (ended, "refresh_tokens", "app_id = gen_random_uuid()".into()),
        (ended, "refresh_tokens", format!("person_id = '{someone}'")),
        (
            ended,
            "refresh_tokens",
            format!("organization_id = '{elsewhere}'"),
        ),
        (ended, "app_sessions", "ended_at = NULL".into()),
        (ended, "app_sessions", "auth_time = now()".into()),
        (ended, "app_sessions", "methods = '{passkey,totp}'".into()),
        (
            ended,
            "app_sessions",
            "membership_id = gen_random_uuid()".into(),
        ),
        (
            ended,
            "app_sessions",
            "session_id = gen_random_uuid()".into(),
        ),
        (ended, "sessions", "revoked_at = NULL".into()),
        (ended, "sessions", "replaces = gen_random_uuid()".into()),
        (org, "app_sessions", "ended_at = NULL".into()),
        (org, "refresh_tokens", "scopes = '{openid,groups}'".into()),
        (org, "keys", "hash = pg_catalog.sha256('x')".into()),
        (org, "keys", "ended_at = NULL".into()),
        (
            org,
            "keys",
            "expires_at = expires_at + interval '1 second'".into(),
        ),
        (org, "keys", "agent_id = gen_random_uuid()".into()),
        (org, "agents", "ended_at = NULL".into()),
        (org, "jobs", "done_at = NULL".into()),
    ] {
        let sql = format!("UPDATE {table} SET {change}");
        assert_eq!(attempt(store, scope, sql.clone()).await, refused, "{sql}");
        let error = superuser.execute(AssertSqlSafe(sql.clone())).await;
        let error = error.unwrap_err();
        let state = error.as_database_error().unwrap().code().unwrap();
        assert_eq!(state, TRIGGER, "a superuser: {sql}: {error}");
    }

    // What is left to change can be: an earlier end, and a browser session that is gone.
    for sql in [
        "UPDATE refresh_tokens SET expires_at = now(), used_at = used_at",
        "UPDATE app_sessions SET session_id = NULL",
    ] {
        assert_eq!(attempt(store, ended, sql.into()).await, Ok(1), "{sql}");
    }
}

#[tokio::test]
async fn an_ended_membership_holds_nothing_and_begins_again_only_by_joining() {
    let fixture = Fixture::create().await;
    let (a, store) = (&fixture.a, &fixture.store);
    let org = organization(a.organization);
    let (id, member) = (a.organization, a.admin.membership);
    let mut superuser = fixture.database.superuser().await;
    let join_group = format!(
        "INSERT INTO group_members (organization_id, group_id, membership_id)
        VALUES ('{id}', '{}', '{member}')",
        a.group
    );
    superuser
        .execute(AssertSqlSafe(join_group.clone()))
        .await
        .unwrap();
    let held = "SELECT (SELECT count(*) FROM membership_roles WHERE membership_id = m.id) || ' '
            || (SELECT count(*) FROM group_members WHERE membership_id = m.id) || ' '
            || (SELECT count(*) FROM access WHERE membership_id = m.id) || ' '
            || (SELECT count(*) FROM app_sessions s
                WHERE membership_id = m.id AND NOT sign_in_is_over(s))
            || ' ' || (SELECT count(*) FROM auth_codes c JOIN app_sessions s ON s.id = app_session_id
                WHERE membership_id = m.id AND used_at IS NULL AND NOT sign_in_is_over(s)) || ' '
            || (SELECT count(*) FROM refresh_tokens t JOIN app_sessions s ON s.id = app_session_id
                WHERE membership_id = m.id AND revoked_at IS NULL AND NOT sign_in_is_over(s))
        FROM memberships m WHERE m.id = ";
    let held = format!("{held}'{member}'");
    assert_eq!(text(&mut superuser, held.clone()).await, ["1 1 1 1 1 1"]);

    // In the transaction that ends it, and undone with it.
    let end = format!("UPDATE memberships SET ended_at = now() WHERE id = '{member}'");
    for save in [false, true] {
        let mut tx = store.begin(org).await.unwrap();
        tx.connection()
            .execute(AssertSqlSafe(end.clone()))
            .await
            .unwrap();
        assert_eq!(text(tx.connection(), held.clone()).await, ["0 0 0 0 0 0"]);
        if save {
            tx.commit().await.unwrap();
        } else {
            drop(tx);
            assert_eq!(text(&mut superuser, held.clone()).await, ["1 1 1 1 1 1"]);
        }
    }
    assert_eq!(text(&mut superuser, held.clone()).await, ["0 0 0 0 0 0"]);

    let refused = Err(TRIGGER.to_owned());
    let me = joining(a.organization, a.admin.person);
    for sql in [
        join_group,
        format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{id}', '{member}', '{}')",
            a.roles.member
        ),
        format!(
            "INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (gen_random_uuid(), '{id}', '{}', '{member}')",
            a.app
        ),
    ] {
        assert_eq!(attempt(store, org, sql.clone()).await, refused, "{sql}");
        assert_eq!(attempt(store, me, sql.clone()).await, refused, "{sql}");
    }
    let own = person(a.admin.person);
    let wall = Err(WALL.to_owned());
    let old = [
        add_code(&a.admin),
        add_token(&a.admin),
        add_front_session(&a.admin),
    ];
    for sql in [sign_in_to_app(&a.admin)].iter().chain(&old) {
        assert_eq!(attempt(store, own, sql.clone()).await, wall, "{sql}");
    }

    let again = format!("UPDATE memberships SET ended_at = NULL WHERE id = '{member}'");
    let another = joining(a.organization, a.member.person);
    assert_eq!(attempt(store, org, again.clone()).await, refused);
    assert_eq!(attempt(store, another, again.clone()).await, refused);
    assert_eq!(attempt(store, own, again.clone()).await, refused);
    // A person can lock a membership of theirs, and change none, also while joining elsewhere.
    let elsewhere = joining(fixture.b.organization, a.member.person);
    for scope in [person(a.member.person), elsewhere] {
        let rename = "UPDATE memberships SET name = 'x'".to_owned();
        assert_eq!(attempt(store, scope, rename).await, wall);
    }
    assert_eq!(attempt(store, me, again.clone()).await, Ok(1));
    let later = format!("{end} AND ended_at IS NOT NULL");
    assert_eq!(attempt(store, me, later).await, refused);

    // Whoever comes back finds nothing of what there was, and can sign in to apps from there.
    superuser.execute("BEGIN").await.unwrap();
    let joining = format!(
        "SET LOCAL hallkeep.organization = '{id}'; SET LOCAL hallkeep.person = '{}'",
        a.admin.person.as_uuid()
    );
    superuser.execute(AssertSqlSafe(joining)).await.unwrap();
    superuser.execute(AssertSqlSafe(again)).await.unwrap();
    superuser.execute("COMMIT").await.unwrap();
    assert_eq!(text(&mut superuser, held).await, ["0 0 0 0 0 0"]);
    for sql in old {
        assert_eq!(attempt(store, own, sql.clone()).await, wall, "{sql}");
    }
    // Access is not among what comes back by itself.
    let anew = attempt(store, own, sign_in_to_app(&a.admin)).await;
    assert_eq!(anew, refused);
    let access = format!(
        "INSERT INTO access (id, organization_id, app_id, membership_id)
        VALUES (gen_random_uuid(), '{id}', '{}', '{member}')",
        a.app
    );
    assert_eq!(attempt(store, org, access.clone()).await, Ok(1));
    superuser.execute(AssertSqlSafe(access)).await.unwrap();
    let anew = attempt(store, own, sign_in_to_app(&a.admin)).await;
    assert_eq!(anew, Ok(1));
}

/// Another sign-in to the app that the member is signed in to.
fn sign_in_to_app(member: &Member) -> String {
    format!(
        "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id, issuer_id,
            auth_time, methods)
        SELECT gen_random_uuid(), organization_id, app_id, membership_id, person_id, issuer_id,
            now(), methods
        FROM app_sessions WHERE id = '{}'",
        member.app_session
    )
}

fn add_code(member: &Member) -> String {
    format!(
        "INSERT INTO auth_codes (hash, organization_id, person_id, app_id, app_session_id,
            redirect_address, scopes, expires_at)
        SELECT pg_catalog.sha256('new'), organization_id, person_id, app_id, id, 'https://app.example.com',
            '{{openid}}', now() + interval '1 minute'
        FROM app_sessions WHERE id = '{}'",
        member.app_session
    )
}

fn add_front_session(member: &Member) -> String {
    format!(
        "INSERT INTO front_sessions (cookie_hash, organization_id, person_id, app_id,
            app_session_id, host, expires_at)
        SELECT pg_catalog.sha256('new'), organization_id, person_id, app_id, id, 'app.example.com',
            now() + interval '1 day'
        FROM app_sessions WHERE id = '{}'",
        member.app_session
    )
}

fn add_token(member: &Member) -> String {
    format!(
        "INSERT INTO refresh_tokens (hash, organization_id, person_id, app_id, app_session_id,
            scopes, expires_at)
        SELECT pg_catalog.sha256('new'), organization_id, person_id, app_id, id, '{{openid}}',
            now() + interval '1 day'
        FROM app_sessions WHERE id = '{}'",
        member.app_session
    )
}

/// Of ending something and adding to it at once, one waits for the other, or what was added is worth
/// nothing.
#[tokio::test]
async fn what_is_being_ended_is_given_nothing_meanwhile() {
    let fixture = Fixture::create().await;
    // It waits for the end for as long as the test takes to see it wait.
    let (a, store) = (&fixture.a, &patient(&fixture.store));
    let org = organization(a.organization);
    let me = person(a.member.person);
    let give = format!(
        "INSERT INTO membership_roles (organization_id, membership_id, role_id)
        VALUES ('{}', '{}', '{}')",
        a.organization, a.member.membership, a.roles.admin
    );
    let membership = format!(
        "memberships SET ended_at = now() WHERE id = '{}'",
        a.member.membership
    );
    let app_session = format!(
        "app_sessions SET ended_at = now() WHERE id = '{}'",
        a.member.app_session
    );
    let agent = "agents SET ended_at = now()".to_owned();
    for (end, scope, add) in [
        (&membership, org, give),
        (&membership, me, sign_in_to_app(&a.member)),
        (&membership, me, add_code(&a.member)),
        (&membership, me, add_token(&a.member)),
        (&membership, me, add_front_session(&a.member)),
        (&app_session, me, add_code(&a.member)),
        (&app_session, me, add_token(&a.member)),
        (&app_session, me, add_front_session(&a.member)),
        (&agent, org, add_key(a)),
    ] {
        assert_eq!(attempt(store, scope, add.clone()).await, Ok(1), "{add}");
        let mut ending = store.begin(org).await.unwrap();
        let sql = format!("UPDATE {end}");
        ending
            .connection()
            .execute(AssertSqlSafe(sql))
            .await
            .unwrap();
        let done = Cell::new(false);
        let adding = async {
            let added = attempt(store, scope, add.clone()).await;
            done.set(true);
            added
        };
        let (added, ()) = tokio::join!(adding, async {
            // Until what is added waits for the end, or is done without waiting for it.
            fixture.database.until_waiting(1, || done.get()).await;
            ending.commit().await.unwrap();
        });
        let mut superuser = fixture.database.superuser().await;
        // Nobody who takes access away waits for a sign-in to it that is in use. What is added to one
        // in that moment is worth nothing, because the sign-in is over.
        let is_over = "SELECT sign_in_is_over(s)::text FROM app_sessions s WHERE s.id = ";
        let is_over = text(
            &mut superuser,
            format!("{is_over}'{}'", a.member.app_session),
        )
        .await;
        let expected = if end == &membership && add.contains("app_session_id") {
            assert_eq!(is_over, ["true"], "{add}");
            Ok(1)
        } else {
            Err(TRIGGER.to_owned())
        };
        assert_eq!(added, expected, "{add}");

        // As it was, for the next one.
        let undo = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = NULL; UPDATE app_sessions SET ended_at = NULL;
            UPDATE agents SET ended_at = NULL;
            INSERT INTO group_members (organization_id, group_id, membership_id)
                VALUES ('{}', '{}', '{}') ON CONFLICT DO NOTHING;
            UPDATE admissions SET ended_at = NULL",
            a.organization, a.group, a.member.membership
        );
        superuser.execute(AssertSqlSafe(undo)).await.unwrap();
    }
}

fn add_key(side: &Side) -> String {
    format!(
        "INSERT INTO keys (id, organization_id, agent_id, hash, expires_at)
        VALUES (gen_random_uuid(), '{}', '{}', pg_catalog.sha256('new'), now() + interval '1 day')",
        side.organization, side.agent
    )
}

#[tokio::test]
async fn an_agent_that_ended_is_given_no_key() {
    let fixture = Fixture::create().await;
    let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
    let mut superuser = fixture.database.superuser().await;
    let end = format!(
        "UPDATE agents SET ended_at = now() WHERE id = '{}'",
        a.agent
    );
    superuser.execute(AssertSqlSafe(end)).await.unwrap();
    let answer = attempt(store, organization(a.organization), add_key(a)).await;
    assert_eq!(answer, Err(TRIGGER.to_owned()));
    let answer = attempt(store, organization(b.organization), add_key(b)).await;
    assert_eq!(answer, Ok(1));
}

#[tokio::test]
async fn work_that_is_done_is_forgotten_and_can_be_removed() {
    let fixture = Fixture::create().await;
    let store = &fixture.store;
    let (jobs, upkeep) = (system(System::Jobs), system(System::Upkeep));
    let mut superuser = fixture.database.superuser().await;
    let secret = r#"UPDATE jobs SET data = '{"code": "123456"}', sealed = 'sealed'"#;
    superuser.execute(secret).await.unwrap();
    let remove = "DELETE FROM jobs";
    assert_eq!(attempt(store, upkeep, remove.into()).await, Ok(0));

    let mut tx = store.begin(jobs).await.unwrap();
    let done = "UPDATE jobs SET done_at = now() WHERE organization_id IS NULL";
    let done = tx.connection().execute(done).await.unwrap().rows_affected();
    assert!(done > 0);
    tx.commit().await.unwrap();
    // Nor is it written down again.
    let again =
        "UPDATE jobs SET data = '{\"code\": \"123456\"}', sealed = 'x' WHERE done_at IS NOT NULL";
    superuser.execute(again).await.unwrap();
    let kept = "SELECT DISTINCT (done_at IS NULL) || ' ' || data || ' ' || (sealed IS NULL) FROM jobs ORDER BY 1";
    let expected = ["false {} true", r#"true {"code": "123456"} false"#];
    assert_eq!(text(&mut superuser, kept.into()).await, expected);

    assert_eq!(attempt(store, jobs, remove.into()).await, Ok(0));
    assert_eq!(attempt(store, upkeep, remove.into()).await, Ok(done));
}

#[tokio::test]
async fn work_waits_through_the_closing_of_an_app_and_only_once() {
    let fixture = Fixture::create().await;
    let (a, store) = (&fixture.a, &fixture.store);
    let org = organization(a.organization);
    let mut superuser = fixture.database.superuser().await;
    let waiting = "SELECT count(*)::text FROM jobs WHERE kind = 'sign_out'";
    assert_eq!(text(&mut superuser, waiting.into()).await, ["2"]);
    for close in ["DELETE FROM app_organizations", "DELETE FROM apps"] {
        superuser.execute(close).await.unwrap();
        assert_eq!(text(&mut superuser, waiting.into()).await, ["2"], "{close}");
    }

    let queue = format!(
        "INSERT INTO jobs (id, organization_id, kind, key)
        VALUES (gen_random_uuid(), '{}', 'sign_out', 'sign-out-1')",
        a.organization
    );
    let unique = Err("23505".to_owned());
    assert_eq!(attempt(store, org, queue.clone()).await, unique);
    // For a person there is no reading back what waits, and this is how to pass over it.
    let me = person(a.member.person);
    let mail = |key: &str| {
        format!(
            "INSERT INTO jobs (id, person_id, kind, key)
            VALUES (gen_random_uuid(), '{}', 'recovery_mail', '{key}') ON CONFLICT DO NOTHING",
            a.member.person.as_uuid()
        )
    };
    assert_eq!(attempt(store, me, mail("recovery-1")).await, Ok(0));
    assert_eq!(attempt(store, me, mail("recovery-2")).await, Ok(1));
    superuser
        .execute("UPDATE jobs SET done_at = now()")
        .await
        .unwrap();
    assert_eq!(attempt(store, org, queue).await, Ok(1));
    assert_eq!(attempt(store, me, mail("recovery-1")).await, Ok(1));

    // Mail to somebody who is not a person yet.
    let nobody = "INSERT INTO jobs (id, kind, key) VALUES (gen_random_uuid(), 'sign_up_mail', 'x')";
    let answer = attempt(store, system(System::Jobs), nobody.into()).await;
    assert_eq!(answer, Ok(1));
    for scope in [org, me, system(System::Upkeep)] {
        let answer = attempt(store, scope, nobody.into()).await;
        assert_eq!(answer, Err(WALL.to_owned()));
    }
    // An organization does not see work about a person, not even about its member.
    let about_people = "SELECT FROM jobs WHERE person_id IS NOT NULL";
    assert_eq!(attempt(store, org, about_people.into()).await, Ok(0));
}

/// Keys are checked behind the walls, so what they compare must not cross organizations.
#[tokio::test]
async fn keys_do_not_reach_across_organizations() {
    let database = TestDatabase::create().await;
    open(&database.url()).await;
    let mut superuser = database.superuser().await;

    // Unique in the installation, although an organization owns the row: ids and hashes that
    // Hallkeep makes, which nobody runs into. For `app_organizations_pkey` that takes naming another
    // organization's app and one it is open to, both by their ids.
    //
    // The one name among them is the host of a front check: a proxy asks for a host, and it can
    // lead to one app only. Whoever is told that it is taken knew the host, which is public as any
    // is. An account at Google is one person's at all customers of an app, and only whoever comes by it is told so.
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
        "agent_sign_ins_access_key",
        "agent_sign_ins_code_key",
        "agent_sign_ins_refresh_before_key",
        "agent_sign_ins_refresh_key",
        "app_organizations_pkey",
        "app_sessions_sid_key",
        "auth_codes_pkey",
        "customer_logins_pkey",
        "front_checks_host_key",
        "front_sessions_pkey",
        "invitations_token_hash_key",
        "keys_hash_key",
        "oidc_connections_client_id_key",
        "outside_begun_state_hash_key",
        "outside_editions_pkey",
        "refresh_tokens_pkey",
        "roles_app_id_id_key",
        "taken_accounts_account_key",
    ];
    assert_eq!(unique, expected);

    // A foreign key between two tables that organizations own holds the organization. The exception
    // is a role in an app: the app is the owner's, and `access` is where the member belongs. That
    // the app is open to them is another key of the same table. And where whoever signs up to an app goes: that
    // the app is the organization's is another key of that table too.
    let foreign = text(
        &mut superuser,
        "SELECT c.conname::text FROM pg_constraint c
        JOIN pg_attribute o ON o.attrelid = c.conrelid AND o.attname = 'organization_id'
        JOIN pg_attribute p ON p.attrelid = c.confrelid AND p.attname = 'organization_id'
        WHERE c.contype = 'f' AND NOT o.attnum = ANY (c.conkey) ORDER BY 1"
            .to_owned(),
    )
    .await;
    let expected = [
        "access_app_id_role_id_fkey",
        // The role in an app that an invitation brings, as in `access`.
        "invitations_gives_role_fkey",
        "sign_ups_app_id_into_organization_id_fkey",
        "taken_accounts_login_id_fkey",
    ];
    assert_eq!(foreign, expected);

    // The numbers of a sequence would count what other organizations do. A function with raised
    // rights is a door in the wall, and there are three: two remove entries of the log, and one takes a
    // name out of them.
    let doors = text(
        &mut superuser,
        "SELECT relname::text FROM pg_class
        WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'S'
        UNION ALL SELECT proname::text FROM pg_proc
        WHERE pronamespace = 'hallkeep'::regnamespace AND prosecdef ORDER BY 1"
            .to_owned(),
    )
    .await;
    let three = [
        "forget_in_the_log",
        "purge_audit_log",
        "remove_audit_log_of_ended",
    ];
    assert_eq!(doors, three);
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

    // B's people are B's to let in, and B changes nothing about the app. That it is open to B is
    // the one thing B can end, and not that it is open to its owner.
    assert_eq!(attempt(store, in_b, grant(member)).await, Ok(1));
    let somebody_of_a = attempt(store, in_b, grant(a.member.membership.as_uuid())).await;
    assert_eq!(somebody_of_a, Err(FOREIGN_KEY.to_owned()));
    for sql in [
        format!("UPDATE apps SET title = 'Mine' WHERE id = '{app}'"),
        format!("DELETE FROM apps WHERE id = '{app}'"),
        format!(
            "DELETE FROM app_organizations WHERE app_id = '{app}' AND organization_id = served_organization_id"
        ),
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

/// Neither side opens an app alone: the owner offers it, and only the one it is offered to takes
/// it.
#[tokio::test]
async fn an_app_is_opened_to_another_organization_only_by_an_offer_it_takes() {
    let fixture = Fixture::create().await;
    let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
    let (in_a, in_b) = (organization(a.organization), organization(b.organization));
    let (app, owner, other) = (a.app, a.organization, b.organization);
    let take = format!(
        "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
        VALUES ('{owner}', '{app}', '{other}')"
    );
    let wall = Err(WALL.to_owned());
    assert_eq!(attempt(store, in_b, take.clone()).await, wall);
    let offer = format!(
        "INSERT INTO app_offers
            (organization_id, app_id, served_organization_id, app_title, organization_title)
        VALUES ('{owner}', '{app}', '{other}', 'Wiki', 'Organization a')"
    );
    assert_eq!(attempt(store, in_b, offer.clone()).await, wall);
    let mut superuser = fixture.database.superuser().await;
    superuser.execute(AssertSqlSafe(offer)).await.unwrap();

    let of_a = format!("FROM app_offers WHERE organization_id = '{owner}'");
    assert_eq!(
        attempt(store, in_b, format!("SELECT {of_a}")).await,
        Ok(1),
        "and not what is offered to others"
    );
    let rename = "UPDATE app_offers SET app_title = 'Mine'".to_owned();
    assert_eq!(
        attempt(store, in_b, rename).await,
        Ok(1),
        "only its own offer"
    );
    assert_eq!(attempt(store, in_b, take.clone()).await, Ok(1));
    let elsewhere = take.replace(&format!("'{app}'"), "gen_random_uuid()");
    assert_eq!(attempt(store, in_b, elsewhere).await, wall);
    assert_eq!(
        attempt(store, person(b.member.person), take.clone()).await,
        wall
    );
    assert_eq!(
        attempt(store, in_b, format!("DELETE {of_a}")).await,
        Ok(1),
        "no is an answer too"
    );
    // The owner can take it back.
    assert_eq!(attempt(store, in_a, format!("DELETE {of_a}")).await, Ok(2));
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
    let (id, member, admin) = (a.organization, a.member.membership, a.admin.membership);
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
        ("an agent with a role in an app", org, format!("UPDATE agents SET role_id = '{app_role}'"), FOREIGN_KEY),
        ("an invitation that brings an app that is not open there", org, format!("UPDATE invitations SET gives_app = '{}'", fixture.b.app), FOREIGN_KEY),
        ("an invitation that brings a role of another app", org, format!("UPDATE invitations SET gives_app = '{app}', gives_role = '{}'", fixture.b.app_role), FOREIGN_KEY),
        ("a role inside Hallkeep that Hallkeep does not know", org, format!("INSERT INTO roles (id, organization_id, key, title) VALUES ({new}, '{id}', 'boss', 'Boss')"), CHECK),
        ("one account in an app of two people", org, format!("INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id) SELECT organization_id, app_id, '{admin}', account_id FROM app_accounts"), UNIQUE),
        ("a yes to an account that is nobody's here", org, format!("INSERT INTO provisioning_steps (organization_id, preview_id, place, step, agreed_by, agreed_at) SELECT organization_id, preview_id, 1, step, {new}, now() FROM provisioning_steps"), CHECK),
        ("a second role owner", org, format!("INSERT INTO roles (id, organization_id, key, title) VALUES ({new}, '{id}', 'owner', 'Owner')"), UNIQUE),
        ("an app with neither a secret nor PKCE", org, "UPDATE oidc_connections SET client_secret_hash = NULL, pkce_required = false".into(), CHECK),
        ("an audit log kept for a day", org, "UPDATE organizations SET audit_retention_days = 1".into(), CHECK),
        ("rules without a way to sign in", org, r#"UPDATE organizations SET rules = '{"methods": []}'"#.into(), CHECK),
        ("rules by which everyone is away too long at once", org, r#"UPDATE organizations SET rules = '{"idle_minutes": 0}'"#.into(), CHECK),
        ("rules by which no sign-in lasts", org, r#"UPDATE organizations SET rules = '{"longest_hours": 0}'"#.into(), CHECK),
        ("a name with a slash", org, format!("UPDATE groups SET name = 'a/b' WHERE id = '{group}'"), CHECK),
        ("an address already verified, in other letters", me, format!("INSERT INTO person_emails (id, person_id, address, verified_at) VALUES ({new}, '{myself}', 'ADMIN-A@example.com', now())"), UNIQUE),
        ("a sign-in of which nobody looked whether userinfo was asked", me, "UPDATE app_sessions SET asked_userinfo = true".into(), TRIGGER),
        ("a disabled person enabling themself", me, "UPDATE people SET disabled_at = NULL WHERE disabled_at IS NOT NULL".into(), TRIGGER),
        ("a proof from an outside login that names no organization", me, "INSERT INTO session_proofs (id, session_id, person_id, method, proven_at) SELECT gen_random_uuid(), id, person_id, 'outside_login', now() FROM sessions".into(), CHECK),
        ("another id for a person in an app", me, "INSERT INTO subjects (organization_id, person_id) SELECT organization_id, person_id FROM subjects".into(), UNIQUE),
        ("a passkey taken out of a session", me, "DELETE FROM session_proofs WHERE method <> 'password'".into(), ""),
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
        "UPDATE audit_log_about SET at = now()",
        "TRUNCATE audit_log, audit_log_about",
        "TRUNCATE audit_log_about",
    ] {
        let error = superuser.execute(sql).await.unwrap_err();
        let state = error.as_database_error().unwrap().code().unwrap();
        assert_eq!(state, TRIGGER, "{sql}: {error}");
    }
}

/// Refusal R51. A proof is let in by an outside login that is there, on, as it is set up now, and of the
/// organization that is named. What an older copy writes of a person's own ways in names none, and is let in as
/// before.
#[tokio::test]
async fn a_proof_is_let_in_by_the_login_as_it_is_now() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let me = || person(fixture.shared);
    let into = |method: &str, organization: &str, more: &str, values: &str| {
        format!(
            "INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at{more})
            VALUES (gen_random_uuid(), '{}', '{}', '{method}', {organization}, now(){values})",
            fixture.shared_session.as_uuid(),
            fixture.shared.as_uuid()
        )
    };
    for own in ["passkey", "password", "email_code", "totp", "recovery_code"] {
        let sql = into(own, "NULL", "", "");
        assert_eq!(attempt(store, me(), sql).await, Ok(1), "{own}");
    }
    let by = |of: OrganizationId, id: Uuid, edition: Uuid| {
        let values = format!(", '{id}', '{edition}'");
        let more = ", outside_login_id, outside_edition";
        into("outside_login", &format!("'{of}'"), more, &values)
    };
    let (login, other) = (a.outside, b.outside);
    let good = by(a.organization, login.id.as_uuid(), login.edition);
    assert_eq!(attempt(store, me(), good.clone()).await, Ok(1));
    let wall = Err(WALL.to_owned());
    for (what, sql) in [
        (
            "none",
            into("outside_login", &format!("'{}'", a.organization), "", ""),
        ),
        (
            "one that is not there",
            by(a.organization, Uuid::now_v7(), login.edition),
        ),
        (
            "as it never was",
            by(a.organization, login.id.as_uuid(), Uuid::now_v7()),
        ),
        (
            "that of another",
            by(a.organization, other.id.as_uuid(), other.edition),
        ),
        (
            "their own for another",
            by(b.organization, login.id.as_uuid(), login.edition),
        ),
    ] {
        assert_eq!(attempt(store, me(), sql).await, wall, "{what}");
    }
    let off = "UPDATE outside_logins SET disabled_at = now()";
    fixture.database.run(off).await;
    assert_eq!(attempt(store, me(), good).await, wall);
}

/// Refusal R43. Whoever may write an address may not say that it is somebody's.
#[tokio::test]
async fn only_the_person_says_that_an_address_is_theirs() {
    let fixture = Fixture::create().await;
    let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
    let (id, who) = (a.shared.membership, a.shared.person);
    let write = |set: &str| format!("UPDATE memberships SET {set} WHERE id = '{id}'");
    let is_said = async || {
        let said = "SELECT address_said::text FROM memberships WHERE id =";
        fixture.database.value(format!("{said} '{id}'")).await
    };
    // In other letters it is the same one, and a new name changes nothing.
    fixture
        .database
        .run(write("name = 'Kim', address = 'Shared@example.com'"))
        .await;
    assert_eq!(is_said().await, "true");
    // Another falls to nobody's word, also when whoever writes it says otherwise in the same change.
    fixture
        .database
        .run(write("address = 'other@example.com', address_said = true"))
        .await;
    assert_eq!(is_said().await, "false");
    let say = write("address_said = true");
    let nobody_here = |scope| attempt(store, scope, say.clone());
    let refused = |state: &str| Err(state.to_owned());
    assert_eq!(
        nobody_here(organization(a.organization)).await,
        refused(TRIGGER)
    );
    assert_eq!(nobody_here(person(who)).await, refused(TRIGGER));
    // Another organization does not find it, and in one the person cannot say it for another.
    assert_eq!(nobody_here(organization(b.organization)).await, Ok(0));
    let from_there = joining(b.organization, who);
    assert_eq!(nobody_here(from_there).await, refused(TRIGGER));
    let as_another = joining(a.organization, a.member.person);
    assert_eq!(nobody_here(as_another).await, refused(TRIGGER));
    assert_eq!(nobody_here(joining(a.organization, who)).await, Ok(1));
}

/// Refusal R31. Whatever writes an address here, none can look like another.
#[tokio::test]
async fn an_address_is_kept_in_plain_letters_alone() {
    let fixture = Fixture::create().await;
    let who = fixture.a.member.person.as_uuid();
    let mut superuser = fixture.database.superuser().await;
    for (address, is_kept) in [
        ("sam@xn--xample-2of.com", true),
        ("sam@\u{435}xample.com", false),
        ("s\u{430}m@example.com", false),
    ] {
        for table in ["person_emails", "memberships"] {
            let sql = format!("UPDATE {table} SET address = '{address}' WHERE person_id = '{who}'");
            let done = superuser.execute(sqlx::AssertSqlSafe(sql)).await;
            assert_eq!(done.is_ok(), is_kept, "{table} {address}");
            if let Err(error) = done {
                assert!(error.to_string().contains("address_is_plain"), "{error}");
            }
        }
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
            "UPDATE app_sessions SET ended_at = now() WHERE id = '{}' AND ended_at IS NULL",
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
    let store = open(&owned.url_as(&login)).await;
    // Where the program may use a role of its own, and where it owns the tables itself.
    for fixture in [Fixture::create().await, Fixture::fill(owned, store).await] {
        let (a, b) = (fixture.a.organization, fixture.b.organization);
        let mut superuser = fixture.database.superuser().await;
        let old = format!(
            "UPDATE organizations SET audit_retention_days = 30 WHERE id = '{a}';
            INSERT INTO audit_log (id, organization_id, at, kind, actor, details)
            SELECT gen_random_uuid(), o, now() - make_interval(days => d), 'old', 'system',
                jsonb_build_object('id', o)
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
        // What an entry is about goes with it.
        let about =
            "SELECT count(*)::text FROM audit_log_about a JOIN organizations o ON o.id = a.about";
        assert_eq!(text(&mut superuser, about.to_owned()).await, ["5"]);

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
    // A session that is over by its time stays while a sign-in to an app hangs on it.
    let sql = "DELETE FROM sessions";
    let past = "UPDATE sessions SET expires_at = now() - interval '1 second'
        WHERE id = (SELECT session_id FROM app_sessions WHERE ended_at IS NULL LIMIT 1)";
    let end = "UPDATE app_sessions SET ended_at = now()
        WHERE ended_at IS NULL AND session_id IN (SELECT id FROM sessions WHERE expires_at < now())";
    for (change, goes) in [("SELECT", 0), (past, 0), (end, 1)] {
        superuser.execute(change).await.unwrap();
        let gone = attempt(store, system(System::Upkeep), sql.into()).await;
        assert_eq!(gone, Ok(goes), "{change}");
    }
    let expired = [
        "refresh_tokens",
        "setup_links",
        "recovery_links",
        "passkey_steps",
        "pending_requests",
        "outside_begun",
        "created_once",
        "email_codes",
        "first_steps",
        "front_sessions",
        "plans",
        "access_lost",
        "saml_requests",
        "saml_seen",
        "provisioning_previews",
        "approvals",
    ];
    for table in expired {
        let sql = format!("DELETE FROM {table}");
        assert_eq!(attempt(store, system(System::Upkeep), sql).await, Ok(0));
        // One of them is a second past its end. What became of an approval is told for a week.
        let kept = if table == "approvals" { "7 days" } else { "0" };
        let sql = format!(
            "UPDATE {table} SET expires_at = now() - interval '1 second' - interval '{kept}'
            WHERE ctid = (SELECT min(ctid) FROM {table})"
        );
        superuser.execute(AssertSqlSafe(sql)).await.unwrap();
        let sql = format!("DELETE FROM {table}");
        assert_eq!(attempt(store, system(System::Upkeep), sql).await, Ok(1));
    }

    // A link leads to an approval while it waits, and to none that was handed out without one, as with
    // anything but an invitation.
    let without_a_link = "INSERT INTO approvals
            (id, organization_id, agent_id, key_id, kind, change, seen, request, request_hash, expires_at)
        SELECT gen_random_uuid(), organization_id, agent_id, key_id, kind, change, seen, request,
            sha256(id::text::bytea), expires_at FROM approvals";
    superuser.execute(without_a_link).await.unwrap();
    let counted = async |has: &str| -> u64 {
        let sql = format!("SELECT count(*) FROM approvals WHERE link_hash IS {has}");
        fixture.database.value(&sql).await.parse().unwrap()
    };
    let (linked, without) = (counted("NOT NULL").await, counted("NULL").await);
    assert!(linked > 0 && without > 0, "{linked} {without}");
    let sql = || "SELECT FROM approvals".to_owned();
    let finding = system(System::FindInvitation);
    assert_eq!(attempt(store, finding, sql()).await, Ok(linked));
    let answered = "UPDATE approvals SET answered_at = now(), approved = false, request = NULL, answered_by =
            (SELECT id FROM memberships m WHERE m.organization_id = approvals.organization_id LIMIT 1)
        WHERE link_hash IS NOT NULL";
    superuser.execute(answered).await.unwrap();
    assert_eq!(attempt(store, finding, sql()).await, Ok(0));

    // A link that was made at the machine itself, and no letter's, is nothing that sending letters finds.
    let sql = "UPDATE recovery_links SET sent_at = now() WHERE sent_to IS NOT NULL";
    let own = "UPDATE recovery_links SET job_id = NULL";
    let sent = attempt(store, system(System::Jobs), sql.into()).await;
    assert!(sent.is_ok_and(|rows| rows > 0));
    superuser.execute(own).await.unwrap();
    assert_eq!(
        attempt(store, system(System::Jobs), sql.into()).await,
        Ok(0)
    );

    // These have another name for their end, or another end.
    for (table, over) in [
        ("tries", "kept_until = now() - interval '1 second'"),
        ("second_steps", "created_at = now() - interval '25 hours'"),
    ] {
        let sql = format!("DELETE FROM {table}");
        assert_eq!(
            attempt(store, system(System::Upkeep), sql.clone()).await,
            Ok(0)
        );
        let past =
            format!("UPDATE {table} SET {over} WHERE ctid = (SELECT min(ctid) FROM {table})");
        superuser.execute(AssertSqlSafe(past)).await.unwrap();
        assert_eq!(attempt(store, system(System::Upkeep), sql).await, Ok(1));
    }
    // One that is in use stays, however old.
    let old = "UPDATE second_steps SET created_at = '2026-01-01', confirmed_at = now()";
    superuser.execute(old).await.unwrap();
    let sql = "DELETE FROM second_steps".to_owned();
    assert_eq!(attempt(store, system(System::Upkeep), sql).await, Ok(0));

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

/// A second use of a code has to be recognised for as long as something that came from it works.
#[tokio::test]
async fn a_code_is_kept_until_its_tokens_have_ended() {
    let fixture = Fixture::create().await;
    let session = fixture.a.member.app_session;
    let mut superuser = fixture.database.superuser().await;
    let upkeep = async || {
        let sql = "DELETE FROM auth_codes".to_owned();
        attempt(&fixture.store, system(System::Upkeep), sql).await
    };
    let of_session = format!("WHERE app_session_id = '{session}'");
    for (change, goes) in [
        (
            "auth_codes SET used_at = now(), expires_at = now() - interval '59 minutes'",
            0,
        ),
        ("refresh_tokens SET used_at = now()", 0),
        (
            "auth_codes SET expires_at = now() - interval '61 minutes'",
            0,
        ),
        ("refresh_tokens SET revoked_at = now()", 1),
    ] {
        let sql = format!("UPDATE {change} {of_session}");
        superuser.execute(AssertSqlSafe(sql)).await.unwrap();
        assert_eq!(upkeep().await, Ok(goes), "{change}");
    }
    let other = "UPDATE auth_codes SET expires_at = now() - interval '61 minutes'
            WHERE expires_at > now();
        UPDATE refresh_tokens SET expires_at = now()";
    superuser.execute(other).await.unwrap();
    let all = text(
        &mut superuser,
        "SELECT count(*)::text FROM auth_codes".into(),
    )
    .await;
    assert_eq!(
        upkeep().await.map(|gone| gone.to_string()),
        Ok(all[0].clone())
    );
}
