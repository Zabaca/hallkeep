//! Apps with their connections. `Tx::app` and `Tx::apps` see those that belong to the organization, and
//! not those of others that are open to it.

use std::collections::HashMap;

use hallkeep_core::{
    App, AppConnection, AppId, AppRow, Failure, ForGood, Listed, Mention, NewApp, OidcConnection,
    OrganizationFailure, OrganizationId, Page, Ref, Thing, Words, back_address, is_back_address,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use sqlx::types::Json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::called::name_in;
use crate::error::Result;
use crate::manage::{each, id_and_name, listed, mention, missing, rows_of};
use crate::saml::{self, saml_columns};
use crate::scope::{InOrganization, Tx};
use crate::tokens::Ended;

/// $1 is the organization.
macro_rules! select_apps {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.name::text, a.title::text, a.disabled_at IS NULL AS enabled, a.version,
                a.created_at, c.client_id, c.client_secret_hash IS NULL AS public, c.pkce_required,
                c.redirect_addresses, c.logout_addresses, c.groups_in_id_token,
                c.profile_in_id_token,
                a.launch_address, c.offline_access, c.outlasts_sign_out, c.tell_sign_out_address,
                a.needs_full_name, a.template::text,
                (SELECT f.host FROM front_checks f
                    WHERE f.organization_id = a.organization_id AND f.app_id = a.id) AS front_host,
                (SELECT count(*) FROM access g
                    WHERE g.organization_id = a.organization_id AND g.app_id = a.id) AS grants,",
            saml_columns!(),
            "FROM apps a
            LEFT JOIN oidc_connections c ON c.organization_id = a.organization_id AND c.app_id = a.id
            LEFT JOIN saml_connections s ON s.organization_id = a.organization_id AND s.app_id = a.id
            WHERE a.organization_id = $1 AND (c.app_id IS NOT NULL OR s.app_id IS NOT NULL) ",
            $rest
        )
    };
}

pub(crate) fn read_app(row: &PgRow) -> Result<App> {
    Ok(App {
        id: AppId::from_uuid(row.try_get("id")?),
        name: row.try_get("name")?,
        title: name_in(row, "title")?,
        enabled: row.try_get("enabled")?,
        version: row.try_get("version")?,
        grants: row.try_get("grants")?,
        created_at: row.try_get("created_at")?,
        launch_address: row.try_get("launch_address")?,
        needs_full_name: row.try_get("needs_full_name")?,
        template: row.try_get("template")?,
        connection: if row.try_get::<Option<&str>, _>("client_id")?.is_some() {
            AppConnection::Oidc(read_oidc(row)?)
        } else {
            AppConnection::Saml(Box::new(saml::connection(row)?))
        },
    })
}

fn read_oidc(row: &PgRow) -> Result<OidcConnection> {
    Ok(OidcConnection {
        client_id: row.try_get("client_id")?,
        public: row.try_get("public")?,
        pkce_required: row.try_get("pkce_required")?,
        redirect_addresses: row
            .try_get::<Vec<String>, _>("redirect_addresses")?
            .into_iter()
            .filter(|address| !is_back_address(address))
            .collect(),
        front_check_address: row
            .try_get::<Option<&str>, _>("front_host")?
            .map(back_address),
        logout_addresses: row.try_get("logout_addresses")?,
        groups_in_id_token: row.try_get("groups_in_id_token")?,
        profile_in_id_token: row.try_get("profile_in_id_token")?,
        offline_access: row.try_get("offline_access")?,
        outlasts_sign_out: row.try_get("outlasts_sign_out")?,
        tell_sign_out_address: row.try_get("tell_sign_out_address")?,
    })
}

/// Reads `id`, `name`, `title`, `disabled_at`, `owner`, and `open`, which is whether the app is open to
/// the organization that this is for.
pub(crate) fn read_here(row: &PgRow, here: OrganizationId) -> Result<AppRow> {
    let open: bool = row.try_get("open")?;
    Ok(AppRow {
        name: mention(row, ["id", "name", "title"], AppId::from_uuid)?,
        owner: OrganizationId::from_uuid(row.try_get("owner")?),
        disabled_at: row.try_get("disabled_at")?,
        serves: open.then_some(here).into_iter().collect(),
    })
}

