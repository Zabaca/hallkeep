-- Open sign-up (ticket 41, R57). An app takes in people whom nobody invited while somebody who manages it has
-- turned that on, and they all go into one organization that was made for them. The row stays when it is turned
-- off, so that it goes on with the same organization. It goes with the app, and when the app is closed there.
CREATE TABLE sign_ups (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    into_organization_id uuid NOT NULL,
    -- None while it is off.
    on_since timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, app_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (app_id, into_organization_id)
        REFERENCES app_organizations (app_id, served_organization_id) ON DELETE CASCADE
);

CREATE INDEX sign_ups_into ON sign_ups (into_organization_id);
CREATE INDEX sign_ups_of_app ON sign_ups (app_id);

ALTER TABLE sign_ups ENABLE ROW LEVEL SECURITY;
ALTER TABLE sign_ups FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON sign_ups FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON sign_ups USING (organization_id = scope_organization());
-- Whoever signs up is let in by the organization that they go into, which asks here whether it takes them.
CREATE POLICY served ON sign_ups FOR SELECT USING (into_organization_id = scope_organization());
CREATE POLICY find_app ON sign_ups FOR SELECT USING (scope_purpose() = 'find_app');

-- The same six digits show the address of somebody who signs up. The row says to which app, and it is what lets
-- them in there: once the digits were right it is good for as long as a name takes to type, however soon the
-- digits are over, and it is taken with the change that makes the person.
ALTER TABLE email_codes DROP CONSTRAINT email_codes_purpose_check;
ALTER TABLE email_codes
    ADD COLUMN app_id uuid REFERENCES apps ON DELETE CASCADE,
    ADD COLUMN shown_until timestamptz,
    ADD CONSTRAINT email_codes_purpose_check CHECK (purpose IN ('sign_in', 'verify', 'sign_up')),
    ADD CONSTRAINT email_codes_app CHECK ((purpose = 'sign_up') = (app_id IS NOT NULL)),
    ADD CONSTRAINT email_codes_shown CHECK (shown_until IS NULL OR purpose = 'sign_up');
CREATE INDEX email_codes_of_app ON email_codes (app_id) WHERE app_id IS NOT NULL;
