-- Letters that anybody can ask for, a code or a recovery link, go out by the clock and not one after the
-- other, so that nobody hears from their own letter whether another one had somebody to go to
-- (`hallkeep::jobs::beat`).

-- Where it was asked for: a network, or a person who is signed in, only as a hash, as in `tries`. Of those
-- that wait, one goes after the other, so that a flood from one of them holds up nobody else. It is empty
-- for all other work, and for what a copy of an older version queues.
ALTER TABLE jobs ADD COLUMN came_from bytea NOT NULL DEFAULT ''
    CHECK (octet_length(came_from) IN (0, 32));
CREATE INDEX jobs_letters ON jobs (tried, came_from, next_at, id)
    WHERE done_at IS NULL AND kind IN ('send_code', 'send_recovery');

-- That a link was sent is written down together with the end of the job that sent it, for all of them at
-- once and in the same statements whether there was a link or not.
CREATE POLICY jobs_reads ON recovery_links FOR SELECT
    USING (scope_purpose() = 'jobs' AND job_id IS NOT NULL);
CREATE POLICY jobs_changes ON recovery_links FOR UPDATE
    USING (scope_purpose() = 'jobs' AND job_id IS NOT NULL);
