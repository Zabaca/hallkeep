-- An app that could not be told of one sign-in and was told of a later one can still have them in the first: what
-- it is told names one sign-in. So what it missed counts whatever it was told since, and as long as the log is
-- kept. For whoever left and came back it counts only when it began since then: the report on the time before
-- has the others.
ALTER TABLE last_told ADD COLUMN not_told_began_at timestamptz;

-- These two as in 0022, but for when the sign-in began that an app was not told of.
CREATE OR REPLACE FUNCTION note_told() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    member uuid := NEW.membership_id;
    began timestamptz := NEW.began_at;
    told timestamptz;
    not_told timestamptz;
BEGIN
    IF NEW.last_error IS NOT NULL THEN
        not_told := NEW.done_at;
    ELSIF hallkeep.told_now(NEW.app_id, OLD.data) IS NOT NULL THEN
        told := NEW.done_at;
    ELSE
        RETURN NULL;
    END IF;
    PERFORM set_config('hallkeep.system', 'ending', true);
    IF member IS NULL THEN
        SELECT s.membership_id, s.created_at INTO member, began FROM hallkeep.app_sessions s
            WHERE s.sid = (OLD.data ->> 'sign_in')::uuid;
    END IF;
    IF member IS NOT NULL THEN
        PERFORM pg_advisory_xact_lock_shared(hallkeep.lock_of_telling(member));
        INSERT INTO hallkeep.last_told AS l
            (organization_id, membership_id, app_id, told_at, not_told_at, why, not_told_began_at)
        VALUES (NEW.organization_id, member, NEW.app_id, told, not_told, NEW.last_error,
            CASE WHEN not_told IS NOT NULL THEN began END)
        ON CONFLICT (organization_id, membership_id, app_id) DO UPDATE SET
            told_at = greatest(l.told_at, excluded.told_at),
            not_told_at = greatest(l.not_told_at, excluded.not_told_at),
            why = coalesce(excluded.why, l.why),
            not_told_began_at = greatest(l.not_told_began_at, excluded.not_told_began_at);
        UPDATE hallkeep.departure_apps a SET
            told_at = greatest(a.told_at, told),
            not_told_at = greatest(a.not_told_at, not_told),
            why = coalesce(NEW.last_error, a.why)
        FROM hallkeep.departures d
        WHERE d.organization_id = NEW.organization_id AND d.membership_id = member
            AND d.made_at >= began AND a.organization_id = d.organization_id
            AND a.departure_id = d.id AND a.app_id = NEW.app_id;
    END IF;
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
    RETURN NULL;
END
$$;

CREATE OR REPLACE FUNCTION note_told_before(apps uuid[], sign_ins uuid[], done timestamptz[], whys text[]) RETURNS void
LANGUAGE plpgsql SET enable_seqscan = off SET jit = off AS $$
DECLARE
    purpose text := current_setting('hallkeep.system', true);
    own uuid := hallkeep.scope_organization();
BEGIN
    PERFORM set_config('hallkeep.system', 'ending', true);
    WITH ended AS MATERIALIZED (
        SELECT * FROM unnest(apps, sign_ins, done, whys) AS e (app, sign_in, at, why)
    ), listens AS MATERIALIZED (
        SELECT one.app, hallkeep.told_now(one.app, NULL) IS NOT NULL AS is_told
        FROM (SELECT DISTINCT app FROM ended) one
    ), whose AS MATERIALIZED (
        SELECT e.app, e.at, e.why, coalesce(s.membership_id, o.member) AS member,
            coalesce(s.created_at, o.began_at) AS began_at
        FROM ended e
        LEFT JOIN LATERAL (
            SELECT membership_id, created_at FROM hallkeep.app_sessions
                WHERE sid = e.sign_in AND organization_id = own OFFSET 0) s ON true
        LEFT JOIN LATERAL (
            SELECT l.actor_id AS member, l.at AS began_at FROM hallkeep.audit_log_about o
                CROSS JOIN LATERAL (
                    SELECT * FROM hallkeep.audit_log WHERE id = o.entry_id OFFSET 0) l
                WHERE s.membership_id IS NULL AND o.organization_id = own AND o.about = e.sign_in
                    AND l.kind = 'app_opened' AND l.actor = 'person' LIMIT 1) o ON true
    ), came_of_it AS (
        SELECT w.member, w.app, max(w.at) FILTER (WHERE w.why IS NULL AND n.is_told) AS told_at,
            max(w.at) FILTER (WHERE w.why IS NOT NULL) AS not_told_at,
            (array_agg(w.why ORDER BY w.at DESC) FILTER (WHERE w.why IS NOT NULL))[1] AS why,
            max(w.began_at) FILTER (WHERE w.why IS NOT NULL) AS not_told_began_at
        FROM whose w JOIN listens n ON n.app = w.app
        JOIN hallkeep.memberships m ON m.organization_id = own AND m.id = w.member
        GROUP BY w.member, w.app
    )
    INSERT INTO hallkeep.last_told AS l
        (organization_id, membership_id, app_id, told_at, not_told_at, why, not_told_began_at)
    SELECT own, c.member, c.app, c.told_at, c.not_told_at, c.why, c.not_told_began_at FROM came_of_it c
    WHERE num_nonnulls(c.told_at, c.not_told_at) > 0
    -- In one order, for two copies that are at it.
    ORDER BY c.member, c.app
    ON CONFLICT (organization_id, membership_id, app_id) DO UPDATE SET
        told_at = greatest(l.told_at, excluded.told_at),
        not_told_at = greatest(l.not_told_at, excluded.not_told_at),
        why = CASE WHEN l.not_told_at >= excluded.not_told_at THEN l.why
            ELSE coalesce(excluded.why, l.why) END,
        not_told_began_at = greatest(l.not_told_began_at, excluded.not_told_began_at);
    PERFORM set_config('hallkeep.system', coalesce(purpose, ''), true);
END
$$;
