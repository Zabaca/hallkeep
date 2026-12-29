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
