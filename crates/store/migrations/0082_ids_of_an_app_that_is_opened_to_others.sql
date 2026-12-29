-- What an app was told of somebody stays with it. Once an app is open to another organization it can be told of
-- anybody from there, and the one that owns it cannot see of whom. So from that moment all its ids count as told, and
-- stay as they are, for everybody alike and for good, also when it is closed to the others again. `told_at` says from
-- here on when an app was first told of somebody, or can have been.

-- Whoever keeps ids holds the app, and the reference to it is looked at before this: so either these are seen here,
-- or whoever keeps them sees that the app is open to others.
CREATE FUNCTION note_told_by_others() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    -- In one order, since two organizations can come to an app at once.
    PERFORM FROM hallkeep.app_person_ids
        WHERE app_id = NEW.app_id AND told_at IS NULL ORDER BY person_id FOR NO KEY UPDATE;
    UPDATE hallkeep.app_person_ids SET told_at = now() WHERE app_id = NEW.app_id AND told_at IS NULL;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;
CREATE TRIGGER told AFTER INSERT ON app_organizations FOR EACH ROW
    WHEN (NEW.served_organization_id <> NEW.organization_id)
    EXECUTE FUNCTION note_told_by_others();

-- Those that are open to others now, or were as far as the log goes back.
ALTER TABLE app_person_ids NO FORCE ROW LEVEL SECURITY;
ALTER TABLE app_organizations NO FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log NO FORCE ROW LEVEL SECURITY;
UPDATE app_person_ids i SET told_at = now() WHERE told_at IS NULL AND (
    EXISTS (SELECT FROM app_organizations o
        WHERE o.app_id = i.app_id AND o.served_organization_id <> i.organization_id)
    OR i.app_id IN (SELECT (l.details #>> '{app,id}')::uuid FROM audit_log l
        WHERE l.organization_id = i.organization_id AND l.kind IN ('app_offer_answered', 'app_closed_to')));
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;
ALTER TABLE app_organizations FORCE ROW LEVEL SECURITY;
ALTER TABLE app_person_ids FORCE ROW LEVEL SECURITY;
