-- The groups that a person's scope reaches, found by each membership of theirs.
--
-- As in 0001, but for how they are found. Postgres does not know how few memberships one person has, and
-- took them for a thousand. So it read who is in every group, each time that a wall asked for theirs: four
-- times for one decision on who gets in, and more at a sign-in to an app. `OFFSET 0` keeps it to one
-- look-up for each membership, whatever it counted.
CREATE OR REPLACE FUNCTION person_groups() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT i.group_id
    FROM (SELECT person_memberships() AS id OFFSET 0) m
    CROSS JOIN LATERAL (
        SELECT g.group_id FROM group_members g WHERE g.membership_id = m.id OFFSET 0) i;
END;
