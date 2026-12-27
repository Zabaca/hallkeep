-- Letters that anybody can ask for, a code or a recovery link, go out by the clock and not one after the
-- other, so that nobody hears from their own letter whether another one had somebody to go to
-- (`hallkeep::jobs::beat`).

-- Where it was asked for: a network, or a person who is signed in, only as a hash, as in `tries`. It is
-- empty for all other work, and for what a copy of an older version queues.
ALTER TABLE jobs
    ADD COLUMN came_from bytea NOT NULL DEFAULT '' CHECK (octet_length(came_from) IN (0, 32)),
    -- Its turn, from when its time has come until it is taken. The lowest goes first. In each turn there is
    -- one letter from each place, so that a flood from one of them holds up nobody else.
    ADD COLUMN turn bigint;
CREATE INDEX jobs_letters ON jobs (tried, turn, next_at, id)
    WHERE done_at IS NULL AND turn IS NOT NULL AND kind IN ('send_code', 'send_recovery');
CREATE INDEX jobs_letters_without_turn ON jobs (next_at, id)
    WHERE done_at IS NULL AND turn IS NULL AND kind IN ('send_code', 'send_recovery');

-- The last turn that each place was given, also when that letter has gone: whoever had their turn goes
-- behind all that did not. Letters that were tried before have turns of their own. Only what is not below
-- the turn that goes out now is kept.
CREATE TABLE last_turns (
    tried integer NOT NULL,
    came_from bytea NOT NULL,
    turn bigint NOT NULL,
    PRIMARY KEY (tried, came_from)
);

ALTER TABLE last_turns ENABLE ROW LEVEL SECURITY;
ALTER TABLE last_turns FORCE ROW LEVEL SECURITY;
CREATE POLICY jobs ON last_turns USING (scope_purpose() = 'jobs');

-- That a link was sent is written down together with the end of the job that sent it, for all of them at
-- once and in the same statements whether there was a link or not.
CREATE POLICY jobs_reads ON recovery_links FOR SELECT
    USING (scope_purpose() = 'jobs' AND job_id IS NOT NULL);
CREATE POLICY jobs_changes ON recovery_links FOR UPDATE
    USING (scope_purpose() = 'jobs' AND job_id IS NOT NULL);
