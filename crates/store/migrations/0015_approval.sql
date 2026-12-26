-- What waits for a person's word, and what an agent may do without one (ticket 17).

-- Until an admin turns it off. No agent can: the store refuses it, whatever its role.
ALTER TABLE organizations ADD COLUMN agents_need_approval boolean NOT NULL DEFAULT true;

-- Nothing wrote one before this.
ALTER TABLE approvals
    -- The request as it came, sealed, to be made again when a person has said yes. It goes with the
    -- answer, because it can hold a secret.
    ADD COLUMN request bytea,
    -- By which the same request finds the one that waits already.
    ADD COLUMN request_hash sha256 NOT NULL,
    -- The hash of what would happen, as `change` tells it.
    ADD COLUMN seen text NOT NULL,
    -- What it was made of is no longer so, or its file was applied since without it. Nobody can answer.
    ADD COLUMN outdated_at timestamptz,
    ADD CHECK (num_nonnulls(answered_at, outdated_at) < 2),
    ADD CHECK (num_nulls(answered_at, outdated_at) = 2 OR request IS NULL);
CREATE INDEX approvals_waiting ON approvals (organization_id, agent_id) WHERE answered_at IS NULL;

-- What became of one can be read for a week after its day is over, or the agent could not tell a no from
-- nobody's having looked. The request itself goes with the day.
ALTER POLICY upkeep_reads ON approvals USING (
    scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_empties ON approvals FOR UPDATE
    USING (scope_purpose() = 'upkeep' AND expires_at < now())
    WITH CHECK (scope_purpose() = 'upkeep' AND request IS NULL);
ALTER POLICY upkeep_removes ON approvals USING (
    scope_purpose() = 'upkeep' AND expires_at < now() - interval '7 days');

-- Who allowed what the log says: whoever wrote the answer to the approval that an entry names.
CREATE INDEX audit_log_of_answer ON audit_log (organization_id, approval_id)
    WHERE kind = 'approval_answered';

-- Turning `offline_access` on again gives nobody back what they had before it was turned off. It is
-- set when it is turned on, so that one given in the moment of turning off is over too.
ALTER TABLE apps ADD COLUMN refresh_since timestamptz;

-- When somebody was given the app for the first time. An app that nobody ever had can be set up without a
-- person's word, and taking it from everyone and giving it back makes no new app of it.
ALTER TABLE apps ADD COLUMN given_at timestamptz;
CREATE FUNCTION note_first_given() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE hallkeep.apps a SET given_at = now() FROM given g
    WHERE a.id = g.app_id AND a.organization_id = g.organization_id AND a.given_at IS NULL;
    RETURN NULL;
END
$$;
CREATE TRIGGER first_given AFTER INSERT ON access REFERENCING NEW TABLE AS given
    FOR EACH STATEMENT EXECUTE FUNCTION note_first_given();
ALTER TABLE access NO FORCE ROW LEVEL SECURITY;
ALTER TABLE apps NO FORCE ROW LEVEL SECURITY;
UPDATE apps a SET given_at = now() WHERE EXISTS (
    SELECT FROM access g WHERE g.app_id = a.id AND g.organization_id = a.organization_id);
ALTER TABLE apps FORCE ROW LEVEL SECURITY;
ALTER TABLE access FORCE ROW LEVEL SECURITY;

-- A plan that waits for approval is there for as long as that waits.
ALTER TABLE plans ADD COLUMN waits_until timestamptz;
ALTER POLICY upkeep_reads ON plans USING (
    scope_purpose() = 'upkeep' AND greatest(expires_at, waits_until) < now());
ALTER POLICY upkeep_removes ON plans USING (
    scope_purpose() = 'upkeep' AND greatest(expires_at, waits_until) < now());

-- From whom something was taken within a day without anybody being asked, so that many small changes are
-- seen as the large one that they are.
CREATE TABLE access_lost (
    organization_id uuid NOT NULL REFERENCES organizations,
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    -- Who lost it. Their membership can be over, and stays.
    membership_id uuid NOT NULL,
    -- The way into which app, or which role of the organization. Neither when all went with the
    -- membership. Whoever has it again is not counted.
    app_id uuid,
    role text,
    -- The person who took it, with a sign-in from longer ago. None for agents, which count together.
    by_membership uuid,
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (organization_id, membership_id) REFERENCES memberships (organization_id, id)
);
CREATE INDEX access_lost_of_organization ON access_lost (organization_id, expires_at);
CREATE INDEX access_lost_expired ON access_lost (expires_at);
ALTER TABLE access_lost ENABLE ROW LEVEL SECURITY;
ALTER TABLE access_lost FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON access_lost FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY organization_reads ON access_lost FOR SELECT
    USING (organization_id = scope_organization());
CREATE POLICY organization_creates ON access_lost FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY upkeep_reads ON access_lost FOR SELECT
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_removes ON access_lost FOR DELETE
    USING (scope_purpose() = 'upkeep' AND expires_at < now());
