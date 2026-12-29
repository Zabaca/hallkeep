//! An organization's outside logins as rows, and the tries of them (ticket 44, part 1). What a login proves of
//! people is in [`crate::sessions`], and who comes in by one in [`crate::outside_people`]. Nothing here leads there.

use hallkeep_core::{
    Acting, AgentId, BEGUN_LASTS, BegunTry, Event, Failure, LetsIn, MOST_OUTSIDE_LOGINS, Made,
    Named, NewOutsideLogin, NotAllowed, Once, OnlyIf, OutsideKind, OutsideLoginChange,
    OutsideLoginFailure, OutsideLoginId, OutsideLoginSettings, OutsideLoginToTry, OutsideLogins,
    Permission, Role, SealedOutsideSecret, Through, WAITING_OF_A_PERSON, WhoCameBy,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::error::{Error, Result};
use crate::organization::expected;
use crate::scope::{InOrganization, System, Tx};
use crate::tokens::Ended;
use crate::tries;

/// To set one up, to try it and to be shown its secret's place, which is not to be shown the secret.
const NEEDS: Permission = Permission::ChangeOrganization;

impl From<OutsideLoginFailure> for Error {
    fn from(why: OutsideLoginFailure) -> Self {
        Failure::OutsideLogin(why).into()
    }
}

impl OutsideLogins for Store {
    async fn outside_logins(&self, by: &Acting) -> Result<Vec<OutsideLoginSettings>> {
        self.read(by, |mut tx| async move {
            let rows = sqlx::query(select!("ORDER BY l.id"))
                .bind(tx.organization())
                .fetch_all(tx.connection())
                .await?;
            let logins = rows.iter().map(settings).collect::<Result<_>>()?;
            Ok((tx, logins))
        })
        .await
    }

    async fn add_outside_login(
        &self,
        by: &Acting,
        new: &NewOutsideLogin,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<OutsideLoginSettings>> {
        self.change(by, NEEDS, |mut tx, _| async move {
            if let Some(id) = tx.once(by, once, new.id.as_uuid(), now).await? {
                let made = tx.outside_login(OutsideLoginId::from_uuid(id)).await;
                let gone = Error::from(OutsideLoginFailure::NotThere);
                return match made {
                    Err(why) if why == gone => Err(Failure::OnceGone.into()),
                    made => Ok((tx, Made::Before(made?))),
                };
            }
            let there: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM outside_logins WHERE organization_id = $1",
            )
            .bind(tx.organization())
            .fetch_one(tx.connection())
            .await?;
            if there >= i64::from(MOST_OUTSIDE_LOGINS) {
                return Err(OutsideLoginFailure::TooMany.into());
            }
            let mut login = OutsideLoginSettings::new(new.id, new.kind.clone(), now);
            login.apply(&new.set)?;
            let issuer = match &login.kind {
                OutsideKind::OpenId { issuer } => Some(issuer),
                OutsideKind::Google | OutsideKind::GitHub => None,
            };
            sqlx::query(
                "INSERT INTO outside_logins
                    (id, organization_id, disabled_at, created_at, kind, issuer, title)
                VALUES ($1, $2, $3, $3, $4, $5, $6)",
            )
            .bind(login.id.as_uuid())
            .bind(tx.organization())
            .bind(now)
            .bind(login.kind.as_str())
            .bind(issuer)
            .bind(&login.title)
            .execute(tx.connection())
            .await?;
            tx.save_outside_login(&login, &new.set).await?;
            let event = Event::OutsideLoginAdded {
                login: named(&login),
                set_up: (&login).into(),
            };
            tx.record(by.actor(), &event).await?;
            let login = tx.outside_login(login.id).await?;
            Ok((tx, Made::Now(login)))
        })
        .await
    }

    async fn change_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: Option<i64>,
        change: &OutsideLoginChange,
    ) -> Result<OutsideLoginSettings> {
        self.change(by, NEEDS, |mut tx, own| async move {
            let mut is = tx.outside_login(login).await?;
            expected(version, is.version)?;
            // An agent's waits for an owner's yes.
            let is_person = matches!(by.through(), Through::Session { .. });
            if is.on && change.secret.is_some() && is_person && own.role() != Role::Owner {
                return Err(OutsideLoginFailure::SecretByOwner.into());
            }
            let was = named(&is);
            let changes = is.apply(change)?;
            if changes.is_empty() {
                return Ok((tx, is));
            }
            tx.save_outside_login(&is, change).await?;
            let event = Event::OutsideLoginChanged {
                login: was,
                changes,
                set_up: (&is).into(),
            };
            tx.record(by.actor(), &event).await?;
            let is = tx.outside_login(login).await?;
            Ok((tx, is))
        })
        .await
    }

    async fn remove_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: Option<i64>,
    ) -> Result<()> {
        self.take_away(by, NEEDS, |mut tx, _| async move {
            let was = tx.outside_login(login).await?;
            expected(version, was.version)?;
            if was.on {
                return Err(OutsideLoginFailure::IsOn.into());
            }
            // With it would go by what they are found again (part 4 removes one that was used).
            let let_in = tx
                .who_came_by(login, OffsetDateTime::now_utc())
                .await?
                .counts;
            if let_in.people > 0 || let_in.agents > 0 {
                return Err(OutsideLoginFailure::WasUsed.into());
            }
            sqlx::query("DELETE FROM outside_logins WHERE organization_id = $1 AND id = $2")
                .bind(tx.organization())
                .bind(login.as_uuid())
                .execute(tx.connection())
                .await?;
            let event = Event::OutsideLoginRemoved {
                login: named(&was),
                set_up: (&was).into(),
            };
            tx.record(by.actor(), &event).await?;
            // Nobody comes in by it.
            Ok((tx, (), Ended::no_access()))
        })
        .await
    }

    async fn turn_off_outside_login(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        end: &[AgentId],
        now: OffsetDateTime,
    ) -> Result<OutsideLoginSettings> {
        self.turn_off(by, login, end, now).await
    }

    async fn who_came_by(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        now: OffsetDateTime,
    ) -> Result<WhoCameBy> {
        self.let_in(by, login, now).await
    }

    async fn outside_login_to_try(
        &self,
        by: &Acting,
        login: OutsideLoginId,
    ) -> Result<OutsideLoginToTry> {
        if !by.may(NEEDS) {
            return Err(NotAllowed::Permission.into());
        }
        self.read(by, |mut tx| async move {
            let login = tx.outside_login_to_try(login).await?;
            Ok((tx, login))
        })
        .await
    }

    async fn begin_outside_try(&self, begun: &BegunTry, now: OffsetDateTime) -> Result<()> {
        let share = &tries::person(begun.person);
        self.system(System::SignIn, |mut tx| async move {
            tx.make_room("outside_begun", share, WAITING_OF_A_PERSON, now)
                .await?;
            let mut tx = tx.in_organization(begun.organization).await?;
            sqlx::query(
                "INSERT INTO outside_begun (id, state_hash, what, organization_id, login_id, version,
                    person_id, sealed, share, expires_at)
                VALUES ($1, $2, 'try', $3, $4, $5, $6, $7, $8, $9)",
            )
            .bind(begun.id)
            .bind(begun.state.as_slice())
            .bind(begun.organization.as_uuid())
            .bind(begun.login.as_uuid())
            .bind(begun.version)
            .bind(begun.person.as_uuid())
            .bind(&begun.sealed)
            .bind(share.as_slice())
            .bind(now + BEGUN_LASTS)
            .execute(tx.connection())
            .await?;
            Ok((tx.enter(System::SignIn).await?, ()))
        })
        .await
    }

    async fn outside_login_tried(
        &self,
        by: &Acting,
        login: OutsideLoginId,
        version: i64,
        now: OffsetDateTime,
    ) -> Result<bool> {
        self.change(by, NEEDS, |mut tx, _| async move {
            let title: Option<Called> = sqlx::query_scalar(
                "UPDATE outside_logins SET tried_at = $4
                WHERE organization_id = $1 AND id = $2 AND version = $3 RETURNING title::text",
            )
            .bind(tx.organization())
            .bind(login.as_uuid())
            .bind(version)
            .bind(now)
            .fetch_optional(tx.connection())
            .await?;
            let Some(Called(name)) = title else {
                return Ok((tx, false));
            };
            let login = Named { id: login, name };
            tx.record(by.actor(), &Event::OutsideLoginTried { login })
                .await?;
            Ok((tx, true))
        })
        .await
    }
}

