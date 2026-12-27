-- The report on somebody who left: what they had, what ended with it, and what is left to do. It is made
-- once, in the change that ends the membership, because nobody can put it together afterwards.
--
-- While this runs nobody signs in, so it reads nothing that can be large. What the audit log has already, and
-- what came of telling apps, is read by the program after it has started (`read_log_further`,
-- `note_told_before`).

-- `report` is `Departure` in `core`, with everything as it was called then. It is never changed. What an app
-- was told since is beside it, and which files still name the person is looked up.
CREATE TABLE departures (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    membership_id uuid NOT NULL,
    at timestamptz NOT NULL,
    -- By the database's own clock, as sign-ins are: whichever began before this ended with it.
    made_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    report jsonb NOT NULL CHECK (jsonb_typeof(report) = 'object'),
    UNIQUE (organization_id, id),
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
CREATE INDEX departures_of_membership ON departures (membership_id, made_at);
CREATE INDEX departures_by_age ON departures (organization_id, at);

-- One for each app that is told of it, or was still to be told of an earlier end. The log says of an app that
-- it could not be told, and not of whom.
CREATE TABLE departure_apps (
    organization_id uuid NOT NULL REFERENCES organizations,
    departure_id uuid NOT NULL,
    app_id uuid NOT NULL,
    told_at timestamptz,
    -- When telling it of a sign-in was given up, and why.
    not_told_at timestamptz,
    why text,
    PRIMARY KEY (organization_id, departure_id, app_id),
    FOREIGN KEY (organization_id, departure_id) REFERENCES departures (organization_id, id)
        ON DELETE CASCADE
);

-- The same of each member and app whatever sign-in it was, for whoever leaves after an app could not be told.
CREATE TABLE last_told (
    organization_id uuid NOT NULL REFERENCES organizations,
    membership_id uuid NOT NULL,
    app_id uuid NOT NULL,
    told_at timestamptz,
    not_told_at timestamptz,
    why text,
    PRIMARY KEY (organization_id, membership_id, app_id),
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);

-- When somebody opened an app last, from the audit log and for as long as that is kept. In the log itself it
-- takes reading all of a person's entries, and that can be a hundred thousand.
CREATE TABLE last_opened (
    organization_id uuid NOT NULL REFERENCES organizations,
    membership_id uuid NOT NULL,
    app_id uuid NOT NULL,
    at timestamptz NOT NULL,
    -- As the app was called then. It can be gone.
    name text NOT NULL,
    title text NOT NULL,
    PRIMARY KEY (organization_id, membership_id, app_id),
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
) WITH (fillfactor = 80);

-- How far the log from before this was read for that, the newest first. An organization without a row has all
-- of it.
CREATE TABLE log_to_read (
    organization_id uuid PRIMARY KEY REFERENCES organizations,
    known_since timestamptz NOT NULL DEFAULT now(),
    -- The entry that was read last.
    before_at timestamptz NOT NULL DEFAULT 'infinity',
    before_id uuid NOT NULL DEFAULT 'ffffffff-ffff-ffff-ffff-ffffffffffff'
);

-- The organizations of which it is not read yet what came of telling apps before this. That is known from the
-- jobs, which are kept for 30 days.
CREATE TABLE told_to_read (
    organization_id uuid PRIMARY KEY REFERENCES organizations
);

-- The files of which a plan was applied, and whom that named. The next plan of a file is refused when one of
-- them has left.
CREATE TABLE known_files (
    organization_id uuid NOT NULL REFERENCES organizations,
    file text NOT NULL CHECK (length(file) BETWEEN 1 AND 200),
    PRIMARY KEY (organization_id, file)
);
CREATE TABLE named_in_files (
    organization_id uuid NOT NULL,
    file text NOT NULL,
    membership_id uuid NOT NULL,
    PRIMARY KEY (organization_id, file, membership_id),
    FOREIGN KEY (organization_id, file) REFERENCES known_files ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
CREATE INDEX named_in_files_of_membership ON named_in_files (organization_id, membership_id);

-- Whom a text of a file named that was planned since, and not applied. Whoever may read can plan, so it says
-- nothing against what was applied, and only a file that sets something or was applied has any.
CREATE TABLE named_in_plans (
    organization_id uuid NOT NULL REFERENCES organizations,
    file text NOT NULL CHECK (length(file) BETWEEN 1 AND 200),
    membership_id uuid NOT NULL,
    planned_at timestamptz NOT NULL,
    PRIMARY KEY (organization_id, file, membership_id),
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
CREATE INDEX named_in_plans_of_membership ON named_in_plans (organization_id, membership_id);

-- When somebody who had left came back.
ALTER TABLE memberships ADD COLUMN back_since timestamptz;

DO $$
DECLARE
    name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['departures', 'departure_apps', 'last_told', 'last_opened', 'log_to_read',
        'told_to_read', 'known_files', 'named_in_files', 'named_in_plans']
    LOOP
        EXECUTE format('ALTER TABLE hallkeep.%I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE hallkeep.%I FORCE ROW LEVEL SECURITY', name);
        CONTINUE WHEN name = 'departures';
        EXECUTE format('CREATE TRIGGER one_way BEFORE UPDATE ON hallkeep.%I
            FOR EACH ROW EXECUTE FUNCTION hallkeep.one_way()', name);
    END LOOP;
    FOREACH name IN ARRAY ARRAY['departures', 'departure_apps', 'last_told', 'last_opened', 'log_to_read',
        'told_to_read']
    LOOP
        EXECUTE format('CREATE POLICY organization_reads ON hallkeep.%I FOR SELECT
            USING (organization_id = scope_organization())', name);
    END LOOP;
    FOREACH name IN ARRAY ARRAY['departures', 'departure_apps'] LOOP
        EXECUTE format('CREATE POLICY organization_creates ON hallkeep.%I FOR INSERT
            WITH CHECK (organization_id = scope_organization())', name);
    END LOOP;
    -- They go with the log.
    FOREACH name IN ARRAY ARRAY['departures', 'last_opened'] LOOP
        EXECUTE format('CREATE POLICY organization_removes ON hallkeep.%I FOR DELETE
            USING (organization_id = scope_organization() AND at < audit_kept_since(organization_id))', name);
    END LOOP;
    FOREACH name IN ARRAY ARRAY['known_files', 'named_in_files', 'named_in_plans'] LOOP
        EXECUTE format('CREATE POLICY organization ON hallkeep.%I
            USING (organization_id = scope_organization())', name);
    END LOOP;
    -- What the functions below read and write for whoever may not.
    FOREACH name IN ARRAY ARRAY['departures', 'departure_apps', 'last_told', 'last_opened', 'log_to_read',
        'front_checks']
    LOOP
        EXECUTE format('CREATE POLICY ending_reads ON hallkeep.%I FOR SELECT
            USING (scope_purpose() = ''ending'')', name);
    END LOOP;
    FOREACH name IN ARRAY ARRAY['departure_apps', 'last_told', 'last_opened', 'log_to_read'] LOOP
        EXECUTE format('CREATE POLICY ending_changes ON hallkeep.%I FOR UPDATE
            USING (scope_purpose() = ''ending'')', name);
    END LOOP;
    FOREACH name IN ARRAY ARRAY['last_told', 'last_opened'] LOOP
        EXECUTE format('CREATE POLICY ending_creates ON hallkeep.%I FOR INSERT
            WITH CHECK (scope_purpose() = ''ending'')', name);
    END LOOP;
END
$$;
CREATE TRIGGER never_changed BEFORE UPDATE ON departures
    FOR EACH ROW EXECUTE FUNCTION refuse('the report on somebody who left is not changed');
CREATE POLICY organization_removes ON last_told FOR DELETE USING (organization_id = scope_organization()
    AND greatest(told_at, not_told_at) < audit_kept_since(organization_id));
CREATE POLICY ending_removes ON log_to_read FOR DELETE USING (scope_purpose() = 'ending');
CREATE POLICY upkeep_reads ON log_to_read FOR SELECT USING (scope_purpose() = 'upkeep');
CREATE POLICY organization_removes ON told_to_read FOR DELETE USING (organization_id = scope_organization());
CREATE POLICY upkeep_reads ON told_to_read FOR SELECT USING (scope_purpose() = 'upkeep');

-- What somebody opened ------------------------------------------------------------------------------

-- Whoever signs in may not write what belongs to the organization, so this takes `ending` for it, as in 0009.
CREATE FUNCTION note_last_opened() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    INSERT INTO hallkeep.last_opened AS o (organization_id, membership_id, app_id, at, name, title)
    SELECT NEW.organization_id, NEW.actor_id, (NEW.details #>> '{app,id}')::uuid, NEW.at,
        NEW.details #>> '{app,name}', NEW.details #>> '{app,title}'
    ON CONFLICT (organization_id, membership_id, app_id) DO UPDATE
        SET at = excluded.at, name = excluded.name, title = excluded.title
        WHERE o.at < excluded.at;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;
CREATE TRIGGER last_opened AFTER INSERT ON audit_log FOR EACH ROW
    WHEN (NEW.kind = 'app_opened' AND NEW.actor = 'person' AND NEW.actor_id IS NOT NULL
        AND NEW.organization_id IS NOT NULL)
    EXECUTE FUNCTION note_last_opened();

ALTER TABLE organizations NO FORCE ROW LEVEL SECURITY;
ALTER TABLE log_to_read NO FORCE ROW LEVEL SECURITY;
ALTER TABLE told_to_read NO FORCE ROW LEVEL SECURITY;
INSERT INTO log_to_read (organization_id) SELECT id FROM organizations;
INSERT INTO told_to_read (organization_id) SELECT id FROM organizations;
ALTER TABLE told_to_read FORCE ROW LEVEL SECURITY;
ALTER TABLE log_to_read FORCE ROW LEVEL SECURITY;
ALTER TABLE organizations FORCE ROW LEVEL SECURITY;

-- Reads so many more entries of this organization's log, the newest first. Of two times for the same app the
-- later one stays, so whoever signs in meanwhile loses nothing by it. False when all of it is read, or
-- another copy is at it.
CREATE FUNCTION read_log_further(up_to integer) RETURNS boolean LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
    since timestamptz := hallkeep.audit_kept_since(own);
    todo hallkeep.log_to_read;
    entries integer;
    last_at timestamptz;
    last_id uuid;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    SELECT * INTO todo FROM hallkeep.log_to_read WHERE organization_id = own FOR UPDATE SKIP LOCKED;
    IF NOT FOUND THEN
        PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
        RETURN false;
    END IF;
    WITH part AS MATERIALIZED (
        SELECT l.id, l.at, l.kind, l.actor, l.actor_id, l.details FROM hallkeep.audit_log l
        WHERE l.organization_id = own AND (l.at, l.id) < (todo.before_at, todo.before_id)
            AND l.at >= since
        ORDER BY l.at DESC, l.id DESC LIMIT up_to
    ), written AS (
        INSERT INTO hallkeep.last_opened AS o (organization_id, membership_id, app_id, at, name, title)
        SELECT DISTINCT ON (p.actor_id, p.details #>> '{app,id}')
            own, p.actor_id, (p.details #>> '{app,id}')::uuid, p.at,
            p.details #>> '{app,name}', p.details #>> '{app,title}'
        FROM part p
        WHERE p.kind = 'app_opened' AND p.actor = 'person' AND p.actor_id IS NOT NULL
        ORDER BY p.actor_id, p.details #>> '{app,id}', p.at DESC
        ON CONFLICT (organization_id, membership_id, app_id) DO UPDATE
            SET at = excluded.at, name = excluded.name, title = excluded.title
            WHERE o.at < excluded.at
    )
    SELECT count(*), min(p.at), (array_agg(p.id ORDER BY p.at, p.id))[1]
        INTO entries, last_at, last_id FROM part p;
    IF entries < up_to THEN
        DELETE FROM hallkeep.log_to_read WHERE organization_id = own;
    ELSE
        UPDATE hallkeep.log_to_read SET before_at = last_at, before_id = last_id,
            known_since = least(known_since, last_at) WHERE organization_id = own;
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN entries >= up_to;
END
$$;

-- What apps are told ----------------------------------------------------------------------------------

-- Whose sign-in an app is told of, and when that began. Null in work from before this, and then the sign-in
-- itself says it.
ALTER TABLE jobs ADD COLUMN membership_id uuid, ADD COLUMN began_at timestamptz;
CREATE INDEX jobs_telling_of ON jobs (membership_id)
    WHERE done_at IS NULL AND kind = 'tell_signed_out';

CREATE INDEX admissions_ended_of_member ON admissions (membership_id) WHERE ended_at IS NOT NULL;

-- Why a place was silent the last time.
ALTER TABLE silent_lines ADD COLUMN why text;

-- As in 0009, but for whose it is.
CREATE OR REPLACE FUNCTION tell_apps(sign_ins uuid[], known jsonb) RETURNS void LANGUAGE sql AS $$
    INSERT INTO hallkeep.jobs (id, organization_id, kind, app_id, data, key, membership_id, began_at)
    SELECT gen_random_uuid(), s.organization_id, 'tell_signed_out', s.app_id,
        t.told || jsonb_build_object('subject', u.subject, 'sign_in', s.sid),
        'signed_out ' || s.sid, s.membership_id, s.created_at
    FROM hallkeep.app_sessions s
    CROSS JOIN LATERAL (SELECT coalesce(known, hallkeep.told_at(s.app_id)) AS told) t
    JOIN hallkeep.subjects u
        ON u.organization_id = (t.told ->> 'owner')::uuid AND u.person_id = s.person_id
    WHERE s.id = ANY (sign_ins) AND NOT EXISTS (
        SELECT FROM hallkeep.auth_codes o WHERE o.app_session_id = s.id AND o.used_at IS NULL)
    ORDER BY s.id
    ON CONFLICT DO NOTHING
$$;

-- Whoever ends a membership has this alone from before it looks at what is still to be told until the report
-- is there, and whoever is done telling an app shares it. So nothing that is told meanwhile is missed.
CREATE FUNCTION lock_of_telling(member uuid) RETURNS bigint LANGUAGE sql IMMUTABLE
    RETURN hallkeep.lock_of('telling ' || member);

-- What came of telling an app that a sign-in is over. An app that wants to be told no more by then was not
-- told, and nothing went wrong.
CREATE FUNCTION note_told() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    member uuid := NEW.membership_id;
    began timestamptz := NEW.began_at;
    told timestamptz;
    not_told timestamptz;
BEGIN
    IF NEW.last_error IS NOT NULL THEN
        not_told := NEW.done_at;
    ELSIF hallkeep.told_now(NEW.app_id, OLD.data) IS NOT NULL THEN
        told := NEW.done_at;
    ELSE
        RETURN NULL;
    END IF;
    PERFORM set_config('hallkeep.system', 'ending', true);
    IF member IS NULL THEN
        SELECT s.membership_id, s.created_at INTO member, began FROM hallkeep.app_sessions s
            WHERE s.sid = (OLD.data ->> 'sign_in')::uuid;
    END IF;
    IF member IS NOT NULL THEN
        PERFORM pg_advisory_xact_lock_shared(hallkeep.lock_of_telling(member));
        INSERT INTO hallkeep.last_told AS l
            (organization_id, membership_id, app_id, told_at, not_told_at, why)
        VALUES (NEW.organization_id, member, NEW.app_id, told, not_told, NEW.last_error)
        ON CONFLICT (organization_id, membership_id, app_id) DO UPDATE SET
            told_at = greatest(l.told_at, excluded.told_at),
            not_told_at = greatest(l.not_told_at, excluded.not_told_at),
            why = coalesce(excluded.why, l.why);
        UPDATE hallkeep.departure_apps a SET
            told_at = greatest(a.told_at, told),
            not_told_at = greatest(a.not_told_at, not_told),
            why = coalesce(NEW.last_error, a.why)
        FROM hallkeep.departures d
        WHERE d.organization_id = NEW.organization_id AND d.membership_id = member
            AND d.made_at >= began AND a.organization_id = d.organization_id
            AND a.departure_id = d.id AND a.app_id = NEW.app_id;
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;
CREATE TRIGGER told AFTER UPDATE ON jobs FOR EACH ROW
    WHEN (OLD.done_at IS NULL AND NEW.done_at IS NOT NULL AND NEW.kind = 'tell_signed_out'
        AND NEW.app_id IS NOT NULL AND NEW.organization_id IS NOT NULL)
    EXECUTE FUNCTION note_told();

-- The same for what was done before this: each app of this organization, the sign-in it was told of, when that
-- was done, and why it was given up, if it was. A sign-in is removed a day after its end, and then the log says
-- whose it was. An app that does not want to be told now may not have been told then either.
CREATE FUNCTION note_told_before(apps uuid[], sign_ins uuid[], done timestamptz[], whys text[]) RETURNS void
LANGUAGE plpgsql SET enable_seqscan = off SET jit = off AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    WITH ended AS MATERIALIZED (
        SELECT * FROM unnest(apps, sign_ins, done, whys) AS e (app, sign_in, at, why)
    ), listens AS MATERIALIZED (
        SELECT one.app, hallkeep.told_now(one.app, NULL) IS NOT NULL AS is_told
        FROM (SELECT DISTINCT app FROM ended) one
    ), whose AS MATERIALIZED (
        SELECT e.app, e.at, e.why, coalesce(
            (SELECT s.membership_id FROM hallkeep.app_sessions s
                WHERE s.sid = e.sign_in AND s.organization_id = own),
            (SELECT l.actor_id FROM hallkeep.audit_log_about o
                CROSS JOIN LATERAL (
                    SELECT * FROM hallkeep.audit_log WHERE id = o.entry_id OFFSET 0) l
                WHERE o.organization_id = own AND o.about = e.sign_in
                    AND l.kind = 'app_opened' AND l.actor = 'person' LIMIT 1)) AS member
        FROM ended e
    ), came_of_it AS (
        SELECT w.member, w.app, max(w.at) FILTER (WHERE w.why IS NULL AND n.is_told) AS told_at,
            max(w.at) FILTER (WHERE w.why IS NOT NULL) AS not_told_at,
            (array_agg(w.why ORDER BY w.at DESC) FILTER (WHERE w.why IS NOT NULL))[1] AS why
        FROM whose w JOIN listens n ON n.app = w.app
        JOIN hallkeep.memberships m ON m.organization_id = own AND m.id = w.member
        GROUP BY w.member, w.app
    )
    INSERT INTO hallkeep.last_told AS l
        (organization_id, membership_id, app_id, told_at, not_told_at, why)
    SELECT own, c.member, c.app, c.told_at, c.not_told_at, c.why FROM came_of_it c
    WHERE num_nonnulls(c.told_at, c.not_told_at) > 0
    -- In one order, for two copies that are at it.
    ORDER BY c.member, c.app
    ON CONFLICT (organization_id, membership_id, app_id) DO UPDATE SET
        told_at = greatest(l.told_at, excluded.told_at),
        not_told_at = greatest(l.not_told_at, excluded.not_told_at),
        why = CASE WHEN l.not_told_at >= excluded.not_told_at THEN l.why
            ELSE coalesce(excluded.why, l.why) END;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;

-- Which apps are still to be told of this member's sign-ins that began by then, with what went wrong the last
-- time: with this one, or with the app when it has been silent since before. A sign-in whose end is not
-- written down yet counts, and so does one that is not over. `called` is the app as it is told: its id, its
-- name and its title.
CREATE FUNCTION still_to_tell(member uuid, began_by timestamptz)
RETURNS TABLE (app uuid, why text, called jsonb)
LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    RETURN QUERY
    WITH waiting AS MATERIALIZED (
        SELECT j.app_id, j.last_error, j.data -> 'app' AS called FROM hallkeep.jobs j
        WHERE j.membership_id = member AND j.organization_id = own AND j.done_at IS NULL
            AND j.kind = 'tell_signed_out' AND j.began_at <= began_by
        UNION ALL
        SELECT j.app_id, j.last_error, j.data -> 'app' FROM hallkeep.jobs j
        CROSS JOIN LATERAL (
            SELECT s.membership_id, s.created_at FROM hallkeep.app_sessions s
            WHERE s.sid = (j.data ->> 'sign_in')::uuid OFFSET 0) s
        WHERE j.membership_id IS NULL AND j.organization_id = own AND j.done_at IS NULL
            AND j.kind = 'tell_signed_out' AND s.membership_id = member AND s.created_at <= began_by
    ), unwritten AS MATERIALIZED (
        -- One of each admission, however many sign-ins there are.
        SELECT DISTINCT a.app_id FROM (
            SELECT * FROM hallkeep.admissions
                WHERE organization_id = own AND membership_id = member AND ended_at IS NULL
            UNION ALL SELECT * FROM hallkeep.admissions
                WHERE organization_id = own AND membership_id = member AND ended_at IS NOT NULL) a
        CROSS JOIN LATERAL (
            SELECT FROM hallkeep.app_sessions s
            WHERE s.admission_id = a.id AND s.ended_at IS NULL AND s.created_at <= began_by
            LIMIT 1) s
        WHERE a.created_at <= began_by
    ), all_of_them AS (
        SELECT w.app_id, max(w.last_error) AS last_error,
            (array_agg(w.called) FILTER (WHERE w.called IS NOT NULL))[1] AS called
        FROM (
            SELECT * FROM waiting
            UNION ALL SELECT u.app_id, NULL, t.told -> 'app' FROM unwritten u
                CROSS JOIN LATERAL (SELECT hallkeep.told_now(u.app_id, NULL) AS told OFFSET 0) t
                WHERE t.told IS NOT NULL) w
        GROUP BY w.app_id
    )
    SELECT a.app_id, coalesce(a.last_error, l.why), a.called FROM all_of_them a
    LEFT JOIN hallkeep.silent_lines l ON l.line = 'tell_signed_out ' || a.app_id;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;
ALTER FUNCTION still_to_tell(uuid, timestamptz) SET enable_seqscan = off SET jit = off;

-- Of each of these apps: whether it is open to the organization, whether this member is signed in to it,
-- whether it is told when that ends, and whether a proxy asks about each request. The last two belong to
-- whoever has the app, and here it is told no more of them than that.
CREATE FUNCTION signed_in_to(member uuid, among uuid[])
RETURNS TABLE (app uuid, is_here boolean, is_open boolean, is_told boolean, is_asked_about boolean)
LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    RETURN QUERY
    SELECT one.id, o.app_id IS NOT NULL,
        o.app_id IS NOT NULL AND EXISTS (
            SELECT FROM hallkeep.admissions a
            CROSS JOIN LATERAL (
                SELECT FROM hallkeep.app_sessions s
                WHERE s.admission_id = a.id AND s.ended_at IS NULL
                    AND (hallkeep.outlasts(s) OR NOT EXISTS (
                        SELECT FROM hallkeep.sessions i
                        WHERE i.id = s.session_id AND i.revoked_at IS NOT NULL))
                LIMIT 1) s
            WHERE a.organization_id = own AND a.membership_id = member AND a.app_id = one.id
                AND a.ended_at IS NULL AND hallkeep.stands(a) OFFSET 0),
        o.app_id IS NOT NULL AND hallkeep.told_at(one.id) IS NOT NULL,
        o.app_id IS NOT NULL AND EXISTS (
            SELECT FROM hallkeep.front_checks f WHERE f.app_id = one.id)
    FROM unnest(among) AS one (id)
    LEFT JOIN hallkeep.app_organizations o
        ON o.app_id = one.id AND o.served_organization_id = own;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;
ALTER FUNCTION signed_in_to(uuid, uuid[]) SET enable_seqscan = off SET jit = off;
