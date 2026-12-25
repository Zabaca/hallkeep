-- A proxy is known by its key. Where it asks from narrows that further, and is never enough: the host
-- by which a front check is found can be one that a visitor chose, so another organization's front
-- check could be asked about through a proxy that is not its own.
ALTER TABLE front_checks DROP CONSTRAINT front_checks_check;
ALTER TABLE front_checks ALTER COLUMN proxy_key_hash SET NOT NULL;

-- A cookie from before is over, also when the app comes back to a host that it had.
ALTER TABLE front_checks ADD COLUMN host_since timestamptz NOT NULL DEFAULT now();
