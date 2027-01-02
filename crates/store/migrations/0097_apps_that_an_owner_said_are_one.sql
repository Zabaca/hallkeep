-- Which app here an owner said is the one that it has the short name of at another login server (ticket 36, refusal
-- R41). Whoever moves in is asked about one that shares no address with it, until an owner has read that question and
-- said yes. The moves themselves are kept for a day, and this for as long as the app is here.
CREATE TABLE said_to_be_one (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    -- What they read of both: from where the other one is, and how each signs people in. Once it is not that any more,
    -- it is asked anew.
    asked text NOT NULL,
    said_at timestamptz NOT NULL,
    PRIMARY KEY (organization_id, app_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE
);
CREATE TRIGGER one_way BEFORE UPDATE ON said_to_be_one FOR EACH ROW EXECUTE FUNCTION one_way();

ALTER TABLE said_to_be_one ENABLE ROW LEVEL SECURITY;
ALTER TABLE said_to_be_one FORCE ROW LEVEL SECURITY;
CREATE POLICY organization ON said_to_be_one USING (organization_id = scope_organization());

-- The two policies for removal, as 0050 asks of every table of an organization.
CREATE POLICY removal_reads ON said_to_be_one FOR SELECT
    USING (scope_purpose() = 'removal' AND organization_id IN (SELECT organization_id
        FROM organization_ends WHERE taken_back_at IS NULL
            AND ended_at < now() - interval '30 days 1 hour'));
CREATE POLICY removal_removes ON said_to_be_one FOR DELETE
    USING (scope_purpose() = 'removal' AND organization_id IN (SELECT organization_id
        FROM organization_ends WHERE taken_back_at IS NULL
            AND ended_at < now() - interval '30 days 1 hour'));
