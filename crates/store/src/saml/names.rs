//! What each app was told that somebody is called (ticket 32d). It takes whoever is called so for that person
//! ever after, so nobody comes under a name that was somebody else's before a person has said so.

use std::collections::BTreeMap;
use std::sync::Arc;

use hallkeep_core::{
    AppId, MembershipId, Named, SamlFailure, SamlIdHolder, SamlNameHeld, SamlNameThere,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::called::{if_name_in, name_in};
use crate::error::Result;
use crate::manage::{each, mention};
use crate::plans::broken;
use crate::scope::{InOrganization, Tx};

use super::place::Near;

/// Whose a name is at an app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NameOf {
    Theirs,
    Another,
    /// Nobody was called so yet, or only this person at another app of the same place.
    Nobody,
}

/// The rows `n` of whoever has or had the name $4, where `a.at` is the place in the lists $2 and $3 of the app and
/// the id that it was told under.
///
/// The hash is made before the names are looked at, which `OFFSET 0` holds Postgres to. Behind the walls Postgres
/// reads the index only for a comparison that has no function of ours in it.
macro_rules! names_of {
    () => {
        " FROM (SELECT k.at, k.app_id, saml_name(k.app_id, k.entity_id, $4) AS name
                FROM unnest($2::uuid[], $3::text[]) WITH ORDINALITY AS k (app_id, entity_id, at)
                OFFSET 0) AS a
            JOIN saml_names n ON n.organization_id = $1 AND n.app_id = a.app_id AND n.name = a.name "
    };
}

/// By what a turn names the turns of another row: the app where that has the same id, which is what the first
/// version wrote, and otherwise the row's own hash, since one app can have rows under several ids.
macro_rules! key_of_names {
    () => {
        "encode(substring(n.name::bytea FROM 1 FOR 16), 'hex')::uuid"
    };
}
pub(super) use key_of_names;

/// A turn of a name in one place.
pub(super) struct Turn {
    pub at: Arc<Near>,
    key: Uuid,
    turn: i32,
    pub person: Uuid,
    /// The turns of other rows that it was given over, each up to this one. Those that it was given beside, since a
    /// person said that both have the name, are less than nothing.
    over: Vec<(Uuid, i32)>,
}

impl Turn {
    pub fn read(row: &PgRow, near: &[Arc<Near>]) -> Result<Self> {
        let at: i64 = row.try_get("at")?;
        let at = usize::try_from(at - 1).ok().and_then(|at| near.get(at));
        let apps: Vec<Uuid> = row.try_get("over_apps")?;
        let last: Vec<i32> = row.try_get("over_turns")?;
        Ok(Self {
            at: at.cloned().ok_or_else(|| broken("a name at no app"))?,
            key: row.try_get("key")?,
            turn: row.try_get("turn")?,
            person: row.try_get("person_id")?,
            over: apps.into_iter().zip(last).collect(),
        })
    }

    /// What this one says of the other's row.
    fn says_of(&self, other: &Self) -> impl Iterator<Item = i32> {
        let of = other.key_for(&self.at.id);
        let of = self.over.iter().filter(move |(key, _)| *key == of);
        of.map(|(_, turn)| *turn)
    }

    /// By what a row with this id names the one that this turn is at.
    fn key_for(&self, id: &str) -> Uuid {
        if self.at.id == id {
            self.at.app
        } else {
            self.key
        }
    }

    /// Whether the name went on to somebody by this one, who has it since.
    fn is_after(&self, other: &Self) -> bool {
        (self.at == other.at && self.turn > other.turn)
            || self.says_of(other).any(|turn| turn >= other.turn)
    }

    /// Whether a person said of the two that both have the name, each at an account of its own.
    fn is_beside(&self, other: &Self) -> bool {
        let says = |one: &Self, of: &Self| one.says_of(of).any(|turn| -turn >= of.turn);
        says(self, other) || says(other, self)
    }
}

