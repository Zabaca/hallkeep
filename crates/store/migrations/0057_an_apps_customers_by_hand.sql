-- What the app's organization needs to make its customers itself and to find them again (ticket 42c).

-- The app's own id for a customer, one for each. It stands on the opening, which is the app's organization's row,
-- and goes with it when the customer closes the app.
ALTER TABLE app_organizations ADD COLUMN their_id text;
ALTER TABLE app_organizations ADD CONSTRAINT app_organizations_their_id_check
    CHECK (their_id IS NULL OR (made_for_app AND char_length(their_id) BETWEEN 1 AND 200));
CREATE UNIQUE INDEX app_organizations_their_id_key ON app_organizations (organization_id, app_id, their_id)
    WHERE their_id IS NOT NULL;

-- An invitation can bring an app with it, and a role in that app: who joins by it has both at once. It gives
-- them only while the app is open to the organization, so closing the app takes them off the invitation, and
-- opening it again brings them back to nobody. The column is not called app_id, which never changes.
ALTER TABLE invitations ADD COLUMN gives_app uuid;
ALTER TABLE invitations ADD COLUMN gives_role uuid;
ALTER TABLE invitations ADD CONSTRAINT invitations_gives_app_fkey FOREIGN KEY (gives_app, organization_id)
    REFERENCES app_organizations (app_id, served_organization_id) ON DELETE SET NULL (gives_app);
-- The role is the app's, which belongs to its organization, as with `access`. Without the app it says nothing.
ALTER TABLE invitations ADD CONSTRAINT invitations_gives_role_fkey FOREIGN KEY (gives_app, gives_role)
    REFERENCES roles (app_id, id) ON DELETE SET NULL (gives_role);
CREATE INDEX invitations_that_give ON invitations (gives_app, organization_id) WHERE gives_app IS NOT NULL;

-- Whose customer an organization is: the app's organization and the app that it was made for. A customer can call
-- itself like any other organization, so an invitation to it says this, and goes on saying it when the app is closed
-- to it. Each is emptied when what it names is removed, and with either one empty it says nothing.
ALTER TABLE organizations ADD COLUMN customer_of_organization uuid REFERENCES organizations ON DELETE SET NULL;
ALTER TABLE organizations ADD COLUMN customer_of_app uuid REFERENCES apps ON DELETE SET NULL;
CREATE INDEX organizations_customer_of_organization ON organizations (customer_of_organization)
    WHERE customer_of_organization IS NOT NULL;
CREATE INDEX organizations_customer_of_app ON organizations (customer_of_app) WHERE customer_of_app IS NOT NULL;
ALTER TABLE organizations NO FORCE ROW LEVEL SECURITY;
ALTER TABLE app_organizations NO FORCE ROW LEVEL SECURITY;
UPDATE organizations o SET customer_of_organization = s.organization_id, customer_of_app = s.app_id
    FROM app_organizations s WHERE s.served_organization_id = o.id AND s.made_for_app;
ALTER TABLE organizations FORCE ROW LEVEL SECURITY;
ALTER TABLE app_organizations FORCE ROW LEVEL SECURITY;
CREATE FUNCTION customer_of_becomes_no_other() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.customer_of_organization IS DISTINCT FROM OLD.customer_of_organization
            AND NEW.customer_of_organization IS NOT NULL
        OR NEW.customer_of_app IS DISTINCT FROM OLD.customer_of_app AND NEW.customer_of_app IS NOT NULL
    THEN
        RAISE EXCEPTION 'whose customer an organization is never changes' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER customer_of_becomes_no_other BEFORE UPDATE OF customer_of_organization, customer_of_app
    ON organizations FOR EACH ROW EXECUTE FUNCTION customer_of_becomes_no_other();

-- The scope `maker` reads the one organization and the one app that src/scope.rs names, and nothing else.
CREATE FUNCTION scope_maker() RETURNS uuid LANGUAGE sql STABLE PARALLEL SAFE
    RETURN nullif(current_setting('hallkeep.maker', true), '')::uuid;
CREATE FUNCTION scope_made_for() RETURNS uuid LANGUAGE sql STABLE PARALLEL SAFE
    RETURN nullif(current_setting('hallkeep.made_for', true), '')::uuid;
CREATE POLICY maker_reads ON organizations FOR SELECT USING (scope_purpose() = 'maker' AND id = scope_maker());
CREATE POLICY maker_reads ON apps FOR SELECT USING (scope_purpose() = 'maker' AND id = scope_made_for());

-- Every id that the app has had a customer by, and whose it was last. An id is not free for another customer
-- because the one that had it was given another, closed the app, or ended: the app finds its customer by it, and
-- with it all that it keeps of them. Nothing of the customer is kept here but which it was: what it was called is
-- read where its yes told it, and of one that is removed for good only that it is gone is said.
CREATE TABLE app_their_ids (
    organization_id uuid NOT NULL,
    app_id uuid NOT NULL,
    their_id text NOT NULL,
    customer_id uuid NOT NULL,
    PRIMARY KEY (organization_id, app_id, their_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);
ALTER TABLE app_their_ids ENABLE ROW LEVEL SECURITY;
ALTER TABLE app_their_ids FORCE ROW LEVEL SECURITY;
CREATE POLICY organization ON app_their_ids USING (organization_id = scope_organization());
-- It goes with the organization whose app it is. 0050 made these policies for the tables that were there before it.
CREATE POLICY removal_reads ON app_their_ids FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON app_their_ids FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE TRIGGER one_way BEFORE UPDATE ON app_their_ids FOR EACH ROW EXECUTE FUNCTION one_way();
