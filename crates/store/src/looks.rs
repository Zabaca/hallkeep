//! What organizations and their apps show of themselves on the pages of the way in (ticket 43). A look is
//! read from inside the organization whose it is, also for a stranger's sign-in, which goes into one after
//! another.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use aws_lc_rs::digest;
use hallkeep_core::{
    Acting, AppId, Event, Look, LookChange, LookNow, Looks, Mention, NewPicture, OfApp,
    OrganizationId, Permission, PictureOf, Ref,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::Store;
use crate::called::Called;
use crate::error::Result;
use crate::scope::{InOrganization, System, Tx};

/// The columns of a [`Look`], as [`look_of`] reads them, of the table `looks` by that name.
const COLUMNS: &str = "looks.colour, looks.line, looks.help_address, looks.terms_address,
    looks.privacy_address, looks.organization_id AS of_organization,
    encode(looks.picture, 'hex') AS picture,
    (SELECT ARRAY[p.width, p.height] FROM pictures p
        WHERE p.organization_id = looks.organization_id AND p.hash = looks.picture) AS picture_sides,
    encode(looks.picture_dark, 'hex') AS picture_dark,
    (SELECT ARRAY[p.width, p.height] FROM pictures p
        WHERE p.organization_id = looks.organization_id AND p.hash = looks.picture_dark) AS dark_sides";

/// The picture that a row names in this column, with how large it is from that one.
fn picture_of(row: &PgRow, hash: &str, sides: &str) -> Result<Option<PictureOf>> {
    let Some(hash) = row.try_get::<Option<String>, _>(hash)? else {
        return Ok(None);
    };
    let organization: Uuid = row.try_get("of_organization")?;
    let sides: Vec<i32> = row.try_get(sides)?;
    let side = |at: usize| sides.get(at).copied().unwrap_or_default().unsigned_abs();
    Ok(Some(PictureOf {
        organization: OrganizationId::from_uuid(organization),
        hash,
        width: side(0),
        height: side(1),
    }))
}

fn kept_as(organization: OrganizationId, picture: &NewPicture) -> PictureOf {
    let hash = digest::digest(&digest::SHA256, &picture.png);
    PictureOf {
        organization,
        hash: hash
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        width: picture.width,
        height: picture.height,
    }
}

pub(crate) fn look_of(row: &PgRow) -> Result<Look> {
    Ok(Look {
        picture: picture_of(row, "picture", "picture_sides")?,
        picture_dark: picture_of(row, "picture_dark", "dark_sides")?,
        colour: row.try_get("colour")?,
        line: row.try_get("line")?,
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

/// This part's share of the changes that [`crate::changes`] makes.
#[cfg(test)]
pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
    let (store, by, app) = (walk.store, walk.by, Ref::Id(walk.side.app));
    let change = LookChange {
        help_address: Some(Some("https://example.com/help".to_owned())),
        ..LookChange::default()
    };
    let done = store.change_look(by, None, None, &change).await;
    walk.did("change_look", done).await;
    let done = store.change_look(by, Some(&app), None, &change).await;
    walk.did("change_look of an app", done).await;
    let change = LookChange {
        picture: Some(Some(picture(1))),
        ..LookChange::default()
    };
    let done = store.change_look(by, Some(&app), None, &change).await;
    walk.did("change_look of a picture", done).await;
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

    /// What is set for the organization itself, and for each of its apps.
    pub(crate) async fn every_look(&mut self) -> Result<Vec<PgRow>> {
        let query = format!("SELECT looks.app_id, {COLUMNS} FROM looks WHERE organization_id = $1");
        let rows = sqlx::query(sqlx::AssertSqlSafe(query)).bind(self.organization());
        Ok(rows.fetch_all(self.connection()).await?)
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

    pub(crate) async fn change_look(
        &mut self,
        by: &Acting,
        app: Option<&Ref<AppId>>,
        version: Option<i64>,
        change: &LookChange,
    ) -> Result<LookNow> {
        // Held, so that of two changes of two parts neither undoes the other. The organization also for
        // the pictures of an app, or one change could remove a picture that another just took.
        let pictures = change.picture.is_some() || change.picture_dark.is_some();
        if pictures {
            sqlx::query("SELECT FROM organizations WHERE id = $1 FOR NO KEY UPDATE")
                .bind(self.organization())
                .execute(self.connection())
                .await?;
        }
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
        let organization = OrganizationId::from_uuid(self.organization());
        let kept = |picture: &NewPicture| kept_as(organization, picture);
        let (becomes, changes) = self.look_set(of).await?.changed(change, kept);
        if changes.is_empty() {
            return self.look_now(app.as_ref()).await;
        }
        let new = [&change.picture, &change.picture_dark];
        for picture in new.into_iter().flatten().flatten() {
            sqlx::query(
                "INSERT INTO pictures (organization_id, hash, png, width, height)
                VALUES ($1, sha256($2), $2, $3, $4) ON CONFLICT DO NOTHING",
            )
            .bind(self.organization())
            .bind(&picture.png)
            .bind(i32::try_from(picture.width).unwrap_or(i32::MAX))
            .bind(i32::try_from(picture.height).unwrap_or(i32::MAX))
            .execute(self.connection())
            .await?;
        }
        sqlx::query(
            "INSERT INTO looks
                (organization_id, app_id, colour, help_address, terms_address, privacy_address,
                picture, picture_dark, line)
            VALUES ($1, $2, $3, $4, $5, $6, decode($7, 'hex'), decode($8, 'hex'), $9)
            ON CONFLICT (organization_id, app_id) DO UPDATE
                SET colour = $3, help_address = $4, terms_address = $5, privacy_address = $6,
                    picture = decode($7, 'hex'), picture_dark = decode($8, 'hex'), line = $9",
        )
        .bind(self.organization())
        .bind(of.map(AppId::as_uuid))
        .bind(&becomes.colour)
        .bind(&becomes.help_address)
        .bind(&becomes.terms_address)
        .bind(&becomes.privacy_address)
        .bind(becomes.picture.as_ref().map(|one| &one.hash))
        .bind(becomes.picture_dark.as_ref().map(|one| &one.hash))
        .bind(&becomes.line)
        .execute(self.connection())
        .await?;
        // A picture that no look names any more is gone with this change.
        if pictures {
            sqlx::query(
                "DELETE FROM pictures p WHERE p.organization_id = $1 AND NOT EXISTS (
                    SELECT FROM looks l WHERE l.organization_id = $1
                        AND (l.picture = p.hash OR l.picture_dark = p.hash))",
            )
            .bind(self.organization())
            .execute(self.connection())
            .await?;
        }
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
            let mut of_one = BTreeMap::<Uuid, Vec<String>>::new();
            for (organization, app) in &owned {
                of_one
                    .entry(*organization)
                    .or_default()
                    .push(app.to_string());
            }
            // An organization is seen from inside it alone, so each is asked in its own scope: all in one
            // trip, or whoever asks would wait longer the more organizations there are. Its title comes
            // with its own look, and once more with each look of an app that was asked for.
            let question = |id: Uuid| {
                let apps = of_one
                    .get(&id)
                    .map(|apps| apps.join(","))
                    .unwrap_or_default();
                format!(
                    "SELECT o.id, o.title::text AS title, looks.app_id, {COLUMNS}
                    FROM organizations o LEFT JOIN looks ON looks.organization_id = o.id
                        AND (looks.app_id IS NULL OR looks.app_id = ANY('{{{apps}}}'))
                    WHERE o.id = '{id}'"
                )
            };
            let organizations = of_one.keys().copied().collect();
            let (mut titles, mut looks) = (HashMap::new(), HashMap::new());
            for row in tx.of_each_organization(&organizations, question).await? {
                let organization: Uuid = row.try_get("id")?;
                let Called(title) = row.try_get("title")?;
                titles.insert(organization, title);
                let app: Option<Uuid> = row.try_get("app_id")?;
                looks.insert((organization, app), look_of(&row)?);
            }
            let look = |key| looks.get(&key).cloned().unwrap_or_default();
            let found = owned.into_iter().filter_map(|(organization, app)| {
                let of_app = OfApp {
                    owner: titles.get(&organization)?.clone(),
                    look: look((organization, Some(app))).over(look((organization, None))),
                };
                Some((AppId::from_uuid(app), of_app))
            });
            let found = found.collect();
            Ok((tx, found))
        })
        .await
    }

    /// The bytes of each of these pictures that a look names. The hashes are 64 letters of hex.
    pub(crate) async fn pictures(
        self,
        asked: Vec<(Uuid, String)>,
    ) -> Result<HashMap<(Uuid, String), Arc<[u8]>>> {
        let mut of_one = BTreeMap::<Uuid, BTreeSet<String>>::new();
        for (organization, hash) in asked {
            of_one.entry(organization).or_default().insert(hash);
        }
        let of_one = &of_one;
        self.system(System::FindApp, |mut tx| async move {
            let question = |id: Uuid| {
                let hashes = of_one.get(&id).into_iter().flatten();
                let hashes: Vec<_> = hashes.map(|hash| format!("'\\x{hash}'")).collect();
                let hashes = hashes.join(",");
                format!(
                    "SELECT p.organization_id, encode(p.hash, 'hex') AS hash, p.png FROM pictures p
                    WHERE p.organization_id = '{id}' AND p.hash = ANY(ARRAY[{hashes}]::bytea[])
                        AND EXISTS (SELECT FROM looks l WHERE l.organization_id = p.organization_id
                            AND (l.picture = p.hash OR l.picture_dark = p.hash))"
                )
            };
            let organizations = of_one.keys().copied().collect();
            let mut found = HashMap::new();
            for row in tx.of_each_organization(&organizations, question).await? {
                let key = (row.try_get("organization_id")?, row.try_get("hash")?);
                let png: Vec<u8> = row.try_get("png")?;
                found.insert(key, Arc::from(png));
            }
            Ok((tx, found))
        })
        .await
    }

    /// The look of the only organization there is, if there is one alone. One that has ended is behind
    /// a wall here, as in every question of each organization, so nothing of it is shown.
    pub(crate) async fn only_looks(self, _: Vec<()>) -> Result<HashMap<(), (String, Look)>> {
        self.system(System::Setup, |mut tx| async move {
            let two: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM organizations LIMIT 2")
                .fetch_all(tx.connection())
                .await?;
            let &[only] = two.as_slice() else {
                return Ok((tx.anywhere(), HashMap::new()));
            };
            let tx = tx.anywhere();
            let mut inside = tx.in_organization(OrganizationId::from_uuid(only)).await?;
            let row = sqlx::query("SELECT title::text AS title FROM organizations WHERE id = $1")
                .bind(only)
                .fetch_one(inside.connection())
                .await?;
            let Called(title) = row.try_get("title")?;
            let look = inside.look_set(None).await?;
            Ok((inside.anywhere(), HashMap::from([((), (title, look))])))
        })
        .await
    }
}

/// A picture as the store is handed it. It reads none of its bytes.
#[cfg(test)]
fn picture(which: u8) -> NewPicture {
    NewPicture {
        png: vec![which; 64],
        width: 16,
        height: u32::from(which),
    }
}

#[cfg(test)]
mod tests {
    use hallkeep_core::{Management, Waiting};

    use super::*;
    use crate::manage::tests::inside;
    use crate::testing::Fixture;

    fn set(light: Option<u8>, dark: Option<u8>) -> LookChange {
        LookChange {
            picture: Some(light.map(picture)),
            picture_dark: Some(dark.map(picture)),
            ..LookChange::default()
        }
    }

    #[tokio::test]
    async fn a_picture_is_given_out_for_as_long_as_a_look_names_it_and_as_its_own_organizations() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let by = inside(store, a, &a.admin).await;
        let app = Ref::Id(a.app);

        let own = store
            .change_look(&by, None, None, &set(Some(1), Some(2)))
            .await;
        let own = own.unwrap().shown;
        let (one, two) = (own.picture.unwrap(), own.picture_dark.unwrap());
        assert_eq!(
            (one.organization, one.width, one.height),
            (a.organization, 16, 1)
        );
        assert_eq!(two.height, 2);
        // The app shows them until it has one of its own, and then neither.
        let shown = |store: &Store| {
            let store = store.clone();
            async move { store.of_app(a.app).await.unwrap().unwrap().look }
        };
        assert_eq!(shown(store).await.picture_dark, Some(two.clone()));
        let change = set(Some(3), None);
        let changed = store.change_look(&by, Some(&app), None, &change).await;
        let three = changed.unwrap().shown.picture.unwrap();
        let look = shown(store).await;
        assert_eq!(
            (look.picture, look.picture_dark),
            (Some(three.clone()), None)
        );

        let bytes = |organization, hash: &str| {
            let (store, hash) = (store.clone(), hash.to_owned());
            async move { store.picture(organization, &hash).await.unwrap() }
        };
        let of_one = bytes(a.organization, &one.hash).await.unwrap();
        assert_eq!(*of_one, [1; 64]);
        // Under another organization, or none, there is nothing.
        assert_eq!(bytes(b.organization, &one.hash).await, None);
        assert_eq!(bytes(OrganizationId::new(), &one.hash).await, None);
        // What is not a hash is not asked about.
        assert_eq!(bytes(a.organization, "' OR true --").await, None);
        assert_eq!(bytes(a.organization, &one.hash.to_uppercase()).await, None);

        // What no look names any more is gone with the change. What two name stays for the other.
        let change = set(Some(3), Some(2));
        store.change_look(&by, None, None, &change).await.unwrap();
        assert_eq!(bytes(a.organization, &one.hash).await, None);
        store
            .change_look(&by, None, None, &set(None, None))
            .await
            .unwrap();
        assert_eq!(bytes(a.organization, &two.hash).await, None);
        assert!(bytes(a.organization, &three.hash).await.is_some());
        let kept = "SELECT count(*) FROM hallkeep.pictures WHERE organization_id = ";
        let kept = format!(
            "{kept}'{}' AND png IN (decode(repeat('01', 64), 'hex'), decode(repeat('02', 64), 'hex'))",
            a.organization
        );
        assert_eq!(fixture.database.value(&kept).await, "0");

        // An app that is removed takes its look, and with it what only that one named.
        store.remove_app(&by, &app, None).await.unwrap();
        assert_eq!(bytes(a.organization, &three.hash).await, None);
    }
}
