//! What the decision on who gets in is made from. Nothing is judged here: see the documentation of
//! `core`.

use std::collections::BTreeSet;

use hallkeep_core::{
    AccessRows, AccessStorage, AppId, AppRow, AppSessionId, AppSessionRows, Has, Means,
    MembershipId, MembershipRow, Mention, OrganizationId, OrganizationRow, PersonId, Role, Rules,
    RulesRow, SessionId, SessionRow, ThereRows,
};
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{Error as SqlError, FromRow, Row};
use uuid::Uuid;

use crate::Store;
use crate::called::{if_name_in, name_in};
use crate::error::Result;
use crate::scope::{AsPerson, Mode, System, Tx};
use crate::turns::Caller;

impl AccessStorage for Store {
    async fn access_rows(
        &self,
        person: PersonId,
        session: SessionId,
        app: Option<AppId>,
    ) -> Result<AccessRows> {
        // Without an app they ask for something in Hallkeep itself, which is not in the way of whoever
        // signs in to an app.
        let (store, turn) = match app {
            Some(_) => {
                let browser = Caller::SignedIn(session.as_uuid());
                self.for_person(person, browser).await?
            }
            None => self.judge(session.as_uuid(), None).await?,
        };
        let found = store.run(
            Mode::OneMoment,
            AsPerson::new(person),
            |mut tx| async move {
                let session = tx.session_row(session).await?;
                let memberships = tx.membership_rows(app).await?;
                let mut tx = tx.enter(System::FindApp).await?;
                let rows = AccessRows {
                    session,
                    app: tx.app_row(app, &memberships).await?,
                    memberships,
                };
                Ok((tx, rows))
            },
        );
        let found = found.await;
        turn.done();
        found
    }

    async fn what_they_have(&self, person: PersonId) -> Result<Has> {
        self.has(person).await
    }

    async fn app_session_rows(
        &self,
        person: PersonId,
        app_session: AppSessionId,
    ) -> Result<AppSessionRows> {
        Ok(self.sign_in_rows(person, app_session, false).await?.0)
    }

    async fn there_rows(&self, person: PersonId, app_session: AppSessionId) -> Result<ThereRows> {
        let (again, session) = self.sign_in_rows(person, app_session, true).await?;
        Ok(ThereRows { again, session })
    }
}

impl Store {
    /// A sign-in to an app, and if that is asked for the session at Hallkeep that it goes with now.
    async fn sign_in_rows(
        &self,
        person: PersonId,
        app_session: AppSessionId,
        with_session: bool,
    ) -> Result<(AppSessionRows, Option<SessionRow>)> {
        let app = Caller::SignedIn(app_session.as_uuid());
        let (store, turn) = self.for_person(person, app).await?;
        let found = store.run(
            Mode::OneMoment,
            AsPerson::new(person),
            |mut tx| async move {
                let (app, app_session) = tx.app_session_row(app_session).await?.unzip();
                let session = app_session.as_ref().and_then(|row| row.session);
                let session = match session.filter(|_| with_session) {
                    Some(session) => tx.session_row(session).await?,
                    None => None,
                };
                let memberships = tx.membership_rows(app).await?;
                let mut tx = tx.enter(System::FindApp).await?;
                let rows = AppSessionRows {
                    app_session,
                    app: tx.app_row(app, &memberships).await?,
                    memberships,
                };
                Ok((tx, (rows, session)))
            },
        );
        let found = found.await;
        // It is judged last of all, and signing takes no connection.
        turn.over();
        found
    }
}

/// A role as it is stored. Only the roles of [`Role`] fit in the table.
pub(crate) fn role(name: &str) -> Result<Role, SqlError> {
    Role::from_name(name).ok_or_else(|| SqlError::Decode("a role that is not known".into()))
}

/// Rules of one organization that this version cannot read shut that one, and must not keep its
/// people out of their others.
fn rules(organization: OrganizationId, stored: &Value) -> Rules {
    let rules = Rules::read(stored);
    if rules.are_unread() {
        tracing::error!(
            code = "rules_unreadable",
            %organization,
            "The sign-in rules of an organization cannot be read, so nobody gets in there. Run the version of Hallkeep that wrote them, or a later one."
        );
    }
    rules
}

struct Read<T>(T);

