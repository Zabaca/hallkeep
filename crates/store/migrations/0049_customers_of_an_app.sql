-- A customer of an app is an organization like any other, with walls of its own. What tells it apart is that it
-- was made for the app, which the opening of the app to it says (ticket 40, R52). That opens the one narrow door
-- by which a key of the app does something there, so nobody can say it of an organization that is there already:
-- not whoever owns the app, and not after an offer and a yes. It goes with the opening. When the customer closes
-- the app the tie is gone, and opening the app to it again makes an opening like any other.
ALTER TABLE app_organizations ADD COLUMN made_for_app boolean NOT NULL DEFAULT false;

-- The scope that a customer is made in. It sees no organization but one that this very transaction has made. The
-- row's own transaction is not enough, since a change of an old one would write that as well.
CREATE POLICY new_customer_creates ON organizations FOR INSERT
    WITH CHECK (scope_purpose() = 'new_customer');
CREATE POLICY new_customer_reads ON organizations FOR SELECT
    USING (scope_purpose() = 'new_customer' AND created_at = now()
        AND xmin = pg_current_xact_id()::xid);
CREATE POLICY new_customer_creates ON app_organizations FOR INSERT
    WITH CHECK (scope_purpose() = 'new_customer' AND made_for_app);

-- The wall says who may write a row of theirs, and an owner may write any of its app's. This is about what a row
-- may say, whoever writes it. The owner of the app is an organization that is there, so it is refused as well.
CREATE FUNCTION made_for_app_is_true() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF NEW.made_for_app <> OLD.made_for_app THEN
            RAISE EXCEPTION 'app_organizations.made_for_app never changes'
                USING ERRCODE = 'insufficient_privilege';
        END IF;
    ELSIF NEW.made_for_app AND (hallkeep.scope_purpose() IS DISTINCT FROM 'new_customer' OR NOT EXISTS (
        SELECT FROM hallkeep.organizations WHERE id = NEW.served_organization_id))
    THEN
        RAISE EXCEPTION 'an app is opened as to a customer of its own only with making the customer'
            USING ERRCODE = 'insufficient_privilege';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER made_for_app_is_true BEFORE INSERT OR UPDATE ON app_organizations
    FOR EACH ROW EXECUTE FUNCTION made_for_app_is_true();
