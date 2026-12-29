-- Somebody new comes by an outside login (ticket 44, part 3, R60). The address that the other server gives is only what
-- that server says. So they show one by six digits, as whoever signs up does, and the row names the account that waits
-- for it: digits that were asked for beside one account bring in no other, and go with it.
ALTER TABLE email_codes
    DROP CONSTRAINT email_codes_purpose_check,
    DROP CONSTRAINT email_codes_shown,
    ADD COLUMN account_id uuid REFERENCES outside_begun ON DELETE CASCADE,
    ADD CONSTRAINT email_codes_purpose_check CHECK (purpose IN ('sign_in', 'verify', 'sign_up', 'join')),
    ADD CONSTRAINT email_codes_account CHECK ((purpose = 'join') = (account_id IS NOT NULL)),
    ADD CONSTRAINT email_codes_shown CHECK (
        shown_until IS NULL OR purpose IN ('sign_up', 'join') OR used_at IS NOT NULL);
CREATE INDEX email_codes_of_account ON email_codes (account_id) WHERE account_id IS NOT NULL;
