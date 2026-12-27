-- Agents that a person lets in at a page, in place of a key that someone copies (ticket 17). What they
-- hold are tokens that stand for the agent's key, and it ends with them.

CREATE TABLE agent_sign_ins (
    organization_id uuid NOT NULL REFERENCES organizations,
    key_id uuid NOT NULL,
    -- Who the program says it is: the address of what it says about itself.
    client_id text NOT NULL CHECK (octet_length(client_id) BETWEEN 1 AND 2000),
    redirect_address text NOT NULL CHECK (octet_length(redirect_address) BETWEEN 1 AND 2000),
    code_challenge text NOT NULL CHECK (octet_length(code_challenge) = 43),
    created_at timestamptz NOT NULL DEFAULT now(),
    code sha256 NOT NULL UNIQUE,
    code_ends_at timestamptz NOT NULL,
    code_used_at timestamptz,
    access sha256 UNIQUE,
    access_ends_at timestamptz,
    refresh sha256 UNIQUE,
    -- The one before, which was exchanged at that moment. The next is made of it and the salt, so that a
    -- program that lost the answer gets the same one again. The salt goes after half a minute, since
    -- whoever has it and the token before has the next.
    refresh_before sha256 UNIQUE,
    refreshed_at timestamptz,
    salt bytea CHECK (octet_length(salt) = 32),
    PRIMARY KEY (organization_id, key_id),
    CHECK ((access IS NULL) = (code_used_at IS NULL)),
    CHECK ((access IS NULL) = (access_ends_at IS NULL)),
    CHECK ((access IS NULL) = (refresh IS NULL)),
    CHECK ((refresh_before IS NULL) = (refreshed_at IS NULL)),
    FOREIGN KEY (organization_id, key_id) REFERENCES keys (organization_id, id)
);
CREATE INDEX agent_sign_ins_salted ON agent_sign_ins (refreshed_at) WHERE salt IS NOT NULL;

ALTER TABLE agent_sign_ins ENABLE ROW LEVEL SECURITY;
ALTER TABLE agent_sign_ins FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON agent_sign_ins FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization_reads ON agent_sign_ins FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON agent_sign_ins FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_changes ON agent_sign_ins FOR UPDATE
    USING (organization_id = scope_organization());
CREATE POLICY find_key ON agent_sign_ins FOR SELECT USING (scope_purpose() = 'find_key');
CREATE POLICY upkeep_reads ON agent_sign_ins FOR SELECT
    USING (scope_purpose() = 'upkeep' AND refreshed_at IS NOT NULL);
CREATE POLICY upkeep_changes ON agent_sign_ins FOR UPDATE
    USING (scope_purpose() = 'upkeep' AND salt IS NOT NULL)
    WITH CHECK (scope_purpose() = 'upkeep' AND salt IS NULL);

-- What was asked for can have been done by somebody else before anybody answered. The entry of the audit log says
-- who that was, for as long as it is kept.
ALTER TABLE approvals
    ADD COLUMN done_already boolean NOT NULL DEFAULT false,
    ADD COLUMN done_by_entry uuid,
    ADD CHECK (outdated_at IS NOT NULL OR NOT done_already),
    ADD CHECK (done_already OR done_by_entry IS NULL);

-- A plan for a change for once, which is no file's: `file` says nothing then.
ALTER TABLE plans ADD COLUMN once boolean NOT NULL DEFAULT false;

-- A name as somebody reads it, so that two that look the same are the same: in one form where a letter can be
-- written in two, without what nobody sees, with one space between two words, without capitals, and with the
-- plain letter in the place of one of another alphabet that is drawn like it. Those are the letters of `ALIKE` in
-- `core`'s `address.rs`, as small ones; a test in `people.rs` holds the two together.
CREATE FUNCTION as_read(name text) RETURNS text LANGUAGE sql IMMUTABLE PARALLEL SAFE
    SET search_path = pg_catalog AS $$
    SELECT replace(replace(translate(lower(btrim(regexp_replace(regexp_replace(normalize(name, NFKC),
        '[\u00ad\u0307\u034f\u061c\u180b-\u180f\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufe00-\ufe0f\ufeff]', '', 'g'),
        '\s+', ' ', 'g'))),
        'асԁеһіјӏкорԛѕѵԝхуѡвнмтαγικνορυχωβεζημτɑɡı',
        'acdehijlkopqsvwxywbhmtayikvopuxwbezhmtagi'), 'ß', 'ss'), 'ς', 'σ')
$$;
