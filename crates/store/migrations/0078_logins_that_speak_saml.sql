-- A customer's own server that speaks SAML, as one more kind of outside login (ticket 45, parts d and e, R68).
--
-- No version could make one before this, so all that is there is of the other kinds.
ALTER TABLE outside_logins
    -- The address where people sign in there, which a browser is sent to.
    ADD COLUMN sign_in text CHECK (octet_length(sign_in) BETWEEN 1 AND 1024 AND sign_in LIKE 'https://%'),
    -- Whoever set it, and when. Neither of the two ids is there when it was somebody at the machine itself. The
    -- time is written by the database, with each address.
    ADD COLUMN sign_in_set_at timestamptz,
    ADD COLUMN sign_in_set_by_membership uuid,
    ADD COLUMN sign_in_set_by_agent uuid,
    -- The attributes that hold the address and the name of a person, by the name that the server gives them.
    ADD COLUMN address_in text CHECK (length(address_in) BETWEEN 1 AND 256),
    ADD COLUMN name_in text CHECK (length(name_in) BETWEEN 1 AND 256),
    -- When it was last turned on, also by the database. Whoever turns it on again is shown what changed since.
    ADD COLUMN turned_on_at timestamptz,
    -- For the keys below, which hold what can only belong to a login that speaks SAML, or to one that does not.
    ADD COLUMN by_saml boolean NOT NULL GENERATED ALWAYS AS (kind = 'saml') STORED,
    ADD UNIQUE (organization_id, id, by_saml),
    ADD FOREIGN KEY (organization_id, sign_in_set_by_membership) REFERENCES memberships (organization_id, id),
    ADD FOREIGN KEY (organization_id, sign_in_set_by_agent) REFERENCES agents (organization_id, id),
    ADD CHECK (sign_in_set_by_membership IS NULL OR sign_in_set_by_agent IS NULL),
    ADD CHECK (sign_in IS NOT NULL OR num_nonnulls(sign_in_set_at, sign_in_set_by_membership, sign_in_set_by_agent) = 0),
    DROP CONSTRAINT outside_logins_kind_check,
    ADD CONSTRAINT outside_logins_kind_check CHECK (kind IN ('open_id', 'google', 'github', 'saml')),
    -- Many servers show what they call themselves only once they know us, so a SAML login begins without.
    DROP CONSTRAINT outside_logins_check,
    ADD CHECK (CASE kind WHEN 'open_id' THEN issuer IS NOT NULL WHEN 'saml' THEN true ELSE issuer IS NULL END),
    -- No kind has what is another's.
    ADD CHECK (kind = 'saml' OR num_nonnulls(sign_in, address_in, name_in) = 0),
    ADD CHECK (kind <> 'saml' OR num_nonnulls(client_id, only_claim) = 0),
    -- It is their own server, so everybody who comes by it is theirs.
    DROP CONSTRAINT outside_logins_check4,
    ADD CHECK (lets_in <> 'everybody' OR kind IN ('open_id', 'saml') OR only_claim IS NOT NULL),
    ADD CHECK (kind <> 'saml' OR disabled_at IS NOT NULL OR num_nulls(issuer, sign_in) = 0);
CREATE INDEX outside_logins_set_by_membership ON outside_logins (organization_id, sign_in_set_by_membership);
CREATE INDEX outside_logins_set_by_agent ON outside_logins (organization_id, sign_in_set_by_agent);
-- People are known by the issuer and not by the login alone. With two logins to one server, whoever sets one up
-- could hold a name in it that is somebody else's in the other.
CREATE UNIQUE INDEX outside_logins_saml_issuer ON outside_logins (organization_id, issuer) WHERE kind = 'saml';

CREATE OR REPLACE FUNCTION outside_login_harmless() RETURNS text[] LANGUAGE sql IMMUTABLE
    RETURN ARRAY[
        -- What it is called on the button.
        'title',
        -- That it was tried says nothing else of it.
        'tried_at',
        -- It counts the harmless changes too.
        'version',
        -- Who set the address, and when: the address itself counts.
        'sign_in_set_at', 'sign_in_set_by_membership', 'sign_in_set_by_agent',
        -- That it was turned on counts by itself.
        'turned_on_at',
        -- It follows from the kind. And it is empty while a row is being written, which would look like a change.
        'by_saml'];

