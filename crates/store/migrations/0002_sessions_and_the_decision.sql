-- What the decision on who gets in reads that the first migration did not hold.

-- How long the person was away, at the longest: since the session began and up to `last_seen_at`,
-- and for a proof, between it and the beginning of the session, which can have replaced the one it
-- was proven in. An organization that wants people to sign in again after an hour away has to see
-- that hour, also when they came back to another organization first.
ALTER TABLE sessions ADD COLUMN idle_seconds integer NOT NULL DEFAULT 0
    CHECK (idle_seconds >= 0);
ALTER TABLE session_proofs ADD COLUMN idle_seconds integer NOT NULL DEFAULT 0
    CHECK (idle_seconds >= 0);

-- Someone whose membership has ended does not see which apps their former organization uses. So that
-- they can be told that it ended, and not that they never belonged, the decision looks up whom an
-- app serves as it looks up the app.
CREATE POLICY find_app ON app_organizations FOR SELECT USING (scope_purpose() = 'find_app');
