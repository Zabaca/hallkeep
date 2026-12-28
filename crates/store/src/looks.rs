//! What organizations and their apps show of themselves on the pages of the way in (ticket 43). A look is
//! read from inside the organization whose it is, also for a stranger's sign-in, which goes into one after
//! another.

use std::collections::{BTreeMap, HashMap};

use hallkeep_core::{
    Acting, AppId, Event, Look, LookChange, LookNow, Looks, Mention, OfApp, OrganizationId,
    Permission, Ref,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::error::Result;
use crate::scope::{InOrganization, System, Tx};

/// The columns of a [`Look`], as [`look_of`] reads them.
pub(crate) const COLUMNS: &str = "colour, help_address, terms_address, privacy_address";

pub(crate) fn look_of(row: &PgRow) -> Result<Look> {
    Ok(Look {
        colour: row.try_get("colour")?,
        help_address: row.try_get("help_address")?,
        terms_address: row.try_get("terms_address")?,
        privacy_address: row.try_get("privacy_address")?,
    })
}

impl Looks for Store {
    async fn look(&self, by: &Acting, app: Option<&Ref<AppId>>) -> Result<LookNow> {
        self.read(by, |mut tx| async move {
            let look = tx.look_now(app).await?;
            Ok((tx, look))
        })
        .await
    }

    async fn change_look(
        &self,
        by: &Acting,
        app: Option<&Ref<AppId>>,
        version: Option<i64>,
        change: &LookChange,
    ) -> Result<LookNow> {
        let permission = match app {
            Some(_) => Permission::ManageApps,
            None => Permission::ChangeOrganization,
        };
        self.change(by, permission, |mut tx, _| async move {
            let look = tx.change_look(by, app, version, change).await?;
            Ok((tx, look))
        })
        .await
    }
}

impl Tx<InOrganization> {
    /// What is set for the app, or for the organization itself where `app` is None.
    pub(crate) async fn look_set(&mut self, app: Option<AppId>) -> Result<Look> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM looks
            WHERE organization_id = $1 AND app_id IS NOT DISTINCT FROM $2"
        )))
        .bind(self.organization())
        .bind(app.map(AppId::as_uuid))
        .fetch_optional(self.connection())
        .await?;
        row.as_ref()
            .map(look_of)
            .transpose()
            .map(Option::unwrap_or_default)
    }

    async fn look_now(&mut self, app: Option<&Ref<AppId>>) -> Result<LookNow> {
        let own = self.look_set(None).await?;
        let Some(app) = app else {
            return Ok(LookNow {
                app: None,
                shown: own.clone(),
                set: own,
                version: self.settings(None).await?.version,
            });
        };
        let app = self.app(app).await?;
        let set = self.look_set(Some(app.id)).await?;
        Ok(LookNow {
            app: Some(Mention {
                id: app.id,
                name: app.name,
                title: app.title,
            }),
            shown: set.clone().over(own),
            set,
            version: app.version,
        })
    }

    async fn change_look(
        &mut self,
        by: &Acting,
        app: Option<&Ref<AppId>>,
        version: Option<i64>,
        change: &LookChange,
    ) -> Result<LookNow> {
        // Held, so that of two changes of two parts neither undoes the other.
        let of = match app {
            Some(app) => Some(self.app_to_change(app, version).await?.id),
            None => {
                sqlx::query("SELECT FROM organizations WHERE id = $1 FOR NO KEY UPDATE")
                    .bind(self.organization())
                    .execute(self.connection())
                    .await?;
                self.settings(version).await?;
                None
            }
        };
        let app = of.map(Ref::Id);
        let (becomes, changes) = self.look_set(of).await?.changed(change);
        if changes.is_empty() {
            return self.look_now(app.as_ref()).await;
        }
        sqlx::query(
            "INSERT INTO looks
                (organization_id, app_id, colour, help_address, terms_address, privacy_address)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (organization_id, app_id) DO UPDATE
                SET colour = $3, help_address = $4, terms_address = $5, privacy_address = $6",
        )
        .bind(self.organization())
        .bind(of.map(AppId::as_uuid))
        .bind(&becomes.colour)
        .bind(&becomes.help_address)
        .bind(&becomes.terms_address)
        .bind(&becomes.privacy_address)
        .execute(self.connection())
        .await?;
        match of {
            Some(id) => self.count_app_change(id).await?,
            None => {
                sqlx::query("UPDATE organizations SET version = version + 1 WHERE id = $1")
                    .bind(self.organization())
                    .execute(self.connection())
                    .await?;
            }
        }
        let is = self.look_now(app.as_ref()).await?;
        let event = Event::LookChanged {
            app: is.app.clone(),
            changes,
        };
        self.record(by.actor(), &event).await?;
        Ok(is)
    }
}

impl Store {
    /// Whose each of these apps is, and how it looks. An organization is seen from inside it alone, so
    /// each is gone into in turn.
    pub(crate) async fn apps_shown(self, apps: Vec<AppId>) -> Result<HashMap<AppId, OfApp>> {
        let ids: &Vec<Uuid> = &apps.iter().map(|app| app.as_uuid()).collect();
        self.system(System::FindApp, |mut tx| async move {
            let owned: Vec<(Uuid, Uuid)> =
                sqlx::query_as("SELECT organization_id, id FROM apps WHERE id = ANY($1)")
                    .bind(ids)
                    .fetch_all(tx.connection())
                    .await?;
            let mut of_one = BTreeMap::<Uuid, Vec<Uuid>>::new();
            for (organization, app) in owned {
                of_one.entry(organization).or_default().push(app);
            }
            let (mut tx, mut found) = (tx.anywhere(), HashMap::new());
            for (organization, apps) in of_one {
                let organization = OrganizationId::from_uuid(organization);
                let mut inside = tx.in_organization(organization).await?;
                let title: Called =
                    sqlx::query_scalar("SELECT title::text FROM organizations WHERE id = $1")
                        .bind(organization.as_uuid())
                        .fetch_one(inside.connection())
                        .await?;
                let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "SELECT app_id, {COLUMNS} FROM looks
                    WHERE organization_id = $1 AND (app_id IS NULL OR app_id = ANY($2))"
                )))
                .bind(organization.as_uuid())
                .bind(&apps)
                .fetch_all(inside.connection())
                .await?;
                let mut looks = HashMap::new();
                for row in &rows {
                    let app: Option<Uuid> = row.try_get("app_id")?;
                    looks.insert(app, look_of(row)?);
                }
                let own = looks.get(&None).cloned().unwrap_or_default();
                for app in apps {
                    let look = looks.get(&Some(app)).cloned().unwrap_or_default();
                    let of_app = OfApp {
                        owner: title.0.clone(),
                        look: look.over(own.clone()),
                    };
                    found.insert(AppId::from_uuid(app), of_app);
                }
                tx = inside.anywhere();
            }
            Ok((tx, found))
        })
        .await
    }

    /// The look of the only organization there is, if there is one alone.
    pub(crate) async fn only_looks(self, _: Vec<()>) -> Result<HashMap<(), Look>> {
        self.system(System::Setup, |mut tx| async move {
            let two: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM organizations LIMIT 2")
                .fetch_all(tx.connection())
                .await?;
            let &[only] = two.as_slice() else {
                return Ok((tx.anywhere(), HashMap::new()));
            };
            let tx = tx.anywhere();
            let mut inside = tx.in_organization(OrganizationId::from_uuid(only)).await?;
            let look = inside.look_set(None).await?;
            Ok((inside.anywhere(), HashMap::from([((), look)])))
        })
        .await
    }
}
