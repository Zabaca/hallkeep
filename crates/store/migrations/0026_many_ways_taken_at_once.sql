-- A plan that takes many ways in to apps at once.

-- What someone was let in to, found by them and the app and by nothing else. For whoever asks for those
-- that have `ended_at IS NULL`, Postgres may go by any index of the open ones, and by an old count they
-- are all as good. Then it read what everybody has open, once for each person and app that was taken.
-- `num_nonnulls` says the same and leaves this index alone.
CREATE INDEX admissions_of_member ON admissions (organization_id, membership_id, app_id);

-- As in 0009, but for three things.
--
-- An open admission is found as above.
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
LANGUAGE plpgsql
SET enable_seqscan = off SET jit = off SET plan_cache_mode = force_generic_plan AS $$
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
                AND a.app_id = g.app_id AND num_nonnulls(a.ended_at) = 0 OFFSET 0) a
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
                WHERE id = ANY (over) AND num_nonnulls(ended_at) = 0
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
