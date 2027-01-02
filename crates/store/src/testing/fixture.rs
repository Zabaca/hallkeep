use hallkeep_core::{
    AgentId, AppId, AppSessionId, GroupId, IssuerId, JustShown, Means, MeansVersion, MembershipId,
    OrganizationId, OutsideLogin, OutsideLoginId, PersonId, RoleId, SessionId, Work,
};
use serde_json::Value;
use sqlx::postgres::PgArguments;
#[cfg(test)]
use sqlx::postgres::PgPool;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, PgConnection, Postgres};
use uuid::Uuid;

use super::TestDatabase;
use crate::Store;
use crate::error::Result;

/// Two organizations with a row of everything in each, which the tests for the walls count on.
///
/// `shared` belongs to both. Everyone else belongs to one. Each app serves only the organization
/// that owns it, until [`Fixture::open_app`].
pub struct Fixture {
    // First, because it is dropped first: Postgres then closes the connections of the store.
    pub database: TestDatabase,
    pub store: Store,
    pub issuer: IssuerId,
    pub a: Side,
    pub b: Side,
    pub shared: PersonId,
    pub shared_session: SessionId,
}

/// One organization of the fixture.
pub struct Side {
    pub organization: OrganizationId,
    pub roles: Roles,
    /// Has the role admin, and access to the app given directly.
    pub admin: Member,
    /// Has the role member, and access to the app through the group.
    pub member: Member,
    /// The place here of the person who belongs to both. Otherwise like `member`.
    pub shared: Member,
    /// Was like `member`, and ended, which took the role and the group.
    pub ended: Member,
    pub group: GroupId,
    pub app: AppId,
    /// The role in the app that everyone with access has.
    pub app_role: RoleId,
    /// Has the role admin, and one key.
    pub agent: AgentId,
    /// By which `shared` came in once.
    pub outside: OutsideLogin,
}

/// The roles inside Hallkeep.
pub struct Roles {
    pub owner: RoleId,
    pub admin: RoleId,
    pub helper: RoleId,
    pub auditor: RoleId,
    pub member: RoleId,
}

pub struct Member {
    pub person: PersonId,
    pub membership: MembershipId,
    pub session: SessionId,
    /// Their sign-in to this organization's app.
    pub app_session: AppSessionId,
    /// The hash of an unused code for that app session.
    pub code: [u8; 32],
}

impl Fixture {
    pub async fn create() -> Self {
        let database = TestDatabase::ready().await;
        let store = super::open(&database.url()).await;
        Self::fill(database, store.with_mail(true)).await
    }

    /// How many rows of a table were read until now, from end to end or by an index.
    #[cfg(test)]
    pub(crate) async fn rows_read(&mut self, table: &str) -> usize {
        self.close_all().await;
        let read = format!(
            "SELECT coalesce(seq_tup_read, 0) + coalesce(idx_tup_fetch, 0)
            FROM pg_stat_user_tables WHERE relname = '{table}'"
        );
        let read = self.database.value(read).await;
        self.store = super::open(&self.database.url()).await;
        read.parse().expect("a number")
    }

    /// How much was read until now of all tables together: the rows of those that were read from end to
    /// end, what was found in an index, and how often one was searched.
    #[cfg(test)]
    pub(crate) async fn all_read(&mut self) -> usize {
        self.all_read_of("%").await
    }

