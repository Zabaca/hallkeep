-- The apps that somebody ever got into. Sign-ins go a day after they end and the log is cut, so without
-- this an app that worked for years looks like one that never did, as soon as nobody opens it for a
-- while. It is written once for each app, beside the app and not in it: whoever changes an app holds its
-- row, and no sign-in waits for that. It says nothing of when: that could have been when somebody of
-- another organization was there.
CREATE TABLE apps_that_worked (
    organization_id uuid NOT NULL,
    app_id uuid NOT NULL,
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
CREATE POLICY find_token ON apps_that_worked FOR SELECT USING (scope_purpose() = 'find_token');
