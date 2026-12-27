-- Asking for access (ticket 25b).
--
-- What a person asked for is in two tables, because they are not to learn from it what they cannot know:
-- whether their organization uses the app, and whether an admin could give it to them. The first is theirs
-- and says no more than that they asked. The second is the organization's, and is only made where an admin
-- can say yes. A job makes it (`Work::PassOnAsking`), after the person has their answer.

CREATE TABLE asked_access (
    person_id uuid NOT NULL REFERENCES people,
    -- No foreign key. That the app was removed would show by this row going, and whoever removes one would
    -- wait for those who are on their way into it.
    app_id uuid NOT NULL,
    -- Another one each time that they ask, so that an old page or job does nothing to what came after it.
    id uuid NOT NULL UNIQUE,
    -- What the app was called when they asked. With a new name it would say that it is there.
    app_title title NOT NULL,
    why text CHECK (length(why) BETWEEN 1 AND 300),
    created_at timestamptz NOT NULL,
    -- A week after nobody waits for an answer any more, so that a no on the last day is seen, and holds.
    expires_at timestamptz NOT NULL,
    -- A no. A yes is nowhere here: the app opens, and then this goes.
    answered_at timestamptz,
    reason text CHECK (length(reason) BETWEEN 1 AND 300),
    -- When the job had looked who can say yes, so that it does so once. No page says anything of it.
    passed_on_at timestamptz,
    PRIMARY KEY (person_id, app_id),
    CHECK (answered_at IS NOT NULL OR reason IS NULL)
);
CREATE INDEX asked_access_expired ON asked_access (expires_at);

-- What waits for an admin. It goes when it is answered or over, and the log keeps what became of it.
CREATE TABLE access_requests (
    id uuid NOT NULL,
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    membership_id uuid NOT NULL,
    person_id uuid NOT NULL,
    why text CHECK (length(why) BETWEEN 1 AND 300),
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    -- With the organization first, so that a list of one never goes through those of all.
    PRIMARY KEY (organization_id, id),
    -- The foreign key and what somebody is given look for it by the first two.
    CONSTRAINT access_requests_once_key UNIQUE (organization_id, app_id, membership_id),
    -- When the app is removed, or closed to the organization, it is over.
    FOREIGN KEY (app_id, organization_id)
        REFERENCES app_organizations (app_id, served_organization_id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id, person_id)
        REFERENCES memberships (organization_id, id, person_id)
);
CREATE INDEX access_requests_of_membership ON access_requests (organization_id, membership_id);
-- Without the app: Postgres would go through everybody's by it, to find one of an app.
CREATE INDEX access_requests_of_person ON access_requests (person_id);
CREATE INDEX access_requests_expired ON access_requests (expires_at);

-- Whoever may answer is found by their role.
CREATE INDEX membership_roles_of_role ON membership_roles (organization_id, role_id);

DO $$
DECLARE
    name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['asked_access', 'access_requests'] LOOP
        EXECUTE format('ALTER TABLE hallkeep.%I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE hallkeep.%I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE TRIGGER one_way BEFORE UPDATE ON hallkeep.%I
            FOR EACH ROW EXECUTE FUNCTION hallkeep.one_way()', name);
        EXECUTE format('CREATE POLICY upkeep_reads ON hallkeep.%I FOR SELECT
            USING (scope_purpose() = ''upkeep'' AND expires_at < now())', name);
        EXECUTE format('CREATE POLICY upkeep_removes ON hallkeep.%I FOR DELETE
            USING (scope_purpose() = ''upkeep'' AND expires_at < now())', name);
    END LOOP;
END
$$;

-- No organization sees what somebody asked for that is none of its own.
CREATE POLICY person ON asked_access USING (person_id = scope_person());
CREATE POLICY organization ON access_requests USING (organization_id = scope_organization());
-- So that a no is only shown when no other organization of theirs can still say yes.
CREATE POLICY person_reads ON access_requests FOR SELECT USING (person_id = scope_person());

-- It ends by itself -------------------------------------------------------------------------------

-- When somebody gets in, whichever way: whoever gave it has said yes.
CREATE FUNCTION access_answers() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.membership_id IS NOT NULL THEN
        DELETE FROM hallkeep.access_requests
            WHERE organization_id = NEW.organization_id AND app_id = NEW.app_id
                AND membership_id = NEW.membership_id;
    ELSE
        DELETE FROM hallkeep.access_requests r
            WHERE r.organization_id = NEW.organization_id AND r.app_id = NEW.app_id AND EXISTS (
                SELECT FROM hallkeep.group_members i
                WHERE i.organization_id = NEW.organization_id AND i.group_id = NEW.group_id
                    AND i.membership_id = r.membership_id);
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER answers AFTER INSERT ON access FOR EACH ROW EXECUTE FUNCTION access_answers();

CREATE FUNCTION group_answers() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.access_requests r
        WHERE r.organization_id = NEW.organization_id AND r.membership_id = NEW.membership_id
            AND EXISTS (
                SELECT FROM hallkeep.access a
                WHERE a.organization_id = NEW.organization_id AND a.app_id = r.app_id
                    AND a.group_id = NEW.group_id);
    RETURN NULL;
END
$$;
CREATE TRIGGER answers AFTER INSERT ON group_members FOR EACH ROW EXECUTE FUNCTION group_answers();

-- When they leave. What they see of it stays as it is, which would tell them nothing they could rely on.
CREATE FUNCTION asks_no_more() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.access_requests
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    RETURN NULL;
END
$$;
CREATE TRIGGER asks_no_more AFTER UPDATE ON memberships
    FOR EACH ROW WHEN (OLD.ended_at IS NULL AND NEW.ended_at IS NOT NULL)
    EXECUTE FUNCTION asks_no_more();

-- And what they see of it goes when the app opened for them, and not when somebody gave it: that can be
-- taken again before they look.
CREATE FUNCTION opened_after_asking() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.asked_access WHERE person_id = NEW.person_id AND app_id = NEW.app_id;
    RETURN NULL;
END
$$;
CREATE TRIGGER opened_after_asking AFTER INSERT ON app_sessions
    FOR EACH ROW EXECUTE FUNCTION opened_after_asking();

-- By the index, whatever was counted when these were planned.
-- Giving a group access puts everyone in it beside everyone who waits. With old counts, Postgres would
-- compare each of the one with each of the other.
ALTER FUNCTION access_answers() SET enable_seqscan = off SET enable_nestloop = off SET jit = off;
ALTER FUNCTION group_answers() SET enable_seqscan = off SET jit = off;
ALTER FUNCTION asks_no_more() SET enable_seqscan = off SET jit = off;
ALTER FUNCTION opened_after_asking() SET enable_seqscan = off SET jit = off;
