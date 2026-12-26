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

-- The session that takes one's place when something more is proven has none of these rows, or a new proof
-- would be as old as what it stands beside. Each older proof says for each organization that saw the person
-- how long they had been away until then, as `idle_seconds` does for the others.
ALTER TABLE session_proofs
    ADD COLUMN idle_by uuid[] NOT NULL DEFAULT '{}',
    ADD COLUMN idle_by_seconds integer[] NOT NULL DEFAULT '{}',
    ADD CONSTRAINT session_proofs_idle_by CHECK (cardinality(idle_by) = cardinality(idle_by_seconds));

-- A host that was taken from the organization that had it is kept for the one it was taken for, until
-- that one has its front check there, and for some days at most. Otherwise a script that puts back what
-- was there would have it again first.
CREATE TABLE kept_hosts (
    host text PRIMARY KEY
        CHECK (length(host) <= 259 AND host ~ '^[a-z0-9]([a-z0-9.-]*[a-z0-9])?(:[0-9]{1,5})?$'),
    -- It is the installation's row and not that organization's, which does not see it.
    kept_for uuid NOT NULL REFERENCES organizations,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL
);

ALTER TABLE kept_hosts ENABLE ROW LEVEL SECURITY;
ALTER TABLE kept_hosts FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON kept_hosts FOR EACH ROW EXECUTE FUNCTION one_way();
-- `hosts` is no scope that the program opens: the function below takes it for as long as it runs.
CREATE POLICY operator_reads ON kept_hosts FOR SELECT USING (scope_purpose() = 'operator');
CREATE POLICY operator_creates ON kept_hosts FOR INSERT WITH CHECK (scope_purpose() = 'operator');
CREATE POLICY operator_removes ON kept_hosts FOR DELETE USING (scope_purpose() = 'operator');
CREATE POLICY upkeep_reads ON kept_hosts FOR SELECT USING (scope_purpose() = 'upkeep');
CREATE POLICY upkeep_removes ON kept_hosts FOR DELETE USING (scope_purpose() = 'upkeep'
    AND expires_at < now());
CREATE POLICY hosts_reads ON kept_hosts FOR SELECT USING (scope_purpose() = 'hosts');
CREATE POLICY hosts_removes ON kept_hosts FOR DELETE USING (scope_purpose() = 'hosts');

-- It looks after the row is in: whoever takes the host at the moment at which it is freed waits for that
-- at the index, and only then sees for whom it is kept. They are told the same as when another app has
-- it, so nobody learns that it is kept.
CREATE FUNCTION refuse_kept_host() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
BEGIN
    PERFORM set_config('hallkeep.system', 'hosts', true);
    DELETE FROM hallkeep.kept_hosts
        WHERE host = NEW.host AND kept_for = NEW.organization_id;
    IF EXISTS (SELECT FROM hallkeep.kept_hosts
        WHERE host = NEW.host AND expires_at > clock_timestamp())
    THEN
        RAISE EXCEPTION 'another app has the host' USING ERRCODE = 'unique_violation',
            CONSTRAINT = 'front_checks_host_key';
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE TRIGGER kept AFTER INSERT OR UPDATE OF host ON front_checks
    FOR EACH ROW EXECUTE FUNCTION refuse_kept_host();
