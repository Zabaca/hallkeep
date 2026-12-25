//! Apps with their connections. `Tx::app` and `Tx::apps` see those that belong to the organization, and
//! not those of others that are open to it.

use hallkeep_core::{App, AppId, Failure, Listed, NewApp, OidcConnection, Page, Ref, Thing, Words};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;

use crate::error::Result;
use crate::manage::{id_and_name, listed, missing, rows_of};
use crate::scope::{InOrganization, Tx};
use crate::tokens::Ended;

/// $1 is the organization.
macro_rules! select_apps {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.name::text, a.title::text, a.disabled_at IS NULL AS enabled, a.version,
                a.created_at, c.client_id, c.client_secret_hash IS NULL AS public, c.pkce_required,
                c.redirect_addresses, c.logout_addresses, c.groups_in_id_token,
                a.launch_address, c.offline_access, c.outlasts_sign_out, c.tell_sign_out_address,
                (SELECT count(*) FROM access g
                    WHERE g.organization_id = a.organization_id AND g.app_id = a.id) AS grants
            FROM apps a
            JOIN oidc_connections c ON c.organization_id = a.organization_id AND c.app_id = a.id
            WHERE a.organization_id = $1 ",
            $rest
        )
    };
}

fn read(row: &PgRow) -> Result<App> {
    Ok(App {
        id: AppId::from_uuid(row.try_get("id")?),
        name: row.try_get("name")?,
        title: row.try_get("title")?,
        enabled: row.try_get("enabled")?,
        version: row.try_get("version")?,
        grants: row.try_get("grants")?,
        created_at: row.try_get("created_at")?,
        launch_address: row.try_get("launch_address")?,
        oidc: OidcConnection {
            client_id: row.try_get("client_id")?,
            public: row.try_get("public")?,
            pkce_required: row.try_get("pkce_required")?,
            redirect_addresses: row.try_get("redirect_addresses")?,
            logout_addresses: row.try_get("logout_addresses")?,
            groups_in_id_token: row.try_get("groups_in_id_token")?,
            offline_access: row.try_get("offline_access")?,
            outlasts_sign_out: row.try_get("outlasts_sign_out")?,
            tell_sign_out_address: row.try_get("tell_sign_out_address")?,
        },
    })
}

impl Tx<InOrganization> {
    pub(crate) async fn apps(
        &mut self,
        search: Option<&Words>,
        page: Page<AppId>,
    ) -> Result<Listed<App>> {
        let rows = sqlx::query(select_apps!(
            "AND ($2::uuid IS NULL OR a.id > $2)
            AND NOT EXISTS (SELECT FROM unnest($4::text[]) word
                WHERE strpos(lower(a.name || ' ' || a.title), lower(word)) = 0)
            ORDER BY a.id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(AppId::as_uuid))
        .bind(rows_of(page))
        .bind(search.map(|words| &words.0))
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read)
    }

    pub(crate) async fn app(&mut self, app: &Ref<AppId>) -> Result<App> {
        let (id, name) = id_and_name(app, AppId::as_uuid);
        let row = sqlx::query(select_apps!("AND (a.id = $2 OR a.name = $3)"))
            .bind(self.organization())
            .bind(id)
            .bind(name)
            .fetch_optional(self.connection())
            .await?;
        read(&row.ok_or(missing(Thing::App))?)
    }

    /// The app, which nobody else can change until this transaction ends. `version` is the one that is
    /// expected, if any. Signing in to the app goes on meanwhile and is not waited for, so that however
    /// many do, it can be turned off.
    pub(crate) async fn app_to_change(
        &mut self,
        app: &Ref<AppId>,
        version: Option<i64>,
    ) -> Result<App> {
        let (id, name) = id_and_name(app, AppId::as_uuid);
        // Reading comes after, so that it sees what whoever was waited for has saved.
        let id = sqlx::query_scalar(
            "SELECT id FROM apps WHERE organization_id = $1 AND (id = $2 OR name = $3)
            FOR NO KEY UPDATE",
        )
        .bind(self.organization())
        .bind(id)
        .bind(name)
        .fetch_optional(self.connection())
        .await?;
        let id = id.ok_or(missing(Thing::App))?;
        let app = self.app(&Ref::Id(AppId::from_uuid(id))).await?;
        if version.is_some_and(|version| version != app.version) {
            return Err(Failure::VersionOld(app.version).into());
        }
        Ok(app)
    }

