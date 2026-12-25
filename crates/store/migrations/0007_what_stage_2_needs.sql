-- The tables and columns that tickets 10b to 18 need, made at once so that they can be built side
-- by side. Each part names the ticket that uses it. What a ticket finds missing goes into a file of
-- its own with the ticket's number (0011 for ticket 11, and 0010 for 10b), so that no two take the
-- same.

-- Every ticket -----------------------------------------------------------------------------------
-- What a `PATCH` changes counts its changes, so that a change meant for an earlier state is
-- refused. An app's number counts for everything it is connected by, its front check too.

ALTER TABLE organizations ADD COLUMN version bigint NOT NULL DEFAULT 1;
ALTER TABLE memberships ADD COLUMN version bigint NOT NULL DEFAULT 1;
ALTER TABLE groups ADD COLUMN version bigint NOT NULL DEFAULT 1;
ALTER TABLE roles ADD COLUMN version bigint NOT NULL DEFAULT 1;
ALTER TABLE agents ADD COLUMN version bigint NOT NULL DEFAULT 1;

-- 10b, limits on tries ----------------------------------------------------------------------------

-- How often something was tried, by what was tried or by where it came from. It is the same whether
-- the person exists or not, so nothing here points at one. An address and a network are only here
-- as hashes. It says until when it is kept with a name of its own: every try moves that later,
-- which `one_way` lets no `expires_at` do.
CREATE TABLE tries (
    kind text NOT NULL CHECK (kind ~ '^[a-z_]{1,40}$'),
    what sha256 NOT NULL,
    failed integer NOT NULL DEFAULT 0 CHECK (failed >= 0),
    -- Refused without being looked at, since the last entry in the log that counted them.
    refused integer NOT NULL DEFAULT 0 CHECK (refused >= 0),
    last_at timestamptz NOT NULL DEFAULT now(),
    -- The next is not looked at before this.
    held_until timestamptz,
    kept_until timestamptz NOT NULL,
    PRIMARY KEY (kind, what)
);

CREATE INDEX tries_old ON tries (kept_until);

-- From which network each was begun, as a hash, so that one network has no more than its share.
ALTER TABLE pending_requests ADD COLUMN network sha256;
ALTER TABLE passkey_steps ADD COLUMN network sha256;
CREATE INDEX pending_requests_network ON pending_requests (network);
CREATE INDEX passkey_steps_network ON passkey_steps (network);

-- 11, OpenID Connect complete, and the runner of jobs ---------------------------------------------

ALTER TABLE oidc_connections
    -- Whether it gets a refresh token when it asks for `offline_access`.
    ADD COLUMN offline_access boolean NOT NULL DEFAULT false,
    -- Whether that token goes on working when the person signs out of Hallkeep.
    ADD COLUMN outlasts_sign_out boolean NOT NULL DEFAULT false,
    -- Where it is told that someone signed out. Null for an app that cannot be told.
    ADD COLUMN tell_sign_out_address text CHECK (length(tell_sign_out_address) <= 2000);

-- A secret that the work needs, such as a link to send, sealed with the key ring. `data` is never
-- one. Whoever takes a job moves its `next_at` to when another may take it, so a copy of the
-- program that stops in the middle holds nothing up. A job that was given up is done, with its
-- `last_error`.
ALTER TABLE jobs ADD COLUMN sealed bytea;

CREATE OR REPLACE FUNCTION forget_job_data() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.data := '{}';
    NEW.sealed := NULL;
    RETURN NEW;
END
$$;

-- 12, passwords, codes and recovery ---------------------------------------------------------------

-- Six digits that were sent to an address. Their hash would show them to whoever reads the table,
-- for there are only a million, so they are sealed with the key ring. An address that nobody has
-- gets a row too, without a person.
CREATE TABLE email_codes (
    id uuid PRIMARY KEY,
    -- The hash of the cookie of the browser that asked, and the only one that can use it.
    browser_hash sha256 NOT NULL,
    person_id uuid REFERENCES people ON DELETE CASCADE,
    address address NOT NULL,
    purpose text NOT NULL CHECK (purpose IN ('sign_in', 'verify')),
    sealed bytea NOT NULL,
    tries smallint NOT NULL DEFAULT 0 CHECK (tries BETWEEN 0 AND 5),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    used_at timestamptz
);

