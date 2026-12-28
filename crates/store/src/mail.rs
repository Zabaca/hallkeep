//! How an organization sends its mail (ticket 13).

use hallkeep_core::{
    Acting, Event, Failure, MailChange, MailFailure, MailSecurity, MailServer, MailSettings,
    Mailing, OWN_SERVER_GONE, OrganizationId, OwnMailServer, Permission, SealedPassword,
};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::Store;
use crate::called::if_name_in;
use crate::error::{Error, Result};
use crate::organization::expected;
use crate::scope::{InOrganization, System, Tx};
use crate::tokens::Ended;

impl From<MailFailure> for Error {
    fn from(failure: MailFailure) -> Self {
        Failure::Mail(failure).into()
    }
}

impl Mailing for Store {
    async fn mail_settings(&self, by: &Acting) -> Result<Option<MailSettings>> {
        self.read(by, |mut tx| async move {
            let settings = tx.mail_settings().await?;
            Ok((tx, settings))
        })
        .await
    }

    async fn change_mail_settings(
        &self,
        by: &Acting,
        version: Option<i64>,
        change: &MailChange,
    ) -> Result<MailSettings> {
        let permission = Permission::ChangeOrganization;
        self.change(by, permission, |mut tx, _| async move {
            let was = tx.mail_settings().await?;
            expected(version, was.as_ref().map_or(0, |was| was.version))?;
            let (becomes, changes) = change.apply(was.as_ref().map(|was| &was.server))?;
            if let (true, Some(was)) = (changes.is_empty(), was) {
                return Ok((tx, was));
            }
            tx.save_mail_server(&becomes, change).await?;
            tx.record(by.actor(), &Event::MailSettingsChanged { changes })
                .await?;
            let is = tx.mail_settings().await?.ok_or(MailFailure::NoSettings)?;
            Ok((tx, is))
        })
        .await
    }

    async fn remove_mail_settings(
        &self,
        by: &Acting,
        version: Option<i64>,
    ) -> Result<MailSettings> {
        let permission = Permission::ChangeOrganization;
        self.take_away(by, permission, |mut tx, _| async move {
            let was = tx.mail_settings().await?.ok_or(MailFailure::NoSettings)?;
            expected(version, was.version)?;
            sqlx::query("DELETE FROM mail_settings WHERE organization_id = $1")
                .bind(tx.organization())
                .execute(tx.connection())
                .await?;
            sqlx::query(
                "UPDATE jobs SET done_at = now(), last_error = $2
                WHERE organization_id = $1 AND kind = 'send_own_mail' AND done_at IS NULL",
            )
            .bind(tx.organization())
            .bind(OWN_SERVER_GONE)
            .execute(tx.connection())
            .await?;
            tx.record(by.actor(), &Event::MailSettingsRemoved).await?;
            Ok((tx, was, Ended::no_access()))
        })
        .await
    }

    async fn mail_server_to_test(&self, by: &Acting) -> Result<OwnMailServer> {
        self.read(by, |mut tx| async move {
            let row = sqlx::query(select_server!("WHERE organization_id = $1"))
                .bind(tx.organization())
                .fetch_optional(tx.connection())
                .await?;
            let row = row.ok_or(MailFailure::NoSettings)?;
            Ok((tx, with_password(&row)?))
        })
        .await
    }

    async fn mail_server_of(&self, organization: OrganizationId) -> Result<Option<OwnMailServer>> {
        self.system(System::Jobs, |mut tx| async move {
            let row = sqlx::query(select_server!("WHERE organization_id = $1"))
                .bind(organization.as_uuid())
                .fetch_optional(tx.connection())
                .await?;
            let server = row.as_ref().map(with_password).transpose()?;
            Ok((tx, server))
        })
        .await
    }
}

macro_rules! select_server {
    ($rest:literal) => {
        concat!(
            "SELECT host, port, security, login, password, sender::text, sender_name::text, version,
                created_at
            FROM mail_settings ",
            $rest
        )
    };
}
use select_server;

