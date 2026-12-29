-- A line of a report on somebody who left that needs a person is ticked once it is done (ticket 34). A tick
-- says which line, who and when. It changes nothing but the report, and goes with it.
CREATE TABLE departure_ticks (
    organization_id uuid NOT NULL REFERENCES organizations,
    departure_id uuid NOT NULL,
    -- `app:`, `key:`, `invitation:` or `file:` and which one.
    line text NOT NULL CHECK (length(line) BETWEEN 1 AND 250),
    ticked_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    -- Whoever ticked it. Neither of the two is set when it was somebody at the machine itself.
    by_membership uuid,
    by_agent uuid,
    PRIMARY KEY (organization_id, departure_id, line),
    FOREIGN KEY (organization_id, departure_id) REFERENCES departures (organization_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (organization_id, by_membership) REFERENCES memberships (organization_id, id),
    FOREIGN KEY (organization_id, by_agent) REFERENCES agents (organization_id, id),
    CHECK (by_membership IS NULL OR by_agent IS NULL)
);
CREATE TRIGGER one_way BEFORE UPDATE ON departure_ticks FOR EACH ROW EXECUTE FUNCTION one_way();
-- Whoever ticked can be removed: these find what points to them.
CREATE INDEX departure_ticks_by_membership ON departure_ticks (organization_id, by_membership);
CREATE INDEX departure_ticks_by_agent ON departure_ticks (organization_id, by_agent);

ALTER TABLE departure_ticks ENABLE ROW LEVEL SECURITY;
ALTER TABLE departure_ticks FORCE ROW LEVEL SECURITY;
CREATE POLICY organization ON departure_ticks USING (organization_id = scope_organization());

-- The two policies for removal, as 0050 asks of every table of an organization.
CREATE POLICY removal_reads ON departure_ticks FOR SELECT
    USING (scope_purpose() = 'removal' AND organization_id IN (SELECT organization_id
        FROM organization_ends WHERE taken_back_at IS NULL
            AND ended_at < now() - interval '30 days 1 hour'));
CREATE POLICY removal_removes ON departure_ticks FOR DELETE
    USING (scope_purpose() = 'removal' AND organization_id IN (SELECT organization_id
        FROM organization_ends WHERE taken_back_at IS NULL
            AND ended_at < now() - interval '30 days 1 hour'));