CREATE INDEX email_codes_person ON email_codes (person_id);
CREATE INDEX email_codes_expired ON email_codes (expires_at);

-- What someone has proven while they are asked for the second step. It belongs to one browser and
-- one person, and is taken out when the session begins.
CREATE TABLE first_steps (
    id uuid PRIMARY KEY,
    browser_hash sha256 NOT NULL,
    person_id uuid NOT NULL REFERENCES people ON DELETE CASCADE,
    method text NOT NULL CHECK (method IN ('password', 'email_code')),
    proven_at timestamptz NOT NULL,
    -- Where they were going: the pending request, and the organization they chose to go through.
    request_id uuid,
    through uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);

CREATE INDEX first_steps_person ON first_steps (person_id);
CREATE INDEX first_steps_expired ON first_steps (expires_at);

-- A second step that was begun and never shown to work goes after a day.
CREATE POLICY upkeep_reads ON second_steps FOR SELECT USING (
    scope_purpose() = 'upkeep' AND kind = 'totp' AND confirmed_at IS NULL
    AND created_at < now() - interval '1 day');
CREATE POLICY upkeep_removes ON second_steps FOR DELETE USING (
    scope_purpose() = 'upkeep' AND kind = 'totp' AND confirmed_at IS NULL
    AND created_at < now() - interval '1 day');

-- Whoever sends a link by mail makes it at that moment, so nobody else has ever seen it. One
-- without an address was printed at the machine itself, which only the operator can do.
ALTER TABLE recovery_links ADD COLUMN sent_to address;
CREATE POLICY jobs_creates ON recovery_links FOR INSERT
    WITH CHECK (scope_purpose() = 'jobs' AND sent_to IS NOT NULL);

-- 13, people, invitations and mail ----------------------------------------------------------------

ALTER TABLE invitations
    -- What to call them until they say it themselves.
    ADD COLUMN name title,
    -- Whether the link went to the address and to nobody else, which verifies it.
    ADD COLUMN by_mail boolean NOT NULL DEFAULT false,
    -- Who invited: a membership or an agent.
    ADD COLUMN made_by_membership uuid,
    ADD COLUMN made_by_agent uuid,
    ADD CHECK (num_nonnulls(made_by_membership, made_by_agent) <= 1),
    ADD FOREIGN KEY (organization_id, made_by_membership)
        REFERENCES memberships (organization_id, id),
    ADD FOREIGN KEY (organization_id, made_by_agent) REFERENCES agents (organization_id, id),
    ADD UNIQUE (organization_id, id);

