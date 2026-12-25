-- What refresh tokens and the ends of sign-ins to apps need that the first migrations did not hold.
--
-- A sign-in to an app ends in many ways: the app sends a token that was used before, the person signs
-- out, their membership ends, an operator disables them, the app is removed. So what an end takes with
-- it, and that the app is told, is not left to each of them to remember. The database does it wherever
-- `ended_at` is set.

-- Refresh tokens ----------------------------------------------------------------------------------

ALTER TABLE refresh_tokens
    -- As in `auth_codes`: what the app is told each time it refreshes.
    ADD COLUMN id_token_claims text[] NOT NULL DEFAULT '{}',
    ADD COLUMN userinfo_claims text[] NOT NULL DEFAULT '{}',
    -- The next token is made of this one and the salt, so that an app that lost the answer gets the
    -- same one again. Neither is enough alone: not the token, which may be in a log of the app's, and
    -- not this row, which has the token only as a hash.
    ADD COLUMN salt bytea NOT NULL DEFAULT ''::bytea,
    ADD CHECK (octet_length(salt) IN (0, 32));

-- Ends --------------------------------------------------------------------------------------------

-- Whoever closes an app looks for its sign-ins, and so does the key that they hang on it by.
CREATE INDEX app_sessions_of_app ON app_sessions (app_id, organization_id);
CREATE INDEX app_sessions_open ON app_sessions (organization_id) WHERE ended_at IS NULL;

-- `ending` is no scope that the program opens: it is not among the names in `System`. The functions
-- below take it for as long as they run, because whoever ends a sign-in is mostly not allowed to see
-- where its app is told.
CREATE POLICY ending_reads ON app_sessions FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_changes ON app_sessions FOR UPDATE USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON auth_codes FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_changes ON auth_codes FOR UPDATE USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON refresh_tokens FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_changes ON refresh_tokens FOR UPDATE USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON apps FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON oidc_connections FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_reads ON subjects FOR SELECT USING (scope_purpose() = 'ending');
CREATE POLICY ending_creates ON jobs FOR INSERT
    WITH CHECK (scope_purpose() = 'ending' AND kind = 'tell_signed_out');

-- Queues telling an app that a sign-in to it is over (`Work::TellSignedOut` in `core`). The same end
-- waits once. An app that never exchanged its code does not know the sign-in, and is not told.
CREATE FUNCTION tell_app(sign_in uuid) RETURNS void LANGUAGE sql AS $$
    INSERT INTO hallkeep.jobs (id, organization_id, kind, app_id, data, key)
    SELECT gen_random_uuid(), s.organization_id, 'tell_signed_out', s.app_id,
        jsonb_build_object(
            'app', jsonb_build_object('id', a.id, 'name', a.name, 'title', a.title),
            'address', c.tell_sign_out_address,
            'client_id', c.client_id,
            'subject', u.subject,
            'sign_in', s.sid),
        'signed_out ' || s.sid
    FROM hallkeep.app_sessions s
    JOIN hallkeep.apps a ON a.id = s.app_id
    JOIN hallkeep.oidc_connections c ON c.organization_id = a.organization_id AND c.app_id = a.id
    JOIN hallkeep.subjects u ON u.organization_id = a.organization_id AND u.person_id = s.person_id
    WHERE s.id = sign_in AND c.tell_sign_out_address IS NOT NULL AND NOT EXISTS (
        SELECT FROM hallkeep.auth_codes o WHERE o.app_session_id = s.id AND o.used_at IS NULL)
    ON CONFLICT DO NOTHING
$$;

-- What was given for a sign-in ends with it: its code can be exchanged no more, and its refresh
-- tokens are worth nothing.
CREATE FUNCTION end_what_it_gave() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    -- First, while it still shows whether the code was ever exchanged.
    PERFORM hallkeep.tell_app(NEW.id);
    UPDATE hallkeep.auth_codes SET used_at = NEW.ended_at
        WHERE app_session_id = NEW.id AND used_at IS NULL;
    UPDATE hallkeep.refresh_tokens SET revoked_at = NEW.ended_at
        WHERE app_session_id = NEW.id AND revoked_at IS NULL;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE TRIGGER ended AFTER UPDATE ON app_sessions
    FOR EACH ROW WHEN (OLD.ended_at IS NULL AND NEW.ended_at IS NOT NULL)
    EXECUTE FUNCTION end_what_it_gave();

