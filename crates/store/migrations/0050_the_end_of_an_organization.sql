-- An organization ends when its owner or whoever runs Hallkeep says so (ticket 40, refusal R53). From that moment it
-- is shut at every door, and nothing of it is gone: it can be brought back for 30 days. After that all it had is
-- removed, and in the end the organization itself.

-- A table of its own and no column of `organizations`: the walls of a person, of a key and of a link have to ask it,
-- and none of those sees an organization. It stays small, since what has ended is removed. A row that was taken back
-- says that the organization goes on.
CREATE TABLE organization_ends (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id uuid NOT NULL REFERENCES organizations ON DELETE CASCADE,
    ended_at timestamptz NOT NULL,
    taken_back_at timestamptz
);
CREATE INDEX organization_ends_of_one ON organization_ends (organization_id);
CREATE UNIQUE INDEX organization_ends_once ON organization_ends (organization_id)
    WHERE taken_back_at IS NULL;
ALTER TABLE organization_ends ENABLE ROW LEVEL SECURITY;
ALTER TABLE organization_ends FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON organization_ends FOR EACH ROW EXECUTE FUNCTION one_way();

-- Every scope may know which ids have ended, or the walls below could not ask. It is an id and a time, and no more.
CREATE POLICY anyone ON organization_ends FOR SELECT USING (taken_back_at IS NULL
    AND num_nonnulls(scope_organization(), scope_person(), scope_purpose()) > 0);
CREATE POLICY organization_ends ON organization_ends FOR INSERT
    WITH CHECK (organization_id = scope_organization() AND taken_back_at IS NULL);
-- Only while nothing is removed yet: see `removal` below.
CREATE POLICY operator_reads ON organization_ends FOR SELECT USING (scope_purpose() = 'operator');
CREATE POLICY operator_takes_back ON organization_ends FOR UPDATE
    USING (scope_purpose() = 'operator' AND taken_back_at IS NULL
        AND ended_at > now() - interval '30 days')
    WITH CHECK (scope_purpose() = 'operator' AND taken_back_at IS NOT NULL);

-- The door ----------------------------------------------------------------------------------------
-- Whoever goes into the scope of an organization is asked this first (src/scope.rs), whatever they came by.
CREATE FUNCTION refuse_ended_organization(organization uuid) RETURNS void LANGUAGE plpgsql STABLE AS $$
BEGIN
    IF EXISTS (SELECT FROM hallkeep.organization_ends
        WHERE organization_id = organization AND taken_back_at IS NULL)
    THEN
        RAISE EXCEPTION 'the organization has ended'
            USING ERRCODE = 'restrict_violation', CONSTRAINT = 'organization_ended';
    END IF;
END
$$;

-- What is looked at from outside of it: by its people, by a key, by a link, and by whoever runs Hallkeep. A person
-- does not find that they belong to it, and with that nothing else of it: all other walls of a person begin there.
-- Asked of each by itself. As one list of all that have ended, it made Postgres choose ways that read everything when
-- it had not counted yet.
ALTER POLICY person ON memberships USING (person_id = scope_person()
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = memberships.organization_id AND e.taken_back_at IS NULL));
ALTER POLICY operator ON memberships USING (scope_purpose() = 'operator'
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = memberships.organization_id AND e.taken_back_at IS NULL));
ALTER POLICY system_reads ON organizations USING (scope_purpose() IN ('setup', 'operator', 'upkeep')
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = organizations.id AND e.taken_back_at IS NULL));
ALTER POLICY find_key ON keys USING (scope_purpose() = 'find_key'
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = keys.organization_id AND e.taken_back_at IS NULL));
ALTER POLICY find_key ON agent_sign_ins USING (scope_purpose() = 'find_key'
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = agent_sign_ins.organization_id AND e.taken_back_at IS NULL));
ALTER POLICY find_invitation ON invitations USING (scope_purpose() = 'find_invitation'
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = invitations.organization_id AND e.taken_back_at IS NULL));
ALTER POLICY find_invitation ON approvals USING (scope_purpose() = 'find_invitation'
    AND link_hash IS NOT NULL AND answered_at IS NULL
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = approvals.organization_id AND e.taken_back_at IS NULL));