impl FromRow<'_, PgRow> for Read<MembershipRow> {
    fn from_row(row: &PgRow) -> Result<Self, SqlError> {
        let name: Option<String> = row.try_get("name")?;
        let title = if_name_in(row, "title")?;
        let stored: Option<Value> = row.try_get("rules")?;
        let organization = OrganizationId::from_uuid(row.try_get("organization_id")?);
        let id = MembershipId::from_uuid(row.try_get("id")?);
        let inside: Vec<String> = row.try_get("inside")?;
        let inside = inside.iter().map(|name| role(name));
        let inside: Vec<Role> = inside.collect::<Result<_, _>>()?;
        let is_owner = inside.contains(&Role::Owner);
        let groups: Vec<String> = row.try_get("groups")?;
        Ok(Self(MembershipRow {
            id,
            organization,
            ended_at: row.try_get("ended_at")?,
            shown: name
                .zip(title)
                .zip(stored)
                .map(|((name, title), stored)| OrganizationRow {
                    name,
                    title,
                    rules: rules(organization, &stored).for_member(id, is_owner),
                }),
            inside,
            groups: groups.into_iter().collect(),
            access: row.try_get("access")?,
        }))
    }
}

impl Tx<AsPerson> {
    /// All of the person's memberships. What an ended one led to is behind the walls.
    ///
    /// Each part is looked up for what was found before it. `OFFSET 0` keeps Postgres to that: by an old
    /// count it read who belongs to any organization at all.
    async fn membership_rows(&mut self, app: Option<AppId>) -> Result<Vec<MembershipRow>> {
        let rows: Vec<Read<MembershipRow>> = sqlx::query_as(
            "SELECT m.id, m.organization_id, m.ended_at, o.name::text, o.title::text, o.rules,
                ARRAY(
                    SELECT r.key::text FROM membership_roles h
                    JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                    WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                        AND r.app_id IS NULL
                ) AS inside,
                ARRAY(
                    SELECT g.name::text FROM group_members i
                    JOIN groups g ON g.organization_id = i.organization_id AND g.id = i.group_id
                    WHERE i.organization_id = m.organization_id AND i.membership_id = m.id
                ) AS groups,
                ARRAY(
                    SELECT r.key::text FROM (
                        SELECT role_id FROM access
                        WHERE organization_id = m.organization_id AND app_id = $2
                            AND membership_id = m.id
                        UNION ALL
                        SELECT a.role_id FROM (
                            SELECT group_id FROM group_members
                            WHERE organization_id = m.organization_id AND membership_id = m.id
                            OFFSET 0) i
                        CROSS JOIN LATERAL (
                            SELECT role_id FROM access
                            WHERE organization_id = m.organization_id AND app_id = $2
                                AND group_id = i.group_id OFFSET 0) a
                    ) way
                    LEFT JOIN LATERAL (
                        SELECT key FROM roles WHERE app_id = $2 AND id = way.role_id OFFSET 0) r
                        ON true
                ) AS access
            FROM (
                SELECT id, organization_id, ended_at FROM memberships WHERE person_id = $1 OFFSET 0) m
            LEFT JOIN LATERAL (
                SELECT name, title, rules FROM organizations WHERE id = m.organization_id OFFSET 0) o
                ON true
            ORDER BY m.id",
        )
        .bind(self.person())
        .bind(app.map(AppId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        Ok(rows.into_iter().map(|Read(row)| row).collect())
    }

    /// The organizations the person belongs to now, with their rules as they hold for them.
    ///
    /// Every sign-in asks this. Behind the walls a role is found by all that somebody may see, so whether they are an
    /// owner is looked up only where owners are named.
    pub(crate) async fn belongs_to(&mut self) -> Result<Vec<RulesRow>> {
        let rows: Vec<(Uuid, Value, Uuid, bool)> = sqlx::query_as(
            "SELECT o.id, o.rules, m.id, CASE WHEN o.rules ? 'owners_with_passkey' THEN EXISTS (
                SELECT FROM membership_roles h
                JOIN roles r ON r.organization_id = h.organization_id AND r.id = h.role_id
                WHERE h.organization_id = m.organization_id AND h.membership_id = m.id
                    AND r.app_id IS NULL AND r.key = 'owner') ELSE false END
            FROM organizations o
            JOIN memberships m ON m.organization_id = o.id
            WHERE m.person_id = $1 AND m.ended_at IS NULL",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let read = |(id, stored, member, is_owner)| {
            let organization = OrganizationId::from_uuid(id);
            let rules = rules(organization, &stored);
            RulesRow {
                organization,
                rules: rules.for_member(MembershipId::from_uuid(member), is_owner),
            }
        };
        Ok(rows.into_iter().map(read).collect())
    }
}

impl Tx<System> {
    /// The app, and which of the organizations in `memberships` it is open to.
    async fn app_row(
        &mut self,
        id: Option<AppId>,
        memberships: &[MembershipRow],
    ) -> Result<Option<AppRow>> {
        let Some(id) = id else { return Ok(None) };
        let organizations: Vec<Uuid> = memberships
            .iter()
            .map(|row| row.organization.as_uuid())
            .collect();
        let row = sqlx::query(
            "SELECT organization_id, name::text, title::text, disabled_at,
                ARRAY(SELECT s.served_organization_id FROM app_organizations s
                    WHERE s.app_id = a.id AND s.served_organization_id = ANY ($2)) AS serves
            FROM apps a WHERE id = $1",
        )
        .bind(id.as_uuid())
        .bind(organizations)
        .fetch_optional(self.connection())
        .await?;
        let Some(row) = row else { return Ok(None) };
        let serves: Vec<Uuid> = row.try_get("serves")?;
        Ok(Some(AppRow {
            name: Mention {
                id,
                name: row.try_get("name")?,
                title: name_in(&row, "title")?,
            },
            owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
            disabled_at: row.try_get("disabled_at")?,
            serves: serves
                .into_iter()
                .map(OrganizationId::from_uuid)
                .collect::<BTreeSet<_>>(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{
        Decision, Granted, Method, Missing, Place, Proven, Reason, Refused, SecondStep, Sessions,
        SignedInBy, decide_access, decide_again, decide_fully_signed_in, decide_inside,
    };
    use sqlx::Executor;
    use time::OffsetDateTime;

    use super::*;
    use crate::setup;
    use crate::testing::{Fixture, Member, Side};

    /// The same store with a role that no wall holds, so that what is refused is refused by the
    /// queries and the decision alone.
    fn without_walls(fixture: &Fixture) -> Store {
        Store {
            role: setup::Role::Login,
            ..fixture.store.clone()
        }
    }

    fn place(side: &Side, member: &Member) -> Place {
        Place {
            organization: side.organization,
            membership: member.membership,
        }
    }

    async fn decide(
        fixture: &Fixture,
        member: &Member,
        app: AppId,
        through: Option<OrganizationId>,
    ) -> Decision {
        let now = OffsetDateTime::now_utc();
        let mut answers = Vec::new();
        for store in [&fixture.store, &without_walls(fixture)] {
            let answer = decide_access(store, member.person, app, through, member.session, now);
            answers.push(answer.await.unwrap());
        }
        assert_eq!(format!("{:?}", answers[0]), format!("{:?}", answers[1]));
        answers.remove(0)
    }

    /// Whoever signs in is looked up among everybody, and what the others have is not read. That goes for a
    /// database that counted its rows when they were few or none too.
    #[tokio::test]
    async fn a_sign_in_does_not_read_what_everybody_has() {
        const PEOPLE: usize = 5000;
        const TIMES: usize = 12;
        let mut fixture = Fixture::create().await;
        fixture.many_open_many(PEOPLE, 1).await;
        let role = fixture.a.roles.member.as_uuid();
        let more = format!(
            "SET session_replication_role = replica;
            INSERT INTO membership_roles (organization_id, membership_id, role_id)
                SELECT organization_id, id, '{role}' FROM memberships JOIN public.many ON member = id;
            INSERT INTO access (id, organization_id, app_id, membership_id)
                SELECT gen_random_uuid(), organization_id, app_id, membership_id FROM admissions
                JOIN public.many ON member = membership_id;
            INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    session_id, issuer_id, auth_time, methods, admission_id)
                SELECT gen_random_uuid(), organization_id, app_id, membership_id, person_id,
                    gen_random_uuid(), (SELECT id FROM issuers), now(), '{{passkey}}', id
                FROM admissions JOIN public.many ON member = membership_id"
        );
        fixture.database.run(more).await;
        let app = "SELECT app FROM public.opened";
        let app = fixture.database.value(app).await.parse().unwrap();
        let app = AppId::from_uuid(app);
        let now = OffsetDateTime::now_utc();
        let (person, cookie) = (fixture.a.member.person, [1; 32]);
        let start = fixture
            .store
            .start_session(person, SignedInBy::Passkey, cookie, now);
        start.await.unwrap().unwrap();
        // By the third, all of an organization's memberships are still read, a key of theirs for a look-up.
        for (rows, pages, of_indexes) in [(0, 0, 2), (0, 1, 1), (3, 500, 1), (1000, 5000, 5000)] {
            fixture.count_as(rows, pages, of_indexes).await;
            let tables = [
                "group_members",
                "membership_roles",
                "access",
                "app_sessions",
                "people",
            ];
            let mut before = Vec::new();
            for table in tables {
                before.push(fixture.all_read_of(table).await);
            }
            for _ in 0..TIMES {
                let store = &fixture.store;
                let session = store.session(cookie, now).await.unwrap().unwrap();
                let decision = decide_access(store, person, app, None, session.id, now).await;
                assert!(matches!(decision, Ok(Decision::Granted(_))));
                let session = &session;
                let written_for = fixture.a.member.app_session.as_uuid();
                let asked = store.as_person(person, |mut tx| async move {
                    let home = tx.home(session).await?;
                    // What a code or a token is written for.
                    let theirs = sqlx::query_scalar::<_, bool>("SELECT person_app_session($1)");
                    let theirs = theirs.bind(written_for);
                    let theirs = theirs.fetch_one(tx.connection()).await?;
                    Ok((tx, (home.apps.len(), theirs)))
                });
                assert_eq!(asked.await, Ok((2, true)));
            }
            for (table, before) in tables.into_iter().zip(before) {
                let read = fixture.all_read_of(table).await - before;
                assert!(
                    read < 100 * TIMES,
                    "{rows} rows on {pages} pages, {of_indexes} of indexes: {read} of {table}"
                );
            }
        }
    }

    async fn granted(fixture: &Fixture, member: &Member, app: AppId) -> Granted {
        match decide(fixture, member, app, None).await {
            Decision::Granted(granted) => granted,
            other => panic!("{other:?}"),
        }
    }

    async fn refused(fixture: &Fixture, member: &Member, app: AppId) -> (Reason, Vec<Place>) {
        match decide(fixture, member, app, None).await {
            Decision::Refused(refused) => (refused.reason, refused.places),
            other => panic!("{other:?}"),
        }
    }

    /// Lets a member of `side` open an app, which another organization can own.
    async fn give_access(
        fixture: &Fixture,
        side: &Side,
        member: &Member,
        app: AppId,
        role_of: Option<&Side>,
    ) {
        let role = role_of.map_or("NULL".to_owned(), |of| format!("'{}'", of.app_role));
        fixture
            .database
            .run(format!(
                "INSERT INTO access (id, organization_id, app_id, role_id, membership_id)
                VALUES (gen_random_uuid(), '{}', '{app}', {role}, '{}')",
                side.organization, member.membership
            ))
            .await;
    }

    #[tokio::test]
    async fn access_is_granted_directly_by_group_and_through_a_served_organization() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let editor = BTreeSet::from(["editor".to_owned()]);
        let staff = BTreeSet::from(["staff".to_owned()]);

        let direct = granted(&fixture, &a.admin, a.app).await;
        assert_eq!(direct.place(), place(a, &a.admin));
        assert_eq!(direct.person(), a.admin.person);
        assert_eq!(direct.session(), Some(a.admin.session));
        assert_eq!(
            (direct.app().id, direct.app_owner()),
            (a.app, a.organization)
        );
        let app = direct.app();
        assert_eq!((app.name.as_str(), app.title.as_str()), ("wiki", "Wiki"));
        assert_eq!(direct.roles(), &editor);
        assert_eq!(direct.groups(), Some(&BTreeSet::new()));
        assert_eq!(direct.proofs().len(), 1);

        let by_group = granted(&fixture, &a.member, a.app).await;
        assert_eq!(by_group.place(), place(a, &a.member));
        let told = (by_group.roles(), by_group.groups());
        assert_eq!(told, (&editor, Some(&staff)));

        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        give_access(&fixture, b, &b.admin, a.app, Some(a)).await;
        give_access(&fixture, b, &b.member, a.app, None).await;
        let served = granted(&fixture, &b.admin, a.app).await;
        assert_eq!(served.place(), place(b, &b.admin));
        assert_eq!(served.app_owner(), a.organization);
        assert_eq!(served.roles(), &editor);
        let without_role = granted(&fixture, &b.member, a.app).await;
        assert_eq!(without_role.roles(), &BTreeSet::new());
        // They are in a group of the same name there, which is not the app's owner's.
        assert_eq!(without_role.groups(), None);
    }

    #[tokio::test]
    async fn each_reason_to_refuse_is_found() {
        let fixture = Fixture::create().await;
        let (a, b, database) = (&fixture.a, &fixture.b, &fixture.database);
        let missing = |missing| (Reason::ProofMissing(missing), vec![]);

        assert_eq!(
            refused(&fixture, &b.member, a.app).await,
            (Reason::NotAMember, vec![])
        );
        assert_eq!(
            refused(&fixture, &a.ended, a.app).await,
            (Reason::Ended, vec![place(a, &a.ended)])
        );
        // An ended membership elsewhere has nothing to do with this app.
        assert_eq!(
            refused(&fixture, &a.ended, b.app).await,
            (Reason::NotAMember, vec![])
        );
        assert_eq!(
            refused(&fixture, &a.member, AppId::new()).await,
            (Reason::AppOff, vec![])
        );

        // Somebody else's session.
        let mixed = Member {
            session: a.admin.session,
            ..copy(&a.member)
        };
        let no_session = missing(Missing::SignIn);
        assert_eq!(refused(&fixture, &mixed, a.app).await, no_session);

        // What is left of access that was given to the group alone.
        database.run("DELETE FROM group_members").await;
        assert_eq!(
            refused(&fixture, &a.member, a.app).await,
            (Reason::NoAccess, vec![place(a, &a.member)])
        );

        // From here on each is about the admin, who had access all along.
        drop(granted(&fixture, &a.admin, a.app).await);
        let at_a = vec![place(a, &a.admin)];
        let (id, session) = (a.admin.person.as_uuid(), a.admin.session.as_uuid());
        for (spoil, repair, expected) in [
            (
                // This ends the sessions too, and it is refused without that as well.
                format!(
                    "SET session_replication_role = replica;
                    UPDATE people SET disabled_at = now() WHERE id = '{id}'"
                ),
                format!("UPDATE people SET disabled_at = NULL WHERE id = '{id}'"),
                (Reason::Disabled, vec![]),
            ),
            (
                format!("UPDATE apps SET disabled_at = now() WHERE id = '{}'", a.app),
                format!("UPDATE apps SET disabled_at = NULL WHERE id = '{}'", a.app),
                (Reason::AppOff, vec![]),
            ),
            // What was seen of them in the organization's apps, and then without that.
            (
                format!(
                    "UPDATE session_presence SET last_seen_at = now() - interval '86401 seconds'
                    WHERE session_id = '{session}'"
                ),
                format!(
                    "UPDATE session_presence SET last_seen_at = now() WHERE session_id = '{session}'"
                ),
                (Reason::ProofMissing(Missing::SignIn), at_a.clone()),
            ),
            (
                format!(
                    "UPDATE session_presence SET idle_seconds = 86400 WHERE session_id = '{session}'"
                ),
                format!("DELETE FROM session_presence WHERE session_id = '{session}'"),
                (Reason::ProofMissing(Missing::SignIn), at_a.clone()),
            ),
            (
                format!(
                    "UPDATE sessions SET last_seen_at = now() - interval '86401 seconds' WHERE id = '{session}'"
                ),
                format!("UPDATE sessions SET last_seen_at = now() WHERE id = '{session}'"),
                (Reason::ProofMissing(Missing::SignIn), at_a.clone()),
            ),
            (
                format!("UPDATE sessions SET idle_seconds = 86400 WHERE id = '{session}'"),
                format!("UPDATE sessions SET idle_seconds = 86399 WHERE id = '{session}'"),
                (Reason::ProofMissing(Missing::SignIn), at_a.clone()),
            ),
            (
                format!(
                    "UPDATE session_proofs SET idle_seconds = 86400 WHERE session_id = '{session}'"
                ),
                format!(
                    "UPDATE session_proofs SET idle_seconds = 86399 WHERE session_id = '{session}'"
                ),
                (Reason::ProofMissing(Missing::SignIn), at_a.clone()),
            ),
            (
                format!(
                    "UPDATE session_proofs SET passkey_id = NULL, method = 'password' WHERE session_id = '{session}'"
                ),
                format!(
                    "UPDATE session_proofs SET method = 'passkey' WHERE session_id = '{session}'"
                ),
                (Reason::ProofMissing(Missing::SecondStep), at_a.clone()),
            ),
            (
                format!(
                    r#"UPDATE organizations SET rules = '{{"methods":["outside_login"]}}' WHERE id = '{}'"#,
                    a.organization
                ),
                format!(
                    "UPDATE organizations SET rules = '{{}}' WHERE id = '{}'",
                    a.organization
                ),
                (
                    Reason::ProofMissing(Missing::Method(BTreeSet::from([Method::OutsideLogin]))),
                    at_a,
                ),
            ),
        ] {
            database.run(spoil.clone()).await;
            assert_eq!(
                refused(&fixture, &a.admin, a.app).await,
                expected,
                "{spoil}"
            );
            database.run(repair.clone()).await;
            drop(granted(&fixture, &a.admin, a.app).await);
        }

        // What ends a session is not repaired, so each has one of its own.
        for (end, cookie) in [("expires_at", [1; 32]), ("revoked_at", [2; 32])] {
            let by = SignedInBy::Passkey;
            let now = OffsetDateTime::now_utc();
            let start = fixture.store.start_session(a.admin.person, by, cookie, now);
            let session = start.await.unwrap().unwrap();
            let admin = Member {
                session,
                ..copy(&a.admin)
            };
            drop(granted(&fixture, &admin, a.app).await);
            let id = session.as_uuid();
            database
                .run(format!(
                    "UPDATE sessions SET {end} = now() - interval '1 second' WHERE id = '{id}'"
                ))
                .await;
            assert_eq!(refused(&fixture, &admin, a.app).await, no_session, "{end}");
        }
    }

    async fn again(fixture: &Fixture, member: &Member) -> Result<Granted, Refused> {
        let now = OffsetDateTime::now_utc();
        let mut answers = Vec::new();
        for store in [&fixture.store, &without_walls(fixture)] {
            let answer = decide_again(store, member.person, member.app_session, now);
            answers.push(answer.await.unwrap());
        }
        assert_eq!(format!("{:?}", answers[0]), format!("{:?}", answers[1]));
        answers.remove(0)
    }

    #[tokio::test]
    async fn a_sign_in_to_an_app_holds_until_something_ends_it() {
        let fixture = Fixture::create().await;
        let (a, database) = (&fixture.a, &fixture.database);
        let refused = async |member: &Member| {
            let refused = again(&fixture, member).await.unwrap_err();
            (refused.reason, refused.places)
        };
        let granted = again(&fixture, &a.member).await.unwrap();
        assert_eq!(granted.app().id, a.app);
        assert_eq!(granted.place(), place(a, &a.member));
        assert_eq!(granted.session(), Some(a.member.session));
        assert_eq!(granted.roles().len(), 1);
        let passkey = Proven::SignIn(SignedInBy::Passkey);
        let proven: Vec<_> = granted.proofs().iter().map(|proof| proof.proven).collect();
        assert_eq!(proven, [passkey]);

        // An app's sign-in is only its person's.
        let mixed = Member {
            app_session: a.admin.app_session,
            ..copy(&a.member)
        };
        let over = (Reason::ProofMissing(Missing::SignIn), vec![]);
        assert_eq!(refused(&mixed).await, over);
        assert_eq!(refused(&a.ended).await, over);

        // It outlasts the time of the browser's session, also when that is gone with its proofs.
        database.run("UPDATE sessions SET expires_at = now()").await;
        drop(again(&fixture, &a.member).await.unwrap());
        database.run("DELETE FROM sessions").await;
        assert_eq!(again(&fixture, &a.member).await.unwrap().session(), None);

        // The rules of today hold for a sign-in of before.
        let at_a = vec![place(a, &a.member)];
        // It was two hours ago. Nothing but a test can say so of one that is there.
        let earlier = "ALTER TABLE app_sessions DISABLE TRIGGER USER;
            UPDATE app_sessions SET auth_time = now() - interval '2 hours';
            ALTER TABLE app_sessions ENABLE TRIGGER USER";
        database.run(earlier).await;
        for (rules, missing) in [
            (r#"{"longest_hours":1}"#, Missing::SignIn),
            (
                r#"{"methods":["outside_login"]}"#,
                Missing::Method(BTreeSet::from([Method::OutsideLogin])),
            ),
        ] {
            let sql = format!("UPDATE organizations SET rules = '{rules}'");
            database.run(sql).await;
            let expected = (Reason::ProofMissing(missing), at_a.clone());
            assert_eq!(refused(&a.member).await, expected);
        }
        // Everything there is can be read back, and an outside login is the organization's own.
        let methods = "'{passkey,password,totp,recovery_code,email_code,outside_login}'";
        database
            .run(format!(
                "INSERT INTO app_sessions (id, organization_id, app_id, membership_id, person_id,
                    issuer_id, auth_time, methods, outside_editions)
                SELECT person_id, organization_id, app_id, membership_id, person_id, issuer_id,
                    now(), {methods}, '{{{}}}'
                FROM app_sessions WHERE id = '{}'",
                a.outside.edition, a.member.app_session
            ))
            .await;
        let every = Member {
            app_session: AppSessionId::from_uuid(a.member.person.as_uuid()),
            ..copy(&a.member)
        };
        let granted = again(&fixture, &every).await.unwrap();
        assert_eq!(granted.proofs().len(), 6);
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(a.outside));
        assert!(granted.proofs().iter().any(|proof| proof.proven == outside));

        database.run("UPDATE organizations SET rules = '{}'").await;
        database.run("DELETE FROM group_members").await;
        assert_eq!(refused(&a.member).await, (Reason::NoAccess, at_a));
        drop(again(&fixture, &a.admin).await.unwrap());
        // Disabling someone ends this, and it is refused without that as well.
        let disable = "UPDATE people SET disabled_at = now()";
        database
            .run(format!("SET session_replication_role = replica; {disable}"))
            .await;
        assert_eq!(refused(&a.admin).await, (Reason::Disabled, vec![]));
        database
            .run(format!("UPDATE people SET disabled_at = NULL; {disable}"))
            .await;
        assert_eq!(refused(&a.admin).await, over);
    }

    fn copy(member: &Member) -> Member {
        Member { ..*member }
    }

    #[tokio::test]
    async fn someone_with_two_ways_in_chooses_one() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        assert_eq!(
            granted(&fixture, &a.shared, a.app).await.place(),
            place(a, &a.shared)
        );
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        give_access(&fixture, b, &b.shared, a.app, None).await;

        let Decision::Choose(choices) = decide(&fixture, &a.shared, a.app, None).await else {
            panic!("no choice was offered");
        };
        let offered: Vec<_> = choices
            .iter()
            .map(|choice| (choice.place, choice.title.as_str()))
            .collect();
        assert_eq!(
            offered,
            [
                (place(a, &a.shared), "Organization a"),
                (place(b, &b.shared), "Organization b")
            ]
        );
        for (side, member, roles) in [(a, &a.shared, 1), (b, &b.shared, 0)] {
            let through = Some(side.organization);
            match decide(&fixture, member, a.app, through).await {
                Decision::Granted(granted) => {
                    assert_eq!(granted.place(), place(side, member));
                    assert_eq!(granted.roles().len(), roles);
                }
                other => panic!("{other:?}"),
            }
        }
    }

    /// The person in both organizations has a proof from an outside login of each.
    #[tokio::test]
    async fn a_proof_from_another_organizations_login_does_not_count() {
        let fixture = Fixture::create().await;
        let (a, b, database) = (&fixture.a, &fixture.b, &fixture.database);
        database
            .run(format!(
                r#"UPDATE organizations SET rules = '{{"methods":["outside_login"]}}';
                DELETE FROM session_proofs WHERE organization_id = '{}'"#,
                b.organization
            ))
            .await;
        let granted = granted(&fixture, &a.shared, a.app).await;
        let mine = Proven::SignIn(SignedInBy::OutsideLogin(a.outside));
        assert!(granted.proofs().iter().any(|proof| proof.proven == mine));
        let outside = Missing::Method(BTreeSet::from([Method::OutsideLogin]));
        assert_eq!(
            refused(&fixture, &b.shared, b.app).await,
            (Reason::ProofMissing(outside), vec![place(b, &b.shared)])
        );
    }

    #[tokio::test]
    async fn rules_that_cannot_be_read_let_nobody_in_there_and_shut_nothing_else() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        fixture
            .database
            .run(format!(
                r#"UPDATE organizations SET rules = '{{"only_on_mondays":true}}' WHERE id = '{}'"#,
                b.organization
            ))
            .await;
        let nobody = Reason::ProofMissing(Missing::Method(BTreeSet::new()));
        for member in [&b.admin, &b.shared] {
            let (reason, _) = refused(&fixture, member, b.app).await;
            assert_eq!(reason, nobody);
        }
        assert_eq!(
            granted(&fixture, &a.shared, a.app).await.place(),
            place(a, &a.shared)
        );
        // Signing in, being there and proving more go on as well.
        let now = OffsetDateTime::now_utc();
        let start = store.start_session(fixture.shared, SignedInBy::Password, [1; 32], now);
        let session = start.await.unwrap().unwrap();
        assert!(store.session([1; 32], now).await.unwrap().is_some());
        let totp = Proven::SecondStep(SecondStep::Totp);
        let step_up = store.step_up(fixture.shared, session, totp, [2; 32], now);
        assert!(step_up.await.unwrap().is_some());
    }

