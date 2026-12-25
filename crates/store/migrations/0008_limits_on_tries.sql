-- What counting tries turned out to need (ticket 10b), where 0007 had guessed. Nothing counted before
-- this, so there is nothing to keep.

-- What was refused without being looked at is counted by each copy of the program, which writes it to
-- the audit log as one entry. A row for each refusal would be the flood that this is against.
ALTER TABLE tries
    DROP COLUMN refused,
    DROP COLUMN last_at;
-- Tries in a row that did not work, or how much a caller of the API was just given.
ALTER TABLE tries RENAME COLUMN failed TO counted;
ALTER TABLE tries
    ALTER COLUMN held_until SET DEFAULT now(),
    ALTER COLUMN held_until SET NOT NULL;

-- Whose share of the places a row takes: a network's, or that of a person who is signed in already.
-- The oldest of a share go first, which an id says, for it begins with its time.
ALTER TABLE pending_requests RENAME COLUMN network TO share;
ALTER TABLE passkey_steps RENAME COLUMN network TO share;
DROP INDEX pending_requests_network;
DROP INDEX passkey_steps_network;
CREATE INDEX pending_requests_share ON pending_requests (share, id);
CREATE INDEX passkey_steps_share ON passkey_steps (share, id);
-- Whoever makes room holds the rows first, and passes over those that another holds. Postgres asks for
-- the right to change a row before it lets one be held, and with this check nothing can be changed.
CREATE POLICY sign_in_holds ON pending_requests FOR UPDATE
    USING (scope_purpose() = 'sign_in') WITH CHECK (false);
CREATE POLICY sign_in_holds ON passkey_steps FOR UPDATE
    USING (scope_purpose() = 'sign_in') WITH CHECK (false);