CREATE TABLE invitation_groups (
    organization_id uuid NOT NULL REFERENCES organizations,
    invitation_id uuid NOT NULL,
    group_id uuid NOT NULL,
    PRIMARY KEY (organization_id, invitation_id, group_id),
    FOREIGN KEY (organization_id, invitation_id) REFERENCES invitations (organization_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (organization_id, group_id) REFERENCES groups (organization_id, id)
        ON DELETE CASCADE
);

-- How an organization sends its own mail, such as invitations. What is sent to a person about how
-- they sign in goes through the server that whoever runs the machine has named, and never through
-- this one: an admin who could choose it would read the links and codes of everybody.
CREATE TABLE mail_settings (
    organization_id uuid PRIMARY KEY REFERENCES organizations,
    host text NOT NULL CHECK (length(host) BETWEEN 1 AND 253),
    port integer NOT NULL CHECK (port BETWEEN 1 AND 65535),
    security text NOT NULL DEFAULT 'starttls' CHECK (security IN ('tls', 'starttls', 'none')),
    login text CHECK (length(login) <= 320),
    -- Sealed with the key ring.
    password bytea,
    sender address NOT NULL,
    sender_name title,
    version bigint NOT NULL DEFAULT 1,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((login IS NULL) = (password IS NULL))
);

-- Whoever runs the machine can vouch for an address.
CREATE POLICY operator_changes ON person_emails FOR UPDATE USING (scope_purpose() = 'operator');

-- 14, groups, roles, access and the audit log -----------------------------------------------------

-- Rules that nobody can meet are refused whoever saves them (`Rules::fault` in `core` says which).
-- They would shut the organization, its owners included. One that has such rules already keeps them,
-- shut as it is, and holds up nobody else: NOT VALID asks only about what is written from here on.
ALTER TABLE organizations ADD CONSTRAINT rules_can_be_met CHECK (
    (rules -> 'methods') IS DISTINCT FROM '[]'::jsonb
    AND (rules -> 'idle_minutes') IS DISTINCT FROM '0'::jsonb
    AND (rules -> 'longest_hours') IS DISTINCT FROM '0'::jsonb
) NOT VALID;

-- Where the page with a person's apps leads.
ALTER TABLE apps ADD COLUMN launch_address text
    CHECK (length(launch_address) <= 2000 AND launch_address ~ '^https?://');

-- A helper starts recoveries for others, and reads.
ALTER TABLE roles DROP CONSTRAINT roles_check;
ALTER TABLE roles ADD CONSTRAINT roles_check
    CHECK (app_id IS NOT NULL OR key IN ('owner', 'admin', 'helper', 'auditor', 'member'));

-- For the organizations that are there already. Whoever owns the tables reads nothing behind their
-- walls either.
ALTER TABLE organizations NO FORCE ROW LEVEL SECURITY;
ALTER TABLE roles NO FORCE ROW LEVEL SECURITY;
INSERT INTO roles (id, organization_id, key, title)
SELECT gen_random_uuid(), id, 'helper', 'Helper' FROM organizations;
ALTER TABLE roles FORCE ROW LEVEL SECURITY;
ALTER TABLE organizations FORCE ROW LEVEL SECURITY;

-- An app that its owner wants to open to another organization, until that one has answered. The
-- titles are what the other organization reads: it sees nothing else of the owner.
CREATE TABLE app_offers (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    served_organization_id uuid NOT NULL REFERENCES organizations,
    app_title title NOT NULL,
    organization_title title NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, app_id, served_organization_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);

CREATE INDEX app_offers_served ON app_offers (served_organization_id);

-- 15, the front check -----------------------------------------------------------------------------

-- An app is found by the host it is asked for at, so a host has one app in the whole installation.
CREATE TABLE front_checks (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    -- In small letters, and with its port when that is not the usual one.
    host text NOT NULL CONSTRAINT front_checks_host_key UNIQUE
        CHECK (length(host) <= 259 AND host ~ '^[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:[0-9]{1,5})?$'),
    -- The proxy that may ask is known by a key, by where it asks from, or by both. Nobody is
    -- believed without one of them.
    proxy_key_hash sha256,
    proxy_networks text[] NOT NULL DEFAULT '{}',
    -- Whether a request that arrives with one of our own headers is refused, since the proxy ought
    -- to have removed it.
    refuse_sent_headers boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, app_id),
    CHECK (proxy_key_hash IS NOT NULL OR cardinality(proxy_networks) > 0),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);

-- The cookie on an app's own host. It is worth something only while its sign-in to the app is open.
CREATE TABLE front_sessions (
    cookie_hash sha256 PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    person_id uuid NOT NULL,
    app_id uuid NOT NULL,
    app_session_id uuid NOT NULL,
    -- The only host it is good for.
    host text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (organization_id, person_id, app_id, app_session_id)
        REFERENCES app_sessions (organization_id, person_id, app_id, id) ON DELETE CASCADE
);

CREATE INDEX front_sessions_of_app_session ON front_sessions (app_session_id);
CREATE INDEX front_sessions_expired ON front_sessions (expires_at);

CREATE TRIGGER not_ended AFTER INSERT ON front_sessions
    FOR EACH ROW EXECUTE FUNCTION refuse_ended('app_sessions', 'app_session');

-- 16, configuration files -------------------------------------------------------------------------

-- What a file would change, worked out and not done. It holds no secret: it says that one changes.
CREATE TABLE plans (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    -- The membership or agent that made it.
    actor_id uuid NOT NULL,
    file text NOT NULL CHECK (length(file) BETWEEN 1 AND 200),
    -- Each thing that was looked at, with its version then.
    seen jsonb NOT NULL,
    changes jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    used_at timestamptz
);

CREATE INDEX plans_of_organization ON plans (organization_id, id);
CREATE INDEX plans_expired ON plans (expires_at);

