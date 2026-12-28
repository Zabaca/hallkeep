-- What somebody proved through an outside login says through which, and as it was set up then (ticket 40, R51).
-- So a login that is removed, turned off or changed takes all of that with it at that moment, in sessions and
-- in sign-ins to apps that are open too. Nothing has to be cleaned up behind it, and nobody has to go into
-- the scope of the people who came through it.

-- An organization's outside logins, with only what a proof is held against. Ticket 44 brings what they are.
CREATE TABLE outside_logins (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    disabled_at timestamptz,
    -- The login as it is set up now. Any change makes another one, and none ever comes back: not when the
    -- change is taken back, and not for a login that is made again with the same id. Only the trigger writes it.
    edition uuid NOT NULL DEFAULT gen_random_uuid() UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- Every column counts, also one that a later migration adds, unless `harmless` names it. A column that says
-- nothing about whom the login lets in, like a title, may go there. A secret of the login does not belong in
-- this table, since the people of the organization read it.
CREATE FUNCTION outside_login_edition() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    harmless CONSTANT text[] := ARRAY['edition'];
BEGIN
    IF TG_OP = 'UPDATE' AND to_jsonb(NEW) - harmless = to_jsonb(OLD) - harmless THEN
        NEW.edition := OLD.edition;
    ELSE
        NEW.edition := gen_random_uuid();
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER edition BEFORE INSERT OR UPDATE ON outside_logins
    FOR EACH ROW EXECUTE FUNCTION outside_login_edition();
CREATE TRIGGER one_way BEFORE UPDATE ON outside_logins FOR EACH ROW EXECUTE FUNCTION one_way();

ALTER TABLE outside_logins ENABLE ROW LEVEL SECURITY;
ALTER TABLE outside_logins FORCE ROW LEVEL SECURITY;
CREATE POLICY organization_reads ON outside_logins FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON outside_logins FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_changes ON outside_logins FOR UPDATE
    USING (organization_id = scope_organization()) WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_removes ON outside_logins FOR DELETE
    USING (organization_id = scope_organization());
CREATE POLICY person ON outside_logins FOR SELECT
    USING (organization_id IN (SELECT person_organizations()));

-- Whether what this login proved, as it was set up then, says anything to this organization now. It is asked
-- here alone, for the wall and for every reading of a proof. A login says something to the organization that
-- it belongs to and to no other.
CREATE FUNCTION outside_login_stands(login uuid, as_it_was uuid, organization uuid) RETURNS boolean
    LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT EXISTS (
        SELECT FROM outside_logins l
        WHERE l.id = $1 AND l.edition = $2 AND l.organization_id = $3 AND l.disabled_at IS NULL);
END;

-- No foreign key: what a login proved says nothing any more once it is gone, and nobody reads it. A proof
-- that names none, as an earlier version would write it, says nothing either. No version could make one.
ALTER TABLE session_proofs ADD COLUMN outside_login_id uuid, ADD COLUMN outside_edition uuid;
ALTER POLICY person_creates ON session_proofs WITH CHECK (
    person_id = scope_person()
    AND (organization_id IS NULL OR (organization_id IN (SELECT person_organizations())
        AND outside_login_stands(outside_login_id, outside_edition, organization_id))));

-- The editions of the logins that counted when somebody signed in to an app, each of the organization that
-- they came through.
ALTER TABLE app_sessions ADD COLUMN outside_editions uuid[] NOT NULL DEFAULT '{}';
