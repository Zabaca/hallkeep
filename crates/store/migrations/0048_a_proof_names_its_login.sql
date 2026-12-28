-- What somebody proved through an outside login says through which, and as it was set up then (ticket 40, R51).
-- So a login that is removed, turned off or changed takes all of that with it at that moment, in sessions and
-- in sign-ins to apps that are open too. Nothing has to be cleaned up behind it, and nobody has to go into
-- the scope of the people who came through it.

-- An organization's outside logins. Ticket 44 brings what they are: here is only what a proof needs. The row is
-- the organization's alone, and nobody who comes by the login reads it.
CREATE TABLE outside_logins (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    disabled_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (organization_id, id)
);

-- The edition of each login that is turned on: the login as it is set up now. A change takes it away and makes
-- another one, and none ever comes back, not when the change is undone and not for a login that is made again
-- with the same id. That a login is off, gone or was changed all looks the same here: the edition is not there.
--
-- This is all that the people of the organization see of its logins, so that a proof of theirs can be held
-- against it.
CREATE TABLE outside_editions (
    edition uuid PRIMARY KEY,
    organization_id uuid NOT NULL,
    login_id uuid NOT NULL,
    UNIQUE (organization_id, login_id),
    FOREIGN KEY (organization_id, login_id) REFERENCES outside_logins (organization_id, id) ON DELETE CASCADE
);

-- The columns of a login whose change ends nothing that it proved. Every other one counts, also one that a
-- later migration adds: whoever adds it says so here, or leaves it to count, and in the test
-- `outside_logins::each_column_of_a_login_is_on_one_side`.
--
-- The secret by which the other server knows us is no column here. It gets a table of its own: a new one ends
-- nothing then, and nobody can show it by reading a login.
CREATE FUNCTION outside_login_harmless() RETURNS text[] LANGUAGE sql IMMUTABLE
    RETURN ARRAY[
        -- What it is called on the button.
        'title'];

CREATE FUNCTION outside_login_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    harmless CONSTANT text[] := hallkeep.outside_login_harmless();
BEGIN
    IF TG_OP = 'UPDATE' AND to_jsonb(NEW) - harmless = to_jsonb(OLD) - harmless THEN
        RETURN NULL;
    END IF;
    DELETE FROM hallkeep.outside_editions
        WHERE organization_id = NEW.organization_id AND login_id = NEW.id;
    IF NEW.disabled_at IS NULL THEN
        INSERT INTO hallkeep.outside_editions (organization_id, login_id)
            VALUES (NEW.organization_id, NEW.id);
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER changed AFTER INSERT OR UPDATE ON outside_logins
    FOR EACH ROW EXECUTE FUNCTION outside_login_changed();

-- Whoever writes one gets a new one, whatever they say.
CREATE FUNCTION new_edition() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.edition := gen_random_uuid();
    RETURN NEW;
END
$$;
CREATE TRIGGER new_edition BEFORE INSERT ON outside_editions
    FOR EACH ROW EXECUTE FUNCTION new_edition();

DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['outside_logins', 'outside_editions'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', one);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', one);
        EXECUTE format(
            'CREATE TRIGGER one_way BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION one_way()', one);
        EXECUTE format('CREATE POLICY organization_reads ON %I FOR SELECT
            USING (organization_id = scope_organization())', one);
        EXECUTE format('CREATE POLICY organization_creates ON %I FOR INSERT
            WITH CHECK (organization_id = scope_organization())', one);
        EXECUTE format('CREATE POLICY organization_removes ON %I FOR DELETE
            USING (organization_id = scope_organization())', one);
    END LOOP;
END
$$;
CREATE POLICY organization_changes ON outside_logins FOR UPDATE
    USING (organization_id = scope_organization()) WITH CHECK (organization_id = scope_organization());
-- As `person_organizations()`, asked of the one organization, so that somebody in 300 does not have them all read
-- for each proof. A single value cannot be turned into a list of them all.
CREATE POLICY person ON outside_editions FOR SELECT USING ((
    SELECT count(*) > 0 FROM memberships m
    WHERE m.organization_id = outside_editions.organization_id AND m.person_id = scope_person()
        AND m.ended_at IS NULL));

-- Whether what this login proved, as it was set up then, says anything to this organization now. It is asked
-- here alone, for the wall and for every reading of a proof, and finds the edition by its key. A login says
-- something to the organization that it belongs to and to no other. Whoever is not of that organization hears
-- no, whatever there is.
CREATE FUNCTION outside_login_stands(login uuid, as_it_was uuid, organization uuid) RETURNS boolean
    LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT EXISTS (
        SELECT FROM outside_editions e
        WHERE e.edition = $2 AND e.login_id = $1 AND e.organization_id = $3);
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

-- A key goes on when the login goes by which its maker had come. So it keeps which logins of the organization
-- stood in the session that it was made in, whatever else stood there. One that is made with a key has those of
-- that key, and of the session of whoever said yes to it. Whoever turns a login off can be shown them.
ALTER TABLE keys ADD COLUMN outside_logins uuid[] NOT NULL DEFAULT '{}';
