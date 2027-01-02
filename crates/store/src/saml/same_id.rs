//! Apps with one id. Our rows can be several, and the real app that reads what they are told is one: it knows
//! its own id, the organization's key and the names of people. So whoever sets up another one with an id that was
//! there before says what the first one is told, and an agent waits for a person with that (ticket 32d). Which of them
//! share their names is in [`super::place`].

use std::collections::HashSet;

use hallkeep_core::{
    Acting, AppId, NotAllowed, OrganizationId, SamlAccount, SamlApp, SamlAppBefore, SamlAppNow,
    SamlChange, SamlConnection, SamlDoes, SamlFailure, SamlNaming, saml_server,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::called::name_in;
use crate::error::Result;
use crate::manage::{Judged, each, mention};
use crate::scope::{InOrganization, Tx};

use super::SamlShares;
use super::place::{Becomes, InPlan};

impl Tx<InOrganization> {
    /// What the app calls itself and where it takes answers stays as it is until this transaction ends, and
    /// so what is told to it is told to the one that was read. The app is held first, as by whoever removes it.
    ///
    /// Before both there is a queue for each app, because Postgres lets any number share a row past whoever waits
    /// to have it alone. Somebody could open the app over and over, and nobody would get to change it. In the
    /// queue, who comes after [`Tx::hold_saml_sign_ins`] waits behind it.
    ///
    /// The queue of those who come `from` one organization is before that one. Whoever waits there, because it
    /// gives the app up, is not yet in the app's, where everybody else would wait behind them.
    pub(super) async fn hold_saml_connection(
        &mut self,
        app: AppId,
        from: OrganizationId,
    ) -> Result<()> {
        sqlx::query(
            "SELECT pg_advisory_xact_lock_shared(hashtextextended(
                concat_ws(' ', 'saml app', $1::uuid::text, 'from', $2::uuid::text), 0))",
        )
        .bind(app.as_uuid())
        .bind(from.as_uuid())
        .execute(self.connection())
        .await?;
        sqlx::query(
            "SELECT pg_advisory_xact_lock_shared(hashtextextended('saml app ' || $1::uuid::text, 0))",
        )
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        for held in [
            "SELECT FROM apps WHERE organization_id = $1 AND id = $2 FOR KEY SHARE",
            "SELECT FROM saml_connections WHERE organization_id = $1 AND app_id = $2 FOR SHARE",
        ] {
            sqlx::query(held)
                .bind(self.organization())
                .bind(app.as_uuid())
                .execute(self.connection())
                .await?;
        }
        Ok(())
    }

    /// Waits for whoever is on their way in to one of these apps by SAML. Whoever comes later waits until this
    /// transaction ends. It is asked for before anything of the app that they hold.
    pub(crate) async fn hold_saml_sign_ins(&mut self, apps: &[AppId]) -> Result<()> {
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended('saml app ' || app::text, 0))
            FROM (SELECT app FROM unnest($1::uuid[]) AS app ORDER BY app OFFSET 0) AS apps",
        )
        .bind(each(apps, |app| app.as_uuid()))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The same for those alone who come from this organization, before the app is closed to it or given up by it.
    /// That can take long, and one organization is not to keep another's people out meanwhile.
    pub(crate) async fn hold_saml_sign_ins_from(
        &mut self,
        apps: &[AppId],
        from: OrganizationId,
    ) -> Result<()> {
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended(
                concat_ws(' ', 'saml app', app::text, 'from', $2::uuid::text), 0))
            FROM (SELECT app FROM unnest($1::uuid[]) AS app ORDER BY app OFFSET 0) AS apps",
        )
        .bind(each(apps, |app| app.as_uuid()))
        .bind(from.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Whether what was said of the app would be wrong of one with another id. The database has the same rule.
    pub(super) async fn saml_id_is_fixed(&mut self, app: AppId) -> Result<bool> {
        let is_fixed = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM saml_person_ids WHERE organization_id = $1 AND app_id = $2)
                OR EXISTS (SELECT FROM saml_other_accounts o JOIN saml_connections c
                    ON c.organization_id = $1 AND c.app_id = o.app_id AND c.entity_id = o.entity_id
                    WHERE o.organization_id = $1 AND o.app_id = $2)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        Ok(is_fixed)
    }

    /// Whether an app can be connected like this from now on. The database has the same rules, for two at once.
    pub(super) async fn may_become(
        &mut self,
        app: AppId,
        was: &SamlConnection,
        is: &SamlConnection,
    ) -> Result<()> {
        if is.id != was.id && self.saml_id_is_fixed(app).await? {
            return Err(SamlFailure::IdFixed.into());
        }
        let addresses = each(&is.addresses, |one| one.address.clone());
        let is_taken: bool = sqlx::query_scalar(
            "SELECT (SELECT count(*) <> count(DISTINCT one) FROM unnest($4::text[]) AS one)
                OR EXISTS (SELECT FROM saml_addresses WHERE organization_id = $1 AND app_id <> $2
                    AND entity_id = $3 AND address = ANY ($4))",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(&is.id)
        .bind(addresses)
        .fetch_one(self.connection())
        .await?;
        if is_taken {
            return Err(SamlFailure::AddressTaken.into());
        }
        Ok(())
    }

    /// What a change brings with it, or why it is none.
    pub(super) async fn saml_would(
        &mut self,
        app: &SamlApp,
        change: &SamlChange,
        beside: &InPlan,
    ) -> Result<SamlDoes> {
        let (id, was) = (app.app.id, &app.connection);
        let (becomes, _) = was.changed(change);
        self.may_become(id, was, &becomes).await?;
        let own = Becomes::of(id, was, change);
        let mut does = SamlDoes {
            moves: self.would_meet(&own, beside).await?,
            ..SamlDoes::default()
        };
        // When it says in the same breath that they are two accounts, that goes on.
        if !change.another_account {
            let addresses = each(&becomes.addresses, |one| one.address.clone());
            let over = self.words_over(id, &addresses, &beside.say_again).await?;
            does.moves.apps = over.0;
            does.moves.of_others |= over.1;
            if becomes.id != was.id {
                does.same_id = self.apps_called(id, &becomes.id).await?;
            }
        }
        if becomes.naming != was.naming {
            let is_other_kind = SamlNaming {
                from: was.naming.from,
                ..becomes.naming.clone()
            } != was.naming;
            does.renamed = self.known_by_name(id, is_other_kind).await?;
        }
        Ok(does)
    }

    /// The titles of the other apps that have this id now.
    async fn apps_called(&mut self, app: AppId, id: &str) -> Result<Vec<String>> {
        let rows = sqlx::query(
            "SELECT a.title::text FROM saml_connections c
            JOIN apps a ON a.organization_id = $1 AND a.id = c.app_id
            WHERE c.organization_id = $1 AND c.entity_id = $3 AND c.app_id <> $2 ORDER BY a.id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(id)
        .fetch_all(self.connection())
        .await?;
        let titles = rows.iter().map(|row| name_in(row, "title"));
        Ok(titles.collect::<Result<_, _>>()?)
    }

    /// How many people who are still here the app has been told of, under whatever id it had then: an app that got
    /// another id knows them still. Where it really is another app they are too many, which is the safe side. An id of
    /// their own stays what it is whatever the others are called, but not when all names are of another kind.
    async fn known_by_name(&mut self, app: AppId, with_own: bool) -> Result<u32> {
        let people: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT n.person_id) FROM saml_names n
            WHERE n.organization_id = $1 AND n.app_id = $2 AND ($3 OR NOT EXISTS (
                SELECT FROM saml_person_ids i JOIN memberships m
                    ON m.organization_id = $1 AND m.id = i.membership_id
                WHERE i.organization_id = $1 AND i.app_id = $2 AND m.person_id = n.person_id))
                AND NOT EXISTS (SELECT FROM memberships m WHERE m.organization_id = $1
                    AND m.person_id = n.person_id AND m.ended_at IS NOT NULL)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(with_own)
        .fetch_one(self.connection())
        .await?;
        Ok(u32::try_from(people).unwrap_or(u32::MAX))
    }

    /// Of how many apps [`Tx::end_other_accounts`] would end the word with these addresses. What people of other
    /// organizations are called stays there, so of them it is only said that they came to two of the apps, or can
    /// come to one now.
    /// Whoever belongs here can come through another organization too, under the address that they have there.
    /// That is not looked up: it would tell where else somebody belongs.
    /// Of those in `apart` it is said again at once, so nothing ends.
    async fn words_over(
        &mut self,
        app: AppId,
        addresses: &[String],
        apart: &[AppId],
    ) -> Result<(u32, bool)> {
        let (apps, of_others): (i64, bool) = sqlx::query_as(
            "WITH word AS MATERIALIZED (
                SELECT o.entity_id, CASE WHEN o.app_id = $2 THEN o.other_app_id ELSE o.app_id END AS app_id
                FROM saml_other_accounts o JOIN saml_connections c ON c.organization_id = $1
                    AND c.app_id = $2 AND c.entity_id = o.entity_id
                WHERE o.organization_id = $1 AND (o.app_id = $2 OR o.other_app_id = $2)
                    AND o.app_id <> ALL ($4) AND o.other_app_id <> ALL ($4)
                    AND EXISTS (SELECT FROM unnest($3::text[]) AS new WHERE new <> ALL (ARRAY(
                        SELECT address FROM saml_addresses WHERE organization_id = $1 AND app_id = $2)))
            ), both_apps AS MATERIALIZED (
                SELECT entity_id, app_id FROM word UNION SELECT entity_id, $2 FROM word
            ), came AS (
                SELECT DISTINCT n.app_id, n.person_id FROM both_apps b JOIN saml_names n
                    ON n.organization_id = $1 AND n.app_id = b.app_id AND n.entity_id = b.entity_id
            ), of_each AS MATERIALIZED (
                SELECT c.app_id, min(c.person_id::text COLLATE \"C\") AS first,
                    max(c.person_id::text COLLATE \"C\") AS last,
                    bool_or(NOT EXISTS (SELECT FROM memberships m
                        WHERE m.organization_id = $1 AND m.person_id = c.person_id)) AS has_others
                FROM came c GROUP BY c.app_id
            )
            SELECT (SELECT count(DISTINCT app_id) FROM word),
                EXISTS (SELECT FROM of_each this JOIN of_each other ON other.app_id <> this.app_id
                    WHERE this.app_id = $2 AND (this.has_others OR other.has_others)
                        AND least(this.first, other.first) <> greatest(this.last, other.last))
                OR EXISTS (SELECT FROM both_apps b JOIN app_organizations o
                    ON o.organization_id = $1 AND o.app_id = b.app_id
                    WHERE o.served_organization_id <> $1)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(addresses)
        .bind(each(apart, |one| one.as_uuid()))
        .fetch_one(self.connection())
        .await?;
        Ok((u32::try_from(apps).unwrap_or(u32::MAX), of_others))
    }

    /// With an address that the app does not have, nothing holds any more that was said of two accounts, and with
    /// another id nothing that was said while it had that one before. Gives the other ones of which it was.
    pub(super) async fn end_other_accounts(
        &mut self,
        app: AppId,
        id: &str,
        addresses: &[String],
    ) -> Result<Vec<AppId>> {
        let ended: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM saml_other_accounts WHERE organization_id = $1
                AND (app_id = $2 OR other_app_id = $2)
                AND (EXISTS (SELECT FROM unnest($3::text[]) AS new WHERE new <> ALL (ARRAY(
                    SELECT address FROM saml_addresses WHERE organization_id = $1 AND app_id = $2)))
                OR (entity_id = $4 AND NOT EXISTS (SELECT FROM saml_connections
                    WHERE organization_id = $1 AND app_id = $2 AND entity_id = $4)))
            RETURNING CASE WHEN app_id = $2 THEN other_app_id ELSE app_id END",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(addresses)
        .bind(id)
        .fetch_all(self.connection())
        .await?;
        Ok(each(&ended, |one| AppId::from_uuid(*one)))
    }

    /// From now on the app is another account at its service than those that have or had its id until now. Gives
    /// those of which that is news.
    pub(super) async fn say_another_account(&mut self, app: AppId) -> Result<Vec<AppId>> {
        // Whoever comes to the app at this moment comes before it was said.
        sqlx::query(
            "SELECT FROM saml_connections WHERE organization_id = $1 AND app_id = $2 FOR UPDATE",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        let said: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO saml_other_accounts (organization_id, entity_id, app_id, other_app_id)
            SELECT $1, c.entity_id, c.app_id, k.app_id FROM saml_connections c
            JOIN saml_app_ids k ON k.organization_id = $1 AND k.entity_id = c.entity_id
                AND k.app_id <> c.app_id
            WHERE c.organization_id = $1 AND c.app_id = $2 ON CONFLICT DO NOTHING
            RETURNING other_app_id",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        Ok(each(&said, |one| AppId::from_uuid(*one)))
    }

    /// Says in the log for which others each of these can be taken, once all of them are what they become. Of
    /// two that get one id together either can say that it is another account, so that is said first, and then
    /// told once: at the later one.
    ///
    /// Whoever does it reaches everybody of a name that two people have with this.
    pub(crate) async fn tell_shared_ids(
        &mut self,
        by: &Acting,
        own: &Judged,
        all: Vec<SamlShares>,
    ) -> Result<()> {
        if all.len() > 1 {
            for one in all.iter().filter(|one| one.another_account) {
                self.say_another_account(one.app.id).await?;
            }
        }
        for one in &all {
            let takes = self.role_to_meet(one).await?;
            if !own.reaches(takes) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            self.watched.saw_that_it_takes(takes);
        }
        let gets_it = |one: &&SamlShares| one.had_id() != Some(&*one.is.id);
        let gets = all.iter().filter(gets_it);
        let mut later: HashSet<_> = gets.map(|one| (one.app.id, &*one.is.id)).collect();
        for one in &all {
            later.remove(&(one.app.id, &*one.is.id));
            self.tell_shared_id(by, one, &later).await?;
        }
        Ok(())
    }

    /// Those that have or had its id, or that are or were at a server where it is, with another id. Of what the
    /// app itself was, only the id that it gives up with this, if it was told of people under it.
    async fn tell_shared_id(
        &mut self,
        by: &Acting,
        shares: &SamlShares,
        later: &HashSet<(AppId, &str)>,
    ) -> Result<()> {
        let SamlShares { app, is, over, .. } = shares;
        let addresses = each(&is.addresses, |one| one.address.clone());
        let same = self.at_the_same_server(&addresses).await?;
        let rows = sqlx::query(
            "SELECT k.app_id AS id, coalesce(a.name::text, k.name, '') AS name,
                coalesce(a.title::text, k.title, '') AS title, k.entity_id, k.addresses, k.attributes,
                a.id IS NULL AS is_gone, coalesce(c.entity_id = k.entity_id, false) AS has_it,
                (SELECT count(DISTINCT n.person_id) FROM saml_names n WHERE n.organization_id = $1
                    AND n.app_id = k.app_id AND n.entity_id = k.entity_id) AS people,
                EXISTS (SELECT FROM saml_other_accounts o
                    WHERE o.organization_id = $1 AND o.entity_id = k.entity_id
                        AND ((o.app_id = $2 AND o.other_app_id = k.app_id)
                            OR (o.app_id = k.app_id AND o.other_app_id = $2))) AS another_account
            FROM saml_app_ids k
            LEFT JOIN apps a ON a.organization_id = $1 AND a.id = k.app_id
            LEFT JOIN saml_connections c ON c.organization_id = $1 AND c.app_id = k.app_id
            WHERE k.organization_id = $1 AND CASE WHEN k.app_id <> $2
                THEN k.entity_id = $3 OR k.addresses && $4
                ELSE k.entity_id = $5 AND k.entity_id <> $3 AND EXISTS (SELECT FROM saml_names n
                    WHERE n.organization_id = $1 AND n.app_id = $2 AND n.entity_id = $5) END
            ORDER BY k.app_id, k.entity_id",
        )
        .bind(self.organization())
        .bind(app.id.as_uuid())
        .bind(&is.id)
        .bind(same)
        .bind(shares.had_id())
        .fetch_all(self.connection())
        .await?;
        let mut others = rows
            .iter()
            .map(|row| before(row, &is.id, over))
            .collect::<Result<Vec<_>>>()?;
        others.retain(|one| !later.contains(&(one.app.id, &*one.saml_id)));
        if others.is_empty() {
            return Ok(());
        }
        let event = is.shares_id(app.clone(), others, shares.set_up.clone());
        self.record(by.actor(), &event).await
    }

    /// The addresses that apps have or had at a server where one of these is.
    async fn at_the_same_server(&mut self, addresses: &[String]) -> Result<Vec<String>> {
        let servers: Vec<_> = addresses.iter().map(|one| saml_server(one)).collect();
        let mut all: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT unnest(addresses) FROM saml_app_ids WHERE organization_id = $1",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        all.retain(|one| servers.contains(&saml_server(one)));
        Ok(all)
    }
}

fn before(row: &PgRow, is: &str, over: &[AppId]) -> Result<SamlAppBefore> {
    let people: i64 = row.try_get("people")?;
    let now = if row.try_get("is_gone")? {
        SamlAppNow::Removed
    } else if row.try_get("has_it")? {
        SamlAppNow::There
    } else {
        SamlAppNow::AnotherId
    };
    let app = mention(row, ["id", "name", "title"], AppId::from_uuid)?;
    let saml_id: String = row.try_get("entity_id")?;
    let account = if saml_id != is {
        SamlAccount::AnotherId
    } else if row.try_get("another_account")? {
        SamlAccount::Another
    } else if over.contains(&app.id) {
        SamlAccount::SameAgain
    } else {
        SamlAccount::Same
    };
    Ok(SamlAppBefore {
        app,
        now,
        saml_id,
        people: u32::try_from(people).unwrap_or(u32::MAX),
        attributes: row.try_get("attributes")?,
        addresses: row.try_get("addresses")?,
        account,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::Ordering::SeqCst;

    use hallkeep_core::{
        AppChange, Approvals, Asked, Decision, Event, Failure, GrantFilter, Holder, Management,
        MembershipId, NotAllowed, Organizations, Page, Permission, Plans, Ref, Risk, Role,
        SamlAddress, SamlApp, SamlApps, SamlChange, SamlFailure, SamlMove, SamlNameFrom,
        SamlNameThere, SamlNamingChange, SamlOpened, SamlSource, Thing, Yes, decide_access,
    };
    use sqlx::{AssertSqlSafe, Connection, Executor};
    use std::time::Duration;
    use tokio::sync::Barrier;

    use super::super::in_a_plan::{moves, moves_app};
    use super::super::names::{NameOf, remember};
    use super::super::tests::{
        ANSWERS, BEGUN_HERE, add, admin, agent_of_owners, connection, filled, granted, is_owner,
        new, now, opened, shown, waits,
    };
    use super::*;
    use crate::Store;
    use crate::approvals::to_ask;
    use crate::error::Error;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Member, Side, end_membership, open, patient, within_a_minute};

    const ID: &str = "https://notes.example.com";

    /// Whether agents need nobody's yes.
    async fn let_agents(fixture: &Fixture, act_alone: bool) {
        let sql = format!(
            "UPDATE organizations SET agents_need_approval = {}",
            !act_alone
        );
        fixture.database.run(sql).await;
    }

    fn address(address: &str) -> SamlAddress {
        SamlAddress {
            address: address.to_owned(),
            number: None,
        }
    }

    fn answers_at(to: &str) -> SamlChange {
        SamlChange {
            addresses: Some(vec![address(to)]),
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
        let set = store.set_saml_person_id(&by, &app, member, Some("boss"), &[], None);
        set.await.unwrap();
        notes
    }

    /// Refusals R26 and R44. To the real app it is the first one, whichever way it got there: by its id alone, and
    /// not by our row or its address.
    #[tokio::test]
    async fn an_app_in_the_place_of_another_waits_whatever_agents_may_do_alone() {
        #[derive(Clone, Copy)]
        enum Way {
            Removed,
            MovedAside,
            /// The real app can take answers at several addresses.
            BesideIt,
            GotAnotherId,
            ChangedToItLater,
        }
        const ASIDE: &str = "https://notes.example.com/old";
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
                        let aside = answers_at(ASIDE);
                        change(&app, aside).await.unwrap();
                        waits(add(store, &robot, &new("second", told)).await)
                    }
                    BesideIt => {
                        told.addresses = connection(ID, "https://notes.example.com/too").addresses;
                        waits(add(store, &robot, &new("second", told)).await)
                    }
                    GotAnotherId => {
                        // Its id is fixed until nobody has one of their own there.
                        let (by, who) = (admin(&fixture, a).await, a.member.membership);
                        let taken = store
                            .set_saml_person_id(&by, &app, who, None, &[], None)
                            .await;
                        taken.unwrap();
                        let other = with_id("https://other.example.com");
                        // It knows somebody by this one, so an agent waits here already.
                        waits(change(&app, other.clone()).await);
                        let changed = store.change_saml_app(&by, &app, None, &other).await;
                        changed.unwrap();
                        waits(add(store, &robot, &new("second", told)).await)
                    }
                    ChangedToItLater => {
                        told.id = "https://other.example.com".to_owned();
                        told.addresses = connection(ID, "https://other.example.com/too").addresses;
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
                    saml_id: ID.to_owned(),
                    people: 1,
                    attributes: vec!["role=roles".to_owned()],
                    addresses: match way {
                        MovedAside => vec![ANSWERS.to_owned(), ASIDE.to_owned()],
                        _ => vec![ANSWERS.to_owned()],
                    },
                    account: SamlAccount::Same,
                };
                // With another id it is still at the server, which is a question of its own.
                let same = others.into_iter().filter(|one| one.saml_id == ID);
                assert_eq!(same.collect::<Vec<_>>(), [before]);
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
                let set = store.set_saml_person_id(&robot, &again, robin, Some("boss"), was, None);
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
            let set = store.set_saml_person_id(by, &app, who, Some("boss"), was, None);
            set.await
        };

        let mut second = new("second", connection(ID, "https://notes.example.com/second"));
        second.another_account = true;
        let asked = waits(add(store, &robot, &second).await);
        assert_eq!(before_it(&asked).1[0].account, SamlAccount::Another);
        // Somebody more was told to the first one meanwhile, which is no other question.
        let more = format!(
            "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
            VALUES ('{0}', '{1}', '{ID}', saml_name('{1}', '{ID}', 'kim'), 1, '{2}')",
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
        let kept = async |app: AppId, who, was: &[MembershipId]| {
            let (app, kept) = (Ref::Id(app), Some(SamlNameThere::Kept));
            let set = store.set_saml_person_id(&by, &app, who, Some("boss"), was, kept);
            set.await
        };
        assert_eq!(whose(boss(&robot, second, me, &[sam]).await), [sam]);
        kept(second, me, &[sam]).await.unwrap();
        // Nor does the first one hear of it: whoever is the boss there still is.
        boss(&robot, first.id, sam, &[]).await.unwrap();

        // It does not pass to a third one, nor is it said of one.
        let third = new("third", connection(ID, "https://notes.example.com/third"));
        let third = add(store, &by, &third).await.unwrap().app.id;
        assert_eq!(whose(boss(&by, third, me, &[]).await), [sam, me]);
        let (at_second, at_third) = (Ref::Id(second), Ref::Id(third));
        let ann = store.set_saml_person_id(&by, &at_third, sam, Some("ann"), &[], None);
        ann.await.unwrap();
        let ann = store.set_saml_person_id(&by, &at_second, me, Some("ann"), &[], None);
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
        assert!(others.len() == 2 && others.iter().all(|one| one.account == SamlAccount::Another));
        let before = store.saml_app(&by, &app).await.unwrap().version;
        for _ in 0..2 {
            let said = store.change_saml_app(&by, &app, None, &apart).await;
            assert_eq!(said.unwrap().version, before + 1);
        }
        assert_eq!(fixture.database.value(count.to_owned()).await, "3");
        let another = a.shared.membership;
        assert_eq!(whose(boss(&by, third, another, &[]).await), [sam, me]);
        kept(third, another, &[sam, me]).await.unwrap();
    }

    /// The two have a boss each, as two accounts of which a person said so.
    async fn two_accounts(fixture: &Fixture) -> [Ref<AppId>; 2] {
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(fixture, a).await;
        let first = Ref::Id(notes(fixture).await.app.id);
        let mut second = new("second", connection(ID, "https://notes.example.com/second"));
        second.another_account = true;
        let second = Ref::Id(add(store, &by, &second).await.unwrap().app.id);
        let (me, sam) = (a.admin.membership, [a.member.membership]);
        let kept = Some(SamlNameThere::Kept);
        let set = store.set_saml_person_id(&by, &second, me, Some("boss"), &sam, kept);
        set.await.unwrap();
        [first, second]
    }

    /// Refusal R44. Said alone, of two that stay where they are, it is said of just these two and from then on.
    #[tokio::test]
    async fn two_that_stay_where_they_are_are_apart_once_that_is_said() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let first = Ref::Id(notes(&fixture).await.app.id);
        let second = new("second", connection(ID, "https://notes.example.com/second"));
        let second = add(store, &by, &second).await.unwrap();
        let was = second.connection;
        let second = Ref::Id(second.app.id);
        let (sam, me) = (a.member.membership, a.admin.membership);
        let set = async |was: &[MembershipId], there| {
            let set = store.set_saml_person_id(&by, &second, me, Some("boss"), was, there);
            set.await
        };
        assert_eq!(whose(set(&[], None).await), [sam]);
        let apart = SamlChange {
            another_account: true,
            ..SamlChange::default()
        };
        let said = store.change_saml_app(&by, &second, None, &apart).await;
        assert_eq!(said.unwrap().connection, was);
        set(&[sam], Some(SamlNameThere::Kept)).await.unwrap();
        let to = Holder::Person(me);
        let given = store.grant(&by, &second, &to, None, None, now()).await;
        given.unwrap();
        // Each is still who they were at their own.
        for (app, who) in [(&first, &a.member), (&second, &a.admin)] {
            let opens = opened_by(&fixture, app, who).await;
            let SamlOpened::Opened(sign_in) = opens else {
                panic!("{opens:?}");
            };
            assert_eq!(sign_in.name, "boss");
        }
    }

    /// Refusals R26 and R44. That two are two accounts was said of the addresses that they had. Whichever of the
    /// two gets another one, each boss could come as the other.
    #[tokio::test]
    async fn two_accounts_are_one_again_once_either_gets_another_address() {
        let second_is = "https://notes.example.com/second";
        for (which, addresses) in [
            // In the place of the other, which was moved aside, in both directions.
            (0, vec![second_is]),
            (1, vec![ANSWERS]),
            // One more is enough.
            (0, vec![ANSWERS, "https://notes.example.com/more"]),
            (1, vec![second_is, "https://notes.example.com/more"]),
        ] {
            let fixture = shown().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let two = two_accounts(&fixture).await;
            let_agents(&fixture, true).await;
            let by = admin(&fixture, a).await;
            let robot = agent(store, a, "caller", [5; 32]).await.0;
            let change = |all: &[&str]| SamlChange {
                addresses: Some(all.iter().map(|one| address(one)).collect()),
                ..SamlChange::default()
            };
            let to = change(&addresses);
            if addresses.len() == 1 {
                let aside = change(&["https://notes.example.com/aside"]);
                let aside = store
                    .change_saml_app(&by, &two[1 - which], None, &aside)
                    .await;
                aside.unwrap();
            }
            let asked = waits(store.change_saml_app(&robot, &two[which], None, &to).await);
            let (_, others) = before_it(&asked);
            // Where the other was moved, it was over with that.
            let account = match addresses.len() {
                1 => SamlAccount::Same,
                _ => SamlAccount::SameAgain,
            };
            assert_eq!(others[0].account, account);
            let changed = store.change_saml_app(&by, &two[which], None, &to).await;
            changed.unwrap();

            let sam = opened_by(&fixture, &two[0], &a.member).await;
            assert_eq!(sam, SamlOpened::AnothersName);
            // A word for one of them settles it, at both.
            let (sam, me) = (a.member.membership, a.admin.membership);
            let boss = async |app, was: &[MembershipId]| {
                let set = store.set_saml_person_id(&by, app, sam, Some("boss"), was, None);
                set.await
            };
            assert_eq!(whose(boss(&two[0], &[]).await), [sam, me]);
            boss(&two[0], &[sam, me]).await.unwrap();
            let sam = opened_by(&fixture, &two[0], &a.member).await;
            assert!(matches!(sam, SamlOpened::Opened(_)));
        }
    }

    /// Whoever moves an address reads this before they save it, and it is what happens then.
    #[tokio::test]
    async fn what_a_move_does_to_two_accounts_is_known_before_it() {
        const ASIDE: &str = "https://notes.example.com/aside";
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let [first, second] = two_accounts(&fixture).await;
        let by = admin(&fixture, a).await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let numbers = |moves: SamlMove| {
            assert_eq!(moves.who.len(), usize::try_from(moves.people).unwrap());
            assert_eq!(moves.at.is_empty(), moves.people == 0);
            SamlMove {
                who: Vec::new(),
                at: Vec::new(),
                ..moves
            }
        };
        let does = async |app: &Ref<AppId>, to: &[&str]| {
            let to = SamlChange {
                addresses: Some(each(to, |one| address(one))),
                ..SamlChange::default()
            };
            let does = store.saml_would(&by, app, &to).await.unwrap();
            assert_eq!((does.renamed, does.same_id), (0, Vec::new()));
            numbers(does.moves)
        };
        let none = SamlMove::default();
        let word = |people| SamlMove {
            apps: 1,
            people,
            ..SamlMove::default()
        };
        for app in [&first, &second] {
            // "boss" is Sam's at the first and mine at the second.
            assert_eq!(does(app, &[ASIDE]).await, word(2));
        }
        // What it has already moves nothing, in whatever number.
        assert_eq!(does(&first, &[ANSWERS]).await, none);
        assert_eq!(does(&first, &[]).await, none);
        let same = "https://notes.example.com/second";
        assert_eq!(does(&second, &[same]).await, none);

        // One by whose address both know the same person is no more. Sam comes to each by it.
        let sams = "SELECT address FROM memberships WHERE id = ";
        let sams = format!("{sams}'{}'", a.member.membership);
        let sams = fixture.database.value(&sams).await;
        let set =
            store.set_saml_person_id(&by, &second, a.member.membership, Some(&sams), &[], None);
        set.await.unwrap();
        assert_eq!(does(&first, &[ASIDE]).await, word(2));

        // An agent may ask what it would do, and nothing happens by it.
        let to = answers_at(ASIDE);
        let asked = store.saml_would(&robot, &first, &to).await;
        assert_eq!(numbers(asked.unwrap().moves), word(2));
        // Said again in the same breath, the word goes on.
        let again = SamlChange {
            another_account: true,
            ..to.clone()
        };
        let asked = store.saml_would(&by, &first, &again).await;
        assert_eq!(asked.unwrap(), SamlDoes::default());
        // Whoever left waits for nothing.
        let left = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            a.member.membership
        );
        fixture.database.run(left).await;
        assert_eq!(does(&first, &[ASIDE]).await, word(1));

        let aside = answers_at(ASIDE);
        // Nothing says what somebody was who left like this, so they count as an owner.
        let runs_it = Acting::operator(a.organization);
        let moved = store.change_saml_app(&runs_it, &first, None, &aside).await;
        moved.unwrap();
        assert_eq!(
            does(&first, &["https://notes.example.com/more"]).await,
            none
        );
        // Nobody asks of an app of another organization.
        let theirs = admin(&fixture, &fixture.b).await;
        let refused = store.saml_would(&theirs, &first, &to).await;
        assert!(matches!(
            refused,
            Err(Error::Management(Failure::NotFound(Thing::App)))
        ));
        let Ref::Id(app) = first else { panic!() };
        assert_eq!(store.saml_same_id(&by, app).await.unwrap().len(), 1);
        assert_eq!(store.saml_same_id(&theirs, app).await.unwrap(), []);
    }

    /// What somebody is called in another organization is not known here, so it is not said that nobody waits:
    /// not of somebody who belongs only there, nor of one who belongs here as well or did.
    #[tokio::test]
    async fn a_move_does_not_say_that_nobody_who_comes_from_elsewhere_waits() {
        for who in ["a stranger", "one of both", "one who left here"] {
            let fixture = shown().await;
            let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
            // Of whoever comes from elsewhere nobody can say that they share no name, so an owner moves it.
            is_owner(&fixture, &a.admin).await;
            let by = admin(&fixture, a).await;
            let (first, at_first) = (a.app, Ref::Id(a.app));
            let same = with_id(ID);
            let same = store.change_saml_app(&by, &at_first, None, &same).await;
            same.unwrap();
            let mut second = new("second", connection(ID, "https://notes.example.com/second"));
            second.another_account = true;
            let second = add(store, &by, &second).await.unwrap().app.id;
            let at_second = Ref::Id(second);
            let aside = answers_at("https://notes.example.com/aside");
            let does = async || {
                let does = store.saml_would(&by, &at_second, &aside).await;
                does.unwrap().moves
            };
            let none = SamlMove {
                apps: 1,
                ..SamlMove::default()
            };
            let not_known = SamlMove {
                of_others: true,
                ..none.clone()
            };
            assert_eq!(does().await, none);
            // As soon as they can come, and before anybody did.
            open_to_b(&fixture).await;
            assert_eq!(does().await, not_known);

            let comes = if who == "a stranger" {
                &b.member
            } else {
                // They have another address there than here.
                let shared = &b.shared;
                let there = format!(
                    "SET session_replication_role = replica;
                    UPDATE memberships SET address = 'there@example.com' WHERE id = '{0}';
                    INSERT INTO person_emails (id, person_id, address, verified_at)
                        VALUES (gen_random_uuid(), '{1}', 'there@example.com', now());
                    INSERT INTO access (id, organization_id, app_id, membership_id)
                        VALUES (gen_random_uuid(), '{2}', '{first}', '{0}');
                    DELETE FROM access WHERE organization_id = '{3}' AND app_id = '{first}';
                    UPDATE memberships SET ended_at = CASE WHEN {4} THEN now() END WHERE id = '{5}'",
                    shared.membership,
                    shared.person.as_uuid(),
                    b.organization,
                    a.organization,
                    who == "one who left here",
                    a.shared.membership,
                );
                fixture.database.run(there).await;
                shared
            };
            let called = opened(store, first, comes).await;
            let SamlOpened::Opened(called) = called else {
                panic!("{who}: {called:?}");
            };
            // Their address was somebody else's, who came to the second by it, and a person said of both that they
            // have it.
            let was = format!(
                "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id,
                    over_apps, over_turns)
                VALUES ('{}', '{second}', '{ID}', saml_name('{second}', '{ID}', '{}'), 1, '{}',
                    ARRAY['{first}'::uuid], '{{-1}}')",
                a.organization,
                called.name,
                a.member.person.as_uuid(),
            );
            fixture.database.run(was).await;
            let still = opened(store, first, comes).await;
            assert!(matches!(still, SamlOpened::Opened(_)), "{who}: {still:?}");
            assert_eq!(does().await, not_known, "{who}");
            if who == "a stranger" {
                // Closed since, what they are called there still counts at both.
                let close = "DELETE FROM app_organizations WHERE organization_id = ";
                let close = format!(
                    "BEGIN; SET LOCAL session_replication_role = replica; {close}'{}'; ",
                    a.organization
                );
                let open = "SELECT count(*) FROM app_organizations";
                let was_open = fixture.database.value(open).await;
                fixture.database.run(format!("{close}COMMIT")).await;
                assert_ne!(fixture.database.value(open).await, was_open);
                assert_eq!(does().await, not_known);
                open_to_b_again(&fixture).await;
            }
            let moved = store.change_saml_app(&by, &at_second, None, &aside).await;
            moved.unwrap();
            let now = opened(store, first, comes).await;
            assert_eq!(now, SamlOpened::AnothersName, "{who}");
        }
    }

    /// As it was closed above, with the access that they still have.
    async fn open_to_b_again(fixture: &Fixture) {
        let opened = format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ('{0}', '{1}', '{0}'), ('{0}', '{1}', '{2}')",
            fixture.a.organization, fixture.a.app, fixture.b.organization
        );
        fixture.database.run(opened).await;
    }

    async fn opened_by(fixture: &Fixture, app: &Ref<AppId>, who: &Member) -> SamlOpened {
        match app {
            Ref::Id(id) => opened(&fixture.store, *id, who).await,
            Ref::Name(_) => panic!("the id is used here"),
        }
    }

    /// Refusal R44. It can have been in the other one's place until then.
    #[tokio::test]
    async fn what_an_app_was_told_before_it_was_another_account_counts_for_the_other() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let first = Ref::Id(notes(&fixture).await.app.id);
        let (sam, me) = (a.member.membership, a.admin.membership);
        let second = new("second", connection(ID, "https://notes.example.com/second"));
        let second = Ref::Id(add(store, &by, &second).await.unwrap().app.id);
        let set = async |app, who, name: &str, was: &[MembershipId]| {
            let kept = (!was.is_empty()).then_some(SamlNameThere::Kept);
            let set = store.set_saml_person_id(&by, app, who, Some(name), was, kept);
            set.await
        };
        // The first is moved, and only then said to be another account.
        let moved = SamlChange {
            another_account: true,
            ..answers_at("https://notes.example.com/new")
        };
        let moved = store.change_saml_app(&by, &first, None, &moved).await;
        moved.unwrap();
        assert_eq!(whose(set(&second, me, "boss", &[]).await), [sam]);
        set(&second, me, "boss", &[sam]).await.unwrap();
        // So does what it is told since, and what was given there counts here.
        set(&first, sam, "chief", &[]).await.unwrap();
        assert_eq!(whose(set(&second, me, "chief", &[]).await), [sam]);
        set(&second, me, "chief", &[sam]).await.unwrap();
        assert_eq!(whose(set(&first, sam, "boss", &[]).await), [sam, me]);
    }

    /// Whoever is on their way in while the id changes is known to the app that they were read for.
    #[tokio::test]
    async fn a_name_is_kept_for_the_id_that_the_app_had_when_it_was_told() {
        let fixture = shown().await;
        let a = &fixture.a;
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        // Their way in stops just before the name is written down.
        let mut holder = fixture.database.superuser().await;
        let hold = format!(
            "SELECT pg_advisory_lock(hashtextextended(concat_ws(' ', 'saml name', '{}',
                hallkeep.saml_fold(address::text)), 0)) FROM hallkeep.memberships WHERE id = '{}'",
            a.organization, a.member.membership
        );
        holder.execute(AssertSqlSafe(hold)).await.unwrap();
        let waiting = async |many: &str| {
            let sql = "SELECT count(*)::text FROM pg_stat_activity
                WHERE datname = current_database() AND wait_event_type = 'Lock'";
            for _ in 0..200 {
                if fixture.database.value(sql.to_owned()).await == many {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("{many} wait for a lock");
        };
        let one = granted(&fixture.store, a.app, &a.member).await;
        let comes = fixture.store.open_by_saml(one, BEGUN_HERE, now());
        let change = with_id("https://other.example.com");
        let changes = async {
            waiting("1").await;
            let changes = fixture.store.change_saml_app(&by, &app, None, &change);
            let lets_go = async {
                waiting("2").await;
                holder.close().await.unwrap();
            };
            tokio::join!(changes, lets_go).0
        };
        let (came, changed) = tokio::join!(comes, changes);
        changed.unwrap();
        let SamlOpened::Opened(came) = came.unwrap() else {
            panic!("they come in");
        };
        let kept = "SELECT string_agg(entity_id, ' ') FROM saml_names
            WHERE name = saml_name(app_id, entity_id, 'member-a@example.com')";
        let kept = fixture.database.value(kept.to_owned()).await;
        assert_eq!(
            (came.name.as_str(), kept),
            ("member-a@example.com", came.app.connection.id)
        );
    }

    /// Whoever changes the kind of name ticks this number, so it is not less than there are.
    #[tokio::test]
    async fn an_app_that_got_another_id_still_knows_whoever_was_there() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        let permanent = SamlNamingChange {
            from: Some(SamlNameFrom::PermanentId),
            ..SamlNamingChange::default()
        };
        let other_kind = SamlChange {
            naming: Some(connection(ID, ANSWERS).naming.changed(&permanent)),
            ..SamlChange::default()
        };
        let known = async || {
            let does = store.saml_would(&by, &app, &other_kind).await;
            does.unwrap().renamed
        };
        fixture.database.run("DELETE FROM saml_names").await;
        assert_eq!(known().await, 0);
        for who in [&a.member, &a.admin] {
            let came = opened_by(&fixture, &app, who).await;
            assert!(matches!(came, SamlOpened::Opened(_)));
        }
        assert_eq!(known().await, 2);
        let moved = with_id("https://other.example.com");
        store
            .change_saml_app(&by, &app, None, &moved)
            .await
            .unwrap();
        assert_eq!(known().await, 2);
        // One of them comes back, and is still one.
        opened_by(&fixture, &app, &a.member).await;
        assert_eq!(known().await, 2);
    }

    /// The app of the first organization is open to the second as well, and to its member.
    async fn open_to_b(fixture: &Fixture) {
        let (a, b) = (&fixture.a, &fixture.b);
        let opened = format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
                VALUES ('{}', '{app}', '{there}');
            INSERT INTO access (id, organization_id, app_id, membership_id)
                VALUES (gen_random_uuid(), '{there}', '{app}', '{}')",
            a.organization,
            b.member.membership,
            app = a.app,
            there = b.organization,
        );
        fixture.database.run(opened).await;
    }

    /// Postgres lets any number share a row past whoever waits to have it alone. Somebody who opened the app over
    /// and over would keep an admin from changing it, or from removing it, for as long as they like.
    #[tokio::test]
    async fn whoever_keeps_opening_an_app_keeps_nobody_from_changing_it() {
        for what in [
            "change",
            "another name",
            "another account",
            "a plan",
            "removal",
            "closing",
            "giving up",
        ] {
            let fixture = shown().await;
            let (a, store) = (&fixture.a, &patient(&fixture.store));
            let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
            let there = admin(&fixture, &fixture.b).await;
            open_to_b(&fixture).await;
            // Whoever gives it up waits for their own alone.
            let comes = if what == "giving up" {
                &fixture.b.member
            } else {
                &a.member
            };
            // Both can come, and each stops at their own name until the test lets them go on.
            let hold = |member: &Member| {
                format!(
                    "SELECT pg_advisory_lock(hashtextextended(concat_ws(' ', 'saml name', '{}',
                        hallkeep.saml_fold(address::text)), 0)) FROM hallkeep.memberships
                    WHERE id = '{}'",
                    a.organization, member.membership
                )
            };
            let mut plan = None;
            if what == "a plan" {
                fixture.database.run("DELETE FROM oidc_connections").await;
                let to = "https://notes.example.com/new";
                plan = Some(moves(store, &by, a, to).await.id);
            }
            let mut holder = fixture.database.superuser().await;
            holder.execute(AssertSqlSafe(hold(comes))).await.unwrap();
            let one = granted(store, a.app, comes).await;
            let another = granted(store, a.app, comes).await;

            let is_changed = std::cell::Cell::new(false);
            let first = store.open_by_saml(one, BEGUN_HERE, now());
            let changes = async {
                fixture.database.until_waiting(1, || false).await;
                match what {
                    "removal" => {
                        let removed =
                            store.take_away(&by, Permission::ManageApps, |mut tx, taking| {
                                let by = &by;
                                async move {
                                    let mention = tx.saml_app(&Ref::Id(a.app)).await?.app;
                                    let ended =
                                        tx.remove_apps(&taking, by, &[mention], None).await?;
                                    Ok((tx, (), ended))
                                }
                            });
                        removed.await.unwrap();
                    }
                    "a plan" => {
                        store.apply_plan(&by, plan.unwrap(), now()).await.unwrap();
                    }
                    "another name" => {
                        let renamed = AppChange {
                            name: Some("another-name".to_owned()),
                            ..AppChange::default()
                        };
                        let renamed = store.change_app(&by, &app, None, &renamed, now()).await;
                        renamed.unwrap();
                    }
                    "closing" => {
                        let closed = store.close_app(&by, &app, a.organization).await;
                        closed.unwrap();
                    }
                    "giving up" => {
                        store.give_up_app(&there, a.app).await.unwrap();
                    }
                    _ => {
                        let change = SamlChange {
                            another_account: what == "another account",
                            ..answers_at("https://notes.example.com/new")
                        };
                        let changed = store.change_saml_app(&by, &app, None, &change);
                        changed.await.unwrap();
                    }
                }
                is_changed.set(true);
            };
            let second = async {
                fixture.database.until_waiting(2, || false).await;
                let came = store
                    .open_by_saml(another, BEGUN_HERE, now())
                    .await
                    .unwrap();
                assert!(is_changed.get(), "{what}: they came past whoever waits");
                came
            };
            let lets_go = async {
                fixture.database.until_waiting(3, || false).await;
                // The first is still on their way. Without them, only whoever waits for the app is left.
                holder.close().await.unwrap();
            };
            let (first, (), second, ()) = tokio::join!(first, changes, second, lets_go);
            assert!(matches!(first, Ok(SamlOpened::Opened(_))), "{what}");
            let is_told = match what {
                "removal" => matches!(second, SamlOpened::AddressGone),
                "closing" | "giving up" => matches!(second, SamlOpened::Changed),
                _ => !matches!(second, SamlOpened::AddressGone | SamlOpened::Changed),
            };
            assert!(is_told, "{what}: {second:?}");
        }
    }

    /// Giving an app up can take long, and an organization can do it over and over. Those of the app's own
    /// organization come in meanwhile, and it is changed, also while somebody of the other one waits to come in.
    #[tokio::test]
    async fn an_organization_that_gives_an_app_up_keeps_nobody_else_out() {
        let fixture = shown().await;
        let (a, b, store) = (&fixture.a, &fixture.b, &patient(&fixture.store));
        let (by, there) = (admin(&fixture, a).await, admin(&fixture, b).await);
        open_to_b(&fixture).await;
        let theirs = granted(store, a.app, &b.member).await;
        // It stops in the middle, when it has told everything and closes the app.
        let mut holder = fixture.database.superuser().await;
        let hold = format!(
            "BEGIN; SELECT FROM hallkeep.app_organizations
            WHERE app_id = '{}' AND served_organization_id = '{}' FOR KEY SHARE",
            a.app, b.organization
        );
        holder.execute(AssertSqlSafe(hold)).await.unwrap();

        let is_given_up = std::cell::Cell::new(false);
        let gives_up = async {
            store.give_up_app(&there, a.app).await.unwrap();
            is_given_up.set(true);
        };
        let waits = async {
            fixture.database.until_waiting(1, || false).await;
            store.open_by_saml(theirs, BEGUN_HERE, now()).await.unwrap()
        };
        let others = async {
            fixture.database.until_waiting(2, || false).await;
            let own = granted(store, a.app, &a.member).await;
            let came = store.open_by_saml(own, BEGUN_HERE, now());
            let came = within_a_minute("somebody of the app's own organization", came).await;
            assert!(matches!(came, Ok(SamlOpened::Opened(_))), "{came:?}");
            let (app, change) = (Ref::Id(a.app), answers_at("https://notes.example.com/new"));
            let changed = store.change_saml_app(&by, &app, None, &change);
            within_a_minute("its admin", changed).await.unwrap();
            assert!(!is_given_up.get());
            holder.close().await.unwrap();
        };
        let ((), theirs, ()) = tokio::join!(gives_up, waits, others);
        assert_eq!(theirs, SamlOpened::Changed);
    }

    /// The same as it comes in life: ten connections of one person, without a pause, and an admin who does all
    /// that there is to do with the app. Nothing of it may wait until Postgres gives up.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_admin_gets_their_way_while_somebody_opens_the_app_without_a_pause() {
        let fixture = shown().await;
        let a = &fixture.a;
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        // One copy of the program lets fewer of one person in at once.
        let mut copies = Vec::new();
        for _ in 0..5 {
            copies.push(open(&fixture.database.url()).await);
        }
        let is_over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let came = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut all = tokio::task::JoinSet::new();
        for at in 0..10 {
            let (store, is_over, came) = (copies[at / 2].clone(), is_over.clone(), came.clone());
            let (id, person, session) = (a.app, a.member.person, a.member.session);
            all.spawn(async move {
                while !is_over.load(SeqCst) {
                    let decided = decide_access(&store, person, id, None, session, now()).await;
                    // While they have no access, and while the program says that it is busy.
                    let Ok(Decision::Granted(granted)) = decided else {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        continue;
                    };
                    if let Ok(SamlOpened::Opened(_)) =
                        store.open_by_saml(granted, BEGUN_HERE, now()).await
                    {
                        came.fetch_add(1, SeqCst);
                    }
                }
            });
        }
        let store = &open(&fixture.database.url()).await;
        // Only once they come, before each of the steps.
        let come = async |step: &str| {
            let before = came.load(SeqCst);
            let more = async || came.load(SeqCst) >= before + 10;
            crate::testing::until(step, more).await;
        };
        let switch = |enabled| AppChange {
            enabled: Some(enabled),
            ..AppChange::default()
        };
        for turn in 0..8 {
            come("they come").await;
            let change = answers_at(&format!("https://notes.example.com/{turn}"));
            let changed = store.change_saml_app(&by, &app, None, &change).await;
            changed.unwrap_or_else(|why| panic!("change {turn}: {why:?}"));

            come("they come after a change").await;
            let renamed = AppChange {
                name: Some(format!("notes-{turn}")),
                ..AppChange::default()
            };
            let renamed = store.change_app(&by, &app, None, &renamed, now()).await;
            renamed.unwrap_or_else(|why| panic!("name {turn}: {why:?}"));

            come("they come under another name").await;
            for enabled in [false, true] {
                let switch = switch(enabled);
                let switched = store.change_app(&by, &app, None, &switch, now()).await;
                switched.unwrap_or_else(|why| panic!("{enabled} {turn}: {why:?}"));
            }
        }
        come("they come before their access ends").await;
        let page = Page {
            after: None,
            limit: 50,
        };
        let filter = GrantFilter {
            app: Some(a.app),
            ..GrantFilter::default()
        };
        let grants = store.grants(&by, &filter, page).await.unwrap().items;
        for grant in grants {
            store.remove_grant(&by, grant.id).await.unwrap();
        }
        let decided = decide_access(store, a.member.person, a.app, None, a.member.session, now());
        assert!(matches!(decided.await, Ok(Decision::Refused(_))));

        let member = Holder::Person(a.member.membership);
        let granted = store.grant(&by, &app, &member, None, None, now()).await;
        granted.unwrap();
        come("they come before it is closed to them").await;
        let closed = store.close_app(&by, &app, a.organization).await;
        closed.unwrap_or_else(|why| panic!("closing: {why:?}"));
        let opened = format!(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ('{0}', '{1}', '{0}')",
            a.organization, a.app
        );
        fixture.database.run(opened).await;
        let granted = store.grant(&by, &app, &member, None, None, now()).await;
        granted.unwrap();
        come("they come before it is removed").await;
        let removed = store.remove_app(&by, &app, None).await;
        removed.unwrap_or_else(|why| panic!("removal: {why:?}"));
        is_over.store(true, SeqCst);
        within_a_minute("whoever opened it", all.join_all()).await;
    }

    /// Neither has seen the other when they begin. Changes of one organization wait for each other.
    #[tokio::test]
    async fn of_two_that_get_one_id_at_once_one_waits() {
        let fixture = shown().await;
        let a = &fixture.a;
        let_agents(&fixture, true).await;
        let robot = agent(&fixture.store, a, "caller", [5; 32]).await.0;
        let another = agent(&fixture.store, a, "another", [6; 32]).await.0;
        let other = open(&fixture.database.url()).await;
        for pair in 0..20 {
            let together = Barrier::new(2);
            let adds = async |store: &Store, by: &Acting, which: &str| {
                let id = format!("https://pair-{pair}.example.com");
                let answers = format!("{id}/{which}");
                let new = new(&format!("{which}-{pair}"), connection(&id, &answers));
                together.wait().await;
                add(store, by, &new).await
            };
            let (one, two) = tokio::join!(
                adds(&fixture.store, &robot, "one"),
                adds(&other, &another, "two")
            );
            let done = [one.is_ok(), two.is_ok()]
                .into_iter()
                .collect::<BTreeSet<_>>();
            assert_eq!(done.len(), 2, "{pair}: {one:?} {two:?}");
            waits(if one.is_ok() { two } else { one });
        }
    }

    /// Refusals R26 and R44. An app with an id of its own at the server of another one. A service that does not
    /// look at whom an answer is for takes it for that one.
    #[tokio::test]
    async fn an_app_at_the_address_of_another_waits_with_whatever_id() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let first = notes(&fixture).await.app;
        let by = admin(&fixture, a).await;
        let_agents(&fixture, true).await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let aside = answers_at("https://notes.example.com/new");
        let app = Ref::Id(first.id);
        let aside = store.change_saml_app(&by, &app, None, &aside).await;
        aside.unwrap();
        let other = |address: &str| new("other", connection("https://other.example.com", address));
        // Also where it took answers before.
        let also = [
            "https://notes.example.com/new",
            "https://NOTES.example.com/saml",
            "https://notes.example.com:443/saml",
            "https://notes.example.com/x/../saml",
            "https://notes.example.com/s%61ml",
            "https://notes.example.com./saml",
            "https://notes.example.com/saml?x=1",
            // Each of these is /saml to one server or another.
            "https://notes.example.com/saml;%2F..",
            "https://notes.example.com/saml;x%2Fy",
            "https://notes.example.com/x%5Cx%2F../saml",
            "http://notes.example.com/saml",
            "https://notes.example.com/elsewhere",
        ];
        for address in also.into_iter().chain([ANSWERS]) {
            let (_, others) = before_it(&waits(add(store, &robot, &other(address)).await));
            let [one] = others.as_slice() else {
                panic!("{others:?}");
            };
            assert_eq!((&one.app, one.saml_id.as_str()), (&first, ID));
            assert_eq!((one.account, one.people), (SamlAccount::AnotherId, 1));
        }
        let own = add(store, &robot, &other("https://other.example.com/saml")).await;
        let own = Ref::Id(own.unwrap().app.id);
        // Alone at its server, it may move there.
        let moved = answers_at("https://other.example.com/new");
        let moved = store.change_saml_app(&robot, &own, None, &moved).await;
        moved.unwrap();
        let change = answers_at(ANSWERS);
        waits(store.change_saml_app(&robot, &own, None, &change).await);
        // Beside another one it may not.
        let beside = new(
            "beside",
            connection("https://b.example.com", "https://other.example.com/b"),
        );
        add(store, &by, &beside).await.unwrap();
        let moved = answers_at("https://other.example.com/saml");
        waits(store.change_saml_app(&robot, &own, None, &moved).await);
    }

    const SECOND: &str = "https://notes.example.com/second";
    const OTHER: &str = "https://other.example.com";

    fn above<T>() -> Result<T> {
        Err(NotAllowed::AboveOwnRole.into())
    }

    fn apart() -> SamlChange {
        SamlChange {
            another_account: true,
            ..SamlChange::default()
        }
    }

    /// The member and somebody beside them are owners, and the admin is none. Gives how each of the last two does it.
    async fn an_admin_and_an_owner(fixture: &Fixture) -> (Acting, Acting) {
        let (store, a) = (&fixture.store, &fixture.a);
        for who in [&a.member, &a.shared] {
            is_owner(fixture, who).await;
        }
        let owner = inside(store, a, &a.shared).await;
        (admin(fixture, a).await, owner)
    }

    async fn has_access(fixture: &Fixture, app: &Ref<AppId>, who: &Member) {
        let by = Acting::operator(fixture.a.organization);
        let to = Holder::Person(who.membership);
        let given = fixture.store.grant(&by, app, &to, None, None, now()).await;
        given.unwrap();
    }

    async fn is_boss(
        fixture: &Fixture,
        by: &Acting,
        app: &Ref<AppId>,
        who: &Member,
        was: &[&Member],
        there: Option<SamlNameThere>,
    ) -> Result<()> {
        let was: Vec<_> = was.iter().map(|one| one.membership).collect();
        let (store, who) = (&fixture.store, who.membership);
        let set = store.set_saml_person_id(by, app, who, Some("boss"), &was, there);
        set.await
    }

    /// As what they come, if they come.
    async fn comes_as(fixture: &Fixture, app: &Ref<AppId>, who: &Member) -> Option<String> {
        match opened_by(fixture, app, who).await {
            SamlOpened::Opened(sign_in) => Some(sign_in.name),
            SamlOpened::AnothersName => None,
            other => panic!("{other:?}"),
        }
    }

    /// How a second app is there beside the first, before anybody is known at either.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Beside {
        /// With its id, and it says or the first one says that it is another account, at this address.
        Says(&'static str),
        FirstSays(&'static str),
        /// With another id at this address.
        OtherId(&'static str),
        /// It had its id and address before, and has the id again.
        CameBack,
        /// It is another account elsewhere, and the first one is gone.
        FirstGone,
    }

    async fn beside(fixture: &Fixture, by: &Acting, how: Beside) -> [Ref<AppId>; 2] {
        let (store, a) = (&fixture.store, &fixture.a);
        let change = async |app: &Ref<AppId>, change: SamlChange| {
            let changed = store.change_saml_app(by, app, None, &change).await;
            changed.unwrap();
        };
        let adds = async |name: &str, is: SamlConnection, says| {
            let mut new = new(name, is);
            new.another_account = says;
            Ref::Id(add(store, by, &new).await.unwrap().app.id)
        };
        let two = if how == Beside::CameBack {
            let second = adds("second", connection(ID, ANSWERS), false).await;
            change(&second, with_id(OTHER)).await;
            let first = adds("first", connection(ID, ANSWERS), true).await;
            [first, second]
        } else {
            let first = adds("first", connection(ID, ANSWERS), false).await;
            let (is, says) = match how {
                Beside::Says(at) => (connection(ID, at), true),
                Beside::FirstSays(at) => (connection(ID, at), false),
                Beside::OtherId(at) => (connection(OTHER, at), false),
                Beside::CameBack | Beside::FirstGone => (connection(ID, SECOND), true),
            };
            let second = adds("second", is, says).await;
            if matches!(how, Beside::FirstSays(_)) {
                change(&first, apart()).await;
            }
            [first, second]
        };
        has_access(fixture, &two[0], &a.member).await;
        has_access(fixture, &two[1], &a.admin).await;
        two
    }

    /// Refusal R44. Two apps are one place by their id or by their address, however that is written and whatever was
    /// said of the two, and there nobody gets the name of somebody whom they do not reach.
    #[tokio::test]
    async fn a_name_of_somebody_else_in_one_place_takes_a_role_that_reaches_them() {
        use SamlNameThere::{GivenUp, Kept};
        for how in [
            Beside::Says(SECOND),
            Beside::Says("https://notes.example.com/saml?x=1"),
            Beside::Says("https://notes.example.com/saml/"),
            Beside::Says("https://NOTES.example.com:443/./s%61ML"),
            Beside::FirstSays(SECOND),
            Beside::FirstSays("https://notes.example.com/saml/"),
            Beside::OtherId(ANSWERS),
            Beside::OtherId("https://notes.example.com/saml/"),
            Beside::CameBack,
            Beside::FirstGone,
        ] {
            let fixture = shown().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let (by, owner) = an_admin_and_an_owner(&fixture).await;
            let [first, second] = beside(&fixture, &by, how).await;
            let boss = is_boss(&fixture, &owner, &first, &a.member, &[], None).await;
            boss.unwrap();
            let is_gone = matches!(how, Beside::CameBack | Beside::FirstGone);
            if let Ref::Id(first) = first
                && is_gone
            {
                remove(store, a, first).await;
            }
            if how == Beside::FirstGone {
                // Whoever has left was an owner still.
                let runs_it = Acting::operator(a.organization);
                let left = end_membership(store, &runs_it, a.member.membership).await;
                left.unwrap();
            }
            if how == Beside::CameBack {
                let back = store
                    .change_saml_app(&by, &second, None, &with_id(ID))
                    .await;
                back.unwrap();
            }

            for there in [None, Some(Kept), Some(GivenUp)] {
                let taken = is_boss(&fixture, &by, &second, &a.admin, &[&a.member], there).await;
                assert_eq!(taken, above(), "{how:?} {there:?}");
            }
            assert_ne!(
                comes_as(&fixture, &second, &a.admin).await.as_deref(),
                Some("boss"),
                "{how:?}"
            );
            if !is_gone {
                assert_eq!(
                    comes_as(&fixture, &first, &a.member).await.as_deref(),
                    Some("boss"),
                    "{how:?}"
                );
            }

            // Whoever reaches them settles it. At one address it is one person's, whatever is said.
            let may_be_two = matches!(how, Beside::Says(SECOND) | Beside::FirstSays(SECOND));
            let asked = is_boss(&fixture, &owner, &second, &a.admin, &[&a.member], None).await;
            if may_be_two {
                assert_eq!(whose(asked), [a.member.membership], "{how:?}");
                let was = [&a.member];
                let kept = is_boss(&fixture, &owner, &second, &a.admin, &was, Some(Kept)).await;
                kept.unwrap();
            } else {
                asked.unwrap();
            }
            assert_eq!(
                comes_as(&fixture, &second, &a.admin).await.as_deref(),
                Some("boss"),
                "{how:?}"
            );
            if !is_gone {
                let still = comes_as(&fixture, &first, &a.member).await;
                assert_eq!(still.is_some(), may_be_two, "{how:?}");
            }
        }
    }

    /// Whoever changes an app reads before it who waits then, and it is who does: also by an address alone, and also
    /// where it is said again that the two are two accounts.
    #[tokio::test]
    async fn who_waits_where_two_apps_meet_is_known_before_it() {
        const THIRD: &str = "https://notes.example.com/third";
        let there = format!("{ANSWERS}/?x");
        let elsewhere = Beside::OtherId("https://other.example.com/saml");
        for (how, to, says, keeps, waits, one_address) in [
            (elsewhere, &*there, false, true, true, true),
            (Beside::Says(SECOND), &*there, false, true, true, true),
            (Beside::Says(SECOND), &*there, true, true, true, true),
            (Beside::Says(SECOND), THIRD, false, true, true, false),
            (Beside::Says(SECOND), THIRD, true, true, false, false),
            (Beside::Says(SECOND), &*there, true, false, false, false),
        ] {
            let case = format!("{how:?} {to} {says} {keeps}");
            let fixture = shown().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let by = admin(&fixture, a).await;
            let two = beside(&fixture, &by, how).await;
            let boss = is_boss(&fixture, &by, &two[0], &a.member, &[], None).await;
            boss.unwrap();
            let there = (how != elsewhere).then_some(if keeps {
                SamlNameThere::Kept
            } else {
                SamlNameThere::GivenUp
            });
            let was: &[&Member] = if how == elsewhere { &[] } else { &[&a.member] };
            let boss = is_boss(&fixture, &by, &two[1], &a.admin, was, there).await;
            boss.unwrap();
            let come = async || {
                let first = comes_as(&fixture, &two[0], &a.member).await.is_some();
                [first, comes_as(&fixture, &two[1], &a.admin).await.is_some()]
            };
            assert_eq!(come().await, [keeps, true], "{case}");

            let to = SamlChange {
                another_account: says,
                ..answers_at(to)
            };
            let moves = store.saml_would(&by, &two[1], &to).await.unwrap().moves;
            store
                .change_saml_app(&by, &two[1], None, &to)
                .await
                .unwrap();
            assert_eq!(come().await, [keeps && !waits, !waits], "{case}");
            let named = "SELECT string_agg(name, ',' ORDER BY name) FROM memberships WHERE id IN";
            let named = format!(
                "{named} ('{}', '{}')",
                a.member.membership, a.admin.membership
            );
            let named = fixture.database.value(named).await;
            let (who, at) = if waits {
                (each_part(&named), vec!["FIRST".to_owned()])
            } else {
                (Vec::new(), Vec::new())
            };
            let is = SamlMove {
                apps: u32::from(how != elsewhere && !says),
                people: if waits { 2 } else { 0 },
                of_others: false,
                who,
                at,
                one_address,
            };
            assert_eq!(moves, is, "{case}");
        }
    }

    /// Refusal R44. A name that two have under one app alone, each from when it was at another place, is two
    /// people's again when the app comes to be one with where it was.
    #[tokio::test]
    async fn an_app_that_comes_back_to_where_it_was_takes_a_role_that_reaches_whoever_was_there() {
        const MOVED: &str = "https://other.example.com/saml";
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, owner) = an_admin_and_an_owner(&fixture).await;
        let app = add(store, &by, &new("first", connection(ID, ANSWERS))).await;
        let app = Ref::Id(app.unwrap().app.id);
        has_access(&fixture, &app, &a.member).await;
        has_access(&fixture, &app, &a.admin).await;
        let there = is_boss(&fixture, &owner, &app, &a.member, &[], None).await;
        there.unwrap();
        // An app keeps its id while somebody has an id of their own there. That they had it stays.
        let member = a.member.membership;
        let taken = store.set_saml_person_id(&owner, &app, member, None, &[], None);
        taken.await.unwrap();
        let moved = SamlChange {
            id: Some(OTHER.to_owned()),
            ..answers_at(MOVED)
        };
        let moved = store.change_saml_app(&owner, &app, None, &moved).await;
        moved.unwrap();
        let since = is_boss(&fixture, &by, &app, &a.admin, &[], None).await;
        since.unwrap();

        let back = answers_at(ANSWERS);
        let would = store.saml_would(&by, &app, &back).await.unwrap();
        assert_eq!(would.moves.people, 2);
        let done = store.change_saml_app(&by, &app, None, &back).await;
        assert_eq!(done.map(drop), above());
        let done = store.change_saml_app(&owner, &app, None, &back).await;
        done.unwrap();
        assert_eq!(comes_as(&fixture, &app, &a.admin).await, None);
    }

    /// Whoever has a name at another account beside the app, as a person said, does not wait when a third app
    /// comes to it with somebody else of that name, and takes no role that reaches them.
    #[tokio::test]
    async fn whoever_has_a_name_at_another_account_does_not_count_among_who_would_wait() {
        const THIRD: &str = "https://other.example.com/saml";
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, owner) = an_admin_and_an_owner(&fixture).await;
        let [first, second] = beside(&fixture, &by, Beside::Says(SECOND)).await;
        let third = add(store, &by, &new("third", connection(OTHER, THIRD))).await;
        let third = Ref::Id(third.unwrap().app.id);
        let one = is_boss(&fixture, &owner, &second, &a.shared, &[], None).await;
        one.unwrap();
        let kept = Some(SamlNameThere::Kept);
        let was = [&a.shared];
        let another = is_boss(&fixture, &owner, &first, &a.member, &was, kept).await;
        another.unwrap();
        let at_third = is_boss(&fixture, &by, &third, &a.admin, &[], None).await;
        at_third.unwrap();

        let moves = SamlChange {
            another_account: true,
            ..answers_at(THIRD)
        };
        let would = store.saml_would(&by, &first, &moves).await.unwrap();
        assert_eq!(would.moves.people, 2, "{:?}", would.moves);
    }

    fn each_part(all: &str) -> Vec<String> {
        all.split(',').map(str::to_owned).collect()
    }

    /// Two who have a name at two accounts of which nobody ever said that both keep it wait, and one word is enough.
    #[tokio::test]
    async fn a_name_that_two_have_without_a_word_waits_for_one() {
        let fixture = shown().await;
        let a = &fixture.a;
        let by = admin(&fixture, a).await;
        let two = beside(&fixture, &by, Beside::Says(SECOND)).await;
        let kept = Some(SamlNameThere::Kept);
        let boss = is_boss(&fixture, &by, &two[0], &a.member, &[], None).await;
        boss.unwrap();
        let boss = is_boss(&fixture, &by, &two[1], &a.admin, &[&a.member], kept).await;
        boss.unwrap();
        let none = "UPDATE saml_names SET over_apps = '{}', over_turns = '{}'";
        fixture.database.run(none).await;
        let come = async || {
            let first = comes_as(&fixture, &two[0], &a.member).await.is_some();
            [first, comes_as(&fixture, &two[1], &a.admin).await.is_some()]
        };
        assert_eq!(come().await, [false, false]);
        let both = [&a.member, &a.admin];
        let asked = is_boss(&fixture, &by, &two[1], &a.admin, &both, None).await;
        let Err(Error::Management(Failure::Saml(SamlFailure::PersonIdWas(asked)))) = asked else {
            panic!("{asked:?}")
        };
        // Each with where they had it, which is said only of whoever had it elsewhere.
        let at = asked.was.iter().map(|one| (one.id, one.at.as_deref()));
        let at: std::collections::BTreeMap<_, _> = at.collect();
        assert_eq!(at[&a.member.membership], Some("FIRST"));
        assert_eq!(at[&a.admin.membership], None);
        let word = is_boss(&fixture, &by, &two[1], &a.admin, &both, kept).await;
        word.unwrap();
        assert_eq!(come().await, [true, true]);

        // Whoever had one at both had it at this one, whichever was the last.
        for (turn, app) in [(1, &two[1]), (1, &two[0])] {
            let Ref::Id(app) = app else { panic!() };
            remember(&fixture, a, *app, "chief", turn, &a.member).await;
        }
        let (store, who) = (&fixture.store, a.admin.membership);
        let set = store.set_saml_person_id(&by, &two[1], who, Some("chief"), &[], None);
        let Err(Error::Management(Failure::Saml(SamlFailure::PersonIdWas(asked)))) = set.await
        else {
            panic!()
        };
        let at = asked.was.iter().map(|one| (one.id, one.at.clone()));
        assert_eq!(at.collect::<Vec<_>>(), [(a.member.membership, None)]);
    }

    /// What people of another organization are called is not known here, so it is not said that nobody waits, also
    /// where the two apps have no id in common.
    #[tokio::test]
    async fn an_address_alone_does_not_say_that_nobody_from_elsewhere_waits() {
        let fixture = shown().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = admin(&fixture, a).await;
        let elsewhere = Beside::OtherId("https://other.example.com/saml");
        let [first, second] = beside(&fixture, &by, elsewhere).await;
        let (Ref::Id(at_first), Ref::Id(at_second)) = (&first, &second) else {
            panic!()
        };
        remember(&fixture, a, *at_first, "one@example.com", 1, &a.member).await;
        remember(&fixture, a, *at_second, "two@example.com", 1, &b.member).await;
        let to = answers_at(ANSWERS);
        let does = store.saml_would(&by, &second, &to).await.unwrap();
        let is = SamlMove {
            of_others: true,
            ..SamlMove::default()
        };
        assert_eq!(does.moves, is);
    }

    /// What it knew under the id that it had is nothing to an app that only has the same id now.
    #[tokio::test]
    async fn who_is_known_under_another_id_waits_alone() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let [first, second] = beside(&fixture, &by, Beside::OtherId(SECOND)).await;
        let (Ref::Id(at_first), Ref::Id(at_second)) = (&first, &second) else {
            panic!()
        };
        let address = "SELECT address::text FROM memberships WHERE id =";
        let address = format!("{address} '{}'", a.member.membership);
        let address = fixture.database.value(address).await;
        remember(&fixture, a, *at_first, &address, 1, &a.member).await;
        remember(&fixture, a, *at_second, &address, 1, &a.admin).await;
        for says in [true, false] {
            let to = SamlChange {
                another_account: says,
                ..with_id(ID)
            };
            let moves = store.saml_would(&by, &second, &to).await.unwrap().moves;
            assert_eq!((moves.people, moves.one_address), (1, false));
        }
        let to = SamlChange {
            another_account: true,
            ..with_id(ID)
        };
        let changed = store.change_saml_app(&by, &second, None, &to).await;
        changed.unwrap();
        assert!(comes_as(&fixture, &first, &a.member).await.is_some());
    }

    /// Refusal R44. The other way round: whoever comes later, by themselves, makes no second person of the name. They
    /// are told of nobody, and whoever reaches both says whose it is.
    #[tokio::test]
    async fn whoever_comes_later_to_one_place_waits_for_a_word() {
        for how in [
            Beside::Says(SECOND),
            Beside::Says("https://notes.example.com/saml/"),
            Beside::OtherId(ANSWERS),
        ] {
            let fixture = shown().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let (by, owner) = an_admin_and_an_owner(&fixture).await;
            let [first, second] = beside(&fixture, &by, how).await;
            let address = "SELECT address::text FROM memberships WHERE id = ";
            let address = format!("{address}'{}'", a.member.membership);
            let address = fixture.database.value(address).await;
            let Ref::Id(app) = second else { panic!() };
            remember(&fixture, a, app, &address, 1, &a.admin).await;

            let late = opened_by(&fixture, &first, &a.member).await;
            assert_eq!(late, SamlOpened::AnothersName, "{how:?}");
            let gives = async |by: &Acting, was: &[MembershipId], there| {
                let who = a.member.membership;
                let set = store.set_saml_person_id(by, &first, who, Some(&address), was, there);
                set.await
            };
            let had = [a.admin.membership];
            let given = gives(&by, &had, Some(SamlNameThere::GivenUp)).await;
            assert_eq!(given, above(), "{how:?}");
            assert_eq!(whose(gives(&owner, &[], None).await), had, "{how:?}");
            let given = gives(&owner, &had, Some(SamlNameThere::GivenUp)).await;
            given.unwrap();
            let comes = comes_as(&fixture, &first, &a.member).await;
            assert_eq!(comes.as_ref(), Some(&address), "{how:?}");
            let last = store.in_organization(a.organization, |mut tx| {
                let (address, who) = (address.clone(), a.admin.person.as_uuid());
                async move {
                    let whose = tx.whose_saml_name(app, &address, who).await?;
                    Ok((tx, whose))
                }
            });
            assert_eq!(last.await.unwrap(), NameOf::Another, "{how:?}");
        }
    }

    /// Refusal R44. Of two accounts each can have somebody of one name, and that is said by whoever gives it, who has
    /// read who has it there. Nothing is taken for said.
    #[tokio::test]
    async fn two_people_have_one_name_at_two_accounts_by_a_word_alone() {
        use SamlNameThere::{GivenUp, Kept};
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let [first, second] = beside(&fixture, &by, Beside::Says(SECOND)).await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let (sam, me) = (&a.member, &a.admin);
        let gives = async |by: &Acting, app, who, was: &[&Member], there| {
            is_boss(&fixture, by, app, who, was, there).await
        };
        let come = async || {
            let sam = comes_as(&fixture, &first, sam).await;
            (
                sam.is_some(),
                comes_as(&fixture, &second, me).await.is_some(),
            )
        };
        gives(&by, &first, sam, &[], None).await.unwrap();
        for (by, was, there) in [
            (&by, &[][..], None),
            (&by, &[sam][..], None),
            (&by, &[][..], Some(Kept)),
            (&robot, &[sam][..], None),
        ] {
            let refused = gives(by, &second, me, was, there).await;
            let Err(Error::Management(Failure::Saml(SamlFailure::PersonIdWas(why)))) = refused
            else {
                panic!("{refused:?}");
            };
            assert_eq!(why.id, "boss");
            let there = why
                .there
                .iter()
                .map(|one| (one.app.name.as_str(), one.person.id));
            assert_eq!(there.collect::<Vec<_>>(), [("first", sam.membership)]);
        }
        // Whoever is asked for a yes reads the same, and what becomes of it.
        for there in [Kept, GivenUp] {
            let asked = waits(gives(&robot, &second, me, &[sam], Some(there)).await);
            let [
                Event::SamlPersonIdChanged {
                    there: held, kept, ..
                },
            ] = &asked.events[..]
            else {
                panic!("{asked:?}");
            };
            assert_eq!((held.len(), *kept), (1, there == Kept));
        }

        gives(&by, &second, me, &[sam], Some(Kept)).await.unwrap();
        assert_eq!(come().await, (true, true));
        // What is so is so for whoever is given it once more too, but not without a word.
        let other = store.set_saml_person_id(&by, &second, me.membership, None, &[], None);
        other.await.unwrap();
        whose(gives(&by, &second, me, &[sam, me], None).await);
        gives(&by, &second, me, &[sam, me], Some(Kept))
            .await
            .unwrap();
        assert_eq!(come().await, (true, true));
        // Now it is mine alone, and then Sam's.
        gives(&by, &second, me, &[sam, me], Some(GivenUp))
            .await
            .unwrap();
        assert_eq!(come().await, (false, true));
        gives(&by, &first, sam, &[sam, me], Some(GivenUp))
            .await
            .unwrap();
        assert_eq!(come().await, (true, false));
        gives(&by, &second, me, &[sam, me], Some(Kept))
            .await
            .unwrap();
        assert_eq!(come().await, (true, true));

        // It was said of two accounts, so it is over with them, and is there again only by a word.
        let moves = answers_at("https://notes.example.com/new");
        let moved = store.change_saml_app(&by, &second, None, &moves).await;
        moved.unwrap();
        assert_eq!(come().await, (false, false));
        is_owner(&fixture, sam).await;
        let said = store.change_saml_app(&by, &second, None, &apart()).await;
        assert_eq!(said.map(drop), above());
        let runs_it = Acting::operator(a.organization);
        let said = store
            .change_saml_app(&runs_it, &second, None, &apart())
            .await;
        said.unwrap();
        assert_eq!(come().await, (true, true));
    }

    /// How two apps come to be one place that were none, with somebody of one name at each.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Gets {
        Id,
        IdSaid,
        Address,
        AddressWrittenOtherwise,
        AddressOfOneGone,
    }

    impl Gets {
        const ALL: [Self; 5] = [
            Self::Id,
            Self::IdSaid,
            Self::Address,
            Self::AddressWrittenOtherwise,
            Self::AddressOfOneGone,
        ];

        fn change(self) -> SamlChange {
            match self {
                Self::Id => with_id(ID),
                Self::IdSaid => SamlChange {
                    another_account: true,
                    ..with_id(ID)
                },
                Self::Address | Self::AddressOfOneGone => answers_at(ANSWERS),
                Self::AddressWrittenOtherwise => answers_at("https://notes.example.com/SAML/?x"),
            }
        }
    }

    /// Each knows somebody by the address of the member: the first themselves, and the second `other`.
    async fn two_places(fixture: &Fixture, by: &Acting, other: &Member) -> [Ref<AppId>; 2] {
        let (store, a) = (&fixture.store, &fixture.a);
        let first = add(store, by, &new("first", connection(ID, ANSWERS))).await;
        let second = new(
            "second",
            connection(OTHER, "https://other.example.com/saml"),
        );
        let second = add(store, by, &second).await;
        let two = [first, second].map(|one| one.unwrap().app.id);
        let address = "SELECT address::text FROM memberships WHERE id = ";
        let address = format!("{address}'{}'", a.member.membership);
        let address = fixture.database.value(address).await;
        for (app, who) in two.into_iter().zip([&a.member, other]) {
            remember(fixture, a, app, &address, 1, who).await;
        }
        two.map(Ref::Id)
    }

    /// Refusal R44. Each of the two waits for a word from then on, so whoever does that reaches both.
    #[tokio::test]
    async fn two_apps_come_to_one_place_by_a_role_that_reaches_who_shares_a_name() {
        for how in Gets::ALL {
            for who in [
                "an admin",
                "a stranger",
                "a stranger by another name",
                "the same",
            ] {
                let fixture = shown().await;
                let (store, a) = (&fixture.store, &fixture.a);
                let (by, owner) = an_admin_and_an_owner(&fixture).await;
                let other = match who {
                    "an admin" => &a.admin,
                    "a stranger" => &fixture.b.member,
                    _ => &a.member,
                };
                let [first, second] = two_places(&fixture, &by, other).await;
                if who == "a stranger by another name" {
                    // Nobody here knows what they are called, so nobody can say that they are not the same.
                    let Ref::Id(app) = second else { panic!() };
                    remember(&fixture, a, app, "zoe", 1, &fixture.b.member).await;
                    let change = how.change();
                    let done = store.change_saml_app(&by, &second, None, &change).await;
                    assert_eq!(done.map(drop), above(), "{how:?} {who}");
                    continue;
                }
                if let Ref::Id(first) = first
                    && how == Gets::AddressOfOneGone
                {
                    remove(store, a, first).await;
                }
                let change = how.change();
                let done = store.change_saml_app(&by, &second, None, &change).await;
                if who == "the same" {
                    done.unwrap();
                    continue;
                }
                assert_eq!(done.map(drop), above(), "{how:?} {who}");
                let done = store.change_saml_app(&owner, &second, None, &change).await;
                done.unwrap();
                // Whoever has the name at the second waits for a word there.
                let Ref::Id(app) = second else { panic!() };
                let address = "SELECT address::text FROM memberships WHERE id = ";
                let address = format!("{address}'{}'", a.member.membership);
                let address = fixture.database.value(address).await;
                let now_is = store.in_organization(a.organization, |mut tx| {
                    let (address, who) = (address.clone(), other.person.as_uuid());
                    async move {
                        let whose = tx.whose_saml_name(app, &address, who).await?;
                        Ok((tx, whose))
                    }
                });
                assert_eq!(now_is.await.unwrap(), NameOf::Another, "{how:?} {who}");
                // What is so is no news, and other things change.
                let anyway = SamlChange {
                    answers_anyway: Some(true),
                    ..change
                };
                let changed = store.change_saml_app(&by, &second, None, &anyway).await;
                changed.unwrap();
            }
        }
    }

    /// All names of both are looked at, and a change has seconds. Everybody has the same name at both.
    #[tokio::test]
    async fn two_apps_of_many_people_come_to_one_place_in_time() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let [_, second] = two_places(&fixture, &by, &a.member).await;
        let many = format!(
            "SET session_replication_role = replica;
            CREATE TEMP TABLE many AS
                SELECT n, gen_random_uuid() AS person FROM generate_series(1, 5000) AS n;
            INSERT INTO people (id, name) SELECT person, 'Person ' || n FROM many;
            INSERT INTO memberships (id, organization_id, person_id, name, address, address_said)
                SELECT gen_random_uuid(), '{0}', person, 'Person ' || n, n || '@many.example.com', true
                FROM many;
            INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
                SELECT '{0}', k.app_id, k.entity_id,
                    saml_name(k.app_id, k.entity_id, n || '@many.example.com'), 1, person
                FROM many CROSS JOIN saml_app_ids k WHERE k.organization_id = '{0}';
            ANALYZE memberships; ANALYZE saml_names",
            a.organization
        );
        fixture.database.run(many).await;
        let to = answers_at(ANSWERS);
        let moved = store.change_saml_app(&by, &second, None, &to).await;
        assert_eq!(moved.map(drop), Ok(()));
    }

    /// Refusal R44. What was settled with an app is settled for the id that it had then, and not for what it knew under
    /// another one.
    #[tokio::test]
    async fn a_word_about_an_app_is_none_of_what_it_knew_under_another_id() {
        const BEFORE: &str = "https://before.example.com/saml";
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, owner) = an_admin_and_an_owner(&fixture).await;
        let first = add(store, &by, &new("first", connection(OTHER, BEFORE))).await;
        let app = first.unwrap().app.id;
        let first = Ref::Id(app);
        remember(&fixture, a, app, "boss", 1, &a.member).await;
        let moves = SamlChange {
            id: Some(ID.to_owned()),
            ..answers_at(ANSWERS)
        };
        store
            .change_saml_app(&by, &first, None, &moves)
            .await
            .unwrap();
        let shared = is_boss(&fixture, &owner, &first, &a.shared, &[], None).await;
        shared.unwrap();
        let second = add(store, &by, &new("second", connection(ID, SECOND))).await;
        let app = second.unwrap().app.id;
        let second = Ref::Id(app);
        let mine = is_boss(&fixture, &owner, &second, &a.admin, &[&a.shared], None).await;
        mine.unwrap();
        has_access(&fixture, &second, &a.admin).await;
        assert!(comes_as(&fixture, &second, &a.admin).await.is_some());

        let to = answers_at(BEFORE);
        let moved = store.change_saml_app(&by, &second, None, &to).await;
        assert_eq!(moved.map(drop), above());
        let moved = store.change_saml_app(&owner, &second, None, &to).await;
        moved.unwrap();
        assert_eq!(comes_as(&fixture, &second, &a.admin).await, None);
    }

    /// Refusal R44. The word of two accounts is over once one of them had another id, whoever of the two said it.
    #[tokio::test]
    async fn an_id_that_comes_back_brings_no_word_along() {
        let fixture = shown().await;
        let store = &fixture.store;
        let by = admin(&fixture, &fixture.a).await;
        let [first, second] = beside(&fixture, &by, Beside::Says(SECOND)).await;
        let Ref::Id(second) = second else { panic!() };
        let said = async || {
            let same = store.saml_same_id(&by, second).await.unwrap();
            same.into_iter().map(|(_, said)| said).collect::<Vec<_>>()
        };
        assert_eq!(said().await, [true]);
        for (id, is) in [(OTHER, vec![]), (ID, vec![false])] {
            let changed = store.change_saml_app(&by, &first, None, &with_id(id)).await;
            changed.unwrap();
            assert_eq!(said().await, is, "{id}");
        }
    }

    /// Nobody of a name that was settled is asked about again.
    #[tokio::test]
    async fn an_admin_changes_apps_where_no_name_is_two_peoples() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let first = notes(&fixture).await.app.id;
        let (by, owner) = an_admin_and_an_owner(&fixture).await;
        // As another account, as one that is made again, and at its address: none of these has a name yet.
        let mut second = new("second", connection(ID, SECOND));
        second.another_account = true;
        let second = Ref::Id(add(store, &by, &second).await.unwrap().app.id);
        let there = add(store, &by, &new("there", connection(OTHER, ANSWERS))).await;
        let there = Ref::Id(there.unwrap().app.id);
        remove(store, a, first).await;
        let again = add(store, &by, &new("again", connection(ID, ANSWERS))).await;
        let again = Ref::Id(again.unwrap().app.id);
        // The boss at the second is somebody else than before by an owner's word, so nobody waits.
        let (was, given_up) = ([&a.member], Some(SamlNameThere::GivenUp));
        let boss = is_boss(&fixture, &owner, &second, &a.admin, &was, given_up).await;
        boss.unwrap();
        for (app, change) in [
            (&again, apart()),
            (&again, answers_at("https://notes.example.com/aside")),
            (&again, answers_at(ANSWERS)),
            (&second, answers_at("https://notes.example.com/saml/")),
            (&there, answers_at("https://other.example.com/saml")),
            (&there, answers_at(ANSWERS)),
        ] {
            let changed = store.change_saml_app(&by, app, None, &change).await;
            assert_eq!(changed.map(drop), Ok(()), "{change:?}");
        }

        // One that an owner gave another id knows its people still, and goes back and forth.
        let alone = new(
            "alone",
            connection(
                "https://alone.example.com",
                "https://alone.example.com/saml",
            ),
        );
        let alone = Ref::Id(add(store, &by, &alone).await.unwrap().app.id);
        has_access(&fixture, &alone, &a.member).await;
        assert!(comes_as(&fixture, &alone, &a.member).await.is_some());
        let other = with_id("https://new.example.com");
        store
            .change_saml_app(&owner, &alone, None, &other)
            .await
            .unwrap();
        for to in [
            "https://alone.example.com/aside",
            "https://alone.example.com/saml",
        ] {
            let moved = store
                .change_saml_app(&by, &alone, None, &answers_at(to))
                .await;
            moved.unwrap();
            assert!(comes_as(&fixture, &alone, &a.member).await.is_some());
        }
    }

    /// Refusals R26 and R44. An agent asks for it with the role that it takes, and nobody without that role says yes to
    /// it, also when somebody with a higher one had the name after it was asked.
    #[tokio::test]
    async fn an_agent_asks_an_owner_where_an_owner_shares_a_name() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        is_owner(&fixture, &a.shared).await;
        let by = admin(&fixture, a).await;
        let [_, second] = two_places(&fixture, &by, &a.admin).await;
        let admins = agent(store, a, "caller", [5; 32]).await.0;
        let owners = agent_of_owners(store, a, "runs-it", [6; 32]).await;
        let to = answers_at(ANSWERS);
        let asks = async || {
            let asked = waits(store.change_saml_app(&owners, &second, None, &to).await);
            let asks = store.ask(&owners, &to_ask(asked.clone()), now()).await;
            (asks.unwrap().id, asked)
        };
        let says_yes = async |by: Acting, approval, asked: &Asked| {
            let yes = Yes {
                approval,
                by,
                seen: asked.seen.clone(),
            };
            let store = store.with_yes(yes);
            let done = store.change_saml_app(&owners, &second, None, &to).await;
            done.map(drop)
        };

        let (approval, asked) = asks().await;
        assert_eq!(asked.needs, Role::Admin);
        is_owner(&fixture, &a.member).await;
        let by = admin(&fixture, a).await;
        assert_eq!(says_yes(by, approval, &asked).await, above());

        let alone = store.change_saml_app(&admins, &second, None, &to).await;
        assert_eq!(alone.map(drop), above());
        let (approval, asked) = asks().await;
        assert_eq!(asked.needs, Role::Owner);
        let by = admin(&fixture, a).await;
        assert_eq!(says_yes(by, approval, &asked).await, above());
        let by = inside(store, a, &a.shared).await;
        assert_eq!(says_yes(by, approval, &asked).await, Ok(()));
    }

    /// Refusal R44. Somebody comes to the first under a name in the moment in which the second gets to its place, where
    /// somebody else has it: they are waited for, and counted.
    #[tokio::test]
    async fn whoever_is_on_their_way_in_counts_where_two_apps_meet() {
        for how in ["change", "a plan"] {
            let fixture = shown().await;
            let (store, a) = (&patient(&fixture.store), &fixture.a);
            let (by, _) = an_admin_and_an_owner(&fixture).await;
            let [first, second] = two_places(&fixture, &by, &a.admin).await;
            has_access(&fixture, &first, &a.member).await;
            let none = format!(
                "DELETE FROM saml_names WHERE person_id = '{}'",
                a.member.person.as_uuid()
            );
            fixture.database.run(none).await;
            let Ref::Id(app) = first else { panic!() };
            let mut wanted = None;
            if how == "a plan" {
                wanted = Some(moves_app(store, &by, &second, ANSWERS).await.id);
            }

            let hold = format!(
                "SELECT pg_advisory_lock(hashtextextended(concat_ws(' ', 'saml name', '{}',
                    hallkeep.saml_fold(address::text)), 0)) FROM hallkeep.memberships WHERE id = '{}'",
                a.organization, a.member.membership
            );
            let mut holder = fixture.database.superuser().await;
            holder.execute(AssertSqlSafe(hold)).await.unwrap();
            let one = granted(store, app, &a.member).await;
            let comes = store.open_by_saml(one, BEGUN_HERE, now());
            let changes = async {
                fixture.database.until_waiting(1, || false).await;
                match wanted {
                    Some(plan) => store.apply_plan(&by, plan, now()).await.map(drop),
                    None => {
                        let to = answers_at(ANSWERS);
                        store
                            .change_saml_app(&by, &second, None, &to)
                            .await
                            .map(drop)
                    }
                }
            };
            let lets_go = async {
                fixture.database.until_waiting(2, || false).await;
                holder.close().await.unwrap();
            };
            let (came, changed, ()) = tokio::join!(comes, changes, lets_go);
            assert!(matches!(came, Ok(SamlOpened::Opened(_))), "{how}: {came:?}");
            assert_eq!(changed, above(), "{how}");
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
        assert!(matches!(opens, SamlOpened::Opened(_)));
    }

    /// Two apps are one place, and one of them gets to where somebody else has the name. The one of the name can have
    /// opened the other of the two last.
    #[tokio::test]
    async fn whoever_is_known_at_the_sister_of_an_app_that_moves_waits_too() {
        for known_at_both in [false, true] {
            let fixture = shown().await;
            let (store, a) = (&fixture.store, &fixture.a);
            let (by, owner) = an_admin_and_an_owner(&fixture).await;
            let adds = async |name: &str, id: &str, at: &str| {
                let added = add(store, &by, &new(name, connection(id, at))).await;
                Ref::Id(added.unwrap().app.id)
            };
            let notes = adds("notes-1", ID, ANSWERS).await;
            let sister = adds("notes-2", ID, "https://notes.example.com/other").await;
            let handbook = "https://handbook.example.com";
            let there = adds("handbook", handbook, "https://handbook.example.com/saml").await;
            let known = [(&notes, &a.admin), (&sister, &a.admin), (&there, &a.member)];
            for (app, who) in known {
                if app == &sister && !known_at_both {
                    continue;
                }
                has_access(&fixture, app, who).await;
                let over: &[&Member] = if app == &sister { &[who] } else { &[] };
                is_boss(&fixture, &owner, app, who, over, None)
                    .await
                    .unwrap();
                assert!(comes_as(&fixture, app, who).await.is_some());
            }

            let to = answers_at("https://handbook.example.com/saml/");
            let does = store.saml_would(&by, &notes, &to).await.unwrap().moves;
            assert_eq!(does.people, 2, "known at both: {known_at_both}");
            // One of the two is an owner.
            let by_admin = store.change_saml_app(&by, &notes, None, &to).await;
            assert!(by_admin.is_err(), "known at both: {known_at_both}");
            let by_owner = store.change_saml_app(&owner, &notes, None, &to).await;
            by_owner.unwrap();
            assert!(comes_as(&fixture, &notes, &a.admin).await.is_none());
            assert!(comes_as(&fixture, &there, &a.member).await.is_none());
        }
    }
}
