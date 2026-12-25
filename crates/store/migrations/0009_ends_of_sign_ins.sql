-- What refresh tokens, the ends of sign-ins to apps and the queue of jobs need that the first
-- migrations did not hold.
--
-- A sign-in to an app ends in many ways: the app sends a token that was used before, the person signs
-- out, their membership ends, an operator disables them, the app is removed. So what an end takes with
-- it, and that the app is told, is not left to each of them to remember. The database does it.
--
-- Someone can begin sign-ins without number, and nobody who takes access away may have to wait for
-- that. So a sign-in is over at once when what it rests on is gone, whatever its own row says
-- (`sign_in_is_over`), and its end is written down later, by a job, some hundreds at a time.

-- Refresh tokens ----------------------------------------------------------------------------------

ALTER TABLE refresh_tokens
    -- As in `auth_codes`: what the app is told each time it refreshes.
    ADD COLUMN id_token_claims text[] NOT NULL DEFAULT '{}',
    ADD COLUMN userinfo_claims text[] NOT NULL DEFAULT '{}',
    -- The next token is made of this one and the salt, so that an app that lost the answer gets the
    -- same one again. Neither is enough alone: not the token, which may be in a log of the app's, and
    -- not this row, which has the token only as a hash. It is here for half a minute after the token
    -- was used, since whoever has it and one used token has the next.
    ADD COLUMN salt bytea CHECK (octet_length(salt) = 32);

CREATE INDEX refresh_tokens_salted ON refresh_tokens (used_at) WHERE salt IS NOT NULL;

CREATE POLICY upkeep_changes ON refresh_tokens FOR UPDATE
    USING (scope_purpose() = 'upkeep' AND salt IS NOT NULL)
    WITH CHECK (scope_purpose() = 'upkeep' AND salt IS NULL);

-- As before, but that the salt comes and goes.
CREATE OR REPLACE FUNCTION one_way() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    was jsonb := to_jsonb(OLD);
    becomes jsonb := to_jsonb(NEW);
    name text;
    -- All that ever changes of what an app or an agent holds, or signed in with.
    its_end text[] := ARRAY['session_id', 'used_at', 'last_used_at', 'revoked_at', 'ended_at',
        'expires_at', 'salt'];
BEGIN
    IF TG_TABLE_NAME IN ('app_sessions', 'auth_codes', 'refresh_tokens', 'keys')
        AND was - its_end IS DISTINCT FROM becomes - its_end THEN
        RAISE EXCEPTION 'of a row in % only its end changes', TG_TABLE_NAME
            USING ERRCODE = 'restrict_violation';
    END IF;
    FOREACH name IN ARRAY ARRAY['organization_id', 'served_organization_id', 'person_id',
        'membership_id', 'group_id', 'app_id', 'replaces']
    LOOP
        IF was ->> name IS DISTINCT FROM becomes ->> name THEN
            RAISE EXCEPTION '%.% never changes', TG_TABLE_NAME, name
                USING ERRCODE = 'restrict_violation';
        END IF;
    END LOOP;
    FOREACH name IN ARRAY ARRAY['used_at', 'revoked_at', 'ended_at', 'done_at'] LOOP
        -- A membership can begin again: see its own triggers.
        CONTINUE WHEN TG_TABLE_NAME = 'memberships';
        IF was ->> name IS NOT NULL AND was ->> name IS DISTINCT FROM becomes ->> name THEN
            RAISE EXCEPTION '%.% is set once', TG_TABLE_NAME, name
                USING ERRCODE = 'restrict_violation';
        END IF;
    END LOOP;
    -- The browser session can be removed from under an app session, and exchanged only for the one
    -- that took its place.
    IF becomes ->> 'session_id' IS NOT NULL
        AND was ->> 'session_id' IS DISTINCT FROM becomes ->> 'session_id'
        AND NOT EXISTS (
            SELECT FROM hallkeep.sessions
            WHERE id = (becomes ->> 'session_id')::uuid
                AND replaces = (was ->> 'session_id')::uuid)
    THEN
        RAISE EXCEPTION '%.session_id never changes', TG_TABLE_NAME
            USING ERRCODE = 'restrict_violation';
    END IF;
    IF (becomes ->> 'expires_at')::timestamptz > (was ->> 'expires_at')::timestamptz THEN
        RAISE EXCEPTION '%.expires_at never moves later', TG_TABLE_NAME
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;

-- What a sign-in rests on -------------------------------------------------------------------------

