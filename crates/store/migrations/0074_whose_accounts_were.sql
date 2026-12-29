-- Whose an account in an app was the last time that the app was connected (ticket 33). All of `app_accounts` goes with
-- the connection, and by nothing else would it be known, once the app is connected anew, that an account which looks
-- like one person's by now was another's. It goes to them only after a yes that names both.
--
-- There are ids in it and nothing more: no address, and no name.
CREATE TABLE accounts_once_known (
    organization_id uuid NOT NULL REFERENCES organizations,
    app_id uuid NOT NULL,
    -- The app's own id for it. At another host it can be another account, and then a person is asked once too often.
    account_id text COLLATE "C" NOT NULL CHECK (octet_length(account_id) BETWEEN 1 AND 255),
    membership_id uuid NOT NULL,
    PRIMARY KEY (organization_id, app_id, account_id),
    -- With the app, and not with its connection.
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
CREATE INDEX accounts_once_known_of_membership ON accounts_once_known (organization_id, membership_id);

ALTER TABLE accounts_once_known ENABLE ROW LEVEL SECURITY;
ALTER TABLE accounts_once_known FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON accounts_once_known FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization ON accounts_once_known USING (organization_id = scope_organization());
CREATE POLICY removal_reads ON accounts_once_known FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON accounts_once_known FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));

-- An account in an app stays while its person has the app in any way (src/settling.rs). An organization that has ended
-- can be brought back and an account that was deleted cannot, so it counts until it is removed. This purpose is set
-- together with one person, who finds their own memberships by it, and through these how they have an app, as they find
-- all else (0001). What it is asked for says yes or no, and never which.
CREATE POLICY still_has ON memberships FOR SELECT
    USING (scope_purpose() = 'still_has' AND person_id = scope_person());
-- And whether they have opened the app, by which it was told their address. The log of an organization that has ended
-- is there until it is removed, and what let them in is not.
CREATE POLICY still_has ON last_opened FOR SELECT
    USING (scope_purpose() = 'still_has' AND membership_id IN (SELECT person_memberships()));
