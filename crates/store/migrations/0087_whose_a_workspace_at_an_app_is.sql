-- Whether somebody has said that a workspace at an app is the organization's alone (ticket 33). Many customers of an app can
-- have one address there, and then the token says whose accounts are meant. Nothing here tells whether anybody outside the
-- organization uses the same ones, and it is not looked for. So until a person has said it, whoever loses the app is asked
-- about. It is said of one address and one token.
ALTER TABLE provisioning ADD COLUMN own_workspace boolean NOT NULL DEFAULT false;

-- With another one nobody has said it, whichever version of the program saves that.
CREATE FUNCTION workspace_is_unsaid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.own_workspace := false;
    RETURN NEW;
END
$$;
CREATE TRIGGER workspace_is_unsaid BEFORE UPDATE ON provisioning
    FOR EACH ROW WHEN (NEW.own_workspace
        AND (NEW.address, NEW.token) IS DISTINCT FROM (OLD.address, OLD.token))
    EXECUTE FUNCTION workspace_is_unsaid();
