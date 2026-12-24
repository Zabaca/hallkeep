-- What the API needs beside the things themselves.

-- Counts the changes to an app and its connection, so that a change meant for an earlier state of it
-- is refused.
ALTER TABLE apps ADD COLUMN version bigint NOT NULL DEFAULT 1;

-- The log is read page by page, the newest first. Ids are made in the order of time.
CREATE INDEX audit_log_pages ON audit_log (organization_id, id DESC);

-- What an agent or a member created by a request that said how to recognize it, so that sending it
-- again creates nothing. Neither the request nor a secret is in it.
CREATE TABLE created_once (
    organization_id uuid NOT NULL REFERENCES organizations,
    -- The membership or agent that asked. The keys of one mean nothing to another.
    actor_id uuid NOT NULL,
    key text NOT NULL CHECK (length(key) BETWEEN 1 AND 200),
    request_hash sha256 NOT NULL,
    -- The id of what was created, which may have been removed since.
    created_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (organization_id, actor_id, key)
);

CREATE INDEX created_once_expired ON created_once (expires_at);

ALTER TABLE created_once ENABLE ROW LEVEL SECURITY;
ALTER TABLE created_once FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON created_once
    FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON created_once USING (organization_id = scope_organization());
CREATE POLICY upkeep_reads ON created_once FOR SELECT
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_removes ON created_once FOR DELETE
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
