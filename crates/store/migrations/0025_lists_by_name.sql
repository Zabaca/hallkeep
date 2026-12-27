-- What a name is sorted by, in the same way on every server: without regard to capitals, and with a letter
-- that has a mark beside the one without. The rules of a language would sort better for whoever speaks it,
-- and differ from one server to the next, and from one version of its libraries to the next, which breaks an
-- index. The database's own tables of Unicode do not.
CREATE FUNCTION name_key(name text) RETURNS text LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN replace(replace(translate(
        regexp_replace(normalize(casefold(name COLLATE "pg_unicode_fast"), NFKD) COLLATE "C",
            '[\u0300-\u036f]', '', 'g'),
        U&'\00F8\0142\0111\0131', 'oldi'), U&'\00E6', 'ae'), U&'\0153', 'oe');

-- In columns, as `address_key` is: behind the walls an index is read only for a plain comparison.
ALTER TABLE memberships ADD COLUMN name_key text COLLATE "C" NOT NULL
    GENERATED ALWAYS AS (name_key(name)) STORED;
CREATE INDEX memberships_by_name ON memberships (organization_id, name_key, address_key, id);
-- Somebody without a name stands where their address does.
ALTER TABLE invitations ADD COLUMN name_key text COLLATE "C" NOT NULL
    GENERATED ALWAYS AS (name_key(coalesce(name, address))) STORED;
