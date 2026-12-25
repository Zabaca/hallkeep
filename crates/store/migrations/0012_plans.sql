-- Configuration files (ticket 16).

-- What the file asked for, so that it can be worked out again when the plan is applied and compared
-- with what was agreed to. It has hashes of secrets in it, as the apps' own rows do, and never a
-- secret. It goes when the plan is applied.
ALTER TABLE plans ADD COLUMN wanted jsonb;

-- One more plan than somebody may have waiting takes the place of their oldest.
CREATE POLICY organization_removes ON plans FOR DELETE
    USING (organization_id = scope_organization());
CREATE INDEX plans_of_actor ON plans (organization_id, actor_id, id);
DROP INDEX plans_of_organization;
