-- The tables of stages 1 and 2, and the walls between organizations.
--
-- A released migration is never edited: a change is a new file. A new table needs, in its own file:
-- row security enabled and forced, a policy for each scope that may see it, the trigger `one_way` if
-- it has one of that function's columns, and rows in the test fixture (src/testing/fixture.rs). The
-- tests in src/walls.rs fail when any of them is missing.
--
-- Rules for the tables:
--   * What an organization owns has `organization_id NOT NULL`, and a foreign key between two such
--     tables includes it. Postgres checks keys behind the walls' back, so without it a row could
--     point into another organization.
--   * What a person owns has `person_id`, in the same way.
--   * There are no sequences: their numbers would show one organization how busy the others are.
--   * A unique key includes `organization_id` too, or one organization could learn from "already
--     taken" what another one has. What is unique in the whole installation is random and made by
--     Hallkeep. The exceptions are listed with their reasons in src/walls.rs, which checks this.

-- Scopes ------------------------------------------------------------------------------------------
-- src/scope.rs sets these for one transaction. Unset, or set to nothing, they are null, and no
-- policy lets a row through.

CREATE FUNCTION scope_organization() RETURNS uuid LANGUAGE sql STABLE PARALLEL SAFE
    RETURN nullif(current_setting('hallkeep.organization', true), '')::uuid;

CREATE FUNCTION scope_person() RETURNS uuid LANGUAGE sql STABLE PARALLEL SAFE
    RETURN nullif(current_setting('hallkeep.person', true), '')::uuid;

-- What a system scope is for: one of the names in `System` in src/scope.rs.
CREATE FUNCTION scope_purpose() RETURNS text LANGUAGE sql STABLE PARALLEL SAFE
    RETURN nullif(current_setting('hallkeep.system', true), '');

-- Triggers for rules that no constraint can state --------------------------------------------------

CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '%', TG_ARGV[0] USING ERRCODE = 'restrict_violation';
END
$$;

-- What happened stays so, for everybody: a row does not move to another owner, what was used, revoked
-- or ended is not taken back, and nothing lasts longer than it was made for. The policies say whose
-- rows a scope may change, and could not say this, since they do not see a row before and after.
CREATE FUNCTION one_way() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    was jsonb := to_jsonb(OLD);
    becomes jsonb := to_jsonb(NEW);
    name text;
    -- All that ever changes of what an app or an agent holds, or signed in with.
    its_end text[] := ARRAY['session_id', 'used_at', 'last_used_at', 'revoked_at', 'ended_at',
        'expires_at'];
BEGIN
    IF TG_TABLE_NAME IN ('app_sessions', 'auth_codes', 'refresh_tokens', 'keys')
        AND was - its_end IS DISTINCT FROM becomes - its_end THEN
        RAISE EXCEPTION 'of a row in % only its end changes', TG_TABLE_NAME
            USING ERRCODE = 'restrict_violation';
    END IF;
    FOREACH name IN ARRAY ARRAY['organization_id', 'served_organization_id', 'person_id',
        'membership_id', 'group_id', 'app_id', 'replaces']
    LOOP
        IF was ->> name IS DISTINCT FROM becomes ->> name THEN
            RAISE EXCEPTION '%.% never changes', TG_TABLE_NAME, name
                USING ERRCODE = 'restrict_violation';
        END IF;
    END LOOP;
    FOREACH name IN ARRAY ARRAY['used_at', 'revoked_at', 'ended_at', 'done_at'] LOOP
        -- A membership can begin again: see its own triggers.
        CONTINUE WHEN TG_TABLE_NAME = 'memberships';
        IF was ->> name IS NOT NULL AND was ->> name IS DISTINCT FROM becomes ->> name THEN
            RAISE EXCEPTION '%.% is set once', TG_TABLE_NAME, name
                USING ERRCODE = 'restrict_violation';
        END IF;
    END LOOP;
    -- The browser session can be removed from under an app session, and exchanged only for the one
    -- that took its place.
    IF becomes ->> 'session_id' IS NOT NULL
        AND was ->> 'session_id' IS DISTINCT FROM becomes ->> 'session_id'
        AND NOT EXISTS (
            SELECT FROM hallkeep.sessions
            WHERE id = (becomes ->> 'session_id')::uuid
                AND replaces = (was ->> 'session_id')::uuid)
    THEN
        RAISE EXCEPTION '%.session_id never changes', TG_TABLE_NAME
            USING ERRCODE = 'restrict_violation';
    END IF;
    IF (becomes ->> 'expires_at')::timestamptz > (was ->> 'expires_at')::timestamptz THEN
        RAISE EXCEPTION '%.expires_at never moves later', TG_TABLE_NAME
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;

-- Nothing is added to what has ended. The arguments are the table of what it would be added to, and
-- what one of those is called. The row is locked, so that one being ended at this moment is waited
-- for, which the lock of a foreign key does not do. It runs after the insert, when the walls have
-- answered.
CREATE FUNCTION refuse_ended() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    ended timestamptz;
BEGIN
    EXECUTE format('SELECT ended_at FROM hallkeep.%I WHERE organization_id = $1 AND id = $2 FOR SHARE',
            TG_ARGV[0])
        INTO ended
        USING NEW.organization_id, (to_jsonb(NEW) ->> (TG_ARGV[1] || '_id'))::uuid;
    IF ended IS NOT NULL THEN
        RAISE EXCEPTION 'the % has ended', TG_ARGV[1]
            USING ERRCODE = 'restrict_violation', CONSTRAINT = TG_ARGV[1] || '_ended';
    END IF;
    RETURN NULL;