fn server(row: &PgRow) -> Result<MailServer> {
    let unknown = || Error::Refused {
        state: "decode".to_owned(),
    };
    let port: i32 = row.try_get("port")?;
    Ok(MailServer {
        host: row.try_get("host")?,
        port: u16::try_from(port).map_err(|_| unknown())?,
        security: MailSecurity::from_name(row.try_get("security")?).ok_or_else(unknown)?,
        login: row.try_get("login")?,
        sender: row.try_get("sender")?,
        sender_name: if_name_in(row, "sender_name")?.unwrap_or_default(),
    })
}

fn with_password(row: &PgRow) -> Result<OwnMailServer> {
    let password: Option<Vec<u8>> = row.try_get("password")?;
    Ok(OwnMailServer {
        server: server(row)?,
        password: password.map(SealedPassword),
    })
}

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by) = (walk.store, walk.by);
    let change = MailChange {
        sender: Some("other@example.com".to_owned()),
        ..MailChange::default()
    };
    let done = store.change_mail_settings(by, None, &change).await;
    walk.did("change_mail_settings", done).await;
    let done = store.remove_mail_settings(by, None).await;
    walk.did("remove_mail_settings", done).await;
}

impl Tx<InOrganization> {
    async fn mail_settings(&mut self) -> Result<Option<MailSettings>> {
        let row = sqlx::query(select_server!("WHERE organization_id = $1"))
            .bind(self.organization())
            .fetch_optional(self.connection())
            .await?;
        let read = |row: &PgRow| {
            Ok(MailSettings {
                server: server(row)?,
                version: row.try_get("version")?,
                created_at: row.try_get("created_at")?,
            })
        };
        row.as_ref().map(read).transpose()
    }

    /// Whether its own mail server knows the organization by a login.
    pub(crate) async fn has_own_login(&mut self) -> Result<bool> {
        let has: Option<bool> = sqlx::query_scalar(
            "SELECT login IS NOT NULL FROM mail_settings WHERE organization_id = $1",
        )
        .bind(self.organization())
        .fetch_optional(self.connection())
        .await?;
        Ok(has.unwrap_or(false))
    }

