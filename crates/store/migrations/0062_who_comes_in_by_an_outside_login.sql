-- Who comes in by an outside login (ticket 44, part 2a, R60).

-- Which person an account at another server is, for one organization. **It is known by its issuer and its id
-- there, and never by an address.** That one belongs to two people here cannot be written down.
--
-- The row outlasts the end of a membership, so that whoever was ended is known again, and goes with it. It outlasts
-- the connection too, for the same reason.
CREATE TABLE outside_people (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL,
    person_id uuid NOT NULL,
    -- The login that it was connected by. None once that one is gone, or the person took the account off: then it
    -- lets nobody in.
    login_id uuid,
    -- Both letter for letter as that server gives them.
    issuer text NOT NULL CHECK (octet_length(issuer) BETWEEN 1 AND 2048),
    subject text NOT NULL CHECK (octet_length(subject) BETWEEN 1 AND 255),
    -- What that server said when it was connected, to tell one account from another by. Nothing is looked up by it.
    address text CHECK (length(address) BETWEEN 1 AND 320),
    connected_at timestamptz NOT NULL,
    -- When somebody last came with it, also when they were not let in.
    last_used_at timestamptz,
    CONSTRAINT outside_people_account_key UNIQUE (organization_id, issuer, subject),
    FOREIGN KEY (organization_id, person_id) REFERENCES memberships (organization_id, person_id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, login_id) REFERENCES outside_logins (organization_id, id)
        ON DELETE SET NULL (login_id)
);
CREATE INDEX outside_people_person ON outside_people (person_id, organization_id);
CREATE INDEX outside_people_login ON outside_people (organization_id, login_id);

ALTER TABLE outside_people ENABLE ROW LEVEL SECURITY;
ALTER TABLE outside_people FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON outside_people FOR EACH ROW EXECUTE FUNCTION one_way();
-- Whoever comes back from the other server is nobody yet. An organization that has ended is shut here too (0050).
CREATE POLICY find_person ON outside_people FOR SELECT USING (scope_purpose() = 'find_person'
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = outside_people.organization_id AND e.taken_back_at IS NULL));
CREATE POLICY person_reads ON outside_people FOR SELECT USING (person_id = scope_person());
-- Only they themselves connect an account to them, where they belong, and by a login that is on: they see the
-- edition of no other.
CREATE POLICY person_creates ON outside_people FOR INSERT WITH CHECK (person_id = scope_person()
    AND EXISTS (SELECT FROM outside_editions e
        WHERE e.organization_id = outside_people.organization_id AND e.login_id = outside_people.login_id));
CREATE POLICY person_changes ON outside_people FOR UPDATE USING (person_id = scope_person())
    WITH CHECK (person_id = scope_person() AND EXISTS (SELECT FROM outside_editions e
        WHERE e.organization_id = outside_people.organization_id AND e.login_id = outside_people.login_id));
-- And take it off, which needs no login that stands, nor to belong there still.
CREATE POLICY person_takes_off ON outside_people FOR UPDATE USING (person_id = scope_person())
    WITH CHECK (person_id = scope_person() AND login_id IS NULL);
-- With it goes what the login proved in a session that goes on, as with a password (0019).
CREATE POLICY person_removes_outside ON session_proofs FOR DELETE USING (
    person_id = scope_person() AND method = 'outside_login');
-- What an organization had is removed 30 days after it ended (0050).
CREATE POLICY removal_reads ON outside_people FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON outside_people FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));

-- Two more kinds are begun now. A sign-in is found by its state like a try, and names nobody: who set off is not
-- known. An account that nobody knows is found by its id, and waits for whoever says that it is theirs.
ALTER TABLE outside_begun
    DROP CONSTRAINT outside_begun_what_check,
    ALTER COLUMN state_hash DROP NOT NULL,
    ALTER COLUMN version DROP NOT NULL,
    ALTER COLUMN person_id DROP NOT NULL,
    -- The login as it was then. After a change nobody comes in or is connected by it.
    ADD COLUMN edition uuid,
    ADD COLUMN browser_hash sha256,
    ADD CONSTRAINT outside_begun_what_check CHECK (CASE what
        WHEN 'try' THEN num_nulls(state_hash, version, person_id) = 0 AND num_nonnulls(edition, browser_hash) = 0
        WHEN 'sign_in' THEN num_nulls(state_hash, edition) = 0
            AND num_nonnulls(version, person_id, browser_hash) = 0
        WHEN 'unknown' THEN num_nulls(edition, browser_hash) = 0
            AND num_nonnulls(state_hash, version, person_id) = 0
        ELSE false END);
CREATE INDEX outside_begun_browser ON outside_begun (browser_hash) WHERE browser_hash IS NOT NULL;

-- Whoever signs in names a login by its id alone. This says whose it is, if it is on, and nothing else of it.
CREATE POLICY sign_in_reads ON outside_editions FOR SELECT USING (scope_purpose() = 'sign_in'
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = outside_editions.organization_id AND e.taken_back_at IS NULL));
CREATE INDEX outside_editions_login ON outside_editions (login_id);

-- Nobody can turn a login on yet: the program cannot, in any scope, whatever it is asked. It takes somebody who
-- runs the database. What asks for a person's yes first comes with a migration that drops this.
CREATE FUNCTION outside_login_stays_off() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.disabled_at IS NULL AND (TG_OP = 'INSERT' OR OLD.disabled_at IS NOT NULL)
        AND row_security_active('hallkeep.outside_logins') THEN
        RAISE EXCEPTION 'an outside login cannot be turned on yet' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NULL;
END
$$;
-- After the walls have spoken, so that nobody hears of a login that is not theirs.
CREATE TRIGGER stays_off AFTER INSERT OR UPDATE ON outside_logins
    FOR EACH ROW EXECUTE FUNCTION outside_login_stays_off();