END
$$;

-- The installation --------------------------------------------------------------------------------

CREATE TABLE issuers (
    id uuid PRIMARY KEY,
    origin text NOT NULL CONSTRAINT issuers_origin_key UNIQUE,
    passkey_domain text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER permanent BEFORE UPDATE OR DELETE ON issuers
    FOR EACH ROW EXECUTE FUNCTION refuse('an issuer is permanent: apps and passkeys are tied to it');

CREATE TABLE signing_keys (
    -- The `kid` of what it signs.
    id uuid PRIMARY KEY,
    issuer_id uuid NOT NULL REFERENCES issuers,
    algorithm text NOT NULL CHECK (algorithm IN ('RS256', 'ES256')),
    state text NOT NULL CHECK (state IN ('next', 'active', 'retired')),
    -- When it entered its state.
    since timestamptz NOT NULL,
    public_key jsonb NOT NULL,
    -- Sealed with the key ring. A sealed value names the ring key that opens it.
    private_key bytea NOT NULL
);

CREATE UNIQUE INDEX signing_keys_one_active ON signing_keys (issuer_id, algorithm)
    WHERE state = 'active';

-- One for each ring key the database was used with, so that a wrong key ring is noticed at start.
CREATE TABLE key_ring_checks (
    id uuid PRIMARY KEY,
    sealed bytea NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- Organizations and people ------------------------------------------------------------------------

CREATE DOMAIN short_name AS text CHECK (VALUE ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$');
CREATE DOMAIN title AS text CHECK (length(VALUE) <= 200 AND VALUE ~ '\S');
CREATE DOMAIN address AS text CHECK (length(VALUE) <= 254 AND VALUE ~ '^[^\s@]+@[^\s@]+$');
CREATE DOMAIN sha256 AS bytea CHECK (octet_length(VALUE) = 32);

CREATE TABLE organizations (
    id uuid PRIMARY KEY,
    name short_name NOT NULL CONSTRAINT organizations_name_key UNIQUE,
    title title NOT NULL,
    rules jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(rules) = 'object'),
    look jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(look) = 'object'),
    audit_retention_days integer NOT NULL DEFAULT 400
        CHECK (audit_retention_days BETWEEN 30 AND 3660),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER never_removed BEFORE DELETE ON organizations
    FOR EACH ROW EXECUTE FUNCTION refuse('an organization is not removed');

CREATE TABLE people (
    id uuid PRIMARY KEY,
    name title NOT NULL,
    disabled_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER disabled_by_operator BEFORE UPDATE ON people
    FOR EACH ROW
    WHEN (OLD.disabled_at IS DISTINCT FROM NEW.disabled_at
        AND (scope_person() IS NOT NULL OR scope_organization() IS NOT NULL))
    EXECUTE FUNCTION refuse('only an operator disables or enables a person');

-- An unverified address reserves nothing. Lowercase means A to Z only, in every database: the
-- database's own rules differ (a Turkish one turns I into a letter without a dot).
CREATE TABLE person_emails (
    id uuid PRIMARY KEY,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    address address NOT NULL,
    verified_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX person_emails_verified_key ON person_emails (lower(address COLLATE "C"))
    WHERE verified_at IS NOT NULL;
CREATE INDEX person_emails_person ON person_emails (person_id);

-- A person as one organization knows them. The name and address are the ones shown there, so that
-- an organization never has to read `people` or `person_emails`. The address is only what the
-- organization wrote: an app must never be sent it as a verified one.
CREATE TABLE memberships (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    person_id uuid NOT NULL REFERENCES people,
    name title NOT NULL,
    address address NOT NULL,
    external_id text,
    created_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    CONSTRAINT memberships_person_key UNIQUE (organization_id, person_id),
    CONSTRAINT memberships_external_id_key UNIQUE (organization_id, external_id),
    -- What the foreign keys below point at.
    UNIQUE (organization_id, id),
    UNIQUE (organization_id, id, person_id)
);

CREATE INDEX memberships_of_person ON memberships (person_id);

CREATE TRIGGER never_removed BEFORE DELETE ON memberships
    FOR EACH ROW EXECUTE FUNCTION refuse('a membership is ended, not removed');
-- Someone who left comes back only where they are named themselves, as when they first joined.
CREATE TRIGGER begins_again_by_joining BEFORE UPDATE ON memberships
    FOR EACH ROW
    WHEN (OLD.ended_at IS NOT NULL AND OLD.ended_at IS DISTINCT FROM NEW.ended_at
        AND (NEW.ended_at IS NOT NULL
            OR scope_organization() IS DISTINCT FROM OLD.organization_id
            OR scope_person() IS DISTINCT FROM OLD.person_id))
    EXECUTE FUNCTION refuse('a membership that ended begins again only by the person joining');

-- An ended membership holds nothing, so that whoever comes back begins with nothing. This takes what
-- it held and ends what was signed in to with it, and `refuse_ended` keeps it so.
CREATE FUNCTION empty_ended_membership() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.membership_roles
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    DELETE FROM hallkeep.group_members
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    DELETE FROM hallkeep.access
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    -- First the sign-ins to apps: from then on no code or token can be added to one.
    UPDATE hallkeep.app_sessions SET ended_at = NEW.ended_at
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id
            AND ended_at IS NULL;
    UPDATE hallkeep.auth_codes SET used_at = NEW.ended_at
        WHERE organization_id = NEW.organization_id AND used_at IS NULL AND app_session_id IN (
            SELECT id FROM hallkeep.app_sessions
            WHERE organization_id = NEW.organization_id AND membership_id = NEW.id);
    UPDATE hallkeep.refresh_tokens SET revoked_at = NEW.ended_at
        WHERE organization_id = NEW.organization_id AND revoked_at IS NULL AND app_session_id IN (
            SELECT id FROM hallkeep.app_sessions
            WHERE organization_id = NEW.organization_id AND membership_id = NEW.id);
    RETURN NULL;
END
$$;

CREATE TRIGGER ended AFTER UPDATE ON memberships
    FOR EACH ROW WHEN (OLD.ended_at IS NULL AND NEW.ended_at IS NOT NULL)
    EXECUTE FUNCTION empty_ended_membership();

CREATE TABLE groups (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    name short_name NOT NULL,
    title title NOT NULL,
    external_id text,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT groups_name_key UNIQUE (organization_id, name),
    CONSTRAINT groups_external_id_key UNIQUE (organization_id, external_id),
    UNIQUE (organization_id, id)
);

CREATE TABLE group_members (
    organization_id uuid NOT NULL REFERENCES organizations,
    group_id uuid NOT NULL,
    membership_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, group_id, membership_id),
    FOREIGN KEY (organization_id, group_id) REFERENCES groups (organization_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);

CREATE INDEX group_members_of_membership ON group_members (membership_id);

CREATE TRIGGER not_ended AFTER INSERT ON group_members
    FOR EACH ROW EXECUTE FUNCTION refuse_ended('memberships', 'membership');

-- Apps --------------------------------------------------------------------------------------------

-- `organization_id` owns the app. Which organizations it serves is in `app_organizations`.
CREATE TABLE apps (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    issuer_id uuid NOT NULL REFERENCES issuers,
    name short_name NOT NULL,
    title title NOT NULL,
    disabled_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT apps_name_key UNIQUE (organization_id, name),
    UNIQUE (organization_id, id)
);

-- The organizations whose members can be given access to an app. The app's owner is in it like any
-- other, and only when its own members use the app. The row belongs to the owner, and the
-- organization served can read it. Closing the app to an organization takes the access and the app
-- sessions there with it.
CREATE TABLE app_organizations (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    served_organization_id uuid NOT NULL REFERENCES organizations,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (app_id, served_organization_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);

CREATE INDEX app_organizations_served ON app_organizations (served_organization_id);

-- A role with an app is a role in that app. One without is a role inside Hallkeep, and only such a
-- role can be held through `membership_roles`, `invitations` and `agents`: otherwise a role an
-- admin made for an app and called "owner" could be taken for the real one.
CREATE TABLE roles (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid,
    key short_name NOT NULL,
    title title NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    inside boolean NOT NULL GENERATED ALWAYS AS (app_id IS NULL) STORED,
    CHECK (app_id IS NOT NULL OR key IN ('owner', 'admin', 'auditor', 'member')),
    CONSTRAINT roles_key_key UNIQUE NULLS NOT DISTINCT (organization_id, app_id, key),
    UNIQUE (organization_id, id, inside),
    UNIQUE (app_id, id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);

CREATE TABLE membership_roles (
    organization_id uuid NOT NULL REFERENCES organizations,
    membership_id uuid NOT NULL,
    role_id uuid NOT NULL,
    inside boolean NOT NULL DEFAULT true CHECK (inside),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, membership_id, role_id),
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id),
    FOREIGN KEY (organization_id, role_id, inside) REFERENCES roles (organization_id, id, inside)
);

CREATE TRIGGER not_ended AFTER INSERT ON membership_roles
    FOR EACH ROW EXECUTE FUNCTION refuse_ended('memberships', 'membership');

CREATE TABLE invitations (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    address address NOT NULL,
    role_id uuid NOT NULL,
    inside boolean NOT NULL DEFAULT true CHECK (inside),
    token_hash sha256 NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    used_at timestamptz,
    revoked_at timestamptz,
    FOREIGN KEY (organization_id, role_id, inside) REFERENCES roles (organization_id, id, inside)
);

CREATE INDEX invitations_of_organization ON invitations (organization_id);

CREATE TABLE oidc_connections (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    client_id text NOT NULL UNIQUE,
    -- Null for an app that cannot keep a secret, which then has to use PKCE.
    client_secret_hash sha256,
    pkce_required boolean NOT NULL DEFAULT true,
    redirect_addresses text[] NOT NULL DEFAULT '{}',
    logout_addresses text[] NOT NULL DEFAULT '{}',
    groups_in_id_token boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, app_id),
    CHECK (client_secret_hash IS NOT NULL OR pkce_required),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);

-- `organization_id` is where the member belongs, which need not own the app, but has to be served
-- by it.
CREATE TABLE access (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    role_id uuid,
    membership_id uuid,
    group_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(membership_id, group_id) = 1),
    CONSTRAINT access_once_key
        UNIQUE NULLS NOT DISTINCT (organization_id, app_id, membership_id, group_id, role_id),
    FOREIGN KEY (app_id, organization_id)
        REFERENCES app_organizations (app_id, served_organization_id) ON DELETE CASCADE,
    FOREIGN KEY (app_id, role_id) REFERENCES roles (app_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id),
    FOREIGN KEY (organization_id, group_id) REFERENCES groups (organization_id, id)
        ON DELETE CASCADE
);

CREATE INDEX access_of_membership ON access (membership_id);
CREATE INDEX access_of_group ON access (group_id);

CREATE TRIGGER not_ended AFTER INSERT ON access
    FOR EACH ROW WHEN (NEW.membership_id IS NOT NULL)
    EXECUTE FUNCTION refuse_ended('memberships', 'membership');

-- The id an app is given for a person. It belongs to the organization that owns the app, and it is
-- random: ids made in order of time could be matched between two organizations.
CREATE TABLE subjects (
    organization_id uuid NOT NULL REFERENCES organizations,
    person_id uuid NOT NULL REFERENCES people,
    subject uuid NOT NULL DEFAULT gen_random_uuid(),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, person_id),
    UNIQUE (organization_id, subject)
);

CREATE TRIGGER permanent BEFORE UPDATE OR DELETE ON subjects
    FOR EACH ROW EXECUTE FUNCTION refuse('the id an app knows a person by never changes');

-- How people sign in ------------------------------------------------------------------------------

CREATE TABLE passkeys (
    id uuid PRIMARY KEY,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    passkey_domain text NOT NULL,
    credential_id bytea NOT NULL CONSTRAINT passkeys_credential_key UNIQUE,
    credential jsonb NOT NULL,
    name title NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz
);

CREATE INDEX passkeys_person ON passkeys (person_id);

CREATE TABLE passwords (
    person_id uuid PRIMARY KEY REFERENCES people ON DELETE CASCADE,
    hash text NOT NULL,
    changed_at timestamptz NOT NULL DEFAULT now()
);

-- A TOTP secret is sealed with the key ring. A recovery code is hashed and used once.
CREATE TABLE second_steps (
    id uuid PRIMARY KEY,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('totp', 'recovery_code')),
    sealed bytea,
    -- The newest TOTP time step that was accepted, so that no code is accepted twice.
    last_step bigint,
    code_hash sha256,
    created_at timestamptz NOT NULL DEFAULT now(),
    confirmed_at timestamptz,
    used_at timestamptz,
    CHECK (CASE kind
        WHEN 'totp' THEN sealed IS NOT NULL AND code_hash IS NULL AND used_at IS NULL
        ELSE sealed IS NULL AND code_hash IS NOT NULL AND last_step IS NULL
    END)
);

