-- Whether somebody was sent to an app since it was last set (refusal R17) counts sign-ins that are over as well.
-- Those that are open have `app_sessions_open_of_app` for that. A sign-in is written here only as it ends.
CREATE INDEX app_sessions_ended_of_app ON app_sessions (app_id, created_at) WHERE ended_at IS NOT NULL;