/// Those after which the name went on to nobody. More than one is left when two were not one place until each had
/// somebody of the name, or when both have it.
pub(super) fn last_of(turns: &[Turn]) -> Vec<&Turn> {
    let is_last = |one: &&Turn| !turns.iter().any(|other| other.is_after(one));
    turns.iter().filter(is_last).collect()
}

/// A name in the place of an app.
pub(super) struct NameThere {
    whose: NameOf,
    /// What the app calls itself, by which the others are named.
    own_id: String,
    turns: Vec<Turn>,
}

impl NameThere {
    /// The rows of other accounts where somebody else has it.
    fn held_there(&self, person: Uuid) -> Vec<&Turn> {
        let mut last = last_of(&self.turns);
        last.retain(|one| one.person != person && one.at.is_apart() && one.at.is_there);
        last
    }
}

impl Tx<InOrganization> {
    /// Whose this name is at the app, and all turns that count there.
    pub(super) async fn saml_name_of(
        &mut self,
        app: AppId,
        name: &str,
        person: Uuid,
    ) -> Result<NameThere> {
        let near = self.near(app).await?;
        let rows = sqlx::query(concat!(
            "SELECT a.at, n.turn, n.person_id, n.over_apps, n.over_turns, ",
            key_of_names!(),
            " AS key",
            names_of!()
        ))
        .bind(self.organization())
        .bind(each(&near, |one| one.app))
        .bind(each(&near, |one| one.id.clone()))
        .bind(name)
        .fetch_all(self.connection())
        .await?;
        let turns = rows.iter().map(|row| Turn::read(row, &near));
        let turns = turns.collect::<Result<Vec<_>>>()?;
        let last = last_of(&turns);
        let mine = last
            .iter()
            .find(|one| one.at.is_own && one.person == person);
        let mut others = last.iter().filter(|one| one.person != person);
        let is_anothers = if turns.is_empty() {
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
            // Two people have it only where a person said so of both, and as long as the two are two accounts.
            others.any(|one| !one.at.is_apart() || !mine.is_some_and(|mine| mine.is_beside(one)))
        };
        // What the app called somebody before it came here is theirs for good, whoever was told of since.
        let is_kept: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM app_person_ids WHERE organization_id = $1 AND app_id = $2
                AND person_id <> $3 AND folded = saml_fold($4))",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(person)
        .bind(name)
        .fetch_one(self.connection())
        .await?;
        let whose = if is_anothers || is_kept {
            NameOf::Another
        } else if mine.is_some() {
            NameOf::Theirs
        } else {
            NameOf::Nobody
        };
        let own = near.iter().find(|one| one.is_own);
        Ok(NameThere {
            whose,
            own_id: own.map(|one| one.id.clone()).unwrap_or_default(),
            turns,
        })
    }

    /// Until this transaction ends, nobody else gets this name in the organization, at whichever app. Whoever
    /// comes to an app does not wait for changes of the organization, so those two meet here.
    async fn hold_saml_name(&mut self, name: &str) -> Result<()> {
        sqlx::query(
            "SELECT pg_advisory_xact_lock(hashtextextended(
                concat_ws(' ', 'saml name', $1::uuid::text, saml_fold($2)), 0))",
        )
        .bind(self.organization())
        .bind(name)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The next turn is this person's, over those of all other rows, or beside where others are that keep it.
    /// Whoever calls this holds the name, and has read the turns since.
    async fn add_saml_name(
        &mut self,
        app: AppId,
        name: &str,
        person: Uuid,
        there: &NameThere,
        keep: &[&Turn],
    ) -> Result<()> {
        let mut own = 0;
        let mut lasts: BTreeMap<Uuid, i32> = BTreeMap::new();
        for one in &there.turns {
            if one.at.is_own {
                own = own.max(one.turn);
                continue;
            }
            let last = lasts.entry(one.key_for(&there.own_id)).or_default();
            let turn = one.turn.max(last.abs());
            *last = if keep.iter().any(|kept| kept.at == one.at) {
                -turn
            } else {
                turn
            };
        }
        let (over, turns): (Vec<_>, Vec<_>) = lasts.into_iter().unzip();
        sqlx::query(
            "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id,
                over_apps, over_turns)
            SELECT $1, $2, entity_id, saml_name($2, entity_id, $3), $4, $5, $6, $7
            FROM saml_connections WHERE organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(name)
        .bind(own + 1)
        .bind(person)
        .bind(over)
        .bind(turns)
        .execute(self.connection())
        .await?;
        Ok(())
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
        let near = self.near(app).await?;
        let rows = sqlx::query(concat!(
            "SELECT m.id, m.name::text, m.ended_at, CASE WHEN h.at <> $6 THEN coalesce(
                    (SELECT a.title::text FROM apps a WHERE a.organization_id = $1 AND a.id = h.at),
                    (SELECT max(k.title) FROM saml_app_ids k
                        WHERE k.organization_id = $1 AND k.app_id = h.at), '') END AS at
            FROM (
                SELECT person_id, max(turn) AS turn, max(since) AS since, (array_agg(app_id
                    ORDER BY app_id = $6 DESC, since DESC NULLS LAST, turn DESC))[1] AS at
                FROM (SELECT n.person_id, n.turn, n.since, n.app_id",
            names_of!(),
            "UNION ALL SELECT person_id, 0, NULL, $6 FROM memberships
                    WHERE organization_id = $1 AND person_id <> $5
                        AND address_key = saml_fold($4)
                UNION ALL SELECT person_id, 0, NULL, $6 FROM app_person_ids
                    WHERE organization_id = $1 AND app_id = $6 AND person_id <> $5
                        AND folded = saml_fold($4)
                UNION ALL SELECT s.person_id, 0, NULL, $6 FROM subjects s
                    JOIN memberships b ON b.organization_id = $1 AND b.person_id = s.person_id
                    WHERE s.organization_id = $1 AND s.person_id <> $5
                        AND s.subject::text = saml_fold($4)) AS found
                GROUP BY person_id) AS h
            LEFT JOIN memberships m ON m.organization_id = $1 AND m.person_id = h.person_id
            ORDER BY h.since NULLS FIRST, h.turn, m.id"
        ))
        .bind(self.organization())
        .bind(each(&near, |one| one.app))
        .bind(each(&near, |one| one.id.clone()))
        .bind(name)
        .bind(person)
        .bind(app.as_uuid())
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
                    at: if_name_in(&row, "at")?,
                }),
                None => elsewhere = true,
            }
        }
        Ok((here, elsewhere))
    }

    /// The name is this member's from now on. Gives everybody whose it was, if whoever does this has to know
    /// that. They do not where it is what the member is called anyway, or was until this moment.
    ///
    /// Where somebody else has it at another account of the service, `there` says whether they keep it. Without that
    /// nothing is settled, and whoever does this is told of them.
    pub(super) async fn take_saml_name(
        &mut self,
        app: AppId,
        name: &str,
        member: MembershipId,
        until_now: Option<&str>,
        there: Option<SamlNameThere>,
    ) -> Result<NameGiven> {
        let (person, is_own): (Uuid, bool) = sqlx::query_as(
            "SELECT m.person_id, m.address_key = saml_fold($3)
                OR coalesce(saml_fold($4) = saml_fold($3), false)
                OR EXISTS (SELECT FROM subjects s WHERE s.organization_id = $1
                    AND s.person_id = m.person_id AND s.subject::text = saml_fold($3))
                OR EXISTS (SELECT FROM app_person_ids i WHERE i.organization_id = $1 AND i.app_id = $5
                    AND i.person_id = m.person_id AND i.folded = saml_fold($3))
            FROM memberships m WHERE m.organization_id = $1 AND m.id = $2",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .bind(name)
        .bind(until_now)
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        self.hold_saml_name(name).await?;
        let is = self.saml_name_of(app, name, person).await?;
        if is.whose == NameOf::Theirs && is_own && there.is_none() {
            return Ok(NameGiven::default());
        }
        let (had, elsewhere) = self.who_had_saml_name(app, name, person).await?;
        if elsewhere {
            return Err(SamlFailure::PersonIdElsewhere.into());
        }
        let held = is.held_there(person);
        let taken = NameGiven {
            had,
            there: self.who_holds(&held).await?,
        };
        let keep = match there {
            None if !held.is_empty() => return Ok(taken),
            Some(SamlNameThere::Kept) => held.clone(),
            _ => Vec::new(),
        };
        // Whoever has it already, and nobody loses it.
        if is.whose == NameOf::Theirs && keep.len() == held.len() {
            return Ok(taken);
        }
        self.add_saml_name(app, name, person, &is, &keep).await?;
        Ok(taken)
    }

    /// These people here, each with the app where they have the name.
    async fn who_holds(&mut self, held: &[&Turn]) -> Result<Vec<SamlNameHeld>> {
        if held.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT m.id, m.name::text, a.id AS app_id, a.name::text AS app_name, a.title::text AS app_title
            FROM (SELECT DISTINCT app_id, person_id
                FROM unnest($2::uuid[], $3::uuid[]) AS h (app_id, person_id)) AS h
            JOIN apps a ON a.organization_id = $1 AND a.id = h.app_id
            JOIN memberships m ON m.organization_id = $1 AND m.person_id = h.person_id
            ORDER BY a.id, m.id",
        )
        .bind(self.organization())
        .bind(each(held, |one| one.at.app))
        .bind(each(held, |one| one.person))
        .fetch_all(self.connection())
        .await?;
        let read = |row: &PgRow| {
            Ok(SamlNameHeld {
                app: mention(row, ["app_id", "app_name", "app_title"], AppId::from_uuid)?,
                person: Named {
                    id: MembershipId::from_uuid(row.try_get("id")?),
                    name: name_in(row, "name")?,
                },
            })
        };
        rows.iter().map(read).collect()
    }

    /// Whether the name that nobody had is this person's now. Of two at once, the second waits here, also when
    /// they come to two apps of one place.
    pub(super) async fn begin_saml_name(
        &mut self,
        app: AppId,
        name: &str,
        person: Uuid,
    ) -> Result<bool> {
        self.hold_saml_name(name).await?;
        let is = self.saml_name_of(app, name, person).await?;
        if is.whose == NameOf::Nobody {
            self.add_saml_name(app, name, person, &is, &[]).await?;
        }
        Ok(is.whose != NameOf::Another)
    }

    /// The same, for whoever only asks.
    pub(super) async fn whose_saml_name(
        &mut self,
        app: AppId,
        name: &str,
        person: Uuid,
    ) -> Result<NameOf> {
        Ok(self.saml_name_of(app, name, person).await?.whose)
    }
}

