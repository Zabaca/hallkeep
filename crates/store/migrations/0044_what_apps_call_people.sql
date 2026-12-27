-- What each app with SAML was told that somebody is called (ticket 32d). The app takes whoever is called so
-- for that person ever after, whatever became of our rows since.
--
-- `saml_person_ids_before` goes: it knew only the last of those whom an id was taken from, and forgot them
-- with the app. It can hold nothing yet, since no version could make an app with SAML before this one.
DROP TABLE saml_person_ids_before;

-- By what a name is found. It is no secret: whoever can read the table can try addresses until one fits. All
-- that it does is to keep the names themselves out of the table, and not to show that two apps have the same
-- one. There is no key in it, because the memory would be lost with the key.
CREATE FUNCTION saml_name(app uuid, called text) RETURNS sha256 LANGUAGE sql STABLE STRICT PARALLEL SAFE
    RETURN pg_catalog.sha256(uuid_send(app) || convert_to(saml_fold(called), 'UTF8'));

-- Who was called so, one after the other. Whoever has the last turn has the name. Rows are only added, so
-- that everybody who had it can be named: when an id is taken away, it is still theirs until somebody else is
-- given it. Two who come under a new name at one moment want the same turn, and one of them gets it.
--
-- A row belongs to the organization whose app it is, and outlives the app, its connection and anybody's
-- membership: `app_id` is no foreign key, and nobody is ever removed from `people`. No version removes an
-- organization. One that does takes along the rows of its own apps. Its people keep what they are called at
-- the apps of others, which know them still.
CREATE TABLE saml_names (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    name sha256 NOT NULL,
    turn integer NOT NULL CHECK (turn > 0),
    -- Also of another organization that the app is open to.
    person_id uuid NOT NULL REFERENCES people,
    since timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, app_id, name, turn)
);

-- What an app ever called itself. An app that is added again has another id here and is the same one to its
-- people, and so is one that is put in the place of the first while that is still there. So what any app with
-- the same id was told counts for each of them.
CREATE TABLE saml_app_ids (
    organization_id uuid NOT NULL REFERENCES organizations,
    entity_id text NOT NULL,
    app_id uuid NOT NULL,
    PRIMARY KEY (organization_id, entity_id, app_id)
);

DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['saml_names', 'saml_app_ids'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', one);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', one);
        EXECUTE format(
            'CREATE TRIGGER one_way BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION one_way()', one);
        EXECUTE format('CREATE POLICY organization_reads ON %I FOR SELECT
            USING (organization_id = scope_organization())', one);
        EXECUTE format('CREATE POLICY organization_creates ON %I FOR INSERT
            WITH CHECK (organization_id = scope_organization())', one);
    END LOOP;
END
$$;
