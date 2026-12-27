-- Many ways in to apps taken at once, and one admission found among those of everybody.

-- An index of those that are open can be read from end to end for whatever says `ended_at IS NULL`, and by
-- an old count Postgres takes that for as good as looking one up. So a sign-in to an app, and whatever takes
-- one away, read what everybody has open. An index of all is used only for what it is ordered by. The three
-- that have a part of the admissions say so in words of their own, and only what is meant to go by one of
-- them says the same: `num_nulls(ended_at)` is 1 for one that is open and 0 for one that is over.
DROP INDEX admissions_open, admissions_open_of_app, admissions_open_of_person, admissions_ended;
CREATE UNIQUE INDEX admissions_open ON admissions (organization_id, membership_id, app_id)
    WHERE num_nonnulls(ended_at) = 0;
CREATE INDEX admissions_of_member ON admissions (organization_id, membership_id, app_id);
CREATE INDEX admissions_of_person ON admissions (person_id);
CREATE INDEX admissions_open_of_app ON admissions (app_here, ground) WHERE num_nulls(ended_at) = 1;
CREATE INDEX admissions_ended ON admissions (app_id, organization_id) WHERE num_nulls(ended_at) = 0;

-- These two as in 0009, but for those words.
CREATE OR REPLACE FUNCTION queue_ends_to(app uuid, served uuid) RETURNS void
LANGUAGE plpgsql SET enable_seqscan = off SET jit = off AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    told jsonb;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    told := hallkeep.told_at(app);
    PERFORM hallkeep.queue_ends(o.served_organization_id, app, told)
        FROM hallkeep.app_organizations o
        CROSS JOIN LATERAL (
            SELECT hallkeep.app_here(app, o.served_organization_id) AS value OFFSET 0) here
        WHERE o.app_id = app AND (served IS NULL OR o.served_organization_id = served)
            AND EXISTS (
                SELECT FROM hallkeep.admissions a
                WHERE a.app_here = here.value AND num_nulls(a.ended_at) = 1 OFFSET 0);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;

CREATE OR REPLACE FUNCTION end_sign_ins_to_app(app uuid, known jsonb, up_to integer) RETURNS boolean
LANGUAGE plpgsql SET enable_seqscan = off SET jit = off AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
    here uuid := hallkeep.app_here(app, own);
    over uuid[];
    found uuid[];
    ended uuid[];
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    -- One statement, so that an app turned on again in between does not take those let in since. Either
    -- side of the ground there is now, because the index finds those and not what is unequal.
    over := ARRAY(
        WITH now AS MATERIALIZED (SELECT hallkeep.ground(app, own) AS ground)
        (SELECT id FROM hallkeep.admissions
            WHERE app_id = app AND organization_id = own AND num_nulls(ended_at) = 0 LIMIT up_to)
        UNION ALL (SELECT id FROM hallkeep.admissions
            WHERE app_here = here AND num_nulls(ended_at) = 1
                AND (SELECT n.ground FROM now n) IS NULL LIMIT up_to)
        UNION ALL (SELECT id FROM hallkeep.admissions a
            WHERE app_here = here AND num_nulls(ended_at) = 1
                AND a.ground < (SELECT n.ground FROM now n) LIMIT up_to)
        UNION ALL (SELECT id FROM hallkeep.admissions a
            WHERE app_here = here AND num_nulls(ended_at) = 1
                AND a.ground > (SELECT n.ground FROM now n) LIMIT up_to));
    IF cardinality(over) = 0 THEN
        PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
        RETURN false;
    END IF;
    -- One admission after the other, and not in the order of the sign-ins, which would go through
    -- those of everybody to find the first of these.
    found := ARRAY(
        SELECT s.id FROM unnest(over) AS admission (id)
        CROSS JOIN LATERAL (
            SELECT s.id FROM hallkeep.app_sessions s
            WHERE s.admission_id = admission.id AND s.ended_at IS NULL LIMIT up_to) s
        LIMIT up_to);
    IF cardinality(found) > 0 THEN
        ended := ARRAY(
            SELECT id FROM hallkeep.app_sessions WHERE id = ANY (found) AND ended_at IS NULL
            ORDER BY id FOR NO KEY UPDATE);
    END IF;
    IF cardinality(ended) > 0 THEN
        -- What was known when access was lost goes first: the app may be gone.
        PERFORM hallkeep.tell_apps(ended, known);
        UPDATE hallkeep.app_sessions SET ended_at = now()
            WHERE id = ANY (ended) AND ended_at IS NULL;
    END IF;
    IF cardinality(found) < up_to THEN
        PERFORM FROM hallkeep.admissions WHERE id = ANY (over) ORDER BY id FOR UPDATE;
        DELETE FROM hallkeep.admissions WHERE id = ANY (over);
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN true;
END
$$;

