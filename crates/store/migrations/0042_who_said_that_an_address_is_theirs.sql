-- What an organization shows as somebody's address is told to apps only after that person has said here that it
-- is theirs (ticket 26b, `written-addresses`). Otherwise whoever may write addresses writes one after the other,
-- and reads from an app of their own which of them the person has shown elsewhere.
--
-- Whoever joins with an address says so by joining. Of one that was changed before this, nobody knows, so they
-- are asked once.
ALTER TABLE memberships ADD COLUMN address_said boolean NOT NULL DEFAULT true;
ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY;
UPDATE memberships SET address_said = false
    WHERE changed_at IS NOT NULL AND changed_at IS DISTINCT FROM back_since;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;
-- From here on, whoever makes a membership and does not think of it has nothing told.
ALTER TABLE memberships ALTER COLUMN address_said SET DEFAULT false;

-- Only where the person is named beside the organization, as when they join, can it become true. It goes with
-- any other address, whoever writes that and whatever they say of this.
CREATE FUNCTION keep_address_said() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF hallkeep.scope_organization() IS NOT DISTINCT FROM NEW.organization_id
        AND hallkeep.scope_person() IS NOT DISTINCT FROM NEW.person_id THEN
        RETURN NEW;
    END IF;
    IF lower(NEW.address::text COLLATE "C") <> lower(OLD.address::text COLLATE "C") THEN
        NEW.address_said := false;
    ELSIF NEW.address_said AND NOT OLD.address_said THEN
        RAISE EXCEPTION 'only the person says that an address is theirs'
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER keeps_address_said BEFORE UPDATE ON memberships
    FOR EACH ROW EXECUTE FUNCTION keep_address_said();

-- The apps that they go on to in this session without saying whether an address is theirs, so that they are not
-- asked at each opening. A session that replaces another takes this along. Nothing of the address is in it.
ALTER TABLE sessions ADD COLUMN address_left_out uuid[] NOT NULL DEFAULT '{}';
