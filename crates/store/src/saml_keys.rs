//! What an organization signs its SAML answers with, as rows (ticket 32b).

use std::collections::{BTreeSet, HashMap};

use aws_lc_rs::digest::{SHA256, digest};
use hallkeep_core::{
    Acting, AppId, Event, Failure, Mention, NewSamlKey, OrganizationId, Permission,
    SAML_APPS_NAMED, SamlGiven, SamlKey, SamlKeyFailure, SamlKeyId, SamlKeyState, SamlKeys,
    SamlLogins, SealedSamlKey, shown_fingerprint,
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
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        // The answer to a key that somebody else has.
        self.take_away(by, Permission::ManageApps, |mut tx, taking| async move {
            let keys = tx.sign_with_saml_key(&taking, by, key, now).await?;
            Ok((tx, keys, Ended::no_access()))
        })
        .await
    }

    async fn saml_given(&self, by: &Acting) -> Result<SamlGiven> {
        self.read(by, |mut tx| async move {
            let given = tx.saml_given().await?;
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
        now: OffsetDateTime,
    ) -> Result<SamlKeys> {
        let keys = self.saml_keys_there().await?;
        if keys.active().id == key {
            // Whoever says yes to it is told so, and not that something else changed.
            return if self.watched.is_allowed() {
                Err(SamlKeyFailure::Signs.into())
            } else {
                Ok(keys)
            };
        }
        let beside = keys.beside().filter(|beside| beside.id == key);
        let beside = beside.ok_or(SamlKeyFailure::NotThere)?;
        if beside.ends_at <= now {
            return Err(SamlKeyFailure::Over.into());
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
            given: Some(self.saml_given().await?),
        };
        self.record(by.actor(), &event).await?;
        self.saml_keys_there().await
    }

    /// The apps that use SAML and that somebody has, or ever had.
    async fn saml_given(&mut self) -> Result<SamlGiven> {
        let rows = sqlx::query(
            "SELECT p.id, p.name::text AS name, p.title, count(*) OVER () AS all
            FROM saml_connections c
            JOIN apps p ON p.organization_id = $1 AND p.id = c.app_id
            WHERE c.organization_id = $1 AND (p.given_at IS NOT NULL
                OR EXISTS (SELECT FROM access a WHERE a.organization_id = $1 AND a.app_id = p.id)
                OR EXISTS (SELECT FROM app_organizations o
                    WHERE o.app_id = p.id AND o.served_organization_id <> $1))
            ORDER BY p.title, p.id LIMIT $2",
        )
        .bind(self.organization())
        .bind(i64::try_from(SAML_APPS_NAMED).unwrap_or(i64::MAX))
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
        if self.saml_keys_there().await?.active().id == key {
            return Err(SamlKeyFailure::Signs.into());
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

    async fn add_saml_key(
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
    async fn saml_keys(&mut self) -> Result<Option<SamlKeys>> {
        let rows = sqlx::query(
            "SELECT id, signs, has_signed, since, certificate, ends_at, private_key,
                (SELECT origin FROM issuers ORDER BY id LIMIT 1) AS origin
            FROM saml_keys WHERE organization_id = $1 ORDER BY signs DESC",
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
        Ok(Some(SamlKeys::new(origin, organization, active, beside)))
    }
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
        let none = "DELETE FROM saml_keys".to_owned();
        walk.prepare(none).await;
        let done = store.begin_saml(by, &new(organization, "one"), now()).await;
        walk.did("begin_saml", done).await;
        // Where nothing is done, the next ones have what they need all the same.
        walk.prepare(format!(
            "DELETE FROM saml_keys;
            INSERT INTO saml_keys (organization_id, id, signs, has_signed, since, certificate, ends_at,
                private_key)
            VALUES ('{organization}', gen_random_uuid(), true, true, now(), 'a', now(), 'a')"
        ))
        .await;
        let next = new(organization, "two");
        let done = store.add_next_saml_key(by, &next, now()).await;
        walk.did("add_next_saml_key", done).await;
        walk.prepare(format!(
            "DELETE FROM saml_keys WHERE NOT signs;
            INSERT INTO saml_keys (organization_id, id, signs, has_signed, since, certificate, ends_at,
                private_key)
            VALUES ('{organization}', '{}', false, false, now(), 'b', now() + interval '1 day', 'b')",
            next.id
        ))
        .await;
        let done = store.sign_with_saml_key(by, next.id, now()).await;
        walk.did("sign_with_saml_key", done).await;
        walk.prepare(format!(
            "UPDATE saml_keys SET signs = (id <> '{0}'), has_signed = true
            WHERE organization_id = '{organization}'",
            next.id
        ))
        .await;
        let done = store.end_saml_key(by, next.id).await;
        walk.did("end_saml_key", done).await;
    }

    async fn empty() -> Fixture {
        let fixture = Fixture::create().await;
        fixture.database.run("DELETE FROM saml_keys").await;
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
        assert_eq!(store.sign_with_saml_key(&by, one_id, at).await, none);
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
            let over = store.sign_with_saml_key(&by, two_id, later).await.unwrap();
            assert_eq!(ids(&over), (two_id, Some((one_id, SamlKeyState::Former))));
            assert_eq!((over.active().since, over.id()), (later, first.id()));
        }
        let signing = store.saml_signing(a.organization).await.unwrap().unwrap();
        assert_eq!(signing.active().private_key, two.private_key);
        // Back, and over again.
        let back = store.sign_with_saml_key(&by, one_id, later).await.unwrap();
        assert_eq!(ids(&back), (one_id, Some((two_id, SamlKeyState::Former))));
        store.sign_with_saml_key(&by, two_id, later).await.unwrap();

        let signs = failed(SamlKeyFailure::Signs);
        assert_eq!(store.end_saml_key(&by, two_id).await, signs);
        let gone = store.end_saml_key(&by, one_id).await.unwrap();
        assert_eq!(ids(&gone), (two_id, None));
        let not_there = failed(SamlKeyFailure::NotThere);
        assert_eq!(store.end_saml_key(&by, one_id).await, not_there);
        assert_eq!(
            store.sign_with_saml_key(&by, one_id, later).await,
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
            assert_eq!(store.sign_with_saml_key(&in_b, key, now()).await, none);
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
        let asked = match store.sign_with_saml_key(&by, two.id, at).await {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
            other => panic!("{other:?}"),
        };
        assert_eq!(asked.risks, BTreeSet::from([Risk::StopsSignIn]));
        assert_eq!(asked.needs, Role::Admin);
        // Whoever says yes reads which apps have to have the certificate by then.
        let given = store.saml_given(&by).await.unwrap();
        assert!(!given.apps.is_empty() && given.more == 0, "{given:?}");
        let told = |new: &NewSamlKey, back, since| Event::SamlKeyActivated {
            key: new.id,
            fingerprint: shown_fingerprint(digest(&SHA256, &new.certificate).as_ref()),
            expires_at: new.ends_at,
            back,
            since,
            given: Some(given.clone()),
        };
        assert_eq!(asked.events, [told(&two, false, at)]);
        // The log has no app to name here.
        assert_eq!(asked.asked_for().saml_key, Some(two.id));
        assert_eq!(store.saml_keys(&by).await, Ok(Some(ready)));
        // What it signs with already needs nobody's word.
        store.sign_with_saml_key(&by, one.id, at).await.unwrap();

        let approval = store.ask(&by, &to_ask(asked.clone()), at).await.unwrap();
        let yes = Yes {
            approval: approval.id,
            by: admin(&fixture, a).await,
            seen: asked.seen,
        };
        let allowed = store.with_yes(yes);
        let over = allowed.sign_with_saml_key(&by, two.id, at).await.unwrap();
        assert_eq!(over.active().id, two.id);
        // The way back stops as many, and to end what does not sign stops nobody.
        let back = match store.sign_with_saml_key(&by, one.id, at).await {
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
        let was = store.saml_given(&by).await.unwrap();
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
        let given = store.saml_given(&by).await.unwrap();
        assert_eq!(given.apps.len(), 10);
        assert_eq!(given.more, was.apps.len() + 2);
        let titles: Vec<_> = given.apps.iter().map(|app| app.title.as_str()).collect();
        assert!(titles.is_sorted(), "{titles:?}");
        assert!(!titles.contains(&"Z13"), "{titles:?}");
        // Those of another organization are nobody's business here.
        let theirs = admin(&fixture, &fixture.b).await;
        let theirs = store.saml_given(&theirs).await.unwrap();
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
        let asked = match store.sign_with_saml_key(&by, two.id, at).await {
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
        let over = store.sign_with_saml_key(&person, two.id, at).await.unwrap();
        let signs = Err(SamlKeyFailure::Signs.into());
        assert_eq!(allowed.sign_with_saml_key(&by, two.id, at).await, signs);
        assert_eq!(store.saml_keys(&by).await, Ok(Some(over)));
        // They went back, and ended it.
        store.sign_with_saml_key(&person, one.id, at).await.unwrap();
        let left = store.end_saml_key(&person, two.id).await.unwrap();
        let gone = Err(SamlKeyFailure::NotThere.into());
        assert_eq!(allowed.sign_with_saml_key(&by, two.id, at).await, gone);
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
        let waits = async |key| match store.sign_with_saml_key(&by, key, at).await {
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
        let other = allowed.sign_with_saml_key(&by, three.id, at).await;
        assert_eq!(changed(other).events, for_three.events);
        assert_eq!(store.saml_keys(&by).await, before);

        // The same key, which signed meanwhile and stands beside the third one.
        store.end_saml_key(&person, three.id).await.unwrap();
        store.add_next_saml_key(&person, &two, at).await.unwrap();
        assert_eq!(waits(two.id).await.seen, for_two.seen);
        let later = at + Duration::HOUR;
        let go = async |key| {
            let gone = store.sign_with_saml_key(&person, key, later).await;
            gone.unwrap();
        };
        go(two.id).await;
        store.end_saml_key(&person, one.id).await.unwrap();
        store.add_next_saml_key(&person, &three, at).await.unwrap();
        go(three.id).await;
        let before = store.saml_keys(&by).await;
        let back = changed(allowed.sign_with_saml_key(&by, two.id, at).await);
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
                store.sign_with_saml_key(&by, next.id, now()).await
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
        let late = store.sign_with_saml_key(&by, two.id, now()).await;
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
        assert_eq!(store.sign_with_saml_key(&by, two.id, now()).await, no);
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
        let keys = store.sign_with_saml_key(&by, two.id, now()).await.unwrap();
        assert!(!keys.ends_soon(now()));
        let over = store.sign_with_saml_key(&by, one.id, one.ends_at).await;
        assert_eq!(over, Err(SamlKeyFailure::Over.into()));
        let last = one.ends_at - Duration::SECOND;
        store.sign_with_saml_key(&by, one.id, last).await.unwrap();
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
