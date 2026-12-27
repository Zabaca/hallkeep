-- The apps that somebody ever got into. Sign-ins go a day after they end and the log is cut, so without
-- this an app that worked for years looks like one that never did, as soon as nobody opens it for a
-- while. It is written once for each app, beside the app and not in it: whoever changes an app holds its
-- row, and no sign-in waits for that. It says nothing of when: that could have been when somebody of
-- another organization was there.
--
-- `went_wrong_at` is the first time since then that an app came with a code of somebody's and could not
-- use it. The next sign-in that goes well takes it away. The sign-ins themselves cannot tell that later:
-- they are gone, and the failure from before them is still in the log.
CREATE TABLE apps_that_worked (
    organization_id uuid NOT NULL,
    app_id uuid NOT NULL,
    went_wrong_at timestamptz,
    PRIMARY KEY (organization_id, app_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);

-- Those that have a sign-in now whose tokens they got.
ALTER TABLE app_sessions NO FORCE ROW LEVEL SECURITY;
ALTER TABLE auth_codes NO FORCE ROW LEVEL SECURITY;
ALTER TABLE apps NO FORCE ROW LEVEL SECURITY;
INSERT INTO apps_that_worked (organization_id, app_id)
SELECT a.organization_id, a.id FROM apps a WHERE EXISTS (
    SELECT FROM app_sessions s LEFT JOIN auth_codes c ON c.app_session_id = s.id
    WHERE s.app_id = a.id AND s.ended_at IS NULL AND (c.hash IS NULL OR c.used_at IS NOT NULL));
ALTER TABLE app_sessions FORCE ROW LEVEL SECURITY;
ALTER TABLE auth_codes FORCE ROW LEVEL SECURITY;
ALTER TABLE apps FORCE ROW LEVEL SECURITY;

ALTER TABLE apps_that_worked ENABLE ROW LEVEL SECURITY;
ALTER TABLE apps_that_worked FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON apps_that_worked
    FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization_reads ON apps_that_worked FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON apps_that_worked FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_changes ON apps_that_worked FOR UPDATE
    USING (organization_id = scope_organization());
CREATE POLICY find_token ON apps_that_worked FOR SELECT USING (scope_purpose() = 'find_token');

-- When something that signing in rests on was last set in another way. What an app did before that says
-- nothing of now. Each row keeps its own, so that whoever changes one waits for nobody who changes
-- another. What an app is called is no such thing.
ALTER TABLE apps ADD COLUMN set_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE oidc_connections ADD COLUMN set_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE front_checks ADD COLUMN set_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE apps NO FORCE ROW LEVEL SECURITY;
ALTER TABLE oidc_connections NO FORCE ROW LEVEL SECURITY;
ALTER TABLE front_checks NO FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log NO FORCE ROW LEVEL SECURITY;
-- Until now only the log knew it, and not of which change.
UPDATE apps a SET set_at = coalesce(l.at, a.created_at)
FROM apps o LEFT JOIN (
    SELECT organization_id, details #>> '{app,id}' AS app, max(at) AS at FROM audit_log
    WHERE organization_id IS NOT NULL AND kind IN ('app_changed', 'app_secret_made',
        'front_check_added', 'front_check_changed', 'front_check_ended', 'host_freed',
        'proxy_key_made')
    GROUP BY 1, 2) l ON l.organization_id = o.organization_id AND l.app = o.id::text
WHERE a.id = o.id;
UPDATE oidc_connections c SET set_at = a.set_at FROM apps a WHERE a.id = c.app_id;
UPDATE front_checks f SET set_at = a.set_at FROM apps a WHERE a.id = f.app_id;
ALTER TABLE apps FORCE ROW LEVEL SECURITY;
ALTER TABLE oidc_connections FORCE ROW LEVEL SECURITY;
ALTER TABLE front_checks FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;

-- By the clock and not by the start of the transaction: whoever signed in before it was done did so with
-- what was set before.
CREATE FUNCTION is_set_anew() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.set_at := clock_timestamp();
    RETURN NEW;
END
$$;
CREATE TRIGGER set_anew BEFORE UPDATE ON apps
    FOR EACH ROW WHEN (OLD.disabled_at IS DISTINCT FROM NEW.disabled_at)
    EXECUTE FUNCTION is_set_anew();
CREATE TRIGGER set_anew BEFORE UPDATE ON oidc_connections
    FOR EACH ROW WHEN (OLD.client_secret_hash IS DISTINCT FROM NEW.client_secret_hash
        OR OLD.pkce_required IS DISTINCT FROM NEW.pkce_required
        OR OLD.redirect_addresses IS DISTINCT FROM NEW.redirect_addresses)
    EXECUTE FUNCTION is_set_anew();
CREATE TRIGGER set_anew BEFORE UPDATE ON front_checks
    FOR EACH ROW WHEN (OLD.host IS DISTINCT FROM NEW.host
        OR OLD.proxy_key_hash IS DISTINCT FROM NEW.proxy_key_hash
        OR OLD.proxy_networks IS DISTINCT FROM NEW.proxy_networks
        OR OLD.refuse_sent_headers IS DISTINCT FROM NEW.refuse_sent_headers)
    EXECUTE FUNCTION is_set_anew();

-- With the front check its row is gone, so this is kept with the app. When the app itself is removed there
-- is nothing left to keep it with.
CREATE FUNCTION app_is_set_anew() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE hallkeep.apps SET set_at = clock_timestamp()
        WHERE organization_id = OLD.organization_id AND id = OLD.app_id;
    RETURN NULL;
END
$$;
CREATE TRIGGER set_anew_without AFTER DELETE ON front_checks
    FOR EACH ROW EXECUTE FUNCTION app_is_set_anew();