-- Which file sets an object. Two files cannot both set one.
CREATE TABLE managed (
    organization_id uuid NOT NULL REFERENCES organizations,
    kind text NOT NULL CHECK (kind ~ '^[a-z_]{1,40}$'),
    -- The object's id. For what an organization has one of, such as its rules, the organization's.
    object_id uuid NOT NULL,
    file text NOT NULL CHECK (length(file) BETWEEN 1 AND 200),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, kind, object_id)
);

-- 17, agents and approval -------------------------------------------------------------------------

-- A change that an agent asked for and that waits for a person's word.
CREATE TABLE approvals (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    agent_id uuid NOT NULL,
    -- With which of its keys it asked. It is judged again when the change is made.
    key_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind ~ '^[a-z_]{1,40}$'),
    change jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    answered_at timestamptz,
    -- The membership of who answered. Never an agent, which has none.
    answered_by uuid,
    approved boolean,
    -- When the change was made.
    done_at timestamptz,
    CHECK (num_nonnulls(answered_at, answered_by, approved) IN (0, 3)),
    CHECK (done_at IS NULL OR approved IS TRUE),
    FOREIGN KEY (organization_id, agent_id) REFERENCES agents (organization_id, id),
    FOREIGN KEY (organization_id, answered_by) REFERENCES memberships (organization_id, id)
);

CREATE INDEX approvals_of_organization ON approvals (organization_id, id);
CREATE INDEX approvals_expired ON approvals (expires_at);

-- A key that may do less than the role of its agent. When it is only for named apps it stays so
-- after the last of them was removed, and is then good for none.
ALTER TABLE keys
    ADD COLUMN read_only boolean NOT NULL DEFAULT false,
    ADD COLUMN only_named_apps boolean NOT NULL DEFAULT false,
    ADD UNIQUE (organization_id, id);
ALTER TABLE approvals ADD FOREIGN KEY (organization_id, key_id) REFERENCES keys (organization_id, id);

CREATE TABLE key_apps (
    organization_id uuid NOT NULL REFERENCES organizations,
    key_id uuid NOT NULL,
    app_id uuid NOT NULL,
    PRIMARY KEY (organization_id, key_id, app_id),
    FOREIGN KEY (organization_id, key_id) REFERENCES keys (organization_id, id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);

-- 16 and 17: on what word a change was made. The key leads to who made it.
ALTER TABLE audit_log
    ADD COLUMN key_id uuid,
    ADD COLUMN plan_id uuid,
    ADD COLUMN approval_id uuid;

-- 18, explain a sign-in ---------------------------------------------------------------------------

-- What happened on the way to an app, step by step, faults that the app was told included. It
-- belongs to the organization that the person came through, or as long as nobody is known, to the
-- app's owner. It never holds a secret, a code or a token.
CREATE TABLE sign_in_steps (
    id uuid PRIMARY KEY,
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    -- The same for all steps of one sign-in.
    sign_in_id uuid NOT NULL,
    -- Who signed in, as the organization knows them. An organization is not shown a person.
    membership_id uuid,
    app_session_id uuid,
    kind text NOT NULL CHECK (kind ~ '^[a-z_]{1,40}$'),
    data jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(data) = 'object'),
    -- What a person quotes from an error page.
    reference text,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    -- Someone can belong to several organizations, and each has a membership of its own for them.
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);

CREATE INDEX sign_in_steps_of_sign_in ON sign_in_steps (organization_id, sign_in_id, id);
CREATE INDEX sign_in_steps_of_member ON sign_in_steps (organization_id, membership_id, app_id, id DESC);
CREATE INDEX sign_in_steps_of_reference ON sign_in_steps (organization_id, reference)
    WHERE reference IS NOT NULL;
CREATE INDEX sign_in_steps_expired ON sign_in_steps (expires_at);

-- The walls ---------------------------------------------------------------------------------------

