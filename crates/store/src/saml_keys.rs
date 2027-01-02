//! What an organization signs its SAML answers with, as rows (ticket 32b).

use std::collections::{BTreeSet, HashMap};

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_core::{
    Acting, AppId, Event, Failure, Mention, NewSamlKey, OrganizationId, Permission, Ref,
    SAML_APPS_NAMED, SamlGiven, SamlKey, SamlKeyFailure, SamlKeyId, SamlKeyState, SamlKeys,
    SamlLogins, SamlSignsFor, SealedSamlKey, shown_fingerprint,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::TakingAway;
use crate::scope::{InOrganization, System, Tx};
use crate::tokens::Ended;

impl From<SamlKeyFailure> for Error {
    fn from(why: SamlKeyFailure) -> Self {
        Failure::SamlKey(why).into()
    }
}

impl SamlLogins for Store {
    async fn saml_keys(&self, by: &Acting) -> Result<Option<SamlKeys>> {
        self.read(by, |mut tx| async move {
            let keys = tx.saml_keys().await?;
            Ok((tx, keys))
        })
        .await
    }

    async fn saml_signing(&self, organization: OrganizationId) -> Result<Option<SamlKeys>> {
        let organization = organization.as_uuid();
        let keys = self.together(|store| &store.pages.saml_keys, organization, Self::keys_of);
        match keys.await? {
            Some(None) => Err(Failure::Fault.into()),
            keys => Ok(keys.flatten()),
        }
    }

    async fn begin_saml(
        &self,
        by: &Acting,
        new: &NewSamlKey,
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let keys = tx.begin_saml(by, new, now).await?;
            Ok((tx, keys))
        })
        .await
    }

    async fn add_next_saml_key(
        &self,
        by: &Acting,
        new: &NewSamlKey,
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let keys = tx.add_next_saml_key(by, new, now).await?;
            Ok((tx, keys))
        })
        .await
    }

    async fn sign_with_saml_key(
        &self,
        by: &Acting,
        key: SamlKeyId,
        signs_for: &SamlSignsFor,
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        // The answer to a key that somebody else has.
        self.take_away(by, Permission::ManageApps, |mut tx, taking| async move {
            let keys = match signs_for {
                SamlSignsFor::Every => tx.sign_with_saml_key(&taking, by, key, false, now).await,
                SamlSignsFor::New => tx.sign_with_saml_key(&taking, by, key, true, now).await,
                SamlSignsFor::App(app) => tx.sign_for_saml_app(&taking, by, key, app, now).await,
            }?;
            Ok((tx, keys, Ended::no_access()))
        })
        .await
    }

    async fn saml_given(
        &self,
        by: &Acting,
        key: SamlKeyId,
        signs_for: &SamlSignsFor,
    ) -> Result<SamlGiven> {
        self.read(by, |mut tx| async move {
            let given = match signs_for {
                SamlSignsFor::Every => tx.saml_given(key, None).await?,
                SamlSignsFor::New => SamlGiven::default(),
                SamlSignsFor::App(app) => {
                    let app = tx.saml_app(app).await?.app.id;
                    tx.saml_given(key, Some(app)).await?
                }
            };
            Ok((tx, given))
        })
        .await
    }

    async fn end_saml_key(&self, by: &Acting, key: SamlKeyId) -> Result<SamlKeys> {
        self.take_away(by, Permission::ManageApps, |mut tx, taking| async move {
            let keys = tx.end_saml_key(&taking, by, key).await?;
            Ok((tx, keys, Ended::no_access()))
        })
        .await
    }
}

/// Each is judged and written down here, so that whoever adds an app in the same transaction does no less.
/// An organization makes one change at a time, so nothing comes between looking and writing.
impl Store {
    /// Those of each organization that has any. Anybody can ask, with ids that they made up: all of them are
    /// looked up in one transaction, and each is read inside its own organization.
    async fn keys_of(self, organizations: Vec<Uuid>) -> Result<HashMap<Uuid, Option<SamlKeys>>> {
        let organizations: BTreeSet<_> = organizations.into_iter().collect();
        let organizations = &organizations.into_iter().collect::<Vec<_>>();
        self.system(System::FindApp, |tx| async move {
            let mut found = HashMap::new();
            let mut tx = tx;
            // One that has ended is as one that never was, and nobody else's sign-in ends with it.
            let ended = tx.ended_among(organizations).await?;
            for organization in organizations.iter().filter(|one| !ended.contains(one)) {
                let mut there = tx
                    .in_organization(OrganizationId::from_uuid(*organization))
                    .await?;
                match there.saml_keys().await {
                    Ok(Some(keys)) => {
                        found.insert(*organization, Some(keys));
                    }
                    Ok(None) => {}
                    // Nobody else's sign-in ends with it.
                    Err(Error::Management(_)) => {
                        found.insert(*organization, None);
                    }
                    Err(error) => return Err(error),
                }
                tx = there.enter(System::FindApp).await?;
            }
            Ok((tx, found))
        })
        .await
    }
}

impl Tx<InOrganization> {
    pub(crate) async fn begin_saml(
        &mut self,
        by: &Acting,
        new: &NewSamlKey,
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        if let Some(keys) = self.saml_keys().await? {
            return Ok(keys);
        }
        self.add_saml_key(by, new, true, now).await
    }

    async fn add_next_saml_key(
        &mut self,
        by: &Acting,
        new: &NewSamlKey,
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        if self.saml_keys_there().await?.beside().is_some() {
            return Err(SamlKeyFailure::AlreadyBeside.into());
        }
        self.add_saml_key(by, new, false, now).await
    }

    async fn sign_with_saml_key(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        key: SamlKeyId,
        apps_stay: bool,
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        let keys = self.saml_keys_there().await?;
        if keys.active().id == key {
            if keys.staying().is_empty() || apps_stay {
                return self.signs_already(keys);
            }
            // It signs for the others already, and now for those that stayed as well.
            self.nobody_stays().await?;
            for app in keys.staying() {
                self.saml_app_signs(by, app, keys.active()).await?;
            }
            return self.saml_keys_there().await;
        }
        let beside = keys.beside().filter(|beside| beside.id == key);
        let beside = beside.ok_or(SamlKeyFailure::NotThere)?;
        if beside.ends_at <= now {
            return Err(SamlKeyFailure::Over.into());
        }
        let given = if apps_stay {
            SamlGiven::default()
        } else {
            self.saml_given(key, None).await?
        };
        if apps_stay {
            // Whichever stays with this one already is no exception any more once it signs.
            sqlx::query(
                "INSERT INTO saml_apps_staying (organization_id, app_id, key_id)
                SELECT organization_id, app_id, $2 FROM saml_connections WHERE organization_id = $1
                ON CONFLICT DO NOTHING",
            )
            .bind(self.organization())
            .bind(keys.active().id.as_uuid())
            .execute(self.connection())
            .await?;
            sqlx::query("DELETE FROM saml_apps_staying WHERE organization_id = $1 AND key_id = $2")
                .bind(self.organization())
                .bind(key.as_uuid())
                .execute(self.connection())
                .await?;
        } else {
            self.nobody_stays().await?;
        }
        // There are these two, and they change places.
        sqlx::query(
            "UPDATE saml_keys SET signs = NOT signs, has_signed = true, since = $2
            WHERE organization_id = $1",
        )
        .bind(self.organization())
        .bind(now)
        .execute(self.connection())
        .await?;
        // Of the key as it was found, so that a yes is for this one and for how it stood there.
        let event = Event::SamlKeyActivated {
            key,
            fingerprint: shown_fingerprint(digest(&SHA256, &beside.certificate).as_ref()),
            expires_at: beside.ends_at,
            back: beside.state == SamlKeyState::Former,
            since: beside.since,
            apps_stay,
            given: Some(given),
        };
        self.record(by.actor(), &event).await?;
        self.saml_keys_there().await
    }

