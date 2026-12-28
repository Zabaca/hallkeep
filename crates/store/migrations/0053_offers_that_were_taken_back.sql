-- An offer that its maker takes back is kept for a day for the organization that it was made to, so that a no to
-- it still counts (ticket 42a). Otherwise whoever offers could take an offer back just before it is refused and
-- make it again, and the day in which they may offer nothing there would never begin.
CREATE TABLE offers_taken_back (
    organization_id uuid NOT NULL REFERENCES organizations,
    id uuid NOT NULL,
    -- No foreign key: an app that is removed takes its offers back, and the no to one of them still counts.
    app_id uuid NOT NULL,
    served_organization_id uuid NOT NULL REFERENCES organizations,
    app_title title NOT NULL,
    organization_title title NOT NULL,
    created_at timestamptz NOT NULL,
    taken_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, id)
);
CREATE INDEX offers_taken_back_served ON offers_taken_back (served_organization_id, id);
CREATE INDEX offers_taken_back_over ON offers_taken_back (taken_at);

ALTER TABLE offers_taken_back ENABLE ROW LEVEL SECURITY;
ALTER TABLE offers_taken_back FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON offers_taken_back FOR EACH ROW EXECUTE FUNCTION one_way();
-- Whoever takes an offer back writes it here and reads nothing of it again.
CREATE POLICY organization_creates ON offers_taken_back FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY served ON offers_taken_back FOR SELECT USING (served_organization_id = scope_organization());
CREATE POLICY served_removes ON offers_taken_back FOR DELETE
    USING (served_organization_id = scope_organization());
CREATE POLICY upkeep_reads ON offers_taken_back FOR SELECT
    USING (scope_purpose() = 'upkeep' AND taken_at < now() - interval '1 day');
CREATE POLICY upkeep_removes ON offers_taken_back FOR DELETE
    USING (scope_purpose() = 'upkeep' AND taken_at < now() - interval '1 day');

CREATE FUNCTION offer_taken_back() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO hallkeep.offers_taken_back (organization_id, id, app_id, served_organization_id, app_title,
        organization_title, created_at)
    VALUES (OLD.organization_id, OLD.id, OLD.app_id, OLD.served_organization_id, OLD.app_title,
        OLD.organization_title, OLD.created_at);
    RETURN NULL;
END
$$;
-- On the table, so that every way of taking one back is seen: closing the app, removing it, and any to come.
-- An answer is given by the other organization, and what one offers to itself needs no keeping.
CREATE TRIGGER taken_back AFTER DELETE ON app_offers FOR EACH ROW
    WHEN (OLD.organization_id = scope_organization() AND OLD.organization_id <> OLD.served_organization_id)
    EXECUTE FUNCTION offer_taken_back();
