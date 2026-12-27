//! Apps with one id. Our rows can be several, and the real app that reads what they are told is one: it knows
//! its own id, the organization's key and the names of people. So whoever sets up another one with an id that was
//! there before says what the first one is told, and an agent waits for a person with that (ticket 32d).

use hallkeep_core::{
    Acting, AppId, Event, Mention, SamlAppBefore, SamlAppNow, SamlAttribute, SamlConnection,
};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::error::Result;
use crate::manage::{each, mention};
use crate::scope::{InOrganization, Tx};

impl Tx<InOrganization> {
    /// Until this transaction ends, nobody else does something about the same id or name in the organization.
    pub(super) async fn hold_saml(&mut self, what: &str, which: &str) -> Result<()> {
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended(
                concat_ws(' ', 'saml', $2, $1::uuid::text, saml_fold($3)), 0))",
        )
        .bind(self.organization())
        .bind(what)
        .bind(which)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// From now on the app is another account at its service than those that have or had its id until now. Says
    /// whether that is news.
    pub(super) async fn say_another_account(&mut self, app: AppId) -> Result<bool> {
        let said = sqlx::query(
            "INSERT INTO saml_other_accounts (organization_id, entity_id, app_id, other_app_id)
            SELECT $1, c.entity_id, c.app_id, k.app_id FROM saml_connections c
            JOIN saml_app_ids k ON k.organization_id = $1 AND k.entity_id = c.entity_id
                AND k.app_id <> c.app_id
            WHERE c.organization_id = $1 AND c.app_id = $2 ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(said.rows_affected() > 0)
    }

    /// Says in the log which other apps have or had the id of this one, if any do.
    pub(super) async fn tell_shared_id(
        &mut self,
        by: &Acting,
        app: Mention<AppId>,
        is: &SamlConnection,
    ) -> Result<()> {
        let rows = sqlx::query(
            "SELECT k.app_id AS id, coalesce(a.name::text, k.was ->> 'name', '') AS name,
                coalesce(a.title::text, k.was ->> 'title', '') AS title,
                a.id IS NULL AS is_gone, coalesce(c.entity_id = k.entity_id, false) AS has_it,
                (SELECT count(DISTINCT n.person_id) FROM saml_names n
                    WHERE n.organization_id = $1 AND n.app_id = k.app_id) AS people,
                CASE WHEN a.id IS NULL
                    THEN ARRAY(SELECT jsonb_array_elements_text(k.was -> 'attributes'))
                    ELSE ARRAY(SELECT o.name || '=' || o.source FROM unnest(c.attributes, c.sources)
                        WITH ORDINALITY AS o (name, source, place) ORDER BY o.place) END AS attributes,
                EXISTS (SELECT FROM saml_other_accounts o
                    WHERE o.organization_id = $1 AND o.entity_id = k.entity_id
                        AND ((o.app_id = $2 AND o.other_app_id = k.app_id)
                            OR (o.app_id = k.app_id AND o.other_app_id = $2))) AS another_account
            FROM saml_app_ids k
            LEFT JOIN apps a ON a.organization_id = $1 AND a.id = k.app_id
            LEFT JOIN saml_connections c ON c.organization_id = $1 AND c.app_id = k.app_id
            WHERE k.organization_id = $1 AND k.entity_id = $3 AND k.app_id <> $2 ORDER BY k.app_id",
        )
        .bind(self.organization())
        .bind(app.id.as_uuid())
        .bind(&is.id)
        .fetch_all(self.connection())
        .await?;
        if rows.is_empty() {
            return Ok(());
        }
        let others = rows.iter().map(before).collect::<Result<_>>()?;
        let event = Event::SamlIdShared {
            app,
            saml_id: is.id.clone(),
            answers_to: each(&is.addresses, |one| one.address.clone()),
            attributes: each(&is.attributes, SamlAttribute::shown),
            others,
        };
        self.record(by.actor(), &event).await
    }
}

