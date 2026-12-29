-- Whoever signs up to an app can make an organization of their own by it, as its owner (ticket 41, refusals R52 and
-- R57). There need be none then that they all go into. Where there was one the row goes on naming it: turned back, they
-- go into that one again. 0060 lets the column be empty too, and either of the two can come first.
ALTER TABLE sign_ups
    ADD COLUMN own boolean NOT NULL DEFAULT false,
    ALTER COLUMN into_organization_id DROP NOT NULL;

-- The customers that somebody made by signing up, and all that these have made as customers of apps of their own. Nobody
-- at the app's organization has looked at any of them. So one person makes only so many, and their letters are counted
-- together.
CREATE TABLE customers_by_sign_up (
    organization_id uuid PRIMARY KEY REFERENCES organizations,
    -- The app whose customers these letters are counted with: that of the first of them, however many came of it. It
    -- stays when that app is removed.
    counts_for uuid NOT NULL,
    -- Who signed up to which app, and a hash of the address that they showed, since whoever belongs nowhere any more
    -- comes back as somebody new. None of these where such an organization has made it.
    app_id uuid,
    person_id uuid REFERENCES people,
    address_hash bytea CHECK (octet_length(address_hash) = 32),
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(app_id, person_id, address_hash) IN (0, 3))
);
CREATE INDEX customers_by_sign_up_of_person ON customers_by_sign_up (person_id, app_id);
CREATE INDEX customers_by_sign_up_of_address ON customers_by_sign_up (address_hash, app_id);

ALTER TABLE customers_by_sign_up ENABLE ROW LEVEL SECURITY;
ALTER TABLE customers_by_sign_up FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON customers_by_sign_up FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON customers_by_sign_up FOR SELECT USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON customers_by_sign_up FOR INSERT
    WITH CHECK (organization_id = scope_organization());
-- How many somebody has made is asked of the address that they have shown as well, whoever they were then.
CREATE POLICY sign_in ON customers_by_sign_up FOR SELECT USING (scope_purpose() = 'sign_in');
-- 0050 makes these two for the tables that were there before it.
CREATE POLICY removal_reads ON customers_by_sign_up FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON customers_by_sign_up FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
