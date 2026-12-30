-- What somebody agreed to as they signed up (ticket 41): where the app's terms of use and privacy notice stood on
-- the page on which they pressed the button, and when. What stood at those addresses that day is not known. It is
-- written down by the organization that the app belongs to, whose terms they are. It holds no name and no address
-- of theirs, so it stays as it is when their name is taken out (0073), and it goes with that organization.
CREATE TABLE agreements (
    organization_id uuid NOT NULL REFERENCES organizations,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    -- It stays when the app is removed: that somebody agreed stays so.
    app_id uuid NOT NULL,
    person_id uuid NOT NULL REFERENCES people,
    agreed_at timestamptz NOT NULL,
    terms_address text NOT NULL CHECK (terms_address ~ '^https://[!-~]+$' AND length(terms_address) <= 2000),
    privacy_address text CHECK (privacy_address ~ '^https://[!-~]+$' AND length(privacy_address) <= 2000),
    PRIMARY KEY (organization_id, id)
);
CREATE TRIGGER one_way BEFORE UPDATE ON agreements FOR EACH ROW EXECUTE FUNCTION one_way();

ALTER TABLE agreements ENABLE ROW LEVEL SECURITY;
ALTER TABLE agreements FORCE ROW LEVEL SECURITY;
CREATE POLICY organization ON agreements FOR SELECT USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON agreements FOR INSERT WITH CHECK (organization_id = scope_organization());

-- The two policies for removal, as 0050 asks of every table of an organization.
CREATE POLICY removal_reads ON agreements FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON agreements FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
