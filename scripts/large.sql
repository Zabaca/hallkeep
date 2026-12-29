-- Fills a database that Hallkeep has set up its tables in and that nobody uses: scripts/large runs it.
-- As variables: people, organizations, sessions, entries.
--
-- It is uneven, as life is. Of the people 40 of 100 belong to the first organization, and the others are
-- smaller and smaller. The first person belongs to 300. The first app of the second organization is open to
-- 40 of 100 organizations. Of the log a third is the first organization's. Sessions, names and groups
-- have a few that are used much and many that are used little.
--
-- Always the same: what looks random is worked out from the number of the row. Only the times count from now,
-- since what is over goes by the clock.
\set ON_ERROR_STOP on
SET search_path = hallkeep, public;
SET session_replication_role = replica;
SET synchronous_commit = off;
SET maintenance_work_mem = '256MB';
SET work_mem = '128MB';
SET jit = off;
SET client_min_messages = warning;
SELECT count(*) > 0 AS is_used FROM people \gset
\if :is_used
    \warn 'There are people in this database already. Give an empty one.'
    \quit 3
\endif

CREATE SCHEMA large;
-- As Hallkeep's own ids, which are in the order that they were made in.
CREATE FUNCTION large.id(kind text, n bigint) RETURNS uuid LANGUAGE sql IMMUTABLE PARALLEL SAFE
    RETURN (lpad(to_hex(1767225600000 + n * 1000), 12, '0') || '7' || substr(md5(kind || n), 1, 3) || '8'
        || substr(md5(kind || n), 4, 15))::uuid;
CREATE FUNCTION large.hash(kind text, n bigint) RETURNS bytea LANGUAGE sql IMMUTABLE PARALLEL SAFE
    RETURN sha256((kind || ' ' || n)::bytea);
-- From 0 to 1, without 1.
CREATE FUNCTION large.dice(kind int, n bigint) RETURNS float8 LANGUAGE sql IMMUTABLE PARALLEL SAFE
    RETURN (hashint8extended(n, kind) & 4503599627370495) / 4503599627370496.0::float8;

-- The indexes are built at the end, from the finished tables.
CREATE TABLE large.indexes AS SELECT i.indexrelid::regclass::text AS name, pg_get_indexdef(i.indexrelid) AS made_by
    FROM pg_index i JOIN pg_class c ON c.oid = i.indrelid
    WHERE c.relnamespace = 'hallkeep'::regnamespace
        AND NOT EXISTS (SELECT FROM pg_constraint k WHERE k.conindid = i.indexrelid);
SELECT 'DROP INDEX ' || name FROM large.indexes \gexec

\echo organizations and people
CREATE TABLE large.organizations AS
    WITH shares AS (
        SELECT o, CASE WHEN o = 1 THEN 0 ELSE o ^ -0.8 END AS share FROM generate_series(1, :organizations) o),
    ends AS (
        SELECT o, (:people * 0.6 * sum(share) OVER (ORDER BY o) / sum(share) OVER ())::int AS until FROM shares)
    SELECT o, large.id('organization', o) AS id,
        CASE WHEN o = 1 THEN 1 ELSE (:people * 0.4)::int + lag(until, 1, 0) OVER (ORDER BY o) + 1 END AS first,
        (:people * 0.4)::int + until AS last
    FROM ends;
INSERT INTO issuers (id, origin, passkey_domain)
    VALUES (large.id('issuer', 1), 'https://login.example.com', 'login.example.com');
INSERT INTO organizations (id, name, title, created_at)
    SELECT id, 'org-' || o, CASE o WHEN 1 THEN 'Northwind Dental' ELSE 'Organization ' || o END,
        now() - interval '400 days' FROM large.organizations;
INSERT INTO roles (id, organization_id, key, title)
    SELECT large.id('role', o * 10 + n), id, key, initcap(key)
    FROM large.organizations, unnest('{owner,admin,helper,auditor,member}'::text[]) WITH ORDINALITY r (key, n);

