//! Apps that sign people in with SAML, as rows, and what is written down when somebody opens one (ticket
//! 32c).

use std::collections::HashMap;

use hallkeep_core::{
    Acting, AppId, EmailTold, Event, Failure, Granted, Listed, Made, MembershipId, Mention, Named,
    NewSamlApp, NewSamlKey, NotAllowed, Once, OrganizationId, Page, Permission, PersonId, Profile,
    Ref, SAML_REQUEST_KEPT, SamlAddress, SamlApp, SamlApps, SamlAttribute, SamlCertificate,
    SamlChange, SamlConnection, SamlDoes, SamlFailure, SamlIdWas, SamlNameFormat, SamlNameFrom,
    SamlNameThere, SamlNaming, SamlOpened, SamlOpening, SamlPersonId, SamlSetUp, SamlSignIn,
    SamlSigned, SamlSource, SamlStop, SamlWouldTell, SessionId, Thing,
};
use sqlx::Row;
use sqlx::postgres::PgRow;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::Store;
use crate::called::name_in;
use crate::error::{Error, Result, Taken};
use crate::manage::{before, each, id_and_name, listed, mention, missing, rows_of};
use crate::organization::expected;
use crate::scope::{AsPerson, InOrganization, System, Tx};
use crate::tries::ToNote;

#[cfg(test)]
mod by_chance;
#[cfg(test)]
mod in_a_plan;
mod names;
mod place;
mod same_id;

use crate::turns::Caller;
use names::{NameGiven, NameOf};
pub(crate) use place::{Becomes, InPlan};

impl From<SamlFailure> for Error {
    fn from(why: SamlFailure) -> Self {
        Failure::Saml(why).into()
    }
}

/// An organization, and what an app of it calls itself.
type AppCalled = (Uuid, String);

/// What somebody is called at an app.
enum Called {
    So {
        name: String,
        is_new: bool,
    },
    NoAddress,
    /// They would be called this, and somebody else is or was.
    LikeAnother(String),
}

/// What [`connection`] reads of a row `s` of `saml_connections`.
macro_rules! saml_columns {
    () => {
        " s.entity_id, s.certificates, s.checks_requests, s.name_format, s.name_from, s.name_within,
            s.name_meant_for, s.attributes, s.sources, s.signed, s.answers_anyway,
            ARRAY(SELECT pg_catalog.sha256(one) FROM unnest(s.certificates)
                WITH ORDINALITY AS o (one, place) ORDER BY place) AS fingerprints,
            ARRAY(SELECT d.address FROM saml_addresses d
                WHERE d.organization_id = s.organization_id AND d.app_id = s.app_id
                ORDER BY d.place) AS addresses,
            ARRAY(SELECT d.number FROM saml_addresses d
                WHERE d.organization_id = s.organization_id AND d.app_id = s.app_id
                ORDER BY d.place) AS numbers "
    };
}
pub(crate) use saml_columns;

/// All of an app's connection in one row, and so from one moment.
macro_rules! select_apps {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.name::text, a.title::text, a.organization_id, a.version,",
            saml_columns!(),
            "FROM saml_connections s
            JOIN apps a ON a.organization_id = s.organization_id AND a.id = s.app_id ",
            $rest
        )
    };
}

fn read_app(row: &PgRow) -> Result<SamlApp> {
    Ok(SamlApp {
        app: mention(row, ["id", "name", "title"], AppId::from_uuid)?,
        owner: OrganizationId::from_uuid(row.try_get("organization_id")?),
        version: row.try_get("version")?,
        connection: connection(row)?,
    })
}

/// From a row with [`saml_columns`].
pub(crate) fn connection(row: &PgRow) -> Result<SamlConnection> {
    let addresses: Vec<String> = row.try_get("addresses")?;
    let numbers: Vec<Option<i32>> = row.try_get("numbers")?;
    let addresses = addresses.into_iter().zip(numbers);
    let certificates: Vec<Vec<u8>> = row.try_get("certificates")?;
    let fingerprints: Vec<[u8; 32]> = row.try_get("fingerprints")?;
    let certificates = certificates.into_iter().zip(fingerprints);
    let names: Vec<String> = row.try_get("attributes")?;
    let sources: Vec<String> = row.try_get("sources")?;
    let attributes = names.into_iter().zip(sources).map(|(name, from)| {
        let from = known(SamlSource::from_word(&from))?;
        Ok(SamlAttribute { name, from })
    });
    Ok(SamlConnection {
        id: row.try_get("entity_id")?,
        addresses: addresses
            .map(|(address, number)| SamlAddress {
                address,
                number: number.and_then(|number| u16::try_from(number).ok()),
            })
            .collect(),
        certificates: certificates
            .map(|(der, fingerprint)| SamlCertificate { der, fingerprint })
            .collect(),
        checks_requests: row.try_get("checks_requests")?,
        naming: SamlNaming {
            format: known(SamlNameFormat::from_word(row.try_get("name_format")?))?,
            from: known(SamlNameFrom::from_word(row.try_get("name_from")?))?,
            within: row.try_get("name_within")?,
            meant_for: row.try_get("name_meant_for")?,
        },
        attributes: attributes.collect::<Result<_>>()?,
        signed: known(SamlSigned::from_word(row.try_get("signed")?))?,
        answers_anyway: row.try_get("answers_anyway")?,
    })
}

/// What there is an end to writing down of somebody who is not let in.
fn not_let_in(what: &'static str, granted: &Granted) -> ToNote {
    ToNote {
        what,
        owner: Some(granted.place().organization),
        app: Some(granted.app().id),
        person: Some(granted.person()),
        from: None,
    }
}

/// A word that a later version wrote is none that this one can go by.
fn known<T>(word: Option<T>) -> Result<T> {
    word.ok_or_else(|| Failure::Fault.into())
}

impl Store {
    async fn saml_apps(self, called: Vec<AppCalled>) -> Result<HashMap<AppCalled, Vec<SamlApp>>> {
        let (owners, ids): (Vec<Uuid>, Vec<String>) = called.into_iter().unzip();
        let (owners, ids) = (&owners, &ids);
        self.system(System::FindApp, |mut tx| async move {
            // Whatever Postgres last counted, it joins only the few that were found. Among them can be the app
            // of one organization that has the id asked for of another, and nobody is given that one.
            let rows = sqlx::query(select_apps!(
                "WHERE s.app_id = ANY (ARRAY(SELECT app_id FROM saml_connections
                        WHERE organization_id = ANY ($1) AND entity_id = ANY ($2)))
                    AND a.id = ANY (ARRAY(SELECT app_id FROM saml_connections
                        WHERE organization_id = ANY ($1) AND entity_id = ANY ($2)))
                ORDER BY a.id"
            ))
            .bind(owners)
            .bind(ids)
            .fetch_all(tx.connection())
            .await?;
            let mut found: HashMap<AppCalled, Vec<SamlApp>> = HashMap::new();
            for row in &rows {
                let app = read_app(row)?;
                let called = (app.owner.as_uuid(), app.connection.id.clone());
                found.entry(called).or_default().push(app);
            }
            Ok((tx, found))
        })
        .await
    }

    /// Which of these apps have a connection for SAML, and whose they are.
    pub(crate) async fn owners_of_saml_apps(
        &self,
        apps: Vec<Uuid>,
    ) -> Result<HashMap<Uuid, OrganizationId>> {
        let apps = &apps;
        self.system(System::FindApp, |mut tx| async move {
            let owners =
                "SELECT app_id, organization_id FROM saml_connections WHERE app_id = ANY ($1)";
            let owners: Vec<(Uuid, Uuid)> = sqlx::query_as(owners)
                .bind(apps)
                .fetch_all(tx.connection())
                .await?;
            let owner = |(app, owner)| (app, OrganizationId::from_uuid(owner));
            Ok((tx, owners.into_iter().map(owner).collect()))
        })
        .await
    }

    async fn saml_apps_by_id(
        self,
        asked: Vec<(Uuid, Uuid)>,
    ) -> Result<HashMap<(Uuid, Uuid), SamlApp>> {
        let ids: Vec<_> = asked.into_iter().map(|(_, id)| id).collect();
        let ids = &ids;
        self.system(System::FindApp, |mut tx| async move {
            let apps = sqlx::query(select_apps!(
                "WHERE s.app_id = ANY ($1) AND a.id = ANY ($1)"
            ));
            let rows = apps.bind(ids).fetch_all(tx.connection()).await?;
            let mut found = HashMap::new();
            for row in &rows {
                let app = read_app(row)?;
                found.insert((app.owner.as_uuid(), app.app.id.as_uuid()), app);
            }
            Ok((tx, found))
        })
        .await
    }
}

impl SamlApps for Store {
    async fn saml_apps_called(&self, owner: OrganizationId, id: &str) -> Result<Vec<SamlApp>> {
        // Postgres would refuse it, and with it whatever others ask for at this moment.
        if id.contains('\0') {
            return Ok(Vec::new());
        }
        let called = (owner.as_uuid(), id.to_owned());
        let found = self.together(|store| &store.pages.saml_apps, called, Self::saml_apps);
        Ok(found.await?.unwrap_or_default())
    }

    async fn saml_app_to_open(&self, owner: OrganizationId, app: AppId) -> Result<Option<SamlApp>> {
        let asked = (owner.as_uuid(), app.as_uuid());
        self.together(
            |store| &store.pages.saml_apps_by_id,
            asked,
            Self::saml_apps_by_id,
        )
        .await
    }

    async fn saml_app(&self, by: &Acting, app: &Ref<AppId>) -> Result<SamlApp> {
        self.read(by, |mut tx| async move {
            let app = tx.saml_app(app).await?;
            Ok((tx, app))
        })
        .await
    }

    async fn add_saml_app(
        &self,
        by: &Acting,
        new: &NewSamlApp,
        key: &NewSamlKey,
        once: Option<&Once>,
        now: OffsetDateTime,
    ) -> Result<Made<SamlApp>> {
        self.change(by, Permission::ManageApps, |mut tx, own| async move {
            let id = AppId::new();
            if let Some(id) = tx.once(by, once, id.as_uuid(), now).await? {
                let app = tx.saml_app(&Ref::Id(AppId::from_uuid(id))).await;
                return Ok((tx, before(app)?));
            }
            tx.hold_places(&[(None, &new.connection)]).await?;
            let shares = tx.add_saml(by, id, new).await?;
            tx.tell_shared_ids(by, &own, vec![shares]).await?;
            tx.begin_saml(by, key, now).await?;
            let app = tx.saml_app(&Ref::Id(id)).await?;
            Ok((tx, Made::Now(app)))
        })
        .await
    }