CREATE INDEX second_steps_person ON second_steps (person_id);

-- Sessions ----------------------------------------------------------------------------------------

CREATE TABLE sessions (
    id uuid PRIMARY KEY,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    cookie_hash sha256 NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    -- Proving something more makes a new session in place of the old one, and what was signed in to
    -- with the old one goes on with the new one. A session is replaced once.
    replaces uuid CONSTRAINT sessions_replaces_key UNIQUE,
    UNIQUE (person_id, id)
);

CREATE INDEX sessions_expired ON sessions (expires_at);

-- An outside login proves something for the organization it belongs to and for no other. Every other
-- method is the person's own and names no organization.
CREATE TABLE session_proofs (
    id uuid PRIMARY KEY,
    session_id uuid NOT NULL,
    person_id uuid NOT NULL,
    method text NOT NULL CHECK (method IN
        ('passkey', 'password', 'totp', 'recovery_code', 'email_code', 'outside_login')),
    organization_id uuid REFERENCES organizations,
    proven_at timestamptz NOT NULL,
    CHECK ((method = 'outside_login') = (organization_id IS NOT NULL)),
    FOREIGN KEY (person_id, session_id) REFERENCES sessions (person_id, id) ON DELETE CASCADE
);

CREATE INDEX session_proofs_session ON session_proofs (session_id);

