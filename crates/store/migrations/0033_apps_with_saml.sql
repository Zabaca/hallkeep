-- Apps that sign people in with SAML: how each is set up, who is called there what they were called before
-- Hallkeep, and which requests were answered (ticket 32c).

-- What could be read as the same name. An app may take two for one person that differ in capitals, or in how
-- a letter is written, so no two people have such at one app. Unicode's own tables decide, as in 0025.
CREATE FUNCTION saml_fold(called text) RETURNS text LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN normalize(casefold(normalize(called, NFKC) COLLATE "pg_unicode_fast"), NFKC) COLLATE "C";

CREATE TABLE saml_connections (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    -- What the app calls itself. Several can have the same, see `saml_addresses`.
    entity_id text NOT NULL CHECK (octet_length(entity_id) BETWEEN 1 AND 1024 AND entity_id !~ '\s'),
    -- As DER, those that the app signs its requests with.
    certificates bytea[] NOT NULL DEFAULT '{}' CHECK (cardinality(certificates) <= 10),
    checks_requests boolean NOT NULL,
    name_format text NOT NULL CHECK (name_format IN ('unspecified', 'email', 'persistent')),
    name_from text NOT NULL CHECK (name_from IN ('address', 'permanent_id')),
    name_within text CHECK (octet_length(name_within) BETWEEN 1 AND 1024),
    name_meant_for text CHECK (octet_length(name_meant_for) BETWEEN 1 AND 1024),
    -- The name of each attribute, and what it is filled from. Never a text of somebody's choice.
    attributes text[] NOT NULL DEFAULT '{}' CHECK (cardinality(attributes) <= 50),
    sources text[] NOT NULL DEFAULT '{}'
        CHECK (sources <@ ARRAY['permanent_id', 'address', 'name', 'groups', 'roles']),
    signed text NOT NULL CHECK (signed IN ('both', 'answer', 'assertion')),
    PRIMARY KEY (organization_id, app_id),
    UNIQUE (organization_id, app_id, entity_id),
    CHECK (cardinality(attributes) = cardinality(sources)),
    -- Or every request would be refused.
    CHECK (NOT checks_requests OR cardinality(certificates) > 0),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);
CREATE INDEX saml_connections_called ON saml_connections (organization_id, entity_id);

-- Where an app takes answers, in its order. Two apps of an organization with one id have no address in common,
-- so a request that names one is of one app.
CREATE TABLE saml_addresses (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    entity_id text NOT NULL,
    place smallint NOT NULL CHECK (place BETWEEN 1 AND 100),
    address text NOT NULL CHECK (octet_length(address) BETWEEN 1 AND 1024 AND address !~ '\s'),
    -- What the app's metadata numbers it.
    number integer CHECK (number BETWEEN 0 AND 65535),
    PRIMARY KEY (organization_id, app_id, place),
    CONSTRAINT saml_addresses_one_app_key UNIQUE (organization_id, entity_id, address),
    UNIQUE (organization_id, app_id, number),
    FOREIGN KEY (organization_id, app_id, entity_id)
        REFERENCES saml_connections (organization_id, app_id, entity_id) ON DELETE CASCADE
);

-- Who is called at an app what they were called there before. It outlasts their membership, so that nobody
-- becomes them there after they left.
CREATE TABLE saml_person_ids (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    membership_id uuid NOT NULL,
    called text NOT NULL CHECK (length(called) BETWEEN 1 AND 256),
    folded text COLLATE "C" NOT NULL GENERATED ALWAYS AS (saml_fold(called)) STORED,
    PRIMARY KEY (organization_id, app_id, membership_id),
    CONSTRAINT saml_person_ids_one_person_key UNIQUE (organization_id, app_id, folded),
    -- One letter can become eighteen, and an index holds only so much.
    CONSTRAINT saml_person_ids_fit CHECK (octet_length(folded) BETWEEN 1 AND 2048),
    FOREIGN KEY (organization_id, app_id)
        REFERENCES saml_connections (organization_id, app_id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
-- Who was called so last, of the ids that were taken from somebody. Whoever is called so next is them at the
-- app, so nobody is before a person has said it knowing whose it was.
CREATE TABLE saml_person_ids_before (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    folded text COLLATE "C" NOT NULL,
    membership_id uuid NOT NULL,
    PRIMARY KEY (organization_id, app_id, folded),
    FOREIGN KEY (organization_id, app_id)
        REFERENCES saml_connections (organization_id, app_id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
CREATE INDEX saml_person_ids_before_of_membership
    ON saml_person_ids_before (organization_id, membership_id);
CREATE INDEX saml_person_ids_of_membership ON saml_person_ids (organization_id, membership_id);

-- The ids of requests that were answered, as hashes, so that none is answered twice.
CREATE TABLE saml_requests (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    hash sha256 NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (organization_id, app_id, hash),
    FOREIGN KEY (organization_id, app_id)
        REFERENCES saml_connections (organization_id, app_id) ON DELETE CASCADE
);
CREATE INDEX saml_requests_expired ON saml_requests (expires_at);

DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['saml_connections', 'saml_addresses', 'saml_person_ids',
        'saml_person_ids_before', 'saml_requests'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', one);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', one);
        EXECUTE format(
            'CREATE TRIGGER one_way BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION one_way()', one);
    END LOOP;
END
$$;
CREATE POLICY organization ON saml_connections USING (organization_id = scope_organization());
CREATE POLICY find_app ON saml_connections FOR SELECT USING (scope_purpose() = 'find_app');
CREATE POLICY organization ON saml_addresses USING (organization_id = scope_organization());
CREATE POLICY find_app ON saml_addresses FOR SELECT USING (scope_purpose() = 'find_app');
CREATE POLICY organization ON saml_person_ids USING (organization_id = scope_organization());
CREATE POLICY organization ON saml_person_ids_before USING (organization_id = scope_organization());
CREATE POLICY organization_reads ON saml_requests FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON saml_requests FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY upkeep_reads ON saml_requests FOR SELECT
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_removes ON saml_requests FOR DELETE
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
