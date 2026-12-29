-- Who was brought from another login server and has not come yet, and until when the password that came with them
-- counts (ticket 36d-3).

-- Only behind the function below, and only to the organization whose move made them, for as long as they have not
-- come. From then on their password is nobody's business but theirs, wherever it was that they signed in first.
CREATE POLICY not_come_reads ON passwords FOR SELECT USING (scope_purpose() = 'not_come' AND EXISTS (
    SELECT FROM known_elsewhere k WHERE k.organization_id = scope_organization()
        AND k.person_id = passwords.person_id AND k.was_made AND k.came_at IS NULL));

CREATE INDEX known_elsewhere_not_come ON known_elsewhere (organization_id) WHERE was_made AND came_at IS NULL;

-- It gives the day and never the hash. The day of a password that is over but still there is left out: it stays only
-- for an owner, and that would say of the other owners what is not for everybody to know (refusal R43).
CREATE FUNCTION who_has_not_come() RETURNS TABLE (membership_id uuid, brought_at timestamptz, password_until timestamptz)
LANGUAGE plpgsql ROWS 1000 AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    PERFORM set_config('hallkeep.system', 'not_come', true);
    RETURN QUERY
        SELECT k.membership_id, k.created_at, p.unused_until
        FROM hallkeep.known_elsewhere k
        CROSS JOIN LATERAL (SELECT m.ended_at FROM hallkeep.memberships m WHERE m.id = k.membership_id OFFSET 0) m
        LEFT JOIN LATERAL (SELECT w.unused_until FROM hallkeep.passwords w
            WHERE w.person_id = k.person_id AND w.unused_until > now() OFFSET 0) p ON true
        WHERE k.organization_id = hallkeep.scope_organization() AND k.was_made AND k.came_at IS NULL
            AND m.ended_at IS NULL;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;