    /// The same as in `core`, with what the store hands over for each of the two.
    #[tokio::test]
    async fn one_outside_login_tells_nothing_of_another_organization() {
        let fixture = Fixture::create().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &fixture.store);
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        give_access(&fixture, b, &b.shared, a.app, None).await;
        fixture
            .database
            .run(format!(
                r#"UPDATE organizations SET rules = '{{"methods":["outside_login","passkey"]}}';
                UPDATE organizations SET rules = '{{"methods":["outside_login"],"longest_hours":999}}' WHERE id = '{}'"#,
                b.organization
            ))
            .await;
        let now = OffsetDateTime::now_utc();
        let by = SignedInBy::OutsideLogin(a.outside);
        let mut answers = Vec::new();
        for (member, cookie) in [(&a.member, 1), (&a.shared, 2)] {
            let start = store.start_session(member.person, by, [cookie; 32], now);
            let session = start.await.unwrap().unwrap();
            let decide = async |app, through| {
                decide_access(store, member.person, app, through, session, now)
                    .await
                    .unwrap()
            };
            let Decision::Granted(granted) = decide(a.app, None).await else {
                panic!("not granted");
            };
            assert_eq!(granted.place(), place(a, member));
            answers.push(format!(
                "{:?} {:?} {:?} {}",
                decide(b.app, None).await,
                decide(a.app, Some(b.organization)).await,
                decide_inside(store, member.person, b.organization, session, now)
                    .await
                    .unwrap(),
                // How long it lasts would tell as well.
                fixture
                    .database
                    .value(format!(
                        "SELECT expires_at FROM sessions WHERE id = '{}'",
                        session.as_uuid()
                    ))
                    .await
            ));
        }
        assert_eq!(answers[0], answers[1]);
        assert_eq!(answers[0].matches("AnotherWay").count(), 3, "{answers:?}");
        assert_eq!(answers[0].matches("places: []").count(), 3);
    }