-- `organization_id` is where the membership is that the sign-in rests on. It can outlast the session,
-- and the proofs go with that, so it keeps when and how the person signed in.
CREATE TABLE app_sessions (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    membership_id uuid NOT NULL,
    person_id uuid NOT NULL,
    session_id uuid,
    issuer_id uuid NOT NULL REFERENCES issuers,
    -- What the app knows it by.
    sid uuid NOT NULL DEFAULT gen_random_uuid() UNIQUE,
    auth_time timestamptz NOT NULL,
    methods text[] NOT NULL CHECK (cardinality(methods) > 0 AND methods <@ ARRAY[
        'passkey', 'password', 'totp', 'recovery_code', 'email_code', 'outside_login']),
    created_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    UNIQUE (organization_id, person_id, app_id, id),
    FOREIGN KEY (app_id, organization_id)
        REFERENCES app_organizations (app_id, served_organization_id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id, person_id)
        REFERENCES memberships (organization_id, id, person_id),
    FOREIGN KEY (person_id, session_id) REFERENCES sessions (person_id, id)
        ON DELETE SET NULL (session_id)
);

CREATE INDEX app_sessions_of_membership ON app_sessions (membership_id);
CREATE INDEX app_sessions_of_session ON app_sessions (session_id);

CREATE TRIGGER not_ended AFTER INSERT ON app_sessions
    FOR EACH ROW EXECUTE FUNCTION refuse_ended('memberships', 'membership');

