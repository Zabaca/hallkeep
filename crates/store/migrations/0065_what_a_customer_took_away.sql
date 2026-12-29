-- What a customer took away from somebody, its app's key does not give back (ticket 42d, refusal R58). Whoever had
-- an app that the organization was made for, and has it no more by an act on the organization's side, is kept here
-- until somebody there gives it to them again. Which way it was taken does not count: by name, out of a group, the
-- group's access or the group itself, or with their membership.
CREATE TABLE app_access_taken (
    organization_id uuid NOT NULL,
    app_id uuid NOT NULL,
    membership_id uuid NOT NULL,
    taken_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, membership_id, app_id),
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id) ON DELETE CASCADE,
    -- Once the app is closed to them, or gone, its key reaches them no more.
    FOREIGN KEY (app_id, organization_id)
        REFERENCES app_organizations (app_id, served_organization_id) ON DELETE CASCADE
);
CREATE INDEX app_access_taken_of_app ON app_access_taken (app_id, organization_id);
ALTER TABLE app_access_taken ENABLE ROW LEVEL SECURITY;
ALTER TABLE app_access_taken FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON app_access_taken FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON app_access_taken USING (organization_id = scope_organization());

-- Called before the way is gone, by whoever takes it away on the organization's side. What the app's own key takes
-- is not kept, so it can give that back. A role of an app is its owner's to remove, and nothing is kept of that.
CREATE FUNCTION remember_taken(what text, which uuid, member uuid) RETURNS void LANGUAGE plpgsql AS $$
DECLARE
    own uuid := hallkeep.scope_organization();
    apps uuid[];
    members uuid[];
BEGIN
    -- Most organizations were made for no app, and have nothing to keep.
    IF what = 'role' OR NOT EXISTS (
        SELECT FROM hallkeep.app_organizations WHERE served_organization_id = own AND made_for_app)
    THEN
        RETURN;
    END IF;
    IF what = 'access' THEN
        SELECT array_agg(a.app_id), array_agg(coalesce(a.membership_id, m.membership_id)) INTO apps, members
        FROM hallkeep.access a LEFT JOIN hallkeep.group_members m
            ON m.organization_id = own AND m.group_id = a.group_id
        WHERE a.organization_id = own AND a.id = which;
    ELSIF what = 'group' THEN
        SELECT array_agg(a.app_id), array_agg(m.membership_id) INTO apps, members
        FROM hallkeep.access a JOIN hallkeep.group_members m ON m.organization_id = own AND m.group_id = a.group_id
        WHERE a.organization_id = own AND a.group_id = which;
    ELSIF what = 'member' THEN
        SELECT array_agg(a.app_id), array_agg(member) INTO apps, members
        FROM hallkeep.access a WHERE a.organization_id = own AND a.group_id = which;
    ELSE
        SELECT array_agg(had.app_id), array_agg(which) INTO apps, members FROM (
            SELECT a.app_id FROM hallkeep.access a WHERE a.organization_id = own AND a.membership_id = which
            UNION
            SELECT a.app_id FROM hallkeep.group_members m JOIN hallkeep.access a
                ON a.organization_id = own AND a.group_id = m.group_id
            WHERE m.organization_id = own AND m.membership_id = which) had;
    END IF;
    INSERT INTO hallkeep.app_access_taken (organization_id, app_id, membership_id)
    SELECT DISTINCT own, way.app, way.member FROM unnest(apps, members) AS way (app, member)
    WHERE way.member IS NOT NULL
        AND EXISTS (SELECT FROM hallkeep.app_organizations o
            WHERE o.served_organization_id = own AND o.app_id = way.app AND o.made_for_app)
        -- Whoever still has it another way has lost nothing. With the membership all ways go.
        AND (what = 'membership' OR
            NOT EXISTS (SELECT FROM hallkeep.access o
                WHERE o.organization_id = own AND o.app_id = way.app AND o.membership_id = way.member
                    AND o.id IS DISTINCT FROM which)
            AND NOT EXISTS (SELECT FROM hallkeep.group_members m JOIN hallkeep.access o
                    ON o.organization_id = own AND o.group_id = m.group_id AND o.app_id = way.app
                WHERE m.organization_id = own AND m.membership_id = way.member
                    AND o.id IS DISTINCT FROM which AND m.group_id IS DISTINCT FROM which))
    ON CONFLICT DO NOTHING;
END
$$;
ALTER FUNCTION remember_taken(text, uuid, uuid) SET enable_seqscan = off SET jit = off;

-- A giving forgets it, by name or by a group. Once for a statement, so that a plan which fills a large group does
-- not look for each of them.
CREATE FUNCTION forget_taken_by_access() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.app_access_taken t USING added n
    WHERE t.organization_id = n.organization_id AND t.app_id = n.app_id
        AND (t.membership_id = n.membership_id OR EXISTS (
            SELECT FROM hallkeep.group_members m
            WHERE m.organization_id = n.organization_id AND m.group_id = n.group_id
                AND m.membership_id = t.membership_id));
    RETURN NULL;
END
$$;
CREATE TRIGGER forgets_taken AFTER INSERT ON access
    REFERENCING NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION forget_taken_by_access();

CREATE FUNCTION forget_taken_by_group() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.app_access_taken t USING added n, hallkeep.access a
    WHERE a.organization_id = n.organization_id AND a.group_id = n.group_id
        AND t.organization_id = a.organization_id AND t.app_id = a.app_id AND t.membership_id = n.membership_id;
    RETURN NULL;
END
$$;
CREATE TRIGGER forgets_taken AFTER INSERT ON group_members
    REFERENCING NEW TABLE AS added FOR EACH STATEMENT EXECUTE FUNCTION forget_taken_by_group();

-- As in 0012, and keeps what each takes away before it is gone.
CREATE OR REPLACE FUNCTION take_ways(what text, which uuid[], members uuid[]) RETURNS integer
LANGUAGE plpgsql AS $$
DECLARE
    own uuid := hallkeep.scope_organization();
    way record;
    gone integer := 0;
BEGIN
    FOR way IN SELECT w.id, w.member FROM unnest(which, members) AS w (id, member) LOOP
        PERFORM hallkeep.remember_taken(what, way.id, way.member);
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

-- Whether an app's key made the invitation. Such a one brings back nobody who was ended there, whatever address it
-- was sent to: the key writes to the address that it has, and somebody can have several, or have had theirs changed.
ALTER TABLE invitations ADD COLUMN by_app_key boolean NOT NULL DEFAULT false;

-- It goes with its organization. 0050 made these policies for the tables that were there before it.
CREATE POLICY removal_reads ON app_access_taken FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON app_access_taken FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
