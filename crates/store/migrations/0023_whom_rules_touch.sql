-- When somebody who had left came back, which `last_ended_at` and `changed_at` do not say. Whoever joined
-- or came back lately is only counted as that when somebody asks whom a change of the rules touches:
-- `JOINED_LATELY` in core says why.
ALTER TABLE memberships ADD COLUMN came_back_at timestamptz;
ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY;
UPDATE memberships SET came_back_at = greatest(last_ended_at, changed_at)
    WHERE last_ended_at IS NOT NULL AND ended_at IS NULL;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;
CREATE FUNCTION note_return() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.came_back_at := clock_timestamp();
    RETURN NEW;
END
$$;
CREATE TRIGGER notes_return BEFORE UPDATE ON memberships
    FOR EACH ROW WHEN (OLD.ended_at IS NOT NULL AND NEW.ended_at IS NULL)
    EXECUTE FUNCTION note_return();

-- Whom a change of an organization's sign-in rules touches (ticket 24). What people have set up is theirs,
-- and no organization may read it. So it is asked of each member in their own scope, as the program does
-- for one, and no wall is opened for it. It is done here because a trip to the database for each takes far
-- too long with thousands. The answer does not say who it was.
--
-- Each question is about one person. When Postgres counted a table while it was empty it would read all of it
-- each time, so here it always goes by an index.

-- What each member who joined by then has to sign in with, as `has` in src/means.rs asks it of one. Of the
-- others nothing is even asked, so that not the time that it takes tells anything of them either.
CREATE FUNCTION what_members_have(joined_by timestamptz) RETURNS TABLE (
    passkey boolean, password boolean, second_step boolean, address boolean, not_shown boolean
) LANGUAGE plpgsql SET enable_seqscan = off AS $$
DECLARE
    own text := current_setting('hallkeep.organization', true);
    member uuid;
    domain text := (SELECT i.passkey_domain FROM hallkeep.issuers i);
    members uuid[] := ARRAY(SELECT m.person_id FROM hallkeep.memberships m
        WHERE m.organization_id = hallkeep.scope_organization() AND m.ended_at IS NULL
            AND greatest(m.created_at, m.came_back_at) <= joined_by);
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

-- The letters of an organization that failed, which its settings show the newest first, and the invitation
-- that each of them was for. One that was sent in the end is not among them: it has no error any more.
CREATE INDEX jobs_failed_letters ON jobs (organization_id, id)
    WHERE last_error IS NOT NULL AND kind IN ('send_mail', 'send_own_mail');
CREATE INDEX invitations_of_letter ON invitations (organization_id, letter_id);
