-- Whether an app's own key makes customers of it without asking anybody (ticket 42e). Off until a person who
-- signed in just now turns it on. src/approvals.rs reads it where it weighs what an agent does.
ALTER TABLE apps ADD COLUMN makes_customers boolean NOT NULL DEFAULT false;

-- The letters that the organization of an app had written to owners of new customers and to whoever its apps' keys
-- invited there, so that no more than a few go to one address in a day. Each customer counts its own letters and
-- begins at none, and its invitations stand behind its walls. The address is not here: `address_mark` is a mark of it
-- and of the app, made with the key ring, so that whoever reads the table cannot try addresses against it and each
-- app is counted by itself. `over_all_mark` is one of the address alone, by which all apps of the organization are
-- counted together.
CREATE TABLE customer_letters (
    organization_id uuid NOT NULL REFERENCES organizations,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    address_mark bytea NOT NULL,
    over_all_mark bytea NOT NULL,
    at timestamptz NOT NULL,
    PRIMARY KEY (organization_id, id)
);
CREATE INDEX customer_letters_to ON customer_letters (organization_id, over_all_mark, at);
CREATE INDEX customer_letters_over ON customer_letters (at);

ALTER TABLE customer_letters ENABLE ROW LEVEL SECURITY;
ALTER TABLE customer_letters FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON customer_letters FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON customer_letters USING (organization_id = scope_organization());
-- One day is all that is asked.
CREATE POLICY upkeep_reads ON customer_letters FOR SELECT
    USING (scope_purpose() = 'upkeep' AND at < now() - interval '1 day');
CREATE POLICY upkeep_removes ON customer_letters FOR DELETE
    USING (scope_purpose() = 'upkeep' AND at < now() - interval '1 day');
-- It goes with the organization. 0050 made these policies for the tables that were there before it.
CREATE POLICY removal_reads ON customer_letters FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON customer_letters FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