    async fn change_saml_app(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &SamlChange,
    ) -> Result<SamlApp> {
        self.change(by, Permission::ManageApps, |mut tx, own| async move {
            let (is, shares) = tx.change_saml(by, app, version, change).await?;
            tx.tell_shared_ids(by, &own, shares.into_iter().collect())
                .await?;
            Ok((tx, is))
        })
        .await
    }

    async fn saml_would(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        change: &SamlChange,
    ) -> Result<SamlDoes> {
        self.read(by, |mut tx| async move {
            let does = tx
                .saml_change_would(app, change, &InPlan::default())
                .await?;
            Ok((tx, does))
        })
        .await
    }

    async fn saml_same_id(&self, by: &Acting, app: AppId) -> Result<Vec<(Mention<AppId>, bool)>> {
        self.read(by, |mut tx| async move {
            let rows = sqlx::query(
                "SELECT a.id, a.name::text, a.title::text, EXISTS (SELECT FROM saml_other_accounts o
                    WHERE o.organization_id = $1 AND o.entity_id = c.entity_id
                        AND ((o.app_id = $2 AND o.other_app_id = a.id)
                            OR (o.app_id = a.id AND o.other_app_id = $2))) AS another_account
                FROM saml_connections this
                JOIN saml_connections c ON c.organization_id = $1 AND c.entity_id = this.entity_id
                    AND c.app_id <> $2
                JOIN apps a ON a.organization_id = $1 AND a.id = c.app_id
                WHERE this.organization_id = $1 AND this.app_id = $2 ORDER BY a.id",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .fetch_all(tx.connection())
            .await?;
            let read = |row: &PgRow| {
                let app = mention(row, ["id", "name", "title"], AppId::from_uuid)?;
                Ok((app, row.try_get("another_account")?))
            };
            let same = rows.iter().map(read).collect::<Result<_>>()?;
            Ok((tx, same))
        })
        .await
    }

    async fn saml_person_ids(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        page: Page<MembershipId>,
    ) -> Result<Listed<SamlPersonId>> {
        self.read(by, |mut tx| async move {
            let app = tx.saml_app(app).await?.app.id;
            let rows = sqlx::query(
                "SELECT m.id, m.name::text, i.called FROM saml_person_ids i
                JOIN memberships m ON m.organization_id = $1 AND m.id = i.membership_id
                WHERE i.organization_id = $1 AND i.app_id = $2
                    AND ($3::uuid IS NULL OR i.membership_id > $3)
                ORDER BY i.membership_id LIMIT $4",
            )
            .bind(tx.organization())
            .bind(app.as_uuid())
            .bind(page.after.map(MembershipId::as_uuid))
            .bind(rows_of(&page))
            .fetch_all(tx.connection())
            .await?;
            let read = |row: &PgRow| {
                Ok(SamlPersonId {
                    member: Named {
                        id: MembershipId::from_uuid(row.try_get("id")?),
                        name: name_in(row, "name")?,
                    },
                    id: row.try_get("called")?,
                })
            };
            let ids = listed(rows, page.limit, read)?;
            Ok((tx, ids))
        })
        .await
    }

    async fn set_saml_person_id(
        &self,
        by: &Acting,
        app: &Ref<AppId>,
        member: MembershipId,
        id: Option<&str>,
        was: &[MembershipId],
        there: Option<SamlNameThere>,
    ) -> Result<()> {
        self.change(by, Permission::ManageApps, |mut tx, own| async move {
            let held = tx.hold_app(app).await?;
            let app = tx.saml_app(&Ref::Id(held)).await?.app;
            let whom = tx.person_here(member).await?;
            // Of somebody who left it can only be taken, which frees it for others.
            if whom.ended_at.is_some() && id.is_some() {
                return Err(missing(Thing::Person));
            }
            if !own.reaches(tx.highest_of(&[member]).await?) {
                return Err(NotAllowed::AboveOwnRole.into());
            }
            let from = tx.replace_saml_person_id(app.id, member, id).await?;
            let NameGiven { had, there: held } = match id {
                Some(id) => {
                    tx.take_saml_name(app.id, id, member, from.as_deref(), there)
                        .await?
                }
                None => NameGiven::default(),
            };
            // What they have can be somebody else's by now, at another app with the same id. Then to give it
            // to them again is no less than to give it.
            if from.as_deref() != id || !had.is_empty() {
                // The member is each of these people at the app, so it takes whoever may change them.
                let all: Vec<_> = had.iter().map(|one| one.id).collect();
                if !own.reaches(tx.highest_of(&all).await?) {
                    return Err(NotAllowed::AboveOwnRole.into());
                }
                let is_open = there.is_none() && !held.is_empty();
                if is_open || had.iter().any(|one| !was.contains(&one.id)) {
                    let was = SamlIdWas {
                        app,
                        member,
                        id: id.unwrap_or_default().to_owned(),
                        was: had,
                        there: held,
                    };
                    return Err(SamlFailure::PersonIdWas(Box::new(was)).into());
                }
                let member = Named {
                    id: member,
                    name: whom.name,
                };
                // Of somebody whose name was taken out, the log does not say it again.
                let from = if whom.name_removed_at.is_some() {
                    None
                } else {
                    from
                };
                let changes = vec![SamlPersonId::change(from, id)];
                let event = Event::SamlPersonIdChanged {
                    app,
                    member,
                    was: had,
                    kept: there == Some(SamlNameThere::Kept) && !held.is_empty(),
                    there: held,
                    changes,
                };
                tx.record(by.actor(), &event).await?;
            }
            Ok((tx, ()))
        })
        .await
    }

    async fn saml_answer_too_long(&self, granted: &Granted, reference: &str) -> Result<()> {
        let one = not_let_in("saml_answer", granted);
        if !self.memory.is_noted(one, OffsetDateTime::now_utc()) {
            return Ok(());
        }
        let app = granted.app().clone();
        let event = &Event::SamlAnswerTooLong { app };
        self.as_person(granted.person(), |mut tx| async move {
            tx.record(Some(granted.place()), Some(reference), event)
                .await?;
            Ok((tx, ()))
        })
        .await
    }

    async fn open_by_saml(
        &self,
        granted: Granted,
        opening: SamlOpening<'_>,
        now: OffsetDateTime,
    ) -> Result<SamlOpened> {
        let granted = &granted;
        let session = granted.session().map(SessionId::as_uuid);
        let browser = Caller::SignedIn(session.unwrap_or_default());
        let (store, turn) = self.for_person(granted.person(), browser).await?;
        let one = not_let_in("saml_name", granted);
        // Whoever is not let in can try as often as they like.
        let is_noted = || self.memory.is_noted(one, OffsetDateTime::now_utc());
        let opened = store.as_person(granted.person(), |tx| async move {
            tx.open_by_saml(granted, opening, is_noted, now).await
        });
        let opened = opened.await;
        turn.done();
        match opened {
            // What the sign-in would have hung on is gone.
            Err(Error::Reference) => Ok(SamlOpened::Changed),
            opened => opened,
        }
    }

    async fn saml_would_tell(
        &self,
        person: PersonId,
        session: SessionId,
        owner: OrganizationId,
        app: AppId,
        through: OrganizationId,
    ) -> Result<Option<SamlWouldTell>> {
        let browser = Caller::SignedIn(session.as_uuid());
        let (store, turn) = self.for_person(person, browser).await?;
        let would = store.as_person(person, |tx| async move {
            let mut there = tx.in_organization(owner).await?;
            let app = there.saml_app(&Ref::Id(app)).await?;
            let member = sqlx::query_scalar(
                "SELECT id FROM memberships WHERE organization_id = $1 AND person_id = $2",
            )
            .bind(owner.as_uuid())
            .bind(person.as_uuid())
            .fetch_optional(there.connection())
            .await?;
            let member = member.ok_or_else(|| missing(Thing::Person))?;
            let member = MembershipId::from_uuid(member);
            let (there, would) = there.would_tell(&app, person, member, through).await?;
            Ok((there.as_person(person).await?, would))
        });
        let would = would.await;
        turn.done();
        match would {
            Err(Error::Management(Failure::NotFound(_) | Failure::Saml(_))) => Ok(None),
            would => would.map(Some),
        }
    }
}

/// An app that was added or changed, for whoever says which others have its id: see [`Tx::tell_shared_ids`].
pub(crate) struct SamlShares {
    app: Mention<AppId>,
    is: SamlConnection,
    /// How it was connected, if it was there.
    had: Option<SamlConnection>,
    /// Those of which it was said until now that they are other accounts.
    over: Vec<AppId>,
    /// Those of which it is said with this.
    apart: Vec<AppId>,
    another_account: bool,
    /// Of one that is added: all else that it is set up as.
    set_up: Option<SamlSetUp>,
}

impl SamlShares {
    fn had_id(&self) -> Option<&str> {
        self.had.as_ref().map(|had| had.id.as_str())
    }
}

impl Tx<InOrganization> {
    pub(crate) async fn saml_app(&mut self, app: &Ref<AppId>) -> Result<SamlApp> {
        let (id, name) = id_and_name(app, AppId::as_uuid);
        let row = sqlx::query(select_apps!(
            "WHERE s.organization_id = $1 AND (a.id = $2 OR a.name = $3)"
        ))
        .bind(self.organization())
        .bind(id)
        .bind(name)
        .fetch_optional(self.connection())
        .await?;
        if let Some(row) = row {
            return read_app(&row);
        }
        // An app that is not there is told as that.
        self.own_app(app).await?;
        Err(SamlFailure::AnotherWay.into())
    }

    /// How an app is connected now.
    pub(crate) async fn saml_connection(&mut self, app: AppId) -> Result<SamlConnection> {
        Ok(self.saml_app(&Ref::Id(app)).await?.connection)
    }

    /// The app alone, without the key that signs what it is told and without a word of who else has its id.
    pub(crate) async fn add_saml(
        &mut self,
        by: &Acting,
        id: AppId,
        new: &NewSamlApp,
    ) -> Result<SamlShares> {
        let app = Mention {
            id,
            name: new.name.clone(),
            title: new.title.clone(),
        };
        let address = new.launch_address.clone();
        let template = new.template.clone();
        self.create_app_rows(&[(app.clone(), address, template)])
            .await?;
        if new.needs_full_name {
            self.need_full_names(&[id]).await?;
        }
        self.save_saml_connection(id, &new.connection).await?;
        let event = Event::AppAdded { app: app.clone() };
        self.record(by.actor(), &event).await?;
        let apart = if new.another_account {
            self.say_another_account(id).await?
        } else {
            Vec::new()
        };
        Ok(SamlShares {
            app,
            is: new.connection.clone(),
            had: None,
            over: Vec::new(),
            apart,
            another_account: new.another_account,
            set_up: Some(SamlSetUp::of(new)),
        })
    }