-- A used code stays until what came from it has ended, so that a second use is recognised and can end
-- it. That is what `upkeep` may remove: see its policy.
CREATE TABLE auth_codes (
    hash sha256 PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    person_id uuid NOT NULL,
    app_id uuid NOT NULL,
    app_session_id uuid NOT NULL,
    redirect_address text NOT NULL,
    code_challenge text,
    nonce text,
    scopes text[] NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    used_at timestamptz,
    FOREIGN KEY (organization_id, person_id, app_id, app_session_id)
        REFERENCES app_sessions (organization_id, person_id, app_id, id) ON DELETE CASCADE
);

CREATE INDEX auth_codes_of_app_session ON auth_codes (app_session_id);
CREATE INDEX auth_codes_expired ON auth_codes (expires_at);

CREATE TRIGGER not_ended AFTER INSERT ON auth_codes
    FOR EACH ROW EXECUTE FUNCTION refuse_ended('app_sessions', 'app_session');

-- Each use gives a new token. The tokens of one app session are one family, so a family cannot
-- belong to two: a token that is used again ends the app session's tokens.
CREATE TABLE refresh_tokens (
    hash sha256 PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    person_id uuid NOT NULL,
    app_id uuid NOT NULL,
    app_session_id uuid NOT NULL,
    scopes text[] NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    used_at timestamptz,
    revoked_at timestamptz,
    FOREIGN KEY (organization_id, person_id, app_id, app_session_id)
        REFERENCES app_sessions (organization_id, person_id, app_id, id) ON DELETE CASCADE
);

CREATE INDEX refresh_tokens_of_app_session ON refresh_tokens (app_session_id);
CREATE INDEX refresh_tokens_expired ON refresh_tokens (expires_at);

CREATE TRIGGER not_ended AFTER INSERT ON refresh_tokens
    FOR EACH ROW EXECUTE FUNCTION refuse_ended('app_sessions', 'app_session');

-- Agents, the record of what happened, and work to do ---------------------------------------------

-- An agent or a script. It outlives its keys, so that a new key is still the same agent in the audit
-- log.
CREATE TABLE agents (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    name short_name NOT NULL,
    role_id uuid NOT NULL,
    inside boolean NOT NULL DEFAULT true CHECK (inside),
    created_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    UNIQUE (organization_id, id),
    FOREIGN KEY (organization_id, role_id, inside) REFERENCES roles (organization_id, id, inside)
);

-- A name can be used again once its agent has ended.
CREATE UNIQUE INDEX agents_name_key ON agents (organization_id, name) WHERE ended_at IS NULL;

-- A key is good while neither it nor its agent has ended.
CREATE TABLE keys (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    agent_id uuid NOT NULL,
    hash sha256 NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    ended_at timestamptz,
    last_used_at timestamptz,
    FOREIGN KEY (organization_id, agent_id) REFERENCES agents (organization_id, id)
);

CREATE INDEX keys_of_agent ON keys (agent_id);

CREATE TRIGGER not_ended AFTER INSERT ON keys
    FOR EACH ROW EXECUTE FUNCTION refuse_ended('agents', 'agent');

-- Insert only. It names things as they were called at the time and has no foreign keys to them, so
-- an entry outlives what it is about. `organization_id` is null for what concerns no organization,
-- such as a sign-in with an address nobody has.
CREATE TABLE audit_log (
    id uuid PRIMARY KEY,
    organization_id uuid REFERENCES organizations,
    at timestamptz NOT NULL DEFAULT now(),
    kind text NOT NULL,
    actor text NOT NULL CHECK (actor IN ('person', 'agent', 'operator', 'system')),
    -- A membership or an agent. Never a person, whose id would show that organizations share them.
    actor_id uuid,
    actor_name text,
    -- Whose sign-in or page this happened in. It is not shown to an organization.
    person_id uuid,
    -- What a person quotes from an error page.
    reference text,
    details jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(details) = 'object')
);

CREATE INDEX audit_log_of_organization ON audit_log (organization_id, at DESC);

CREATE TRIGGER never_changed BEFORE UPDATE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION refuse('the audit log is not changed');
CREATE TRIGGER never_emptied BEFORE TRUNCATE ON audit_log
    FOR EACH STATEMENT EXECUTE FUNCTION refuse('the audit log is not emptied');

-- When an entry may go. Null when the organization cannot be read, and then it stays.
CREATE FUNCTION audit_kept_since(organization uuid) RETURNS timestamptz LANGUAGE sql STABLE
    RETURN now() - make_interval(days => CASE
        WHEN organization IS NULL THEN 400
        ELSE (SELECT audit_retention_days FROM organizations WHERE id = organization)
    END);

CREATE FUNCTION keep_audit_log() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (OLD.at < hallkeep.audit_kept_since(OLD.organization_id)) IS TRUE THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'the audit log is kept as long as its organization says'
        USING ERRCODE = 'restrict_violation';
END
$$;

CREATE TRIGGER kept BEFORE DELETE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION keep_audit_log();

-- The one way to remove entries, and only old ones of the scope it is called in. It runs with the
-- rights of whoever ran the migrations, who may be a superuser that no policy holds, so it names the
-- scope itself and takes no argument.
CREATE FUNCTION purge_audit_log() RETURNS bigint LANGUAGE sql SECURITY DEFINER
    SET search_path = hallkeep, pg_temp
BEGIN ATOMIC
    WITH gone AS (
        DELETE FROM audit_log
        WHERE (organization_id = scope_organization()
                AND at < audit_kept_since(scope_organization()))
            OR (organization_id IS NULL AND scope_purpose() = 'upkeep'
                AND at < audit_kept_since(NULL))
        RETURNING 1
    )
    SELECT count(*) FROM gone;
