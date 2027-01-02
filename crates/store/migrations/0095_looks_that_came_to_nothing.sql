-- The looks at the accounts of an app that were given up (ticket 33). The app's page says when the last one ended and why,
-- and asks for that every few seconds, and a job that is done stays for 30 days. One that came to something in the end is
-- not among them: it has no error any more.
CREATE INDEX jobs_failed_looks ON jobs (organization_id, app_id, done_at)
    WHERE last_error IS NOT NULL AND done_at IS NOT NULL AND kind = 'read_accounts';
