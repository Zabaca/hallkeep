//! What it costs to take access away in an organization of many people with many apps, all of them
//! signed in to everything they may open.

use super::*;

const PEOPLE: usize = 10_000;

/// Each takes a tenth of this or less, but on a machine that does ten things at once. To look at
/// everybody took 15 seconds.
const SOON: std::time::Duration = std::time::Duration::from_secs(3);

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

/// So many people in 100 groups, ten for each. Each group opens four of 40 apps, so that everybody
/// has one way into each. Everybody is in one more group, that opens an app of its own, and one person
/// has a grant for another. The member of the fixture is the first of them.
async fn fill(fixture: &Fixture, people: usize) {
    let a = &fixture.a;
    let me = &a.member;
    let fill = format!(
        "SET session_replication_role = replica;
        CREATE FUNCTION public.id(kind text, n bigint) RETURNS uuid LANGUAGE sql IMMUTABLE
            RETURN md5(kind || n)::uuid;
        CREATE TABLE public.many AS SELECT n, public.id('person', n) AS person,
            public.id('member', n) AS member FROM generate_series(1, {people} - 1) n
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
            SELECT public.id('grant', 4 * g + n), {own}, public.id('app', 4 * (g % 10) + n),
                public.id('group', g)
            FROM generate_series(0, 99) g, generate_series(0, 3) n
            UNION ALL SELECT public.id('grant', 400), {own}, public.id('app', 40),
                public.id('group', 100);
        INSERT INTO access (id, organization_id, app_id, membership_id)
            VALUES (public.id('grant', 401), {own}, public.id('app', 41), '{membership}');
        INSERT INTO admissions (id, organization_id, app_id, membership_id, person_id, ground)
            SELECT public.id('admission', 100 * m.n + a.n), {own}, public.id('app', a.n),
                m.member, m.person, a.ground
            FROM public.many m, (SELECT n, ground(public.id('app', n), {own}) AS ground
                FROM generate_series(0, 41) n) a
            WHERE a.n < 41 OR m.n = 0;
        DELETE FROM admissions WHERE ended_at IS NOT NULL;
        ANALYZE",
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
        let by = Acting::operator(a.organization);
        let app = Ref::Id(AppId::from_uuid(id(fixture, "app", self.app()).await));
        let group = async |n| Ref::Id(GroupId::from_uuid(id(fixture, "group", n).await));
        let grant = async |n| AccessId::from_uuid(id(fixture, "grant", n).await);
        match self {
            Self::Grant => store.remove_grant(&by, grant(401).await).await.map(drop),
            Self::GrantOfAll => store.remove_grant(&by, grant(400).await).await.map(drop),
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
    fill(&fixture, PEOPLE).await;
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
        let begun = Instant::now();
        let meanwhile = async {
            fixture.database.until_one_waits().await;
            let took = begun.elapsed();
            let (who, what) = take.beside();
            let other = timeout(PATIENCE, opens(&fixture, who, what)).await;
            holder.execute("COMMIT").await.unwrap();
            (took, other.unwrap())
        };
        let ((), (took, other)) = tokio::join!(take.happens(&fixture), meanwhile);
        assert!(took < SOON, "{take:?}: {took:?}");

        let owner = a.organization;
        let sent = store.refresh(app, owner, token, after(token), [99; 32], now());
        assert_eq!(sent.await, Ok(Refreshed::Over(sign_in.of)), "{take:?}");
        let goes_on =
            format!("SELECT NOT sign_in_is_over(s) FROM app_sessions s WHERE id = '{other}'");
        assert_eq!(fixture.database.value(goes_on).await, "true", "{take:?}");
        assert_eq!(ended().await - before, take.ends(), "{take:?}");
    }
}
