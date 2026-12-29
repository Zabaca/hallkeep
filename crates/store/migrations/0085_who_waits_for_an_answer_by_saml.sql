-- An answer by SAML is posted by whoever likes, with nothing but the login's id (ticket 45, part e). Whether anybody
-- waits there is asked before it is read, and has to cost next to nothing.
SET LOCAL search_path = hallkeep;

CREATE INDEX outside_begun_saml ON outside_begun (login_id) WHERE by_saml;
