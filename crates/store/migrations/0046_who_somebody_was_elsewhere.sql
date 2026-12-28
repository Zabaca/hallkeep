-- What a move from another login server brings (tickets 31 and 36): who somebody was there, what each app calls
-- them, a password that nobody has used here yet, and an owner's yes to all of it.

-- Who a member was at the server that they came from. Nobody else is ever them, also after they left.
CREATE TABLE known_elsewhere (
    organization_id uuid NOT NULL REFERENCES organizations,
    membership_id uuid NOT NULL,
    person_id uuid NOT NULL,
    -- Which kind of server.
    place text NOT NULL CHECK (place IN ('authentik')),
    -- Their id there, letter by letter.
    id_there text COLLATE "C" NOT NULL CHECK (octet_length(id_there) BETWEEN 1 AND 255),
    -- What they signed in as there. Some apps know people by it, and a second one who could be read as the same
    -- would be them.
    name_there text NOT NULL CHECK (length(name_there) BETWEEN 1 AND 255),
    folded text COLLATE "C" NOT NULL GENERATED ALWAYS AS (saml_fold(name_there)) STORED
        -- One letter can become eighteen, and an index holds only so much.
        CONSTRAINT known_elsewhere_fits CHECK (octet_length(folded) BETWEEN 1 AND 2048),
    -- Whether the move made them. Whoever was a member before keeps all that they had.
    was_made boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    -- When they first signed in here, or got a way in by a letter. Until then an organization can see who has not come.
    came_at timestamptz,
    PRIMARY KEY (organization_id, membership_id),
    CONSTRAINT known_elsewhere_one_person_key UNIQUE (organization_id, place, id_there),
    CONSTRAINT known_elsewhere_one_name_key UNIQUE (organization_id, folded),
    FOREIGN KEY (organization_id, membership_id, person_id)
        REFERENCES memberships (organization_id, id, person_id)
);
CREATE INDEX known_elsewhere_of_person ON known_elsewhere (person_id);
CREATE TRIGGER only_that_they_came BEFORE UPDATE ON known_elsewhere FOR EACH ROW
    WHEN (OLD.came_at IS NOT NULL
        OR (OLD.place, OLD.id_there, OLD.name_there, OLD.was_made, OLD.created_at)
            IS DISTINCT FROM (NEW.place, NEW.id_there, NEW.name_there, NEW.was_made, NEW.created_at))
    EXECUTE FUNCTION refuse('who somebody was elsewhere never changes');
CREATE TRIGGER one_way BEFORE UPDATE ON known_elsewhere FOR EACH ROW EXECUTE FUNCTION one_way();

-- What an app calls somebody, where that is not their id in `subjects`: what it called them before it came here.
-- The app takes whoever is called so for that person ever after. So it never changes, stays when they leave or are
-- removed, and goes only with the app: when what waited for that one was told (`removed_apps`), since the ends of
-- sign-ins to it are told by this too.
CREATE TABLE app_person_ids (
    organization_id uuid NOT NULL REFERENCES organizations,
    -- No foreign key, because it outlives the app. A policy asks for the app when it is written.
    app_id uuid NOT NULL,
    person_id uuid NOT NULL REFERENCES people,
    -- OpenID Connect Core, section 2: ASCII, 255 at most. A front check sends it in a header, which loses a space
    -- at either end.
    called text COLLATE "C" NOT NULL CHECK (length(called) <= 255 AND called ~ '^[!-~]([ -~]*[!-~])?$'),
    -- An A is no a in OpenID Connect, but not every app minds that, and with SAML it may not. So no two people
    -- have ids that differ in nothing else.
    folded text COLLATE "C" NOT NULL GENERATED ALWAYS AS (saml_fold(called)) STORED,
    -- The app was told `name_there` of `known_elsewhere` as well, and goes on being told it. No other app is.
    tells_name boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (organization_id, app_id, person_id),
    CONSTRAINT app_person_ids_one_person_key UNIQUE (organization_id, folded, app_id)
);
CREATE INDEX app_person_ids_of_person ON app_person_ids (person_id);
CREATE INDEX app_person_ids_of_app ON app_person_ids (app_id);
CREATE TRIGGER permanent BEFORE UPDATE ON app_person_ids FOR EACH ROW
    EXECUTE FUNCTION refuse('what an app calls somebody never changes');

