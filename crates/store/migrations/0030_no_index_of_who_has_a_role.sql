-- The index of 0029 on who has a role is gone again. By a count from when there was next to nothing it cost the
-- same as the key, and Postgres took it for whoever signs in: it read everybody in the organization who has a
-- role, to find those of one membership. Whoever may answer a request is found by the key, among those of the
-- organization who are more than a member.
DROP INDEX membership_roles_of_role;