CREATE TABLE large.people AS
    SELECT p, large.id('person', p) AS id, first[1 + floor(large.dice(1, p) ^ 1.5 * 50)] || ' '
            || last[1 + floor(large.dice(2, p) ^ 1.5 * 60)] AS name,
        now() - (1 - p::float8 / :people) * interval '390 days' AS created_at, p % 200 = 77 AS is_disabled
    FROM generate_series(1, :people) p, (SELECT
        '{Ana,Sam,Kim,Robin,Alex,Maria,Jo,Noor,Lee,Eva,Chris,Yuki,Ines,Tom,Zoë,Omar,Lena,Max,Nina,Ivan,Mia,Paul,Sara,
        Ali,Ida,Jan,Rosa,Ben,Aiko,Leo,Emma,Hugo,Lucía,Finn,Nora,Karl,Elif,Jonas,Olga,Pedro,Ruth,Arjun,Vera,Björn,
        Tara,Emil,Chloé,Igor,Wanda,Zain}'::text[] AS first,
        '{Duarte,Vega,Park,Lind,Moreau,Silva,Novak,Okafor,Tanaka,Haddad,Berg,Costa,Ito,Weber,Rossi,Dubois,Kaya,Nowak,
        Santos,Meyer,Fischer,Petrov,Larsen,Gomez,Singh,Chen,Wang,Nguyen,Kowalski,Jansen,Smith,Jones,Brown,Garcia,Müller,
        Andersson,Popescu,Horvat,Virtanen,Papadakis,Murphy,Ryan,Walsh,Costello,Ferrari,Bianchi,Ortiz,Ramos,Cruz,Reyes,
        Lopez,Diaz,Torres,Flores,Sato,Suzuki,Kato,Yamada,Mori,Abe}'::text[] AS last) names;
CREATE UNIQUE INDEX ON large.people (p) INCLUDE (id);
ANALYZE large.people;
INSERT INTO people (id, name, created_at, disabled_at)
    SELECT id, name, created_at, CASE WHEN is_disabled THEN now() - interval '1 day' END FROM large.people ORDER BY p;
CREATE FUNCTION large.address(p bigint) RETURNS text LANGUAGE sql IMMUTABLE PARALLEL SAFE
    RETURN 'person' || p || '@example.com';
INSERT INTO person_emails (id, person_id, address, verified_at, created_at)
    SELECT large.id('address', p), id, large.address(p), CASE WHEN p % 33 <> 9 THEN created_at END, created_at
    FROM large.people ORDER BY p;
INSERT INTO passkeys (id, person_id, passkey_domain, credential_id, credential, name, created_at, last_used_at)
    SELECT large.id('passkey', p * 10 + n), id, 'login.example.com', large.hash('passkey', p * 10 + n),
        jsonb_build_object('counter', n, 'filler', repeat(md5(p::text), 12)), 'Laptop', created_at, now()
    FROM large.people, generate_series(1, 3) n WHERE large.dice(3, p) < 0.8 AND (n = 1 OR large.dice(3 + n, p) < 0.3)
    ORDER BY p;
INSERT INTO passwords (person_id, hash, changed_at)
    SELECT id, '$argon2id$v=19$m=19456,t=2,p=1$' || md5(p::text) || '$' || md5('x' || p), created_at
    FROM large.people WHERE large.dice(3, p) >= 0.4 OR p <= 10 ORDER BY p;
INSERT INTO second_steps (id, person_id, kind, sealed, code_hash, created_at, confirmed_at)
    SELECT large.id('second step', p * 100 + n), id, CASE n WHEN 0 THEN 'totp' ELSE 'recovery_code' END,
        CASE n WHEN 0 THEN large.hash('sealed', p) END, CASE WHEN n > 0 THEN large.hash('code', p * 100 + n) END,
        created_at, CASE n WHEN 0 THEN created_at END
    FROM large.people, generate_series(0, 10) n WHERE large.dice(6, p) < 0.3 ORDER BY p, n;

