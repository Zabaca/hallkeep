-- By which certificate somebody came, and who tried a login that speaks SAML (ticket 45, part g, refusal R69).
--
-- That a certificate signed once says nothing for it: whoever put a false one there can sign with it themselves. So
-- beside the time stands in whose try that was, and the last try of a login says who made it and what signed.
ALTER TABLE outside_certificates
    -- Whose try it last signed. None when that was for somebody who came to sign in, or before there was this column.
    ADD COLUMN last_tried_by uuid,
    ADD FOREIGN KEY (organization_id, last_tried_by) REFERENCES memberships (organization_id, id),
    ADD CHECK (last_signed_at IS NOT NULL OR last_tried_by IS NULL);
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
    ADD FOREIGN KEY (organization_id, tried_by) REFERENCES memberships (organization_id, id),
    ADD CHECK (tried_with IS NULL OR kind = 'saml');
CREATE INDEX outside_logins_tried_by ON outside_logins (organization_id, tried_by);

CREATE OR REPLACE FUNCTION outside_login_harmless() RETURNS text[] LANGUAGE sql IMMUTABLE
    RETURN ARRAY[
        -- What it is called on the button.
        'title',
        -- That it was tried says nothing else of it, nor by whom.
        'tried_at', 'tried_by', 'tried_with',
        -- It counts the harmless changes too.
        'version',
        -- Who set the address, and when: the address itself counts.
        'sign_in_set_at', 'sign_in_set_by_membership', 'sign_in_set_by_agent',
        -- That it was turned on counts by itself.
        'turned_on_at',
        -- It follows from the kind. And it is empty while a row is being written, which would look like a change.
        'by_saml'];

-- Who tried it goes with that it was tried, whoever takes that away.
CREATE OR REPLACE FUNCTION outside_login_untried() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    same CONSTANT text[] := hallkeep.outside_login_harmless() || ARRAY['disabled_at'];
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
