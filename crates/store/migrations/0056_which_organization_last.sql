-- Which organization somebody last opened an app through (ticket 42b), so that the page that asks which one puts
-- it first. It is theirs alone: no organization reads it, and nothing is decided by it.
CREATE TABLE last_chosen (
    person_id uuid NOT NULL REFERENCES people,
    -- No foreign key, here or below. That the app was removed or the organization ended would show by this row
    -- going, and whoever does that would wait for those who are on their way in. A row that names what is gone
    -- puts nothing first.
    app_id uuid NOT NULL,
    -- Not `organization_id`: the row is not that organization's.
    chosen uuid NOT NULL,
    PRIMARY KEY (person_id, app_id)
);

ALTER TABLE last_chosen ENABLE ROW LEVEL SECURITY;
ALTER TABLE last_chosen FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON last_chosen FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE POLICY person ON last_chosen USING (person_id = scope_person());