\echo memberships
CREATE TABLE large.members AS
    WITH places AS (
        SELECT o, p, p AS n FROM large.organizations, generate_series(first, last) p
        UNION ALL SELECT 2 + floor(large.dice(7, p) * (:organizations - 1))::int, p, 10000000 + p
            FROM generate_series(2, :people) p WHERE large.dice(8, p) < 0.05
        UNION ALL SELECT o, 1, 20000000 + o FROM generate_series(2, least(300, :organizations)) o),
    once AS (SELECT DISTINCT ON (o, p) o, p, n FROM places ORDER BY o, p, n)
    SELECT *, large.id('membership', n) AS id, row_number() OVER (PARTITION BY o ORDER BY n) AS place,
        p > 1 AND large.dice(9, n) < 0.04 AS is_ended FROM once;
-- Whoever is first in their organization runs it.
UPDATE large.members SET is_ended = false WHERE place <= 3;
CREATE UNIQUE INDEX ON large.members (o, place) INCLUDE (id);
CREATE INDEX ON large.members (p);
ANALYZE large.members;
INSERT INTO memberships (id, organization_id, person_id, name, address, address_said, created_at, ended_at, last_ended_at)
    SELECT m.id, o.id, p.id, p.name, large.address(m.p), true, p.created_at, e.at, e.at
    FROM large.members m JOIN large.organizations o USING (o) JOIN large.people p USING (p)
    CROSS JOIN LATERAL (SELECT CASE WHEN m.is_ended THEN now() - large.dice(10, m.n) * interval '100 days' END AS at) e
    ORDER BY m.n;
INSERT INTO membership_roles (organization_id, membership_id, role_id)
    SELECT o.id, m.id, large.id('role', o * 10 + CASE WHEN place = 1 THEN 1 WHEN place <= greatest(3, size / 1000) THEN 2
        WHEN place <= size / 500 THEN 3 WHEN place <= size / 400 THEN 4 ELSE 5 END)
    FROM large.members m JOIN large.organizations o USING (o) CROSS JOIN LATERAL (SELECT last - first + 1 AS size) s
    WHERE NOT is_ended;

\echo groups, apps and access
ALTER TABLE large.organizations ADD COLUMN groups int, ADD COLUMN apps int;
UPDATE large.organizations SET
    groups = CASE o WHEN 1 THEN greatest(3, :people / 250) ELSE greatest(2, least(40, (last - first) / 20)) END,
    apps = CASE o WHEN 1 THEN greatest(10, :people / 333) WHEN 2 THEN 30 ELSE 3 END;
ANALYZE large.organizations;
INSERT INTO groups (id, organization_id, name, title, external_id)
    SELECT large.id('group', o * 1000 + g), id, CASE g WHEN 1 THEN 'everyone' ELSE 'group-' || g END,
        CASE g WHEN 1 THEN 'Everyone' ELSE 'Group ' || g END, 'group-' || g
    FROM large.organizations, generate_series(1, groups) g;
CREATE TABLE large.joined AS
    SELECT DISTINCT m.o, m.id AS member, m.p, CASE k WHEN 1 THEN 1
        ELSE 2 + floor(large.dice(10 + k, m.n) ^ 1.5 * (groups - 1))::int END AS g
    FROM large.members m JOIN large.organizations USING (o), generate_series(1, 6) k
    WHERE NOT m.is_ended AND (o = 1 OR k <= 3);
ANALYZE large.joined;
INSERT INTO group_members (organization_id, group_id, membership_id)
    SELECT o.id, large.id('group', j.o * 1000 + j.g), j.member FROM large.joined j JOIN large.organizations o USING (o);

CREATE TABLE large.apps AS
    SELECT o, a, (o * 1000 + a)::bigint AS n, large.id('app', o * 1000 + a) AS id, id AS owner,
        CASE a % 7 WHEN 0 THEN 'front check' ELSE 'openid' END AS way
    FROM large.organizations, generate_series(1, apps) a;
ANALYZE large.apps;
INSERT INTO apps (id, organization_id, issuer_id, name, title, created_at, launch_address, open_id, given_at)
    SELECT id, owner, large.id('issuer', 1), 'app-' || a, 'App ' || a, now() - interval '390 days',
        'https://app-' || n || '.example.com/', large.id('open', n), now() - interval '390 days' FROM large.apps;
INSERT INTO roles (id, organization_id, app_id, key, title)
    SELECT large.id('app role', n * 10 + r), owner, id, 'role-' || r, 'Role ' || r
    FROM large.apps, generate_series(1, 2) r;
