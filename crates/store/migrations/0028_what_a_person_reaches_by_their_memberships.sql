-- The sign-ins and roles that a person's scope reaches, each found by a membership of theirs.
--
-- As with their groups in 0027: these read what everybody has, each time that a wall asked. That was for
-- each code and token, and for each role that is looked at. By some old counts the first took longer than
-- a statement may, and nobody could finish signing in to an app.

-- Of all, and not of those that are open. An index of a part can be read from end to end for whatever asks
-- for that part, and those that ended are removed after a day. What asks here says it in words of its own,
-- as in 0026.
CREATE INDEX app_sessions_of_membership ON app_sessions (membership_id);
DROP INDEX app_sessions_open_of_membership;

-- As in 0009, but for how they are found.
CREATE OR REPLACE FUNCTION person_app_sessions() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT s.id
    FROM (SELECT person_memberships() AS id OFFSET 0) m
    CROSS JOIN LATERAL (
        SELECT o.id, o.admission_id FROM app_sessions o
        WHERE o.membership_id = m.id AND num_nulls(o.ended_at) = 1 OFFSET 0) s
    CROSS JOIN LATERAL (
        SELECT FROM admissions a WHERE a.id = s.admission_id AND stands(a) OFFSET 0) a;
END;

-- What the policy asked in 0001: the roles of their memberships, and those that their own grants and those
-- of their groups give in apps.
CREATE FUNCTION person_roles() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT r.role_id
    FROM (SELECT id, organization_id FROM memberships
        WHERE person_id = scope_person() AND ended_at IS NULL OFFSET 0) m
    CROSS JOIN LATERAL (
        SELECT h.role_id FROM membership_roles h
        WHERE h.organization_id = m.organization_id AND h.membership_id = m.id OFFSET 0) r
    UNION ALL
    SELECT a.role_id
    FROM (SELECT person_memberships() AS id OFFSET 0) m
    CROSS JOIN LATERAL (
        SELECT g.role_id FROM access g
        WHERE g.membership_id = m.id AND num_nulls(g.role_id) = 0 OFFSET 0) a
    UNION ALL
    SELECT a.role_id
    FROM (SELECT person_groups() AS id OFFSET 0) i
    CROSS JOIN LATERAL (
        SELECT g.role_id FROM access g
        WHERE g.group_id = i.id AND num_nulls(g.role_id) = 0 OFFSET 0) a;
END;
ALTER POLICY person ON roles USING (id IN (SELECT person_roles()));
