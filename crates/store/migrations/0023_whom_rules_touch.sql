-- Whom a change of an organization's sign-in rules touches (ticket 24). What people have set up, and when
-- they are there, is theirs, and no organization may read it. So it is asked of each member in their own
-- scope, as the program does for one, and no wall is opened for it. It is done here because a trip to the
-- database for each takes far too long with thousands. Neither answer says who it was.
--
-- Each question is about one person. When Postgres counted a table while it was empty it would read all of it
-- each time, so here it always goes by an index.

-- What each member has to sign in with, as `has` in src/means.rs asks it of one.
CREATE FUNCTION what_members_have() RETURNS TABLE (
    passkey boolean, password boolean, second_step boolean, address boolean, not_shown boolean
) LANGUAGE plpgsql SET enable_seqscan = off AS $$
DECLARE
    own text := current_setting('hallkeep.organization', true);
    member uuid;
    domain text := (SELECT i.passkey_domain FROM hallkeep.issuers i);
    members uuid[] := ARRAY(SELECT m.person_id FROM hallkeep.memberships m
        WHERE m.organization_id = hallkeep.scope_organization() AND m.ended_at IS NULL);
BEGIN
    PERFORM set_config('hallkeep.organization', '', true);
    FOREACH member IN ARRAY members LOOP
        PERFORM set_config('hallkeep.person', member::text, true);
        RETURN QUERY SELECT
            EXISTS (SELECT FROM hallkeep.passkeys k
                WHERE k.person_id = member AND k.passkey_domain = domain),
            EXISTS (SELECT FROM hallkeep.passwords p WHERE p.person_id = member),
            EXISTS (SELECT FROM hallkeep.second_steps s WHERE s.person_id = member
                AND s.kind = 'totp' AND s.confirmed_at IS NOT NULL),
            EXISTS (SELECT FROM hallkeep.person_emails e WHERE e.person_id = member
                AND e.verified_at IS NOT NULL),
            EXISTS (SELECT FROM hallkeep.person_emails e WHERE e.person_id = member
                AND e.verified_at IS NULL)
            OR EXISTS (SELECT FROM hallkeep.memberships m
                WHERE m.person_id = member AND m.ended_at IS NULL
                    AND NOT EXISTS (SELECT FROM hallkeep.person_emails e
                        WHERE e.person_id = member AND e.address_key = m.address_key));
    END LOOP;
    PERFORM set_config('hallkeep.person', '', true);
    PERFORM set_config('hallkeep.organization', own, true);
END
$$;

-- The open sessions of the members, with a row for each proof. `member` is a number that means nothing
-- outside this answer. Of what other organizations saw or took their word for nothing is in it.
CREATE FUNCTION sessions_of_members(at timestamptz) RETURNS TABLE (
    member integer, session uuid, expires_at timestamptz, last_seen_at timestamptz,
    session_idle integer, seen_here_at timestamptz, idle_here integer,
    method text, organization_id uuid, proven_at timestamptz, idle_seconds integer,
    idle_by_here integer
) LANGUAGE plpgsql SET enable_seqscan = off AS $$
DECLARE
    own uuid := hallkeep.scope_organization();
    number integer := 0;
    person uuid;
    members uuid[] := ARRAY(SELECT m.person_id FROM hallkeep.memberships m
        WHERE m.organization_id = own AND m.ended_at IS NULL);
BEGIN
    PERFORM set_config('hallkeep.organization', '', true);
    FOREACH person IN ARRAY members LOOP
        number := number + 1;
        PERFORM set_config('hallkeep.person', person::text, true);
        RETURN QUERY SELECT number, s.id, s.expires_at, s.last_seen_at, s.idle_seconds,
                n.last_seen_at, n.idle_seconds, f.method, f.organization_id, f.proven_at,
                f.idle_seconds, f.idle_by_seconds[array_position(f.idle_by, own)]
            FROM hallkeep.sessions s
            JOIN hallkeep.session_proofs f ON f.person_id = person AND f.session_id = s.id
            LEFT JOIN hallkeep.session_presence n ON n.person_id = person AND n.session_id = s.id
                AND n.organization_id = own
            WHERE s.person_id = person AND s.revoked_at IS NULL AND s.expires_at > at
                AND (f.organization_id IS NULL OR f.organization_id = own)
            ORDER BY s.id, f.id;
    END LOOP;
    PERFORM set_config('hallkeep.person', '', true);
    PERFORM set_config('hallkeep.organization', own::text, true);
END
$$;

-- The letters of an organization that failed, which its settings show the newest first, and the invitation
-- that each of them was for. One that was sent in the end is not among them: it has no error any more.
CREATE INDEX jobs_failed_letters ON jobs (organization_id, id)
    WHERE last_error IS NOT NULL AND kind IN ('send_mail', 'send_own_mail');
CREATE INDEX invitations_of_letter ON invitations (organization_id, letter_id);
