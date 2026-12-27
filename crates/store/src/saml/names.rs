//! What each app was told that somebody is called (ticket 32d). It takes whoever is called so for that person
//! ever after, so nobody comes under a name that was somebody else's before a person has said so.

use hallkeep_core::{AppId, MembershipId, SamlFailure, SamlIdHolder};
use sqlx::Row;
use uuid::Uuid;

use crate::error::Result;
use crate::scope::{InOrganization, Tx};

/// Whose a name is at an app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NameOf {
    Theirs,
    Another,
    /// Nobody was called so yet, or only this person at another app with the same id.
    Nobody,
}

/// The rows `n` of whoever has or had the name $3 at the app $2 of the organization $1, or at another that ever
/// had one of its ids. What that one was told counts here too, since the two can be one and the same: added
/// again, or put in its place while the first is still there.
///
/// The hash is made before the names are looked at. Behind the walls Postgres reads the index only for a
/// comparison that has no function of ours in it.
macro_rules! names_of {
    () => {
        " FROM (SELECT $2::uuid AS id, saml_name($2, $3) AS name
                UNION SELECT k.app_id, saml_name(k.app_id, $3) FROM saml_app_ids k
                WHERE k.organization_id = $1 AND k.entity_id IN (SELECT entity_id FROM saml_app_ids
                        WHERE organization_id = $1 AND app_id = $2)) AS a
            JOIN saml_names n ON n.organization_id = $1 AND n.app_id = a.id
                AND n.name = a.name "
    };
}

impl Tx<InOrganization> {
    /// Whose name this is at the app, and how many had it there one after the other.
    pub(super) async fn saml_name_of(
        &mut self,
        app: AppId,
        name: &str,
        person: Uuid,
    ) -> Result<(NameOf, i32)> {
        // Of the other apps with its id each has a last one, and all of them have to be this person.
        let last: Vec<(bool, bool, i32)> = sqlx::query_as(concat!(
            "SELECT DISTINCT ON (n.app_id) n.app_id = $2, n.person_id = $4, n.turn",
            names_of!(),
            "ORDER BY n.app_id, n.turn DESC"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(name)
        .bind(person)
        .fetch_all(self.connection())
        .await?;
        let own = last.iter().find(|(is_own, ..)| *is_own);
        if let Some((_, is_theirs, turn)) = own {
            let whose = if *is_theirs {
                NameOf::Theirs
            } else {
                NameOf::Another
            };
            return Ok((whose, *turn));
        }
        let is_anothers = if last.is_empty() {
            // The app can know the organization's people from before Hallkeep, by the address that they have
            // here, or had when they left.
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM memberships WHERE organization_id = $1
                    AND person_id <> $2 AND address_key = saml_fold($3))",
            )
            .bind(self.organization())
            .bind(person)
            .bind(name)
            .fetch_one(self.connection())
            .await?
        } else {
            last.iter().any(|(_, is_theirs, _)| !is_theirs)
        };
        let whose = if is_anothers {
            NameOf::Another
        } else {
            NameOf::Nobody
        };
        Ok((whose, 0))
    }