macro_rules! select {
    ($rest:literal) => {
        concat!(
            "SELECT l.id, l.kind, l.issuer, l.client_id, l.only_claim, l.only_is, l.lets_in,
                l.title::text, l.disabled_at IS NULL AS is_on, l.tried_at, l.version, l.created_at,
                EXISTS (SELECT FROM outside_secrets s
                    WHERE s.organization_id = l.organization_id AND s.login_id = l.id) AS has_secret
            FROM outside_logins l WHERE l.organization_id = $1 ",
            $rest
        )
    };
}
use select;

pub(crate) fn named(login: &OutsideLoginSettings) -> Named<OutsideLoginId> {
    Named {
        id: login.id,
        name: login.title.clone(),
    }
}

fn settings(row: &PgRow) -> Result<OutsideLoginSettings> {
    let unknown = || Error::Refused {
        state: "decode".to_owned(),
    };
    let issuer: Option<String> = row.try_get("issuer")?;
    let kind = match (row.try_get("kind")?, issuer) {
        ("open_id", Some(issuer)) => OutsideKind::OpenId { issuer },
        ("google", None) => OutsideKind::Google,
        ("github", None) => OutsideKind::GitHub,
        _ => return Err(unknown()),
    };
    let (claim, is): (Option<String>, Option<String>) =
        (row.try_get("only_claim")?, row.try_get("only_is")?);
    let Called(title) = row.try_get("title")?;
    Ok(OutsideLoginSettings {
        id: OutsideLoginId::from_uuid(row.try_get::<Uuid, _>("id")?),
        kind,
        title,
        client_id: row.try_get("client_id")?,
        has_secret: row.try_get("has_secret")?,
        only: claim.zip(is).map(|(claim, is)| OnlyIf { claim, is }),
        lets_in: LetsIn::from_name(row.try_get("lets_in")?).ok_or_else(unknown)?,
        on: row.try_get("is_on")?,
        tried_at: row.try_get("tried_at")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
    })
}

