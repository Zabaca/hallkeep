-- What ticket 14 found missing: how an offer is pointed at, what the two sides of an opened app are
-- called for each other, the audit log going by itself when its time is over, and whom a key goes back
-- to.

-- An offer is answered by its id, which says nothing of the organization that made it.
ALTER TABLE app_offers ADD COLUMN id uuid NOT NULL DEFAULT gen_random_uuid();
ALTER TABLE app_offers ADD CONSTRAINT app_offers_id_key UNIQUE (organization_id, id);

-- Neither side can read the other. What each is called is written down when the offer is accepted,
-- by the one that says yes. An app that is open to its own organization needs neither.
ALTER TABLE app_organizations ADD COLUMN owner_title title;
ALTER TABLE app_organizations ADD COLUMN served_name short_name;
ALTER TABLE app_organizations ADD COLUMN served_title title;

-- The organization that an app was opened to can give it up as well, with all that rests on it there.
CREATE POLICY served_removes ON app_organizations FOR DELETE
    USING (served_organization_id = scope_organization());

-- A year. Whoever has a log already keeps it as long as before.
ALTER TABLE organizations ALTER COLUMN audit_retention_days SET DEFAULT 365;

-- As before, and no more than so many at a time: the first time there can be more than one statement
-- gets done, and it would begin again each time.
CREATE OR REPLACE FUNCTION purge_audit_log() RETURNS bigint LANGUAGE sql SECURITY DEFINER
    SET search_path = hallkeep, pg_temp
BEGIN ATOMIC
    WITH old AS (
        SELECT id FROM audit_log
        WHERE (organization_id = scope_organization()
                AND at < audit_kept_since(scope_organization()))
            OR (organization_id IS NULL AND scope_purpose() = 'upkeep'
                AND at < audit_kept_since(NULL))
        LIMIT 5000
    ), gone AS (
        DELETE FROM audit_log WHERE id IN (SELECT id FROM old) RETURNING 1
    )
    SELECT count(*) FROM gone;
END;

-- A key does no more than whoever made it may do at that moment. One that a person made has them in
-- `made_by_membership`. For one that an agent made with its own key, this is the person that key goes
-- back to, or nobody when that one was made at the machine.
ALTER TABLE keys ADD COLUMN goes_back_to uuid,
    ADD CHECK (goes_back_to IS NULL OR made_by_agent IS NOT NULL),
    ADD FOREIGN KEY (organization_id, goes_back_to) REFERENCES memberships (organization_id, id);
CREATE INDEX keys_of_maker ON keys (organization_id, coalesce(made_by_membership, goes_back_to));

-- Whom the keys that agents made before this go back to was not written down.
UPDATE keys SET ended_at = now() WHERE made_by_agent IS NOT NULL AND ended_at IS NULL;

-- Someone who comes back begins with nothing, so what they made before they left stays shut. The time is
-- that of the clock and not of the transaction, which can have waited for a key to be made.
ALTER TABLE memberships ADD COLUMN last_ended_at timestamptz;
UPDATE memberships SET last_ended_at = ended_at WHERE ended_at IS NOT NULL;
CREATE FUNCTION note_last_end() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.last_ended_at := clock_timestamp();
    RETURN NEW;
END
$$;
CREATE TRIGGER notes_last_end BEFORE UPDATE ON memberships
    FOR EACH ROW WHEN (OLD.ended_at IS NULL AND NEW.ended_at IS NOT NULL)
    EXECUTE FUNCTION note_last_end();
