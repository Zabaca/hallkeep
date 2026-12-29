-- Going over to another key for SAML, each app by itself (ticket 32g-4). An app in this table is answered with
-- the key that signed before, until somebody says that it has the certificate of the one that signs now. Every
-- other app is answered with the key that signs.
--
-- It is a table and not a column of the app's connection: whoever opens an app holds its connection for that
-- moment, and somebody who does so without a pause would keep an admin from going over.
CREATE TABLE saml_apps_staying (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    key_id uuid NOT NULL,
    PRIMARY KEY (organization_id, app_id),
    FOREIGN KEY (organization_id, app_id)
        REFERENCES saml_connections (organization_id, app_id) ON DELETE CASCADE,
    -- A key that still signs for an app does not end, whoever tries.
    CONSTRAINT saml_apps_staying_with_a_key FOREIGN KEY (organization_id, key_id)
        REFERENCES saml_keys (organization_id, id)
);
CREATE INDEX saml_apps_staying_with ON saml_apps_staying (organization_id, key_id);

ALTER TABLE saml_apps_staying ENABLE ROW LEVEL SECURITY;
ALTER TABLE saml_apps_staying FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON saml_apps_staying FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON saml_apps_staying USING (organization_id = scope_organization());
-- When its organization is removed (0050).
CREATE POLICY removal_reads ON saml_apps_staying FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON saml_apps_staying FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
