-- What an outside login is, and what is kept while an admin tries one (ticket 44, part 1, R60).
--
-- Nobody could set one up before this, so there is no row to fill in.
ALTER TABLE outside_logins
    ADD COLUMN kind text NOT NULL CHECK (kind IN ('open_id', 'google', 'github')),
    -- The address by which another server names itself, letter for letter. It never changes: another server is
    -- another login.
    ADD COLUMN issuer text CHECK (length(issuer) BETWEEN 1 AND 2048),
    -- None until the other server has given one out, which it does only once it knows our address.
    ADD COLUMN client_id text CHECK (length(client_id) BETWEEN 1 AND 2048),
    -- What the signed token has to say, or nobody comes in: at Google whose accounts, by the claim `hd`.
    ADD COLUMN only_claim text CHECK (length(only_claim) BETWEEN 1 AND 2048),
    ADD COLUMN only_is text CHECK (length(only_is) BETWEEN 1 AND 2048),
    ADD COLUMN lets_in text NOT NULL DEFAULT 'here_or_invited'
        CHECK (lets_in IN ('here_or_invited', 'everybody')),
    -- What it is called on the button.
    ADD COLUMN title title NOT NULL,
    -- When somebody went there and came back, with all of it as it is set up now.
    ADD COLUMN tried_at timestamptz,
    -- As in 0047.
    ADD COLUMN version bigint NOT NULL DEFAULT (extract(epoch FROM clock_timestamp()) * 1000000)::bigint,
    ADD CHECK ((kind = 'open_id') = (issuer IS NOT NULL)),
    ADD CHECK ((only_claim IS NULL) = (only_is IS NULL)),
    ADD CHECK (kind <> 'google' OR only_claim IS NULL OR only_claim = 'hd'),
    ADD CHECK (kind <> 'github' OR only_claim IS NULL),
    -- Everybody in the world has an account at GitHub, or at Google, or can have one tomorrow.
    ADD CHECK (lets_in <> 'everybody' OR kind = 'open_id' OR only_claim IS NOT NULL);

CREATE OR REPLACE FUNCTION outside_login_harmless() RETURNS text[] LANGUAGE sql IMMUTABLE
    RETURN ARRAY[
        -- What it is called on the button.
        'title',
        -- That it was tried says nothing else of it.
        'tried_at',
        -- It counts the harmless changes too.
        'version'];

-- That it was tried goes with every change that counts, whoever makes it. Turning it on or off is none of these:
-- it is turned on because it was tried.
CREATE FUNCTION outside_login_untried() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    same CONSTANT text[] := hallkeep.outside_login_harmless() || ARRAY['disabled_at'];
BEGIN
    IF to_jsonb(NEW) - same <> to_jsonb(OLD) - same THEN
        NEW.tried_at := NULL;
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER untried BEFORE UPDATE ON outside_logins
    FOR EACH ROW EXECUTE FUNCTION outside_login_untried();

-- The secret by which the other server knows us, sealed for its login. No reading of a login can show it.
CREATE TABLE outside_secrets (
    organization_id uuid NOT NULL,
    login_id uuid NOT NULL,
    sealed bytea NOT NULL,
    PRIMARY KEY (organization_id, login_id),
    FOREIGN KEY (organization_id, login_id) REFERENCES outside_logins (organization_id, id) ON DELETE CASCADE
);

-- Another secret was not tried.
CREATE FUNCTION outside_secret_untried() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE hallkeep.outside_logins SET tried_at = NULL
        WHERE organization_id = NEW.organization_id AND id = NEW.login_id AND tried_at IS NOT NULL;
    RETURN NULL;
END
$$;
CREATE TRIGGER untried AFTER INSERT OR UPDATE ON outside_secrets
    FOR EACH ROW EXECUTE FUNCTION outside_secret_untried();

-- Who was sent to another server and is not back yet. A row is taken out as it is looked up, so it counts once.
--
-- **There is one kind so far, a try,** by an admin who is signed in already. It names them, and whoever comes back
-- by it is signed in as nobody.
CREATE TABLE outside_begun (
    id uuid PRIMARY KEY,
    -- Of the `state` that the browser brings back.
    state_hash sha256 NOT NULL UNIQUE,
    what text NOT NULL CHECK (what = 'try'),
    organization_id uuid NOT NULL,
    login_id uuid NOT NULL,
    -- As the login was then. After a change nobody comes back by it.
    version bigint NOT NULL,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    -- With the nonce, the PKCE verifier and which browser it was.
    sealed bytea NOT NULL,
    share sha256,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (organization_id, login_id) REFERENCES outside_logins (organization_id, id) ON DELETE CASCADE
);
CREATE INDEX outside_begun_expired ON outside_begun (expires_at);
CREATE INDEX outside_begun_share ON outside_begun (share, id);
CREATE INDEX outside_begun_login ON outside_begun (organization_id, login_id);
CREATE INDEX outside_begun_person ON outside_begun (person_id);

DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['outside_secrets', 'outside_begun'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', one);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', one);
        EXECUTE format(
            'CREATE TRIGGER one_way BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION one_way()', one);
    END LOOP;
END
$$;
CREATE POLICY organization_reads ON outside_secrets FOR SELECT USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON outside_secrets FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_changes ON outside_secrets FOR UPDATE
    USING (organization_id = scope_organization()) WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_removes ON outside_secrets FOR DELETE USING (organization_id = scope_organization());

-- A try begins inside the organization whose login it is, by somebody who may change that. Whoever comes back is
-- found by what they bring, as with the other things that a browser is in the middle of. FOR UPDATE is for making
-- room.
CREATE POLICY organization_creates ON outside_begun FOR INSERT WITH CHECK (organization_id = scope_organization());
CREATE POLICY sign_in_reads ON outside_begun FOR SELECT USING (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_holds ON outside_begun FOR UPDATE
    USING (scope_purpose() = 'sign_in') WITH CHECK (false);
CREATE POLICY sign_in_removes ON outside_begun FOR DELETE USING (scope_purpose() = 'sign_in');
CREATE POLICY upkeep_reads ON outside_begun FOR SELECT
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_removes ON outside_begun FOR DELETE
    USING (scope_purpose() = 'upkeep' AND expires_at < now());

-- What an organization had is removed 30 days after it ended (0050).
CREATE POLICY removal_reads ON outside_secrets FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON outside_secrets FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_reads ON outside_begun FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON outside_begun FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