-- An app is open to an organization on a ground, which is another one each time the app was turned off
-- or opened to it anew. So one row of the app's says that all that rested on the ground before is over,
-- whatever number of people that is.
ALTER TABLE apps ADD COLUMN open_id uuid NOT NULL DEFAULT gen_random_uuid();
ALTER TABLE app_organizations ADD COLUMN open_id uuid NOT NULL DEFAULT gen_random_uuid();

-- Null when the app is not open to the organization, is off or is gone.
CREATE FUNCTION ground(app uuid, organization uuid) RETURNS uuid LANGUAGE sql STABLE AS $$
    SELECT md5(a.open_id::text || o.open_id::text)::uuid
    FROM hallkeep.apps a JOIN hallkeep.app_organizations o ON o.app_id = a.id
    WHERE a.id = app AND o.served_organization_id = organization AND a.disabled_at IS NULL
$$;

-- That a member is let in to an app, from their first sign-in there until they lose access to it. All
-- their sign-ins to it name this row. It is ended when they lose access, by whatever way, or its ground
-- goes, and with that every one of them is over. When they have access again their next sign-in makes
-- another row, so what was over stays over. There is one for a member and an app, however often they
-- sign in, so to end it is quick.
CREATE TABLE admissions (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    -- No foreign key: it is there until the ends are written down, and the app may be gone by then.
    app_id uuid NOT NULL,
    membership_id uuid NOT NULL,
    person_id uuid NOT NULL,
    ground uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    FOREIGN KEY (organization_id, membership_id, person_id)
        REFERENCES memberships (organization_id, id, person_id)
);

CREATE UNIQUE INDEX admissions_open ON admissions (organization_id, membership_id, app_id)
    WHERE ended_at IS NULL;
CREATE INDEX admissions_open_of_app ON admissions (app_id, organization_id, ground)
    WHERE ended_at IS NULL;
CREATE INDEX admissions_open_of_person ON admissions (person_id) WHERE ended_at IS NULL;
-- Those of which the ends are not written down yet.
CREATE INDEX admissions_ended ON admissions (app_id, organization_id) WHERE ended_at IS NOT NULL;

ALTER TABLE admissions ENABLE ROW LEVEL SECURITY;
ALTER TABLE admissions FORCE ROW LEVEL SECURITY;
-- Not for each that is ended: a hundred thousand can be, in one change.
CREATE TRIGGER one_way BEFORE UPDATE ON admissions FOR EACH ROW
    WHEN (OLD.ended_at IS NOT NULL
        OR (OLD.organization_id, OLD.app_id, OLD.membership_id, OLD.person_id)
            IS DISTINCT FROM (NEW.organization_id, NEW.app_id, NEW.membership_id, NEW.person_id))
    EXECUTE FUNCTION one_way();

CREATE FUNCTION stands(admission admissions) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT admission.ended_at IS NULL
        AND admission.ground IS NOT DISTINCT FROM
            hallkeep.ground(admission.app_id, admission.organization_id)
$$;

ALTER TABLE app_sessions
    -- No foreign key: the row it names goes before this one does.
    ADD COLUMN admission_id uuid,
    -- Whether the app was set to outlast signing out when this began. To change the setting changes no
    -- sign-in that there is.
    ADD COLUMN outlasts_sign_out boolean NOT NULL DEFAULT false,
    -- Closing or removing an app would remove these with it, one by one, and nobody would be told.
    DROP CONSTRAINT app_sessions_app_id_organization_id_fkey;

-- The open ones are found by whoever ends them, and are few beside all. Whoever takes several goes by
-- app and then by id, so that no two wait for each other.
DROP INDEX app_sessions_of_membership;
CREATE INDEX app_sessions_open_of_membership ON app_sessions (membership_id) WHERE ended_at IS NULL;
CREATE INDEX app_sessions_open_of_admission ON app_sessions (admission_id, id)
    WHERE ended_at IS NULL;
CREATE INDEX app_sessions_open_of_session ON app_sessions (session_id, app_id, id)
    WHERE ended_at IS NULL;
CREATE INDEX app_sessions_open_since ON app_sessions (created_at) WHERE ended_at IS NULL;
CREATE INDEX app_sessions_ended ON app_sessions (ended_at) WHERE ended_at IS NOT NULL;

-- `ending` is no scope that the program opens: it is not among the names in `System`. The functions
-- below take it for as long as they run, because whoever ends a sign-in is mostly not allowed to see
-- where its app is told.
CREATE POLICY person_reads ON admissions FOR SELECT USING (person_id = scope_person());
CREATE POLICY ending ON admissions USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON app_sessions FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_changes ON app_sessions FOR UPDATE USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON auth_codes FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_changes ON auth_codes FOR UPDATE USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON refresh_tokens FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_changes ON refresh_tokens FOR UPDATE USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON sessions FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON apps FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON app_organizations FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON access FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON group_members FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON oidc_connections FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON subjects FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_creates ON jobs FOR INSERT WITH CHECK (scope_purpose() = 'ending'
    AND kind IN ('tell_signed_out', 'end_sign_ins_to_app', 'end_sign_ins_of_session'));

