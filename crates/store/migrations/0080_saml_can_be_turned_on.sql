-- A login that speaks SAML can be turned on (ticket 45, part h, refusals R68 and R69). What held it off goes. From here
-- on it is held by what holds the other kinds (0083: a statement of the program turns on only what is marked as tried),
-- and by the program: an owner does it, for the list that they were shown, after a try of their own.
DROP TRIGGER saml_stays_off ON outside_logins;
DROP FUNCTION outside_saml_stays_off();

-- An address can go to somebody else one day, who then comes in as the person before them. So whoever turns the login on
-- hears of it. Null for a try from before there was this column, which has to be made again.
ALTER TABLE outside_logins
    ADD COLUMN tried_name_is_address boolean,
    ADD CHECK (tried_name_is_address IS NULL OR kind = 'saml');

CREATE OR REPLACE FUNCTION outside_login_harmless() RETURNS text[] LANGUAGE sql IMMUTABLE
    RETURN ARRAY[
        -- What it is called on the button.
        'title',
        -- That it was tried says nothing else of it, nor by whom, nor what came.
        'tried_at', 'tried_by', 'tried_with', 'tried_name_is_address',
        -- It counts the harmless changes too.
        'version',
        -- Who set the address, and when: the address itself counts.
        'sign_in_set_at', 'sign_in_set_by_membership', 'sign_in_set_by_agent', 'sign_in_set_on_word_of',
        -- Nobody is known by what they are called there, nor by their address. But it is to be tried anew (0079).
        'address_in', 'name_in',
        -- That it was turned on counts by itself.
        'turned_on_at',
        -- It follows from the kind. And it is empty while a row is being written, which would look like a change.
        'by_saml'];

CREATE OR REPLACE FUNCTION outside_login_untried() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    same CONSTANT text[] := array_remove(array_remove(hallkeep.outside_login_harmless(), 'address_in'), 'name_in')
        || ARRAY['disabled_at'];
BEGIN
    IF to_jsonb(NEW) - same <> to_jsonb(OLD) - same THEN
        NEW.tried_at := NULL;
    END IF;
    IF NEW.tried_at IS NULL THEN
        NEW.tried_by := NULL;
        NEW.tried_with := NULL;
        NEW.tried_name_is_address := NULL;
    END IF;
    RETURN NEW;
END
$$;
