-- Whoever signs up to an app can make an organization of their own by it, as its owner (ticket 41, refusals R52 and
-- R57). There need be none then that they all go into. Where there was one the row goes on naming it: turned back, they
-- go into that one again. 0060 lets the column be empty too, and either of the two can come first.
ALTER TABLE sign_ups
    ADD COLUMN own boolean NOT NULL DEFAULT false,
    ALTER COLUMN into_organization_id DROP NOT NULL;

-- Who made which customer by signing up. One person makes only so many, and their letters are counted together, as
-- nobody at the app's organization has looked at any of them.
CREATE TABLE customers_by_sign_up (
    organization_id uuid PRIMARY KEY REFERENCES organizations,
    -- Stays when the app is removed: the letters go on being counted with those of the others.
    app_id uuid NOT NULL,
    person_id uuid NOT NULL REFERENCES people,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX customers_by_sign_up_of_person ON customers_by_sign_up (person_id, app_id);

ALTER TABLE customers_by_sign_up ENABLE ROW LEVEL SECURITY;
ALTER TABLE customers_by_sign_up FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON customers_by_sign_up FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON customers_by_sign_up FOR SELECT USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON customers_by_sign_up FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY person ON customers_by_sign_up FOR SELECT USING (person_id = scope_person());
-- 0050 makes these two for the tables that were there before it.
CREATE POLICY removal_reads ON customers_by_sign_up FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON customers_by_sign_up FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
