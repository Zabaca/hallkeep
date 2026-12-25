-- A proxy is known by its key. Where it asks from narrows that further, and is never enough: the host
-- by which a front check is found can be one that a visitor chose, so another organization's front
-- check could be asked about through a proxy that is not its own.
ALTER TABLE front_checks DROP CONSTRAINT front_checks_check;
-- The walls hide the rows from a SELECT here, and not from this.
DO $$
BEGIN
    ALTER TABLE front_checks ALTER COLUMN proxy_key_hash SET NOT NULL;
EXCEPTION WHEN not_null_violation THEN
    RAISE EXCEPTION 'a front check has no key for its proxy, and each needs one now. Run this as a superuser of the database: DELETE FROM hallkeep.front_checks WHERE proxy_key_hash IS NULL. Then start Hallkeep again, and make those front checks again with "hallkeep front-check add", which prints the key. Their apps stay closed until then'
        USING ERRCODE = 'not_null_violation';
END
$$;

-- A cookie from before is over, also when the app comes back to a host that it had.
ALTER TABLE front_checks ADD COLUMN host_since timestamptz NOT NULL DEFAULT now();
