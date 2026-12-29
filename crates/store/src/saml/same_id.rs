//! Apps with one id. Our rows can be several, and the real app that reads what they are told is one: it knows
//! its own id, the organization's key and the names of people. So whoever sets up another one with an id that was
//! there before says what the first one is told, and an agent waits for a person with that (ticket 32d).

use std::collections::HashSet;

use hallkeep_core::{
    Acting, AppId, MembershipId, NotAllowed, OrganizationId, Role, SamlAccount, SamlApp,
    SamlAppBefore, SamlAppNow, SamlChange, SamlConnection, SamlDoes, SamlFailure, SamlMove,
    SamlNaming, saml_place, saml_server,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::called::name_in;
use crate::error::Result;
use crate::manage::{Judged, each, mention};
use crate::scope::{InOrganization, Tx};

use super::SamlShares;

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
        apart: &[AppId],
    ) -> Result<SamlDoes> {
        let (id, was) = (app.app.id, &app.connection);
        let (becomes, _) = was.changed(change);
        self.may_become(id, was, &becomes).await?;
        let mut does = SamlDoes::default();
        // When it says in the same breath that they are two accounts, that goes on.
        if !change.another_account {
            let addresses = each(&becomes.addresses, |one| one.address.clone());
            does.moves = self.saml_move(id, &addresses, apart).await?;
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

    /// What [`Tx::end_other_accounts`] would do with these addresses, in numbers. A name is kept as a hash that
    /// is another one for each app, so those that two of them can have in common are looked for by what people
    /// are called: by their address, by the id that never changes, and by one that they were given. What people of
    /// other organizations are called stays there, so of them it is only said that they came to two of the apps, or can come to one now.
    /// Whoever belongs here can come through another organization too, under the address that they have there.
    /// That is not looked up: it would tell where else somebody belongs.
    /// Of those in `apart` it is said again at once, so nothing ends.
    pub(super) async fn saml_move(
        &mut self,
        app: AppId,
        addresses: &[String],
        apart: &[AppId],
    ) -> Result<SamlMove> {
        let (apps, people, of_others): (i64, i64, bool) = sqlx::query_as(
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
            ), called AS MATERIALIZED (
                SELECT address_key::text AS name FROM memberships WHERE organization_id = $1
                UNION SELECT subject::text FROM subjects WHERE organization_id = $1
                UNION SELECT saml_fold(called) FROM saml_person_ids
                    WHERE organization_id = $1 AND app_id = ANY (ARRAY(SELECT app_id FROM both_apps))
            ), looked_for AS MATERIALIZED (
                SELECT c.name, b.app_id, saml_name(b.app_id, b.entity_id, c.name) AS hash
                FROM called c CROSS JOIN both_apps b
            ), last AS MATERIALIZED (
                SELECT DISTINCT ON (l.name, n.app_id) l.name, n.app_id, n.turn, n.person_id, n.over_apps,
                    n.over_turns
                FROM looked_for l JOIN saml_names n
                    ON n.organization_id = $1 AND n.app_id = l.app_id AND n.name = l.hash
                ORDER BY l.name, n.app_id, n.turn DESC
            ), meet AS (
                SELECT one.person_id FROM last one JOIN last other
                    ON other.name = one.name AND other.person_id <> one.person_id
                WHERE NOT EXISTS (SELECT FROM unnest(one.over_apps, one.over_turns) AS over (app, turn)
                        WHERE over.app = other.app_id AND over.turn >= other.turn)
                    AND NOT EXISTS (SELECT FROM unnest(other.over_apps, other.over_turns) AS over (app, turn)
                        WHERE over.app = one.app_id AND over.turn >= one.turn)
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
            SELECT (SELECT count(DISTINCT app_id) FROM word), (SELECT count(DISTINCT person_id) FROM meet
                WHERE NOT EXISTS (SELECT FROM memberships m WHERE m.organization_id = $1
                    AND m.person_id = meet.person_id AND m.ended_at IS NOT NULL)),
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
        let number = |count: i64| u32::try_from(count).unwrap_or(u32::MAX);
        Ok(SamlMove {
            apps: number(apps),
            people: number(people),
            of_others,
        })
    }

    /// With an address that the app does not have, nothing holds any more that was said of two accounts. Gives
    /// the other ones of which it was.
    pub(super) async fn end_other_accounts(
        &mut self,
        app: AppId,
        addresses: &[String],
    ) -> Result<Vec<AppId>> {
        let ended: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM saml_other_accounts WHERE organization_id = $1
                AND (app_id = $2 OR other_app_id = $2)
                AND EXISTS (SELECT FROM unnest($3::text[]) AS new WHERE new <> ALL (ARRAY(
                    SELECT address FROM saml_addresses WHERE organization_id = $1 AND app_id = $2)))
            RETURNING CASE WHEN app_id = $2 THEN other_app_id ELSE app_id END",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(addresses)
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
    /// Whoever does it reaches everybody whose names count no more with this.
    pub(crate) async fn tell_shared_ids(
        &mut self,
        by: &Acting,
        own: &Judged,
        mut all: Vec<SamlShares>,
    ) -> Result<()> {
        if all.len() > 1 {
            for one in all.iter_mut().filter(|one| one.another_account) {
                let said = self.say_another_account(one.app.id).await?;
                one.apart.extend(said);
            }
        }
        for one in &all {
            let takes = self.role_to_set_aside(one).await?;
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

    /// The highest role of whoever was known to one of these and is nobody there with this change: another account
    /// under the same id, as that was said just now; the app itself, when it gets another id; and one with another
    /// id, at an address that the app gets, however it is written. An app knows whoever it was told of, under whatever id it had then, as
    /// [`Tx::known_by_name`] has it, and here those who have left are among them. Nobody here reaches somebody who
    /// never belonged here, so for them it is an owner's.
    ///
    /// So it is where two are said to be two accounts and take answers in one place, whether anybody is known there
    /// yet or not.
    async fn role_to_set_aside(&mut self, shares: &SamlShares) -> Result<Role> {
        let is = &shares.is;
        let gets_id = shares.had_id() != Some(&*is.id);
        let had = shares.had.as_ref();
        let places = |of: &SamlConnection| -> HashSet<_> {
            let each = of.addresses.iter();
            each.map(|one| saml_place(&one.address)).collect()
        };
        let all = places(is);
        let mut gets = all.clone();
        if let Some(had) = had.filter(|_| !gets_id) {
            let had = places(had);
            gets.retain(|one| !had.contains(one));
        }
        // Whoever comes to that one later is known there alone, and nobody would be asked about them then.
        let others = self.where_those_are(&shares.apart).await?;
        if others.iter().any(|one| all.contains(&saml_place(one))) {
            return Ok(Role::Owner);
        }
        let mut there = Vec::new();
        if !gets.is_empty() {
            there = self.saml_addresses_ever().await?;
            there.retain(|one| gets.contains(&saml_place(one)));
        }
        let known: Vec<Option<Uuid>> = sqlx::query_scalar(
            "SELECT DISTINCT m.id FROM saml_app_ids k
            JOIN saml_names n ON n.organization_id = $1 AND n.app_id = k.app_id
                AND n.entity_id = k.entity_id
            LEFT JOIN memberships m ON m.organization_id = $1 AND m.person_id = n.person_id
            WHERE k.organization_id = $1 AND (k.app_id = ANY ($4) OR k.entity_id <> $3
                AND ((k.app_id = $2 AND $5) OR k.addresses && $6))",
        )
        .bind(self.organization())
        .bind(shares.app.id.as_uuid())
        .bind(&is.id)
        .bind(each(&shares.apart, |one| one.as_uuid()))
        .bind(gets_id)
        .bind(there)
        .fetch_all(self.connection())
        .await?;
        if known.contains(&None) {
            return Ok(Role::Owner);
        }
        let known: Vec<_> = known.into_iter().flatten().collect();
        self.highest_of(&each(&known, |one| MembershipId::from_uuid(*one)))
            .await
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
        let mut all = self.saml_addresses_ever().await?;
        all.retain(|one| servers.contains(&saml_server(one)));
        Ok(all)
    }

    /// Where these take answers now.
    async fn where_those_are(&mut self, apps: &[AppId]) -> Result<Vec<String>> {
        let all = sqlx::query_scalar(
            "SELECT address FROM saml_addresses WHERE organization_id = $1 AND app_id = ANY ($2)",
        )
        .bind(self.organization())
        .bind(each(apps, |app| app.as_uuid()))
        .fetch_all(self.connection())
        .await?;
        Ok(all)
    }

    /// Where any app of the organization takes or took answers.
    async fn saml_addresses_ever(&mut self) -> Result<Vec<String>> {
        let all = sqlx::query_scalar(
            "SELECT DISTINCT unnest(addresses) FROM saml_app_ids WHERE organization_id = $1",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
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
        SamlAddress, SamlApp, SamlApps, SamlChange, SamlFailure, SamlNameFrom, SamlNamingChange,
        SamlOpened, SamlSource, Thing, Yes, decide_access,
    };
    use sqlx::{AssertSqlSafe, Connection, Executor};
    use std::time::Duration;
    use tokio::sync::Barrier;

    use super::super::in_a_plan::moves;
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
        let set = store.set_saml_person_id(&by, &app, member, Some("boss"), &[]);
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
                        let taken = store.set_saml_person_id(&by, &app, who, None, &[]).await;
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
        boss(&robot, second, me, &[]).await.unwrap();
        // Nor does the first one hear of it: whoever is the boss there still is.
        boss(&robot, first.id, sam, &[]).await.unwrap();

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
        assert!(others.len() == 2 && others.iter().all(|one| one.account == SamlAccount::Another));
        let before = store.saml_app(&by, &app).await.unwrap().version;
        for _ in 0..2 {
            let said = store.change_saml_app(&by, &app, None, &apart).await;
            assert_eq!(said.unwrap().version, before + 1);
        }
        assert_eq!(fixture.database.value(count.to_owned()).await, "3");
        boss(&robot, third, a.shared.membership, &[]).await.unwrap();
    }

    /// The two have a boss each, as two accounts of which a person said so.
    async fn two_accounts(fixture: &Fixture) -> [Ref<AppId>; 2] {
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(fixture, a).await;
        let first = Ref::Id(notes(fixture).await.app.id);
        let mut second = new("second", connection(ID, "https://notes.example.com/second"));
        second.another_account = true;
        let second = Ref::Id(add(store, &by, &second).await.unwrap().app.id);
        let me = a.admin.membership;
        let set = store.set_saml_person_id(&by, &second, me, Some("boss"), &[]);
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
        let set = async |app, who| {
            let set = store.set_saml_person_id(&by, app, who, Some("boss"), &[]);
            set.await
        };
        assert_eq!(whose(set(&second, me).await), [sam]);
        let apart = SamlChange {
            another_account: true,
            ..SamlChange::default()
        };
        let said = store.change_saml_app(&by, &second, None, &apart).await;
        assert_eq!(said.unwrap().connection, was);
        set(&second, me).await.unwrap();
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
                let set = store.set_saml_person_id(&by, app, sam, Some("boss"), was);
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
        let does = async |app: &Ref<AppId>, to: &[&str]| {
            let to = SamlChange {
                addresses: Some(each(to, |one| address(one))),
                ..SamlChange::default()
            };
            let does = store.saml_would(&by, app, &to).await.unwrap();
            assert_eq!((does.renamed, does.same_id), (0, Vec::new()));
            does.moves
        };
        let none = SamlMove::default();
        let word = |people| SamlMove {
            apps: 1,
            people,
            of_others: false,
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
        let set = store.set_saml_person_id(&by, &second, a.member.membership, Some(&sams), &[]);
        set.await.unwrap();
        assert_eq!(does(&first, &[ASIDE]).await, word(2));

        // An agent may ask what it would do, and nothing happens by it.
        let to = answers_at(ASIDE);
        let asked = store.saml_would(&robot, &first, &to).await;
        assert_eq!(asked.unwrap().moves, word(2));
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
        let moved = store.change_saml_app(&by, &first, None, &aside).await;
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
                ..none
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
            // Their address was somebody else's, who came to the second by it.
            let was = format!(
                "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
                VALUES ('{}', '{second}', '{ID}', saml_name('{second}', '{ID}', '{}'), 1, '{}')",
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
            let set = store.set_saml_person_id(&by, app, who, Some(name), was);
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
        // What it is told since does not count there, and nor does the word that was given there count here.
        set(&first, sam, "chief", &[]).await.unwrap();
        set(&second, me, "chief", &[]).await.unwrap();
        assert_eq!(whose(set(&first, sam, "boss", &[]).await), [sam]);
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

    /// Notes, where an owner is the boss, and who else is one: the admin is none.
    async fn notes_of_an_owner(fixture: &Fixture, leaves: bool) -> (Acting, Acting, AppId) {
        let (store, a) = (&fixture.store, &fixture.a);
        let first = notes(fixture).await.app.id;
        for who in [&a.member, &a.shared] {
            is_owner(fixture, who).await;
        }
        if leaves {
            let by = Acting::operator(a.organization);
            let left = end_membership(store, &by, a.member.membership).await;
            left.unwrap();
        }
        let owner = inside(store, a, &a.shared).await;
        (admin(fixture, a).await, owner, first)
    }

    /// Whatever sets the names of before aside, by somebody who does not reach an owner.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Aside {
        MadeAgain,
        Beside,
        SaidLater,
        SaidAsItMoves,
        AnotherId,
        AnotherIdOnceMore,
        BesideOneThatHadAnotherId,
        MadeAgainWithAnotherId,
        MovedThere,
    }

    /// Refusal R44. What an app was told of an owner is set aside only by an owner, whichever way that is.
    #[tokio::test]
    async fn who_was_known_is_set_aside_by_a_role_that_reaches_them() {
        const SECOND: &str = "https://notes.example.com/second";
        const OTHER: &str = "https://other.example.com";
        let above = Error::from(NotAllowed::AboveOwnRole);
        for leaves in [false, true] {
            for how in [
                Aside::MadeAgain,
                Aside::Beside,
                Aside::SaidLater,
                Aside::SaidAsItMoves,
                Aside::AnotherId,
                Aside::AnotherIdOnceMore,
                Aside::BesideOneThatHadAnotherId,
                Aside::MadeAgainWithAnotherId,
                Aside::MovedThere,
            ] {
                let fixture = shown().await;
                let store = &fixture.store;
                let (by, owner, first) = notes_of_an_owner(&fixture, leaves).await;
                let apart = SamlChange {
                    another_account: true,
                    ..SamlChange::default()
                };
                // What anybody may do who manages apps, and then what they may not.
                if matches!(how, Aside::MadeAgain | Aside::MadeAgainWithAnotherId) {
                    remove(store, &fixture.a, first).await;
                }
                let beside = match how {
                    Aside::SaidLater | Aside::SaidAsItMoves => Some(connection(ID, SECOND)),
                    Aside::MovedThere => Some(connection(OTHER, "https://other.example.com/saml")),
                    _ => None,
                };
                let mut second = first;
                if let Some(beside) = beside {
                    let beside = add(store, &by, &new("second", beside)).await;
                    second = beside.unwrap().app.id;
                }
                if matches!(how, Aside::MovedThere) {
                    remove(store, &fixture.a, first).await;
                }
                let is_once_more = matches!(
                    how,
                    Aside::AnotherIdOnceMore | Aside::BesideOneThatHadAnotherId
                );
                if is_once_more || how == Aside::AnotherId {
                    // Nothing is said of anybody by hand, or its id were fixed.
                    let none = "DELETE FROM saml_person_ids";
                    fixture.database.run(none).await;
                }
                if is_once_more {
                    // It knows them still, though nobody came since.
                    let moved = SamlChange {
                        id: Some(OTHER.to_owned()),
                        ..answers_at("https://other.example.com/saml")
                    };
                    let app = Ref::Id(first);
                    let moved = store.change_saml_app(&owner, &app, None, &moved).await;
                    moved.unwrap();
                }
                let sets_aside = async |by: &Acting| {
                    let app = Ref::Id(second);
                    let changes = async |change: SamlChange| {
                        let done = store.change_saml_app(by, &app, None, &change).await;
                        done.map(drop)
                    };
                    let adds = async |is: SamlConnection, another_account| {
                        let mut again = new("again", is);
                        again.another_account = another_account;
                        add(store, by, &again).await.map(drop)
                    };
                    match how {
                        Aside::MadeAgain => adds(connection(ID, ANSWERS), true).await,
                        Aside::Beside => adds(connection(ID, SECOND), true).await,
                        Aside::SaidLater => changes(apart.clone()).await,
                        Aside::SaidAsItMoves => {
                            let moves = answers_at("https://notes.example.com/new");
                            changes(SamlChange {
                                another_account: true,
                                ..moves
                            })
                            .await
                        }
                        Aside::AnotherId => changes(with_id(OTHER)).await,
                        Aside::AnotherIdOnceMore => {
                            changes(with_id("https://third.example.com")).await
                        }
                        Aside::BesideOneThatHadAnotherId => {
                            adds(connection(OTHER, SECOND), true).await
                        }
                        Aside::MadeAgainWithAnotherId => {
                            adds(connection(OTHER, ANSWERS), false).await
                        }
                        Aside::MovedThere => changes(answers_at(ANSWERS)).await,
                    }
                };
                let did = sets_aside(&by).await;
                assert_eq!(did, Err(above.clone()), "{how:?}, left {leaves}");
                let did = sets_aside(&owner).await;
                assert_eq!(did, Ok(()), "{how:?}, left {leaves}");
            }
        }
    }

    /// Refusal R44. An address is the one that it is, however it is written.
    #[tokio::test]
    async fn an_address_that_is_written_otherwise_is_the_same_place() {
        let fixture = shown().await;
        let store = &fixture.store;
        let (by, owner, _) = notes_of_an_owner(&fixture, false).await;
        let other = |to: &str| new("other", connection("https://other.example.com", to));
        for to in [
            "https://notes.example.com/saml/",
            "https://notes.example.com/saml?x=1",
            "https://NOTES.example.com:443/SAML",
            "https://notes.example.com/s%61ml",
        ] {
            let added = add(store, &by, &other(to)).await.map(drop);
            assert_eq!(added, Err(NotAllowed::AboveOwnRole.into()), "{to}");
        }
        // Another place at the same server is another app's, and it goes there from its own.
        let own = other("https://notes.example.com/own");
        let own = add(store, &by, &own).await.unwrap();
        let own = Ref::Id(own.app.id);
        let there = answers_at("https://notes.example.com/saml/");
        let moved = store.change_saml_app(&by, &own, None, &there).await;
        assert_eq!(moved.map(drop), Err(NotAllowed::AboveOwnRole.into()));
        let moved = store.change_saml_app(&owner, &own, None, &there).await;
        moved.unwrap();
        // Once it is there, it is no news how that is written.
        let again = answers_at("https://notes.example.com/saml?x=1");
        let again = store.change_saml_app(&by, &own, None, &again).await;
        again.unwrap();
    }

    /// Refusal R44. Whoever comes later to one of two accounts is known to that one alone. So where both take
    /// answers in one place an owner says that they are two, before anybody is known and whichever says it.
    #[tokio::test]
    async fn two_accounts_in_one_place_are_two_by_an_owners_word() {
        const THERE: &str = "https://notes.example.com/saml?x=1";
        let above = Error::from(NotAllowed::AboveOwnRole);
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        is_owner(&fixture, &a.shared).await;
        let (by, owner) = (admin(&fixture, a).await, inside(store, a, &a.shared).await);
        let first = new("first", connection(ID, ANSWERS));
        let first = Ref::Id(add(store, &by, &first).await.unwrap().app.id);
        let mut second = new("second", connection(ID, THERE));
        second.another_account = true;
        let added = add(store, &by, &second).await.map(drop);
        assert_eq!(added, Err(above.clone()));
        // Elsewhere at the server it is none of the first. Neither gets to the other's place from there.
        second.connection = connection(ID, "https://notes.example.com/elsewhere");
        let second = Ref::Id(add(store, &by, &second).await.unwrap().app.id);
        for (app, to) in [
            (&second, THERE),
            (&first, "https://notes.example.com/elsewhere/"),
        ] {
            let moves = SamlChange {
                another_account: true,
                ..answers_at(to)
            };
            let moved = store.change_saml_app(&by, app, None, &moves).await;
            assert_eq!(moved.map(drop), Err(above.clone()), "{to}");
        }
        // Without that word it goes there, and is the first one as much as that is.
        let there = answers_at(THERE);
        let moved = store.change_saml_app(&by, &second, None, &there).await;
        moved.unwrap();
        let apart = SamlChange {
            another_account: true,
            ..SamlChange::default()
        };
        for app in [&first, &second] {
            let said = store.change_saml_app(&by, app, None, &apart).await;
            assert_eq!(said.map(drop), Err(above.clone()));
        }
        let said = store.change_saml_app(&owner, &second, None, &apart).await;
        said.unwrap();
    }

    /// Refusal R44. Nobody here has a role that reaches somebody who belongs to another organization alone, so an
    /// owner says it.
    #[tokio::test]
    async fn who_was_known_from_elsewhere_is_set_aside_by_an_owner() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let first = notes(&fixture).await.app.id;
        is_owner(&fixture, &a.shared).await;
        let (by, owner) = (admin(&fixture, a).await, inside(store, a, &a.shared).await);
        let known = format!(
            "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
            VALUES ('{0}', '{first}', '{ID}', saml_name('{first}', '{ID}', 'kim'), 1, '{1}')",
            a.organization,
            fixture.b.member.person.as_uuid()
        );
        fixture.database.run(known).await;
        let mut second = new("second", connection(ID, "https://notes.example.com/second"));
        second.another_account = true;
        let above = Err(NotAllowed::AboveOwnRole.into());
        assert_eq!(add(store, &by, &second).await.map(drop), above);
        add(store, &owner, &second).await.unwrap();
    }

    /// Refusals R26 and R44. An agent asks for it with the role that it takes, and nobody without that role says
    /// yes to it, also when somebody with a higher one came to the app after it was asked.
    #[tokio::test]
    async fn an_agent_asks_an_owner_to_set_aside_who_was_known() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        notes(&fixture).await;
        is_owner(&fixture, &a.shared).await;
        let admins = agent(store, a, "caller", [5; 32]).await.0;
        let owners = agent_of_owners(store, a, "runs-it", [6; 32]).await;
        let mut second = new("second", connection(ID, "https://notes.example.com/second"));
        second.another_account = true;
        let asks = async || {
            let asked = waits(add(store, &owners, &second).await);
            let asks = store.ask(&owners, &to_ask(asked.clone()), now()).await;
            (asks.unwrap().id, asked)
        };
        let says_yes = async |by: Acting, approval, asked: &Asked| {
            let yes = Yes {
                approval,
                by,
                seen: asked.seen.clone(),
            };
            add(&store.with_yes(yes), &owners, &second).await.map(drop)
        };
        let above = Err(NotAllowed::AboveOwnRole.into());

        // Nobody above an admin was known when it was asked.
        let (approval, asked) = asks().await;
        assert_eq!(asked.needs, Role::Admin);
        is_owner(&fixture, &a.member).await;
        let by = admin(&fixture, a).await;
        assert_eq!(says_yes(by, approval, &asked).await, above);

        assert_eq!(add(store, &admins, &second).await.map(drop), above);
        let (approval, asked) = asks().await;
        assert_eq!(asked.needs, Role::Owner);
        let by = admin(&fixture, a).await;
        assert_eq!(says_yes(by, approval, &asked).await, above);
        let by = inside(store, a, &a.shared).await;
        assert_eq!(says_yes(by, approval, &asked).await, Ok(()));
    }

    /// Nothing is asked of an admin who sets nobody of before aside.
    #[tokio::test]
    async fn whoever_sets_nobody_aside_needs_no_higher_role() {
        let fixture = shown().await;
        let store = &fixture.store;
        let (by, owner, first) = notes_of_an_owner(&fixture, false).await;
        // It counts with the first, so whoever was known still is.
        let second = new("second", connection(ID, "https://notes.example.com/second"));
        let second = add(store, &by, &second).await.unwrap().app.id;
        let (first, second) = (Ref::Id(first), Ref::Id(second));
        let apart = SamlChange {
            another_account: true,
            ..SamlChange::default()
        };
        // Whoever comes to the first counts there still, and nobody was told to the second.
        let said = store.change_saml_app(&by, &first, None, &apart);
        said.await.unwrap();
        let said = store.change_saml_app(&owner, &second, None, &apart);
        said.await.unwrap();
        // It was said already, and other things change.
        for change in [
            apart,
            SamlChange {
                answers_anyway: Some(true),
                ..SamlChange::default()
            },
        ] {
            let changed = store.change_saml_app(&by, &second, None, &change);
            changed.await.unwrap();
        }
        // An address of its own beside them, with an id of its own.
        let own = connection("https://own.example.com", "https://notes.example.com/own");
        add(store, &by, &new("own", own)).await.unwrap();
        // One that an owner put at the address of the first is changed in all else by whoever manages apps.
        let there = connection("https://there.example.com", ANSWERS);
        let there = add(store, &owner, &new("there", there)).await.unwrap();
        let there = Ref::Id(there.app.id);
        let anyway = SamlChange {
            answers_anyway: Some(true),
            ..answers_at(ANSWERS)
        };
        let changed = store.change_saml_app(&by, &there, None, &anyway);
        changed.await.unwrap();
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
}
