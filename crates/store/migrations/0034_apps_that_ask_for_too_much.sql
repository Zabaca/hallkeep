-- Whether an app with SAML is answered also where it asks for a way to sign in, or for a kind of name, that it does
-- not get (ticket 32e). Until somebody says so, it is told no.
ALTER TABLE saml_connections ADD COLUMN answers_anyway boolean NOT NULL DEFAULT false;