impl Tx<InOrganization> {
    pub(crate) async fn apps(
        &mut self,
        search: Option<&Words>,
        saml_id: Option<&str>,
        page: Page<AppId>,
    ) -> Result<Listed<App>> {
        let rows = sqlx::query(select_apps!(
            "AND ($2::uuid IS NULL OR a.id > $2)
            AND NOT EXISTS (SELECT FROM unnest($4::text[]) word
                WHERE strpos(lower(a.name || ' ' || a.title), lower(word)) = 0)
            AND ($5::text IS NULL OR EXISTS (SELECT FROM saml_connections c
                WHERE c.organization_id = $1 AND c.app_id = a.id AND c.entity_id = $5))
            ORDER BY a.id LIMIT $3"
        ))
        .bind(self.organization())
        .bind(page.after.map(AppId::as_uuid))
        .bind(rows_of(&page))
        .bind(search.map(|words| &words.0))
        .bind(saml_id)
        .fetch_all(self.connection())
        .await?;
        listed(rows, page.limit, read_app)
    }

    /// For [`read_app`].
    pub(crate) async fn every_app(&mut self) -> Result<Vec<PgRow>> {
        let rows = sqlx::query(select_apps!("ORDER BY a.id")).bind(self.organization());
        Ok(rows.fetch_all(self.connection()).await?)
    }

    pub(crate) async fn app(&mut self, app: &Ref<AppId>) -> Result<App> {
        let (id, name) = id_and_name(app, AppId::as_uuid);
        let row = sqlx::query(select_apps!("AND (a.id = $2 OR a.name = $3)"))
            .bind(self.organization())
            .bind(id)
            .bind(name)
            .fetch_optional(self.connection())
            .await?;
        read_app(&row.ok_or(missing(Thing::App))?)
    }

    /// An app that the organization's people can be given access to: its own, or one of another
    /// organization that is open to it. With a short name its own goes first.
    pub(crate) async fn app_here(&mut self, app: &Ref<AppId>) -> Result<AppRow> {
        let (id, name) = id_and_name(app, AppId::as_uuid);
        let rows = sqlx::query(
            "SELECT a.id, a.name::text, a.title::text, a.disabled_at, a.organization_id AS owner,
                s.app_id IS NOT NULL AS open
            FROM apps a LEFT JOIN app_organizations s
                ON s.app_id = a.id AND s.served_organization_id = $1
            WHERE (a.organization_id = $1 OR s.app_id IS NOT NULL) AND (a.id = $2 OR a.name = $3)
            ORDER BY a.organization_id <> $1, a.id LIMIT 2",
        )
        .bind(self.organization())
        .bind(id)
        .bind(name)
        .fetch_all(self.connection())
        .await?;
        let here = OrganizationId::from_uuid(self.organization());
        let mut rows = rows.iter().map(|row| read_here(row, here));
        let first = rows.next().ok_or(missing(Thing::App))??;
        if rows.next().is_some() && first.owner.as_uuid() != self.organization() {
            return Err(OrganizationFailure::SeveralApps.into());
        }
        Ok(first)
    }

    /// The app, which nobody else can change until this transaction ends. `version` is the one that is
    /// expected, if any. Signing in to the app goes on meanwhile and is not waited for, so that however
    /// many do, it can be turned off.
    pub(crate) async fn app_to_change(
        &mut self,
        app: &Ref<AppId>,
        version: Option<i64>,
    ) -> Result<App> {
        // Reading comes after, so that it sees what whoever was waited for has saved.
        let id = self.hold_app(app).await?;
        let app = self.app(&Ref::Id(id)).await?;
        if version.is_some_and(|version| version != app.version) {
            return Err(Failure::VersionOld(app.version).into());
        }
        Ok(app)
    }

    /// The same without reading it.
    pub(crate) async fn hold_app(&mut self, app: &Ref<AppId>) -> Result<AppId> {
        let (id, name) = id_and_name(app, AppId::as_uuid);
        let id = sqlx::query_scalar(
            "SELECT id FROM apps WHERE organization_id = $1 AND (id = $2 OR name = $3)
            FOR NO KEY UPDATE",
        )
        .bind(self.organization())
        .bind(id)
        .bind(name)
        .fetch_optional(self.connection())
        .await?;
        id.map(AppId::from_uuid).ok_or(missing(Thing::App))
    }

    /// Whoever expects the version from before is told that the app was changed.
    pub(crate) async fn count_app_change(&mut self, id: AppId) -> Result<()> {
        sqlx::query("UPDATE apps SET version = version + 1 WHERE organization_id = $1 AND id = $2")
            .bind(self.organization())
            .bind(id.as_uuid())
            .execute(self.connection())
            .await?;
        Ok(())
    }

