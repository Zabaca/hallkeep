-- The keys of certificates that were taken away since somebody else may have them (ticket 45, refusal R69). A server
-- goes on naming such a certificate in its metadata until somebody changes it there, and whoever reads that again would
-- put it back without a word. So no login of the organization takes a certificate with one of these anew.
CREATE TABLE outside_known_keys (
    organization_id uuid NOT NULL REFERENCES organizations (id),
    -- Of the public key, as in `outside_certificates`.
    key_hash sha256 NOT NULL,
    said_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, key_hash)
);
ALTER TABLE outside_known_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE outside_known_keys FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON outside_known_keys FOR EACH ROW EXECUTE FUNCTION one_way();
-- It is said once, and nobody takes it back.
CREATE POLICY organization_reads ON outside_known_keys FOR SELECT USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON outside_known_keys FOR INSERT
    WITH CHECK (organization_id = scope_organization());
-- What an organization had is removed 30 days after it ended (0050).
CREATE POLICY removal_reads ON outside_known_keys FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON outside_known_keys FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
