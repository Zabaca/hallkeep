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

-- When someone was there as far as one organization is concerned, which sees them in its apps behind a
-- front check. Hallkeep's own pages are counted here as well as in the session, and what another
-- organization sees is not, or it could keep alive what the rules of this one end. Without a row the
-- session itself says it. `idle_seconds` is as in `sessions`.
CREATE TABLE session_presence (
    session_id uuid NOT NULL,
    person_id uuid NOT NULL,
    organization_id uuid NOT NULL REFERENCES organizations,
    last_seen_at timestamptz NOT NULL,
    idle_seconds integer NOT NULL CHECK (idle_seconds >= 0),
    PRIMARY KEY (session_id, organization_id),
    FOREIGN KEY (person_id, session_id) REFERENCES sessions (person_id, id) ON DELETE CASCADE
);

ALTER TABLE session_presence ENABLE ROW LEVEL SECURITY;
ALTER TABLE session_presence FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON session_presence
    FOR EACH ROW EXECUTE FUNCTION one_way();
-- No organization sees when its people are at work, as with the sessions themselves.
CREATE POLICY person_reads ON session_presence FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON session_presence FOR INSERT WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations()));
CREATE POLICY person_changes ON session_presence FOR UPDATE USING (person_id = scope_person());
