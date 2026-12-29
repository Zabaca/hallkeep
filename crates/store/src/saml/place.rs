//! Which rows of ours are one place outside. Two apps are when they have one id, or take answers at one address: the
//! real app that is there knows people by their names, whichever of the two sent them. An app that was removed counts
//! as what it was, since the real one is still there.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use hallkeep_core::{AppId, MembershipId, Role, SamlChange, SamlConnection, SamlMove, saml_place};
use sqlx::Row;
use uuid::Uuid;

use crate::called::name_in;
use crate::error::Result;
use crate::manage::each;
use crate::scope::{InOrganization, Tx};

use super::SamlShares;
use super::names::{Turn, key_of_names, last_of};

/// An app under an id that it has or had, as another one sees it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Near {
    pub app: Uuid,
    pub id: String,
    /// Every place where it ever took answers under this id.
    places: BTreeSet<String>,
    /// It is the app itself, under the id that it has.
    pub is_own: bool,
    /// The app was not removed.
    pub is_there: bool,
    /// A person said that the two are two accounts.
    is_said: bool,
    how: How,
}

/// How two are to each other, the nearest last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum How {
    /// Each is somewhere else.
    Far,
    /// They have one id, and are two accounts at their service.
    Apart,
    One,
}

impl Near {
    /// Whether both can have somebody of one name, once a person said so. Two accounts at one address are told
    /// apart by nobody.
    pub fn is_apart(&self) -> bool {
        self.how == How::Apart
    }

    fn how(&self, app: Uuid, id: &str, places: &BTreeSet<String>, is_said: bool) -> How {
        let is_itself = self.app == app && self.id == id;
        if is_itself || !self.places.is_disjoint(places) {
            How::One
        } else if self.id != id {
            How::Far
        } else if is_said {
            How::Apart
        } else {
            How::One
        }
    }
}

/// How an app would be connected, for whoever only asks.
pub(crate) struct Becomes {
    app: AppId,
    id: String,
    places: BTreeSet<String>,
    /// It says in the same breath that it is another account than those with its id.
    says: bool,
    /// It gets another id, or an address that it does not have, and with that nothing holds that was said before.
    is_elsewhere: bool,
}

impl Becomes {
    pub fn of(app: AppId, was: &SamlConnection, change: &SamlChange) -> Self {
        let (is, _) = was.changed(change);
        let has = |new: &str| was.addresses.iter().any(|one| one.address == new);
        Self {
            app,
            places: places_of(&is),
            says: change.another_account,
            is_elsewhere: is.id != was.id || is.addresses.iter().any(|one| !has(&one.address)),
            id: is.id,
        }
    }
}

/// What else comes with a change in the same plan.
#[derive(Default)]
pub(crate) struct InPlan {
    /// The apps that get another id or address, the changed one can be among them.
    pub become_so: Vec<Becomes>,
    /// Those that only say again that they are other accounts, so that goes on.
    pub say_again: Vec<AppId>,
}

/// Two people of one name, one at an app and one where that gets to.
struct Meet {
    own: Uuid,
    /// The row of the app that knows the one.
    own_at: Arc<Near>,
    other: Uuid,
    other_at: Arc<Near>,
}

/// How many of those who wait are named, where there is no room for all.
const MOST_WHO_WAIT: usize = 3;

fn places_of(is: &SamlConnection) -> BTreeSet<String> {
    let each = is.addresses.iter();
    each.map(|one| saml_place(&one.address)).collect()
}

