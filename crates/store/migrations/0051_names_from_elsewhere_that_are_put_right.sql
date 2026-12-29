-- What somebody signed in as elsewhere, and what an app calls them, can be put right for as long as no app was told
-- it of them (ticket 36d-2c). From then on the app keeps their things under it, and nothing here changes that.

-- When the app was first told of them, by a sign-in or by an account in it. The sign-in goes a day after it is
-- over and the log goes in its time, but what the app was told stays with it.
ALTER TABLE app_person_ids ADD COLUMN told_at timestamptz;
DROP TRIGGER permanent ON app_person_ids;
-- Right after a move Postgres can take the table for empty. By the organization alone it would go through everybody
-- for each of them.
DROP INDEX app_person_ids_of_person;
CREATE INDEX app_person_ids_of_person ON app_person_ids (person_id, organization_id);

-- `last_opened` goes with the log, which can be kept for as little as 30 days. Of an id from before that nobody can
-- say whether the app was told, so it counts as told.
ALTER TABLE app_person_ids NO FORCE ROW LEVEL SECURITY;
ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY;
ALTER TABLE app_sessions NO FORCE ROW LEVEL SECURITY;
ALTER TABLE last_opened NO FORCE ROW LEVEL SECURITY;
ALTER TABLE app_accounts NO FORCE ROW LEVEL SECURITY;
UPDATE app_person_ids i SET told_at = now() FROM memberships m
WHERE m.person_id = i.person_id AND (
    i.created_at < now() - interval '30 days'
    OR EXISTS (SELECT FROM app_sessions s WHERE s.membership_id = m.id AND s.app_id = i.app_id)
    OR EXISTS (SELECT FROM last_opened o WHERE o.organization_id = m.organization_id
        AND o.membership_id = m.id AND o.app_id = i.app_id)
    OR EXISTS (SELECT FROM app_accounts a WHERE a.organization_id = m.organization_id
        AND a.membership_id = m.id AND a.app_id = i.app_id
        AND (a.account_id IS NOT NULL OR a.known_as <> '{}' OR a.unsure_since IS NOT NULL)));
ALTER TABLE app_accounts FORCE ROW LEVEL SECURITY;
ALTER TABLE last_opened FORCE ROW LEVEL SECURITY;
ALTER TABLE app_sessions FORCE ROW LEVEL SECURITY;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;
ALTER TABLE app_person_ids FORCE ROW LEVEL SECURITY;

CREATE TRIGGER permanent BEFORE UPDATE ON app_person_ids FOR EACH ROW
    WHEN (OLD.told_at IS NOT NULL
        OR (OLD.organization_id, OLD.app_id, OLD.person_id, OLD.called, OLD.tells_name, OLD.created_at)
            IS DISTINCT FROM
            (NEW.organization_id, NEW.app_id, NEW.person_id, NEW.called, NEW.tells_name, NEW.created_at))
    EXECUTE FUNCTION refuse('what an app calls somebody never changes');
-- Upkeep takes away those of an app that is gone, and they go with an organization that is removed.
CREATE TRIGGER told_stays BEFORE DELETE ON app_person_ids FOR EACH ROW
    WHEN (OLD.told_at IS NOT NULL AND coalesce(scope_purpose(), '') NOT IN ('upkeep', 'removal'))
    EXECUTE FUNCTION refuse('an app was told this id, and keeps what somebody has under it');
CREATE POLICY organization_removes ON app_person_ids FOR DELETE
    USING (organization_id = scope_organization());
CREATE POLICY ending_changes ON app_person_ids FOR UPDATE USING (scope_purpose() = 'ending');

-- It is written with the sign-in, before the app hears of it, and also when they come through another
-- organization. Whoever changes a name or an id waits for it, and it for them.
CREATE OR REPLACE FUNCTION note_last_opened() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    app uuid := (NEW.details #>> '{app,id}')::uuid;
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    INSERT INTO hallkeep.last_opened AS o (organization_id, membership_id, app_id, at, name, title)
    SELECT NEW.organization_id, NEW.actor_id, app, NEW.at,
        NEW.details #>> '{app,name}', NEW.details #>> '{app,title}'
    ON CONFLICT (organization_id, membership_id, app_id) DO UPDATE
        SET at = excluded.at, name = excluded.name, title = excluded.title
        WHERE o.at < excluded.at;
    UPDATE hallkeep.app_person_ids SET told_at = now()
    WHERE told_at IS NULL AND app_id = app AND person_id = (SELECT person_id FROM hallkeep.admissions
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.actor_id AND app_id = app
            AND ended_at IS NULL);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE FUNCTION note_told_of_account() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    who uuid := (SELECT person_id FROM hallkeep.memberships
        WHERE organization_id = NEW.organization_id AND id = NEW.membership_id);
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    UPDATE hallkeep.app_person_ids SET told_at = now()
    WHERE organization_id = NEW.organization_id AND app_id = NEW.app_id AND person_id = who AND told_at IS NULL;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;
CREATE TRIGGER told AFTER INSERT OR UPDATE ON app_accounts FOR EACH ROW
    WHEN (NEW.account_id IS NOT NULL OR NEW.known_as <> '{}' OR NEW.unsure_since IS NOT NULL)
    EXECUTE FUNCTION note_told_of_account();

-- Two who have each other's names by now are put right by one statement.
ALTER TABLE known_elsewhere
    DROP CONSTRAINT known_elsewhere_one_name_key,
    ADD CONSTRAINT known_elsewhere_one_name_key UNIQUE (organization_id, folded) DEFERRABLE;

DROP TRIGGER only_that_they_came ON known_elsewhere;
CREATE TRIGGER only_that_they_came BEFORE UPDATE ON known_elsewhere FOR EACH ROW
    WHEN (OLD.came_at IS NOT NULL AND OLD.came_at IS DISTINCT FROM NEW.came_at
        OR OLD.came_at IS DISTINCT FROM NEW.came_at AND OLD.person_id IS DISTINCT FROM scope_person()
        OR OLD.name_there IS DISTINCT FROM NEW.name_there
            AND OLD.organization_id IS DISTINCT FROM scope_organization()
        OR (OLD.organization_id, OLD.membership_id, OLD.person_id, OLD.place, OLD.id_there, OLD.was_made,
                OLD.created_at)
            IS DISTINCT FROM (NEW.organization_id, NEW.membership_id, NEW.person_id, NEW.place, NEW.id_there,
                NEW.was_made, NEW.created_at))
    EXECUTE FUNCTION refuse('who somebody was elsewhere never changes');
CREATE POLICY organization_changes ON known_elsewhere FOR UPDATE
    USING (organization_id = scope_organization());

-- An app is told what somebody signed in as, or it knows them by nothing else.
CREATE FUNCTION tells_the_name(id app_person_ids, folded text) RETURNS boolean LANGUAGE sql IMMUTABLE
    RETURN id.tells_name OR id.folded = folded COLLATE "C";
CREATE FUNCTION refuse_told_name() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    told timestamptz[];
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    told := ARRAY(SELECT i.told_at FROM hallkeep.app_person_ids i
        WHERE i.organization_id = OLD.organization_id AND i.person_id = OLD.person_id
            AND hallkeep.tells_the_name(i, OLD.folded)
        FOR UPDATE);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    IF array_remove(told, NULL) <> '{}' THEN
        RAISE EXCEPTION 'an app was told this name, and keeps what somebody has under it'
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER told_stays BEFORE UPDATE ON known_elsewhere FOR EACH ROW
    WHEN (OLD.name_there IS DISTINCT FROM NEW.name_there) EXECUTE FUNCTION refuse_told_name();