-- As in 0009, but that it finds them first and holds them then. For both at once, in the order of their ids,
-- Postgres could go through the ids of everybody.
CREATE OR REPLACE FUNCTION end_admissions_of(person uuid, membership uuid) RETURNS void
LANGUAGE plpgsql SET enable_seqscan = off SET jit = off AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    held uuid[];
    lost record;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    held := ARRAY(
        SELECT id FROM hallkeep.admissions
        WHERE person_id = person AND ended_at IS NULL
            AND (membership IS NULL OR membership_id = membership));
    IF cardinality(held) > 0 THEN
        held := ARRAY(
            SELECT id FROM hallkeep.admissions WHERE id = ANY (held) AND ended_at IS NULL
            ORDER BY id FOR NO KEY UPDATE);
        FOR lost IN
            UPDATE hallkeep.admissions SET ended_at = now() WHERE id = ANY (held)
            RETURNING organization_id, app_id
        LOOP
            PERFORM hallkeep.queue_ends(lost.organization_id, lost.app_id,
                hallkeep.told_at(lost.app_id));
        END LOOP;
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;

-- As in 0009, but for two things.
--
-- An app of the organization's is queued once in a transaction. Nobody sees that work before the
-- transaction is saved, and then it finds all that ended in it. When a thousand people lost forty apps
-- each, forty thousand rows said the same forty things, and to write them took longer than any plan may.
-- `hallkeep.queued` has the apps that are queued, and goes with the transaction. Those of other
-- organizations, which a role that goes ends too, come once in each call as before.
--
-- And Postgres plans each statement here once, and not for each way that is taken: for the longest it took
-- longer to plan than to do. It has nothing to choose, since each part is looked up by its own index.
CREATE OR REPLACE FUNCTION end_admissions_by(what text, which uuid, membership uuid) RETURNS void
LANGUAGE plpgsql SET enable_seqscan = off SET jit = off
SET plan_cache_mode = force_generic_plan AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
    given uuid[];
    apps uuid[];
    over uuid[];
    lost record;
    queued text := coalesce(current_setting('hallkeep.queued', true), '');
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
    ELSIF cardinality(given) > 0 THEN
        apps := ARRAY(
            SELECT DISTINCT app_id FROM hallkeep.access WHERE id = ANY (given) ORDER BY app_id);
        PERFORM pg_advisory_xact_lock_shared(hallkeep.lock_of('ways ' || app))
            FROM unnest(apps) WITH ORDINALITY AS a (app, place) ORDER BY place;
    END IF;
    over := ARRAY(
        SELECT a.id
        FROM unnest(given) AS way (id)
        CROSS JOIN LATERAL (
            SELECT g.organization_id, g.app_id, g.group_id, coalesce(g.membership_id, membership) AS one
            FROM hallkeep.access g WHERE g.id = way.id OFFSET 0) g
        CROSS JOIN LATERAL (
            SELECT g.one AS id WHERE g.one IS NOT NULL
            UNION ALL
            SELECT m.membership_id FROM hallkeep.group_members m
            WHERE g.one IS NULL AND m.organization_id = g.organization_id AND m.group_id = g.group_id
            OFFSET 0) member
        CROSS JOIN LATERAL (
            SELECT a.id FROM hallkeep.admissions a
            WHERE a.organization_id = g.organization_id AND a.membership_id = member.id
                AND a.app_id = g.app_id AND a.ended_at IS NULL OFFSET 0) a
        -- Unless there is another way in, of their own or by a group.
        WHERE NOT EXISTS (
                SELECT FROM hallkeep.access o
                WHERE o.organization_id = g.organization_id AND o.app_id = g.app_id
                    AND o.membership_id = member.id
                    AND CASE what WHEN 'access' THEN o.id WHEN 'role' THEN o.role_id END
                        IS DISTINCT FROM which
                OFFSET 0)
            AND NOT EXISTS (
                SELECT FROM hallkeep.group_members m
                CROSS JOIN LATERAL (
                    SELECT FROM hallkeep.access o
                    WHERE o.organization_id = g.organization_id AND o.app_id = g.app_id
                        AND o.membership_id IS NULL AND o.group_id = m.group_id
                        AND CASE what WHEN 'access' THEN o.id WHEN 'role' THEN o.role_id
                            ELSE o.group_id END IS DISTINCT FROM which
                    OFFSET 0) o
                WHERE m.membership_id = member.id
                OFFSET 0));
    IF cardinality(over) > 0 THEN
        -- In one order for all who end several, so that no two wait for each other.
        PERFORM FROM hallkeep.admissions WHERE id = ANY (over) ORDER BY id FOR NO KEY UPDATE;
        FOR lost IN
            WITH ended AS (
                UPDATE hallkeep.admissions SET ended_at = now()
                WHERE id = ANY (over) AND ended_at IS NULL
                RETURNING organization_id, app_id
            )
            SELECT DISTINCT organization_id, app_id FROM ended
        LOOP
            IF lost.organization_id = own THEN
                CONTINUE WHEN strpos(queued, lost.app_id::text) > 0;
                queued := concat_ws(' ', queued, lost.app_id);
            END IF;
            PERFORM hallkeep.queue_ends(lost.organization_id, lost.app_id,
                hallkeep.told_at(lost.app_id));
        END LOOP;
        PERFORM set_config('hallkeep.queued', queued, true);
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;
