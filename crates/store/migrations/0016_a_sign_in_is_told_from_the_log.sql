-- What happened on the way to an app is told from the audit log and from the sign-in itself, which have
-- all of it: a second copy would only be one more thing to write on every sign-in, and one that a
-- stranger could fill. Nothing ever wrote to this table.
DROP TABLE sign_in_steps;
