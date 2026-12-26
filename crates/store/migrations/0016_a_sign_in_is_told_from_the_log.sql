-- What happened on the way to an app is told from the audit log and from the sign-in itself, which have
-- all of it: a second copy would only be one more thing to write on every sign-in, and one that a
-- stranger could fill. Nothing ever wrote to this table.
DROP TABLE sign_in_steps;

-- When an app last came for its tokens says that it is set up right. The first finds that for an hour
-- and more, and the second once the code is gone.
CREATE INDEX auth_codes_used ON auth_codes (organization_id, app_id, used_at)
    WHERE used_at IS NOT NULL;
CREATE INDEX app_sessions_open_of_app ON app_sessions (organization_id, app_id, created_at)
    WHERE ended_at IS NULL;