END;

-- Work done after the request that caused it, such as telling an app that someone signed out, or
-- sending mail. It is about a member of an organization, or, with no organization, about a person or
-- somebody who is not one yet.
--
-- Like the audit log it only names things, with no foreign key: closing an app is when its sign-outs
-- have to be sent. So `data` holds all that the work needs, and `app_id` does not show that the app
-- is, or ever was, open to the organization.
CREATE TABLE jobs (
    id uuid PRIMARY KEY,
    organization_id uuid REFERENCES organizations,
    person_id uuid,
    kind text NOT NULL,
    app_id uuid,
    data jsonb NOT NULL DEFAULT '{}',
    key text NOT NULL,
    attempts integer NOT NULL DEFAULT 0,
    next_at timestamptz NOT NULL DEFAULT now(),
    last_error text,
    created_at timestamptz NOT NULL DEFAULT now(),
    done_at timestamptz,
    CHECK (num_nonnulls(organization_id, person_id) < 2)
);

-- The same work does not wait twice. Once it is done, it can come up again.
CREATE UNIQUE INDEX jobs_waiting_key ON jobs (organization_id, person_id, key) NULLS NOT DISTINCT
    WHERE done_at IS NULL;
CREATE INDEX jobs_waiting ON jobs (next_at) WHERE done_at IS NULL;

-- What the work needed may be a secret, such as a code to send, and is not kept once it is done.
CREATE FUNCTION forget_job_data() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.data := '{}';
    RETURN NEW;
END
$$;

CREATE TRIGGER done BEFORE UPDATE ON jobs
    FOR EACH ROW WHEN (NEW.done_at IS NOT NULL) EXECUTE FUNCTION forget_job_data();

-- The walls ---------------------------------------------------------------------------------------
-- A policy is named after the scope it is for, or after the purpose of the system scope. A table
-- where a scope has no policy is empty to it. The whole of who sees what is also a table in
-- src/walls.rs, which is compared with what the database does.

DO $$
DECLARE
    name text;
