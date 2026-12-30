-- Accounts in an app of which somebody has said that they are not this person's (ticket 33). Of each it says the app's own id
-- and what in it pointed to them then: our id, and names and addresses of theirs. Only something else asks anew. It goes
-- with the connection, since at another place the same id can be another account.
ALTER TABLE app_accounts ADD COLUMN not_theirs jsonb NOT NULL DEFAULT '[]'
    CHECK (jsonb_typeof(not_theirs) = 'array' AND jsonb_array_length(not_theirs) <= 50);
