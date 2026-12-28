-- Takes away the login that read the hashes, with all its rights and everything that it made. In the same
-- database, by the login that made it. All of it is done or nothing.
BEGIN;
-- Whoever made it may remove it, but may drop what is its own only as one of its members.
GRANT hallkeep_import TO CURRENT_USER;
DROP OWNED BY hallkeep_import;
DROP ROLE hallkeep_import;
COMMIT;