    /// With its connection, and open to the organization itself. The client id is the app's own.
    pub(crate) async fn create_app(&mut self, id: AppId, new: &NewApp) -> Result<()> {
        sqlx::query(
            "INSERT INTO apps (organization_id, id, issuer_id, name, title, launch_address)
            VALUES ($1, $2, (SELECT id FROM issuers ORDER BY id LIMIT 1), $3, $4, $5)",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(&new.name)
        .bind(&new.title)
        .bind(&new.launch_address)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            VALUES ($1, $2, $1)",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO oidc_connections (organization_id, app_id, client_id, client_secret_hash,
                pkce_required, redirect_addresses, logout_addresses, groups_in_id_token,
                offline_access, outlasts_sign_out, tell_sign_out_address)
            VALUES ($1, $2, $2::text, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(new.secret.as_ref().map(<[u8; 32]>::as_slice))
        .bind(new.pkce_required)
        .bind(&new.redirect_addresses)
        .bind(&new.logout_addresses)
        .bind(new.groups_in_id_token)
        .bind(new.offline_access)
        .bind(new.outlasts_sign_out)
        .bind(&new.tell_sign_out_address)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    pub(crate) async fn save_app(&mut self, app: &App, now: OffsetDateTime) -> Result<()> {
        // On its own, because an update that names it, changed or not, waits for whoever signs in.
        let rename =
            "UPDATE apps SET name = $3 WHERE organization_id = $1 AND id = $2 AND name <> $3";
        sqlx::query(rename)
            .bind(self.organization())
            .bind(app.id.as_uuid())
            .bind(&app.name)
            .execute(self.connection())
            .await?;
        sqlx::query(
            "UPDATE apps SET title = $3, version = version + 1, launch_address = $6,
                disabled_at = CASE WHEN $4 THEN NULL ELSE coalesce(disabled_at, $5) END
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(app.id.as_uuid())
        .bind(&app.title)
        .bind(app.enabled)
        .bind(now)
        .bind(&app.launch_address)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "UPDATE oidc_connections SET pkce_required = $3, redirect_addresses = $4,
                logout_addresses = $5, groups_in_id_token = $6, offline_access = $7,
                outlasts_sign_out = $8, tell_sign_out_address = $9
            WHERE organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(app.id.as_uuid())
        .bind(app.oidc.pkce_required)
        .bind(&app.oidc.redirect_addresses)
        .bind(&app.oidc.logout_addresses)
        .bind(app.oidc.groups_in_id_token)
        .bind(app.oidc.offline_access)
        .bind(app.oidc.outlasts_sign_out)
        .bind(&app.oidc.tell_sign_out_address)
        .execute(self.connection())
        .await?;
        Ok(())
    }

    pub(crate) async fn set_app_secret(&mut self, id: AppId, hash: &[u8; 32]) -> Result<()> {
        sqlx::query(
            "UPDATE oidc_connections SET client_secret_hash = $3
            WHERE organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(id.as_uuid())
        .bind(hash.as_slice())
        .execute(self.connection())
        .await?;
        sqlx::query("UPDATE apps SET version = version + 1 WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Everything that hangs on it goes too, but for the audit log.
    pub(crate) async fn delete_app(&mut self, id: AppId) -> Result<Ended> {
        let ended = self.tell_before_removal(id, None).await?;
        sqlx::query("DELETE FROM apps WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(ended)
    }
}
