-- What inviting people needs that the first migrations did not foresee (ticket 13).

-- `by_mail` says that the link went to the address through the mail server of whoever runs the machine,
-- and to nobody else. One that went through a server that the organization chose is not that: an admin
-- there could have read it.
ALTER TABLE invitations
    -- The key that an agent invited with. What an agent may do is what whoever made its key may do, so
    -- that is asked again when somebody accepts.
    ADD COLUMN made_with uuid,
    -- The job that sends the link. It is not a foreign key, because jobs go after a while.
    ADD COLUMN letter_id uuid,
    -- Whether the letter is one of those that an organization can send only so many of in a day: all but
    -- those that go through a mail server which knows the organization by a login.
    ADD COLUMN counted boolean NOT NULL DEFAULT false,
    ADD CHECK (made_with IS NULL OR made_by_agent IS NOT NULL),
    ADD CHECK (letter_id IS NOT NULL OR NOT by_mail),
    ADD FOREIGN KEY (organization_id, made_with) REFERENCES keys (organization_id, id);

-- How often a letter was handed to a mail server that did not say whether it took it. Each time may have
-- been a copy of it, so they are counted.
ALTER TABLE jobs ADD COLUMN unsure integer NOT NULL DEFAULT 0;

-- For what is asked before one more is made: whether somebody is invited, and how many letters went out.
DROP INDEX invitations_of_organization;
CREATE INDEX invitations_of_organization ON invitations (organization_id, id);
ALTER TABLE invitations ADD COLUMN address_key text COLLATE "C" NOT NULL
    GENERATED ALWAYS AS (lower(address COLLATE "C")) STORED;
CREATE INDEX invitations_of_address ON invitations (organization_id, address_key);
CREATE INDEX invitations_made ON invitations (organization_id, created_at);

-- Whether the person gave the address: they typed it, or accepted an invitation to it. One that only an
-- organization showed of them is here once the operator vouched for it.
ALTER TABLE person_emails ADD COLUMN given boolean NOT NULL DEFAULT true;

-- An invitation goes three weeks after its time is over, before the job does that says what came of its
-- letter. The audit log keeps who was invited by whom.
CREATE POLICY upkeep_reads ON invitations FOR SELECT USING (
    scope_purpose() = 'upkeep' AND expires_at < now() - interval '21 days');
CREATE POLICY upkeep_removes ON invitations FOR DELETE USING (
    scope_purpose() = 'upkeep' AND expires_at < now() - interval '21 days');
CREATE INDEX invitations_expired ON invitations (expires_at);