DO $$
DECLARE one text;
BEGIN
    FOREACH one IN ARRAY ARRAY['known_elsewhere', 'app_person_ids'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', one);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', one);
        EXECUTE format('CREATE POLICY organization_reads ON %I FOR SELECT
            USING (organization_id = scope_organization())', one);
    END LOOP;
END
$$;
CREATE POLICY organization_creates ON known_elsewhere FOR INSERT
    WITH CHECK (organization_id = scope_organization());
CREATE POLICY organization_creates ON app_person_ids FOR INSERT
    WITH CHECK (organization_id = scope_organization()
        AND app_id IN (SELECT id FROM apps WHERE organization_id = scope_organization()));
CREATE POLICY upkeep_reads ON app_person_ids FOR SELECT
    USING (scope_purpose() = 'upkeep' AND app_id IN (SELECT app_id FROM removed_apps));
CREATE POLICY upkeep_removes ON app_person_ids FOR DELETE
    USING (scope_purpose() = 'upkeep' AND app_id IN (SELECT app_id FROM removed_apps));
CREATE POLICY person_reads ON known_elsewhere FOR SELECT USING (person_id = scope_person());
CREATE POLICY person_comes ON known_elsewhere FOR UPDATE USING (person_id = scope_person());
CREATE POLICY person_reads ON app_person_ids FOR SELECT USING (person_id = scope_person());
CREATE POLICY ending_reads ON app_person_ids FOR SELECT USING (scope_purpose() = 'ending');
-- For `one_person_by_an_id`: whoever is called what this person is.
CREATE POLICY person_meets ON app_person_ids FOR SELECT USING (folded IN (
    SELECT s.subject::text FROM subjects s
    WHERE s.organization_id = app_person_ids.organization_id AND s.person_id = scope_person()));

-- No id from elsewhere is one that we made for somebody else, whichever of the two comes first. Two at the same
-- moment do not see each other. That takes an id from elsewhere that is one we are just making at random.
CREATE FUNCTION one_person_by_an_id() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (CASE TG_TABLE_NAME
        WHEN 'subjects' THEN EXISTS (SELECT FROM hallkeep.app_person_ids i
            WHERE i.organization_id = NEW.organization_id AND i.person_id <> NEW.person_id
                AND i.folded = to_jsonb(NEW) ->> 'subject')
        ELSE EXISTS (SELECT FROM hallkeep.subjects s
            WHERE s.organization_id = NEW.organization_id AND s.person_id <> NEW.person_id
                AND s.subject = CASE WHEN to_jsonb(NEW) ->> 'folded'
                        ~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
                    THEN (to_jsonb(NEW) ->> 'folded')::uuid END)
    END) THEN
        RAISE EXCEPTION 'an app would take one person for another by this id'
            USING ERRCODE = 'unique_violation', CONSTRAINT = 'one_person_by_an_id';
    END IF;
    RETURN NULL;
END
$$;
CREATE TRIGGER one_person_by_an_id AFTER INSERT ON subjects
    FOR EACH ROW EXECUTE FUNCTION one_person_by_an_id();
CREATE TRIGGER one_person_by_an_id AFTER INSERT ON app_person_ids
    FOR EACH ROW EXECUTE FUNCTION one_person_by_an_id();

-- What an app of this owner knows somebody by. Whatever tells an app who somebody is reads it here. Without an
-- app it is their id with the owner.
CREATE FUNCTION app_calls(owner uuid, app uuid, person uuid) RETURNS text LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT coalesce(
        (SELECT called FROM app_person_ids
            WHERE organization_id = owner AND app_id = app AND person_id = person),
        (SELECT subject::text FROM subjects WHERE organization_id = owner AND person_id = person));
END;

-- As in 0022, but for what the app knows them by.
CREATE OR REPLACE FUNCTION tell_apps(sign_ins uuid[], known jsonb) RETURNS void LANGUAGE sql AS $$
    INSERT INTO hallkeep.jobs (id, organization_id, kind, app_id, data, key, membership_id, began_at)
    SELECT gen_random_uuid(), s.organization_id, 'tell_signed_out', s.app_id,
        t.told || jsonb_build_object('sign_in', s.sid,
            'subject', hallkeep.app_calls(u.organization_id, s.app_id, s.person_id)),
        'signed_out ' || s.sid, s.membership_id, s.created_at
    FROM hallkeep.app_sessions s
    CROSS JOIN LATERAL (SELECT coalesce(known, hallkeep.told_at(s.app_id)) AS told) t
    JOIN hallkeep.subjects u
        ON u.organization_id = (t.told ->> 'owner')::uuid AND u.person_id = s.person_id
    WHERE s.id = ANY (sign_ins) AND NOT EXISTS (
        SELECT FROM hallkeep.auth_codes o WHERE o.app_session_id = s.id AND o.used_at IS NULL)
    ORDER BY s.id
    ON CONFLICT DO NOTHING
$$;

-- Whether a letter alone may bring this person in for days, and not for an hour: the move made them, they were
-- never here, and nobody has given them anything to say inside Hallkeep. It is asked again as the link is used.
CREATE FUNCTION may_come_by_letter(person uuid) RETURNS boolean LANGUAGE sql STABLE
BEGIN ATOMIC
    SELECT EXISTS (SELECT FROM known_elsewhere
            WHERE person_id = person AND was_made AND came_at IS NULL)
        AND NOT EXISTS (SELECT FROM memberships m
            JOIN membership_roles h ON h.organization_id = m.organization_id AND h.membership_id = m.id
            JOIN roles r ON r.id = h.role_id
            WHERE m.person_id = person AND m.ended_at IS NULL AND r.key <> 'member');
END;

-- When a password that was brought here is ended by upkeep, unless it was used by then. Its first right use puts a
-- hash of our own in its place and takes this away.
ALTER TABLE passwords ADD COLUMN unused_until timestamptz;
-- So does a version from before this, which knows nothing of it, and one with which they set a password.
CREATE FUNCTION is_used_now() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.unused_until := NULL;
    RETURN NEW;
END
$$;
CREATE TRIGGER is_used_now BEFORE UPDATE ON passwords FOR EACH ROW
    WHEN (NEW.hash <> OLD.hash AND NEW.unused_until = OLD.unused_until) EXECUTE FUNCTION is_used_now();
CREATE INDEX passwords_unused ON passwords (unused_until) WHERE unused_until IS NOT NULL;
CREATE POLICY upkeep_reads ON passwords FOR SELECT
    USING (scope_purpose() = 'upkeep' AND unused_until < now());

-- What would come from another login server, as an owner read it, and their yes. It names people whom nobody here
-- knows yet, so it goes after a day.
CREATE TABLE moves (
    organization_id uuid NOT NULL REFERENCES organizations,
    id uuid NOT NULL,
    -- Of all that was read there. The yes is to this.
    print sha256 NOT NULL,
    shown jsonb NOT NULL CHECK (jsonb_typeof(shown) = 'object'),
    made_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    agreed_by uuid,
    agreed_at timestamptz,
    PRIMARY KEY (organization_id, id),
    CHECK ((agreed_by IS NULL) = (agreed_at IS NULL)),
    FOREIGN KEY (organization_id, agreed_by) REFERENCES memberships (organization_id, id)
);
CREATE INDEX moves_expired ON moves (expires_at);
ALTER TABLE moves ENABLE ROW LEVEL SECURITY;
ALTER TABLE moves FORCE ROW LEVEL SECURITY;
CREATE TRIGGER one_way BEFORE UPDATE ON moves FOR EACH ROW EXECUTE FUNCTION one_way();
CREATE TRIGGER one_yes BEFORE UPDATE ON moves FOR EACH ROW
    WHEN (OLD.agreed_at IS NOT NULL
        OR (OLD.print, OLD.shown, OLD.made_at) IS DISTINCT FROM (NEW.print, NEW.shown, NEW.made_at))
    EXECUTE FUNCTION refuse('a yes is to what was shown');
CREATE POLICY organization ON moves USING (organization_id = scope_organization());
CREATE POLICY upkeep_reads ON moves FOR SELECT USING (scope_purpose() = 'upkeep' AND expires_at < now());
CREATE POLICY upkeep_removes ON moves FOR DELETE USING (scope_purpose() = 'upkeep' AND expires_at < now());