    /// The same for one that is there. Nothing is shared by a change of nothing.
    pub(crate) async fn change_saml(
        &mut self,
        by: &Acting,
        app: &Ref<AppId>,
        version: Option<i64>,
        change: &SamlChange,
    ) -> Result<(SamlApp, Option<SamlShares>)> {
        let id = self.hold_app(app).await?;
        // Before it is read: nobody who signs in fixes its id between the look and the change.
        self.hold_saml_sign_ins(&[id]).await?;
        let was = self.saml_app(&Ref::Id(id)).await?;
        expected(version, was.version)?;
        let (becomes, changes) = was.connection.changed(change);
        self.hold_places(&[(Some(id), &becomes)]).await?;
        let mut over = Vec::new();
        if !changes.is_empty() {
            self.may_become(id, &was.connection, &becomes).await?;
            over = self.save_saml_connection(id, &becomes).await?;
            self.is_set_anew(id).await?;
            let app = was.app.clone();
            self.record(by.actor(), &Event::AppChanged { app, changes })
                .await?;
        } else if !change.another_account {
            return Ok((was, None));
        }
        let mut apart = Vec::new();
        if change.another_account {
            apart = self.say_another_account(id).await?;
            if apart.is_empty() && becomes == was.connection {
                return Ok((was, None));
            }
        }
        self.count_app_change(id).await?;
        let shares = SamlShares {
            app: was.app,
            is: becomes,
            had: Some(was.connection),
            over,
            apart,
            another_account: change.another_account,
            set_up: None,
        };
        Ok((self.saml_app(&Ref::Id(id)).await?, Some(shares)))
    }

    /// Whether people were sent to the app before says nothing of it as it is from now on. An app with OpenID
    /// Connect has this beside its connection, and this one holds the app itself already.
    async fn is_set_anew(&mut self, app: AppId) -> Result<()> {
        sqlx::query(
            "UPDATE apps SET set_at = clock_timestamp() WHERE organization_id = $1 AND id = $2",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .execute(self.connection())
        .await?;
        Ok(())
    }

    /// What a change would bring with it, with what comes beside it in the same plan: see
    /// [`SamlApps::saml_would`].
    pub(crate) async fn saml_change_would(
        &mut self,
        app: &Ref<AppId>,
        change: &SamlChange,
        beside: &InPlan,
    ) -> Result<SamlDoes> {
        let was = self.saml_app(app).await?;
        self.saml_would(&was, change, beside).await
    }

    /// The connection as it becomes. Its addresses go first, or those that it had would meet those of an app
    /// with the id that it gets. Gives the apps of which it was said that this one is another account, or the
    /// other way round, and which it no longer is with an address that it did not have.
    async fn save_saml_connection(
        &mut self,
        app: AppId,
        is: &SamlConnection,
    ) -> Result<Vec<AppId>> {
        let addresses = each(&is.addresses, |one| one.address.clone());
        let over = self.end_other_accounts(app, &is.id, &addresses).await?;
        sqlx::query("DELETE FROM saml_addresses WHERE organization_id = $1 AND app_id = $2")
            .bind(self.organization())
            .bind(app.as_uuid())
            .execute(self.connection())
            .await?;
        sqlx::query(
            "INSERT INTO saml_connections (organization_id, app_id, entity_id, certificates,
                checks_requests, name_format, name_from, name_within, name_meant_for, attributes,
                sources, signed, answers_anyway)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            ON CONFLICT (organization_id, app_id) DO UPDATE SET entity_id = excluded.entity_id,
                certificates = excluded.certificates, checks_requests = excluded.checks_requests,
                name_format = excluded.name_format, name_from = excluded.name_from,
                name_within = excluded.name_within, name_meant_for = excluded.name_meant_for,
                attributes = excluded.attributes, sources = excluded.sources,
                signed = excluded.signed, answers_anyway = excluded.answers_anyway",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(&is.id)
        .bind(each(&is.certificates, |one| one.der.clone()))
        .bind(is.checks_requests)
        .bind(is.naming.format.as_str())
        .bind(is.naming.from.as_str())
        .bind(&is.naming.within)
        .bind(&is.naming.meant_for)
        .bind(each(&is.attributes, |one| one.name.clone()))
        .bind(each(&is.attributes, |one| one.from.as_str()))
        .bind(is.signed.as_str())
        .bind(is.answers_anyway)
        .execute(self.connection())
        .await?;
        sqlx::query(
            "INSERT INTO saml_app_ids AS k (organization_id, entity_id, app_id, addresses, attributes)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (organization_id, entity_id, app_id) DO UPDATE SET
                attributes = excluded.attributes,
                addresses = k.addresses || ARRAY(SELECT new FROM unnest(excluded.addresses) AS new
                    WHERE new <> ALL (k.addresses))",
        )
        .bind(self.organization())
        .bind(&is.id)
        .bind(app.as_uuid())
        .bind(&addresses)
        .bind(each(&is.attributes, SamlAttribute::shown))
        .execute(self.connection())
        .await?;
        let added = sqlx::query(
            "INSERT INTO saml_addresses (organization_id, app_id, entity_id, place, address, number)
            SELECT $1, $2, $3, place, address, number
            FROM unnest($4::text[], $5::int[]) WITH ORDINALITY AS new (address, number, place)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(&is.id)
        .bind(addresses)
        .bind(each(&is.addresses, |one| one.number.map(i32::from)))
        .execute(self.connection())
        .await;
        match added.map_err(Error::from) {
            Err(Error::Taken(Taken::SamlAddress)) => Err(SamlFailure::AddressTaken.into()),
            added => added.map(|_| over),
        }
    }

    /// Gives what the person was called at the app before, if it was anything of their own.
    async fn replace_saml_person_id(
        &mut self,
        app: AppId,
        member: MembershipId,
        id: Option<&str>,
    ) -> Result<Option<String>> {
        if id.is_some_and(|id| id.contains(char::is_control)) {
            return Err(SamlFailure::PersonIdUnfit.into());
        }
        let was: Option<String> = sqlx::query_scalar(
            "DELETE FROM saml_person_ids
            WHERE organization_id = $1 AND app_id = $2 AND membership_id = $3 RETURNING called",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        let Some(id) = id else {
            return Ok(was);
        };
        // What another member would be called without one of their own, also by an app that is set to the
        // other of the two, since it can be set anew. Of whoever left, `take_saml_name` asks. What an app called
        // somebody before it came here is nobody else's, also after they left.
        let anothers: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM memberships m
                    WHERE m.organization_id = $1 AND m.id <> $2 AND m.ended_at IS NULL
                        AND m.address_key = saml_fold($3))
                OR EXISTS (SELECT FROM subjects s
                    WHERE s.organization_id = $1 AND s.subject::text = saml_fold($3)
                        AND s.person_id <> (SELECT person_id FROM memberships
                            WHERE organization_id = $1 AND id = $2)
                        AND NOT EXISTS (SELECT FROM memberships m WHERE m.organization_id = $1
                            AND m.person_id = s.person_id AND m.ended_at IS NOT NULL))
                OR EXISTS (SELECT FROM app_person_ids i
                    WHERE i.organization_id = $1 AND i.app_id = $4
                        AND i.folded = saml_fold($3)
                        AND i.person_id <> (SELECT person_id FROM memberships
                            WHERE organization_id = $1 AND id = $2))",
        )
        .bind(self.organization())
        .bind(member.as_uuid())
        .bind(id)
        .bind(app.as_uuid())
        .fetch_one(self.connection())
        .await?;
        if anothers {
            return Err(SamlFailure::PersonIdTaken.into());
        }
        let kept = sqlx::query(
            "INSERT INTO saml_person_ids (organization_id, app_id, membership_id, called)
            VALUES ($1, $2, $3, $4)",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(member.as_uuid())
        .bind(id)
        .execute(self.connection())
        .await;
        match kept.map_err(Error::from) {
            Err(Error::Taken(Taken::SamlPersonId)) => Err(SamlFailure::PersonIdTaken.into()),
            Err(Error::Invalid { .. }) => Err(SamlFailure::PersonIdUnfit.into()),
            kept => kept.map(|_| was),
        }
    }

    /// What this person is called at the app, and whether the app is told that for the first time. They need not
    /// belong to the organization, which is the app's.
    async fn called_at(
        &mut self,
        app: &SamlApp,
        person: PersonId,
        profile: &Profile,
    ) -> Result<Called> {
        let kept: Option<String> = sqlx::query_scalar(
            "SELECT i.called FROM saml_person_ids i
            JOIN memberships m ON m.organization_id = $1 AND m.id = i.membership_id
            WHERE i.organization_id = $1 AND i.app_id = $2 AND m.person_id = $3",
        )
        .bind(self.organization())
        .bind(app.app.id.as_uuid())
        .bind(person.as_uuid())
        .fetch_optional(self.connection())
        .await?;
        // Also what they were given can be somebody else's by now, at another app with the same id.
        let own = kept.or_else(|| match app.connection.naming.from {
            SamlNameFrom::Address => profile.address.clone(),
            SamlNameFrom::PermanentId => profile.subject.clone(),
        });
        let Some(name) = own else {
            return Ok(Called::NoAddress);
        };
        let whose = self.whose_saml_name(app.app.id, &name, person.as_uuid());
        Ok(match whose.await? {
            NameOf::Theirs => Called::So {
                name,
                is_new: false,
            },
            NameOf::Nobody => Called::So { name, is_new: true },
            NameOf::Another => Called::LikeAnother(name),
        })
    }

    /// Whether this is the first answer to the request. Of two at once, the second waits here.
    async fn answer_saml_request(
        &mut self,
        app: AppId,
        request: &str,
        now: OffsetDateTime,
    ) -> Result<bool> {
        let noted = sqlx::query(
            "INSERT INTO saml_requests (organization_id, app_id, hash, expires_at)
            VALUES ($1, $2, sha256(convert_to($3, 'UTF8')), $4) ON CONFLICT DO NOTHING",
        )
        .bind(self.organization())
        .bind(app.as_uuid())
        .bind(request)
        .bind(now + SAML_REQUEST_KEPT)
        .execute(self.connection())
        .await?;
        Ok(noted.rows_affected() == 1)
    }
}

impl Tx<InOrganization> {
    /// What keeps a member of the organization out of its own app, whom the decision lets in: the same that
    /// [`Tx::open_by_saml`] finds, without a word of it written down.
    pub(crate) async fn stops_at_saml(
        mut self,
        app: AppId,
        member: MembershipId,
    ) -> Result<(Self, Option<SamlStop>)> {
        let here = OrganizationId::from_uuid(self.organization());
        let person = sqlx::query_scalar(
            "SELECT person_id FROM memberships WHERE organization_id = $1 AND id = $2",
        )
        .bind(here.as_uuid())
        .bind(member.as_uuid())
        .fetch_one(self.connection())
        .await?;
        let app = self.saml_app(&Ref::Id(app)).await?;
        let (tx, would) = self
            .would_tell(&app, PersonId::from_uuid(person), member, here)
            .await?;
        Ok((tx, would.stop))
    }

