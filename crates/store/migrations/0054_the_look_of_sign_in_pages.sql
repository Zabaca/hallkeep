-- What an organization, and each of its apps, shows of itself on the pages of the way in (ticket 43). It is
-- written by the organization that owns it. It is read from inside that organization, one at a time: no purpose
-- lists what several of them show.

-- A picture as it is kept: a PNG that Hallkeep wrote anew, named by the hash of its bytes.
CREATE TABLE pictures (
    organization_id uuid NOT NULL REFERENCES organizations,
    hash sha256 NOT NULL,
    png bytea NOT NULL CHECK (octet_length(png) <= 204800),
    width integer NOT NULL CHECK (width BETWEEN 1 AND 1024),
    height integer NOT NULL CHECK (height BETWEEN 1 AND 1024),
    PRIMARY KEY (organization_id, hash)
);

CREATE TABLE looks (
    organization_id uuid NOT NULL REFERENCES organizations,
    -- None for the organization's own.
    app_id uuid,
    colour text CHECK (colour ~ '^#[0-9a-f]{6}$'),
    -- One line of the organization's own words.
    line text CHECK (char_length(line) BETWEEN 1 AND 120),
    help_address text CHECK (help_address ~ '^https://[!-~]+$' AND length(help_address) <= 2000),
    terms_address text CHECK (terms_address ~ '^https://[!-~]+$' AND length(terms_address) <= 2000),
    privacy_address text CHECK (privacy_address ~ '^https://[!-~]+$' AND length(privacy_address) <= 2000),
    picture sha256,
    picture_dark sha256,
    UNIQUE NULLS NOT DISTINCT (organization_id, app_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, picture) REFERENCES pictures (organization_id, hash),
    FOREIGN KEY (organization_id, picture_dark) REFERENCES pictures (organization_id, hash)
);

ALTER TABLE pictures ENABLE ROW LEVEL SECURITY;
ALTER TABLE pictures FORCE ROW LEVEL SECURITY;
CREATE POLICY organization ON pictures USING (organization_id = scope_organization());

ALTER TABLE looks ENABLE ROW LEVEL SECURITY;
ALTER TABLE looks FORCE ROW LEVEL SECURITY;
CREATE POLICY organization ON looks USING (organization_id = scope_organization());
-- The page of somebody's apps looks as their organization does, when they are in one.
CREATE POLICY person ON looks FOR SELECT
    USING (app_id IS NULL AND organization_id IN (SELECT person_organizations()));

-- Whose a look or a picture is stays so.
CREATE TRIGGER one_way BEFORE UPDATE ON looks FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE TRIGGER one_way BEFORE UPDATE ON pictures FOR EACH ROW EXECUTE FUNCTION one_way();

-- Kept nothing in: nothing ever wrote to it.
ALTER TABLE organizations DROP COLUMN look;

-- 0050 makes these for each table that was there before it.
DO $$
DECLARE
    of_one text;
BEGIN
    FOREACH of_one IN ARRAY ARRAY['looks', 'pictures'] LOOP
        EXECUTE format('CREATE POLICY removal_reads ON hallkeep.%I FOR SELECT
            USING (hallkeep.scope_purpose() = ''removal'' AND (organization_id IN (SELECT organization_id
                FROM hallkeep.organization_ends WHERE taken_back_at IS NULL
                    AND ended_at < now() - interval ''30 days 1 hour'')))', of_one);
        EXECUTE format('CREATE POLICY removal_removes ON hallkeep.%I FOR DELETE
            USING (hallkeep.scope_purpose() = ''removal'' AND (organization_id IN (SELECT organization_id
                FROM hallkeep.organization_ends WHERE taken_back_at IS NULL
                    AND ended_at < now() - interval ''30 days 1 hour'')))', of_one);
    END LOOP;
END
$$;