    /// The password that is there stays when the change says nothing of it.
    async fn save_mail_server(&mut self, server: &MailServer, change: &MailChange) -> Result<()> {
        let given = change.login.as_ref();
        let password = given.and_then(|login| login.as_ref().map(|(_, sealed)| &sealed.0));
        sqlx::query(
            "INSERT INTO mail_settings AS s
                (organization_id, host, port, security, login, password, sender, sender_name)
            VALUES ($1, $2, $3, $4, $5, CASE WHEN $9 THEN $6 ELSE
                (SELECT password FROM mail_settings WHERE organization_id = $1) END,
                $7, nullif($8, ''))
            ON CONFLICT (organization_id) DO UPDATE SET host = excluded.host,
                port = excluded.port, security = excluded.security, login = excluded.login,
                password = excluded.password,
                sender = excluded.sender, sender_name = excluded.sender_name,
                version = s.version + 1",
        )
        .bind(self.organization())
        .bind(&server.host)
        .bind(i32::from(server.port))
        .bind(server.security.as_str())
        .bind(&server.login)
        .bind(password)
        .bind(&server.sender)
        .bind(&server.sender_name)
        .bind(given.is_some())
        .execute(self.connection())
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::Role;

    use super::*;
    use crate::manage::tests::inside;
    use crate::testing::Fixture;

    fn change() -> MailChange {
        MailChange {
            host: Some("smtp.example.com".to_owned()),
            port: Some(2525),
            security: Some(MailSecurity::Tls),
            login: Some(Some(("hallkeep".to_owned(), SealedPassword(vec![1, 2, 3])))),
            sender: Some("login@example.com".to_owned()),
            sender_name: Some("Northwind Dental".to_owned()),
        }
    }

    #[tokio::test]
    async fn an_organization_names_a_mail_server_and_takes_it_out_again() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        assert_eq!(by.role(), Role::Admin);
        store.remove_mail_settings(&by, None).await.unwrap();
        assert_eq!(store.mail_settings(&by).await, Ok(None));
        assert_eq!(store.mail_server_of(a.organization).await, Ok(None));
        let none = Err(MailFailure::NoSettings.into());
        assert_eq!(store.remove_mail_settings(&by, None).await, none);
        let none = Err(MailFailure::NoSettings.into());
        assert_eq!(store.mail_server_to_test(&by).await, none);

        let made = store.change_mail_settings(&by, None, &change()).await;
        let made = made.unwrap();
        assert_eq!(made.server.port, 2525);
        assert_eq!(made.server.login.as_deref(), Some("hallkeep"));
        let kept = store.mail_server_of(a.organization).await.unwrap().unwrap();
        assert_eq!(kept.server, made.server);
        assert_eq!(kept.password, Some(SealedPassword(vec![1, 2, 3])));
        assert_eq!(store.mail_server_to_test(&by).await, Ok(kept.clone()));
        // Another organization's is its own.
        let other = store.mail_server_of(fixture.b.organization).await;
        assert_eq!(other.unwrap().unwrap().server.host, "mail.example.com");

        // What is not said stays, the password with it. The same again is no change.
        let sender = MailChange {
            sender: Some("other@example.com".to_owned()),
            ..MailChange::default()
        };
        for _ in 0..2 {
            let changed = store.change_mail_settings(&by, None, &sender).await;
            assert_eq!(changed.unwrap().version, made.version + 1);
        }
        let (first, second) = (Some(made.version), made.version + 1);
        let old = store.change_mail_settings(&by, first, &change()).await;
        assert_eq!(old, Err(Failure::VersionOld(second).into()));
        let now = store.mail_server_of(a.organization).await.unwrap().unwrap();
        assert_eq!(now.password, kept.password);
        assert_eq!(now.server.sender, "other@example.com");
        let without = MailChange {
            login: Some(None),
            ..MailChange::default()
        };
        store
            .change_mail_settings(&by, Some(second), &without)
            .await
            .unwrap();
        let now = store.mail_server_of(a.organization).await.unwrap().unwrap();
        assert_eq!((now.password, now.server.login), (None, None));

        let log = "SELECT string_agg(kind || details::text, ' ' ORDER BY id) FROM audit_log
            WHERE kind LIKE 'mail%'";
        let log = fixture.database.value(log).await;
        assert_eq!(log.matches("mail_settings_changed").count(), 3);
        assert_eq!(log.matches("mail_settings_removed").count(), 1);
        assert!(!log.contains("010203") && !log.contains("[1, 2, 3]"));
    }

    /// Somebody else took the server out meanwhile and named another. Neither a password for the first goes
    /// to it, nor is it taken out by whoever saw the first.
    #[tokio::test]
    async fn what_is_meant_for_one_server_is_not_done_to_the_next() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = inside(store, a, &a.admin).await;
        store.remove_mail_settings(&by, None).await.unwrap();
        let first = store.change_mail_settings(&by, None, &change()).await;
        let read = Some(first.unwrap().version);
        store.remove_mail_settings(&by, read).await.unwrap();
        let other = MailChange {
            host: Some("mail.example.com".to_owned()),
            ..change()
        };
        let second = store.change_mail_settings(&by, Some(0), &other).await;
        let old = Error::from(Failure::VersionOld(second.unwrap().version));
        let password = MailChange {
            login: Some(Some(("hallkeep".to_owned(), SealedPassword(vec![9])))),
            ..MailChange::default()
        };
        let late = store.change_mail_settings(&by, read, &password).await;
        assert_eq!(late, Err(old.clone()));
        let late = store.remove_mail_settings(&by, read).await;
        assert_eq!(late, Err(old));
        let kept = store.mail_server_of(a.organization).await.unwrap().unwrap();
        assert_eq!(kept.password, Some(SealedPassword(vec![1, 2, 3])));
    }
}
