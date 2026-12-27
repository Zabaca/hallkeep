-- Some apps read who somebody is only from the ID token. What the scopes `profile` and `email` ask for goes to
-- userinfo, and with this into the ID token too.
ALTER TABLE oidc_connections ADD COLUMN profile_in_id_token boolean NOT NULL DEFAULT false;

-- Whether the app came to userinfo with a token of this sign-in, for whoever wonders why it knows no address.
-- Null when nobody looked: for a sign-in from before this, and one that an earlier version of the program made
-- while a new one was put in its place. So there is no default, and the program says false.
ALTER TABLE app_sessions ADD COLUMN asked_userinfo boolean;

-- As before, but that this is noted of a sign-in, once.
CREATE OR REPLACE FUNCTION one_way() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    was jsonb := to_jsonb(OLD);
    becomes jsonb := to_jsonb(NEW);
    name text;
    -- All that ever changes of what an app or an agent holds, or signed in with.
    its_end text[] := ARRAY['session_id', 'used_at', 'last_used_at', 'revoked_at', 'ended_at',
        'expires_at', 'salt', 'asked_userinfo'];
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
    -- That an app came to userinfo is noted once, and only of a sign-in where that is looked at.
    IF was -> 'asked_userinfo' IS DISTINCT FROM becomes -> 'asked_userinfo'
        AND (was -> 'asked_userinfo' = 'false' AND becomes -> 'asked_userinfo' = 'true') IS NOT TRUE
    THEN
        RAISE EXCEPTION '%.asked_userinfo is set once', TG_TABLE_NAME
            USING ERRCODE = 'restrict_violation';
    END IF;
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
