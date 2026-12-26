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

-- How many times something that they sign in with was taken away or replaced. What was shown before the
-- last of them begins no session: it may have been shown with what is gone. It is a number and no time,
-- because whoever reads a clock can wait after that for whoever is taking something away.
--
-- While copies of two versions run, one that does not know the number neither compares nor raises it. So a
-- later version with a new way to take something away raises it from its first copy on, or runs alone.
ALTER TABLE people ADD COLUMN means_version bigint NOT NULL DEFAULT 0;
-- As it was when the first step was shown.
ALTER TABLE first_steps ADD COLUMN means_version bigint NOT NULL DEFAULT 0;

-- That they knew a password says nothing any more once it is another one. So whoever sets one takes such
-- proofs out of their sessions, also of the one that goes on.
CREATE POLICY person_removes_passwords ON session_proofs FOR DELETE USING (
    person_id = scope_person() AND method = 'password');

-- Someone who is not signed in asks for a code or a link. It is queued the same whether or not anyone
-- has the address, and names nobody.
CREATE POLICY sign_in_creates ON jobs FOR INSERT WITH CHECK (scope_purpose() = 'sign_in'
    AND organization_id IS NULL AND person_id IS NULL AND kind IN ('send_code', 'send_recovery'));
-- What an admin starts for someone goes through the operator's mail server and not through the
-- organization's, which could read the link. So it is not queued as the organization's.
CREATE POLICY organization_starts_recovery ON jobs FOR INSERT WITH CHECK (
    organization_id IS NULL AND person_id IS NULL AND kind = 'send_recovery'
    AND data #>> '{started,organization}' = scope_organization()::text);

-- Which passkey was shown in a session. Whoever joins another organization is asked about every other one.
-- It is not a foreign key: a passkey that was removed says nothing any more, and the proof stays.
ALTER TABLE session_proofs
    ADD COLUMN passkey_id uuid,
    ADD CHECK (passkey_id IS NULL OR method = 'passkey');

-- When they said that an address is not theirs after all. Whoever runs the machine reads it before their
-- word makes the address count again.
ALTER TABLE person_emails ADD COLUMN given_up_at timestamptz;

-- What an address is found by. Behind the walls Postgres reads an index only for a comparison that it
-- knows to tell nothing of the rows that are hidden, and `lower` is none of those: whoever looked for an
-- address read everybody's. So it is in a column of its own, written the way it is compared.
ALTER TABLE person_emails ADD COLUMN address_key text COLLATE "C" NOT NULL
    GENERATED ALWAYS AS (lower(address COLLATE "C")) STORED;
DROP INDEX person_emails_verified_key;
CREATE UNIQUE INDEX person_emails_verified_key ON person_emails (address_key)
    WHERE verified_at IS NOT NULL;
CREATE INDEX person_emails_address ON person_emails (address_key);
ALTER TABLE memberships ADD COLUMN address_key text COLLATE "C" NOT NULL
    GENERATED ALWAYS AS (lower(address COLLATE "C")) STORED;
CREATE INDEX memberships_of_address ON memberships (address_key, organization_id);
DROP INDEX invitations_of_address;
ALTER TABLE invitations ADD COLUMN address_key text COLLATE "C" NOT NULL
    GENERATED ALWAYS AS (lower(address COLLATE "C")) STORED;
CREATE INDEX invitations_of_address ON invitations (organization_id, address_key);
ALTER TABLE email_codes ADD COLUMN address_key text COLLATE "C" NOT NULL
    GENERATED ALWAYS AS (lower(address COLLATE "C")) STORED;
CREATE INDEX email_codes_of_address ON email_codes (address_key);