-- Whether a sign-in goes on when the person signs out of Hallkeep: it was begun so, and the app holds
-- a refresh token that works.
CREATE FUNCTION outlasts(sign_in app_sessions) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT sign_in.outlasts_sign_out AND EXISTS (
        SELECT FROM hallkeep.refresh_tokens t WHERE t.app_session_id = sign_in.id
            AND t.used_at IS NULL AND t.revoked_at IS NULL AND t.expires_at > now())
$$;

-- What decides whether a sign-in to an app still counts. `ended_at` alone does not say.
CREATE FUNCTION sign_in_is_over(sign_in app_sessions) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT sign_in.ended_at IS NOT NULL
        OR NOT EXISTS (
            SELECT FROM hallkeep.admissions a
            WHERE a.id = sign_in.admission_id AND hallkeep.stands(a))
        OR (NOT hallkeep.outlasts(sign_in) AND EXISTS (
            SELECT FROM hallkeep.sessions s
            WHERE s.id = sign_in.session_id AND s.revoked_at IS NOT NULL))
$$;

-- What a person's own scope may add codes and tokens to. Without the session: whoever adds one looks at
-- that while they hold the sign-in, and one that outlasts signing out has no token for a moment while
-- it is given the next.
CREATE OR REPLACE FUNCTION person_app_sessions() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT s.id FROM app_sessions s JOIN admissions a ON a.id = s.admission_id
    WHERE s.membership_id IN (SELECT person_memberships()) AND s.ended_at IS NULL AND stands(a);
END;

-- The lock for what gives access: a grant, a role in an app that it is for, a group, or a member's
-- place in one. Whoever begins a sign-in shares those by which they are let in, and whoever takes one
-- away has it alone until their transaction ends: of the two, one sees what the other did. They wait in
-- turn, so those who begin one after another are not in the way of an end, and nobody waits for a change
-- that is not about them. It comes after the person and the session. Nothing is locked to turn an app
-- off: a sign-in that begins meanwhile rests on the ground from before.
CREATE FUNCTION lock_of(what text) RETURNS bigint LANGUAGE sql IMMUTABLE
    RETURN hashtextextended(what, 9);

-- Lets a sign-in begin only for someone who has access now, and has it rest on that.
CREATE FUNCTION let_in() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    here uuid := hallkeep.ground(NEW.app_id, NEW.organization_id);
    way record;
    is_let_in boolean := false;
BEGIN
    NEW.admission_id := NULL;
    FOR way IN
        SELECT g.id, g.role_id, g.group_id FROM hallkeep.access g
        WHERE here IS NOT NULL AND g.organization_id = NEW.organization_id
            AND g.app_id = NEW.app_id
            AND (g.membership_id = NEW.membership_id OR g.group_id IN (
                SELECT m.group_id FROM hallkeep.group_members m
                WHERE m.organization_id = NEW.organization_id
                    AND m.membership_id = NEW.membership_id))
        ORDER BY g.group_id NULLS FIRST, g.id
    LOOP
        PERFORM pg_advisory_xact_lock_shared(hallkeep.lock_of('access ' || way.id));
        IF way.role_id IS NOT NULL THEN
            PERFORM pg_advisory_xact_lock_shared(hallkeep.lock_of('role ' || way.role_id));
        END IF;
        IF way.group_id IS NOT NULL THEN
            PERFORM pg_advisory_xact_lock_shared(hallkeep.lock_of('group ' || way.group_id));
            PERFORM pg_advisory_xact_lock_shared(
                hallkeep.lock_of('member ' || way.group_id || ' ' || NEW.membership_id));
        END IF;
        -- Only now, so that it sees what was done while this waited.
        PERFORM FROM hallkeep.access g WHERE g.id = way.id AND (g.group_id IS NULL OR EXISTS (
            SELECT FROM hallkeep.group_members m
            WHERE m.organization_id = NEW.organization_id AND m.group_id = g.group_id
                AND m.membership_id = NEW.membership_id));
        is_let_in := FOUND;
        EXIT WHEN is_let_in;
    END LOOP;
    IF NOT is_let_in THEN
        -- The walls answer first, and then `refuse_without_access`.
        RETURN NEW;
    END IF;
    PERFORM set_config('hallkeep.system', 'ending', true);
    SELECT id INTO NEW.admission_id FROM hallkeep.admissions
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.membership_id
            AND app_id = NEW.app_id AND ended_at IS NULL AND ground = here;
    IF NOT FOUND THEN
        -- One on an older ground makes room. If it is `here` that is older, this one is not let in.
        UPDATE hallkeep.admissions SET ended_at = now()
            WHERE organization_id = NEW.organization_id AND membership_id = NEW.membership_id
                AND app_id = NEW.app_id AND ended_at IS NULL AND ground <> here
                AND here = hallkeep.ground(NEW.app_id, NEW.organization_id);
        INSERT INTO hallkeep.admissions
                (id, organization_id, app_id, membership_id, person_id, ground)
            VALUES (gen_random_uuid(), NEW.organization_id, NEW.app_id, NEW.membership_id,
                NEW.person_id, here)
            ON CONFLICT DO NOTHING;
        SELECT id INTO NEW.admission_id FROM hallkeep.admissions
            WHERE organization_id = NEW.organization_id AND membership_id = NEW.membership_id
                AND app_id = NEW.app_id AND ended_at IS NULL AND ground = here;
    END IF;
    NEW.outlasts_sign_out := EXISTS (
        SELECT FROM hallkeep.oidc_connections
        WHERE app_id = NEW.app_id AND offline_access AND outlasts_sign_out);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NEW;
