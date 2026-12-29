-- Who can sign up to an app, and whether somebody there says yes to them first (ticket 41, refusal R57). Both are
-- off until whoever manages the app says otherwise.
ALTER TABLE sign_ups
    -- As they stand in an address, in small letters, each meant exactly. None means every one.
    ADD COLUMN domains text[] COLLATE "C" NOT NULL DEFAULT '{}'
        CHECK (array_position(domains, NULL) IS NULL AND cardinality(domains) <= 100),
    -- Whoever signs up belongs there, and the app stays shut to them until somebody gives them access.
    ADD COLUMN waits boolean NOT NULL DEFAULT false;

-- They are what the maker of the app has said of it, and not of the organization that people went into. So the row stays
-- when that one is removed or closes the app: off, and without it. Turned on again it makes another one, and the same
-- holds of who can sign up.
ALTER TABLE sign_ups
    ALTER COLUMN into_organization_id DROP NOT NULL,
    DROP CONSTRAINT sign_ups_app_id_into_organization_id_fkey,
    ADD CONSTRAINT sign_ups_app_id_into_organization_id_fkey FOREIGN KEY (app_id, into_organization_id)
        REFERENCES app_organizations (app_id, served_organization_id) ON DELETE SET NULL (into_organization_id);
CREATE FUNCTION is_off_without_an_organization() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.on_since := NULL;
    RETURN NEW;
END
$$;
CREATE TRIGGER off_without_an_organization BEFORE UPDATE ON sign_ups
    FOR EACH ROW WHEN (OLD.into_organization_id IS NOT NULL AND NEW.into_organization_id IS NULL)
    EXECUTE FUNCTION is_off_without_an_organization();

-- Somebody who came from outside by themselves, whom nobody there has let into any app yet. An agent that lets them
-- in asks a person first, where the organization has risky changes wait.
ALTER TABLE memberships ADD COLUMN is_stranger boolean NOT NULL DEFAULT false;
CREATE INDEX memberships_of_strangers ON memberships (organization_id, id) WHERE is_stranger;

-- Whoever comes back does so because somebody invited them.
CREATE FUNCTION is_no_stranger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.is_stranger := false;
    RETURN NEW;
END
$$;
CREATE TRIGGER no_stranger_who_left BEFORE UPDATE ON memberships
    FOR EACH ROW WHEN (NEW.is_stranger AND NEW.ended_at IS NOT NULL)
    EXECUTE FUNCTION is_no_stranger();

-- Whoever is known here and signs up where only some domains can shows the address anew: it may have been theirs
-- years ago. So each code that was right says for how long that counts, and not only one to sign up.
ALTER TABLE email_codes
    DROP CONSTRAINT email_codes_shown,
    ADD CONSTRAINT email_codes_shown CHECK (shown_until IS NULL OR purpose = 'sign_up' OR used_at IS NOT NULL);