-- Without this there is no ground for a sign-in to an app (0009), whoever asks: neither at the one that has ended nor
-- to an app of it.
CREATE OR REPLACE FUNCTION ground(app uuid, organization uuid) RETURNS uuid LANGUAGE sql STABLE AS $$
    SELECT md5(a.open_id::text || o.open_id::text)::uuid
    FROM hallkeep.apps a JOIN hallkeep.app_organizations o ON o.app_id = a.id
    WHERE a.id = app AND o.served_organization_id = organization AND a.disabled_at IS NULL
        AND NOT EXISTS (SELECT FROM hallkeep.organization_ends e
            WHERE e.organization_id IN (organization, a.organization_id) AND e.taken_back_at IS NULL)
$$;

-- What ends with it -------------------------------------------------------------------------------
-- Its own apps are turned off by the program in the same step, as an app always is, which ends the sign-ins to them
-- at every organization. This ends the sign-ins of its people to the apps of others: they rested on an app being open
-- here, and that is another ground from now on (0009), also when the organization is brought back.
CREATE POLICY ending_changes ON app_organizations FOR UPDATE
    USING (scope_purpose() = 'ending' AND served_organization_id = scope_organization())
    WITH CHECK (scope_purpose() = 'ending' AND served_organization_id = scope_organization());

CREATE FUNCTION end_with_organization() RETURNS trigger LANGUAGE plpgsql
    SET enable_seqscan = off SET jit = off AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    open record;
BEGIN
    -- Work for people who are out now. What tells apps that somebody was signed out is done still. A letter that did
    -- not go out says so, also when the organization is brought back (`ENDED_BEFORE` in src/invitations.rs).
    UPDATE hallkeep.jobs SET done_at = now(), last_error = CASE WHEN kind IN ('send_mail', 'send_own_mail')
            THEN 'The organization ended before this letter went out. Send the invitation again.'
            ELSE last_error END
        WHERE organization_id = NEW.organization_id
        AND done_at IS NULL AND kind NOT IN ('tell_signed_out', 'end_sign_ins_to_app');
    -- What waits for an answer, from it or for it, is taken back.
    DELETE FROM hallkeep.app_offers WHERE organization_id = NEW.organization_id
        OR served_organization_id = NEW.organization_id;
    PERFORM set_config('hallkeep.system', 'ending', true);
    FOR open IN
        SELECT o.app_id FROM hallkeep.app_organizations o JOIN hallkeep.apps a ON a.id = o.app_id
        WHERE o.served_organization_id = NEW.organization_id AND a.disabled_at IS NULL
        ORDER BY o.app_id
    LOOP
        PERFORM hallkeep.queue_ends_to(open.app_id, NEW.organization_id);
    END LOOP;
    UPDATE hallkeep.app_organizations SET open_id = gen_random_uuid()
        WHERE served_organization_id = NEW.organization_id;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;
CREATE TRIGGER ends AFTER INSERT ON organization_ends
    FOR EACH ROW WHEN (NEW.taken_back_at IS NULL) EXECUTE FUNCTION end_with_organization();

-- The removal -------------------------------------------------------------------------------------
-- An hour later than it can be brought back, so that no change that began before is still under way.
CREATE FUNCTION is_to_be_removed(organization uuid) RETURNS boolean LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT EXISTS (SELECT FROM organization_ends WHERE organization_id = organization
        AND taken_back_at IS NULL AND ended_at < now() - interval '30 days 1 hour');
END;

-- The scope `removal` reads and removes what such an organization had, in every table, and nothing of any other.
-- src/ending.rs says in which order, and its test finds a table that is missing here or there.
--
-- These are the tables up to 0049, by name. A later migration can have run before this one or after it, and all
-- databases are to end alike: so whoever makes a table that belongs to an organization makes these two policies for
-- it in the same migration, whatever its number. `offers_taken_back` (0053) needs none: it keeps a row for a day,
-- whoever it is of, so none is left by then.
DO $$
DECLARE
    of_one record;
    its_tables text[] := ARRAY[
        'access', 'access_lost', 'access_requests', 'admissions', 'agent_sign_ins', 'agents', 'app_accounts',
        'app_offers', 'app_organizations', 'app_person_ids', 'app_sessions', 'approvals', 'apps',
        'apps_that_worked', 'audit_log', 'audit_log_about', 'auth_codes', 'created_once', 'departure_apps',
        'departures', 'front_checks', 'front_sessions', 'group_members', 'groups', 'invitation_groups',
        'invitations', 'jobs', 'kept_hosts', 'key_apps', 'keys', 'known_elsewhere', 'known_files',
        'last_opened', 'last_told', 'log_to_read', 'mail_settings', 'managed', 'membership_roles',
        'memberships', 'moves', 'named_in_files', 'named_in_plans', 'not_told', 'oidc_connections',
        'organizations', 'outside_editions', 'outside_logins', 'plans', 'provisioning',
        'provisioning_previews', 'provisioning_steps', 'refresh_tokens', 'roles', 'saml_addresses',
        'saml_app_ids', 'saml_connections', 'saml_keys', 'saml_names', 'saml_other_accounts',
        'saml_person_ids', 'saml_requests', 'session_presence', 'session_proofs', 'subjects', 'told_to_read'
    ];
