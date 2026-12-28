-- What can be removed and made again under the same name begins at a version that it never had: the
-- microseconds since 1970, in place of 1. A change is held to the version that somebody read. When all began
-- at 1, one that was meant for the first of the two was taken for the second, which they had never seen: a
-- password for one mail server went to another that somebody else had named meanwhile.
--
-- It is the time and no counter: one counter for all would show each organization how much the others change.
-- Each change still adds one, so the next of the same name begins higher than the last one ended. It is less
-- than 2^53, so that whoever reads it as JSON gets the same number.
--
-- Rows that are here keep theirs. An earlier version of the program names no version when it makes one, so it
-- gets this too. An app's front check and its connections have the app's version, and an organization and a
-- membership are never removed.
ALTER TABLE mail_settings
    ALTER COLUMN version SET DEFAULT (extract(epoch FROM clock_timestamp()) * 1000000)::bigint;
ALTER TABLE apps
    ALTER COLUMN version SET DEFAULT (extract(epoch FROM clock_timestamp()) * 1000000)::bigint;
ALTER TABLE groups
    ALTER COLUMN version SET DEFAULT (extract(epoch FROM clock_timestamp()) * 1000000)::bigint;
ALTER TABLE roles
    ALTER COLUMN version SET DEFAULT (extract(epoch FROM clock_timestamp()) * 1000000)::bigint;