    #[tokio::test]
    async fn a_password_alone_changes_no_way_to_sign_in() {
        let fixture = Fixture::create().await;
        let (store, person) = (&fixture.store, fixture.shared);
        let now = OffsetDateTime::now_utc();
        let decide = async |session| {
            let full = decide_fully_signed_in(store, person, session, now).await;
            full.unwrap()
        };
        let start = store.start_session(person, SignedInBy::Password, [1; 32], now);
        let half = start.await.unwrap().unwrap();
        let refused = decide(half).await.unwrap_err();
        assert_eq!(refused.reason, Missing::SecondStep.into());
        assert_eq!(refused.places, []);
        let totp = Proven::SecondStep(SecondStep::Totp);
        let step_up = store.step_up(person, half, totp, [2; 32], now);
        let full = step_up.await.unwrap().unwrap();
        let answer = decide(full).await.unwrap();
        assert_eq!((answer.person(), answer.session()), (person, full));
        // Nor does the session that was replaced, or another person's.
        for session in [half, fixture.a.admin.session] {
            let refused = decide(session).await.unwrap_err();
            assert_eq!(refused.reason, Missing::SignIn.into());
        }
    }

    #[tokio::test]
    async fn only_members_act_inside_an_organization_and_as_what_they_are() {
        let fixture = Fixture::create().await;
        let (a, b) = (&fixture.a, &fixture.b);
        let now = OffsetDateTime::now_utc();
        for store in [&fixture.store, &without_walls(&fixture)] {
            let decide = async |member: &Member, side: &Side| {
                decide_inside(store, member.person, side.organization, member.session, now)
                    .await
                    .unwrap()
            };
            for (member, role) in [(&a.admin, Role::Admin), (&a.shared, Role::Member)] {
                let acting = decide(member, a).await.unwrap();
                assert_eq!(acting.role(), role);
                assert_eq!(acting.organization(), a.organization);
                assert_eq!(
                    acting.actor(),
                    hallkeep_core::Actor::Person(member.membership)
                );
            }
            for (member, side, reason) in [
                (&a.admin, b, Reason::NotAMember),
                (&a.ended, a, Reason::Ended),
            ] {
                let refused = decide(member, side).await.unwrap_err();
                assert_eq!(refused.reason, reason);
            }
        }
    }

