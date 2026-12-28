-- A login that reads the hashes of an authentik 2026.11. Remove it at once after the move, in every case, with
-- login-remove.sql. That it ends by itself does not undo what it made.
--
-- Where everybody may make things in the schema public, it can do that too, and by it whatever authentik can.
-- So it is in a database from before Postgres 15, also after its server was updated or it was moved to a newer
-- one. \dn+ public shows it: a line that begins with =UC/
--
-- For the database that this authentik runs on, by a login that may make others and give rights to
-- authentik's tables. Never for a copy or a backup: it still has the passwords and the apps with digits that
-- were taken from people since.
--
-- All of it is done or nothing. If there is a login of this name already, remove that one first.
-- Then give this one a password with \password hallkeep_import
BEGIN;
CREATE ROLE hallkeep_import LOGIN CONNECTION LIMIT 1 VALID UNTIL 'tomorrow';
ALTER ROLE hallkeep_import SET default_transaction_read_only = on;
GRANT USAGE ON SCHEMA public TO hallkeep_import;
GRANT SELECT (id, uuid) ON public.authentik_core_user TO hallkeep_import;
GRANT SELECT (user_id, password, password_change_date, locked_at)
  ON public.authentik_stages_password_passworddevice TO hallkeep_import;
GRANT SELECT (id, user_id, key, step, t0, digits, confirmed)
  ON public.authentik_stages_authenticator_totp_totpdevice TO hallkeep_import;
COMMIT;
