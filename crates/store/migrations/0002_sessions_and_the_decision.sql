-- What the decision on who gets in reads that the first migration did not hold.

-- How long the person was away, at the longest: since the session began and up to `last_seen_at`,
-- and for a proof, between it and the beginning of the session, which can have replaced the one it
-- was proven in. An organization that wants people to sign in again after an hour away has to see
-- that hour, also when they came back to another organization first.
ALTER TABLE sessions ADD COLUMN idle_seconds integer NOT NULL DEFAULT 0
    CHECK (idle_seconds >= 0);
ALTER TABLE session_proofs ADD COLUMN idle_seconds integer NOT NULL DEFAULT 0
    CHECK (idle_seconds >= 0);

-- Someone whose membership has ended does not see which apps their former organization uses. So that
-- they can be told that it ended, and not that they never belonged, the decision looks up whom an
-- app serves as it looks up the app.
CREATE POLICY find_app ON app_organizations FOR SELECT USING (scope_purpose() = 'find_app');

-- Proving something more makes a new session in place of the old one, and what was signed in to with
-- the old one goes on with the new one. A session is replaced once.
ALTER TABLE sessions ADD COLUMN replaces uuid CONSTRAINT sessions_replaces_key UNIQUE;

CREATE OR REPLACE FUNCTION one_way() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    was jsonb := to_jsonb(OLD);
    becomes jsonb := to_jsonb(NEW);
    name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['organization_id', 'served_organization_id', 'person_id',
        'membership_id', 'group_id', 'app_id', 'app_session_id', 'agent_id', 'auth_time', 'methods',
        'replaces']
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
