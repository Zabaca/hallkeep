-- An outside login can be turned on (ticket 44, part 2b, refusal R60).
--
-- What is held here, and all of it: a statement of the program can neither add one that is on, nor turn one on that is
-- not marked as tried. It is looked at in the moment of turning on, and never again. So by SQL one that is on can be
-- given another client and stays on, and one that was tried goes on also when its secret is gone. Whoever is not held
-- by row security, as whoever restores a backup, is not held by this either.
--
-- By the program alone is held: that an owner turns it on, that it has a client and a secret, and that of one that is
-- on nothing changes but its title and its secret.
DROP TRIGGER stays_off ON outside_logins;
DROP FUNCTION outside_login_stays_off();

CREATE FUNCTION outside_login_was_tried() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.disabled_at IS NULL
        AND (TG_OP = 'INSERT' OR OLD.disabled_at IS NOT NULL AND NEW.tried_at IS NULL)
        AND row_security_active('hallkeep.outside_logins') THEN
        RAISE EXCEPTION 'an outside login is turned on only as it was tried' USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NULL;
END
$$;
-- After the walls have spoken, so that nobody hears of a login that is not theirs, and after "untried", so that a
-- change in the same breath counts.
CREATE TRIGGER was_tried AFTER INSERT OR UPDATE ON outside_logins
    FOR EACH ROW EXECUTE FUNCTION outside_login_was_tried();