    /// The next turn is this person's, unless somebody else has just taken it.
    async fn add_saml_name(
        &mut self,
        app: AppId,
        name: &str,
        person: Uuid,
        turns: i32,
    ) -> Result<bool> {
        let added = sqlx::query(
            "INSERT INTO saml_names (organization_id, app_id, name, turn, person_id)
            VALUES ($1, $2, saml_name($2, $3), $4, $5) ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(name)
        .bind(turns + 1)
        .bind(person)
        .execute(self.connection())
        .await?;
        Ok(added.rows_affected() == 1)
    }

    /// Everybody whose name this is or was, the last one last, and whether anybody of another organization is
    /// among them. That is said only of whom the app was told so, and never because somebody elsewhere has
    /// such an address. What `person` would be called themselves is not looked at.
    pub(super) async fn who_had_saml_name(
        &mut self,
        app: AppId,
        name: &str,
        person: Uuid,
    ) -> Result<(Vec<SamlIdHolder>, bool)> {
        let rows = sqlx::query(concat!(
            "SELECT m.id, m.name::text, m.ended_at FROM (
                SELECT person_id, bool_or(is_own) AS is_own, max(turn) AS turn, max(since) AS since
                FROM (SELECT n.person_id, n.app_id = $2 AS is_own, n.turn, n.since",
            names_of!(),
            "UNION ALL SELECT person_id, false, 0, NULL FROM memberships
                    WHERE organization_id = $1 AND person_id <> $4
                        AND address_key = saml_fold($3)
                UNION ALL SELECT s.person_id, false, 0, NULL FROM subjects s
                    JOIN memberships b ON b.organization_id = $1 AND b.person_id = s.person_id
                    WHERE s.organization_id = $1 AND s.person_id <> $4
                        AND s.subject::text = saml_fold($3)) AS found
                GROUP BY person_id) AS h
            LEFT JOIN memberships m ON m.organization_id = $1 AND m.person_id = h.person_id
            ORDER BY h.is_own, h.since NULLS FIRST, h.turn, m.id"
        ))
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(name)
        .bind(person)
        .fetch_all(self.connection())
        .await?;
        let (mut here, mut elsewhere) = (Vec::new(), false);
        for row in rows {
            let id: Option<Uuid> = row.try_get("id")?;
            match id {
                Some(id) => here.push(SamlIdHolder {
                    id: MembershipId::from_uuid(id),
                    name: row.try_get("name")?,
                    left_at: row.try_get("ended_at")?,
                }),
                None => elsewhere = true,
            }
        }
        Ok((here, elsewhere))
    }

    /// The name is this member's from now on. Gives everybody whose it was, if whoever does this has to know
    /// that. They do not where it is what the member is called anyway, or was until this moment.
    pub(super) async fn take_saml_name(
        &mut self,
        app: AppId,
        name: &str,
        member: MembershipId,
        until_now: Option<&str>,
    ) -> Result<Vec<SamlIdHolder>> {
        let (person, is_own): (Uuid, bool) = sqlx::query_as(
            "SELECT m.person_id, m.address_key = saml_fold($3)
                OR coalesce(saml_fold($4) = saml_fold($3), false)
                OR EXISTS (SELECT FROM subjects s WHERE s.organization_id = $1
                    AND s.person_id = m.person_id AND s.subject::text = saml_fold($3))
            FROM memberships m WHERE m.organization_id = $1 AND m.id = $2",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .bind(name)
        .bind(until_now)
        .fetch_one(self.connection())
        .await?;
        // Once more when somebody opened the app under it meanwhile. Only the first turn is taken like that:
        // whoever gives a name holds the app.
        for _ in 0..2 {
            let (whose, turns) = self.saml_name_of(app, name, person).await?;
            let (had, elsewhere) = self.who_had_saml_name(app, name, person).await?;
            if elsewhere {
                return Err(SamlFailure::PersonIdElsewhere.into());
            }
            if whose == NameOf::Theirs {
                return Ok(if is_own { Vec::new() } else { had });
            }
            if self.add_saml_name(app, name, person, turns).await? {
                return Ok(had);
            }
        }
        Err(SamlFailure::PersonIdTaken.into())
    }

    /// Whether the name that nobody had is this person's now. Of two at once, the second waits here.
    pub(super) async fn begin_saml_name(
        &mut self,
        app: AppId,
        name: &str,
        person: Uuid,
    ) -> Result<bool> {
        if self.add_saml_name(app, name, person, 0).await? {
            return Ok(true);
        }
        // They can have come twice at once themselves.
        let (whose, _) = self.saml_name_of(app, name, person).await?;
        Ok(whose == NameOf::Theirs)
    }
}

#[cfg(test)]
pub(super) use tests::told;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use hallkeep_core::{
        Acting, Event, Failure, NewSamlApp, NotAllowed, Ref, Risk, Role, SamlApps, SamlChange,
        SamlIdWas, SamlOpened,
    };
    use sqlx::AssertSqlSafe;
    use tokio::sync::Barrier;

