-- Who set up an outside login, and who chose its client (refusal R74). Whoever runs the other server decides who comes in
-- by it, so the report on somebody who left names the logins that they set up. The log says it too, and is shortened.
--
-- The server is chosen as the login is added and never changes. As with the address of one by SAML (0078, 0079): neither
-- of the two ids is there when it was somebody at the machine itself, and the word is that of whoever said yes to an
-- agent, or otherwise of whoever its key goes back to. **Without the time it is not known who it was.** So the program says
-- a time whenever it says who, and the trigger makes it the one that it is: a version from before this, which still serves
-- while the database is updated, says none.
ALTER TABLE outside_logins
    ADD COLUMN set_up_at timestamptz,
    ADD COLUMN set_up_by_membership uuid,
    ADD COLUMN set_up_by_agent uuid,
    ADD COLUMN set_up_on_word_of uuid,
    ADD COLUMN client_set_at timestamptz,
    ADD COLUMN client_set_by_membership uuid,
    ADD COLUMN client_set_by_agent uuid,
    ADD COLUMN client_set_on_word_of uuid,
    ADD FOREIGN KEY (organization_id, set_up_by_membership) REFERENCES memberships (organization_id, id),
    ADD FOREIGN KEY (organization_id, set_up_by_agent) REFERENCES agents (organization_id, id),
    ADD FOREIGN KEY (organization_id, set_up_on_word_of) REFERENCES memberships (organization_id, id),
    ADD FOREIGN KEY (organization_id, client_set_by_membership) REFERENCES memberships (organization_id, id),
    ADD FOREIGN KEY (organization_id, client_set_by_agent) REFERENCES agents (organization_id, id),
    ADD FOREIGN KEY (organization_id, client_set_on_word_of) REFERENCES memberships (organization_id, id),
    ADD CHECK (set_up_by_membership IS NULL OR set_up_by_agent IS NULL),
    ADD CHECK (set_up_by_agent IS NOT NULL OR set_up_on_word_of IS NULL),
    ADD CHECK (set_up_at IS NOT NULL OR num_nonnulls(set_up_by_membership, set_up_by_agent) = 0),
    ADD CHECK (client_set_by_membership IS NULL OR client_set_by_agent IS NULL),
    ADD CHECK (client_set_by_agent IS NOT NULL OR client_set_on_word_of IS NULL),
    ADD CHECK (client_set_at IS NOT NULL OR num_nonnulls(client_set_by_membership, client_set_by_agent) = 0),
    ADD CHECK (client_id IS NOT NULL OR client_set_at IS NULL);
CREATE INDEX outside_logins_set_up_by_membership ON outside_logins (organization_id, set_up_by_membership);
CREATE INDEX outside_logins_set_up_by_agent ON outside_logins (organization_id, set_up_by_agent);
CREATE INDEX outside_logins_set_up_on_word_of ON outside_logins (organization_id, set_up_on_word_of);
CREATE INDEX outside_logins_client_set_by_membership ON outside_logins (organization_id, client_set_by_membership);
CREATE INDEX outside_logins_client_set_by_agent ON outside_logins (organization_id, client_set_by_agent);
CREATE INDEX outside_logins_client_set_on_word_of ON outside_logins (organization_id, client_set_on_word_of);

CREATE OR REPLACE FUNCTION outside_login_harmless() RETURNS text[] LANGUAGE sql IMMUTABLE
    RETURN ARRAY[
        -- What it is called on the button.
        'title',
        -- That it was tried says nothing else of it, nor by whom, nor what came.
        'tried_at', 'tried_by', 'tried_with', 'tried_name_is_address',
        -- It counts the harmless changes too.
        'version',
        -- Who set the address, and when: the address itself counts.
        'sign_in_set_at', 'sign_in_set_by_membership', 'sign_in_set_by_agent', 'sign_in_set_on_word_of',
        -- The same of the server and of the client.
        'set_up_at', 'set_up_by_membership', 'set_up_by_agent', 'set_up_on_word_of',
        'client_set_at', 'client_set_by_membership', 'client_set_by_agent', 'client_set_on_word_of',
        -- Nobody is known by what they are called there, nor by their address. But it is to be tried anew (0079).
        'address_in', 'name_in',
        -- That it was turned on counts by itself.
        'turned_on_at',
        -- It follows from the kind. And it is empty while a row is being written, which would look like a change.
        'by_saml'];

