-- An outside login can be turned on (ticket 44, part 2b, refusal R60). That it takes an owner is held by the program.
-- That it was tried as it is now is held here too, for every way that the program has or gets to a login.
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