    use super::super::tests::{
        BEGUN_HERE, PAGE, add, admin, connection, granted, new, now, of_the_fixture, opened, shown,
        waits,
    };
    use super::*;
    use crate::error::Error;
    use crate::manage::tests::agent;
    use crate::testing::{Fixture, Member, Side, open};

    /// As if the app had been told that this person is called so, as the `turn`th.
    pub async fn told(fixture: &Fixture, side: &Side, name: &str, turn: i32, who: &Member) {
        remember(fixture, side, side.app, name, turn, who).await;
    }

    async fn remember(
        fixture: &Fixture,
        side: &Side,
        app: AppId,
        name: &str,
        turn: i32,
        who: &Member,
    ) {
        let sql = format!(
            "INSERT INTO saml_names (organization_id, app_id, name, turn, person_id)
            VALUES ('{}', '{app}', saml_name('{app}', '{name}'), {turn}, '{}')",
            side.organization,
            who.person.as_uuid()
        );
        fixture.database.run(sql).await;
    }

    /// Both have this address and have shown it. Only one can at a time, so this is as if it went from one to
    /// the other while both were on their way in.
    async fn alike(fixture: &Fixture, one: &Member, other: &Member, address: &str) {
        let sql = format!(
            "DROP INDEX IF EXISTS person_emails_verified_key;
            UPDATE person_emails SET address = '{address}' WHERE person_id IN ('{0}', '{1}');
            UPDATE memberships SET address = '{address}' WHERE person_id IN ('{0}', '{1}')",
            one.person.as_uuid(),
            other.person.as_uuid()
        );
        fixture.database.run(sql).await;
    }

    /// The app of `a` is open to `b`, and these two of `b` have access to it.
    async fn open_to_b(fixture: &Fixture) {
        let (a, b) = (&fixture.a, &fixture.b);
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        for who in [&b.member, &b.admin] {
            let sql = format!(
                "INSERT INTO access (id, organization_id, app_id, role_id, membership_id)
                VALUES (gen_random_uuid(), '{}', '{}', '{}', '{}')",
                b.organization, a.app, a.app_role, who.membership
            );
            fixture.database.run(sql).await;
        }
    }

    fn name(opened: SamlOpened) -> String {
        match opened {
            SamlOpened::Opened(sign_in) => sign_in.name,
            other => panic!("{other:?}"),
        }
    }

    fn whose(done: Result<()>) -> Vec<MembershipId> {
        match done {
            Err(Error::Management(Failure::Saml(SamlFailure::PersonIdWas(who)))) => {
                let SamlIdWas { was, .. } = *who;
                was.iter().map(|was| was.id).collect()
            }
            other => panic!("{other:?}"),
        }
    }

    async fn all_names(fixture: &Fixture) -> String {
        let sql =
            "SELECT string_agg(xmin || ' ' || n::text, ',' ORDER BY n::text) FROM saml_names n";
        fixture.database.value(sql.to_owned()).await
    }