fn before(row: &PgRow) -> Result<SamlAppBefore> {
    let people: i64 = row.try_get("people")?;
    let now = if row.try_get("is_gone")? {
        SamlAppNow::Removed
    } else if row.try_get("has_it")? {
        SamlAppNow::There
    } else {
        SamlAppNow::AnotherId
    };
    Ok(SamlAppBefore {
        app: mention(row, ["id", "name", "title"], AppId::from_uuid)?,
        now,
        people: u32::try_from(people).unwrap_or(u32::MAX),
        attributes: row.try_get("attributes")?,
        another_account: row.try_get("another_account")?,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use hallkeep_core::{
        Approvals, Asked, Holder, Management, MembershipId, Ref, Risk, SamlAddress, SamlApp,
        SamlApps, SamlChange, SamlFailure, SamlSource, Yes,
    };
    use tokio::sync::Barrier;

    use super::super::tests::{
        ANSWERS, add, admin, connection, filled, new, now, opened, shown, waits,
    };
    use super::*;
    use crate::Store;
    use crate::approvals::to_ask;
    use crate::error::Error;
    use crate::manage::tests::agent;
    use crate::testing::{Fixture, Side, open};

    const ID: &str = "https://notes.example.com";

    /// Whether agents need nobody's yes.
    async fn let_agents(fixture: &Fixture, act_alone: bool) {
        let sql = format!(
            "UPDATE organizations SET agents_need_approval = {}",
            !act_alone
        );
        fixture.database.run(sql).await;
    }

    fn answers_at(address: &str) -> SamlChange {
        SamlChange {
            addresses: Some(vec![SamlAddress {
                address: address.to_owned(),
                number: None,
            }]),
            ..SamlChange::default()
        }
    }

    fn with_id(id: &str) -> SamlChange {
        SamlChange {
            id: Some(id.to_owned()),
            ..SamlChange::default()
        }
    }

    /// What the question says of the apps that were there before.
    fn before_it(asked: &Asked) -> (Vec<String>, Vec<SamlAppBefore>) {
        assert!(asked.risks.contains(&Risk::ChangesWhoIsWho), "{asked:?}");
        let shared = asked.events.iter().find_map(|event| match event {
            Event::SamlIdShared {
                attributes, others, ..
            } => Some((attributes.clone(), others.clone())),
            _ => None,
        });
        shared.unwrap()
    }

    /// An agent can do it without a yes when few people have the app. Nothing else can remove one yet that has
    /// SAML alone.
    async fn remove(store: &Store, side: &Side, app: AppId) {
        let removed = store.in_organization(side.organization, |mut tx| async move {
            let _ended = tx.delete_apps(&[app]).await?;
            Ok((tx, ()))
        });
        removed.await.unwrap();
    }

    fn whose(done: Result<()>) -> Vec<MembershipId> {
        match done {
            Err(Error::Management(hallkeep_core::Failure::Saml(SamlFailure::PersonIdWas(who)))) => {
                who.was.iter().map(|was| was.id).collect()
            }
            other => panic!("{other:?}"),
        }
    }

    /// Notes, where the fixture's member is `boss`, and which is told roles.
    async fn notes(fixture: &Fixture) -> SamlApp {
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(fixture, a).await;
        let mut told = connection(ID, ANSWERS);
        told.attributes = vec![filled("role", SamlSource::Roles)];
        let notes = add(store, &by, &new("notes", told)).await.unwrap();
        let (app, member) = (Ref::Id(notes.app.id), a.member.membership);
        let to = Holder::Person(member);
        let given = store.grant(&by, &app, &to, None, None, now()).await;
        given.unwrap();
        let set = store.set_saml_person_id(&by, &app, member, Some("boss"), &[]);
        set.await.unwrap();
        notes
    }

    /// Refusals R26 and R44. To the real app it is the first one, whichever way it got there: by its id alone, and
    /// not by our row or its address.
    #[tokio::test]
    async fn an_app_in_the_place_of_another_waits_whatever_agents_may_do_alone() {
        enum Way {
            Removed,
            MovedAside,
            /// The real app can take answers at several addresses.
            BesideIt,
            GotAnotherId,
            ChangedToItLater,
        }
        use Way::{BesideIt, ChangedToItLater, GotAnotherId, MovedAside, Removed};
        for act_alone in [false, true] {
            for (way, now_it) in [
                (Removed, SamlAppNow::Removed),
                (MovedAside, SamlAppNow::There),
                (BesideIt, SamlAppNow::There),
                (GotAnotherId, SamlAppNow::AnotherId),
                (ChangedToItLater, SamlAppNow::There),
            ] {
                let fixture = shown().await;
                let (store, a) = (&fixture.store, &fixture.a);
                let first = notes(&fixture).await.app;
                let_agents(&fixture, act_alone).await;
                let robot = agent(store, a, "caller", [5; 32]).await.0;
                let app = Ref::Id(first.id);
                let change = async |app: &Ref<AppId>, change: SamlChange| {
                    store.change_saml_app(&robot, app, None, &change).await
                };
                // Rights by a name that people can choose: at the first one this would have waited.
                let mut told = connection(ID, ANSWERS);
                told.attributes = vec![filled("role", SamlSource::Name)];
                let asked = match way {
                    Removed => {
                        remove(store, a, first.id).await;
                        waits(add(store, &robot, &new("second", told)).await)
                    }
                    MovedAside => {
                        let aside = answers_at("https://notes.example.com/old");
                        change(&app, aside).await.unwrap();
                        waits(add(store, &robot, &new("second", told)).await)
                    }
                    BesideIt => {
                        told.addresses = connection(ID, "https://notes.example.com/too").addresses;
                        waits(add(store, &robot, &new("second", told)).await)
                    }
                    GotAnotherId => {
                        let other = with_id("https://other.example.com");
                        change(&app, other).await.unwrap();
                        waits(add(store, &robot, &new("second", told)).await)
                    }
                    ChangedToItLater => {
                        told.id = "https://other.example.com".to_owned();
                        told.addresses = connection(ID, "https://notes.example.com/too").addresses;
                        let second = add(store, &robot, &new("second", told)).await;
                        let second = Ref::Id(second.unwrap().app.id);
                        waits(change(&second, with_id(ID)).await)
                    }
                };
                let (attributes, others) = before_it(&asked);
                assert_eq!(attributes, ["role=name"]);
                let before = SamlAppBefore {
                    app: first,
                    now: now_it,
                    people: 1,
                    attributes: vec!["role=roles".to_owned()],
                    another_account: false,
                };
                assert_eq!(others, [before]);
            }
        }
    }

    /// Refusals R26 and R36. Also when a person let the second one be added, a name of the first is asked about.
    #[tokio::test]
    async fn an_app_that_is_made_again_is_the_same_to_whoever_takes_the_answers() {
        for act_alone in [false, true] {
            let fixture = shown().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let first = notes(&fixture).await.app.id;
            let_agents(&fixture, act_alone).await;
            let (by, robot) = (
                admin(&fixture, a).await,
                agent(store, a, "caller", [5; 32]).await.0,
            );
            remove(store, a, first).await;
            let again = add(store, &by, &new("notes", connection(ID, ANSWERS))).await;
            let again = Ref::Id(again.unwrap().app.id);
            let (had, robin) = (a.member.membership, a.admin.membership);
            let set = async |was: &[MembershipId]| {
                let set = store.set_saml_person_id(&robot, &again, robin, Some("boss"), was);
                set.await
            };
            assert_eq!(whose(set(&[]).await), [had]);
            waits(set(&[had]).await);
        }
    }

    /// Whatever an agent changes at an app whose id others have waits, such as another address on a host that a
    /// service has for all its customers.
    #[tokio::test]
    async fn an_app_that_shares_its_id_is_changed_only_with_a_yes() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let first = Ref::Id(notes(&fixture).await.app.id);
        let by = admin(&fixture, a).await;
        let_agents(&fixture, true).await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let there = answers_at("https://notes.example.com/there");
        let change = async |by: &Acting, app: &Ref<AppId>, change: &SamlChange| {
            store.change_saml_app(by, app, None, change).await
        };
        change(&robot, &first, &there).await.unwrap();
        let second = new("second", connection(ID, ANSWERS));
        let second = add(store, &by, &second).await.unwrap().app;
        let second = Ref::Id(second.id);
        let here = answers_at("https://notes.example.com/here");
        for app in [&first, &second] {
            let (_, others) = before_it(&waits(change(&robot, app, &here).await));
            assert_eq!(others.len(), 1);
        }
        // What is so already is no change.
        change(&robot, &first, &there).await.unwrap();
    }

    /// Two workspaces of one service. It takes a person's word, and that is for the two alone.
    #[tokio::test]
    async fn another_account_has_people_of_its_own_once_a_person_said_so() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let first = notes(&fixture).await.app;
        let by = admin(&fixture, a).await;
        let_agents(&fixture, true).await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let (sam, me) = (a.member.membership, a.admin.membership);
        let boss = async |by: &Acting, app: AppId, who, was: &[MembershipId]| {
            let app = Ref::Id(app);
            let set = store.set_saml_person_id(by, &app, who, Some("boss"), was);
            set.await
        };

        let mut second = new("second", connection(ID, "https://notes.example.com/second"));
        second.another_account = true;
        let asked = waits(add(store, &robot, &second).await);
        assert!(before_it(&asked).1[0].another_account);
        // Somebody more was told to the first one meanwhile, which is no other question.
        let more = format!(
            "INSERT INTO saml_names (organization_id, app_id, name, turn, person_id)
            VALUES ('{0}', '{1}', saml_name('{1}', 'kim'), 1, '{2}')",
            a.organization,
            first.id,
            a.admin.person.as_uuid()
        );
        fixture.database.run(more).await;
        let approval = store.ask(&robot, &to_ask(asked.clone()), now()).await;
        let allowed = store.with_yes(Yes {
            approval: approval.unwrap().id,
            by: admin(&fixture, a).await,
            seen: asked.seen,
        });
        let second = add(&allowed, &robot, &second).await.unwrap().app.id;
        boss(&robot, second, me, &[]).await.unwrap();

        // It does not pass to a third one, nor is it said of one.
        let third = new("third", connection(ID, "https://notes.example.com/third"));
        let third = add(store, &by, &third).await.unwrap().app.id;
        assert_eq!(whose(boss(&by, third, me, &[]).await), [sam, me]);
        let (at_second, at_third) = (Ref::Id(second), Ref::Id(third));
        let ann = store.set_saml_person_id(&by, &at_third, sam, Some("ann"), &[]);
        ann.await.unwrap();
        let ann = store.set_saml_person_id(&by, &at_second, me, Some("ann"), &[]);
        assert_eq!(whose(ann.await), [sam]);

        // It can be said later too, once.
        let apart = SamlChange {
            another_account: true,
            ..SamlChange::default()
        };
        let (app, count) = (
            Ref::Id(third),
            "SELECT count(*)::text FROM audit_log WHERE kind = 'saml_id_shared'",
        );
        let (_, others) = before_it(&waits(
            store.change_saml_app(&robot, &app, None, &apart).await,
        ));
        assert!(others.len() == 2 && others.iter().all(|one| one.another_account));
        let before = store.saml_app(&by, &app).await.unwrap().version;
        for _ in 0..2 {
            let said = store.change_saml_app(&by, &app, None, &apart).await;
            assert_eq!(said.unwrap().version, before + 1);
        }
        assert_eq!(fixture.database.value(count.to_owned()).await, "3");
        boss(&robot, third, a.shared.membership, &[]).await.unwrap();
    }

    /// Neither has seen the other when they begin.
    #[tokio::test]
    async fn of_two_that_get_one_id_at_once_one_waits() {
        let fixture = shown().await;
        let a = &fixture.a;
        let_agents(&fixture, true).await;
        let robot = agent(&fixture.store, a, "caller", [5; 32]).await.0;
        let other = open(&fixture.database.url()).await;
        for pair in 0..20 {
            let together = Barrier::new(2);
            let adds = async |store: &Store, which: &str| {
                let id = format!("https://pair-{pair}.example.com");
                let answers = format!("{id}/{which}");
                let new = new(&format!("{which}-{pair}"), connection(&id, &answers));
                together.wait().await;
                add(store, &robot, &new).await
            };
            let (one, two) = tokio::join!(adds(&fixture.store, "one"), adds(&other, "two"));
            let done = [one.is_ok(), two.is_ok()]
                .into_iter()
                .collect::<BTreeSet<_>>();
            assert_eq!(done.len(), 2, "{pair}: {one:?} {two:?}");
            waits(if one.is_ok() { two } else { one });
        }
    }

    /// What the first app is told of people is still known when it is gone.
    #[tokio::test]
    async fn an_app_that_nobody_ever_opened_counts_too() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let_agents(&fixture, true).await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let first = add(store, &robot, &new("notes", connection(ID, ANSWERS))).await;
        let first = first.unwrap().app;
        remove(store, a, first.id).await;
        let again = add(store, &robot, &new("notes", connection(ID, ANSWERS))).await;
        let (_, others) = before_it(&waits(again));
        assert_eq!((others[0].people, &others[0].app), (0, &first));
        // An organization has its own.
        let b = &fixture.b;
        let theirs = agent(store, b, "caller", [6; 32]).await.0;
        let new = new("notes", connection(ID, ANSWERS));
        add(store, &theirs, &new).await.unwrap();
        // The fixture's own app is as before.
        let opens = opened(store, a.app, &a.member).await;
        assert!(matches!(opens, hallkeep_core::SamlOpened::Opened(_)));
    }
}