END
$$;

CREATE TRIGGER let_in BEFORE INSERT ON app_sessions FOR EACH ROW EXECUTE FUNCTION let_in();

CREATE FUNCTION refuse_without_access() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'the member has no access to the app'
        USING ERRCODE = 'restrict_violation', CONSTRAINT = 'access_ended';
END
$$;

CREATE TRIGGER without_access AFTER INSERT ON app_sessions
    FOR EACH ROW WHEN (NEW.admission_id IS NULL) EXECUTE FUNCTION refuse_without_access();

-- Taking access away ------------------------------------------------------------------------------

-- Where an app is told that sign-ins to it are over (`ToldAt` in `core`). Null for one that is not.
CREATE FUNCTION told_at(app uuid) RETURNS jsonb LANGUAGE sql STABLE AS $$
    SELECT jsonb_build_object(
        'app', jsonb_build_object('id', a.id, 'name', a.name, 'title', a.title),
        'owner', a.organization_id,
        'address', c.tell_sign_out_address,
        'client_id', c.client_id)
    FROM hallkeep.apps a
    JOIN hallkeep.oidc_connections c ON c.organization_id = a.organization_id AND c.app_id = a.id
    WHERE a.id = app AND c.tell_sign_out_address IS NOT NULL
$$;

-- The same for whoever tells an app, by now. While the app is there it says itself where it wants to be
-- told, and whether. What was known when the sign-in ended counts only once the app is gone.
CREATE FUNCTION told_now(app uuid, known jsonb) RETURNS jsonb LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    told jsonb := known;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    PERFORM FROM hallkeep.apps WHERE id = app;
    IF FOUND THEN
        told := hallkeep.told_at(app);
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN told;
END
$$;

-- Queues the work of writing down what ended with admissions of an organization to an app
-- (`Work::EndSignInsToApp`). Each time anew, because one that is under way may have passed by what is
-- over only now.
CREATE FUNCTION queue_ends(organization uuid, app uuid, told jsonb) RETURNS void LANGUAGE sql AS $$
    INSERT INTO hallkeep.jobs (id, organization_id, kind, data, key)
    VALUES (gen_random_uuid(), organization, 'end_sign_ins_to_app',
        jsonb_build_object('app', app, 'told', told), 'end_sign_ins ' || gen_random_uuid())
$$;

