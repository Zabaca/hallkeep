-- What the program's role may do, set again whenever the schema or the role is new. Which rows it may
-- do it to is what the walls in the migrations say.
GRANT USAGE ON SCHEMA hallkeep TO hallkeep_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA hallkeep TO hallkeep_app;
REVOKE INSERT, UPDATE, DELETE ON hallkeep._sqlx_migrations FROM hallkeep_app;
REVOKE UPDATE, DELETE ON hallkeep.audit_log, hallkeep.audit_log_about FROM hallkeep_app;
REVOKE UPDATE ON hallkeep.departures, hallkeep.departure_ticks FROM hallkeep_app;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA hallkeep TO hallkeep_app;
