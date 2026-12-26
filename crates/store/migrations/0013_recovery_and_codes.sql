-- What passwords, codes by mail and recovery need that ticket 10 did not foresee (ticket 12).

-- A link by mail shows one thing. What else was shown is kept with it: an admin who started it, who
-- speaks for their own organization, or a second step that was typed on its page in one browser.
ALTER TABLE recovery_links
    ADD COLUMN started_in uuid REFERENCES organizations ON DELETE CASCADE,
    ADD COLUMN browser_hash sha256,
    ADD COLUMN shown text CHECK (shown IN ('totp', 'recovery_code')),
    -- When the mail server took the letter. The link works from before that, since a letter can be
    -- there at once, and only one that was sent counts among those that wait.
    ADD COLUMN sent_at timestamptz,
    -- The job that sent it. When that sends another, this one ends. It is not a foreign key, because
    -- jobs go after a while.
    ADD COLUMN job_id uuid,
    ADD CHECK (started_in IS NULL OR sent_to IS NOT NULL),
    ADD CHECK (sent_at IS NULL OR sent_to IS NOT NULL),
    ADD CHECK ((browser_hash IS NULL) = (shown IS NULL));

-- The key of an app that was not shown to work yet belongs to the session that began it, which has
-- seen it. No other session is shown it, or makes it count.
ALTER TABLE second_steps
    ADD COLUMN session_id uuid,
    ADD FOREIGN KEY (person_id, session_id) REFERENCES sessions (person_id, id) ON DELETE CASCADE,
    ADD CHECK (session_id IS NULL OR (kind = 'totp' AND confirmed_at IS NULL));
CREATE INDEX second_steps_session ON second_steps (session_id);

-- When someone last came back by a recovery, which their own pages say for a while.
ALTER TABLE people ADD COLUMN recovered_at timestamptz;

-- When something that they sign in with was last taken away or replaced. What was shown before that
-- begins no session: it may have been shown with what is gone.
ALTER TABLE people ADD COLUMN means_taken_at timestamptz;

-- Someone who is not signed in asks for a code or a link. It is queued the same whether or not anyone
-- has the address, and names nobody.
CREATE POLICY sign_in_creates ON jobs FOR INSERT WITH CHECK (scope_purpose() = 'sign_in'
    AND organization_id IS NULL AND person_id IS NULL AND kind IN ('send_code', 'send_recovery'));
-- What an admin starts for someone goes through the operator's mail server and not through the
-- organization's, which could read the link. So it is not queued as the organization's.
CREATE POLICY organization_starts_recovery ON jobs FOR INSERT WITH CHECK (
    organization_id IS NULL AND person_id IS NULL AND kind = 'send_recovery'
    AND data #>> '{started,organization}' = scope_organization()::text);