INSERT INTO oidc_connections (organization_id, app_id, client_id, client_secret_hash, redirect_addresses,
        offline_access, tell_sign_out_address)
    SELECT owner, id, id::text, large.hash('secret', n), ARRAY['https://app-' || n || '.example.com/callback'],
        a % 3 = 1 AND way = 'openid', CASE WHEN a % 2 = 0 THEN 'https://app-' || n || '.example.com/signed-out' END
    FROM large.apps;
INSERT INTO front_checks (organization_id, app_id, host, proxy_key_hash)
    SELECT owner, id, 'app-' || n || '.example.com', large.hash('proxy', n) FROM large.apps WHERE way = 'front check';
CREATE TABLE large.served AS
    SELECT a.n, a.a, a.id AS app, a.owner, a.o AS by, s.o, s.id AS served,
        md5(large.id('open', a.n)::text || large.id('open to', a.n * 10000 + s.o)::text)::uuid AS ground
    FROM large.apps a JOIN large.organizations s ON s.o = a.o
        OR a.n = 2001 AND s.o BETWEEN 3 AND 2 + :organizations * 0.4
        OR a.o = 1 AND a.a <= 5 AND s.o BETWEEN 10 AND 20;
ANALYZE large.served;
INSERT INTO app_organizations (organization_id, app_id, served_organization_id, open_id, owner_title, served_name,
        served_title)
    SELECT s.owner, s.app, s.served, large.id('open to', s.n * 10000 + s.o), b.title, o.name, o.title
    FROM large.served s JOIN organizations o ON o.id = s.served JOIN organizations b ON b.id = s.owner;

-- Two of five apps are everybody's, the others are for two groups, and a few people have one of their own.
CREATE TABLE large.given AS
    SELECT row_number() OVER (ORDER BY o, n, g, member) AS n, o, n AS app_n, app, served, ground, g, member, p,
        CASE n % 3 WHEN 0 THEN large.id('app role', n * 10 + 1) END AS role
    FROM (
        SELECT s.*, g.g, NULL::uuid AS member, NULL::int AS p
        FROM large.served s JOIN large.organizations USING (o) CROSS JOIN LATERAL (
            SELECT DISTINCT CASE WHEN s.by <> s.o OR s.a % 5 < 2 THEN 1
                ELSE 2 + floor(large.dice(20 + k, s.n) * (groups - 1))::int END AS g
            FROM generate_series(1, 2) k) g
        UNION ALL SELECT s.*, NULL, m.id, m.p FROM large.members m JOIN large.organizations o USING (o)
            JOIN large.served s ON s.o = m.o AND s.by = m.o AND s.a = 1 + floor(large.dice(23, m.n) * o.apps)
        WHERE NOT m.is_ended AND large.dice(24, m.n) < 0.02) all_of_them;
ANALYZE large.given;
INSERT INTO access (id, organization_id, app_id, role_id, membership_id, group_id)
    SELECT large.id('access', n), served, app, role, member, CASE WHEN g IS NOT NULL THEN large.id('group', o * 1000 + g) END
    FROM large.given;

-- Who has opened what.
CREATE TABLE large.opened AS
    SELECT *, large.id('admission', n) AS id, row_number() OVER (PARTITION BY p ORDER BY n) AS nth,
        count(*) OVER (PARTITION BY p) AS of_all
    FROM (
        SELECT row_number() OVER (ORDER BY o, member, app_n) AS n, o, app_n, app, served, ground, member, p
        FROM (
            SELECT DISTINCT g.o, g.app_n, g.app, g.served, g.ground, j.member, j.p
            FROM large.given g JOIN large.joined j ON j.o = g.o AND j.g = g.g
            WHERE large.dice(25, j.p::bigint * 100000 + g.app_n % 100000) < CASE WHEN g.o > 1 THEN 0.8
                WHEN g.g > 1 THEN 0.6 ELSE 5.0 / (:people / 833 + 1) END
            UNION SELECT o, app_n, app, served, ground, member, p FROM large.given WHERE member IS NOT NULL) once) numbered;