BEGIN
    FOR name IN
        SELECT relname FROM pg_class
        WHERE relnamespace = 'hallkeep'::regnamespace AND relkind = 'r'
            AND relname <> '_sqlx_migrations'
    LOOP
        EXECUTE format('ALTER TABLE hallkeep.%I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE hallkeep.%I FORCE ROW LEVEL SECURITY', name);
    END LOOP;
    -- Where nothing changes at all, a trigger of the table's own says so.
    FOR name IN
        SELECT DISTINCT table_name FROM information_schema.columns
        WHERE table_schema = 'hallkeep' AND table_name NOT IN ('audit_log', 'subjects')
            AND column_name IN ('organization_id', 'person_id', 'expires_at')
    LOOP
        EXECUTE format('CREATE TRIGGER one_way BEFORE UPDATE ON hallkeep.%I
            FOR EACH ROW EXECUTE FUNCTION hallkeep.one_way()', name);
    END LOOP;
END
$$;

-- What a person's scope reaches through their memberships that have not ended.
CREATE FUNCTION person_memberships() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT id FROM memberships WHERE person_id = scope_person() AND ended_at IS NULL;
END;

CREATE FUNCTION person_organizations() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT organization_id FROM memberships WHERE person_id = scope_person() AND ended_at IS NULL;
END;

CREATE FUNCTION person_groups() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT group_id FROM group_members WHERE membership_id IN (SELECT person_memberships());
END;

CREATE FUNCTION person_app_sessions() RETURNS SETOF uuid LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT id FROM app_sessions
    WHERE membership_id IN (SELECT person_memberships()) AND ended_at IS NULL;
END;

-- The installation: the issuer is no secret, but there is nothing to read without a scope.
CREATE POLICY anyone ON issuers FOR SELECT
    USING (num_nonnulls(scope_organization(), scope_person(), scope_purpose()) > 0);
CREATE POLICY setup ON issuers FOR INSERT WITH CHECK (scope_purpose() = 'setup');
CREATE POLICY signing ON signing_keys USING (scope_purpose() = 'signing');
CREATE POLICY signing ON key_ring_checks USING (scope_purpose() = 'signing');

CREATE POLICY organization_reads ON organizations FOR SELECT USING (id = scope_organization());
CREATE POLICY organization_changes ON organizations FOR UPDATE USING (id = scope_organization());
CREATE POLICY person ON organizations FOR SELECT USING (id IN (SELECT person_organizations()));
CREATE POLICY system_reads ON organizations FOR SELECT
    USING (scope_purpose() IN ('setup', 'operator', 'upkeep'));
CREATE POLICY system_creates ON organizations FOR INSERT
    WITH CHECK (scope_purpose() IN ('setup', 'operator'));

-- People belong to no organization, so no organization sees them, not even its own members: when a
-- person was created and how they sign in would tell that they belong to others too.
CREATE POLICY person_reads ON people FOR SELECT USING (id = scope_person());
CREATE POLICY person_creates ON people FOR INSERT WITH CHECK (id = scope_person());
CREATE POLICY person_changes ON people FOR UPDATE USING (id = scope_person());
CREATE POLICY operator_reads ON people FOR SELECT USING (scope_purpose() = 'operator');
CREATE POLICY operator_changes ON people FOR UPDATE USING (scope_purpose() = 'operator');
CREATE POLICY person ON person_emails USING (person_id = scope_person());
CREATE POLICY operator ON person_emails FOR SELECT USING (scope_purpose() = 'operator');
CREATE POLICY find_person ON person_emails FOR SELECT
    USING (scope_purpose() = 'find_person' AND verified_at IS NOT NULL);
CREATE POLICY person ON passkeys USING (person_id = scope_person());
CREATE POLICY find_person ON passkeys FOR SELECT USING (scope_purpose() = 'find_person');
CREATE POLICY person ON passwords USING (person_id = scope_person());
CREATE POLICY person ON second_steps USING (person_id = scope_person());

CREATE POLICY person_reads ON sessions FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON sessions FOR INSERT WITH CHECK (person_id = scope_person());
CREATE POLICY person_changes ON sessions FOR UPDATE USING (person_id = scope_person());
CREATE POLICY find_session ON sessions FOR SELECT USING (scope_purpose() = 'find_session');
CREATE POLICY upkeep_reads ON sessions FOR SELECT
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_removes ON sessions FOR DELETE
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
-- A proof is written once and goes with its session.
CREATE POLICY person_reads ON session_proofs FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON session_proofs FOR INSERT WITH CHECK (
    person_id = scope_person()
    AND (organization_id IS NULL OR organization_id IN (SELECT person_organizations())));

-- A membership is created only where both are named, the organization and the person. An
-- organization alone could otherwise make anybody its member and read what follows from that.
CREATE POLICY organization_reads ON memberships FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_changes ON memberships FOR UPDATE
    USING (organization_id = scope_organization());
CREATE POLICY joining ON memberships FOR INSERT
    WITH CHECK (organization_id = scope_organization() AND person_id = scope_person());
CREATE POLICY person ON memberships FOR SELECT USING (person_id = scope_person());
-- To lock one, as `refuse_ended` does, takes a policy for changing it. This one lets no change through.
CREATE POLICY person_locks ON memberships FOR UPDATE
    USING (person_id = scope_person()) WITH CHECK (false);
CREATE POLICY operator ON memberships FOR SELECT USING (scope_purpose() = 'operator');

CREATE POLICY organization ON groups USING (organization_id = scope_organization());
CREATE POLICY person ON groups FOR SELECT USING (id IN (SELECT person_groups()));
CREATE POLICY organization ON group_members USING (organization_id = scope_organization());
CREATE POLICY person ON group_members FOR SELECT
    USING (membership_id IN (SELECT person_memberships()));

CREATE POLICY organization ON membership_roles USING (organization_id = scope_organization());
CREATE POLICY person ON membership_roles FOR SELECT
    USING (membership_id IN (SELECT person_memberships()));
CREATE POLICY operator ON membership_roles FOR SELECT USING (scope_purpose() = 'operator');

CREATE POLICY organization ON invitations USING (organization_id = scope_organization());
CREATE POLICY find_invitation ON invitations FOR SELECT
    USING (scope_purpose() = 'find_invitation');

-- An organization that an app is opened to reads the app, its roles and that it is open to it, and
-- nothing of the other organizations it is open to. The connection with its secret is the owner's.
CREATE POLICY organization ON app_organizations USING (organization_id = scope_organization());
CREATE POLICY served ON app_organizations FOR SELECT
    USING (served_organization_id = scope_organization());
CREATE POLICY person ON app_organizations FOR SELECT
    USING (served_organization_id IN (SELECT person_organizations()));

CREATE POLICY organization ON apps USING (organization_id = scope_organization());
CREATE POLICY served ON apps FOR SELECT USING (id IN (
    SELECT app_id FROM app_organizations WHERE served_organization_id = scope_organization()));
CREATE POLICY person ON apps FOR SELECT USING (id IN (
    SELECT app_id FROM app_organizations
    WHERE served_organization_id IN (SELECT person_organizations())));
CREATE POLICY find_app ON apps FOR SELECT USING (scope_purpose() = 'find_app');

CREATE POLICY organization ON oidc_connections USING (organization_id = scope_organization());
CREATE POLICY find_app ON oidc_connections FOR SELECT USING (scope_purpose() = 'find_app');

CREATE POLICY organization ON access USING (organization_id = scope_organization());
CREATE POLICY person ON access FOR SELECT USING (
    membership_id IN (SELECT person_memberships()) OR group_id IN (SELECT person_groups()));

CREATE POLICY organization ON roles USING (organization_id = scope_organization());
CREATE POLICY served ON roles FOR SELECT USING (app_id IN (
    SELECT app_id FROM app_organizations WHERE served_organization_id = scope_organization()));
CREATE POLICY person ON roles FOR SELECT USING (
    id IN (SELECT role_id FROM membership_roles
        WHERE membership_id IN (SELECT person_memberships()))
    OR id IN (SELECT role_id FROM access
        WHERE membership_id IN (SELECT person_memberships())
            OR group_id IN (SELECT person_groups())));
CREATE POLICY operator ON roles FOR SELECT USING (scope_purpose() = 'operator');

-- The owner of an app may know who its subjects are. One is made when a person first signs in to an
-- app that is open to an organization of theirs.
CREATE POLICY organization ON subjects FOR SELECT USING (organization_id = scope_organization());
CREATE POLICY person_reads ON subjects FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON subjects FOR INSERT WITH CHECK (
    person_id = scope_person() AND organization_id IN (
        SELECT organization_id FROM app_organizations
        WHERE served_organization_id IN (SELECT person_organizations())));

-- A sign-in to an app is written by the person's own scope. The organization can end it, and once
-- it or the membership has ended, no code or token can be added to it.
CREATE POLICY organization_reads ON app_sessions FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_changes ON app_sessions FOR UPDATE
    USING (organization_id = scope_organization());
CREATE POLICY person_reads ON app_sessions FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON app_sessions FOR INSERT WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations())
    AND membership_id IN (SELECT person_memberships()));
