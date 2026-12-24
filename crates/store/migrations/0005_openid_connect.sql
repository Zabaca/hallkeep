-- What signing in to an app with OpenID Connect needs that the first migrations did not hold.

-- The names of the claims that the app is to get in each place, from its scopes and from what it
-- asked for by name.
ALTER TABLE auth_codes
    ADD COLUMN id_token_claims text[] NOT NULL DEFAULT '{}',
    ADD COLUMN userinfo_claims text[] NOT NULL DEFAULT '{}';

-- A request that was answered is taken out in the transaction of the answer, so that it is answered
-- once. The oldest of a browser go when it begins more than it may.
CREATE POLICY sign_in_removes ON pending_requests FOR DELETE USING (scope_purpose() = 'sign_in');
CREATE INDEX pending_requests_of_browser ON pending_requests (browser_hash, id);