CREATE UNIQUE INDEX ON large.opened (p, nth);
CREATE UNIQUE INDEX ON large.opened (n);
ANALYZE large.opened;
INSERT INTO admissions (id, organization_id, app_id, membership_id, person_id, ground, created_at)
    SELECT a.id, a.served, a.app, a.member, p.id, a.ground, now() - interval '100 days'
    FROM large.opened a JOIN large.people p USING (p) ORDER BY a.n;
INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
    SELECT a.served, a.member, p.id, a.app, told_address(a.app, large.address(a.p))
    FROM large.opened a JOIN large.people p USING (p) WHERE a.p % 33 <> 9 ORDER BY a.n;
INSERT INTO subjects (organization_id, person_id, subject)
    SELECT owner, person, large.id('subject', row_number() OVER (ORDER BY owner, person)) FROM (
        SELECT DISTINCT s.owner, p.id AS person
        FROM large.opened a JOIN large.served s ON s.app = a.app AND s.o = a.o JOIN large.people p USING (p)) once;
INSERT INTO apps_that_worked (organization_id, app_id)
    SELECT DISTINCT s.owner, s.app FROM large.opened a JOIN large.served s ON s.app = a.app AND s.o = a.o;

\echo sessions
-- In the last week, which is as long as one lasts, and a little before.
CREATE TABLE large.sessions AS
    SELECT s, large.id('session', s) AS id, 1 + floor(large.dice(30, s) ^ 1.5 * :people)::int AS p, made_at,
        made_at + large.dice(31, s) * (now() - made_at) AS seen_at, large.dice(32, s) < 0.1 AS is_over,
        CASE WHEN large.dice(33, s) < 0.6 THEN 'passkey' ELSE 'password' END AS method
    FROM generate_series(1, :sessions) s,
        LATERAL (SELECT now() - (1 - (s - 1)::float8 / :sessions) * interval '170 hours' AS made_at) t;
UPDATE large.sessions s SET is_over = true FROM large.people p WHERE p.p = s.p AND p.is_disabled;
ANALYZE large.sessions;
INSERT INTO sessions (id, person_id, cookie_hash, created_at, last_seen_at, expires_at, revoked_at, opened_by, opened_at)
    SELECT s.id, p.id, large.hash('cookie', s), made_at, seen_at, made_at + interval '7 days',
        CASE WHEN is_over THEN least(seen_at, made_at + interval '7 days') END, method, made_at
    FROM large.sessions s JOIN large.people p USING (p) ORDER BY s;
INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
    SELECT large.id('proof', s * 2 + n), s.id, p.id, CASE n WHEN 0 THEN method ELSE 'totp' END, made_at
    FROM large.sessions s JOIN large.people p USING (p), generate_series(0, 1) n
    WHERE n = 0 OR method = 'password' AND large.dice(6, p) < 0.3 ORDER BY s;
INSERT INTO session_presence (session_id, person_id, organization_id, last_seen_at, idle_seconds)
    SELECT s.id, p.id, o.id, seen_at, 0 FROM large.sessions s JOIN large.people p USING (p)
    JOIN large.organizations o ON p.p BETWEEN o.first AND o.last WHERE NOT is_over;

CREATE TABLE large.app_sessions AS
    SELECT s * 2 + k AS n, large.id('app session', s * 2 + k) AS id, s.id AS session, s.p, s.made_at + interval '1 minute' AS made_at,
        s.method, CASE WHEN s.is_over OR large.dice(37, s * 2 + k) < 0.05 THEN s.seen_at + interval '1 minute' END AS ended_at,
        a.served, a.app, a.app_n, a.member, a.id AS admission
    FROM large.sessions s CROSS JOIN generate_series(0, 1) k
    JOIN LATERAL (SELECT of_all FROM large.opened WHERE p = s.p AND nth = 1) c ON true
    JOIN large.opened a ON a.p = s.p AND a.nth = 1 + floor(large.dice(38, s * 2 + k) ^ 1.5 * c.of_all)
    WHERE large.dice(36, s * 2 + k) < CASE k WHEN 0 THEN 0.9 ELSE 0.3 END;
