-- A first and a last name, for the apps that ask for them apart (ticket 35c). They stand beside the name,
-- which stays what Hallkeep shows, and are of one membership like it. Null when there is none: `title` takes no
-- empty text. An earlier version of the program that runs beside a new one while it is put in its place writes
-- neither, so there is nothing that it could lose.
ALTER TABLE memberships ADD COLUMN given_name title;
ALTER TABLE memberships ADD COLUMN family_name title;

-- Whether an app cannot do without them. Then whoever looks after it is told who lacks one. Nobody is kept out
-- by it.
ALTER TABLE apps ADD COLUMN needs_full_name boolean NOT NULL DEFAULT false;

-- They can fill an attribute of an app with SAML.
ALTER TABLE saml_connections
    DROP CONSTRAINT saml_connections_sources_check,
    ADD CONSTRAINT saml_connections_sources_check CHECK (sources <@ ARRAY[
        'permanent_id', 'address', 'name', 'given_name', 'family_name', 'groups', 'roles']);
