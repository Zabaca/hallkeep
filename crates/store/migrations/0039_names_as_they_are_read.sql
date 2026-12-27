-- A name as somebody reads it: two that look the same are the same here. It is what the lists sort by, without
-- capitals and marks (`name_key`), and before that without what nobody sees and with one space between two words,
-- and after it with the plain letter in the place of one of another alphabet that is drawn like it. Those are the
-- letters of `ALIKE` in `core`'s `address.rs`, as small ones, and what nobody sees is `is_unseen` there. A test in
-- `people.rs` holds them together. Whatever compares two names does it by this, and by nothing else.
CREATE FUNCTION as_read(name text) RETURNS text LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN translate(name_key(btrim(regexp_replace(regexp_replace(name COLLATE "C",
        '[\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b-\u200f\u202a-\u202e\u2060-\u206f\u2800\u3164\ue000-\uf8ff\ufe00-\ufe0f\ufeff\uffa0\ufff0-\ufffb\U0001bca0-\U0001bca3\U0001d173-\U0001d17a\U000e0000-\U000e0fff\U000f0000-\U0010ffff]',
        '', 'g'),
        '[\u0001-\u0020\u007f-\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+', ' ', 'g'))),
        'асԁеһіјӏкорԛѕѵԝхуѡвнмтαγικνορυχωβεζημτɑɡ',
        'acdehijlkopqsvwxywbhmtayikvopuxwbezhmtag');

-- The same with the organization before it, since names are only compared inside one.
CREATE FUNCTION name_here(organization uuid, name text) RETURNS text LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
    RETURN organization::text || ' ' || as_read(name);

-- Kept beside the name, since behind the walls an index is read only for a plain comparison. The organization is
-- inside it and no column of the index: with old counts Postgres takes any index that has that column for a look
-- by `id`, and reads everybody (0030 took one away for it).
-- A column that the database makes by itself would have the table written anew, and whoever signs in at that
-- moment would be told that they have no access. So a trigger fills it, whoever writes the name.
ALTER TABLE memberships ADD COLUMN name_here text COLLATE "C";
CREATE FUNCTION note_name_here() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.name_here := hallkeep.name_here(NEW.organization_id, NEW.name);
    RETURN NEW;
END
$$;
CREATE TRIGGER name_is_read BEFORE INSERT OR UPDATE OF name, name_here, organization_id ON memberships
    FOR EACH ROW EXECUTE FUNCTION note_name_here();
ALTER TABLE memberships ENABLE ALWAYS TRIGGER name_is_read;

ALTER TABLE memberships NO FORCE ROW LEVEL SECURITY;
UPDATE memberships SET name_here = NULL;
ALTER TABLE memberships FORCE ROW LEVEL SECURITY;
ALTER TABLE memberships ALTER COLUMN name_here SET NOT NULL;
CREATE INDEX memberships_by_name_here ON memberships (name_here);
