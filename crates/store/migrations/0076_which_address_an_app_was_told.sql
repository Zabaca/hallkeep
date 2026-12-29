-- Which addresses each app was told of somebody (ticket 33). An account in it that has one of them can be theirs, and
-- the app goes by it for as long as it likes: also when they show another one since, when the app was turned off and on,
-- and when the log of their sign-ins is gone. So it is kept apart from the log, until the organization that they came
-- through is removed for good, or the app is.
--
-- By what an address is found. It is no secret, as with a name by SAML (0044), and holds up nobody who has a copy of the
-- database: the app is known, so they try addresses until one fits, half a million at once. It keeps an address that
-- somebody has taken out since from being read here at a glance, and does not show that two apps know the same one. It is
-- there until the organization is removed for good. `address` is as `core` compares it.
CREATE FUNCTION told_address(app uuid, address text) RETURNS sha256
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN pg_catalog.sha256(uuid_send(app) || convert_to(address, 'UTF8'));

CREATE TABLE told_addresses (
    organization_id uuid NOT NULL REFERENCES organizations,
    membership_id uuid NOT NULL,
    person_id uuid NOT NULL,
    -- No foreign key, as in `app_person_ids`: a big app has many, and the upkeep takes them out a while after it is removed.
    app_id uuid NOT NULL,
    address sha256 NOT NULL,
    since timestamptz NOT NULL DEFAULT now(),
    -- The person first: an app can have been told of everybody, and each request behind a proxy asks for one of them.
    PRIMARY KEY (person_id, app_id, address, organization_id),
    -- With the person. No version removes one but with the organization.
    FOREIGN KEY (organization_id, membership_id, person_id)
        REFERENCES memberships (organization_id, id, person_id) ON DELETE CASCADE
);
CREATE INDEX told_addresses_of_app ON told_addresses (app_id, address);
CREATE INDEX told_addresses_of_membership ON told_addresses (organization_id, membership_id);

ALTER TABLE told_addresses ENABLE ROW LEVEL SECURITY;
ALTER TABLE told_addresses FORCE ROW LEVEL SECURITY;
CREATE TRIGGER permanent BEFORE UPDATE ON told_addresses FOR EACH ROW
    EXECUTE FUNCTION refuse('what an app was told stays told');
-- Whoever signs in writes it, and sees whether it is there. No organization reads it, its own admins neither: it says
-- which addresses its people have shown.
CREATE POLICY person_creates ON told_addresses FOR INSERT WITH CHECK (
    person_id = scope_person() AND organization_id IN (SELECT person_organizations())
    AND membership_id IN (SELECT person_memberships()));
CREATE POLICY person_reads ON told_addresses FOR SELECT USING (person_id = scope_person());
-- For the one question whether somebody still uses an account, which finds them by an address in it.
CREATE POLICY find_person ON told_addresses FOR SELECT USING (scope_purpose() = 'find_person');
CREATE POLICY upkeep_reads ON told_addresses FOR SELECT
    USING (scope_purpose() = 'upkeep' AND app_id IN (SELECT app_id FROM removed_apps));
CREATE POLICY upkeep_removes ON told_addresses FOR DELETE
    USING (scope_purpose() = 'upkeep' AND app_id IN (SELECT app_id FROM removed_apps));
CREATE POLICY removal_reads ON told_addresses FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON told_addresses FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));

-- The account that Hallkeep had the app make for them, by the app's own id, and from when on it can be there. What the app
-- was told of somebody who had their address before that says nothing of this one. An address that was somebody else's in
-- between, or became theirs after it, can have led that one to it.
ALTER TABLE app_accounts ADD COLUMN made_id text COLLATE "C", ADD COLUMN made_at timestamptz,
    ADD CONSTRAINT app_accounts_made CHECK ((made_id IS NULL) = (made_at IS NULL));

-- When they opened it last says nothing any more of what the app was told.
DROP POLICY still_has ON last_opened;

-- What was told before this. The log says that an address was told, and not which one. So whoever has opened an app is
-- taken to have told it the address that they show today, as it was judged until now, and the id that it knows them by
-- from before, where that is one. What is no address is never asked for.
ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY;
ALTER TABLE person_emails NO FORCE ROW LEVEL SECURITY;
ALTER TABLE admissions NO FORCE ROW LEVEL SECURITY;
ALTER TABLE last_opened NO FORCE ROW LEVEL SECURITY;
ALTER TABLE app_person_ids NO FORCE ROW LEVEL SECURITY;
ALTER TABLE saml_person_ids NO FORCE ROW LEVEL SECURITY;
ALTER TABLE told_addresses NO FORCE ROW LEVEL SECURITY;
INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address)
SELECT m.organization_id, m.id, m.person_id, o.app_id, told_address(o.app_id, told.address)
FROM (SELECT organization_id, membership_id, app_id FROM admissions
        UNION SELECT organization_id, membership_id, app_id FROM last_opened) o
    JOIN memberships m ON m.organization_id = o.organization_id AND m.id = o.membership_id
    CROSS JOIN LATERAL (
        SELECT m.address_key AS address FROM person_emails e WHERE m.address_said
            AND e.person_id = m.person_id AND e.verified_at IS NOT NULL AND e.address_key = m.address_key
        UNION SELECT lower(i.called) FROM app_person_ids i
            WHERE i.app_id = o.app_id AND i.person_id = m.person_id AND i.called LIKE '%@%'
        UNION SELECT lower(i.called COLLATE "C") FROM saml_person_ids i
            WHERE i.app_id = o.app_id AND i.membership_id = m.id AND i.called LIKE '%@%') told
ON CONFLICT DO NOTHING;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;
ALTER TABLE person_emails FORCE ROW LEVEL SECURITY;
ALTER TABLE admissions FORCE ROW LEVEL SECURITY;
ALTER TABLE last_opened FORCE ROW LEVEL SECURITY;
ALTER TABLE app_person_ids FORCE ROW LEVEL SECURITY;
ALTER TABLE saml_person_ids FORCE ROW LEVEL SECURITY;
ALTER TABLE told_addresses FORCE ROW LEVEL SECURITY;
