-- Where a front check takes people back was kept in the app's list of redirect addresses, and was lost
-- when somebody replaced the list: nobody could sign in to the app any more. It now follows from the
-- host of the front check whenever it is needed, so an app that lost it works again from here on. What
-- is left of it in the lists goes, also of hosts that an app had before.
ALTER TABLE oidc_connections NO FORCE ROW LEVEL SECURITY;
UPDATE oidc_connections SET redirect_addresses = ARRAY(
    SELECT address FROM unnest(redirect_addresses) WITH ORDINALITY AS list (address, at)
    WHERE address !~ '^https?://[^/]+/_hallkeep/back$' ORDER BY at
) WHERE EXISTS (
    SELECT FROM unnest(redirect_addresses) AS list (address)
    WHERE address ~ '^https?://[^/]+/_hallkeep/back$'
);
ALTER TABLE oidc_connections FORCE ROW LEVEL SECURITY;
