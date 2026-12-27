-- Whoever leaves an organization or changes how they sign in parts with proofs of their own. Without this all
-- proofs of everybody were read for it.
CREATE INDEX session_proofs_of_person ON session_proofs (person_id, session_id);

-- Upkeep looks every few minutes for second steps that were begun and never shown to work. There are few, and
-- those that work are not in here.
CREATE INDEX second_steps_begun ON second_steps (created_at) WHERE kind = 'totp' AND confirmed_at IS NULL;
