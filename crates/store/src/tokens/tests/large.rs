//! What it costs to take access away in an organization of many people with many apps. It is counted
//! in rows that are read, and not in time, so there need not be more people than show the difference.

use super::*;

const PEOPLE: usize = 1000;

/// The ways to take access away, in the order in which they are done here.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Take {
    /// One person's own.
    Grant,
    /// One person's place in a group, and four apps.
    Member,
    /// A group's, which everybody is in.
    GrantOfAll,
    /// A tenth of all, and four apps.
    Group,
    AppOff,
    AppRemoved,
    Membership,
}

/// What the many have.
#[derive(Clone, Copy, Debug)]
struct Shape {
    /// Of the 40 apps, how many each has opened.
    opened: usize,
    /// Whether each group opens all of the 40, and not four of them.
    all_apps: bool,
}

/// [`PEOPLE`] in 100 groups, ten for each. Each group opens four of 40 apps, so that everybody has one
/// way into each. Everybody is in one more group, that opens an app of its own, with a role, and one
/// person has a grant for another. The member of the fixture is the first of them.
///
/// Beside them are a thousand organizations with an app of their own that five people opened, so that
/// Postgres takes it for sure that few open any one app in any one organization.
async fn fill(fixture: &Fixture, shape: Shape) {
    let a = &fixture.a;
    let me = &a.member;
    let fill = format!(
        "SET session_replication_role = replica;
        ALTER TABLE admissions SET (autovacuum_enabled = false);
        ALTER TABLE app_sessions SET (autovacuum_enabled = false);
        ALTER TABLE access SET (autovacuum_enabled = false);
        ALTER TABLE group_members SET (autovacuum_enabled = false);
        CREATE FUNCTION public.id(kind text, n bigint) RETURNS uuid LANGUAGE sql IMMUTABLE
            RETURN md5(kind || n)::uuid;
        CREATE TABLE public.many AS SELECT n, public.id('person', n) AS person,
            public.id('member', n) AS member FROM generate_series(1, {PEOPLE} - 1) n
            UNION ALL SELECT 0, '{person}', '{membership}';
        INSERT INTO people (id, name) SELECT person, 'P' || n FROM public.many WHERE n > 0;
        INSERT INTO memberships (id, organization_id, person_id, name, address)
            SELECT member, {own}, person, 'P' || n, 'p' || n || '@example.com'
            FROM public.many WHERE n > 0;
        INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
            SELECT public.id('session', n), person, pg_catalog.sha256(n::text::bytea), now() + interval '1 day'
            FROM public.many WHERE n > 0;
        INSERT INTO groups (id, organization_id, name, title)
            SELECT public.id('group', n), {own}, 'g' || n, 'G' FROM generate_series(0, 100) n;
        INSERT INTO group_members (organization_id, group_id, membership_id)
            SELECT {own}, public.id('group', r + 10 * ((n + r) % 10)), member
            FROM public.many, generate_series(0, 9) r
            UNION ALL SELECT {own}, public.id('group', 100), member FROM public.many;
        INSERT INTO apps (id, organization_id, issuer_id, name, title)
            SELECT public.id('app', n), {own}, '{issuer}', 'app' || n, 'App'
            FROM generate_series(0, 41) n;
        INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT {own}, public.id('app', n), {own} FROM generate_series(0, 41) n;
        INSERT INTO oidc_connections (organization_id, app_id, client_id, client_secret_hash,
                redirect_addresses, tell_sign_out_address)
            SELECT {own}, public.id('app', n), 'app' || n, pg_catalog.sha256('s'),
                '{{https://wiki.example.com/callback}}', 'https://wiki.example.com/ended'
            FROM generate_series(0, 41) n;
        INSERT INTO access (id, organization_id, app_id, group_id)
            SELECT public.id('grant', 40 * g + n), {own}, public.id('app', n), public.id('group', g)
            FROM generate_series(0, 99) g, generate_series(0, 39) n
            WHERE {all_apps} OR n / 4 = g % 10;
        INSERT INTO roles (id, organization_id, app_id, key, title)
            VALUES (public.id('role', 0), {own}, public.id('app', 40), 'reader', 'Reader');
        INSERT INTO access (id, organization_id, app_id, group_id, role_id)
            VALUES (public.id('grant', 4000), {own}, public.id('app', 40), public.id('group', 100),
                public.id('role', 0));
        INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (public.id('grant', 4001), {own}, public.id('app', 41), '{membership}');
        INSERT INTO admissions (id, organization_id, app_id, membership_id, person_id, ground)
            SELECT public.id('admission', 100 * m.n + a.n), {own}, public.id('app', a.n),
                m.member, m.person, a.ground
            FROM public.many m, (SELECT n, ground(public.id('app', n), {own}) AS ground
                FROM generate_series(0, 41) n) a
            WHERE CASE WHEN a.n < 40 THEN (a.n + m.n) % 40 < {opened} ELSE a.n = 40 OR m.n = 0 END;
        INSERT INTO admissions (id, organization_id, app_id, membership_id, person_id, ground)
            SELECT gen_random_uuid(), public.id('other', o), public.id('their app', o),
                gen_random_uuid(), gen_random_uuid(), gen_random_uuid()
            FROM generate_series(1, 1000) o, generate_series(1, 5);
        DELETE FROM admissions WHERE ended_at IS NOT NULL;
        INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                session_id, issuer_id, auth_time, methods, admission_id)
            SELECT gen_random_uuid(), a.organization_id, a.app_id, a.membership_id, a.person_id,
                coalesce(s.id, gen_random_uuid()), '{issuer}', now(), '{{passkey}}', a.id
            FROM admissions a LEFT JOIN sessions s ON s.person_id = a.person_id",
        all_apps = shape.all_apps,
        opened = shape.opened,
        own = format_args!("'{}'::uuid", a.organization),
        person = me.person.as_uuid(),
        membership = me.membership,
        issuer = fixture.issuer.as_uuid(),
    );
    fixture.database.run(fill).await;
}