    /// What one of the organization's own app would be told of a member who comes `through` this organization or
    /// another, whatever the decision says of them.
    async fn would_tell(
        self,
        app: &SamlApp,
        person: PersonId,
        member: MembershipId,
        through: OrganizationId,
    ) -> Result<(Self, SamlWouldTell)> {
        let here = OrganizationId::from_uuid(self.organization());
        let mut tx = self.as_person(person).await?;
        let profile = tx.profile(here, Some(app.app.id), Some(through)).await?;
        let mut tx = tx.in_organization(here).await?;
        // A permanent id is made as they come, so nobody can have it yet.
        let is_made_then = app.connection.naming.from == SamlNameFrom::PermanentId;
        let (name, stop) = match tx.called_at(app, person, &profile).await? {
            Called::So { name, .. } => (Some(name), None),
            Called::NoAddress => (None, (!is_made_then).then_some(SamlStop::AddressNeeded)),
            Called::LikeAnother(name) => {
                let had = tx.who_had_saml_name(app.app.id, &name, person.as_uuid());
                let (mut was, elsewhere) = had.await?;
                was.retain(|one| one.id != member);
                (
                    Some(name),
                    Some(SamlStop::NameOfSomeoneElse { was, elsewhere }),
                )
            }
        };
        let would = SamlWouldTell {
            profile,
            name,
            stop,
        };
        Ok((tx, would))
    }
}

impl Tx<AsPerson> {
    /// First what can turn out to be over, so that nothing has to be taken back.
    async fn open_by_saml(
        mut self,
        granted: &Granted,
        opening: SamlOpening<'_>,
        is_noted: impl Fn() -> bool,
        now: OffsetDateTime,
    ) -> Result<(Self, SamlOpened)> {
        let (person, owner) = (granted.person(), granted.app_owner());
        let Some(session) = self.holds_session(granted).await? else {
            return Ok((self, SamlOpened::SessionOver));
        };
        self.create_subject(owner).await?;
        let through = Some(granted.place().organization);
        let profile = self.profile(owner, Some(granted.app().id), through).await?;

        let mut there = self.in_organization(owner).await?;
        there
            .hold_saml_connection(granted.app().id, granted.place().organization)
            .await?;
        let app = match there.saml_app(&Ref::Id(granted.app().id)).await {
            Ok(app) => app,
            // Somebody has just removed it, or its connection.
            Err(Error::Management(Failure::NotFound(_) | Failure::Saml(_))) => {
                return Ok((there.as_person(person).await?, SamlOpened::AddressGone));
            }
            Err(error) => return Err(error),
        };
        let gone = |address| !app.connection.has_address(address);
        if opening.address.is_some_and(gone) {
            return Ok((there.as_person(person).await?, SamlOpened::AddressGone));
        }
        let called = there.called_at(&app, person, &profile).await?;
        let mut tx = there.as_person(person).await?;
        let mut attributes = app.connection.attributes.iter();
        let is_asked = attributes.any(|one| one.from == SamlSource::Address);
        // Whoever is not let in under the name of somebody else has nothing to say first.
        let wants_address = match called {
            Called::So { .. } => is_asked,
            Called::NoAddress => true,
            Called::LikeAnother(_) => false,
        };
        // Everybody, as on the way to an app with OpenID Connect.
        if opening.may_ask
            && wants_address
            && tx.email_told(granted.place().organization).await? == Some(EmailTold::NotSaid)
            && !tx.leaves_address_out(session, app.app.id).await?
        {
            return Ok((tx, SamlOpened::AddressNotSaid));
        }
        let (name, is_new) = match called {
            Called::So { name, is_new } => (name, is_new),
            Called::NoAddress => return Ok((tx, SamlOpened::NoAddress)),
            Called::LikeAnother(name) => {
                if is_noted() {
                    tx = tx.name_refused(granted, &name, opening.reference).await?;
                }
                return Ok((tx, SamlOpened::AnothersName));
            }
        };

        if let Some((request, browser)) = &opening.answers {
            let mut before = tx.enter(System::SignIn).await?;
            let answered = before.answer_request(*request, browser, now).await?;
            tx = before.as_person(person).await?;
            if !answered {
                return Ok((tx, SamlOpened::RequestOver));
            }
        }
        if let Some(request) = opening.request {
            let mut there = tx.in_organization(owner).await?;
            let is_first = there.answer_saml_request(app.app.id, request, now).await?;
            tx = there.as_person(person).await?;
            if !is_first {
                return Ok((tx, SamlOpened::SentAgain));
            }
        }
        // Last, so that nothing counts as said to an app that was not. What fails after it undoes it.
        if is_new {
            let mut there = tx.in_organization(owner).await?;
            let is_theirs = there.begin_saml_name(app.app.id, &name, person.as_uuid());
            let is_theirs = is_theirs.await?;
            tx = there.as_person(person).await?;
            if !is_theirs {
                if is_noted() {
                    tx = tx.name_refused(granted, &name, opening.reference).await?;
                }
                return Ok((tx, SamlOpened::AnothersName));
            }
        }
        let session = tx.start_app_session(granted).await?;
        let (session, sign_in) = session.ok_or(Error::Reference)?;
        // The app has all that it gets, so it stands with those that have used their code.
        tx.make_room_beside(session).await?;
        let mut told = vec![name.clone()];
        told.extend(profile.address.clone().filter(|_| is_asked));
        tx.addresses_told(session, &told).await?;
        let email = if is_asked || profile.address.as_ref() == Some(&name) {
            tx.email_told(granted.place().organization).await?
        } else {
            None
        };
        let (mut tx, login) = tx.login_of(granted).await?;
        let event = Event::AppOpened {
            app: granted.app().clone(),
            scopes: Vec::new(),
            email,
            sign_in: Some(sign_in),
            with: granted.proofs().iter().map(|proof| proof.proven).collect(),
            login,
            not_kept: opening.not_kept.to_vec(),
        };
        tx.record(Some(granted.place()), None, &event).await?;
        let opened = SamlSignIn {
            app,
            profile,
            name,
            sign_in,
        };
        Ok((tx, SamlOpened::Opened(Box::new(opened))))
    }

    /// Writes down that a name waits for a word, and whose it was where that is the organization's to know.
    async fn name_refused(
        mut self,
        granted: &Granted,
        name: &str,
        reference: &str,
    ) -> Result<Self> {
        let (person, place) = (granted.person(), granted.place());
        let (mut was, mut elsewhere) = (Vec::new(), false);
        if place.organization == granted.app_owner() {
            let mut there = self.in_organization(place.organization).await?;
            let had = there.who_had_saml_name(granted.app().id, name, person.as_uuid());
            (was, elsewhere) = had.await?;
            was.retain(|one| one.id != place.membership);
            self = there.as_person(person).await?;
        }
        let event = Event::SamlNameRefused {
            app: granted.app().clone(),
            was,
            elsewhere,
        };
        self.record(Some(place), Some(reference), &event).await?;
        Ok(self)
    }
}

#[cfg(test)]
pub(crate) use tests::{every_change, key as key_of};

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use hallkeep_core::{
        ApprovalFailure, Approvals, Decision, Means, NotKept, PendingRequest, RequestId, Risk,
        Role, SamlKeyId, SamlLogins, SamlSignsFor, SealedSamlKey, Sessions, Visitor, Waiting, Yes,
        decide_access,
    };
    use time::Duration;
    use tokio::sync::Barrier;
    use tokio::task::JoinSet;

    use super::*;
    use crate::approvals::to_ask;
    use crate::manage::tests::{agent, inside};
    use crate::testing::{Fixture, Member, Side, open};

    const BROWSER: [u8; 32] = [7; 32];
    pub(super) const ANSWERS: &str = "https://notes.example.com/saml";
    pub(super) const PAGE: Page<MembershipId> = Page {
        after: None,
        limit: 50,
    };

    pub(super) fn now() -> OffsetDateTime {
        OffsetDateTime::now_utc().truncate_to_microsecond()
    }

    fn at(address: &str) -> SamlAddress {
        SamlAddress {
            address: address.to_owned(),
            number: None,
        }
    }

    pub(super) fn filled(name: &str, from: SamlSource) -> SamlAttribute {
        SamlAttribute {
            name: name.to_owned(),
            from,
        }
    }

    pub(super) fn connection(id: &str, address: &str) -> SamlConnection {
        SamlConnection {
            id: id.to_owned(),
            addresses: vec![at(address)],
            certificates: Vec::new(),
            checks_requests: false,
            naming: SamlNaming {
                format: SamlNameFormat::Email,
                from: SamlNameFrom::Address,
                within: None,
                meant_for: None,
            },
            attributes: vec![filled("name", SamlSource::Name)],
            signed: SamlSigned::Both,
            answers_anyway: false,
        }
    }

    pub(super) fn new(name: &str, connection: SamlConnection) -> NewSamlApp {
        NewSamlApp {
            name: name.to_owned(),
            title: name.to_uppercase(),
            launch_address: None,
            needs_full_name: false,
            template: None,
            connection,
            another_account: false,
        }
    }

    pub(crate) fn key(organization: OrganizationId) -> NewSamlKey {
        NewSamlKey {
            organization,
            id: SamlKeyId::new(),
            certificate: b"certificate".to_vec(),
            ends_at: now() + Duration::days(1825),
            private_key: SealedSamlKey(b"sealed".to_vec()),
        }
    }

    pub(super) async fn add(store: &Store, by: &Acting, new: &NewSamlApp) -> Result<SamlApp> {
        let key = key(by.organization());
        let made = store.add_saml_app(by, new, &key, None, now()).await?;
        Ok(made.into_inner())
    }

    /// An app that has SAML and nothing else.
    pub(crate) async fn one_with_saml(store: &Store, by: &Acting) -> AppId {
        let one = new(
            "saml-alone",
            connection("https://alone.example.com", ANSWERS),
        );
        add(store, by, &one).await.unwrap().app.id
    }

