-- What the way in needs before anybody is signed in: the links that the machine itself hands out, and
-- what a browser is in the middle of. All of it goes by itself when its time is over.

-- A link that sets Hallkeep up. It is no use once there is an issuer.
CREATE TABLE setup_links (
    token_hash sha256 PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    used_at timestamptz
);

-- A link with which a person makes a new passkey, given out at the machine itself.
CREATE TABLE recovery_links (
    token_hash sha256 PRIMARY KEY,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    used_at timestamptz
);

CREATE INDEX recovery_links_person ON recovery_links (person_id);

-- What a passkey's answer is checked against. A row is taken out to be used, so it is used once.
CREATE TABLE passkey_steps (
    id uuid PRIMARY KEY,
    -- The hash of the cookie of the browser that began it, and the only one that can go on.
    browser_hash sha256 NOT NULL,
    data jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);

CREATE INDEX passkey_steps_expired ON passkey_steps (expires_at);

-- What someone was on their way to when they were asked to sign in. It is kept before it is known who
-- they are, so no organization owns it.
CREATE TABLE pending_requests (
    id uuid PRIMARY KEY,
    browser_hash sha256 NOT NULL,
    app_id uuid,
    -- What the app was called then, for the page that asks to sign in.
    app_title title,
    -- A path on this server, never another one.
    continue_at text NOT NULL CHECK (continue_at ~ '^/[A-Za-z0-9][A-Za-z0-9/_-]*$'),
    data jsonb NOT NULL DEFAULT '{}',
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    CHECK ((app_id IS NULL) = (app_title IS NULL))
);

CREATE INDEX pending_requests_expired ON pending_requests (expires_at);

DO $$
DECLARE
    name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['setup_links', 'recovery_links', 'passkey_steps', 'pending_requests']
    LOOP
        EXECUTE format('ALTER TABLE hallkeep.%I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE hallkeep.%I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE TRIGGER one_way BEFORE UPDATE ON hallkeep.%I
            FOR EACH ROW EXECUTE FUNCTION hallkeep.one_way()', name);
        EXECUTE format('CREATE POLICY upkeep_reads ON hallkeep.%I FOR SELECT
            USING (scope_purpose() = ''upkeep'' AND expires_at < now())', name);
        EXECUTE format('CREATE POLICY upkeep_removes ON hallkeep.%I FOR DELETE
            USING (scope_purpose() = ''upkeep'' AND expires_at < now())', name);
    END LOOP;
END
$$;

CREATE POLICY setup_reads ON setup_links FOR SELECT USING (scope_purpose() = 'setup');
CREATE POLICY setup_creates ON setup_links FOR INSERT WITH CHECK (scope_purpose() = 'setup');
CREATE POLICY setup_changes ON setup_links FOR UPDATE USING (scope_purpose() = 'setup');

-- Only the operator makes one. The person uses theirs up.
CREATE POLICY operator_creates ON recovery_links FOR INSERT WITH CHECK (scope_purpose() = 'operator');
CREATE POLICY find_person ON recovery_links FOR SELECT USING (scope_purpose() = 'find_person');
CREATE POLICY person_reads ON recovery_links FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_changes ON recovery_links FOR UPDATE USING (person_id = scope_person());

CREATE POLICY sign_in_reads ON passkey_steps FOR SELECT USING (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_creates ON passkey_steps FOR INSERT WITH CHECK (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_removes ON passkey_steps FOR DELETE USING (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_reads ON pending_requests FOR SELECT USING (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_creates ON pending_requests FOR INSERT WITH CHECK (scope_purpose() = 'sign_in');
