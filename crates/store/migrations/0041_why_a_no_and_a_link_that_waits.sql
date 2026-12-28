-- What whoever answers an agent can say with a no, and a link that waits for a yes (ticket 26c).

ALTER TABLE approvals
    -- In the words of whoever said no, for the agent to read. It is never asked for.
    ADD COLUMN no_reason text CHECK (length(no_reason) BETWEEN 1 AND 500),
    ADD CONSTRAINT approvals_reason_of_a_no CHECK (no_reason IS NULL OR approved IS FALSE),
    -- The hash of the secret of an invitation link that an agent was handed with its request. Before the yes
    -- there is no invitation that has it, and whoever opens the link is told that it is not ready.
    ADD COLUMN link_hash bytea CHECK (length(link_hash) = 32);
CREATE INDEX approvals_by_link ON approvals (link_hash)
    WHERE link_hash IS NOT NULL AND answered_at IS NULL;

CREATE POLICY find_invitation ON approvals FOR SELECT
    USING (scope_purpose() = 'find_invitation' AND link_hash IS NOT NULL AND answered_at IS NULL);