    /// One in which each organization shows of its people the address that is theirs.
    pub(super) async fn shown() -> Fixture {
        let fixture = Fixture::create().await;
        // As if they had joined with it: nobody but the person says so otherwise.
        let show = "SET session_replication_role = replica;
            UPDATE memberships m SET address = e.address, address_said = true FROM person_emails e
            WHERE e.person_id = m.person_id;
            DELETE FROM saml_person_ids";
        fixture.database.run(show).await;
        fixture.write_who_left().await;
        fixture
    }

    /// The app that the fixture has, which people have access to, with this connection.
    pub(super) async fn of_the_fixture(
        fixture: &Fixture,
        side: &Side,
        change: &SamlChange,
    ) -> SamlApp {
        let by = Acting::operator(side.organization);
        let app = Ref::Id(side.app);
        let store = &fixture.store;
        store
            .change_saml_app(&by, &app, None, change)
            .await
            .unwrap()
    }

    pub(super) async fn admin(fixture: &Fixture, side: &Side) -> Acting {
        inside(&fixture.store, side, &side.admin).await
    }

    /// Gives the member the role of an owner, as if they had it all along.
    pub(super) async fn is_owner(fixture: &Fixture, who: &Member) {
        let a = &fixture.a;
        let owner = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{}', '{}')",
            a.organization, who.membership, a.roles.owner
        );
        fixture.database.run(owner).await;
    }

    /// An agent that does as much as an owner.
    pub(super) async fn agent_of_owners(
        store: &Store,
        side: &Side,
        name: &str,
        hash: [u8; 32],
    ) -> Acting {
        use hallkeep_core::{Management, decide_key};

        let mut new = crate::manage::tests::key(name, hash);
        new.role = Some(Role::Owner);
        let by = Acting::operator(side.organization);
        store.add_key(&by, &new, None, now()).await.unwrap();
        decide_key(store, hash, now()).await.unwrap().unwrap()
    }

    pub(super) fn waits<T: std::fmt::Debug>(done: Result<T>) -> hallkeep_core::Asked {
        match done {
            Err(Error::Management(Failure::Approval(ApprovalFailure::Waits(asked)))) => *asked,
            other => panic!("{other:?}"),
        }
    }

    pub(crate) async fn every_change(walk: &mut crate::changes::Walk<'_>) {
        let (store, by, side) = (walk.store, walk.by, walk.side);
        let app = Ref::Id(side.app);
        let one = new("notes", connection("https://notes.example.com", ANSWERS));
        let key = key(side.organization);
        let done = store.add_saml_app(by, &one, &key, None, now());
        walk.did("add_saml_app", done.await).await;
        let change = SamlChange {
            signed: Some(SamlSigned::Answer),
            ..SamlChange::default()
        };
        let done = store.change_saml_app(by, &app, None, &change).await;
        walk.did("change_saml_app", done).await;
        let member = side.member.membership;
        let done = store.set_saml_person_id(by, &app, member, Some("robin"), &[], None);
        walk.did("set_saml_person_id", done.await).await;
    }

    #[tokio::test]
    async fn an_app_is_as_it_was_saved_and_no_other_organization_sees_it() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (in_a, in_b) = (admin(&fixture, a).await, admin(&fixture, b).await);
        let mut wants = connection("https://notes.example.com", ANSWERS);
        wants.addresses.push(SamlAddress {
            address: "https://notes.example.com/two".to_owned(),
            number: Some(7),
        });
        // What Postgres makes of them has to be SHA-256 as everybody knows it.
        let fingerprint = |hex: &str| -> [u8; 32] {
            let two = hex.as_bytes().chunks(2);
            let two = two.map(|two| std::str::from_utf8(two).unwrap());
            let bytes: Vec<_> = two
                .map(|two| u8::from_str_radix(two, 16).unwrap())
                .collect();
            bytes.try_into().unwrap()
        };
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let nothing = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        for (der, hex) in [(&b"abc"[..], abc), (b"", nothing)] {
            wants.certificates.push(SamlCertificate {
                der: der.to_vec(),
                fingerprint: fingerprint(hex),
            });
        }
        wants.checks_requests = true;
        wants.naming = SamlNaming {
            format: SamlNameFormat::Persistent,
            from: SamlNameFrom::PermanentId,
            within: Some("T1".to_owned()),
            meant_for: Some("https://notes.example.com".to_owned()),
        };
        wants.attributes = SamlSource::ALL
            .iter()
            .map(|from| filled(&format!("urn:{}=1", from.as_str()), *from))
            .collect();
        wants.signed = SamlSigned::Assertion;
        wants.answers_anyway = true;

        let app = add(store, &in_a, &new("notes", wants.clone()))
            .await
            .unwrap();
        assert_eq!(app.connection, wants);
        assert_eq!(app.owner, a.organization);
        for by_which in [Ref::Id(app.app.id), Ref::Name("notes".to_owned())] {
            assert_eq!(store.saml_app(&in_a, &by_which).await, Ok(app.clone()));
        }
        let called = store.saml_apps_called(a.organization, &wants.id).await;
        assert_eq!(called, Ok(vec![app.clone()]));

        // R17.
        let here = Ref::Id(app.app.id);
        assert_eq!(
            store.saml_apps_called(b.organization, &wants.id).await,
            Ok(vec![])
        );
        let none = || Err(missing(Thing::App));
        assert_eq!(store.saml_app(&in_b, &here).await, none());
        let change = SamlChange {
            signed: Some(SamlSigned::Both),
            ..SamlChange::default()
        };
        assert_eq!(
            store.change_saml_app(&in_b, &here, None, &change).await,
            none()
        );
        let member = b.member.membership;
        let set = store
            .set_saml_person_id(&in_b, &here, member, Some("x"), &[], None)
            .await;
        assert_eq!(set, Err(missing(Thing::App)));
        let theirs = store
            .set_saml_person_id(&in_a, &here, member, Some("x"), &[], None)
            .await;
        assert_eq!(theirs, Err(missing(Thing::Person)));
        assert!(store.saml_person_ids(&in_b, &here, PAGE).await.is_err());
        assert_eq!(store.saml_app(&in_a, &here).await, Ok(app.clone()));

        // What nobody can call themselves is no question for Postgres.
        assert_eq!(
            store.saml_apps_called(a.organization, "a\0b").await,
            Ok(vec![])
        );

        // One change counts once, and none that changes nothing.
        let (first, second) = (Some(app.version), app.version + 1);
        let is = store
            .change_saml_app(&in_a, &here, first, &change)
            .await
            .unwrap();
        assert_eq!(
            (is.version, is.connection.signed),
            (second, SamlSigned::Both)
        );
        let old = store.change_saml_app(&in_a, &here, first, &change).await;
        assert_eq!(old, Err(Failure::VersionOld(second).into()));
        let same = store
            .change_saml_app(&in_a, &here, Some(second), &change)
            .await;
        assert_eq!(same, Ok(is));
        let log = "SELECT count(*)::text FROM audit_log WHERE kind = 'app_changed'";
        assert_eq!(fixture.database.value(log.to_owned()).await, "1");

        // An app that signs in another way is told as that.
        fixture.database.run("DELETE FROM saml_connections").await;
        let other = store.saml_app(&in_a, &Ref::Id(a.app)).await;
        assert_eq!(other, Err(SamlFailure::AnotherWay.into()));
    }

    /// Refusal R34.
    #[tokio::test]
    async fn two_apps_with_one_id_have_no_address_in_common() {
        let fixture = Fixture::create().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let (by, in_b) = (admin(&fixture, a).await, admin(&fixture, b).await);
        let slack = "https://slack.example.com";
        let [one, two] = [
            "https://one.example.com/saml",
            "https://two.example.com/saml",
        ];
        let first = add(store, &by, &new("one", connection(slack, one)))
            .await
            .unwrap();
        let taken = || Err(SamlFailure::AddressTaken.into());
        assert_eq!(
            add(store, &by, &new("two", connection(slack, one))).await,
            taken()
        );
        // Another case is another address, which no request for this one leads to.
        let second = add(store, &by, &new("two", connection(slack, two)))
            .await
            .unwrap();
        let both = store.saml_apps_called(a.organization, slack).await.unwrap();
        assert_eq!(both, [first.clone(), second.clone()]);
        // An id of its own, or an organization of its own, and the address is free.
        let own = connection("https://own.example.com", one);
        let third = add(store, &by, &new("three", own)).await.unwrap();
        add(store, &in_b, &new("one", connection(slack, one)))
            .await
            .unwrap();

        let second = Ref::Id(second.app.id);
        let addresses = |all: &[&str]| SamlChange {
            addresses: Some(all.iter().map(|one| at(one)).collect()),
            ..SamlChange::default()
        };
        let becomes = SamlChange {
            id: Some(slack.to_owned()),
            ..SamlChange::default()
        };
        for (app, change) in [
            (&second, addresses(&[two, one])),
            (&second, addresses(&[one])),
            (&second, addresses(&[two, two])),
            (&Ref::Id(third.app.id), becomes),
        ] {
            let before = store.saml_app(&by, app).await;
            assert_eq!(
                store.change_saml_app(&by, app, None, &change).await,
                taken()
            );
            assert_eq!(store.saml_app(&by, app).await, before);
        }
        // What the first lets go of, the second can have.
        let moved = addresses(&["https://three.example.com/saml"]);
        let first = Ref::Id(first.app.id);
        store
            .change_saml_app(&by, &first, None, &moved)
            .await
            .unwrap();
        let moved = store
            .change_saml_app(&by, &second, None, &addresses(&[one, two]))
            .await;
        assert_eq!(moved.unwrap().connection.addresses, [at(one), at(two)]);
    }

    /// The first app brings the key, and one that is not added brings none.
    #[tokio::test]
    async fn the_first_app_makes_the_key_in_the_same_moment() {
        let fixture = Fixture::create().await;
        fixture
            .database
            .run("DELETE FROM saml_apps_staying; DELETE FROM saml_keys")
            .await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let notes = new("notes", connection("https://notes.example.com", ANSWERS));
        let mut twice = notes.clone();
        twice.connection.addresses.push(at(ANSWERS));
        let taken = Err(SamlFailure::AddressTaken.into());
        assert_eq!(add(store, &by, &twice).await, taken);
        assert_eq!(store.saml_keys(&by).await, Ok(None));

        let once = Once {
            key: "a key".to_owned(),
            request: "all of it".to_owned(),
        };
        let first = key(a.organization);
        let made = store
            .add_saml_app(&by, &notes, &first, Some(&once), now())
            .await;
        let Ok(Made::Now(app)) = made else {
            panic!("{made:?}");
        };
        let keys = store.saml_keys(&by).await.unwrap().unwrap();
        assert_eq!(keys.active().id, first.id);
        let again = key(a.organization);
        let again = store
            .add_saml_app(&by, &notes, &again, Some(&once), now())
            .await;
        assert_eq!(again, Ok(Made::Before(app)));
        let two = new("two", connection("https://two.example.com", ANSWERS));
        add(store, &by, &two).await.unwrap();
        assert_eq!(store.saml_keys(&by).await, Ok(Some(keys)));
    }

    /// Refusal R26. A yes to a new app is to all that it is set up as: with any of it otherwise, it is refused
    /// as changed, and shown again.
    #[tokio::test]
    async fn a_yes_to_a_new_app_is_to_no_other_one() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = admin(&fixture, a).await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let first = new("one", connection("https://chat.example.com", ANSWERS));
        add(store, &by, &first).await.unwrap();
        let two = connection("https://chat.example.com", "https://two.example.com/saml");
        let two = new("two", two);
        let brought = key(a.organization);
        let waited = store.add_saml_app(&robot, &two, &brought, None, now());
        let asked = waits(waited.await);
        let approval = store.ask(&robot, &to_ask(asked.clone()), now()).await;
        let allowed = Yes {
            approval: approval.unwrap().id,
            by: by.clone(),
            seen: asked.seen,
        };
        let changes: [fn(&mut NewSamlApp); 5] = [
            |one| one.launch_address = Some("https://other.example.net/chat".to_owned()),
            |one| one.needs_full_name = true,
            |one| one.connection.naming.from = SamlNameFrom::PermanentId,
            |one| one.connection.signed = SamlSigned::Assertion,
            |one| one.connection.answers_anyway = true,
        ];
        for change in changes {
            let mut other = two.clone();
            change(&mut other);
            let store = store.with_yes(allowed.clone());
            let made = store.add_saml_app(&robot, &other, &brought, None, now());
            let made = made.await;
            assert!(
                matches!(
                    &made,
                    Err(Error::Management(Failure::Approval(
                        ApprovalFailure::Changed(_)
                    )))
                ),
                "{made:?}"
            );
        }
        let store = store.with_yes(allowed);
        let made = store.add_saml_app(&robot, &two, &brought, None, now());
        made.await.unwrap();
    }

    /// Refusal R36.
    #[tokio::test]
    async fn nobody_is_called_what_an_app_could_take_for_somebody_else() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        fixture.database.run("DELETE FROM saml_person_ids").await;
        let by = admin(&fixture, a).await;
        let app = Ref::Id(a.app);
        let (member, other) = (a.member.membership, a.admin.membership);
        let set = async |who, id: Option<&str>| {
            store
                .set_saml_person_id(&by, &app, who, id, &[], None)
                .await
        };
        let taken = Err(SamlFailure::PersonIdTaken.into());
        let unfit = Err(SamlFailure::PersonIdUnfit.into());

        set(member, Some("Straße 7")).await.unwrap();
        for same in [
            "Straße 7",
            "STRASSE 7",
            "strasse 7",
            // Letters of full width, and a space that does not break.
            "ｓｔｒａｓｓｅ 7",
            "strasse\u{a0}7",
        ] {
            assert_eq!(set(other, Some(same)).await, taken, "{same}");
        }
        set(other, Some("strasse 8")).await.unwrap();

        // What the others are called where nobody set anything.
        let sql = "SELECT address::text FROM memberships WHERE id = $1";
        let mut db = fixture.database.superuser().await;
        let address = sqlx::query_scalar(sql).bind(member.as_uuid());
        let address: String = address.fetch_one(&mut db).await.unwrap();
        let sql = format!(
            "INSERT INTO subjects (organization_id, person_id) VALUES ('{0}', '{1}')
                ON CONFLICT DO NOTHING;
            SELECT subject::text FROM subjects WHERE organization_id = '{0}' AND person_id = '{1}'",
            a.organization,
            a.member.person.as_uuid()
        );
        let (made, subject) = sql.split_once(';').unwrap();
        fixture.database.run(made).await;
        let subject = fixture.database.value(subject.to_owned()).await;
        // What the app called somebody before it came here, whom it can know so by SAML too.
        let before = format!("before {member}");
        for anothers in [&before, &before.to_uppercase()] {
            assert_eq!(set(other, Some(anothers)).await, taken, "{anothers}");
            set(member, Some(anothers)).await.unwrap();
        }
        let shout = address.to_uppercase();
        for anothers in [&address, &shout, &subject, &subject.to_uppercase()] {
            assert_eq!(set(other, Some(anothers)).await, taken, "{anothers}");
            // Their own is theirs.
            set(member, Some(anothers)).await.unwrap();
        }

        for id in [
            "",
            "a\nb",
            "a\0b",
            &"a".repeat(257),
            &"\u{fdfa}".repeat(256),
        ] {
            assert_eq!(set(other, Some(id)).await, unfit, "{id:?}");
        }
        // Nothing of all that was refused has changed anything.
        let ids = store.saml_person_ids(&by, &app, PAGE).await.unwrap().items;
        let ids: BTreeSet<_> = ids.into_iter().map(|one| (one.member.id, one.id)).collect();
        let (one, two) = (subject.to_uppercase(), "strasse 8".to_owned());
        assert_eq!(ids, BTreeSet::from([(member, one), (other, two)]));

        // Whoever left is still who they were there, until somebody says otherwise.
        fixture.write_who_left().await;
        let (ended, left) = (a.ended.membership, "left before");
        assert_eq!(set(ended, Some(left)).await, Err(missing(Thing::Person)));
        let kept = format!(
            "INSERT INTO saml_person_ids (organization_id, app_id, membership_id, called)
            VALUES ('{}', '{}', '{}', '{left}')",
            a.organization, a.app, ended
        );
        fixture.database.run(kept).await;
        names::told(&fixture, a, left, 1, &a.ended).await;
        assert_eq!(set(other, Some(left)).await, taken);
        set(ended, None).await.unwrap();
        // They are still known to have been it.
        let was = set(other, Some(left)).await;
        assert!(matches!(
            was,
            Err(Error::Management(Failure::Saml(SamlFailure::PersonIdWas(who))))
                if who.was[0].id == ended && who.was[0].left_at.is_some()
        ));
    }

    /// Whoever is called what somebody was at the app is them there, so a person says yes to it knowing whose
    /// it was, whoever asks. Refusals R26 and R36.
    #[tokio::test]
    async fn what_somebody_was_called_is_given_to_another_only_by_whoever_knows_whose_it_was() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        fixture.database.run("DELETE FROM saml_person_ids").await;
        let (by, app) = (admin(&fixture, a).await, Ref::Id(a.app));
        let (me, sam) = (&a.admin, &a.member);
        let set = async |by: &Acting, who: &Member, id, was: &[MembershipId]| {
            let set = store.set_saml_person_id(by, &app, who.membership, id, was, None);
            set.await
        };
        let whose = |done: Result<()>| match done {
            Err(Error::Management(Failure::Saml(SamlFailure::PersonIdWas(who)))) => {
                who.was.iter().map(|was| was.id).collect::<Vec<_>>()
            }
            other => panic!("{other:?}"),
        };
        let (sams, mine) = (sam.membership, me.membership);
        let (was_sam, just_me): (&[_], &[_]) = (&[sams], &[mine]);
        set(&by, sam, Some("Boss"), &[]).await.unwrap();
        set(&by, sam, Some("sam"), &[]).await.unwrap();
        // Also in other letters, and when they name somebody else.
        for (id, was) in [("Boss", &[] as &[_]), ("BOSS", &[]), ("boss", just_me)] {
            assert_eq!(whose(set(&by, me, Some(id), was).await), [sams]);
        }
        let ids = store.saml_person_ids(&by, &app, PAGE).await.unwrap().items;
        assert_eq!(ids.len(), 1);

        // An agent that names them waits, and the question has both.
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        assert_eq!(whose(set(&robot, me, Some("boss"), &[]).await), [sams]);
        let asked = waits(set(&robot, me, Some("boss"), was_sam).await);
        assert!(matches!(
            asked.events.as_slice(),
            [Event::SamlPersonIdChanged { member, was, .. }]
                if member.id == mine && was.len() == 1 && was[0].id == sams
        ));
        // What was an owner's takes an owner.
        let owner = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{}', '{}')",
            a.organization, sam.membership, a.roles.owner
        );
        fixture.database.run(owner).await;
        let above = Err(NotAllowed::AboveOwnRole.into());
        assert_eq!(set(&by, me, Some("boss"), was_sam).await, above);
        let no_owner = format!(
            "DELETE FROM membership_roles WHERE membership_id = '{}' AND role_id = '{}'",
            sam.membership, a.roles.owner
        );
        fixture.database.run(no_owner).await;

        set(&by, me, Some("boss"), was_sam).await.unwrap();
        // It is theirs now, in whatever letters.
        set(&by, me, Some("BOSS"), &[]).await.unwrap();
        // All who had it are known, and it is no less asked when one of them is the same person.
        set(&by, me, None, &[]).await.unwrap();
        for (who, was) in [(sam, was_sam), (me, was_sam), (me, just_me)] {
            let set = set(&by, who, Some("Boss"), was).await;
            assert_eq!(whose(set), [sams, mine]);
        }
        set(&by, me, Some("boss"), &[mine, sams]).await.unwrap();
        set(&by, me, None, &[]).await.unwrap();

        // Nobody becomes them by an address that they got since.
        let open = async || opened(store, a.app, me).await;
        let address = match open().await {
            SamlOpened::Opened(sign_in) => sign_in.name,
            other => panic!("{other:?}"),
        };
        names::told(&fixture, a, &address, 2, sam).await;
        assert_eq!(open().await, SamlOpened::AnothersName);
        let known = set(&by, me, Some(&address), &[mine, sams]).await;
        known.unwrap();
        assert!(matches!(open().await, SamlOpened::Opened(_)));
        set(&by, me, None, &[]).await.unwrap();
        assert!(matches!(open().await, SamlOpened::Opened(_)));
    }

    /// To open what was somebody's waits for a person also where agents do everything else at once, and the log
    /// has both names. Refusal R26.
    #[tokio::test]
    async fn whoever_takes_over_an_id_waits_where_nothing_else_does() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let forget = "DELETE FROM saml_person_ids; DELETE FROM saml_names;
            UPDATE organizations SET agents_need_approval = false";
        fixture.database.run(forget).await;
        fixture.write_who_left().await;
        let robot = agent(store, a, "caller", [5; 32]).await.0;
        let app = Ref::Id(a.app);
        let (new, had) = (a.member.membership, a.ended.membership);
        let set = async |id, was: &[_]| {
            let set = store.set_saml_person_id(&robot, &app, new, id, was, None);
            set.await
        };
        // What nobody had waits for nobody there.
        set(Some("robin"), &[]).await.unwrap();
        set(None, &[]).await.unwrap();

        names::told(&fixture, a, "kim", 1, &a.ended).await;
        let asked = waits(set(Some("Kim"), &[had]).await);
        assert_eq!(asked.risks, BTreeSet::from([Risk::ChangesWhoIsWho]));
        let [Event::SamlPersonIdChanged { was, .. }] = asked.events.as_slice() else {
            panic!("{asked:?}");
        };
        assert!(was.len() == 1 && was[0].id == had && was[0].left_at.is_some());
        assert_eq!(
            store
                .saml_person_ids(&robot, &app, PAGE)
                .await
                .unwrap()
                .items,
            []
        );
        let approval = store.ask(&robot, &to_ask(asked.clone()), now()).await;
        let allowed = store.with_yes(Yes {
            approval: approval.unwrap().id,
            by: admin(&fixture, a).await,
            seen: asked.seen,
        });
        allowed
            .set_saml_person_id(&robot, &app, new, Some("Kim"), &[had], None)
            .await
            .unwrap();
        let logged =
            "SELECT concat_ws(' ', details -> 'member' ->> 'id', details -> 'was' -> 0 ->> 'id',
                details -> 'was' -> 0 ->> 'name' = (SELECT name::text FROM memberships m
                    WHERE m.id::text = details -> 'was' -> 0 ->> 'id'))
            FROM audit_log WHERE kind = 'saml_person_id_changed' ORDER BY id DESC LIMIT 1";
        let logged = fixture.database.value(logged.to_owned()).await;
        assert_eq!(logged, format!("{new} {had} t"));

        // The same for whoever gets back what they were called.
        set(None, &[]).await.unwrap();
        let asked = waits(set(Some("kim"), &[had, new]).await);
        assert!(matches!(
            asked.events.as_slice(),
            [Event::SamlPersonIdChanged { member, was, .. }]
                if was.iter().map(|was| was.id).eq([had, member.id])
        ));
    }

    /// What an agent does about who is who waits for a person, and what is about an owner for an owner.
    /// Refusal R26.
    #[tokio::test]
    async fn who_somebody_is_at_an_app_waits_for_a_word() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        fixture.database.run("DELETE FROM saml_person_ids").await;
        let by = agent(store, a, "caller", [5; 32]).await.0;
        let app = Ref::Id(a.app);
        let member = a.member.membership;
        let set = store.set_saml_person_id(&by, &app, member, Some("robin"), &[], None);
        let asked = waits(set.await);
        assert_eq!(asked.risks, BTreeSet::from([Risk::ChangesWhoIsWho]));
        assert_eq!(asked.needs, Role::Admin);
        let approval = store.ask(&by, &to_ask(asked.clone()), now()).await.unwrap();
        let allowed = store.with_yes(Yes {
            approval: approval.id,
            by: admin(&fixture, a).await,
            seen: asked.seen,
        });
        let set = allowed.set_saml_person_id(&by, &app, member, Some("robin"), &[], None);
        set.await.unwrap();
        // What it is already needs nobody, and to take it away does.
        let set = async |id| {
            store
                .set_saml_person_id(&by, &app, member, id, &[], None)
                .await
        };
        set(Some("robin")).await.unwrap();
        waits(set(None).await);

        let change = async |change| store.change_saml_app(&by, &app, None, &change).await;
        let naming = SamlNaming {
            format: SamlNameFormat::Email,
            from: SamlNameFrom::PermanentId,
            within: None,
            meant_for: None,
        };
        let asked = waits(
            change(SamlChange {
                naming: Some(naming),
                ..SamlChange::default()
            })
            .await,
        );
        assert_eq!(asked.risks, BTreeSet::from([Risk::ChangesWhoIsWho]));
        let asked = waits(
            change(SamlChange {
                attributes: Some(vec![filled("groups", SamlSource::Name)]),
                ..SamlChange::default()
            })
            .await,
        );
        assert_eq!(asked.risks, BTreeSet::from([Risk::ChangesWhoIsWho]));
        let to = |all: &[&str]| SamlChange {
            addresses: Some(all.iter().map(|one| at(one)).collect()),
            ..SamlChange::default()
        };
        let here = "https://wiki.example.com/saml";
        let elsewhere = to(&[here, "https://evil.example.com/saml"]);
        let asked = waits(change(elsewhere).await);
        assert_eq!(asked.risks, BTreeSet::from([Risk::SendsElsewhere]));
        change(to(&[here, "https://wiki.example.com/two"]))
            .await
            .unwrap();

        // An owner is somebody else only if an owner says so, whoever asks.
        let sql = format!(
            "INSERT INTO membership_roles (organization_id, membership_id, role_id)
            VALUES ('{}', '{member}', '{}')",
            a.organization, a.roles.owner
        );
        fixture.database.run(sql).await;
        let person = admin(&fixture, a).await;
        let set = store
            .set_saml_person_id(&person, &app, member, None, &[], None)
            .await;
        assert_eq!(set, Err(NotAllowed::AboveOwnRole.into()));
    }

    /// An organization that has only set an app up goes over to another key without a word: nobody signs in
    /// with the first one. Refusal R26.
    #[tokio::test]
    async fn another_key_waits_once_an_app_was_given() {
        let fixture = Fixture::create().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let by = agent(store, a, "rotator", [5; 32]).await.0;
        let over = async || {
            let keys = store.saml_keys(&by).await.unwrap().unwrap();
            if keys.beside().is_none() {
                let next = key(a.organization);
                store.add_next_saml_key(&by, &next, now()).await.unwrap();
            }
            let keys = store.saml_keys(&by).await.unwrap().unwrap();
            let next = keys.beside().unwrap().id;
            store
                .sign_with_saml_key(&by, next, &SamlSignsFor::Every, now())
                .await
        };
        // The fixture's app, which people have.
        waits(over().await);
        fixture.database.run("DELETE FROM saml_connections").await;
        over().await.unwrap();
        let notes = new("notes", connection("https://notes.example.com", ANSWERS));
        let notes = add(store, &by, &notes).await.unwrap().app.id;
        over().await.unwrap();
        // Given once, and taken from everybody since.
        let given = format!("UPDATE apps SET given_at = now() WHERE id = '{notes}'");
        fixture.database.run(given).await;
        waits(over().await);
        let not = format!("UPDATE apps SET given_at = NULL WHERE id = '{notes}'");
        fixture.database.run(not).await;
        over().await.unwrap();
        fixture
            .open_app(notes, a.organization, fixture.b.organization)
            .await;
        waits(over().await);
    }

    pub(super) async fn granted(store: &Store, app: AppId, member: &Member) -> Granted {
        let (person, session) = (member.person, member.session);
        match decide_access(store, person, app, None, session, now()).await {
            Ok(Decision::Granted(granted)) => granted,
            other => panic!("{other:?}"),
        }
    }

    pub(super) const BEGUN_HERE: SamlOpening<'static> = SamlOpening {
        answers: None,
        request: None,
        address: None,
        reference: "r-1",
        may_ask: false,
        not_kept: &[],
    };

    pub(super) async fn opened(store: &Store, app: AppId, member: &Member) -> SamlOpened {
        let one = granted(store, app, member).await;
        store.open_by_saml(one, BEGUN_HERE, now()).await.unwrap()
    }

    fn name(opened: SamlOpened) -> String {
        match opened {
            SamlOpened::Opened(sign_in) => sign_in.name,
            other => panic!("{other:?}"),
        }
    }

    async fn pending(store: &Store, browser: [u8; 32]) -> RequestId {
        let request = PendingRequest {
            app: None,
            continue_at: "/saml/continue".to_owned(),
            data: "{}".to_owned(),
        };
        let visitor = Visitor {
            browser,
            also: &[],
            from: None,
            person: None,
        };
        store.keep_request(visitor, &request, now()).await.unwrap()
    }

    #[tokio::test]
    async fn an_app_is_told_what_somebody_is_called_there() {
        let fixture = shown().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let by = admin(&fixture, a).await;
        let app = Ref::Id(a.app);

        let SamlOpened::Opened(sign_in) = opened(store, a.app, me).await else {
            panic!("they have access");
        };
        assert_eq!(Some(&sign_in.name), sign_in.profile.address.as_ref());
        assert_eq!(sign_in.app, store.saml_app(&by, &app).await.unwrap());
        // The log says what became of their address wherever the app was to have it, and nowhere else.
        let logged = async |of: uuid::Uuid| {
            let sql = format!(
                "SELECT string_agg(coalesce(details ->> 'email', 'nothing'), ' ') FROM audit_log
                WHERE kind = 'app_opened' AND details ->> 'sign_in' = '{of}'"
            );
            fixture.database.value(sql).await
        };
        assert_eq!(logged(sign_in.sign_in).await, "told");

        let naming = SamlNaming {
            format: SamlNameFormat::Persistent,
            from: SamlNameFrom::PermanentId,
            within: None,
            meant_for: None,
        };
        let change = SamlChange {
            naming: Some(naming),
            ..SamlChange::default()
        };
        of_the_fixture(&fixture, a, &change).await;
        let subject = sign_in.profile.subject.unwrap();
        let SamlOpened::Opened(one) = opened(store, a.app, me).await else {
            panic!("they have access");
        };
        assert_eq!(one.name, subject);
        // The one that the app had for them before it came here, also by SAML.
        assert_eq!(subject, format!("before {}", me.membership));
        assert_eq!(logged(one.sign_in).await, "nothing");
        let attributes = SamlChange {
            attributes: Some(vec![filled("mail", SamlSource::Address)]),
            ..SamlChange::default()
        };
        of_the_fixture(&fixture, a, &attributes).await;
        let SamlOpened::Opened(one) = opened(store, a.app, me).await else {
            panic!("they have access");
        };
        assert_eq!(logged(one.sign_in).await, "told");

        let set = async |member: &Member, id| {
            let set = store.set_saml_person_id(&by, &app, member.membership, id, &[], None);
            set.await.unwrap();
        };
        set(me, Some("Robin 7")).await;
        assert_eq!(name(opened(store, a.app, me).await), "Robin 7");
        set(me, None).await;
        assert_eq!(name(opened(store, a.app, me).await), subject);

        // Refusal R36. Somebody else was given it since: nobody could say then that it was to be this one's.
        names::told(&fixture, a, &subject.to_uppercase(), 2, &a.admin).await;
        assert_eq!(opened(store, a.app, me).await, SamlOpened::AnothersName);
    }

    /// Refusals R34 and R36.
    #[tokio::test]
    async fn nothing_is_told_where_it_should_not_be() {
        let fixture = shown().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let open = async |opening| {
            let one = granted(store, a.app, me).await;
            store.open_by_saml(one, opening, now()).await.unwrap()
        };
        let begun = "SELECT (SELECT count(*) FROM app_sessions) || ' '
            || (SELECT count(*) FROM audit_log) || ' ' || (SELECT count(*) FROM saml_requests)
            || ' ' || (SELECT count(*) FROM pending_requests)";
        let begun = async || fixture.database.value(begun.to_owned()).await;
        let request = pending(store, BROWSER).await;
        let before = begun().await;
        let elsewhere = SamlOpening {
            answers: Some((request, BROWSER)),
            request: Some("_1"),
            address: Some("https://wiki.example.com/SAML"),
            ..BEGUN_HERE
        };
        assert_eq!(open(elsewhere).await, SamlOpened::AddressGone);
        let anothers = SamlOpening {
            answers: Some((request, [8; 32])),
            address: None,
            ..elsewhere
        };
        assert_eq!(open(anothers).await, SamlOpened::RequestOver);

        // An address that nobody has shown to be theirs is not told, and is no name.
        let shown = "UPDATE person_emails SET verified_at = NULL";
        fixture.database.run(shown).await;
        assert_eq!(open(BEGUN_HERE).await, SamlOpened::NoAddress);
        fixture
            .database
            .run("UPDATE person_emails SET verified_at = now()")
            .await;
        // Nor is one that they have shown and not said to this organization to be theirs. Both are told alike.
        let member = me.membership;
        let unsaid = "UPDATE memberships SET address_said = false WHERE id = ";
        fixture.database.run(format!("{unsaid}'{member}'")).await;
        assert_eq!(open(BEGUN_HERE).await, SamlOpened::NoAddress);

        let one = granted(store, a.app, me).await;
        fixture.database.run("DELETE FROM saml_connections").await;
        let gone = store.open_by_saml(one, BEGUN_HERE, now()).await;
        assert_eq!(gone, Ok(SamlOpened::AddressGone));
        // Nothing of all this was used up or written down.
        let after = begun().await;
        let left = |all: &str| {
            let all: Vec<_> = all.split(' ').map(str::to_owned).collect();
            (all[0].clone(), all[1].clone(), all[3].clone())
        };
        assert_eq!(left(&after), left(&before));

        let one = granted(store, a.app, me).await;
        store
            .end_session(me.person, me.session, now())
            .await
            .unwrap();
        let over = store.open_by_saml(one, BEGUN_HERE, now()).await;
        assert_eq!(over, Ok(SamlOpened::SessionOver));
    }

    /// Refusal R43. Everybody is asked for their word first, whatever is known of the address, and where the app
    /// gets it as an attribute alone. Who goes on without it opens that app and not one that needs it.
    #[tokio::test]
    async fn whose_address_is_not_said_is_asked_before_an_app_is_told_anything() {
        let fixture = shown().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let open = async |may_ask| {
            let one = granted(store, a.app, me).await;
            let opening = SamlOpening {
                may_ask,
                ..BEGUN_HERE
            };
            store.open_by_saml(one, opening, now()).await.unwrap()
        };
        let set = async |sql: &str| {
            let member = me.membership;
            let set = format!("UPDATE memberships SET address_said = {sql} WHERE id = '{member}'");
            let always = "SET session_replication_role = replica;";
            fixture.database.run(format!("{always}{set}")).await;
        };
        assert!(matches!(open(true).await, SamlOpened::Opened(_)));
        set("false").await;
        assert_eq!(open(true).await, SamlOpened::AddressNotSaid);
        // Also one that was never shown to be anybody's: the answer is no other.
        let shown = |at| format!("UPDATE person_emails SET verified_at = {at}");
        fixture.database.run(shown("NULL")).await;
        assert_eq!(open(true).await, SamlOpened::AddressNotSaid);
        fixture.database.run(shown("now()")).await;
        assert_eq!(open(false).await, SamlOpened::NoAddress);

        // Who has an id of their own there is told by that, and nothing else of them needs the address.
        let by = admin(&fixture, a).await;
        let app = Ref::Id(a.app);
        let give = store.set_saml_person_id(&by, &app, me.membership, Some("robin"), &[], None);
        give.await.unwrap();
        assert_eq!(name(open(true).await), "robin");
        let mail = SamlChange {
            attributes: Some(vec![filled("mail", SamlSource::Address)]),
            ..SamlChange::default()
        };
        of_the_fixture(&fixture, a, &mail).await;
        assert_eq!(open(true).await, SamlOpened::AddressNotSaid);
        // Nobody can be asked, so they go on without.
        assert_eq!(name(open(false).await), "robin");

        store
            .leave_address_out(me.person, me.session, a.app)
            .await
            .unwrap();
        let SamlOpened::Opened(sign_in) = open(true).await else {
            panic!("they were asked twice");
        };
        assert_eq!(sign_in.profile.address, None);
        let take = store.set_saml_person_id(&by, &app, me.membership, None, &[], None);
        take.await.unwrap();
        assert_eq!(open(true).await, SamlOpened::NoAddress);
    }

    /// What the app asked for and does not get, and that nobody could be told so much, are in the log.
    #[tokio::test]
    async fn an_admin_reads_what_an_app_did_not_get() {
        let fixture = shown().await;
        let (store, a, me) = (&fixture.store, &fixture.a, &fixture.a.member);
        let one = granted(store, a.app, me).await;
        let opening = SamlOpening {
            not_kept: &[NotKept::Limits],
            ..BEGUN_HERE
        };
        let opened = store.open_by_saml(one, opening, now()).await.unwrap();
        assert!(matches!(opened, SamlOpened::Opened(_)));
        for _ in 0..3 {
            let one = granted(store, a.app, me).await;
            store.saml_answer_too_long(&one, "r-7").await.unwrap();
        }
        let sql = "SELECT string_agg(kind || ' ' || coalesce(reference, '') || ' '
                || coalesce(details ->> 'not_kept', ''), ', ' ORDER BY id)
            FROM audit_log WHERE kind IN ('app_opened', 'saml_answer_too_long')
                AND organization_id = '";
        let logged = fixture.database.value(format!("{sql}{}'", a.organization));
        assert!(
            logged
                .await
                .starts_with(r#"app_opened  ["limits"], saml_answer_too_long r-7 "#)
        );
    }

    /// Anybody can name an organization and an app.
    #[tokio::test]
    async fn an_app_is_found_only_as_its_own_organizations() {
        let fixture = shown().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        let find = async |owner, app| store.saml_app_to_open(owner, app).await.unwrap();
        let found = find(a.organization, a.app).await.unwrap();
        assert_eq!((found.app.id, found.owner), (a.app, a.organization));
        assert_eq!(find(b.organization, a.app).await, None);
        assert_eq!(find(a.organization, AppId::new()).await, None);
        let sql = format!("DELETE FROM saml_connections WHERE app_id = '{}'", a.app);
        fixture.database.run(sql).await;
        assert_eq!(find(a.organization, a.app).await, None);
    }

    /// Refusal R35. Whether they come to one server or to two.
    #[tokio::test]
    async fn of_20_answers_to_one_request_at_once_one_is_given() {
        let fixture = shown().await;
        let (store, a) = (&fixture.store, &fixture.a);
        let copies = [store.clone(), open(&fixture.database.url()).await];
        let together = Arc::new(Barrier::new(20));
        let mut tries = JoinSet::new();
        for (at, store) in (0..20).zip(copies.iter().cycle().cloned()) {
            let person = [&a.member, &a.admin][at % 2];
            let one = granted(&store, a.app, person).await;
            let browser = [u8::try_from(at).unwrap(); 32];
            let request = pending(&store, browser).await;
            let together = together.clone();
            tries.spawn(async move {
                together.wait().await;
                let opening = SamlOpening {
                    answers: Some((request, browser)),
                    request: Some("_the same"),
                    ..BEGUN_HERE
                };
                store.open_by_saml(one, opening, now()).await.unwrap()
            });
        }
        let done = tries.join_all().await;
        let given = |one: &&SamlOpened| matches!(one, SamlOpened::Opened(_));
        assert_eq!(done.iter().filter(given).count(), 1);
        let again = done.iter().filter(|one| **one == SamlOpened::SentAgain);
        assert_eq!(again.count(), 19);

        // An app has ids of its own, and it is a hash that is kept, for longer than a request can wait.
        let other = granted(store, fixture.b.app, &fixture.b.member).await;
        let opening = SamlOpening {
            request: Some("_the same"),
            ..BEGUN_HERE
        };
        let other = store.open_by_saml(other, opening, now()).await.unwrap();
        assert!(matches!(other, SamlOpened::Opened(_)));
        let sql = "SELECT count(*)::text FROM saml_requests
            WHERE hash = pg_catalog.sha256('_the same') AND expires_at > now() + interval '69 minutes'";
        assert_eq!(fixture.database.value(sql.to_owned()).await, "2");
    }

    /// People of another organization are told by what that one shows of them, and by the owner's own id.
    #[tokio::test]
    async fn somebody_of_another_organization_opens_an_app_that_is_open_to_it() {
        let fixture = shown().await;
        let (store, a, b) = (&fixture.store, &fixture.a, &fixture.b);
        fixture
            .open_app(a.app, a.organization, b.organization)
            .await;
        let sql = format!(
            "INSERT INTO access (id, organization_id, app_id, role_id, membership_id)
            VALUES (gen_random_uuid(), '{}', '{}', '{}', '{}')",
            b.organization, a.app, a.app_role, b.member.membership
        );
        fixture.database.run(sql).await;
        let change = SamlChange {
            attributes: Some(vec![filled("mail", SamlSource::Address)]),
            ..SamlChange::default()
        };
        of_the_fixture(&fixture, a, &change).await;
        let SamlOpened::Opened(sign_in) = opened(store, a.app, &b.member).await else {
            panic!("they have access");
        };
        assert_eq!(sign_in.app.owner, a.organization);
        assert_eq!(Some(sign_in.name), sign_in.profile.address);
        let sql = "SELECT string_agg(DISTINCT organization_id::text, ' ') FROM audit_log
            WHERE kind = 'app_opened'";
        let logged = fixture.database.value(sql.to_owned()).await;
        assert_eq!(logged, b.organization.to_string());
    }
}
