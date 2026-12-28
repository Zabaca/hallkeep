-- What each app with SAML was told that somebody is called (ticket 32d). The app takes whoever is called so
-- for that person ever after, whatever became of our rows since. To it, all of our rows with its id are one.
--
-- `saml_person_ids_before` goes: it knew only the last of those whom an id was taken from, and forgot them
-- with the app. It can hold nothing yet, since no version could make an app with SAML before this one.
DROP TABLE saml_person_ids_before;

-- By what a name is found. It is no secret: whoever can read the table can try addresses until one fits. All
-- that it does is to keep the names themselves out of the table, and not to show that two apps have the same
-- one. There is no key in it, because the memory would be lost with the key. No id has a space in it, so
-- none runs into the name.
CREATE FUNCTION saml_name(app uuid, entity_id text, called text) RETURNS sha256
    LANGUAGE sql STABLE STRICT PARALLEL SAFE
    RETURN pg_catalog.sha256(
        uuid_send(app) || convert_to(entity_id || ' ' || saml_fold(called), 'UTF8'));

-- Who was called so at a row of ours while it had this id, one after the other. Whoever has the last turn has
-- the name, unless another row of ours had one that it does not name. Rows are only added, so that everybody who had it can be named: when an id is taken away, it is
-- still theirs until somebody else is given it.
--
-- A row belongs to the organization whose app it is, and outlives the app, its connection and anybody's
-- membership: `app_id` is no foreign key, and nobody is ever removed from `people`. No version removes an
-- organization. One that does takes along the rows of its own apps. Its people keep what they are called at
-- the apps of others, which know them still.
CREATE TABLE saml_names (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    -- In the hash as well, so the key needs no place for it.
    entity_id text NOT NULL,
    name sha256 NOT NULL,
    turn integer NOT NULL CHECK (turn > 0),
    -- Also of another organization that the app is open to.
    person_id uuid NOT NULL REFERENCES people,
    -- When the transaction began, which is before anything that waited for it.
    since timestamptz NOT NULL DEFAULT now(),
    -- The turns that other rows of ours had when this one came, for the same app and name: `over_turns` has
    -- the last one of each of `over_apps`. The name went on from those people too. A turn that did not count
    -- here then, since it was another account's, is not among them, and is asked about when it does.
    over_apps uuid[] NOT NULL DEFAULT '{}',
    over_turns integer[] NOT NULL DEFAULT '{}',
    PRIMARY KEY (organization_id, app_id, name, turn),
    CHECK (cardinality(over_apps) = cardinality(over_turns))
);

-- What an app ever called itself. An app that is added again has another id here and is the same one to its
-- people, and so is one that is put in the place of the first while that is still there. So what any app was
-- told under an id counts for each that has it, unless a person said otherwise: see `saml_other_accounts`.
CREATE TABLE saml_app_ids (
    organization_id uuid NOT NULL REFERENCES organizations,
    entity_id text NOT NULL,
    app_id uuid NOT NULL,
    -- Every address where it ever took answers under this id, and what it was told last under it, each as
    -- `name=source`. For whoever is asked about another app with the id.
    addresses text[] NOT NULL,
    attributes text[] NOT NULL,
    -- What it was called when it was removed. Until then the app says it.
    name text,
    title text,
    PRIMARY KEY (organization_id, entity_id, app_id)
);

CREATE FUNCTION remember_saml_app() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE hallkeep.saml_app_ids SET name = OLD.name, title = OLD.title
    WHERE organization_id = OLD.organization_id AND app_id = OLD.id;
    RETURN OLD;
END
$$;
CREATE TRIGGER remembered BEFORE DELETE ON apps FOR EACH ROW EXECUTE FUNCTION remember_saml_app();

-- Of two apps with one id, a person said that `app_id` is another account at the same service, with people of
-- its own, like a second workspace at Slack. Only then do their names not count for each other. What
-- `app_id` was told before that counts for the other one still: it can have been in the other's place.
--
-- It is said of the addresses that the two have, and of the apps that there are. So the row goes when either
-- gets an address that it did not have, and a third app meets the names of both.
CREATE TABLE saml_other_accounts (
    organization_id uuid NOT NULL REFERENCES organizations,
    entity_id text NOT NULL,
    app_id uuid NOT NULL,
    other_app_id uuid NOT NULL,
    -- Later than the beginning of every transaction that it waited for.
    since timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (organization_id, entity_id, app_id, other_app_id)
);

-- What an admin said of people at an app, or of the app, was said of the one with this id. It would come along
-- to another one, where nobody said it.
CREATE FUNCTION saml_id_is_fixed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT FROM hallkeep.saml_person_ids
            WHERE organization_id = OLD.organization_id AND app_id = OLD.app_id)
        OR EXISTS (SELECT FROM hallkeep.saml_other_accounts
            WHERE organization_id = OLD.organization_id AND app_id = OLD.app_id
                AND entity_id = OLD.entity_id) THEN
        RAISE EXCEPTION 'the id of this app is fixed' USING ERRCODE = 'check_violation',
            CONSTRAINT = 'saml_id_is_fixed';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER fixed BEFORE UPDATE ON saml_connections FOR EACH ROW
    WHEN (NEW.entity_id <> OLD.entity_id) EXECUTE FUNCTION saml_id_is_fixed();

DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['saml_names', 'saml_app_ids', 'saml_other_accounts'] LOOP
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
CREATE POLICY organization_changes ON saml_app_ids FOR UPDATE
    USING (organization_id = scope_organization()) WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_removes ON saml_other_accounts FOR DELETE
    USING (organization_id = scope_organization());