    /// Apps without a connection, each with the address that it starts at and the template that it is made
    /// from, and open to the organization itself.
    pub(crate) async fn create_app_rows(
        &mut self,
        new: &[(Mention<AppId>, Option<String>, Option<String>)],
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO apps (organization_id, id, issuer_id, name, title, launch_address, template)
            SELECT $1, id, (SELECT id FROM issuers ORDER BY id LIMIT 1), name, title, launch_address,
                template
            FROM unnest($2::uuid[], $3::text[], $4::text[], $5::text[], $6::text[])
                AS new (id, name, title, launch_address, template)",
        )
        .bind(self.organization())
        .bind(each(new, |(app, ..)| app.id.as_uuid()))
        .bind(each(new, |(app, ..)| app.name.clone()))
        .bind(each(new, |(app, ..)| app.title.clone()))
        .bind(each(new, |(_, launch, _)| launch.clone()))
        .bind(each(new, |(.., template)| template.clone()))
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO app_organizations (organization_id, app_id, served_organization_id)
            SELECT $1, unnest($2::uuid[]), $1",
        )
        .bind(self.organization())
        .bind(each(new, |(app, ..)| app.id.as_uuid()))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    pub(crate) async fn need_full_names(&mut self, apps: &[AppId]) -> Result<()> {
        if apps.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "UPDATE apps SET needs_full_name = true
            WHERE organization_id = $1 AND id = ANY ($2)",
        )
        .bind(self.organization())
        .bind(each(apps, |app| app.as_uuid()))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// Each with its connection, and open to the organization itself. The client id is the app's own.
    pub(crate) async fn create_apps(&mut self, new: &[(AppId, &NewApp)]) -> Result<()> {
        let rows = each(new, |(id, new)| {
            let app = Mention {
                id: *id,
                name: new.name.clone(),
                title: new.title.clone(),
            };
            (app, new.launch_address.clone(), new.template.clone())
        });
        self.create_app_rows(&rows).await?;
        let needing = new.iter().filter(|(_, new)| new.needs_full_name);
        let needing: Vec<_> = needing.map(|(id, _)| *id).collect();
        self.need_full_names(&needing).await?;
        let ids: Vec<_> = new.iter().map(|(id, _)| id.as_uuid()).collect();
        let new: Vec<_> = new.iter().map(|(_, new)| *new).collect();
        // A list of lists has to be even in Postgres, so each of these comes as JSON.
        sqlx::query(
            "INSERT INTO oidc_connections (organization_id, app_id, client_id, client_secret_hash,
                pkce_required, redirect_addresses, logout_addresses, groups_in_id_token,
                profile_in_id_token, offline_access, outlasts_sign_out, tell_sign_out_address)
            SELECT $1, id, id::text, secret, pkce,
                ARRAY(SELECT jsonb_array_elements_text(redirect)),
                ARRAY(SELECT jsonb_array_elements_text(logout)),
                groups, profile, offline, outlasts, tell
            FROM unnest($2::uuid[], $3::bytea[], $4::bool[], $5::jsonb[], $6::jsonb[], $7::bool[],
                    $8::bool[], $9::bool[], $10::bool[], $11::text[])
                AS new (id, secret, pkce, redirect, logout, groups, profile, offline, outlasts,
                    tell)",
        )
        .bind(self.organization())
        .bind(&ids)
        .bind(each(&new, |new| new.secret.map(Vec::from)))
        .bind(each(&new, |new| new.pkce_required))
        .bind(each(&new, |new| Json(new.redirect_addresses.clone())))
        .bind(each(&new, |new| Json(new.logout_addresses.clone())))
        .bind(each(&new, |new| new.groups_in_id_token))
        .bind(each(&new, |new| new.profile_in_id_token))
        .bind(each(&new, |new| new.offline_access))
        .bind(each(&new, |new| new.outlasts_sign_out))
        .bind(each(&new, |new| new.tell_sign_out_address.clone()))
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// The app as it becomes, of which only what differs from what it was is written.
    pub(crate) async fn save_app(
        &mut self,
        was: &App,
        app: &App,
        now: OffsetDateTime,
    ) -> Result<()> {
        // On its own, because an update that names it, changed or not, waits for whoever signs in.
        if app.name != was.name {
            self.hold_saml_sign_ins(&[app.id]).await?;
            sqlx::query("UPDATE apps SET name = $3 WHERE organization_id = $1 AND id = $2")
                .bind(self.organization())
                .bind(app.id.as_uuid())
                .bind(&app.name)
                .execute(self.connection())
                .await?;
        }
        let refreshes = |app: &App| app.oidc().is_some_and(|oidc| oidc.offline_access);
        sqlx::query(
            "UPDATE apps SET title = $3, version = version + 1, launch_address = $6,
                disabled_at = CASE WHEN $4 THEN NULL ELSE coalesce(disabled_at, $5) END,
                refresh_since = CASE WHEN $7 THEN $5 ELSE refresh_since END, needs_full_name = $8
            WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(app.id.as_uuid())
        .bind(&app.title)
        .bind(app.enabled)
        .bind(now)
        .bind(&app.launch_address)
        .bind(refreshes(app) && !refreshes(was))
        .bind(app.needs_full_name)
        .execute(self.connection())
        .await?;
        if app.needs_full_name != was.needs_full_name {
            self.take_yeses_back(app.id).await?;
        }
        let Some(oidc) = app.oidc().filter(|oidc| was.oidc() != Some(*oidc)) else {
            return Ok(());
        };
        sqlx::query(
            "UPDATE oidc_connections SET pkce_required = $3, redirect_addresses = $4,
                logout_addresses = $5, groups_in_id_token = $6, profile_in_id_token = $7,
                offline_access = $8, outlasts_sign_out = $9, tell_sign_out_address = $10
            WHERE organization_id = $1 AND app_id = $2",
        )
        .bind(self.organization())
        .bind(app.id.as_uuid())
        .bind(oidc.pkce_required)
        .bind(&oidc.redirect_addresses)
        .bind(&oidc.logout_addresses)
        .bind(oidc.groups_in_id_token)
        .bind(oidc.profile_in_id_token)
        .bind(oidc.offline_access)
        .bind(oidc.outlasts_sign_out)
        .bind(&oidc.tell_sign_out_address)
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
        self.count_app_change(id).await
    }

    /// What goes with each of these apps and cannot be made again.
    pub(crate) async fn lost_with(&mut self, ids: &[AppId]) -> Result<HashMap<AppId, ForGood>> {
        // Whoever an app was ever told of by SAML has a name there, so without one nobody came to it. An id is
        // kept for somebody whom the app knows already. Each of those is looked up by itself: with old counts
        // Postgres would read everybody here for each app.
        let rows: Vec<(Uuid, i64, bool, i64, bool)> = sqlx::query_as(
            "SELECT one.app, own.ids,
                EXISTS (SELECT FROM saml_connections c
                    WHERE c.organization_id = $1 AND c.app_id = one.app)
                AND (own.ids > 0 OR EXISTS (SELECT FROM saml_names n
                    WHERE n.organization_id = $1 AND n.app_id = one.app)),
                (SELECT count(*) FROM (
                    SELECT k.membership_id FROM app_accounts k WHERE k.organization_id = $1
                        AND k.app_id = one.app
                        AND (k.account_id IS NOT NULL OR k.known_as <> '{}')
                    UNION SELECT o.membership_id FROM accounts_once_known o
                    WHERE o.organization_id = $1 AND o.app_id = one.app) AS who),
                EXISTS (SELECT FROM app_accounts k WHERE k.organization_id = $1
                    AND k.app_id = one.app AND k.account_id IS NOT NULL)
                OR EXISTS (SELECT FROM accounts_once_known o
                    WHERE o.organization_id = $1 AND o.app_id = one.app)
            FROM unnest($2::uuid[]) AS one (app)
            CROSS JOIN LATERAL (SELECT count(*) AS ids FROM (
                SELECT m.person_id FROM saml_person_ids i
                JOIN LATERAL (SELECT * FROM memberships WHERE id = i.membership_id OFFSET 0) m
                    ON m.organization_id = $1
                WHERE i.organization_id = $1 AND i.app_id = one.app
                UNION SELECT i.person_id FROM app_person_ids i
                WHERE i.organization_id = $1 AND i.app_id = one.app) AS who) AS own",
        )
        .bind(self.organization())
        .bind(each(ids, |id| id.as_uuid()))
        .fetch_all(self.connection())
        .await?;
        let many = |count| usize::try_from(count).unwrap_or(usize::MAX);
        let lost = rows
            .into_iter()
            .map(|(app, ids, saml, accounts, accounts_known)| {
                let for_good = ForGood {
                    ids: many(ids),
                    saml,
                    accounts: many(accounts),
                    accounts_known,
                };
                (AppId::from_uuid(app), for_good)
            });
        Ok(lost.collect())
    }

    /// Everything that hangs on them goes too, but for the audit log.
    pub(crate) async fn delete_apps(&mut self, ids: &[AppId]) -> Result<Ended> {
        let ended = self.tell_before_removal(ids, None).await?;
        sqlx::query("DELETE FROM apps WHERE organization_id = $1 AND id = ANY ($2)")
            .bind(self.organization())
            .bind(each(ids, |id| id.as_uuid()))
            .execute(self.connection())
            .await?;
        Ok(ended)
    }
}
