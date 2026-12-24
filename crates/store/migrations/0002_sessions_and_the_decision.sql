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

-- What an organization's outside login proved goes when the person leaves it. Otherwise it would count
-- again if they came back while the session was still open.
CREATE POLICY person_removes ON session_proofs FOR DELETE USING (
    person_id = scope_person() AND organization_id IS NOT NULL
    AND organization_id NOT IN (SELECT person_organizations()));

-- Disabling someone ends what they are signed in to, so that enabling them brings nothing of it back.
-- An operator does it, who can reach these rows only of someone who is disabled.
CREATE FUNCTION end_sessions_of_disabled() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE hallkeep.sessions SET revoked_at = NEW.disabled_at
        WHERE person_id = NEW.id AND revoked_at IS NULL;
    UPDATE hallkeep.app_sessions SET ended_at = NEW.disabled_at
        WHERE person_id = NEW.id AND ended_at IS NULL;
    RETURN NULL;
END
$$;

CREATE TRIGGER disabled AFTER UPDATE ON people
    FOR EACH ROW WHEN (OLD.disabled_at IS NULL AND NEW.disabled_at IS NOT NULL)
    EXECUTE FUNCTION end_sessions_of_disabled();

DO $$
DECLARE
    name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['sessions', 'app_sessions'] LOOP
        EXECUTE format('CREATE POLICY operator_reads ON hallkeep.%I FOR SELECT USING (
            scope_purpose() = ''operator'' AND person_id IN (
                SELECT id FROM people WHERE disabled_at IS NOT NULL))', name);
        EXECUTE format('CREATE POLICY operator_changes ON hallkeep.%I FOR UPDATE USING (
            scope_purpose() = ''operator'' AND person_id IN (
                SELECT id FROM people WHERE disabled_at IS NOT NULL))', name);
    END LOOP;
END
$$;
