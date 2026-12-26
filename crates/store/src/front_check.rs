//! Front checks and the sessions behind them (ticket 15).

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::{
    Acting, AppId, AppSessionId, Event, Failure, FrontCheck, FrontCheckChange, FrontCheckFailure,
    FrontChecks, FrontSession, Granted, Guarded, HostHolder, Made, Mention, NewFrontCheck,
    NewFrontSession, NotAllowed, Once, OrganizationId, Permission, PersonId, Ref, origin_of,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::error::{Error, Result};
use crate::manage::{TakingAway, app_named, before, each};
use crate::scope::{AsPerson, InOrganization, Mode, System, Tx};
use crate::tokens::Ended;
use crate::turns::Caller;

impl From<FrontCheckFailure> for Error {
    fn from(why: FrontCheckFailure) -> Self {
        Self::Management(Failure::FrontCheck(why))
    }
}

impl FrontChecks for Store {
    async fn front_check(&self, by: &Acting, app: &Ref<AppId>) -> Result<FrontCheck> {
        self.read(by, |mut tx| async move {
            let id = tx.app(app).await?.id;
            let found = tx.front_check(id).await?;
            Ok((tx, found))
        })
        .await
    }

    async fn add_front_check(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        new: &NewFrontCheck,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<FrontCheck>> {
        self.change(by, Permission::ManageApps, |mut tx, _| async move {
            let app = tx.app(app).await?.id;
            // An app has one, so the app's id is its own.
            if tx.once(by, once, app.as_uuid(), now).await?.is_some() {
                let found = tx.front_check(app).await;
                return Ok((tx, before_or_gone(found)?));
            }
            let made = tx.add_front_check(by, &Ref::Id(app), version, new).await?;
            Ok((tx, Made::Now(made)))
        })
        .await
    }

    async fn change_front_check(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &FrontCheckChange,
    ) -> Result<FrontCheck> {
        let work = |mut tx: Tx<InOrganization>, taking: Option<TakingAway>| async move {
            let is = tx.change_front_check(taking.as_ref(), by, app, version, change);
            let is = is.await?;
            Ok((tx, is, Ended::no_access()))
        };
        // A proxy that is left out may not ask any more, and nor may any at the old host.
        if change.proxy_networks.is_some() || change.host.is_some() {
            let permission = Permission::ManageApps;
            self.take_away(by, permission, |tx, taking| work(tx, Some(taking)))
                .await
        } else {
            self.change(by, Permission::ManageApps, |tx, _| async {
                let (tx, is, _) = work(tx, None).await?;
                Ok((tx, is))
            })
            .await
        }
    }

    async fn new_proxy_key(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        hash: [u8; 32],
    ) -> Result<FrontCheck> {
        self.take_away(by, Permission::ManageApps, |mut tx, taking| async move {
            let is = tx.new_proxy_key(&taking, by, app, version, &hash).await?;
            Ok((tx, is, Ended::no_access()))
        })
        .await
    }

    async fn end_front_check(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
    ) -> Result<FrontCheck> {
        self.take_away(by, Permission::ManageApps, |mut tx, taking| async move {
            let was = tx.end_front_check(&taking, by, app, version).await?;
            Ok((tx, was, Ended::no_access()))
        })
        .await
    }

    async fn guarded(
        &self,
        host: &str,
        cookie_hash: Option<[u8; 32]>,
    ) -> Result<Option<(Guarded, Option<FrontSession>)>> {
        // Anyone can ask, at any host and with any cookie. Only for one that there is does it take a
        // connection of its own, and those of one person go in turn.
        let guarded = self.together(
            |store| &store.pages.guarded,
            host.to_owned(),
            Self::guarded_at,
        );
        let there = async {
            let Some(hash) = cookie_hash else {
                return Ok(None);
            };
            self.together(
                |store| &store.pages.front_cookies,
                hash,
                Self::front_cookies,
            )
            .await
        };
        let (guarded, there) = tokio::try_join!(guarded, there)?;
        let (Some(_), Some(whose), Some(cookie)) = (&guarded, there, cookie_hash) else {
            return Ok(guarded.map(|guarded| (guarded, None)));
        };
        let browser = Caller::with_cookie(cookie);
        let (store, turn) = self.for_person(whose, browser).await?;
        let found = store.run(Mode::OneMoment, System::FindApp, |mut tx| async move {
            let guarded = tx.guarded(&[host.to_owned()]).await?.remove(host);
            // Without a cookie there is no person, and none has the id zero.
            let nobody = PersonId::from_uuid(Uuid::nil());
            let (Some(guarded), Some(hash)) = (&guarded, cookie_hash) else {
                let found = guarded.map(|guarded| (guarded, None));
                return Ok((tx.as_person(nobody).await?, found));
            };
            let mut tx = tx.enter(System::FindToken).await?;
            let row = tx.front_session(&hash).await?;
            let person = row.as_ref().map(person_of).transpose()?;
            let mut tx = tx.as_person(person.unwrap_or(nobody)).await?;
            let session = match (row, person) {
                (Some(row), Some(person)) => {
                    Some(tx.front_session(&row, person, guarded.owner).await?)
                }
                _ => None,
            };
            Ok((tx, Some((guarded.clone(), session))))
        });
        let found = found.await;
        turn.done();
        found
    }

    async fn note_there(
        &self,
        granted: &Granted,
        last_seen: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Result<()> {
        let Some(session) = granted.session() else {
            return Ok(());
        };
        let browser = Caller::SignedIn(session.as_uuid());
        let (store, turn) = self.for_person(granted.person(), browser).await?;
        // Only now, or whoever is in the way of their own notes would be in the way of everyone's.
        let _place = self.noting.acquire().await;
        let noted = store.as_person(granted.person(), |mut tx| async move {
            let organization = granted.organization().id;
            tx.note_presence(session, organization, last_seen, now)
                .await?;
            Ok((tx, ()))
        });
        let noted = noted.await;
        turn.done();
        noted
    }

    async fn start_front_session(&self, new: &NewFrontSession<'_>) -> Result<bool> {
        let started = self.as_person(new.person, |mut tx| async move {
            // It is held, so that its end is not written down before this is saved.
            if tx.hold_app_session(new.app_session).await? {
                return Ok((tx, false));
            }
            sqlx::query(
                "INSERT INTO front_sessions (cookie_hash, organization_id, person_id, app_id,
                    app_session_id, host, expires_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(new.cookie_hash.as_slice())
            .bind(new.organization.as_uuid())
            .bind(tx.person())
            .bind(new.app.as_uuid())
            .bind(new.app_session.as_uuid())
            .bind(new.host)
            .bind(new.expires_at)
            .execute(tx.connection())
            .await
            .map_err(Error::of_a_sign_in)?;
            Ok((tx, true))
        });
        match started.await {
            Err(Error::Reference) => Ok(false),
            started => started,
        }
    }
}

/// Changes of a front check, for a request about one and for a plan about many. Each is judged and
/// written down here, so that neither way in can do what the other may not.
impl Tx<InOrganization> {
    pub(crate) async fn add_front_check(
        &mut self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        new: &NewFrontCheck,
    ) -> Result<FrontCheck> {
        let app = app_named(&self.app_to_change(app, version).await?);
        let id = app.id;
        self.add_front_checks(by, &[(app, new)]).await?;
        self.front_check(id).await
    }

    pub(crate) async fn add_front_checks(
        &mut self,
        by: &Acting,
        new: &[(Mention<AppId>, &NewFrontCheck)],
    ) -> Result<()> {
        let known = self.known_hosts(new).await?;
        self.create_front_checks(new).await?;
        for (app, new) in new {
            let event = Event::FrontCheckAdded {
                app: app.clone(),
                host: new.host.clone(),
                elsewhere: !known.contains(&app.id.as_uuid()),
            };
            self.record(by.actor(), &event).await?;
        }
        Ok(())
    }

    /// Another host or other networks keep a proxy from asking that could, and need `taking`.
    pub(crate) async fn change_front_check(
        &mut self,
        taking: Option<&TakingAway>,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &FrontCheckChange,
    ) -> Result<FrontCheck> {
        let id = self.app_to_change(app, version).await?.id;
        let was = self.front_check(id).await?;
        let (becomes, changes) = was.changed(change);
        if changes.is_empty() {
            return Ok(was);
        }
        let event = Event::FrontCheckChanged {
            app: was.app.clone(),
            changes,
        };
        if event.takes_away() && taking.is_none() {
            return Err(Error::NotAllowed(NotAllowed::Permission));
        }
        self.save_front_check(&becomes).await?;
        self.record(by.actor(), &event).await?;
        self.front_check(id).await
    }

    pub(crate) async fn new_proxy_key(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        hash: &[u8; 32],
    ) -> Result<FrontCheck> {
        let id = self.app_to_change(app, version).await?.id;
        self.front_check(id).await?;
        self.set_proxy_key(id, hash).await?;
        let is = self.front_check(id).await?;
        let event = Event::ProxyKeyMade {
            app: is.app.clone(),
        };
        self.record(by.actor(), &event).await?;
        Ok(is)
    }

    pub(crate) async fn end_front_check(
        &mut self,
        _: &TakingAway,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
    ) -> Result<FrontCheck> {
        let id = self.app_to_change(app, version).await?.id;
        let was = self.front_check(id).await?;
        self.delete_front_check(id).await?;
        let event = Event::FrontCheckEnded {
            app: was.app.clone(),
        };
        self.record(by.actor(), &event).await?;
        Ok(was)
    }
}

impl Store {
    /// The organization whose app has a front check at this host, or for which it is kept. Only for
    /// whoever is at the machine: nobody else is told of another's.
    pub async fn who_has_host(&self, host: &str) -> Result<Option<HostHolder>> {
        let mut found = self.clone().guarded_at(vec![host.to_owned()]).await?;
        if let Some(guarded) = found.remove(host) {
            return Ok(Some(HostHolder {
                organization: guarded.owner,
                kept_until: None,
            }));
        }
        self.system(System::Operator, |mut tx| async move {
            let kept: Option<(Uuid, OffsetDateTime)> = sqlx::query_as(
                "SELECT kept_for, expires_at FROM kept_hosts
                WHERE host = $1 AND expires_at > now()",
            )
            .bind(host)
            .fetch_optional(tx.connection())
            .await?;
            let kept = kept.map(|(organization, until)| HostHolder {
                organization: OrganizationId::from_uuid(organization),
                kept_until: Some(until),
            });
            Ok((tx, kept))
        })
        .await
    }

    /// Keeps a host that is kept for `from` for another organization instead, or for nobody. False when it
    /// is not kept for them any more.
    pub async fn keep_host(
        &self,
        host: &str,
        from: OrganizationId,
        keep: Option<(OrganizationId, OffsetDateTime)>,
    ) -> Result<bool> {
        self.system(System::Operator, |mut tx| async move {
            let gone = sqlx::query("DELETE FROM kept_hosts WHERE host = $1 AND kept_for = $2")
                .bind(host)
                .bind(from.as_uuid())
                .execute(tx.connection())
                .await?;
            let was_kept = gone.rows_affected() > 0;
            if let Some(keep) = keep.filter(|_| was_kept) {
                tx.keep_host(host, keep).await?;
            }
            Ok((tx, was_kept))
        })
        .await
    }

    /// Takes a host from the app of this organization that has it, so that another can have it. Its
    /// front check ends with that, and the organization finds it in its log. None when no app of
    /// theirs has it.
    ///
    /// With `keep` nobody but that organization can take it until then, from the same moment on. Without
    /// it, whoever comes first can, and that can be the one that lost it.
    pub async fn free_host(
        &self,
        by: &Acting,
        host: &str,
        keep: Option<(OrganizationId, OffsetDateTime)>,
    ) -> Result<Option<FrontCheck>> {
        self.take_away(by, Permission::ManageApps, |mut tx, _| async move {
            let Some(app) = tx.app_at(host).await? else {
                return Ok((tx, None, Ended::no_access()));
            };
            let id = tx.app_to_change(&Ref::Id(app), None).await?.id;
            // They can have moved it or ended it until the app was held.
            if tx.app_at(host).await? != Some(id) {
                return Ok((tx, None, Ended::no_access()));
            }
            let was = tx.front_check(id).await?;
            tx.delete_front_check(id).await?;
            let event = Event::HostFreed {
                app: was.app.clone(),
                host: was.host.clone(),
            };
            tx.record(by.actor(), &event).await?;
            if let Some(keep) = keep {
                let mut operator = tx.enter(System::Operator).await?;
                operator.keep_host(host, keep).await?;
                tx = operator.in_organization(by.organization()).await?;
            }
            Ok((tx, Some(was), Ended::no_access()))
        })
        .await
    }

    async fn guarded_at(self, hosts: Vec<String>) -> Result<HashMap<String, Guarded>> {
        let hosts = &hosts;
        self.system(System::FindApp, |mut tx| async move {
            let found = tx.guarded(hosts).await?;
            Ok((tx, found))
        })
        .await
    }

    /// Whose these cookies of an app's host are or were.
    async fn front_cookies(self, hashes: Vec<[u8; 32]>) -> Result<HashMap<[u8; 32], PersonId>> {
        let hashes: &Vec<&[u8]> = &hashes.iter().map(|hash| &hash[..]).collect();
        self.system(System::FindToken, |mut tx| async move {
            let found: Vec<([u8; 32], Uuid)> = sqlx::query_as(
                "SELECT cookie_hash::bytea, person_id FROM front_sessions
                WHERE cookie_hash = ANY($1)",
            )
            .bind(hashes)
            .fetch_all(tx.connection())
            .await?;
            let found = found.into_iter();
            let found = found.map(|(hash, person)| (hash, PersonId::from_uuid(person)));
            Ok((tx, found.collect()))
        })
        .await
    }
}

/// What was made before can have been ended since.
fn before_or_gone(found: Result<FrontCheck>) -> Result<Made<FrontCheck>> {
    match found {
        Err(Error::Management(Failure::FrontCheck(FrontCheckFailure::NotThere))) => {
            Err(Failure::OnceGone.into())
        }
        found => before(found),
    }
}

fn person_of(row: &PgRow) -> Result<PersonId, sqlx::Error> {
    Ok(PersonId::from_uuid(row.try_get("person_id")?))
}

/// Another app can have the host, which the walls hide.
fn host_taken(error: sqlx::Error) -> Error {
    let constraint = error
        .as_database_error()
        .and_then(|error| error.constraint());
    match constraint {
        Some("front_checks_host_key") => FrontCheckFailure::HostTaken.into(),
        Some("front_checks_pkey") => FrontCheckFailure::AlreadyThere.into(),
        _ => error.into(),
    }
}

impl Tx<InOrganization> {
    async fn front_check(&mut self, app: AppId) -> Result<FrontCheck> {
        let row = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text, a.version, f.host,
                f.proxy_networks, f.refuse_sent_headers, f.created_at
            FROM front_checks f
            JOIN apps a ON a.organization_id = f.organization_id AND a.id = f.app_id
            WHERE f.organization_id = $1 AND f.app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let row = row.ok_or(FrontCheckFailure::NotThere)?;
        Ok(FrontCheck {
            app: crate::manage::mention(&row, ["id", "name", "title"], AppId::from_uuid)?,
            host: row.try_get("host")?,
            proxy_networks: row.try_get("proxy_networks")?,
            refuse_sent_headers: row.try_get("refuse_sent_headers")?,
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
        })
    }

    /// The apps of which people are sent to the host of the front check already.
    async fn known_hosts(
        &mut self,
        new: &[(Mention<AppId>, &NewFrontCheck)],
    ) -> Result<BTreeSet<Uuid>> {
        let known: Vec<Uuid> = sqlx::query_scalar(
            "SELECT new.app FROM unnest($2::uuid[], $3::text[]) AS new (app, host)
            JOIN oidc_connections c ON c.organization_id = $1 AND c.app_id = new.app
            WHERE EXISTS (SELECT FROM unnest(c.redirect_addresses) AS address
                WHERE starts_with(address, new.host))",
        )
        .bind(self.organization())
        .bind(each(new, |(app, _)| app.id.as_uuid()))
        // Up to where the path begins, so that no longer name of a host begins like this one.
        .bind(each(new, |(_, new)| format!("{}/", origin_of(&new.host))))
        .fetch_all(self.connection())
        .await?;
        Ok(known.into_iter().collect())
    }

    async fn app_at(&mut self, host: &str) -> Result<Option<AppId>> {
        let app = sqlx::query_scalar(
            "SELECT app_id FROM front_checks WHERE organization_id = $1 AND host = $2",
        )
        .bind(self.organization())
        .bind(host)
        .fetch_optional(self.connection())
        .await?;
        Ok(app.map(AppId::from_uuid))
    }

    async fn create_front_checks(
        &mut self,
        new: &[(Mention<AppId>, &NewFrontCheck)],
    ) -> Result<()> {
        let apps = each(new, |(app, _)| app.id.as_uuid());
        sqlx::query(
            "UPDATE apps SET version = version + 1 WHERE organization_id = $1 AND id = ANY($2)",
        )
        .bind(self.organization())
        .bind(&apps)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO front_checks (organization_id, app_id, host, proxy_key_hash,
                proxy_networks, refuse_sent_headers)
            SELECT $1, app, host, key, ARRAY(SELECT jsonb_array_elements_text(networks)), refuse
            FROM unnest($2::uuid[], $3::text[], $4::bytea[], $5::jsonb[], $6::bool[])
                AS new (app, host, key, networks, refuse)",
        )
        .bind(self.organization())
        .bind(&apps)
        .bind(each(new, |(_, new)| new.host.clone()))
        .bind(each(new, |(_, new)| Vec::from(new.proxy_key)))
        .bind(each(new, |(_, new)| Json(new.proxy_networks.clone())))
        .bind(each(new, |(_, new)| new.refuse_sent_headers))
        .execute(self.connection())
        .await
        .map_err(host_taken)?;
        Ok(())
    }

    async fn save_front_check(&mut self, front_check: &FrontCheck) -> Result<()> {
        sqlx::query(
            "UPDATE front_checks SET host = $3, proxy_networks = $4, refuse_sent_headers = $5,
                host_since = CASE WHEN host = $3 THEN host_since ELSE clock_timestamp() END
            WHERE organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(front_check.app.id.as_uuid())
        .bind(&front_check.host)
        .bind(&front_check.proxy_networks)
        .bind(front_check.refuse_sent_headers)
        .execute(self.connection())
        .await
        .map_err(host_taken)?;
        self.count_change(front_check.app.id).await
    }

    async fn set_proxy_key(&mut self, app: AppId, hash: &[u8; 32]) -> Result<()> {
        sqlx::query(
            "UPDATE front_checks SET proxy_key_hash = $3
            WHERE organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(hash.as_slice())
        .execute(self.connection())
        .await?;
        self.count_change(app).await
    }

    async fn delete_front_check(&mut self, app: AppId) -> Result<()> {
        sqlx::query("DELETE FROM front_checks WHERE organization_id = $1 AND app_id = $2")
            .bind(self.organization())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        // One that is made later by hand is not the file's.
        sqlx::query(
            "DELETE FROM managed
            WHERE organization_id = $1 AND kind = 'front_check' AND object_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        self.count_change(app).await
    }

    /// The app's number counts for all that it is connected by.
    async fn count_change(&mut self, app: AppId) -> Result<()> {
        sqlx::query("UPDATE apps SET version = version + 1 WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(())
    }
}

impl Tx<System> {
    async fn guarded(&mut self, hosts: &[String]) -> Result<HashMap<String, Guarded>> {
        let rows = sqlx::query(
            "SELECT f.app_id, f.organization_id, c.client_id, f.host, f.proxy_key_hash,
                f.proxy_networks, f.refuse_sent_headers, f.host_since
            FROM front_checks f
            JOIN oidc_connections c ON c.organization_id = f.organization_id AND c.app_id = f.app_id
            WHERE f.host = ANY($1)",
        )
        .bind(hosts)
        .fetch_all(self.connection())
        .await?;
        let found = rows.iter().map(|row| {
            let guarded = guarded(row)?;
            Ok((guarded.host.clone(), guarded))
        });
        found.collect()
    }

    async fn keep_host(
        &mut self,
        host: &str,
        (organization, until): (OrganizationId, OffsetDateTime),
    ) -> Result<()> {
        // One whose time is over and that was not removed yet makes room.
        sqlx::query("DELETE FROM kept_hosts WHERE host = $1")
            .bind(host)
            .execute(self.connection())
            .await?;
        sqlx::query("INSERT INTO kept_hosts (host, kept_for, expires_at) VALUES ($1, $2, $3)")
            .bind(host)
            .bind(organization.as_uuid())
            .bind(until)
            .execute(self.connection())
            .await?;
        Ok(())
    }

    async fn front_session(&mut self, hash: &[u8; 32]) -> Result<Option<PgRow>> {
        let row = sqlx::query(
            "SELECT person_id, app_id, app_session_id, host, created_at, expires_at
            FROM front_sessions WHERE cookie_hash = $1",
        )
        .bind(hash.as_slice())
        .fetch_optional(self.connection())
        .await?;
        Ok(row)
    }
}

fn guarded(row: &PgRow) -> Result<Guarded, sqlx::Error> {
    let key: Vec<u8> = row.try_get("proxy_key_hash")?;
    let key = <[u8; 32]>::try_from(key);
    Ok(Guarded {
        app: AppId::from_uuid(row.try_get("app_id")?),
        owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
        client_id: row.try_get("client_id")?,
        host: row.try_get("host")?,
        proxy_key: key.map_err(|_| sqlx::Error::Decode("a hash of another length".into()))?,
        proxy_networks: row.try_get("proxy_networks")?,
        refuse_sent_headers: row.try_get("refuse_sent_headers")?,
        host_since: row.try_get("host_since")?,
    })
}

impl Tx<AsPerson> {
    /// `owner` is the organization that the app belongs to that was asked for.
    async fn front_session(
        &mut self,
        row: &PgRow,
        person: PersonId,
        owner: OrganizationId,
    ) -> Result<FrontSession> {
        // Which address an app is told depends on through which organization they signed in to it.
        let app_session = AppSessionId::from_uuid(row.try_get("app_session_id")?);
        let through: Option<Uuid> = sqlx::query_scalar(
            "SELECT organization_id FROM app_sessions WHERE person_id = $1 AND id = $2",
        )
        .bind(person.as_uuid())
        .bind(app_session.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let through = through.map(OrganizationId::from_uuid);
        Ok(FrontSession {
            person,
            app: AppId::from_uuid(row.try_get("app_id")?),
            app_session,
            host: row.try_get("host")?,
            created_at: row.try_get("created_at")?,
            expires_at: row.try_get("expires_at")?,
            profile: self.profile(owner, through).await?,
        })
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, app) = (walk.store, walk.by, Ref::Id(walk.side.app));
    let now = OffsetDateTime::now_utc();
    let done = store.new_proxy_key(by, &app, None, [5; 32]).await;
    walk.did("new_proxy_key", done).await;
    let change = FrontCheckChange {
        proxy_networks: Some(vec!["192.0.2.0/24".to_owned()]),
        ..FrontCheckChange::default()
    };
    let done = store.change_front_check(by, &app, None, &change).await;
    walk.did("change_front_check proxy_networks", done).await;
    let change = FrontCheckChange {
        host: Some("other.example.com".to_owned()),
        ..FrontCheckChange::default()
    };
    let done = store.change_front_check(by, &app, None, &change).await;
    walk.did("change_front_check host", done).await;
    let done = store.end_front_check(by, &app, None).await;
    walk.did("end_front_check", done).await;
    let new = tests::behind("notes.example.com");
    let done = store.add_front_check(by, &app, None, &new, None, now).await;
    walk.did("add_front_check", done).await;
    let done = store.free_host(by, "notes.example.com", None).await;
    walk.did("free_host", done).await;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use hallkeep_core::{
        AppChange, Connections, Management, Proven, Reason, SecondStep, Sessions, SignedInBy,
        StillThere, decide_while_there,
    };
    use sqlx::Executor;
    use time::Duration;

    use super::*;
    use crate::setup;
    use crate::testing::{Fixture, Member, Side, all_turns, end_membership};

    const COOKIE: [u8; 32] = [7; 32];

    pub(super) fn behind(host: &str) -> NewFrontCheck {
        NewFrontCheck {
            host: host.to_owned(),
            proxy_key: [4; 32],
            proxy_networks: Vec::new(),
            refuse_sent_headers: true,
        }
    }

    /// Puts a front check at `host` in the place of the fixture's.
    async fn put(fixture: &Fixture, side: &Side, host: &str) -> Result<FrontCheck> {
        let (store, app) = (&fixture.store, Ref::Id(side.app));
        let by = Acting::operator(side.organization);
        store.end_front_check(&by, &app, None).await.unwrap();
        let (new, now) = (behind(host), OffsetDateTime::now_utc());
        let made = store.add_front_check(&by, &app, None, &new, None, now);
        Ok(made.await?.into_inner())
    }

    fn cookie<'a>(side: &Side, member: &Member, host: &'a str) -> NewFrontSession<'a> {
        NewFrontSession {
            person: member.person,
            organization: side.organization,
            app: side.app,
            app_session: member.app_session,
            host,
            cookie_hash: COOKIE,
            expires_at: OffsetDateTime::now_utc() + Duration::HOUR,
        }
    }

    /// Where people may be sent after signing in: what is in the app's list, what is shown beside it, and
    /// what counts when someone signs in.
    async fn redirects(
        fixture: &Fixture,
        side: &Side,
    ) -> (Vec<String>, Option<String>, Vec<String>) {
        let by = Acting::operator(side.organization);
        let app = fixture.store.app(&by, &Ref::Id(side.app)).await.unwrap();
        let connected = fixture.store.connected_app(&app.oidc.client_id).await;
        let connected = connected.unwrap().unwrap();
        let oidc = app.oidc;
        (
            oidc.redirect_addresses,
            oidc.front_check_address,
            connected.redirect_addresses,
        )
    }

    /// Counts what is written from now on to say that someone is there, by [`written`].
    async fn count_writes(fixture: &Fixture) {
        let sql = "CREATE TABLE public.written (what text);
            CREATE FUNCTION public.count_one() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER
                AS 'BEGIN INSERT INTO public.written VALUES (TG_TABLE_NAME); RETURN NULL; END';
            CREATE TRIGGER counted AFTER UPDATE ON sessions
                FOR EACH ROW EXECUTE FUNCTION public.count_one();
            CREATE TRIGGER counted AFTER INSERT OR UPDATE ON session_presence
                FOR EACH ROW EXECUTE FUNCTION public.count_one()";
        fixture.database.run(sql).await;
    }

    async fn written(fixture: &Fixture) -> String {
        let all = "SELECT coalesce(string_agg(what, ' '), '') FROM public.written";
        fixture.database.value(all).await
    }

    async fn set_rules(fixture: &Fixture, side: &Side, rules: &str) {
        let of = side.organization;
        let sql = format!("UPDATE organizations SET rules = '{rules}' WHERE id = '{of}'");
        fixture.database.run(sql).await;
    }

    /// Someone who belongs to both organizations asks for the app of this one, as a front check does it.
    async fn asks(fixture: &Fixture, side: &Side, at: OffsetDateTime) -> bool {
        let (store, app_session) = (&fixture.store, side.shared.app_session);
        let decided = decide_while_there(store, fixture.shared, app_session, at).await;
        match decided.unwrap() {
            Ok(StillThere { granted, last_seen }) => {
                if let Some(last_seen) = last_seen {
                    store.note_there(&granted, last_seen, at).await.unwrap();
                }
                true
            }
            Err(refused) => {
                assert!(matches!(refused.reason, Reason::ProofMissing(_)));
                false
            }
        }
    }

    fn every_ten_minutes(from: OffsetDateTime, hours: i64) -> impl Iterator<Item = OffsetDateTime> {
        (1..=6 * hours).map(move |ten| from + Duration::minutes(10 * ten))
    }

    /// Someone at work in an app proves something more at Hallkeep, where they were not seen all the time.
    /// What the organization saw of them goes with them, and to no other. Refusal R22: what its limit had
    /// ended is not brought back by that.
    #[tokio::test]
    async fn proving_something_more_makes_nobody_seem_to_have_been_away() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (person, start) = (fixture.shared, OffsetDateTime::now_utc());
        let one_step =
            r#"{"methods":["passkey","password"],"second_step":false,"idle_minutes":15}"#;
        let two_steps = one_step.replace("false", "true");
        for side in [a, b] {
            set_rules(&fixture, side, one_step).await;
        }
        let totp = Proven::SecondStep(SecondStep::Totp);
        let password = Proven::SignIn(SignedInBy::Password);
        // They signed in with their password.
        let session = fixture.shared_session.as_uuid();
        let sql = format!(
            "UPDATE session_proofs SET method = 'password'
            WHERE session_id = '{session}' AND method = 'passkey'"
        );
        fixture.database.run(sql).await;

        assert!(asks(&fixture, a, start).await && asks(&fixture, b, start).await);
        for at in every_ten_minutes(start, 5) {
            assert!(asks(&fixture, a, at).await);
        }
        // The organization begins to ask for a second step, and that is all they are asked for.
        let now = start + Duration::hours(5) + Duration::MINUTE;
        set_rules(&fixture, a, &two_steps).await;
        assert!(!asks(&fixture, a, now).await);
        let mut session = fixture.shared_session;
        for cookie in [[1; 32], [2; 32]] {
            let new = store.step_up(person, session, totp, cookie, now).await;
            session = new.unwrap().unwrap();
            assert!(asks(&fixture, a, now).await);
            assert!(!asks(&fixture, b, now).await);
        }

        // The other one saw nothing of all that, and takes their password again.
        let new = store.step_up(person, session, password, [3; 32], now).await;
        let mut session = new.unwrap().unwrap();
        assert!(asks(&fixture, a, now).await && asks(&fixture, b, now).await);

        // Away for too long as far as one of them is concerned, and then a second step alone, as often as
        // they like.
        set_rules(&fixture, b, &one_step.replace("15", "120")).await;
        for at in every_ten_minutes(now, 1) {
            assert!(asks(&fixture, a, at).await);
        }
        let now = now + Duration::minutes(80);
        for cookie in [[4; 32], [5; 32]] {
            assert!(!asks(&fixture, a, now).await);
            let new = store.step_up(person, session, totp, cookie, now).await;
            session = new.unwrap().unwrap();
        }
        assert!(!asks(&fixture, a, now).await && asks(&fixture, b, now).await);
        let new = store.step_up(person, session, password, [6; 32], now).await;
        new.unwrap().unwrap();
        assert!(asks(&fixture, a, now).await && asks(&fixture, b, now).await);
    }

    /// Refusal R22: the first time that an organization sees someone in its app, what is noted there says
    /// how long they had been away before, or a limit that is made shorter afterwards would not find it.
    #[tokio::test]
    async fn the_first_note_in_an_organization_knows_how_long_someone_was_away_before() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let start = OffsetDateTime::now_utc();
        let minutes = |minutes| start + Duration::minutes(minutes);
        fixture.database.run("DELETE FROM session_presence").await;
        let totp = Proven::SecondStep(SecondStep::Totp);
        let session = fixture.shared_session;
        let new = store.step_up(fixture.shared, session, totp, [1; 32], start);
        new.await.unwrap().unwrap();
        // Away for 40 minutes, which this organization did not see.
        assert!(store.session([1; 32], minutes(40)).await.unwrap().is_some());
        assert!(asks(&fixture, a, minutes(42)).await);
        let noted = "SELECT count(*) FROM session_presence";
        assert_eq!(fixture.database.value(noted).await, "1");
        set_rules(&fixture, a, r#"{"idle_minutes":41}"#).await;
        assert!(asks(&fixture, a, minutes(42)).await);
        set_rules(&fixture, a, r#"{"idle_minutes":40}"#).await;
        assert!(!asks(&fixture, a, minutes(42)).await);
    }

    /// Whoever never stops asking waits for their own notes, and has none of the few places meanwhile.
    #[tokio::test]
    async fn nobody_waits_for_the_notes_of_someone_who_floods() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let now = OffsetDateTime::now_utc() + Duration::minutes(5);
        let there = async |person, app_session| {
            let there = decide_while_there(store, person, app_session, now).await;
            let StillThere { granted, last_seen } = there.unwrap().unwrap();
            (granted, last_seen.unwrap())
        };
        let hasty = store.with_patience(std::time::Duration::from_millis(50));
        let mut lines = Vec::new();
        let mut floods = tokio::task::JoinSet::new();
        for flooding in [&a.member, &a.admin] {
            let (granted, last_seen) = there(flooding.person, flooding.app_session).await;
            // Their line is full, and none of these ends before the test says so.
            let one_more = async || hasty.for_person(flooding.person, Caller::Unknown).await;
            lines.push(all_turns(one_more).await);
            let store = store.clone();
            floods.spawn(async move { store.note_there(&granted, last_seen, now).await });
        }
        assert_eq!(floods.len(), setup::NOTING);
        // They are asked for before this one.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let (granted, last_seen) = there(fixture.shared, a.shared.app_session).await;
        let noted = store.note_there(&granted, last_seen, now);
        let in_time = tokio::time::timeout(std::time::Duration::from_secs(2), noted).await;
        in_time.unwrap().unwrap();
        assert_eq!(floods.try_join_next().map(drop), None);
        drop(lines);
        for noted in floods.join_all().await {
            noted.unwrap();
        }
    }

    /// Refusal R22. Someone belongs to a strict organization and to a patient one, and works in an app of
    /// each. What one sees of them says nothing to the other, or it could suspend the other's rules.
    #[tokio::test]
    async fn work_in_one_organizations_app_keeps_nobody_signed_in_at_a_stricter_one() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        set_rules(&fixture, a, r#"{"methods":["passkey"],"idle_minutes":15}"#).await;
        let rules = r#"{"methods":["passkey","email_code"],"idle_minutes":1440}"#;
        set_rules(&fixture, b, rules).await;
        let (person, start) = (fixture.shared, OffsetDateTime::now_utc());
        let asks = async |side: &Side, at| asks(&fixture, side, at).await;
        let proves = async |session, by, cookie, at| {
            let proven = Proven::SignIn(by);
            let new = store.step_up(person, session, proven, cookie, at).await;
            new.unwrap().unwrap()
        };

        // The strict one's app is asked first, and then only the other's, for five hours.
        assert!(asks(a, start).await && asks(b, start).await);
        for at in every_ten_minutes(start, 5) {
            assert!(asks(b, at).await);
        }
        let now = start + Duration::hours(5);
        assert!(!asks(a, now).await);

        // Whoever works in both stays in both, and so does whoever is at Hallkeep itself.
        let session = fixture.shared_session;
        let session = proves(session, SignedInBy::Passkey, [1; 32], now).await;
        for at in every_ten_minutes(now, 1) {
            assert!(asks(a, at).await && asks(b, at).await);
        }
        let now = now + Duration::HOUR;
        for at in every_ten_minutes(now, 1) {
            assert!(store.session([1; 32], at).await.unwrap().is_some());
        }
        let now = now + Duration::HOUR;
        assert!(asks(a, now).await && asks(b, now).await);
        // At work in the strict one's alone, they are signed in at Hallkeep too, and stay so there.
        for at in every_ten_minutes(now, 1) {
            assert!(asks(a, at).await);
        }
        let now = now + Duration::HOUR;
        assert!(store.session([1; 32], now).await.unwrap().is_some());
        assert!(asks(a, now + Duration::minutes(10)).await);

        // They go to lunch. That they are back at Hallkeep, or in the other's app, hides it from nobody.
        let back = now + Duration::minutes(90);
        assert!(store.session([1; 32], back).await.unwrap().is_some());
        assert!(asks(b, back).await);
        for at in [back, back + Duration::MINUTE] {
            assert!(!asks(a, at).await);
        }

        // Signing in as only the patient one accepts brings back nothing at the strict one, though the
        // sign-in to its app goes with the new session from then on.
        let session = proves(session, SignedInBy::EmailCode, [2; 32], back).await;
        assert!(asks(b, back).await);
        assert!(!asks(a, back).await);
        let session = proves(session, SignedInBy::Passkey, [3; 32], back).await;
        assert!(asks(a, back).await);

        store.end_session(person, session, back).await.unwrap();
        assert!(!asks(a, back).await && !asks(b, back).await);
    }

    /// Whoever is refused is not there: only what was granted can be noted, and that is nothing here.
    #[tokio::test]
    async fn of_all_that_saw_the_same_one_notes_that_someone_is_there_and_none_waits() {
        let fixture = Fixture::create().await;
        let (store, member) = (&fixture.store, &fixture.a.member);
        let (person, session) = (member.person, member.session.as_uuid());
        let start = OffsetDateTime::now_utc();
        fixture.database.run("DELETE FROM session_presence").await;
        count_writes(&fixture).await;
        let other = Store::open(&fixture.database.url()).await.unwrap();
        // The first time makes the row, and after that it is changed.
        for (minutes, idle, before) in [(5, 5, ""), (8, 5, "session_presence ")] {
            let now = start + Duration::minutes(minutes);
            let there = decide_while_there(store, person, member.app_session, now).await;
            let StillThere { granted, last_seen } = there.unwrap().unwrap();
            let (granted, last_seen) = (Arc::new(granted), last_seen.unwrap());

            // A change that the same person is making holds the session.
            let mut change = fixture.database.superuser().await;
            let hold = format!("BEGIN; SELECT FROM sessions WHERE id = '{session}' FOR UPDATE");
            change.execute(sqlx::AssertSqlSafe(hold)).await.unwrap();
            let noted = store.note_there(&granted, last_seen, now);
            let in_time = tokio::time::timeout(std::time::Duration::from_secs(5), noted).await;
            in_time.unwrap().unwrap();
            change.execute("ROLLBACK").await.unwrap();
            assert_eq!(written(&fixture).await, before.trim_end());

            // Over two copies of the program.
            let mut all = tokio::task::JoinSet::new();
            for at in 0..100 {
                let store = if at % 2 == 0 { store } else { &other };
                let (store, granted) = (store.clone(), granted.clone());
                all.spawn(async move { store.note_there(&granted, last_seen, now).await });
            }
            for noted in all.join_all().await {
                noted.unwrap();
            }
            let once_more = format!("{before}session_presence");
            assert_eq!(written(&fixture).await, once_more);
            let sql = format!(
                "SELECT idle_seconds / 60 || ' ' || round(extract(epoch FROM last_seen_at - now()) / 60)
                FROM session_presence WHERE session_id = '{session}'"
            );
            let noted = fixture.database.value(sql).await;
            assert_eq!(noted, format!("{idle} {minutes}"));
        }

        // Nor is it noted where they do not belong any more, and that is no fault.
        let now = start + Duration::minutes(20);
        let there = decide_while_there(store, person, member.app_session, now).await;
        let StillThere { granted, last_seen } = there.unwrap().unwrap();
        let by = Acting::operator(fixture.a.organization);
        let ended = end_membership(store, &by, member.membership).await;
        ended.unwrap();
        let before = "SELECT max(last_seen_at) FROM session_presence";
        let before = (before, fixture.database.value(before).await);
        let noted = store.note_there(&granted, last_seen.unwrap(), now).await;
        noted.unwrap();
        assert_eq!(fixture.database.value(before.0).await, before.1);
    }

    /// Refusal R16: what a cookie stands for is told as it was made, and nothing of it is good once the
    /// session it came from is over, or the front check it was made for.
    #[tokio::test]
    async fn a_cookie_is_good_for_what_it_was_made_for_and_as_long_as_that() {
        const HOST: &str = "wiki.example.com";
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let now = OffsetDateTime::now_utc();
        put(&fixture, a, HOST).await.unwrap();
        put(&fixture, b, "notes.example.com").await.unwrap();
        let find = async |host: &str, hash| store.guarded(host, Some(hash)).await.unwrap();
        assert!(find("other.example.com", COOKIE).await.is_none());
        let (guarded, none) = find(HOST, COOKIE).await.unwrap();
        assert_eq!((guarded.app, guarded.owner), (a.app, a.organization));
        assert_eq!(guarded.proxy_key, [4; 32]);
        assert_eq!(none, None);
        assert!(
            store
                .guarded(HOST, None)
                .await
                .unwrap()
                .unwrap()
                .1
                .is_none()
        );

        let new = cookie(a, &a.member, HOST);
        store.start_front_session(&new).await.unwrap();
        let (guarded, session) = find(HOST, COOKIE).await.unwrap();
        let session = session.unwrap();
        assert!(session.is_for(&guarded, now));
        assert_eq!(session.person, a.member.person);
        assert_eq!(session.app_session, a.member.app_session);
        // What the organization shows of them, and only once it is known to be theirs.
        assert_eq!(session.profile.address, None);
        let shown = "UPDATE person_emails SET address = 'member@example.com'
            WHERE address = 'member-a@example.com'";
        fixture.database.run(shown).await;
        let (_, session) = find(HOST, COOKIE).await.unwrap();
        let told = session.unwrap().profile.address;
        assert_eq!(told.as_deref(), Some("member@example.com"));
        let (other, session) = find("notes.example.com", COOKIE).await.unwrap();
        assert!(!session.unwrap().is_for(&other, now));

        // One that was made for the front check before.
        put(&fixture, a, HOST).await.unwrap();
        let (again, session) = find(HOST, COOKIE).await.unwrap();
        assert!(!session.unwrap().is_for(&again, now));

        // One from before the app was elsewhere for a while.
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        let new = NewFrontSession {
            cookie_hash: [6; 32],
            ..new
        };
        assert_eq!(store.start_front_session(&new).await, Ok(true));
        let is_good = async || {
            let (guarded, session) = find(HOST, [6; 32]).await.unwrap();
            session.unwrap().is_for(&guarded, now)
        };
        let to = async |host: Option<&str>, networks| {
            let change = FrontCheckChange {
                host: host.map(str::to_owned),
                proxy_networks: networks,
                ..FrontCheckChange::default()
            };
            let done = store.change_front_check(&by, &app, None, &change).await;
            done.unwrap();
        };
        to(Some(HOST), Some(vec!["192.0.2.0/24".to_owned()])).await;
        assert!(is_good().await);
        to(Some("docs.example.com"), None).await;
        to(Some(HOST), None).await;
        assert!(!is_good().await);

        let hash = [8; 32];
        let new = NewFrontSession {
            cookie_hash: hash,
            ..new
        };
        store.start_front_session(&new).await.unwrap();
        // The cookie itself does not say it: that is judged with the rest, at each request.
        let signed_in = async || {
            let (guarded, session) = find(HOST, hash).await.unwrap();
            let session = session.unwrap();
            assert!(session.is_for(&guarded, OffsetDateTime::now_utc()));
            let now = OffsetDateTime::now_utc();
            let decided = decide_while_there(store, session.person, session.app_session, now).await;
            decided.unwrap().is_ok()
        };
        assert!(signed_in().await);
        // Proving something more puts another session in the place of the one.
        let step = hallkeep_core::Proven::SecondStep(hallkeep_core::SecondStep::Totp);
        let (person, session) = (a.member.person, a.member.session);
        let stepped = store.step_up(person, session, step, [9; 32], now).await;
        let stepped = stepped.unwrap().unwrap();
        assert!(signed_in().await);
        store.end_session(person, stepped, now).await.unwrap();
        assert!(!signed_in().await);
    }

    #[tokio::test]
    async fn a_cookie_is_made_only_for_a_sign_in_of_ones_own_that_is_open() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let new = cookie(a, &a.member, "wiki.example.com");
        let of_another = [
            NewFrontSession {
                person: a.admin.person,
                ..new
            },
            NewFrontSession { app: b.app, ..new },
            NewFrontSession {
                organization: b.organization,
                ..new
            },
            NewFrontSession {
                app_session: a.admin.app_session,
                ..new
            },
        ];
        for other in of_another {
            assert_eq!(store.start_front_session(&other).await, Ok(false));
        }
        let by = Acting::operator(a.organization);
        end_membership(store, &by, a.member.membership)
            .await
            .unwrap();
        assert_eq!(store.start_front_session(&new).await, Ok(false));
        let count = "SELECT count(*) FROM front_sessions WHERE host = 'wiki.example.com'
            AND expires_at < now() + interval '2 hours'";
        assert_eq!(fixture.database.value(count).await, "0");
    }

    /// Refusal R15: an organization cannot be kept from its own host by whoever was there first.
    #[tokio::test]
    async fn a_host_that_is_freed_is_taken_from_the_one_that_had_it_and_from_nobody_else() {
        const HOST: &str = "wiki.example.com";
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        put(&fixture, a, HOST).await.unwrap();
        let notes = put(&fixture, b, "notes.example.com").await.unwrap();
        let has = |side: &Side, kept_until| HostHolder {
            organization: side.organization,
            kept_until,
        };
        assert_eq!(store.who_has_host(HOST).await, Ok(Some(has(a, None))));
        assert_eq!(store.who_has_host("docs.example.com").await, Ok(None));

        // The walls hold for whoever is at the machine too: it is done in the one organization.
        let [by, other] = [a, b].map(|side| Acting::operator(side.organization));
        assert_eq!(store.free_host(&other, HOST, None).await, Ok(None));
        assert_eq!(store.who_has_host(HOST).await, Ok(Some(has(a, None))));

        // They are ending it themselves at the same moment.
        let app = Ref::Id(a.app);
        for _ in 0..10 {
            let (ended, freed) = tokio::join!(
                store.end_front_check(&by, &app, None),
                store.free_host(&by, HOST, None)
            );
            let once = u8::from(ended.is_ok()) + u8::from(freed.unwrap().is_some());
            assert_eq!(once, 1);
            let (new, now) = (behind(HOST), OffsetDateTime::now_utc());
            let again = store.add_front_check(&by, &app, None, &new, None, now);
            again.await.unwrap();
        }
        let freed = store.free_host(&by, HOST, None).await.unwrap().unwrap();
        assert_eq!((freed.app.id, freed.host.as_str()), (a.app, HOST));
        assert_eq!(store.free_host(&by, HOST, None).await, Ok(None));
        assert_eq!(store.who_has_host(HOST).await, Ok(None));
        let left = store.front_check(&other, &Ref::Id(b.app)).await;
        assert_eq!(left, Ok(notes));
        let log = format!(
            "SELECT actor || ' ' || (details ->> 'host') || ' ' || (organization_id = '{}')
            FROM audit_log WHERE kind = 'host_freed' ORDER BY id DESC LIMIT 1",
            a.organization
        );
        assert_eq!(
            fixture.database.value(log).await,
            format!("operator {HOST} true")
        );
        assert!(put(&fixture, b, HOST).await.is_ok());
    }

    /// The app that had the host is not at it any more by the time it is held, and its front check stays.
    #[tokio::test]
    async fn an_app_that_moves_while_its_host_is_freed_keeps_its_front_check() {
        const HOST: &str = "wiki.example.com";
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        put(&fixture, a, HOST).await.unwrap();
        let by = Acting::operator(a.organization);
        // Nobody else sees that it moved until this is saved, and it holds the app.
        let mut moves = fixture.database.superuser().await;
        let sql = format!(
            "BEGIN; UPDATE apps SET version = version + 1 WHERE id = '{0}';
            UPDATE front_checks SET host = 'docs.example.com' WHERE app_id = '{0}'",
            a.app
        );
        moves.execute(sqlx::AssertSqlSafe(sql)).await.unwrap();
        let saved = async {
            fixture.database.until_one_waits().await;
            moves.execute("COMMIT").await.unwrap();
        };
        let (freed, ()) = tokio::join!(store.free_host(&by, HOST, None), saved);
        assert_eq!(freed, Ok(None));
        let left = store.front_check(&by, &Ref::Id(a.app)).await.unwrap();
        assert_eq!(left.host, "docs.example.com");
        let log = "SELECT count(*) FROM audit_log WHERE kind = 'host_freed'";
        assert_eq!(fixture.database.value(log).await, "0");
    }

    /// Refusal R15: whoever loses a host does not take it straight back from the one it was freed for, also
    /// with a script that never stops trying, and is told nothing.
    #[tokio::test]
    async fn a_host_that_is_kept_for_an_organization_is_taken_by_no_other() {
        const HOST: &str = "wiki.example.com";
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        put(&fixture, a, HOST).await.unwrap();
        put(&fixture, b, "notes.example.com").await.unwrap();
        let [ours, theirs] = [a, b].map(|side| Acting::operator(side.organization));
        let [app_a, app_b] = [a, b].map(|side| Ref::Id(side.app));
        let taken: Result<FrontCheck> = Err(FrontCheckFailure::HostTaken.into());
        // Postgres keeps no nanoseconds.
        let until = OffsetDateTime::now_utc().replace_nanosecond(0).unwrap() + Duration::days(7);
        let add = async |by: &Acting, app: &Ref<AppId>| {
            let (new, now) = (behind(HOST), OffsetDateTime::now_utc());
            let made = store.add_front_check(by, app, None, &new, None, now);
            made.await.map(Made::into_inner)
        };
        let moves = async |by: &Acting, app: &Ref<AppId>| {
            let change = FrontCheckChange {
                host: Some(HOST.to_owned()),
                ..FrontCheckChange::default()
            };
            store.change_front_check(by, app, None, &change).await
        };

        // It is freed and kept in one, whoever tries at that moment.
        for _ in 0..10 {
            let done = std::sync::atomic::AtomicBool::new(false);
            let tries = async {
                let mut after = 0;
                while after < 3 {
                    after += u8::from(done.load(std::sync::atomic::Ordering::Relaxed));
                    let again = add(&ours, &app_a).await;
                    let there = Err(FrontCheckFailure::AlreadyThere.into());
                    assert!([&taken, &there].contains(&&again), "{again:?}");
                }
            };
            let frees = async {
                let keep = Some((b.organization, until));
                let freed = store.free_host(&ours, HOST, keep).await;
                assert!(freed.unwrap().is_some());
                done.store(true, std::sync::atomic::Ordering::Relaxed);
            };
            tokio::join!(tries, frees);
            let kept = HostHolder {
                organization: b.organization,
                kept_until: Some(until),
            };
            assert_eq!(store.who_has_host(HOST).await, Ok(Some(kept)));
            // For nobody, and the one that had it has it again.
            assert_eq!(store.keep_host(HOST, a.organization, None).await, Ok(false));
            assert_eq!(store.keep_host(HOST, b.organization, None).await, Ok(true));
            assert_eq!(store.who_has_host(HOST).await, Ok(None));
            add(&ours, &app_a).await.unwrap();
        }

        // Nor by moving an app there.
        let keep = Some((b.organization, until));
        store.free_host(&ours, HOST, keep).await.unwrap().unwrap();
        let new = NewFrontCheck {
            host: "docs.example.com".to_owned(),
            ..behind(HOST)
        };
        let now = OffsetDateTime::now_utc();
        let elsewhere = store.add_front_check(&ours, &app_a, None, &new, None, now);
        elsewhere.await.unwrap();
        assert_eq!(moves(&ours, &app_a).await, taken);
        assert_eq!(moves(&theirs, &app_b).await.unwrap().host, HOST);
        // Once they have had it, it is kept no longer.
        let kept = "SELECT count(*) FROM kept_hosts WHERE host = 'wiki.example.com'";
        assert_eq!(fixture.database.value(kept).await, "0");
        store.end_front_check(&theirs, &app_b, None).await.unwrap();
        assert_eq!(moves(&ours, &app_a).await.unwrap().host, HOST);

        // Nobody came for it in time.
        store.free_host(&ours, HOST, keep).await.unwrap().unwrap();
        assert_eq!(add(&ours, &app_a).await, taken);
        assert_eq!(store.remove_expired().await, Ok(0));
        let over = "UPDATE kept_hosts SET expires_at = now() - interval '1 second'
            WHERE host = 'wiki.example.com'";
        fixture.database.run(over).await;
        assert_eq!(store.who_has_host(HOST).await, Ok(None));
        add(&ours, &app_a).await.unwrap();
        assert_eq!(store.remove_expired().await, Ok(1));
        assert_eq!(fixture.database.value(kept).await, "0");
    }

    #[tokio::test]
    async fn a_host_has_one_app_and_people_come_back_to_where_it_is_now() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        let now = OffsetDateTime::now_utc();
        let failed = |why: FrontCheckFailure| Error::from(why);
        put(&fixture, a, "wiki.example.com").await.unwrap();
        let first = || "https://wiki.example.com/callback".to_owned();
        let sent_to = async |back: Option<&str>| {
            let back = back.map(str::to_owned);
            let all = [first()].into_iter().chain(back.clone()).collect();
            assert_eq!(redirects(&fixture, a).await, (vec![first()], back, all));
        };
        sent_to(Some("https://wiki.example.com/_hallkeep/back")).await;
        // Another list takes nothing from the front check, not even an empty one.
        let with = |list| AppChange {
            redirect_addresses: Some(list),
            ..AppChange::default()
        };
        let empty = store.change_app(&by, &app, None, &with(vec![]), now).await;
        let made = empty.unwrap();
        let (list, back, all) = redirects(&fixture, a).await;
        assert_eq!((list.len(), all), (0, vec![back.unwrap()]));
        store
            .change_app(&by, &app, None, &with(vec![first()]), now)
            .await
            .unwrap();
        // Only what is in the list says on which origins the app's own pages ask.
        for (origin, is) in [
            ("https://wiki.example.com", true),
            ("https://notes.example.com", false),
        ] {
            put(&fixture, b, "notes.example.com").await.unwrap();
            assert_eq!(store.is_origin_of_an_app(origin).await, Ok(is));
        }

        let taken = put(&fixture, b, "wiki.example.com").await;
        assert_eq!(taken, Err(failed(FrontCheckFailure::HostTaken)));
        let new = behind("notes.example.com");
        let twice = store
            .add_front_check(&by, &app, None, &new, None, now)
            .await;
        assert_eq!(twice, Err(failed(FrontCheckFailure::AlreadyThere)));
        let old = store.end_front_check(&by, &app, Some(made.version)).await;
        let is = Failure::VersionOld(made.version + 1);
        assert_eq!(old, Err(Error::Management(is)));

        let change = FrontCheckChange {
            host: Some("localhost:3000".to_owned()),
            ..FrontCheckChange::default()
        };
        let changed = store.change_front_check(&by, &app, Some(made.version + 1), &change);
        let changed = changed.await.unwrap();
        assert_eq!(changed.version, made.version + 2);
        sent_to(Some("http://localhost:3000/_hallkeep/back")).await;
        store.end_front_check(&by, &app, None).await.unwrap();
        sent_to(None).await;
        let none = store.front_check(&by, &app).await;
        assert_eq!(none, Err(failed(FrontCheckFailure::NotThere)));

        // The database keeps to it as well that a proxy always has a key.
        let sql = "SELECT count(*) FROM information_schema.columns WHERE table_schema = 'hallkeep'
            AND table_name = 'front_checks' AND column_name = 'proxy_key_hash' AND is_nullable = 'NO'";
        assert_eq!(fixture.database.value(sql).await, "1");
    }
}