ANALYZE large.app_sessions;
INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id, session_id, issuer_id, sid, auth_time,
        methods, created_at, ended_at, admission_id)
    SELECT s.id, s.served, s.app, s.member, p.id, s.session, large.id('issuer', 1), large.id('sid', s.n), s.made_at,
        ARRAY[s.method], s.made_at, s.ended_at, s.admission
    FROM large.app_sessions s JOIN large.people p USING (p) ORDER BY s.n;
INSERT INTO refresh_tokens (hash, organization_id, person_id, app_id, app_session_id, scopes, id_token_claims, created_at,
        expires_at, used_at, revoked_at)
    SELECT large.hash('refresh', s.n * 4 + k), s.served, p.id, s.app, s.id, '{openid,offline_access,email}', '{email}',
        s.made_at + k * interval '1 minute', s.made_at + interval '30 days',
        CASE WHEN k < 2 THEN s.made_at + (k + 1) * interval '1 minute' END, s.ended_at
    FROM large.app_sessions s JOIN large.people p USING (p), generate_series(0, 2) k
    WHERE s.app_n % 1000 % 3 = 1 AND s.app_n % 1000 % 7 <> 0 AND s.n % 5 < 3;
INSERT INTO auth_codes (hash, organization_id, person_id, app_id, app_session_id, redirect_address, scopes, id_token_claims,
        created_at, expires_at, used_at)
    SELECT large.hash('code', s.n), s.served, p.id, s.app, s.id, 'https://app-' || s.app_n || '.example.com/callback',
        '{openid,email}', '{email}', s.made_at, s.made_at + interval '1 minute', s.made_at + interval '1 second'
    FROM large.app_sessions s JOIN large.people p USING (p)
    WHERE s.n > :sessions * 1.96 AND s.app_n % 1000 % 7 <> 0;
INSERT INTO front_sessions (cookie_hash, organization_id, person_id, app_id, app_session_id, host, created_at, expires_at)
    SELECT large.hash('front', s.n), s.served, p.id, s.app, s.id, 'app-' || s.app_n || '.example.com', s.made_at,
        s.made_at + interval '7 days'
    FROM large.app_sessions s JOIN large.people p USING (p) WHERE s.app_n % 1000 % 7 = 0;

\echo agents, invitations, requests and work
INSERT INTO agents (id, organization_id, name, role_id)
    SELECT large.id('agent', o * 1000 + n), id, 'agent-' || n, large.id('role', o * 10 + CASE n % 3 WHEN 0 THEN 2 ELSE 5 END)
    FROM large.organizations, generate_series(1, CASE o WHEN 1 THEN 50 ELSE o % 2 END) n;
INSERT INTO keys (id, organization_id, agent_id, hash, created_at, expires_at, made_by_membership)
    SELECT large.id('key', (o * 1000 + n) * 10 + k), o.id, large.id('agent', o * 1000 + n),
        large.hash('key', (o * 1000 + n) * 10 + k), now() - interval '10 days', now() + interval '80 days', m.id
    FROM large.organizations o, generate_series(1, CASE o WHEN 1 THEN 50 ELSE o % 2 END) n, generate_series(1, 3) k,
        LATERAL (SELECT id FROM large.members WHERE o = o.o AND place = 1) m;
-- Each agent waits for a yes to what it asked for last.
INSERT INTO approvals (id, organization_id, agent_id, key_id, kind, change, seen, request, request_hash, expires_at)
    SELECT large.id('approval', row_number() OVER (ORDER BY k.id)), k.organization_id, k.agent_id, k.id, 'makes_admin',
        '{"risks": ["makes_admin"], "plan": null, "events": [], "elsewhere": [], "lose": 0, "losers": [], "lately": 0,
            "needs": "admin", "seen": ""}', '', '', sha256(k.id::text::bytea), now() + interval '1 day'
    FROM (SELECT DISTINCT ON (agent_id) * FROM keys ORDER BY agent_id, id) k;
