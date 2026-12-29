-- Whoever connects an account of another server is in the log with the address that it has there (ticket 44). It need
-- not be one that they had as a member, so 0073 does not find it. It goes with their name all the same, from the
-- entries about their own accounts and from the account itself, which is known by its id there.
CREATE POLICY forgetting_reads ON outside_people FOR SELECT
    USING (scope_purpose() = 'forgetting' AND organization_id = scope_organization());
CREATE POLICY forgetting_changes ON outside_people FOR UPDATE
    USING (scope_purpose() = 'forgetting' AND organization_id = scope_organization());

-- What 0073 made, as 0077 left it, is now the first half. It refuses whatever is to be refused, and by itself it can do nothing more:
-- the program has no right to change the log.
ALTER FUNCTION forget_in_the_log(uuid, uuid) RENAME TO forget_what_they_were_called;
ALTER FUNCTION forget_what_they_were_called(uuid, uuid) SECURITY INVOKER;

CREATE FUNCTION forget_in_the_log(organization uuid, membership uuid) RETURNS void
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = hallkeep, pg_temp AS $$
DECLARE
    before text := coalesce(current_setting('hallkeep.system', true), '');
BEGIN
    PERFORM forget_what_they_were_called(organization, membership);
    PERFORM set_config('hallkeep.system', 'forgetting', true);
    UPDATE audit_log e SET details = e.details || '{"address": "removed@invalid"}'
    WHERE e.organization_id = organization AND e.actor_id = membership
        AND e.kind IN ('outside_login_connected', 'outside_login_disconnected') AND e.details ? 'address';
    UPDATE outside_people o SET address = NULL FROM memberships m
    WHERE m.organization_id = organization AND m.id = membership
        AND o.organization_id = organization AND o.person_id = m.person_id AND o.address IS NOT NULL;
    PERFORM set_config('hallkeep.system', before, true);
END
$$;
