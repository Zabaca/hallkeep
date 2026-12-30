-- Whose certificate it is, by which one somebody came, and who tried a login that speaks SAML (ticket 45, part g,
-- refusal R69).
--
-- That a certificate signed once says nothing for it: whoever put a false one there can sign with it themselves. So
-- beside the time stands in whose try that was, and the last try of a login says who made it and what signed.
ALTER TABLE outside_certificates
    -- Whose try it last signed. None when that was for somebody who came to sign in, or before there was this column.
    ADD COLUMN last_tried_by uuid,
    -- Of one that an agent added: who said yes to it, or otherwise whose key the agent had.
    ADD COLUMN added_on_word_of uuid,
    ADD FOREIGN KEY (organization_id, last_tried_by) REFERENCES memberships (organization_id, id),
    ADD FOREIGN KEY (organization_id, added_on_word_of) REFERENCES memberships (organization_id, id),
    ADD CHECK (last_signed_at IS NOT NULL OR last_tried_by IS NULL),
    ADD CHECK (added_by_agent IS NOT NULL OR added_on_word_of IS NULL);
CREATE INDEX outside_certificates_added_on_word_of ON outside_certificates (organization_id, added_on_word_of);
CREATE INDEX outside_certificates_last_tried_by ON outside_certificates (organization_id, last_tried_by);

CREATE OR REPLACE FUNCTION outside_certificate_is_written() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    -- The fingerprint is empty while a row is being written.
    may_change CONSTANT text[] := '{last_signed_at,last_tried_by,fingerprint}';
BEGIN
    IF TG_OP = 'INSERT' THEN
        NEW.added_at := now();
        NEW.last_signed_at := NULL;
        NEW.last_tried_by := NULL;
    ELSIF to_jsonb(NEW) - may_change <> to_jsonb(OLD) - may_change THEN
        RAISE EXCEPTION 'of a certificate only when it last signed changes' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;

ALTER TABLE outside_logins
    -- Who tried it when `tried_at` was written, and the fingerprint of the certificate that signed, where one did.
    ADD COLUMN tried_by uuid,
    ADD COLUMN tried_with sha256,
    -- As with a certificate, of the address where people sign in.
    ADD COLUMN sign_in_set_on_word_of uuid,
    ADD FOREIGN KEY (organization_id, tried_by) REFERENCES memberships (organization_id, id),
    ADD FOREIGN KEY (organization_id, sign_in_set_on_word_of) REFERENCES memberships (organization_id, id),
    ADD CHECK (sign_in_set_by_agent IS NOT NULL OR sign_in_set_on_word_of IS NULL),
    ADD CHECK (tried_with IS NULL OR kind = 'saml');
CREATE INDEX outside_logins_tried_by ON outside_logins (organization_id, tried_by);
CREATE INDEX outside_logins_set_on_word_of ON outside_logins (organization_id, sign_in_set_on_word_of);

CREATE OR REPLACE FUNCTION outside_login_harmless() RETURNS text[] LANGUAGE sql IMMUTABLE
    RETURN ARRAY[
        -- What it is called on the button.
        'title',
        -- That it was tried says nothing else of it, nor by whom.
        'tried_at', 'tried_by', 'tried_with',
        -- It counts the harmless changes too.
        'version',
        -- Who set the address, and when: the address itself counts.
        'sign_in_set_at', 'sign_in_set_by_membership', 'sign_in_set_by_agent', 'sign_in_set_on_word_of',
        -- Nobody is known by what they are called there, nor by their address. But it is to be tried anew, below.
        'address_in', 'name_in',
        -- That it was turned on counts by itself.
        'turned_on_at',
        -- It follows from the kind. And it is empty while a row is being written, which would look like a change.
        'by_saml'];

CREATE OR REPLACE FUNCTION outside_login_is_written() RETURNS trigger LANGUAGE plpgsql AS $$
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
    ELSIF (NEW.sign_in_set_at, NEW.sign_in_set_by_membership, NEW.sign_in_set_by_agent, NEW.sign_in_set_on_word_of)
        IS DISTINCT FROM
        (OLD.sign_in_set_at, OLD.sign_in_set_by_membership, OLD.sign_in_set_by_agent, OLD.sign_in_set_on_word_of) THEN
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

-- Who tried it goes with that it was tried, whoever takes that away.
CREATE OR REPLACE FUNCTION outside_login_untried() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    same CONSTANT text[] := array_remove(array_remove(hallkeep.outside_login_harmless(), 'address_in'), 'name_in')
        || ARRAY['disabled_at'];
BEGIN
    IF to_jsonb(NEW) - same <> to_jsonb(OLD) - same THEN
        NEW.tried_at := NULL;
    END IF;
    IF NEW.tried_at IS NULL THEN
        NEW.tried_by := NULL;
        NEW.tried_with := NULL;
    END IF;
    RETURN NEW;
END
$$;
