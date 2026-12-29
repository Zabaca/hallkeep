-- Somebody leaves on a date. The program ends the membership when the database's clock says that the date
-- has come, in the name of whoever set it. Until then nothing has changed for anybody.
CREATE TABLE leaving_dates (
    organization_id uuid NOT NULL REFERENCES organizations,
    membership_id uuid NOT NULL,
    leaves_at timestamptz NOT NULL,
    -- Whoever decided it. Neither of the two is set when it was somebody at the machine itself.
    set_by_membership uuid,
    set_by_agent uuid,
    -- Their role when they set it. A higher one that the person has at the hour is told to the owners.
    set_as text NOT NULL CHECK (set_as IN ('admin', 'owner')),
    -- At the hour they were the only owner. Nothing was done, and the date stays until somebody answers.
    held_at timestamptz,
    -- The date has come and it was done, though the person had a higher role by then than whoever set it.
    -- Only such a row outlives the membership, for the owners to read. Any other goes with it.
    done_at timestamptz,
    PRIMARY KEY (organization_id, membership_id),
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id),
    FOREIGN KEY (organization_id, set_by_membership) REFERENCES memberships (organization_id, id),
    FOREIGN KEY (organization_id, set_by_agent) REFERENCES agents (organization_id, id),
    CHECK (set_by_membership IS NULL OR set_by_agent IS NULL),
    CHECK (held_at IS NULL OR done_at IS NULL)
);
CREATE INDEX leaving_dates_due ON leaving_dates (leaves_at) WHERE held_at IS NULL AND done_at IS NULL;
CREATE TRIGGER one_way BEFORE UPDATE ON leaving_dates FOR EACH ROW EXECUTE FUNCTION one_way();

ALTER TABLE leaving_dates ENABLE ROW LEVEL SECURITY;
ALTER TABLE leaving_dates FORCE ROW LEVEL SECURITY;
CREATE POLICY organization ON leaving_dates USING (organization_id = scope_organization());
-- The program looks for what is due in every organization, and sees nothing that is not.
CREATE POLICY jobs_reads ON leaving_dates FOR SELECT USING (
    scope_purpose() = 'jobs' AND held_at IS NULL AND done_at IS NULL AND leaves_at <= now());

-- Whoever leaves before their date, or comes back after it, has none.
CREATE FUNCTION leaves_no_date() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM hallkeep.leaving_dates
        WHERE organization_id = NEW.organization_id AND membership_id = NEW.id;
    RETURN NULL;
END
$$;
CREATE TRIGGER leaves_no_date AFTER UPDATE OF ended_at ON memberships FOR EACH ROW
    WHEN (OLD.ended_at IS DISTINCT FROM NEW.ended_at) EXECUTE FUNCTION leaves_no_date();

-- What came with the end of organizations (0050) gave each table that was there then its two policies for
-- removal. On a new database that runs before this one, so it is done for this table here; on a database
-- that has this one first, 0050 finds it. That the dates of an organization end with it is 0050's to see to.
DO $$
BEGIN
    IF to_regclass('hallkeep.organization_ends') IS NULL THEN
        RETURN;
    END IF;
    CREATE POLICY removal_reads ON hallkeep.leaving_dates FOR SELECT
        USING (hallkeep.scope_purpose() = 'removal' AND organization_id IN (SELECT organization_id
            FROM hallkeep.organization_ends WHERE taken_back_at IS NULL
                AND ended_at < now() - interval '30 days 1 hour'));
    CREATE POLICY removal_removes ON hallkeep.leaving_dates FOR DELETE
        USING (hallkeep.scope_purpose() = 'removal' AND organization_id IN (SELECT organization_id
            FROM hallkeep.organization_ends WHERE taken_back_at IS NULL
                AND ended_at < now() - interval '30 days 1 hour'));
END
$$;