DO $$
DECLARE
    name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['tries', 'email_codes', 'first_steps', 'invitation_groups',
        'mail_settings', 'app_offers', 'front_checks', 'front_sessions', 'plans', 'managed',
        'approvals', 'key_apps', 'sign_in_steps']
    LOOP
        EXECUTE format('ALTER TABLE hallkeep.%I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE hallkeep.%I FORCE ROW LEVEL SECURITY', name);
        CONTINUE WHEN name = 'tries';
        EXECUTE format('CREATE TRIGGER one_way BEFORE UPDATE ON hallkeep.%I
            FOR EACH ROW EXECUTE FUNCTION hallkeep.one_way()', name);
    END LOOP;
    -- What goes by itself when its time is over.
    FOREACH name IN ARRAY ARRAY['email_codes', 'first_steps', 'front_sessions', 'plans', 'approvals',
        'sign_in_steps']
    LOOP
        EXECUTE format('CREATE POLICY upkeep_reads ON hallkeep.%I FOR SELECT
            USING (scope_purpose() = ''upkeep'' AND expires_at < now())', name);
        EXECUTE format('CREATE POLICY upkeep_removes ON hallkeep.%I FOR DELETE
            USING (scope_purpose() = ''upkeep'' AND expires_at < now())', name);
    END LOOP;
    -- What an organization does with its own as it likes.
    FOREACH name IN ARRAY ARRAY['invitation_groups', 'mail_settings', 'app_offers', 'front_checks',
        'managed', 'key_apps']
    LOOP
        EXECUTE format('CREATE POLICY organization ON hallkeep.%I
            USING (organization_id = scope_organization())', name);
    END LOOP;
    -- And what it does not remove before its time.
    FOREACH name IN ARRAY ARRAY['plans', 'approvals'] LOOP
        EXECUTE format('CREATE POLICY organization_reads ON hallkeep.%I FOR SELECT
            USING (organization_id = scope_organization())', name);
        EXECUTE format('CREATE POLICY organization_creates ON hallkeep.%I FOR INSERT
            WITH CHECK (organization_id = scope_organization())', name);
        EXECUTE format('CREATE POLICY organization_changes ON hallkeep.%I FOR UPDATE
            USING (organization_id = scope_organization())', name);
    END LOOP;
END
$$;

CREATE POLICY tries ON tries USING (scope_purpose() = 'tries');
CREATE POLICY upkeep_reads ON tries FOR SELECT
    USING (scope_purpose() = 'upkeep' AND kept_until < now());
CREATE POLICY upkeep_removes ON tries FOR DELETE
    USING (scope_purpose() = 'upkeep' AND kept_until < now());

CREATE POLICY sign_in_reads ON email_codes FOR SELECT USING (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_creates ON email_codes FOR INSERT WITH CHECK (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_changes ON email_codes FOR UPDATE USING (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_reads ON first_steps FOR SELECT USING (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_creates ON first_steps FOR INSERT WITH CHECK (scope_purpose() = 'sign_in');
CREATE POLICY sign_in_removes ON first_steps FOR DELETE USING (scope_purpose() = 'sign_in');

-- The runner sends with them.
CREATE POLICY jobs_reads ON mail_settings FOR SELECT USING (scope_purpose() = 'jobs');

-- The organization that an app is offered to reads the offer, and takes it out when it answers. Yes
-- is a row in `app_organizations`, which it can write for as long as the offer is there.
CREATE POLICY served ON app_offers FOR SELECT USING (served_organization_id = scope_organization());
CREATE POLICY served_removes ON app_offers FOR DELETE
    USING (served_organization_id = scope_organization());
CREATE POLICY served_accepts ON app_organizations FOR INSERT WITH CHECK (
    served_organization_id = scope_organization()
    AND EXISTS (
        SELECT FROM app_offers o
        WHERE o.organization_id = app_organizations.organization_id
            AND o.app_id = app_organizations.app_id
            AND o.served_organization_id = app_organizations.served_organization_id));

CREATE POLICY find_app ON front_checks FOR SELECT USING (scope_purpose() = 'find_app');

-- As for what else a sign-in to an app gives. It is written once, and ends with that sign-in.
CREATE POLICY organization_reads ON front_sessions FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY person_reads ON front_sessions FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON front_sessions FOR INSERT WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations())
    AND app_session_id IN (SELECT person_app_sessions()));
CREATE POLICY find_token ON front_sessions FOR SELECT USING (scope_purpose() = 'find_token');

-- Steps are added and not changed. A person's own sign-in writes them where they belong: under a
-- membership of theirs, which is of the same organization as the step.
CREATE POLICY organization_reads ON sign_in_steps FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON sign_in_steps FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY person_creates ON sign_in_steps FOR INSERT
    WITH CHECK (membership_id IN (SELECT person_memberships()));
