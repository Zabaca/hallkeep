-- A second organization, and Sam, who is a member of that one alone and signed in with a passkey.
-- {session} is what the cookie of that sign-in holds.
SET search_path = hallkeep;
INSERT INTO organizations (id, name, title)
VALUES (gen_random_uuid(), 'southwind', 'Southwind Dental');
INSERT INTO roles (id, organization_id, key, title)
SELECT gen_random_uuid(), other.id, r.key, r.title
FROM roles r JOIN organizations one ON one.id = r.organization_id, organizations other
WHERE r.app_id IS NULL AND one.name = 'northwind-dental' AND other.name = 'southwind';
INSERT INTO people (id, name) VALUES (gen_random_uuid(), 'Sam Ito');
INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
SELECT gen_random_uuid(), o.id, p.id, p.name, 'sam@example.com', true
FROM organizations o, people p WHERE o.name = 'southwind' AND p.name = 'Sam Ito';
INSERT INTO sessions (id, person_id, cookie_hash, expires_at)
SELECT gen_random_uuid(), id, pg_catalog.sha256('{session}'::bytea), now() + interval '1 hour'
FROM people WHERE name = 'Sam Ito';
INSERT INTO session_proofs (id, session_id, person_id, method, proven_at)
SELECT gen_random_uuid(), s.id, p.id, 'passkey', now()
FROM sessions s JOIN people p ON p.id = s.person_id WHERE p.name = 'Sam Ito';
