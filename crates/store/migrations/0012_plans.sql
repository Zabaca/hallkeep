-- Configuration files (ticket 16).

-- What the file asked for, so that it can be worked out again when the plan is applied and compared
-- with what was agreed to. It has hashes of secrets in it, as the apps' own rows do, and never a
-- secret. It goes when the plan is applied.
ALTER TABLE plans ADD COLUMN wanted jsonb;

-- One more plan than somebody may have waiting takes the place of their oldest.
CREATE POLICY organization_removes ON plans FOR DELETE
    USING (organization_id = scope_organization());
CREATE INDEX plans_of_actor ON plans (organization_id, actor_id, id);
DROP INDEX plans_of_organization;

-- What gives access and is taken by a plan, much of it at once: grants (`access`), whole groups
-- (`group`), or members out of groups (`member`, each with their membership). One after the other, since
-- who has two ways in is out only with the second, and each as when it is taken by itself. Gives how many
-- were there.
CREATE FUNCTION take_ways(what text, which uuid[], members uuid[]) RETURNS integer
LANGUAGE plpgsql AS $$
DECLARE
    own uuid := hallkeep.scope_organization();
    way record;
    gone integer := 0;
BEGIN
    FOR way IN SELECT w.id, w.member FROM unnest(which, members) AS w (id, member) LOOP
        PERFORM hallkeep.end_admissions_by(what, way.id, way.member);
        CASE what
            WHEN 'access' THEN
                DELETE FROM hallkeep.access WHERE organization_id = own AND id = way.id;
            WHEN 'group' THEN
                DELETE FROM hallkeep.groups WHERE organization_id = own AND id = way.id;
            WHEN 'member' THEN
                DELETE FROM hallkeep.group_members WHERE organization_id = own
                    AND group_id = way.id AND membership_id = way.member;
        END CASE;
        IF FOUND THEN
            gone := gone + 1;
        END IF;
    END LOOP;
    RETURN gone;
END
$$;
ALTER FUNCTION take_ways(text, uuid[], uuid[]) SET enable_seqscan = off SET jit = off;

-- What `end_admissions_by` holds for each app, taken for all apps of a plan before the first of them: alone
-- for one whose role goes, and shared for one whose grants or groups do. In one order for everyone, since
-- the plans of two organizations that have the same apps could wait for each other otherwise.
CREATE FUNCTION hold_ways(grants uuid[], given_to uuid[], app_roles uuid[]) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
    own uuid := hallkeep.scope_organization();
    held record;
BEGIN
    FOR held IN
        SELECT way.app_id AS app, bool_or(way.alone) AS alone FROM (
            SELECT a.app_id, false AS alone FROM unnest(grants) AS w (id)
            CROSS JOIN LATERAL (SELECT app_id FROM hallkeep.access
                WHERE id = w.id AND organization_id = own OFFSET 0) a
            UNION ALL
            SELECT a.app_id, false FROM unnest(given_to) AS w (id)
            CROSS JOIN LATERAL (SELECT app_id FROM hallkeep.access
                WHERE group_id = w.id AND organization_id = own OFFSET 0) a
            UNION ALL
            SELECT r.app_id, true FROM unnest(app_roles) AS w (id)
            CROSS JOIN LATERAL (SELECT app_id FROM hallkeep.roles
                WHERE id = w.id AND organization_id = own AND app_id IS NOT NULL OFFSET 0) r
        ) AS way
        GROUP BY way.app_id ORDER BY way.app_id
    LOOP
        IF held.alone THEN
            PERFORM pg_advisory_xact_lock(hallkeep.lock_of('ways ' || held.app));
        ELSE
            PERFORM pg_advisory_xact_lock_shared(hallkeep.lock_of('ways ' || held.app));
        END IF;
    END LOOP;
END
$$;
ALTER FUNCTION hold_ways(uuid[], uuid[], uuid[]) SET enable_seqscan = off SET jit = off;