async fn id(fixture: &Fixture, kind: &str, n: usize) -> Uuid {
    let id = format!("SELECT public.id('{kind}', {n})");
    fixture.database.value(id).await.parse().unwrap()
}

/// Begins a sign-in of one of the many to an app, as opening it does. It waits for no lock, or fails: a
/// change that runs into its own limit would let it go on after a while.
async fn opens(fixture: &Fixture, n: usize, app: usize) -> AppSessionId {
    let id = AppSessionId::new();
    let begin = format!(
        "SET lock_timeout = '500ms';
        INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
            session_id, issuer_id, auth_time, methods)
        SELECT '{id}', '{}', public.id('app', {app}), member, person,
            (SELECT s.id FROM sessions s WHERE s.person_id = person LIMIT 1), '{}', now(),
            '{{passkey}}'
        FROM public.many WHERE n = {n}",
        fixture.a.organization,
        fixture.issuer.as_uuid()
    );
    fixture.database.run(begin).await;
    id
}

impl Take {
    const ALL: [Self; 7] = [
        Self::Grant,
        Self::Member,
        Self::GrantOfAll,
        Self::Group,
        Self::AppOff,
        Self::AppRemoved,
        Self::Membership,
    ];

    /// An app that the first of them loses with it.
    fn app(self) -> usize {
        match self {
            Self::Grant => 41,
            Self::Member => 0,
            Self::GrantOfAll => 40,
            Self::Group => 4,
            Self::AppOff => 8,
            Self::AppRemoved => 12,
            Self::Membership => 16,
        }
    }

    /// Somebody whom it does not touch, and what they open meanwhile: the same app wherever they still
    /// may.
    fn beside(self) -> (usize, usize) {
        match self {
            // They have a grant of their own for nothing.
            Self::Grant => (1, 0),
            // In the same group.
            Self::Member => (10, 0),
            // They lose this one app.
            Self::GrantOfAll | Self::AppOff | Self::AppRemoved => (1, 20),
            Self::Group | Self::Membership => (1, self.app()),
        }
    }

