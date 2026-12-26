-- The report on somebody who left: what they had, what ended with it, and what is left to do. It is made
-- once, in the change that ends the membership, because nobody can put it together afterwards.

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

-- One for each app that is told of it. Two people can sign in to an app from here and the app is told of
-- each, so what is said of an app in the log is not said of this person.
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

-- Whom the plan of a file named that was applied last. The next plan of that file is refused when one of them
-- has left.
CREATE TABLE named_in_files (
    organization_id uuid NOT NULL REFERENCES organizations,
    file text NOT NULL CHECK (length(file) BETWEEN 1 AND 200),
    membership_id uuid NOT NULL,
    PRIMARY KEY (organization_id, file, membership_id),
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
CREATE INDEX named_in_files_of_membership ON named_in_files (organization_id, membership_id);

ALTER TABLE departures ENABLE ROW LEVEL SECURITY;
ALTER TABLE departures FORCE ROW LEVEL SECURITY;
ALTER TABLE departure_apps ENABLE ROW LEVEL SECURITY;
ALTER TABLE departure_apps FORCE ROW LEVEL SECURITY;
ALTER TABLE last_opened ENABLE ROW LEVEL SECURITY;
ALTER TABLE last_opened FORCE ROW LEVEL SECURITY;
ALTER TABLE named_in_files ENABLE ROW LEVEL SECURITY;
ALTER TABLE named_in_files FORCE ROW LEVEL SECURITY;

CREATE TRIGGER never_changed BEFORE UPDATE ON departures
    FOR EACH ROW EXECUTE FUNCTION refuse('the report on somebody who left is not changed');
CREATE TRIGGER one_way BEFORE UPDATE ON departure_apps FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE TRIGGER one_way BEFORE UPDATE ON last_opened FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE TRIGGER one_way BEFORE UPDATE ON named_in_files FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization_reads ON departures FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON departures FOR INSERT
    WITH CHECK (organization_id = scope_organization());
-- It goes with the log.
CREATE POLICY organization_removes ON departures FOR DELETE
    USING (organization_id = scope_organization() AND at < audit_kept_since(organization_id));
CREATE POLICY ending_reads ON departures FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY organization_reads ON departure_apps FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON departure_apps FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY ending_reads ON departure_apps FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_changes ON departure_apps FOR UPDATE USING (scope_purpose() = 'ending');
CREATE POLICY organization_reads ON last_opened FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_removes ON last_opened FOR DELETE
    USING (organization_id = scope_organization() AND at < audit_kept_since(organization_id));
CREATE POLICY ending_reads ON last_opened FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_creates ON last_opened FOR INSERT WITH CHECK (scope_purpose() = 'ending');
CREATE POLICY ending_changes ON last_opened FOR UPDATE USING (scope_purpose() = 'ending');
CREATE POLICY organization ON named_in_files USING (organization_id = scope_organization());
CREATE POLICY ending_reads ON front_checks FOR SELECT USING (scope_purpose() = 'ending');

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

-- What the log has already.
ALTER TABLE audit_log NO FORCE ROW LEVEL SECURITY;
ALTER TABLE last_opened NO FORCE ROW LEVEL SECURITY;
INSERT INTO last_opened (organization_id, membership_id, app_id, at, name, title)
SELECT DISTINCT ON (l.organization_id, l.actor_id, l.details #>> '{app,id}')
    l.organization_id, l.actor_id, (l.details #>> '{app,id}')::uuid, l.at,
    l.details #>> '{app,name}', l.details #>> '{app,title}'
FROM audit_log l
WHERE l.kind = 'app_opened' AND l.actor = 'person' AND l.actor_id IS NOT NULL
    AND l.organization_id IS NOT NULL
ORDER BY l.organization_id, l.actor_id, l.details #>> '{app,id}', l.at DESC;
ALTER TABLE last_opened FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;

-- Of these apps, each that is open to the organization: whether this member is signed in to it, whether it is
-- told when that ends, and whether a proxy asks about each request. The last two belong to whoever has the
-- app, and here it is told no more of them than that.
CREATE FUNCTION signed_in_to(member uuid, among uuid[])
RETURNS TABLE (app uuid, is_open boolean, is_told boolean, is_asked_about boolean)
LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    RETURN QUERY
    SELECT o.app_id,
        EXISTS (
            SELECT FROM hallkeep.admissions a
            CROSS JOIN LATERAL (
                SELECT FROM hallkeep.app_sessions s
                WHERE s.admission_id = a.id AND s.ended_at IS NULL
                    AND (hallkeep.outlasts(s) OR NOT EXISTS (
                        SELECT FROM hallkeep.sessions i
                        WHERE i.id = s.session_id AND i.revoked_at IS NOT NULL))
                LIMIT 1) s
            WHERE a.organization_id = own AND a.membership_id = member AND a.app_id = o.app_id
                AND a.ended_at IS NULL AND hallkeep.stands(a) OFFSET 0),
        hallkeep.told_at(o.app_id) IS NOT NULL,
        EXISTS (SELECT FROM hallkeep.front_checks f WHERE f.app_id = o.app_id)
    FROM hallkeep.app_organizations o
    WHERE o.served_organization_id = own AND o.app_id = ANY (among);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;
ALTER FUNCTION signed_in_to(uuid, uuid[]) SET enable_seqscan = off SET jit = off;

-- Whose departure ended a sign-in, so that what came of telling the app can be said there. The job outlives the
-- sign-in's own row.
ALTER TABLE jobs ADD COLUMN departure_id uuid;
CREATE INDEX jobs_of_departure ON jobs (departure_id) WHERE departure_id IS NOT NULL;

-- As in 0009, but for that. A sign-in that began before somebody left and whose end is written down only now
-- ended by their leaving. One that they began after they came back did not.
CREATE OR REPLACE FUNCTION tell_apps(sign_ins uuid[], known jsonb) RETURNS void LANGUAGE sql AS $$
    INSERT INTO hallkeep.jobs (id, organization_id, kind, app_id, data, key, departure_id)
    SELECT gen_random_uuid(), s.organization_id, 'tell_signed_out', s.app_id,
        t.told || jsonb_build_object('subject', u.subject, 'sign_in', s.sid),
        'signed_out ' || s.sid, (
            SELECT d.id FROM hallkeep.departures d
            WHERE d.membership_id = s.membership_id AND d.made_at >= s.created_at
            ORDER BY d.made_at LIMIT 1)
    FROM hallkeep.app_sessions s
    CROSS JOIN LATERAL (SELECT coalesce(known, hallkeep.told_at(s.app_id)) AS told) t
    JOIN hallkeep.subjects u
        ON u.organization_id = (t.told ->> 'owner')::uuid AND u.person_id = s.person_id
    WHERE s.id = ANY (sign_ins) AND NOT EXISTS (
        SELECT FROM hallkeep.auth_codes o WHERE o.app_session_id = s.id AND o.used_at IS NULL)
    ORDER BY s.id
    ON CONFLICT DO NOTHING
$$;

-- An app that wanted to be told no more by then was not told, and nothing went wrong.
CREATE FUNCTION note_told() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    was_told boolean := NEW.last_error IS NULL AND hallkeep.told_now(NEW.app_id, OLD.data) IS NOT NULL;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    UPDATE hallkeep.departure_apps SET
        told_at = CASE WHEN was_told THEN greatest(told_at, NEW.done_at) ELSE told_at END,
        not_told_at = CASE WHEN NEW.last_error IS NULL THEN not_told_at
            ELSE greatest(not_told_at, NEW.done_at) END,
        why = coalesce(NEW.last_error, why)
    WHERE organization_id = NEW.organization_id AND departure_id = NEW.departure_id
        AND app_id = NEW.app_id;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;
CREATE TRIGGER told AFTER UPDATE ON jobs FOR EACH ROW
    WHEN (OLD.done_at IS NULL AND NEW.done_at IS NOT NULL AND NEW.departure_id IS NOT NULL)
    EXECUTE FUNCTION note_told();