/// What came of giving a name to somebody.
#[derive(Default)]
pub(super) struct NameGiven {
    pub had: Vec<SamlIdHolder>,
    /// Who has it at another account of the service, as it was until now.
    pub there: Vec<SamlNameHeld>,
}

#[cfg(test)]
pub(super) use tests::{remember, told};

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use hallkeep_core::{
        Acting, Failure, NewSamlApp, NotAllowed, Ref, SamlApps, SamlChange, SamlIdWas, SamlOpened,
    };
    use sqlx::AssertSqlSafe;
    use tokio::sync::Barrier;

    use super::super::tests::{
        BEGUN_HERE, PAGE, add, admin, connection, granted, new, now, opened, shown,
    };
    use super::*;
    use crate::error::Error;
    use crate::manage::tests::agent;
    use crate::testing::{Fixture, Member, Side, open};

    /// As if the app had been told that this person is called so, as the `turn`th.
    pub async fn told(fixture: &Fixture, side: &Side, name: &str, turn: i32, who: &Member) {
        remember(fixture, side, side.app, name, turn, who).await;
    }

    /// The same at another app.
    pub async fn remember(
        fixture: &Fixture,
        side: &Side,
        app: AppId,
        name: &str,
        turn: i32,
        who: &Member,
    ) {
        let sql = format!(
            "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
            SELECT organization_id, app_id, entity_id, saml_name(app_id, entity_id, '{name}'), {turn}, '{}'
            FROM saml_app_ids WHERE organization_id = '{}' AND app_id = '{app}'",
            who.person.as_uuid(),
            side.organization
        );
        fixture.database.run(sql).await;
    }

    /// Both have this address and have shown it. Only one can at a time, so this is as if it went from one to
    /// the other while both were on their way in.
    async fn alike(fixture: &Fixture, one: &Member, other: &Member, address: &str) {
        let sql = format!(
            "DROP INDEX IF EXISTS person_emails_verified_key;
            SET session_replication_role = replica;
            UPDATE person_emails SET address = '{address}' WHERE person_id IN ('{0}', '{1}');
            UPDATE memberships SET address = '{address}', address_said = true WHERE person_id IN ('{0}', '{1}')",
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

    /// Refusal R44. The app knew somebody by it before it came here, and nobody was told of there by it since.
    #[tokio::test]
    async fn what_an_app_called_somebody_before_it_came_here_is_nobody_elses() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (me, them) = (&a.member, &a.admin);
        let address = name(opened(store, a.app, me).await);
        fixture.database.run("DELETE FROM saml_names").await;
        let gone = "SET session_replication_role = replica; DELETE FROM app_person_ids";
        fixture.database.run(gone).await;
        let kept = format!(
            "INSERT INTO app_person_ids (organization_id, app_id, person_id, called)
            VALUES ('{}', '{}', '{}', '{}')",
            a.organization,
            a.app,
            them.person.as_uuid(),
            address.to_uppercase()
        );
        fixture.database.run(kept).await;
        assert_eq!(opened(store, a.app, me).await, SamlOpened::AnothersName);
        let refused = last_refused(&fixture).await;
        assert!(
            refused.ends_with(&format!("false {}", them.membership)),
            "{refused}"
        );
        // Also once they are gone.
        let left = format!(
            "SET session_replication_role = replica;
            UPDATE memberships SET ended_at = now() WHERE id = '{}'",
            them.membership
        );
        fixture.database.run(left).await;
        assert_eq!(opened(store, a.app, me).await, SamlOpened::AnothersName);
        // By the same name anybody was told of before.
        told(&fixture, a, &address, 1, me).await;
        assert_eq!(opened(store, a.app, me).await, SamlOpened::AnothersName);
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
            let set = store.set_saml_person_id(by, &app, member, Some(id), was, None);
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
        let set_again = store.set_saml_person_id(&by, &again, member, Some("Robin"), &[], None);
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
            let set = store.set_saml_person_id(&by, &app, new.membership, id, was, None);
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
            let set = store.set_saml_person_id(by, &app, who.membership, id, was, None);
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

        // An owner who has left was one, for whoever would be them at the app.
        set(&runs_it, three, None, &[]).await.unwrap();
        let another = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{}', '{}')",
            a.organization, three.membership, a.roles.owner
        );
        fixture.database.run(another).await;
        crate::testing::end_membership(store, &runs_it, one.membership)
            .await
            .unwrap();
        let none = format!(
            "DELETE FROM membership_roles WHERE role_id = '{}'",
            a.roles.owner
        );
        fixture.database.run(none).await;
        let all = [one.membership, two.membership, three.membership];
        for by in [&by, &robot] {
            assert_eq!(set(by, two, Some("boss"), &all).await, above);
            // What they are called there is not taken from them either.
            assert_eq!(set(by, one, None, &[]).await, above);
        }
        set(&runs_it, two, Some("boss"), &all).await.unwrap();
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

    /// Refusal R44. At two apps with one id, which can be one and the same.
    #[tokio::test]
    async fn of_two_at_once_at_two_apps_with_one_id_one_gets_the_name() {
        let fixture = shown().await;
        let a = &fixture.a;
        let by = admin(&fixture, a).await;
        let first = fixture
            .store
            .saml_app(&by, &Ref::Id(a.app))
            .await
            .unwrap()
            .connection
            .id;
        let beside = new("second", connection(&first, "https://wiki.example.com/too"));
        let second = add(&fixture.store, &by, &beside).await.unwrap().app.id;
        let other = open(&fixture.database.url()).await;
        for pair in 0..30 {
            let name = &format!("pair {pair}");
            let together = Barrier::new(2);
            let begin = async |store: &crate::Store, app, who: &Member| {
                let scope = InOrganization::from(a.organization);
                let mut tx = store.begin(scope).await.unwrap();
                together.wait().await;
                let begun = tx.begin_saml_name(app, name, who.person.as_uuid()).await;
                tx.commit().await.unwrap();
                begun.unwrap()
            };
            let (one, two) = tokio::join!(
                begin(&fixture.store, a.app, &a.member),
                begin(&other, second, &a.admin)
            );
            assert_ne!(one, two, "{pair}");
        }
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
                    .set_saml_person_id(&by, &app, member, Some(&id), &[], None);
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
        let sql = "SELECT (saml_name(gen_random_uuid(), 'one', 'robin')::bytea
            = saml_name(gen_random_uuid(), 'one', 'robin')::bytea)::text";
        assert_eq!(fixture.database.value(sql.to_owned()).await, "false");
    }

    /// An app has as many names as it has people, and they are not read through for each who comes.
    #[tokio::test]
    async fn a_name_is_found_without_reading_the_others() {
        let fixture = Fixture::create().await;
        let a = &fixture.a;
        let fill = format!(
            "INSERT INTO saml_names (organization_id, app_id, entity_id, name, turn, person_id)
            SELECT '{0}', '{1}', k.entity_id, saml_name('{1}', k.entity_id, 'person ' || n), 1, '{2}'
            FROM saml_app_ids k CROSS JOIN generate_series(1, 20000) AS n WHERE k.app_id = '{1}';
            ANALYZE saml_names",
            a.organization,
            a.app,
            a.member.person.as_uuid()
        );
        fixture.database.run(fill).await;
        let scope = InOrganization::from(a.organization);
        let mut tx = fixture.store.begin(scope).await.unwrap();
        let near = tx.near(a.app).await.unwrap();
        let sql = concat!("EXPLAIN (ANALYZE) SELECT n.turn", names_of!());
        let plan = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql));
        let plan = plan
            .bind(tx.organization())
            .bind(each(&near, |one| one.app))
            .bind(each(&near, |one| one.id.clone()))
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
            let set = store.set_saml_person_id(&by, &app, who, Some("boss"), was, None);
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
        fixture.write_who_left().await;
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
        // With another id it is another app, which nobody has told anything, and back with this one it is not.
        let id = |id: &str| SamlChange {
            id: Some(id.to_owned()),
            ..SamlChange::default()
        };
        let again = Ref::Id(again);
        let called = async |id: SamlChange| {
            let moved = store.change_saml_app(&by, &again, None, &id).await;
            moved.unwrap().app.id
        };
        let moved = called(id("https://elsewhere.example.com")).await;
        set(moved, me, &[]).await.unwrap();
        let taken = store
            .set_saml_person_id(&by, &again, me, None, &[], None)
            .await;
        taken.unwrap();
        let back = called(id("https://notes.example.com")).await;
        assert_eq!(whose(set(back, me, &[]).await), [sam, me]);
    }

    /// Refusal R44. What an admin said of the people of one app would come along to another one.
    #[tokio::test]
    async fn an_app_with_ids_given_by_hand_keeps_its_own() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        let other = SamlChange {
            id: Some("https://other.example.com".to_owned()),
            ..SamlChange::default()
        };
        // Whoever only came there before does not count, so a slip in the id can be put right.
        name(opened(store, a.app, &a.member).await);
        let member = a.member.membership;
        let set = async |id| {
            let set = store.set_saml_person_id(&by, &app, member, id, &[], None);
            set.await.unwrap();
        };
        set(Some("boss")).await;
        let fixed = Err(SamlFailure::IdFixed.into());
        assert_eq!(store.change_saml_app(&by, &app, None, &other).await, fixed);
        // The database has the rule too.
        let around = store.in_organization(a.organization, |mut tx| async move {
            let sql = "UPDATE saml_connections SET entity_id = 'other' WHERE app_id = $1";
            let sql = sqlx::query(sql).bind(a.app.as_uuid());
            sql.execute(tx.connection()).await?;
            Ok((tx, ()))
        });
        assert!(matches!(around.await, Err(Error::Invalid { .. })));
        set(None).await;
        let changed = store.change_saml_app(&by, &app, None, &other).await;
        assert_eq!(changed.unwrap().connection.id, "https://other.example.com");
    }

    /// Refusal R44. To the real app the two are one, so nobody comes at the second under what was given to
    /// somebody else at the first, or was somebody else's there while the two were two accounts.
    #[tokio::test]
    async fn whoever_lost_a_name_at_one_app_lost_it_at_all_with_its_id() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let (sam, me) = (a.member.membership, a.admin.membership);
        let app = Ref::Id(a.app);
        let own_id = store.saml_app(&by, &app).await.unwrap().connection.id;
        let at = |address: &str| connection(&own_id, address);
        let mut other = new("second", at("https://wiki.example.com/two"));
        other.another_account = true;
        let second = Ref::Id(add(store, &by, &other).await.unwrap().app.id);
        let set = async |app: &Ref<AppId>, who, was: &[_]| {
            let set = store.set_saml_person_id(&by, app, who, Some("boss"), was, None);
            set.await
        };
        // Each has a boss of its own while they are two accounts.
        set(&app, sam, &[]).await.unwrap();
        let kept = Some(SamlNameThere::Kept);
        let was = [sam];
        let boss = store.set_saml_person_id(&by, &second, me, Some("boss"), &was, kept);
        boss.await.unwrap();
        assert_eq!(name(opened(store, a.app, &a.member).await), "boss");

        // That was said of the address which the second one had.
        let moved = SamlChange {
            addresses: Some(at("https://wiki.example.com/three").addresses),
            ..SamlChange::default()
        };
        let moved = store.change_saml_app(&by, &second, None, &moved).await;
        moved.unwrap();
        let refused = opened(store, a.app, &a.member).await;
        assert_eq!(refused, SamlOpened::AnothersName);
        // A word for the one settles it at both, and the other way round. To say again what is so is one too.
        assert_eq!(whose(set(&app, sam, &[]).await), [sam, me]);
        set(&app, sam, &[sam, me]).await.unwrap();
        assert_eq!(name(opened(store, a.app, &a.member).await), "boss");
        set(&app, sam, &[]).await.unwrap();
        assert_eq!(whose(set(&second, me, &[]).await), [me, sam]);
        set(&second, me, &[sam, me]).await.unwrap();
        let refused = opened(store, a.app, &a.member).await;
        assert_eq!(refused, SamlOpened::AnothersName);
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
            INSERT INTO saml_app_ids (organization_id, entity_id, app_id, addresses, attributes)
            SELECT organization_id, entity_id, '{gone}', '{{}}', '{{}}' FROM saml_connections WHERE app_id = '{}'",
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
}