-- The issuer is who somebody is known by. Whoever could change it, or the kind, would take over all of them.
CREATE FUNCTION outside_login_is_written() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    is_new CONSTANT boolean := TG_OP = 'INSERT';
BEGIN
    IF NOT is_new AND (NEW.kind <> OLD.kind
        OR OLD.issuer IS NOT NULL AND NEW.issuer IS DISTINCT FROM OLD.issuer) THEN
        RAISE EXCEPTION 'another server is another login' USING ERRCODE = 'restrict_violation';
    END IF;
    -- Nobody says another time than the one it is.
    IF is_new OR NEW.sign_in IS DISTINCT FROM OLD.sign_in THEN
        NEW.sign_in_set_at := CASE WHEN NEW.sign_in IS NOT NULL THEN now() END;
    ELSIF (NEW.sign_in_set_at, NEW.sign_in_set_by_membership, NEW.sign_in_set_by_agent)
        IS DISTINCT FROM (OLD.sign_in_set_at, OLD.sign_in_set_by_membership, OLD.sign_in_set_by_agent) THEN
        RAISE EXCEPTION 'who set the address changes only with the address' USING ERRCODE = 'restrict_violation';
    END IF;
    IF NEW.disabled_at IS NULL AND (is_new OR OLD.disabled_at IS NOT NULL) THEN
        NEW.turned_on_at := now();
    ELSE
        NEW.turned_on_at := CASE WHEN NOT is_new THEN OLD.turned_on_at END;
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER is_written BEFORE INSERT OR UPDATE ON outside_logins
    FOR EACH ROW EXECUTE FUNCTION outside_login_is_written();

-- Reading SAML is where login servers have been broken most often. So a SAML login has a trigger of its own that
-- keeps it off, which stays when the one of 0062 goes. It goes once two readers and an attacker have tried it.
CREATE FUNCTION outside_saml_stays_off() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.disabled_at IS NULL AND (TG_OP = 'INSERT' OR OLD.disabled_at IS NOT NULL)
        AND row_security_active('hallkeep.outside_logins') THEN
        RAISE EXCEPTION 'a login by SAML cannot be turned on yet' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER saml_stays_off AFTER INSERT OR UPDATE ON outside_logins
    FOR EACH ROW WHEN (NEW.kind = 'saml') EXECUTE FUNCTION outside_saml_stays_off();

-- What a SAML login takes answers by: whoever has the key to one of them comes in as anybody who is known by the
-- login. In a table of their own, so that a new one is no change of the login and signs nobody out.
CREATE TABLE outside_certificates (
    organization_id uuid NOT NULL,
    login_id uuid NOT NULL,
    by_saml boolean NOT NULL DEFAULT true CHECK (by_saml),
    certificate bytea NOT NULL CHECK (octet_length(certificate) BETWEEN 1 AND 16384),
    -- What it is called by is what it is.
    fingerprint sha256 NOT NULL GENERATED ALWAYS AS (sha256(certificate)) STORED,
    -- Of its public key alone. A server can make its certificate anew with the key that it had, and then whoever has
    -- that key comes in by either.
    key_hash sha256 NOT NULL,
    ends_at timestamptz NOT NULL,
    -- Whoever added it, as with the address of the login.
    added_at timestamptz NOT NULL DEFAULT now(),
    added_by_membership uuid,
    added_by_agent uuid,
    -- When an answer was last taken by it.
    last_signed_at timestamptz,
    PRIMARY KEY (organization_id, login_id, fingerprint),
    FOREIGN KEY (organization_id, login_id, by_saml) REFERENCES outside_logins (organization_id, id, by_saml)
        ON DELETE CASCADE,
    FOREIGN KEY (organization_id, added_by_membership) REFERENCES memberships (organization_id, id),
    FOREIGN KEY (organization_id, added_by_agent) REFERENCES agents (organization_id, id),
    CHECK (added_by_membership IS NULL OR added_by_agent IS NULL)
);
CREATE INDEX outside_certificates_added_by_membership ON outside_certificates (organization_id, added_by_membership);
CREATE INDEX outside_certificates_added_by_agent ON outside_certificates (organization_id, added_by_agent);

-- An owner is shown who added each one, and when. So that never changes, and nobody writes another time.
CREATE FUNCTION outside_certificate_is_written() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        NEW.added_at := now();
        NEW.last_signed_at := NULL;
    -- The fingerprint is empty while a row is being written.
    ELSIF to_jsonb(NEW) - '{last_signed_at,fingerprint}'::text[]
        <> to_jsonb(OLD) - '{last_signed_at,fingerprint}'::text[] THEN
        RAISE EXCEPTION 'of a certificate only when it last signed changes' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER is_written BEFORE INSERT OR UPDATE ON outside_certificates
    FOR EACH ROW EXECUTE FUNCTION outside_certificate_is_written();

-- With others than it was tried with, it was not tried. The version counts too, for a try that is under way.
CREATE FUNCTION outside_certificate_untried() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    one hallkeep.outside_certificates := coalesce(NEW, OLD);
BEGIN
    UPDATE hallkeep.outside_logins SET tried_at = NULL, version = version + 1
        WHERE organization_id = one.organization_id AND id = one.login_id;
    RETURN NULL;