BEGIN
    FOR of_one IN
        SELECT table_name AS name, string_agg(format('%I IN (SELECT organization_id
                FROM hallkeep.organization_ends WHERE taken_back_at IS NULL
                    AND ended_at < now() - interval ''30 days 1 hour'')', column_name), ' OR '
                ORDER BY column_name) AS is_its
        FROM information_schema.columns
        WHERE table_schema = 'hallkeep' AND table_name = ANY (its_tables)
            AND (column_name IN ('organization_id', 'served_organization_id', 'kept_for')
                OR table_name = 'organizations' AND column_name = 'id')
        GROUP BY table_name
    LOOP
        EXECUTE format('CREATE POLICY removal_reads ON hallkeep.%I FOR SELECT
            USING (hallkeep.scope_purpose() = ''removal'' AND (%s))', of_one.name, of_one.is_its);
        EXECUTE format('CREATE POLICY removal_removes ON hallkeep.%I FOR DELETE
            USING (hallkeep.scope_purpose() = ''removal'' AND (%s))', of_one.name, of_one.is_its);
    END LOOP;
END
$$;
-- Members name each other as whoever changed them last, so nobody could go first.
CREATE POLICY removal_forgets ON memberships FOR UPDATE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));

-- For each member that goes Postgres looks for whoever they changed last. Without this it reads all members each time.
CREATE INDEX memberships_changed_by ON memberships (organization_id, changed_by_membership)
    WHERE changed_by_membership IS NOT NULL;

-- What is never removed goes with its organization alone.
CREATE FUNCTION refuse_unless_removed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' AND hallkeep.scope_purpose() = 'removal'
        AND hallkeep.is_to_be_removed((to_jsonb(OLD) ->> TG_ARGV[1])::uuid)
    THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION '%', TG_ARGV[0] USING ERRCODE = 'restrict_violation';
END
$$;
CREATE OR REPLACE TRIGGER never_removed BEFORE DELETE ON organizations
    FOR EACH ROW EXECUTE FUNCTION refuse_unless_removed('an organization is not removed', 'id');
CREATE OR REPLACE TRIGGER never_removed BEFORE DELETE ON memberships
    FOR EACH ROW EXECUTE FUNCTION refuse_unless_removed('a membership is ended, not removed', 'organization_id');
CREATE OR REPLACE TRIGGER permanent BEFORE UPDATE OR DELETE ON subjects
    FOR EACH ROW EXECUTE FUNCTION refuse_unless_removed('the id an app knows a person by never changes',
        'organization_id');

CREATE OR REPLACE FUNCTION keep_audit_log() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (OLD.at < hallkeep.audit_kept_since(OLD.organization_id)) IS TRUE
        OR hallkeep.scope_purpose() = 'removal' AND hallkeep.is_to_be_removed(OLD.organization_id)
    THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'the audit log is kept as long as its organization says'
        USING ERRCODE = 'restrict_violation';
END
$$;

-- The second way to remove entries, beside `purge_audit_log`. As there, it can run with the rights of a superuser
-- whom no policy holds, so it asks by itself whether the organization is one to be removed.
CREATE FUNCTION remove_audit_log_of_ended(organization uuid, at_most bigint) RETURNS bigint LANGUAGE sql SECURITY DEFINER
    SET search_path = hallkeep, pg_temp
BEGIN ATOMIC
    WITH portion AS (
        SELECT id FROM audit_log WHERE organization_id = organization
            AND scope_purpose() = 'removal' AND is_to_be_removed(organization)
        LIMIT at_most
    ), gone AS (
        DELETE FROM audit_log WHERE organization_id = organization AND id IN (SELECT id FROM portion)
        RETURNING 1
    )
    SELECT count(*) FROM gone;
END;
