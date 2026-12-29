//! Which rows of ours are one place outside. Two apps are when they have one id, or take answers at one address: the
//! real app that is there knows people by their names, whichever of the two sent them. An app that was removed counts
//! as what it was, since the real one is still there.

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use hallkeep_core::{AppId, MembershipId, Role, SamlConnection, saml_place};
use sqlx::Row;
use uuid::Uuid;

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

/// How two are to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
        if news.is_empty() {
            return Ok(Role::Member);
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
            return Ok(Role::Member);
        }
        if is_unknown {
            return Ok(Role::Owner);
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
        let mut meet = BTreeSet::new();
        for (_, turns) in &names {
            let last = last_of(turns);
            for own in last.iter().filter(|one| one.at.app == app.as_uuid()) {
                let news = last.iter().filter(|one| is_news(&one.at));
                for other in news.filter(|one| one.person != own.person) {
                    meet.extend([own.person, other.person]);
                }
            }
        }
        let meet: Vec<_> = meet.into_iter().collect();
        let members: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM memberships WHERE organization_id = $1 AND person_id = ANY ($2)",
        )
        .bind(self.organization())
        .bind(&meet)
        .fetch_all(self.connection())
        .await?;
        if members.len() < meet.len() {
            return Ok(Role::Owner);
        }
        self.highest_of(&each(&members, |one| MembershipId::from_uuid(*one)))
            .await
    }
}
