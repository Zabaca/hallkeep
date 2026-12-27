-- What each organization signs its SAML answers with (ticket 32b).
--
-- One key signs. Beside it there can be one more: the next, which apps are told of before it signs, or the
-- one before, until somebody ends it. The id that apps know the organization's login by is in no table: it
-- is made from the issuer and the organization, neither of which ever changes.

CREATE TABLE saml_keys (
    organization_id uuid NOT NULL REFERENCES organizations,
    id uuid NOT NULL,
    signs boolean NOT NULL,
    has_signed boolean NOT NULL,
    -- When it began to sign, or stopped, or was made.
    since timestamptz NOT NULL,
    -- As DER. Apps have a copy of it.
    certificate bytea NOT NULL CHECK (length(certificate) BETWEEN 1 AND 16384),
    -- What the certificate says, which only a program reads.
    ends_at timestamptz NOT NULL,
    -- Sealed with the key ring, for this organization and this row.
    private_key bytea NOT NULL,
    PRIMARY KEY (organization_id, id),
    CHECK (has_signed OR NOT signs),
    -- One that signs and one that does not. It is looked at when a statement ends, so that one statement
    -- lets the two change places.
    CONSTRAINT saml_keys_one_of_each_key UNIQUE (organization_id, signs) DEFERRABLE INITIALLY IMMEDIATE
);

ALTER TABLE saml_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE saml_keys FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON saml_keys FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON saml_keys USING (organization_id = scope_organization());

-- A key is made once. What is sealed for one row opens in no other, and apps know its certificate.
CREATE FUNCTION same_saml_key() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.id, NEW.certificate, NEW.ends_at, NEW.private_key)
        IS DISTINCT FROM (OLD.id, OLD.certificate, OLD.ends_at, OLD.private_key) THEN
        RAISE EXCEPTION 'of a SAML key only what it is for changes' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER same_key BEFORE UPDATE ON saml_keys FOR EACH ROW EXECUTE FUNCTION same_saml_key();