    /// One app goes over to the key that signs, or back to the one before.
    async fn sign_for_saml_app(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        key: SamlKeyId,
        app: &Ref<AppId>,
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        let app = self.saml_app(app).await?.app;
        let keys = self.saml_keys_there().await?;
        let to = if keys.active().id == key {
            keys.active()
        } else {
            let beside = keys.beside().filter(|beside| beside.id == key);
            beside.ok_or(SamlKeyFailure::NotThere)?
        };
        if to.state == SamlKeyState::Next {
            return Err(SamlKeyFailure::NotBegun.into());
        }
        if keys.signs_for(app.id).is_some_and(|one| one.id == key) {
            return self.signs_already(keys);
        }
        if to.ends_at <= now {
            return Err(SamlKeyFailure::Over.into());
        }
        let change = if to.state == SamlKeyState::Active {
            "DELETE FROM saml_apps_staying WHERE organization_id = $1 AND app_id = $2 AND key_id <> $3"
        } else {
            "INSERT INTO saml_apps_staying (organization_id, app_id, key_id) VALUES ($1, $2, $3)"
        };
        sqlx::query(change)
            .bind(self.organization())
            .bind(app.id.as_uuid())
            .bind(key.as_uuid())
            .execute(self.connection())
            .await?;
        self.saml_app_signs(by, &app, to).await?;
        self.saml_keys_there().await
    }

    /// Whoever says yes to it is told so, and not that something else changed.
    fn signs_already(&self, keys: SamlKeys) -> Result<SamlKeys> {
        if self.watched.is_allowed() {
            Err(SamlKeyFailure::Signs.into())
        } else {
            Ok(keys)
        }
    }

    pub(crate) async fn nobody_stays(&mut self) -> Result<()> {
        sqlx::query("DELETE FROM saml_apps_staying WHERE organization_id = $1")
            .bind(self.organization())
            .execute(self.connection())
            .await?;
        Ok(())
    }

    async fn saml_app_signs(
        &mut self,
        by: &Acting,
        app: &Mention<AppId>,
        key: &SamlKey,
    ) -> Result<()> {
        let event = Event::SamlAppKeyChanged {
            app: app.clone(),
            key: key.id,
            fingerprint: shown_fingerprint(digest(&SHA256, &key.certificate).as_ref()),
            expires_at: key.ends_at,
            back: key.state == SamlKeyState::Former,
        };
        self.record(by.actor(), &event).await?;
        Ok(())
    }

    /// The apps that use SAML and that somebody has, or ever had, where they are answered with another key than
    /// this one. With `only`, that one alone. Asked before anything is changed.
    async fn saml_given(&mut self, key: SamlKeyId, only: Option<AppId>) -> Result<SamlGiven> {
        let rows = sqlx::query(
            "SELECT p.id, p.name::text AS name, p.title, count(*) OVER () AS all
            FROM saml_connections c
            JOIN apps p ON p.organization_id = $1 AND p.id = c.app_id
            WHERE c.organization_id = $1 AND (p.given_at IS NOT NULL
                OR EXISTS (SELECT FROM access a WHERE a.organization_id = $1 AND a.app_id = p.id)
                OR EXISTS (SELECT FROM app_organizations o
                    WHERE o.app_id = p.id AND o.served_organization_id <> $1))
                AND ($4::uuid IS NULL OR p.id = $4)
                AND $3 IS DISTINCT FROM COALESCE(
                    (SELECT s.key_id FROM saml_apps_staying s
                        WHERE s.organization_id = $1 AND s.app_id = p.id),
                    (SELECT k.id FROM saml_keys k WHERE k.organization_id = $1 AND k.signs))
            ORDER BY p.title, p.id LIMIT $2",
        )
        .bind(self.organization())
        .bind(i64::try_from(SAML_APPS_NAMED).unwrap_or(i64::MAX))
        .bind(key.as_uuid())
        .bind(only.map(AppId::as_uuid))
        .fetch_all(self.connection())
        .await?;
        let all: i64 = rows.first().map_or(Ok(0), |row| row.try_get("all"))?;
        let mut apps = Vec::new();
        for row in &rows {
            apps.push(Mention {
                id: AppId::from_uuid(row.try_get("id")?),
                name: row.try_get("name")?,
                title: row.try_get("title")?,
            });
        }
        let all = usize::try_from(all).unwrap_or(usize::MAX);
        let more = all.saturating_sub(apps.len());
        Ok(SamlGiven { apps, more })
    }

    async fn end_saml_key(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        key: SamlKeyId,
    ) -> Result<SamlKeys> {
        let keys = self.saml_keys_there().await?;
        if keys.active().id == key {
            return Err(SamlKeyFailure::Signs.into());
        }
        // The rows that say so hold the key as well.
        if keys.beside().is_some_and(|beside| beside.id == key) && !keys.staying().is_empty() {
            let titles = keys.staying().iter().map(|app| app.title.clone());
            return Err(SamlKeyFailure::SignsFor(titles.collect()).into());
        }
        let gone = sqlx::query(
            "DELETE FROM saml_keys WHERE organization_id = $1 AND id = $2 AND NOT signs",
        )
        .bind(self.organization())
        .bind(key.as_uuid())
        .execute(self.connection())
        .await?;
        if gone.rows_affected() == 0 {
            return Err(SamlKeyFailure::NotThere.into());
        }
        self.record(by.actor(), &Event::SamlKeyEnded { key })
            .await?;
        self.saml_keys_there().await
    }

    pub(crate) async fn add_saml_key(
        &mut self,
        by: &Acting,
        new: &NewSamlKey,
        signs: bool,
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        // Sealed for another one, it would never open.
        if new.organization.as_uuid() != self.organization() {
            return Err(Failure::Fault.into());
        }
        sqlx::query(
            "INSERT INTO saml_keys
                (organization_id, id, signs, has_signed, since, certificate, ends_at, private_key)
            VALUES ($1, $2, $3, $3, $4, $5, $6, $7)",
        )
        .bind(self.organization())
        .bind(new.id.as_uuid())
        .bind(signs)
        .bind(now)
        .bind(&new.certificate)
        .bind(new.ends_at)
        .bind(&new.private_key.0)
        .execute(self.connection())
        .await?;
        self.record(by.actor(), &Event::SamlKeyAdded { key: new.id })
            .await?;
        self.saml_keys_there().await
    }

    async fn saml_keys_there(&mut self) -> Result<SamlKeys> {
        let keys = self.saml_keys().await?;
        Ok(keys.ok_or(SamlKeyFailure::NoneYet)?)
    }

