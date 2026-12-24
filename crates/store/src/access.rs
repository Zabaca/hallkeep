//! What the decision on who gets in is made from. Nothing is judged here: see the documentation of
//! `core`.

use std::collections::BTreeSet;

use hallkeep_core::{
    AccessRows, AccessStorage, AppId, AppRow, AppSessionId, AppSessionRows, MembershipId,
    MembershipRow, Named, OrganizationId, OrganizationRow, PersonId, Role, Rules, RulesRow,
    SessionId,
};
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use sqlx::{Error as SqlError, FromRow, Row};
use uuid::Uuid;

use crate::Store;
use crate::error::Result;
use crate::scope::{AsPerson, Mode, System, Tx};

impl AccessStorage for Store {
    async fn access_rows(
        &self,
        person: PersonId,
        session: SessionId,
        app: Option<AppId>,
    ) -> Result<AccessRows> {
        self.run(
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
        )
        .await
    }

    async fn app_session_rows(
        &self,
        person: PersonId,
        app_session: AppSessionId,
    ) -> Result<AppSessionRows> {
        self.run(
            Mode::OneMoment,
            AsPerson::new(person),
            |mut tx| async move {
                let (app, app_session) = tx.app_session_row(app_session).await?.unzip();
                let memberships = tx.membership_rows(app).await?;
                let mut tx = tx.enter(System::FindApp).await?;
                let rows = AppSessionRows {
                    app_session,
                    app: tx.app_row(app, &memberships).await?,
                    memberships,
                };
                Ok((tx, rows))
            },
        )
        .await
    }
}

/// A role as it is stored. Only the roles of [`Role`] fit in the table.
pub(crate) fn role(name: &str) -> Result<Role, SqlError> {
    Role::from_name(name).ok_or_else(|| SqlError::Decode("a role that is not known".into()))
}

struct Read<T>(T);

impl FromRow<'_, PgRow> for Read<MembershipRow> {
    fn from_row(row: &PgRow) -> Result<Self, SqlError> {
        let title: Option<String> = row.try_get("title")?;
        let rules: Option<Json<Rules>> = row.try_get("rules")?;
        let inside: Vec<String> = row.try_get("inside")?;
        let groups: Vec<String> = row.try_get("groups")?;
        Ok(Self(MembershipRow {
            id: MembershipId::from_uuid(row.try_get("id")?),
            organization: OrganizationId::from_uuid(row.try_get("organization_id")?),
            ended_at: row.try_get("ended_at")?,
            shown: title
                .zip(rules)
                .map(|(title, Json(rules))| OrganizationRow { title, rules }),
            inside: inside
                .iter()
                .map(|name| role(name))
                .collect::<Result<_, _>>()?,
            groups: groups.into_iter().collect(),
            access: row.try_get("access")?,
        }))
    }
}

