-- An app can ask for a new sign-in. Whoever came by an outside login has made one only where that server said, when it was
-- asked, that they signed in there just then (ticket 44, part 5). A version from before writes none, and counts none.
ALTER TABLE session_proofs ADD COLUMN is_anew boolean NOT NULL DEFAULT false;