END
$$;
CREATE TRIGGER untried AFTER INSERT OR DELETE ON outside_certificates
    FOR EACH ROW EXECUTE FUNCTION outside_certificate_untried();

-- Each assertion counts once. What is here was taken, and it stays for as long as it could be taken again.
CREATE TABLE saml_seen (
    organization_id uuid NOT NULL,
    login_id uuid NOT NULL,
    -- Of the id that the other server gave it.
    assertion_hash sha256 NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (organization_id, login_id, assertion_hash),
    FOREIGN KEY (organization_id, login_id) REFERENCES outside_logins (organization_id, id) ON DELETE CASCADE
);
CREATE INDEX saml_seen_expired ON saml_seen (expires_at);

DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['outside_certificates', 'saml_seen'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', one);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', one);
        EXECUTE format(
            'CREATE TRIGGER one_way BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION one_way()', one);
        -- What an organization had is removed 30 days after it ended (0050).
        EXECUTE format('CREATE POLICY removal_reads ON %I FOR SELECT
            USING (scope_purpose() = ''removal'' AND is_to_be_removed(organization_id))', one);
        EXECUTE format('CREATE POLICY removal_removes ON %I FOR DELETE
            USING (scope_purpose() = ''removal'' AND is_to_be_removed(organization_id))', one);
    END LOOP;
END
$$;
CREATE POLICY organization ON outside_certificates USING (organization_id = scope_organization());
-- Whoever writes one hears whether it was there, and needs to read none.
CREATE POLICY organization_creates ON saml_seen FOR INSERT WITH CHECK (organization_id = scope_organization());
CREATE POLICY upkeep_reads ON saml_seen FOR SELECT USING (scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_removes ON saml_seen FOR DELETE USING (scope_purpose() = 'upkeep' AND expires_at < now());

-- Two servers can call themselves the same, and one server does when it speaks both ways: a name that somebody
-- chose in the one is not the id that somebody has in the other. So how it speaks is part of whose account it is.
ALTER TABLE outside_people
    ADD COLUMN by_saml boolean NOT NULL DEFAULT false,
    DROP CONSTRAINT outside_people_account_key,
    ADD CONSTRAINT outside_people_account_key UNIQUE (organization_id, issuer, subject, by_saml),
    -- It is the login's own way, whatever is written.
    DROP CONSTRAINT outside_people_organization_id_login_id_fkey,
    ADD FOREIGN KEY (organization_id, login_id, by_saml) REFERENCES outside_logins (organization_id, id, by_saml)
        ON DELETE SET NULL (login_id);

-- A try and a sign-in by SAML are found by the hash of the request's id, which the other server sees, and so not as
-- one that is found by the `state` of a browser: each address takes its own kinds alone. The answer to one waits
-- under a value of its own until the browser is back with its cookie. There is one for each, and it goes with it.
ALTER TABLE outside_begun
    ADD COLUMN answers uuid,
    ADD COLUMN by_saml boolean
        GENERATED ALWAYS AS (CASE WHEN what <> 'unknown' THEN what LIKE 'saml_%' END) STORED,
    ADD UNIQUE (organization_id, login_id, id),
    ADD UNIQUE (organization_id, answers),
    ADD FOREIGN KEY (organization_id, login_id, answers) REFERENCES outside_begun (organization_id, login_id, id)
        ON DELETE CASCADE,
    ADD FOREIGN KEY (organization_id, login_id, by_saml) REFERENCES outside_logins (organization_id, id, by_saml)
        ON DELETE CASCADE,
    DROP CONSTRAINT outside_begun_what_check,
    ADD CONSTRAINT outside_begun_what_check CHECK (CASE
        WHEN what IN ('try', 'saml_try') THEN num_nulls(state_hash, version, person_id) = 0
            AND num_nonnulls(edition, browser_hash, answers) = 0
        WHEN what IN ('sign_in', 'saml_sign_in') THEN num_nulls(state_hash, edition) = 0
            AND num_nonnulls(version, person_id, browser_hash, answers) = 0
        WHEN what = 'unknown' THEN num_nulls(edition, browser_hash) = 0
            AND num_nonnulls(state_hash, version, person_id, answers) = 0
        WHEN what = 'saml_answer' THEN num_nulls(state_hash, answers) = 0
            AND num_nonnulls(version, person_id, edition, browser_hash) = 0
        ELSE false END);
-- An answer is posted by whoever likes, with the login's id alone. Whether anybody waits there is asked first.
CREATE INDEX outside_begun_saml ON outside_begun (login_id) WHERE by_saml;