    /// Everything changes in the middle of reading, and the answer is as before all of it.
    #[tokio::test]
    async fn the_rows_for_a_decision_are_from_one_moment() {
        for of_app in [false, true] {
            let fixture = Fixture::create().await;
            let (database, store, a) = (&fixture.database, &fixture.store, &fixture.a);
            let member = &a.member;
            let read = async || {
                if of_app {
                    let rows = store
                        .app_session_rows(member.person, member.app_session)
                        .await;
                    format!("{:?}", rows.unwrap())
                } else {
                    let rows = store
                        .access_rows(member.person, member.session, Some(a.app))
                        .await;
                    format!("{:?}", rows.unwrap())
                }
            };
            let before = read().await;
            let mut other = database.superuser().await;
            // The session is read first, and then this holds up the memberships.
            other
                .execute("BEGIN; LOCK TABLE memberships IN ACCESS EXCLUSIVE MODE")
                .await
                .unwrap();
            let change = async {
                database.until_one_waits().await;
                let change =
                    "UPDATE apps SET disabled_at = CASE WHEN disabled_at IS NULL THEN now() END;
                    UPDATE memberships SET name = name || '!';
                    UPDATE groups SET name = name || 'x';
                    COMMIT";
                other.execute(change).await.unwrap();
            };
            let (during, ()) = tokio::join!(read(), change);
            assert_eq!(during, before);
            assert_ne!(read().await, before);
        }
    }

    #[tokio::test]
    async fn what_is_judged_is_from_one_moment() {
        let fixture = Fixture::create().await;
        let (database, member) = (&fixture.database, &fixture.a.member);
        let scope = AsPerson::new(member.person);
        let store = &fixture.store;
        let unchanged = store.run(Mode::OneMoment, scope, |mut tx| async move {
            let before = tx.session_row(member.session).await?;
            database.run("UPDATE people SET disabled_at = now()").await;
            let after = tx.session_row(member.session).await?;
            Ok((tx, before == after))
        });
        assert!(unchanged.await.unwrap());
        let changed = store.run(Mode::Changes, scope, |mut tx| async move {
            let before = tx.session_row(member.session).await?;
            database.run("UPDATE people SET disabled_at = NULL").await;
            let after = tx.session_row(member.session).await?;
            Ok((tx, before != after))
        });
        assert!(changed.await.unwrap());

        let write = store.run(Mode::OneMoment, scope, |mut tx| async move {
            tx.connection()
                .execute("UPDATE sessions SET revoked_at = now()")
                .await?;
            Ok((tx, ()))
        });
        let read_only = "25006".to_owned();
        assert_eq!(write.await, Err(crate::Error::Refused { state: read_only }));
    }
}
