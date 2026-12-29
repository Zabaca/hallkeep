-- Whoever makes an app opens its login at Google or GitHub to the customers of that app (ticket 44, part 6, R60 and
-- ADR 0007). Each customer takes it by its own rules, which are its own to change.
--
-- The kind stands here too, and is the login's: of a server whose address somebody typed there is no row.
ALTER TABLE outside_logins ADD CONSTRAINT outside_logins_kind_key UNIQUE (organization_id, id, kind);
CREATE TABLE customer_logins (
    organization_id uuid NOT NULL,
    app_id uuid NOT NULL,
    login_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind IN ('google', 'github')),
    PRIMARY KEY (login_id, app_id),
    FOREIGN KEY (organization_id, app_id) REFERENCES apps (organization_id, id) ON DELETE CASCADE,
    FOREIGN KEY (organization_id, login_id, kind) REFERENCES outside_logins (organization_id, id, kind)
        ON DELETE CASCADE
);
CREATE INDEX customer_logins_app ON customer_logins (app_id);

ALTER TABLE customer_logins ENABLE ROW LEVEL SECURITY;
ALTER TABLE customer_logins FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON customer_logins FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization_reads ON customer_logins FOR SELECT USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON customer_logins FOR INSERT WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_removes ON customer_logins FOR DELETE USING (organization_id = scope_organization());
-- A customer and its people see that there is one, and that it stands, and nothing else of the login. Not whoever has
-- the app only opened to them: an app is opened to whom its maker likes, and nobody there agreed to more.
CREATE POLICY customer_reads ON customer_logins FOR SELECT USING (EXISTS (
    SELECT FROM app_organizations o WHERE o.app_id = customer_logins.app_id AND o.made_for_app
        AND (o.served_organization_id = scope_organization()
            OR o.served_organization_id IN (SELECT person_organizations()))));
CREATE POLICY customer_reads ON outside_editions FOR SELECT USING (EXISTS (
    SELECT FROM customer_logins c
    WHERE c.login_id = outside_editions.login_id AND c.organization_id = outside_editions.organization_id));
CREATE POLICY removal_reads ON customer_logins FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON customer_logins FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));

-- Which server says who somebody is to this customer by a login that another organization set up, or NULL where that
-- says nothing to it: the login was changed, turned off or closed since, or the customer is none of its app. It is
-- asked here alone, as outside_login_stands() is for an organization's own, which stays as it was.
CREATE FUNCTION taken_login_server(login uuid, as_it_was uuid, customer uuid) RETURNS text
    LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT c.kind FROM outside_editions e
    JOIN customer_logins c ON c.login_id = e.login_id AND c.organization_id = e.organization_id
    JOIN app_organizations o ON o.app_id = c.app_id AND o.served_organization_id = $3 AND o.made_for_app
    WHERE e.edition = $2 AND e.login_id = $1
    LIMIT 1;
END;

-- A proof by such a login names the server. An earlier version asks outside_login_stands() of it and hears no.
ALTER TABLE session_proofs ADD COLUMN taken_from text CHECK (taken_from IN ('google', 'github'));
ALTER POLICY person_creates ON session_proofs WITH CHECK (
    person_id = scope_person()
    AND (organization_id IS NULL OR (organization_id IN (SELECT person_organizations())
        AND CASE WHEN taken_from IS NULL
            THEN outside_login_stands(outside_login_id, outside_edition, organization_id)
            ELSE taken_login_server(outside_login_id, outside_edition, organization_id) = taken_from END)));

-- An account there that signs somebody in at the customers. It is known for the login: one account is one person,
-- whichever customer they connected it at, and no customer reads the row, nor whoever set the login up. An address is
-- not kept: it would be nobody's to take out.
CREATE TABLE taken_accounts (
    id uuid PRIMARY KEY,
    -- Where they connected it, which is told in that one's log.
    organization_id uuid NOT NULL,
    person_id uuid NOT NULL,
    login_id uuid NOT NULL REFERENCES outside_logins ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('google', 'github')),
    subject text NOT NULL CHECK (octet_length(subject) BETWEEN 1 AND 255),
    connected_at timestamptz NOT NULL,
    last_used_at timestamptz,
    -- They took it off. It lets nobody in, and stays theirs, so that nobody comes as somebody new by it.
    is_off boolean NOT NULL DEFAULT false,
    CONSTRAINT taken_accounts_account_key UNIQUE (login_id, subject),
    FOREIGN KEY (organization_id, person_id) REFERENCES memberships (organization_id, person_id) ON DELETE CASCADE
);
CREATE INDEX taken_accounts_person ON taken_accounts (person_id);
CREATE INDEX taken_accounts_place ON taken_accounts (organization_id, person_id);

ALTER TABLE taken_accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE taken_accounts FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON taken_accounts FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY find_person ON taken_accounts FOR SELECT USING (scope_purpose() = 'find_person');
CREATE POLICY person_reads ON taken_accounts FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_creates ON taken_accounts FOR INSERT WITH CHECK (person_id = scope_person()
    AND EXISTS (SELECT FROM outside_editions e WHERE e.login_id = taken_accounts.login_id
        AND taken_login_server(e.login_id, e.edition, taken_accounts.organization_id) = taken_accounts.kind));
-- They see the edition of a login that is on where a customer of theirs is one of its app.
CREATE POLICY person_changes ON taken_accounts FOR UPDATE USING (person_id = scope_person())
    WITH CHECK (person_id = scope_person()
        AND (is_off OR EXISTS (SELECT FROM outside_editions e WHERE e.login_id = taken_accounts.login_id)));
CREATE POLICY removal_reads ON taken_accounts FOR SELECT
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
CREATE POLICY removal_removes ON taken_accounts FOR DELETE
    USING (scope_purpose() = 'removal' AND is_to_be_removed(organization_id));