impl Tx<AsPerson> {
    /// All of the person's memberships. What an ended one led to is behind the walls.
    async fn membership_rows(&mut self, app: Option<AppId>) -> Result<Vec<MembershipRow>> {
        let rows: Vec<Read<MembershipRow>> = sqlx::query_as(
            "SELECT m.id, m.organization_id, m.ended_at, o.title::text, o.rules,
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
                    SELECT r.key::text FROM access a
                    LEFT JOIN roles r ON r.app_id = a.app_id AND r.id = a.role_id
                    WHERE a.organization_id = m.organization_id AND a.app_id = $2
                        AND (a.membership_id = m.id OR a.group_id IN (
                            SELECT i.group_id FROM group_members i
                            WHERE i.organization_id = m.organization_id
                                AND i.membership_id = m.id))
                ) AS access
            FROM memberships m LEFT JOIN organizations o ON o.id = m.organization_id
            WHERE m.person_id = $1 ORDER BY m.id",
        )
        .bind(self.person())
        .bind(app.map(AppId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        Ok(rows.into_iter().map(|Read(row)| row).collect())
    }

    /// The organizations the person belongs to now, with their rules.
    pub(crate) async fn belongs_to(&mut self) -> Result<Vec<RulesRow>> {
        let rows: Vec<(Uuid, Json<Rules>)> = sqlx::query_as(
            "SELECT o.id, o.rules FROM organizations o
            JOIN memberships m ON m.organization_id = o.id
            WHERE m.person_id = $1 AND m.ended_at IS NULL",
        )
        .bind(self.person())
        .fetch_all(self.connection())
        .await?;
        let read = |(organization, Json(rules))| RulesRow {
            organization: OrganizationId::from_uuid(organization),
            rules,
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
            "SELECT organization_id, title::text, disabled_at,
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
            name: Named {
                id,
                name: row.try_get("title")?,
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
        Decision, Granted, Method, Missing, Place, Proven, Reason, Refused, Sessions, SignedInBy,
        decide_access, decide_again, decide_inside,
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
        assert_eq!(direct.app().name, "Wiki");
        assert_eq!(direct.roles(), &editor);
        assert_eq!(direct.groups(), &BTreeSet::new());
        assert_eq!(direct.proofs().len(), 1);

        let by_group = granted(&fixture, &a.member, a.app).await;
        assert_eq!(by_group.place(), place(a, &a.member));
        assert_eq!((by_group.roles(), by_group.groups()), (&editor, &staff));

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
        assert_eq!(without_role.groups(), &staff);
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
                format!("UPDATE people SET disabled_at = now() WHERE id = '{id}'"),
                format!("UPDATE people SET disabled_at = NULL WHERE id = '{id}'"),
                (Reason::Disabled, vec![]),
            ),
            (
                format!("UPDATE apps SET disabled_at = now() WHERE id = '{}'", a.app),
                format!("UPDATE apps SET disabled_at = NULL WHERE id = '{}'", a.app),
                (Reason::AppOff, vec![]),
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
                    "UPDATE session_proofs SET method = 'password' WHERE session_id = '{session}'"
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

        // It outlasts the browser's session, also when that is gone with its proofs.
        database.run("UPDATE sessions SET revoked_at = now()").await;
        drop(again(&fixture, &a.member).await.unwrap());
        database.run("DELETE FROM sessions").await;
        assert_eq!(again(&fixture, &a.member).await.unwrap().session(), None);

        // The rules of today hold for a sign-in of before.
        let at_a = vec![place(a, &a.member)];
        for (rules, missing) in [
            (r#"{"longest_hours":0}"#, Missing::SignIn),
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
                    issuer_id, auth_time, methods)
                SELECT person_id, organization_id, app_id, membership_id, person_id, issuer_id,
                    now(), {methods}
                FROM app_sessions WHERE id = '{}'",
                a.member.app_session
            ))
            .await;
        let every = Member {
            app_session: AppSessionId::from_uuid(a.member.person.as_uuid()),
            ..copy(&a.member)
        };
        let granted = again(&fixture, &every).await.unwrap();
        assert_eq!(granted.proofs().len(), 6);
        let outside = Proven::SignIn(SignedInBy::OutsideLogin(a.organization));
        assert!(granted.proofs().iter().any(|proof| proof.proven == outside));

        database.run("UPDATE organizations SET rules = '{}'").await;
        database.run("DELETE FROM group_members").await;
        assert_eq!(refused(&a.member).await, (Reason::NoAccess, at_a));
        drop(again(&fixture, &a.admin).await.unwrap());
        database.run("UPDATE people SET disabled_at = now()").await;
        assert_eq!(refused(&a.admin).await, (Reason::Disabled, vec![]));
        database
            .run("UPDATE app_sessions SET ended_at = now() WHERE ended_at IS NULL")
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
        let mine = Proven::SignIn(SignedInBy::OutsideLogin(a.organization));
        assert!(granted.proofs().iter().any(|proof| proof.proven == mine));
        let outside = Missing::Method(BTreeSet::from([Method::OutsideLogin]));
        assert_eq!(
            refused(&fixture, &b.shared, b.app).await,
            (Reason::ProofMissing(outside), vec![place(b, &b.shared)])
        );
    }

    #[tokio::test]
    async fn rules_that_cannot_be_read_let_nobody_in() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        fixture
            .database
            .run(r#"UPDATE organizations SET rules = '{"only_on_mondays":true}'"#)
            .await;
        let now = OffsetDateTime::now_utc();
        let (person, session) = (a.admin.person, a.admin.session);
        let answer = decide_access(&fixture.store, person, a.app, None, session, now).await;
        assert_eq!(answer.unwrap_err().code(), "database_refused");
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
