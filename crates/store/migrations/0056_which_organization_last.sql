-- Which organization somebody last opened an app through (ticket 42b), so that the page that asks which one puts
-- it first. It is theirs alone: no organization reads it, and nothing is decided by it.
CREATE TABLE last_chosen (
    person_id uuid NOT NULL REFERENCES people,
    -- No foreign key, here or below. That the app was removed or the organization ended would show by this row
    -- going, and whoever does that would wait for those who are on their way in. A row that names what is gone
    -- puts nothing first.
    app_id uuid NOT NULL,
    -- Not `organization_id`: the row is not that organization's.
    chosen uuid NOT NULL,
    PRIMARY KEY (person_id, app_id)
);

ALTER TABLE last_chosen ENABLE ROW LEVEL SECURITY;
ALTER TABLE last_chosen FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON last_chosen FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY person ON last_chosen USING (person_id = scope_person());

-- Asking for access where the app names the organization -----------------------------------------

-- Each asking is a row of its own, with its own answer and its own 30 days: one for each organization that an app
-- named when they asked, and one for having asked without a name.
ALTER TABLE asked_access
    -- The organization that the app had named. What they wait for is then that it opens through that one: that it
    -- opens through another of theirs is no yes to it, or the page would lead them round in a circle. NULL when
    -- they asked without a name. No foreign key: an app can name what there is none of.
    ADD COLUMN named uuid,
    -- The organizations of theirs that it was passed on to. NULL until it is.
    ADD COLUMN asked_of uuid[],
    DROP CONSTRAINT asked_access_pkey,
    ADD CONSTRAINT asked_access_once UNIQUE NULLS NOT DISTINCT (person_id, app_id, named);

CREATE OR REPLACE FUNCTION say_yes(own uuid, member uuid, person uuid, app uuid) RETURNS void LANGUAGE sql AS $$
    WITH said AS (
        UPDATE hallkeep.asked_access q SET yes_at = now()
        WHERE q.person_id = person AND q.app_id = app AND num_nonnulls(q.answered_at, q.yes_at) = 0
            AND q.expires_at - interval '7 days' > now() AND (q.named IS NULL OR q.named = own)
        RETURNING q.id, q.named)
    -- One letter, also when two askings have this answer.
    INSERT INTO hallkeep.jobs (id, organization_id, kind, data, key)
    SELECT gen_random_uuid(), own, 'tell_answer',
        jsonb_build_object('asked', s.id, 'member', member), 'answer to ' || s.id
    FROM said s ORDER BY s.named NULLS LAST LIMIT 1
$$;

-- Opening it through another organization leaves what was asked of a named one.
CREATE OR REPLACE FUNCTION opened_after_asking() RETURNS trigger LANGUAGE plpgsql
SET enable_seqscan = off SET jit = off AS $$
BEGIN
    DELETE FROM hallkeep.asked_access WHERE person_id = NEW.person_id AND app_id = NEW.app_id
        AND (named IS NULL OR named = NEW.organization_id);
    RETURN NULL;
END
$$;
