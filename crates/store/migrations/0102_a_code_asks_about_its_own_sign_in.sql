-- A code, a refresh token or a session behind a front check is added to one sign-in to an app, and the wall asked for
-- all that a person has before it looked whether that one is among them. Whether an admission still stands is worked
-- out for each app, so with 50 apps open it was about half of what Postgres did for a sign-in with a session.
--
-- The wall asks about the one now, with the words of 0028: theirs by a membership, open, and resting on an admission
-- that stands. It is looked up by its id alone, and whose it is comes after.
CREATE FUNCTION person_app_session(app_session uuid) RETURNS boolean LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT EXISTS (
        SELECT
        FROM (
            SELECT o.membership_id, o.admission_id FROM app_sessions o
            WHERE o.id = app_session AND num_nulls(o.ended_at) = 1 OFFSET 0) s
        CROSS JOIN LATERAL (
            SELECT FROM admissions a WHERE a.id = s.admission_id AND stands(a) OFFSET 0) a
        WHERE s.membership_id IN (SELECT person_memberships()));
END;

ALTER POLICY person_creates ON auth_codes WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations())
    AND person_app_session(app_session_id));
ALTER POLICY person_creates ON refresh_tokens WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations())
    AND person_app_session(app_session_id));
ALTER POLICY person_creates ON front_sessions WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations())
    AND person_app_session(app_session_id));

DROP FUNCTION person_app_sessions();
