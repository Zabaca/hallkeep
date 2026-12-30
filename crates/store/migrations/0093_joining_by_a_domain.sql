-- Joining by a proven domain (ticket 42g, refusal R73), and a daily look that had no answer is taken again sooner.
CREATE INDEX domains_that_join ON domains (domain) WHERE joins;

-- Whoever signs up to an app asks which of its customers lets in an address of this domain, and sees no domain that
-- nobody joins by.
CREATE POLICY find_app ON domains FOR SELECT USING (scope_purpose() = 'find_app' AND joins);

-- A day after the last look, and after an hour where the name servers gave none.
ALTER POLICY jobs_reads ON domains USING (
    scope_purpose() = 'jobs' AND (looked_at IS NULL OR looked_at < now() - interval '1 day'
        OR (found = 'no_answer' AND looked_at < now() - interval '1 hour'))
    AND NOT EXISTS (SELECT FROM organization_ends e
        WHERE e.organization_id = domains.organization_id AND e.taken_back_at IS NULL));