    /// How many admissions it ends: one for a person and an app.
    fn ends(self) -> usize {
        match self {
            Self::Grant => 1,
            Self::Member => 4,
            Self::GrantOfAll => PEOPLE,
            Self::Group => PEOPLE / 10 * 4,
            // These are over without a look at any of them.
            Self::AppOff | Self::AppRemoved => 0,
            // All that the first has left of 42, and the fixture's.
            Self::Membership => 43 - 1 - 4 - 1 - 4,
        }
    }

    async fn happens(self, fixture: &Fixture) {
        let (store, a) = (&fixture.store, &fixture.a);
        let by = acting(a);
        let app = Ref::Id(AppId::from_uuid(id(fixture, "app", self.app()).await));
        let group = async |n| Ref::Id(GroupId::from_uuid(id(fixture, "group", n).await));
        let grant = async |n| AccessId::from_uuid(id(fixture, "grant", n).await);
        match self {
            Self::Grant => store.remove_grant(&by, grant(4001).await).await.map(drop),
            Self::GrantOfAll => store.remove_grant(&by, grant(4000).await).await.map(drop),
            Self::Member => {
                let group = group(0).await;
                let left = store.remove_from_group(&by, &group, a.member.membership);
                left.await.map(drop)
            }
            Self::Group => store.remove_group(&by, &group(11).await).await.map(drop),
            Self::AppOff => {
                let off = AppChange {
                    enabled: Some(false),
                    ..AppChange::default()
                };
                let turned = store.change_app(&by, &app, None, &off, now());
                turned.await.map(drop)
            }
            Self::AppRemoved => store.remove_app(&by, &app, None).await.map(drop),
            Self::Membership => end_membership(store, &by, a.member.membership).await,
        }
        .unwrap();
    }
}

/// What a change costs is whom it touches, and nobody else waits for it.
#[tokio::test]
async fn to_take_access_away_costs_what_it_touches_and_holds_up_nobody_else() {
    let fixture = Fixture::create().await;
    let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
    let all = Shape {
        opened: 40,
        all_apps: false,
    };
    fill(&fixture, all).await;
    let ended = async || {
        let ended = "SELECT count(*) FROM admissions WHERE ended_at IS NOT NULL";
        let ended = fixture.database.value(ended).await;
        ended.parse::<usize>().unwrap()
    };
    for (turn, take) in (1..).zip(Take::ALL) {
        let app = AppId::from_uuid(id(&fixture, "app", take.app()).await);
        let sign_in = opens(&fixture, 0, take.app()).await;
        let sign_in = known(&fixture, a, me, sign_in).await;
        let token = [turn; 32];
        let given = store.give_refresh_token(&sign_in, token, now()).await;
        assert_eq!(given, Ok(true), "{take:?}");
        let before = ended().await;

        // Each change is written in the log when all else is done, and here it waits for that.
        let mut holder = fixture.database.superuser().await;
        let hold = "BEGIN; LOCK TABLE audit_log IN SHARE MODE";
        holder.execute(hold).await.unwrap();
        let meanwhile = async {
            fixture.database.until_one_waits().await;
            let (who, what) = take.beside();
            let other = timeout(PATIENCE, opens(&fixture, who, what)).await;
            holder.execute("COMMIT").await.unwrap();
            other.unwrap()
        };
        let ((), other) = tokio::join!(take.happens(&fixture), meanwhile);

        let owner = a.organization;
        let sent = store.refresh(app, owner, token, after(token), [99; 32], now());
        assert_eq!(sent.await, Ok(Refreshed::Over(sign_in.of)), "{take:?}");
        let goes_on =
            format!("SELECT NOT sign_in_is_over(s) FROM app_sessions s WHERE id = '{other}'");
        assert_eq!(fixture.database.value(goes_on).await, "true", "{take:?}");
        assert_eq!(ended().await - before, take.ends(), "{take:?}");
    }
}

/// How many rows a transaction has read of each table, from end to end or by an index.
struct Read<'a> {
    tx: &'a mut Tx<InOrganization>,
    before: [i64; 4],
}