impl Tx<InOrganization> {
    pub(crate) async fn outside_login(
        &mut self,
        login: OutsideLoginId,
    ) -> Result<OutsideLoginSettings> {
        let row = sqlx::query(select!("AND l.id = $2"))
            .bind(self.organization())
            .bind(login.as_uuid())
            .fetch_optional(self.connection())
            .await?;
        settings(&row.ok_or(OutsideLoginFailure::NotThere)?)
    }

    /// The same with its secret.
    pub(crate) async fn outside_login_to_try(
        &mut self,
        login: OutsideLoginId,
    ) -> Result<OutsideLoginToTry> {
        let settings = self.outside_login(login).await?;
        let secret: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT sealed FROM outside_secrets WHERE organization_id = $1 AND login_id = $2",
        )
        .bind(self.organization())
        .bind(login.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let secret = secret.map(SealedOutsideSecret);
        Ok(OutsideLoginToTry { settings, secret })
    }

    /// Whether it was tried is not written here: the database takes that away with whatever counts.
    async fn save_outside_login(
        &mut self,
        login: &OutsideLoginSettings,
        change: &OutsideLoginChange,
    ) -> Result<()> {
        let only = login.only.as_ref();
        sqlx::query(
            "UPDATE outside_logins SET title = $3, client_id = $4, only_claim = $5, only_is = $6,
                lets_in = $7, version = version + 1
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(login.id.as_uuid())
        .bind(&login.title)
        .bind(&login.client_id)
        .bind(only.map(|only| &only.claim))
        .bind(only.map(|only| &only.is))
        .bind(login.lets_in.as_str())
        .execute(self.connection())
        .await?;
        let Some(SealedOutsideSecret(sealed)) = &change.secret else {
            return Ok(());
        };
        sqlx::query(
            "INSERT INTO outside_secrets (organization_id, login_id, sealed) VALUES ($1, $2, $3)
            ON CONFLICT (organization_id, login_id) DO UPDATE SET sealed = excluded.sealed",
        )
        .bind(self.organization())
        .bind(login.id.as_uuid())
        .bind(sealed)
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, now) = (walk.store, walk.by, OffsetDateTime::now_utc());
    let new = tests::google();
    let done = store.add_outside_login(by, &new, None, now).await;
    walk.did("add_outside_login", done).await;
    let change = OutsideLoginChange {
        title: Some("Work account".to_owned()),
        ..OutsideLoginChange::default()
    };
    let done = store.change_outside_login(by, new.id, None, &change).await;
    walk.did("change_outside_login", done).await;
    let is = store.outside_logins(by).await;
    let version = is.map_or(0, |is| is.last().map_or(0, |login| login.version));
    let done = store.outside_login_tried(by, new.id, version, now).await;
    walk.did("outside_login_tried", done).await;
    // One that is there also when none could be made.
    let there = walk.side.outside.id;
    let done = store.turn_off_outside_login(by, there, &[], now).await;
    walk.did("turn_off", done).await;
    walk.fixture
        .database
        .run("DELETE FROM outside_people")
        .await;
    let done = store.remove_outside_login(by, there, None).await;
    walk.did("remove_outside_login", done).await;
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use hallkeep_core::{BegunOutside, OutsidePeople};

    use super::*;
    use crate::manage::tests::inside;
    use crate::testing::{Fixture, Side};

    pub(super) fn google() -> NewOutsideLogin {
        NewOutsideLogin {
            id: OutsideLoginId::new(),
            kind: OutsideKind::Google,
            set: OutsideLoginChange {
                client_id: Some("hallkeep".to_owned()),
                secret: Some(SealedOutsideSecret(b"sealed".to_vec())),
                ..OutsideLoginChange::default()
            },
        }
    }

    fn begun(side: &Side, login: OutsideLoginId, version: i64, state: u8) -> BegunTry {
        BegunTry {
            id: Uuid::now_v7(),
            state: [state; 32],
            organization: side.organization,
            login,
            version,
            person: side.admin.person,
            sealed: b"sealed".to_vec(),
        }
    }

    fn failed<T>(why: OutsideLoginFailure) -> Result<T> {
        Err(why.into())
    }

    /// A new login is off, and turning one on is nothing that a change can say.
    #[tokio::test]
    async fn a_login_is_made_turned_off_and_stays_so() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let new = google();
        let made = store.add_outside_login(&by, &new, None, now).await;
        let made = made.unwrap().into_inner();
        assert!(made.has_secret && made.tried_at.is_none());
        let state = format!(
            "SELECT concat(disabled_at IS NOT NULL, ' ',
                (SELECT count(*) FROM outside_editions WHERE login_id = l.id))
            FROM outside_logins l WHERE id = '{}'",
            new.id
        );
        assert_eq!(fixture.database.value(state.clone()).await, "t 0");
        let change = OutsideLoginChange {
            title: Some("Work account".to_owned()),
            client_id: Some("another".to_owned()),
            secret: Some(SealedOutsideSecret(b"new".to_vec())),
            only: Some(Some(OnlyIf {
                claim: "hd".to_owned(),
                is: "northwind.example".to_owned(),
            })),
            lets_in: Some(LetsIn::Everybody),
        };
        let changed = store
            .change_outside_login(&by, new.id, Some(made.version), &change)
            .await
            .unwrap();
        assert_eq!(changed.version, made.version + 1);
        assert_eq!(changed.lets_in, LetsIn::Everybody);
        assert!(
            store
                .outside_login_tried(&by, new.id, changed.version, now)
                .await
                .unwrap()
        );
        assert_eq!(fixture.database.value(state).await, "t 0");
        let old = store
            .change_outside_login(&by, new.id, Some(made.version), &change)
            .await;
        assert_eq!(old, Err(Failure::VersionOld(changed.version).into()));
    }

    /// Refusal R60: the word that a login was tried is good for the login as it was tried, and goes with whatever is
    /// changed of it, by whichever way.
    #[tokio::test]
    async fn a_login_that_was_changed_was_not_tried() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let new = google();
        let id = new.id;
        let made = store.add_outside_login(&by, &new, None, now).await;
        made.unwrap();
        let only = Some(OnlyIf {
            claim: "hd".to_owned(),
            is: "northwind.example".to_owned(),
        });
        let none = OutsideLoginChange::default;
        for (change, still) in [
            (
                OutsideLoginChange {
                    title: Some("Work".to_owned()),
                    ..none()
                },
                true,
            ),
            (
                OutsideLoginChange {
                    client_id: Some("b".to_owned()),
                    ..none()
                },
                false,
            ),
            (
                OutsideLoginChange {
                    secret: Some(SealedOutsideSecret(b"new".to_vec())),
                    ..none()
                },
                false,
            ),
            (
                OutsideLoginChange {
                    only: Some(only),
                    ..none()
                },
                false,
            ),
            (
                OutsideLoginChange {
                    lets_in: Some(LetsIn::Everybody),
                    ..none()
                },
                false,
            ),
        ] {
            let version = store
                .outside_logins(&by)
                .await
                .unwrap()
                .pop()
                .unwrap()
                .version;
            assert!(
                store
                    .outside_login_tried(&by, id, version, now)
                    .await
                    .unwrap()
            );
            let is = store
                .change_outside_login(&by, id, None, &change)
                .await
                .unwrap();
            assert_eq!(is.tried_at.is_some(), still, "{change:?}");
            // Whoever set off before the change and comes back after it tried another login.
            let late = store.outside_login_tried(&by, id, version, now).await;
            assert_eq!(late, Ok(false), "{change:?}");
        }
        // The switch by which part 2 turns it on leaves the word standing.
        let version = store
            .outside_logins(&by)
            .await
            .unwrap()
            .pop()
            .unwrap()
            .version;
        store
            .outside_login_tried(&by, id, version, now)
            .await
            .unwrap();
        let switch = format!("UPDATE outside_logins SET disabled_at = NULL WHERE id = '{id}'");
        fixture.database.run(switch).await;
        let tried = format!("SELECT tried_at IS NOT NULL FROM outside_logins WHERE id = '{id}'");
        assert_eq!(fixture.database.value(tried).await, "true");
    }

    /// Refusal R60: fifty who come back with one state at once are one, and after ten minutes nobody is.
    #[tokio::test]
    async fn what_was_begun_counts_once_and_for_ten_minutes() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let (a, by) = (
            &fixture.a,
            inside(&fixture.store, &fixture.a, &fixture.a.admin).await,
        );
        let login = store.add_outside_login(&by, &google(), None, now).await;
        let login = login.unwrap().into_inner();
        let one = begun(a, login.id, login.version, 7);
        store.begin_outside_try(&one, now).await.unwrap();
        assert_eq!(store.take_outside_begun([8; 32], now).await, Ok(None));
        let mut all = tokio::task::JoinSet::new();
        for _ in 0..50 {
            let store = store.clone();
            all.spawn(async move { store.take_outside_begun([7; 32], now).await });
        }
        let came: Vec<_> = all
            .join_all()
            .await
            .into_iter()
            .filter_map(Result::unwrap)
            .collect();
        assert_eq!(came, [BegunOutside::Try(one)]);

        let late = begun(a, login.id, login.version, 9);
        store.begin_outside_try(&late, now).await.unwrap();
        let over = store.take_outside_begun([9; 32], now + BEGUN_LASTS).await;
        assert_eq!(over, Ok(None));
        let just = now + BEGUN_LASTS - Duration::seconds(1);
        assert_eq!(
            store.take_outside_begun([9; 32], just).await,
            Ok(Some(BegunOutside::Try(late)))
        );

        // With the login goes whoever is on the way.
        let gone = begun(a, login.id, login.version, 10);
        store.begin_outside_try(&gone, now).await.unwrap();
        store
            .remove_outside_login(&by, login.id, None)
            .await
            .unwrap();
        assert_eq!(store.take_outside_begun([10; 32], now).await, Ok(None));
    }

    /// Refusal R60: whoever is not an admin of this very organization sets up nothing, tries nothing and is not
    /// told that there is a login.
    #[tokio::test]
    async fn only_an_admin_of_its_own_organization_has_anything_of_a_login() {
        let fixture = Fixture::create().await;
        let (store, now) = (&fixture.store, OffsetDateTime::now_utc());
        let by = inside(store, &fixture.a, &fixture.a.admin).await;
        let new = google();
        let made = store.add_outside_login(&by, &new, None, now).await;
        made.unwrap();

        let elsewhere = inside(store, &fixture.b, &fixture.b.admin).await;
        let there = store.outside_logins(&elsewhere).await.unwrap();
        assert!(there.iter().all(|login| login.id != new.id));
        let not_there = OutsideLoginFailure::NotThere;
        let change = OutsideLoginChange::default();
        let found = store.outside_login_to_try(&elsewhere, new.id).await;
        assert_eq!(found, failed(not_there));
        let changed = store
            .change_outside_login(&elsewhere, new.id, None, &change)
            .await;
        assert_eq!(changed, failed(not_there));
        let removed = store.remove_outside_login(&elsewhere, new.id, None).await;
        assert_eq!(removed, failed(not_there));

        let member = inside(store, &fixture.a, &fixture.a.member).await;
        let refused = NotAllowed::Permission;
        let found = store.outside_login_to_try(&member, new.id).await;
        assert_eq!(found, Err(refused.into()));
        let tried = store.outside_login_tried(&member, new.id, 0, now).await;
        assert_eq!(tried, Err(refused.into()));
        let added = store.add_outside_login(&member, &google(), None, now).await;
        assert_eq!(added, Err(refused.into()));
    }
}