    /// All of it in one statement, and so from one moment. The issuer is the one that apps are added to.
    /// With the private halves, since a certificate is worth nothing until it was held against its own.
    pub(crate) async fn saml_keys(&mut self) -> Result<Option<SamlKeys>> {
        let rows = sqlx::query(
            "SELECT id, signs, has_signed, since, certificate, ends_at, private_key,
                (SELECT origin FROM issuers ORDER BY id LIMIT 1) AS origin,
                stay.ids, stay.names, stay.titles
            FROM saml_keys LEFT JOIN LATERAL (
                SELECT array_agg(p.id ORDER BY p.title, p.id) AS ids,
                    array_agg(p.name::text ORDER BY p.title, p.id) AS names,
                    array_agg(p.title::text ORDER BY p.title, p.id) AS titles
                FROM saml_apps_staying s
                JOIN apps p ON p.organization_id = $1 AND p.id = s.app_id
                WHERE s.organization_id = $1 AND s.key_id = saml_keys.id
            ) stay ON true
             WHERE organization_id = $1 ORDER BY signs DESC",
        )
        .bind(self.organization())
        .fetch_all(self.connection())
        .await?;
        let Some(first) = rows.first() else {
            return Ok(None);
        };
        let active = key(first)?;
        if active.state != SamlKeyState::Active {
            return Err(Failure::Fault.into());
        }
        let beside = rows.get(1).map(key).transpose()?;
        let organization = OrganizationId::from_uuid(self.organization());
        let origin = first.try_get("origin")?;
        let staying = rows.get(1).map(staying).transpose()?.unwrap_or_default();
        let keys = SamlKeys::new(origin, organization, active, beside);
        Ok(Some(keys.with_staying(staying)))
    }
}

pub(crate) fn print_of(certificate: &[u8]) -> Vec<u8> {
    digest(&SHA256, certificate).as_ref().to_vec()
}

/// The apps that stay with this key.
fn staying(row: &PgRow) -> Result<Vec<Mention<AppId>>> {
    let ids: Option<Vec<Uuid>> = row.try_get("ids")?;
    let names: Option<Vec<String>> = row.try_get("names")?;
    let titles: Option<Vec<String>> = row.try_get("titles")?;
    let called = names
        .unwrap_or_default()
        .into_iter()
        .zip(titles.unwrap_or_default());
    let apps = ids.unwrap_or_default().into_iter().zip(called);
    let app = |(id, (name, title))| Mention {
        id: AppId::from_uuid(id),
        name,
        title,
    };
    Ok(apps.map(app).collect())
}

