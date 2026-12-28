-- The accounts that people have in apps, for the apps where Hallkeep looks after them (ticket 33): how each app is
-- connected, what is known of each account, and what was shown before anything was done.

-- How an app is reached, and what is done there. Without a yes to what it would do, nothing is.
CREATE TABLE provisioning (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    -- Another one for each host, and each time that the app is connected. What was found at one place is kept at
    -- no other.
    place uuid NOT NULL DEFAULT gen_random_uuid(),
    address text NOT NULL CHECK (octet_length(address) BETWEEN 1 AND 1024 AND address !~ '\s'),
    -- Sealed with the key ring for this row.
    token bytea NOT NULL,
    -- How the app does what the standard leaves open: `Ways` in `core`.
    ways jsonb NOT NULL CHECK (jsonb_typeof(ways) = 'object'),
    closing text NOT NULL CHECK (closing IN ('deactivate', 'delete')),
    -- Whether what is found to differ at night is put right, or only shown.
    puts_right boolean NOT NULL,
    -- When a person said yes to the preview. Until then the app is being set up.
    agreed_at timestamptz,
    -- Why nothing more is asked of the app until somebody changes its connection: `Stopped` in `core`.
    stopped text CHECK (stopped ~ '^[a-z_]{1,50}$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, app_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);

-- The names in this order, each once and where it stood last, and of very many the last ones. One that is left out
-- is an address that nobody knows any more, and then a person is asked before anything is done to the account.
CREATE FUNCTION last_names(names text[]) RETURNS text[] LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN (SELECT coalesce(array_agg(name ORDER BY place), '{}') FROM (
        SELECT name, max(place) AS place FROM unnest(names) WITH ORDINALITY AS each (name, place)
        GROUP BY name ORDER BY max(place) DESC LIMIT 200) AS last);

-- A member and an app. It outlasts the membership, since somebody who has left still has the account until it is
-- closed.
CREATE TABLE app_accounts (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    membership_id uuid NOT NULL,
    -- The app's own id for it, letter by letter.
    account_id text COLLATE "C" CHECK (octet_length(account_id) BETWEEN 1 AND 255),
    -- Every address that the app was told for them, written before it is told, and every address and user name that
    -- stood in the account when a person said yes to it. Nothing else.
    known_as text[] NOT NULL DEFAULT '{}' CHECK (cardinality(known_as) <= 200),
    -- An id from somewhere else that is in it, where a person said yes to that.
    other_id text,
    -- Counts what happened that the account may have to follow. Work on it is done when this is what it was at
    -- the beginning.
    wanted bigint NOT NULL DEFAULT 0,
    -- How the app last said that it is.
    seen jsonb,
    seen_at timestamptz,
    -- What a person has to say yes to first.
    waits jsonb,
    waits_since timestamptz,
    -- One was to be made, and it is not known whether it was.
    unsure_since timestamptz,
    PRIMARY KEY (organization_id, app_id, membership_id),
    -- It must never be dropped. An app can give the id of an account out again, and then this alone keeps what is
    -- done about somebody who left off the account of whoever has it now.
    CONSTRAINT app_accounts_one_person_key UNIQUE (organization_id, app_id, account_id),
    CHECK (other_id IS NULL OR account_id IS NOT NULL),
    CHECK ((seen IS NULL) = (seen_at IS NULL)),
    CHECK ((waits IS NULL) = (waits_since IS NULL)),
    FOREIGN KEY (organization_id, app_id)
        REFERENCES provisioning (organization_id, app_id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
CREATE INDEX app_accounts_of_membership ON app_accounts (organization_id, membership_id);

-- What would be done in an app, as it was shown. There are people in it whom Hallkeep does not know, so it goes
-- after a week.
CREATE TABLE provisioning_previews (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    id uuid NOT NULL,
    -- Of all that it was worked out from. A yes is to this.
    print sha256 NOT NULL,
    -- The person or the agent. None for the one that is made each night.
    asked_by uuid,
    made_at timestamptz NOT NULL DEFAULT now(),
    -- How many there are of each kind.
    counts jsonb NOT NULL CHECK (jsonb_typeof(counts) = 'object'),
    -- Accounts that the app counts and does not show, and the ids of those that its list leaves out.
    unread integer NOT NULL DEFAULT 0 CHECK (unread >= 0),
    left_out text[] NOT NULL DEFAULT '{}',
    agreed_by uuid,
    agreed_at timestamptz,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '7 days',
    PRIMARY KEY (organization_id, id),
    CHECK ((agreed_by IS NULL) = (agreed_at IS NULL)),
    FOREIGN KEY (organization_id, app_id)
        REFERENCES provisioning (organization_id, app_id) ON DELETE CASCADE
);
CREATE INDEX provisioning_previews_of_app ON provisioning_previews (organization_id, app_id, made_at);
CREATE INDEX provisioning_previews_expired ON provisioning_previews (expires_at);

-- One for each person, and for each account that is nobody's here, in its order.
CREATE TABLE provisioning_steps (
    organization_id uuid NOT NULL REFERENCES organizations,
    preview_id uuid NOT NULL,
    place integer NOT NULL CHECK (place >= 0),
    -- None for an account that is nobody's here. It is only shown.
    membership_id uuid,
    -- What is to be done for them, or that account.
    step jsonb NOT NULL,
    agreed_by uuid,
    agreed_at timestamptz,
    -- What came of it.
    outcome text CHECK (outcome ~ '^[a-z_]{1,50}$'),
    done_at timestamptz,
    PRIMARY KEY (organization_id, preview_id, place),
    UNIQUE (organization_id, preview_id, membership_id),
    CHECK ((agreed_by IS NULL) = (agreed_at IS NULL)),
    CHECK ((outcome IS NULL) = (done_at IS NULL)),
    CHECK (membership_id IS NOT NULL OR agreed_at IS NULL AND done_at IS NULL),
    FOREIGN KEY (organization_id, preview_id)
        REFERENCES provisioning_previews (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);

DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['provisioning', 'app_accounts', 'provisioning_previews',
        'provisioning_steps'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', one);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', one);
        EXECUTE format(
            'CREATE TRIGGER one_way BEFORE UPDATE ON %I FOR EACH ROW EXECUTE FUNCTION one_way()', one);
        EXECUTE format(
            'CREATE POLICY organization ON %I USING (organization_id = scope_organization())', one);
    END LOOP;
END
$$;
CREATE POLICY jobs_reads ON provisioning FOR SELECT USING (scope_purpose() = 'jobs');
CREATE POLICY upkeep_reads ON provisioning_previews FOR SELECT
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_removes ON provisioning_previews FOR DELETE
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
