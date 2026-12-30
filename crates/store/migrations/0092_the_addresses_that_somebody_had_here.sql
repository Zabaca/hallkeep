-- The addresses that somebody had in an organization before the one that stands there now (ticket 44, R58). An app's key
-- takes in nobody who was ended there, and the app can still know them by an earlier one that they never showed. The log
-- says it too, and is shortened. So it stands with the membership, for as long as that does or their name.
--
-- As they are compared, and NULL where there was none. Only the trigger writes it.
ALTER TABLE memberships ADD COLUMN earlier_addresses text[] COLLATE "C";

-- From before this, as far as the log still says it. Of a name that was taken out it says nothing.
ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log NO FORCE ROW LEVEL SECURITY;
UPDATE memberships m SET earlier_addresses = had.addresses
FROM (SELECT e.organization_id, e.details -> 'member' ->> 'id' AS id,
        array_agg(DISTINCT lower((change.said ->> 'from') COLLATE "C")) AS addresses
    FROM audit_log e
    CROSS JOIN jsonb_array_elements(e.details -> 'changes') AS change (said)
    WHERE e.kind = 'member_changed' AND change.said ->> 'field' = 'address' AND change.said ->> 'from' <> ''
    GROUP BY 1, 2) had
WHERE m.organization_id = had.organization_id AND m.id::text = had.id;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;

CREATE FUNCTION keep_earlier_addresses() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.earlier_addresses := OLD.earlier_addresses;
    IF NEW.name_removed_at IS DISTINCT FROM OLD.name_removed_at THEN
        -- Their address goes with their name, and those from before with it.
        NEW.earlier_addresses := NULL;
    ELSIF lower(NEW.address COLLATE "C") <> OLD.address_key AND OLD.address_key <> 'removed@invalid'
        AND OLD.address_key <> ALL (coalesce(OLD.earlier_addresses, '{}')) THEN
        NEW.earlier_addresses := coalesce(OLD.earlier_addresses, '{}') || OLD.address_key;
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER keeps_earlier_addresses BEFORE UPDATE ON memberships
    FOR EACH ROW EXECUTE FUNCTION keep_earlier_addresses();
-- Few have one. Behind the walls a list is not searched by an index of its own.
CREATE INDEX memberships_with_earlier_addresses ON memberships (organization_id) WHERE earlier_addresses IS NOT NULL;
