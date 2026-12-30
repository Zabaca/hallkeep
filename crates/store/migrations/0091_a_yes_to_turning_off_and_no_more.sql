-- Whether the last yes about somebody's account was to turning it off, and to no more (ticket 33). It outlasts the yes, which is
-- over once it is carried out, or refused by the app, or has waited for a day. Until they have the app again, or somebody has
-- said yes to more, their account is not deleted without a person being asked.
ALTER TABLE app_accounts ADD COLUMN only_off boolean NOT NULL DEFAULT false;

-- For the yeses that are there already. Whoever owns the table reads nothing behind its wall either.
ALTER TABLE app_accounts NO FORCE ROW LEVEL SECURITY;
UPDATE app_accounts SET only_off = true
WHERE coalesce(waits #>> '{agreed,step,close,how}', waits #>> '{refused,step,close,how}',
    waits #>> '{given_up,step,close,how}') = 'deactivate';
ALTER TABLE app_accounts FORCE ROW LEVEL SECURITY;

-- Each yes says it anew, whichever version of the program writes it.
CREATE FUNCTION a_yes_says_how_much() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.only_off := coalesce(NEW.waits #>> '{agreed,step,close,how}' = 'deactivate', false);
    RETURN NEW;
END
$$;
CREATE TRIGGER a_yes_says_how_much BEFORE INSERT OR UPDATE OF waits ON app_accounts
    FOR EACH ROW WHEN (NEW.waits ? 'agreed')
    EXECUTE FUNCTION a_yes_says_how_much();
