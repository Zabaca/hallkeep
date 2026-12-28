-- The apps that a person's scope reaches, and the organizations that these belong to, found by each organization
-- of theirs. They are the same as in 0001.
--
-- The walls named what is open to their organizations, and Postgres does not know how few those are. So it read
-- every opening of every app to any organization, each time that a wall was asked about one app: about ten
-- times when somebody opens an app. As with `person_groups` in 0027, `OFFSET 0` keeps it to one look-up for
-- each organization, whatever Postgres counted.
CREATE FUNCTION person_apps() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT i.app_id
    FROM (SELECT person_organizations() AS id OFFSET 0) m
    CROSS JOIN LATERAL (
        SELECT o.app_id FROM app_organizations o WHERE o.served_organization_id = m.id OFFSET 0) i;
END;

CREATE FUNCTION person_app_owners() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT i.organization_id
    FROM (SELECT person_organizations() AS id OFFSET 0) m
    CROSS JOIN LATERAL (
        SELECT o.organization_id FROM app_organizations o
        WHERE o.served_organization_id = m.id OFFSET 0) i;
END;

ALTER POLICY person ON apps USING (id IN (SELECT person_apps()));
ALTER POLICY person_creates ON subjects WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_app_owners()));
