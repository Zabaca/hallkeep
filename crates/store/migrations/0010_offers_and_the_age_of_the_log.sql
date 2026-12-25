-- What ticket 14 found missing: how an offer is pointed at, what the two sides of an opened app are
-- called for each other, and the audit log going by itself when its time is over.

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