impl Tx<InOrganization> {
    /// All rows of the organization, the app's own among them.
    async fn all_near(&mut self, app: AppId) -> Result<Vec<Near>> {
        let rows = sqlx::query(
            "SELECT k.app_id, k.entity_id, k.addresses, a.id IS NOT NULL AS is_there,
                coalesce(k.app_id = $2 AND k.entity_id = c.entity_id, false) AS is_own,
                EXISTS (SELECT FROM saml_other_accounts o
                    WHERE o.organization_id = $1 AND o.entity_id = k.entity_id
                        AND ((o.app_id = $2 AND o.other_app_id = k.app_id)
                            OR (o.app_id = k.app_id AND o.other_app_id = $2))) AS is_said
            FROM saml_app_ids k
            LEFT JOIN apps a ON a.organization_id = $1 AND a.id = k.app_id
            LEFT JOIN saml_connections c ON c.organization_id = $1 AND c.app_id = $2
            WHERE k.organization_id = $1",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let mut all = Vec::new();
        for row in rows {
            let addresses: Vec<String> = row.try_get("addresses")?;
            all.push(Near {
                app: row.try_get("app_id")?,
                id: row.try_get("entity_id")?,
                places: addresses.iter().map(|one| saml_place(one)).collect(),
                is_own: row.try_get("is_own")?,
                is_there: row.try_get("is_there")?,
                is_said: row.try_get("is_said")?,
                how: How::Far,
            });
        }
        let own = all.iter().find(|one| one.is_own);
        let own = own.map(|own| (own.id.clone(), own.places.clone()));
        if let Some((id, places)) = own {
            for one in &mut all {
                one.how = one.how(app.as_uuid(), &id, &places, one.is_said);
            }
        }
        Ok(all)
    }

    /// Those that are one place with the app, itself among them.
    pub(super) async fn near(&mut self, app: AppId) -> Result<Vec<Arc<Near>>> {
        let all = self.all_near(app).await?.into_iter();
        Ok(all
            .filter(|one| one.how != How::Far)
            .map(Arc::new)
            .collect())
    }

    /// Waits for whoever is on their way in to an app that is there and is one place with one of these as they
    /// become, as [`Tx::hold_saml_sign_ins`] does: whoever comes later meets the names of both. An app that is not
    /// there yet has no id here.
    pub(crate) async fn hold_places(
        &mut self,
        all: &[(Option<AppId>, &SamlConnection)],
    ) -> Result<()> {
        let rows: Vec<(Uuid, String, Vec<String>)> = sqlx::query_as(
            "SELECT k.app_id, k.entity_id, k.addresses FROM saml_app_ids k
            JOIN apps a ON a.organization_id = $1 AND a.id = k.app_id WHERE k.organization_id = $1",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        let mut hold: BTreeSet<_> = all.iter().filter_map(|(app, _)| *app).collect();
        for (_, is) in all {
            let places = places_of(is);
            let is_near = |id: &str, at: &[String]| {
                id == is.id || at.iter().any(|one| places.contains(&saml_place(one)))
            };
            let near = rows.iter().filter(|(_, id, at)| is_near(id, at));
            hold.extend(near.map(|(app, ..)| AppId::from_uuid(*app)));
        }
        let hold: Vec<_> = hold.into_iter().collect();
        self.hold_saml_sign_ins(&hold).await
    }

    /// What it takes that the app came to be one place with others by this: a role that reaches everybody of a name
    /// that two people have there now. Nobody here reaches somebody who never belonged here, so for them it is an
    /// owner's. Each of the two waits for a word then, so this is for whom it keeps out.
    pub(super) async fn role_to_meet(&mut self, shares: &SamlShares) -> Result<Role> {
        let app = shares.app.id;
        let all = self.all_near(app).await?;
        let was = |one: &Near| {
            let Some(had) = &shares.had else {
                return How::Far;
            };
            let id = AppId::from_uuid(one.app);
            let is_said = shares.over.contains(&id) || one.is_said && !shares.apart.contains(&id);
            let ever = |own: &&Near| own.app == app.as_uuid() && own.id == had.id;
            let ever = all.iter().find(ever);
            let mut places = ever.map(|own| own.places.clone()).unwrap_or_default();
            if had.id == shares.is.id {
                let before = places_of(had);
                let gets = places_of(&shares.is);
                places.retain(|one| before.contains(one) || !gets.contains(one));
            }
            one.how(app.as_uuid(), &had.id, &places, is_said)
        };
        let news: HashSet<_> = all
            .iter()
            .filter(|one| one.how != How::Far && one.how != was(one))
            .map(|one| (one.app, one.id.clone()))
            .collect();
        let Some((is_unknown, meet)) = self.who_meet(app, all, &news).await? else {
            return Ok(Role::Member);
        };
        if is_unknown {
            return Ok(Role::Owner);
        }
        let meet: BTreeSet<_> = meet.iter().flat_map(|one| [one.own, one.other]).collect();
        let members: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM memberships WHERE organization_id = $1 AND person_id = ANY ($2)",
        )
        .bind(self.organization())
        .bind(meet.iter().copied().collect::<Vec<_>>())
        .fetch_all(self.connection())
        .await?;
        if members.len() < meet.len() {
            return Ok(Role::Owner);
        }
        self.highest_of(&each(&members, |one| MembershipId::from_uuid(*one)))
            .await
    }

    /// Who would wait where the app gets to like this, told as [`Tx::role_to_meet`] finds them once it is
    /// done, with what comes beside it. How many words end is not looked at here.
    pub(super) async fn would_meet(&mut self, own: &Becomes, beside: &InPlan) -> Result<SamlMove> {
        let all = &beside.become_so;
        let mut rows = self.all_near(own.app).await?;
        let others = all.iter().filter(|one| one.app != own.app);
        for one in others.chain([own]) {
            let is_its = |row: &&mut Near| row.app == one.app.as_uuid() && row.id == one.id;
            if let Some(row) = rows.iter_mut().find(is_its) {
                row.places.extend(one.places.iter().cloned());
            } else {
                rows.push(Near {
                    app: one.app.as_uuid(),
                    id: one.id.clone(),
                    places: one.places.clone(),
                    is_own: false,
                    is_there: true,
                    is_said: false,
                    how: How::Far,
                });
            }
        }
        let is_its = |row: &&Near| row.app == own.app.as_uuid() && row.id == own.id;
        let places = rows.iter().find(is_its).map(|row| row.places.clone());
        let places = places.unwrap_or_default();
        let mut news = HashSet::new();
        for row in &mut rows {
            let is = all.iter().find(|one| one.app.as_uuid() == row.app);
            let says = own.says
                || is.is_some_and(|one| one.says)
                || beside.say_again.contains(&AppId::from_uuid(row.app));
            let is_over = own.is_elsewhere || is.is_some_and(|one| one.is_elsewhere);
            let is_said = says || row.is_said && !is_over;
            let how = row.how(own.app.as_uuid(), &own.id, &places, is_said);
            // Whoever waits already does so by something else.
            if how > row.how {
                news.insert((row.app, row.id.clone()));
            }
            row.how = how;
        }
        let Some((of_others, meet)) = self.who_meet(own.app, rows, &news).await? else {
            return Ok(SamlMove::default());
        };
        let mut waits = BTreeSet::new();
        for one in &meet {
            waits.insert(one.own);
            // What the app knew under another id is nothing to one that only has the same id now.
            let (id, at) = if one.own_at.app == own.app.as_uuid() {
                (&one.own_at.id, &one.own_at.places)
            } else {
                (&own.id, &places)
            };
            if *id == one.other_at.id || !at.is_disjoint(&one.other_at.places) {
                waits.insert(one.other);
            }
        }
        let rows = sqlx::query(
            "SELECT name::text, count(*) OVER () AS people FROM memberships
            WHERE organization_id = $1 AND person_id = ANY ($2) AND ended_at IS NULL
            ORDER BY name, id LIMIT $3",
        )
        .bind(self.organization())
        .bind(waits.into_iter().collect::<Vec<_>>())
        .bind(i64::try_from(MOST_WHO_WAIT).unwrap_or(i64::MAX))
        .fetch_all(self.connection())
        .await?;
        let people: i64 = rows.first().map_or(Ok(0), |row| row.try_get("people"))?;
        let who = rows.iter().map(|row| name_in(row, "name"));
        let who = who.collect::<Result<_, _>>()?;
        let at: BTreeSet<_> = meet.iter().map(|one| one.other_at.app).collect();
        let rows = sqlx::query(
            "SELECT DISTINCT coalesce(a.title::text, k.title, '') AS title FROM saml_app_ids k
            LEFT JOIN apps a ON a.organization_id = $1 AND a.id = k.app_id
            WHERE k.organization_id = $1 AND k.app_id = ANY ($2) AND k.app_id <> $3 ORDER BY 1",
        )
        .bind(self.organization())
        .bind(at.into_iter().collect::<Vec<_>>())
        .bind(own.app.as_uuid())
        .fetch_all(self.connection())
        .await?;
        let at = rows.iter().map(|row| name_in(row, "title"));
        let at = at.collect::<Result<_, _>>()?;
        Ok(SamlMove {
            apps: 0,
            people: u32::try_from(people).unwrap_or(u32::MAX),
            of_others,
            who,
            at,
            one_address: meet
                .iter()
                .any(|one| !one.other_at.places.is_disjoint(&places)),
        })
    }

    /// The people of one name of whom one is at the app and one at what is news to it, and whether there can be some
    /// of whom that is not known here. Nothing where one of the two knows nobody.
    async fn who_meet(
        &mut self,
        app: AppId,
        all: Vec<Near>,
        news: &HashSet<(Uuid, String)>,
    ) -> Result<Option<(bool, Vec<Meet>)>> {
        if news.is_empty() {
            return Ok(None);
        }
        let near = all.into_iter().filter(|one| one.how != How::Far);
        let near: Vec<_> = near.map(Arc::new).collect();
        let is_news = |one: &Near| news.contains(&(one.app, one.id.clone()));
        let apps = each(&near, |one| one.app);
        let ids = each(&near, |one| one.id.clone());

        // What people of other organizations are called is not known here, so of two of them it cannot be said that
        // they have two names. Each side is told by its first and its last, or all of the one would be held against
        // all of the other.
        let (is_known, is_unknown): (bool, bool) = sqlx::query_as(
            "WITH came AS MATERIALIZED (
                SELECT DISTINCT n.person_id, k.app_id = $4 AS is_own, k.is_news
                FROM unnest($2::uuid[], $3::text[], $5::bool[]) AS k (app_id, entity_id, is_news)
                JOIN saml_names n ON n.organization_id = $1 AND n.app_id = k.app_id
                    AND n.entity_id = k.entity_id
                WHERE k.app_id = $4 OR k.is_news
            ), sides AS MATERIALIZED (
                SELECT is_own, min(person_id::text COLLATE \"C\") AS first,
                    max(person_id::text COLLATE \"C\") AS last
                FROM came GROUP BY is_own
            )
            SELECT EXISTS (SELECT FROM came WHERE is_own) AND EXISTS (SELECT FROM came WHERE is_news),
                EXISTS (SELECT FROM came c JOIN sides s ON s.is_own <> c.is_own
                    WHERE (s.first <> c.person_id::text OR s.last <> c.person_id::text)
                        AND NOT EXISTS (SELECT FROM memberships m
                            WHERE m.organization_id = $1 AND m.person_id = c.person_id))",
        )
        .bind(self.organization())
        .bind(&apps)
        .bind(&ids)
        .bind(app.as_uuid())
        .bind(each(&near, |one| is_news(one)))
        .fetch_one(self.connection())
        .await?;
        // Two people of one name are there only where both sides know somebody.
        if !is_known {
            return Ok(None);
        }

        // A name is kept as a hash that is another one for each row, so they are looked for by what people are called
        // now. One by which nobody can come any more waits for whoever gives it.
        let rows = sqlx::query(concat!(
            "WITH called AS MATERIALIZED (
                SELECT address_key::text AS name FROM memberships WHERE organization_id = $1
                UNION SELECT subject::text FROM subjects WHERE organization_id = $1
                UNION SELECT saml_fold(called) FROM saml_person_ids WHERE organization_id = $1
            ), looked_for AS MATERIALIZED (
                SELECT c.name, k.at, k.app_id, saml_name(k.app_id, k.entity_id, c.name) AS hash
                FROM called c CROSS JOIN unnest($2::uuid[], $3::text[])
                    WITH ORDINALITY AS k (app_id, entity_id, at)
            ), found AS MATERIALIZED (
                SELECT l.name AS called, l.at, n.turn, n.person_id, n.over_apps, n.over_turns, ",
            key_of_names!(),
            " AS key
                FROM looked_for l JOIN saml_names n
                    ON n.organization_id = $1 AND n.app_id = l.app_id AND n.name = l.hash
            )
            SELECT * FROM found WHERE called = ANY (ARRAY(SELECT called FROM found GROUP BY called
                HAVING count(DISTINCT person_id) > 1)) ORDER BY called"
        ))
        .bind(self.organization())
        .bind(apps)
        .bind(ids)
        .fetch_all(self.connection())
        .await?;
        let mut names: Vec<(String, Vec<Turn>)> = Vec::new();
        for row in &rows {
            let (name, turn) = (row.try_get("called")?, Turn::read(row, &near)?);
            match names.last_mut() {
                Some((last, turns)) if *last == name => turns.push(turn),
                _ => names.push((name, vec![turn])),
            }
        }
        let mut meet = Vec::new();
        for (_, turns) in &names {
            let last = last_of(turns);
            // The name can have gone on, from the app's own turn to one of another app that was in its place before.
            let is_at_app = |one: &Turn| one.at.app == app.as_uuid();
            if !turns.iter().any(is_at_app) {
                continue;
            }
            let is_own = |one: &Turn| is_at_app(one) || one.at.how == How::One && !is_news(&one.at);
            for own in last.iter().filter(|one| is_own(one)) {
                let news = last.iter().filter(|one| is_news(&one.at));
                for other in news.filter(|one| one.person != own.person) {
                    meet.push(Meet {
                        own: own.person,
                        own_at: own.at.clone(),
                        other: other.person,
                        other_at: other.at.clone(),
                    });
                }
            }
        }
        Ok(Some((is_unknown, meet)))
    }
}