    async fn last_refused(fixture: &Fixture) -> String {
        let sql = "SELECT concat_ws(' ', organization_id, reference, details ->> 'elsewhere',
                (SELECT string_agg(w ->> 'id', ',' ORDER BY n)
                    FROM jsonb_array_elements(details -> 'was') WITH ORDINALITY AS w (w, n)))
            FROM audit_log WHERE kind = 'saml_name_refused' ORDER BY id DESC LIMIT 1";
        fixture.database.value(sql.to_owned()).await
    }

    /// Refusal R44. Whoever has it would be them at the app, and nobody here can say whether that is right.
    #[tokio::test]
    async fn what_somebody_of_another_organization_is_called_is_given_to_nobody() {
        let fixture = shown().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        open_to_b(&fixture).await;
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let member = a.member.membership;
        let elsewhere = Err(SamlFailure::PersonIdElsewhere.into());

        let robin = name(opened(store, a.app, &b.member).await);
        let shout = robin.to_uppercase();
        let set = async |by: &Acting, id: &str, was: &[_]| {
            let set = store.set_saml_person_id(by, &app, member, Some(id), was);
            set.await
        };
        for was in [&[][..], &[b.member.membership], &[member]] {
            assert_eq!(set(&by, &robin, was).await, elsewhere);
            assert_eq!(set(&by, &shout, was).await, elsewhere);
            // It does not get it by waiting.
            assert_eq!(set(&robot, &shout, was).await, elsewhere);
        }
        let freely = "UPDATE organizations SET agents_need_approval = false";
        fixture.database.run(freely).await;
        assert_eq!(set(&robot, &robin, &[]).await, elsewhere);
        let ids = store.saml_person_ids(&by, &app, PAGE).await.unwrap().items;
        assert_eq!(ids, []);

        // It is still so for the same app when it was removed and is added again.
        let notes = "https://notes.example.com";
        let answers = "https://notes.example.com/saml";
        let first = add(store, &by, &new("notes", connection(notes, answers))).await;
        let first = first.unwrap().app.id;
        remember(&fixture, a, first, "robin", 1, &b.member).await;
        let remove = format!("DELETE FROM apps WHERE id = '{first}'");
        fixture.database.run(remove).await;
        let again = add(store, &by, &new("notes", connection(notes, answers))).await;
        let again = Ref::Id(again.unwrap().app.id);
        let set_again = store.set_saml_person_id(&by, &again, member, Some("Robin"), &[]);
        assert_eq!(set_again.await, elsewhere);

        // That somebody elsewhere merely has an address is nothing that anybody learns here.
        let sql = format!(
            "SELECT address::text FROM memberships WHERE id = '{}'",
            b.admin.membership
        );
        let other = fixture.database.value(sql).await;
        set(&by, &other, &[]).await.unwrap();
        // Now it is they who are not let in, and their own organization hears no more than that.
        let refused = opened(store, a.app, &b.admin).await;
        assert_eq!(refused, SamlOpened::AnothersName);
        let logged = last_refused(&fixture).await;
        assert_eq!(logged, format!("{} r-1 false", b.organization));
        assert_eq!(name(opened(store, a.app, &b.member).await), robin);
    }

    /// Refusal R44. The app may know them from before Hallkeep, whether or not they ever opened it here.
    #[tokio::test]
    async fn the_address_of_somebody_who_left_waits_for_a_word_in_new_hands() {
        let fixture = shown().await;
        let (store, a, new) = (&fixture.store, &fixture.a, &fixture.a.member);
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        let address = name(opened(store, a.app, new).await);
        let left = format!(
            "DELETE FROM saml_names; SET session_replication_role = replica;
            UPDATE memberships SET address = upper('{address}') WHERE id = '{}'",
            a.ended.membership
        );
        fixture.database.run(left).await;

        let begun = "SELECT (SELECT count(*) FROM app_sessions) || ' '
            || (SELECT count(*) FROM saml_names)";
        let before = fixture.database.value(begun.to_owned()).await;
        let refused = opened(store, a.app, new).await;
        assert_eq!(refused, SamlOpened::AnothersName);
        assert_eq!(fixture.database.value(begun.to_owned()).await, before);
        let logged = last_refused(&fixture).await;
        let had = a.ended.membership;
        assert_eq!(logged, format!("{} r-1 false {had}", a.organization));

        // Taking it from them first is nothing that anybody could do, so it is asked instead.
        let set = async |id: Option<&str>, was: &[_]| {
            let set = store.set_saml_person_id(&by, &app, new.membership, id, was);
            set.await
        };
        assert_eq!(whose(set(Some(&address), &[]).await), [had]);
        set(Some(&address), &[had]).await.unwrap();
        assert_eq!(name(opened(store, a.app, new).await), address);
        // The word was for the name, and not only for as long as they have it by hand.
        set(None, &[]).await.unwrap();
        assert_eq!(name(opened(store, a.app, new).await), address);

        // Somebody of another organization is not let in under it either.
        open_to_b(&fixture).await;
        let elsewhere = &fixture.b.member;
        let theirs = format!(
            "SET session_replication_role = replica; DELETE FROM saml_names;
            UPDATE memberships SET address = (SELECT upper(address) FROM person_emails
                WHERE person_id = '{}' AND verified_at IS NOT NULL LIMIT 1) WHERE id = '{had}'",
            elsewhere.person.as_uuid()
        );
        fixture.database.run(theirs).await;
        let refused = opened(store, a.app, elsewhere).await;
        assert_eq!(refused, SamlOpened::AnothersName);
    }

    /// Refusal R44. Whoever has it opens what belonged to each of them, so the last one alone is not enough.
    #[tokio::test]
    async fn everybody_who_had_a_name_is_named() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        let (one, two, three) = (&a.member, &a.shared, &a.admin);
        let set = async |by: &Acting, who: &Member, id, was: &[_]| {
            let set = store.set_saml_person_id(by, &app, who.membership, id, was);
            set.await
        };
        set(&by, one, Some("boss"), &[]).await.unwrap();
        set(&by, one, None, &[]).await.unwrap();
        let first = [one.membership];
        set(&by, two, Some("Boss"), &first).await.unwrap();
        set(&by, two, None, &[]).await.unwrap();
        let both = [one.membership, two.membership];
        for named in [&[][..], &both[..1], &both[1..]] {
            assert_eq!(whose(set(&by, three, Some("BOSS"), named).await), both);
        }

        // What was an owner's takes an owner, also when others had it since.
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let owner = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{}', '{}')",
            a.organization, one.membership, a.roles.owner
        );
        fixture.database.run(owner).await;
        let above = Err(NotAllowed::AboveOwnRole.into());
        for by in [&by, &robot] {
            assert_eq!(set(by, three, Some("boss"), &both).await, above);
        }
        let runs_it = Acting::operator(a.organization);
        set(&runs_it, three, Some("boss"), &both).await.unwrap();
        let logged =
            "SELECT string_agg(w ->> 'id', ' ' ORDER BY n) FROM (SELECT details FROM audit_log
                WHERE kind = 'saml_person_id_changed' ORDER BY id DESC LIMIT 1) AS l
            CROSS JOIN jsonb_array_elements(details -> 'was') WITH ORDINALITY AS w (w, n)";
        let logged = fixture.database.value(logged.to_owned()).await;
        assert_eq!(logged, format!("{} {}", both[0], both[1]));
    }

    /// Refusal R44. Over two copies, and nobody had the name yet.
    #[tokio::test]
    async fn of_two_at_once_under_one_new_name_one_is_let_in() {
        let fixture = shown().await;
        let (a, b) = (&fixture.a, &fixture.b);
        open_to_b(&fixture).await;
        let other = open(&fixture.database.url()).await;
        for pair in 0..30 {
            alike(
                &fixture,
                &b.member,
                &b.admin,
                &format!("a{pair}@example.com"),
            )
            .await;
            let together = Arc::new(Barrier::new(2));
            let open = async |store: &crate::Store, who| {
                let one = granted(store, a.app, who).await;
                together.wait().await;
                store.open_by_saml(one, BEGUN_HERE, now()).await.unwrap()
            };
            let (first, second) = if pair % 2 == 0 {
                (&b.member, &b.admin)
            } else {
                (&b.admin, &b.member)
            };
            let (one, two) = tokio::join!(open(&fixture.store, first), open(&other, second));
            let (is_in, who, not) = match (&one, &two) {
                (SamlOpened::Opened(_), SamlOpened::AnothersName) => (one, first, second),
                (SamlOpened::AnothersName, SamlOpened::Opened(_)) => (two, second, first),
                both => panic!("{pair}: {both:?}"),
            };
            // It stays like that.
            let is_in = name(is_in);
            assert_eq!(name(opened(&fixture.store, a.app, who).await), is_in);
            let again = opened(&fixture.store, a.app, not).await;
            assert_eq!(again, SamlOpened::AnothersName);
        }
        // The same person twice is no two people.
        alike(&fixture, &b.member, &b.admin, "twice@example.com").await;
        let open = async |store| opened(store, a.app, &b.member).await;
        let (one, two) = tokio::join!(open(&fixture.store), open(&other));
        assert_eq!(name(one), name(two));
    }

    /// Refusal R44. An admin gives a name in the moment in which somebody else opens the app under it.
    #[tokio::test]
    async fn a_name_that_is_given_while_somebody_comes_under_it_is_one_persons() {
        let fixture = shown().await;
        let (a, b) = (&fixture.a, &fixture.b);
        open_to_b(&fixture).await;
        let other = open(&fixture.database.url()).await;
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        for pair in 0..30 {
            let id = format!("b{pair}@example.com");
            alike(&fixture, &b.member, &b.admin, &id).await;
            let one = granted(&other, a.app, &b.member).await;
            let gives = async {
                let member = a.member.membership;
                let set = fixture
                    .store
                    .set_saml_person_id(&by, &app, member, Some(&id), &[]);
                set.await
            };
            let comes = other.open_by_saml(one, BEGUN_HERE, now());
            match tokio::join!(gives, comes) {
                (Ok(()), Ok(SamlOpened::AnothersName)) => {}
                (Err(why), Ok(SamlOpened::Opened(_))) => {
                    assert_eq!(why, SamlFailure::PersonIdElsewhere.into());
                }
                both => panic!("{pair}: {both:?}"),
            }
        }
    }

    #[tokio::test]
    async fn whoever_comes_again_writes_no_name() {
        let fixture = shown().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let before = all_names(&fixture).await;
        let first = name(opened(store, a.app, me).await);
        let after = all_names(&fixture).await;
        assert_ne!(before, after);
        for _ in 0..3 {
            assert_eq!(name(opened(store, a.app, me).await), first);
        }
        assert_eq!(all_names(&fixture).await, after);

        // Two apps that know somebody by the same name do not show that.
        let sql = "SELECT (saml_name(gen_random_uuid(), 'robin')::bytea
            = saml_name(gen_random_uuid(), 'robin')::bytea)::text";
        assert_eq!(fixture.database.value(sql.to_owned()).await, "false");
    }

    /// An app has as many names as it has people, and they are not read through for each who comes.
    #[tokio::test]
    async fn a_name_is_found_without_reading_the_others() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let fill = format!(
            "INSERT INTO saml_names (organization_id, app_id, name, turn, person_id)
            SELECT '{0}', '{1}', saml_name('{1}', 'person ' || n), 1, '{2}'
            FROM generate_series(1, 20000) AS n; ANALYZE saml_names",
            a.organization,
            a.app,
            a.member.person.as_uuid()
        );
        fixture.database.run(fill).await;
        let scope = InOrganization::from(a.organization);
        let mut tx = fixture.store.begin(scope).await.unwrap();
        let sql = concat!("EXPLAIN (ANALYZE) SELECT n.turn", names_of!());
        let plan = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql));
        let plan = plan
            .bind(tx.organization())
            .bind(a.app.as_uuid())
            .bind("person 7")
            .fetch_all(tx.connection());
        let plan = plan.await.unwrap().join("\n");
        assert!(plan.contains("saml_names_pkey"), "{plan}");
        let passed_by = plan.lines().filter(|line| line.contains("Rows Removed"));
        let passed_by = passed_by.filter_map(|line| line.rsplit(' ').next()?.parse::<u32>().ok());
        assert!(passed_by.sum::<u32>() < 20, "{plan}");
    }

    /// What an app knows of people does not end with what we have of it.
    #[tokio::test]
    async fn an_app_that_is_added_again_still_knows_who_was_who() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let (sam, me) = (a.member.membership, a.admin.membership);
        let notes = |at: &str| -> NewSamlApp {
            let answers = format!("https://{at}.example.com/saml");
            new(at, connection("https://notes.example.com", &answers))
        };
        let set = async |app: AppId, who, was: &[_]| {
            let app = Ref::Id(app);
            let set = store.set_saml_person_id(&by, &app, who, Some("boss"), was);
            set.await
        };
        let first = add(store, &by, &notes("one")).await.unwrap().app.id;
        set(first, sam, &[]).await.unwrap();
        // Another beside it, like a second workspace of one service, can have somebody else of the name.
        let beside = add(store, &by, &notes("two")).await.unwrap().app.id;
        assert_eq!(whose(set(beside, me, &[]).await), [sam]);
        set(beside, me, &[sam]).await.unwrap();

        let count = "SELECT count(*)::text FROM saml_names";
        let before = fixture.database.value(count.to_owned()).await;
        let gone = format!(
            "DELETE FROM apps WHERE id = '{first}';
            UPDATE memberships SET ended_at = now() WHERE id = '{sam}'"
        );
        fixture.database.run(gone).await;
        assert_eq!(fixture.database.value(count.to_owned()).await, before);
        // Whoever has it at the other one keeps it there.
        let kept = SamlChange {
            certificates: Some(Vec::new()),
            ..SamlChange::default()
        };
        store
            .change_saml_app(&by, &Ref::Id(beside), None, &kept)
            .await
            .unwrap();
        set(beside, me, &[]).await.unwrap();

        let again = add(store, &by, &notes("three")).await.unwrap().app.id;
        assert_eq!(whose(set(again, me, &[]).await), [sam, me]);
        // An app that had the id only for a while counts with those of that time too.
        let id = |id: &str| SamlChange {
            id: Some(id.to_owned()),
            ..SamlChange::default()
        };
        let elsewhere = id("https://elsewhere.example.com");
        let again = Ref::Id(again);
        let moved = store.change_saml_app(&by, &again, None, &elsewhere).await;
        let moved = moved.unwrap().app.id;
        assert_eq!(whose(set(moved, me, &[]).await), [sam, me]);
        set(moved, me, &[sam, me]).await.unwrap();
    }

    /// Refusal R44. The same at a sign-in, where the app of before was removed.
    #[tokio::test]
    async fn nobody_comes_under_a_name_that_the_app_knew_before_it_was_added_again() {
        let fixture = shown().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let address = name(opened(store, a.app, me).await);
        let gone = AppId::new();
        let was_there = format!(
            "DELETE FROM saml_names;
            INSERT INTO saml_app_ids (organization_id, entity_id, app_id)
            SELECT organization_id, entity_id, '{gone}' FROM saml_connections WHERE app_id = '{}'",
            a.app
        );
        fixture.database.run(was_there).await;
        // First theirs, and then somebody else's by a word.
        remember(&fixture, a, gone, &address, 1, me).await;
        remember(&fixture, a, gone, &address, 2, &a.admin).await;
        let refused = opened(store, a.app, me).await;
        assert_eq!(refused, SamlOpened::AnothersName);
        let logged = last_refused(&fixture).await;
        let (here, whose) = (a.organization, a.admin.membership);
        assert_eq!(logged, format!("{here} r-1 false {whose}"));

        // Whoever had it last there has it here.
        remember(&fixture, a, gone, &address, 3, me).await;
        assert_eq!(name(opened(store, a.app, me).await), address);
        let own = format!(
            "SELECT count(*)::text FROM saml_names WHERE app_id = '{}'",
            a.app
        );
        assert_eq!(fixture.database.value(own).await, "1");
    }

    /// Refusals R26 and R44. The first app is still there, but answers go to its address through another one.
    #[tokio::test]
    async fn an_agent_puts_no_app_in_the_place_of_one_that_knows_people() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let freely = "UPDATE organizations SET agents_need_approval = false";
        fixture.database.run(freely).await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let (sam, me) = (a.member.membership, a.admin.membership);
        let (id, here) = (
            "https://notes.example.com",
            "https://notes.example.com/saml",
        );
        let first = add(store, &robot, &new("notes", connection(id, here))).await;
        let first = Ref::Id(first.unwrap().app.id);
        let set = store.set_saml_person_id(&robot, &first, sam, Some("boss"), &[]);
        set.await.unwrap();

        let aside = SamlChange {
            addresses: Some(connection(id, "https://notes.example.com/old").addresses),
            ..SamlChange::default()
        };
        let moved = store.change_saml_app(&robot, &first, None, &aside).await;
        moved.unwrap();
        let second = add(store, &robot, &new("notes-2", connection(id, here))).await;
        let second = Ref::Id(second.unwrap().app.id);
        let set = store.set_saml_person_id(&robot, &second, me, Some("boss"), &[]);
        assert_eq!(whose(set.await), [sam]);
        let known = [sam];
        let set = store.set_saml_person_id(&robot, &second, me, Some("boss"), &known);
        waits(set.await);
    }

    /// Refusal R26. Requests that say no address stop for the one that has the id already.
    #[tokio::test]
    async fn an_agent_waits_before_an_app_gets_the_id_of_another() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let ours = of_the_fixture(&fixture, a, &SamlChange::default()).await;
        let same = |at: &str| {
            let answers = format!("https://{at}.example.com/saml");
            new(at, connection(&ours.connection.id, &answers))
        };
        let shares = |asked: &hallkeep_core::Asked, name: &str| {
            assert!(asked.risks.contains(&Risk::StopsSignIn));
            assert_eq!(asked.needs, Role::Admin);
            let shared = asked.events.iter().find_map(|event| match event {
                Event::SamlIdShared { app, others } => Some((app, others)),
                _ => None,
            });
            let (app, others) = shared.unwrap();
            assert_eq!(app.name, name);
            assert_eq!(others, std::slice::from_ref(&ours.app));
        };
        shares(&waits(add(store, &robot, &same("notes")).await), "notes");

        let mut other = same("notes");
        other.connection.id = "https://notes.example.com".to_owned();
        let other = add(store, &robot, &other).await.unwrap().app;
        let change = SamlChange {
            id: Some(ours.connection.id.clone()),
            ..SamlChange::default()
        };
        let app = Ref::Id(other.id);
        shares(
            &waits(store.change_saml_app(&robot, &app, None, &change).await),
            "notes",
        );

        // Whoever does it by hand is not held, and it is in the log.
        let by = admin(&fixture, a).await;
        store
            .change_saml_app(&by, &app, None, &change)
            .await
            .unwrap();
        let logged = "SELECT count(*)::text FROM audit_log WHERE kind = 'saml_id_shared'";
        assert_eq!(fixture.database.value(logged.to_owned()).await, "1");
        // Something else about it is no news.
        let title = SamlChange {
            signed: Some(hallkeep_core::SamlSigned::Answer),
            ..SamlChange::default()
        };
        store
            .change_saml_app(&by, &app, None, &title)
            .await
            .unwrap();
        assert_eq!(fixture.database.value(logged.to_owned()).await, "1");
    }
}
