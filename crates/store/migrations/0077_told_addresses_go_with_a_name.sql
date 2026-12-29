-- Taking a name out also forgets which addresses apps were told of them through this organization (ticket 34). The
-- function is that of 0073 with this added at its end.

-- Removed only for somebody who left long ago, in the organization that forgets. Nothing new reads them.
CREATE POLICY forgetting_removes ON told_addresses FOR DELETE USING (
    scope_purpose() = 'forgetting' AND organization_id = scope_organization()
    AND membership_id IN (SELECT id FROM memberships
        WHERE ended_at IS NOT NULL AND last_ended_at < now() - interval '30 days'));

CREATE OR REPLACE FUNCTION forget_in_the_log(organization uuid, membership uuid) RETURNS void
    LANGUAGE plpgsql SECURITY DEFINER SET search_path = hallkeep, pg_temp AS $$
DECLARE
    gone record;
    ids text[];
    addresses text[];
    accepted text[];
    since uuid[];
    invited text[];
    agreed uuid[];
    before text := coalesce(current_setting('hallkeep.system', true), '');
    person_before text := coalesce(current_setting('hallkeep.person', true), '');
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
        FROM audit_log_about a
        JOIN audit_log e ON e.organization_id = a.organization_id AND e.id = a.entry_id
        CROSS JOIN jsonb_array_elements(e.details -> 'changes') AS change (said)
        CROSS JOIN LATERAL (VALUES (change.said ->> 'from'), (change.said ->> 'to')) AS one (value)
        WHERE a.organization_id = organization AND a.about = membership AND e.kind = 'member_changed'
            AND e.details -> 'member' ->> 'id' = membership::text AND change.said ->> 'field' = 'address'
    ) AS had (address);
    addresses := coalesce(addresses, '{}');
    -- The invitations that made them a member here, or brought them back.
    SELECT coalesce(array_agg(e.details ->> 'invitation'), '{}') INTO accepted FROM audit_log_about a
        JOIN audit_log e ON e.organization_id = a.organization_id AND e.id = a.entry_id
        WHERE a.organization_id = organization AND a.about = membership AND e.kind = 'invitation_accepted'
            AND e.details -> 'member' ->> 'id' = membership::text;
    -- An agent asked to invite them, and a person said yes: that is found by the invitation that came of it.
    SELECT coalesce(array_agg(e.approval_id), '{}') INTO agreed FROM audit_log e
        WHERE e.organization_id = organization AND e.kind = 'invitation_made' AND e.approval_id IS NOT NULL
            AND e.details ->> 'invitation' = ANY (accepted);
    -- What was written after they left about inviting that address, or asking to: they were asked back, and
    -- did not come. Not where somebody else has the address now.
    SELECT coalesce(array_agg(e.id), '{}'), accepted || coalesce(array_agg(e.details ->> 'invitation')
            FILTER (WHERE e.details ? 'invitation'), '{}')
        INTO since, invited FROM audit_log e
        WHERE e.organization_id = organization
            AND e.kind IN ('invitation_made', 'invitation_ended', 'approval_asked', 'approval_answered')
            AND e.at > gone.last_ended_at AND NOT e.details ? 'member'
            AND lower((e.details ->> 'address') COLLATE "C") = gone.address
            AND NOT EXISTS (SELECT FROM memberships o WHERE o.organization_id = organization
                AND o.id <> membership AND lower(o.address COLLATE "C") = gone.address)
            AND NOT EXISTS (SELECT FROM audit_log o WHERE o.organization_id = organization
                AND o.kind = 'invitation_accepted' AND o.details ->> 'invitation' = e.details ->> 'invitation');

    WITH about AS MATERIALIZED (
        SELECT entry_id AS id FROM audit_log_about
        WHERE organization_id = organization AND about IN (membership, gone.person_id)
    ), found AS MATERIALIZED (
        SELECT id FROM about
        UNION SELECT e.id FROM audit_log e WHERE e.organization_id = organization AND e.actor_id = membership
        UNION SELECT e.id FROM audit_log e
            WHERE e.organization_id = organization AND e.kind IN ('invitation_made', 'invitation_ended')
                AND e.details ->> 'invitation' = ANY (accepted)
        UNION SELECT unnest(since)
        UNION SELECT entry_id FROM audit_log_about WHERE organization_id = organization AND about = ANY (agreed)
    ), theirs AS (
        -- What names them, what they did, and the invitations that are theirs.
        SELECT e.id, e.actor_name, e.details, e.id IN (SELECT id FROM about) AS names_them,
            e.person_id IS NOT DISTINCT FROM gone.person_id
                OR e.details -> 'member' ->> 'id' IS NOT DISTINCT FROM membership::text
                OR coalesce(e.details ->> 'invitation' = ANY (accepted), false)
                OR coalesce(e.details ->> 'approval' = ANY (agreed::text[]), false)
                OR e.id = ANY (since) AS has_their_address,
            e.person_id IS NOT DISTINCT FROM gone.person_id
                -- An app's wrong request on their way into it names them as who did it, and nobody else.
                OR e.actor_id IS NOT DISTINCT FROM membership
                    AND (e.details -> 'member' ->> 'id' IS NOT DISTINCT FROM membership::text
                        OR e.kind = 'app_request_refused') AS is_their_own
        FROM audit_log e
        WHERE e.organization_id = organization AND e.id IN (SELECT id FROM found)
    ), without AS (
        SELECT id, CASE WHEN is_their_own AND actor_name IS NOT NULL THEN 'somebody who left'
                ELSE actor_name END AS actor_name,
            without_their_name(details, ids, CASE WHEN has_their_address THEN addresses ELSE '{}' END,
                details -> 'member' ->> 'id' IS NOT DISTINCT FROM membership::text, invited) AS details,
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

    UPDATE departures d SET report = without_their_name(d.report, ids,
        CASE WHEN d.membership_id = membership THEN addresses ELSE '{}' END, d.membership_id = membership, invited)
    WHERE d.organization_id = organization
        AND (d.membership_id = membership OR strpos(d.report::text, membership::text) > 0
            OR EXISTS (SELECT FROM unnest(invited) AS i (id) WHERE strpos(d.report::text, i.id) > 0));
    -- Which addresses the apps were told of them through this organization. What is kept of each can be guessed, so
    -- it goes too. No policy lets anybody read it for this: a row is seen as the person's own, and only theirs.
    PERFORM set_config('hallkeep.person', gone.person_id::text, true);
    -- Where they still belong elsewhere, an account that has the address can be the one that they use, and nothing else
    -- says so. It is kept there from now on, and goes with their name or with the organization there.
    INSERT INTO told_addresses (organization_id, membership_id, person_id, app_id, address, since)
        SELECT m.organization_id, m.id, m.person_id, t.app_id, t.address, t.since
        FROM told_addresses t JOIN memberships m ON m.person_id = t.person_id AND m.ended_at IS NULL
        WHERE t.person_id = gone.person_id AND t.organization_id = organization AND t.membership_id = membership
        ON CONFLICT DO NOTHING;
    DELETE FROM told_addresses t WHERE t.person_id = gone.person_id AND t.organization_id = organization
        AND t.membership_id = membership;
    PERFORM set_config('hallkeep.person', person_before, true);
    PERFORM set_config('hallkeep.system', before, true);
END
$$;