INSERT INTO invitations (id, organization_id, address, name, role_id, token_hash, created_at, expires_at, used_at)
    SELECT large.id('invitation', n), o.id, 'invited' || n || '@example.com', 'Invited ' || n, large.id('role', o * 10 + 5),
        large.hash('invitation', n), t.at, t.at + interval '7 days', CASE WHEN n % 2 = 0 THEN t.at + interval '1 day' END
    FROM generate_series(1, :people / 5) n
    CROSS JOIN LATERAL (SELECT now() - large.dice(40, n) * interval '30 days' AS at) t
    JOIN large.organizations o ON o.o = 1 + floor(large.dice(41, n) ^ 5 * :organizations)::int;
INSERT INTO access_requests (id, organization_id, app_id, membership_id, person_id, why, created_at, expires_at)
    SELECT large.id('request', m.n), o.id, large.id('app', 1000 + a), m.id, p.id, 'For the month''s end', now(),
        now() + interval '30 days'
    FROM large.members m JOIN large.people p USING (p) JOIN large.organizations o USING (o)
    CROSS JOIN LATERAL (SELECT 3 + 5 * floor(large.dice(42, m.n) * (o.apps / 5))::int AS a) a
    WHERE m.o = 1 AND NOT m.is_ended AND large.dice(43, m.n) < 0.02;
INSERT INTO jobs (id, organization_id, kind, app_id, key, created_at, next_at, done_at)
    SELECT large.id('job', j), a.owner, 'tell_signed_out', a.id, 'tell ' || j, now() - interval '1 hour',
        now() - interval '1 hour', now() - interval '59 minutes'
    FROM generate_series(1, :sessions / 100) j
    JOIN large.apps a ON a.n = 1001 + j % (:people / 333 + 1);
INSERT INTO pending_requests (id, browser_hash, continue_at, created_at, expires_at)
    SELECT large.id('pending', n), large.hash('browser', n), '/continue', now(), now() + interval '1 hour'
    FROM generate_series(1, :sessions / 200) n;
INSERT INTO passkey_steps (id, browser_hash, data, created_at, expires_at)
    SELECT large.id('step', n), large.hash('browser', n), '{}', now(), now() + interval '5 minutes'
    FROM generate_series(1, :sessions / 200) n;
INSERT INTO tries (kind, what, counted, held_until, kept_until)
    SELECT 'password', large.hash('try', n), 1, now(), now() + interval '1 hour' FROM generate_series(1, :sessions / 100) n;

\echo the log
CREATE TABLE large.log AS
    SELECT l, large.id('entry', l) AS id, large.dice(50, l) AS what,
        now() - (1 - (l::float8 / :entries) ^ 0.7) * interval '360 days' AS at,
        CASE WHEN large.dice(51, l) < 1 / 3.0 THEN 1 + floor(large.dice(52, l) * firsts)::int
            ELSE firsts + 1 + floor(large.dice(52, l) * (every_one - firsts))::int END AS n
    FROM generate_series(1, :entries) l,
        (SELECT count(*) FILTER (WHERE o = 1) AS firsts, count(*) AS every_one FROM large.opened) c;
