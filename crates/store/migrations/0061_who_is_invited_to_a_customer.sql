-- Whoever signs up to an app where each makes an organization of their own is asked first whether they want to go into
-- one that they are invited to (ticket 41, refusal R57). That looks for the address that they have shown, over all
-- customers of the app.
CREATE INDEX invitations_that_give_of_address ON invitations (address_key, gives_app)
    WHERE gives_app IS NOT NULL AND used_at IS NULL AND revoked_at IS NULL;