CREATE POLICY person_changes ON app_sessions FOR UPDATE USING (person_id = scope_person());
CREATE POLICY find_token ON app_sessions FOR SELECT USING (scope_purpose() = 'find_token');

CREATE POLICY organization_reads ON auth_codes FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_changes ON auth_codes FOR UPDATE
    USING (organization_id = scope_organization());
CREATE POLICY person_reads ON auth_codes FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON auth_codes FOR INSERT WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations())
    AND app_session_id IN (SELECT person_app_sessions()));
CREATE POLICY person_changes ON auth_codes FOR UPDATE USING (person_id = scope_person());
CREATE POLICY find_token ON auth_codes FOR SELECT USING (scope_purpose() = 'find_token');
-- A code goes when nothing that came from it can still be in use: no refresh token that works, and an
-- hour after its own end no access token either, since those live for five minutes (ADR 0007).
CREATE POLICY upkeep_reads ON auth_codes FOR SELECT USING (
    scope_purpose() = 'upkeep' AND expires_at < now() - interval '1 hour'
    AND NOT EXISTS (
        SELECT FROM refresh_tokens t
        WHERE t.app_session_id = auth_codes.app_session_id
            AND t.revoked_at IS NULL AND t.expires_at > now()));
CREATE POLICY upkeep_removes ON auth_codes FOR DELETE USING (
    scope_purpose() = 'upkeep' AND expires_at < now() - interval '1 hour'
    AND NOT EXISTS (
        SELECT FROM refresh_tokens t
        WHERE t.app_session_id = auth_codes.app_session_id
            AND t.revoked_at IS NULL AND t.expires_at > now()));

CREATE POLICY organization_reads ON refresh_tokens FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_changes ON refresh_tokens FOR UPDATE
    USING (organization_id = scope_organization());
CREATE POLICY person_reads ON refresh_tokens FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON refresh_tokens FOR INSERT WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations())
    AND app_session_id IN (SELECT person_app_sessions()));
CREATE POLICY person_changes ON refresh_tokens FOR UPDATE USING (person_id = scope_person());
CREATE POLICY find_token ON refresh_tokens FOR SELECT USING (scope_purpose() = 'find_token');
-- All of them, because the policies for codes ask whether one still works.
CREATE POLICY upkeep_reads ON refresh_tokens FOR SELECT USING (scope_purpose() = 'upkeep');
CREATE POLICY upkeep_removes ON refresh_tokens FOR DELETE
    USING (scope_purpose() = 'upkeep' AND expires_at < now());

CREATE POLICY organization ON agents USING (organization_id = scope_organization());
CREATE POLICY organization ON keys USING (organization_id = scope_organization());
CREATE POLICY find_key ON keys FOR SELECT USING (scope_purpose() = 'find_key');

-- Every scope can write what happened in it. A person writes to the organizations they belong to or
-- did, because a refusal after a membership ended belongs in its log. The two policies for removal
-- are for `purge_audit_log`: the program itself has no right to remove (src/rights.sql).
CREATE POLICY organization_reads ON audit_log FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_writes ON audit_log FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY person_writes ON audit_log FOR INSERT WITH CHECK (
    person_id = scope_person() AND (organization_id IS NULL OR organization_id IN (
        SELECT m.organization_id FROM memberships m WHERE m.person_id = scope_person())));
CREATE POLICY system_writes ON audit_log FOR INSERT
    WITH CHECK (scope_purpose() IS NOT NULL AND organization_id IS NULL);
CREATE POLICY system_reads ON audit_log FOR SELECT
    USING (scope_purpose() IN ('operator', 'upkeep') AND organization_id IS NULL);
CREATE POLICY organization_purges ON audit_log FOR DELETE
    USING (organization_id = scope_organization());
CREATE POLICY upkeep_purges ON audit_log FOR DELETE
    USING (scope_purpose() = 'upkeep' AND organization_id IS NULL);

CREATE POLICY organization ON jobs USING (organization_id = scope_organization());
CREATE POLICY jobs_reads ON jobs FOR SELECT USING (scope_purpose() = 'jobs');
CREATE POLICY jobs_changes ON jobs FOR UPDATE USING (scope_purpose() = 'jobs');
CREATE POLICY upkeep_reads ON jobs FOR SELECT
    USING (scope_purpose() = 'upkeep' AND done_at IS NOT NULL);
CREATE POLICY upkeep_removes ON jobs FOR DELETE
    USING (scope_purpose() = 'upkeep' AND done_at IS NOT NULL);
-- Work that belongs to no organization, such as mail for a recovery. A person's own scope can ask for
-- it, in the transaction that makes the code to send, and only `jobs` reads it.
CREATE POLICY person_creates ON jobs FOR INSERT
    WITH CHECK (organization_id IS NULL AND person_id = scope_person());
CREATE POLICY jobs_creates ON jobs FOR INSERT
    WITH CHECK (scope_purpose() = 'jobs' AND organization_id IS NULL);