ANALYZE large.log;
INSERT INTO audit_log (id, organization_id, at, kind, actor, actor_id, actor_name, person_id, reference, key_id, details)
    SELECT l.id, CASE WHEN what < 0.97 THEN a.served END, l.at,
        CASE WHEN what < 0.72 THEN 'app_opened' WHEN what < 0.82 THEN 'app_refused' WHEN what < 0.90 THEN 'app_signed_out'
            WHEN what < 0.95 THEN 'group_member_added' WHEN what < 0.97 THEN 'app_changed' ELSE 'session_started' END,
        CASE WHEN by_agent THEN 'agent' ELSE 'person' END,
        CASE WHEN what < 0.90 THEN a.member WHEN by_agent THEN large.id('agent', 1000 + of_50) WHEN what < 0.97 THEN f.id END,
        CASE WHEN what < 0.90 THEN p.name WHEN by_agent THEN 'agent-' || of_50 WHEN what < 0.97 THEN 'Ana Duarte' END,
        CASE WHEN what < 0.90 OR what >= 0.97 THEN p.id END,
        CASE WHEN what BETWEEN 0.72 AND 0.82 THEN upper(substr(md5('reference' || l), 1, 10)) END,
        CASE WHEN by_agent THEN large.id('key', (1000 + of_50) * 10 + 1) END,
        CASE WHEN what < 0.72 THEN jsonb_build_object('app', app.it, 'scopes', '["openid", "email", "profile"]'::jsonb,
                'without', '[]'::jsonb, 'sign_in', large.id('signed in', l), 'with', '[{"sign_in": "passkey"}]'::jsonb)
            WHEN what < 0.82 THEN jsonb_build_object('app', app.it, 'reason', 'no_access')
            WHEN what < 0.90 THEN jsonb_build_object('app', app.it, 'sign_in', large.id('signed in', l))
            WHEN what < 0.95 THEN jsonb_build_object('group', jsonb_build_object('id', large.id('group', a.o * 1000 + 1),
                'name', 'everyone', 'title', 'Everyone'), 'member', jsonb_build_object('id', a.member, 'name', p.name))
            WHEN what < 0.97 THEN jsonb_build_object('app', app.it, 'changes',
                '[{"field": "title", "from": "App", "to": "The app"}]'::jsonb)
            ELSE '{"by": "passkey"}' END
    FROM large.log l JOIN large.opened a USING (n) JOIN large.people p USING (p)
    LEFT JOIN large.members f ON f.o = a.o AND f.place = 1
    CROSS JOIN LATERAL (SELECT jsonb_build_object('id', a.app, 'name', 'app-' || a.app_n % 1000,
        'title', 'App ' || a.app_n % 1000) AS it) app
    -- What is changed in the first organization, its agents change.
    CROSS JOIN LATERAL (SELECT 1 + l.l % 50 AS of_50, a.o = 1 AND what >= 0.95 AND what < 0.97 AS by_agent) agent
    ORDER BY l.l;
-- What the triggers `about` and `last_opened` would have written.
INSERT INTO audit_log_about (organization_id, about, at, entry_id)
    SELECT DISTINCT e.organization_id, (named #>> '{}')::uuid, e.at, e.id
    FROM audit_log e, jsonb_path_query(e.details,
        'strict $.** ? (@ like_regex "^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$")') AS named
    WHERE e.organization_id IS NOT NULL;
INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
    SELECT DISTINCT ON (organization_id, actor_id, app) organization_id, actor_id, app, at, details #>> '{app,name}',
        details #>> '{app,title}'
    FROM audit_log, LATERAL (SELECT (details #>> '{app,id}')::uuid AS app) a
    WHERE kind = 'app_opened' ORDER BY organization_id, actor_id, app, at DESC;

\echo indexes
SELECT made_by FROM large.indexes ORDER BY name \gexec
DROP SCHEMA large CASCADE;

-- Nothing held these rows against the keys between tables, so it is done here.
\echo what points to nothing
CREATE TABLE public.points_to_nothing (key text, count bigint);
SELECT format('INSERT INTO public.points_to_nothing SELECT %L, count(*) FROM %s a WHERE %s AND NOT EXISTS (SELECT FROM %s b
        WHERE %s)', conrelid::regclass || ' ' || conname, conrelid::regclass, string_agg(format('a.%I IS NOT NULL', f.attname), ' AND '),
        confrelid::regclass, string_agg(format('b.%I = a.%I', t.attname, f.attname), ' AND '))
    FROM pg_constraint c CROSS JOIN LATERAL unnest(c.conkey, c.confkey) AS k (own, other)
        JOIN pg_attribute f ON f.attrelid = c.conrelid AND f.attnum = k.own
        JOIN pg_attribute t ON t.attrelid = c.confrelid AND t.attnum = k.other
    WHERE c.contype = 'f' AND c.connamespace = 'hallkeep'::regnamespace GROUP BY c.oid \gexec
DELETE FROM public.points_to_nothing WHERE count = 0;
TABLE public.points_to_nothing;
SELECT count(*) > 0 AS is_wrong FROM public.points_to_nothing \gset
DROP TABLE public.points_to_nothing;
\if :is_wrong
    \warn 'The rows above point to others that are not there. scripts/large.sql has to be mended.'
    \quit 3
\endif
