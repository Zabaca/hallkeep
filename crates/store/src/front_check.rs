//! Front checks and the sessions behind them (ticket 15).

use std::collections::{BTreeSet, HashMap};

use hallkeep_core::{
    Acting, AppId, AppSessionId, Event, Failure, FrontCheck, FrontCheckChange, FrontCheckFailure,
    FrontChecks, FrontSession, Guarded, Made, Mention, NewFrontCheck, NewFrontSession, NotAllowed,
    Once, OrganizationId, Permission, PersonId, Ref, SessionId, back_address, origin_of,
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
use crate::sessions::open_now;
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
        if becomes.host != was.host {
            self.send_back_to(id, Some(&was.host), Some(&becomes.host))
                .await?;
        }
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
        self.send_back_to(id, Some(&was.host), None).await?;
        let event = Event::FrontCheckEnded {
            app: was.app.clone(),
        };
        self.record(by.actor(), &event).await?;
        Ok(was)
    }
}

impl Store {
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

    /// People are sent back to each host from signing in.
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
        sqlx::query(
            "UPDATE oidc_connections c
            SET redirect_addresses = array_append(array_remove(redirect_addresses, address), address)
            FROM unnest($2::uuid[], $3::text[]) AS new (app, address)
            WHERE c.organization_id = $1 AND c.app_id = new.app",
        )
        .bind(self.organization())
        .bind(&apps)
        .bind(each(new, |(_, new)| back_address(&new.host)))
        .execute(self.connection())
        .await?;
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

    /// Lets people be sent back to one host from signing in, and to the other no longer.
    async fn send_back_to(
        &mut self,
        app: AppId,
        was: Option<&str>,
        becomes: Option<&str>,
    ) -> Result<()> {
        let [was, becomes] = [was, becomes].map(|host| host.map(back_address));
        sqlx::query(
            "UPDATE oidc_connections SET redirect_addresses = CASE WHEN $4::text IS NULL
                THEN array_remove(redirect_addresses, $3)
                ELSE array_append(array_remove(array_remove(redirect_addresses, $3), $4), $4) END
            WHERE organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(was)
        .bind(becomes)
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
        let app_session = AppSessionId::from_uuid(row.try_get("app_session_id")?);
        let session: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT session_id FROM app_sessions WHERE person_id = $1 AND id = $2",
        )
        .bind(person.as_uuid())
        .bind(app_session.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        // One that is over is removed after a while.
        let signed_in = match session.flatten() {
            Some(session) => {
                let open = open_now(person, SessionId::from_uuid(session));
                open.fetch_optional(self.connection()).await? == Some(true)
            }
            None => false,
        };
        Ok(FrontSession {
            person,
            app: AppId::from_uuid(row.try_get("app_id")?),
            app_session,
            host: row.try_get("host")?,
            created_at: row.try_get("created_at")?,
            expires_at: row.try_get("expires_at")?,
            signed_in,
            profile: self.profile(owner).await?,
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
}

#[cfg(test)]
mod tests {
    use hallkeep_core::Sessions;
    use time::Duration;

    use super::*;
    use crate::testing::{Fixture, Member, Side, end_membership};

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

    async fn redirects(fixture: &Fixture, side: &Side) -> String {
        let sql = format!(
            "SELECT redirect_addresses FROM oidc_connections WHERE app_id = '{}'",
            side.app
        );
        fixture.database.value(sql).await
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
        assert_eq!(
            session.profile.address.as_deref(),
            Some("member-a@example.com")
        );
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
        let signed_in = async || find(HOST, hash).await.unwrap().1.unwrap().signed_in;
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

    #[tokio::test]
    async fn a_host_has_one_app_and_people_come_back_to_where_it_is_now() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by, app) = (Acting::operator(a.organization), Ref::Id(a.app));
        let now = OffsetDateTime::now_utc();
        let failed = |why: FrontCheckFailure| Error::from(why);
        let made = put(&fixture, a, "wiki.example.com").await.unwrap();
        let back = "https://wiki.example.com/_hallkeep/back";
        let first = "https://wiki.example.com/callback";
        assert_eq!(redirects(&fixture, a).await, format!("{{{first},{back}}}"));

        let taken = put(&fixture, b, "wiki.example.com").await;
        assert_eq!(taken, Err(failed(FrontCheckFailure::HostTaken)));
        let new = behind("notes.example.com");
        let twice = store
            .add_front_check(&by, &app, None, &new, None, now)
            .await;
        assert_eq!(twice, Err(failed(FrontCheckFailure::AlreadyThere)));
        let old = store
            .end_front_check(&by, &app, Some(made.version - 1))
            .await;
        let is = Failure::VersionOld(made.version);
        assert_eq!(old, Err(Error::Management(is)));

        let change = FrontCheckChange {
            host: Some("localhost:3000".to_owned()),
            ..FrontCheckChange::default()
        };
        let changed = store.change_front_check(&by, &app, Some(made.version), &change);
        let changed = changed.await.unwrap();
        assert_eq!(changed.version, made.version + 1);
        assert_eq!(
            redirects(&fixture, a).await,
            format!("{{{first},http://localhost:3000/_hallkeep/back}}")
        );
        store.end_front_check(&by, &app, None).await.unwrap();
        assert_eq!(redirects(&fixture, a).await, format!("{{{first}}}"));
        let none = store.front_check(&by, &app).await;
        assert_eq!(none, Err(failed(FrontCheckFailure::NotThere)));

        // The database keeps to it as well that a proxy always has a key.
        let sql = "SELECT count(*) FROM information_schema.columns WHERE table_schema = 'hallkeep'
            AND table_name = 'front_checks' AND column_name = 'proxy_key_hash' AND is_nullable = 'NO'";
        assert_eq!(fixture.database.value(sql).await, "1");
    }
}
