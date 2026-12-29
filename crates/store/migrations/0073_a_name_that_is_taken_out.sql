-- An owner takes out the name and the address of somebody who left long ago (ticket 34). Their ids stay, so
-- that what one person did and got still hangs together. Where they changed something for others, their name
-- stays until the log lets it go: that is what the log is for.

ALTER TABLE memberships ADD COLUMN name_removed_at timestamptz;

-- The log and the reports on those who left are never changed, but for this. The program has no right to
-- change either (src/rights.sql), so only the function below can, which runs with the rights of the owner of
-- the tables.
CREATE FUNCTION refuse_but_forgetting() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF hallkeep.scope_purpose() = 'forgetting' AND to_jsonb(NEW) - TG_ARGV[1:] = to_jsonb(OLD) - TG_ARGV[1:]
    THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION '%', TG_ARGV[0] USING ERRCODE = 'restrict_violation';
END
$$;
CREATE OR REPLACE TRIGGER never_changed BEFORE UPDATE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION refuse_but_forgetting('the audit log is not changed', 'actor_name', 'details');
CREATE OR REPLACE TRIGGER never_changed BEFORE UPDATE ON departures
    FOR EACH ROW EXECUTE FUNCTION refuse_but_forgetting('the report on somebody who left is not changed',
        'report');
CREATE POLICY forgetting_changes ON audit_log FOR UPDATE
    USING (scope_purpose() = 'forgetting' AND organization_id = scope_organization());
CREATE POLICY forgetting_changes ON departures FOR UPDATE
    USING (scope_purpose() = 'forgetting' AND organization_id = scope_organization());
DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['saml_person_ids', 'app_person_ids', 'known_elsewhere'] LOOP
        EXECUTE format('CREATE POLICY forgetting_removes ON hallkeep.%I FOR DELETE
            USING (hallkeep.scope_purpose() = ''forgetting''
                AND organization_id = hallkeep.scope_organization())', one);
    END LOOP;
END
$$;

-- What an entry or a report says, without what somebody is called: their name wherever it stands with one of
-- their ids, and their address wherever it stands alone. What stands there for an address has to be one, as the
-- columns want, at a domain that there never is. `set_by` and `by` say who did something for another,
-- and stay.
CREATE FUNCTION without_their_name(said jsonb, ids text[], addresses text[]) RETURNS jsonb
    LANGUAGE plpgsql IMMUTABLE STRICT PARALLEL SAFE AS $$
DECLARE
    becomes jsonb;
BEGIN
    CASE jsonb_typeof(said)
        WHEN 'object' THEN
            SELECT coalesce(jsonb_object_agg(key, CASE WHEN key IN ('set_by', 'by') THEN value
                    ELSE hallkeep.without_their_name(value, ids, addresses) END), '{}')
                INTO becomes FROM jsonb_each(said);
            IF said ->> 'id' = ANY (ids) AND said ? 'name' THEN
                becomes := jsonb_set(becomes, '{name}', '"somebody who left"');
            END IF;
            RETURN becomes;
        WHEN 'array' THEN
            SELECT coalesce(jsonb_agg(hallkeep.without_their_name(value, ids, addresses) ORDER BY place), '[]')
                INTO becomes FROM jsonb_array_elements(said) WITH ORDINALITY AS one (value, place);
            RETURN becomes;
        WHEN 'string' THEN
            IF lower((said #>> '{}') COLLATE "C") = ANY (addresses) THEN
                RETURN '"removed@invalid"';
            END IF;
            RETURN said;
        ELSE
            RETURN said;
    END CASE;
END
$$;

-- The one way to change the log and the reports, and it forgets what apps call them. It asks by itself whether the membership ended long enough
-- ago, since it can run with the rights of a superuser whom no policy holds, and it takes out names and
-- addresses and nothing else. It reads the address, so it runs before the membership loses it.
CREATE FUNCTION forget_in_the_log(organization uuid, membership uuid) RETURNS void
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = hallkeep, pg_temp AS $$
DECLARE
    gone record;
    ids text[];
    addresses text[];
    before text := coalesce(current_setting('hallkeep.system', true), '');
BEGIN
    IF organization IS DISTINCT FROM scope_organization() THEN
        RAISE EXCEPTION 'this is another organization' USING ERRCODE = 'restrict_violation';
    END IF;
    SELECT m.person_id, lower(m.address COLLATE "C") AS address, m.last_ended_at INTO gone FROM memberships m
        WHERE m.organization_id = organization AND m.id = membership AND m.ended_at IS NOT NULL
            AND m.last_ended_at < now() - interval '30 days';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'they have not left long enough ago' USING ERRCODE = 'restrict_violation';
    END IF;
    PERFORM set_config('hallkeep.system', 'forgetting', true);
    ids := ARRAY[membership::text, gone.person_id::text];
    -- The address that they have, and those that they had here before.
    SELECT array_agg(DISTINCT address) FILTER (WHERE address <> '') INTO addresses FROM (
        SELECT gone.address
        UNION ALL
        SELECT lower(one.value COLLATE "C")
        FROM audit_log e
        CROSS JOIN jsonb_array_elements(e.details -> 'changes') AS change (said)
        CROSS JOIN LATERAL (VALUES (change.said ->> 'from'), (change.said ->> 'to')) AS one (value)
        WHERE e.organization_id = organization AND e.kind = 'member_changed'
            AND e.details -> 'member' ->> 'id' = membership::text AND change.said ->> 'field' = 'address'
    ) AS had (address);
    addresses := coalesce(addresses, '{}');

    WITH about AS MATERIALIZED (
        SELECT entry_id AS id FROM audit_log_about
        WHERE organization_id = organization AND about IN (membership, gone.person_id)
    ), theirs AS (
        -- What names them, what they did on their own pages, and what was written about their address until
        -- they left, before they were anybody here.
        SELECT e.id, e.actor_name, e.details, e.id IN (SELECT id FROM about) AS names_them,
            e.person_id IS NOT DISTINCT FROM gone.person_id
                OR e.actor_id IS NOT DISTINCT FROM membership
                    AND e.details -> 'member' ->> 'id' IS NOT DISTINCT FROM membership::text AS is_their_own
        FROM audit_log e
        WHERE e.organization_id = organization
            AND (e.id IN (SELECT id FROM about) OR e.person_id = gone.person_id
                OR e.at <= gone.last_ended_at AND EXISTS (SELECT FROM unnest(addresses) AS a (address)
                    WHERE strpos(lower(e.details::text COLLATE "C"), a.address) > 0))
    ), without AS (
        SELECT id, CASE WHEN is_their_own AND actor_name IS NOT NULL THEN 'somebody who left'
                ELSE actor_name END AS actor_name,
            without_their_name(details, ids, addresses) AS details,
            -- What a change of them says in text, and what an app calls them.
            names_them AND details -> 'member' ->> 'id' IS NOT DISTINCT FROM membership::text AS is_of_them
        FROM theirs
    ), bare AS (
        SELECT id, actor_name, CASE WHEN is_of_them THEN
                details
                || CASE WHEN jsonb_typeof(details -> 'changes') = 'array' THEN jsonb_build_object('changes',
                    (SELECT coalesce(jsonb_agg(change || '{"from": "", "to": ""}' ORDER BY place), '[]')
                        FROM jsonb_array_elements(details -> 'changes') WITH ORDINALITY AS c (change, place)))
                    ELSE '{}' END
                || CASE WHEN details ? 'account' THEN '{"account": ""}'::jsonb ELSE '{}' END
                || CASE WHEN details ? 'saml_id' THEN '{"saml_id": ""}'::jsonb ELSE '{}' END
            ELSE details END AS details
        FROM without
    )
    UPDATE audit_log e SET actor_name = b.actor_name, details = b.details FROM bare b
    WHERE e.organization_id = organization AND e.id = b.id
        AND (e.actor_name IS DISTINCT FROM b.actor_name OR e.details IS DISTINCT FROM b.details);

    DELETE FROM saml_person_ids WHERE organization_id = organization AND membership_id = membership;
    DELETE FROM app_person_ids WHERE organization_id = organization AND person_id = gone.person_id;
    DELETE FROM known_elsewhere WHERE organization_id = organization AND membership_id = membership;

    UPDATE departures d SET report = without_their_name(d.report, ids, addresses)
    WHERE d.organization_id = organization
        AND (d.membership_id = membership OR strpos(d.report::text, membership::text) > 0
            OR d.at <= gone.last_ended_at AND EXISTS (SELECT FROM unnest(addresses) AS a (address)
                WHERE strpos(lower(d.report::text COLLATE "C"), a.address) > 0));
    PERFORM set_config('hallkeep.system', before, true);
END
$$;