impl Read<'_> {
    const OF: [&'static str; 4] = ["admissions", "group_members", "access", "app_sessions"];

    /// Since this was last asked, it has read no more of each than this.
    async fn rows_at_most(&mut self, most: [i64; 4], what: &str) {
        for ((table, before), most) in Self::OF.iter().zip(&mut self.before).zip(most) {
            let all = "SELECT coalesce(seq_tup_read, 0) + coalesce(idx_tup_fetch, 0)
                FROM pg_stat_xact_user_tables WHERE relname = $1";
            let all = sqlx::query_scalar(all).bind(table);
            let all: i64 = all.fetch_one(self.tx.connection()).await.unwrap();
            let read = all - *before;
            *before = all;
            assert!(read <= most, "{what}: {read} of {table}");
        }
    }

    async fn run(&mut self, sql: impl Into<String>) {
        let sql = AssertSqlSafe(sql.into());
        self.tx.connection().execute(sql).await.unwrap();
    }
}

/// Postgres chooses how to do it by what it believes of the tables, and it can believe that three
/// people opened an app that five thousand did. Then it once compared all admissions there are with
/// each of the members, and gave up after 15 seconds. So here it knows nothing, or what is there, and
/// goes by what it asks for first and by what it settles on after some times.
#[tokio::test]
async fn to_take_access_away_reads_nobody_else_whatever_postgres_believes() {
    let people = i64::try_from(PEOPLE).unwrap();
    for (opened, all_apps) in [(10, true), (40, false)] {
        let fixture = Fixture::create().await;
        fill(&fixture, Shape { opened, all_apps }).await;
        let me = fixture.a.member.membership;
        let role = RoleId::from_uuid(id(&fixture, "role", 0).await);
        let group = async |n| GroupId::from_uuid(id(&fixture, "group", n).await);
        let grant = async |n| Gives::Grant(AccessId::from_uuid(id(&fixture, "grant", n).await));
        // What each takes, from how many people, and how many admissions those have there.
        let apps = if all_apps { 40 } else { 4 };
        let takes = [
            (grant(4000).await, people),
            (Gives::Role(role), people),
            (Gives::Group(group(100).await), people),
            (Gives::Group(group(11).await), people / 10 * apps),
            (Gives::GroupMember(group(0).await, me), apps),
            (grant(4001).await, 1),
        ];
        for known in [false, true] {
            if known {
                fixture.database.run("VACUUM (ANALYZE)").await;
            }
            for (take, theirs) in &takes {
                // A connection that has done nothing yet.
                let store = open(&fixture.database.url()).await;
                let own = InOrganization::from(fixture.a.organization);
                let mut tx = store.begin(own).await.unwrap();
                let mut read = Read {
                    tx: &mut tx,
                    before: [0; 4],
                };
                let case = format!("{take:?}, {opened} apps, known: {known}");
                for time in 1..=7 {
                    read.run("SAVEPOINT here").await;
                    let _ = read.tx.end_what_rests_on(*take).await.unwrap();
                    // To find an admission, to hold it and to end it, and a few of others. Each of the
                    // people is in eleven groups.
                    let ways = 30 * theirs + 5000;
                    let most = [4 * theirs + 100, ways, ways, 0];
                    read.rows_at_most(most, &format!("{case}, time {time}"))
                        .await;
                    read.run("ROLLBACK TO SAVEPOINT here").await;
                }
                // The first portion of what is written down then, and an app that is removed.
                let _ = read.tx.end_what_rests_on(*take).await.unwrap();
                read.rows_at_most([i64::MAX; 4], &case).await;
                for n in [0, 40] {
                    let app = id(&fixture, "app", n).await;
                    read.run(format!("SELECT end_sign_ins_to_app('{app}', NULL, 100)"))
                        .await;
                    let what = format!("{case}, the ends at app {n}");
                    read.rows_at_most([1000, 0, 0, 1000], &what).await;
                }
                let app = AppId::from_uuid(id(&fixture, "app", 1).await);
                let _ = read.tx.tell_before_removal(&[app], None).await.unwrap();
                let what = format!("{case}, an app removed");
                read.rows_at_most([10, 0, 0, 0], &what).await;
            }
        }
    }
}
