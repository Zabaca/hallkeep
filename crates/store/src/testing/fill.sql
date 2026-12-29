-- Puts many more rows into every table, each like one that the fixture has, but for what has to differ.
-- The tests of what strangers ask use it, see src/strangers.rs.
CREATE PROCEDURE public.fill(many int) LANGUAGE plpgsql AS $$
DECLARE t text; cols text; vals text;
BEGIN
    SET LOCAL session_replication_role = replica;
    SET LOCAL search_path = hallkeep, public;
    FOR t IN SELECT tablename FROM pg_tables WHERE schemaname = 'hallkeep'
        -- There is one installation, a file manages only so much, and an organization has two keys for SAML
        -- at most.
        AND tablename NOT IN ('issuers', 'key_ring_checks', 'signing_keys', '_sqlx_migrations', 'managed',
            'saml_keys')
    LOOP
        SELECT string_agg(quote_ident(a.attname), ', '), string_agg(
            -- Whose a row is stays as it is, unless nothing else tells it from the others.
            CASE WHEN a.attname IN ('kind', 'tried', 'place') OR a.attname IN ('organization_id', 'person_id')
                    AND t NOT IN ('memberships', 'person_emails', 'subjects')
                    AND NOT i.alone
                    OR a.attname = 'organization_id' AND t = 'memberships' OR NOT i.is_unique
                THEN quote_ident(a.attname)
                ELSE format('CASE WHEN %I IS NULL THEN NULL ELSE %s END', a.attname, CASE b.typname
                    WHEN 'uuid' THEN 'uuidv7()'
                    WHEN 'int2' THEN quote_ident(a.attname)
                    WHEN 'int4' THEN quote_ident(a.attname)
                    WHEN 'bool' THEN quote_ident(a.attname)
                    WHEN 'bytea' THEN 'pg_catalog.sha256(uuidv7()::text::bytea)'
                    ELSE format('left(''x'' || n || ''-'' || %I, 40)', a.attname) END)
            END, ', ')
        INTO cols, vals
        FROM pg_attribute a JOIN pg_type y ON y.oid = a.atttypid
            JOIN pg_type b ON b.oid = CASE y.typtype WHEN 'd' THEN y.typbasetype ELSE y.oid END
            CROSS JOIN LATERAL (SELECT count(*) > 0 OR a.attname = 'address' AND t = 'person_emails'
                    OR a.attname = 'name_there' AS is_unique,
                coalesce(bool_or(array_length(x.indkey::int2[], 1) = 1), false) AS alone
                FROM pg_index x WHERE x.indrelid = a.attrelid AND x.indisunique
                    AND a.attnum = ANY (x.indkey)) i
        WHERE a.attrelid = format('hallkeep.%I', t)::regclass AND a.attnum > 0
            AND NOT a.attisdropped AND a.attgenerated = '' AND a.attidentity = '';
        EXECUTE format('INSERT INTO %I (%s) SELECT %s FROM (SELECT * FROM %I %s LIMIT 1) one,
            generate_series(1, %s) n %s', t, cols, vals, t,
            -- Those inside Hallkeep have the names that they have.
            CASE t WHEN 'roles' THEN 'WHERE app_id IS NOT NULL' END, many,
            -- Postgres takes no such words where a constraint is looked at as the statement ends.
            CASE WHEN NOT EXISTS (SELECT FROM pg_constraint c
                    WHERE c.conrelid = format('hallkeep.%I', t)::regclass AND c.condeferrable)
                THEN 'ON CONFLICT DO NOTHING' END);
    END LOOP;
END $$;