-- From before this, as far as the log still says it. Of the rest it stays not known, and the report says so. It changes
-- nothing that counts, so nobody is signed out by it.
ALTER TABLE outside_logins NO FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log NO FORCE ROW LEVEL SECURITY;
ALTER TABLE keys NO FORCE ROW LEVEL SECURITY;
ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY;
ALTER TABLE agents NO FORCE ROW LEVEL SECURITY;
WITH chosen AS (
SELECT DISTINCT ON (l.id, did.what) l.id, did.what, e.at, m.id AS member, a.id AS agent,
    CASE WHEN a.id IS NOT NULL THEN w.id END AS word
FROM outside_logins l
JOIN audit_log e ON e.organization_id = l.organization_id AND e.details -> 'login' ->> 'id' = l.id::text
    AND e.kind IN ('outside_login_added', 'outside_login_changed')
CROSS JOIN LATERAL (
    SELECT 'server' AS what WHERE e.kind = 'outside_login_added'
    UNION ALL
    SELECT 'client' WHERE l.client_id IS NOT NULL AND CASE e.kind
        WHEN 'outside_login_added' THEN e.details -> 'set_up' ->> 'client_id' IS NOT NULL
        ELSE EXISTS (SELECT FROM jsonb_array_elements(e.details -> 'changes') c WHERE c ->> 'field' = 'client_id') END
) did
LEFT JOIN memberships m ON e.actor = 'person' AND m.organization_id = l.organization_id AND m.id = e.actor_id
LEFT JOIN agents a ON e.actor = 'agent' AND a.organization_id = l.organization_id AND a.id = e.actor_id
LEFT JOIN keys k ON k.organization_id = l.organization_id AND k.id = e.key_id
LEFT JOIN LATERAL (SELECT y.actor_id FROM audit_log y WHERE y.organization_id = l.organization_id
    AND y.approval_id = e.approval_id AND y.kind = 'approval_answered' AND y.actor = 'person' LIMIT 1) yes ON true
LEFT JOIN memberships w ON w.organization_id = l.organization_id
    AND w.id = CASE WHEN e.approval_id IS NULL THEN coalesce(k.made_by_membership, k.goes_back_to) ELSE yes.actor_id END
WHERE e.actor IN ('operator', 'system') OR m.id IS NOT NULL OR a.id IS NOT NULL
ORDER BY l.id, did.what, e.at DESC, e.id DESC)
UPDATE outside_logins l SET set_up_at = s.at, set_up_by_membership = s.member, set_up_by_agent = s.agent,
    set_up_on_word_of = s.word, client_set_at = c.at, client_set_by_membership = c.member,
    client_set_by_agent = c.agent, client_set_on_word_of = c.word
FROM outside_logins one
LEFT JOIN chosen s ON s.id = one.id AND s.what = 'server'
LEFT JOIN chosen c ON c.id = one.id AND c.what = 'client'
WHERE one.id = l.id AND (s.id IS NOT NULL OR c.id IS NOT NULL);
ALTER TABLE agents FORCE ROW LEVEL SECURITY;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;
ALTER TABLE keys FORCE ROW LEVEL SECURITY;
ALTER TABLE audit_log FORCE ROW LEVEL SECURITY;
ALTER TABLE outside_logins FORCE ROW LEVEL SECURITY;

CREATE OR REPLACE FUNCTION outside_login_is_written() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    is_new CONSTANT boolean := TG_OP = 'INSERT';
BEGIN
    IF NOT is_new AND (NEW.kind <> OLD.kind
        OR OLD.issuer IS NOT NULL AND NEW.issuer IS DISTINCT FROM OLD.issuer) THEN
        RAISE EXCEPTION 'another server is another login' USING ERRCODE = 'restrict_violation';
    END IF;
    -- Nobody says another time than the one it is.
    IF is_new THEN
        NEW.set_up_at := CASE WHEN NEW.set_up_at IS NOT NULL THEN now() END;
    ELSIF (NEW.set_up_at, NEW.set_up_by_membership, NEW.set_up_by_agent, NEW.set_up_on_word_of)
        IS DISTINCT FROM (OLD.set_up_at, OLD.set_up_by_membership, OLD.set_up_by_agent, OLD.set_up_on_word_of) THEN
        RAISE EXCEPTION 'who set a login up never changes' USING ERRCODE = 'restrict_violation';
    END IF;
    IF is_new OR NEW.client_id IS DISTINCT FROM OLD.client_id THEN
        -- Who chose the one from before did not choose this one.
        IF NEW.client_id IS NOT NULL
            AND NEW.client_set_at IS DISTINCT FROM (CASE WHEN NOT is_new THEN OLD.client_set_at END) THEN
            NEW.client_set_at := now();
        ELSE
            NEW.client_set_at := NULL;
            NEW.client_set_by_membership := NULL;
            NEW.client_set_by_agent := NULL;
            NEW.client_set_on_word_of := NULL;
        END IF;
    ELSIF (NEW.client_set_at, NEW.client_set_by_membership, NEW.client_set_by_agent, NEW.client_set_on_word_of)
        IS DISTINCT FROM
        (OLD.client_set_at, OLD.client_set_by_membership, OLD.client_set_by_agent, OLD.client_set_on_word_of) THEN
        RAISE EXCEPTION 'who chose the client changes only with the client' USING ERRCODE = 'restrict_violation';
    END IF;
    IF is_new OR NEW.sign_in IS DISTINCT FROM OLD.sign_in THEN
        NEW.sign_in_set_at := CASE WHEN NEW.sign_in IS NOT NULL THEN now() END;
    ELSIF (NEW.sign_in_set_at, NEW.sign_in_set_by_membership, NEW.sign_in_set_by_agent, NEW.sign_in_set_on_word_of)
        IS DISTINCT FROM
        (OLD.sign_in_set_at, OLD.sign_in_set_by_membership, OLD.sign_in_set_by_agent, OLD.sign_in_set_on_word_of) THEN
        RAISE EXCEPTION 'who set the address changes only with the address' USING ERRCODE = 'restrict_violation';
    END IF;
    IF NEW.disabled_at IS NULL AND (is_new OR OLD.disabled_at IS NOT NULL) THEN
        NEW.turned_on_at := now();
    ELSE
        NEW.turned_on_at := CASE WHEN NOT is_new THEN OLD.turned_on_at END;
    END IF;
    RETURN NEW;
END
$$;
