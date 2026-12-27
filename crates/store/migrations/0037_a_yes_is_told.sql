-- A yes to a request for access is told to whoever asked, as a no is (ticket 26b).
--
-- Whoever gives access says yes, whichever way it is given, and whether or not their organization knew that
-- somebody asks. So it is noted where access begins. An organization still sees nothing of what somebody asked
-- for that is none of its own: only the functions of this file go by the scope `answering`.

ALTER TABLE asked_access
    -- When they were given access while they waited. It is only told while it is open to them. When the app
    -- opens for them, the row goes.
    ADD COLUMN yes_at timestamptz,
    ADD CONSTRAINT asked_access_one_answer CHECK (num_nonnulls(answered_at, yes_at) < 2);
-- Who waits for an app that a group is given.
CREATE INDEX asked_access_waiting ON asked_access (app_id) WHERE answered_at IS NULL AND yes_at IS NULL;

CREATE POLICY answering_reads ON asked_access FOR SELECT USING (scope_purpose() = 'answering');
CREATE POLICY answering_changes ON asked_access FOR UPDATE USING (scope_purpose() = 'answering');

-- Notes it for one who waits, for 30 days at most, and queues the letter (`Work::TellAnswer`). It does nothing
-- for anybody else. Whoever looks for one person's says that there is no answer in another way than the index above,
-- which with old counts Postgres would read from end to end for it.
CREATE FUNCTION say_yes(own uuid, member uuid, person uuid, app uuid) RETURNS void LANGUAGE sql AS $$
    WITH said AS (
        UPDATE hallkeep.asked_access q SET yes_at = now()
        WHERE q.person_id = person AND q.app_id = app AND num_nonnulls(q.answered_at, q.yes_at) = 0
            AND q.expires_at - interval '7 days' > now()
        RETURNING q.id)
    INSERT INTO hallkeep.jobs (id, organization_id, kind, data, key)
    SELECT gen_random_uuid(), own, 'tell_answer',
        jsonb_build_object('asked', s.id, 'member', member), 'answer to ' || s.id
    FROM said s
$$;

CREATE OR REPLACE FUNCTION access_answers() RETURNS trigger LANGUAGE plpgsql
SET enable_seqscan = off SET enable_nestloop = off SET jit = off AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    IF NEW.membership_id IS NOT NULL THEN
        DELETE FROM hallkeep.access_requests
            WHERE organization_id = NEW.organization_id AND app_id = NEW.app_id
                AND membership_id = NEW.membership_id;
        PERFORM set_config('hallkeep.system', 'answering', true);
        PERFORM hallkeep.say_yes(m.organization_id, m.id, m.person_id, NEW.app_id)
            FROM hallkeep.memberships m
            WHERE m.organization_id = NEW.organization_id AND m.id = NEW.membership_id;
    ELSE
        DELETE FROM hallkeep.access_requests r
            WHERE r.organization_id = NEW.organization_id AND r.app_id = NEW.app_id AND EXISTS (
                SELECT FROM hallkeep.group_members i
                WHERE i.organization_id = NEW.organization_id AND i.group_id = NEW.group_id
                    AND i.membership_id = r.membership_id);
        PERFORM set_config('hallkeep.system', 'answering', true);
        -- Each table is gone through once, as above, and none when nobody waits.
        IF EXISTS (SELECT FROM hallkeep.asked_access q
                WHERE q.app_id = NEW.app_id AND q.answered_at IS NULL AND q.yes_at IS NULL) THEN
            PERFORM hallkeep.say_yes(m.organization_id, m.id, m.person_id, NEW.app_id)
                FROM hallkeep.asked_access q
                JOIN hallkeep.memberships m
                    ON m.organization_id = NEW.organization_id AND m.person_id = q.person_id
                JOIN hallkeep.group_members i ON i.organization_id = NEW.organization_id
                    AND i.group_id = NEW.group_id AND i.membership_id = m.id
                WHERE q.app_id = NEW.app_id AND q.answered_at IS NULL AND q.yes_at IS NULL;
        END IF;
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE OR REPLACE FUNCTION group_answers() RETURNS trigger LANGUAGE plpgsql
SET enable_seqscan = off SET jit = off AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    DELETE FROM hallkeep.access_requests r
        WHERE r.organization_id = NEW.organization_id AND r.membership_id = NEW.membership_id
            AND EXISTS (
                SELECT FROM hallkeep.access a
                WHERE a.organization_id = NEW.organization_id AND a.app_id = r.app_id
                    AND a.group_id = NEW.group_id);
    PERFORM set_config('hallkeep.system', 'answering', true);
    -- One person waits for a few apps, and a group can open many.
    PERFORM hallkeep.say_yes(m.organization_id, m.id, m.person_id, q.app_id)
        FROM hallkeep.memberships m
        CROSS JOIN LATERAL (
            SELECT q.app_id FROM hallkeep.asked_access q
            WHERE q.person_id = m.person_id AND num_nonnulls(q.answered_at, q.yes_at) = 0 OFFSET 0) q
        WHERE m.organization_id = NEW.organization_id AND m.id = NEW.membership_id
            AND EXISTS (
                SELECT FROM hallkeep.access a
                WHERE a.organization_id = NEW.organization_id AND a.app_id = q.app_id
                    AND a.group_id = NEW.group_id);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;
