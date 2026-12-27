-- What the sign-in pages and the log say, once per visit and truly (ticket 26b).

-- What somebody came in with, and when, for the page of how they sign in. The proofs do not say it: a new
-- password removes the proof of the one before, a second passkey takes the place of the first one's, and each
-- of the two is a proof of its own, though nobody signed in with it. A session that replaces another because
-- more was proven takes this along.
--
-- Empty for what an earlier version began, before this or beside it. The page then says only when.
ALTER TABLE sessions
    ADD COLUMN opened_by text CHECK (opened_by IN ('passkey', 'password', 'email_code', 'outside_login')),
    ADD COLUMN opened_at timestamptz,
    ADD CHECK ((opened_by IS NULL) = (opened_at IS NULL));

-- What was written in the log when this visit was last turned away. The page that says so can be loaded again,
-- and only something else is another entry.
ALTER TABLE pending_requests ADD COLUMN last_refused jsonb;
-- It was only to hold a row, and nothing in it could be changed.
DROP POLICY sign_in_holds ON pending_requests;
CREATE POLICY sign_in_changes ON pending_requests FOR UPDATE
    USING (scope_purpose() = 'sign_in') WITH CHECK (scope_purpose() = 'sign_in');