    /// Has a membership show an address that its person has said to be theirs, as if they had joined with it.
    /// Written by anybody else, it would not count as said.
    #[cfg(test)]
    pub(crate) async fn joined_with(&self, member: MembershipId, address: &str) {
        let shown = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET address = '{address}', address_said = true WHERE id = '{member}'"
        );
        self.database.run(shown).await;
    }

    /// The same of one table.
    #[cfg(test)]
    pub(crate) async fn all_read_of(&mut self, table: &str) -> usize {
        self.close_all().await;
        let read = format!(
            "SELECT (SELECT sum(seq_tup_read) FROM pg_stat_user_tables WHERE relname LIKE '{table}')
            + (SELECT sum(idx_scan + idx_tup_read) FROM pg_stat_user_indexes WHERE relname LIKE '{table}')"
        );
        let read = self.database.value(read).await;
        self.store = super::open(&self.database.url()).await;
        read.parse().expect("a number")
    }

    /// Has Postgres end every connection, because only then what it read is sure to be counted.
    #[cfg(test)]
    async fn close_all(&self) {
        let lanes = [
            &self.store.judging,
            &self.store.reading,
            &self.store.changing,
        ];
        let lanes = lanes.map(|lane| &lane.pool).into_iter();
        let pools: Vec<_> = lanes
            .chain([&self.store.pool, self.database.pool()])
            .collect();
        super::until("nothing is under way", async || {
            let is_at_rest = |pool: &&PgPool| pool.num_idle() == pool.size() as usize;
            pools.iter().all(is_at_rest)
        })
        .await;
        let others = "FROM pg_stat_activity WHERE datname = current_database()
            AND backend_type = 'client backend' AND pid <> pg_backend_pid()";
        let end = format!("SELECT pg_terminate_backend(pid) {others}");
        self.database.run(end).await;
        super::until("the connections are gone", async || {
            let left = format!("SELECT count(*) {others}");
            self.database.value(left).await == "0"
        })
        .await;
        for pool in pools {
            pool.close().await;
        }
    }

    /// Postgres counts no table by itself from here on. Where a test takes long, it would do so in the
    /// middle, and find other ways than the next time.
    #[cfg(test)]
    async fn stop_counting(&self) {
        let by_itself = "DO $$ DECLARE t text; BEGIN
            FOR t IN SELECT tablename FROM pg_tables WHERE schemaname = 'hallkeep' LOOP
                EXECUTE format('ALTER TABLE hallkeep.%I SET (autovacuum_enabled = off)', t);
            END LOOP; END $$";
        self.database.run(by_itself).await;
    }

    /// Puts so many more rows into every table, each like one that is there.
    #[cfg(test)]
    pub(crate) async fn fill_all(&self, many: u32) {
        self.stop_counting().await;
        self.database.run(include_str!("fill.sql")).await;
        self.database.run(format!("CALL public.fill({many})")).await;
    }

    /// So many more people in the group, each of whom has opened so many more apps of the organization, which
    /// the group gives. `public.many` has the people and `public.opened` the apps.
    #[cfg(test)]
    pub(crate) async fn many_open_many(&self, people: usize, apps: usize) {
        let (own, group) = (self.a.organization, self.a.group.as_uuid());
        let many = format!(
            "SET session_replication_role = replica;
            CREATE TABLE public.many AS SELECT n, gen_random_uuid() AS member,
                gen_random_uuid() AS person FROM generate_series(1, {people}) n;
            CREATE TABLE public.opened AS SELECT n, gen_random_uuid() AS app
                FROM generate_series(1, {apps}) n;
            INSERT INTO people (id, name) SELECT person, 'Many' FROM public.many;
            INSERT INTO memberships (id, organization_id, person_id, name, address)
                SELECT member, '{own}', person, 'Many', 'many@example.com' FROM public.many;
            INSERT INTO group_members (organization_id, group_id, membership_id)
                SELECT '{own}', '{group}', member FROM public.many;
            INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT app, '{own}', '{issuer}', 'app' || n, 'App' FROM public.opened;
            INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                SELECT '{own}', app, '{own}' FROM public.opened;
            INSERT INTO access (id, organization_id, app_id, group_id)
                SELECT gen_random_uuid(), '{own}', app, '{group}' FROM public.opened;
            INSERT INTO admissions (id, organization_id, app_id, membership_id, person_id, ground)
                SELECT gen_random_uuid(), '{own}', app, member, person, ground(app, '{own}')
                FROM public.opened, public.many",
            issuer = self.issuer.as_uuid(),
        );
        self.database.run(many).await;
    }

    /// Makes Postgres believe that it counted so many rows on so many pages, in each table and index. It
    /// goes by that until it counts again, however many there are.
    ///
    /// Use rows that are still open for this. Postgres strikes an entry from an index once it has found that
    /// its row is gone, and a loop over such rows is quick the second time. It cannot while an older
    /// transaction is open in any database of the server, and with other tests beside it one often is: so
    /// such a test can be green here each time, and red in CI each time.
    #[cfg(test)]
    pub(crate) async fn count_as(&self, rows: u32, pages: u32, of_indexes: u32) {
        self.stop_counting().await;
        let counted = format!(
            "SELECT pg_restore_relation_stats('schemaname', n.nspname::text, 'relname', c.relname::text,
                'relpages', CASE c.relkind WHEN 'i' THEN {of_indexes} ELSE {pages} END, 'reltuples', {rows}::real)
            FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = 'hallkeep' AND c.relkind IN ('r', 'i')"
        );
        self.database.run(counted).await;
    }

    /// The same in a database that is already set up.
    pub async fn fill(database: TestDatabase, store: Store) -> Self {
        let mut db = database.superuser().await;
        let issuer = IssuerId::new();
        insert(
            &mut db,
            sqlx::query("INSERT INTO issuers (id, origin, passkey_domain) VALUES ($1, 'https://login.example.com', 'login.example.com')")
                .bind(issuer.as_uuid()),
        )
        .await;
        insert(
            &mut db,
            sqlx::query("INSERT INTO signing_keys (id, issuer_id, algorithm, state, since, public_key, private_key) VALUES ($1, $2, 'RS256', 'active', now(), '{}', 'sealed')")
                .bind(Uuid::now_v7())
                .bind(issuer.as_uuid()),
        )
        .await;
        insert(
            &mut db,
            sqlx::query("INSERT INTO key_ring_checks (id, sealed) VALUES ($1, 'sealed')")
                .bind(Uuid::now_v7()),
        )
        .await;
        insert(
            &mut db,
            sqlx::query("INSERT INTO audit_log (id, kind, actor) VALUES ($1, 'started', 'system')")
                .bind(Uuid::now_v7()),
        )
        .await;

        insert(
            &mut db,
            sqlx::query("INSERT INTO setup_links (token_hash, expires_at) VALUES ($1, now() + interval '1 hour')")
                .bind(hash().to_vec()),
        )
        .await;
        insert(
            &mut db,
            sqlx::query("INSERT INTO passkey_steps (id, browser_hash, data, expires_at) VALUES ($1, $2, '{}', now() + interval '5 minutes')")
                .bind(Uuid::now_v7())
                .bind(hash().to_vec()),
        )
        .await;
        insert(
            &mut db,
            sqlx::query("INSERT INTO pending_requests (id, browser_hash, continue_at, expires_at) VALUES ($1, $2, '/continue', now() + interval '1 hour')")
                .bind(Uuid::now_v7())
                .bind(hash().to_vec()),
        )
        .await;

        insert(
            &mut db,
            sqlx::query("INSERT INTO tries (kind, what, kept_until) VALUES ('person', $1, now() + interval '1 day')")
                .bind(hash().to_vec()),
        )
        .await;

        insert(
            &mut db,
            sqlx::query("INSERT INTO silent_lines (line, since, next_at, new_at) VALUES ('elsewhere', now(), now(), now())"),
        )
        .await;

        insert(
            &mut db,
            sqlx::query("INSERT INTO last_turns (tried, came_from, turn) VALUES (0, $1, 1)")
                .bind(hash().to_vec()),
        )
        .await;

        insert(
            &mut db,
            sqlx::query("INSERT INTO removed_apps (app_id) VALUES ($1)").bind(Uuid::now_v7()),
        )
        .await;

        let (shared, shared_session) = person(&mut db, "shared").await;
        let a = side(&mut db, "a", issuer, shared, shared_session).await;
        let b = side(&mut db, "b", issuer, shared, shared_session).await;
        // As if two of a had made them by signing up to a's app, so that each has something that the other may not see.
        // The letters of both are counted for that, see `was_made_by_no_sign_up`.
        for (made, by) in [(&a, &a.member), (&b, &a.admin)] {
            let sql = "INSERT INTO customers_by_sign_up (organization_id, counts_for, app_id, person_id, address_hash)
                VALUES ($1, $2, $2, $3, sha256($1::text::bytea))";
            let sql = sqlx::query(sql).bind(made.organization.as_uuid());
            let sql = sql.bind(a.app.as_uuid()).bind(by.person.as_uuid());
            insert(&mut db, sql).await;
        }
        database.keep(db).await;
        Self {
            store,
            issuer,
            a,
            b,
            shared,
            shared_session,
            database,
        }
    }

    /// Writes down of whoever was made to leave by a statement alone that they had the role member, as the store does
    /// of everybody who leaves. Without it nobody can tell what they were.
    pub async fn write_who_left(&self) {
        let sql = "INSERT INTO audit_log (id, organization_id, kind, actor, details)
            SELECT gen_random_uuid(), m.organization_id, 'membership_ended', 'system', jsonb_build_object(
                'member', jsonb_build_object('id', m.id, 'name', m.name), 'roles', '[\"member\"]'::jsonb)
            FROM memberships m WHERE m.ended_at IS NOT NULL AND NOT EXISTS (SELECT FROM audit_log l
                WHERE l.kind = 'membership_ended' AND l.details -> 'member' ->> 'id' = m.id::text)";
        self.database.run(sql).await;
    }

    /// Has the organizations send as many letters as any that nobody made by signing up.
    pub async fn was_made_by_no_sign_up(&self) {
        self.database.run("DELETE FROM customers_by_sign_up").await;
    }

    /// For a test of what agents do once they may.
    pub async fn agents_need_no_approval(&self) {
        let off = "UPDATE organizations SET agents_need_approval = false";
        self.database.run(off).await;
    }

    /// Does the work that writes down which sign-ins to apps are over, as the program does soon after
    /// something was taken away, and leaves all other work.
    pub async fn write_ends(&self) {
        let mut db = self.database.superuser().await;
        let jobs: Vec<(Uuid, Option<Uuid>, Option<Uuid>, Value)> = sqlx::query_as(
            "SELECT id, organization_id, person_id, data || jsonb_build_object('kind', kind)
            FROM jobs WHERE kind LIKE 'end\\_sign\\_ins%' AND done_at IS NULL",
        )
        .fetch_all(&mut db)
        .await
        .expect("the jobs are there");
        for (id, organization, person, work) in jobs {
            let done = "UPDATE jobs SET done_at = now() WHERE id = $1";
            insert(&mut db, sqlx::query(done).bind(id)).await;
            let done = match serde_json::from_value(work).expect("the work can be read") {
                Work::EndSignInsToApp { app, told } => {
                    let organization = OrganizationId::from_uuid(organization.expect("whose"));
                    let end = self
                        .store
                        .end_sign_ins_to_app(organization, app, told.as_ref());
                    end.await
                }
                Work::EndSignInsOfSession { session } => {
                    let person = PersonId::from_uuid(person.expect("whose"));
                    let session = SessionId::from_uuid(session);
                    self.store.end_sign_ins_of_session(person, session).await
                }
                other => panic!("this ends no sign-ins: {other:?}"),
            };
            done.expect("the ends are written");
        }
        self.database.keep(db).await;
    }

    /// Whose address this is, without the number that a sign-in goes by.
    pub async fn person_at(&self, address: &str) -> Result<Option<PersonId>> {
        let found = self.store.person_at(address).await?;
        Ok(found.map(|(person, _)| person))
    }

    /// Something that this person shows now, so with the number that is read with it.
    pub async fn shown<T>(&self, person: PersonId, what: T) -> JustShown<T> {
        let sql = "SELECT means_version FROM people WHERE id = $1";
        let mut db = self.database.superuser().await;
        let version = sqlx::query_scalar(sql).bind(person.as_uuid());
        let version = version.fetch_one(&mut db).await.expect("they are there");
        self.database.keep(db).await;
        JustShown::new(what, MeansVersion::from_i64(version))
    }

    /// Opens an app of `owner` to `served`, whose members have no access yet.
    pub async fn open_app(&self, app: AppId, owner: OrganizationId, served: OrganizationId) {
        let mut db = self.database.superuser().await;
        serve(&mut db, app, owner, served).await;
        self.database.keep(db).await;
    }
}