-- Ends the admissions that rest on what is about to be taken away, and on nothing else: a grant
-- (`access`), a role in an app of the organization's (`role`), a group (`group`), or a member's place in
-- one (`member`, with their membership). Whoever takes it away calls this first. It asks about those
-- whom it concerns and nobody else, however many the organization has.
--
-- Someone with two ways in keeps their admission when one is taken, so no two may be taken at once. The
-- changes of one organization are made one after the other. A role goes in every organization that has
-- the app, so whoever takes it has the lock for the ways to that app alone, and all others share it.
CREATE FUNCTION end_admissions_by(what text, which uuid, membership uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
    given uuid[];
    apps uuid[];
    lost record;
BEGIN
    -- What is another organization's is not taken away by this one, and it learns nothing of it.
    IF what = 'role' THEN
        PERFORM FROM hallkeep.roles WHERE id = which AND organization_id = own AND app_id IS NOT NULL;
        IF NOT FOUND THEN
            RETURN;
        END IF;
    END IF;
    PERFORM pg_advisory_xact_lock(
        hallkeep.lock_of(concat_ws(' ', what, which::text, membership::text)));
    PERFORM set_config('hallkeep.system', 'ending', true);
    given := CASE what
        WHEN 'access' THEN ARRAY(
            SELECT id FROM hallkeep.access WHERE id = which AND organization_id = own)
        WHEN 'role' THEN '{}'
        ELSE ARRAY(SELECT id FROM hallkeep.access WHERE group_id = which AND organization_id = own)
    END;
    IF what = 'role' THEN
        PERFORM pg_advisory_xact_lock(hallkeep.lock_of('ways ' || app_id))
            FROM hallkeep.roles WHERE id = which;
        -- In every organization that the app is open to.
        given := ARRAY(SELECT id FROM hallkeep.access WHERE role_id = which);
    ELSE
        apps := ARRAY(
            SELECT DISTINCT app_id FROM hallkeep.access WHERE id = ANY (given) ORDER BY app_id);
        PERFORM pg_advisory_xact_lock_shared(hallkeep.lock_of('ways ' || app))
            FROM unnest(apps) WITH ORDINALITY AS a (app, place) ORDER BY place;
    END IF;
    FOR lost IN
        WITH theirs AS MATERIALIZED (
            SELECT g.organization_id, g.app_id, g.membership_id FROM hallkeep.access g
            WHERE g.id = ANY (given) AND g.membership_id IS NOT NULL
            UNION
            SELECT g.organization_id, g.app_id, m.membership_id FROM hallkeep.access g
            JOIN hallkeep.group_members m
                ON m.organization_id = g.organization_id AND m.group_id = g.group_id
            WHERE g.id = ANY (given) AND (membership IS NULL OR m.membership_id = membership)
        ), held AS MATERIALIZED (
            SELECT a.id FROM hallkeep.admissions a JOIN theirs t
                ON a.organization_id = t.organization_id AND a.app_id = t.app_id
                    AND a.membership_id = t.membership_id
            WHERE a.ended_at IS NULL
                AND NOT EXISTS (
                    SELECT FROM hallkeep.access g
                    WHERE g.organization_id = t.organization_id AND g.app_id = t.app_id
                        AND g.membership_id = t.membership_id AND g.id <> ALL (given))
                AND NOT EXISTS (
                    SELECT FROM hallkeep.group_members m
                    JOIN hallkeep.access g
                        ON g.organization_id = m.organization_id AND g.group_id = m.group_id
                    WHERE m.organization_id = t.organization_id
                        AND m.membership_id = t.membership_id AND g.app_id = t.app_id
                        AND g.id <> ALL (given))
            -- In one order for all who end several, so that no two wait for each other.
            ORDER BY a.id FOR NO KEY UPDATE OF a
        ), ended AS (
            UPDATE hallkeep.admissions a SET ended_at = now() FROM held h WHERE a.id = h.id
            RETURNING a.organization_id, a.app_id
        )
        SELECT DISTINCT organization_id, app_id FROM ended
    LOOP
        PERFORM hallkeep.queue_ends(lost.organization_id, lost.app_id,
            hallkeep.told_at(lost.app_id));
    END LOOP;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;

-- What goes with a role is found by it.
CREATE INDEX access_of_role ON access (role_id) WHERE role_id IS NOT NULL;

-- Writing down the ends of all that rests on an app being open to an organization, or to any. Whoever
-- closes or removes it calls this first, while it is known where the app is told. That they are over
-- comes of the ground being gone.
CREATE FUNCTION queue_ends_to(app uuid, served uuid) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    told jsonb;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    told := hallkeep.told_at(app);
    PERFORM hallkeep.queue_ends(o.served_organization_id, app, told)
        FROM hallkeep.app_organizations o
        WHERE o.app_id = app AND (served IS NULL OR o.served_organization_id = served)
            AND EXISTS (
                SELECT FROM hallkeep.admissions a
                WHERE a.app_id = app AND a.organization_id = o.served_organization_id
                    AND a.ended_at IS NULL);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;

-- The same for the organization that owns the app, which sees nothing of the others and gets no answer,
-- and for one that it is open to, about itself.
CREATE FUNCTION queue_ends_to_own(app uuid, served uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    PERFORM FROM hallkeep.app_organizations
        WHERE app_id = app AND (served IS NULL OR served_organization_id = served)
            AND hallkeep.scope_organization() IN (organization_id, served);
    IF FOUND THEN
        PERFORM hallkeep.queue_ends_to(app, served);
    END IF;
END
$$;

CREATE FUNCTION leave_the_ground() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.open_id := gen_random_uuid();
    RETURN NEW;
END
$$;

CREATE TRIGGER disables BEFORE UPDATE ON apps
    FOR EACH ROW WHEN (OLD.disabled_at IS NULL AND NEW.disabled_at IS NOT NULL)
    EXECUTE FUNCTION leave_the_ground();

CREATE FUNCTION queue_ends_to_disabled() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM hallkeep.queue_ends_to(NEW.id, NULL);
    RETURN NULL;
END
$$;

CREATE TRIGGER disabled AFTER UPDATE ON apps
    FOR EACH ROW WHEN (OLD.disabled_at IS NULL AND NEW.disabled_at IS NOT NULL)
    EXECUTE FUNCTION queue_ends_to_disabled();

-- These two as before, but that they end what the sign-ins rest on, and not each of them. Whoever
-- begins a sign-in holds the person and the membership, so none is missed.
CREATE FUNCTION end_admissions_of(person uuid, membership uuid) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    lost record;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    FOR lost IN
        WITH held AS MATERIALIZED (
            SELECT id FROM hallkeep.admissions
            WHERE person_id = person AND ended_at IS NULL
                AND (membership IS NULL OR membership_id = membership)
            ORDER BY id FOR NO KEY UPDATE
        )
        UPDATE hallkeep.admissions a SET ended_at = now() FROM held h WHERE a.id = h.id
        RETURNING a.organization_id, a.app_id
    LOOP
        PERFORM hallkeep.queue_ends(lost.organization_id, lost.app_id,
            hallkeep.told_at(lost.app_id));
    END LOOP;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;

CREATE OR REPLACE FUNCTION empty_ended_membership() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.membership_roles
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    DELETE FROM hallkeep.group_members
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    DELETE FROM hallkeep.access
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    PERFORM hallkeep.end_admissions_of(NEW.person_id, NEW.id);
    RETURN NULL;
END
$$;

CREATE OR REPLACE FUNCTION end_sessions_of_disabled() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    -- Also for those that would outlast signing out.
    PERFORM hallkeep.end_admissions_of(NEW.id, NULL);
    UPDATE hallkeep.sessions SET revoked_at = NEW.disabled_at
        WHERE person_id = NEW.id AND revoked_at IS NULL;
    RETURN NULL;
END
$$;

-- Writing the ends down ---------------------------------------------------------------------------

-- Queues the work of writing down what ended with a session that was signed out of
-- (`Work::EndSignInsOfSession`). Whoever puts another session in the place of one moves its sign-ins
-- over first, and so ends none.
CREATE FUNCTION queue_ends_of_session() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    INSERT INTO hallkeep.jobs (id, person_id, kind, data, key)
    SELECT gen_random_uuid(), NEW.person_id, 'end_sign_ins_of_session',
        jsonb_build_object('session', NEW.id), 'end_sign_ins ' || NEW.id
    WHERE EXISTS (
        SELECT FROM hallkeep.app_sessions WHERE session_id = NEW.id AND ended_at IS NULL);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE TRIGGER revoked AFTER UPDATE ON sessions
    FOR EACH ROW WHEN (OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL)
    EXECUTE FUNCTION queue_ends_of_session();

-- Queues telling the apps that these sign-ins are over (`Work::TellSignedOut`), at `known` or where
-- each app is told now. The same end waits once. An app that never exchanged its code does not know
-- the sign-in, and is not told.
CREATE FUNCTION tell_apps(sign_ins uuid[], known jsonb) RETURNS void LANGUAGE sql AS $$
    INSERT INTO hallkeep.jobs (id, organization_id, kind, app_id, data, key)
    SELECT gen_random_uuid(), s.organization_id, 'tell_signed_out', s.app_id,
        t.told || jsonb_build_object('subject', u.subject, 'sign_in', s.sid),
        'signed_out ' || s.sid
    FROM hallkeep.app_sessions s
    CROSS JOIN LATERAL (SELECT coalesce(known, hallkeep.told_at(s.app_id)) AS told) t
    JOIN hallkeep.subjects u
        ON u.organization_id = (t.told ->> 'owner')::uuid AND u.person_id = s.person_id
    WHERE s.id = ANY (sign_ins) AND NOT EXISTS (
        SELECT FROM hallkeep.auth_codes o WHERE o.app_session_id = s.id AND o.used_at IS NULL)
    ORDER BY s.id
    ON CONFLICT DO NOTHING
$$;

-- What was given for a sign-in ends with it: its code can be exchanged no more, and its refresh
-- tokens are worth nothing.
CREATE FUNCTION end_what_they_gave() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    ended uuid[];
BEGIN
    SELECT array_agg(b.id) INTO ended FROM becomes b JOIN was w ON w.id = b.id
        WHERE w.ended_at IS NULL AND b.ended_at IS NOT NULL;
    IF ended IS NULL THEN
        RETURN NULL;
    END IF;
    PERFORM set_config('hallkeep.system', 'ending', true);
    -- First, while it still shows whether the code was ever exchanged.
    PERFORM hallkeep.tell_apps(ended, NULL);
    UPDATE hallkeep.auth_codes c SET used_at = b.ended_at FROM becomes b
        WHERE c.app_session_id = b.id AND b.id = ANY (ended) AND c.used_at IS NULL;
    UPDATE hallkeep.refresh_tokens t SET revoked_at = b.ended_at FROM becomes b
        WHERE t.app_session_id = b.id AND b.id = ANY (ended) AND t.revoked_at IS NULL;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE TRIGGER ended AFTER UPDATE ON app_sessions
    REFERENCING OLD TABLE AS was NEW TABLE AS becomes
    FOR EACH STATEMENT EXECUTE FUNCTION end_what_they_gave();

-- Writes down the end of the next sign-ins of this organization to an app that rest on nothing any
-- more, and forgets the admissions they rested on. False when there are none left. It goes by the
-- admissions, so it reads nothing of those who still have access.
CREATE FUNCTION end_sign_ins_to_app(app uuid, known jsonb, up_to integer) RETURNS boolean
LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
    over uuid[];
    ended uuid[];
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    -- One statement, so that an app turned on again in between does not take those let in since. Either
    -- side of the ground there is now, because the index finds those and not what is unequal.
    over := ARRAY(
        WITH now AS MATERIALIZED (SELECT hallkeep.ground(app, own) AS ground)
        (SELECT id FROM hallkeep.admissions
            WHERE app_id = app AND organization_id = own AND ended_at IS NOT NULL LIMIT up_to)
        UNION ALL (SELECT id FROM hallkeep.admissions
            WHERE app_id = app AND organization_id = own AND ended_at IS NULL
                AND (SELECT n.ground FROM now n) IS NULL LIMIT up_to)
        UNION ALL (SELECT id FROM hallkeep.admissions a
            WHERE app_id = app AND organization_id = own AND ended_at IS NULL
                AND a.ground < (SELECT n.ground FROM now n) LIMIT up_to)
        UNION ALL (SELECT id FROM hallkeep.admissions a
            WHERE app_id = app AND organization_id = own AND ended_at IS NULL
                AND a.ground > (SELECT n.ground FROM now n) LIMIT up_to));
    ended := ARRAY(
        SELECT s.id FROM hallkeep.app_sessions s
        WHERE s.admission_id = ANY (over) AND s.ended_at IS NULL
        ORDER BY s.id LIMIT up_to FOR NO KEY UPDATE OF s);
    -- What was known when access was lost goes first: the app may be gone.
    PERFORM hallkeep.tell_apps(ended, known);
    UPDATE hallkeep.app_sessions SET ended_at = now() WHERE id = ANY (ended) AND ended_at IS NULL;
    IF cardinality(ended) < up_to THEN
        PERFORM FROM hallkeep.admissions WHERE id = ANY (over) ORDER BY id FOR UPDATE;
        DELETE FROM hallkeep.admissions WHERE id = ANY (over);
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN cardinality(over) > 0;
END
$$;

-- The same for what this person began with a session that was signed out of. An app that outlasts that
-- is told, and its sign-in goes on without the session. One that also lost what it rests on is left to
-- `end_sign_ins_to_app`, which knows where to tell the app.
CREATE FUNCTION end_sign_ins_of_session(session uuid, up_to integer) RETURNS boolean
LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    theirs uuid[];
    outlast uuid[];
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    theirs := ARRAY(
        SELECT s.id FROM hallkeep.app_sessions s
        WHERE s.person_id = hallkeep.scope_person() AND s.session_id = session AND s.ended_at IS NULL
            AND EXISTS (
                SELECT FROM hallkeep.admissions a
                WHERE a.id = s.admission_id AND hallkeep.stands(a))
            AND EXISTS (
                SELECT FROM hallkeep.sessions o WHERE o.id = session AND o.revoked_at IS NOT NULL)
        ORDER BY s.app_id, s.id LIMIT up_to FOR NO KEY UPDATE OF s);
    -- Only now that they are held, so that no token is given meanwhile.
    outlast := ARRAY(
        SELECT s.id FROM hallkeep.app_sessions s
        WHERE s.id = ANY (theirs) AND hallkeep.outlasts(s) ORDER BY s.id);
    PERFORM hallkeep.tell_apps(outlast, NULL);
    UPDATE hallkeep.app_sessions SET session_id = NULL WHERE id = ANY (outlast);
    UPDATE hallkeep.app_sessions SET ended_at = now()
        WHERE id = ANY (theirs) AND id <> ALL (outlast) AND ended_at IS NULL;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN cardinality(theirs) > 0;
END
$$;

-- Upkeep: what is over goes after a time, and so do the sign-ins that nobody ended.
CREATE POLICY upkeep_reads ON app_sessions FOR SELECT USING (scope_purpose() = 'upkeep');
CREATE POLICY upkeep_removes ON app_sessions FOR DELETE USING (scope_purpose() = 'upkeep'
    AND (ended_at IS NOT NULL OR created_at < now() - interval '1 hour'));
ALTER POLICY upkeep_reads ON front_sessions USING (scope_purpose() = 'upkeep');
-- A session that is over by its time stays while a sign-in hangs on it, because signing out in that
-- browser still ends those.
ALTER POLICY upkeep_removes ON sessions USING (
    scope_purpose() = 'upkeep' AND expires_at < now() AND NOT EXISTS (
        SELECT FROM app_sessions s WHERE s.session_id = sessions.id AND s.ended_at IS NULL));

-- Jobs --------------------------------------------------------------------------------------------

-- What goes to the same place is one line, and has its share of the places with what else goes to the
-- same organization (`Line` in `core`). What goes to nobody that is known is a line of its own.
ALTER TABLE jobs
    ADD COLUMN line text COLLATE "C" NOT NULL GENERATED ALWAYS AS (kind || ' ' || coalesce(
        app_id::text, organization_id::text, person_id::text, key)) STORED,
    ADD COLUMN share text COLLATE "C" NOT NULL GENERATED ALWAYS AS (
        kind || ' ' || coalesce(data ->> 'owner', organization_id::text, '')) STORED,
    -- When the place answered for the first time that it does not take this one.
    ADD COLUMN refused_at timestamptz;

-- From one line to the next, without a look at all that waits in each.
CREATE INDEX jobs_waiting_line ON jobs (line, next_at, id) WHERE done_at IS NULL;
DROP INDEX jobs_waiting;

-- The lines whose place was silent the last time, each until it answers. It names no one but the place,
-- and only the runner reads it.
CREATE TABLE silent_lines (
    line text COLLATE "C" PRIMARY KEY,
    -- When it failed for the first time since something last got there.
    since timestamptz NOT NULL,
    failures integer NOT NULL DEFAULT 1 CHECK (failures > 0),
    -- Nothing is taken from the line before this.
    next_at timestamptz NOT NULL,
    -- Whether one was taken since, to see if it works again.
    trying boolean NOT NULL DEFAULT false
);

ALTER TABLE silent_lines ENABLE ROW LEVEL SECURITY;
ALTER TABLE silent_lines FORCE ROW LEVEL SECURITY;
CREATE POLICY jobs ON silent_lines USING (scope_purpose() = 'jobs');
CREATE POLICY ending_reads ON silent_lines FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_removes ON silent_lines FOR DELETE USING (scope_purpose() = 'ending');

-- An app that is told at another address from now on is not kept waiting for the silence of the last.
CREATE FUNCTION begin_line_anew() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    DELETE FROM hallkeep.silent_lines WHERE line = 'tell_signed_out ' || NEW.app_id;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE TRIGGER told_elsewhere AFTER UPDATE ON oidc_connections
    FOR EACH ROW WHEN (OLD.tell_sign_out_address IS DISTINCT FROM NEW.tell_sign_out_address)
    EXECUTE FUNCTION begin_line_anew();

-- Signing keys that sign no more ------------------------------------------------------------------

-- An app that signs someone out says who with the token it got when they signed in. That can be months
-- old, and its key gone from what is published. So the public half of a key stays, to know our own
-- tokens by, and the private half goes when it always did.
ALTER TABLE signing_keys ALTER COLUMN private_key DROP NOT NULL;
ALTER TABLE signing_keys DROP CONSTRAINT signing_keys_state_check;
ALTER TABLE signing_keys ADD CONSTRAINT signing_keys_state_check
    CHECK (state IN ('next', 'active', 'retired', 'past'));
ALTER TABLE signing_keys ADD CONSTRAINT signing_keys_past_check
    CHECK ((state = 'past') = (private_key IS NULL));