-- Signing out of Hallkeep ends the sign-ins to apps that were begun with the session. An app that is
-- set to outlast that, and holds a refresh token, is only told. Whoever puts another session in the
-- place of one moves its sign-ins over first, and so ends none.
--
-- Several sign-ins are always taken in the order of their ids, so that two who end some of the same do
-- not wait for each other.
CREATE FUNCTION end_sign_ins_of_session() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    sign_in uuid;
    outlasts boolean;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    FOR sign_in, outlasts IN
        SELECT s.id, EXISTS (
            SELECT FROM hallkeep.apps a
            JOIN hallkeep.oidc_connections c
                ON c.organization_id = a.organization_id AND c.app_id = a.id
            JOIN hallkeep.refresh_tokens t ON t.app_session_id = s.id
            WHERE a.id = s.app_id AND c.offline_access AND c.outlasts_sign_out
                AND t.used_at IS NULL AND t.revoked_at IS NULL AND t.expires_at > NEW.revoked_at)
        FROM hallkeep.app_sessions s
        WHERE s.person_id = NEW.person_id AND s.session_id = NEW.id AND s.ended_at IS NULL
        ORDER BY s.id FOR NO KEY UPDATE OF s
    LOOP
        IF outlasts THEN
            PERFORM hallkeep.tell_app(sign_in);
        ELSE
            UPDATE hallkeep.app_sessions SET ended_at = NEW.revoked_at WHERE id = sign_in;
        END IF;
    END LOOP;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE TRIGGER revoked AFTER UPDATE ON sessions
    FOR EACH ROW WHEN (OLD.revoked_at IS NULL AND NEW.revoked_at IS NOT NULL)
    EXECUTE FUNCTION end_sign_ins_of_session();

-- Ends the sign-ins of an organization that nobody would be let in with any more: those to an app
-- that the person has no access to now, and to one of its own apps that is turned off, whoever's they
-- are. It is asked for at the end of every change that takes something away.
CREATE FUNCTION end_sign_ins_without_access(at timestamptz) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    sign_in uuid;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    FOR sign_in IN
        SELECT s.id FROM hallkeep.app_sessions s
        WHERE s.id IN (
            SELECT o.id FROM hallkeep.app_sessions o
            WHERE o.organization_id = hallkeep.scope_organization() AND o.ended_at IS NULL
                AND NOT EXISTS (
                    SELECT FROM hallkeep.access g
                    WHERE g.organization_id = o.organization_id AND g.app_id = o.app_id
                        AND (g.membership_id = o.membership_id OR g.group_id IN (
                            SELECT m.group_id FROM hallkeep.group_members m
                            WHERE m.organization_id = o.organization_id
                                AND m.membership_id = o.membership_id)))
            UNION
            SELECT o.id FROM hallkeep.apps a JOIN hallkeep.app_sessions o ON o.app_id = a.id
            WHERE a.organization_id = hallkeep.scope_organization() AND a.disabled_at IS NOT NULL
                AND o.ended_at IS NULL)
        ORDER BY s.id FOR NO KEY UPDATE OF s
    LOOP
        UPDATE hallkeep.app_sessions SET ended_at = at WHERE id = sign_in AND ended_at IS NULL;
    END LOOP;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;

-- Ends every sign-in to an app, or those of one organization that it is open to. Only for the
-- organization that owns the app, which sees nothing of the others and gets no answer. The rows that
-- the sign-ins hang on are taken first, so that none begins meanwhile.
CREATE FUNCTION end_sign_ins_to_app(app uuid, served uuid, at timestamptz) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    sign_in uuid;
BEGIN
    PERFORM FROM hallkeep.app_organizations
        WHERE organization_id = hallkeep.scope_organization() AND app_id = app
            AND (served IS NULL OR served_organization_id = served)
        ORDER BY served_organization_id FOR UPDATE;
    IF NOT FOUND THEN
        RETURN;
    END IF;
    PERFORM set_config('hallkeep.system', 'ending', true);
    FOR sign_in IN
        SELECT id FROM hallkeep.app_sessions
        WHERE app_id = app AND (served IS NULL OR organization_id = served) AND ended_at IS NULL
        ORDER BY id FOR NO KEY UPDATE
    LOOP
        UPDATE hallkeep.app_sessions SET ended_at = at WHERE id = sign_in AND ended_at IS NULL;
    END LOOP;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;

-- These two as before, but in the same order as everyone else, and without the codes and tokens, which
-- end with the sign-ins now.
CREATE OR REPLACE FUNCTION empty_ended_membership() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.membership_roles
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    DELETE FROM hallkeep.group_members
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    DELETE FROM hallkeep.access
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    PERFORM FROM hallkeep.app_sessions
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id AND ended_at IS NULL
        ORDER BY id FOR NO KEY UPDATE;
    UPDATE hallkeep.app_sessions SET ended_at = NEW.ended_at
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id AND ended_at IS NULL;
    RETURN NULL;
END
$$;

CREATE OR REPLACE FUNCTION end_sessions_of_disabled() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE hallkeep.sessions SET revoked_at = NEW.disabled_at
        WHERE person_id = NEW.id AND revoked_at IS NULL;
    -- Also those that would outlast signing out.
    PERFORM FROM hallkeep.app_sessions WHERE person_id = NEW.id AND ended_at IS NULL
        ORDER BY id FOR NO KEY UPDATE;
    UPDATE hallkeep.app_sessions SET ended_at = NEW.disabled_at
        WHERE person_id = NEW.id AND ended_at IS NULL;
    RETURN NULL;
END
$$;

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