async fn insert(db: &mut PgConnection, query: Query<'_, Postgres, PgArguments>) {
    query.execute(db).await.expect("the fixture's row fits");
}

/// Something that looks like a hash and is not used twice.
fn hash() -> [u8; 32] {
    let mut hash = [0; 32];
    for (at, byte) in hash
        .iter_mut()
        .zip(Uuid::now_v7().as_bytes().iter().cycle())
    {
        *at = *byte;
    }
    hash
}

async fn person(db: &mut PgConnection, name: &str) -> (PersonId, SessionId) {
    let (person, session) = (PersonId::new(), SessionId::new());
    let id = person.as_uuid();
    insert(
        db,
        sqlx::query("INSERT INTO people (id, name) VALUES ($1, $2)")
            .bind(id)
            .bind(name),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO person_emails (id, person_id, address, verified_at) VALUES ($1, $2, $3, now())")
            .bind(Uuid::now_v7())
            .bind(id)
            .bind(format!("{name}@example.com")),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name) VALUES ($1, $2, 'login.example.com', $3, '{}', 'laptop')")
            .bind(Uuid::now_v7())
            .bind(id)
            .bind(hash().to_vec()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO passwords (person_id, hash) VALUES ($1, 'not a hash')").bind(id),
    )
    .await;
    insert(
        db,
        sqlx::query(
            "INSERT INTO second_steps (id, person_id, kind, sealed) VALUES ($1, $2, 'totp', 'sealed')",
        )
        .bind(Uuid::now_v7())
        .bind(id),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO sessions (id, person_id, cookie_hash, expires_at) VALUES ($1, $2, $3, now() + interval '1 day')")
            .bind(session.as_uuid())
            .bind(id)
            .bind(hash().to_vec()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO session_proofs (id, session_id, person_id, method, proven_at) VALUES ($1, $2, $3, 'passkey', now())")
            .bind(Uuid::now_v7())
            .bind(session.as_uuid())
            .bind(id),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO jobs (id, person_id, kind, key) VALUES ($1, $2, 'recovery_mail', 'recovery-1')")
            .bind(Uuid::now_v7())
            .bind(id),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO recovery_links (token_hash, person_id, sent_to, job_id, expires_at) VALUES ($1, $2, $3, gen_random_uuid(), now() + interval '1 hour')")
            .bind(hash().to_vec())
            .bind(id)
            .bind(format!("{name}@example.com")),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO email_codes (id, browser_hash, person_id, address, purpose, sealed, expires_at) VALUES ($1, $2, $3, $4, 'sign_in', 'sealed', now() + interval '10 minutes')")
            .bind(Uuid::now_v7())
            .bind(hash().to_vec())
            .bind(id)
            .bind(format!("{name}@example.com")),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO first_steps (id, browser_hash, person_id, method, proven_at, expires_at) VALUES ($1, $2, $3, 'password', now(), now() + interval '10 minutes')")
            .bind(Uuid::now_v7())
            .bind(hash().to_vec())
            .bind(id),
    )
    .await;
    (person, session)
}

async fn serve(db: &mut PgConnection, app: AppId, owner: OrganizationId, served: OrganizationId) {
    insert(
        db,
        sqlx::query("INSERT INTO app_organizations (organization_id, app_id, served_organization_id) VALUES ($1, $2, $3)")
            .bind(owner.as_uuid())
            .bind(app.as_uuid())
            .bind(served.as_uuid()),
    )
    .await;
}

async fn role(
    db: &mut PgConnection,
    organization: OrganizationId,
    app: Option<AppId>,
    key: &str,
) -> RoleId {
    let role = RoleId::new();
    insert(
        db,
        sqlx::query("INSERT INTO roles (id, organization_id, app_id, key, title) VALUES ($1, $2, $3, $4, $4)")
            .bind(role.as_uuid())
            .bind(organization.as_uuid())
            .bind(app.map(AppId::as_uuid))
            .bind(key),
    )
    .await;
    role
}

async fn side(
    db: &mut PgConnection,
    name: &str,
    issuer: IssuerId,
    shared: PersonId,
    shared_session: SessionId,
) -> Side {
    let organization = OrganizationId::new();
    let id = organization.as_uuid();
    insert(
        db,
        sqlx::query("INSERT INTO organizations (id, name, title) VALUES ($1, $2, $3)")
            .bind(id)
            .bind(format!("org-{name}"))
            .bind(format!("Organization {name}")),
    )
    .await;
    let roles = Roles {
        owner: role(db, organization, None, "owner").await,
        admin: role(db, organization, None, "admin").await,
        helper: role(db, organization, None, "helper").await,
        auditor: role(db, organization, None, "auditor").await,
        member: role(db, organization, None, "member").await,
    };

    let group = GroupId::new();
    insert(
        db,
        sqlx::query("INSERT INTO groups (id, organization_id, name, title, external_id) VALUES ($1, $2, 'staff', 'Staff', 'staff-1')")
            .bind(group.as_uuid())
            .bind(id),
    )
    .await;
    let app = AppId::new();
    insert(
        db,
        sqlx::query("INSERT INTO apps (id, organization_id, issuer_id, name, title) VALUES ($1, $2, $3, 'wiki', 'Wiki')")
            .bind(app.as_uuid())
            .bind(id)
            .bind(issuer.as_uuid()),
    )
    .await;
    serve(db, app, organization, organization).await;
    // Off, and into an organization that was not made for it, so it takes nobody.
    insert(
        db,
        sqlx::query("INSERT INTO sign_ups (organization_id, app_id, into_organization_id) VALUES ($1, $2, $1)")
            .bind(organization.as_uuid())
            .bind(app.as_uuid()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO oidc_connections (organization_id, app_id, client_id, client_secret_hash, redirect_addresses) VALUES ($1, $2, $3, $4, '{https://wiki.example.com/callback}')")
            .bind(id)
            .bind(app.as_uuid())
            .bind(Uuid::now_v7().simple().to_string())
            .bind(hash().to_vec()),
    )
    .await;
    let app_role = role(db, organization, Some(app), "editor").await;

    let place = Place {
        organization,
        app,
        issuer,
    };
    let (person_admin, session) = person(db, &format!("admin-{name}")).await;
    let admin = member(db, &place, person_admin, session, roles.admin, "admin").await;
    let (person_member, session) = person(db, &format!("member-{name}")).await;
    let ordinary = member(db, &place, person_member, session, roles.member, "member").await;
    let shared = member(db, &place, shared, shared_session, roles.member, "shared").await;
    let (person_ended, session) = person(db, &format!("ended-{name}")).await;
    let ended = member(db, &place, person_ended, session, roles.member, "ended").await;
    for joined in [&ordinary, &shared, &ended] {
        insert(
            db,
            sqlx::query("INSERT INTO group_members (organization_id, group_id, membership_id) VALUES ($1, $2, $3)")
                .bind(id)
                .bind(group.as_uuid())
                .bind(joined.membership.as_uuid()),
        )
        .await;
    }
    for (membership, group) in [
        (Some(admin.membership.as_uuid()), None),
        (None, Some(group.as_uuid())),
    ] {
        insert(
            db,
            sqlx::query("INSERT INTO access (id, organization_id, app_id, role_id, membership_id, group_id) VALUES ($1, $2, $3, $4, $5, $6)")
                .bind(Uuid::now_v7())
                .bind(id)
                .bind(app.as_uuid())
                .bind(app_role.as_uuid())
                .bind(membership)
                .bind(group),
        )
        .await;
    }
    for one in [&admin, &ordinary, &shared, &ended] {
        sign_in(db, &place, one).await;
    }
    // They asked for what they have, so that these are there and change nothing.
    for one in [&admin, &ordinary, &shared, &ended] {
        for sql in [
            "INSERT INTO asked_access (person_id, app_id, id, app_title, created_at, expires_at) SELECT person_id, $2, gen_random_uuid(), 'Wiki', now(), now() + interval '37 days' FROM memberships WHERE id = $1",
            "INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, created_at, expires_at) SELECT gen_random_uuid(), organization_id, $2, id, person_id, now(), now() + interval '30 days' FROM memberships WHERE id = $1",
            "INSERT INTO last_chosen (person_id, app_id, chosen) SELECT person_id, $2, organization_id FROM memberships WHERE id = $1",
        ] {
            let sql = sqlx::query(sql).bind(one.membership.as_uuid());
            insert(db, sql.bind(app.as_uuid())).await;
        }
    }
    let left = Uuid::now_v7();
    // With what the job does that this queues.
    for sql in [
        "UPDATE memberships SET ended_at = now() WHERE id = $1",
        "UPDATE app_sessions SET ended_at = now() WHERE membership_id = $1",
        "DELETE FROM jobs WHERE kind = 'end_sign_ins_to_app' AND $1::uuid IS NOT NULL",
    ] {
        insert(db, sqlx::query(sql).bind(ended.membership.as_uuid())).await;
    }

    for sql in [
        "INSERT INTO departures (id, organization_id, membership_id, at, report) VALUES ($1, $2, $3, now(), '{}')",
        "INSERT INTO departure_apps (organization_id, departure_id, app_id) VALUES ($2, $3, $1)",
    ] {
        let of = if sql.contains("_apps") {
            app.as_uuid()
        } else {
            left
        };
        let to = if sql.contains("_apps") {
            left
        } else {
            ended.membership.as_uuid()
        };
        insert(db, sqlx::query(sql).bind(of).bind(id).bind(to)).await;
    }
    let ticked = "INSERT INTO departure_ticks (organization_id, departure_id, line) VALUES ($1, $2, 'file:main.toml')";
    insert(db, sqlx::query(ticked).bind(id).bind(left)).await;

    // Proven by a login of this organization's own, which counts nowhere else.
    let login = OutsideLoginId::new();
    insert(
        db,
        sqlx::query("INSERT INTO outside_logins (id, organization_id, kind, title) VALUES ($1, $2, 'google', 'Google')")
            .bind(login.as_uuid())
            .bind(id),
    )
    .await;
    let edition = "SELECT edition FROM outside_editions WHERE login_id = $1";
    let edition = sqlx::query_scalar(edition)
        .bind(login.as_uuid())
        .fetch_one(&mut *db)
        .await
        .expect("a login has an edition");
    let outside = OutsideLogin::of(organization, login, edition);
    insert(
        db,
        sqlx::query("INSERT INTO session_proofs (id, session_id, person_id, method, organization_id, proven_at, outside_login_id, outside_edition) VALUES ($1, $2, $3, 'outside_login', $4, now(), $5, $6)")
            .bind(Uuid::now_v7())
            .bind(shared_session.as_uuid())
            .bind(shared.person.as_uuid())
            .bind(id)
            .bind(login.as_uuid())
            .bind(edition),
    )
    .await;
    // Seen in an app of this organization.
    for one in [&ordinary, &shared, &admin, &ended] {
        insert(
            db,
            sqlx::query("INSERT INTO session_presence (session_id, person_id, organization_id, last_seen_at, idle_seconds) SELECT id, person_id, $2, last_seen_at, 0 FROM sessions WHERE id = $1")
                .bind(one.session.as_uuid())
                .bind(id),
        )
        .await;
    }
    let invitation = Uuid::now_v7();
    insert(
        db,
        sqlx::query("INSERT INTO invitations (id, organization_id, address, role_id, token_hash, expires_at) VALUES ($1, $2, 'invited@example.com', $3, $4, now() + interval '1 day')")
            .bind(invitation)
            .bind(id)
            .bind(roles.member.as_uuid())
            .bind(hash().to_vec()),
    )
    .await;
    let agent = AgentId::new();
    insert(
        db,
        sqlx::query("INSERT INTO agents (id, organization_id, name, role_id) VALUES ($1, $2, 'ops-agent', $3)")
            .bind(agent.as_uuid())
            .bind(id)
            .bind(roles.admin.as_uuid()),
    )
    .await;
    let key = Uuid::now_v7();
    insert(
        db,
        sqlx::query("INSERT INTO keys (id, organization_id, agent_id, hash, expires_at) VALUES ($1, $2, $3, $4, now() + interval '1 day')")
            .bind(key)
            .bind(id)
            .bind(agent.as_uuid())
            .bind(hash().to_vec()),
    )
    .await;
    // One of everything that the tickets of stage 2 keep. $1 is the organization, $2 the app, $3
    // the agent, $4 its key, $5 the group, $6 the invitation, $7 the member's membership and $8 a
    // hash.
    for sql in [
        "INSERT INTO invitation_groups (organization_id, invitation_id, group_id) VALUES ($1, $6, $5)",
        "INSERT INTO pictures (organization_id, hash, png, width, height) VALUES ($1, sha256($1::text::bytea), $8, 1, 1)",
        "INSERT INTO looks (organization_id, colour, picture) VALUES ($1, '#1a7f64', sha256($1::text::bytea))",
        "INSERT INTO looks (organization_id, app_id, help_address) VALUES ($1, $2, 'https://wiki.example.com/help')",
        "INSERT INTO mail_settings (organization_id, host, port, sender) VALUES ($1, 'mail.example.com', 587, 'login@example.com')",
        // To itself, as in `app_organizations`: what one organization offers another, a test of its
        // own shows.
        "INSERT INTO app_offers (organization_id, app_id, served_organization_id, app_title, organization_title) VALUES ($1, $2, $1, 'Wiki', 'Organization')",
        "INSERT INTO offers_taken_back (organization_id, id, app_id, served_organization_id, app_title, organization_title, created_at) VALUES ($1, gen_random_uuid(), $2, $1, 'Wiki', 'Organization', now())",
        "INSERT INTO front_checks (organization_id, app_id, host, proxy_key_hash) VALUES ($1, $2, right($2::text, 12) || '.example.com', $8)",
        "INSERT INTO kept_hosts (host, kept_for, expires_at) VALUES ('kept-' || right($2::text, 12) || '.example.com', $1, now() + interval '7 days')",
        "INSERT INTO plans (id, organization_id, actor_id, file, seen, changes, expires_at) VALUES (gen_random_uuid(), $1, $3, 'main', '[]', '[]', now() + interval '1 hour')",
        "INSERT INTO managed (organization_id, kind, object_id, file) VALUES ($1, 'app', $2, 'main')",
        "INSERT INTO approvals (id, organization_id, agent_id, key_id, kind, change, seen, request, request_hash, expires_at, link_hash) VALUES (gen_random_uuid(), $1, $3, $4, 'makes_admin', '{\"risks\": [\"makes_admin\"], \"plan\": null, \"events\": [], \"elsewhere\": [], \"lose\": 0, \"losers\": [], \"lately\": 0, \"needs\": \"admin\", \"seen\": \"\"}', '', '', $8, now() + interval '1 day', sha256(gen_random_uuid()::text::bytea))",
        "INSERT INTO access_lost (organization_id, membership_id, expires_at) VALUES ($1, $7, now() + interval '1 day')",
        "INSERT INTO key_apps (organization_id, key_id, app_id) VALUES ($1, $4, $2)",
        "INSERT INTO agent_sign_ins (organization_id, key_id, client_id, redirect_address, code_challenge, code, code_ends_at) VALUES ($1, $4, 'https://agent.example.com/', 'http://127.0.0.1/', repeat('c', 43), $8, now() + interval '1 minute')",
        "INSERT INTO known_files (organization_id, file) VALUES ($1, 'main')",
        "INSERT INTO saml_keys (organization_id, id, signs, has_signed, since, certificate, ends_at, private_key) VALUES ($1, gen_random_uuid(), true, true, now(), 'certificate', now() + interval '5 years', 'sealed')",
        "INSERT INTO outside_secrets (organization_id, login_id, sealed) SELECT $1, id, 'sealed' FROM outside_logins WHERE organization_id = $1",
        "INSERT INTO outside_logins (id, organization_id, kind, title, issuer, sign_in, disabled_at) VALUES (uuidv7(), $1, 'saml', 'Northwind', 'https://sso.example.com/metadata', 'https://sso.example.com/sign-in', now())",
        // One that reads, since a file that an organization was written into is read again.
        "INSERT INTO outside_certificates (organization_id, login_id, key_hash, certificate, ends_at) SELECT $1, id, sha256('key'::bytea), decode('MIIBajCCARCgAwIBAgIUbMDduPz0svlq9B15v2GULz204qQwCgYIKoZIzj0EAwIwGjEYMBYGA1UEAwwPc3NvLmV4YW1wbGUuY29tMCAXDTI2MTIzMDA0MjMyNVoYDzIxMjYxMjA2MDQyMzI1WjAaMRgwFgYDVQQDDA9zc28uZXhhbXBsZS5jb20wWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAAS4YlKyR8liw0cXuYZIA2hUW/wqiEAl8RpiHs6H0f4719P7cbBtuQceHDJmSHjjEddhQOY+z224ew7JDZNRHPI6ozIwMDAdBgNVHQ4EFgQUE1BpvTTTP+tbhv2D1+4n9CS5ruwwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNIADBFAiAegJE+y3AkKYjHcLhQKIsqdaizECrI2uhLDpRBac2vmQIhAPsw3u+q4KfEfiX7ua5wLXw0zu/ZfhSai74uoNIBMCER', 'base64'), now() + interval '5 years' FROM outside_logins WHERE organization_id = $1 AND by_saml",
        "INSERT INTO outside_known_keys (organization_id, key_hash) VALUES ($1, sha256('known'::bytea))",
        "INSERT INTO saml_seen (organization_id, login_id, assertion_hash, expires_at) SELECT $1, id, sha256('assertion'::bytea), now() + interval '6 minutes' FROM outside_logins WHERE organization_id = $1 AND by_saml",
        "INSERT INTO outside_people (id, organization_id, person_id, login_id, issuer, subject, address, connected_at) SELECT gen_random_uuid(), $1, m.person_id, l.id, 'https://accounts.google.com', m.id::text, 'somebody@example.com', now() FROM outside_logins l JOIN memberships m USING (organization_id) WHERE l.organization_id = $1 AND NOT l.by_saml",
        "INSERT INTO outside_begun (id, state_hash, what, organization_id, login_id, version, person_id, sealed, expires_at) SELECT gen_random_uuid(), sha256(m.id::text::bytea), 'try', $1, l.id, l.version, m.person_id, 'sealed', now() + interval '10 minutes' FROM outside_logins l JOIN memberships m USING (organization_id) WHERE l.organization_id = $1 AND NOT l.by_saml",
        "INSERT INTO customer_logins (organization_id, app_id, login_id, kind) SELECT $1, $2, id, kind FROM outside_logins WHERE organization_id = $1 AND NOT by_saml",
        // Taken off, so that it is on no page.
        "INSERT INTO taken_accounts (id, organization_id, person_id, login_id, kind, subject, connected_at, is_off) SELECT gen_random_uuid(), $1, m.person_id, l.id, l.kind, 'taken ' || m.id, now(), true FROM outside_logins l JOIN memberships m USING (organization_id) WHERE l.organization_id = $1 AND NOT l.by_saml",
        "INSERT INTO saml_connections (organization_id, app_id, entity_id, checks_requests, name_format, name_from, signed) VALUES ($1, $2, 'https://wiki.example.com', false, 'email', 'address', 'both')",
        // With the key that signs, which is as if it did not stay.
        "INSERT INTO saml_apps_staying (organization_id, app_id, key_id) SELECT $1, $2, id FROM saml_keys WHERE organization_id = $1",
        "INSERT INTO saml_addresses (organization_id, app_id, entity_id, place, address) VALUES ($1, $2, 'https://wiki.example.com', 1, 'https://wiki.example.com/saml')",
        "INSERT INTO saml_person_ids (organization_id, app_id, membership_id, called) VALUES ($1, $2, $7, 'called before')",
        "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id) SELECT $1, $2, 'https://wiki.example.com', $8, row_number() OVER (ORDER BY id), person_id FROM memberships WHERE organization_id = $1",
        "INSERT INTO saml_app_ids (organization_id, entity_id, app_id, addresses, attributes) VALUES ($1, 'https://wiki.example.com', $2, ARRAY['https://wiki.example.com/saml'], '{}')",
        "INSERT INTO saml_other_accounts (organization_id, entity_id, app_id, other_app_id) VALUES ($1, 'https://before.example.com', $2, $2)",
        "INSERT INTO saml_requests (organization_id, app_id, hash, expires_at) VALUES ($1, $2, $8, now() + interval '1 hour')",
        // Each at a place of its own: whoever has two apps at one place still uses the account there.
        "INSERT INTO provisioning (organization_id, app_id, address, token, ways, closing, puts_right) VALUES ($1, $2, 'https://wiki.example.com/' || $1::uuid, 'sealed', '{}', 'deactivate', false)",
        "INSERT INTO app_accounts (organization_id, app_id, membership_id, account_id) VALUES ($1, $2, $7, 'robin')",
        "INSERT INTO accounts_once_known (organization_id, app_id, membership_id, account_id) VALUES ($1, $2, $7, 'robin before')",
        "INSERT INTO provisioning_previews (organization_id, app_id, id, print, counts) VALUES ($1, $2, $6, $8, '{}')",
        "INSERT INTO provisioning_steps (organization_id, preview_id, place, membership_id, step) VALUES ($1, $6, 0, $7, '{\"kind\": \"not_told\", \"should\": \"have\", \"step\": null}')",
        "INSERT INTO known_elsewhere (organization_id, membership_id, person_id, place, id_there, name_there, was_made) SELECT $1, id, person_id, 'authentik', id::text, name || ' there', false FROM memberships WHERE organization_id = $1",
        "INSERT INTO app_person_ids (organization_id, app_id, person_id, called) SELECT $1, $2, person_id, 'before ' || id FROM memberships WHERE organization_id = $1",
        // Taken back, so that it shuts nothing.
        "INSERT INTO organization_ends (organization_id, ended_at, taken_back_at) VALUES ($1, '2026-01-01', '2026-01-02')",
        "INSERT INTO moves (organization_id, id, print, shown, made_at, expires_at) VALUES ($1, $6, $8, '{}', now(), now() + interval '1 day')",
        "INSERT INTO said_to_be_one (organization_id, app_id, asked, said_at) VALUES ($1, $2, 'https://authentik.example.com', now())",
        "INSERT INTO named_in_files (organization_id, file, membership_id) VALUES ($1, 'main', $7)",
        "INSERT INTO named_in_plans (organization_id, file, membership_id, planned_at) VALUES ($1, 'main', $7, '2026-01-01')",
        "INSERT INTO leaving_dates (organization_id, membership_id, leaves_at, set_by_agent, set_as) VALUES ($1, $7, now() + interval '30 days', $3, 'admin')",
        "INSERT INTO told_to_read (organization_id) VALUES ($1)",
        "INSERT INTO last_told (organization_id, membership_id, app_id, told_at) VALUES ($1, $7, $2, now())",
        "INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address) SELECT $1, id, person_id, $2, told_address($2, address_key) FROM memberships WHERE organization_id = $1",
        "INSERT INTO log_to_read (organization_id, known_since) VALUES ($1, '2026-01-01')",
        "INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title) VALUES ($1, $7, $2, now(), 'wiki', 'Wiki')",
        "INSERT INTO apps_that_worked (organization_id, app_id) VALUES ($1, $2)",
        "INSERT INTO app_access_taken (organization_id, app_id, membership_id) VALUES ($1, $2, $7)",
        "INSERT INTO customer_letters (organization_id, address_mark, at) VALUES ($1, $8, now())",
        "INSERT INTO agreements (organization_id, app_id, person_id, agreed_at, terms_address) SELECT $1, $2, person_id, now(), 'https://wiki.example.com/terms' FROM memberships WHERE organization_id = $1",
        "INSERT INTO domains (organization_id, domain, value, added_at, joins) VALUES ($1, $1::text || '.example', 'hallkeep-domain=1', now(), true)",
        "INSERT INTO app_their_ids (organization_id, app_id, their_id, customer_id) VALUES ($1, $2, 'acct-1', gen_random_uuid())",
        "INSERT INTO not_told (organization_id, app_id, app, job_id, why, since, given_up_at, count) VALUES ($1, gen_random_uuid(), '{\"id\": \"00000000-0000-0000-0000-000000000001\", \"name\": \"gone\", \"title\": \"Gone\"}', gen_random_uuid(), 'It is silent.', now(), 'infinity', 1)",
    ] {
        // Postgres wants to know the type of a parameter that a statement leaves out.
        let sql = format!(
            "WITH given AS (SELECT $1::uuid, $2::uuid, $3::uuid, $4::uuid, $5::uuid, $6::uuid, $7::uuid, $8::bytea) {sql}"
        );
        insert(
            db,
            sqlx::query(AssertSqlSafe(sql))
                .bind(id)
                .bind(app.as_uuid())
                .bind(agent.as_uuid())
                .bind(key)
                .bind(group.as_uuid())
                .bind(invitation)
                .bind(ordinary.membership.as_uuid())
                .bind(hash().to_vec()),
        )
        .await;
    }
    insert(
        db,
        sqlx::query("INSERT INTO created_once (organization_id, actor_id, key, request_hash, created_id, expires_at) VALUES ($1, $2, 'add-wiki', $3, $4, now() + interval '1 day')")
            .bind(id)
            .bind(agent.as_uuid())
            .bind(hash().to_vec())
            .bind(app.as_uuid()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO audit_log (id, organization_id, kind, actor, actor_id, actor_name, details) VALUES ($1, $2, 'app_added', 'person', $3, 'admin', jsonb_build_object('app', jsonb_build_object('id', $1, 'name', 'wiki', 'title', 'Wiki')))")
            .bind(Uuid::now_v7())
            .bind(id)
            .bind(admin.membership.as_uuid()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO jobs (id, organization_id, kind, app_id, key) VALUES ($1, $2, 'sign_out', $3, 'sign-out-1')")
            .bind(Uuid::now_v7())
            .bind(id)
            .bind(app.as_uuid()),
    )
    .await;

    Side {
        organization,
        roles,
        admin,
        member: ordinary,
        shared,
        ended,
        group,
        app,
        app_role,
        agent,
        outside,
    }
}

struct Place {
    organization: OrganizationId,
    app: AppId,
    issuer: IssuerId,
}

async fn member(
    db: &mut PgConnection,
    place: &Place,
    person: PersonId,
    session: SessionId,
    role: RoleId,
    name: &str,
) -> Member {
    let organization = place.organization.as_uuid();
    let membership = MembershipId::new();
    insert(
        db,
        sqlx::query("INSERT INTO memberships (id, organization_id, person_id, name, address, address_said) VALUES ($1, $2, $3, $4, $5, true)")
            .bind(membership.as_uuid())
            .bind(organization)
            .bind(person.as_uuid())
            .bind(name)
            .bind(format!("{name}@example.com")),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO membership_roles (organization_id, membership_id, role_id) VALUES ($1, $2, $3)")
            .bind(organization)
            .bind(membership.as_uuid())
            .bind(role.as_uuid()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO subjects (organization_id, person_id) VALUES ($1, $2)")
            .bind(organization)
            .bind(person.as_uuid()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO audit_log (id, organization_id, kind, actor, actor_id, actor_name, person_id) VALUES ($1, $2, 'session_ended', 'person', $3, $4, $5)")
            .bind(Uuid::now_v7())
            .bind(organization)
            .bind(membership.as_uuid())
            .bind(name)
            .bind(person.as_uuid()),
    )
    .await;
    Member {
        person,
        membership,
        session,
        app_session: AppSessionId::new(),
        code: hash(),
    }
}

/// Signs a member in to the app, which only someone with access can be.
async fn sign_in(db: &mut PgConnection, place: &Place, member: &Member) {
    let organization = place.organization.as_uuid();
    let Member {
        person,
        membership,
        session,
        app_session,
        code,
    } = member;
    insert(
        db,
        sqlx::query("INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id, session_id, issuer_id, auth_time, methods) VALUES ($1, $2, $3, $4, $5, $6, $7, now(), '{passkey}')")
            .bind(app_session.as_uuid())
            .bind(organization)
            .bind(place.app.as_uuid())
            .bind(membership.as_uuid())
            .bind(person.as_uuid())
            .bind(session.as_uuid())
            .bind(place.issuer.as_uuid()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO auth_codes (hash, organization_id, person_id, app_id, app_session_id, redirect_address, scopes, expires_at) VALUES ($1, $2, $3, $4, $5, 'https://wiki.example.com/callback', '{openid}', now() + interval '1 hour')")
            .bind(code.to_vec())
            .bind(organization)
            .bind(person.as_uuid())
            .bind(place.app.as_uuid())
            .bind(app_session.as_uuid()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO refresh_tokens (hash, organization_id, person_id, app_id, app_session_id, scopes, expires_at) VALUES ($1, $2, $3, $4, $5, '{openid}', now() + interval '1 day')")
            .bind(hash().to_vec())
            .bind(organization)
            .bind(person.as_uuid())
            .bind(place.app.as_uuid())
            .bind(app_session.as_uuid()),
    )
    .await;
    insert(
        db,
        sqlx::query("INSERT INTO front_sessions (cookie_hash, organization_id, person_id, app_id, app_session_id, host, expires_at) VALUES ($1, $2, $3, $4, $5, 'wiki.example.com', now() + interval '1 day')")
            .bind(hash().to_vec())
            .bind(organization)
            .bind(person.as_uuid())
            .bind(place.app.as_uuid())
            .bind(app_session.as_uuid()),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Or every test that looks how much is read would find nothing, whatever is.
    #[tokio::test]
    async fn what_the_store_read_is_counted_although_postgres_ends_its_connections() {
        let mut fixture = Fixture::create().await;
        let before = fixture.rows_read("apps").await;
        let nothing = fixture.rows_read("apps").await - before;
        assert_eq!(nothing, 0);
        let mut tx = fixture.store.pool.begin().await.unwrap();
        let all = "SET LOCAL ROLE NONE; SET LOCAL search_path = hallkeep; SELECT id FROM apps";
        sqlx::raw_sql(all).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(fixture.rows_read("apps").await - before, 2);
    }
}