fn key(row: &PgRow) -> Result<SamlKey> {
    let state = match (row.try_get("signs")?, row.try_get("has_signed")?) {
        (true, _) => SamlKeyState::Active,
        (false, false) => SamlKeyState::Next,
        (false, true) => SamlKeyState::Former,
    };
    Ok(SamlKey {
        id: SamlKeyId::from_uuid(row.try_get("id")?),
        state,
        since: row.try_get("since")?,
        certificate: row.try_get("certificate")?,
        ends_at: row.try_get("ends_at")?,
        private_key: SealedSamlKey(row.try_get("private_key")?),
    })
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) use tests::every_change;

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};
    use std::sync::Arc;

    use hallkeep_core::{
        ApprovalFailure, Approvals, NotAllowed, Risk, Role, SAML_KEY_TOLD_AHEAD, Yes,
    };
    use time::Duration;
    use tokio::sync::Barrier;
    use tokio::task::JoinSet;

    use super::*;
    use crate::approvals::to_ask;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Side};

    /// As Postgres keeps it.
    fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc().truncate_to_microsecond()
    }

    /// Whether a real one opens, `hallkeep`'s `saml_keys` tries.
    fn new(organization: OrganizationId, what: &str) -> NewSamlKey {
        NewSamlKey {
            organization,
            id: SamlKeyId::new(),
            certificate: what.as_bytes().to_vec(),
            ends_at: now() + Duration::days(1825),
            private_key: SealedSamlKey(format!("sealed {what}").into_bytes()),
        }
    }

    pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
        let (store, by, organization) = (walk.store, walk.by, walk.side.organization);
        let none = "DELETE FROM saml_apps_staying; DELETE FROM saml_keys".to_owned();
        walk.prepare(none).await;
        let done = store.begin_saml(by, &new(organization, "one"), now()).await;
        walk.did("begin_saml", done).await;
        // Where nothing is done, the next ones have what they need all the same.
        walk.prepare(format!(
            "DELETE FROM saml_apps_staying; DELETE FROM saml_keys;
            INSERT INTO saml_keys (organization_id, id, signs, has_signed, since, certificate, ends_at,
                private_key)
            VALUES ('{organization}', gen_random_uuid(), true, true, now(), 'a', now(), 'a')"
        ))
        .await;
        let next = new(organization, "two");
        let done = store.add_next_saml_key(by, &next, now()).await;
        walk.did("add_next_saml_key", done).await;
        walk.prepare(format!(
            "DELETE FROM saml_apps_staying; DELETE FROM saml_keys WHERE NOT signs;
            INSERT INTO saml_keys (organization_id, id, signs, has_signed, since, certificate, ends_at,
                private_key)
            VALUES ('{organization}', '{}', false, false, now(), 'b', now() + interval '1 day', 'b')",
            next.id
        ))
        .await;
        let done = store
            .sign_with_saml_key(by, next.id, &SamlSignsFor::Every, now())
            .await;
        walk.did("sign_with_saml_key", done).await;
        // The same for one app, and for all of them once the key signs.
        let wiki = walk.side.app;
        for signs_for in [SamlSignsFor::App(Ref::Id(wiki)), SamlSignsFor::Every] {
            walk.prepare(format!(
                "DELETE FROM saml_apps_staying;
                INSERT INTO saml_apps_staying (organization_id, app_id, key_id)
                SELECT '{organization}', '{wiki}', id FROM saml_keys WHERE NOT signs
                    AND organization_id = '{organization}'"
            ))
            .await;
            let done = store
                .sign_with_saml_key(by, next.id, &signs_for, now())
                .await;
            walk.did("sign_with_saml_key", done).await;
        }
        walk.prepare(format!(
            "DELETE FROM saml_apps_staying;
            UPDATE saml_keys SET signs = (id <> '{0}'), has_signed = true
            WHERE organization_id = '{organization}'",
            next.id
        ))
        .await;
        let done = store.end_saml_key(by, next.id).await;
        walk.did("end_saml_key", done).await;
    }

    async fn empty() -> Fixture {
        let fixture = Fixture::create().await;
        fixture
            .database
            .run("DELETE FROM saml_apps_staying; DELETE FROM saml_keys")
            .await;
        fixture
    }

    async fn admin(fixture: &Fixture, side: &Side) -> Acting {
        inside(&fixture.store, side, &side.admin).await
    }

    async fn log(fixture: &Fixture) -> String {
        let sql =
            "SELECT coalesce(string_agg(kind || ' ' || (details ->> 'key'), ', ' ORDER BY id), '')
            FROM audit_log WHERE kind LIKE 'saml%'";
        fixture.database.value(sql).await
    }

    fn ids(keys: &SamlKeys) -> (SamlKeyId, Option<(SamlKeyId, SamlKeyState)>) {
        let beside = keys.beside().map(|key| (key.id, key.state));
        assert_eq!(keys.active().state, SamlKeyState::Active);
        (keys.active().id, beside)
    }

    #[tokio::test]
    async fn a_key_is_made_ready_signs_and_goes_and_there_is_a_way_back() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let [one, two, three] = ["one", "two", "three"].map(|what| new(a.organization, what));
        let (one_id, two_id) = (one.id, two.id);
        let at = now();
        let failed = |why: SamlKeyFailure| Err(Error::from(why));

        assert_eq!(store.saml_keys(&by).await, Ok(None));
        assert_eq!(store.saml_signing(a.organization).await, Ok(None));
        let none = failed(SamlKeyFailure::NoneYet);
        assert_eq!(store.add_next_saml_key(&by, &one, at).await, none);
        assert_eq!(
            store
                .sign_with_saml_key(&by, one_id, &SamlSignsFor::Every, at)
                .await,
            none
        );
        assert_eq!(store.end_saml_key(&by, one_id).await, none);
        assert_eq!(log(&fixture).await, "");

        let first = store.begin_saml(&by, &one, at).await.unwrap();
        assert_eq!(ids(&first), (one_id, None));
        let active = first.active();
        assert_eq!(
            (&active.certificate, active.ends_at, active.since),
            (&one.certificate, one.ends_at, at)
        );
        // The second app finds what the first one made.
        assert_eq!(store.begin_saml(&by, &two, at).await, Ok(first.clone()));

        let next = Some((two_id, SamlKeyState::Next));
        let ready = store.add_next_saml_key(&by, &two, at).await.unwrap();
        assert_eq!(ids(&ready), (one_id, next));
        let full = failed(SamlKeyFailure::AlreadyBeside);
        assert_eq!(store.add_next_saml_key(&by, &three, at).await, full);
        let signing = store.saml_signing(a.organization).await.unwrap().unwrap();
        assert_eq!(signing, ready);
        assert_eq!(signing.active().private_key, one.private_key);
        assert_eq!(signing.beside().unwrap().private_key, two.private_key);

        let later = at + Duration::HOUR;
        for _ in 0..2 {
            let over = store
                .sign_with_saml_key(&by, two_id, &SamlSignsFor::Every, later)
                .await
                .unwrap();
            assert_eq!(ids(&over), (two_id, Some((one_id, SamlKeyState::Former))));
            assert_eq!((over.active().since, over.id()), (later, first.id()));
        }
        let signing = store.saml_signing(a.organization).await.unwrap().unwrap();
        assert_eq!(signing.active().private_key, two.private_key);
        // Back, and over again.
        let back = store
            .sign_with_saml_key(&by, one_id, &SamlSignsFor::Every, later)
            .await
            .unwrap();
        assert_eq!(ids(&back), (one_id, Some((two_id, SamlKeyState::Former))));
        store
            .sign_with_saml_key(&by, two_id, &SamlSignsFor::Every, later)
            .await
            .unwrap();

        let signs = failed(SamlKeyFailure::Signs);
        assert_eq!(store.end_saml_key(&by, two_id).await, signs);
        let gone = store.end_saml_key(&by, one_id).await.unwrap();
        assert_eq!(ids(&gone), (two_id, None));
        let not_there = failed(SamlKeyFailure::NotThere);
        assert_eq!(store.end_saml_key(&by, one_id).await, not_there);
        assert_eq!(
            store
                .sign_with_saml_key(&by, one_id, &SamlSignsFor::Every, later)
                .await,
            not_there
        );
        assert_eq!(
            log(&fixture).await,
            format!(
                "saml_key_added {one_id}, saml_key_added {two_id}, saml_key_activated {two_id}, \
                saml_key_activated {one_id}, saml_key_activated {two_id}, saml_key_ended {one_id}"
            )
        );
        // Nothing is left of it that could sign.
        let left = "SELECT count(*) FROM saml_keys";
        assert_eq!(fixture.database.value(left).await, "1");
    }

    /// Refusals R17 and R37.
    #[tokio::test]
    async fn two_organizations_have_an_id_a_key_and_a_certificate_of_their_own() {
        let fixture = empty().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (in_a, in_b) = (admin(&fixture, a).await, admin(&fixture, b).await);
        let (of_a, of_b) = (new(a.organization, "A"), new(b.organization, "B"));
        store.begin_saml(&in_a, &of_a, now()).await.unwrap();
        assert_eq!(store.saml_keys(&in_b).await, Ok(None));
        assert_eq!(store.saml_signing(b.organization).await, Ok(None));
        // Sealed for A, it would never open there.
        let fault = Err(Failure::Fault.into());
        assert_eq!(store.begin_saml(&in_b, &of_a, now()).await, fault);
        store.begin_saml(&in_b, &of_b, now()).await.unwrap();

        for (by, side, new) in [(&in_a, a, &of_a), (&in_b, b, &of_b)] {
            let signing = store.saml_signing(side.organization).await;
            let signing = signing.unwrap().unwrap();
            let keys = store.saml_keys(by).await.unwrap().unwrap();
            assert_eq!(signing, keys);
            assert_eq!(keys.active().private_key, new.private_key);
            assert_eq!(keys.organization(), side.organization);
            assert!(keys.id().ends_with(&format!("/saml/{}", side.organization)));
            assert_eq!(
                (keys.active().id, &keys.active().certificate),
                (new.id, &new.certificate)
            );
            assert_eq!(keys.beside(), None);
        }

        // B changes nothing of A's, by its id either.
        let next = new(a.organization, "A's next");
        store.add_next_saml_key(&in_a, &next, now()).await.unwrap();
        let before = store.saml_signing(a.organization).await;
        for key in [of_a.id, next.id] {
            let none = Err(SamlKeyFailure::NotThere.into());
            assert_eq!(
                store
                    .sign_with_saml_key(&in_b, key, &SamlSignsFor::Every, now())
                    .await,
                none
            );
            assert_eq!(store.end_saml_key(&in_b, key).await, none);
        }
        assert_eq!(store.saml_signing(a.organization).await, before);
    }

    #[tokio::test]
    async fn of_20_at_once_one_makes_the_first_key_and_one_the_next() {
        let fixture = empty().await;
        let organization = fixture.a.organization;
        let by = admin(&fixture, &fixture.a).await;
        for first in [true, false] {
            let together = Arc::new(Barrier::new(20));
            let mut tries = JoinSet::new();
            for at in 0..20 {
                let (store, by) = (fixture.store.clone(), by.clone());
                let together = together.clone();
                tries.spawn(async move {
                    let new = new(organization, &format!("{at}"));
                    together.wait().await;
                    if first {
                        store.begin_saml(&by, &new, now()).await
                    } else {
                        store.add_next_saml_key(&by, &new, now()).await
                    }
                });
            }
            let done = tries.join_all().await;
            let keys = fixture.store.saml_keys(&by).await.unwrap().unwrap();
            let good = done.iter().filter(|one| **one == Ok(keys.clone())).count();
            let full = Err(SamlKeyFailure::AlreadyBeside.into());
            let refused = done.iter().filter(|one| **one == full).count();
            assert_eq!((good, refused), if first { (20, 0) } else { (1, 19) });
            assert_eq!(keys.beside().is_some(), !first);
        }
        assert_eq!(log(&fixture).await.matches("added").count(), 2);
    }

    /// Refusal R26.
    #[tokio::test]
    async fn an_agent_makes_a_key_ready_and_a_person_lets_it_sign() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = agent(store, a, "rotator", [5; 32]).await.0;
        let [one, two] = ["one", "two"].map(|what| new(a.organization, what));
        let at = now();
        store.begin_saml(&by, &one, at).await.unwrap();
        let ready = store.add_next_saml_key(&by, &two, at).await.unwrap();
        let asked = match store
            .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, at)
            .await
        {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
            other => panic!("{other:?}"),
        };
        assert_eq!(asked.risks, BTreeSet::from([Risk::StopsSignIn]));
        assert_eq!(asked.needs, Role::Admin);
        // Whoever says yes reads which apps have to have the certificate by then.
        let every = SamlSignsFor::Every;
        let given = store.saml_given(&by, two.id, &every).await.unwrap();
        assert!(!given.apps.is_empty() && given.more == 0, "{given:?}");
        let told = |new: &NewSamlKey, back, since| Event::SamlKeyActivated {
            key: new.id,
            fingerprint: shown_fingerprint(digest(&SHA256, &new.certificate).as_ref()),
            expires_at: new.ends_at,
            back,
            since,
            apps_stay: false,
            given: Some(given.clone()),
        };
        assert_eq!(asked.events, [told(&two, false, at)]);
        // The log has no app to name here.
        assert_eq!(asked.asked_for().saml_key, Some(two.id));
        assert_eq!(store.saml_keys(&by).await, Ok(Some(ready)));
        // What it signs with already needs nobody's word.
        store
            .sign_with_saml_key(&by, one.id, &SamlSignsFor::Every, at)
            .await
            .unwrap();

        let approval = store.ask(&by, &to_ask(asked.clone()), at).await.unwrap();
        let yes = Yes {
            approval: approval.id,
            by: admin(&fixture, a).await,
            seen: asked.seen,
        };
        let allowed = store.with_yes(yes);
        let over = allowed
            .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, at)
            .await
            .unwrap();
        assert_eq!(over.active().id, two.id);
        // The way back stops as many, and to end what does not sign stops nobody.
        let back = match store
            .sign_with_saml_key(&by, one.id, &SamlSignsFor::Every, at)
            .await
        {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
            other => panic!("{other:?}"),
        };
        assert_eq!(back.events, [told(&one, true, at)]);
        store.end_saml_key(&by, one.id).await.unwrap();
    }

    /// Apps that nobody was ever given let nobody in as it is, and of many the first ten have their names.
    #[tokio::test]
    async fn of_the_apps_that_need_the_certificate_ten_are_named() {
        let fixture = empty().await;
        let (store, database, a) = (&fixture.store, &fixture.database, &fixture.a);
        let by = admin(&fixture, a).await;
        let (key, every) = (SamlKeyId::new(), SamlSignsFor::Every);
        let was = store.saml_given(&by, key, &every).await.unwrap();
        let more = format!(
            "SET session_replication_role = replica;
            WITH made AS (INSERT INTO apps (id, issuer_id, organization_id, name, title, given_at)
                SELECT gen_random_uuid(), gen_random_uuid(), '{0}', 'z' || n, 'Z' || lpad(n::text, 2, '0'),
                    CASE WHEN n < 13 THEN now() END
                FROM generate_series(1, 14) n RETURNING id)
            INSERT INTO saml_connections (organization_id, app_id, entity_id, checks_requests,
                name_format, name_from, signed)
            SELECT '{0}', id, 'https://z.example.com/' || id, false, 'email', 'address', 'both' FROM made",
            a.organization
        );
        database.run(more).await;
        let given = store.saml_given(&by, key, &every).await.unwrap();
        assert_eq!(given.apps.len(), 10);
        assert_eq!(given.more, was.apps.len() + 2);
        let titles: Vec<_> = given.apps.iter().map(|app| app.title.as_str()).collect();
        assert!(titles.is_sorted(), "{titles:?}");
        assert!(!titles.contains(&"Z13"), "{titles:?}");
        // Those of another organization are nobody's business here.
        let theirs = admin(&fixture, &fixture.b).await;
        let theirs = store.saml_given(&theirs, key, &every).await.unwrap();
        assert!(!theirs.apps.is_empty());
        assert!(theirs.apps.iter().all(|app| !given.apps.contains(app)));
    }

    /// What a person said yes to was done meanwhile, or cannot be done any more. They are told which, and
    /// nothing changes. The words are in `api` `approvals`.
    #[tokio::test]
    async fn a_yes_for_a_key_that_signs_already_or_is_gone_says_so() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = agent(store, a, "rotator", [5; 32]).await.0;
        let person = admin(&fixture, a).await;
        let [one, two] = ["one", "two"].map(|what| new(a.organization, what));
        let at = now();
        store.begin_saml(&by, &one, at).await.unwrap();
        store.add_next_saml_key(&by, &two, at).await.unwrap();
        let asked = match store
            .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, at)
            .await
        {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
            other => panic!("{other:?}"),
        };
        let approval = store.ask(&by, &to_ask(asked.clone()), at).await.unwrap();
        let allowed = store.with_yes(Yes {
            approval: approval.id,
            by: person.clone(),
            seen: asked.seen,
        });

        // Somebody went over by hand.
        let over = store
            .sign_with_saml_key(&person, two.id, &SamlSignsFor::Every, at)
            .await
            .unwrap();
        let signs = Err(SamlKeyFailure::Signs.into());
        assert_eq!(
            allowed
                .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, at)
                .await,
            signs
        );
        assert_eq!(store.saml_keys(&by).await, Ok(Some(over)));
        // They went back, and ended it.
        store
            .sign_with_saml_key(&person, one.id, &SamlSignsFor::Every, at)
            .await
            .unwrap();
        let left = store.end_saml_key(&person, two.id).await.unwrap();
        let gone = Err(SamlKeyFailure::NotThere.into());
        assert_eq!(
            allowed
                .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, at)
                .await,
            gone
        );
        assert_eq!(store.saml_keys(&by).await, Ok(Some(left)));
    }

    /// The apps were told of one certificate, and by the time somebody answers there is another next key, or
    /// the one that was next signed already and is the one before. Refusal R26.
    #[tokio::test]
    async fn a_yes_is_for_one_certificate_and_for_how_its_key_stood_there() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = agent(store, a, "rotator", [5; 32]).await.0;
        let person = admin(&fixture, a).await;
        let [one, two, three] = ["one", "two", "three"].map(|what| new(a.organization, what));
        let at = now();
        let waits = async |key| match store
            .sign_with_saml_key(&by, key, &SamlSignsFor::Every, at)
            .await
        {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
            other => panic!("{other:?}"),
        };
        store.begin_saml(&by, &one, at).await.unwrap();
        store.add_next_saml_key(&by, &two, at).await.unwrap();
        let for_two = waits(two.id).await;
        let approval = store.ask(&by, &to_ask(for_two.clone()), at).await.unwrap();
        let allowed = store.with_yes(Yes {
            approval: approval.id,
            by: person.clone(),
            seen: for_two.seen.clone(),
        });

        // The agent exchanges the next key, which nobody has to allow. It is asked for as another.
        store.end_saml_key(&by, two.id).await.unwrap();
        store.add_next_saml_key(&by, &three, at).await.unwrap();
        let for_three = waits(three.id).await;
        assert_ne!(for_three.events, for_two.events);
        assert_ne!(for_three.seen, for_two.seen);
        let before = store.saml_keys(&by).await;
        let changed = |done| match done {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Changed(asked)))) => *asked,
            other => panic!("{other:?}"),
        };
        let other = allowed
            .sign_with_saml_key(&by, three.id, &SamlSignsFor::Every, at)
            .await;
        assert_eq!(changed(other).events, for_three.events);
        assert_eq!(store.saml_keys(&by).await, before);

        // The same key, which signed meanwhile and stands beside the third one.
        store.end_saml_key(&person, three.id).await.unwrap();
        store.add_next_saml_key(&person, &two, at).await.unwrap();
        assert_eq!(waits(two.id).await.seen, for_two.seen);
        let later = at + Duration::HOUR;
        let go = async |key| {
            let gone = store
                .sign_with_saml_key(&person, key, &SamlSignsFor::Every, later)
                .await;
            gone.unwrap();
        };
        go(two.id).await;
        store.end_saml_key(&person, one.id).await.unwrap();
        store.add_next_saml_key(&person, &three, at).await.unwrap();
        go(three.id).await;
        let before = store.saml_keys(&by).await;
        let back = changed(
            allowed
                .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, at)
                .await,
        );
        assert!(matches!(
            back.events.as_slice(),
            [Event::SamlKeyActivated { key, back: true, since, .. }]
                if *key == two.id && *since == later
        ));
        assert_eq!(store.saml_keys(&by).await, before);
    }

    /// Two people who do not know of each other. Whoever comes second is refused, and somebody signs in at
    /// every moment of it.
    #[tokio::test]
    async fn while_one_goes_over_and_another_ends_the_key_there_is_always_one_that_signs() {
        let fixture = empty().await;
        let organization = fixture.a.organization;
        let by = admin(&fixture, &fixture.a).await;
        let store = &fixture.store;
        let first = new(organization, "one");
        store.begin_saml(&by, &first, now()).await.unwrap();
        let mut sealed = HashMap::from([(first.id, first.private_key)]);
        // One is a little ahead, or the other, or neither: left alone, the same one is always first.
        let wait = std::time::Duration::from_millis;
        for round in 0..9 {
            let next = new(organization, &format!("next {round}"));
            sealed.insert(next.id, next.private_key.clone());
            let ready = store.add_next_saml_key(&by, &next, now()).await.unwrap();
            let before = ready.active().id;
            let together = Barrier::new(3);
            let go = async {
                together.wait().await;
                tokio::time::sleep(wait(round % 3)).await;
                store
                    .sign_with_saml_key(&by, next.id, &SamlSignsFor::Every, now())
                    .await
            };
            let end = async {
                together.wait().await;
                tokio::time::sleep(wait(round / 3)).await;
                store.end_saml_key(&by, next.id).await
            };
            let sign_in = async {
                together.wait().await;
                for _ in 0..10 {
                    let signing = store.saml_signing(organization).await.unwrap().unwrap();
                    let active = signing.active();
                    assert!([before, next.id].contains(&active.id));
                    assert_eq!(active.private_key, sealed[&active.id]);
                }
            };
            let (gone_over, ended, ()) = tokio::join!(go, end, sign_in);
            let keys = store.saml_keys(&by).await.unwrap().unwrap();
            match (gone_over, ended) {
                (Ok(over), Err(why)) => {
                    assert_eq!(why, SamlKeyFailure::Signs.into());
                    assert_eq!(ids(&over), (next.id, Some((before, SamlKeyState::Former))));
                    assert_eq!(keys, over);
                    // So that there is room for the next one.
                    store.end_saml_key(&by, before).await.unwrap();
                }
                (Err(why), Ok(left)) => {
                    assert_eq!(why, SamlKeyFailure::NotThere.into());
                    assert_eq!(ids(&left), (before, None));
                    assert_eq!(keys, left);
                }
                both => panic!("{both:?}"),
            }
        }
    }

    /// Two apps of `a`, beside the fixture's own in `b`: the wiki, and notes.
    async fn two_apps(fixture: &Fixture) -> ([Ref<AppId>; 2], AppId) {
        let (a, notes) = (&fixture.a, AppId::new());
        let organization = a.organization;
        fixture
            .database
            .run(format!(
                "INSERT INTO apps (id, organization_id, issuer_id, name, title)
                SELECT '{notes}', '{organization}', issuer_id, 'notes', 'Notes' FROM apps
                WHERE id = '{}';
                INSERT INTO saml_connections (organization_id, app_id, entity_id, checks_requests,
                    name_format, name_from, signed) VALUES
                    ('{organization}', '{notes}', 'https://notes.example.com', false, 'email', 'address', 'both')",
                a.app
            ))
            .await;
        ([Ref::Id(a.app), Ref::Name("notes".to_owned())], notes)
    }

    /// Which key each of the two is answered with, and whether an app is told of it that was added later.
    fn signing(keys: &SamlKeys, fixture: &Fixture, notes: AppId) -> [SamlKeyId; 3] {
        [fixture.a.app, notes, AppId::new()].map(|app| keys.signs_for(app).unwrap().id)
    }

    /// Whoever goes over is told of the apps that change by it, and of no other.
    #[tokio::test]
    async fn only_the_apps_that_change_need_the_certificate() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let ([wiki, notes], notes_id) = two_apps(&fixture).await;
        let [one, two] = ["one", "two"].map(|what| new(a.organization, what));
        let at = now();
        store.begin_saml(&by, &one, at).await.unwrap();
        store.add_next_saml_key(&by, &two, at).await.unwrap();
        let app = |one: &Ref<AppId>| SamlSignsFor::App(one.clone());
        let need = async |key: SamlKeyId, signs_for: &SamlSignsFor| {
            let given = store.saml_given(&by, key, signs_for).await.unwrap();
            assert_eq!(given.more, 0);
            given.apps.into_iter().map(|app| app.id).collect::<Vec<_>>()
        };
        let (every, stay) = (SamlSignsFor::Every, SamlSignsFor::New);
        let (wiki_id, none) = (a.app, Vec::<AppId>::new());
        // Nobody was ever given notes.
        assert_eq!(need(two.id, &every).await, [wiki_id]);
        assert_eq!(need(two.id, &app(&notes)).await, none);
        let given = format!("UPDATE apps SET given_at = now() WHERE id = '{notes_id}'");
        fixture.database.run(given).await;
        assert_eq!(need(two.id, &every).await, [notes_id, wiki_id]);
        assert_eq!(need(one.id, &every).await, none);
        assert_eq!(need(two.id, &stay).await, none);

        let sign = async |key: SamlKeyId, signs_for: &SamlSignsFor| {
            let signs = store.sign_with_saml_key(&by, key, signs_for, at).await;
            signs.unwrap();
        };
        sign(two.id, &stay).await;
        assert_eq!(need(two.id, &every).await, [notes_id, wiki_id]);
        assert_eq!(need(two.id, &app(&wiki)).await, [wiki_id]);
        sign(two.id, &app(&wiki)).await;
        assert_eq!(need(two.id, &app(&wiki)).await, none);
        assert_eq!(need(two.id, &every).await, [notes_id]);
        // Back at once is a change for the one that went over, and that is what a yes is for.
        assert_eq!(need(one.id, &every).await, [wiki_id]);
        let agent = agent(store, a, "rotator", [5; 32]).await.0;
        let back = store.sign_with_saml_key(&agent, one.id, &every, at).await;
        let Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) = back else {
            panic!("{back:?}")
        };
        let [Event::SamlKeyActivated { given, .. }] = asked.events.as_slice() else {
            panic!("{:?}", asked.events)
        };
        let named = &given.as_ref().unwrap().apps;
        assert_eq!(
            named.iter().map(|app| app.id).collect::<Vec<_>>(),
            [wiki_id]
        );
    }

    /// Refusal R61. Each app is answered with the key that it was told of, and that key does not end before.
    #[tokio::test]
    async fn each_app_goes_over_by_itself_and_back() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let ([wiki, notes], notes_id) = two_apps(&fixture).await;
        let [one, two, three] = ["one", "two", "three"].map(|what| new(a.organization, what));
        let at = now();
        let sign = async |key: SamlKeyId, signs_for: &SamlSignsFor| {
            store.sign_with_saml_key(&by, key, signs_for, at).await
        };
        let who = async || {
            // What signs in is read elsewhere than what an admin sees, and is the same.
            let keys = store.saml_signing(a.organization).await.unwrap().unwrap();
            assert_eq!(store.saml_keys(&by).await, Ok(Some(keys.clone())));
            signing(&keys, &fixture, notes_id)
        };
        let failed = |why: SamlKeyFailure| Err(Error::from(why));
        let app = |one: &Ref<AppId>| SamlSignsFor::App(one.clone());
        store.begin_saml(&by, &one, at).await.unwrap();
        store.add_next_saml_key(&by, &two, at).await.unwrap();
        // No app was told of a key that has signed nothing.
        assert_eq!(
            sign(two.id, &app(&wiki)).await,
            failed(SamlKeyFailure::NotBegun)
        );
        assert_eq!(who().await, [one.id; 3]);

        sign(two.id, &SamlSignsFor::New).await.unwrap();
        assert_eq!(who().await, [one.id, one.id, two.id]);
        // Said twice it is so already.
        sign(two.id, &SamlSignsFor::New).await.unwrap();
        assert_eq!(who().await, [one.id, one.id, two.id]);
        let titles = |all: &[&str]| all.iter().map(|&one| one.to_owned()).collect();
        assert_eq!(
            store.end_saml_key(&by, one.id).await,
            failed(SamlKeyFailure::SignsFor(titles(&["Notes", "Wiki"])))
        );

        sign(two.id, &app(&notes)).await.unwrap();
        sign(two.id, &app(&notes)).await.unwrap();
        assert_eq!(who().await, [one.id, two.id, two.id]);
        assert_eq!(
            store.end_saml_key(&by, one.id).await,
            failed(SamlKeyFailure::SignsFor(titles(&["Wiki"])))
        );
        // The way back, for that one alone.
        sign(one.id, &app(&notes)).await.unwrap();
        assert_eq!(who().await, [one.id, one.id, two.id]);
        sign(two.id, &app(&notes)).await.unwrap();

        // The way back for new ones: whoever went over stays with the new key, and the other is no exception.
        sign(one.id, &SamlSignsFor::New).await.unwrap();
        assert_eq!(who().await, [one.id, two.id, one.id]);
        assert_eq!(
            store.end_saml_key(&by, two.id).await,
            failed(SamlKeyFailure::SignsFor(titles(&["Notes"])))
        );
        sign(two.id, &SamlSignsFor::New).await.unwrap();
        assert_eq!(who().await, [one.id, two.id, two.id]);

        // All that are left, at once.
        sign(two.id, &SamlSignsFor::Every).await.unwrap();
        assert_eq!(who().await, [two.id; 3]);
        store.end_saml_key(&by, one.id).await.unwrap();
        assert_eq!(
            sign(one.id, &app(&wiki)).await,
            failed(SamlKeyFailure::NotThere)
        );

        // In one step, as after a theft, also from the middle of it.
        store.add_next_saml_key(&by, &three, at).await.unwrap();
        sign(three.id, &SamlSignsFor::New).await.unwrap();
        sign(two.id, &SamlSignsFor::Every).await.unwrap();
        assert_eq!(who().await, [two.id; 3]);

        let log = "SELECT string_agg(coalesce(details -> 'app' ->> 'name', 'all')
                || coalesce(' ' || (details ->> 'apps_stay'), '') || ' ' || (details ->> 'back'), ', ' ORDER BY id)
            FROM audit_log WHERE kind IN ('saml_key_activated', 'saml_app_key_changed')";
        assert_eq!(
            fixture.database.value(log).await,
            "all true false, notes false, notes true, notes false, all true true, all true true, \
             wiki false, all true false, all true"
        );
    }

    /// An app of another organization is not there, and one without SAML has no key.
    #[tokio::test]
    async fn no_other_app_goes_over() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let [one, two] = ["one", "two"].map(|what| new(a.organization, what));
        store.begin_saml(&by, &one, now()).await.unwrap();
        store.add_next_saml_key(&by, &two, now()).await.unwrap();
        let keys = store
            .sign_with_saml_key(&by, two.id, &SamlSignsFor::New, now())
            .await
            .unwrap();
        let theirs = SamlSignsFor::App(Ref::Id(fixture.b.app));
        let failed = store
            .sign_with_saml_key(&by, two.id, &theirs, now())
            .await
            .unwrap_err();
        assert!(
            matches!(failed, Error::Management(Failure::NotFound(_))),
            "{failed:?}"
        );
        assert_eq!(store.saml_keys(&by).await, Ok(Some(keys)));
    }

    /// Refusal R61. Whoever ends the key by another way than this program does not take it from an app either.
    #[tokio::test]
    async fn the_database_keeps_a_key_that_an_app_stays_with() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let [one, two] = ["one", "two"].map(|what| new(a.organization, what));
        store.begin_saml(&by, &one, now()).await.unwrap();
        store.add_next_saml_key(&by, &two, now()).await.unwrap();
        store
            .sign_with_saml_key(&by, two.id, &SamlSignsFor::New, now())
            .await
            .unwrap();
        let gone = store
            .change(&by, Permission::ManageApps, |mut tx, _| async move {
                sqlx::query("DELETE FROM saml_keys WHERE id = $1")
                    .bind(one.id.as_uuid())
                    .execute(tx.connection())
                    .await?;
                Ok((tx, ()))
            })
            .await;
        assert_eq!(gone, Err(Error::Reference));
        // With the app goes what it stayed with.
        let removed = format!("DELETE FROM saml_connections WHERE app_id = '{}'", a.app);
        fixture.database.run(removed).await;
        store.end_saml_key(&by, one.id).await.unwrap();
    }

    /// Refusal R61. One changes one app, another the other, and a third ends the key as soon as it can. Nobody undoes
    /// what the others did, an app is answered at every moment, and the key is there as long as it is needed.
    #[tokio::test]
    async fn two_apps_at_the_same_moment_and_somebody_who_ends_the_key() {
        let fixture = empty().await;
        let organization = fixture.a.organization;
        let by = admin(&fixture, &fixture.a).await;
        let store = &fixture.store;
        let ([wiki, notes], notes_id) = two_apps(&fixture).await;
        store
            .begin_saml(&by, &new(organization, "one"), now())
            .await
            .unwrap();
        let wait = std::time::Duration::from_millis;
        for round in 0..9 {
            let next = new(organization, &format!("next {round}"));
            let ready = store.add_next_saml_key(&by, &next, now()).await.unwrap();
            let before = ready.active().id;
            store
                .sign_with_saml_key(&by, next.id, &SamlSignsFor::New, now())
                .await
                .unwrap();
            let together = Barrier::new(4);
            let over = async |app: &Ref<AppId>, after| {
                together.wait().await;
                tokio::time::sleep(wait(after)).await;
                let one = SamlSignsFor::App(app.clone());
                store.sign_with_saml_key(&by, next.id, &one, now()).await
            };
            let end = async {
                together.wait().await;
                let mut refused = 0;
                loop {
                    match store.end_saml_key(&by, before).await {
                        Ok(left) => break (left, refused),
                        Err(Error::Management(Failure::SamlKey(SamlKeyFailure::SignsFor(_)))) => {
                            refused += 1;
                        }
                        Err(other) => panic!("{other:?}"),
                    }
                    assert!(refused < 1000);
                }
            };
            let sign_in = async {
                together.wait().await;
                let mut over = [false; 2];
                for _ in 0..20 {
                    let keys = store.saml_signing(organization).await.unwrap().unwrap();
                    let [wiki, notes, new] = signing(&keys, &fixture, notes_id);
                    assert_eq!(new, next.id);
                    for (over, signs) in over.iter_mut().zip([wiki, notes]) {
                        assert!([before, next.id].contains(&signs));
                        // Once it went over, nobody else's change brings it back.
                        assert!(!*over || signs == next.id);
                        *over = signs == next.id;
                    }
                }
            };
            let (one, other, (left, _), ()) = tokio::join!(
                over(&wiki, round % 3),
                over(&notes, round / 3),
                end,
                sign_in
            );
            one.unwrap();
            other.unwrap();
            assert_eq!(ids(&left), (next.id, None));
            assert!(left.staying().is_empty());
        }
    }

    /// Refusal R26. To begin changes nothing for anybody. One app is asked for by its name, once somebody was given it.
    #[tokio::test]
    async fn an_agent_begins_and_a_person_lets_each_app_go_over() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = agent(store, a, "rotator", [5; 32]).await.0;
        let person = admin(&fixture, a).await;
        let ([wiki, notes], _) = two_apps(&fixture).await;
        let [one, two] = ["one", "two"].map(|what| new(a.organization, what));
        let at = now();
        store.begin_saml(&by, &one, at).await.unwrap();
        store.add_next_saml_key(&by, &two, at).await.unwrap();
        store
            .sign_with_saml_key(&by, two.id, &SamlSignsFor::New, at)
            .await
            .unwrap();
        // Nobody has it yet.
        let notes = SamlSignsFor::App(notes);
        store
            .sign_with_saml_key(&by, two.id, &notes, at)
            .await
            .unwrap();
        let waits = async |key, signs_for: &SamlSignsFor| match store
            .sign_with_saml_key(&by, key, signs_for, at)
            .await
        {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
            other => panic!("{other:?}"),
        };
        let wiki = SamlSignsFor::App(wiki);
        let asked = waits(two.id, &wiki).await;
        assert_eq!(asked.risks, BTreeSet::from([Risk::StopsSignIn]));
        assert!(matches!(
            asked.events.as_slice(),
            [Event::SamlAppKeyChanged { app, key, back: false, .. }] if app.id == a.app && *key == two.id
        ));
        // At once for all is no way round it.
        assert_eq!(
            waits(two.id, &SamlSignsFor::Every).await.events,
            asked.events
        );
        assert_eq!(
            store
                .saml_keys(&by)
                .await
                .unwrap()
                .unwrap()
                .signs_for(a.app)
                .unwrap()
                .id,
            one.id
        );
        let approval = store.ask(&by, &to_ask(asked.clone()), at).await.unwrap();
        let allowed = store.with_yes(Yes {
            approval: approval.id,
            by: person.clone(),
            seen: asked.seen,
        });
        // Done by hand meanwhile.
        store
            .sign_with_saml_key(&person, two.id, &wiki, at)
            .await
            .unwrap();
        let signs = Err(SamlKeyFailure::Signs.into());
        assert_eq!(
            allowed.sign_with_saml_key(&by, two.id, &wiki, at).await,
            signs
        );
        store
            .sign_with_saml_key(&person, one.id, &wiki, at)
            .await
            .unwrap();
        let over = allowed
            .sign_with_saml_key(&by, two.id, &wiki, at)
            .await
            .unwrap();
        assert!(over.staying().is_empty());
        assert!(matches!(
            waits(one.id, &wiki).await.events.as_slice(),
            [Event::SamlAppKeyChanged { back: true, .. }]
        ));
    }

    /// Refusal R26. By hand, it takes a sign-in from the last minutes.
    #[tokio::test]
    async fn a_person_signs_in_again_before_another_key_signs() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let [one, two] = ["one", "two"].map(|what| new(a.organization, what));
        let earlier = "SET session_replication_role = replica;
            UPDATE session_proofs SET proven_at = now() - interval '16 minutes'";
        fixture.database.run(earlier).await;
        store.begin_saml(&by, &one, now()).await.unwrap();
        store.add_next_saml_key(&by, &two, now()).await.unwrap();
        let again = Err(Failure::Approval(ApprovalFailure::SignInAgain).into());
        let late = store
            .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, now())
            .await;
        assert_eq!(late, again);
        let keys = store.saml_keys(&by).await.unwrap().unwrap();
        assert_eq!(keys.active().id, one.id);
    }

    #[tokio::test]
    async fn whoever_may_not_manage_apps_changes_no_key() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let [one, two] = ["one", "two"].map(|what| new(a.organization, what));
        store.begin_saml(&by, &one, now()).await.unwrap();
        store.add_next_saml_key(&by, &two, now()).await.unwrap();
        let before = store.saml_keys(&by).await;
        let lower = "UPDATE membership_roles SET role_id = (SELECT id FROM roles r
                WHERE r.organization_id = membership_roles.organization_id AND r.app_id IS NULL
                    AND r.key = 'auditor')
            WHERE membership_id = ";
        fixture
            .database
            .run(format!("{lower}'{}'", a.admin.membership))
            .await;
        let no = Err(Error::NotAllowed(NotAllowed::Permission));
        let three = new(a.organization, "three");
        assert_eq!(store.begin_saml(&by, &three, now()).await, no);
        assert_eq!(store.add_next_saml_key(&by, &three, now()).await, no);
        assert_eq!(
            store
                .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, now())
                .await,
            no
        );
        assert_eq!(store.end_saml_key(&by, two.id).await, no);
        assert_eq!(store.saml_keys(&by).await, before);
    }

    #[tokio::test]
    async fn a_certificate_that_has_ended_does_not_come_back() {
        let fixture = empty().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let one = NewSamlKey {
            ends_at: now() + SAML_KEY_TOLD_AHEAD,
            ..new(a.organization, "one")
        };
        let two = new(a.organization, "two");
        let keys = store.begin_saml(&by, &one, now()).await.unwrap();
        assert!(keys.ends_soon(now()));
        store.add_next_saml_key(&by, &two, now()).await.unwrap();
        let keys = store
            .sign_with_saml_key(&by, two.id, &SamlSignsFor::Every, now())
            .await
            .unwrap();
        assert!(!keys.ends_soon(now()));
        let ([wiki, _], _) = two_apps(&fixture).await;
        for signs_for in [SamlSignsFor::App(wiki), SamlSignsFor::Every] {
            let over = store
                .sign_with_saml_key(&by, one.id, &signs_for, one.ends_at)
                .await;
            assert_eq!(over, Err(SamlKeyFailure::Over.into()));
            let last = one.ends_at - Duration::SECOND;
            store
                .sign_with_saml_key(&by, one.id, &signs_for, last)
                .await
                .unwrap();
        }
    }

    /// Whatever the program does.
    #[tokio::test]
    async fn the_database_keeps_one_that_signs_and_a_key_as_it_was_made() {
        let fixture = Fixture::create().await;
        let organization = fixture.a.organization;
        let add = |signs: bool| {
            format!(
                "INSERT INTO saml_keys (organization_id, id, signs, has_signed, since, certificate,
                    ends_at, private_key)
                VALUES ('{organization}', gen_random_uuid(), {signs}, {signs}, now(), 'x', now(), 'x')"
            )
        };
        let refused = async |sql: String| {
            let mut superuser = fixture.database.superuser().await;
            let done = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(&mut superuser)
                .await;
            done.is_err()
        };
        assert!(refused(add(true)).await);
        assert!(!refused(add(false)).await);
        assert!(refused(add(false)).await);
        for change in [
            "certificate = 'other'",
            "private_key = 'other'",
            "ends_at = ends_at + interval '1 day'",
            "id = gen_random_uuid()",
            "signs = true, has_signed = false",
        ] {
            assert!(
                refused(format!("UPDATE saml_keys SET {change}")).await,
                "{change}"
            );
        }
    }
}
