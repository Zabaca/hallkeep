-- An account that was somebody else's all along (ticket 44, part 4b).

-- Whoever may change the organization removes the row, and the account belongs to nobody. It is asked in the person's
-- scope while the organization's still holds, which is how the organization asks about each of its people (0048).
-- Neither scope alone can do it, so no sign-in and nobody's own page removes one. Only of somebody who belongs there:
-- of whoever was ended the row stays, or they would come back as somebody new.
CREATE POLICY organization_releases ON outside_people FOR DELETE USING (
    organization_id = scope_organization() AND person_id = scope_person()
    AND EXISTS (SELECT FROM memberships m WHERE m.organization_id = outside_people.organization_id
        AND m.person_id = outside_people.person_id AND m.ended_at IS NULL));
