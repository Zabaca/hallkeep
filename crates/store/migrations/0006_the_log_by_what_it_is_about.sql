-- No request for a list reads more than it answers with. Before this, one key that asked the log about
-- something that was never there had all of it read each time.

-- The log is read by when something happened, the newest first, and each thing it can be asked for has
-- an index in that order. An id decides between entries of the same moment, which one change wrote.
DROP INDEX audit_log_of_organization;
DROP INDEX audit_log_pages;
CREATE INDEX audit_log_pages ON audit_log (organization_id, at DESC, id DESC);
CREATE INDEX audit_log_of_kind ON audit_log (organization_id, kind, at DESC, id DESC);
CREATE INDEX audit_log_of_actor ON audit_log (organization_id, actor_id, at DESC, id DESC);
CREATE INDEX audit_log_of_reference ON audit_log (organization_id, reference, at DESC, id DESC)
    WHERE reference IS NOT NULL;
ALTER TABLE audit_log ADD UNIQUE (organization_id, id);

-- What an entry names: every id in its details, however deep. An index on the details themselves would
-- find the entries, and then all of them would have to be put in order. It goes with its entry.
CREATE TABLE audit_log_about (
    organization_id uuid NOT NULL REFERENCES organizations,
    about uuid NOT NULL,
    at timestamptz NOT NULL,
    entry_id uuid NOT NULL,
    PRIMARY KEY (organization_id, entry_id, about),
    FOREIGN KEY (organization_id, entry_id) REFERENCES audit_log (organization_id, id)
        ON DELETE CASCADE
);

CREATE INDEX audit_log_about_pages
    ON audit_log_about (organization_id, about, at DESC, entry_id DESC);

-- What belongs to no organization is not asked for in this way.
CREATE FUNCTION note_what_it_is_about() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO hallkeep.audit_log_about (organization_id, about, at, entry_id)
    SELECT DISTINCT e.organization_id, (named #>> '{}')::uuid, e.at, e.id
    FROM entries e, jsonb_path_query(e.details,
        'strict $.** ? (@ like_regex "^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$")') AS named
    WHERE e.organization_id IS NOT NULL;
    RETURN NULL;
END
$$;

CREATE TRIGGER about AFTER INSERT ON audit_log REFERENCING NEW TABLE AS entries
    FOR EACH STATEMENT EXECUTE FUNCTION note_what_it_is_about();

-- The entries that are there already. Whoever owns the table reads nothing behind its walls either.
ALTER TABLE audit_log NO FORCE ROW LEVEL SECURITY;
INSERT INTO audit_log_about (organization_id, about, at, entry_id)
SELECT DISTINCT e.organization_id, (named #>> '{}')::uuid, e.at, e.id
FROM audit_log e, jsonb_path_query(e.details,
    'strict $.** ? (@ like_regex "^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$")') AS named
WHERE e.organization_id IS NOT NULL;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;

CREATE TRIGGER never_changed BEFORE UPDATE ON audit_log_about
    FOR EACH ROW EXECUTE FUNCTION refuse('the audit log is not changed');
CREATE TRIGGER never_emptied BEFORE TRUNCATE ON audit_log_about
    FOR EACH STATEMENT EXECUTE FUNCTION refuse('the audit log is not emptied');

-- The same walls as those of the log. Nobody has the right to remove (src/rights.sql).
ALTER TABLE audit_log_about ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_log_about FORCE ROW LEVEL SECURITY;
CREATE POLICY organization_reads ON audit_log_about FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_writes ON audit_log_about FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY person_writes ON audit_log_about FOR INSERT WITH CHECK (
    organization_id IN (
        SELECT m.organization_id FROM memberships m WHERE m.person_id = scope_person()));

-- The keys of an organization in the order of their list, and those that work, which are counted
-- before another is made.
CREATE INDEX keys_pages ON keys (organization_id, id);
CREATE INDEX keys_that_work ON keys (organization_id, expires_at) WHERE ended_at IS NULL;
