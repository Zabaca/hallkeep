-- 0050 makes the two policies for the removal of an organization for the tables up to 0049. What came to main before
-- it with a higher number has them from here, so that all databases end alike, whichever ran first.
CREATE POLICY removal_reads ON sign_ups FOR SELECT USING (scope_purpose() = 'removal'
    AND (is_to_be_removed(organization_id) OR is_to_be_removed(into_organization_id)));
CREATE POLICY removal_removes ON sign_ups FOR DELETE USING (scope_purpose() = 'removal'
    AND (is_to_be_removed(organization_id) OR is_to_be_removed(into_organization_id)));
