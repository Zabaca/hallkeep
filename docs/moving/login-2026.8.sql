-- A login that reads the hashes of an authentik 2026.8, and nothing else. For its own database, as the
-- login that authentik has there. Then give it a password with \password hallkeep_import
CREATE ROLE hallkeep_import LOGIN CONNECTION LIMIT 1 VALID UNTIL 'tomorrow';
ALTER ROLE hallkeep_import SET default_transaction_read_only = on;
GRANT USAGE ON SCHEMA public TO hallkeep_import;
GRANT SELECT (id, password, password_change_date) ON public.authentik_core_user TO hallkeep_import;
GRANT SELECT (user_id, key, step, t0, digits, confirmed)
  ON public.authentik_stages_authenticator_totp_totpdevice TO hallkeep_import;
