-- An account that was somebody else's all along (ticket 44, part 4b).

-- Whoever may change the organization removes the row, and the account belongs to nobody. It is asked in the person's
-- scope while the organization's still holds, which is how the organization asks about each of its people (0048).
-- Neither scope alone can do it, so no sign-in and nobody's own page removes one. Only of somebody who belongs there:
-- of whoever was ended the row stays, or they would come back as somebody new.
CREATE POLICY organization_releases ON outside_people FOR DELETE USING (
    organization_id = scope_organization() AND person_id = scope_person()
    AND EXISTS (SELECT FROM memberships m WHERE m.organization_id = outside_people.organization_id
        AND m.person_id = outside_people.person_id AND m.ended_at IS NULL));

-- Why a row has no login: its login was removed, or the person took the account off. Whoever reads the accounts of
-- somebody is told which. The database's own setting to none (`ON DELETE SET NULL`) comes from within a trigger, and
-- what the program writes does not. Every row without one was taken off until now, since a login with people on it
-- was not removed.
ALTER TABLE outside_people ADD COLUMN login_removed boolean NOT NULL DEFAULT false;
CREATE FUNCTION outside_account_loses_its_login() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.login_removed := NEW.login_id IS NULL AND (OLD.login_removed OR (OLD.login_id IS NOT NULL
        AND pg_trigger_depth() > 1));
    RETURN NEW;
END
$$;
CREATE TRIGGER login_removed BEFORE UPDATE OF login_id ON outside_people
    FOR EACH ROW EXECUTE FUNCTION outside_account_loses_its_login();
