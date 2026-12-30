-- Domains that an organization shows to be its own by a record in DNS (ticket 42g, refusal R73). Two organizations
-- can have the same one, each with a value of its own, and neither is told.
CREATE TABLE domains (
    organization_id uuid NOT NULL REFERENCES organizations,
    domain text COLLATE "C" NOT NULL CHECK (domain = lower(domain) AND length(domain) <= 253),
    -- What the record has to say. It stands in DNS for anybody to read.
    value text NOT NULL,
    added_at timestamptz NOT NULL,
    looked_at timestamptz,
    found text CHECK (found IN ('here', 'no_record', 'other_values', 'no_answer')),
    -- When the record was last there. It counts for three days from then.
    seen_at timestamptz,
    -- What the log said last: that it counts, or that it counts no more.
    told_proven boolean NOT NULL DEFAULT false,
    -- Whether people with an address there may join without being invited, while it is proven.
    joins boolean NOT NULL DEFAULT false,
    PRIMARY KEY (organization_id, domain)
);
-- The daily look takes those that were looked at longest ago.
CREATE INDEX domains_looked_at ON domains (looked_at NULLS FIRST);
CREATE INDEX domains_that_join ON domains (domain) WHERE joins;
CREATE TRIGGER one_way BEFORE UPDATE ON domains FOR EACH ROW EXECUTE FUNCTION one_way();

ALTER TABLE domains ENABLE ROW LEVEL SECURITY;
ALTER TABLE domains FORCE ROW LEVEL SECURITY;
CREATE POLICY organization ON domains USING (organization_id = scope_organization());
-- The program looks for those that are due in every organization that has not ended, and sees no others.
CREATE POLICY jobs_reads ON domains FOR SELECT USING (
    scope_purpose() = 'jobs' AND (looked_at IS NULL OR looked_at < now() - interval '1 day')
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = domains.organization_id AND e.taken_back_at IS NULL));

-- Whoever signs up to an app asks which of its customers lets in an address of this domain, and sees no domain that
-- nobody joins by.
CREATE POLICY find_app ON domains FOR SELECT USING (scope_purpose() = 'find_app' AND joins);

-- The two policies for removal, as 0050 asks of every table of an organization.
CREATE POLICY removal_reads ON domains FOR SELECT
    USING (scope_purpose() = 'removal' AND organization_id IN (SELECT organization_id
        FROM organization_ends WHERE taken_back_at IS NULL
            AND ended_at < now() - interval '30 days 1 hour'));
CREATE POLICY removal_removes ON domains FOR DELETE
    USING (scope_purpose() = 'removal' AND organization_id IN (SELECT organization_id
        FROM organization_ends WHERE taken_back_at IS NULL
            AND ended_at < now() - interval '30 days 1 hour'));
